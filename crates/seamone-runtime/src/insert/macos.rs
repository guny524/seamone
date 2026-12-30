//! macOS 접근성 API 로 포커스된 입력칸의 커서 자리에 쓰고, 쓰지 못하면 클립보드와 Command-V 로 붙여넣는다
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardWriting};
use objc2_application_services::{AXError, AXIsProcessTrusted, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFBoolean, CFNumber, CFRange, CFRetained, CFString, CFType};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};
use objc2_foundation::{NSArray, NSString};
use seamone_core::insert::{Focus, Target, Write};
use std::{ops::Range, ptr::NonNull, time::Duration};

const FOCUSED: &str = "AXFocusedUIElement";
const ROLE: &str = "AXRole";
const SELECTED_TEXT: &str = "AXSelectedText";
const VALUE: &str = "AXValue";
const CHARACTERS: &str = "AXNumberOfCharacters";
/// 접근성 쓰기를 받지 않아도 붙여넣기는 받는 입력칸의 역할
const TEXT_ROLES: [&str; 4] = ["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"];
/// 붙여넣기용 글의 형식(UTI)
const PLAIN_TEXT: &str = "public.utf8-plain-text";
/// ANSI 자판의 V 키(`kVK_ANSI_V`)
const V_KEY: u16 = 9;
/// Command-V 를 받은 앱이 클립보드를 읽기를 기다리는 시간
const PASTE_SETTLE: Duration = Duration::from_millis(300);
/// 쓴 뒤 입력칸 글자 수가 바뀌는지 다시 읽는 간격과 횟수, 다른 프로세스가 그리는 입력칸은 늦게 바뀐다
const VERIFY_STEP: Duration = Duration::from_millis(25);
const VERIFY_STEPS: u32 = 6;

/// 마지막으로 고른 입력칸
pub(crate) struct Mac {
    field: Option<CFRetained<AXUIElement>>,
}

impl Mac {
    pub(crate) fn new() -> Self {
        Self { field: None }
    }

    pub(crate) fn selected_range(&self) -> Option<(usize, Range<usize>)> {
        let field = self.field.as_ref()?;
        let total = characters(field)?;
        let selection = copy(field, "AXSelectedTextRange")?
            .downcast::<AXValue>()
            .ok()?;
        let mut range = CFRange::new(0, 0);
        // SAFETY: AXValueGetValue writes only a CFRange to this live CFRange and returns false if the encoded type differs.
        let valid =
            unsafe { selection.value(AXValueType::CFRange, NonNull::from(&mut range).cast()) };
        if !valid {
            return None;
        }
        let start = usize::try_from(range.location).ok()?;
        let end = start.checked_add(usize::try_from(range.length).ok()?)?;
        (end <= total).then_some((total, start..end))
    }

    pub(crate) fn range_text(&self, range: Range<usize>) -> Option<String> {
        let field = self.field.as_ref()?;
        if range.is_empty() || range.len() > seamone_core::review::MAX_TEXT_BYTES {
            return None;
        }
        let mut requested = CFRange::new(
            isize::try_from(range.start).ok()?,
            isize::try_from(range.len()).ok()?,
        );
        let attribute = CFString::from_str("AXStringForRange");
        let mut value: *const CFType = std::ptr::null();
        // SAFETY: AXStringForRange expects an AXValue made from a live CFRange. The copy call writes a +1 reference to the live out pointer on success.
        let result = unsafe {
            let encoded = AXValue::new(AXValueType::CFRange, NonNull::from(&mut requested).cast())?;
            if field.copy_parameterized_attribute_value(
                &attribute,
                &encoded,
                NonNull::from(&mut value),
            ) != AXError::Success
            {
                return None;
            }
            CFRetained::from_raw(NonNull::new(value.cast_mut())?)
        };
        result
            .downcast::<CFString>()
            .ok()
            .map(|text| text.to_string())
    }

    pub(crate) fn application(&self) -> Option<String> {
        let application = copy(&system_wide(), "AXFocusedApplication")?
            .downcast::<AXUIElement>()
            .ok()?;
        if text(&application, ROLE)?.as_str() != "AXApplication" {
            return None;
        }
        let field = copy(&application, FOCUSED)?
            .downcast::<AXUIElement>()
            .ok()?;
        if Some(&field) != self.field.as_ref() {
            return None;
        }
        text(&application, "AXTitle").filter(|name| !name.trim().is_empty())
    }
}

/// 클립보드의 항목마다 형식과 데이터
pub(crate) struct Saved(Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>>);

impl Target for Mac {
    type Identity = CFRetained<AXUIElement>;
    type Clipboard = Saved;

    fn trusted(&mut self) -> bool {
        trusted()
    }

    fn focus(&mut self) -> Focus {
        self.field =
            copy(&system_wide(), FOCUSED).and_then(|value| value.downcast::<AXUIElement>().ok());
        let Some(field) = &self.field else {
            return Focus::None;
        };
        classify(
            text(field, ROLE).as_deref(),
            text(field, "AXSubrole").as_deref(),
            flag(field, "AXEnabled"),
            flag(field, "AXEditable"),
            settable(field, SELECTED_TEXT),
            settable(field, VALUE),
        )
    }

    fn identity(&self) -> Option<Self::Identity> {
        self.field.clone()
    }

    fn write(&mut self, text_to_insert: &str) -> Write {
        let Some(field) = &self.field else {
            return Write::Refused;
        };
        let before = characters(field);
        let selection = copy(field, "AXSelectedTextRange");
        if !set(field, SELECTED_TEXT, &CFString::from_str(text_to_insert)) {
            return Write::Refused;
        }
        let Some(before) = before else {
            return Write::Applied;
        };
        for _ in 0..VERIFY_STEPS {
            if characters(field) != Some(before)
                || selection.is_some() && copy(field, "AXSelectedTextRange") != selection
            {
                return Write::Applied;
            }
            std::thread::sleep(VERIFY_STEP);
        }
        Write::Refused
    }

    fn save_clipboard(&mut self) -> Option<Saved> {
        saved(&NSPasteboard::generalPasteboard())
    }

    fn put_text(&mut self, text_to_paste: &str) -> bool {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        board.setString_forType(
            &NSString::from_str(text_to_paste),
            &NSString::from_str(PLAIN_TEXT),
        )
    }

    fn clipboard_change(&mut self) -> isize {
        NSPasteboard::generalPasteboard().changeCount()
    }

    fn press_paste(&mut self) -> bool {
        let [Some(down), Some(up)] =
            [true, false].map(|down| CGEvent::new_keyboard_event(None, V_KEY, down))
        else {
            return false;
        };
        for event in [&down, &up] {
            CGEvent::set_flags(Some(event), CGEventFlags::MaskCommand);
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(event));
        }
        true
    }

    fn wait_for_paste(&mut self) {
        std::thread::sleep(PASTE_SETTLE);
    }

    fn restore_clipboard(&mut self, saved: Saved) {
        if !restore(&NSPasteboard::generalPasteboard(), &saved) {
            eprintln!("이전 클립보드 항목을 복구하지 못했습니다.");
        }
    }
}

fn flag(element: &AXUIElement, attribute: &str) -> Option<bool> {
    Some(
        copy(element, attribute)?
            .downcast::<CFBoolean>()
            .ok()?
            .as_bool(),
    )
}

fn classify(
    role: Option<&str>,
    subrole: Option<&str>,
    enabled: Option<bool>,
    editable: Option<bool>,
    selection: bool,
    value: bool,
) -> Focus {
    if !role.is_some_and(|role| TEXT_ROLES.contains(&role))
        || subrole == Some("AXSecureTextField")
        || enabled == Some(false)
        || editable == Some(false)
    {
        Focus::None
    } else if selection {
        Focus::Writable
    } else if editable == Some(true) || (value && role != Some("AXComboBox")) {
        Focus::PasteOnly
    } else {
        Focus::None
    }
}

fn saved(board: &NSPasteboard) -> Option<Saved> {
    let mut copies = Vec::new();
    for item in board.pasteboardItems()?.to_vec() {
        let types = item.types().to_vec();
        if types.is_empty() {
            return None;
        }
        let copy = NSPasteboardItem::new();
        for kind in types {
            let data = item.dataForType(&kind)?;
            if !copy.setData_forType(&data, &kind) {
                return None;
            }
        }
        copies.push(ProtocolObject::from_retained(copy));
    }
    Some(Saved(copies))
}

fn restore(board: &NSPasteboard, saved: &Saved) -> bool {
    board.clearContents();
    saved.0.is_empty() || board.writeObjects(&NSArray::from_retained_slice(&saved.0))
}

/// 속성 값을 글로 읽는다, 글이 아니거나 읽지 못하면 `None`
fn text(element: &AXUIElement, attribute: &str) -> Option<String> {
    copy(element, attribute)?
        .downcast::<CFString>()
        .ok()
        .map(|value| value.to_string())
}

/// 입력칸의 글자 수(UTF-16 단위)를 읽는다
fn characters(element: &AXUIElement) -> Option<usize> {
    let count = copy(element, CHARACTERS)?
        .downcast::<CFNumber>()
        .ok()?
        .as_isize()?;
    usize::try_from(count).ok()
}

/// 이 앱이 접근성 클라이언트로 허락받았으면 참이다
pub(super) fn trusted() -> bool {
    // SAFETY: AXIsProcessTrusted takes no arguments and only reads this process's accessibility permission.
    unsafe { AXIsProcessTrusted() }
}

/// 모든 앱을 가리키는 접근성 요소, 포커스된 요소를 여기서 읽는다
fn system_wide() -> CFRetained<AXUIElement> {
    // SAFETY: AXUIElementCreateSystemWide takes no arguments and returns an owned, non-null element.
    unsafe { AXUIElement::new_system_wide() }
}

/// 속성 값을 하나 읽는다, 없거나 읽지 못하면 `None`
fn copy(element: &AXUIElement, attribute: &str) -> Option<CFRetained<CFType>> {
    let name = CFString::from_str(attribute);
    let mut value: *const CFType = std::ptr::null();
    // SAFETY: value is a live out pointer; on success AXUIElementCopyAttributeValue stores a +1 reference that CFRetained takes over once.
    unsafe {
        if element.copy_attribute_value(&name, NonNull::from(&mut value)) != AXError::Success {
            return None;
        }
        NonNull::new(value.cast_mut()).map(|value| CFRetained::from_raw(value))
    }
}

/// 속성을 바꿀 수 있으면 참이다
fn settable(element: &AXUIElement, attribute: &str) -> bool {
    let name = CFString::from_str(attribute);
    let mut settable: u8 = 0;
    // SAFETY: settable is a live out pointer to a Boolean that AXUIElementIsAttributeSettable writes once.
    let error = unsafe { element.is_attribute_settable(&name, NonNull::from(&mut settable)) };
    error == AXError::Success && settable != 0
}

/// 속성을 바꾼다, 접근성 API 가 받아들였으면 참이다(입력칸이 실제로 바뀌었는지는 다시 읽어 확인한다)
fn set(element: &AXUIElement, attribute: &str, value: &CFString) -> bool {
    let name = CFString::from_str(attribute);
    // SAFETY: AXSelectedText takes a CFString value and both references stay alive for the call.
    unsafe { element.set_attribute_value(&name, value) == AXError::Success }
}

#[cfg(test)]
mod tests {
    use super::{Focus, PLAIN_TEXT, classify, restore, saved};
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{NSPasteboard, NSPasteboardItem};
    use objc2_foundation::{NSArray, NSData, NSString};

    #[test]
    fn writable_value_alone_is_not_a_writable_text_field() {
        for role in [
            None,
            Some("AXButton"),
            Some("AXSlider"),
            Some("AXStaticText"),
            Some("AXComboBox"),
        ] {
            assert_eq!(
                classify(role, None, Some(true), None, false, true),
                Focus::None
            );
        }
        let field = Some("AXTextField");
        assert_eq!(classify(field, None, None, None, false, false), Focus::None);
        assert_eq!(
            classify(field, None, Some(false), None, true, true),
            Focus::None
        );
        assert_eq!(
            classify(field, None, None, Some(false), true, true),
            Focus::None
        );
        assert_eq!(
            classify(field, Some("AXSecureTextField"), None, None, true, true),
            Focus::None
        );
        assert_eq!(
            classify(field, None, None, None, true, true),
            Focus::Writable
        );
        assert_eq!(
            classify(field, None, None, Some(true), false, false),
            Focus::PasteOnly
        );
    }

    fn contents(board: &NSPasteboard) -> Vec<Vec<(String, Vec<u8>)>> {
        board
            .pasteboardItems()
            .unwrap()
            .to_vec()
            .iter()
            .map(|item| {
                item.types()
                    .to_vec()
                    .into_iter()
                    .map(|kind| (kind.to_string(), item.dataForType(&kind).unwrap().to_vec()))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn every_item_and_type_comes_back_after_a_paste() {
        let board =
            NSPasteboard::pasteboardWithName(&NSString::from_str("com.seamone.insert-test"));
        let first = NSPasteboardItem::new();
        first.setString_forType(
            &NSString::from_str("원래 글"),
            &NSString::from_str(PLAIN_TEXT),
        );
        first.setData_forType(
            &NSData::with_bytes(b"{\\rtf1 original}"),
            &NSString::from_str("public.rtf"),
        );
        let second = NSPasteboardItem::new();
        second.setData_forType(
            &NSData::with_bytes(&[1, 2, 3]),
            &NSString::from_str("com.example.seamone"),
        );
        board.clearContents();
        assert!(board.writeObjects(&NSArray::from_retained_slice(&[
            ProtocolObject::from_retained(first),
            ProtocolObject::from_retained(second),
        ])));
        let before = contents(&board);
        assert_eq!(before.len(), 2);

        let kept = saved(&board).unwrap();
        board.clearContents();
        assert!(board.setString_forType(
            &NSString::from_str("받아쓴 글"),
            &NSString::from_str(PLAIN_TEXT)
        ));
        assert!(restore(&board, &kept));
        assert_eq!(contents(&board), before);

        assert!(restore(&board, &super::Saved(Vec::new())));
        assert_eq!(saved(&board).unwrap().0.len(), 0);
        assert_eq!(contents(&board).len(), 0);
    }
}
