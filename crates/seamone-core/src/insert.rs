//! 받아쓴 글을 사용자가 보던 입력칸에 넣는 순서, 플랫폼 호출은 [`Target`] 구현이 맡고 여기서는 순서와 클립보드를 되돌리는 조건만 정한다.
use serde::{Deserialize, Serialize};

/// 받아쓴 글이 어디로 갔는지, 상태 막대가 이 값으로 안내와 복사 단추를 고른다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// 넣을 글이 없었다
    Empty,
    /// 접근성 API 로 입력칸의 커서 자리에 넣었다
    Inserted,
    /// 클립보드에 잠시 넣고 붙여넣기 키를 보냈다, 사용자가 그 사이 다른 것을 복사하지 않았으면 원래 클립보드를 되돌렸다
    Pasted,
    /// 접근성 권한이 없어 입력칸을 찾지도 붙여넣기 키를 보내지도 못했다, 클립보드는 건드리지 않았다
    NoPermission,
    /// 글을 받을 입력칸에 포커스가 없다, 클립보드는 건드리지 않았다
    NoField,
    /// 입력칸에 넣지 못했고 붙여넣기 키도 보내지 못했다
    Failed,
    /// 이 플랫폼은 아직 입력칸에 넣지 못한다
    Unsupported,
}

impl Delivery {
    /// 글이 입력칸에 들어가지 않아 상태 막대가 마지막 받아쓴 글의 복사 단추를 보여야 하면 참이다
    #[must_use]
    pub const fn offers_copy(self) -> bool {
        matches!(
            self,
            Self::NoPermission | Self::NoField | Self::Failed | Self::Unsupported
        )
    }
}

/// 포커스를 가진 화면 요소가 글을 받을 수 있는지
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// 포커스가 없거나 글을 받지 않는 요소(목록, 단추 같은)다
    None,
    /// 입력칸이고 접근성 API 로 커서 자리에 쓸 수 있다
    Writable,
    /// 입력칸이지만 접근성 쓰기를 받지 않는다, 붙여넣기로만 넣는다
    PasteOnly,
}

/// 접근성 API 로 커서 자리에 쓴 결과
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Write {
    /// 쓴 뒤 다시 읽어 글이 들어간 것을 확인했다
    Applied,
    /// 쓰기를 거절했거나 받았다고 답하고도 입력칸을 바꾸지 않았다
    Refused,
}

/// 입력칸과 클립보드를 다루는 플랫폼 호출, macOS 구현과 시험용 가짜 구현이 있다
pub trait Target {
    /// 입력칸의 본문이나 선택한 글을 읽지 않고 비교할 수 있는 요소 식별자
    type Identity: Eq;
    /// 붙여넣기 전에 저장해 둔 클립보드의 모든 항목과 형식
    type Clipboard;
    /// 다른 앱의 입력칸을 보고 키를 보낼 권한이 있으면 참이다
    fn trusted(&mut self) -> bool;
    /// 지금 포커스를 가진 요소를 고른다, [`Self::write`] 는 여기서 고른 요소에 쓴다
    fn focus(&mut self) -> Focus;
    /// 방금 확인한 입력칸의 식별자. 같은 칸인지 판단할 수 없으면 `None`이다.
    fn identity(&self) -> Option<Self::Identity>;
    /// 고른 입력칸의 커서 자리(선택한 글이 있으면 그 자리)에 글을 쓰고 다시 읽어 확인한다
    fn write(&mut self, text: &str) -> Write;
    /// 클립보드의 모든 항목과 형식을 보존할 수 없으면 `None`을 반환한다.
    fn save_clipboard(&mut self) -> Option<Self::Clipboard>;
    /// 클립보드를 비우고 글만 담는다, 담지 못하면 거짓이다
    fn put_text(&mut self, text: &str) -> bool;
    /// 클립보드가 바뀔 때마다 늘어나는 번호, 사용자가 그 사이 복사했는지 가른다
    fn clipboard_change(&mut self) -> isize;
    /// 붙여넣기 키를 보낸다, 보내지 못하면 거짓이다
    fn press_paste(&mut self) -> bool;
    /// 붙여넣을 앱이 키를 받고 클립보드를 읽을 때까지 기다린다
    fn wait_for_paste(&mut self);
    /// 저장해 둔 클립보드를 그대로 되돌린다
    fn restore_clipboard(&mut self, saved: Self::Clipboard);
}

/// 받아쓰기를 시작할 때의 대상. 실패한 경우에는 자동 입력을 건너뛸 까닭만 기억한다.
pub struct Destination<I>(Result<I, Delivery>);

/// 접근 권한과 입력 가능 여부를 확인하고 본문은 읽지 않는다.
pub fn remember<T: Target>(target: &mut T) -> Destination<T::Identity> {
    Destination(focused(target).map(|(_, id)| id))
}

fn focused<T: Target>(target: &mut T) -> Result<(Focus, T::Identity), Delivery> {
    if !target.trusted() {
        return Err(Delivery::NoPermission);
    }
    let focus = target.focus();
    if focus == Focus::None {
        return Err(Delivery::NoField);
    }
    Ok((focus, target.identity().ok_or(Delivery::NoField)?))
}

/// 받아쓰기를 시작할 때와 같은 입력칸일 때만 자동으로 넣는다.
pub fn deliver_to<T: Target>(
    target: &mut T,
    destination: &Destination<T::Identity>,
    text: &str,
) -> Delivery {
    if text.is_empty() {
        return Delivery::Empty;
    }
    let expected = match &destination.0 {
        Ok(id) => id,
        Err(delivery) => return *delivery,
    };
    insert(target, Some(expected), text)
}

/// 받아쓴 글을 포커스된 입력칸에 넣는다
///
/// 권한이 없거나 입력칸이 없으면 클립보드를 건드리지 않는다, 접근성 쓰기가 안 되는 입력칸에만 붙여넣고,
/// 붙여넣은 뒤 클립보드가 우리가 담은 그대로일 때만 원래 클립보드를 되돌린다(사용자가 그 사이 복사한 것을 지우지 않는다)
pub fn deliver<T: Target>(target: &mut T, text: &str) -> Delivery {
    if text.is_empty() {
        return Delivery::Empty;
    }
    insert(target, None, text)
}

fn insert<T: Target>(target: &mut T, expected: Option<&T::Identity>, text: &str) -> Delivery {
    let (focus, id) = match focused(target) {
        Ok(field) => field,
        Err(delivery) => return delivery,
    };
    if expected.is_some_and(|expected| expected != &id) {
        return Delivery::NoField;
    }
    if focus == Focus::Writable && target.write(text) == Write::Applied {
        return Delivery::Inserted;
    }
    let same = |target: &mut T| focused(target).is_ok_and(|(_, current)| current == id);
    if !same(target) {
        return Delivery::NoField;
    }
    let before = target.clipboard_change();
    let Some(saved) = target.save_clipboard() else {
        return Delivery::Failed;
    };
    if !same(target) {
        return Delivery::NoField;
    }
    if target.clipboard_change() != before {
        return Delivery::Failed;
    }
    let put = target.put_text(text);
    let ours = target.clipboard_change();
    let pasted = put && same(target) && target.clipboard_change() == ours && target.press_paste();
    if pasted {
        target.wait_for_paste();
    }
    if target.clipboard_change() == ours {
        target.restore_clipboard(saved);
    }
    if pasted {
        Delivery::Pasted
    } else {
        Delivery::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::{Delivery, Focus, Target, Write, deliver, deliver_to, remember};

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Fault {
        Untrusted,
        RefusesWrite,
        MovesOnWrite,
        UnreadableClipboard,
        UserCopiesDuringSave,
        UserCopiesBeforeKey,
        CannotPut,
        CannotPress,
        UserCopiesWhilePasting,
    }

    struct Fake {
        id: Option<u32>,
        fault: Option<Fault>,
        focus: Focus,
        field: String,
        clipboard: Vec<String>,
        change: isize,
        calls: Vec<&'static str>,
    }

    impl Fake {
        fn new(focus: Focus) -> Self {
            Self::failing(focus, None)
        }

        fn failing(focus: Focus, fault: Option<Fault>) -> Self {
            Self {
                id: Some(1),
                fault,
                focus,
                field: String::new(),
                clipboard: vec!["rich text".into(), "image".into()],
                change: 7,
                calls: Vec::new(),
            }
        }
    }

    impl Target for Fake {
        type Identity = u32;
        type Clipboard = Vec<String>;
        fn trusted(&mut self) -> bool {
            self.calls.push("trusted");
            self.fault != Some(Fault::Untrusted)
        }
        fn focus(&mut self) -> Focus {
            self.calls.push("focus");
            if self.fault == Some(Fault::UserCopiesBeforeKey) && self.calls.contains(&"put") {
                self.change += 1;
                self.clipboard = vec!["user copy".into()];
            }
            self.focus
        }
        fn identity(&self) -> Option<Self::Identity> {
            self.id
        }
        fn write(&mut self, text: &str) -> Write {
            self.calls.push("write");
            if self.fault == Some(Fault::MovesOnWrite) {
                self.id = Some(2);
                return Write::Refused;
            }
            if self.fault == Some(Fault::RefusesWrite) {
                Write::Refused
            } else {
                self.field.push_str(text);
                Write::Applied
            }
        }
        fn save_clipboard(&mut self) -> Option<Self::Clipboard> {
            self.calls.push("save");
            let saved = self.clipboard.clone();
            if self.fault == Some(Fault::UserCopiesDuringSave) {
                self.change += 1;
                self.clipboard = vec!["user copy".into()];
            }
            (self.fault != Some(Fault::UnreadableClipboard)).then_some(saved)
        }
        fn put_text(&mut self, text: &str) -> bool {
            self.calls.push("put");
            self.change += 1;
            let puts = self.fault != Some(Fault::CannotPut);
            self.clipboard = if puts { vec![text.into()] } else { Vec::new() };
            puts
        }
        fn clipboard_change(&mut self) -> isize {
            self.change
        }
        fn press_paste(&mut self) -> bool {
            self.calls.push("press");
            let presses = self.fault != Some(Fault::CannotPress);
            if presses {
                self.field.push_str(&self.clipboard[0]);
            }
            presses
        }
        fn wait_for_paste(&mut self) {
            self.calls.push("wait");
            if self.fault == Some(Fault::UserCopiesWhilePasting) {
                self.change += 1;
                self.clipboard = vec!["user copy".into()];
            }
        }
        fn restore_clipboard(&mut self, saved: Self::Clipboard) {
            self.calls.push("restore");
            self.change += 1;
            self.clipboard = saved;
        }
    }

    #[test]
    fn automatic_delivery_checks_the_original_field_but_manual_paste_uses_the_current_one() {
        for focus in [Focus::Writable, Focus::PasteOnly] {
            let mut target = Fake::new(focus);
            let start = remember(&mut target);
            target.id = Some(2);
            assert_eq!(
                deliver_to(&mut target, &start, "private"),
                Delivery::NoField
            );
            assert_eq!(target.field, "");
            assert!(
                target
                    .calls
                    .iter()
                    .all(|call| matches!(*call, "trusted" | "focus"))
            );
            assert_eq!(target.change, 7);
            assert!(!deliver(&mut target, "manual").offers_copy());
            assert_eq!(target.field, "manual");
            target.id = Some(1);
            assert!(!deliver_to(&mut target, &start, "same").offers_copy());
        }
    }

    #[test]
    fn moving_to_a_different_field_after_refusal_skips_the_clipboard() {
        let mut target = Fake::failing(Focus::Writable, Some(Fault::MovesOnWrite));
        let start = remember(&mut target);
        assert_eq!(
            deliver_to(&mut target, &start, "private"),
            Delivery::NoField
        );
        assert!(!target.calls.contains(&"save"));
        assert_eq!(target.change, 7);
        assert_eq!(target.field, "");
    }

    #[test]
    fn losing_or_gaining_focus_after_start_never_redirects_automatic_delivery() {
        for (before, after) in [
            (Focus::None, Focus::Writable),
            (Focus::Writable, Focus::None),
        ] {
            let mut target = Fake::new(before);
            let start = remember(&mut target);
            target.focus = after;
            assert_eq!(
                deliver_to(&mut target, &start, "private"),
                Delivery::NoField
            );
            assert_eq!(target.change, 7);
            assert_eq!(target.field, "");
        }
        let mut target = Fake::new(Focus::Writable);
        let start = remember(&mut target);
        target.id = None;
        assert_eq!(
            deliver_to(&mut target, &start, "private"),
            Delivery::NoField
        );
        assert_eq!(target.change, 7);
        assert_eq!(target.field, "");
    }

    #[test]
    fn a_writable_field_gets_the_text_without_touching_the_clipboard() {
        let mut target = Fake::new(Focus::Writable);
        assert_eq!(deliver(&mut target, "dictation"), Delivery::Inserted);
        assert_eq!(target.field, "dictation");
        assert_eq!(target.clipboard, ["rich text", "image"]);
        assert_eq!(target.calls, ["trusted", "focus", "write"]);
    }

    #[test]
    fn a_refused_write_pastes_and_restores_every_clipboard_item() {
        for focus in [Focus::Writable, Focus::PasteOnly] {
            let mut target = Fake::failing(focus, Some(Fault::RefusesWrite));
            assert_eq!(deliver(&mut target, "dictation"), Delivery::Pasted);
            assert_eq!(target.field, "dictation");
            assert_eq!(target.clipboard, ["rich text", "image"]);
            let clipboard: Vec<_> = target
                .calls
                .iter()
                .copied()
                .filter(|call| !matches!(*call, "trusted" | "focus" | "write"))
                .collect();
            assert_eq!(clipboard, ["save", "put", "press", "wait", "restore"]);
            assert_eq!(target.calls.contains(&"write"), focus == Focus::Writable);
        }
    }

    #[test]
    fn an_incomplete_clipboard_snapshot_does_not_clear_or_paste_anything() {
        let mut target = Fake::failing(Focus::PasteOnly, Some(Fault::UnreadableClipboard));
        assert_eq!(deliver(&mut target, "dictation"), Delivery::Failed);
        assert_eq!(target.field, "");
        assert_eq!(target.clipboard, ["rich text", "image"]);
        assert!(!target.calls.contains(&"put"));
        assert!(!target.calls.contains(&"press"));
    }

    #[test]
    fn an_intervening_copy_is_neither_pasted_nor_replaced_by_the_snapshot() {
        for fault in [Fault::UserCopiesDuringSave, Fault::UserCopiesBeforeKey] {
            let mut target = Fake::failing(Focus::PasteOnly, Some(fault));
            let field = remember(&mut target);
            assert_eq!(
                deliver_to(&mut target, &field, "dictation"),
                Delivery::Failed
            );
            assert_eq!(target.clipboard, ["user copy"]);
            assert_eq!(target.field, "");
            assert!(!target.calls.contains(&"press"));
            assert!(!target.calls.contains(&"restore"));
        }
    }

    #[test]
    fn a_copy_made_while_pasting_is_kept() {
        let mut target = Fake::failing(Focus::PasteOnly, Some(Fault::UserCopiesWhilePasting));
        assert_eq!(deliver(&mut target, "dictation"), Delivery::Pasted);
        assert_eq!(target.clipboard, ["user copy"]);
        assert!(!target.calls.contains(&"restore"));
    }

    #[test]
    fn without_permission_or_a_field_the_clipboard_is_untouched() {
        let mut untrusted = Fake::failing(Focus::Writable, Some(Fault::Untrusted));
        assert_eq!(deliver(&mut untrusted, "dictation"), Delivery::NoPermission);
        assert_eq!(untrusted.calls, ["trusted"]);

        let mut unfocused = Fake::new(Focus::None);
        assert_eq!(deliver(&mut unfocused, "dictation"), Delivery::NoField);
        assert_eq!(unfocused.calls, ["trusted", "focus"]);

        for target in [untrusted, unfocused] {
            assert_eq!(target.clipboard, ["rich text", "image"]);
            assert_eq!(target.change, 7);
            assert_eq!(target.field, "");
        }
    }

    #[test]
    fn a_failed_paste_still_restores_the_clipboard() {
        let mut unpressed = Fake::failing(Focus::PasteOnly, Some(Fault::CannotPress));
        assert_eq!(deliver(&mut unpressed, "dictation"), Delivery::Failed);
        assert!(!unpressed.calls.contains(&"wait"));

        let mut unput = Fake::failing(Focus::PasteOnly, Some(Fault::CannotPut));
        assert_eq!(deliver(&mut unput, "dictation"), Delivery::Failed);
        assert!(!unput.calls.contains(&"press"));

        for target in [unpressed, unput] {
            assert_eq!(target.clipboard, ["rich text", "image"]);
            assert_eq!(target.field, "");
        }
    }

    #[test]
    fn empty_text_does_nothing_and_only_missed_deliveries_offer_a_copy() {
        let mut target = Fake::new(Focus::Writable);
        assert_eq!(deliver(&mut target, ""), Delivery::Empty);
        assert_eq!(target.calls, Vec::<&str>::new());
        let offered: Vec<Delivery> = [
            Delivery::Empty,
            Delivery::Inserted,
            Delivery::Pasted,
            Delivery::NoPermission,
            Delivery::NoField,
            Delivery::Failed,
            Delivery::Unsupported,
        ]
        .into_iter()
        .filter(|delivery| delivery.offers_copy())
        .collect();
        assert_eq!(
            offered,
            [
                Delivery::NoPermission,
                Delivery::NoField,
                Delivery::Failed,
                Delivery::Unsupported
            ]
        );
        assert_eq!(
            serde_json::to_string(&Delivery::NoField).unwrap(),
            "\"no_field\""
        );
    }
}
