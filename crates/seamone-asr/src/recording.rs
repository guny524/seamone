//! Bounded reads and timestamp conversion for one recording.
use crate::{SAMPLE_RATE_HZ, TranscribeError, audio_ms};
use seamone_core::TranscriptSegment;
use std::ops::Range;

/// Maximum number of mono samples requested in one read.
pub const MAX_WINDOW_SAMPLES: usize = 60 * SAMPLE_RATE_HZ as usize;

/// Read a half-open range on the original 16 kHz mono sample clock.
pub type RecordingReader<'a> = dyn FnMut(Range<usize>) -> Result<Vec<f32>, TranscribeError> + 'a;

/// Receive a segment on the recording clock. An error stops further reads and decoding.
pub type SegmentSink<'a> = dyn FnMut(TranscriptSegment) -> Result<(), TranscribeError> + 'a;

pub(super) fn transcribe_ranges<Buffer: AsRef<[f32]>>(
    ranges: impl IntoIterator<Item = Range<usize>>,
    mut read: impl FnMut(Range<usize>) -> Result<Buffer, TranscribeError>,
    mut decode: impl FnMut(&[f32]) -> Result<Vec<TranscriptSegment>, TranscribeError>,
    emit: &mut SegmentSink<'_>,
) -> Result<(), TranscribeError> {
    for range in ranges {
        if range.is_empty() {
            return Err(TranscribeError::InvalidInput("음성이 비어 있다".into()));
        }
        for start in (range.start..range.end).step_by(MAX_WINDOW_SAMPLES) {
            let end = start.saturating_add(MAX_WINDOW_SAMPLES).min(range.end);
            let buffer = read(start..end)?;
            let audio = buffer.as_ref();
            if audio.len() != end - start {
                return Err(TranscribeError::Failed(
                    "녹음의 길이가 바뀌었습니다.".into(),
                ));
            }
            let base = start as u64;
            let offset_ms = base / u64::from(SAMPLE_RATE_HZ / 1_000);
            let duration_ms = audio_ms(audio.len());
            for mut segment in decode(audio)? {
                if segment.start_ms > segment.end_ms {
                    return Err(TranscribeError::Failed(
                        "전사 구간의 시각이 잘못됐습니다.".into(),
                    ));
                }
                segment.start_ms = segment.start_ms.min(duration_ms) + offset_ms;
                segment.end_ms = segment.end_ms.min(duration_ms) + offset_ms;
                if segment.start_ms == segment.end_ms {
                    continue;
                }
                segment.timing = segment.timing.filter(|words| {
                    words.iter().all(|word| {
                        word.range.start < word.range.end && word.range.end <= audio.len() as u64
                    })
                });
                for word in segment.timing.iter_mut().flatten() {
                    word.range.start += base;
                    word.range.end += base;
                }
                emit(segment)?;
            }
        }
    }
    Ok(())
}
