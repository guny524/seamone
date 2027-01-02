//! A new process opens the same library and outbox after the first request was
//! stored. It may only get that request while the library still allows it.
use super::{
    tests::{review, train, trained},
    *,
};
use crate::store_tests::{Fixture, system_entropy};
use seamone_client::{
    LocalUpdate, ModelKey, Offer, RoundKey,
    evaluation::{Evaluator, Measurement, Metric, Unavailable},
    outbox::{Outbox, Refusal, Seat},
};
use seamone_core::review::{Action, Verdict};
use std::num::NonZeroU32;

const DEADLINE: u64 = 100;
const REQUEST: &[u8] = b"signed request";
const OFFER: Offer = Offer {
    key: RoundKey {
        model: ModelKey {
            base: [1; 32],
            adapter_layout: [2; 32],
            adapter_version: 0,
        },
        round: 7,
    },
    coefficients: NonZeroU32::new(1).unwrap(),
    participants: NonZeroU32::new(3).unwrap(),
    expires_at_unix_seconds: DEADLINE,
};
const SEAT: Seat = Seat {
    slot: 1,
    session: [3; 32],
};

struct SameAnswers;

impl Evaluator for SameAnswers {
    fn set_version(&self) -> [u8; 32] {
        [4; 32]
    }

    fn measure(&mut self, _: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        Ok(vec![Measurement {
            language: "ko".into(),
            metric: Metric::Word,
            errors: 0,
            total: 1,
        }])
    }
}

fn begin(root: &Path, ticket: &Ticket, now: u64) -> Result<Outbox, Refusal> {
    let model = OFFER.key.model;
    Outbox::begin(root, model, OFFER, SEAT, ticket.evidence(), now)
}

/// The first process stops after storing its noise and its signed request.
fn stopped(fixture: &Fixture) -> (Segment, Vec<u8>) {
    let (store, segment, ticket) = trained(fixture);
    let root = fixture.root.join("outbox");
    ticket
        .with_current(&store, None, |_| {
            let outbox = begin(&root, &ticket, 1).unwrap();
            let update = LocalUpdate::check(OFFER.key.model, 1, &[1.0])
                .unwrap()
                .evaluate(&[0.0], &[[5; 32]], &[[6; 32]], &mut SameAnswers)
                .unwrap();
            outbox.sample_once(update, 1, system_entropy).unwrap();
            outbox.seal(REQUEST, 1).unwrap();
            Ok(())
        })
        .unwrap();
    let noise = fs::read(root.join("7.sample")).unwrap();
    (segment, noise)
}

/// Everything a new process knows is on disk: the library, then the outbox.
fn restart(fixture: &Fixture, segment: &str, now: u64) -> Result<Option<Vec<u8>>, Refusal> {
    let store = fixture.store();
    let root = fixture.root.join("outbox");
    let revision = store
        .db
        .query_row(
            "SELECT revision FROM segments WHERE id=?1",
            [segment],
            |row| row.get(0),
        )
        .unwrap();
    let mut answer = None;
    if let Ok(Some(ticket)) = Ticket::select(&store.db, segment, revision) {
        let _ = ticket.with_current(&store, None, |_| {
            answer = Some(begin(&root, &ticket, now).and_then(|outbox| outbox.sealed(now)));
            Ok(())
        });
    }
    answer.unwrap_or_else(|| Outbox::close(&root, OFFER, SEAT).map(|()| None))
}

fn confirm(store: &mut Store, segment: &Segment) -> Segment {
    let verdict = Verdict::Yes;
    review(store, segment, Action::Judge { verdict })
}

fn assert_erased(fixture: &Fixture) {
    let root = fixture.root.join("outbox");
    assert!(root.join("7.closed").exists());
    for kind in ["drawn", "sample", "seal_started", "sealed"] {
        assert!(!root.join(format!("7.{kind}")).exists());
    }
}

#[test]
fn an_unchanged_library_gets_its_first_request_back_without_new_noise() {
    let fixture = Fixture::new();
    let (segment, noise) = stopped(&fixture);
    for _ in 0..2 {
        assert_eq!(
            restart(&fixture, &segment.id, DEADLINE - 1),
            Ok(Some(REQUEST.to_vec()))
        );
    }
    let stored = fs::read(fixture.root.join("outbox/7.sample")).unwrap();
    assert_eq!(stored, noise);
}

#[test]
fn a_current_library_cannot_resume_with_a_lost_request() {
    let fixture = Fixture::new();
    let (segment, noise) = stopped(&fixture);
    let root = fixture.root.join("outbox");
    fs::remove_file(root.join("7.sealed")).unwrap();
    assert_eq!(
        restart(&fixture, &segment.id, DEADLINE - 1),
        Err(Refusal::Storage(std::io::ErrorKind::InvalidData))
    );
    assert_eq!(fs::read(root.join("7.sample")).unwrap(), noise);
    assert!(!root.join("7.sealed").exists());
}

#[test]
fn a_cancelled_review_ends_the_round_even_when_it_is_confirmed_again() {
    let fixture = Fixture::new();
    let (segment, _) = stopped(&fixture);
    let mut store = fixture.store();
    let cancelled = review(&mut store, &segment, Action::Invalidate);
    assert_eq!(restart(&fixture, &segment.id, 2), Ok(None));
    assert_erased(&fixture);
    let confirmed = confirm(&mut store, &cancelled);
    train(&mut store, &confirmed);
    assert_eq!(restart(&fixture, &segment.id, 2), Err(Refusal::Superseded));
    assert_erased(&fixture);
}

#[test]
fn the_same_answer_confirmed_again_is_not_the_contribution_already_sent() {
    let fixture = Fixture::new();
    let (segment, _) = stopped(&fixture);
    let mut store = fixture.store();
    let cancelled = review(&mut store, &segment, Action::Invalidate);
    let confirmed = confirm(&mut store, &cancelled);
    train(&mut store, &confirmed);
    assert_eq!(restart(&fixture, &segment.id, 2), Err(Refusal::Superseded));
    assert_erased(&fixture);
}

#[test]
fn a_replaced_recording_ends_the_round_even_when_it_is_put_back() {
    let fixture = Fixture::new();
    let (segment, _) = stopped(&fixture);
    let recording = &segment.recording_id;
    let source = fixture.store().audio.existing_path(recording).unwrap();
    let original = fs::read(&source).unwrap();
    fs::write(&source, vec![0; original.len()]).unwrap();
    assert_eq!(restart(&fixture, &segment.id, 2), Ok(None));
    assert_erased(&fixture);
    fs::write(&source, original).unwrap();
    assert_eq!(restart(&fixture, &segment.id, 2), Err(Refusal::Closed));
}

#[test]
fn a_passed_deadline_ends_the_round_even_when_the_clock_moves_back() {
    let fixture = Fixture::new();
    let (segment, _) = stopped(&fixture);
    assert_eq!(
        restart(&fixture, &segment.id, DEADLINE),
        Err(Refusal::Expired)
    );
    assert_erased(&fixture);
    assert_eq!(restart(&fixture, &segment.id, 2), Err(Refusal::Closed));
}
