//! Data shared by a phone and a desktop during a direct recording handoff.

use crate::{
    TimedText,
    capture::MAX_RECORDING_SECONDS,
    review::{MAX_RECORDING_TEXT_BYTES, MAX_TEXT_BYTES, SAMPLE_RATE, SampleRange},
    valid_alignment,
};
use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

const MAX_TITLE_BYTES: usize = 256;
const MAX_TRANSCRIPT_LINES: usize = 10_000;
const MAGIC: [u8; 8] = *b"SEAMONE1";
const MAX_MANIFEST_BYTES: u32 = 8 * 1024 * 1024;

/// Number of bytes in the fixed version-one transfer header.
pub const BUNDLE_HEADER_BYTES: usize = MAGIC.len() + size_of::<u32>();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeaderError {
    UnsupportedFormat,
    InvalidManifestLength,
}

/// The version marker and little-endian length of a transfer manifest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleHeader(u32);

impl BundleHeader {
    /// # Errors
    /// Rejects empty and oversized manifests.
    pub fn new(manifest_bytes: u32) -> Result<Self, HeaderError> {
        if !(1..=MAX_MANIFEST_BYTES).contains(&manifest_bytes) {
            return Err(HeaderError::InvalidManifestLength);
        }
        Ok(Self(manifest_bytes))
    }

    /// # Errors
    /// Rejects unsupported versions and invalid manifest lengths.
    pub fn from_bytes(bytes: [u8; BUNDLE_HEADER_BYTES]) -> Result<Self, HeaderError> {
        let (magic, size) = bytes.split_at(MAGIC.len());
        if magic != MAGIC {
            return Err(HeaderError::UnsupportedFormat);
        }
        let size = <[u8; 4]>::try_from(size).map_err(|_| HeaderError::InvalidManifestLength)?;
        Self::new(u32::from_le_bytes(size))
    }

    #[must_use]
    pub fn to_bytes(self) -> [u8; BUNDLE_HEADER_BYTES] {
        let mut bytes = [0; BUNDLE_HEADER_BYTES];
        bytes[..MAGIC.len()].copy_from_slice(&MAGIC);
        bytes[MAGIC.len()..].copy_from_slice(&self.0.to_le_bytes());
        bytes
    }

    #[must_use]
    pub const fn manifest_bytes(self) -> u32 {
        self.0
    }
}

/// Identifies the complete normalized mono PCM16 WAV by its byte digest and 16 kHz sample count.
/// A receiver calculates these values from the actual WAV before validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioIdentity {
    pub sha256: [u8; 32],
    pub samples: u64,
}

/// An unreviewed transcript on the recording's 16 kHz sample axis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TranscriptLine {
    pub range: SampleRange,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<Vec<TimedText>>,
}

/// A display title and transcript bound to the audio the sender selected.
/// This type carries no local storage IDs, review decisions, or learning eligibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferManifest {
    pub title: String,
    pub audio: AudioIdentity,
    pub transcript: Vec<TranscriptLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidTitle,
    InvalidAudio,
    AudioMismatch,
    TranscriptTooLarge,
    InvalidTranscriptRange,
    InvalidAlignment,
}

/// A manifest checked against the identity computed from the received WAV.
#[derive(Debug, Clone, Copy)]
pub struct ValidatedManifest<'a>(&'a TransferManifest);

impl TransferManifest {
    /// Binds the transcript to the received audio and checks its time axis and size.
    ///
    /// # Errors
    /// Returns an error if the title, audio identity, transcript size, or timing is invalid.
    pub fn validate_received_audio(
        &self,
        received: AudioIdentity,
    ) -> Result<ValidatedManifest<'_>, Error> {
        if self.title.trim().is_empty()
            || self.title.len() > MAX_TITLE_BYTES
            || self.title.chars().any(char::is_control)
        {
            return Err(Error::InvalidTitle);
        }
        if !(1..=u64::from(MAX_RECORDING_SECONDS) * SAMPLE_RATE).contains(&received.samples) {
            return Err(Error::InvalidAudio);
        }
        if self.audio != received {
            return Err(Error::AudioMismatch);
        }
        if self.transcript.len() > MAX_TRANSCRIPT_LINES {
            return Err(Error::TranscriptTooLarge);
        }
        let mut previous_start = 0;
        let mut text_bytes = 0;
        for line in &self.transcript {
            if line.text.len() > MAX_TEXT_BYTES {
                return Err(Error::TranscriptTooLarge);
            }
            text_bytes += line.text.len();
            if text_bytes > MAX_RECORDING_TEXT_BYTES {
                return Err(Error::TranscriptTooLarge);
            }
            if line.range.start < previous_start
                || line.range.start > line.range.end
                || line.range.end > received.samples
            {
                return Err(Error::InvalidTranscriptRange);
            }
            if line
                .timing
                .as_ref()
                .is_some_and(|timing| !valid_alignment(timing, &line.text, line.range))
            {
                return Err(Error::InvalidAlignment);
            }
            previous_start = line.range.start;
        }
        Ok(ValidatedManifest(self))
    }
}

impl<'a> ValidatedManifest<'a> {
    #[must_use]
    pub const fn manifest(self) -> &'a TransferManifest {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn version_one_header_round_trips_and_rejects_invalid_lengths() {
        let header = BundleHeader::new(257).unwrap();
        assert_eq!(header.to_bytes(), *b"SEAMONE1\x01\x01\x00\x00");
        assert_eq!(BundleHeader::from_bytes(header.to_bytes()), Ok(header));
        assert_eq!(
            BundleHeader::from_bytes(*b"SEAMONE2\x01\x00\x00\x00"),
            Err(HeaderError::UnsupportedFormat)
        );
        assert_eq!(
            BundleHeader::from_bytes(*b"SEAMONE1\x00\x00\x00\x00"),
            Err(HeaderError::InvalidManifestLength)
        );
        assert!(BundleHeader::new(MAX_MANIFEST_BYTES).is_ok());
        assert!(BundleHeader::new(MAX_MANIFEST_BYTES + 1).is_err());
    }

    fn manifest() -> TransferManifest {
        TransferManifest {
            title: "회의".into(),
            audio: AudioIdentity {
                sha256: [35; 32],
                samples: 16_000,
            },
            transcript: vec![TranscriptLine {
                range: SampleRange {
                    start: 16,
                    end: 320,
                },
                text: "회의 시작".into(),
                timing: Some(vec![TimedText {
                    range: SampleRange {
                        start: 32,
                        end: 304,
                    },
                    text: "회의 시작".into(),
                }]),
            }],
        }
    }

    #[test]
    fn verifies_the_audio_identity_and_preserves_the_timed_transcript() {
        let expected = manifest();
        let wire = serde_json::to_vec(&expected).unwrap();
        let received: TransferManifest = serde_json::from_slice(&wire).unwrap();
        let validated = received.validate_received_audio(expected.audio).unwrap();
        assert_eq!(validated.manifest(), &expected);

        let other_file = AudioIdentity {
            sha256: [99; 32],
            ..expected.audio
        };
        assert_eq!(
            received.validate_received_audio(other_file).unwrap_err(),
            Error::AudioMismatch,
        );
    }

    #[test]
    fn rejects_transcripts_with_ranges_or_token_timing_outside_their_source() {
        let mut raw = manifest();
        raw.transcript[0].range.end = 16_001;
        assert_eq!(
            raw.validate_received_audio(raw.audio).unwrap_err(),
            Error::InvalidTranscriptRange,
        );

        let mut raw = manifest();
        raw.transcript[0].timing.as_mut().unwrap()[0].range.end = 321;
        assert_eq!(
            raw.validate_received_audio(raw.audio).unwrap_err(),
            Error::InvalidAlignment,
        );
    }

    #[test]
    fn rejects_review_and_learning_fields() {
        let mut wire = serde_json::to_value(manifest()).unwrap();
        wire["transcript"][0]["verified"] = json!({"revision": 1, "source": "accepted"});
        assert!(serde_json::from_value::<TransferManifest>(wire).is_err());

        let mut wire = serde_json::to_value(manifest()).unwrap();
        wire["eligible"] = json!(true);
        assert!(serde_json::from_value::<TransferManifest>(wire).is_err());
    }

    #[test]
    fn rejects_invalid_metadata_and_oversized_text() {
        let mut raw = manifest();
        raw.title = "회의\n로그".into();
        assert_eq!(
            raw.validate_received_audio(raw.audio).unwrap_err(),
            Error::InvalidTitle
        );

        let mut raw = manifest();
        raw.audio.samples = 0;
        assert_eq!(
            raw.validate_received_audio(raw.audio).unwrap_err(),
            Error::InvalidAudio
        );

        let mut raw = manifest();
        raw.transcript[0].text = "a".repeat(MAX_TEXT_BYTES + 1);
        assert_eq!(
            raw.validate_received_audio(raw.audio).unwrap_err(),
            Error::TranscriptTooLarge,
        );
    }
}
