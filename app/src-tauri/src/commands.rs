use seamone_core::{
    ipc::{TypedCommand, command},
    review::RecordingInfo,
};
use seamone_runtime::LibraryService;
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::{DialogExt, FileAccessMode, FilePath, PickerMode};

/// Capabilities restrict these commands to bundled content; this also rejects other windows and navigation.
pub(super) fn trusted<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), String> {
    let url = window.url().map_err(|e| e.to_string())?;
    let local = (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
        || (matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost"));
    let development = cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str() == Some("localhost")
        && url.port() == Some(1420);
    if window.label() != "main" || !(local || development) {
        return Err("이 창에서는 보관함에 접근할 수 없습니다.".into());
    }
    Ok(())
}

fn managed_library<C: TypedCommand, R: Runtime>(
    window: &WebviewWindow<R>,
) -> Result<State<'_, LibraryService>, String> {
    window.try_state().ok_or_else(|| {
        format!(
            "state not managed for field `state` on command `{}`. You must call `.manage()` before using this command",
            C::NAME
        )
    })
}

pub(super) async fn get_app_info<R: Runtime>(
    _window: WebviewWindow<R>,
    _args: <command::GetAppInfo as TypedCommand>::Args,
) -> Result<<command::GetAppInfo as TypedCommand>::Reply, String> {
    Ok(seamone_core::app_info())
}

pub(super) async fn can_edit_review<R: Runtime>(
    _window: WebviewWindow<R>,
    _args: <command::CanEditReview as TypedCommand>::Args,
) -> Result<<command::CanEditReview as TypedCommand>::Reply, String> {
    Ok(cfg!(native_capture))
}

pub(super) async fn get_library<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetLibrary as TypedCommand>::Args,
) -> Result<<command::GetLibrary as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetLibrary, _>(&window)?;
    state.library()
}

pub(super) async fn get_segments<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::GetSegments as TypedCommand>::Args,
) -> Result<<command::GetSegments as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetSegments, _>(&window)?;
    state.segments(&args.recording_id, args.offset)
}

pub(super) async fn import_audio<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::ImportAudio as TypedCommand>::Args,
) -> Result<<command::ImportAudio as TypedCommand>::Reply, String> {
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = pick_audio(&window) else {
            return Ok(None);
        };
        trusted(&window)?;
        import_selected(&app, &window, path).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
pub struct TestAudioPicker(pub std::sync::Mutex<std::collections::VecDeque<Option<FilePath>>>);

fn pick_audio<R: Runtime>(window: &WebviewWindow<R>) -> Option<FilePath> {
    #[cfg(test)]
    if let Some(picker) = window.app_handle().try_state::<TestAudioPicker>() {
        return picker.0.lock().unwrap().pop_front().flatten();
    }
    pick_audio_dialog(window)
}

fn pick_audio_dialog<R: Runtime>(window: &WebviewWindow<R>) -> Option<FilePath> {
    let dialog = window
        .app_handle()
        .dialog()
        .file()
        .add_filter("WAV, MP3, AAC-LC M4A", &["wav", "mp3", "m4a"])
        .set_picker_mode(PickerMode::Document)
        .set_file_access_mode(FileAccessMode::Scoped);
    #[cfg(all(desktop, feature = "desktop-whisper"))]
    let dialog = dialog.add_filter("Seamone 음성과 전사 묶음", &["seamone"]);
    #[cfg(desktop)]
    let dialog = dialog.set_parent(window);
    dialog.blocking_pick_file()
}

fn import_selected<R: Runtime>(
    app: &AppHandle<R>,
    window: &WebviewWindow<R>,
    selection: FilePath,
) -> Result<RecordingInfo, String> {
    let service = app.state::<LibraryService>();
    #[cfg(mobile)]
    if let FilePath::Url(url) = &selection {
        use tauri_plugin_fs::{FsExt, OpenOptions};
        let fs = app.fs();
        let mut options = OpenOptions::new();
        options.read(true);
        let input = fs
            .open(selection.clone(), options)
            .map_err(|e| format!("선택한 음성 파일을 열지 못했습니다. {e}"));
        #[cfg(target_os = "ios")]
        {
            let source = url
                .to_file_path()
                .map_err(|()| "선택한 파일 경로를 읽지 못했습니다.".to_string());
            let result = source.and_then(|source| {
                input
                    .and_then(|file| service.import_file(&source, file, || trusted(window).is_ok()))
            });
            let _ = fs.stop_accessing_security_scoped_resource(selection);
            return result;
        }
        #[cfg(target_os = "android")]
        if url.scheme() == "content" {
            return service.import_stream("가져온 음성".into(), input?, || {
                trusted(window).is_ok()
            });
        }
    }
    let path = selection
        .into_path()
        .map_err(|e| format!("선택한 파일 경로를 읽지 못했습니다. {e}"))?;
    service.import_path(&path, || trusted(window).is_ok())
}

pub(super) async fn get_capture_status<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetCaptureStatus as TypedCommand>::Args,
) -> Result<<command::GetCaptureStatus as TypedCommand>::Reply, String> {
    Ok(window.state::<LibraryService>().capture_status())
}

#[cfg(native_capture)]
pub(super) async fn start_recording<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::StartRecording as TypedCommand>::Args,
) -> Result<<command::StartRecording as TypedCommand>::Reply, String> {
    window.state::<LibraryService>().start_recording()
}

#[cfg(native_capture)]
pub(super) async fn finish_recording<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::FinishRecording as TypedCommand>::Args,
) -> Result<<command::FinishRecording as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || {
        window
            .state::<LibraryService>()
            .finish_recording(&args.session_id, args.save)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn transcribe_recording<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::TranscribeRecording as TypedCommand>::Args,
) -> Result<<command::TranscribeRecording as TypedCommand>::Reply, String> {
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<LibraryService>().transcribe(&args.recording_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn select_model<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::SelectModel as TypedCommand>::Args,
) -> Result<<command::SelectModel as TypedCommand>::Reply, String> {
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || {
        if !LibraryService::inference_available() { return Err("이 설치본에는 Whisper 엔진이 없습니다. desktop-whisper feature로 만든 데스크톱 설치본을 사용하세요.".into()); }
        let Some(path) = app.dialog().file().add_filter("Whisper small GGML", &["bin"]).blocking_pick_file() else { return Ok(false); };
        app.state::<LibraryService>().select_model(&path.into_path().map_err(|e| e.to_string())?)?;
        Ok(true)
    }).await.map_err(|e| e.to_string())?
}

pub(super) async fn get_playback<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::GetPlayback as TypedCommand>::Args,
) -> Result<<command::GetPlayback as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || {
        window
            .state::<LibraryService>()
            .playback(&args.segment_id, args.revision)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn get_recording_playback<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::GetRecordingPlayback as TypedCommand>::Args,
) -> Result<<command::GetRecordingPlayback as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetRecordingPlayback, _>(&window)?;
    state.recording_playback(&args.recording_id, args.revision, args.range)
}

pub(super) async fn get_error_marks<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::GetErrorMarks as TypedCommand>::Args,
) -> Result<<command::GetErrorMarks as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetErrorMarks, _>(&window)?;
    state.error_marks(&args.recording_id, args.offset)
}

#[cfg(native_capture)]
pub(super) async fn save_error_mark<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SaveErrorMark as TypedCommand>::Args,
) -> Result<<command::SaveErrorMark as TypedCommand>::Reply, String> {
    let state = managed_library::<command::SaveErrorMark, _>(&window)?;
    state.save_error_mark(&args.mark)
}

#[cfg(native_capture)]
pub(super) async fn save_error_marks<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SaveErrorMarks as TypedCommand>::Args,
) -> Result<<command::SaveErrorMarks as TypedCommand>::Reply, String> {
    let state = managed_library::<command::SaveErrorMarks, _>(&window)?;
    state.save_error_marks(&args.batch)
}

pub(super) async fn control_playback<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::ControlPlayback as TypedCommand>::Args,
) -> Result<<command::ControlPlayback as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || {
        window
            .state::<LibraryService>()
            .control_playback(&args.session, args.action)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn get_playback_status<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetPlaybackStatus as TypedCommand>::Args,
) -> Result<<command::GetPlaybackStatus as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || window.state::<LibraryService>().playback_status())
        .await
        .map_err(|e| e.to_string())?
}

pub(super) async fn play_recording<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::PlayRecording as TypedCommand>::Args,
) -> Result<<command::PlayRecording as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || {
        window.state::<LibraryService>().play_recording(
            &args.recording_id,
            args.revision,
            args.range,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn find_desktops<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::FindDesktops as TypedCommand>::Args,
) -> Result<<command::FindDesktops as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || window.state::<LibraryService>().find_desktops())
        .await
        .map_err(|e| e.to_string())?
}

pub(super) async fn start_handoff<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::StartHandoff as TypedCommand>::Args,
) -> Result<<command::StartHandoff as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || {
        window.state::<LibraryService>().start_handoff(
            &args.desktop_id,
            &args.recording_id,
            args.revision,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn confirm_handoff<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::ConfirmHandoff as TypedCommand>::Args,
) -> Result<<command::ConfirmHandoff as TypedCommand>::Reply, String> {
    let state = managed_library::<command::ConfirmHandoff, _>(&window)?;
    state.confirm_handoff(&args.session)
}

pub(super) async fn cancel_handoff<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::CancelHandoff as TypedCommand>::Args,
) -> Result<<command::CancelHandoff as TypedCommand>::Reply, String> {
    let state = managed_library::<command::CancelHandoff, _>(&window)?;
    state.cancel_handoff(&args.session)
}

pub(super) async fn get_handoff_status<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetHandoffStatus as TypedCommand>::Args,
) -> Result<<command::GetHandoffStatus as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetHandoffStatus, _>(&window)?;
    Ok(state.handoff_status())
}

#[cfg(native_capture)]
pub(super) async fn start_receiving<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::StartReceiving as TypedCommand>::Args,
) -> Result<<command::StartReceiving as TypedCommand>::Reply, String> {
    let state = managed_library::<command::StartReceiving, _>(&window)?;
    state.start_receiving()
}

#[cfg(native_capture)]
pub(super) async fn stop_receiving<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::StopReceiving as TypedCommand>::Args,
) -> Result<<command::StopReceiving as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || window.state::<LibraryService>().stop_receiving())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(native_capture)]
pub(super) async fn get_receive_status<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetReceiveStatus as TypedCommand>::Args,
) -> Result<<command::GetReceiveStatus as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetReceiveStatus, _>(&window)?;
    Ok(state.receive_status())
}

#[cfg(native_capture)]
pub(super) async fn answer_handoff<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::AnswerHandoff as TypedCommand>::Args,
) -> Result<<command::AnswerHandoff as TypedCommand>::Reply, String> {
    let state = managed_library::<command::AnswerHandoff, _>(&window)?;
    state.answer_handoff(&args.session, args.accept)
}

#[cfg(native_capture)]
pub(super) async fn save_review<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SaveReview as TypedCommand>::Args,
) -> Result<<command::SaveReview as TypedCommand>::Reply, String> {
    let state = managed_library::<command::SaveReview, _>(&window)?;
    state.review(&args.request, args.proof.as_deref())
}

pub(super) async fn dismiss_info<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::DismissInfo as TypedCommand>::Args,
) -> Result<<command::DismissInfo as TypedCommand>::Reply, String> {
    let state = managed_library::<command::DismissInfo, _>(&window)?;
    state.dismiss_info()
}

pub(super) async fn export_text<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::ExportText as TypedCommand>::Args,
) -> Result<<command::ExportText as TypedCommand>::Reply, String> {
    let state = managed_library::<command::ExportText, _>(&window)?;
    state.export_text(&args.recording_id)
}

pub(super) async fn save_text_file<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SaveTextFile as TypedCommand>::Args,
) -> Result<<command::SaveTextFile as TypedCommand>::Reply, String> {
    let app = window.app_handle().clone();
    let text = app
        .state::<LibraryService>()
        .export_text(&args.recording_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .set_file_name("seamone.txt")
            .add_filter("Text", &["txt"])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let parent = path
            .parent()
            .ok_or("저장 폴더가 없습니다.")?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if path
            .extension()
            .is_none_or(|e| !e.eq_ignore_ascii_case("txt"))
            || parent.starts_with(data_dir)
            || path.is_symlink()
        {
            return Err("앱 보관함 밖에 새 텍스트 파일로 저장하세요.".into());
        }
        std::fs::write(path, text).map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn copy_saved_text<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::CopySavedText as TypedCommand>::Args,
) -> Result<<command::CopySavedText as TypedCommand>::Reply, String> {
    let app = window.app_handle().clone();
    let text = app
        .state::<LibraryService>()
        .export_text(&args.recording_id)?;
    app.clipboard()
        .write_text(text)
        .map_err(|e| format!("복사하지 못했습니다: {e}. 텍스트 파일 저장을 사용할 수 있습니다."))
}
