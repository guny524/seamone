//! Command names shared by the UI, native handler and Tauri permission generator.

use crate::{
    AppInfo,
    error_marks::{ErrorMark, ErrorMarkBatch, ErrorMarkPage},
    nearby::{Desktop, ReceiveStatus, SendStatus},
    playback::{Action, PreviewSpeed, Status},
    review::{
        LibraryPage, PlaybackReply, RecordingInfo, Request, SampleRange, Segment, SegmentPage,
    },
    speech::LanguageChoice,
};
use alloc::{string::String, vec::Vec};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// The existing top-level argument object for saving a review.
///
/// ```compile_fail,E0308
/// use seamone_core::ipc::SaveReview;
/// fn wrong_request() -> SaveReview {
///     SaveReview { request: "a segment ID", proof: None }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveReview {
    pub request: Request,
    pub proof: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentPlaybackArgs {
    pub segment_id: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingPlaybackArgs {
    pub recording_id: String,
    pub revision: u64,
    pub range: SampleRange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewArgs {
    pub recording_id: String,
    pub revision: u64,
    pub range: SampleRange,
    #[serde(default, skip_serializing_if = "is_default")]
    pub speed: PreviewSpeed,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlPlaybackArgs {
    pub session: String,
    pub action: Action,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EmptyArgs {}

/// 다음 받아쓰기부터 쓸 언어 설정, 자동이거나 언어 코드 하나다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetLanguageArgs {
    pub choice: LanguageChoice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingArgs {
    pub recording_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DictationText {
    Original,
    Cleaned,
    Inserted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CopyDictationTextArgs {
    pub recording_id: String,
    pub part: DictationText,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingPageArgs {
    pub recording_id: String,
    pub offset: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PauseRecordingArgs {
    pub session_id: String,
    pub paused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishRecordingArgs {
    pub session_id: String,
    pub save: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveErrorMarkArgs {
    pub mark: ErrorMark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveErrorMarksArgs {
    pub batch: ErrorMarkBatch,
}

/// The recording revision the phone shows and the desktop it goes to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartHandoffArgs {
    pub desktop_id: String,
    pub recording_id: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffArgs {
    pub session: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerHandoffArgs {
    pub session: String,
    pub accept: bool,
}

mod private {
    pub trait Sealed {}
}

/// A registered command whose request and response types are chosen by the catalog.
///
/// ```compile_fail,E0308
/// use seamone_core::ipc::{TypedCommand, command::PlayRecording, SegmentPlaybackArgs};
/// fn call<C: TypedCommand>(_: C::Args) {}
/// fn wrong_args(args: SegmentPlaybackArgs) {
///     call::<PlayRecording>(args);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use seamone_core::{ipc::{TypedCommand, command::PlayRecording}, review::PlaybackReply};
/// fn wrong_reply(reply: <PlayRecording as TypedCommand>::Reply) -> PlaybackReply {
///     reply
/// }
/// ```
///
/// ```compile_fail,E0277
/// use seamone_core::ipc::{EmptyArgs, TypedCommand};
/// struct UnregisteredCommand;
/// impl TypedCommand for UnregisteredCommand {
///     const NAME: &'static str = "unregistered_command";
///     type Args = EmptyArgs;
///     type Reply = ();
/// }
/// ```
///
/// ```compile_fail,E0308
/// use seamone_core::ipc::{TypedCommand, command::FinishRecording};
/// fn call<C: TypedCommand>(_: C::Args) {}
/// call::<FinishRecording>(serde_json::json!({"sessionId":"recording","save":true}));
/// ```
pub trait TypedCommand: private::Sealed {
    const NAME: &'static str;
    type Args: Serialize + DeserializeOwned;
    type Reply: Serialize + DeserializeOwned;
}

/// Supplies command variants and their native function identifiers to a consumer macro.
#[macro_export]
macro_rules! with_ipc_commands {
    ($consumer:ident) => {
        $consumer! {
            shared {
                GetAppInfo => get_app_info: EmptyArgs, AppInfo;
                CanEditReview => can_edit_review: EmptyArgs, bool;
                GetLibrary => get_library: EmptyArgs, LibraryPage;
                GetSegments => get_segments: RecordingPageArgs, SegmentPage;
                GetCleanupLabel => get_cleanup_label: RecordingArgs, $crate::dictation::CleanupLabel;
                ImportAudio => import_audio: EmptyArgs, Option<RecordingInfo>;
                GetCaptureStatus => get_capture_status: EmptyArgs, $crate::capture::Status;
                TranscribeRecording => transcribe_recording: RecordingArgs, Vec<Segment>;
                GetTranscriptionProgress => get_transcription_progress: RecordingPageArgs, Vec<String>;
                GetModelDownload => get_model_download: EmptyArgs, $crate::model::Download;
                ControlModelDownload => control_model_download: $crate::model::ControlArgs, $crate::model::Download;
                GetErrorMarks => get_error_marks: RecordingPageArgs, ErrorMarkPage;
                DismissInfo => dismiss_info: EmptyArgs, ();
                GetLanguage => get_language: EmptyArgs, Option<$crate::speech::LanguageChoice>;
                SetLanguage => set_language: SetLanguageArgs, ();
                GetSetup => get_setup: EmptyArgs, $crate::setup::Step;
                SetSetup => set_setup: $crate::setup::SetSetupArgs, ();
                ExportText => export_text: RecordingArgs, String;
                CopySavedText => copy_saved_text: RecordingArgs, ();
                CopyDictationText => copy_dictation_text: CopyDictationTextArgs, ();
                SaveTextFile => save_text_file: RecordingArgs, bool;
                GetPlayback => get_playback: SegmentPlaybackArgs, PlaybackReply;
                GetRecordingPlayback => get_recording_playback: RecordingPlaybackArgs, String;
                ControlPlayback => control_playback: ControlPlaybackArgs, Status;
                GetPlaybackStatus => get_playback_status: EmptyArgs, Status;
                PlayRecording => play_recording: PreviewArgs, Status;
                FindDesktops => find_desktops: EmptyArgs, Vec<Desktop>;
                StartHandoff => start_handoff: StartHandoffArgs, SendStatus;
                ConfirmHandoff => confirm_handoff: HandoffArgs, ();
                CancelHandoff => cancel_handoff: HandoffArgs, ();
                GetHandoffStatus => get_handoff_status: EmptyArgs, Option<SendStatus>;
            }
            desktop_capture {
                SaveCleanup => save_cleanup: $crate::dictation::SaveCleanup, $crate::dictation::CleanupLabel;
                SaveErrorMark => save_error_mark: SaveErrorMarkArgs, ();
                SaveErrorMarks => save_error_marks: SaveErrorMarksArgs, ();
                SaveReview => save_review: SaveReview, Segment;
                StartRecording => start_recording: EmptyArgs, $crate::capture::Status;
                PauseRecording => pause_recording: PauseRecordingArgs, $crate::capture::Status;
                FinishRecording => finish_recording: FinishRecordingArgs, Option<RecordingInfo>;
                StartReceiving => start_receiving: EmptyArgs, ReceiveStatus;
                StopReceiving => stop_receiving: EmptyArgs, Option<ReceiveStatus>;
                GetReceiveStatus => get_receive_status: EmptyArgs, Option<ReceiveStatus>;
                AnswerHandoff => answer_handoff: AnswerHandoffArgs, ();
                GetDictation => get_dictation: EmptyArgs, $crate::dictation::Response;
                GetDictationOptions => get_dictation_options: EmptyArgs, $crate::dictation::Options;
                SetDictationOptions => set_dictation_options: $crate::dictation::Options, ();
                CopyDictation => copy_dictation: EmptyArgs, ();
                CloseDictation => close_dictation: EmptyArgs, ();
                ResolveDictation => resolve_dictation: $crate::dictation::ResolveArgs, ();
                OpenDictation => open_dictation: $crate::dictation::OpenArgs, ();
                OpenSettings => open_settings: $crate::permission::OpenSettingsArgs, ();
                GetPermissions => get_permissions: EmptyArgs, $crate::permission::Permissions;
            }
        }
    };
}

macro_rules! define_commands {
    (shared { $($shared:ident => $handler:ident: $args:ty, $reply:ty;)* }
     desktop_capture { $($capture:ident => $capture_handler:ident: $capture_args:ty, $capture_reply:ty;)* }) => {
        pub const COMMAND_NAMES: &[&str] = &[
            $(<command::$shared as TypedCommand>::NAME,)*
            $(<command::$capture as TypedCommand>::NAME,)*
        ];

        pub mod command {
            $(pub enum $shared {})*
            $(pub enum $capture {})*
        }

        $(impl private::Sealed for command::$shared {}
        impl TypedCommand for command::$shared {
            const NAME: &'static str = stringify!($handler);
            type Args = $args;
            type Reply = $reply;
        })*

        $(impl private::Sealed for command::$capture {}
        impl TypedCommand for command::$capture {
            const NAME: &'static str = stringify!($capture_handler);
            type Args = $capture_args;
            type Reply = $capture_reply;
        })*
    };
}

with_ipc_commands!(define_commands);

#[cfg(test)]
mod tests {
    use super::{
        AnswerHandoffArgs, ControlPlaybackArgs, EmptyArgs, FinishRecordingArgs, HandoffArgs,
        RecordingArgs, RecordingPageArgs, RecordingPlaybackArgs, SaveErrorMarkArgs,
        SaveErrorMarksArgs, SaveReview, SegmentPlaybackArgs, StartHandoffArgs, TypedCommand,
        command,
    };
    use crate::{
        error_marks::{ErrorMark, ErrorMarkBatch, SpeakerLine, SpeakerRanges},
        playback::Action,
        review::SampleRange,
    };
    use serde_json::{from_value, json, to_value};

    #[test]
    fn save_review_preserves_top_level_arguments_and_optional_proof() {
        let request = json!({
            "event_id": "change",
            "segment_id": "segment",
            "expected_revision": 1,
            "action": {"kind": "save_draft", "text": "draft"}
        });
        for proof in [json!(null), json!("completed-playback")] {
            let body = json!({"request":request,"proof":proof});
            let args: SaveReview = from_value(body.clone()).unwrap();
            assert_eq!(to_value(args).unwrap(), body);
        }
        let omitted: SaveReview = from_value(json!({"request":request})).unwrap();
        assert!(omitted.proof.is_none());
    }

    fn assert_arguments<C: TypedCommand>(args: C::Args, expected: serde_json::Value) {
        assert_eq!(to_value(&args).unwrap(), expected);
        let decoded: C::Args = from_value(expected).unwrap();
        assert_eq!(to_value(decoded).unwrap(), to_value(args).unwrap());
    }

    #[test]
    fn playback_contracts_use_the_existing_json_keys_and_actions() {
        assert_arguments::<command::GetPlayback>(
            SegmentPlaybackArgs {
                segment_id: "segment".into(),
                revision: 3,
            },
            json!({"segmentId":"segment","revision":3}),
        );
        let recording = RecordingPlaybackArgs {
            recording_id: "recording".into(),
            revision: 3,
            range: SampleRange { start: 8, end: 16 },
        };
        let recording_json =
            json!({"recordingId":"recording","revision":3,"range":{"start":8,"end":16}});
        assert_arguments::<command::GetRecordingPlayback>(
            recording.clone(),
            recording_json.clone(),
        );
        let args = super::PreviewArgs {
            recording_id: recording.recording_id,
            revision: recording.revision,
            range: recording.range,
            speed: super::PreviewSpeed::Normal,
        };
        assert_arguments::<command::PlayRecording>(args.clone(), recording_json.clone());
        for (speed, wire) in [
            (super::PreviewSpeed::OnePointTwo, "1.2"),
            (super::PreviewSpeed::OnePointFive, "1.5"),
        ] {
            let mut expected = recording_json.clone();
            expected["speed"] = json!(wire);
            assert_arguments::<command::PlayRecording>(
                super::PreviewArgs {
                    speed,
                    ..args.clone()
                },
                expected,
            );
        }
        let mut invalid_speed = recording_json;
        invalid_speed["speed"] = json!("2");
        assert!(serde_json::from_value::<super::PreviewArgs>(invalid_speed).is_err());
        assert_arguments::<command::ControlPlayback>(
            ControlPlaybackArgs {
                session: "playback".into(),
                action: Action::Seek { at: 10 },
            },
            json!({"session":"playback","action":{"kind":"seek","at":10}}),
        );
        assert_arguments::<command::GetPlaybackStatus>(EmptyArgs {}, json!({}));
    }

    #[test]
    fn library_and_capture_contracts_preserve_the_existing_json() {
        assert_arguments::<command::GetLibrary>(EmptyArgs {}, json!({}));
        assert_arguments::<command::PauseRecording>(
            super::PauseRecordingArgs {
                session_id: "session".into(),
                paused: true,
            },
            json!({"sessionId":"session","paused":true}),
        );
        assert_arguments::<command::FinishRecording>(
            FinishRecordingArgs {
                session_id: "session".into(),
                save: true,
            },
            json!({"sessionId":"session","save":true}),
        );
        let page = RecordingPageArgs {
            recording_id: "recording".into(),
            offset: 32,
        };
        let page_json = json!({"recordingId":"recording","offset":32});
        assert_arguments::<command::GetSegments>(page.clone(), page_json.clone());
        assert_arguments::<command::GetTranscriptionProgress>(page.clone(), page_json.clone());
        assert_arguments::<command::GetErrorMarks>(page, page_json);
        let recording = RecordingArgs {
            recording_id: "recording".into(),
        };
        let recording_json = json!({"recordingId":"recording"});
        assert_arguments::<command::TranscribeRecording>(recording.clone(), recording_json.clone());
        assert_arguments::<command::ExportText>(recording.clone(), recording_json.clone());
        assert_arguments::<command::CopySavedText>(recording.clone(), recording_json.clone());
        assert_arguments::<command::SaveTextFile>(recording, recording_json);
    }

    #[test]
    fn handoff_contracts_name_the_desktop_recording_and_session() {
        assert_arguments::<command::FindDesktops>(EmptyArgs {}, json!({}));
        assert_arguments::<command::StartHandoff>(
            StartHandoffArgs {
                desktop_id: "192.168.0.2:47823".into(),
                recording_id: "recording".into(),
                revision: 3,
            },
            json!({"desktopId":"192.168.0.2:47823","recordingId":"recording","revision":3}),
        );
        let session = HandoffArgs {
            session: "transfer".into(),
        };
        assert_arguments::<command::ConfirmHandoff>(session.clone(), json!({"session":"transfer"}));
        assert_arguments::<command::CancelHandoff>(session, json!({"session":"transfer"}));
        assert_arguments::<command::AnswerHandoff>(
            AnswerHandoffArgs {
                session: "transfer".into(),
                accept: false,
            },
            json!({"session":"transfer","accept":false}),
        );
    }

    #[test]
    fn error_mark_arguments_preserve_the_existing_nested_json() {
        let range = SampleRange { start: 8, end: 16 };
        assert_arguments::<command::SaveErrorMark>(
            SaveErrorMarkArgs {
                mark: ErrorMark {
                    id: "event".into(),
                    recording_id: "recording".into(),
                    recording_revision: 3,
                    range,
                    speaker: None,
                },
            },
            json!({"mark":{"id":"event","recording_id":"recording","recording_revision":3,"range":{"start":8,"end":16}}}),
        );
        assert_arguments::<command::SaveErrorMarks>(
            SaveErrorMarksArgs {
                batch: ErrorMarkBatch {
                    id: "event".into(),
                    recording_id: "recording".into(),
                    recording_revision: 3,
                    ranges: vec![range],
                    speaker: None,
                    others: Vec::new(),
                },
            },
            json!({"batch":{"id":"event","recording_id":"recording","recording_revision":3,"ranges":[{"start":8,"end":16}]}}),
        );
    }

    #[test]
    fn one_error_mark_request_carries_every_marked_speaker() {
        let range = |start| SampleRange {
            start,
            end: start + 8,
        };
        assert_arguments::<command::SaveErrorMarks>(
            SaveErrorMarksArgs {
                batch: ErrorMarkBatch {
                    id: "event".into(),
                    recording_id: "recording".into(),
                    recording_revision: 3,
                    ranges: vec![range(8)],
                    speaker: Some(SpeakerLine::Named("B".into())),
                    others: vec![
                        SpeakerRanges {
                            ranges: vec![range(0), range(16)],
                            speaker: Some(SpeakerLine::Unknown),
                        },
                        SpeakerRanges {
                            ranges: vec![range(24)],
                            speaker: None,
                        },
                    ],
                },
            },
            json!({"batch":{"id":"event","recording_id":"recording","recording_revision":3,
            "ranges":[{"start":8,"end":16}],"speaker":{"named":"B"},
            "others":[
                {"ranges":[{"start":0,"end":8},{"start":16,"end":24}],"speaker":"unknown"},
                {"ranges":[{"start":24,"end":32}]},
            ]}}),
        );
    }
}
