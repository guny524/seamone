//! Fixtures for IPC tests, enabled only by the host's development dependency.

use crate::{
    LibraryService,
    audio::canonical_spec,
    nearby::{Place, Sender},
};
use seamone_core::{
    TranscriptSegment,
    review::{RecordingInfo, Segment},
};
use std::path::Path;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

/// # Errors
/// 보관함 생성과 DB 초기화가 실패하면 오류를 돌려준다
pub fn open(root: &Path) -> Result<LibraryService, String> {
    let service = LibraryService {
        listening: crate::playback_evidence::Playbacks::fake(),
        sender: Sender::new(Place::loopback(0)),
        #[cfg(any(target_os = "android", target_os = "ios"))]
        mobile_preview: None,
        inserter: crate::insert::Inserter::Fake,
        ..LibraryService::open(root)?
    };
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    let service = LibraryService {
        recorder: crate::capture::Recorder::fake(),
        receiver: crate::nearby::Receiver::new(Place::loopback(0)),
        ..service
    };
    Ok(service)
}

/// 가짜 입력 장치에 음성을 보내는 시점과 녹음 저장 실패를 별도로 제어한다.
///
/// # Errors
/// 보관함 생성과 DB 초기화가 실패하면 오류를 돌려준다.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub fn controlled_input(
    root: &Path,
    ready: Arc<AtomicBool>,
    refuse_save: Arc<AtomicBool>,
) -> Result<LibraryService, String> {
    Ok(LibraryService {
        recorder: crate::capture::Recorder::controlled(ready, refuse_save),
        ..open(root)?
    })
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
struct ScriptedCleaner<F>(F);

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
impl<F: FnMut(&str) -> Option<String>> seamone_asr::Cleaner for ScriptedCleaner<F> {
    fn clean(&mut self, raw: &str, _: Option<&str>) -> Result<String, seamone_asr::CleanError> {
        (self.0)(raw).ok_or(seamone_asr::CleanError::Failed)
    }
}

/// 시험이 정한 글과 시점에 답하는 정리기를 붙인다. 답이 `None`이면 정리 실패이고, 제한 시간이 없으면 답을 끝까지 기다린다.
///
/// # Errors
/// 보관함 생성과 DB 초기화가 실패하면 오류를 돌려준다.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub fn cleaned_by(
    root: &Path,
    timeout: Option<Duration>,
    reply: impl FnMut(&str) -> Option<String> + Send + 'static,
) -> Result<LibraryService, String> {
    Ok(LibraryService {
        keyboard: crate::keyboard::Keyboard::with_cleaner(ScriptedCleaner(reply), timeout),
        ..open(root)?
    })
}

/// 전사기가 화자와 시각을 정해 돌려준 1초짜리 녹음을 만든다.
///
/// # Errors
/// 시험용 WAV 생성, 가져오기, 전사 저장이 실패하면 오류를 돌려준다
pub fn with_lines(
    root: &Path,
    lines: Vec<TranscriptSegment>,
) -> Result<(LibraryService, Vec<Segment>), String> {
    let service = open(root)?;
    let info = imported(&service, root)?;
    let segments =
        service
            .store()?
            .commit_transcription(&info, lines, "test", "fixture-v1", None)?;
    Ok((service, segments))
}

fn imported(service: &LibraryService, root: &Path) -> Result<RecordingInfo, String> {
    let source = root.join("test-input.wav");
    let mut wav = hound::WavWriter::create(&source, canonical_spec()).map_err(|e| e.to_string())?;
    for sample in 0_i16..16_000 {
        wav.write_sample(sample).map_err(|e| e.to_string())?;
    }
    wav.finalize().map_err(|e| e.to_string())?;
    service.import_path(&source, || true)
}

/// # Errors
/// 시험용 WAV 생성, 가져오기, 전사 저장이 실패하면 오류를 돌려준다
pub fn transcribed(root: &Path) -> Result<(LibraryService, Segment), String> {
    let service = open(root)?;
    let info = imported(&service, root)?;
    let mut engine = seamone_asr::FakeTranscriber::new().with_texts(vec!["네 안녕하세요".into()]);
    let segments = service.store()?.transcribe(
        &info.id,
        &mut engine,
        &seamone_core::speech::LanguageChoice::Auto,
        "test",
        "fixture-v1",
    )?;
    Ok((
        service,
        segments
            .into_iter()
            .next()
            .ok_or("시험용 전사 조각이 없습니다.")?,
    ))
}

/// # Errors
/// 시험용 출력 session이 없거나 실제 장치를 진행하려 하면 오류를 돌려준다
pub fn advance_playback(service: &LibraryService, frames: usize) -> Result<(), String> {
    service.listening.advance(frames)
}

/// Points a phone library's search at a desktop library that is receiving on this machine.
/// # Errors
/// 데스크톱 쪽이 받기를 켜지 않았으면 오류를 돌려준다
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub fn beside(phone: LibraryService, desktop: &LibraryService) -> Result<LibraryService, String> {
    let port = desktop
        .receiver
        .port()
        .ok_or("데스크톱이 받는 중이 아닙니다.")?;
    Ok(LibraryService {
        sender: Sender::new(Place::loopback(port)),
        ..phone
    })
}
