//! An explicitly selected transfer bundle becomes canonical audio and an unreviewed transcript.

use crate::audio::{AudioLibrary, AudioWriter, MAX_RECORDING_SAMPLES, StagedAudio, canonical_spec};
use seamone_core::handoff::{AudioIdentity, TransferManifest};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, Write},
};

const MAGIC: &[u8; 8] = b"SEAMONE1";
const MAX_MANIFEST_BYTES: u32 = 8 * 1024 * 1024;
const WAV_HEADER_BYTES: u64 = 44;
const MAX_WAV_BYTES: u64 = WAV_HEADER_BYTES + MAX_RECORDING_SAMPLES * 2;

pub(super) struct ReceivedBundle {
    audio: StagedAudio,
    manifest: TransferManifest,
}

impl ReceivedBundle {
    pub(super) fn into_parts(self) -> (StagedAudio, TransferManifest) {
        (self.audio, self.manifest)
    }
}

pub(super) fn decode(library: &AudioLibrary, mut input: File) -> Result<ReceivedBundle, String> {
    input.rewind().map_err(|error| error.to_string())?;
    let mut input = BufReader::new(input);
    let mut magic = [0; MAGIC.len()];
    input
        .read_exact(&mut magic)
        .map_err(|error| error.to_string())?;
    if &magic != MAGIC {
        return Err("지원하지 않는 Seamone 전송 묶음입니다.".into());
    }
    let mut size = [0; 4];
    input
        .read_exact(&mut size)
        .map_err(|error| error.to_string())?;
    let size = u32::from_le_bytes(size);
    if size == 0 || size > MAX_MANIFEST_BYTES {
        return Err("전송한 전사 목록의 크기가 잘못됐습니다.".into());
    }
    let mut json = vec![0; size as usize];
    input
        .read_exact(&mut json)
        .map_err(|error| error.to_string())?;
    let manifest: TransferManifest =
        serde_json::from_slice(&json).map_err(|error| error.to_string())?;
    let (audio, identity) = read_audio(library, input)?;
    manifest
        .validate_received_audio(identity)
        .map_err(|error| format!("전송한 음성과 전사를 확인하지 못했습니다. {error:?}"))?;
    Ok(ReceivedBundle { audio, manifest })
}

fn read_audio(
    library: &AudioLibrary,
    input: impl Read,
) -> Result<(StagedAudio, AudioIdentity), String> {
    let mut input = input.take(MAX_WAV_BYTES + 1);
    let mut file = library.scratch_file()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 65_536];
    let mut total = 0;
    loop {
        let count = input.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        total += count as u64;
        if total > MAX_WAV_BYTES {
            return Err("전송한 음성의 크기가 허용 범위를 넘었습니다.".into());
        }
        let chunk = &buffer[..count];
        hash.update(chunk);
        file.write_all(chunk).map_err(|error| error.to_string())?;
    }
    file.rewind().map_err(|error| error.to_string())?;
    let mut wav = hound::WavReader::new(BufReader::new(file)).map_err(|error| error.to_string())?;
    let samples = u64::from(wav.duration());
    if wav.spec() != canonical_spec() || total != WAV_HEADER_BYTES + samples * 2 {
        return Err("전송한 음성이 16kHz mono PCM16 WAV 형식과 맞지 않습니다.".into());
    }
    let mut writer = AudioWriter::new(library)?;
    for sample in wav.samples::<i16>() {
        writer.write(sample.map_err(|error| error.to_string())?)?;
    }
    let audio = writer.finish()?;
    Ok((
        audio,
        AudioIdentity {
            sha256: hash.finalize().into(),
            samples,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LibraryService;
    use seamone_core::{TimedText, handoff::TranscriptLine, review::SampleRange};
    use std::{fs, io::Cursor, path::Path};

    fn workspace() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-tests");
        fs::create_dir_all(&root).unwrap();
        tempfile::tempdir_in(root).unwrap()
    }

    fn source() -> (TransferManifest, Vec<u8>) {
        let mut bytes = Cursor::new(Vec::new());
        let mut wav = hound::WavWriter::new(&mut bytes, canonical_spec()).unwrap();
        for sample in 1..=32_i16 {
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
                    samples: 32,
                },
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

    fn bundle(path: &Path, manifest: &TransferManifest, wav: &[u8]) {
        let mut file = File::create(path).unwrap();
        let json = serde_json::to_vec(manifest).unwrap();
        file.write_all(MAGIC).unwrap();
        file.write_all(&u32::try_from(json.len()).unwrap().to_le_bytes())
            .unwrap();
        file.write_all(&json).unwrap();
        file.write_all(wav).unwrap();
    }

    #[test]
    fn picked_bundle_imports_audio_and_timing_without_any_training_eligibility() {
        let folder = workspace();
        let (manifest, wav) = source();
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
    fn cancelled_or_corrupt_pick_keeps_recordings_and_audio_empty() {
        let folder = workspace();
        let (manifest, mut wav) = source();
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
}
