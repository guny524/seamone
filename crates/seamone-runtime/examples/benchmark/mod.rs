pub(super) mod boundaries;
pub(super) mod corpus;
pub(super) mod regions;

use super::{Result, Selector};
use seamone_asr::{Transcriber, speed};
use serde::Serialize;
use std::{
    ops::Range,
    time::{Duration, Instant},
};

const FULL_SET_BUDGET: Duration = Duration::from_mins(15);
const SHORT_SET: usize = 5;
type Selection = Vec<Vec<Range<usize>>>;

#[derive(Serialize)]
pub(super) struct Measurement {
    requested_clips: usize,
    measured_clips: usize,
    input_samples: usize,
    selected_samples: usize,
    selected_ranges: Selection,
    audio_secs: f64,
    selected_secs: f64,
    processing_secs: [f64; 3],
    median_secs: f64,
    speed_x: f64,
    rtf: f64,
}

fn validate_spans(spans: &[Range<usize>], length: usize) -> Result<()> {
    let mut previous = 0;
    for span in spans {
        if span.is_empty() || span.start < previous || span.end > length {
            return Err("invalid speech ranges".into());
        }
        previous = span.end;
    }
    Ok(())
}

fn transcribe(
    clips: &[Vec<f32>],
    engine: &mut dyn Transcriber,
    select: &mut Selector,
    mut expired: impl FnMut() -> bool,
) -> Result<Option<Selection>> {
    let mut selected = Vec::with_capacity(clips.len());
    for clip in clips {
        let ranges = select(clip)?;
        validate_spans(&ranges, clip.len())?;
        for span in &ranges {
            let segments = engine.transcribe(&clip[span.clone()], Some("ko"))?;
            std::hint::black_box(segments);
        }
        if expired() {
            return Ok(None);
        }
        selected.push(ranges);
    }
    Ok(Some(selected))
}

pub(super) fn measure(
    clips: &[Vec<f32>],
    engine: &mut dyn Transcriber,
    select: &mut Selector,
    now: impl FnMut() -> Instant,
) -> Result<Measurement> {
    let started = Instant::now();
    measure_with_budget(clips, engine, select, now, || started.elapsed())
}

fn measure_with_budget(
    clips: &[Vec<f32>],
    engine: &mut dyn Transcriber,
    select: &mut Selector,
    mut now: impl FnMut() -> Instant,
    mut elapsed: impl FnMut() -> Duration,
) -> Result<Measurement> {
    if clips.is_empty() || clips.iter().any(Vec::is_empty) {
        return Err("empty benchmark input".into());
    }
    let mut active = clips;
    let (selected_ranges, processing_secs) = 'attempt: loop {
        let mut run = || {
            transcribe(active, engine, select, || {
                active.len() > SHORT_SET && elapsed() > FULL_SET_BUDGET
            })
        };
        let Some(warmup) = run()? else {
            active = &clips[..SHORT_SET];
            continue;
        };
        let mut times = [0.0; 3];
        for seconds in &mut times {
            let start = now();
            let Some(ranges) = run()? else {
                active = &clips[..SHORT_SET];
                continue 'attempt;
            };
            *seconds = now().duration_since(start).as_secs_f64();
            if *seconds <= 0.0 || ranges != warmup {
                return Err("invalid duration or inconsistent speech selection".into());
            }
        }
        break (warmup, times);
    };
    let input_samples = active.iter().map(Vec::len).sum();
    let selected_samples = selected_ranges.iter().flatten().map(Range::len).sum();
    let audio_secs = speed::audio_secs(input_samples);
    let median_secs = speed::median(&processing_secs).ok_or("invalid times")?;
    Ok(Measurement {
        requested_clips: clips.len(),
        measured_clips: active.len(),
        input_samples,
        selected_samples,
        selected_ranges,
        audio_secs,
        selected_secs: speed::audio_secs(selected_samples),
        processing_secs,
        median_secs,
        speed_x: speed::realtime_factor(audio_secs, median_secs).ok_or("invalid speed")?,
        rtf: median_secs / audio_secs,
    })
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(super) fn peak_rss_bytes() -> Option<u64> {
    use nix::sys::resource::{UsageWho, getrusage};
    let usage = getrusage(UsageWho::RUSAGE_SELF).ok()?;
    let peak = u64::try_from(usage.max_rss()).ok()?;
    peak.checked_mul(if cfg!(target_os = "linux") { 1024 } else { 1 })
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(super) fn peak_rss_bytes() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::{measure, measure_with_budget};
    use seamone_asr::FakeTranscriber;
    use std::time::{Duration, Instant};

    fn clock() -> impl FnMut() -> Instant {
        let start = Instant::now();
        let mut ticks = [0, 3, 10, 11, 20, 22].into_iter();
        move || start + Duration::from_secs(ticks.next().unwrap())
    }

    #[test]
    fn keeps_all_ten_at_fifteen_minutes_and_restarts_with_five_only_afterward() {
        let clips = (1..=10).map(|n| vec![0.0; n * 16_000]).collect::<Vec<_>>();
        let mut engine = FakeTranscriber::new();
        let mut all = |pcm: &[f32]| Ok(std::iter::once(0..pcm.len()).collect());
        let full = measure_with_budget(&clips, &mut engine, &mut all, clock(), || {
            Duration::from_mins(15)
        })
        .unwrap();
        assert_eq!((full.requested_clips, full.measured_clips), (10, 10));
        assert_eq!(full.input_samples, 55 * 16_000);

        for timeout_after in [1, 10, 11, 27, 40] {
            let available = std::cell::Cell::new(timeout_after);
            let mut tick = 0;
            let start = Instant::now();
            let shorter = measure_with_budget(
                &clips,
                &mut engine,
                &mut all,
                || {
                    tick += if available.get() > 0 { 10 } else { 1 };
                    start + Duration::from_secs(tick)
                },
                || {
                    available.set(available.get() - 1);
                    Duration::from_secs(if available.get() > 0 { 899 } else { 901 })
                },
            )
            .unwrap();
            assert_eq!((shorter.requested_clips, shorter.measured_clips), (10, 5));
            assert_eq!(shorter.input_samples, 15 * 16_000);
            assert_eq!(shorter.selected_samples, shorter.input_samples);
            assert_eq!(shorter.selected_ranges.len(), 5);
            assert_eq!(
                shorter.processing_secs.map(f64::to_bits),
                [1.0; 3].map(f64::to_bits)
            );
            assert!((shorter.speed_x - 15.0).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn times_three_whole_passes_using_original_duration_even_after_selection() {
        let clips = [vec![0.0; 96_000], vec![0.0; 64_000]];
        let result = measure(
            &clips,
            &mut FakeTranscriber::new(),
            &mut |_| Ok(vec![0..16_000, 32_000..48_000]),
            clock(),
        )
        .unwrap();
        assert_eq!(result.input_samples, 160_000);
        assert_eq!(result.selected_samples, 64_000);
        assert_eq!(
            result.selected_ranges,
            [
                vec![0..16_000, 32_000..48_000],
                vec![0..16_000, 32_000..48_000]
            ]
        );
        assert_eq!(
            result.processing_secs.map(f64::to_bits),
            [3.0, 1.0, 2.0].map(f64::to_bits)
        );
        assert!((result.median_secs - 2.0).abs() < f64::EPSILON);
        assert!((result.speed_x - 5.0).abs() < f64::EPSILON);
        assert!((result.rtf - 0.2).abs() < f64::EPSILON);
    }

    #[test]
    fn cannot_score_if_the_last_pass_differs_from_warmup_at_equal_length() {
        let mut start = 0;
        let mut select = move |_: &[f32]| {
            start += 1;
            let offset = usize::from(start == 4);
            Ok(std::iter::once(offset..offset + 2).collect())
        };
        assert!(
            measure(
                &[vec![0.0; 4]],
                &mut FakeTranscriber::new(),
                &mut select,
                clock()
            )
            .is_err()
        );
    }

    #[test]
    fn skips_empty_selections_and_propagates_transcription_errors() {
        let clips = [vec![0.0; 8]];
        let mut failed = FakeTranscriber::new().with_unavailable_model("unavailable");
        let silent = measure(&clips, &mut failed, &mut |_| Ok(Vec::new()), clock()).unwrap();
        assert_eq!(silent.selected_samples, 0);
        assert!(measure(&clips, &mut failed, &mut |_| Ok(vec![0..2, 4..6]), clock()).is_err());
    }

    #[test]
    fn rejects_invalid_spans_and_unmeasurable_times() {
        let clips = [vec![0.0; 8]];
        let mut engine = FakeTranscriber::new();
        for ranges in [vec![0..4, 3..6], vec![0..4, 4..9], vec![1..2, 2..2]] {
            assert!(
                measure(
                    &clips,
                    &mut engine,
                    &mut move |_| Ok(ranges.clone()),
                    clock()
                )
                .is_err()
            );
        }
        let now = Instant::now();
        assert!(measure(&clips, &mut engine, &mut |_| Ok(Vec::new()), || now).is_err());
        assert!(measure(&[], &mut engine, &mut |_| Ok(Vec::new()), clock()).is_err());
    }
}
