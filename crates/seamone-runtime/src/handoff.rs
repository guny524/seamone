//! An explicitly selected transfer bundle becomes canonical audio and an unreviewed transcript.

use crate::audio::{AudioLibrary, AudioWriter, StagedAudio, canonical_spec};
use seamone_core::handoff::{
    AudioIdentity, BUNDLE_HEADER_BYTES, BundleHeader, CheckedMetadata, HeaderError,
    TransferManifest,
};
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering,
    io::{self, BufReader, ErrorKind, Read, Seek, Write},
};

const CHUNK_BYTES: usize = 65_536;
const CHUNK_SAMPLES: usize = CHUNK_BYTES / 2;
const WINDOW_CLOSED: &str = "창이 닫혀 전달 묶음 읽기를 멈췄습니다.";
const AUDIO_TOO_SHORT: &str = "전송한 음성을 끝까지 읽지 못했습니다.";
const AUDIO_TOO_LONG: &str = "전송한 음성이 알린 길이보다 깁니다.";

pub(super) struct ReceivedBundle {
    audio: StagedAudio,
    manifest: TransferManifest,
}

impl ReceivedBundle {
    pub(super) fn recording_id(&self) -> Result<String, String> {
        let manifest = serde_json::to_vec(&self.manifest).map_err(|error| error.to_string())?;
        let mut hasher = Sha256::new();
        hasher.update(b"seamone.handoff.recording.v1\0");
        hasher.update(manifest);
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&hasher.finalize()[..16]);
        Ok(uuid::Builder::from_custom_bytes(bytes)
            .into_uuid()
            .to_string())
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(super) const fn manifest(&self) -> &TransferManifest {
        &self.manifest
    }

    pub(super) fn into_parts(self) -> (StagedAudio, TransferManifest) {
        (self.audio, self.manifest)
    }
}

/// Reads one complete bundle from the version header through the end of its body.
/// `can_commit` is asked before every read of up to 64 KiB, before the read that looks for bytes
/// after the WAV, and every 32,768 rewritten samples, so a closed window stops the transfer at the
/// next boundary without keeping audio. The short reads `read_exact` repeats within one chunk are
/// not asked one by one.
///
/// `file_bytes` is the whole length of a regular file, taken from the handle being decoded. When it
/// differs from the length the header and transcript declare, the bundle is refused before any WAV
/// byte is read. Streams of unknown length pass `None` and are checked while they are read.
pub(super) fn decode(
    library: &AudioLibrary,
    mut input: impl Read,
    file_bytes: Option<u64>,
    can_commit: impl Fn() -> bool,
) -> Result<ReceivedBundle, String> {
    let mut bytes = [0; BUNDLE_HEADER_BYTES];
    read_while_open(&mut input, &mut bytes, &can_commit, |error| {
        error.to_string()
    })?;
    let header = BundleHeader::from_bytes(bytes).map_err(|error| match error {
        HeaderError::UnsupportedFormat => "지원하지 않는 Seamone 전송 묶음입니다.",
        HeaderError::InvalidManifestLength => "전송한 전사 목록의 크기가 잘못됐습니다.",
    })?;
    let mut json = vec![0; header.manifest_bytes() as usize];
    read_while_open(&mut input, &mut json, &can_commit, |error| {
        error.to_string()
    })?;
    let manifest: TransferManifest =
        serde_json::from_slice(&json).map_err(|error| error.to_string())?;
    let layout = header
        .with_audio(manifest.audio)
        .map_err(|_| "전송한 음성의 샘플 수가 허용 범위를 벗어났습니다.")?;
    let metadata = manifest
        .check_metadata()
        .map_err(|error| format!("전송한 전사 목록을 확인하지 못했습니다. {error:?}"))?;
    if let Some(bytes) = file_bytes {
        match bytes.cmp(&layout.content_length()) {
            Ordering::Less => return Err(AUDIO_TOO_SHORT.into()),
            Ordering::Greater => return Err(AUDIO_TOO_LONG.into()),
            Ordering::Equal => {}
        }
    }
    let audio = read_audio(library, input, metadata, layout.wav_bytes(), &can_commit)?;
    Ok(ReceivedBundle { audio, manifest })
}

fn read_while_open(
    input: &mut impl Read,
    output: &mut [u8],
    can_commit: &impl Fn() -> bool,
    describe: fn(io::Error) -> String,
) -> Result<(), String> {
    for chunk in output.chunks_mut(CHUNK_BYTES) {
        ensure_open(can_commit)?;
        input.read_exact(chunk).map_err(describe)?;
    }
    Ok(())
}

fn ensure_open(can_commit: &impl Fn() -> bool) -> Result<(), String> {
    if can_commit() {
        Ok(())
    } else {
        Err(WINDOW_CLOSED.into())
    }
}

fn read_audio(
    library: &AudioLibrary,
    mut input: impl Read,
    metadata: CheckedMetadata<'_>,
    wav_bytes: u64,
    can_commit: &impl Fn() -> bool,
) -> Result<StagedAudio, String> {
    let announced_samples = metadata.audio().samples;
    let mut file = library.scratch_file()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; CHUNK_BYTES];
    let mut remaining =
        usize::try_from(wav_bytes).map_err(|_| "전송한 음성의 크기가 허용 범위를 넘었습니다.")?;
    while remaining > 0 {
        let chunk = &mut buffer[..remaining.min(CHUNK_BYTES)];
        read_while_open(&mut input, chunk, can_commit, |error| {
            format!("{AUDIO_TOO_SHORT} {error}")
        })?;
        hash.update(&*chunk);
        file.write_all(chunk).map_err(|error| error.to_string())?;
        remaining -= chunk.len();
    }
    ensure_open(can_commit)?;
    match input.read_exact(&mut [0]) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => {}
        Ok(()) => return Err(AUDIO_TOO_LONG.into()),
        Err(error) => return Err(error.to_string()),
    }
    file.rewind().map_err(|error| error.to_string())?;
    let mut wav = hound::WavReader::new(BufReader::new(file)).map_err(|error| error.to_string())?;
    let samples = u64::from(wav.duration());
    if wav.spec() != canonical_spec() || samples != announced_samples {
        return Err("전송한 음성이 16kHz mono PCM16 WAV 형식과 맞지 않습니다.".into());
    }
    let identity = AudioIdentity {
        sha256: hash.finalize().into(),
        samples,
    };
    metadata
        .verify_audio(identity)
        .map_err(|error| format!("전송한 음성과 전사를 확인하지 못했습니다. {error:?}"))?;
    let mut writer = AudioWriter::new(library)?;
    for (index, sample) in wav.samples::<i16>().enumerate() {
        if index.is_multiple_of(CHUNK_SAMPLES) {
            ensure_open(can_commit)?;
        }
        writer.write(sample.map_err(|error| error.to_string())?)?;
    }
    writer.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LibraryService;
    use crate::audio::MAX_RECORDING_SAMPLES;
    use seamone_core::{
        TimedText, TranscriptSegment,
        handoff::TranscriptLine,
        review::{RecordingInfo, SampleRange},
        speech::{Language, LanguageChoice},
    };
    use std::{
        cell::Cell,
        fs,
        io::{self, Cursor},
        net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
        path::Path,
        thread,
        time::Duration,
    };

    pub(super) fn workspace() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-tests");
        fs::create_dir_all(&root).unwrap();
        tempfile::tempdir_in(root).unwrap()
    }

    pub(super) fn source(samples: usize) -> (TransferManifest, Vec<u8>) {
        let mut bytes = Cursor::new(Vec::new());
        let mut wav = hound::WavWriter::new(&mut bytes, canonical_spec()).unwrap();
        for sample in (1..=32_i16).cycle().take(samples) {
            wav.write_sample(sample).unwrap();
        }
        wav.finalize().unwrap();
        let bytes = bytes.into_inner();
        let range = SampleRange { start: 3, end: 31 };
        (
            TransferManifest {
                title: "회의 녹음".into(),
                audio: AudioIdentity {
                    sha256: Sha256::digest(&bytes).into(),
                    samples: samples as u64,
                },
                language: Some(Language::parse("ko").unwrap()),
                transcript: vec![TranscriptLine {
                    range,
                    text: "네".into(),
                    timing: Some(vec![TimedText {
                        range,
                        text: "네".into(),
                    }]),
                }],
            },
            bytes,
        )
    }

    pub(super) fn bundle_bytes(manifest: &TransferManifest, wav: &[u8]) -> Vec<u8> {
        let json = serde_json::to_vec(manifest).unwrap();
        let header = BundleHeader::new(u32::try_from(json.len()).unwrap()).unwrap();
        [header.to_bytes().as_slice(), &json, wav].concat()
    }

    pub(super) fn bundle(path: &Path, manifest: &TransferManifest, wav: &[u8]) {
        fs::write(path, bundle_bytes(manifest, wav)).unwrap();
    }

    fn loopback() -> (TcpStream, TcpStream) {
        let timeout = Duration::from_secs(5);
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let sender = TcpStream::connect_timeout(&listener.local_addr().unwrap(), timeout).unwrap();
        let (receiver, _) = listener.accept().unwrap();
        sender.set_write_timeout(Some(timeout)).unwrap();
        receiver.set_read_timeout(Some(timeout)).unwrap();
        (sender, receiver)
    }

    struct Chunks<'a> {
        bytes: &'a [u8],
        disconnected: bool,
    }

    impl Read for Chunks<'_> {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            if self.bytes.is_empty() && self.disconnected {
                return Err(io::Error::from(ErrorKind::ConnectionReset));
            }
            let size = output.len().min(7);
            self.bytes.read(&mut output[..size])
        }
    }

    #[test]
    fn handoff_accepts_short_reads_without_seek_and_rejects_interruption_or_extra_bytes() {
        let folder = workspace();
        let library = AudioLibrary::new(folder.path()).unwrap();
        let (manifest, wav) = source(40_000);
        let bytes = bundle_bytes(&manifest, &wav);
        let (audio, decoded) = decode(
            &library,
            Chunks {
                bytes: &bytes,
                disconnected: false,
            },
            None,
            || true,
        )
        .unwrap()
        .into_parts();
        assert_eq!(audio.samples, manifest.audio.samples);
        assert_eq!(decoded, manifest);
        drop(audio);

        for disconnected in [false, true] {
            let short = Chunks {
                bytes: &bytes[..bytes.len() - 1],
                disconnected,
            };
            assert!(
                decode(&library, short, None, || true)
                    .err()
                    .unwrap()
                    .contains("끝까지 읽지")
            );
        }
        let mut extra = bytes.clone();
        extra.extend_from_slice(&[1, 2]);
        let mut input = extra.as_slice();
        assert!(
            decode(&library, &mut input, None, || true)
                .err()
                .unwrap()
                .contains("알린 길이보다 깁니다")
        );
        assert_eq!(input, &[2]);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn handoff_rejects_out_of_range_sample_counts_before_reading_any_audio() {
        let folder = workspace();
        let library = AudioLibrary::new(folder.path()).unwrap();
        let (mut manifest, wav) = source(32);
        for samples in [0, MAX_RECORDING_SAMPLES + 1] {
            manifest.audio.samples = samples;
            let bytes = bundle_bytes(&manifest, &wav);
            let mut input = bytes.as_slice();
            let error = decode(&library, &mut input, None, || true).err().unwrap();
            assert!(error.contains("샘플 수가 허용 범위"));
            assert_eq!(input, wav.as_slice());
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn handoff_rejects_invalid_transcript_metadata_before_reading_audio() {
        let folder = workspace();
        let library = AudioLibrary::new(folder.path()).unwrap();
        let (manifest, wav) = source(32);
        let mut invalid_title = manifest.clone();
        invalid_title.title.clear();
        let mut invalid_range = manifest.clone();
        invalid_range.transcript[0].range.end = 33;
        let mut invalid_alignment = manifest;
        invalid_alignment.transcript[0].timing.as_mut().unwrap()[0].text = "다름".into();
        for (invalid, reason) in [
            (invalid_title, "InvalidTitle"),
            (invalid_range, "InvalidTranscriptRange"),
            (invalid_alignment, "InvalidAlignment"),
        ] {
            let bytes = bundle_bytes(&invalid, &wav);
            let mut input = bytes.as_slice();
            let error = decode(&library, &mut input, None, || true).err().unwrap();
            assert!(error.contains(reason), "{error}");
            assert_eq!(input, wav.as_slice());
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_received_recording_takes_its_language_only_from_the_transcript_it_arrived_with() {
        let folder = workspace();
        let desktop = LibraryService::open(&folder.path().join("desktop")).unwrap();
        let chosen = Language::parse("ja").unwrap();
        desktop
            .set_language(&LanguageChoice::Fixed(chosen))
            .unwrap();
        let (korean, wav) = source(32);
        let mut unknown = korean.clone();
        unknown.language = None;
        let mut untranscribed = korean.clone();
        untranscribed.transcript.clear();
        for (manifest, expected) in [
            (&korean, korean.language.as_ref()),
            (&unknown, None),
            (&untranscribed, None),
        ] {
            let library = desktop.store().unwrap().audio.clone();
            let bytes = bundle_bytes(manifest, &wav);
            let bundle = decode(&library, bytes.as_slice(), None, || true).unwrap();
            let saved = desktop
                .store()
                .unwrap()
                .save_handoff(bundle, || true)
                .unwrap();
            assert_eq!(saved.language.as_ref(), expected);
        }
        assert_eq!(desktop.library().unwrap().recordings.len(), 3);
    }

    fn phone_recording(folder: &Path) -> (LibraryService, RecordingInfo, Vec<TimedText>) {
        let phone = LibraryService::open(&folder.join("phone")).unwrap();
        let (_, input_wave) = source(16_000);
        let path = folder.join("선택한 녹음.wav");
        fs::write(&path, &input_wave).unwrap();
        let selected = phone.import_path(&path, || true).unwrap();
        let range = SampleRange {
            start: 0,
            end: 16_000,
        };
        let spans = vec![TimedText {
            range,
            text: "선택한 전사".into(),
        }];
        phone
            .store()
            .unwrap()
            .commit_transcription(
                &selected,
                vec![TranscriptSegment {
                    start_ms: 0,
                    end_ms: 1_000,
                    text: "선택한 전사".into(),
                    speaker: None,
                    timing: Some(spans.clone()),
                }],
                "test",
                "test-model",
                Some(Language::parse("ko").unwrap()),
            )
            .unwrap();
        (phone, selected, spans)
    }

    fn stored_wav(service: &LibraryService, id: &str) -> Vec<u8> {
        fs::read(service.store().unwrap().audio.path(id).unwrap()).unwrap()
    }

    #[test]
    fn selected_recording_round_trips_from_library_into_a_desktop_handoff() {
        let folder = workspace();
        let (phone, selected, spans) = phone_recording(folder.path());
        let mut outgoing = phone
            .handoff_bundle(&selected.id, selected.revision)
            .unwrap();
        let length = outgoing.content_length();
        let desktop = LibraryService::open(&folder.path().join("desktop")).unwrap();
        let library = desktop.store().unwrap().audio.clone();
        let (mut sender, mut receiver) = loopback();
        let bundle = thread::scope(|scope| {
            let sending = scope.spawn(move || {
                assert_eq!(io::copy(&mut outgoing, &mut sender).unwrap(), length);
                sender.write_all(b"next body").unwrap();
            });
            let payload = decode(&library, (&mut receiver).take(length), None, || true).unwrap();
            let mut next = [0; 9];
            receiver.read_exact(&mut next).unwrap();
            assert_eq!(&next, b"next body");
            sending.join().unwrap();
            payload
        });
        let saved = desktop
            .store()
            .unwrap()
            .save_handoff(bundle, || true)
            .unwrap();
        let opened = desktop.segments(&saved.id, 0).unwrap().segments;
        assert_ne!(saved.id, selected.id);
        assert_eq!(saved.name, selected.name);
        assert_eq!(saved.samples, selected.samples);
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].text, "선택한 전사");
        assert_eq!(opened[0].display_timing(), Some(spans.as_slice()));
        assert!(opened[0].verdict.is_none() && opened[0].verified.is_none());
        assert_eq!(
            stored_wav(&desktop, &saved.id),
            stored_wav(&phone, &selected.id)
        );
        assert_eq!(desktop.library().unwrap().pending_training, 0);
    }

    #[test]
    fn sender_refuses_a_stale_revision_or_changed_library_audio_before_any_byte() {
        let folder = workspace();
        let (phone, selected, _) = phone_recording(folder.path());
        assert_eq!(
            phone
                .handoff_bundle(&selected.id, selected.revision + 1)
                .err()
                .unwrap(),
            seamone_core::review::Error::StaleRevision.to_string()
        );
        let path = phone.store().unwrap().audio.path(&selected.id).unwrap();
        let mut changed = fs::read(&path).unwrap();
        changed[44] ^= 1;
        fs::write(&path, &changed).unwrap();
        let error = phone
            .handoff_bundle(&selected.id, selected.revision)
            .err()
            .unwrap();
        assert!(error.contains("저장한 원본과 다릅니다"), "{error}");
    }

    #[test]
    fn audio_changed_after_preparing_is_read_from_disk_and_never_stored() {
        let folder = workspace();
        let (phone, selected, _) = phone_recording(folder.path());
        let path = phone.store().unwrap().audio.path(&selected.id).unwrap();
        let original = fs::read(&path).unwrap();
        let desktop_path = folder.path().join("desktop");
        let desktop = LibraryService::open(&desktop_path).unwrap();
        let library = desktop.store().unwrap().audio.clone();

        let altered = phone
            .handoff_bundle(&selected.id, selected.revision)
            .unwrap();
        let mut changed = original.clone();
        changed[44] ^= 1;
        fs::write(&path, &changed).unwrap();
        let error = decode(&library, altered, None, || true).err().unwrap();
        assert!(error.contains("AudioMismatch"), "{error}");

        fs::write(&path, &original).unwrap();
        let mut shortened = phone
            .handoff_bundle(&selected.id, selected.revision)
            .unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(original.len() as u64 - 1)
            .unwrap();
        let mut sent = Vec::new();
        let error = io::copy(&mut shortened, &mut sent).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
        assert_eq!(sent.len() as u64, shortened.content_length() - 1);
        assert!(
            decode(&library, sent.as_slice(), None, || true)
                .err()
                .unwrap()
                .contains("끝까지 읽지")
        );
        assert_eq!(desktop.library().unwrap().recordings, []);
        assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 0);
    }

    #[test]
    fn handoff_streams_a_wav_from_disk_over_loopback_using_the_shared_body_length() {
        let folder = workspace();
        let (manifest, wav) = source(40_000);
        let wav_path = folder.path().join("송신.wav");
        fs::write(&wav_path, wav).unwrap();
        let mut file = fs::File::open(wav_path).unwrap();
        let json = serde_json::to_vec(&manifest).unwrap();
        let layout = BundleHeader::new(u32::try_from(json.len()).unwrap())
            .unwrap()
            .with_audio(manifest.audio)
            .unwrap();
        assert_eq!(file.metadata().unwrap().len(), layout.wav_bytes());

        let (mut sender, mut receiver) = loopback();
        let desktop = LibraryService::open(&folder.path().join("desktop")).unwrap();
        let library = desktop.store().unwrap().audio.clone();
        let bundle = thread::scope(|scope| {
            let sending = scope.spawn(move || {
                sender.write_all(&layout.wire_header()).unwrap();
                sender.write_all(&json).unwrap();
                assert_eq!(
                    io::copy(&mut file, &mut sender).unwrap(),
                    layout.wav_bytes()
                );
                sender.write_all(b"next body").unwrap();
            });
            let payload = decode(
                &library,
                (&mut receiver).take(layout.content_length()),
                None,
                || true,
            )
            .unwrap();
            let mut next = [0; 9];
            receiver.read_exact(&mut next).unwrap();
            assert_eq!(&next, b"next body");
            sending.join().unwrap();
            payload
        });
        let created = desktop
            .store()
            .unwrap()
            .save_handoff(bundle, || true)
            .unwrap();
        assert_eq!(created.samples, manifest.audio.samples);
        assert_eq!(created.name, manifest.title);
        let lines = desktop.segments(&created.id, 0).unwrap();
        assert_eq!(
            lines.segments[0].display_timing(),
            manifest.transcript[0].timing.as_deref()
        );
        assert_eq!(desktop.library().unwrap().pending_training, 0);
    }

    #[test]
    fn handoff_over_loopback_leaves_no_recording_after_the_sender_ends_mid_body() {
        let folder = workspace();
        let (manifest, wav) = source(32);
        let full = bundle_bytes(&manifest, &wav);
        let (mut sender, receiver) = loopback();
        sender.write_all(&full[..full.len() - 1]).unwrap();
        sender.shutdown(Shutdown::Write).unwrap();

        let desktop_path = folder.path().join("desktop");
        let desktop = LibraryService::open(&desktop_path).unwrap();
        let library = desktop.store().unwrap().audio.clone();
        let error = decode(&library, receiver.take(full.len() as u64), None, || true)
            .err()
            .unwrap();
        assert!(error.contains("끝까지 읽지"));
        assert_eq!(desktop.library().unwrap().recordings, []);
        assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 0);
    }

    struct Observed<'a> {
        bytes: &'a [u8],
        delivered: &'a Cell<usize>,
        reads_past_end: &'a Cell<usize>,
    }

    impl Read for Observed<'_> {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            if self.bytes.is_empty() {
                self.reads_past_end.set(self.reads_past_end.get() + 1);
            }
            let count = self.bytes.read(output)?;
            self.delivered.set(self.delivered.get() + count);
            Ok(count)
        }
    }

    #[test]
    fn closing_the_window_after_the_last_byte_stops_the_canonical_rewrite() {
        let folder = workspace();
        let library = AudioLibrary::new(folder.path()).unwrap();
        let (manifest, wav) = source(100_000);
        let bytes = bundle_bytes(&manifest, &wav);
        let delivered = Cell::new(0);
        let reads_past_end = Cell::new(0);
        let input = Observed {
            bytes: &bytes,
            delivered: &delivered,
            reads_past_end: &reads_past_end,
        };
        let error = decode(&library, input, None, || reads_past_end.get() == 0)
            .err()
            .unwrap();
        assert_eq!(error, WINDOW_CLOSED);
        assert_eq!(delivered.get(), bytes.len());
        assert_eq!(reads_past_end.get(), 1);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);

        let (audio, decoded) = decode(&library, bytes.as_slice(), None, || true)
            .unwrap()
            .into_parts();
        assert_eq!(audio.samples, manifest.audio.samples);
        assert_eq!(decoded, manifest);
    }

    #[test]
    fn closing_the_window_on_the_last_wav_byte_skips_the_trailing_read() {
        let folder = workspace();
        let library = AudioLibrary::new(folder.path()).unwrap();
        let (manifest, wav) = source(100_000);
        let bytes = bundle_bytes(&manifest, &wav);
        let delivered = Cell::new(0);
        let reads_past_end = Cell::new(0);
        let input = Observed {
            bytes: &bytes,
            delivered: &delivered,
            reads_past_end: &reads_past_end,
        };
        let error = decode(&library, input, None, || delivered.get() < bytes.len())
            .err()
            .unwrap();
        assert_eq!(error, WINDOW_CLOSED);
        assert_eq!(delivered.get(), bytes.len());
        assert_eq!(reads_past_end.get(), 0);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);

        let input = Observed {
            bytes: &bytes,
            delivered: &Cell::new(0),
            reads_past_end: &reads_past_end,
        };
        let (audio, _) = decode(&library, input, None, || true).unwrap().into_parts();
        assert_eq!(audio.samples, manifest.audio.samples);
        assert_eq!(reads_past_end.get(), 1);

        let longer = [bytes.as_slice(), &[0]].concat();
        let mut input = longer.as_slice();
        let error = decode(&library, &mut input, None, || true).err().unwrap();
        assert!(error.contains("알린 길이보다 깁니다"), "{error}");
        assert_eq!(input, b"");
    }

    #[test]
    fn final_commit_check_still_discards_a_completely_read_bundle() {
        let folder = workspace();
        let (manifest, wav) = source(32);
        let wire = folder.path().join("회의.seamone");
        bundle(&wire, &manifest, &wav);
        let desktop_path = folder.path().join("desktop");
        let desktop = LibraryService::open(&desktop_path).unwrap();
        let audio = desktop.store().unwrap().audio.clone();
        let received = || decode(&audio, fs::File::open(&wire).unwrap(), None, || true).unwrap();
        let audio_path = audio.path(&received().recording_id().unwrap()).unwrap();
        let commit =
            |open: &dyn Fn() -> bool| desktop.store().unwrap().save_handoff(received(), open);

        let closed_from_the_start = || false;
        let closed_once_the_audio_is_in_place = || !audio_path.exists();
        let refusals: [(&dyn Fn() -> bool, &str); 2] = [
            (&closed_from_the_start, crate::audio::WINDOW_CLOSED),
            (
                &closed_once_the_audio_is_in_place,
                "창이 닫혀 음성과 전사를 저장하지 않았습니다.",
            ),
        ];
        for (open, reason) in refusals {
            assert_eq!(commit(open).err().unwrap(), reason);
            assert_eq!(desktop.library().unwrap().recordings, []);
            assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 0);
        }

        let saved = commit(&|| true).unwrap();
        fs::remove_file(&audio_path).unwrap();
        assert_eq!(
            commit(&|| false).err().unwrap(),
            "창이 닫혀 전달받은 녹음을 열지 않았습니다."
        );
        assert!(!audio_path.exists());
        assert_eq!(desktop.library().unwrap().recordings, vec![saved]);
    }
}

/// Only a desktop opens a `.seamone` file, so these tests have nothing to open on a phone.
#[cfg(all(
    test,
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod opened_file_tests {
    use super::{
        tests::{bundle, bundle_bytes, source, workspace},
        *,
    };
    use crate::LibraryService;
    use seamone_core::review::{Action, Request};
    use std::{cell::Cell, fs, sync::Barrier, thread};

    #[test]
    fn picked_bundle_imports_audio_and_timing_without_any_training_eligibility() {
        let folder = workspace();
        let (manifest, wav) = source(32);
        let path = folder.path().join("회의.seamone");
        bundle(&path, &manifest, &wav);
        let library_path = folder.path().join("library");
        let service = LibraryService::open(&library_path).unwrap();
        let recording = service.import_path(&path, || true).unwrap();
        assert_eq!(recording.name, manifest.title);
        assert_eq!(recording.samples, manifest.audio.samples);
        let saved_wav = fs::read(
            library_path
                .join("audio")
                .join(format!("{}.wav", recording.id)),
        )
        .unwrap();
        assert_eq!(saved_wav, wav);
        let lines = service.segments(&recording.id, 0).unwrap().segments;
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert_eq!(line.range, manifest.transcript[0].range);
        assert_eq!(
            line.display_timing(),
            manifest.transcript[0].timing.as_deref()
        );
        assert_eq!(line.machine_text, manifest.transcript[0].text);
        assert!(line.verdict.is_none() && line.verified.is_none());
        assert_eq!(service.library().unwrap().pending_training, 0);
    }

    #[test]
    fn reopening_a_bundle_reuses_the_recording_and_keeps_different_transcripts_separate() {
        let folder = workspace();
        let (mut manifest, wav) = source(32);
        let wire = folder.path().join("회의.seamone");
        bundle(&wire, &manifest, &wav);
        let desktop_path = folder.path().join("desktop");
        let first = LibraryService::open(&desktop_path)
            .unwrap()
            .import_path(&wire, || true)
            .unwrap();

        let desktop = LibraryService::open(&desktop_path).unwrap();
        let segments = desktop.segments(&first.id, 0).unwrap();
        let segment = &segments.segments[0];
        let draft = desktop
            .review(
                &Request {
                    event_id: "draft".into(),
                    segment_id: segment.id.clone(),
                    expected_revision: segment.revision,
                    action: Action::SaveDraft {
                        text: "네, 맞아요".into(),
                    },
                },
                None,
            )
            .unwrap();
        assert!(desktop.import_path(&wire, || false).is_err());
        let reopened = desktop.import_path(&wire, || true).unwrap();
        assert_eq!(reopened.id, first.id);
        assert_eq!(desktop.library().unwrap().recordings.len(), 1);
        assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 1);

        manifest.transcript[0].text = "아니요".into();
        manifest.transcript[0].timing = None;
        bundle(&wire, &manifest, &wav);
        let changed = desktop.import_path(&wire, || true).unwrap();
        assert_ne!(changed.id, first.id);
        assert_eq!(
            desktop.segments(&first.id, 0).unwrap().segments,
            vec![draft]
        );
        assert_eq!(
            desktop.segments(&changed.id, 0).unwrap().segments[0].text,
            "아니요"
        );
        let library = desktop.library().unwrap();
        assert_eq!(library.recordings.len(), 2);
        assert_eq!(library.pending_training, 0);
    }

    #[test]
    fn simultaneous_bundle_imports_share_one_recording_and_one_audio_file() {
        let folder = workspace();
        let (manifest, wav) = source(32);
        let wire = folder.path().join("회의.seamone");
        bundle(&wire, &manifest, &wav);
        let desktop_path = folder.path().join("desktop");
        let first = LibraryService::open(&desktop_path).unwrap();
        let second = LibraryService::open(&desktop_path).unwrap();
        let start = Barrier::new(2);
        thread::scope(|scope| {
            let importing = scope.spawn(|| {
                start.wait();
                first.import_path(&wire, || true).unwrap()
            });
            start.wait();
            let duplicate = second.import_path(&wire, || true).unwrap();
            assert_eq!(importing.join().unwrap().id, duplicate.id);
        });
        assert_eq!(first.library().unwrap().recordings.len(), 1);
        assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 1);
    }

    #[test]
    fn retry_reuses_audio_left_before_database_commit_only_if_the_content_matches() {
        let folder = workspace();
        let (manifest, wav) = source(32);
        let wire = folder.path().join("회의.seamone");
        let desktop_path = folder.path().join("desktop");
        bundle(&wire, &manifest, &wav);
        let desktop = LibraryService::open(&desktop_path).unwrap();
        let audio = desktop.store().unwrap().audio.clone();
        let id = decode(&audio, fs::File::open(&wire).unwrap(), None, || true)
            .unwrap()
            .recording_id()
            .unwrap();
        let audio_path = audio.path(&id).unwrap();
        let mut other = wav.clone();
        other[44] ^= 1;
        fs::write(&audio_path, &other).unwrap();

        let error = desktop.import_path(&wire, || true).unwrap_err();
        assert!(error.contains("현재 묶음과 다릅니다"));
        assert_eq!(fs::read(&audio_path).unwrap(), other);
        assert_eq!(desktop.library().unwrap().recordings, []);

        fs::write(&audio_path, &wav).unwrap();
        assert_eq!(desktop.import_path(&wire, || true).unwrap().id, id);
        assert_eq!(fs::read(&audio_path).unwrap(), wav);
        assert_eq!(desktop.library().unwrap().recordings.len(), 1);
    }

    #[test]
    fn reopening_restores_missing_audio_without_replacing_an_altered_file() {
        let folder = workspace();
        let (manifest, wav) = source(32);
        let wire = folder.path().join("회의.seamone");
        bundle(&wire, &manifest, &wav);
        let desktop = LibraryService::open(&folder.path().join("desktop")).unwrap();
        let recording = desktop.import_path(&wire, || true).unwrap();
        let audio_path = desktop.store().unwrap().audio.path(&recording.id).unwrap();
        fs::remove_file(&audio_path).unwrap();
        assert!(desktop.import_path(&wire, || false).is_err());
        assert!(!audio_path.exists());
        assert_eq!(
            desktop.import_path(&wire, || true).unwrap().id,
            recording.id
        );
        assert_eq!(fs::read(&audio_path).unwrap(), wav);

        let mut changed = wav;
        changed[44] ^= 1;
        fs::write(&audio_path, &changed).unwrap();
        assert!(desktop.import_path(&wire, || true).is_err());
        assert_eq!(fs::read(&audio_path).unwrap(), changed);
        assert_eq!(desktop.library().unwrap().recordings.len(), 1);
    }

    #[test]
    fn cancelled_or_corrupt_pick_keeps_recordings_and_audio_empty() {
        let folder = workspace();
        let (manifest, mut wav) = source(32);
        let path = folder.path().join("회의.seamone");
        let library_path = folder.path().join("library");
        let service = LibraryService::open(&library_path).unwrap();
        bundle(&path, &manifest, &wav);
        assert!(service.import_path(&path, || false).is_err());
        wav[44] ^= 1;
        bundle(&path, &manifest, &wav);
        assert!(
            service
                .import_path(&path, || true)
                .unwrap_err()
                .contains("AudioMismatch")
        );
        assert_eq!(service.library().unwrap().recordings, []);
        assert_eq!(fs::read_dir(library_path.join("audio")).unwrap().count(), 0);
    }

    #[test]
    fn closing_the_window_mid_bundle_stops_at_the_next_chunk_and_saves_nothing() {
        let folder = workspace();
        let (manifest, wav) = source(100_000);
        let wire = folder.path().join("회의.seamone");
        bundle(&wire, &manifest, &wav);
        let total = fs::metadata(&wire).unwrap().len();
        let wav_start = total - wav.len() as u64;
        let desktop_path = folder.path().join("desktop");
        let desktop = LibraryService::open(&desktop_path).unwrap();
        for limit in [BUNDLE_HEADER_BYTES as u64, wav_start + CHUNK_BYTES as u64] {
            assert!(limit < total);
            let input = fs::File::open(&wire).unwrap();
            let probe = input.try_clone().unwrap();
            let error = desktop
                .import_file(&wire, input, || (&probe).stream_position().unwrap() < limit)
                .unwrap_err();
            assert_eq!(error, WINDOW_CLOSED);
            assert_eq!((&probe).stream_position().unwrap(), limit);
            assert_eq!(desktop.library().unwrap().recordings, []);
            assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 0);
        }

        let saved = desktop
            .import_file(&wire, fs::File::open(&wire).unwrap(), || true)
            .unwrap();
        assert_eq!(saved.samples, manifest.audio.samples);
        let lines = desktop.segments(&saved.id, 0).unwrap().segments;
        assert_eq!(lines[0].text, manifest.transcript[0].text);
        assert_eq!(
            lines[0].display_timing(),
            manifest.transcript[0].timing.as_deref()
        );
        assert_eq!(
            fs::read(desktop.store().unwrap().audio.path(&saved.id).unwrap()).unwrap(),
            wav
        );
    }

    #[test]
    fn regular_file_with_a_short_or_long_wav_is_refused_before_any_audio_is_read() {
        let folder = workspace();
        let (manifest, wav) = source(100_000);
        let exact = bundle_bytes(&manifest, &wav);
        let wav_start = (exact.len() - wav.len()) as u64;
        let longer = [exact.as_slice(), &[0]].concat();
        let wire = folder.path().join("회의.seamone");
        let desktop_path = folder.path().join("desktop");
        let desktop = LibraryService::open(&desktop_path).unwrap();
        for (bytes, expected) in [
            (&exact[..exact.len() - 1], AUDIO_TOO_SHORT),
            (longer.as_slice(), AUDIO_TOO_LONG),
        ] {
            fs::write(&wire, bytes).unwrap();
            let input = fs::File::open(&wire).unwrap();
            let probe = input.try_clone().unwrap();
            let error = desktop.import_file(&wire, input, || true).unwrap_err();
            assert_eq!(error, expected);
            assert_eq!((&probe).stream_position().unwrap(), wav_start);
            assert_eq!(desktop.library().unwrap().recordings, []);
            assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 0);
        }

        fs::write(&wire, &exact).unwrap();
        let saved = desktop
            .import_file(&wire, fs::File::open(&wire).unwrap(), || true)
            .unwrap();
        assert_eq!(saved.samples, manifest.audio.samples);
    }

    #[test]
    fn regular_file_changed_after_the_length_check_is_refused_by_the_body_checks() {
        let folder = workspace();
        let (manifest, wav) = source(100_000);
        let exact = bundle_bytes(&manifest, &wav);
        let total = exact.len() as u64;
        let wav_start = total - wav.len() as u64;
        let wire = folder.path().join("회의.seamone");
        let desktop_path = folder.path().join("desktop");
        let desktop = LibraryService::open(&desktop_path).unwrap();
        for (changed_length, expected) in
            [(total - 1, AUDIO_TOO_SHORT), (total + 1, AUDIO_TOO_LONG)]
        {
            fs::write(&wire, &exact).unwrap();
            let input = fs::File::open(&wire).unwrap();
            let probe = input.try_clone().unwrap();
            let writer = fs::OpenOptions::new().write(true).open(&wire).unwrap();
            let changed = Cell::new(false);
            let error = desktop
                .import_file(&wire, input, || {
                    if !changed.get() && (&probe).stream_position().unwrap() == wav_start {
                        writer.set_len(changed_length).unwrap();
                        changed.set(true);
                    }
                    true
                })
                .unwrap_err();
            assert!(changed.get());
            assert!(error.starts_with(expected), "{error}");
            assert_eq!(desktop.library().unwrap().recordings, []);
            assert_eq!(fs::read_dir(desktop_path.join("audio")).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_save_that_fails_only_at_the_commit_leaves_no_audio_and_can_be_repeated() {
        let folder = workspace();
        let (manifest, wav) = source(32);
        let wire = folder.path().join("회의.seamone");
        bundle(&wire, &manifest, &wav);
        let plain = folder.path().join("회의.wav");
        fs::write(&plain, &wav).unwrap();
        let desktop_path = folder.path().join("desktop");
        let desktop = LibraryService::open(&desktop_path).unwrap();
        let kept = || fs::read_dir(desktop_path.join("audio")).unwrap().count();
        let other = rusqlite::Connection::open(desktop_path.join("seamone.sqlite3")).unwrap();
        other
            .execute_batch(
                "CREATE TABLE owner(id INTEGER PRIMARY KEY);
                 CREATE TABLE debt(id INTEGER REFERENCES owner(id) DEFERRABLE INITIALLY DEFERRED);
                 CREATE TRIGGER owe AFTER INSERT ON recordings BEGIN INSERT INTO debt VALUES(1); END;",
            )
            .unwrap();

        let id = decode(
            &desktop.store().unwrap().audio.clone(),
            fs::File::open(&wire).unwrap(),
            None,
            || true,
        )
        .unwrap()
        .recording_id()
        .unwrap();
        for left_before in [false, true] {
            if left_before {
                fs::write(desktop_path.join(format!("audio/{id}.wav")), &wav).unwrap();
            }
            let error = desktop.import_path(&wire, || true).unwrap_err();
            assert!(error.contains("FOREIGN KEY"), "{error}");
            assert_eq!(kept(), 0);
        }
        let error = desktop.import_path(&plain, || true).unwrap_err();
        assert!(error.contains("FOREIGN KEY"), "{error}");
        assert_eq!(kept(), 0);
        assert_eq!(desktop.library().unwrap().recordings, []);

        other.execute_batch("DROP TRIGGER owe").unwrap();
        assert_eq!(desktop.import_path(&wire, || true).unwrap().id, id);
        desktop.import_path(&plain, || true).unwrap();
        assert_eq!(kept(), 2);
        assert_eq!(desktop.library().unwrap().recordings.len(), 2);
    }
}
