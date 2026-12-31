//! Recheck the verified revision and the exact local update at each handoff.
use super::Store;
use super::candidates::{ensure_directory, valid_id};
#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
const ENCODED_ADAPTER_LEN: usize = seamone_asr::OutputAdapter::ENCODED_LEN + size_of::<u64>();
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use seamone_core::{
    review::{EligibleExample, Error, Segment},
    speech::Language,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

/// A local reference, never a permission to use the adapter or a network payload.
#[derive(PartialEq, Eq)]
pub(super) struct Ticket {
    segment: String,
    revision: u64,
    recording: String,
    recording_revision: u64,
    label_snapshot: [u8; 32],
    source: String,
    adapter: String,
}

impl Ticket {
    pub(super) fn new(
        example: &EligibleExample,
        source: String,
        adapter: String,
    ) -> Result<Self, String> {
        if !valid_id(&adapter) {
            return Err("학습 결과 식별자가 잘못됐습니다.".into());
        }
        let segment = example.segment();
        Ok(Self {
            segment: segment.id.clone(),
            revision: segment.revision,
            recording: segment.recording_id.clone(),
            recording_revision: segment.recording_revision,
            label_snapshot: Sha256::digest(super::encode(segment)?).into(),
            source,
            adapter,
        })
    }

    pub(super) fn select(
        db: &Connection,
        segment: &str,
        revision: u64,
    ) -> Result<Option<Self>, String> {
        let row = db
            .query_row(
                "SELECT s.body, r.id, r.revision, r.samples, r.sha256, q.adapter_id,
                    json_extract(r.info,'$.language')
             FROM training_queue q
             JOIN segments s ON s.id=q.segment_id AND s.revision=q.revision
             JOIN recordings r ON r.id=s.recording_id AND r.revision=q.recording_revision
             WHERE q.segment_id=?1 AND q.revision=?2 AND q.status='complete'
               AND r.transcription_state='complete'",
                params![segment, revision],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, u64>(2)?,
                        row.get::<_, u64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((body, recording, version, samples, source, adapter, language)) = row else {
            return Ok(None);
        };
        let saved: Segment = super::decode(&body)?;
        if saved.id != segment
            || saved.revision != revision
            || saved.recording_id != recording
            || saved.recording_revision != version
        {
            return Err(Error::StaleRevision.to_string());
        }
        let language = language
            .as_deref()
            .map(Language::parse)
            .transpose()
            .map_err(|e| e.to_string())?;
        let verified = EligibleExample::check(&saved, samples, true, language.as_ref())
            .map_err(|e| e.to_string())?;
        Self::new(&verified, source, adapter).map(Some)
    }

    /// Identifies this review, source and adapter to a round that outlives the process.
    #[cfg(test)]
    pub(super) fn evidence(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        for text in [&self.segment, &self.recording, &self.source, &self.adapter] {
            hash.update((text.len() as u64).to_le_bytes());
            hash.update(text);
        }
        hash.update(self.revision.to_le_bytes());
        hash.update(self.recording_revision.to_le_bytes());
        hash.update(self.label_snapshot);
        hash.finalize().into()
    }

    /// Each retry starts here. Only a short local consumer may run under the write lock.
    pub(super) fn with_current(
        &self,
        store: &Store,
        publication: Option<&[u8]>,
        accept: impl FnOnce(&[u8]) -> Result<(), String>,
    ) -> Result<(), String> {
        let tx = Transaction::new_unchecked(&store.db, TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        if !store.audio.matches(&self.recording, &self.source) {
            return Err(Error::MissingSource.to_string());
        }
        if publication.is_some() {
            store.mark_complete(
                &tx,
                &self.segment,
                self.revision,
                self.recording_revision,
                &self.adapter,
            )?;
        }
        if Self::select(&tx, &self.segment, self.revision)?.as_ref() != Some(self) {
            return Err(Error::StaleRevision.to_string());
        }
        if let Some(weights) = publication {
            save(&store.candidates, &self.adapter, weights)?;
        }
        match read(&store.candidates, &self.adapter)? {
            Stored::Verified(weights) => accept(&weights)?,
            Stored::Corrupt(error) => return Err(error.into()),
        }
        tx.commit().map_err(|e| e.to_string())
    }
}

pub(super) fn id(weights: &[u8]) -> String {
    format!("speech-{:x}", Sha256::digest(weights))
}

fn save(root: &Path, key: &str, weights: &[u8]) -> Result<(), String> {
    if weights.is_empty() || id(weights) != key {
        return Err("학습 결과가 비어 있거나 식별자가 다릅니다.".into());
    }
    ensure_directory(root)?;
    let path = root.join(key);
    let replace = path.try_exists().map_err(|e| e.to_string())?;
    if replace {
        match read(root, key)? {
            Stored::Verified(saved) if saved == weights => return Ok(()),
            Stored::Verified(_) => return Err("기존 학습 결과와 일치하지 않습니다.".into()),
            Stored::Corrupt(_) => {}
        }
    }
    let mut file = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    file.write_all(weights).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    if replace {
        file.persist(path).map_err(|e| e.to_string())?;
    } else {
        file.persist_noclobber(path).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    fs::File::open(root)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(())
}

enum Stored {
    Verified(Vec<u8>),
    Corrupt(&'static str),
}

fn read(root: &Path, key: &str) -> Result<Stored, String> {
    let path = root.join(key);
    if !valid_id(key) || path.canonicalize().map_err(|e| e.to_string())? != path || !path.is_file()
    {
        return Err("학습 결과의 경로가 잘못됐습니다.".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    #[cfg(all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    ))]
    let file = file.take(ENCODED_ADAPTER_LEN as u64 + 1);
    let mut bytes = Vec::new();
    let mut reader = file;
    reader.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    #[cfg(all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    ))]
    if bytes.len() > ENCODED_ADAPTER_LEN {
        return Ok(Stored::Corrupt("학습 결과가 어댑터 형식보다 큽니다."));
    }
    if id(&bytes) != key {
        return Ok(Stored::Corrupt("학습 결과가 손상됐습니다."));
    }
    Ok(Stored::Verified(bytes))
}

#[cfg(test)]
mod restart_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{playback_evidence::mutate_after_playback, store_tests::Fixture};
    use seamone_core::review::{Action, Request, Verdict};
    use uuid::Uuid;

    const UPDATE: &[u8] = &[2, 7, 1];

    pub(super) fn review(store: &mut Store, segment: &Segment, action: Action) -> Segment {
        mutate_after_playback(
            store,
            &Request {
                event_id: Uuid::new_v4().to_string(),
                segment_id: segment.id.clone(),
                expected_revision: segment.revision,
                action,
            },
        )
        .unwrap()
    }

    pub(super) fn train(store: &mut Store, segment: &Segment) -> Ticket {
        assert!(
            Ticket::select(&store.db, &segment.id, segment.revision)
                .unwrap()
                .is_none()
        );
        let example = store.next_job().unwrap().unwrap();
        assert_eq!(example.segment(), segment);
        assert!(
            Ticket::select(&store.db, &segment.id, segment.revision)
                .unwrap()
                .is_none()
        );
        store.publish_candidate(&example, UPDATE).unwrap();
        Ticket::select(&store.db, &segment.id, segment.revision)
            .unwrap()
            .unwrap()
    }

    pub(super) fn trained(fixture: &Fixture) -> (Store, Segment, Ticket) {
        let (mut store, segment) = fixture.transcribed();
        let confirmed = review(
            &mut store,
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        );
        let ticket = train(&mut store, &confirmed);
        (store, confirmed, ticket)
    }

    fn rejected(store: &Store, ticket: &Ticket) {
        assert!(
            ticket
                .with_current(store, None, |_| panic!(
                    "invalid update reached the consumer"
                ))
                .is_err()
        );
    }

    #[test]
    fn a_failed_handoff_rechecks_another_connections_revocation_even_if_weights_repeat() {
        let fixture = Fixture::new();
        let (store, segment, ticket) = trained(&fixture);
        let mut calls = 0;
        let failure = ticket.with_current(&store, None, |bytes| {
            assert_eq!(bytes, UPDATE);
            calls += 1;
            Err("offline".into())
        });
        assert_eq!(failure, Err("offline".into()));
        let mut editor = fixture.store();
        let revoked = review(&mut editor, &segment, Action::Invalidate);
        rejected(&store, &ticket);
        let confirmed = review(
            &mut editor,
            &revoked,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        );
        let next = train(&mut editor, &confirmed);
        assert_eq!(ticket.adapter, next.adapter);
        assert_ne!(ticket.revision, next.revision);
        drop((store, editor));
        let reopened = fixture.store();
        rejected(&reopened, &ticket);
        next.with_current(&reopened, None, |bytes| {
            assert_eq!(bytes, UPDATE);
            calls += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(calls, 2);
        assert!(reopened.next_job().unwrap().is_none());
    }

    #[test]
    fn an_edit_removes_the_selected_revision_before_handoff() {
        let fixture = Fixture::new();
        let (store, segment, ticket) = trained(&fixture);
        let mut editor = fixture.store();
        let draft = review(
            &mut editor,
            &segment,
            Action::SaveDraft {
                text: "교정한 문장".into(),
            },
        );
        rejected(&store, &ticket);
        assert!(
            Ticket::select(&store.db, &draft.id, draft.revision)
                .unwrap()
                .is_none()
        );
        let confirmed = review(&mut editor, &draft, Action::ConfirmCorrection);
        let current = train(&mut editor, &confirmed);
        rejected(&store, &ticket);
        current
            .with_current(&store, None, |bytes| {
                assert_eq!(bytes, UPDATE);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn retry_rechecks_the_recording_and_the_exact_candidate_file() {
        let fixture = Fixture::new();
        let (store, segment, ticket) = trained(&fixture);
        let audio = store.audio.existing_path(&segment.recording_id).unwrap();
        let original = fs::read(&audio).unwrap();
        fs::write(&audio, vec![0; original.len()]).unwrap();
        rejected(&store, &ticket);
        fs::write(&audio, original).unwrap();
        let file = store.candidates.join(&ticket.adapter);
        fs::write(&file, [1, 7, 2]).unwrap();
        rejected(&store, &ticket);
        fs::write(&file, UPDATE).unwrap();
        ticket
            .with_current(&store, None, |bytes| {
                assert_eq!(bytes, UPDATE);
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn stale_poll_cannot_revive_an_already_completed_job_with_an_old_lease() {
        let fixture = Fixture::new();
        let (mut store, segment) = fixture.transcribed();
        let saved = review(
            &mut store,
            &segment,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        );
        let second = fixture.store();
        let old_scan = second.ready_jobs().unwrap();
        let ticket = train(&mut store, &saved);
        store
            .db
            .execute(
                "UPDATE training_queue SET lease_until=0 WHERE status='complete'",
                [],
            )
            .unwrap();
        let path = store.audio.existing_path(&segment.recording_id).unwrap();
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, b"broken").unwrap();
        assert!(second.claim_ready(old_scan).unwrap().is_none());
        fs::write(&path, bytes).unwrap();
        drop((store, second));
        let reopened = fixture.store();
        ticket.with_current(&reopened, None, |_| Ok(())).unwrap();
        assert!(reopened.next_job().unwrap().is_none());
    }

    #[test]
    fn a_recording_replaced_while_waiting_for_the_writer_is_not_accepted() {
        thread_local! {
            static LOCK: std::cell::Cell<Option<(Store, std::path::PathBuf)>> = const { std::cell::Cell::new(None) };
        }
        fn release(attempt: i32) -> bool {
            if attempt != 0 {
                return false;
            }
            let Some((store, path)) = LOCK.take() else {
                return false;
            };
            fs::write(path, b"changed during lock acquisition").is_ok()
                && store.db.execute_batch("COMMIT").is_ok()
        }
        let fixture = Fixture::new();
        let (store, segment, ticket) = trained(&fixture);
        let writer = fixture.store();
        let path = store.audio.existing_path(&segment.recording_id).unwrap();
        writer.db.execute_batch("BEGIN IMMEDIATE").unwrap();
        LOCK.set(Some((writer, path.clone())));
        store.db.busy_handler(Some(release)).unwrap();
        rejected(&store, &ticket);
        assert_eq!(fs::read(path).unwrap(), b"changed during lock acquisition");
    }

    #[test]
    fn retraining_restores_a_corrupt_content_addressed_file_after_reconfirmation() {
        let fixture = Fixture::new();
        let (mut store, segment, ticket) = trained(&fixture);
        let file = store.candidates.join(&ticket.adapter);
        fs::write(&file, b"bad").unwrap();
        rejected(&store, &ticket);
        let revoked = review(&mut store, &segment, Action::Invalidate);
        let confirmed = review(
            &mut store,
            &revoked,
            Action::Judge {
                verdict: Verdict::Yes,
            },
        );
        let new = train(&mut store, &confirmed);
        assert_eq!(fs::read(&file).unwrap(), UPDATE);
        rejected(&store, &ticket);
        new.with_current(&store, None, |_| Ok(())).unwrap();
    }

    #[test]
    fn another_writer_cannot_invalidate_during_the_short_local_handoff() {
        let fixture = Fixture::new();
        let (store, segment, ticket) = trained(&fixture);
        let mut editor = fixture.store();
        editor.db.busy_timeout(std::time::Duration::ZERO).unwrap();
        ticket
            .with_current(&store, None, |_| {
                let attempt = editor
                    .db
                    .transaction_with_behavior(TransactionBehavior::Immediate);
                let Err(error) = attempt else {
                    panic!("writer admitted during handoff")
                };
                assert_eq!(
                    error.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy)
                );
                Ok(())
            })
            .unwrap();
        review(&mut editor, &segment, Action::Invalidate);
        rejected(&store, &ticket);
    }

    #[cfg(all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    ))]
    #[test]
    fn oversized_file_is_rejected_before_the_entire_file_is_read() {
        let fixture = Fixture::new();
        let (store, _, ticket) = trained(&fixture);
        let file = fs::OpenOptions::new()
            .write(true)
            .open(store.candidates.join(&ticket.adapter))
            .unwrap();
        file.set_len(ENCODED_ADAPTER_LEN as u64 + 1).unwrap();
        assert_eq!(
            ticket.with_current(&store, None, |_| unreachable!()),
            Err("학습 결과가 어댑터 형식보다 큽니다.".into())
        );
    }
}
