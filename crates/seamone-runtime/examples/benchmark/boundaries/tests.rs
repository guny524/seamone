use super::{
    Detection, Engine, MAX_WINDOW_SAMPLES, SAMPLE_RATE_HZ,
    detection::{gain_union, short_blocks},
    measure, read_pcm, run, transcribe,
};
use crate::benchmark::regions::gain;
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use seamone_asr::{FakeTranscriber, TranscribeError, Transcriber};
use seamone_core::TranscriptSegment;
use std::{
    cell::Cell,
    ffi::OsStr,
    ops::Range,
    path::Path,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

fn recording(rate: u32, values: &[i16]) -> NamedTempFile {
    let file = NamedTempFile::new().unwrap();
    let mut writer = WavWriter::create(
        file.path(),
        WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        },
    )
    .unwrap();
    for value in values {
        writer.write_sample(*value).unwrap();
    }
    writer.finalize().unwrap();
    file
}

#[test]
fn reads_the_requested_samples_and_rejects_a_short_file() {
    let file = recording(SAMPLE_RATE_HZ, &[0, 8192, -16384, 4096]);
    let mut reader = WavReader::open(file.path()).unwrap();
    assert_eq!(read_pcm(&mut reader, 1..3).unwrap(), [0.25, -0.5]);
    assert_eq!(read_pcm(&mut reader, 0..1).unwrap(), [0.0]);
    assert!(read_pcm(&mut reader, 2..2).is_err());
    assert!(read_pcm(&mut reader, 0..5).is_err());
    let size = file.as_file().metadata().unwrap().len();
    file.as_file().set_len(size - 2).unwrap();
    assert!(run(&Engine::Fake, Detection::Full, file.path()).is_err());
}

#[test]
fn preserves_window_milliseconds_before_rounding_a_short_last_sample() {
    let audio = recording(SAMPLE_RATE_HZ, &[0; 17]);
    let report = run(&Engine::Fake, Detection::Full, audio.path()).unwrap();
    assert_eq!(report.decoded_ms, [vec![[0, 2]]]);
    assert_eq!(report.decoder_called, [true]);
    assert_eq!(report.chunks.len(), 1);
    assert_eq!(report.chunks[0].segments[0].end, 17);
}

#[test]
fn separates_a_skipped_window_from_an_empty_decode_and_a_failure() {
    let mut probe = super::WindowProbe {
        decode: Box::new(|audio| match audio.len() {
            1639 => Ok(None),
            1640 => Ok(Some(Vec::new())),
            _ => Err(TranscribeError::Failed("decoder".into())),
        }),
        decoded_ms: Vec::new(),
    };
    let chunks = transcribe(&mut probe, 4000, &[5..1644, 2000..3640], &mut |range| {
        Ok(silence(range))
    })
    .unwrap();
    assert_eq!(chunks.len(), 2);
    assert!(chunks.iter().all(|chunk| chunk.segments.is_empty()));
    assert_eq!(probe.decoded_ms, [None, Some(vec![])]);
    assert!(probe.transcribe(&silence(0..1641), Some("ko")).is_err());
    assert_eq!(probe.decoded_ms.len(), 2);
}

#[test]
fn distinguishes_clipped_discarded_and_empty_decodes_on_the_source_clock() {
    let mut windows = [
        vec![
            TranscriptSegment::new(2, 14, "보관"),
            TranscriptSegment::new(7, 7, "길이 없음"),
            TranscriptSegment::new(10, 11, "구간 밖"),
        ],
        vec![TranscriptSegment::new(11, 20, "전체 제외")],
        Vec::new(),
    ]
    .into_iter();
    let mut probe = super::WindowProbe {
        decode: Box::new(move |_| Ok(Some(windows.next().unwrap()))),
        decoded_ms: Vec::new(),
    };
    let chunks = transcribe(
        &mut probe,
        720,
        &[35..195, 320..480, 560..720],
        &mut |range| Ok(silence(range)),
    )
    .unwrap();
    assert_eq!(
        probe.decoded_ms,
        [
            Some(vec![[2, 14], [7, 7], [10, 11]]),
            Some(vec![[11, 20]]),
            Some(vec![])
        ]
    );
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0].segments.len(), 1);
    let line = &chunks[0].segments[0];
    assert_eq!(line.start..line.end, 67..195);
    assert_eq!(line.text, "보관");
    assert!(chunks[1].segments.is_empty());
    assert!(chunks[2].segments.is_empty());
}

#[test]
fn keeps_decoded_times_local_when_a_speech_span_crosses_one_minute() {
    let start = 35;
    let cut = start + MAX_WINDOW_SAMPLES;
    let end = cut + 17;
    let mut windows = [(MAX_WINDOW_SAMPLES, 60_001), (17, 2)].into_iter();
    let mut probe = super::WindowProbe {
        decode: Box::new(move |audio| {
            let (len, end_ms) = windows.next().unwrap();
            assert_eq!(audio.len(), len);
            Ok(Some(vec![TranscriptSegment::new(0, end_ms, "한 줄")]))
        }),
        decoded_ms: Vec::new(),
    };
    let span = std::iter::once(start..end).collect::<Vec<_>>();
    let chunks = transcribe(&mut probe, end, &span, &mut |range| Ok(silence(range))).unwrap();
    assert_eq!(
        probe.decoded_ms,
        [Some(vec![[0, 60_001]]), Some(vec![[0, 2]])]
    );
    assert_eq!(chunks.len(), 2);
    for (chunk, expected) in chunks.iter().zip([start..cut, cut..end]) {
        assert_eq!(chunk.start..chunk.end, expected);
        assert_eq!(chunk.segments.len(), 1);
        let line = &chunk.segments[0];
        assert_eq!(line.start..line.end, expected);
    }
}

#[cfg(feature = "bench-whisper")]
#[test]
#[ignore = "requires the pinned offline Whisper small weights and a public Korean PCM16 WAV"]
fn whisper_probe_preserves_recording_output() {
    const MIN_WHISPER_SAMPLES: usize = 1640;
    let model = std::env::var_os("SEAMONE_WHISPER_MODEL").unwrap();
    let audio = std::env::var_os("SEAMONE_TEST_WAV").unwrap();
    let engine = Engine::WhisperSmall(Path::new(&model), std::num::NonZeroU8::MIN);
    let mut wave = WavReader::open(&audio).unwrap();
    super::validate_format(wave.spec()).unwrap();
    let samples = wave.duration() as usize;
    let spans = std::iter::once(0..samples).collect::<Vec<_>>();
    let original = transcribe(
        &mut *engine.load().unwrap(),
        samples,
        &spans,
        &mut |range| read_pcm(&mut wave, range),
    )
    .unwrap();
    assert!(original.iter().any(|chunk| !chunk.segments.is_empty()));
    let measured = run(&engine, Detection::Full, Path::new(&audio)).unwrap();
    assert_eq!(measured.decoded_ms.len(), original.len());
    let expected_calls: Vec<_> = original
        .iter()
        .map(|chunk| chunk.end - chunk.start >= MIN_WHISPER_SAMPLES)
        .collect();
    assert_eq!(measured.decoder_called, expected_calls);
    assert_eq!(measured.chunks.len(), original.len());
    let first_difference = original
        .iter()
        .zip(&measured.chunks)
        .position(|(source, probed)| {
            serde_json::to_value(source).unwrap() != serde_json::to_value(probed).unwrap()
        });
    assert_eq!(first_difference, None);
}

#[test]
fn rejects_empty_or_incompatible_audio_and_never_falls_back_from_an_invalid_detector() {
    for file in [recording(8000, &[1]), recording(SAMPLE_RATE_HZ, &[])] {
        assert!(run(&Engine::Fake, Detection::Full, file.path()).is_err());
    }
    let audio = recording(SAMPLE_RATE_HZ, &[1]);
    for detection in [
        Detection::Original(audio.path()),
        Detection::GainUnion(audio.path()),
    ] {
        assert!(run(&Engine::Fake, detection, audio.path()).is_err());
    }
}

#[test]
fn requires_an_explicit_detector_for_union_and_identifies_the_measured_mode() {
    let plain = OsStr::new("--boundaries");
    let union = OsStr::new("--boundaries-union");
    let missing = Path::new("");
    let path = Path::new("silero.onnx");
    assert!(Detection::parse(union, missing).is_err());
    assert!(Detection::parse(OsStr::new("--unknown"), path).is_err());
    let full = Detection::parse(plain, missing).unwrap();
    assert!(full.description().is_none());
    assert!(full.load().unwrap().is_none());
    let original = Detection::parse(plain, path).unwrap();
    assert!(matches!(original, Detection::Original(p) if p == path));
    assert_eq!(
        original.description().as_deref(),
        Some(crate::VAD_DESCRIPTION)
    );
    let both = Detection::parse(union, path).unwrap();
    assert!(matches!(both, Detection::GainUnion(p) if p == path));
    assert_eq!(
        both.description().unwrap(),
        format!(
            "{}, union of original and 10x quiet seconds",
            crate::VAD_DESCRIPTION
        )
    );
}

#[test]
fn short_boosted_blocks_require_silero_and_have_a_distinct_description() {
    let flag = OsStr::new("--boundaries-union-8s");
    assert!(Detection::parse(flag, Path::new("")).is_err());
    let path = Path::new("silero.onnx");
    let mode = Detection::parse(flag, path).unwrap();
    assert_eq!(
        mode.description().unwrap(),
        format!(
            "{}, union of original and 10x quiet seconds, 8s boosted blocks",
            crate::VAD_DESCRIPTION
        )
    );
    let audio = recording(SAMPLE_RATE_HZ, &[1]);
    let invalid = Detection::parse(flag, audio.path()).unwrap();
    assert!(run(&Engine::Fake, invalid, audio.path()).is_err());
}

#[track_caller]
fn assert_samples(actual: &[f32], expected: &[f32]) {
    assert_eq!(actual.len(), expected.len());
    for (offset, (sample, reference)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(sample, reference, "sample {offset}");
    }
}

#[test]
fn short_blocks_share_global_gain_but_keep_only_one_copy_of_the_original_ranges() {
    let s = gain::SECOND;
    let n = 24 * s + 17;
    let mut audio = vec![0.03125; n];
    audio[7 * s - 1] = -0.75;
    audio[17 * s] = 0.5;
    audio[n - 1] = -0.0625;
    let mut expected = audio.clone();
    gain::amplify_quiet_seconds(&mut expected);
    let mut blocks = [0..9 * s, 7 * s..17 * s, 15 * s..n, 23 * s..n]
        .into_iter()
        .enumerate();
    let boosted = short_blocks(Box::new(move |samples, read| {
        let (index, block) = blocks.next().unwrap();
        assert_eq!(samples, block.len());
        assert_samples(&read(0..samples)?, &expected[block]);
        Ok(match index {
            0 => vec![9..40, 8 * s..8 * s + 10],
            1 => vec![s + 1..s + 14, 7 * s..8 * s],
            2 => vec![0..4, 8 * s..9 * s],
            _ => std::iter::once(s..s + 17).collect(),
        })
    }));
    let mut detector = gain_union(
        Box::new(|samples, _| {
            assert_eq!(samples, 24 * gain::SECOND + 17);
            Ok(vec![0..11, 44..78])
        }),
        boosted,
    );
    let mut reads = Vec::new();
    let spans = detector(n, &mut |range| {
        reads.push(range.clone());
        Ok(audio[range].to_vec())
    })
    .unwrap();
    assert_eq!(reads, [0..10 * s, 6 * s..18 * s, 14 * s..n, 22 * s..n]);
    assert_eq!(
        spans,
        [
            0..40,
            44..78,
            8 * s..8 * s + 14,
            14 * s..15 * s + 4,
            23 * s..n
        ]
    );
}

#[test]
fn short_blocks_translate_subreads_and_never_drop_the_final_sample() {
    let block = 8 * gain::SECOND;
    for samples in [1, block - 1, block, block + 1, 2 * block, 2 * block + 1] {
        let mut detect = short_blocks(Box::new(|length, read| {
            read(length - 1..length)?;
            Ok(std::iter::once(0..length).collect())
        }));
        let mut ends = Vec::new();
        let selected = detect(samples, &mut |part| {
            assert_eq!(part.len(), 1);
            ends.push(part.end);
            Ok(vec![0.0])
        })
        .unwrap();
        assert_eq!(ends.len(), samples.div_ceil(block));
        assert_eq!(ends.last(), Some(&samples));
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0], 0..samples);
    }
}

#[test]
fn bad_second_block_aborts_before_partial_decoding() {
    let s = gain::SECOND;
    for case in 0..4 {
        let mut first = true;
        let boosted = short_blocks(Box::new(move |length, read| {
            if first {
                first = false;
                return Ok(vec![3..15, 28..34]);
            }
            match case {
                0 => {
                    read(0..length + 1)?;
                }
                1 => {
                    read(2..2)?;
                }
                2 => return Ok(vec![0..4, 7..length + 1]),
                _ => return Err("second detection failed".into()),
            }
            Ok(Vec::new())
        }));
        let mut detector = gain_union(Box::new(|_, _| Ok(vec![5..9, 13..17])), boosted);
        let result = measure(
            &mut FakeTranscriber::new(),
            22 * s,
            &mut |_| panic!("invalid detection must not read or transcribe"),
            Some(&mut *detector),
            Instant::now,
        );
        assert!(result.is_err());
    }
}

#[test]
fn gain_uses_original_seconds_and_their_neighbours_across_detector_blocks() {
    let s = gain::SECOND;
    let mut audio = vec![0.03125; 45 * s + 17];
    audio[19 * s - 1] = -0.5;
    audio[41 * s] = 0.75;
    let mut expected = audio.clone();
    gain::amplify_quiet_seconds(&mut expected);
    let mut detector = gain_union(
        Box::new(|_, _| Ok(Vec::new())),
        Box::new(move |samples, read| {
            for part in [
                0..21 * s,
                19 * s..41 * s,
                39 * s..samples,
                19 * s + 3..41 * s - 7,
                45 * s..samples,
            ] {
                let block = read(part.clone())?;
                assert_samples(&block, &expected[part]);
            }
            Ok(Vec::new())
        }),
    );
    let selected = detector(audio.len(), &mut |range| {
        assert!(range.len() <= 24 * s);
        Ok(audio[range].to_vec())
    })
    .unwrap();
    assert_eq!(selected, []);
}

#[test]
fn overlapping_touching_and_nested_detections_decode_original_samples_once() {
    let mut detector = gain_union(
        Box::new(|samples, read| {
            assert_eq!(read(0..samples)?, vec![0.03125; samples]);
            Ok(vec![5..18, 32..49, 80..92])
        }),
        Box::new(|samples, read| {
            assert_eq!(read(0..samples)?, vec![0.3125; samples]);
            Ok(vec![0..6, 8..12, 17..32, 70..82])
        }),
    );
    let mut lengths = [49, 22].into_iter();
    let mut probe = super::WindowProbe {
        decode: Box::new(move |pcm| {
            assert_eq!(pcm, vec![0.03125; lengths.next().unwrap()]);
            Ok(Some(Vec::new()))
        }),
        decoded_ms: Vec::new(),
    };
    let start = Instant::now();
    let mut ticks = [0, 2, 3].into_iter();
    let (chunks, timing) = measure(
        &mut probe,
        96,
        &mut |range| Ok(vec![0.03125; range.len()]),
        Some(&mut *detector),
        || start + Duration::from_nanos(ticks.next().unwrap()),
    )
    .unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].start..chunks[0].end, 0..49);
    assert_eq!(chunks[1].start..chunks[1].end, 70..92);
    assert_eq!(probe.decoded_ms, [Some(vec![]), Some(vec![])]);
    assert_eq!((timing.vad_ns, timing.transcription_ns), (2, 1));
}

#[test]
fn rejects_invalid_spans_and_incomplete_gain_reads_before_decoding() {
    let mut broken = gain_union(
        Box::new(|_, _| Ok(vec![0..12, 11..16])),
        Box::new(|_, _| panic!("invalid first selection")),
    );
    assert!(broken(32, &mut |_| panic!("no input")).is_err());
    let valid = || -> Box<super::Detector> { Box::new(|_, _| Ok(vec![0..12, 16..24])) };
    let mut invalid = gain_union(valid(), Box::new(|_, _| Ok(vec![0..12, 16..33])));
    assert!(invalid(32, &mut |_| panic!("no input")).is_err());
    for range in [8..8, 0..33, 3..16] {
        let mut detector = gain_union(
            valid(),
            Box::new(move |_, read| {
                read(range.clone())?;
                Ok(Vec::new())
            }),
        );
        let result = detector(32, &mut |context| {
            assert_eq!(context, 0..32);
            Ok(vec![0.0; 31])
        });
        assert!(result.is_err());
    }
}

fn silence(range: Range<usize>) -> Vec<f32> {
    vec![0.0; range.len()]
}

#[test]
fn measures_detection_and_transcription_reads_once_on_the_original_clock() {
    let started = Instant::now();
    let ticks = Cell::new(0);
    let mut read = |range: Range<usize>| {
        ticks.set(ticks.get() + range.len() as u64);
        Ok(silence(range))
    };
    let mut detect = |samples, read: &mut super::RecordingReader<'_>| {
        read(0..samples)?;
        Ok(vec![0..16, 48..80])
    };
    let (chunks, timing) = measure(
        &mut FakeTranscriber::new(),
        96,
        &mut read,
        Some(&mut detect),
        || started + Duration::from_nanos(ticks.get()),
    )
    .unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(timing.vad_ns, 96);
    assert_eq!(timing.transcription_ns, 48);
}

#[test]
fn skips_only_the_stage_that_did_not_run() {
    let start = Instant::now();
    let mut engine = FakeTranscriber::new();
    let clock = || {
        let mut ticks = [start, start + Duration::from_secs(2)].into_iter();
        move || ticks.next().unwrap()
    };
    let (chunks, timing) = measure(
        &mut engine,
        64,
        &mut |range| Ok(silence(range)),
        None,
        clock(),
    )
    .unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(timing.vad_ns, 0);
    assert_eq!(timing.transcription_ns, 2_000_000_000);
    let (chunks, timing) = measure(
        &mut engine,
        64,
        &mut |_| panic!("no speech to read"),
        Some(&mut |_, _| Ok(Vec::new())),
        clock(),
    )
    .unwrap();
    assert!(chunks.is_empty());
    assert_eq!(timing.vad_ns, 2_000_000_000);
    assert_eq!(timing.transcription_ns, 0);
}

#[test]
fn rejects_a_clock_that_does_not_advance_for_a_measured_stage() {
    let end = Instant::now();
    for start in [end, end + Duration::from_nanos(1)] {
        let mut ticks = [start, end].into_iter();
        assert!(
            measure(
                &mut FakeTranscriber::new(),
                64,
                &mut |range| Ok(silence(range)),
                None,
                || ticks.next().unwrap(),
            )
            .is_err()
        );
    }
}

#[test]
fn keeps_the_actual_read_boundary_and_clips_the_rounded_tail_on_the_source_clock() {
    let origin = 2 * 3600 * SAMPLE_RATE_HZ as usize + 7;
    let cut = origin + MAX_WINDOW_SAMPLES;
    let end = cut + 7;
    let mut reads = Vec::new();
    let mut engine = FakeTranscriber::new().with_segment_ms(60_000);
    let chunks = transcribe(&mut engine, end, &[0..16, origin..end], &mut |range| {
        reads.push(range.clone());
        Ok(silence(range))
    })
    .unwrap();
    assert_eq!(reads, [0..16, origin..cut, cut..end]);
    assert_eq!(chunks.len(), reads.len());
    for (chunk, range) in chunks.iter().zip(reads) {
        assert_eq!(chunk.start..chunk.end, range);
        assert_eq!(chunk.segments.len(), 1);
        let line = &chunk.segments[0];
        assert_eq!(line.start..line.end, range);
        assert_eq!(line.text, "조각 1");
    }
}

struct TailOnly;

impl Transcriber for TailOnly {
    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
    ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
        assert_eq!(language, Some("ko"));
        if audio.len() == MAX_WINDOW_SAMPLES {
            return Ok(Vec::new());
        }
        Ok(vec![TranscriptSegment::new(1, 2, "끝")])
    }
}

#[test]
fn keeps_empty_decodes_separate_from_audio_skipped_by_the_detector() {
    let end = MAX_WINDOW_SAMPLES + 100;
    let span = std::iter::once(80..end).collect::<Vec<_>>();
    let chunks = transcribe(&mut TailOnly, end, &span, &mut |range| Ok(silence(range))).unwrap();
    assert_eq!(chunks.len(), 2);
    assert!(chunks[0].segments.is_empty());
    assert_eq!(chunks[1].segments[0].start, end - 4);
    assert_eq!(chunks[1].segments[0].end, end);
    let skipped = transcribe(&mut TailOnly, end, &[], &mut |_| panic!("no speech")).unwrap();
    assert!(skipped.is_empty());
}

#[test]
fn invalid_selection_or_late_failure_does_not_publish_a_partial_trace() {
    let mut engine = FakeTranscriber::new();
    for spans in [
        vec![0..16, 15..20],
        vec![0..16, 16..33],
        vec![0..16, 16..16],
    ] {
        assert!(transcribe(&mut engine, 32, &spans, &mut |_| panic!("invalid")).is_err());
    }
    let failed = transcribe(&mut engine, 48, &[0..16, 32..48], &mut |range| {
        if range.start == 32 {
            Err(TranscribeError::Failed("read interrupted".into()))
        } else {
            Ok(silence(range))
        }
    });
    assert!(failed.is_err());
}
