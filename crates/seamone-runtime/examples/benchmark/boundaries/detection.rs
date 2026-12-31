use super::{RecordingReader, Result, TranscribeError, failed, validate_spans};
use crate::{VAD_DESCRIPTION, benchmark::regions::gain};
use std::{ffi::OsStr, ops::Range, path::Path};

pub(super) type Detector = dyn FnMut(usize, &mut RecordingReader<'_>) -> Result<Vec<Range<usize>>>;

const SHORT_SECONDS: usize = 8;

#[derive(Clone, Copy)]
pub(crate) enum Detection<'a> {
    Full,
    Original(&'a Path),
    GainUnion(&'a Path),
    ShortGainUnion(&'a Path),
}

impl<'a> Detection<'a> {
    pub(crate) fn parse(flag: &OsStr, vad: &'a Path) -> Result<Self> {
        let missing = vad.as_os_str().is_empty();
        if flag == "--boundaries" {
            return Ok(if missing {
                Self::Full
            } else {
                Self::Original(vad)
            });
        }
        let mode = if flag == "--boundaries-union" {
            Self::GainUnion(vad)
        } else if flag == "--boundaries-union-8s" {
            Self::ShortGainUnion(vad)
        } else {
            return Err("unexpected benchmark options".into());
        };
        if missing {
            return Err("set VAD to the pinned Silero model for the gain union".into());
        }
        Ok(mode)
    }

    pub(crate) fn description(self) -> Option<String> {
        match self {
            Self::Full => None,
            Self::Original(_) => Some(VAD_DESCRIPTION.into()),
            Self::GainUnion(_) | Self::ShortGainUnion(_) => {
                let description = format!(
                    "{VAD_DESCRIPTION}, union of original and {}x quiet seconds",
                    gain::GAIN
                );
                Some(if matches!(self, Self::ShortGainUnion(_)) {
                    format!("{description}, {SHORT_SECONDS}s boosted blocks")
                } else {
                    description
                })
            }
        }
    }

    pub(super) fn load(self) -> Result<Option<Box<Detector>>> {
        match self {
            Self::Full => Ok(None),
            Self::Original(path) => Ok(Some(load_detector(path)?)),
            Self::GainUnion(path) => {
                Ok(Some(gain_union(load_detector(path)?, load_detector(path)?)))
            }
            Self::ShortGainUnion(path) => Ok(Some(gain_union(
                load_detector(path)?,
                short_blocks(load_detector(path)?),
            ))),
        }
    }
}

#[cfg(feature = "bench-vad")]
fn load_detector(vad: &Path) -> Result<Box<Detector>> {
    let mut detector = seamone_asr::speech::Detector::load(vad)?;
    Ok(Box::new(move |samples, read| {
        Ok(detector.benchmark_ranges(samples, read)?)
    }))
}

#[cfg(not(feature = "bench-vad"))]
fn load_detector(_: &Path) -> Result<Box<Detector>> {
    Err("enable the bench-vad feature".into())
}

fn read_boosted(
    samples: usize,
    range: Range<usize>,
    read: &mut RecordingReader<'_>,
) -> std::result::Result<Vec<f32>, TranscribeError> {
    if range.is_empty() || range.end > samples {
        return Err(failed("invalid gain input"));
    }
    let second = gain::SECOND;
    let start = (range.start / second).saturating_sub(1) * second;
    let end = (range.end.div_ceil(second) + 1)
        .saturating_mul(second)
        .min(samples);
    let mut context = read(start..end)?;
    if context.len() != end - start {
        return Err(failed("incomplete gain context"));
    }
    gain::amplify_quiet_seconds(&mut context);
    context.copy_within(range.start - start..range.end - start, 0);
    context.truncate(range.len());
    Ok(context)
}

fn merge_overlaps(mut spans: Vec<Range<usize>>) -> Vec<Range<usize>> {
    spans.sort_unstable_by_key(|span| span.start);
    spans.dedup_by(|later, earlier| {
        if later.start > earlier.end {
            return false;
        }
        earlier.end = earlier.end.max(later.end);
        true
    });
    spans
}

pub(super) fn short_blocks(mut detect: Box<Detector>) -> Box<Detector> {
    Box::new(move |samples, read| {
        let mut spans = Vec::new();
        let block = SHORT_SECONDS * gain::SECOND;
        for start in (0..samples).step_by(block) {
            let origin = start.saturating_sub(gain::SECOND);
            let end = start.saturating_add(block + gain::SECOND).min(samples);
            let length = end - origin;
            let local = detect(length, &mut |part| {
                if part.is_empty() || part.end > length {
                    return Err(failed("invalid read in boosted block"));
                }
                read(origin + part.start..origin + part.end)
            })?;
            validate_spans(&local, length)?;
            spans.extend(
                local
                    .into_iter()
                    .map(|part| origin + part.start..origin + part.end),
            );
        }
        Ok(merge_overlaps(spans))
    })
}

pub(super) fn gain_union(mut original: Box<Detector>, mut boosted: Box<Detector>) -> Box<Detector> {
    Box::new(move |samples, read| {
        let mut spans = original(samples, read)?;
        validate_spans(&spans, samples)?;
        let extra = boosted(samples, &mut |range| read_boosted(samples, range, read))?;
        validate_spans(&extra, samples)?;
        spans.extend(extra);
        Ok(merge_overlaps(spans))
    })
}
