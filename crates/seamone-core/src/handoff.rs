//! Data shared by a phone and a desktop during a direct recording handoff.

use crate::{
    TimedText,
    capture::MAX_WAV_SAMPLES,
    review::{MAX_RECORDING_TEXT_BYTES, MAX_TEXT_BYTES, RecordingInfo, SampleRange, Segment},
    speech::Language,
    valid_alignment,
};
use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize};

const MAX_TITLE_BYTES: usize = 256;
const MAX_TRANSCRIPT_LINES: usize = 10_000;
const MAGIC: [u8; 8] = *b"SEAMONE1";
const MAX_MANIFEST_BYTES: u32 = 8 * 1024 * 1024;
const WAV_HEADER_BYTES: u64 = 44;
const PCM_SAMPLE_BYTES: u64 = 2;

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

    /// # Errors
    /// Rejects an audio sample count outside the supported recording length.
    pub fn with_audio(self, audio: AudioIdentity) -> Result<BundleLayout, Error> {
        Ok(BundleLayout {
            header: self,
            wav_bytes: audio.wav_bytes()?,
        })
    }
}

/// The byte lengths of one complete version-one bundle and its WAV body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleLayout {
    header: BundleHeader,
    wav_bytes: u64,
}

impl BundleLayout {
    #[must_use]
    pub fn wire_header(self) -> [u8; BUNDLE_HEADER_BYTES] {
        self.header.to_bytes()
    }

    #[must_use]
    pub const fn wav_bytes(self) -> u64 {
        self.wav_bytes
    }

    #[must_use]
    pub fn content_length(self) -> u64 {
        BUNDLE_HEADER_BYTES as u64 + u64::from(self.header.manifest_bytes()) + self.wav_bytes
    }

    /// Finds the only layout with this audio and total length.
    ///
    /// # Errors
    /// Rejects an audio sample count or a manifest length outside the transfer format's limits.
    pub(crate) fn from_content_length(
        audio: AudioIdentity,
        content_length: u64,
    ) -> Result<Self, Error> {
        content_length
            .checked_sub(BUNDLE_HEADER_BYTES as u64 + audio.wav_bytes()?)
            .and_then(|bytes| u32::try_from(bytes).ok())
            .and_then(|bytes| BundleHeader::new(bytes).ok())
            .ok_or(Error::InvalidLength)?
            .with_audio(audio)
    }
}

pub(crate) fn is_valid_title(title: &str) -> bool {
    !title.trim().is_empty()
        && title.len() <= MAX_TITLE_BYTES
        && !title.chars().any(char::is_control)
}

pub(crate) fn check_transcript_count(lines: usize) -> Result<(), Error> {
    if lines > MAX_TRANSCRIPT_LINES {
        return Err(Error::TranscriptTooLarge);
    }
    Ok(())
}

/// Identifies the complete normalized mono PCM16 WAV by its byte digest and 16 kHz sample count.
/// A receiver calculates these values from the actual WAV before validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioIdentity {
    pub sha256: [u8; 32],
    pub samples: u64,
}

impl AudioIdentity {
    fn wav_bytes(self) -> Result<u64, Error> {
        if !(1..=u64::from(MAX_WAV_SAMPLES)).contains(&self.samples) {
            return Err(Error::InvalidAudio);
        }
        Ok(WAV_HEADER_BYTES + self.samples * PCM_SAMPLE_BYTES)
    }

    fn matches_sha256(&self, expected: &str) -> bool {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let (pairs, tail) = expected.as_bytes().as_chunks::<2>();
        pairs.len() == self.sha256.len()
            && tail.is_empty()
            && self.sha256.iter().zip(pairs).all(|(&byte, pair)| {
                *pair == [HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 15)]]
            })
    }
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
    /// The language the sender transcribed in. Without it the receiver can keep the text but not confirm it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    pub transcript: Vec<TranscriptLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidTitle,
    InvalidAudio,
    InvalidLength,
    AudioMismatch,
    TranscriptTooLarge,
    InvalidTranscriptRange,
    InvalidAlignment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrepareError {
    StaleRecording,
    DifferentRecordingTranscript,
    AudioIdentityMismatch,
    InvalidManifest(Error),
}

/// Metadata checked against the declared audio length, before receiving the WAV.
#[derive(Debug, Clone, Copy)]
pub struct CheckedMetadata<'a>(&'a TransferManifest);

impl<'a> CheckedMetadata<'a> {
    #[must_use]
    pub const fn audio(self) -> AudioIdentity {
        self.0.audio
    }

    /// Binds the checked metadata to the identity computed from the received WAV.
    ///
    /// # Errors
    /// Returns an error for an out-of-range sample count or a different audio identity.
    pub fn verify_audio(self, received: AudioIdentity) -> Result<ValidatedManifest<'a>, Error> {
        received.wav_bytes()?;
        if self.audio() != received {
            return Err(Error::AudioMismatch);
        }
        Ok(ValidatedManifest(self.0))
    }
}

/// A manifest checked against the identity computed from the received WAV.
#[derive(Debug, Clone, Copy)]
pub struct ValidatedManifest<'a>(&'a TransferManifest);

impl TransferManifest {
    /// Projects the selected recording and its current transcript into a transfer manifest.
    ///
    /// `stored_sha256` is the selected recording's saved lowercase hex digest.
    /// `audio` identifies the exact normalized WAV to send with the manifest.
    ///
    /// # Errors
    /// Rejects stale selections, a mismatched audio identity, transcript lines from another
    /// recording or revision, and metadata outside the transfer format's limits.
    pub fn for_recording(
        recording: &RecordingInfo,
        selected_revision: u64,
        stored_sha256: &str,
        audio: AudioIdentity,
        segments: &[Segment],
    ) -> Result<Self, PrepareError> {
        if recording.revision != selected_revision {
            return Err(PrepareError::StaleRecording);
        }
        if audio.samples != recording.samples || !audio.matches_sha256(stored_sha256) {
            return Err(PrepareError::AudioIdentityMismatch);
        }
        check_transcript_count(segments.len()).map_err(PrepareError::InvalidManifest)?;
        let transcript = segments
            .iter()
            .map(|segment| {
                if segment.recording_id != recording.id
                    || segment.recording_revision != selected_revision
                {
                    return Err(PrepareError::DifferentRecordingTranscript);
                }
                Ok(TranscriptLine {
                    range: segment.range,
                    text: segment.text.clone(),
                    timing: segment.display_timing().map(<[TimedText]>::to_vec),
                })
            })
            .collect::<Result<_, _>>()?;
        let manifest = Self {
            title: recording.name.clone(),
            audio,
            language: recording.language.clone(),
            transcript,
        };
        manifest
            .check_metadata()
            .map_err(PrepareError::InvalidManifest)?;
        Ok(manifest)
    }

    /// Binds the transcript to the received audio and checks its time axis and size.
    ///
    /// # Errors
    /// Returns an error if the title, audio identity, transcript size, or timing is invalid.
    pub fn validate_received_audio(
        &self,
        received: AudioIdentity,
    ) -> Result<ValidatedManifest<'_>, Error> {
        self.check_metadata()?.verify_audio(received)
    }

    /// Checks the declared audio length, title, and transcript before reading the audio.
    ///
    /// # Errors
    /// Returns an error for an invalid title, sample count, transcript size, or timing.
    pub fn check_metadata(&self) -> Result<CheckedMetadata<'_>, Error> {
        if !is_valid_title(&self.title) {
            return Err(Error::InvalidTitle);
        }
        self.audio.wav_bytes()?;
        check_transcript_count(self.transcript.len())?;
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
                || line.range.end > self.audio.samples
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
        Ok(CheckedMetadata(self))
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
    use crate::review::{Action, Request, Verdict};
    use serde_json::json;

    const STORED_SHA: &str = "2323232323232323232323232323232323232323232323232323232323232323";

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

    #[test]
    fn handoff_layout_calculates_wire_and_pcm_lengths_within_recording_bounds() {
        let header = BundleHeader::new(257).unwrap();
        let mut audio = manifest().audio;
        let layout = header.with_audio(audio).unwrap();
        assert_eq!(layout.wire_header(), header.to_bytes());
        assert_eq!(layout.wav_bytes(), 32_044);
        assert_eq!(layout.content_length(), 32_313);

        for samples in [0, u64::from(MAX_WAV_SAMPLES) + 1] {
            audio.samples = samples;
            assert_eq!(header.with_audio(audio), Err(Error::InvalidAudio));
        }
    }

    fn manifest() -> TransferManifest {
        TransferManifest {
            title: "회의".into(),
            audio: AudioIdentity {
                sha256: [35; 32],
                samples: 16_000,
            },
            language: Some(Language::parse("ko").unwrap()),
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

    fn selection(expected: &TransferManifest) -> (RecordingInfo, Segment) {
        let line = &expected.transcript[0];
        let recording = RecordingInfo {
            id: "local-recording".into(),
            name: expected.title.clone(),
            samples: expected.audio.samples,
            revision: 7,
            engine: "engine".into(),
            model: "model".into(),
            language: expected.language.clone(),
        };
        let segment = Segment {
            id: "local-segment".into(),
            recording_id: recording.id.clone(),
            recording_revision: recording.revision,
            revision: 1,
            range: line.range,
            speaker: None,
            machine_text: line.text.clone(),
            machine_timing: line.timing.clone(),
            text: line.text.clone(),
            verdict: None,
            needs_correction: false,
            error_marked_text: None,
            verified: None,
        };
        (recording, segment)
    }

    #[test]
    fn sender_keeps_current_timed_text_and_omits_local_review_and_recording_fields() {
        let expected = manifest();
        let (recording, segment) = selection(&expected);
        let verified = segment
            .apply(
                &Request {
                    event_id: "local-review".into(),
                    segment_id: segment.id.clone(),
                    expected_revision: segment.revision,
                    action: Action::Judge {
                        verdict: Verdict::Yes,
                    },
                },
                recording.samples,
            )
            .unwrap();
        assert!(verified.verified.is_some());
        let manifest = TransferManifest::for_recording(
            &recording,
            recording.revision,
            STORED_SHA,
            expected.audio,
            &[verified],
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(manifest).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }

    #[test]
    fn a_manifest_carries_a_known_language_code_or_none() {
        let mut manifest = manifest();
        let mut wire = serde_json::to_value(&manifest).unwrap();
        assert_eq!(wire["language"], "ko");
        wire["language"] = "korean".into();
        assert!(serde_json::from_value::<TransferManifest>(wire).is_err());

        manifest.language = None;
        let wire = serde_json::to_value(&manifest).unwrap();
        assert!(wire.get("language").is_none());
        assert_eq!(
            serde_json::from_value::<TransferManifest>(wire).unwrap(),
            manifest
        );
    }

    #[test]
    fn sender_rejects_stale_selection_and_audio_or_transcript_from_another_snapshot() {
        let expected = manifest();
        let (recording, segment) = selection(&expected);
        assert_eq!(
            TransferManifest::for_recording(&recording, 6, STORED_SHA, expected.audio, &[]),
            Err(PrepareError::StaleRecording)
        );
        let wrong_length = AudioIdentity {
            samples: 15_999,
            ..expected.audio
        };
        let wrong_digest = AudioIdentity {
            sha256: [42; 32],
            ..expected.audio
        };
        for audio in [wrong_length, wrong_digest] {
            assert_eq!(
                TransferManifest::for_recording(&recording, 7, STORED_SHA, audio, &[]),
                Err(PrepareError::AudioIdentityMismatch)
            );
        }
        for different in [
            Segment {
                recording_revision: 6,
                ..segment.clone()
            },
            Segment {
                recording_id: "another-recording".into(),
                ..segment
            },
        ] {
            assert_eq!(
                TransferManifest::for_recording(
                    &recording,
                    7,
                    STORED_SHA,
                    expected.audio,
                    &[different]
                ),
                Err(PrepareError::DifferentRecordingTranscript)
            );
        }
    }

    #[test]
    fn sender_drops_old_word_timing_when_the_saved_text_changes() {
        let expected = manifest();
        let (recording, mut segment) = selection(&expected);
        segment.text = "현재 저장된 전사".into();
        let sent =
            TransferManifest::for_recording(&recording, 7, STORED_SHA, expected.audio, &[segment])
                .unwrap();
        assert_eq!(sent.transcript[0].range, expected.transcript[0].range);
        assert_eq!(sent.transcript[0].text, "현재 저장된 전사");
        assert_eq!(sent.transcript[0].timing, None);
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
