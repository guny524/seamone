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

impl Trial {
    pub(crate) fn prepare(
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
