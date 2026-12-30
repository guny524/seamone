use super::{
    CLEAN, Delivery, Fixture, LabelState, LibraryService, Options, RAW, Request, label_request,
    record, service,
};
use crate::keyboard::edits::{Field, Observation, Watch};
use std::{cell::Cell, ops::Range, sync::mpsc};

struct Editor {
    identity: Cell<Option<u8>>,
    value: String,
    selection: Range<usize>,
    reads: Cell<usize>,
    moved: bool,
}

const LEFT: &str = "다른 글 🐾 ";
const RIGHT: &str = " 끝 문장";
const EDITED: &str = "회의를 지금 시작합니다. 🎉";

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

impl Editor {
    fn new() -> Self {
        let mut field = Self {
            identity: Cell::new(Some(1)),
            value: String::new(),
            selection: 0..0,
            reads: Cell::new(0),
            moved: false,
        };
        field.replace("선택한 낱말");
        field.selection.start = units(LEFT);
        field
    }

    fn replace(&mut self, text: &str) {
        self.value = format!("{LEFT}{text}{RIGHT}");
        let caret = units(LEFT) + units(text);
        self.selection = caret..caret;
    }
}

impl Field for Editor {
    type Id = u8;

    fn current(&mut self) -> Option<u8> {
        self.identity.get()
    }

    fn selection(&self) -> Option<(usize, Range<usize>)> {
        Some((units(&self.value), self.selection.clone()))
    }

    fn text(&self, range: Range<usize>) -> Option<String> {
        self.reads.set(self.reads.get() + 1);
        if self.moved {
            self.identity.set(Some(2));
        }
        assert_eq!(range.start, units(LEFT));
        assert_eq!(range.end, units(&self.value) - units(RIGHT));
        let value: Vec<_> = self.value.encode_utf16().collect();
        String::from_utf16(value.get(range)?).ok()
    }
}

fn enable(service: &LibraryService, enabled: bool) {
    service
        .set_dictation_options(Options {
            verbatim: false,
            collect_edits: enabled,
        })
        .unwrap();
}

fn insert(service: &LibraryService, field: &mut Editor) -> (String, Option<Observation<u8>>) {
    let id = record(service);
    let (send, receive) = mpsc::channel();
    if let Some(Request::Saved { input, .. }) = service.keyboard.lock().as_mut() {
        *input = Box::new(move |text, watch: Option<Watch>| {
            send.send((text.to_owned(), watch)).unwrap();
            (Delivery::Inserted, None)
        });
    }
    service.transcribe_dictation(&id, || {}).unwrap();
    let (text, watch) = receive.recv().unwrap();
    let observer = watch.and_then(|watch| watch.before(field, 1, &text));
    field.replace(&text);
    (id, observer)
}

#[test]
fn a_field_edit_is_only_a_draft_and_never_replaces_the_recognized_or_verified_text() {
    let fixture = Fixture::new();
    let mut service = service(&fixture);
    service.keyboard.cleanup =
        super::Cleanup::with_engine(super::fake(|_, _| Ok(CLEAN.into())), None);
    enable(&service, true);
    let mut field = Editor::new();
    let (id, observer) = insert(&service, &mut field);
    let mut observer = observer.unwrap();
    assert!(observer.sample(&mut field, Delivery::Inserted));
    assert_eq!(service.cleanup_label(&id).unwrap().field_draft, None);
    field.replace(EDITED);
    assert!(observer.sample(&mut field, Delivery::Inserted));
    let label = service.cleanup_label(&id).unwrap();
    assert_eq!(label.field_draft.as_deref(), Some(EDITED));
    assert_eq!(label.edited, None);
    assert!(!label.confirmed);
    let transcript = label.transcript.unwrap();
    assert_eq!(transcript.raw, RAW);
    assert_eq!(transcript.cleaned.as_deref(), Some(CLEAN));
    let summary = &service.library().unwrap().summaries[&id];
    assert_eq!(summary.original, LabelState::Unlabeled);
    assert_eq!(summary.cleanup, Some(LabelState::Draft));
    assert!(service.eligible_cleanup(&id, 0).is_err());
    field.replace(CLEAN);
    assert!(observer.sample(&mut field, Delivery::Inserted));
    assert_eq!(service.cleanup_label(&id).unwrap().field_draft, None);
    field.replace(EDITED);
    assert!(observer.sample(&mut field, Delivery::Inserted));
    let mut save = label_request(&service, &id);
    save.confirm = false;
    save.edited = "직접 쓴 초안".into();
    service.save_cleanup(&save).unwrap();
    field.replace("나중에 쓴 다른 글");
    assert!(!observer.sample(&mut field, Delivery::Inserted));
    let reopened = LibraryService::new(fixture.store())
        .cleanup_label(&id)
        .unwrap();
    assert_eq!(reopened.edited, Some(save.edited));
    assert_eq!(reopened.field_draft.as_deref(), Some(EDITED));
}

#[test]
fn reusing_the_same_control_for_an_unrelated_message_does_not_replace_a_draft() {
    let fixture = Fixture::new();
    let service = service(&fixture);
    enable(&service, true);
    for unrelated in ["A separate message", "회신은 다음 주에 드리겠습니다. 🎉"] {
        let mut field = Editor::new();
        let (id, observer) = insert(&service, &mut field);
        let mut observer = observer.unwrap();
        assert!(observer.sample(&mut field, Delivery::Inserted));
        field.replace(EDITED);
        assert!(observer.sample(&mut field, Delivery::Inserted));
        field.replace(unrelated);
        assert!(!observer.sample(&mut field, Delivery::Inserted));
        assert_eq!(
            service.cleanup_label(&id).unwrap().field_draft.as_deref(),
            Some(EDITED)
        );
    }
}

#[test]
fn corrections_at_the_start_and_an_explicit_whole_selection_remain_edits() {
    let fixture = Fixture::new();
    let service = service(&fixture);
    enable(&service, true);
    let mut field = Editor::new();
    let (id, observer) = insert(&service, &mut field);
    let mut observer = observer.unwrap();
    assert!(observer.sample(&mut field, Delivery::Inserted));
    let fixed = "발표를 시작합니다";
    field.replace(fixed);
    let caret = units(LEFT) + units("발표");
    field.selection = caret..caret;
    assert!(observer.sample(&mut field, Delivery::Inserted));
    assert_eq!(
        service.cleanup_label(&id).unwrap().field_draft.as_deref(),
        Some(fixed)
    );
    field.selection = units(LEFT)..(units(LEFT) + units(fixed));
    assert!(observer.sample(&mut field, Delivery::Inserted));
    let rewritten = "이제 모임을 열게요";
    field.replace(rewritten);
    assert!(observer.sample(&mut field, Delivery::Inserted));
    assert_eq!(
        service.cleanup_label(&id).unwrap().field_draft.as_deref(),
        Some(rewritten)
    );
}

#[test]
fn disabled_or_revoked_observation_never_reads_a_field() {
    let fixture = Fixture::new();
    let service = service(&fixture);
    let mut field = Editor::new();
    assert!(!service.dictation_options().unwrap().collect_edits);
    let (id, observer) = insert(&service, &mut field);
    assert!(observer.is_none());
    assert!(
        service
            .store()
            .unwrap()
            .save_field_draft(&id, Some(EDITED))
            .is_err()
    );
    enable(&service, true);
    let (_, observer) = insert(&service, &mut field);
    enable(&service, false);
    enable(&service, true);
    assert!(!observer.unwrap().sample(&mut field, Delivery::Pasted));
    let (_, observer) = insert(&service, &mut field);
    assert_eq!(service.insert_text("다시 붙여넣기"), Delivery::Inserted);
    assert!(!observer.unwrap().sample(&mut field, Delivery::Pasted));
    let (_, observer) = insert(&service, &mut field);
    let _next = record(&service);
    assert!(!observer.unwrap().sample(&mut field, Delivery::Inserted));
    assert_eq!(field.reads.get(), 0);
}

#[test]
fn a_failed_insert_or_a_different_field_cannot_supply_an_edit() {
    let fixture = Fixture::new();
    let service = service(&fixture);
    enable(&service, true);
    let mut field = Editor::new();
    let (_, observer) = insert(&service, &mut field);
    assert!(!observer.unwrap().sample(&mut field, Delivery::NoField));
    let (_, observer) = insert(&service, &mut field);
    field.identity.set(Some(2));
    assert!(!observer.unwrap().sample(&mut field, Delivery::Inserted));
    assert_eq!(field.reads.get(), 0);
    let mut field = Editor::new();
    let (id, observer) = insert(&service, &mut field);
    let mut observer = observer.unwrap();
    assert!(observer.sample(&mut field, Delivery::Pasted));
    field.replace(EDITED);
    field.moved = true;
    assert!(!observer.sample(&mut field, Delivery::Pasted));
    assert_eq!(service.cleanup_label(&id).unwrap().field_draft, None);
    let mut field = Editor::new();
    let (_, observer) = insert(&service, &mut field);
    field.replace("붙여넣기 실패");
    assert!(!observer.unwrap().sample(&mut field, Delivery::Pasted));
    let mut field = Editor::new();
    let (_, observer) = insert(&service, &mut field);
    let mut observer = observer.unwrap();
    assert!(observer.sample(&mut field, Delivery::Inserted));
    field.selection = 0..0;
    assert!(!observer.sample(&mut field, Delivery::Inserted));
    assert_eq!(field.reads.get(), 1);
}
