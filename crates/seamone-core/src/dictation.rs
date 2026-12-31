//! 전역 단축키로 켜고 끄는 받아쓰기, host 는 OS 단축키 이벤트를 [`Trigger`] 에 넘기고 나온 [`Command`] 만 실행한다.
use crate::cleanup_training::RecordingLanguage;
use crate::speech::Language;
use alloc::string::String;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// 이보다 오래 누른 채 있다가 떼면 뗄 때 끝낸다(누르고 말하기), 더 짧게 누르면 한 번 눌러 켠 것으로 본다.
pub const HOLD_TO_TALK_MS: u64 = 500;

/// host 가 넘기는 단축키 이벤트
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// 받아쓰기 단축키를 눌렀다, 누른 채 있으면 OS 가 되풀이해 보낼 수 있다
    Pressed,
    /// 받아쓰기 단축키를 뗐다
    Released,
    /// 듣는 동안 Esc 를 눌렀다
    Cancel,
}

/// host 가 실행할 일
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// 녹음을 시작한다
    Start,
    /// 녹음을 저장하고 받아쓴다
    Stop,
    /// 녹음을 저장하지 않고 버린다
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Listening { pressed_at: u64, down: bool },
    Busy,
}

/// 단축키 하나로 켜고 끄는 받아쓰기의 상태, 받아쓰는 동안 누른 키는 무시해 녹음 하나와 받아쓴 글 하나가 짝을 이룬다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trigger(State);

impl Default for Trigger {
    fn default() -> Self {
        Self::new()
    }
}

impl Trigger {
    #[must_use]
    pub const fn new() -> Self {
        Self(State::Idle)
    }

    /// 단축키 이벤트를 받아 host 가 할 일을 돌려준다, `at_ms` 는 host 의 단조 시계 값(밀리초)이다.
    #[must_use]
    pub fn key(&mut self, key: Key, at_ms: u64) -> Option<Command> {
        let (next, command) = match (self.0, key) {
            (State::Idle, Key::Pressed) => (
                State::Listening {
                    pressed_at: at_ms,
                    down: true,
                },
                Some(Command::Start),
            ),
            (State::Listening { down: false, .. }, Key::Pressed) => {
                (State::Busy, Some(Command::Stop))
            }
            (
                State::Listening {
                    pressed_at,
                    down: true,
                },
                Key::Released,
            ) if at_ms.saturating_sub(pressed_at) >= HOLD_TO_TALK_MS => {
                (State::Busy, Some(Command::Stop))
            }
            (State::Listening { pressed_at, .. }, Key::Released) => (
                State::Listening {
                    pressed_at,
                    down: false,
                },
                None,
            ),
            (State::Listening { .. }, Key::Cancel) => (State::Idle, Some(Command::Cancel)),
            (state, _) => (state, None),
        };
        self.0 = next;
        command
    }

    /// 듣는 중이다, host 는 이때만 Esc 를 전역 단축키로 등록한다.
    #[must_use]
    pub const fn listening(&self) -> bool {
        matches!(self.0, State::Listening { .. })
    }

    /// 시작에 실패했거나 받아쓰기가 끝났다, 다음 누름을 새 받아쓰기로 받는다.
    pub const fn reset(&mut self) {
        self.0 = State::Idle;
    }
}

/// 낱말 사이를 띄우지 않는 언어(중국어, 일본어, 타이어, 라오어, 버마어, 크메르어, 티베트어)
const UNSPACED: [&str; 7] = ["zh", "ja", "th", "lo", "my", "km", "bo"];

impl RecordingLanguage for Language {
    fn separates_words(&self) -> bool {
        !UNSPACED.contains(&self.code())
    }
}

/// 받아쓴 조각들을 입력칸에 넣을 글 하나로 잇는다, 낱말 사이를 띄우지 않는 언어는 붙이고 그 밖의 언어와 모르는 언어는 한 칸 띄운다.
#[must_use]
pub fn joined_text<'a>(
    pieces: impl IntoIterator<Item = &'a str>,
    language: Option<&Language>,
) -> String {
    let separator = if language.is_none_or(RecordingLanguage::separates_words) {
        " "
    } else {
        ""
    };
    let mut text = String::new();
    for piece in pieces
        .into_iter()
        .map(str::trim)
        .filter(|piece| !piece.is_empty())
    {
        if !text.is_empty() {
            text.push_str(separator);
        }
        text.push_str(piece);
    }
    text
}

/// 원문을 넣는 설정과 사용자가 입력칸에서 고친 글을 가져오는 설정은 독립적이다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub verbatim: bool,
    pub collect_edits: bool,
}

/// 음성 인식 엔진의 원문과 검사에 통과한 정리본을 분리한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transcript {
    pub raw: String,
    pub cleaned: Option<String>,
    pub outcome: crate::cleanup::Outcome,
}

impl Transcript {
    #[must_use]
    pub fn text(&self) -> &str {
        self.cleaned.as_deref().unwrap_or(&self.raw)
    }
}

/// 입력칸의 수정 제안과 사람이 저장한 정리본은 구분한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupLabel {
    pub transcript: Option<Transcript>,
    pub delivery: Option<crate::insert::Delivery>,
    pub field_draft: Option<String>,
    pub edited: Option<String>,
    pub revision: u64,
    pub confirmed: bool,
    pub stale: bool,
}

/// 화면을 연 뒤 한 조각이라도 바뀌었으면 정리본 저장을 거절한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    pub revision: u64,
}

impl From<&crate::review::Segment> for Source {
    fn from(line: &crate::review::Segment) -> Self {
        Self {
            id: line.id.clone(),
            revision: line.revision,
        }
    }
}

/// 원문과 승인 여부는 보관함에서 확인한다. 화면은 정리본과 자신이 본 버전만 보낸다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveCleanup {
    pub recording_id: String,
    pub recording_revision: u64,
    pub sources: Vec<Source>,
    pub expected_revision: u64,
    pub edited: String,
    pub confirm: bool,
}

/// 상태 막대에 보일 받아쓰기 단계
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case")]
pub enum Phase {
    /// 받아쓰기를 하고 있지 않다
    Idle,
    /// 아직 첫 음성 샘플을 받지 못했다
    Preparing,
    /// 녹음하고 있다
    Listening {
        elapsed_seconds: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tenth: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        level: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cancel_error: Option<String>,
    },
    /// 마이크를 닫고 녹음을 마무리하고 있다
    Stopping,
    /// 입력이 끊겼거나 저장하지 못한 녹음을 다시 저장하거나 취소할 수 있다
    SavePending { token: u64, message: String },
    /// 받아쓰기 모델을 아직 쓸 수 없다
    ModelPending { download: crate::model::Download },
    /// 마이크 권한을 켜야 한다
    MicrophoneDenied,
    /// 녹음을 저장하고 받아쓰고 있다
    Transcribing {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        latest: Option<String>,
    },
    /// 받아쓴 원문을 기기 안에서 정리하고 있다.
    Cleaning,
    /// 받아쓴 글과 그 글을 입력칸에 넣은 결과
    Done {
        text: String,
        delivery: crate::insert::Delivery,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<crate::cleanup::Outcome>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        original: Option<String>,
    },
    /// 시작, 저장, 받아쓰기 가운데 하나가 실패했다
    Failed { message: String },
    /// 듣는 중에 사용자가 취소해 녹음을 저장하지 않았다
    Cancelled,
}

/// 상태 막대에 보인 한 번의 저장 요청에만 유효한 선택이다. 녹음 번호는 host가 보관한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolveArgs {
    pub token: u64,
    pub save: bool,
}

/// 상태 막대에서 현재 표시된 결과를 열 때 쓰는 표식. 녹음 번호와 경로는 받지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenArgs {
    pub token: u64,
}

/// 메인 창이 보관함을 다시 읽거나 요청한 녹음을 한 번 열 때 확인하는 변경 번호다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryChange {
    pub revision: u64,
    pub open: Option<String>,
}

/// 상태 막대에는 단계만 보낸다. 보관함 변경 사항은 메인 창만 받는다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    #[serde(flatten)]
    pub phase: Phase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<LibraryChange>,
}

impl Phase {
    /// 녹음을 마치거나 저장할지 정해야 하므로 다음 받아쓰기나 결과 닫기를 받을 수 없다.
    #[must_use]
    pub const fn busy(&self) -> bool {
        matches!(
            self,
            Self::Preparing
                | Self::Listening { .. }
                | Self::Stopping
                | Self::SavePending { .. }
                | Self::Transcribing { .. }
                | Self::Cleaning
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, HOLD_TO_TALK_MS, Key, Phase, Trigger, UNSPACED, joined_text};
    use crate::speech::Language;

    #[test]
    fn pieces_join_with_spaces_except_for_languages_without_word_spacing() {
        let korean = Language::parse("ko").unwrap();
        let japanese = Language::parse("ja").unwrap();
        assert_eq!(
            joined_text(
                ["안녕하세요.", " 회의 자료를 보냅니다. ", ""],
                Some(&korean)
            ),
            "안녕하세요. 회의 자료를 보냅니다."
        );
        assert_eq!(
            joined_text(["こんにちは。", "資料を送ります。"], Some(&japanese)),
            "こんにちは。資料を送ります。"
        );
        assert_eq!(joined_text(["hello", "world"], None), "hello world");
        assert_eq!(joined_text([" ", ""], None), "");
        for code in UNSPACED {
            assert!(Language::parse(code).is_ok(), "{code}");
        }
    }

    #[test]
    fn a_tap_starts_and_a_second_tap_stops() {
        let mut trigger = Trigger::new();
        assert_eq!(trigger.key(Key::Pressed, 0), Some(Command::Start));
        assert!(trigger.listening());
        assert_eq!(trigger.key(Key::Released, HOLD_TO_TALK_MS - 1), None);
        assert!(trigger.listening());
        assert_eq!(trigger.key(Key::Released, 4_000), None);
        assert_eq!(trigger.key(Key::Pressed, 5_000), Some(Command::Stop));
        assert!(!trigger.listening());
    }

    #[test]
    fn holding_past_the_threshold_stops_on_release_and_repeats_do_not_restart() {
        let mut trigger = Trigger::new();
        assert_eq!(trigger.key(Key::Pressed, 100), Some(Command::Start));
        assert_eq!(trigger.key(Key::Pressed, 130), None);
        assert_eq!(trigger.key(Key::Pressed, 160), None);
        assert_eq!(
            trigger.key(Key::Released, 100 + HOLD_TO_TALK_MS),
            Some(Command::Stop)
        );
    }

    #[test]
    fn escape_cancels_only_while_listening() {
        let mut trigger = Trigger::new();
        assert_eq!(trigger.key(Key::Cancel, 0), None);
        assert_eq!(trigger.key(Key::Released, 0), None);
        assert_eq!(trigger.key(Key::Pressed, 10), Some(Command::Start));
        assert_eq!(trigger.key(Key::Cancel, 20), Some(Command::Cancel));
        assert!(!trigger.listening());
        assert_eq!(trigger.key(Key::Pressed, 30), Some(Command::Start));
    }

    #[test]
    fn keys_wait_until_the_host_resets_after_stopping() {
        let mut trigger = Trigger::new();
        assert_eq!(trigger.key(Key::Pressed, 0), Some(Command::Start));
        assert_eq!(trigger.key(Key::Released, 10), None);
        assert_eq!(trigger.key(Key::Pressed, 20), Some(Command::Stop));
        assert_eq!(trigger.key(Key::Released, 30), None);
        assert_eq!(trigger.key(Key::Pressed, 40), None);
        assert_eq!(trigger.key(Key::Cancel, 50), None);
        trigger.reset();
        assert_eq!(trigger.key(Key::Pressed, 60), Some(Command::Start));
    }

    #[test]
    fn phases_serialize_with_a_phase_tag() {
        assert_eq!(
            serde_json::to_value(Phase::Listening {
                elapsed_seconds: 3,
                tenth: None,
                level: None,
                cancel_error: None
            })
            .unwrap(),
            serde_json::json!({"phase": "listening", "elapsed_seconds": 3})
        );
        assert_eq!(
            serde_json::to_value(Phase::Done {
                text: "안녕하세요".into(),
                delivery: crate::insert::Delivery::NoField,
                token: None,
                outcome: None,
                original: None,
            })
            .unwrap(),
            serde_json::json!({"phase": "done", "text": "안녕하세요", "delivery": "no_field"})
        );
        assert_eq!(
            serde_json::from_value::<Phase>(serde_json::json!({"phase": "transcribing"})).unwrap(),
            Phase::Transcribing { latest: None }
        );
        let phase = Phase::Transcribing {
            latest: Some("마지막 줄".into()),
        };
        assert!(phase.busy());
        assert_eq!(
            serde_json::to_value(phase).unwrap(),
            serde_json::json!({"phase":"transcribing","latest":"마지막 줄"})
        );
    }
}
