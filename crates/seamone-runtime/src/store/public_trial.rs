//! Public fixture only. No network calls from the library transaction.
use super::{Store, handoff::Ticket};
use crate::training::output;
use seamone_asr::OutputAdapter;
use seamone_client::{AcceptedRound, Offer, contribution::NoisyUpdate};
use seamone_core::review::EligibleExample;
use std::io::{self, Read, Write};

pub(crate) struct Trial {
    ticket: Ticket,
    sample: NoisyUpdate,
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// The local test driver needs the three public samples to compute its reference
/// sum. It starts the Flower server separately with only the protocol pipes.
pub(crate) fn check_public_mean(
    devices: [(&Store, &EligibleExample); 3],
    round: AcceptedRound,
    offer: Offer,
    second: &mut Trial,
    revoke: impl FnOnce(),
) {
    assert_eq!(offer.key.round, 7);
    assert_eq!(offer.participants.get(), 3);
    let [(left, a), (store, example), (right, c)] = devices;
    let mut first = Trial::sample_verified(left, a, round, offer, 0, now()).unwrap();
    let mut third = Trial::sample_verified(right, c, round, offer, 2, now()).unwrap();
    let mut public_inputs = Vec::new();
    public_inputs.extend_from_slice(&offer.key.round.to_le_bytes());
    public_inputs.extend_from_slice(&offer.key.model.base);
    public_inputs.extend_from_slice(&offer.key.model.adapter_layout);
    public_inputs.extend_from_slice(&offer.coefficients.get().to_le_bytes());
    public_inputs.extend_from_slice(&offer.participants.get().to_le_bytes());
    public_inputs.extend_from_slice(&offer.expires_at_unix_seconds.to_le_bytes());
    let mut trials = [&mut first, second, &mut third];
    for (slot, (trial, (library, _))) in (0_u32..).zip(trials.iter_mut().zip(devices)) {
        trial
            .with_local_input(library, offer, slot, now, |values| {
                public_inputs.extend(values.iter().flat_map(|value| value.to_le_bytes()));
                Ok(())
            })
            .unwrap();
    }
    let mut eligible = |slot: u8| {
        let index = usize::from(slot);
        trials[index]
            .with_local_input(devices[index].0, offer, u32::from(slot), now, |_| Ok(()))
            .is_ok()
    };
    run_driver(&public_inputs, "success", |slot, _| eligible(slot));

    let weights = store.candidate(example).unwrap().unwrap();
    let candidate = store.candidates.join(super::handoff::id(&weights));
    run_driver(&public_inputs, "candidate", |slot, point| {
        if (slot, point) == (1, b'P') {
            assert!(eligible(slot));
            std::fs::write(&candidate, b"changed test adapter").unwrap();
        }
        eligible(slot)
    });
    assert!(eligible(0) && eligible(2));
    std::fs::write(candidate, weights).unwrap();
    assert!(eligible(1));
    let source = store
        .audio
        .existing_path(&example.segment().recording_id)
        .unwrap();
    let original = std::fs::read(&source).unwrap();
    run_driver(&public_inputs, "source", |slot, point| {
        if (slot, point) == (1, b'S') {
            assert!(eligible(slot));
            std::fs::write(&source, b"changed test recording").unwrap();
        }
        eligible(slot)
    });
    assert!(eligible(0) && eligible(2));
    std::fs::write(source, original).unwrap();
    assert!(eligible(1));
    run_driver(&public_inputs, "expiry", |slot, _| eligible(slot));
    let mut cancel = Some(revoke);
    run_driver(&public_inputs, "revoke", |slot, point| {
        if (slot, point) == (1, b'R') {
            assert!(eligible(slot));
            cancel.take().unwrap()();
        }
        eligible(slot)
    });
    assert!(cancel.is_none());
    assert!(eligible(0) && eligible(2));
}

fn run_driver(inputs: &[u8], scenario: &str, check: impl FnMut(u8, u8) -> bool) {
    use std::process::{Command, Stdio};
    let mut driver = Command::new("uv")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args([
            "run",
            "--isolated",
            "--no-project",
            "--python",
            "3.12",
            "--with-requirements",
            "scripts/secagg-requirements.txt",
            "python",
            "-m",
            "scripts.test_secagg",
            "--public-fleurs",
            scenario,
        ])
        .env("FLWR_TELEMETRY_ENABLED", "0")
        .env_remove("SEAMONE_WHISPER_MODEL")
        .env_remove("SEAMONE_TRAINING_FIXTURE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut decisions = driver.stdin.take().unwrap();
    let requests = driver.stdout.take().unwrap();
    let result = decisions
        .write_all(inputs)
        .and_then(|()| answer_checks(requests, decisions, scenario, check));
    let status = driver.wait().unwrap();
    result.unwrap();
    assert!(status.success());
}

fn answer_checks(
    mut requests: impl Read,
    mut decisions: impl Write,
    scenario: &str,
    mut check: impl FnMut(u8, u8) -> bool,
) -> io::Result<()> {
    let expected_denial = match scenario {
        "success" | "expiry" => None,
        "candidate" => Some(b'P'),
        "source" => Some(b'S'),
        "revoke" => Some(b'R'),
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    };
    let mut remaining: [&[u8]; 3] = [b"PSU"; 3];
    if matches!(scenario, "success" | "revoke" | "expiry") {
        remaining[1] = b"PSRU";
    }
    let mut denied = None;
    let mut slot = [0];
    while requests.read(&mut slot)? == 1 {
        let mut point = [0];
        requests.read_exact(&mut point)?;
        let slot = slot[0];
        let steps = remaining
            .get_mut(usize::from(slot))
            .ok_or(io::ErrorKind::InvalidData)?;
        *steps = steps
            .strip_prefix(&point)
            .ok_or(io::ErrorKind::InvalidData)?;
        let allowed = check(slot, point[0]);
        if !allowed {
            *steps = &[];
            if slot != 1 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            denied = Some(point[0]);
        }
        let answer = if allowed { b'Y' } else { b'N' };
        decisions.write_all(&[slot, point[0], answer])?;
    }
    if denied != expected_denial
        || (scenario == "success" && remaining.iter().any(|s| !s.is_empty()))
        || (scenario == "expiry" && !remaining[1].is_empty())
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

impl Trial {
    pub(crate) fn sample_verified(
        store: &Store,
        example: &EligibleExample,
        round: AcceptedRound,
        offer: Offer,
        slot: u32,
        now: u64,
    ) -> Result<Self, String> {
        let segment = example.segment();
        if store.eligible(&segment.id, segment.revision)? != *example {
            return Err("검수 상태가 바뀌었습니다.".into());
        }
        let ticket = Ticket::select(&store.db, &segment.id, segment.revision)?
            .ok_or("현재 검수에 맞는 학습 결과가 없습니다.")?;
        let mut original = Vec::new();
        ticket.with_current(store, None, |bytes| {
            original.extend_from_slice(bytes);
            Ok(())
        })?;
        let adapter = OutputAdapter::decode(&original)?;
        let update = output::checked(&adapter)?;
        let sample = round
            .sample_update(offer, update, slot, now)
            .map_err(|e| format!("{e:?}"))?;
        Ok(Self { ticket, sample })
    }

    pub(crate) fn with_local_input(
        &mut self,
        store: &Store,
        offer: Offer,
        slot: u32,
        clock: impl FnOnce() -> u64,
        consume: impl FnOnce(&[i32]) -> Result<(), String>,
    ) -> Result<(), String> {
        self.ticket.with_current(store, None, |_| {
            let input = self
                .sample
                .local_input(offer, slot, clock())
                .map_err(|e| format!("{e:?}"))?;
            consume(input)
        })
    }
}

#[test]
fn device_checks_bind_each_answer_to_its_slot_and_stage() {
    let mut answers = Vec::new();
    let requests = b"\x02P\x01P\x00P\x01S\x00S\x02S\x01R\x02U\x00U\x01U";
    answer_checks(&requests[..], &mut answers, "success", |_, _| true).unwrap();
    assert_eq!(
        answers,
        requests
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|q| [q[0], q[1], b'Y'])
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_denial_for_another_participant_is_not_a_successful_round() {
    let queries = b"\x00P\x01P\x01S\x01R\x01U\x02P\x02S\x02U";
    assert!(answer_checks(&queries[..], io::sink(), "success", |slot, _| slot != 0).is_err());
}

#[test]
fn a_denied_device_cannot_ask_again_or_skip_a_check() {
    let mut answers = Vec::new();
    let request = b"\x01P\x01S\x01R\x01U";
    let error = answer_checks(&request[..], &mut answers, "revoke", |_, point| {
        point != b'R'
    });
    assert_eq!(error.unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(answers, b"\x01PY\x01SY\x01RN");
    for invalid in [
        b"\x03P".as_slice(),
        b"\x01",
        b"\x01S",
        b"\x01P\x01P",
        b"\x01P\x01S\x01U",
        b"",
    ] {
        assert!(answer_checks(invalid, io::sink(), "success", |_, _| true).is_err());
    }
}
