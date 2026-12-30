//! 첫 실행과 설정 화면이 보이는 마이크 권한을 운영체제의 묻는 창 없이 읽는다

use seamone_core::permission::Access;

/// 마이크 권한의 지금 상태, macOS 밖에서는 앱이 따로 켜는 곳이 없다
pub(crate) fn microphone() -> Access {
    #[cfg(target_os = "macos")]
    {
        macos_microphone()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Access::Unsupported
    }
}

#[cfg(target_os = "macos")]
fn macos_microphone() -> Access {
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};

    if !objc2::available!(macos = 10.14) {
        return Access::Granted;
    }
    // SAFETY: AVFoundation provides this immutable framework constant on the checked macOS version.
    let Some(media) = (unsafe { AVMediaTypeAudio }) else {
        return Access::Denied;
    };
    // SAFETY: media is the non-null AVFoundation audio media type and the call only reads the authorization status.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
        AVAuthorizationStatus::Authorized => Access::Granted,
        AVAuthorizationStatus::NotDetermined => Access::NotAsked,
        _ => Access::Denied,
    }
}
