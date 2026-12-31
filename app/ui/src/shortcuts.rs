//! 받아쓰기 단축키의 운영체제별 이름, 상태 막대와 첫 실행의 연습 단계와 설정이 같은 이름을 보인다

/// 받아쓰기 단축키(D10)와 마지막 받아쓰기 붙여넣기 단축키(D6)를 운영체제의 키 이름으로 부른다
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcuts {
    pub dictate: &'static str,
    pub paste_last: &'static str,
}

impl Shortcuts {
    /// 브라우저의 user agent 로 운영체제를 가른다, host 는 같은 키를 Alt(Option)+Space 와 Control+Super(Command, Win)+V 로 등록한다
    pub fn for_user_agent(user_agent: &str) -> Self {
        if user_agent.contains("Mac") {
            Self {
                dictate: "Option+Space",
                paste_last: "Ctrl+Command+V",
            }
        } else if user_agent.contains("Windows") {
            Self {
                dictate: "Alt+Space",
                paste_last: "Ctrl+Win+V",
            }
        } else {
            Self {
                dictate: "Alt+Space",
                paste_last: "Ctrl+Super+V",
            }
        }
    }

    pub fn here() -> Self {
        let user_agent = web_sys::window()
            .and_then(|window| window.navigator().user_agent().ok())
            .unwrap_or_default();
        Self::for_user_agent(&user_agent)
    }

    /// 듣는 동안 보이는 안내
    pub fn listening_hint(self) -> String {
        format!(
            "{} 다시 누르면 끝 · 누른 채 말하면 뗄 때 끝 · Esc 취소",
            self.dictate
        )
    }

    /// 복사 팝업 아래의 안내
    pub fn paste_last_hint(self) -> String {
        format!(
            "{} 로 마지막 받아쓰기를 붙여 넣을 수 있습니다",
            self.paste_last
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Shortcuts;

    #[test]
    fn shortcut_hints_use_the_key_names_of_each_operating_system() {
        let mac = Shortcuts::for_user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)");
        assert_eq!(
            mac.listening_hint(),
            "Option+Space 다시 누르면 끝 · 누른 채 말하면 뗄 때 끝 · Esc 취소"
        );
        assert_eq!(
            mac.paste_last_hint(),
            "Ctrl+Command+V 로 마지막 받아쓰기를 붙여 넣을 수 있습니다"
        );
        let windows = Shortcuts::for_user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)");
        assert_eq!(windows.dictate, "Alt+Space");
        assert_eq!(windows.paste_last, "Ctrl+Win+V");
        let linux = Shortcuts::for_user_agent("Mozilla/5.0 (X11; Linux x86_64)");
        assert_eq!(linux.dictate, "Alt+Space");
        assert_eq!(linux.paste_last, "Ctrl+Super+V");
    }
}
