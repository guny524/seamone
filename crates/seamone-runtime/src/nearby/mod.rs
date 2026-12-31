//! Hands one recording to a desktop on the same network, in three parts: finding it, agreeing on six
//! digits over an encrypted connection, and streaming the bundle after the desktop accepts.

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod beacon;
mod discovery;
mod link;
mod network;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod receiver;
mod sender;
#[cfg(all(
    test,
    any(target_os = "linux", target_os = "macos", target_os = "windows")
))]
mod tests;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
pub(crate) use receiver::{Receiver, Shelf};
pub(crate) use sender::Sender;

use network::Network;
use seamone_core::nearby::GROUP;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::OnceLock,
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
    networks: fn() -> Vec<Network>,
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
            networks: network::attached,
        }
    }

    /// Stays inside this machine. Port 0 lets the system choose where a desktop listens.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) const fn loopback(port: u16) -> Self {
        Self {
            address: Ipv4Addr::LOCALHOST,
            port,
            patience: PATIENCE,
            networks: || vec![Network::new(Ipv4Addr::LOCALHOST, 8)],
        }
    }

    /// Whether a device at this address is on the same network as this one right now.
    fn reaches(self, peer: IpAddr) -> bool {
        network::contain(&(self.networks)(), peer)
    }

    /// The group reaches desktops wherever multicast works. The neighbours in the same /24 are asked
    /// one by one because many access points drop multicast and iOS sends it only for apps that
    /// hold Apple's multicast entitlement.
    fn doors(self, networks: &[Network]) -> Result<Vec<SocketAddr>, String> {
        if self.address.is_loopback() {
            return Ok(vec![SocketAddr::from((self.address, self.port))]);
        }
        if networks.is_empty() {
            return Err("연결된 네트워크가 없습니다. Wi-Fi나 유선 네트워크를 확인하세요.".into());
        }
        let neighbours = networks.iter().flat_map(|network| network.neighbours());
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
    Unconfirmed,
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
            Self::Unconfirmed => {
                "데스크톱이 저장하는 중에 연결이 끊겨 결과를 확인하지 못했습니다. 데스크톱 보관함에 녹음이 있는지 확인하고, 없으면 다시 보내세요."
            }
        }
    }
}

/// Which came first, the person's cancellation or the moment after which the recording is kept.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    Cancelled,
    Committed,
}

/// What the person decided about one transfer, shared with the thread that carries it out. Each
/// decision is made once and never replaced.
struct Control {
    session: String,
    patience: Duration,
    turn: OnceLock<Turn>,
    answer: OnceLock<bool>,
}

impl Control {
    fn new(patience: Duration) -> Self {
        Self {
            session: uuid::Uuid::new_v4().to_string(),
            patience,
            turn: OnceLock::new(),
            answer: OnceLock::new(),
        }
    }

    /// Returns whether the transfer is cancelled. One that is committed already stays so.
    fn cancel(&self) -> bool {
        *self.turn.get_or_init(|| Turn::Cancelled) == Turn::Cancelled
    }

    /// Returns whether the transfer may be kept. One that is cancelled already stays so.
    fn commit(&self) -> bool {
        *self.turn.get_or_init(|| Turn::Committed) == Turn::Committed
    }

    fn is_open(&self) -> bool {
        self.turn.get() != Some(&Turn::Cancelled)
    }

    fn check(&self) -> Result<(), Stop> {
        if self.is_open() {
            Ok(())
        } else {
            Err(Stop::Cancelled)
        }
    }

    /// Returns whether this is the answer that counts, which is the first one even if a later one
    /// says the same.
    fn decide(&self, accepted: bool) -> bool {
        self.answer.set(accepted).is_ok()
    }

    fn answer(&self) -> Option<bool> {
        self.answer.get().copied()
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
