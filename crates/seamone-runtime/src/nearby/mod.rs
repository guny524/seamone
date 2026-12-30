//! Hands one recording to a desktop on the same network, in three parts: finding it, agreeing on six
//! digits over an encrypted connection, and streaming the bundle after the desktop accepts.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod beacon;
mod discovery;
mod link;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod receiver;
mod sender;
#[cfg(test)]
mod tests;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) use receiver::{Receiver, Shelf};
pub(crate) use sender::Sender;

use seamone_core::nearby::GROUP;
use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// Longest single wait on a socket, and so the delay before a cancelled transfer lets go.
const TICK: Duration = Duration::from_millis(100);
/// How long the other device's program may stay silent before the transfer gives up.
const PATIENCE: Duration = Duration::from_secs(30);
/// Patience with the person who reads the digits or decides about the recording.
const PERSON: Duration = Duration::from_secs(300);

/// The network a search covers and a desktop listens on.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    address: Ipv4Addr,
    port: u16,
    patience: Duration,
}

impl Place {
    #[cfg(not(test))]
    pub(crate) const fn usual() -> Self {
        Self::local_network()
    }

    #[cfg(test)]
    pub(crate) const fn usual() -> Self {
        Self::loopback(0)
    }

    #[cfg(not(test))]
    const fn local_network() -> Self {
        Self {
            address: Ipv4Addr::UNSPECIFIED,
            port: seamone_core::nearby::PORT,
            patience: PATIENCE,
        }
    }

    /// Stays inside this machine. Port 0 lets the system choose where a desktop listens.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn loopback(port: u16) -> Self {
        Self {
            address: Ipv4Addr::LOCALHOST,
            port,
            patience: PATIENCE,
        }
    }

    /// The group reaches desktops wherever multicast works. The neighbours in the same /24 are asked
    /// one by one because many access points drop multicast and iOS sends it only for apps that
    /// hold Apple's multicast entitlement.
    fn doors(self) -> Result<Vec<SocketAddr>, String> {
        if self.address.is_loopback() {
            return Ok(vec![SocketAddr::from((self.address, self.port))]);
        }
        let [first, second, third, _] = discovery::own_address(self.port)?.octets();
        let neighbours = (1..=254).map(|last| Ipv4Addr::new(first, second, third, last));
        Ok(std::iter::once(Ipv4Addr::from(GROUP))
            .chain(neighbours)
            .map(|address| SocketAddr::from((address, self.port)))
            .collect())
    }
}

/// Why a transfer ended before its result was known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Cancelled,
    Unreachable,
    Refused,
    Disconnected,
    Silent,
    Confused,
    Unprepared,
}

impl Stop {
    const fn reason(self) -> &'static str {
        match self {
            Self::Cancelled => "전송을 취소했습니다.",
            Self::Unreachable => {
                "데스크톱에 연결하지 못했습니다. 같은 네트워크인지 확인하고 다시 찾으세요."
            }
            Self::Refused => {
                "데스크톱이 연결을 받지 않았습니다. 다른 휴대폰에서 받는 중이거나 받기를 그만뒀을 수 있습니다."
            }
            Self::Disconnected => {
                "상대 기기와 연결이 끊겼습니다. 상대가 취소했거나 네트워크가 끊겼습니다."
            }
            Self::Silent => "상대 기기가 오래 응답하지 않아 전송을 멈췄습니다.",
            Self::Confused => "상대 기기와 전송 순서가 맞지 않습니다. 두 앱의 버전을 확인하세요.",
            Self::Unprepared => "암호화 연결을 준비하지 못했습니다.",
        }
    }
}

/// What the person decided about one transfer, shared with the thread that carries it out.
struct Control {
    session: String,
    patience: Duration,
    cancelled: AtomicBool,
    answer: Mutex<Option<bool>>,
}

impl Control {
    fn new(patience: Duration) -> Self {
        Self {
            session: uuid::Uuid::new_v4().to_string(),
            patience,
            cancelled: AtomicBool::new(false),
            answer: Mutex::new(None),
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    fn is_open(&self) -> bool {
        !self.cancelled.load(Ordering::SeqCst)
    }

    fn check(&self) -> Result<(), Stop> {
        if self.is_open() {
            Ok(())
        } else {
            Err(Stop::Cancelled)
        }
    }

    fn decide(&self, accepted: bool) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(accepted);
    }

    fn answer(&self) -> Option<bool> {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(target_os = "ios")]
fn device_name() -> String {
    "iOS 기기".into()
}

#[cfg(target_os = "android")]
fn device_name() -> String {
    "Android 기기".into()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn device_name() -> String {
    seamone_core::nearby::display_name(&gethostname::gethostname().to_string_lossy())
}
