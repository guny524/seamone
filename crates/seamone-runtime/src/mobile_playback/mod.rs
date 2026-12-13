//! Phone playback advances the read-only timeline using source samples.

mod cursor;
#[cfg(any(
    target_os = "android",
    target_os = "ios",
    all(
        test,
        any(target_os = "linux", target_os = "macos", target_os = "windows")
    )
))]
mod device;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub(super) use device::Preview;
