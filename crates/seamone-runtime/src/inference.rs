use crate::LibraryService;
use seamone_core::review::Segment;
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

#[derive(Default)]
pub(super) struct Progress(Mutex<HashMap<String, Vec<String>>>);

impl Progress {
    fn active(&self) -> MutexGuard<'_, HashMap<String, Vec<String>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn lines(&self, id: &str, offset: Option<u32>) -> Vec<String> {
        let active = self.active();
        let Some(lines) = active.get(id) else {
            return Vec::new();
        };
        match offset {
            Some(offset) => lines
                .iter()
                .skip(offset as usize)
                .take(64)
                .cloned()
                .collect(),
            None => lines.last().cloned().into_iter().collect(),
        }
    }
}

#[must_use]
pub const fn available() -> bool {
    cfg!(all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    ))
}

pub fn select(state: &LibraryService, path: &Path) -> Result<(), String> {
    if !available() {
        return Err("이 설치본에는 Whisper 엔진이 없습니다.".into());
    }
    if crate::audio::digest(path)? != SMALL_SHA256 {
        return Err(seamone_core::model::DIGEST_MISMATCH.into());
    }
    state.store()?.set_setting(
        "whisper_model",
        path.to_str().ok_or("모델 경로를 읽지 못했습니다.")?,
    )?;
    state.background.notify();
    Ok(())
}

pub use seamone_asr::SMALL_SHA256;

pub fn transcribe(state: &LibraryService, id: &str) -> Result<Vec<Segment>, String> {
    let choice = state
        .language()?
        .unwrap_or(seamone_core::speech::LanguageChoice::Auto);
    transcribe_in(state, id, &choice)
}

pub(crate) fn transcribe_in(
    state: &LibraryService,
    id: &str,
    choice: &seamone_core::speech::LanguageChoice,
) -> Result<Vec<Segment>, String> {
    let _foreground = state.background.foreground.enter();
    #[cfg(all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    ))]
    {
        let path = state.store()?.setting("whisper_model")?.ok_or("음성 인식 모델을 아직 받지 못했습니다. 모델 내려받기가 끝난 뒤 다시 받아쓰세요. 저장한 녹음은 그대로 있습니다.")?;
        let mut engine = seamone_asr::WhisperTranscriber::load(Path::new(&path))
            .map_err(|error| match error {
                seamone_asr::TranscribeError::ModelUnavailable(reason) => format!(
                    "모델을 불러오지 못했습니다. {reason} 앱을 다시 열면 모델 파일을 확인하고 필요하면 새로 내려받습니다."
                ),
                other => other.to_string(),
            })?;
        let name = engine.engine_name();
        with_engine(state, id, choice, &mut engine, name, SMALL_SHA256)
    }
    #[cfg(not(all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    )))]
    {
        let _ = (state, id, choice);
        Err("이 설치본에는 Whisper 엔진이 없습니다. desktop-whisper feature로 만든 데스크톱 설치본을 사용하세요. 가져온 WAV와 수정본은 보관함에 남습니다.".into())
    }
}

#[cfg(any(
    test,
    feature = "test-support",
    all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    )
))]
pub(super) fn with_engine(
    state: &LibraryService,
    id: &str,
    choice: &seamone_core::speech::LanguageChoice,
    engine: &mut dyn seamone_asr::Transcriber,
    name: &str,
    model: &str,
) -> Result<Vec<Segment>, String> {
    struct Active<'a>(&'a Progress, &'a str);
    impl Drop for Active<'_> {
        fn drop(&mut self) {
            self.0.active().remove(self.1);
        }
    }

    {
        let mut active = state.progress.active();
        if active.contains_key(id) {
            return Err("이 녹음을 이미 받아쓰고 있습니다.".into());
        }
        active.insert(id.to_owned(), Vec::new());
    }
    let _active = Active(&state.progress, id);
    let (info, source) = state.store()?.prepare_transcription_source(id)?;
    let audio = source.verify()?;
    let (segments, language) =
        crate::audio::transcription::transcribe(audio, engine, choice, |text| {
            if let Some(lines) = state.progress.active().get_mut(id) {
                lines.push(text.to_owned());
            }
        })?;
    state
        .store()?
        .commit_transcription(&info, segments, name, model, language)
}
