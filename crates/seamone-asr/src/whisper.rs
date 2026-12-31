//! Optional desktop inference. Never downloads weights or enables a local adapter.
mod adapter;
use crate::{
    TranscribeError, Transcriber, check_input,
    speech::{Detector as SpeechDetector, verify_model, verify_model_unless},
};
pub use adapter::OutputAdapter;
use seamone_core::{
    TimedText, TranscriptSegment,
    review::{SAMPLE_RATE, SampleRange},
};
use std::{ops::Range, path::Path};
use unicode_segmentation::UnicodeSegmentation;
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters, WhisperSegment,
};

use crate::SMALL_SHA256;

pub struct WhisperTranscriber {
    context: WhisperContext,
    vad: Option<SpeechDetector>,
    threads: i32,
}

impl WhisperTranscriber {
    /// Identifies the preprocessing actually used for the saved transcript.
    #[must_use]
    pub fn engine_name(&self) -> &'static str {
        if self.vad.is_some() {
            "whisper-rs 0.16 + Silero VAD 5.1.2"
        } else {
            "whisper-rs 0.16"
        }
    }

    /// # Errors
    /// 모델을 읽거나 SHA-256을 검증할 수 없거나 Silero 또는 Whisper 초기화가 실패하면
    /// `ModelUnavailable`을 돌려준다
    pub fn load(path: &Path) -> Result<Self, TranscribeError> {
        verify_model(path, &[SMALL_SHA256])?;
        Self::load_verified(path, 4, load_detector(path)?)
    }

    /// Load the verified weights for training, without a speech detector. The hash is
    /// checked block by block, so that a busy device gets `None` before the model loads.
    /// # Errors
    /// Returns a model error for unreadable, invalid or incompatible weights.
    pub fn load_for_training(
        path: &Path,
        interrupted: impl Fn() -> bool,
    ) -> Result<Option<Self>, TranscribeError> {
        if !verify_model_unless(path, &[SMALL_SHA256], &interrupted)? || interrupted() {
            return Ok(None);
        }
        Self::load_verified(path, 1, None).map(Some)
    }

    /// The benchmark times explicit speech selection and must never apply a second detector.
    /// # Errors
    /// Fails if the pinned Whisper small weights cannot be verified or loaded.
    #[cfg(feature = "bench-whisper")]
    pub fn load_for_benchmark(
        path: &Path,
        threads: std::num::NonZeroU8,
    ) -> Result<Self, TranscribeError> {
        verify_model(path, &[SMALL_SHA256])?;
        Self::load_verified(path, i32::from(threads.get()), None)
    }

    /// Return the Korean decoder output before clipping, or `None` for a short window.
    /// An empty list inside `Some` means the decoder was called and returned no lines.
    /// # Errors
    /// Rejects a second detector, an oversized window, invalid PCM or decoding failure.
    #[cfg(feature = "bench-whisper")]
    pub fn benchmark_window(
        &self,
        audio: &[f32],
    ) -> Result<Option<Vec<TranscriptSegment>>, TranscribeError> {
        decode_benchmark_window(audio, self.vad.is_some(), |pcm, language| {
            self.decode(pcm, language)
        })
    }

    fn load_verified(
        path: &Path,
        threads: i32,
        vad: Option<SpeechDetector>,
    ) -> Result<Self, TranscribeError> {
        static LOGGING: std::sync::Once = std::sync::Once::new();
        LOGGING.call_once(whisper_rs::install_logging_hooks);
        let mut params = WhisperContextParameters::default();
        params.use_gpu(false).dtw_parameters(DtwParameters {
            mode: DtwMode::ModelPreset {
                model_preset: DtwModelPreset::Small,
            },
            ..DtwParameters::default()
        });
        let context = WhisperContext::new_with_params(path, params)
            .map_err(|e| TranscribeError::ModelUnavailable(e.to_string()))?;
        Ok(Self {
            context,
            vad,
            threads,
        })
    }
}

#[cfg(bundled_silero)]
const BUNDLED_SILERO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/silero_vad.onnx"));

#[cfg(bundled_silero)]
fn load_detector(_: &Path) -> Result<Option<SpeechDetector>, TranscribeError> {
    use std::io::Write;
    let unavailable = |error: std::io::Error| TranscribeError::ModelUnavailable(error.to_string());
    let mut model = tempfile::NamedTempFile::new().map_err(unavailable)?;
    model.write_all(BUNDLED_SILERO).map_err(unavailable)?;
    model.flush().map_err(unavailable)?;
    SpeechDetector::load(model.path()).map(Some)
}

#[cfg(not(bundled_silero))]
fn load_detector(whisper: &Path) -> Result<Option<SpeechDetector>, TranscribeError> {
    let local = whisper.with_file_name(crate::speech::VAD_FILE);
    match local.symlink_metadata() {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(TranscribeError::ModelUnavailable(error.to_string())),
        Ok(_) => SpeechDetector::load(&local).map(Some),
    }
}

impl Transcriber for WhisperTranscriber {
    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
    ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
        check_input(audio, language)?;
        let mut result = Vec::new();
        self.transcribe_source(
            audio.len(),
            language,
            |range| Ok(&audio[range]),
            &mut |segment| {
                result.push(segment);
                Ok(())
            },
        )?;
        Ok(result)
    }

    fn transcribe_recording(
        &mut self,
        samples: usize,
        language: Option<&str>,
        read: &mut crate::RecordingReader<'_>,
        emit: &mut crate::SegmentSink<'_>,
    ) -> Result<(), TranscribeError> {
        self.transcribe_source(samples, language, read, emit)
    }

    fn detect_language(
        &mut self,
        samples: usize,
        read: &mut crate::RecordingReader<'_>,
    ) -> Result<Option<String>, TranscribeError> {
        let ranges = speech_candidates(self.vad.as_mut(), samples, &mut *read)?;
        first_speech(ranges, read)?
            .map(|speech| self.detect(&speech))
            .transpose()
    }
}

/// 발화 감지기가 고른 구간, 감지기가 없으면 녹음 전체를 말소리 후보로 돌려준다.
fn speech_candidates<Buffer: AsRef<[f32]>>(
    vad: Option<&mut SpeechDetector>,
    samples: usize,
    read: impl FnMut(Range<usize>) -> Result<Buffer, TranscribeError>,
) -> Result<Vec<Range<usize>>, TranscribeError> {
    match vad {
        Some(vad) => vad.ranges_from(samples, read),
        None => Ok(std::iter::once(0..samples).collect()),
    }
}

/// 원본 PCM16의 한 단계, 이보다 큰 표본이 하나도 없으면 무음이다.
const SILENCE_PEAK: f32 = 1.0 / 32_768.0;

/// 말소리 후보에서 무음이 아닌 첫 표본을 찾아 그 표본부터 최대 한 창을 이어서 모은다. 끝까지 무음이거나 모은 소리가 Whisper가 처리할 수 있는 길이보다 짧으면 `None`이다.
fn first_speech(
    ranges: Vec<Range<usize>>,
    read: &mut crate::RecordingReader<'_>,
) -> Result<Option<Vec<f32>>, TranscribeError> {
    let mut speech = Vec::new();
    for range in ranges {
        let mut start = range.start;
        loop {
            let room = crate::MAX_WINDOW_SAMPLES.saturating_sub(speech.len());
            if room == 0 {
                return Ok(Some(speech));
            }
            let end = range.end.min(start.saturating_add(room));
            let part = read(start..end)?;
            check_input(&part, None)?;
            if part.len() != end - start {
                return Err(TranscribeError::Failed(
                    "녹음의 길이가 바뀌었습니다.".into(),
                ));
            }
            let onset = if speech.is_empty() {
                part.iter().position(|sample| sample.abs() > SILENCE_PEAK)
            } else {
                Some(0)
            };
            if let Some(onset) = onset {
                speech.extend_from_slice(&part[onset..]);
            }
            start = end;
            if start >= range.end {
                break;
            }
        }
    }
    Ok((speech.len() >= MIN_WINDOW_SAMPLES).then_some(speech))
}

fn decode_window(
    chunk: &[f32],
    language: Option<&str>,
    decode: impl FnOnce(&[f32]) -> Result<Vec<TranscriptSegment>, TranscribeError>,
) -> Result<Vec<TranscriptSegment>, TranscribeError> {
    check_input(chunk, language)?;
    if chunk.len() < MIN_WINDOW_SAMPLES {
        return Ok(Vec::new());
    }
    decode(chunk)
}

const FFT_SAMPLES: usize = 400;
const HOP_SAMPLES: usize = 160;
const MIN_MEL_FRAMES: usize = 10;
const MIN_WINDOW_SAMPLES: usize = FFT_SAMPLES / 2 + (MIN_MEL_FRAMES - 1) * HOP_SAMPLES;

#[cfg(any(feature = "bench-whisper", test))]
fn decode_benchmark_window(
    audio: &[f32],
    has_detector: bool,
    decode: impl FnOnce(&[f32], Option<&str>) -> Result<Vec<TranscriptSegment>, TranscribeError>,
) -> Result<Option<Vec<TranscriptSegment>>, TranscribeError> {
    if has_detector || audio.len() > crate::MAX_WINDOW_SAMPLES {
        return Err(TranscribeError::InvalidInput(
            "벤치마크에서 선택한 한 구간의 음성이 필요합니다.".into(),
        ));
    }
    let language = Some("ko");
    let mut called = false;
    let lines = decode_window(audio, language, |pcm| {
        called = true;
        decode(pcm, language)
    })?;
    Ok(called.then_some(lines))
}

impl WhisperTranscriber {
    fn transcribe_source<Buffer: AsRef<[f32]>>(
        &mut self,
        samples: usize,
        language: Option<&str>,
        mut read: impl FnMut(Range<usize>) -> Result<Buffer, TranscribeError>,
        emit: &mut crate::SegmentSink<'_>,
    ) -> Result<(), TranscribeError> {
        if language.is_some_and(|l| l.is_empty() || whisper_rs::get_lang_id(l).is_none()) {
            return Err(TranscribeError::InvalidInput(
                "지원하지 않는 언어 코드입니다.".into(),
            ));
        }
        let ranges = speech_candidates(self.vad.as_mut(), samples, &mut read)?;
        crate::recording::transcribe_ranges(
            ranges,
            read,
            |chunk| decode_window(chunk, language, |audio| self.decode(audio, language)),
            emit,
        )
    }

    fn detect(&self, audio: &[f32]) -> Result<String, TranscribeError> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(None);
        params.set_detect_language(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_print_special(false);
        params.set_n_threads(self.threads);
        let mut state = self
            .context
            .create_state()
            .map_err(|e| TranscribeError::Failed(e.to_string()))?;
        state
            .full(params, audio)
            .map_err(|e| TranscribeError::Failed(e.to_string()))?;
        whisper_rs::get_lang_str(state.full_lang_id_from_state())
            .map(str::to_owned)
            .ok_or_else(|| TranscribeError::Failed("감지한 언어를 읽지 못했습니다.".into()))
    }

    fn decode(
        &self,
        audio: &[f32],
        language: Option<&str>,
    ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(language);
        params.set_translate(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_print_special(false);
        params.set_n_threads(self.threads);
        let mut state = self
            .context
            .create_state()
            .map_err(|e| TranscribeError::Failed(e.to_string()))?;
        state
            .full(params, audio)
            .map_err(|e| TranscribeError::Failed(e.to_string()))?;
        let mut result = Vec::new();
        for i in 0..state.full_n_segments() {
            let segment = state
                .get_segment(i)
                .ok_or_else(|| TranscribeError::Failed("받아쓰기 조각이 없습니다.".into()))?;
            let start = u64::try_from(segment.start_timestamp())
                .map_err(|e| TranscribeError::Failed(e.to_string()))?
                .checked_mul(10)
                .ok_or_else(|| TranscribeError::Failed("시작 시각이 너무 큽니다.".into()))?;
            let end = u64::try_from(segment.end_timestamp())
                .map_err(|e| TranscribeError::Failed(e.to_string()))?
                .checked_mul(10)
                .ok_or_else(|| TranscribeError::Failed("끝 시각이 너무 큽니다.".into()))?;
            let raw = segment
                .to_str()
                .map_err(|e| TranscribeError::Failed(e.to_string()))?;
            if !raw.trim().is_empty() {
                let mut line = TranscriptSegment::new(start, end, raw.trim());
                let bounds = SampleRange::from_millis(start, end, audio.len() as u64).ok();
                line.timing = bounds.and_then(|range| {
                    aligned_segment(&segment, raw, range, self.context.token_eot())
                });
                result.push(line);
            }
        }
        Ok(result)
    }
}

fn aligned_segment(
    segment: &WhisperSegment<'_>,
    raw: &str,
    range: SampleRange,
    eot: i32,
) -> Option<Vec<TimedText>> {
    let mut tokens = Vec::new();
    for index in 0..segment.n_tokens() {
        let token = segment.get_token(index)?;
        if token.token_id() < eot {
            tokens.push((token.to_bytes().ok()?, token.token_data().t_dtw));
        }
    }
    align_tokens(raw, range, &tokens)
}

fn align_tokens(raw: &str, line: SampleRange, tokens: &[(&[u8], i64)]) -> Option<Vec<TimedText>> {
    let text = raw.trim();
    let first = raw.len() - raw.trim_start().len();
    let end = first + text.len();
    let mut boundaries = text
        .grapheme_indices(true)
        .map(|(byte, _)| first + byte)
        .peekable();
    let mut offset = 0;
    let mut starts = Vec::new();
    let mut previous = line.start;
    for &(bytes, tick) in tokens {
        let next = offset + bytes.len();
        if raw.as_bytes().get(offset..next)? != bytes {
            return None;
        }
        if next > first && offset < end && next > offset {
            // whisper.cpp stores DTW anchors in 10 ms ticks on the original audio axis.
            let sample = u64::try_from(tick).ok()?.checked_mul(SAMPLE_RATE / 100)?;
            if sample < previous || sample >= line.end {
                return None;
            }
            previous = sample;

            let clipped_start = offset.max(first);
            while boundaries
                .peek()
                .is_some_and(|&boundary| boundary < clipped_start)
            {
                boundaries.next();
            }
            if boundaries.next_if_eq(&clipped_start).is_some()
                && starts.last().is_none_or(|&(_, time)| time < sample)
            {
                starts.push((clipped_start, sample));
            }
        }
        offset = next;
    }
    if offset != raw.len() || starts.first()?.0 != first {
        return None;
    }
    starts.push((end, line.end));
    Some(
        starts
            .windows(2)
            .map(|pair| {
                let [(start, from), (end, to)] = [pair[0], pair[1]];
                TimedText {
                    range: SampleRange {
                        start: from,
                        end: to,
                    },
                    text: raw[start..end].into(),
                }
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::transcribe_ranges;
    use crate::speech::VAD_FILE;

    #[test]
    fn short_windows_skip_whisper_only_after_input_validation() {
        for language in [None, Some("ko")] {
            let audio = vec![0.25; 1640];
            for size in [1, 40, 41, 200, 201, 1600, 1639] {
                let lines = decode_window(&audio[..size], language, |_| unreachable!()).unwrap();
                assert_eq!(lines, []);
            }
            for invalid in [&[][..], &[f32::NAN], &[1.01], &[-1.01]] {
                assert!(matches!(
                    decode_window(invalid, language, |_| unreachable!()),
                    Err(TranscribeError::InvalidInput(_))
                ));
            }
            let result = decode_window(&audio, language, |samples| {
                assert_eq!(samples.len(), 1640);
                Err(TranscribeError::Failed("decoder".into()))
            });
            assert!(matches!(result, Err(TranscribeError::Failed(_))));
        }
    }

    #[test]
    fn language_detection_skips_silence_and_reads_only_the_first_minute_of_speech() {
        let silent = first_speech(Vec::new(), &mut |_| unreachable!()).unwrap();
        assert_eq!(silent, None);
        let mut reads = Vec::new();
        let mut collect = |ranges: Vec<Range<usize>>| {
            reads.clear();
            let speech = first_speech(ranges, &mut |range| {
                reads.push(range.clone());
                Ok(vec![0.001; range.len()])
            })
            .unwrap();
            (speech.map(|speech| speech.len()), reads.clone())
        };
        let short = vec![160..1_000, 32_000..32_799];
        assert_eq!(collect(short.clone()), (None, short));
        let enough = vec![160..1_000, 32_000..32_800];
        assert_eq!(collect(enough.clone()), (Some(1640), enough));
        let minute = crate::MAX_WINDOW_SAMPLES;
        assert_eq!(
            collect(vec![
                0..16_000,
                32_000..32_000 + minute,
                2 * minute..3 * minute
            ]),
            (Some(minute), vec![0..16_000, 32_000..16_000 + minute])
        );
    }

    #[test]
    fn first_speech_rejects_out_of_range_samples_without_a_detector() {
        let mut audio = vec![0.1; MIN_WINDOW_SAMPLES];
        audio[7] = 1.01;
        assert!(matches!(
            first_speech(std::iter::once(0..audio.len()).collect(), &mut |range| Ok(
                audio[range].to_vec()
            )),
            Err(TranscribeError::InvalidInput(_))
        ));
        audio[7] = -1.0;
        audio[8] = 1.0;
        assert_eq!(
            first_speech(std::iter::once(0..audio.len()).collect(), &mut |range| Ok(
                audio[range].to_vec()
            )),
            Ok(Some(audio.clone()))
        );
    }

    #[test]
    fn without_a_detector_silence_never_reaches_language_detection() {
        const MINUTE: usize = crate::MAX_WINDOW_SAMPLES;
        let detected = |audio: &[f32]| {
            let mut reads = Vec::new();
            let mut read = |range: Range<usize>| {
                reads.push(range.clone());
                Ok(audio[range].to_vec())
            };
            let ranges = speech_candidates(None, audio.len(), &mut read).unwrap();
            let speech = first_speech(ranges, &mut read);
            (speech, reads)
        };
        let step = 1.0 / 32_768.0;
        for quiet in [0.0, -0.0, step, -step] {
            assert_eq!(
                detected(&vec![quiet; 16_000]),
                (Ok(None), std::iter::once(0..16_000).collect())
            );
        }
        for sound in [2.0 * step, -2.0 * step] {
            let onset = 16_000 - MIN_WINDOW_SAMPLES;
            let mut audio = vec![0.0; 16_000];
            audio[onset] = sound;
            assert_eq!(detected(&audio).0, Ok(Some(audio[onset..].to_vec())));
            audio[onset] = step;
            audio[onset + 1] = sound;
            assert_eq!(detected(&audio).0, Ok(None));
        }
        assert_eq!(
            detected(&vec![0.0; 2 * MINUTE + 1]),
            (
                Ok(None),
                vec![0..MINUTE, MINUTE..2 * MINUTE, 2 * MINUTE..2 * MINUTE + 1]
            )
        );
        let mut late = vec![0.0; MINUTE];
        late.resize(MINUTE + 16_000, 0.25);
        assert_eq!(
            detected(&late),
            (
                Ok(Some(vec![0.25; 16_000])),
                vec![0..MINUTE, MINUTE..MINUTE + 16_000]
            )
        );
        assert!(matches!(
            detected(&[]).0,
            Err(TranscribeError::InvalidInput(_))
        ));
    }

    #[test]
    fn language_detection_input_starts_at_the_first_sound_and_stays_contiguous() {
        const MINUTE: usize = crate::MAX_WINDOW_SAMPLES;
        const SECOND: usize = crate::SAMPLE_RATE_HZ as usize;
        let speech = |samples: usize| {
            (0..samples).map(|index| {
                if index % 5 == 3 {
                    0.0
                } else {
                    [0.25, -0.5, 0.125][index % 3]
                }
            })
        };
        for (silence, spoken, reads) in [
            (
                MINUTE - SECOND / 100,
                SECOND,
                vec![0..MINUTE, MINUTE..MINUTE + SECOND - SECOND / 100],
            ),
            (
                45 * SECOND,
                2 * MINUTE,
                vec![0..MINUTE, MINUTE..MINUTE + 45 * SECOND],
            ),
        ] {
            let mut audio = vec![0.0; silence];
            audio.extend(speech(spoken));
            let mut requested = Vec::new();
            let heard = first_speech(std::iter::once(0..audio.len()).collect(), &mut |range| {
                requested.push(range.clone());
                Ok(audio[range].to_vec())
            })
            .unwrap()
            .expect("speech after silence");
            assert_eq!(heard.len(), spoken.min(MINUTE));
            assert_eq!(heard, audio[silence..silence + heard.len()]);
            assert_eq!(requested, reads);
        }
    }

    #[test]
    fn a_pause_after_the_first_sound_is_read_in_bounded_steps() {
        const MINUTE: usize = crate::MAX_WINDOW_SAMPLES;
        let mut audio = vec![0.0; 3 * MINUTE];
        audio[1] = 0.25;
        let mut requested = Vec::new();
        let heard = first_speech(std::iter::once(0..audio.len()).collect(), &mut |range| {
            requested.push(range.clone());
            Ok(audio[range].to_vec())
        })
        .unwrap()
        .expect("sound before the pause");
        assert_eq!(heard, audio[1..=MINUTE]);
        assert_eq!(requested, [0..MINUTE, MINUTE..MINUTE + 1]);
    }

    #[test]
    fn language_detection_stops_on_a_read_error_or_a_changed_recording() {
        let ranges = || vec![0..1640, 3200..4800];
        let failed = TranscribeError::Failed("원본 읽기 실패".into());
        assert_eq!(
            first_speech(ranges(), &mut |_| Err(failed.clone())),
            Err(failed)
        );
        assert!(matches!(
            first_speech(ranges(), &mut |_| Ok(vec![0.1; 1639])),
            Err(TranscribeError::Failed(message)) if message.contains("길이")
        ));
        for invalid in [vec![], vec![f32::NAN; 1640]] {
            assert!(matches!(
                first_speech(ranges(), &mut |_| Ok(invalid.clone())),
                Err(TranscribeError::InvalidInput(_))
            ));
        }
    }

    #[test]
    fn benchmark_accepts_only_one_preselected_window_and_preserves_raw_times() {
        let audio = vec![0.25; crate::MAX_WINDOW_SAMPLES + 1];
        let valid = &audio[..crate::MAX_WINDOW_SAMPLES];
        for (pcm, has_detector) in [(valid, true), (audio.as_slice(), false)] {
            assert!(matches!(
                decode_benchmark_window(pcm, has_detector, |_, _| unreachable!()),
                Err(TranscribeError::InvalidInput(_))
            ));
        }
        for size in [17, 1639] {
            let short =
                decode_benchmark_window(&audio[..size], false, |_, _| unreachable!()).unwrap();
            assert_eq!(short, None);
        }
        let empty = decode_benchmark_window(&audio[..1640], false, |_, _| Ok(Vec::new())).unwrap();
        assert_eq!(empty, Some(Vec::new()));
        let failed = decode_benchmark_window(&audio[..1640], false, |_, _| {
            Err(TranscribeError::Failed("decoder".into()))
        });
        assert!(matches!(failed, Err(TranscribeError::Failed(_))));
        let expected = vec![TranscriptSegment::new(10, 60_001, "끝")];
        let decoded = decode_benchmark_window(valid, false, |pcm, language| {
            assert_eq!(language, Some("ko"));
            assert_eq!(pcm.len(), crate::MAX_WINDOW_SAMPLES);
            Ok(expected.clone())
        })
        .unwrap();
        assert_eq!(decoded, Some(expected));
    }

    #[test]
    fn a_one_sample_tail_keeps_the_previous_window_on_the_recording_clock() {
        let start = 16_000;
        let range = start..start + crate::MAX_WINDOW_SAMPLES + 1;
        let mut lines = Vec::new();
        transcribe_ranges(
            std::iter::once(range),
            |part| Ok(vec![0.25; part.len()]),
            |chunk| {
                decode_window(chunk, None, |samples| {
                    assert_eq!(samples.len(), crate::MAX_WINDOW_SAMPLES);
                    Ok(vec![TranscriptSegment::new(0, 500, "앞 문장")])
                })
            },
            &mut |line| {
                lines.push(line);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "앞 문장");
        assert_eq!((lines[0].start_ms, lines[0].end_ms), (1000, 1500));
    }

    #[cfg(bundled_silero)]
    #[test]
    fn bundled_detector_ignores_files_beside_whisper() {
        let folder = tempfile::tempdir().unwrap();
        let model = folder.path().join("ggml-small.bin");
        let sidecar = folder.path().join(VAD_FILE);
        let check = || {
            let mut detector = load_detector(&model).unwrap().expect("bundled Silero");
            assert_eq!(
                detector.ranges(&[0.0; 4096]).unwrap(),
                [] as [Range<usize>; 0]
            );
        };
        check();
        std::fs::write(&sidecar, b"wrong weights").unwrap();
        check();
        std::fs::write(&sidecar, BUNDLED_SILERO).unwrap();
        check();
    }

    #[cfg(not(bundled_silero))]
    #[test]
    fn unbundled_detector_distinguishes_missing_and_invalid_sidecars() {
        let folder = tempfile::tempdir().unwrap();
        let model = folder.path().join("ggml-small.bin");
        assert!(load_detector(&model).unwrap().is_none());
        std::fs::write(folder.path().join(VAD_FILE), b"wrong weights").unwrap();
        assert!(matches!(
            load_detector(&model),
            Err(TranscribeError::ModelUnavailable(_))
        ));
    }

    #[cfg(all(unix, not(bundled_silero)))]
    #[test]
    fn unbundled_detector_rejects_a_dangling_sidecar_link() {
        let folder = tempfile::tempdir().unwrap();
        let model = folder.path().join("ggml-small.bin");
        std::os::unix::fs::symlink("missing.onnx", folder.path().join(VAD_FILE)).unwrap();
        assert!(matches!(
            load_detector(&model),
            Err(TranscribeError::ModelUnavailable(_))
        ));
    }

    fn detector_for_requested_build() -> SpeechDetector {
        let bundled = std::env::var_os("SEAMONE_BUNDLE_SILERO").is_some();
        assert_eq!(cfg!(bundled_silero), bundled);
        let folder = tempfile::tempdir().unwrap();
        let model = folder.path().join("ggml-small.bin");
        if !bundled {
            std::fs::copy(
                std::env::var_os("SEAMONE_VAD").unwrap(),
                folder.path().join(VAD_FILE),
            )
            .unwrap();
        }
        load_detector(&model).unwrap().expect("verified Silero")
    }

    #[test]
    #[ignore = "requires the pinned Silero model and public 16 kHz mono speech"]
    fn detector_finds_public_speech_in_the_requested_build() {
        let clip = sherpa_onnx::Wave::read(&std::env::var("SEAMONE_SPEECH_WAV").unwrap()).unwrap();
        let mut detector = detector_for_requested_build();
        assert_ne!(
            detector.ranges(clip.samples()).unwrap(),
            [] as [Range<usize>; 0]
        );
    }

    fn pinned_jfk() -> sherpa_onnx::Wave {
        let path = std::env::var("SEAMONE_JFK_WAV")
            .or_else(|_| std::env::var("SEAMONE_SPEECH_WAV"))
            .unwrap();
        verify_model(
            Path::new(&path),
            &["59dfb9a4acb36fe2a2affc14bacbee2920ff435cb13cc314a08c13f66ba7860e"],
        )
        .expect("expected whisper.cpp v1.8.3 jfk.wav");
        sherpa_onnx::Wave::read(&path).unwrap()
    }

    #[test]
    fn every_selectable_language_is_a_whisper_small_language_in_whisper_order() {
        for (id, known) in seamone_core::speech::LANGUAGES.iter().enumerate() {
            assert_eq!(
                whisper_rs::get_lang_id(known.code()).map(i64::from),
                i64::try_from(id).ok(),
                "{}",
                known.code()
            );
        }
        assert_eq!(
            usize::try_from(whisper_rs::get_lang_max_id()).ok(),
            Some(seamone_core::speech::LANGUAGES.len()),
            "only yue follows the Whisper small languages"
        );
    }

    #[test]
    #[ignore = "requires the pinned Whisper small model and a public Korean 16 kHz mono WAV"]
    fn small_model_detects_korean_from_public_korean_speech() {
        let model = std::env::var("SEAMONE_WHISPER_MODEL").unwrap();
        let clip = sherpa_onnx::Wave::read(&std::env::var("SEAMONE_TEST_WAV").unwrap()).unwrap();
        let mut engine = WhisperTranscriber::load(Path::new(&model)).unwrap();
        let samples = clip.samples().to_vec();
        let detected = engine
            .detect_language(samples.len(), &mut |range| Ok(samples[range].to_vec()))
            .unwrap();
        assert_eq!(detected.as_deref(), Some("ko"));
    }

    #[test]
    #[ignore = "requires the pinned Whisper small model and whisper.cpp v1.8.3 jfk.wav"]
    fn small_model_detects_english_once_from_the_first_speech() {
        let clip = pinned_jfk();
        let model = std::env::var("SEAMONE_WHISPER_MODEL").unwrap();
        let mut engine = WhisperTranscriber::load(Path::new(&model)).unwrap();
        let samples = clip.samples().to_vec();
        let detected = engine
            .detect_language(samples.len(), &mut |range| Ok(samples[range].to_vec()))
            .unwrap();
        assert_eq!(detected.as_deref(), Some("en"));
    }

    #[test]
    #[ignore = "requires the pinned Silero model and whisper.cpp v1.8.3 jfk.wav"]
    fn detector_keeps_quiet_speech_block_crossings_and_file_end() {
        let clip = pinned_jfk();
        let mut detector = detector_for_requested_build();
        let mut seed = 17_u32;
        let mut audio: Vec<_> = (0..16_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let [a, b, _, _] = seed.to_be_bytes();
                f32::from(i16::from_be_bytes([a, b])) / 1_048_576.0
            })
            .collect();
        assert_eq!(detector.ranges(&audio).unwrap(), [] as [Range<usize>; 0]);
        let boundary = 20 * 16_000;
        let crossing = boundary - 4_000..boundary + 4_000;
        audio.resize(crossing.start, 0.0);
        audio.extend(clip.samples()[51_200..59_200].iter().map(|s| s * 0.1));
        let last_start = 22 * 16_000 + 17;
        audio.resize(last_start, 0.0);
        audio.extend_from_slice(&clip.samples()[12_800..20_800]);

        let spans = detector.ranges(&audio).unwrap();
        assert_eq!(spans.len(), 2, "{spans:?}");
        assert!(spans[0].start <= crossing.start, "{spans:?}");
        assert!(spans[0].end >= crossing.end, "{spans:?}");
        assert!(spans[0].end < spans[1].start);
        assert!(spans[1].start <= last_start);
        assert_eq!(spans[1].end, audio.len());
        assert_original_timeline(&audio, &spans);
    }

    #[test]
    #[ignore = "requires the pinned Silero model and whisper.cpp v1.8.3 jfk.wav"]
    fn detector_reads_bounded_context_across_the_minute_and_keeps_one_utterance() {
        let clip = pinned_jfk();
        let mut detector = detector_for_requested_build();
        let mut audio = vec![0.0; 61 * 16_000];
        let minute = 60 * 16_000;
        let crossing = minute - 4_000..minute + 4_000;
        audio[crossing.clone()].copy_from_slice(&clip.samples()[51_200..59_200]);
        let expected = detector.ranges(&audio).unwrap();
        let mut reads = Vec::new();
        let spans = detector
            .ranges_from(audio.len(), |range| {
                reads.push(range.clone());
                Ok(audio[range].to_vec())
            })
            .unwrap();
        assert_eq!(reads.len(), 4);
        assert!(reads.iter().all(|range| range.len() <= 22 * 16_000));
        assert!(reads[2].end > minute && reads[3].start < minute);
        assert_eq!(spans, expected);
        assert_eq!(spans.len(), 1);
        assert!(spans[0].start <= crossing.start && spans[0].end >= crossing.end);
        assert_original_timeline(&audio, &spans);
    }

    fn assert_original_timeline(audio: &[f32], spans: &[Range<usize>]) {
        let mut expected = spans.iter();
        let mut lines = Vec::new();
        transcribe_ranges(
            spans.iter().cloned(),
            |r| Ok(&audio[r]),
            |chunk| {
                assert_eq!(chunk, &audio[expected.next().unwrap().clone()]);
                let mut line = TranscriptSegment::new(10, crate::audio_ms(chunk.len()), "test");
                line.timing = Some(vec![TimedText {
                    range: SampleRange {
                        start: 160,
                        end: u64::try_from(chunk.len()).unwrap(),
                    },
                    text: line.text.clone(),
                }]);
                Ok(vec![line])
            },
            &mut |line| {
                lines.push(line);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(lines.len(), spans.len());
        for (line, span) in lines.iter().zip(spans) {
            let range = SampleRange::from_millis(
                line.start_ms,
                line.end_ms,
                u64::try_from(audio.len()).unwrap(),
            )
            .unwrap();
            assert_eq!(range.start, u64::try_from(span.start).unwrap() + 160);
            assert_eq!(range.end, u64::try_from(span.end).unwrap());
            let timing = line.timing.as_ref().unwrap();
            assert_eq!(timing[0].range, range);
            assert!(seamone_core::valid_alignment(timing, &line.text, range));
        }
    }

    #[test]
    fn skipped_silence_preserves_segment_and_word_times() {
        let ranges = vec![16_000..24_000, 32_000..40_000];
        let audio = vec![0.0; 48_000];
        let mut result = Vec::new();
        transcribe_ranges(
            ranges,
            |r| Ok(&audio[r]),
            |chunk| {
                assert_eq!(chunk.len(), 8_000);
                let mut line = TranscriptSegment::new(10, 200, "네");
                line.timing = Some(vec![TimedText {
                    range: SampleRange {
                        start: 160,
                        end: 3200,
                    },
                    text: "네".into(),
                }]);
                Ok(vec![line])
            },
            &mut |line| {
                result.push(line);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            result
                .iter()
                .map(|s| (s.start_ms, s.end_ms))
                .collect::<Vec<_>>(),
            [(1010, 1200), (2010, 2200)]
        );
        assert_eq!(
            result[1].timing.as_ref().unwrap()[0].range,
            SampleRange {
                start: 32_160,
                end: 35_200
            }
        );
        transcribe_ranges(
            Vec::new(),
            |r| Ok(&audio[r]),
            |_| panic!("silence reached ASR"),
            &mut |_| panic!("silence produced a segment"),
        )
        .unwrap();
    }

    #[test]
    fn model_anchors_keep_utf8_fragments_graphemes_and_multi_character_tokens_together() {
        let tokens: &[(&[u8], i64)] = &[
            (&[b' ', 0xea], 10),
            (&[0xb0, 0x80], 11),
            (b"e", 33),
            ("\u{301}".as_bytes(), 34),
            (" 나다".as_bytes(), 59),
            (b"!", 59),
        ];
        let line = SampleRange {
            start: 1_600,
            end: 16_000,
        };
        let timing = align_tokens(" 가e\u{301} 나다!", line, tokens).unwrap();
        assert_eq!(
            timing
                .iter()
                .map(|s| (s.text.as_str(), s.range.start))
                .collect::<Vec<_>>(),
            [("가", 1_600), ("e\u{301}", 5_280), (" 나다!", 9_440)]
        );
        assert_eq!(timing.last().unwrap().range.end, line.end);
        assert!(align_tokens(" 가e\u{301} 다나!", line, tokens).is_none());
        let mut backwards = tokens.to_vec();
        backwards[4].1 = 12;
        assert!(align_tokens(" 가e\u{301} 나다!", line, &backwards).is_none());
    }
}
