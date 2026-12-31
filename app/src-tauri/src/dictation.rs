//! 전역 단축키로 켜고 끄는 받아쓰기, 상태 전이는 `seamone_core::dictation::Trigger` 가 정하고 여기서는 녹음과 받아쓰기, 입력칸에 넣기, 상태 막대 창을 다룬다.
use seamone_core::{
    capture::Status,
    dictation::{Command, Key, LibraryChange, Phase, ResolveArgs, Trigger},
    model::Download,
    permission::Access,
};
use seamone_runtime::LibraryService;
use std::{
    sync::{Mutex, MutexGuard, PoisonError, mpsc},
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, Runtime, WebviewUrl, WebviewWindowBuilder,
};

/// 받아쓰기 단축키
pub(crate) const SHORTCUT: &str = "Alt+Space";
/// 마지막으로 받아쓴 글을 지금 입력칸에 다시 넣는 단축키(Ctrl+Command+V)
pub(crate) const PASTE_LAST: &str = "Control+Super+V";
/// 듣는 동안만 등록하는 취소 키
const CANCEL: &str = "Escape";
/// 상태 막대 창의 label, 화면은 같은 `index.html` 의 `#status` 로 가른다
pub(crate) const STATUS_WINDOW: &str = "status";
/// 상태 막대 창의 아래쪽과 화면 아래 끝 사이
const STATUS_MARGIN: f64 = 72.0;
const RESULT_SHOWN: Duration = Duration::from_secs(3);

/// 단축키를 처리한 뒤 host 가 할 일
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    /// 할 일이 없다
    None,
    /// 녹음이 시작됐다, Esc 를 등록하고 상태 막대를 보인다
    Listen,
    /// 시작이나 취소가 실패했다, 상태 막대에 오류를 잠시 보인다
    Failed,
    /// 마이크를 닫고 저장하거나 취소한다. 종료를 기다리는 동안 상태 잠금을 쥐지 않는다.
    Finish { session_id: String, save: bool },
    /// 입력이 중단되거나 한도에 도달해 사용자가 남은 녹음을 저장할지 정해야 한다
    Pending,
    /// 끝낼 녹음이 없었다, Esc 를 풀고 상태 막대를 숨긴다
    Hide,
}

struct Inner {
    trigger: Trigger,
    session: Option<String>,
    transcribing: Option<String>,
    phase: Phase,
    generation: u64,
    shortcut_errors: Vec<String>,
    cancel_error: Option<String>,
    last_text: Option<String>,
    last_recording: Option<String>,
    library: LibraryChange,
    opening: Option<u64>,
}

/// 받아쓰기 상태, host 가 `manage` 로 하나만 둔다
pub(crate) struct Dictation {
    epoch: Instant,
    inner: Mutex<Inner>,
}

impl Dictation {
    pub(crate) fn new() -> Self {
        Self {
            epoch: Instant::now(),
            inner: Mutex::new(Inner {
                trigger: Trigger::new(),
                session: None,
                transcribing: None,
                phase: Phase::Idle,
                generation: 0,
                shortcut_errors: Vec::new(),
                cancel_error: None,
                last_text: None,
                last_recording: None,
                library: LibraryChange::default(),
                opening: None,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 단축키 이벤트를 받은 때를 [`Trigger`] 가 쓰는 밀리초로 잰다
    pub(crate) fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// 기기 입력과 보관함 저장을 기다리는 동안에는 상태를 조회할 수 있도록 잠금을 놓는다.
    pub(crate) fn key(
        &self,
        service: &LibraryService,
        key: Key,
        at_ms: u64,
        download: &Download,
    ) -> Effect {
        let mut inner = self.lock();
        if inner.phase.busy() && !inner.trigger.listening() {
            return Effect::None;
        }
        match inner.trigger.key(key, at_ms) {
            None => Effect::None,
            Some(Command::Start) => {
                inner.generation += 1;
                if *download != Download::Ready {
                    inner.trigger.reset();
                    inner.phase = Phase::ModelPending {
                        download: download.clone(),
                    };
                    return Effect::Failed;
                }
                inner.phase = Phase::Preparing;
                inner.cancel_error = None;
                drop(inner);
                let started = service.start_dictation();
                let mut inner = self.lock();
                match started {
                    Ok(
                        Status::Starting { session_id }
                        | Status::Recording { session_id, .. }
                        | Status::Interrupted { session_id, .. }
                        | Status::LimitReached { session_id },
                    ) => {
                        inner.session = Some(session_id);
                        Effect::Listen
                    }
                    Ok(Status::Failed { message }) | Err(message) => fail(&mut inner, message),
                    Ok(_) => fail(&mut inner, "마이크 녹음을 시작하지 못했습니다.".into()),
                }
            }
            Some(command @ (Command::Stop | Command::Cancel)) => {
                let Some(session_id) = inner.session.clone() else {
                    inner.trigger.reset();
                    inner.phase = Phase::Idle;
                    return Effect::Hide;
                };
                inner.phase = Phase::Stopping;
                Effect::Finish {
                    session_id,
                    save: command == Command::Stop,
                }
            }
        }
    }

    fn listening(&self) -> bool {
        self.lock().trigger.listening()
    }

    fn cancel_registration(&self, result: Result<(), String>) {
        self.lock().cancel_error = result.err();
    }

    /// 입력 장치가 먼저 멈춘 경우에만 키보드 녹음을 종료하거나 남은 음성의 저장 여부를 묻는다.
    fn input_ended(&self, service: &LibraryService) -> Effect {
        let status = service.dictation_status();
        let mut inner = self.lock();
        if !inner.trigger.listening() {
            return Effect::None;
        }
        match status {
            Status::Failed { .. } | Status::Idle | Status::Unavailable => {
                let message = match status {
                    Status::Failed { message } => message,
                    _ => "이 단축키로 시작한 녹음을 찾을 수 없습니다.".into(),
                };
                let session = inner.session.clone();
                inner.trigger.reset();
                inner.phase = Phase::Stopping;
                drop(inner);
                if let Some(id) = session {
                    let _ = service.finish_dictation(&id, false);
                }
                let denied = service.permissions().microphone == Access::Denied;
                let mut inner = self.lock();
                let effect = fail(&mut inner, message);
                if denied {
                    inner.phase = Phase::MicrophoneDenied;
                }
                effect
            }
            Status::Interrupted {
                session_id, reason, ..
            } if inner.session.as_ref() == Some(&session_id) => {
                pending(&mut inner, reason);
                Effect::Pending
            }
            Status::LimitReached { session_id } if inner.session.as_ref() == Some(&session_id) => {
                pending(
                    &mut inner,
                    "녹음할 수 있는 최대 길이에 도달했습니다.".into(),
                );
                Effect::Pending
            }
            _ => Effect::None,
        }
    }

    /// 표식을 확인하는 동안 같은 요청을 다른 단추가 먼저 가져갈 수 없다.
    fn claim(&self, token: u64) -> Result<String, String> {
        let mut inner = self.lock();
        if !matches!(inner.phase, Phase::SavePending { token: current, .. } if token == current) {
            return Err("이미 처리했거나 현재 대기 중인 저장 요청이 아닙니다.".into());
        }
        let id = inner.session.clone().ok_or("해당 녹음이 없습니다.")?;
        inner.phase = Phase::Stopping;
        Ok(id)
    }

    pub(crate) fn finish(&self, service: &LibraryService, session_id: &str, save: bool) -> u64 {
        let mut saved = None;
        let mut phase = match service.finish_dictation(session_id, save) {
            Ok(Some(info)) => {
                let mut inner = self.lock();
                inner.transcribing = Some(info.id.clone());
                inner.phase = Phase::Transcribing { latest: None };
                drop(inner);
                let phase = self.transcribe(service, &info.id);
                saved = Some(info.id);
                phase
            }
            Ok(None) => Phase::Cancelled,
            Err(message) => {
                if let Status::Interrupted {
                    session_id: retained,
                    reason,
                    ..
                } = service.dictation_status()
                    && retained == session_id
                {
                    let mut inner = self.lock();
                    pending(&mut inner, reason);
                    return inner.generation;
                }
                Phase::Failed { message }
            }
        };
        let mut inner = self.lock();
        if saved.is_some() {
            inner.library.revision += 1;
            inner.library.open = None;
        }
        if let Phase::Done { text, token, .. } = &mut phase
            && !text.is_empty()
        {
            inner.last_text = Some(text.clone());
            inner.last_recording = saved;
            *token = Some(inner.generation);
        }
        inner.session = None;
        inner.transcribing = None;
        inner.phase = phase;
        inner.trigger.reset();
        inner.generation
    }

    fn transcribe(&self, service: &LibraryService, id: &str) -> Phase {
        match service.transcribe_dictation(id, || self.lock().phase = Phase::Cleaning) {
            Ok((transcript, delivery)) => Phase::Done {
                text: transcript.text().to_owned(),
                original: transcript.cleaned.map(|_| transcript.raw),
                outcome: Some(transcript.outcome),
                delivery,
                token: None,
            },
            Err(message) => Phase::Failed { message },
        }
    }

    /// 마지막으로 받아쓴 글을 지금 입력칸에 다시 넣고 세대 번호를 돌려준다, 듣거나 받아쓰는 중이거나 받아쓴 글이 없으면 `None`
    pub(crate) fn paste_last(&self, service: &LibraryService) -> Option<u64> {
        let text = {
            let inner = self.lock();
            if inner.phase.busy() {
                return None;
            }
            inner.last_text.clone()?
        };
        let delivery = service.insert_text(&text);
        let mut inner = self.lock();
        inner.generation += 1;
        inner.phase = Phase::Done {
            text,
            delivery,
            token: inner.last_recording.as_ref().map(|_| inner.generation),
            original: None,
            outcome: None,
        };
        Some(inner.generation)
    }

    pub(crate) fn library_change(&self) -> LibraryChange {
        self.lock().library.clone()
    }

    pub(crate) fn open_result(
        &self,
        requested: u64,
        show: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let expired = "현재 표시된 받아쓰기 결과가 아닙니다.";
        let mut inner = self.lock();
        let recording = inner.last_recording.clone().ok_or(expired)?;
        if inner.opening.is_some()
            || !matches!(inner.phase, Phase::Done {token: Some(token), ..} if token == requested)
        {
            return Err(expired.into());
        }
        inner.opening = Some(requested);
        drop(inner);
        let shown = show();
        let mut inner = self.lock();
        inner.opening = None;
        if inner.generation != requested {
            return Err(expired.into());
        }
        shown?;
        inner.library.revision += 1;
        inner.library.open = Some(recording);
        inner.generation += 1;
        inner.phase = Phase::Idle;
        Ok(())
    }

    /// 상태 막대의 복사 단추가 클립보드에 넣을 마지막 받아쓴 글
    pub(crate) fn last_text(&self) -> Option<String> {
        self.lock().last_text.clone()
    }

    /// 결과를 보인 뒤 상태 막대를 숨기기까지 기다릴 시간, 복사 단추를 보이면 다음 받아쓰기나 닫기까지 숨기지 않는다(D6)
    fn shown_for(&self) -> Option<Duration> {
        match &self.lock().phase {
            phase if phase.busy() => None,
            Phase::Done { delivery, .. } if delivery.offers_copy() => None,
            _ => Some(RESULT_SHOWN),
        }
    }

    /// 상태 막대의 닫기 단추, 결과나 오류를 보이는 중이면 쉬는 단계로 돌리고 참을 돌려준다, 듣거나 받아쓰는 중이면 그대로 둔다
    pub(crate) fn close(&self) -> bool {
        let mut inner = self.lock();
        if inner.phase.busy() {
            return false;
        }
        inner.generation += 1;
        inner.phase = Phase::Idle;
        inner.shortcut_errors.clear();
        true
    }

    /// 결과를 보인 뒤에도 새 받아쓰기가 시작되지 않았다, 상태 막대를 숨겨도 된다
    fn expire(&self, generation: u64) -> bool {
        let mut inner = self.lock();
        if inner.generation != generation || inner.phase.busy() || inner.opening == Some(generation)
        {
            return false;
        }
        inner.generation += 1;
        inner.phase = Phase::Idle;
        true
    }

    /// 단축키를 등록하지 못했다, 받아쓰기를 하지 않는 동안 상태 막대가 이 오류를 보인다
    pub(crate) fn shortcut_failed(&self, message: String) {
        self.lock().shortcut_errors.push(message);
    }

    pub(crate) fn phase(&self, service: &LibraryService) -> Phase {
        let inner = self.lock();
        if matches!(inner.phase, Phase::Transcribing { .. })
            && let Some(id) = &inner.transcribing
        {
            return Phase::Transcribing {
                latest: service.transcription_progress(id, None).pop(),
            };
        }
        if inner.phase == Phase::Idle && !inner.shortcut_errors.is_empty() {
            return Phase::Failed {
                message: inner.shortcut_errors.join(" "),
            };
        }
        if inner.phase != Phase::Preparing {
            return inner.phase.clone();
        }
        let cancel_error = inner.cancel_error.clone();
        drop(inner);
        match service.dictation_status() {
            Status::Recording {
                elapsed_seconds,
                tenth,
                level,
                ..
            } => Phase::Listening {
                elapsed_seconds,
                tenth: Some(tenth),
                level: Some(level),
                cancel_error,
            },
            Status::Failed { message } => Phase::Failed { message },
            Status::Interrupted { .. } | Status::LimitReached { .. } | Status::Finishing { .. } => {
                Phase::Stopping
            }
            _ => Phase::Preparing,
        }
    }
}

fn pending(inner: &mut Inner, message: String) {
    inner.generation += 1;
    inner.trigger.reset();
    inner.phase = Phase::SavePending {
        token: inner.generation,
        message,
    };
}

fn fail(inner: &mut Inner, message: String) -> Effect {
    inner.trigger.reset();
    inner.session = None;
    inner.phase = Phase::Failed { message };
    Effect::Failed
}

/// 상태 막대 창과 단축키를 준비한다, 단축키를 등록하지 못해도 앱은 뜨고 그 오류를 상태로 남긴다
///
/// # Errors
/// 상태 막대 창, 단축키 처리 thread, 단축키 plugin 을 만들지 못하면 오류를 돌려준다
pub(crate) fn install<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    use tauri_plugin_global_shortcut::{
        Builder, Code, GlobalShortcutExt, Modifiers, ShortcutState,
    };

    app.manage(Dictation::new());
    status_window(app)?;
    let (events, inbox) = mpsc::channel::<Event>();
    let worker = app.clone();
    std::thread::Builder::new()
        .name("seamone-dictation".into())
        .spawn(move || {
            while let Some(event) = next_event(&worker, &inbox) {
                match event {
                    Event::Key(key, at_ms) => run(&worker, Some((key, at_ms))),
                    Event::InputCheck => run(&worker, None),
                    Event::PasteLast => paste_last(&worker),
                }
            }
        })?;
    app.plugin(
        Builder::new()
            .with_handler(move |app, shortcut, event| {
                if shortcut.matches(Modifiers::CONTROL | Modifiers::SUPER, Code::KeyV) {
                    if event.state == ShortcutState::Pressed {
                        let _ = events.send(Event::PasteLast);
                    }
                    return;
                }
                let key = if shortcut.matches(Modifiers::empty(), Code::Escape) {
                    if event.state != ShortcutState::Pressed {
                        return;
                    }
                    Key::Cancel
                } else if event.state == ShortcutState::Pressed {
                    Key::Pressed
                } else {
                    Key::Released
                };
                let at_ms = app.state::<Dictation>().now_ms();
                let _ = events.send(Event::Key(key, at_ms));
            })
            .build(),
    )?;
    register_shortcuts(
        &app.state::<Dictation>(),
        |key| {
            app.global_shortcut()
                .register(key)
                .map_err(|error| error.to_string())
        },
        || present(app),
    );
    Ok(())
}

fn register_shortcuts(
    dictation: &Dictation,
    mut register: impl FnMut(&'static str) -> Result<(), String>,
    show: impl FnOnce(),
) {
    if let Err(error) = register(SHORTCUT) {
        dictation.shortcut_failed(format!("받아쓰기 단축키를 등록하지 못했습니다. {error}"));
    }
    if let Err(error) = register(PASTE_LAST) {
        dictation.shortcut_failed(format!(
            "마지막 받아쓰기 붙여넣기 단축키(Ctrl+Command+V)를 등록하지 못했습니다. {error}"
        ));
    }
    if !dictation.lock().shortcut_errors.is_empty() {
        show();
    }
}

fn next_event<R: Runtime>(app: &AppHandle<R>, inbox: &mpsc::Receiver<Event>) -> Option<Event> {
    if !app.state::<Dictation>().listening() {
        return inbox.recv().ok();
    }
    match inbox.recv_timeout(Duration::from_millis(100)) {
        Ok(event) => Some(event),
        Err(mpsc::RecvTimeoutError::Timeout) => Some(Event::InputCheck),
        Err(mpsc::RecvTimeoutError::Disconnected) => None,
    }
}

/// 단축키 처리 thread 가 차례로 받는 일
enum Event {
    InputCheck,
    /// 받아쓰기 단축키나 취소 키, 받은 때의 [`Dictation::now_ms`] 값과 함께 온다
    Key(Key, u64),
    /// 마지막 받아쓰기 붙여넣기 단축키를 눌렀다
    PasteLast,
}

fn paste_last<R: Runtime>(app: &AppHandle<R>) {
    let (Some(dictation), Some(service)) = (
        app.try_state::<Dictation>(),
        app.try_state::<LibraryService>(),
    ) else {
        return;
    };
    if let Some(generation) = dictation.paste_last(&service) {
        present(app);
        hide_later(app.clone(), generation);
    }
}

fn run<R: Runtime>(app: &AppHandle<R>, event: Option<(Key, u64)>) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;

    let dictation = app.state::<Dictation>();
    let service = app.state::<LibraryService>();
    let effect = if let Some((key, at_ms)) = event {
        let download = app.state::<crate::model_download::ModelDownload>().state();
        dictation.key(&service, key, at_ms, &download)
    } else {
        dictation.input_ended(&service)
    };
    match effect {
        Effect::None => {}
        Effect::Listen => {
            dictation.cancel_registration(
                app.global_shortcut()
                    .register(CANCEL)
                    .map_err(|error| error.to_string()),
            );
            present(app);
        }
        Effect::Failed | Effect::Pending => {
            let _ = app.global_shortcut().unregister(CANCEL);
            present(app);
            let generation = dictation.lock().generation;
            hide_later(app.clone(), generation);
        }
        Effect::Hide => {
            let _ = app.global_shortcut().unregister(CANCEL);
            hide_status(app);
        }
        Effect::Finish { session_id, save } => {
            let _ = app.global_shortcut().unregister(CANCEL);
            finish(app, session_id, save);
        }
    }
}

pub(crate) fn resolve<R: Runtime>(app: &AppHandle<R>, args: ResolveArgs) -> Result<(), String> {
    let dictation = app
        .try_state::<Dictation>()
        .ok_or("받아쓰기 단축키를 준비하지 못했습니다.")?;
    let id = dictation.claim(args.token)?;
    finish(app, id, args.save);
    Ok(())
}

fn finish<R: Runtime>(app: &AppHandle<R>, id: String, save: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dictation = app.state::<Dictation>();
        let service = app.state::<LibraryService>();
        let generation = dictation.finish(&service, &id, save);
        present(&app);
        hide_later(app.clone(), generation);
    });
}

fn hide_later<R: Runtime>(app: AppHandle<R>, generation: u64) {
    let Some(shown) = app
        .try_state::<Dictation>()
        .map_or(Some(RESULT_SHOWN), |dictation| dictation.shown_for())
    else {
        return;
    };
    std::thread::spawn(move || {
        std::thread::sleep(shown);
        if app
            .try_state::<Dictation>()
            .is_some_and(|dictation| dictation.expire(generation))
        {
            hide_status(&app);
        }
    });
}

/// 상태 막대 창의 크기(가로, 세로), 단계마다 보일 내용의 높이가 다르다
fn status_size(phase: &Phase) -> (f64, f64) {
    match phase {
        Phase::Preparing
        | Phase::Listening { .. }
        | Phase::Stopping
        | Phase::Transcribing { .. }
        | Phase::Cleaning => (460.0, 92.0),
        Phase::SavePending { .. } => (460.0, 184.0),
        Phase::MicrophoneDenied | Phase::ModelPending { .. } => (460.0, 100.0),
        Phase::Done { delivery, .. } if delivery.offers_copy() => (440.0, 196.0),
        Phase::Done { token: Some(_), .. } => (500.0, 124.0),
        Phase::Idle | Phase::Done { .. } | Phase::Cancelled => (460.0, 64.0),
        Phase::Failed { .. } => (460.0, 84.0),
    }
}

/// 지금 단계에 맞게 상태 막대 창의 크기를 맞추고 화면 아래 가운데에 보인다
fn present<R: Runtime>(app: &AppHandle<R>) {
    let (Some(window), Some(dictation), Some(service)) = (
        app.get_webview_window(STATUS_WINDOW),
        app.try_state::<Dictation>(),
        app.try_state::<LibraryService>(),
    ) else {
        return;
    };
    let (width, height) = status_size(&dictation.phase(&service));
    let _ = window.set_size(LogicalSize::new(width, height));
    if let Ok(Some(monitor)) = window.primary_monitor() {
        let scale = monitor.scale_factor();
        let size = monitor.size().to_logical::<f64>(scale);
        let origin = monitor.position().to_logical::<f64>(scale);
        let _ = window.set_position(LogicalPosition::new(
            origin.x + (size.width - width) / 2.0,
            origin.y + size.height - height - STATUS_MARGIN,
        ));
    }
    let _ = window.show();
}

/// 상태 막대 창을 숨긴다
pub(crate) fn hide_status<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(STATUS_WINDOW) {
        let _ = window.hide();
    }
}

fn status_window<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let (width, height) = status_size(&Phase::Idle);
    WebviewWindowBuilder::new(
        app,
        STATUS_WINDOW,
        WebviewUrl::App("index.html#status".into()),
    )
    .title("Seamone 받아쓰기")
    .inner_size(width, height)
    .resizable(false)
    .decorations(false)
    .always_on_top(true)
    .visible_on_all_workspaces(true)
    .skip_taskbar(true)
    .focused(false)
    .focusable(false)
    .visible(false)
    .build()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Dictation, Effect};
    use seamone_core::{
        dictation::{HOLD_TO_TALK_MS, Key, Phase},
        model::Download,
    };
    use seamone_runtime::LibraryService;
    use std::time::{Duration, Instant};

    fn recording(service: &LibraryService) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while !matches!(
            service.dictation_status(),
            seamone_core::capture::Status::Recording { .. }
        ) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn release(dictation: &Dictation, service: &LibraryService) -> String {
        let Effect::Finish {
            session_id,
            save: true,
        } = dictation.key(service, Key::Released, HOLD_TO_TALK_MS, &Download::Ready)
        else {
            panic!("release must stop the held recording");
        };
        session_id
    }

    fn held(dictation: &Dictation, service: &LibraryService) -> String {
        assert_eq!(
            dictation.key(service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        recording(service);
        release(dictation, service)
    }

    #[test]
    fn cleaning_is_visible_and_ignores_other_requests_until_its_text_is_inserted() {
        use seamone_core::{cleanup::Outcome, insert::Delivery};

        let folder = tempfile::tempdir().unwrap();
        let (reply, replies) = std::sync::mpsc::channel::<String>();
        let service = seamone_runtime::test_support::cleaned_by(folder.path(), None, move |_| {
            replies.recv().ok()
        })
        .unwrap();
        let dictation = Dictation::new();
        let id = held(&dictation, &service);
        let generation = std::thread::scope(|scope| {
            let reply = reply;
            let finishing = scope.spawn(|| dictation.finish(&service, &id, true));
            let deadline = Instant::now() + Duration::from_secs(5);
            while dictation.phase(&service) != Phase::Cleaning {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
            for key in [Key::Pressed, Key::Released, Key::Cancel] {
                assert_eq!(
                    dictation.key(&service, key, 5_000, &Download::Ready),
                    Effect::None
                );
            }
            assert!(!dictation.close());
            assert_eq!(dictation.paste_last(&service), None);
            assert_eq!(dictation.last_text(), None);
            assert_eq!(dictation.shown_for(), None);
            assert_eq!(dictation.phase(&service), Phase::Cleaning);
            reply.send("회의를 시작합니다.".into()).unwrap();
            finishing.join().unwrap()
        });
        assert_eq!(
            dictation.phase(&service),
            Phase::Done {
                text: "회의를 시작합니다.".into(),
                delivery: Delivery::Inserted,
                token: Some(generation),
                original: Some("회의를 시작합니다".into()),
                outcome: Some(Outcome::Cleaned),
            }
        );
        assert_eq!(dictation.last_text().as_deref(), Some("회의를 시작합니다."));
    }

    #[test]
    fn a_reply_after_the_time_limit_changes_neither_the_result_nor_the_text_to_paste_again() {
        use seamone_core::{cleanup::Outcome, insert::Delivery};

        let folder = tempfile::tempdir().unwrap();
        let (reply, replies) = std::sync::mpsc::channel::<String>();
        let (answer, answered) = std::sync::mpsc::channel();
        let service = seamone_runtime::test_support::cleaned_by(
            folder.path(),
            Some(Duration::from_millis(50)),
            move |_| {
                let text = replies.recv().ok();
                let _ = answer.send(());
                text
            },
        )
        .unwrap();
        let dictation = Dictation::new();
        let id = held(&dictation, &service);
        let generation = dictation.finish(&service, &id, true);
        let shown = dictation.phase(&service);
        assert_eq!(
            shown,
            Phase::Done {
                text: "회의를 시작합니다".into(),
                delivery: Delivery::Inserted,
                token: Some(generation),
                original: None,
                outcome: Some(Outcome::TimedOut),
            }
        );
        reply.send("회의를 시작합니다.".into()).unwrap();
        answered.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(dictation.phase(&service), shown);
        assert_eq!(dictation.last_text().as_deref(), Some("회의를 시작합니다"));
        assert!(dictation.expire(generation));
        let pasted = dictation.paste_last(&service).unwrap();
        assert!(matches!(
            dictation.phase(&service),
            Phase::Done { text, token: Some(token), .. }
                if text == "회의를 시작합니다" && token == pasted
        ));
    }

    #[test]
    fn listening_reports_the_input_level_and_an_unavailable_cancel_shortcut() {
        let folder = tempfile::tempdir().unwrap();
        let service = seamone_runtime::test_support::open(folder.path()).unwrap();
        let dictation = Dictation::new();
        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        dictation.cancel_registration(Err("Esc 키 충돌".into()));
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Phase::Listening {
                elapsed_seconds: 1,
                tenth: Some(0),
                level: Some(25),
                cancel_error,
            } = dictation.phase(&service)
            {
                assert_eq!(cancel_error.as_deref(), Some("Esc 키 충돌"));
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        let id = release(&dictation, &service);
        dictation.finish(&service, &id, false);
        assert_eq!(
            dictation.key(&service, Key::Pressed, 1000, &Download::Ready),
            Effect::Listen
        );
        dictation.cancel_registration(Ok(()));
        recording(&service);
        assert!(matches!(
            dictation.phase(&service),
            Phase::Listening {
                cancel_error: None,
                ..
            }
        ));
        let id = dictation.lock().session.clone().unwrap();
        service.finish_dictation(&id, false).unwrap();
        assert_eq!(dictation.input_ended(&service), Effect::Failed);
        assert!(!dictation.listening());
        assert!(matches!(dictation.phase(&service), Phase::Failed { .. }));
    }

    #[test]
    fn stopping_before_input_is_ready_releases_only_that_request() {
        use seamone_core::capture::Status;
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let folder = tempfile::tempdir().unwrap();
        let ready = Arc::new(AtomicBool::new(false));
        let service = seamone_runtime::test_support::controlled_input(
            folder.path(),
            Arc::clone(&ready),
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
        let dictation = Dictation::new();
        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        assert_eq!(dictation.phase(&service), Phase::Preparing);
        let id = release(&dictation, &service);
        assert_eq!(service.capture_status(), Status::Idle);
        assert!(service.finish_recording(&id, false).is_err());
        assert_eq!(dictation.phase(&service), Phase::Stopping);
        dictation.finish(&service, &id, true);
        assert_eq!(dictation.phase(&service), Phase::Cancelled);
        ready.store(true, Ordering::Release);
        assert_eq!(service.dictation_status(), Status::Idle);
        assert_eq!(service.library().unwrap().recordings, []);
        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        recording(&service);
        assert!(service.finish_dictation(&id, false).is_err());
        let next = release(&dictation, &service);
        assert_ne!(id, next);
        dictation.finish(&service, &next, true);
        assert_eq!(service.library().unwrap().recordings.len(), 1);
    }

    #[test]
    fn model_progress_is_reported_without_opening_the_input() {
        let folder = tempfile::tempdir().unwrap();
        let service = seamone_runtime::test_support::open(folder.path()).unwrap();
        let dictation = Dictation::new();
        let download = Download::Downloading {
            received: 63,
            total: 100,
        };
        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &download),
            Effect::Failed
        );
        assert_eq!(dictation.phase(&service), Phase::ModelPending { download });
        assert_eq!(
            service.dictation_status(),
            seamone_core::capture::Status::Idle
        );
        assert_eq!(
            dictation.key(&service, Key::Pressed, 5, &Download::Ready),
            Effect::Listen
        );
        recording(&service);
        let Effect::Finish {
            session_id,
            save: false,
        } = dictation.key(&service, Key::Cancel, 10, &Download::Unavailable)
        else {
            panic!("model state must not prevent cancellation")
        };
        dictation.finish(&service, &session_id, false);
        assert_eq!(dictation.phase(&service), Phase::Cancelled);
    }

    #[test]
    fn a_failed_save_can_be_retried_or_discarded_once_without_losing_the_session() {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        for save in [true, false] {
            let folder = tempfile::tempdir().unwrap();
            let refuse = Arc::new(AtomicBool::new(true));
            let service = seamone_runtime::test_support::controlled_input(
                folder.path(),
                Arc::new(AtomicBool::new(true)),
                Arc::clone(&refuse),
            )
            .unwrap();
            let dictation = Dictation::new();
            assert_eq!(
                dictation.key(&service, Key::Pressed, 0, &Download::Ready),
                Effect::Listen
            );
            recording(&service);
            let id = release(&dictation, &service);
            dictation.finish(&service, &id, true);
            let Phase::SavePending {
                token: first,
                message,
            } = dictation.phase(&service)
            else {
                panic!("save failure must offer recovery")
            };
            assert!(message.contains("시험 저장 실패"));
            assert!(!dictation.close());
            assert_eq!(dictation.shown_for(), None);
            assert!(service.start_recording().is_err());
            assert!(service.pause_recording(&id, true).is_err());
            assert!(service.finish_recording(&id, true).is_err());
            assert!(service.finish_recording(&id, false).is_err());
            assert_eq!(
                dictation.key(&service, Key::Pressed, 900, &Download::Ready),
                Effect::None
            );
            assert_eq!(dictation.claim(first).unwrap(), id);
            assert!(dictation.claim(first).is_err());
            dictation.finish(&service, &id, true);
            let Phase::SavePending { token: next, .. } = dictation.phase(&service) else {
                panic!("another failure must offer a new request")
            };
            assert_ne!(next, first);
            assert!(dictation.claim(first).is_err());
            refuse.store(false, Ordering::Release);
            assert_eq!(dictation.claim(next).unwrap(), id);
            dictation.finish(&service, &id, save);
            assert_eq!(
                service.library().unwrap().recordings.len(),
                usize::from(save)
            );
            assert_eq!(
                service.dictation_status(),
                seamone_core::capture::Status::Idle
            );
            assert!(dictation.claim(next).is_err());
            assert_eq!(
                dictation.key(&service, Key::Pressed, 0, &Download::Ready),
                Effect::Listen
            );
            recording(&service);
            assert!(dictation.claim(next).is_err());
            let current = release(&dictation, &service);
            assert_ne!(current, id);
            dictation.finish(&service, &current, false);
        }
    }

    #[test]
    fn a_tap_records_and_a_second_tap_saves_then_keys_wait_until_transcription_ends() {
        let folder = tempfile::tempdir().unwrap();
        let service = seamone_runtime::test_support::open(folder.path()).unwrap();
        let dictation = Dictation::new();
        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        recording(&service);
        assert!(matches!(dictation.phase(&service), Phase::Listening { .. }));
        assert_eq!(
            dictation.key(&service, Key::Released, 10, &Download::Ready),
            Effect::None
        );
        let Effect::Finish {
            session_id,
            save: true,
        } = dictation.key(&service, Key::Pressed, 2_000, &Download::Ready)
        else {
            panic!("a second tap must stop the recording");
        };
        assert_eq!(dictation.phase(&service), Phase::Stopping);
        assert_eq!(
            dictation.key(&service, Key::Pressed, 2_100, &Download::Ready),
            Effect::None
        );
        let generation = dictation.finish(&service, &session_id, true);
        assert!(matches!(
            dictation.phase(&service),
            Phase::Done { delivery: seamone_core::insert::Delivery::Inserted, ref text, .. }
                if text == "회의를 시작합니다"
        ));
        assert_eq!(service.library().unwrap().recordings.len(), 1);
        assert!(dictation.expire(generation));
        assert!(
            dictation
                .open_result(generation, || panic!("expired"))
                .is_err()
        );
        assert_eq!(
            dictation.key(&service, Key::Pressed, 3_000, &Download::Ready),
            Effect::Listen
        );
        assert!(!dictation.expire(generation));
    }

    #[test]
    fn holding_stops_on_release_and_escape_discards_the_recording() {
        let folder = tempfile::tempdir().unwrap();
        let service = seamone_runtime::test_support::open(folder.path()).unwrap();
        let dictation = Dictation::new();
        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        recording(&service);
        assert!(matches!(
            dictation.key(&service, Key::Released, HOLD_TO_TALK_MS, &Download::Ready),
            Effect::Finish { .. }
        ));

        let other = tempfile::tempdir().unwrap();
        let service = seamone_runtime::test_support::open(other.path()).unwrap();
        let dictation = Dictation::new();
        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        recording(&service);
        let Effect::Finish {
            session_id,
            save: false,
        } = dictation.key(&service, Key::Cancel, 100, &Download::Ready)
        else {
            panic!("escape must discard the active recording");
        };
        dictation.finish(&service, &session_id, false);
        assert_eq!(dictation.phase(&service), Phase::Cancelled);
        let generation = dictation.lock().generation;
        assert_eq!(dictation.shown_for(), Some(super::RESULT_SHOWN));
        assert!(dictation.expire(generation));
        assert_eq!(service.library().unwrap().recordings.len(), 0);
        assert_eq!(
            dictation.key(&service, Key::Pressed, 200, &Download::Ready),
            Effect::Listen
        );
    }

    #[test]
    fn the_copy_popup_gets_a_taller_window_than_the_listening_bar() {
        use seamone_core::insert::Delivery;

        let listening = super::status_size(&Phase::Listening {
            elapsed_seconds: 3,
            tenth: Some(2),
            level: Some(25),
            cancel_error: None,
        });
        let copy = super::status_size(&Phase::Done {
            text: "회의 자료를 보냅니다.".into(),
            delivery: Delivery::NoPermission,
            token: None,
            original: None,
            outcome: None,
        });
        let inserted = super::status_size(&Phase::Done {
            text: "회의 자료를 보냅니다.".into(),
            delivery: Delivery::Inserted,
            token: None,
            original: None,
            outcome: None,
        });
        assert!(copy.1 > listening.1);
        assert!(inserted.1 < listening.1);
        assert_eq!(
            super::status_size(&Phase::Cancelled),
            super::status_size(&Phase::Idle)
        );
    }

    #[test]
    fn an_unregistered_shortcut_is_reported_while_idle() {
        let folder = tempfile::tempdir().unwrap();
        let service = seamone_runtime::test_support::open(folder.path()).unwrap();
        let dictation = Dictation::new();
        let mut shown = false;
        super::register_shortcuts(
            &dictation,
            |key| Err(key.into()),
            || {
                shown = true;
                assert!(matches!(dictation.phase(&service), Phase::Failed { .. }));
            },
        );
        assert!(shown);
        let Phase::Failed { message } = dictation.phase(&service) else {
            panic!("idle dictation must report the registration error");
        };
        assert!(message.contains(super::SHORTCUT));
        assert!(message.contains(super::PASTE_LAST));
        assert!(dictation.close());
        assert_eq!(dictation.phase(&service), Phase::Idle);
        super::register_shortcuts(
            &dictation,
            |_| Ok(()),
            || panic!("a successful registration stays hidden"),
        );
    }

    #[test]
    fn the_last_dictation_is_inserted_again_only_when_idle_and_kept_for_copying() {
        use seamone_core::insert::Delivery;

        let folder = tempfile::tempdir().unwrap();
        let service = seamone_runtime::test_support::open(folder.path()).unwrap();
        let dictation = Dictation::new();
        assert_eq!(dictation.paste_last(&service), None);
        assert_eq!(dictation.last_text(), None);
        dictation.lock().last_text = Some("회의 자료를 보냅니다.".into());
        let generation = dictation.paste_last(&service).unwrap();
        assert_eq!(
            dictation.phase(&service),
            Phase::Done {
                text: "회의 자료를 보냅니다.".into(),
                delivery: Delivery::Inserted,
                token: None,
                original: None,
                outcome: None,
            }
        );
        assert_eq!(dictation.shown_for(), Some(super::RESULT_SHOWN));
        assert!(dictation.expire(generation));
        dictation.lock().phase = Phase::Done {
            text: "회의 자료를 보냅니다.".into(),
            delivery: Delivery::NoField,
            token: None,
            original: None,
            outcome: None,
        };
        assert_eq!(dictation.shown_for(), None);
        assert!(dictation.close());
        assert_eq!(dictation.phase(&service), Phase::Idle);
        assert!(!dictation.expire(generation));

        assert_eq!(
            dictation.key(&service, Key::Pressed, 0, &Download::Ready),
            Effect::Listen
        );
        assert_eq!(
            dictation.key(&service, Key::Released, 10, &Download::Ready),
            Effect::None
        );
        recording(&service);
        assert_eq!(dictation.paste_last(&service), None);
        assert!(!dictation.close());
        let stopped = dictation.key(&service, Key::Pressed, 2_000, &Download::Ready);
        let Effect::Finish { .. } = stopped else {
            panic!("a second tap must stop the recording: {stopped:?}");
        };
        assert!(!dictation.close());
        assert_eq!(dictation.paste_last(&service), None);
        assert_eq!(
            dictation.last_text().as_deref(),
            Some("회의 자료를 보냅니다.")
        );
    }
}
