//! 기기 안에서 받아쓴 글을 같은 언어로 정리하는 엔진의 계약.

/// 원문으로 돌아가야 하는 이유. 잘린 응답에는 정리본을 붙이지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CleanError {
    /// 이 기기에 정리 모델이 없다.
    Unavailable,
    /// 응답의 종료 토큰을 받기 전에 출력이 끊겼다.
    Truncated,
    /// 모델을 실행하거나 응답을 읽지 못했다.
    Failed,
}

/// 받아쓴 원문을 정리한다. 자동 감지를 고른 사람에게는 언어 힌트를 강제하지 않는다.
pub trait Cleaner {
    /// # Errors
    /// 모델이 없거나 실행이 실패하거나 응답이 잘리면 그 사유를 돌려준다.
    fn clean(&mut self, raw: &str, language: Option<&str>) -> Result<String, CleanError>;
}
