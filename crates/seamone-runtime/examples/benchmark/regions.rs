pub(crate) mod gain;

use super::validate_spans;
use crate::{Engine, Result, selector, wav::read_samples};
use hound::WavReader;
use seamone_asr::{TranscribeError, Transcriber};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, ops::Range, path::Path};

#[derive(Deserialize)]
struct Manifest {
    wav_sha256: String,
    regions: Vec<Window>,
}

#[derive(Deserialize)]
struct Window {
    start: usize,
    end: usize,
    kind: Option<Kind>,
}

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Speech,
    ShortSpeech,
    Silence,
    Noise,
    Music,
}

struct Trial {
    manifest: Manifest,
    labels_sha256: String,
    pcm: Vec<f32>,
}

#[derive(Default, Serialize)]
struct Transcripts {
    auto: String,
    ko: String,
}

#[derive(Serialize)]
struct Observation {
    start: usize,
    end: usize,
    selected_samples: usize,
    full: Transcripts,
    detected: Transcripts,
}

fn validate(windows: &[Window], length: usize) -> Result<()> {
    if windows.is_empty() {
        return Err("expected at least one reference region".into());
    }
    let mut previous = 0;
    for window in windows {
        if window.start < previous || window.start >= window.end || window.end > length {
            return Err("invalid or overlapping reference region".into());
        }
        previous = window.end;
    }
    Ok(())
}

impl Transcripts {
    fn append(&mut self, engine: &mut dyn Transcriber, samples: &[f32]) -> Result<()> {
        for (language, text) in [(None, &mut self.auto), (Some("ko"), &mut self.ko)] {
            for segment in engine.transcribe(samples, language)? {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(&segment.text);
            }
        }
        Ok(())
    }
}

fn intersections(
    spans: &[Range<usize>],
    start: usize,
    end: usize,
) -> impl Iterator<Item = Range<usize>> {
    let first = spans.partition_point(|span| span.end <= start);
    spans[first..]
        .iter()
        .take_while(move |span| span.start < end)
        .map(move |span| span.start.max(start)..span.end.min(end))
}

fn compare(
    pcm: &[f32],
    windows: &[Window],
    engine: &mut dyn Transcriber,
    detect: &mut impl FnMut(&[f32]) -> std::result::Result<Vec<Range<usize>>, TranscribeError>,
) -> Result<Vec<Observation>> {
    let spans = detect(pcm)?;
    validate_spans(&spans, pcm.len())?;
    let mut results = Vec::with_capacity(windows.len());
    for &Window { start, end, .. } in windows {
        let mut full = Transcripts::default();
        full.append(engine, &pcm[start..end])?;
        let mut detected = Transcripts::default();
        let mut selected_samples = 0;
        for span in intersections(&spans, start, end) {
            let piece = &pcm[span];
            selected_samples += piece.len();
            detected.append(engine, piece)?;
        }
        results.push(Observation {
            start,
            end,
            selected_samples,
            full,
            detected,
        });
    }
    Ok(results)
}

fn parse_manifest(bytes: &[u8]) -> Result<Manifest> {
    serde_json::from_slice(bytes).map_err(|error| {
        format!(
            "invalid region JSON at line {}, column {}: check wav_sha256, regions, start, end and kind",
            error.line(),
            error.column()
        ).into()
    })
}

fn load_trial(vad: &Path, audio: &Path, labels: &Path) -> Result<Trial> {
    if vad.as_os_str().is_empty() {
        return Err("set VAD to the pinned Silero model for the paired comparison".into());
    }
    let labels = fs::read(labels)?;
    let manifest = parse_manifest(&labels)?;
    let pcm = {
        let data = fs::read(audio)?;
        if format!("{:x}", Sha256::digest(&data)) != manifest.wav_sha256 {
            return Err("WAV differs from the labelled recording".into());
        }
        read_samples(WavReader::new(data.as_slice())?)?
    };
    validate(&manifest.regions, pcm.len())?;
    Ok(Trial {
        manifest,
        labels_sha256: format!("{:x}", Sha256::digest(&labels)),
        pcm,
    })
}

pub(crate) fn run(engine: &Engine<'_>, vad: &Path, audio: &Path, labels: &Path) -> Result<Value> {
    let Trial {
        manifest,
        labels_sha256,
        pcm,
    } = load_trial(vad, audio, labels)?;
    let mut detect = selector(vad)?;
    let mut transcriber = engine.load()?;
    let regions = compare(&pcm, &manifest.regions, &mut *transcriber, &mut detect)?;
    Ok(json!({
        "wav_sha256": manifest.wav_sha256,
        "labels_sha256": labels_sha256,
        "input_samples": pcm.len(),
        "regions": regions,
    }))
}

#[cfg(test)]
mod tests {
    use super::{Window, compare, validate};
    use seamone_asr::{TranscribeError, Transcriber};
    use seamone_core::TranscriptSegment;

    #[test]
    fn invalid_region_values_report_the_location_without_echoing_the_input() {
        let raw =
            br#"{"wav_sha256":"hash","regions":[{"start":0,"end":1,"kind":"private-value"}]}"#;
        let Err(error) = super::parse_manifest(raw) else {
            panic!("unknown kind was accepted")
        };
        let message = error.to_string();
        assert!(message.contains("line 1, column"));
        assert!(!message.contains("private-value"));
    }

    fn window(start: usize, end: usize) -> Window {
        Window {
            start,
            end,
            kind: None,
        }
    }

    #[derive(Default)]
    struct Echo(Vec<(Vec<f32>, Option<String>)>);

    impl Transcriber for Echo {
        fn transcribe(
            &mut self,
            audio: &[f32],
            language: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
            self.0.push((audio.to_vec(), language.map(str::to_owned)));
            Ok(vec![
                TranscriptSegment::new(0, 1, language.unwrap_or("auto")),
                TranscriptSegment::new(1, 2, "끝"),
            ])
        }
    }

    #[test]
    fn detects_once_before_slicing_and_decodes_each_piece_with_both_languages() {
        let pcm = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9];
        let windows = [window(0, 2), window(2, 7), window(8, 10)];
        let mut engine = Echo::default();
        let mut calls = 0;
        let observations = compare(&pcm, &windows, &mut engine, &mut |samples| {
            calls += 1;
            assert_eq!(samples, pcm);
            Ok(vec![2..4, 5..9])
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(observations.len(), windows.len());
        assert_eq!(observations[0].selected_samples, 0);
        assert_eq!(observations[0].detected.auto, "");
        assert_eq!(observations[0].detected.ko, "");
        assert_eq!(observations[1].selected_samples, 4);
        assert_eq!(observations[1].full.auto, "auto 끝");
        assert_eq!(observations[1].detected.ko, "ko 끝 ko 끝");
        assert_eq!(observations[2].selected_samples, 1);
        let slices = [0..2, 2..7, 2..4, 5..7, 8..10, 8..9];
        let expected: Vec<_> = slices
            .into_iter()
            .flat_map(|range| {
                let samples = &pcm[range];
                [
                    (samples.to_vec(), None),
                    (samples.to_vec(), Some("ko".into())),
                ]
            })
            .collect();
        assert_eq!(engine.0, expected);
    }

    #[test]
    fn refuses_empty_overlapping_unordered_and_out_of_bounds_windows() {
        assert!(validate(&[], 10).is_err());
        for (start, end) in [(4, 4), (6, 5), (0, 1), (2, 5), (4, 11)] {
            let windows = [window(1, 3), window(start, end)];
            assert!(validate(&windows, 10).is_err());
        }
        assert!(validate(&[window(0, 10)], 10).is_ok());
    }

    #[test]
    fn rejects_inconsistent_detector_output_before_transcribing() {
        let mut engine = Echo::default();
        let windows = [window(0, 10)];
        for spans in [vec![0..8, 7..9], vec![0..2, 3..3], vec![0..3, 4..11]] {
            let result = compare(
                &[0.0; 10],
                &windows,
                &mut engine,
                &mut |_| Ok(spans.clone()),
            );
            assert!(result.is_err());
        }
        assert_eq!(engine.0, []);
    }
}
