use super::{Kind, Window, intersections, load_trial, validate_spans};
use crate::{Result, selector};
use seamone_asr::SAMPLE_RATE_HZ;
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, ops::Range, path::Path, time::Instant};

pub(in crate::benchmark) const SECOND: usize = SAMPLE_RATE_HZ as usize;
pub(in crate::benchmark) const GAIN: f32 = 10.0;

pub(in crate::benchmark) fn amplify_quiet_seconds(samples: &mut [f32]) {
    let peaks: Vec<_> = samples
        .chunks(SECOND)
        .map(|part| part.iter().map(|x| x.abs()).fold(0.0, f32::max))
        .collect();
    for (index, part) in samples.chunks_mut(SECOND).enumerate() {
        let context = &peaks[index.saturating_sub(1)..(index + 2).min(peaks.len())];
        let peak = context.iter().copied().fold(0.0, f32::max);
        if peak > 0.0 && peak * GAIN <= 1.0 {
            for sample in part {
                *sample *= GAIN;
            }
        }
    }
}

#[derive(Default, Serialize)]
struct Coverage {
    selected_samples: usize,
    empty_regions: usize,
}

impl Coverage {
    fn record(&mut self, count: usize) {
        self.selected_samples += count;
        self.empty_regions += usize::from(count == 0);
    }
}

#[derive(Serialize)]
struct Selected {
    original: usize,
    boosted: usize,
    union: usize,
}

impl Selected {
    fn within(
        original: &[Range<usize>],
        boosted: &[Range<usize>],
        start: usize,
        end: usize,
    ) -> Self {
        let count = |left, right| {
            intersections(boosted, left, right)
                .map(|s| s.len())
                .sum::<usize>()
        };
        let mut before = 0;
        let mut common = 0;
        for span in intersections(original, start, end) {
            before += span.len();
            common += count(span.start, span.end);
        }
        let after = count(start, end);
        Self {
            original: before,
            boosted: after,
            union: before + (after - common),
        }
    }
}

#[derive(Default, Serialize)]
struct Comparison {
    regions: usize,
    input_samples: usize,
    original: Coverage,
    boosted: Coverage,
    union: Coverage,
    added_samples: usize,
    lost_samples: usize,
    newly_selected_regions: usize,
    newly_empty_regions: usize,
}

impl Comparison {
    fn record(&mut self, length: usize, selected: &Selected) {
        self.regions += 1;
        self.input_samples += length;
        self.original.record(selected.original);
        self.boosted.record(selected.boosted);
        self.union.record(selected.union);
        self.added_samples += selected.union - selected.original;
        self.lost_samples += selected.union - selected.boosted;
        self.newly_selected_regions += usize::from(selected.original == 0 && selected.boosted > 0);
        self.newly_empty_regions += usize::from(selected.original > 0 && selected.boosted == 0);
    }
}

fn labelled(windows: Vec<Window>) -> Result<Vec<(Kind, Range<usize>)>> {
    windows
        .into_iter()
        .map(|window| {
            let kind = window
                .kind
                .ok_or("expected a kind for every reference region")?;
            Ok((kind, window.start..window.end))
        })
        .collect()
}

fn by_kind(
    windows: impl IntoIterator<Item = (Kind, Range<usize>)>,
    original: &[Range<usize>],
    boosted: &[Range<usize>],
) -> BTreeMap<Kind, Comparison> {
    let mut groups = BTreeMap::<Kind, Comparison>::new();
    for (kind, range) in windows {
        let selected = Selected::within(original, boosted, range.start, range.end);
        let mut include = |key| {
            groups
                .entry(key)
                .or_default()
                .record(range.len(), &selected);
        };
        include(kind);
        if kind == Kind::ShortSpeech {
            include(Kind::Speech);
        }
    }
    groups
}

struct Pass {
    spans: Vec<Range<usize>>,
    micros: u128,
}

impl Pass {
    fn measure(vad: &Path, pcm: &[f32]) -> Result<Self> {
        let mut detector = selector(vad)?;
        let started = Instant::now();
        let spans = detector(pcm)?;
        let micros = started.elapsed().as_micros();
        validate_spans(&spans, pcm.len())?;
        Ok(Self { spans, micros })
    }
}

pub(crate) fn run(vad: &Path, audio: &Path, labels: &Path) -> Result<Value> {
    let mut trial = load_trial(vad, audio, labels)?;
    let windows = labelled(trial.manifest.regions)?;
    let original = Pass::measure(vad, &trial.pcm)?;
    let started = Instant::now();
    amplify_quiet_seconds(&mut trial.pcm);
    let gain_us = started.elapsed().as_micros();
    let boosted = Pass::measure(vad, &trial.pcm)?;
    let groups = by_kind(windows, &original.spans, &boosted.spans);
    let size = trial.pcm.len();
    let selected = Selected::within(&original.spans, &boosted.spans, 0, size);
    Ok(json!({
        "wav_sha256": trial.manifest.wav_sha256,
        "labels_sha256": trial.labels_sha256,
        "sample_rate_hz": SAMPLE_RATE_HZ,
        "vad": crate::VAD_DESCRIPTION,
        "gain": GAIN,
        "input_samples": size,
        "selected_samples": selected,
        "time_us": {"original": original.micros, "gain": gain_us, "boosted": boosted.micros},
        "coverage": groups,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_uses_original_peaks_on_both_sides_and_keeps_the_last_sample() {
        let mut pcm = vec![0.0; 5 * SECOND + 1];
        let quiet = -3276.0 / 32768.0;
        let loud = -3277.0 / 32768.0;
        for second in 0..=5 {
            pcm[second * SECOND] = quiet;
        }
        pcm[3 * SECOND + 1] = loud;
        let mut expected = pcm.clone();
        for second in [0, 1, 5] {
            expected[second * SECOND] *= 10.0;
        }
        amplify_quiet_seconds(&mut pcm);
        assert_eq!(pcm, expected);
    }

    #[test]
    fn full_scale_neighbors_and_digital_silence_are_unchanged() {
        let mut pcm = vec![0.0; 4 * SECOND];
        pcm[0] = 1.0 / 32768.0;
        pcm[SECOND] = -1.0;
        pcm[2 * SECOND] = 32767.0 / 32768.0;
        let expected = pcm.clone();
        amplify_quiet_seconds(&mut pcm);
        assert_eq!(pcm, expected);
        let mut single = [1.0 / 32768.0];
        amplify_quiet_seconds(&mut single);
        assert_eq!(single, [10.0 / 32768.0]);
    }

    #[test]
    fn equal_totals_can_hide_different_words_and_different_positions() {
        let windows = [
            (0, 4, Kind::ShortSpeech),
            (4, 8, Kind::ShortSpeech),
            (8, 12, Kind::Speech),
            (14, 18, Kind::Noise),
            (18, 20, Kind::Silence),
        ]
        .map(|(start, end, kind)| (kind, start..end));
        let original = [0..2, 5..7, 12..16];
        let boosted = [2..4, 9..11, 15..19];
        let report = by_kind(windows, &original, &boosted);
        let speech = &report[&Kind::Speech];
        assert_eq!(speech.input_samples, 12);
        assert_eq!(speech.original.selected_samples, 4);
        assert_eq!(speech.boosted.selected_samples, 4);
        assert_eq!(speech.union.selected_samples, 8);
        assert_eq!((speech.added_samples, speech.lost_samples), (4, 4));
        assert_eq!(speech.newly_selected_regions, 1);
        assert_eq!(speech.newly_empty_regions, 1);
        let short = &report[&Kind::ShortSpeech];
        assert_eq!(short.regions, 2);
        assert_eq!(short.boosted.empty_regions, 1);
        assert_eq!(short.union.empty_regions, 0);
        assert_eq!(short.union.selected_samples, 6);
        let noise = &report[&Kind::Noise];
        assert_eq!((noise.added_samples, noise.lost_samples), (2, 1));
        assert_eq!(noise.union.selected_samples, 4);
        assert_eq!(report[&Kind::Silence].union.selected_samples, 1);
        assert!(!report.contains_key(&Kind::Music));
        let whole = Selected::within(&original, &boosted, 0, 20);
        assert_eq!((whole.original, whole.boosted, whole.union), (8, 8, 15));
    }

    #[test]
    fn cut_through_many_spans_neither_double_counts_nor_fills_gaps() {
        let original = [0..4, 5..7, 7..10, 13..15];
        let boosted = [0..1, 1..3, 3..5, 6..8, 9..11, 12..14];
        for start in 0..15 {
            for end in start + 1..=16 {
                let selected = Selected::within(&original, &boosted, start, end);
                let expected = (start..end)
                    .filter(|i| original.iter().chain(&boosted).any(|r| r.contains(i)))
                    .count();
                assert_eq!(selected.union, expected);
            }
        }
    }

    #[test]
    fn rejects_missing_or_unknown_region_kinds() {
        let unclassified = Window {
            start: 0,
            end: 3,
            kind: None,
        };
        assert!(labelled(vec![unclassified]).is_err());
        assert!(serde_json::from_str::<Window>(r#"{"start":0,"end":3,"kind":"typo"}"#).is_err());
    }
}
