//! The contract for finding a desktop on the same network and handing it one recording.
//!
//! A phone asks with [`Datagram::Find`] and every desktop that is waiting answers with
//! [`Datagram::Here`]. The rest runs as [`Message`]s on one encrypted connection. The two devices
//! have never met, so both screens show the same six digits before the phone names the recording,
//! and no audio leaves the phone until the desktop answers the [`Offer`].

use crate::{
    handoff::{
        AudioIdentity, BundleLayout, Error, TransferManifest, check_transcript_count,
        is_valid_title,
    },
    review::RecordingInfo,
};
use alloc::string::String;
use serde::{Deserialize, Serialize};

/// UDP port that answers questions and TCP port that receives one recording at a time.
pub const PORT: u16 = 47_823;

/// Multicast group inside the range RFC 2365 leaves to a single site.
pub const GROUP: [u8; 4] = [239, 255, 71, 83];

/// Upper bound of one encoded [`Message`].
pub const MAX_MESSAGE_BYTES: usize = 4096;

const MAX_NAME_CHARS: usize = 40;

/// The two datagrams of a search. An unknown version does not parse and gets no answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "seamone")]
pub enum Datagram {
    #[serde(rename = "find-1")]
    Find { question: String },
    #[serde(rename = "here-1")]
    Here {
        question: String,
        name: String,
        port: u16,
    },
}

/// Turns a name another device chose into one line that fits a list.
#[must_use]
pub fn display_name(raw: &str) -> String {
    let name: String = raw
        .trim()
        .trim_end_matches(".local")
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_NAME_CHARS)
        .collect();
    if name.trim().is_empty() {
        "이름 없는 기기".into()
    } else {
        name
    }
}

/// Everything the two devices say to each other, in order. The bundle itself follows an accepting
/// [`Message::Answer`] as exactly [`Offer::content_length`] raw bytes. The phone then says nothing
/// until the desktop has checked them, so a single byte more is an error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Message {
    /// The phone fixes its random number before it sees the desktop's, so neither side can steer
    /// the six digits.
    Commit {
        sender: String,
        commitment: [u8; 32],
    },
    Challenge {
        nonce: [u8; 32],
    },
    Reveal {
        nonce: [u8; 32],
    },
    Offer(Offer),
    Answer {
        accepted: bool,
    },
    /// The desktop has checked the whole bundle and has kept nothing yet.
    Ready,
    /// The phone's last word, which it sends only if the person has not cancelled. The desktop keeps
    /// nothing without it, and neither side can cancel after it.
    Keep,
    /// Also answers a bundle that failed the check, in place of [`Message::Ready`].
    Receipt {
        saved: bool,
    },
}

/// The recording the desktop is asked to accept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub title: String,
    pub audio: AudioIdentity,
    pub lines: usize,
    pub content_length: u64,
}

impl Offer {
    #[must_use]
    pub fn new(manifest: &TransferManifest, layout: BundleLayout) -> Self {
        Self {
            title: manifest.title.clone(),
            audio: manifest.audio,
            lines: manifest.transcript.len(),
            content_length: layout.content_length(),
        }
    }

    /// # Errors
    /// Rejects a title, transcript count, audio length or total length that no valid bundle can have.
    pub fn layout(&self) -> Result<BundleLayout, Error> {
        if !is_valid_title(&self.title) {
            return Err(Error::InvalidTitle);
        }
        check_transcript_count(self.lines)?;
        BundleLayout::from_content_length(self.audio, self.content_length)
    }

    /// Whether the received bundle is the recording the person accepted.
    #[must_use]
    pub fn describes(&self, manifest: &TransferManifest) -> bool {
        self.title == manifest.title
            && self.audio == manifest.audio
            && self.lines == manifest.transcript.len()
    }
}

/// A desktop that answered the last search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desktop {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SendStatus {
    pub session: String,
    pub step: SendStep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SendStep {
    Connecting,
    /// Waits for the person to confirm that the desktop shows the same digits.
    Comparing {
        code: String,
    },
    /// Waits for the person at the desktop.
    Waiting {
        code: String,
    },
    Sending {
        sent: u64,
        total: u64,
    },
    /// The phone has told the desktop to keep the recording and can no longer cancel.
    Saving,
    Saved,
    Declined,
    Cancelled,
    Failed {
        reason: String,
    },
}

impl SendStep {
    #[must_use]
    pub const fn is_over(&self) -> bool {
        matches!(
            self,
            Self::Saved | Self::Declined | Self::Cancelled | Self::Failed { .. }
        )
    }

    #[must_use]
    pub const fn can_cancel(&self) -> bool {
        !self.is_over() && !matches!(self, Self::Saving)
    }
}

/// What a desktop that is waiting for phones shows. The last visit stays until the next one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiveStatus {
    pub name: String,
    pub visit: Option<Visit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    pub session: String,
    pub sender: String,
    pub step: ReceiveStep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ReceiveStep {
    Comparing {
        code: String,
    },
    Offered {
        code: String,
        title: String,
        samples: u64,
        lines: usize,
    },
    Receiving {
        received: u64,
        total: u64,
    },
    /// The phone has agreed to the end and the desktop can no longer cancel.
    Saving,
    Saved {
        recording: RecordingInfo,
    },
    Declined,
    Cancelled,
    Failed {
        reason: String,
    },
}

impl ReceiveStep {
    #[must_use]
    pub const fn is_over(&self) -> bool {
        matches!(
            self,
            Self::Saved { .. } | Self::Declined | Self::Cancelled | Self::Failed { .. }
        )
    }

    /// Whether the person can still decline or cancel.
    #[must_use]
    pub const fn can_cancel(&self) -> bool {
        !self.is_over() && !matches!(self, Self::Saving)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handoff::BundleHeader;
    use serde_json::{from_value, json, to_value};

    fn manifest() -> TransferManifest {
        TransferManifest {
            title: "회의".into(),
            audio: AudioIdentity {
                sha256: [35; 32],
                samples: 16_000,
            },
            language: None,
            transcript: Vec::new(),
        }
    }

    fn offer() -> Offer {
        let manifest = manifest();
        let layout = BundleHeader::new(257)
            .unwrap()
            .with_audio(manifest.audio)
            .unwrap();
        Offer::new(&manifest, layout)
    }

    #[test]
    fn a_search_ignores_datagrams_of_another_version_or_program() {
        let find = Datagram::Find {
            question: "q".into(),
        };
        assert_eq!(
            to_value(&find).unwrap(),
            json!({"seamone":"find-1","question":"q"})
        );
        for other in [
            json!({"seamone":"find-2","question":"q"}),
            json!({"question":"q"}),
            json!({"alias":"phone","announce":true}),
        ] {
            assert!(from_value::<Datagram>(other).is_err());
        }
    }

    #[test]
    fn names_from_other_devices_stay_on_one_short_line() {
        assert_eq!(display_name(" 거실-맥.local "), "거실-맥");
        assert_eq!(display_name("가짜\n이름"), "가짜이름");
        assert_eq!(display_name(&"가".repeat(100)).chars().count(), 40);
        assert_eq!(display_name("\u{7}\n"), "이름 없는 기기");
    }

    #[test]
    fn an_offer_announces_only_lengths_a_valid_bundle_can_have() {
        let valid = offer();
        assert_eq!(
            valid.layout().unwrap().content_length(),
            valid.content_length
        );
        let wav_bytes = valid.layout().unwrap().wav_bytes();
        for content_length in [0, wav_bytes, wav_bytes + 12, u64::MAX] {
            let wrong = Offer {
                content_length,
                ..valid.clone()
            };
            assert_eq!(wrong.layout(), Err(Error::InvalidLength));
        }
        let unnamed = Offer {
            title: "회의\n로그".into(),
            ..valid.clone()
        };
        assert_eq!(unnamed.layout(), Err(Error::InvalidTitle));
        let mut endless = valid;
        endless.audio.samples = u64::MAX;
        assert_eq!(endless.layout(), Err(Error::InvalidAudio));
    }

    #[test]
    fn offers_reject_line_counts_that_no_valid_manifest_can_carry() {
        let valid = offer();
        for lines in [10_001, usize::MAX] {
            let impossible = Offer {
                lines,
                ..valid.clone()
            };
            assert_eq!(impossible.layout(), Err(Error::TranscriptTooLarge));
        }
    }

    #[test]
    fn offers_keep_zero_and_the_maximum_valid_transcript_count() {
        let mut manifest = manifest();
        for lines in [0, 10_000] {
            manifest.transcript.resize(
                lines,
                crate::handoff::TranscriptLine {
                    range: crate::review::SampleRange { start: 0, end: 1 },
                    text: "x".into(),
                    timing: None,
                },
            );
            assert!(manifest.check_metadata().is_ok());
            let manifest_bytes =
                u32::try_from(serde_json::to_vec(&manifest).unwrap().len()).unwrap();
            let layout = BundleHeader::new(manifest_bytes)
                .unwrap()
                .with_audio(manifest.audio)
                .unwrap();
            let announced = Offer::new(&manifest, layout);
            assert_eq!(announced.lines, lines);
            assert_eq!(announced.layout(), Ok(layout));
            assert!(announced.describes(&manifest));
        }
    }

    #[test]
    fn an_offer_describes_only_the_recording_it_was_made_from() {
        let accepted = offer();
        assert!(accepted.describes(&manifest()));
        let mut renamed = manifest();
        renamed.title = "다른 회의".into();
        let mut replaced = manifest();
        replaced.audio.sha256 = [36; 32];
        for other in [renamed, replaced] {
            assert!(!accepted.describes(&other));
        }
    }

    #[test]
    fn messages_keep_their_kind_beside_the_offer_fields() {
        let message = Message::Offer(offer());
        let wire = to_value(&message).unwrap();
        assert_eq!(wire["kind"], "offer");
        assert_eq!(wire["title"], "회의");
        assert_eq!(from_value::<Message>(wire).unwrap(), message);
    }

    #[test]
    fn the_last_words_before_saving_have_their_own_kinds() {
        assert_eq!(to_value(Message::Ready).unwrap(), json!({"kind":"ready"}));
        assert_eq!(to_value(Message::Keep).unwrap(), json!({"kind":"keep"}));
    }

    #[test]
    fn saving_is_neither_over_nor_open_to_cancelling() {
        assert!(!SendStep::Saving.is_over() && !SendStep::Saving.can_cancel());
        assert!(!ReceiveStep::Saving.is_over() && !ReceiveStep::Saving.can_cancel());
        let sent_all = SendStep::Sending { sent: 2, total: 2 };
        let received_all = ReceiveStep::Receiving {
            received: 2,
            total: 2,
        };
        assert!(sent_all.can_cancel() && received_all.can_cancel());
        assert!(!SendStep::Saved.can_cancel() && !ReceiveStep::Cancelled.can_cancel());
        assert_eq!(
            to_value(SendStep::Saving).unwrap(),
            json!({"state":"saving"})
        );
        assert_eq!(
            to_value(ReceiveStep::Saving).unwrap(),
            json!({"state":"saving"})
        );
    }

    #[test]
    fn the_longest_offer_fits_one_message() {
        let mut manifest = manifest();
        manifest.title = "\"".repeat(256);
        manifest.audio.sha256 = [255; 32];
        let offer = Offer {
            title: manifest.title,
            ..offer()
        };
        assert!(offer.layout().is_ok());
        let wire = serde_json::to_vec(&Message::Offer(offer)).unwrap();
        assert!(wire.len() <= MAX_MESSAGE_BYTES);
    }
}
