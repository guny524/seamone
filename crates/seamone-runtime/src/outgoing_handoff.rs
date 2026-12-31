//! A selected recording revision becomes one transfer bundle whose WAV is read from the library file while it is sent.

use crate::{audio::canonical_spec, store::Store};
use seamone_core::{
    handoff::{AudioIdentity, BundleHeader, PrepareError, TransferManifest},
    nearby::Offer,
    review::{RecordingInfo, Segment},
};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Chain, Cursor, ErrorKind, Read, Seek, Take},
};

/// The recording, its transcript rows, its stored digest and an open handle to its WAV, read under one library lock.
pub(crate) struct Selection {
    recording: RecordingInfo,
    segments: Vec<Segment>,
    stored_sha256: String,
    audio: File,
}

impl Selection {
    pub(crate) fn read(store: &Store, id: &str) -> Result<Self, String> {
        let recording = store.recording(id)?;
        let audio = File::open(store.audio.existing_path(id)?)
            .map_err(|error| format!("보관함의 음성 원본을 열지 못했습니다. {error}"))?;
        Ok(Self {
            recording,
            segments: store.segments(id)?,
            stored_sha256: store.recording_sha256(id)?,
            audio,
        })
    }

    /// Hashes the open WAV and refuses every mismatch before the bundle can yield a byte.
    pub(crate) fn into_bundle(self, revision: u64) -> Result<HandoffStream, String> {
        let Self {
            recording,
            segments,
            stored_sha256,
            mut audio,
        } = self;
        let (identity, wav_bytes) = identify(&mut audio)?;
        let manifest = TransferManifest::for_recording(
            &recording,
            revision,
            &stored_sha256,
            identity,
            &segments,
        )
        .map_err(refusal)?;
        let json = serde_json::to_vec(&manifest).map_err(|error| error.to_string())?;
        let header = u32::try_from(json.len())
            .ok()
            .and_then(|bytes| BundleHeader::new(bytes).ok())
            .ok_or("보낼 전사 목록이 전송 묶음의 크기 제한을 넘었습니다.")?;
        let layout = header.with_audio(manifest.audio).map_err(|error| {
            format!("보낼 음성의 샘플 수가 허용 범위를 벗어났습니다. {error:?}")
        })?;
        if wav_bytes != layout.wav_bytes() {
            return Err("보관함 음성의 길이가 전송 형식과 다릅니다.".into());
        }
        audio.rewind().map_err(|error| error.to_string())?;
        let mut head = layout.wire_header().to_vec();
        head.extend_from_slice(&json);
        Ok(HandoffStream {
            offer: Offer::new(&manifest, layout),
            body: Cursor::new(head).chain(audio.take(layout.wav_bytes())),
        })
    }
}

/// Exactly `content_length` bytes: the version header, the manifest and the WAV read from disk.
pub struct HandoffStream {
    offer: Offer,
    body: Chain<Cursor<Vec<u8>>, Take<File>>,
}

impl HandoffStream {
    #[must_use]
    pub const fn content_length(&self) -> u64 {
        self.offer.content_length
    }

    pub(crate) fn offer(&self) -> Offer {
        self.offer.clone()
    }
}

impl Read for HandoffStream {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let count = self.body.read(output)?;
        if count == 0 && !output.is_empty() && self.body.get_ref().1.limit() > 0 {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "보관함 음성이 보내는 중에 짧아졌습니다.",
            ));
        }
        Ok(count)
    }
}

fn identify(audio: &mut File) -> Result<(AudioIdentity, u64), String> {
    let samples = {
        let wav = hound::WavReader::new(&mut *audio)
            .map_err(|error| format!("보관함 음성을 읽지 못했습니다. {error}"))?;
        if wav.spec() != canonical_spec() {
            return Err("보관함 음성이 16kHz mono PCM16 WAV가 아닙니다.".into());
        }
        u64::from(wav.duration())
    };
    audio.rewind().map_err(|error| error.to_string())?;
    let mut digest = Sha256::new();
    let bytes = io::copy(audio, &mut digest).map_err(|error| error.to_string())?;
    Ok((
        AudioIdentity {
            sha256: digest.finalize().into(),
            samples,
        },
        bytes,
    ))
}

fn refusal(error: PrepareError) -> String {
    match error {
        PrepareError::StaleRecording => seamone_core::review::Error::StaleRevision.to_string(),
        PrepareError::AudioIdentityMismatch => {
            "보관함의 음성 파일이 저장한 원본과 다릅니다.".into()
        }
        PrepareError::DifferentRecordingTranscript => {
            "선택한 녹음 판본과 다른 전사가 섞였습니다. 목록을 새로 불러오세요.".into()
        }
        PrepareError::InvalidManifest(error) => {
            format!("보낼 전사 목록을 만들지 못했습니다. {error:?}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store_tests::Fixture;
    use std::fs;

    #[test]
    fn refuses_a_stored_wav_whose_bytes_exceed_the_transfer_layout() {
        let fixture = Fixture::new();
        let mut wav = fs::read(&fixture.source).unwrap();
        wav.extend_from_slice(b"LIST\x04\x00\x00\x00note");
        let path = fixture.root.join("trailing.wav");
        fs::write(&path, &wav).unwrap();
        let selection = Selection {
            recording: RecordingInfo {
                id: "trailing".into(),
                name: "회의".into(),
                samples: 16_000,
                revision: 1,
                engine: "test".into(),
                model: String::new(),
                language: None,
            },
            segments: Vec::new(),
            stored_sha256: format!("{:x}", Sha256::digest(&wav)),
            audio: File::open(&path).unwrap(),
        };
        let error = selection.into_bundle(1).err().unwrap();
        assert!(error.contains("길이가 전송 형식과 다릅니다"), "{error}");
    }
}
