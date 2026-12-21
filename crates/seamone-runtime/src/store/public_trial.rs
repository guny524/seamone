//! Public fixture only. No network calls from the library transaction.
use super::{Store, handoff::Ticket};
use crate::training::output;
use seamone_asr::OutputAdapter;
use seamone_client::{AcceptedRound, Offer, contribution::NoisyUpdate};
use seamone_core::review::EligibleExample;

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
    store: &Store,
    example: &EligibleExample,
    round: AcceptedRound,
    offer: Offer,
    second: &mut Trial,
) {
    use std::io::Write;
    use std::process::{Command, Stdio};

    assert_eq!(offer.key.round, 7);
    assert_eq!(offer.participants.get(), 3);
    let mut first = Trial::sample_verified(store, example, round, offer, 0, now()).unwrap();
    let mut third = Trial::sample_verified(store, example, round, offer, 2, now()).unwrap();
    let mut public_inputs = Vec::new();
    public_inputs.extend_from_slice(&offer.key.round.to_le_bytes());
    public_inputs.extend_from_slice(&offer.key.model.base);
    public_inputs.extend_from_slice(&offer.key.model.adapter_layout);
    public_inputs.extend_from_slice(&offer.coefficients.get().to_le_bytes());
    public_inputs.extend_from_slice(&offer.participants.get().to_le_bytes());
    public_inputs.extend_from_slice(&offer.expires_at_unix_seconds.to_le_bytes());
    for (slot, trial) in [(0, &mut first), (1, second), (2, &mut third)] {
        trial
            .with_local_input(store, offer, slot, now, |values| {
                public_inputs.extend(values.iter().flat_map(|value| value.to_le_bytes()));
                Ok(())
            })
            .unwrap();
    }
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
        ])
        .env("FLWR_TELEMETRY_ENABLED", "0")
        .env_remove("SEAMONE_WHISPER_MODEL")
        .env_remove("SEAMONE_TRAINING_FIXTURE")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let written = driver.stdin.take().unwrap().write_all(&public_inputs);
    let status = driver.wait().unwrap();
    assert!(status.success());
    written.unwrap();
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
