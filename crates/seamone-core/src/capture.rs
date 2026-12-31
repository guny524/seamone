use alloc::string::String;
use serde::{Deserialize, Serialize};

/// Mono PCM16 uses two bytes per sample and 36 bytes of RIFF metadata after the size field.
pub const MAX_WAV_SAMPLES: u32 = (u32::MAX - 36) / 2;
/// Whole seconds that fit in one canonical WAV, for elapsed time display.
pub const MAX_RECORDING_SECONDS: u32 = MAX_WAV_SAMPLES / 16_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Unavailable,
    Idle,
    Starting {
        session_id: String,
    },
    Recording {
        session_id: String,
        elapsed_seconds: u32,
        #[serde(default)]
        tenth: u8,
        #[serde(default)]
        level: u8,
    },
    Paused {
        session_id: String,
        elapsed_seconds: u32,
        tenth: u8,
    },
    LimitReached {
        session_id: String,
    },
    Interrupted {
        session_id: String,
        elapsed_seconds: u32,
        reason: String,
    },
    Finishing {
        session_id: String,
    },
    Failed {
        message: String,
    },
}
