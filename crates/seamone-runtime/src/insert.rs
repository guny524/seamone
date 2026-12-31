//! 받아쓴 글을 사용자가 보던 입력칸에 넣는 플랫폼 구현, 넣는 순서는 `seamone_core::insert::deliver` 가 정한다
#[cfg(target_os = "macos")]
pub(crate) mod macos;

use seamone_core::{insert::Delivery, permission::Access};

/// 보관함 서비스가 받아쓴 글을 넣을 때 쓰는 대상
pub(crate) enum Inserter {
    /// 이 플랫폼의 접근성 API 와 클립보드
    Native,
    /// 시험용 가짜 입력칸, 늘 커서 자리에 넣었다고 답하고 OS 의 클립보드와 키를 건드리지 않는다
    #[cfg(any(test, feature = "test-support"))]
    Fake,
}

impl Inserter {
    pub(crate) fn deliver(&self, text: &str) -> Delivery {
        match self {
            Self::Native => native(text),
            #[cfg(any(test, feature = "test-support"))]
            Self::Fake => seamone_core::insert::deliver(&mut fake::Field, text),
        }
    }

    /// 다른 앱의 입력칸에 글을 넣는 손쉬운 사용 권한의 지금 상태
    pub(crate) fn access(&self) -> Access {
        match self {
            Self::Native => native_access(),
            #[cfg(any(test, feature = "test-support"))]
            Self::Fake => Access::Granted,
        }
    }
}

#[cfg(target_os = "macos")]
fn native_access() -> Access {
    if macos::trusted() {
        Access::Granted
    } else {
        Access::Denied
    }
}

#[cfg(not(target_os = "macos"))]
const fn native_access() -> Access {
    Access::Unsupported
}

#[cfg(target_os = "macos")]
fn native(text: &str) -> Delivery {
    seamone_core::insert::deliver(&mut macos::Mac::new(), text)
}

#[cfg(not(target_os = "macos"))]
fn native(text: &str) -> Delivery {
    if text.is_empty() {
        Delivery::Empty
    } else {
        Delivery::Unsupported
    }
}

#[cfg(any(test, feature = "test-support"))]
mod fake {
    use seamone_core::insert::{Focus, Target, Write};

    pub(super) struct Field;

    impl Target for Field {
        type Identity = ();
        type Clipboard = ();
        fn identity(&self) -> Option<Self::Identity> {
            Some(())
        }
        fn trusted(&mut self) -> bool {
            true
        }
        fn focus(&mut self) -> Focus {
            Focus::Writable
        }
        fn write(&mut self, _text: &str) -> Write {
            Write::Applied
        }
        fn save_clipboard(&mut self) -> Option<()> {
            Some(())
        }
        fn put_text(&mut self, _text: &str) -> bool {
            false
        }
        fn clipboard_change(&mut self) -> isize {
            0
        }
        fn press_paste(&mut self) -> bool {
            false
        }
        fn wait_for_paste(&mut self) {}
        fn restore_clipboard(&mut self, (): ()) {}
    }
}
