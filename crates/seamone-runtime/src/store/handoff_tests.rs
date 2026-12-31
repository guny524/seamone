//! One recording saved by two windows at once, where the first window's `COMMIT` fails and `SQLite`
//! lets go of the database before the first window can clean up.

use super::Store;
use crate::{
    handoff::{self, ReceivedBundle},
    outgoing_handoff::Selection,
    store_tests::Fixture,
};
use std::{fs, path::PathBuf, sync::mpsc, thread, time::Duration};

struct Windows {
    fixture: Fixture,
    phone: Store,
    recording: String,
    first: Store,
}

impl Windows {
    fn new() -> Self {
        let fixture = Fixture::new();
        let (phone, segment) = fixture.transcribed();
        let first = Store::open(&fixture.root.join("desktop")).unwrap();
        Self {
            fixture,
            phone,
            recording: segment.recording_id,
            first,
        }
    }

    fn second(&self) -> Store {
        Store::open(&self.fixture.root.join("desktop")).unwrap()
    }

    fn bundle(&self) -> ReceivedBundle {
        let stream = Selection::read(&self.phone, &self.recording)
            .unwrap()
            .into_bundle(1)
            .unwrap();
        handoff::decode(&self.first.audio, stream, None, || true).unwrap()
    }

    fn audio(&self) -> PathBuf {
        let id = self.bundle().recording_id().unwrap();
        self.first.audio.path(&id).unwrap()
    }

    /// Fails the first window's save at the `COMMIT` and runs `meanwhile` once the database is free.
    fn fail_first(&mut self, meanwhile: impl FnOnce() + Send + 'static) {
        self.first.db.commit_hook(Some(|| true)).unwrap();
        let mut meanwhile = Some(meanwhile);
        self.first
            .db
            .rollback_hook(Some(move || {
                if let Some(meanwhile) = meanwhile.take() {
                    meanwhile();
                }
            }))
            .unwrap();
        let bundle = self.bundle();
        let error = self.first.save_handoff(bundle, || true).unwrap_err();
        assert!(error.contains("constraint failed"), "{error}");
        self.first.db.commit_hook(None::<fn() -> bool>).unwrap();
        self.first.db.rollback_hook(None::<fn()>).unwrap();
    }

    fn assert_saved_once(&self) {
        let recordings = self.first.library(false).unwrap().recordings;
        let [recording] = recordings.as_slice() else {
            panic!("one recording was saved: {recordings:?}");
        };
        let sha256 = self.first.recording_sha256(&recording.id).unwrap();
        assert!(self.first.audio.matches(&recording.id, &sha256));
    }
}

#[test]
fn a_failed_commit_removes_audio_that_no_recording_refers_to() {
    let mut windows = Windows::new();
    windows.fail_first(|| ());
    assert!(!windows.audio().exists());
    let bundle = windows.bundle();
    windows.first.save_handoff(bundle, || true).unwrap();
    windows.assert_saved_once();
}

#[test]
fn a_failed_commit_keeps_audio_that_another_window_saved_meanwhile() {
    let mut windows = Windows::new();
    let (mut second, bundle) = (windows.second(), windows.bundle());
    let (sender, saved) = mpsc::channel();
    windows.fail_first(move || {
        sender.send(second.save_handoff(bundle, || true)).unwrap();
    });
    saved.recv().unwrap().unwrap();
    windows.assert_saved_once();
}

#[test]
fn a_failed_commit_waits_for_another_window_that_is_still_saving_the_audio() {
    let mut windows = Windows::new();
    let (mut second, bundle) = (windows.second(), windows.bundle());
    let (sender, saving) = mpsc::channel();
    let (adopted, taken_over) = mpsc::channel();
    windows.fail_first(move || {
        sender
            .send(thread::spawn(move || {
                second.save_handoff(bundle, || {
                    adopted.send(()).unwrap();
                    thread::sleep(Duration::from_millis(300));
                    true
                })
            }))
            .unwrap();
        taken_over.recv().unwrap();
    });
    saving.recv().unwrap().join().unwrap().unwrap();
    windows.assert_saved_once();
}

#[test]
fn audio_that_cannot_be_checked_stays_for_the_next_save() {
    let mut windows = Windows::new();
    windows.first.db.busy_timeout(Duration::ZERO).unwrap();
    let second = windows.second();
    let (sender, holding) = mpsc::channel();
    windows.fail_first(move || {
        second.db.execute_batch("BEGIN IMMEDIATE").unwrap();
        sender.send(second).unwrap();
    });
    let audio = windows.audio();
    let left = fs::read(&audio).unwrap();
    assert_eq!(windows.first.library(false).unwrap().recordings, []);

    drop(holding.recv().unwrap());
    let bundle = windows.bundle();
    windows.first.save_handoff(bundle, || true).unwrap();
    assert_eq!(fs::read(&audio).unwrap(), left);
    windows.assert_saved_once();
}
