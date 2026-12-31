use crate::{
    audio::{MAX_RECORDING_SAMPLES, canonical_spec},
    audio_ingest,
    normalize::{Normalizer, check_input, input_capacity},
    store::Store,
};
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use std::{
    f32::consts::TAU,
    fs,
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

fn korean() -> seamone_core::speech::LanguageChoice {
    seamone_core::speech::LanguageChoice::Fixed(
        seamone_core::speech::Language::parse("ko").unwrap(),
    )
}

pub(crate) fn fixture() -> tempfile::TempDir {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-tests");
    fs::create_dir_all(&root).unwrap();
    tempfile::tempdir_in(root).unwrap()
}

fn encoded(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(name)
}

fn wav_samples(store: &Store, id: &str) -> Vec<i16> {
    let mut wav = WavReader::open(store.audio.existing_path(id).unwrap()).unwrap();
    assert_eq!(wav.spec(), canonical_spec());
    wav.samples().collect::<Result<_, _>>().unwrap()
}

struct MeetingProbe {
    samples: usize,
    fail_on_second: bool,
}

impl seamone_asr::Transcriber for MeetingProbe {
    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
    ) -> Result<Vec<seamone_core::TranscriptSegment>, seamone_asr::TranscribeError> {
        assert_eq!(language, Some("ko"));
        assert!(!audio.is_empty() && audio.len() <= 60 * 16_000);
        if self.fail_on_second && self.samples > 0 {
            return Err(seamone_asr::TranscribeError::Failed("두 번째 구간".into()));
        }
        self.samples += audio.len();
        if audio[0] == 0.0 {
            return Ok(Vec::new());
        }
        let mut line = seamone_core::TranscriptSegment::new(0, 1000, "확인");
        line.timing = Some(vec![seamone_core::TimedText {
            range: seamone_core::review::SampleRange {
                start: 0,
                end: 16_000,
            },
            text: "확인".into(),
        }]);
        Ok(vec![line])
    }
}

fn meeting_wav(path: &Path, seconds: u32) {
    let mut wave = WavWriter::create(path, canonical_spec()).unwrap();
    wave.write_sample(1234_i16).unwrap();
    wave.finalize().unwrap();
    let mut file = fs::OpenOptions::new().write(true).open(path).unwrap();
    let data_bytes = seconds * 16_000 * 2;
    file.set_len(44 + u64::from(data_bytes)).unwrap();
    file.seek(SeekFrom::Start(4)).unwrap();
    file.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
    file.seek(SeekFrom::Start(40)).unwrap();
    file.write_all(&data_bytes.to_le_bytes()).unwrap();
    file.seek(SeekFrom::End(-17 * 16_000 * 2)).unwrap();
    file.write_all(&(-4321_i16).to_le_bytes()).unwrap();
}

#[test]
fn cancel_long_import_during_decode_precedes_the_damaged_tail() {
    let root = fixture();
    let source = root.path().join("damaged.wav");
    meeting_wav(&source, 77);
    let mut file = fs::OpenOptions::new().write(true).open(&source).unwrap();
    file.set_len(44 + 16_000 * 2 * 30).unwrap();
    file.seek(SeekFrom::Start(4)).unwrap();
    file.write_all(&(36 + 16_000 * 2 * 30_u32).to_le_bytes())
        .unwrap();
    drop(file);
    let app = root.path().join("app");
    let service = crate::LibraryService::open(&app).unwrap();
    let active = std::cell::Cell::new(true);
    let result = service.import_path(&source, || active.replace(false));
    assert!(result.unwrap_err().contains("창이 닫혀"));
    assert_eq!(service.library().unwrap().recordings, []);
    assert_eq!(fs::read_dir(app.join("audio")).unwrap().count(), 0);
    let error = service.import_path(&source, || true).unwrap_err();
    assert!(error.contains("WAV가 손상"), "{error}");
}

#[test]
fn cancel_long_import_during_copy_can_read_library_and_removes_partial_file() {
    let root = fixture();
    let source = root.path().join("meeting.wav");
    meeting_wav(&source, 77);
    let app = root.path().join("app");
    let service = crate::LibraryService::open(&app).unwrap();
    let copied = std::cell::Cell::new(0);
    let result = service.import_file(&source, fs::File::open(&source).unwrap(), || {
        for file in fs::read_dir(app.join("audio")).unwrap() {
            let file = file.unwrap();
            let bytes = file.metadata().unwrap().len();
            if bytes > 0 && file.path().extension().is_some_and(|ext| ext == "wav") {
                assert!(service.store.try_lock().is_ok());
                assert_eq!(service.library().unwrap().recordings, []);
                copied.set(bytes);
                return false;
            }
        }
        true
    });
    assert!(result.unwrap_err().contains("창이 닫혀"));
    assert!(copied.get() > 0 && copied.get() < source.metadata().unwrap().len());
    assert_eq!(service.library().unwrap().recordings, []);
    assert_eq!(fs::read_dir(app.join("audio")).unwrap().count(), 0);
}

#[test]
fn failed_later_chunk_leaves_the_whole_recording_pending_for_retry() {
    let root = fixture();
    let source = root.path().join("retry.wav");
    meeting_wav(&source, 77);
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let info = store.import(&source).unwrap();
    let mut engine = MeetingProbe {
        samples: 0,
        fail_on_second: true,
    };
    let error = store
        .transcribe(&info.id, &mut engine, &korean(), "test", "retry")
        .unwrap_err();
    assert!(error.contains("두 번째 구간"), "{error}");
    assert_eq!(store.segments(&info.id).unwrap(), []);
    assert_eq!(store.recording(&info.id).unwrap(), info);
    let mut retry = MeetingProbe {
        samples: 0,
        fail_on_second: false,
    };
    let saved = store
        .transcribe(&info.id, &mut retry, &korean(), "test", "retry")
        .unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1].range.start, 60 * 16_000);
    assert_eq!(retry.samples, 77 * 16_000);
}

#[test]
fn a_result_over_the_storage_limit_stops_before_the_next_window() {
    use seamone_core::TranscriptSegment;
    struct Verbose(usize);
    impl seamone_asr::Transcriber for Verbose {
        fn transcribe(
            &mut self,
            _: &[f32],
            _: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, seamone_asr::TranscribeError> {
            self.0 += 1;
            Ok(vec![TranscriptSegment::new(0, 1, "a"); 5_001])
        }
    }
    let root = fixture();
    let path = root.path().join("verbose.wav");
    meeting_wav(&path, 137);
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let info = store.import(&path).unwrap();
    let mut engine = Verbose(0);
    let error = store
        .transcribe(&info.id, &mut engine, &korean(), "test", "verbose")
        .unwrap_err();
    assert!(error.contains("전사문 크기"), "{error}");
    assert_eq!(engine.0, 2);
    assert_eq!(store.segments(&info.id).unwrap(), []);
    assert_eq!(store.recording(&info.id).unwrap(), info);
}

struct WindowResults(std::collections::VecDeque<Vec<seamone_core::TranscriptSegment>>);

impl seamone_asr::Transcriber for WindowResults {
    fn transcribe(
        &mut self,
        _: &[f32],
        language: Option<&str>,
    ) -> Result<Vec<seamone_core::TranscriptSegment>, seamone_asr::TranscribeError> {
        assert_eq!(language, Some("ko"));
        Ok(self.0.pop_front().unwrap())
    }
}

#[test]
fn invalid_segment_stops_before_the_next_window_and_allows_retry() {
    use seamone_core::{TranscriptSegment, review::MAX_TEXT_BYTES};

    let root = fixture();
    let path = root.path().join("invalid.wav");
    meeting_wav(&path, 77);
    let app = root.path().join("app");
    let mut store = Store::open(&app).unwrap();
    let info = store.import(&path).unwrap();
    let first = TranscriptSegment::new(10, 100, "첫 줄");
    let limit = "가".repeat(MAX_TEXT_BYTES / 3) + "ab";
    assert_eq!(limit.len(), MAX_TEXT_BYTES);
    for (invalid, cause) in [
        (TranscriptSegment::new(9, 50, "이른 시작"), "잘못된 조각"),
        (
            TranscriptSegment::new(10, 50, format!("{limit}c")),
            "잘못된 조각",
        ),
        (TranscriptSegment::new(11, 10, "이른 끝"), "시각이 잘못"),
    ] {
        let lines = vec![first.clone(), invalid];
        let error = store
            .commit_transcription(&info, lines.clone(), "test", "invalid", None)
            .unwrap_err();
        assert!(error.contains("잘못된 조각"), "{error}");
        let mut engine = WindowResults([lines, vec![]].into());
        let error = store
            .transcribe(&info.id, &mut engine, &korean(), "test", "invalid")
            .unwrap_err();
        assert!(error.contains(cause), "{error}");
        assert_eq!(engine.0.len(), 1, "{error}");
        assert_eq!(store.segments(&info.id).unwrap(), []);
        assert_eq!(store.recording(&info.id).unwrap(), info);
    }
    drop(store);
    let mut store = Store::open(&app).unwrap();
    let overlap = TranscriptSegment::new(10, 50, limit);
    let mut retry = WindowResults([vec![first, overlap], vec![]].into());
    let saved = store
        .transcribe(&info.id, &mut retry, &korean(), "test", "retry")
        .unwrap();
    assert!(retry.0.is_empty());
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[0].range.start, saved[1].range.start);
    assert_eq!(saved[1].machine_text.len(), MAX_TEXT_BYTES);
}

#[test]
fn words_after_a_silent_window_reopen_on_the_original_audio() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use seamone_core::{TimedText, TranscriptSegment, review::SampleRange};

    let root = fixture();
    let path = root.path().join("gap.wav");
    meeting_wav(&path, 138);
    let app = root.path().join("app");
    let mut store = Store::open(&app).unwrap();
    let info = store.import(&path).unwrap();
    let first = TranscriptSegment::new(0, 200, "시작");
    let mut last = TranscriptSegment::new(800, 1300, "확인");
    last.timing = Some(vec![
        TimedText {
            range: SampleRange {
                start: 12_800,
                end: 16_000,
            },
            text: "확".into(),
        },
        TimedText {
            range: SampleRange {
                start: 16_000,
                end: 20_800,
            },
            text: "인".into(),
        },
    ]);
    let mut engine = WindowResults([vec![first], vec![], vec![last]].into());
    store
        .transcribe(&info.id, &mut engine, &korean(), "test", "gap")
        .unwrap();
    drop(store);
    let service = crate::LibraryService::open(&app).unwrap();
    let saved = service.segments(&info.id, 0).unwrap().segments;
    assert_eq!(saved.len(), 2);
    let mark = 121 * 16_000;
    assert_eq!(saved[1].range.start, mark - 3_200);
    assert_eq!(saved[1].range.end, mark + 4_800);
    let words = saved[1].display_timing().unwrap();
    assert_eq!(words[0].range.end, mark);
    assert_eq!(words[1].range.start, mark);
    let wav = service
        .recording_playback(&info.id, info.revision, words[1].range)
        .unwrap();
    let bytes = STANDARD.decode(wav).unwrap();
    let mut reader = WavReader::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(reader.duration(), 4_800);
    assert_eq!(reader.samples::<i16>().next().unwrap().unwrap(), -4321);
    assert_eq!(service.library().unwrap().pending_training, 0);
}

#[test]
fn oversized_transcripts_leave_the_original_audio_available_for_retry() {
    use seamone_core::{
        TranscriptSegment,
        review::{MAX_RECORDING_TEXT_BYTES, MAX_TEXT_BYTES},
    };
    let root = fixture();
    let path = root.path().join("retry.wav");
    meeting_wav(&path, 77);
    let app = root.path().join("app");
    let mut store = Store::open(&app).unwrap();
    let info = store.import(&path).unwrap();
    let small = TranscriptSegment::new(0, 1, "a");
    let mut long = vec![
        TranscriptSegment::new(0, 1, "a".repeat(MAX_TEXT_BYTES));
        MAX_RECORDING_TEXT_BYTES / MAX_TEXT_BYTES
    ];
    long.push(small.clone());
    for result in [long, vec![small; 10_001]] {
        let error = store
            .commit_transcription(&info, result, "test", "oversized", None)
            .unwrap_err();
        assert!(error.contains("전사문 크기"), "{error}");
        assert_eq!(store.segments(&info.id).unwrap(), []);
        assert_eq!(store.recording(&info.id).unwrap(), info);
    }
    drop(store);
    let mut reopened = Store::open(&app).unwrap();
    let mut engine = MeetingProbe {
        samples: 0,
        fail_on_second: false,
    };
    let saved = reopened
        .transcribe(&info.id, &mut engine, &korean(), "test", "retry")
        .unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1].range.start, 60 * 16_000);
}

#[test]
fn input_frames_stop_at_the_last_roundable_wav_sample() {
    let capacity = MAX_RECORDING_SAMPLES;
    assert_eq!(36 + capacity * 2, u64::from(u32::MAX) - 1);
    for hz in [8_000, 11_025, 16_000, 44_100, 48_000, 192_000] {
        let rate = u64::from(hz);
        let normalized = |frames: u64| (frames * 16_000 + rate / 2) / rate;
        let limit = input_capacity(hz, capacity);
        assert!(normalized(limit) <= capacity, "{hz}");
        assert!(normalized(limit + 1) > capacity, "{hz}");
    }
}

#[test]
fn a_large_riff_with_short_audio_is_accepted_without_copying_the_padding() {
    let root = fixture();
    let path = root.path().join("padded.wav");
    let mut writer = WavWriter::create(&path, canonical_spec()).unwrap();
    writer.write_sample(37_i16).unwrap();
    writer.finalize().unwrap();
    let padding = 512_u32 * 1024 * 1024;
    let mut file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    file.write_all(b"JUNK").unwrap();
    file.write_all(&padding.to_le_bytes()).unwrap();
    let bytes = file.stream_position().unwrap() + u64::from(padding);
    file.set_len(bytes).unwrap();
    file.seek(SeekFrom::Start(4)).unwrap();
    file.write_all(&u32::try_from(bytes - 8).unwrap().to_le_bytes())
        .unwrap();
    drop(file);
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let saved = store.import(&path).unwrap();
    assert_eq!(saved.samples, 1);
    assert_eq!(wav_samples(&store, &saved.id), [37]);
}

#[test]
fn transcription_rejects_oversized_reads_and_truncated_later_audio() {
    let root = fixture();
    let path = root.path().join("meeting.wav");
    meeting_wav(&path, 77);
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let info = store.import(&path).unwrap();
    let (_, mut reader) = store.prepare_transcription(&info.id).unwrap();
    let minute = 60 * 16_000;
    let read = crate::audio::transcription::read;
    assert!(read(&mut reader, 0..minute + 1).is_err());
    assert!(read(&mut reader, 2..2).is_err());
    assert!(read(&mut reader, 77 * 16_000..77 * 16_000 + 1).is_err());
    let sample = read(&mut reader, minute..minute + 1).unwrap();
    assert!((sample[0] + 4321.0 / 32_768.0).abs() < f32::EPSILON);
    let file = fs::OpenOptions::new()
        .write(true)
        .open(store.audio.existing_path(&info.id).unwrap())
        .unwrap();
    file.set_len(44 + 60 * 16_000 * 2).unwrap();
    let mut engine = MeetingProbe {
        samples: 0,
        fail_on_second: false,
    };
    assert!(
        store
            .transcribe(&info.id, &mut engine, &korean(), "test", "short")
            .is_err()
    );
    assert_eq!(engine.samples, 0);
    assert_eq!(store.segments(&info.id).unwrap(), []);
    assert_eq!(store.recording(&info.id).unwrap(), info);
}

#[test]
fn transcription_rejects_replaced_pcm_before_the_engine_reads_it() {
    let root = fixture();
    let path = root.path().join("meeting.wav");
    meeting_wav(&path, 77);
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let info = store.import(&path).unwrap();
    let saved = store.audio.existing_path(&info.id).unwrap();
    let mut file = fs::OpenOptions::new().write(true).open(&saved).unwrap();
    file.seek(SeekFrom::Start(44)).unwrap();
    file.write_all(&4321_i16.to_le_bytes()).unwrap();
    drop(file);
    let mut engine = MeetingProbe {
        samples: 0,
        fail_on_second: false,
    };
    let result = store.transcribe(&info.id, &mut engine, &korean(), "test", "replaced");
    assert!(result.is_err());
    assert_eq!(engine.samples, 0);
    assert_eq!(store.segments(&info.id).unwrap(), []);
    assert_eq!(store.recording(&info.id).unwrap(), info);
    let mut file = fs::OpenOptions::new().write(true).open(&saved).unwrap();
    file.seek(SeekFrom::Start(44)).unwrap();
    file.write_all(&1234_i16.to_le_bytes()).unwrap();
    drop(file);
    assert_eq!(
        store
            .transcribe(&info.id, &mut engine, &korean(), "test", "retry")
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn transcription_rejects_an_in_place_change_to_a_later_window() {
    use seamone_asr::{TranscribeError, Transcriber};
    use seamone_core::TranscriptSegment;
    struct MutatingEngine {
        path: PathBuf,
        calls: usize,
    }
    impl Transcriber for MutatingEngine {
        fn transcribe(
            &mut self,
            _: &[f32],
            _: Option<&str>,
        ) -> Result<Vec<TranscriptSegment>, TranscribeError> {
            self.calls += 1;
            if self.calls == 1 {
                let mut file = fs::OpenOptions::new().write(true).open(&self.path).unwrap();
                file.seek(SeekFrom::Start(44 + 70 * 16_000 * 2)).unwrap();
                file.write_all(&999_i16.to_le_bytes()).unwrap();
            }
            Ok(vec![TranscriptSegment::new(0, 50, "test")])
        }
    }
    let root = fixture();
    let path = root.path().join("meeting.wav");
    meeting_wav(&path, 77);
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let info = store.import(&path).unwrap();
    // Change a block not read in the first window, rather than the tail of a cached block.
    let mut engine = MutatingEngine {
        path: store.audio.existing_path(&info.id).unwrap(),
        calls: 0,
    };
    let result = store.transcribe(&info.id, &mut engine, &korean(), "test", "changed");
    assert!(result.is_err(), "changed recording was committed");
    assert_eq!(engine.calls, 1);
    assert_eq!(store.segments(&info.id).unwrap(), []);
    assert_eq!(store.recording(&info.id).unwrap(), info);
}

#[test]
fn long_meeting_keeps_word_offsets_and_playable_audio_after_reopening() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let root = fixture();
    let path = root.path().join("meeting.wav");
    let app = root.path().join("app");
    let seconds = 7200 + 17;
    meeting_wav(&path, seconds);
    let mut store = Store::open(&app).unwrap();
    let info = store.import(&path).unwrap();
    assert_eq!(info.samples, u64::from(seconds) * 16_000);
    let mut engine = MeetingProbe {
        samples: 0,
        fail_on_second: false,
    };
    let saved = store
        .transcribe(&info.id, &mut engine, &korean(), "test", "meeting")
        .unwrap();
    assert_eq!(engine.samples as u64, info.samples);
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1].range.start, 7200 * 16_000);
    assert_eq!(saved[1].range.end, 7201 * 16_000);
    assert_eq!(
        saved[1].machine_timing.as_ref().unwrap()[0].range,
        saved[1].range
    );
    drop(store);
    let service = crate::LibraryService::open(&app).unwrap();
    assert_eq!(service.library().unwrap().recordings.len(), 1);
    assert_eq!(service.segments(&info.id, 0).unwrap().segments, saved);
    let wav = service
        .recording_playback(&info.id, info.revision, saved[1].range)
        .unwrap();
    let bytes = STANDARD.decode(wav).unwrap();
    let mut reader = WavReader::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(reader.duration(), 16_000);
    assert_eq!(reader.samples::<i16>().next().unwrap().unwrap(), -4321);
    let playback = service.playback(&saved[1].id, saved[1].revision).unwrap();
    service.listening.finish(&playback.session).unwrap();
    assert!(service.playback_status().unwrap().heard);
    assert_eq!(service.library().unwrap().pending_training, 0);
}

#[test]
fn canonical_wav_preserves_signed_samples_and_reopens_through_sqlite() {
    let root = fixture();
    let source = root.path().join("canonical.wav");
    let app = root.path().join("app");
    let samples = [i16::MIN, -22_222, -1, 0, 1, 22_222, i16::MAX];
    let mut wav = WavWriter::create(&source, canonical_spec()).unwrap();
    for sample in samples {
        wav.write_sample(sample).unwrap();
    }
    wav.finalize().unwrap();
    let recording = Store::open(&app).unwrap().import(&source).unwrap();
    let store = Store::open(&app).unwrap();
    assert_eq!(store.recording(&recording.id).unwrap(), recording);
    assert_eq!(wav_samples(&store, &recording.id), samples);
    let (_, mut reader) = store.prepare_transcription(&recording.id).unwrap();
    let audio = crate::audio::transcription::read(&mut reader, 0..samples.len()).unwrap();
    assert_eq!(audio, samples.map(|value| f32::from(value) / 32_768.0));
}

#[test]
fn pcm32_wav_retains_sub_f32_precision_until_final_pcm16_rounding() {
    let root = fixture();
    let source = root.path().join("pcm32.wav");
    let mut wav = WavWriter::create(
        &source,
        WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 32,
            sample_format: SampleFormat::Int,
        },
    )
    .unwrap();
    for sample in [0x4000_7fff_i32, -0x4000_7fff] {
        wav.write_sample(sample).unwrap();
        wav.write_sample(sample).unwrap();
    }
    wav.finalize().unwrap();
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let recording = store.import(&source).unwrap();
    assert_eq!(wav_samples(&store, &recording.id), [16_384, -16_384]);
}

#[test]
fn stereo_float_wav_downmixes_and_resamples_to_exact_pcm16_values() {
    let root = fixture();
    let source = root.path().join("stereo.wav");
    let mut wav = WavWriter::create(
        &source,
        WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        },
    )
    .unwrap();
    for _ in 0..4800 {
        wav.write_sample(1.5_f32).unwrap();
        wav.write_sample(-0.5_f32).unwrap();
    }
    wav.finalize().unwrap();
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let info = store.import(&source).unwrap();
    let pcm = wav_samples(&store, &info.id);
    assert_eq!(info.samples, 1600);
    assert_eq!(pcm.len(), 1600);
    assert!(pcm[32..1568].iter().all(|&sample| sample == 16_384));
}

#[test]
fn normalizer_clamps_and_rejects_aliasing_above_nyquist() {
    let mut direct = Normalizer::new(check_input(16_000, 1).unwrap());
    let mut pcm = Vec::new();
    for sample in [-4.0, -1.0, -0.5, f64::NAN, 0.5, 1.0, 4.0] {
        direct
            .push(sample, |sample| {
                pcm.push(sample);
                Ok(())
            })
            .unwrap();
    }
    direct.finish(|_| unreachable!()).unwrap();
    assert_eq!(
        pcm,
        [i16::MIN, i16::MIN, -16384, 0, 16384, i16::MAX, i16::MAX]
    );

    for rate in [44_100_u16, 48_000] {
        let convert = |frequency: f32| {
            let mut normalizer = Normalizer::new(check_input(u32::from(rate), 1).unwrap());
            let mut pcm = Vec::new();
            let mut collect = |sample| {
                pcm.push(sample);
                Ok(())
            };
            for frame in 0..(rate / 10) {
                let sample = 0.8 * (TAU * frequency * f32::from(frame) / f32::from(rate)).sin();
                normalizer.push(f64::from(sample), &mut collect).unwrap();
            }
            normalizer.finish(collect).unwrap();
            assert_eq!(pcm.len(), 1600);
            pcm[64..1536]
                .iter()
                .map(|&s| i32::from(s).abs())
                .max()
                .unwrap()
        };
        assert!(convert(1000.0) > 24_000);
        assert!(convert(10_000.0) < 100);
    }
}

#[test]
fn mp3_and_aac_lc_m4a_save_readable_audio_on_the_canonical_timeline() {
    let root = fixture();
    let app = root.path().join("app");
    let mut store = Store::open(&app).unwrap();
    for filename in ["stereo-44100.mp3", "stereo-48000.m4a"] {
        let info = store
            .import(&encoded(filename))
            .unwrap_or_else(|e| panic!("{filename}: {e}"));
        assert!((4600..=5600).contains(&info.samples), "{info:?}");
        let pcm = wav_samples(&store, &info.id);
        assert_eq!(pcm.len() as u64, info.samples);
        assert!(pcm[400..4400].iter().any(|&sample| sample > 6500));
        let (saved, samples) = Store::open(&app)
            .unwrap()
            .prepare_transcription(&info.id)
            .unwrap();
        assert_eq!(saved, info);
        assert_eq!(u64::from(samples.duration()), info.samples);
    }
}

#[test]
fn untagged_mp3_accepts_a_whole_last_frame_and_rejects_a_truncated_frame() {
    let root = fixture();
    let mut store = Store::open(&root.path().join("app")).unwrap();
    let source = encoded("stereo-44100-no-xing.mp3");
    let saved = store.import(&source).unwrap();
    assert!(saved.samples > 4800);
    let mp3 = fs::read(source).unwrap();
    let truncated = root.path().join("short.mp3");
    fs::write(&truncated, &mp3[..mp3.len() - 32]).unwrap();
    let error = store.import(&truncated).unwrap_err();
    assert!(error.contains("잘렸"), "{error}");
    assert_eq!(store.library(false).unwrap().recordings, vec![saved]);
}

#[test]
fn bad_audio_and_uncommitted_saves_leave_no_library_files_or_rows() {
    let root = fixture();
    let app = root.path().join("app");
    let mut store = Store::open(&app).unwrap();
    let empty = root.path().join("empty.wav");
    WavWriter::create(&empty, canonical_spec())
        .unwrap()
        .finalize()
        .unwrap();
    let corrupt = root.path().join("unknown.mp3");
    fs::write(&corrupt, b"this is not an audio file").unwrap();
    let long = root.path().join("long.wav");
    let mut header = fs::read(&empty).unwrap();
    let data_bytes = u32::try_from((MAX_RECORDING_SAMPLES / 2 + 1) * 2).unwrap();
    header[24..28].copy_from_slice(&8_000_u32.to_le_bytes());
    header[28..32].copy_from_slice(&16_000_u32.to_le_bytes());
    header[4..8].copy_from_slice(&(data_bytes + 36).to_le_bytes());
    header[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    fs::write(&long, &header).unwrap();
    let file = fs::OpenOptions::new().write(true).open(&long).unwrap();
    file.set_len(u64::from(data_bytes) + 44).unwrap();
    let truncated = root.path().join("truncated.wav");
    fs::write(&truncated, &header).unwrap();
    let truncated_mp3 = root.path().join("truncated.mp3");
    let mp3 = fs::read(encoded("stereo-44100.mp3")).unwrap();
    fs::write(&truncated_mp3, &mp3[..mp3.len() - 150]).unwrap();
    let truncated_m4a = root.path().join("truncated.m4a");
    let m4a = fs::read(encoded("stereo-48000.m4a")).unwrap();
    fs::write(&truncated_m4a, &m4a[..m4a.len() - 150]).unwrap();

    for (path, reason) in [
        (empty.clone(), "음성이 없습니다"),
        (corrupt, "지원하지 않는 형식"),
        (long, "단일 WAV"),
        (truncated, "잘렸습니다"),
        (truncated_mp3, "잘렸거나 손상"),
        (truncated_m4a, "잘렸거나 손상"),
        (encoded("video-only.m4a"), "오디오 트랙이 없습니다"),
    ] {
        let error = store.import(&path).unwrap_err();
        assert!(error.contains(reason), "{}: {error}", path.display());
        assert_eq!(fs::read_dir(app.join("audio")).unwrap().count(), 0);
        assert_eq!(store.library(false).unwrap().recordings, []);
    }

    let valid = root.path().join("valid.wav");
    let mut file = fs::File::create(&valid).unwrap();
    file.write_all(&fs::read(empty).unwrap()).unwrap();
    file.seek(SeekFrom::Start(4)).unwrap();
    file.write_all(&38_u32.to_le_bytes()).unwrap();
    file.seek(SeekFrom::Start(40)).unwrap();
    file.write_all(&[2, 0, 0, 0, 123, 0]).unwrap();
    let mut audio = audio_ingest::decode(
        &store.audio,
        store.audio.open_source(&valid).unwrap(),
        &|| true,
    )
    .unwrap();
    assert!(
        store
            .save_audio("취소".into(), &mut audio, || false)
            .is_err()
    );
    let error = Store::publish_recording::<&Store>(
        &store.audio,
        "보관함 잠금 실패".into(),
        seamone_core::review::RecordingKind::File,
        &mut audio,
        &|| true,
        || Err("보관함을 다시 여세요.".into()),
    )
    .unwrap_err();
    assert_eq!(error, "보관함을 다시 여세요.");
    assert_eq!(fs::read_dir(app.join("audio")).unwrap().count(), 0);
    assert_eq!(store.library(false).unwrap().recordings, []);
    let connection = rusqlite::Connection::open(app.join("seamone.sqlite3")).unwrap();
    connection.execute_batch("CREATE TRIGGER reject_save BEFORE INSERT ON recordings BEGIN SELECT RAISE(FAIL, 'test save failure'); END;").unwrap();
    assert!(
        store
            .import(&valid)
            .unwrap_err()
            .contains("test save failure")
    );
    assert_eq!(fs::read_dir(app.join("audio")).unwrap().count(), 0);
    assert_eq!(store.library(false).unwrap().recordings, []);
    connection
        .execute_batch("DROP TRIGGER reject_save;")
        .unwrap();
    let saved = store.import(&valid).unwrap();
    assert_eq!(wav_samples(&store, &saved.id), [123]);
}
