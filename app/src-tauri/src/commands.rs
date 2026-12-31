#[cfg(desktop)]
mod text_file;

use seamone_core::{
    ipc::{TypedCommand, command},
    review::RecordingInfo,
};
use seamone_runtime::LibraryService;
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::{DialogExt, FileAccessMode, FilePath, PickerMode};

/// Commands the dictation status bar window may call, `capabilities/status.json` grants the same list.
pub(super) const STATUS_WINDOW_COMMANDS: [&str; 7] = [
    <command::GetDictation as TypedCommand>::NAME,
    <command::GetLanguage as TypedCommand>::NAME,
    <command::CopyDictation as TypedCommand>::NAME,
    <command::CloseDictation as TypedCommand>::NAME,
    <command::OpenSettings as TypedCommand>::NAME,
    <command::ResolveDictation as TypedCommand>::NAME,
    <command::OpenDictation as TypedCommand>::NAME,
];

pub(super) const STATUS_ONLY_COMMANDS: [&str; 2] = [
    <command::ResolveDictation as TypedCommand>::NAME,
    <command::OpenDictation as TypedCommand>::NAME,
];

/// 창의 역할과 현재 주소를 확인한 뒤 그 창에서 쓸 수 있는 명령만 받는다.
pub(super) fn trusted<C: TypedCommand, R: Runtime>(
    window: &WebviewWindow<R>,
) -> Result<(), String> {
    let url = window.url().map_err(|e| e.to_string())?;
    let local = (url.scheme() == "tauri" && url.host_str() == Some("localhost"))
        || (matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost"));
    let development = cfg!(debug_assertions)
        && url.scheme() == "http"
        && url.host_str() == Some("localhost")
        && url.port() == Some(1420);
    let allowed = match window.label() {
        "main" => !STATUS_ONLY_COMMANDS.contains(&C::NAME),
        "status" => STATUS_WINDOW_COMMANDS.contains(&C::NAME),
        _ => false,
    };
    if !allowed || !(local || development) {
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

pub(super) async fn get_transcription_progress<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::GetTranscriptionProgress as TypedCommand>::Args,
) -> Result<<command::GetTranscriptionProgress as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetTranscriptionProgress, _>(&window)?;
    Ok(state.transcription_progress(&args.recording_id, Some(args.offset)))
}

pub(super) async fn get_cleanup_label<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::GetCleanupLabel as TypedCommand>::Args,
) -> Result<<command::GetCleanupLabel as TypedCommand>::Reply, String> {
    managed_library::<command::GetCleanupLabel, _>(&window)?.cleanup_label(&args.recording_id)
}

#[cfg(native_capture)]
pub(super) async fn save_cleanup<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SaveCleanup as TypedCommand>::Args,
) -> Result<<command::SaveCleanup as TypedCommand>::Reply, String> {
    tauri::async_runtime::spawn_blocking(move || {
        managed_library::<command::SaveCleanup, _>(&window)?.save_cleanup(&args)
    })
    .await
    .map_err(|error| error.to_string())?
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
        trusted::<command::ImportAudio, _>(&window)?;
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
                input.and_then(|file| {
                    service.import_file(&source, file, || {
                        trusted::<command::ImportAudio, _>(window).is_ok()
                    })
                })
            });
            let _ = fs.stop_accessing_security_scoped_resource(selection);
            return result;
        }
        #[cfg(target_os = "android")]
        if url.scheme() == "content" {
            return service.import_stream("가져온 음성".into(), input?, || {
                trusted::<command::ImportAudio, _>(window).is_ok()
            });
        }
    }
    let path = selection
        .into_path()
        .map_err(|e| format!("선택한 파일 경로를 읽지 못했습니다. {e}"))?;
    service.import_path(&path, || trusted::<command::ImportAudio, _>(window).is_ok())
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
pub(super) async fn pause_recording<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::PauseRecording as TypedCommand>::Args,
) -> Result<<command::PauseRecording as TypedCommand>::Reply, String> {
    window
        .state::<LibraryService>()
        .pause_recording(&args.session_id, args.paused)
}

#[cfg(native_capture)]
pub(super) async fn get_dictation<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetDictation as TypedCommand>::Args,
) -> Result<<command::GetDictation as TypedCommand>::Reply, String> {
    let dictation = window
        .try_state::<crate::dictation::Dictation>()
        .ok_or_else(|| "받아쓰기 단축키를 준비하지 못했습니다.".to_owned())?;
    let state = managed_library::<command::GetDictation, _>(&window)?;
    Ok(seamone_core::dictation::Response {
        phase: dictation.phase(&state),
        library: (window.label() == "main").then(|| dictation.library_change()),
    })
}

#[cfg(native_capture)]
pub(super) async fn get_dictation_options<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetDictationOptions as TypedCommand>::Args,
) -> Result<<command::GetDictationOptions as TypedCommand>::Reply, String> {
    managed_library::<command::GetDictationOptions, _>(&window)?.dictation_options()
}

#[cfg(native_capture)]
pub(super) async fn set_dictation_options<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SetDictationOptions as TypedCommand>::Args,
) -> Result<<command::SetDictationOptions as TypedCommand>::Reply, String> {
    managed_library::<command::SetDictationOptions, _>(&window)?.set_dictation_options(args)
}

#[cfg(native_capture)]
pub(super) async fn open_dictation<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::OpenDictation as TypedCommand>::Args,
) -> Result<<command::OpenDictation as TypedCommand>::Reply, String> {
    let app = window.app_handle();
    let dictation = app
        .try_state::<crate::dictation::Dictation>()
        .ok_or("받아쓰기 단축키를 준비하지 못했습니다.")?;
    dictation.open_result(args.token, || {
        let main = app
            .get_webview_window("main")
            .ok_or("보관함 창을 찾지 못했습니다.")?;
        main.unminimize()
            .and_then(|()| main.show())
            .and_then(|()| main.set_focus())
            .map_err(|error| format!("보관함을 열지 못했습니다. {error}"))
    })?;
    crate::dictation::hide_status(app);
    Ok(())
}

#[cfg(native_capture)]
pub(super) async fn resolve_dictation<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::ResolveDictation as TypedCommand>::Args,
) -> Result<<command::ResolveDictation as TypedCommand>::Reply, String> {
    crate::dictation::resolve(window.app_handle(), args)
}

/// 상태 막대의 복사 단추, 화면이 글을 넘기지 않고 host 가 저장한 마지막 받아쓴 글만 클립보드에 넣는다(D6)
#[cfg(native_capture)]
pub(super) async fn copy_dictation<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::CopyDictation as TypedCommand>::Args,
) -> Result<<command::CopyDictation as TypedCommand>::Reply, String> {
    let dictation = window
        .try_state::<crate::dictation::Dictation>()
        .ok_or_else(|| "받아쓰기 단축키를 준비하지 못했습니다.".to_owned())?;
    let text = dictation
        .last_text()
        .ok_or_else(|| "복사할 받아쓰기가 없습니다.".to_owned())?;
    window
        .app_handle()
        .clipboard()
        .write_text(text)
        .map_err(|e| format!("복사하지 못했습니다: {e}"))
}

/// 상태 막대의 닫기 단추, 결과나 오류를 보이는 중이면 상태 막대를 숨긴다, 듣거나 받아쓰는 중이면 그대로 둔다
#[cfg(native_capture)]
pub(super) async fn close_dictation<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::CloseDictation as TypedCommand>::Args,
) -> Result<<command::CloseDictation as TypedCommand>::Reply, String> {
    let dictation = window
        .try_state::<crate::dictation::Dictation>()
        .ok_or_else(|| "받아쓰기 단축키를 준비하지 못했습니다.".to_owned())?;
    if dictation.close() {
        crate::dictation::hide_status(window.app_handle());
    }
    Ok(())
}

/// 마이크와 손쉬운 사용 권한의 지금 상태를 읽는다, 운영체제의 묻는 창은 띄우지 않는다
#[cfg(native_capture)]
pub(super) async fn get_permissions<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetPermissions as TypedCommand>::Args,
) -> Result<<command::GetPermissions as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetPermissions, _>(&window)?;
    Ok(state.permissions())
}

/// 권한을 켜는 시스템 설정 화면의 주소
#[cfg(native_capture)]
const fn settings_url(permission: seamone_core::permission::Permission) -> &'static str {
    use seamone_core::permission::Permission;
    match permission {
        Permission::Microphone => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
        }
        Permission::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
    }
}

/// 마이크나 손쉬운 사용 권한을 켜는 시스템 설정 화면을 연다, macOS 밖에서는 열 화면이 없다고 알린다
#[cfg(native_capture)]
pub(super) async fn open_settings<R: Runtime>(
    _window: WebviewWindow<R>,
    args: <command::OpenSettings as TypedCommand>::Args,
) -> Result<<command::OpenSettings as TypedCommand>::Reply, String> {
    let url = settings_url(args.permission);
    if !cfg!(target_os = "macos") {
        return Err("이 운영체제에서는 권한 설정 화면을 열지 못합니다.".into());
    }
    if cfg!(test) {
        return Ok(());
    }
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .map_err(|e| format!("시스템 설정을 열지 못했습니다: {e}"))
        .and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err("시스템 설정을 열지 못했습니다.".into())
            }
        })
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

pub(super) async fn get_model_download<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetModelDownload as TypedCommand>::Args,
) -> Result<<command::GetModelDownload as TypedCommand>::Reply, String> {
    Ok(model_download(&window, None))
}

pub(super) async fn control_model_download<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::ControlModelDownload as TypedCommand>::Args,
) -> Result<<command::ControlModelDownload as TypedCommand>::Reply, String> {
    Ok(model_download(&window, Some(args.action)))
}

#[cfg(desktop)]
fn model_download<R: Runtime>(
    window: &WebviewWindow<R>,
    action: Option<seamone_core::model::Action>,
) -> seamone_core::model::Download {
    window
        .try_state::<crate::model_download::ModelDownload>()
        .map_or(seamone_core::model::Download::Unavailable, |download| {
            action.map_or_else(|| download.state(), |action| download.control(action))
        })
}

#[cfg(mobile)]
const fn model_download<R: Runtime>(
    _window: &WebviewWindow<R>,
    _action: Option<seamone_core::model::Action>,
) -> seamone_core::model::Download {
    seamone_core::model::Download::Unavailable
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
        window.state::<LibraryService>().preview_at_speed(
            &args.recording_id,
            args.revision,
            args.range,
            args.speed,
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

pub(super) async fn get_language<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetLanguage as TypedCommand>::Args,
) -> Result<<command::GetLanguage as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetLanguage, _>(&window)?;
    state.language()
}

pub(super) async fn set_language<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SetLanguage as TypedCommand>::Args,
) -> Result<<command::SetLanguage as TypedCommand>::Reply, String> {
    let state = managed_library::<command::SetLanguage, _>(&window)?;
    state.set_language(&args.choice)
}

pub(super) async fn get_setup<R: Runtime>(
    window: WebviewWindow<R>,
    _args: <command::GetSetup as TypedCommand>::Args,
) -> Result<<command::GetSetup as TypedCommand>::Reply, String> {
    let state = managed_library::<command::GetSetup, _>(&window)?;
    state.setup_step()
}

pub(super) async fn set_setup<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::SetSetup as TypedCommand>::Args,
) -> Result<<command::SetSetup as TypedCommand>::Reply, String> {
    let state = managed_library::<command::SetSetup, _>(&window)?;
    state.set_setup_step(args.step)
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
    tauri::async_runtime::spawn_blocking(move || {
        let app = window.app_handle();
        let library = managed_library::<command::SaveTextFile, _>(&window)?;
        #[cfg(desktop)]
        let Some(text) = text_file::choose(&window, &library, &args.recording_id)? else {
            return Ok(false);
        };
        #[cfg(not(desktop))]
        let text = library.export_text(&args.recording_id)?;
        let dialog = app
            .dialog()
            .file()
            .set_file_name("seamone.txt")
            .add_filter("Text", &["txt"]);
        #[cfg(desktop)]
        let dialog = dialog.set_parent(&window);
        let Some(path) = dialog.blocking_save_file() else {
            return Ok(false);
        };
        let path = path.into_path().map_err(|e| e.to_string())?;
        let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
        write_text_file(&path, &data_dir, &text)?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn write_text_file(
    path: &std::path::Path,
    data_dir: &std::path::Path,
    text: &str,
) -> Result<(), String> {
    let data_dir = data_dir.canonicalize().map_err(|e| e.to_string())?;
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
    std::fs::write(path, text).map_err(|e| e.to_string())
}

pub(super) async fn copy_dictation_text<R: Runtime>(
    window: WebviewWindow<R>,
    args: <command::CopyDictationText as TypedCommand>::Args,
) -> Result<<command::CopyDictationText as TypedCommand>::Reply, String> {
    use seamone_core::ipc::DictationText;
    let label = managed_library::<command::CopyDictationText, _>(&window)?
        .cleanup_label(&args.recording_id)?;
    let transcript = label.transcript.ok_or("아직 받아쓴 글이 없습니다.")?;
    let text = match args.part {
        DictationText::Original => &transcript.raw,
        DictationText::Cleaned => transcript.cleaned.as_deref().ok_or("정리본이 없습니다.")?,
        DictationText::Inserted => transcript.text(),
    };
    window
        .clipboard()
        .write_text(text.to_owned())
        .map_err(|error| format!("복사하지 못했습니다. {error}"))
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
