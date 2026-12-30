use seamone_runtime::LibraryService;
use tauri::{Runtime, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};

mod timed;

const PLAIN: &str = "본문만";
const TIMED: &str = "시각 포함";

pub(super) fn choose<R: Runtime>(
    window: &WebviewWindow<R>,
    library: &LibraryService,
    recording: &str,
) -> Result<Option<String>, String> {
    let choice = window
        .dialog()
        .message("저장한 글에 발화별 시작과 끝 시각을 넣을 수 있습니다. 화자를 알 수 없는 줄에는 ‘화자 미확정’이 표시됩니다.")
        .title("텍스트 파일 형식")
        .parent(window)
        .buttons(MessageDialogButtons::YesNoCancelCustom(
            PLAIN.into(),
            TIMED.into(),
            "취소".into(),
        ))
        .blocking_show_with_result();
    contents(library, recording, &choice)
}

fn contents(
    library: &LibraryService,
    recording: &str,
    choice: &MessageDialogResult,
) -> Result<Option<String>, String> {
    use MessageDialogResult::{Custom, No, Yes};

    let label = match choice {
        Yes => PLAIN,
        No => TIMED,
        Custom(label) => label.as_str(),
        _ => return Ok(None),
    };
    match label {
        PLAIN => library.export_text(recording).map(Some),
        TIMED => timed::transcript(|offset| library.segments(recording, offset)).map(Some),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::super::write_text_file;
    use super::*;
    use seamone_core::review::{Action, Request};
    use std::{fs, path::Path};
    use tauri_plugin_dialog::MessageDialogResult::{Cancel, Custom, No, Yes};

    fn folder() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-tests");
        fs::create_dir_all(&root).unwrap();
        tempfile::tempdir_in(root).unwrap()
    }

    #[test]
    fn draft_survives_reopen_and_both_file_formats_leave_review_untouched() {
        let temp = folder();
        let data = temp.path().join("library");
        let (library, segment) = seamone_runtime::test_support::transcribed(&data).unwrap();
        let id = &segment.recording_id;
        let draft = "잠깐만요,\n목요일이요.";
        let saved = library
            .review(
                &Request {
                    event_id: "export-draft".into(),
                    segment_id: segment.id.clone(),
                    expected_revision: segment.revision,
                    action: Action::SaveDraft { text: draft.into() },
                },
                None,
            )
            .unwrap();
        drop(library);

        let library = seamone_runtime::test_support::open(&data).unwrap();
        let timed = "[00:00:00.000–00:00:01.000] [화자 미확정] 잠깐만요, 목요일이요.";
        for (choice, expected) in [
            (Custom(PLAIN.into()), draft),
            (Yes, draft),
            (Custom(TIMED.into()), timed),
            (No, timed),
        ] {
            let text = contents(&library, id, &choice).unwrap().unwrap();
            assert_eq!(text, expected);
            let file = temp.path().join("회의.TXT");
            write_text_file(&file, &data, &text).unwrap();
            assert_eq!(fs::read(&file).unwrap(), expected.as_bytes());
        }
        assert_eq!(library.export_text(id).unwrap(), draft);
        let after = library.segments(id, 0).unwrap().segments;
        assert_eq!(after, [saved]);
        assert_eq!(after[0].machine_text, segment.machine_text);
        assert!(after[0].verified.is_none());
        assert_eq!(library.library().unwrap().pending_training, 0);
    }

    #[test]
    fn saved_speakers_reopen_and_export_without_naming_the_unconfirmed_line() {
        use seamone_core::TranscriptSegment;

        let temp = folder();
        let data = temp.path().join("library");
        let line = |end_ms, text: &str, speaker: Option<&str>| TranscriptSegment {
            start_ms: 200,
            end_ms,
            text: text.into(),
            speaker: speaker.map(str::to_owned),
            timing: None,
        };
        let (library, saved) = seamone_runtime::test_support::with_lines(
            &data,
            vec![
                line(800, "잠깐만요.", Some("B")),
                line(500, "둘 다 아닙니다.", None),
                line(900, "다음 회의는 금요일입니다.", Some("A")),
            ],
        )
        .unwrap();
        library
            .review(
                &Request {
                    event_id: "speaker-draft".into(),
                    segment_id: saved[0].id.clone(),
                    expected_revision: saved[0].revision,
                    action: Action::SaveDraft {
                        text: "잠깐만요,\n목요일이요.".into(),
                    },
                },
                None,
            )
            .unwrap();
        drop(library);

        let library = seamone_runtime::test_support::open(&data).unwrap();
        let id = &saved[0].recording_id;
        assert_eq!(
            contents(&library, id, &Custom(TIMED.into()))
                .unwrap()
                .unwrap(),
            "[00:00:00.200–00:00:00.900] [화자 A] 다음 회의는 금요일입니다.\n\
             [00:00:00.200–00:00:00.800] [화자 B] 잠깐만요, 목요일이요.\n\
             [00:00:00.200–00:00:00.500] [화자 미확정] 둘 다 아닙니다."
        );
        assert_eq!(
            contents(&library, id, &Custom(PLAIN.into()))
                .unwrap()
                .unwrap(),
            "잠깐만요,\n목요일이요.\n둘 다 아닙니다.\n다음 회의는 금요일입니다."
        );
    }

    #[test]
    fn cancelling_the_picker_or_getting_an_unrecognized_button_does_not_export() {
        let root = folder();
        let library = seamone_runtime::test_support::open(root.path()).unwrap();
        for choice in [
            Cancel,
            Custom("취소".into()),
            Custom("다른 응답".into()),
            MessageDialogResult::Ok,
        ] {
            assert_eq!(contents(&library, "meeting", &choice).unwrap(), None);
        }
    }

    #[test]
    fn text_file_destination_checks_also_apply_to_timed_text() {
        let root = folder();
        let data = root.path().join("library");
        fs::create_dir_all(&data).unwrap();
        let protected = data.join("private.txt");
        fs::write(&protected, "원본").unwrap();
        assert!(write_text_file(&protected, &data, "수정").is_err());
        let other = root.path().join("meeting.wav");
        assert!(write_text_file(&other, &data, "수정").is_err());
        assert!(!other.exists());
        #[cfg(unix)]
        {
            let link = root.path().join("link.txt");
            std::os::unix::fs::symlink(&protected, &link).unwrap();
            assert!(write_text_file(&link, &data, "수정").is_err());
        }
        assert_eq!(fs::read_to_string(&protected).unwrap(), "원본");
    }
}
