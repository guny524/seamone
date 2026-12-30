//! Fixtures for IPC tests, enabled only by the host's development dependency.

use crate::{LibraryService, audio::canonical_spec};
use seamone_core::review::Segment;
use std::path::Path;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::sync::{Arc, atomic::AtomicBool};

/// # Errors
/// 보관함 생성과 DB 초기화가 실패하면 오류를 돌려준다
pub fn open(root: &Path) -> Result<LibraryService, String> {
    let service = LibraryService {
        listening: crate::playback_evidence::Playbacks::fake(),
        inserter: crate::insert::Inserter::Fake,
        ..LibraryService::open(root)?
    };
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    let service = LibraryService {
        recorder: crate::capture::Recorder::fake(),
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

/// # Errors
/// 시험용 WAV 생성, 가져오기, 전사 저장이 실패하면 오류를 돌려준다
pub fn transcribed(root: &Path) -> Result<(LibraryService, Segment), String> {
    let service = open(root)?;
    let source = root.join("test-input.wav");
    let mut wav = hound::WavWriter::create(&source, canonical_spec()).map_err(|e| e.to_string())?;
    for sample in 0_i16..16_000 {
        wav.write_sample(sample).map_err(|e| e.to_string())?;
    }
    wav.finalize().map_err(|e| e.to_string())?;
    let info = service.import_path(&source, || true)?;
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
