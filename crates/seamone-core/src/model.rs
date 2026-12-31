//! First-run download of the pinned transcription model, shared by the desktop host and the UI.
use alloc::string::String;
use serde::{Deserialize, Serialize};

/// Byte length of the pinned Whisper small GGML file.
pub const MODEL_BYTES: u64 = 487_601_967;

/// The runtime's whole reason when a complete file is not the pinned model; the host deletes the
/// file only for this reason and keeps it for any other failure to record it.
pub const DIGEST_MISMATCH: &str = "받은 Whisper small 모델의 SHA-256이 고정한 값과 다릅니다.";

/// Where the transcription model stands; the host reports it and the UI only renders it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Download {
    /// This build has no transcription engine, so nothing is downloaded.
    Unavailable,
    /// No usable model yet and no transfer running; `received` bytes are kept for resuming.
    Missing {
        received: u64,
        total: u64,
    },
    Downloading {
        received: u64,
        total: u64,
    },
    Paused {
        received: u64,
        total: u64,
    },
    /// The connection failed; the host retries on its own and on `Action::Start`.
    WaitingForNetwork {
        received: u64,
        total: u64,
    },
    Failed {
        received: u64,
        total: u64,
        reason: String,
    },
    /// The file is complete and its SHA-256 is being checked.
    Verifying,
    Ready,
}

impl Download {
    /// Bytes on disk and the expected size while the model is not ready.
    #[must_use]
    pub const fn progress(&self) -> Option<(u64, u64)> {
        match self {
            Self::Missing { received, total }
            | Self::Downloading { received, total }
            | Self::Paused { received, total }
            | Self::WaitingForNetwork { received, total }
            | Self::Failed {
                received, total, ..
            } => Some((*received, *total)),
            Self::Unavailable | Self::Verifying | Self::Ready => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Start, resume, retry after a failure, or check the connection again.
    Start,
    Pause,
    /// Stop and delete the partial file.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlArgs {
    pub action: Action,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_states_serialize_with_a_state_tag_for_the_ui() {
        let value = serde_json::to_value(Download::Downloading {
            received: 3,
            total: MODEL_BYTES,
        })
        .unwrap();
        assert_eq!(
            value,
            serde_json::json!({"state": "downloading", "received": 3, "total": MODEL_BYTES})
        );
        assert_eq!(
            serde_json::to_value(Download::Ready).unwrap(),
            serde_json::json!({"state": "ready"})
        );
        assert_eq!(
            serde_json::from_value::<ControlArgs>(serde_json::json!({"action": "cancel"})).unwrap(),
            ControlArgs {
                action: Action::Cancel
            }
        );
        assert!(
            serde_json::from_value::<ControlArgs>(
                serde_json::json!({"action": "start", "url": "https://example.com"})
            )
            .is_err()
        );
    }

    #[test]
    fn only_unfinished_states_report_progress() {
        let failed = Download::Failed {
            received: 5,
            total: 9,
            reason: "디스크".into(),
        };
        assert_eq!(failed.progress(), Some((5, 9)));
        assert_eq!(Download::Verifying.progress(), None);
        assert_eq!(Download::Ready.progress(), None);
        assert_eq!(Download::Unavailable.progress(), None);
    }
}
