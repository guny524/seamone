mod field;

use super::{Inserter, LibraryService, Request, Status, clean::Cleanup};
use crate::{capture::Recorder, store_tests::Fixture};
use seamone_asr::{CleanError, Cleaner};
use seamone_core::{
    cleanup::Outcome,
    dictation::{Options, SaveCleanup, Source, Transcript},
    insert::Delivery,
    review::{Action, LabelState, Request as Review, Segment, Verdict},
    speech::{Language, LanguageChoice},
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

const RAW: &str = "회의를 시작합니다";
const CLEAN: &str = "회의를 시작합니다.";

struct FakeCleaner<F>(F);

impl<F> Cleaner for FakeCleaner<F>
where
    F: FnMut(&str, Option<&str>) -> Result<String, CleanError>,
{
    fn clean(&mut self, raw: &str, language: Option<&str>) -> Result<String, CleanError> {
        (self.0)(raw, language)
    }
}

fn fake(
    run: impl FnMut(&str, Option<&str>) -> Result<String, CleanError> + Send + 'static,
) -> impl Cleaner + Send {
    FakeCleaner(run)
}

fn service(fixture: &Fixture) -> LibraryService {
    LibraryService {
        recorder: Recorder::fake(),
        inserter: Inserter::Fake,
        ..LibraryService::new(fixture.store())
    }
}

fn record(service: &LibraryService) -> String {
    service.start_dictation().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Status::Recording { session_id, .. } = service.dictation_status() {
            return service
                .finish_dictation(&session_id, true)
                .unwrap()
                .unwrap()
                .id;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
}

#[test]
fn original_audio_text_and_language_survive_a_cleaned_insert_and_reopen() {
    for choice in [
        LanguageChoice::Auto,
        LanguageChoice::Fixed(Language::parse("ko").unwrap()),
    ] {
        let fixture = Fixture::new();
        let mut service = service(&fixture);
        service.set_language(&choice).unwrap();
        let expected = matches!(choice, LanguageChoice::Fixed(_)).then_some("ko");
        let engine = fake(move |raw, hint| {
            assert_eq!(raw, RAW);
            assert_eq!(hint, expected);
            Ok(CLEAN.to_owned())
        });
        service.keyboard.cleanup = Cleanup::with_engine(engine, None);
        let id = record(&service);
        assert!(
            service
                .transcribe_dictation("other", || panic!("wrong recording"))
                .is_err()
        );
        let mut cleaning = false;
        let (result, delivery) = service
            .transcribe_dictation(&id, || cleaning = true)
            .unwrap();
        assert!(cleaning);
        assert_eq!(delivery, Delivery::Inserted);
        assert_eq!(result.text(), CLEAN);
        assert_eq!(result.outcome, Outcome::Cleaned);
        assert_eq!(result.raw, RAW);
        assert!(
            service
                .transcribe_dictation(&id, || panic!("already inserted"))
                .is_err()
        );
        drop(service);
        let store = fixture.store();
        let info = store.recording(&id).unwrap();
        assert_eq!(info.language.unwrap().code(), "ko");
        assert_eq!(info.samples, 16_000);
        let summary = &store.library(false).unwrap().summaries[&id];
        assert_eq!(summary.preview.as_deref(), Some(CLEAN));
        assert_eq!(summary.target_app.as_deref(), Some("시험 입력기"));
        assert_eq!(
            store.cleanup_label(&id).unwrap().delivery,
            Some(Delivery::Inserted)
        );
        assert_eq!(summary.kind, seamone_core::review::RecordingKind::Dictation);
        assert_eq!(
            summary.original,
            seamone_core::review::LabelState::Unlabeled
        );
        assert_eq!(
            summary.cleanup,
            Some(seamone_core::review::LabelState::Unlabeled)
        );
        assert!(summary.saved_at.is_some());
        let lines = store.segments(&id).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].machine_text, RAW);
        assert_eq!(lines[0].text, RAW);
        assert!(lines[0].verified.is_none());
        assert!(store.eligible(&lines[0].id, lines[0].revision).is_err());
    }
}

#[test]
fn retry_in_library_after_exit_recovers_the_original_without_automatic_input() {
    let fixture = Fixture::new();
    let original = service(&fixture);
    let id = record(&original);
    assert!(original.cleanup_label(&id).unwrap().transcript.is_none());
    drop(original);
    let reopened = service(&fixture);
    let mut engine = seamone_asr::FakeTranscriber::new().with_texts(vec![RAW.into()]);
    let segments = crate::inference::with_engine(
        &reopened,
        &id,
        &LanguageChoice::Auto,
        &mut engine,
        "test",
        "retry",
    )
    .unwrap();
    let label = reopened.cleanup_label(&id).unwrap();
    assert_eq!(label.transcript.as_ref().map(Transcript::text), Some(RAW));
    assert!(label.delivery.is_none());
    assert!(!label.confirmed);
    let library = reopened.library().unwrap();
    assert_eq!(library.summaries[&id].preview.as_deref(), Some(RAW));
    assert!(library.summaries[&id].target_app.is_none());
    assert!(
        reopened
            .transcribe_dictation(&id, || panic!("no input"))
            .is_err()
    );
    let mut save = label_request(&reopened, &id);
    assert!(reopened.save_cleanup(&save).is_err());
    let verified = confirm(&reopened, &segments[0]);
    save.sources = vec![Source::from(&verified)];
    assert!(reopened.save_cleanup(&save).unwrap().confirmed);
}

#[test]
fn copy_fallback_keeps_the_original_and_never_attributes_an_app_or_a_later_paste() {
    let fixture = Fixture::new();
    let service = service(&fixture);
    let id = record(&service);
    if let Some(Request::Saved { input, .. }) = service.keyboard.lock().as_mut() {
        *input = Box::new(|_, _| (Delivery::NoField, Some("무관한 앱".into())));
    }
    let (result, delivery) = service.transcribe_dictation(&id, || {}).unwrap();
    assert_eq!(delivery, Delivery::NoField);
    assert_eq!(result.text(), RAW);
    drop(service);
    let store = fixture.store();
    assert!(
        store
            .save_delivery(&id, Delivery::Pasted, Some("다른 앱"))
            .is_err()
    );
    let saved = store.cleanup_label(&id).unwrap();
    assert_eq!(saved.delivery, Some(Delivery::NoField));
    assert_eq!(saved.transcript.unwrap(), result);
    assert!(
        store.library(false).unwrap().summaries[&id]
            .target_app
            .is_none()
    );
}

#[test]
fn skipped_failed_incomplete_and_rejected_outputs_only_offer_the_original() {
    let skip = || panic!("cleaner should not have started");
    let auto = LanguageChoice::Auto;
    let absent = Cleanup::default().choose(RAW.to_owned(), &auto, false, skip);
    assert_eq!(absent.outcome, Outcome::Unavailable);
    assert_eq!(absent.text(), RAW);
    let never = Cleanup::with_engine(fake(|_, _| panic!("not called")), None);
    assert_eq!(
        never.choose(RAW.to_owned(), &auto, true, skip).outcome,
        Outcome::Verbatim
    );
    assert_eq!(
        never.choose(String::new(), &auto, false, skip).outcome,
        Outcome::Empty
    );
    for (response, outcome) in [
        (Err(CleanError::Truncated), Outcome::Truncated),
        (Err(CleanError::Failed), Outcome::Failed),
        (Err(CleanError::Unavailable), Outcome::Unavailable),
        (Ok("Translated reply".to_string()), Outcome::Rejected),
        (Ok(String::new()), Outcome::Rejected),
    ] {
        let engine = fake(move |_, _| response.clone());
        let cleanup = Cleanup::with_engine(engine, None);
        let actual = cleanup.choose(RAW.to_owned(), &auto, false, || {});
        assert_eq!(actual.outcome, outcome);
        assert_eq!(actual.text(), RAW);
        assert_eq!(actual.cleaned, None);
    }
}

#[test]
fn a_late_reply_cannot_insert_twice_or_replace_the_original() {
    let fixture = Fixture::new();
    let mut service = service(&fixture);
    let (enter, entered) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let mut blocked = true;
    let engine = fake(move |_, _| {
        if std::mem::take(&mut blocked) {
            enter.send(()).unwrap();
            released.recv_timeout(Duration::from_secs(60)).unwrap();
        }
        Ok(CLEAN.into())
    });
    service.keyboard.cleanup = Cleanup::with_engine(engine, Some(Duration::ZERO));
    let id = record(&service);
    let (inserted, texts) = mpsc::channel();
    if let Some(Request::Saved { input, .. }) = service.keyboard.lock().as_mut() {
        *input = Box::new(move |text, _| {
            inserted.send(text.to_owned()).unwrap();
            (Delivery::Inserted, None)
        });
    }
    let (result, delivery) = service.transcribe_dictation(&id, || {}).unwrap();
    assert_eq!(delivery, Delivery::Inserted);
    assert_eq!(result.outcome, Outcome::TimedOut);
    assert_eq!(texts.try_recv().unwrap(), RAW);
    let before = service.cleanup_label(&id).unwrap();
    assert_eq!(before.transcript.as_ref(), Some(&result));
    assert_eq!(before.delivery, Some(Delivery::Inserted));

    entered.recv_timeout(Duration::from_secs(60)).unwrap();
    service.keyboard.cleanup.set_timeout(None);
    let busy = record(&service);
    let (waiting, _) = service.transcribe_dictation(&busy, || {}).unwrap();
    assert_eq!(waiting.outcome, Outcome::Failed);
    assert_eq!(waiting.text(), RAW);

    release.send(()).unwrap();
    wait_until_free(&service.keyboard.cleanup);
    assert_eq!(texts.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert_eq!(service.cleanup_label(&id).unwrap(), before);
    let next = record(&service);
    let (cleaned, _) = service.transcribe_dictation(&next, || {}).unwrap();
    assert_eq!(cleaned.outcome, Outcome::Cleaned);
    assert_eq!(cleaned.text(), CLEAN);
    drop(service);
    let store = fixture.store();
    assert_eq!(store.cleanup_label(&id).unwrap(), before);
    for (id, saved) in [(&busy, waiting), (&next, cleaned)] {
        assert_eq!(store.cleanup_label(id).unwrap().transcript, Some(saved));
    }
    assert_eq!(store.segments(&id).unwrap()[0].machine_text, RAW);
}

fn wait_until_free(cleanup: &Cleanup) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while cleanup
        .choose(RAW.into(), &LanguageChoice::Auto, false, || {})
        .outcome
        != Outcome::Cleaned
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn every_failed_cleaner_stores_and_inserts_the_original_once() {
    for (response, outcome) in [
        (Err(CleanError::Truncated), Outcome::Truncated),
        (Err(CleanError::Failed), Outcome::Failed),
        (Err(CleanError::Unavailable), Outcome::Unavailable),
        (Ok("Translated reply".to_owned()), Outcome::Rejected),
    ] {
        let fixture = Fixture::new();
        let mut service = service(&fixture);
        let engine = fake(move |_, _| response.clone());
        service.keyboard.cleanup = Cleanup::with_engine(engine, None);
        let id = record(&service);
        let (inserted, texts) = mpsc::channel();
        if let Some(Request::Saved { input, .. }) = service.keyboard.lock().as_mut() {
            *input = Box::new(move |text, _| {
                inserted.send(text.to_owned()).unwrap();
                (Delivery::Inserted, None)
            });
        }
        let (result, _) = service.transcribe_dictation(&id, || {}).unwrap();
        assert_eq!(result.outcome, outcome);
        assert_eq!(texts.iter().collect::<Vec<_>>(), [RAW]);
        drop(service);
        let store = fixture.store();
        let label = store.cleanup_label(&id).unwrap();
        assert_eq!(label.transcript, Some(result));
        assert_eq!(label.delivery, Some(Delivery::Inserted));
        let summary = &store.library(false).unwrap().summaries[&id];
        assert_eq!(summary.preview.as_deref(), Some(RAW));
    }
}

#[test]
fn a_crashed_cleaner_leaves_every_later_dictation_on_the_original() {
    let fixture = Fixture::new();
    let mut service = service(&fixture);
    let engine = fake(|_, _| panic!("cleaner crashed"));
    service.keyboard.cleanup = Cleanup::with_engine(engine, None);
    for _ in 0..2 {
        let id = record(&service);
        let (result, delivery) = service.transcribe_dictation(&id, || {}).unwrap();
        assert_eq!(result.outcome, Outcome::Failed);
        assert_eq!(result.text(), RAW);
        assert_eq!(delivery, Delivery::Inserted);
    }
}

#[test]
fn unusable_replies_keep_the_original_and_edge_whitespace_is_removed() {
    let choose = |raw: &str, reply: String| {
        let engine = fake(move |_, _| Ok(reply.clone()));
        Cleanup::with_engine(engine, None).choose(raw.into(), &LanguageChoice::Auto, false, || {})
    };
    let long = format!(
        "{CLEAN}{}",
        "!".repeat(seamone_core::review::MAX_TEXT_BYTES)
    );
    for (raw, reply) in [
        ("...", String::new()),
        ("...", " \n".into()),
        (RAW, long),
        (RAW, format!("{CLEAN}\0")),
        (RAW, format!("\u{1b}[2J{CLEAN}")),
        (RAW, format!("{CLEAN}\r{CLEAN}")),
    ] {
        let result = choose(raw, reply);
        assert_eq!(result.outcome, Outcome::Rejected);
        assert_eq!(result.text(), raw);
    }
    let result = choose(RAW, format!("\n {CLEAN}\n\n"));
    assert_eq!(result.outcome, Outcome::Cleaned);
    assert_eq!(result.text(), CLEAN);
    let list = choose("우유 그리고 빵", "- 우유\n- 빵".into());
    assert_eq!(list.text(), "- 우유\n- 빵");
}

#[test]
fn preferences_persist_and_verbatim_skips_the_engine() {
    let fixture = Fixture::new();
    let first = service(&fixture);
    assert_eq!(
        first.dictation_options().unwrap(),
        Options {
            verbatim: false,
            collect_edits: false
        }
    );
    let selected = Options {
        verbatim: true,
        collect_edits: false,
    };
    first.set_dictation_options(selected).unwrap();
    drop(first);
    let mut service = service(&fixture);
    assert_eq!(service.dictation_options().unwrap(), selected);
    service.keyboard.cleanup = Cleanup::with_engine(fake(|_, _| panic!("not called")), None);
    let id = record(&service);
    let (result, _) = service
        .transcribe_dictation(&id, || panic!("no cleaning"))
        .unwrap();
    assert_eq!(result.outcome, Outcome::Verbatim);
    assert_eq!(result.text(), RAW);
}

fn confirm(service: &LibraryService, line: &Segment) -> Segment {
    let accept = Review {
        event_id: uuid::Uuid::new_v4().to_string(),
        segment_id: line.id.clone(),
        expected_revision: line.revision,
        action: Action::Judge {
            verdict: Verdict::Yes,
        },
    };
    assert!(service.review(&accept, None).is_err());
    let playback = service.playback(&line.id, line.revision).unwrap();
    service
        .control_playback(&playback.session, seamone_core::playback::Action::Play)
        .unwrap();
    service.listening.finish(&playback.session).unwrap();
    service.review(&accept, Some(&playback.session)).unwrap()
}

fn label_request(service: &LibraryService, id: &str) -> SaveCleanup {
    let store = service.store().unwrap();
    SaveCleanup {
        recording_id: id.into(),
        recording_revision: store.recording(id).unwrap().revision,
        sources: store
            .segments(id)
            .unwrap()
            .iter()
            .map(Source::from)
            .collect(),
        expected_revision: store.cleanup_label(id).unwrap().revision,
        edited: CLEAN.into(),
        confirm: true,
    }
}

#[test]
fn only_a_current_pair_with_every_original_verified_is_eligible_for_cleanup() {
    let fixture = Fixture::new();
    let service = service(&fixture);
    let id = record(&service);
    service
        .transcribe_dictation(&id, || panic!("no model"))
        .unwrap();
    let label = service.cleanup_label(&id).unwrap();
    assert_eq!(label.transcript.unwrap().raw, RAW);
    assert_eq!(label.edited, None);
    assert!(!label.confirmed);
    let mut request = label_request(&service, &id);
    assert!(service.save_cleanup(&request).is_err());
    request.confirm = false;
    let draft = service.save_cleanup(&request).unwrap();
    assert!(service.save_cleanup(&request).is_err());
    assert!(service.eligible_cleanup(&id, draft.revision).is_err());
    assert_eq!(
        service.library().unwrap().summaries[&id].cleanup,
        Some(LabelState::Draft)
    );
    let line = service.store().unwrap().segments(&id).unwrap().remove(0);
    let accepted = confirm(&service, &line);
    request.confirm = true;
    request.expected_revision = draft.revision;
    assert!(service.save_cleanup(&request).is_err());
    assert!(service.cleanup_label(&id).unwrap().stale);
    let pending = service.library().unwrap().pending_training;
    let request = label_request(&service, &id);
    let saved = service.save_cleanup(&request).unwrap();
    assert!(saved.confirmed);
    assert!(!saved.stale);
    assert!(service.eligible_cleanup(&id, draft.revision).is_err());
    let pair = service.eligible_cleanup(&id, saved.revision).unwrap();
    assert_eq!(pair.original(), RAW);
    assert_eq!(pair.edited(), CLEAN);
    assert_eq!(pair.language().code(), "ko");
    let page = service.library().unwrap();
    assert_eq!(page.pending_training, pending);
    assert_eq!(page.summaries[&id].original, LabelState::Confirmed);
    assert_eq!(page.summaries[&id].cleanup, Some(LabelState::Confirmed));
    assert_eq!(
        service.store().unwrap().segment(&line.id).unwrap(),
        accepted
    );
    drop(service);
    let reopened = LibraryService::new(fixture.store());
    assert_eq!(
        reopened
            .eligible_cleanup(&id, saved.revision)
            .unwrap()
            .edited(),
        CLEAN
    );
    let invalidation = Review {
        event_id: uuid::Uuid::new_v4().to_string(),
        segment_id: accepted.id,
        expected_revision: accepted.revision,
        action: Action::Invalidate,
    };
    reopened.review(&invalidation, None).unwrap();
    let stale = reopened.cleanup_label(&id).unwrap();
    assert!(stale.stale && !stale.confirmed);
    assert_eq!(stale.edited.as_deref(), Some(CLEAN));
    assert!(reopened.eligible_cleanup(&id, saved.revision).is_err());
    assert_eq!(
        reopened.library().unwrap().summaries[&id].cleanup,
        Some(LabelState::Draft)
    );
}

#[test]
fn a_pair_is_rejected_if_the_audio_or_part_of_the_transcript_is_missing() {
    let fixture = Fixture::new();
    let service = service(&fixture);
    let id = record(&service);
    service.transcribe_dictation(&id, || {}).unwrap();
    let line = service.store().unwrap().segments(&id).unwrap().remove(0);
    confirm(&service, &line);
    let mut request = label_request(&service, &id);
    request.sources.clear();
    assert!(service.save_cleanup(&request).is_err());
    let request = label_request(&service, &id);
    let saved = service.save_cleanup(&request).unwrap();
    let path = service.store().unwrap().audio.path(&id).unwrap();
    std::fs::write(path, b"replacement in isolated fixture").unwrap();
    assert!(service.eligible_cleanup(&id, saved.revision).is_err());
    assert!(service.save_cleanup(&label_request(&service, &id)).is_err());
}

#[test]
fn an_imported_recording_never_accepts_a_keyboard_result_or_cleanup_label() {
    let fixture = Fixture::new();
    let (store, line) = fixture.transcribed();
    let id = &line.recording_id;
    let service = LibraryService::new(store);
    assert!(service.transcribe_dictation(id, || {}).is_err());
    assert!(service.cleanup_label(id).is_err());
    assert!(
        service
            .save_cleanup(&SaveCleanup {
                recording_id: id.clone(),
                recording_revision: line.recording_revision,
                expected_revision: 0,
                sources: vec![Source::from(&line)],
                edited: "새 문장".into(),
                confirm: false,
            })
            .is_err()
    );
    assert_eq!(service.library().unwrap().summaries[id].cleanup, None);
}
