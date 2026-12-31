//! Durable admission for one coordinator stream on a local filesystem.
//! The coordinator owns the directory, active offer, clock and slot assignment.
//! Transport must authenticate each slot and supply protected field elements.
//! This layer checks shape and replay, not the cryptographic contents.

use crate::{
    RoundScope,
    cohort::{Cohort, Device},
    secure_sum::{SecureSum, Seed, add_unmasked},
    storage::Directory,
};
use seamone_fl_contract::Offer;
use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub enum Receipt {
    Stored,
    AlreadyStored,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    Scope,
    Expired,
    Slot,
    Shape,
    Conflict,
    /// A member's vector or seed is missing, so nothing can be opened.
    Incomplete,
    /// The seeds do not open the stored vectors to a sum these devices could send.
    Unopened,
    Clock,
    Storage(io::ErrorKind),
}

impl From<io::Error> for Rejection {
    fn from(error: io::Error) -> Self {
        Self::Storage(error.kind())
    }
}

/// One configured round. Distinct learning tasks use distinct directories.
pub struct Inbox {
    directory: Directory,
    offer: Offer,
    active: Vec<u8>,
}

/// Binds every slot in a round to the group that enrollment fixed.
/// The coordinator authenticates the participant before calling this type.
pub struct MaskedRound(Inbox);

/// Who may fill the slots of a round. The round's record names it, so a round that
/// started without a fixed group never opens as one that enrollment fixed.
#[derive(Clone, Copy)]
enum Admission<'a> {
    AnySlot,
    Group(&'a [Device]),
}

const DIGEST_BYTES: usize = 32;

impl MaskedRound {
    /// Start to collect the protected values of a fixed group.
    /// # Errors
    /// Refuses another group for the same round and all ordinary admission errors.
    pub fn activate(root: &Path, cohort: &Cohort) -> Result<Self, Rejection> {
        Inbox::open(root, cohort.offer(), Admission::Group(cohort.members())).map(Self)
    }

    /// Open the round again in another process. This never starts a round.
    /// # Errors
    /// Refuses groups without exactly one member per slot, and rounds that were not
    /// started with this offer and group.
    pub fn resume(root: &Path, offer: Offer, members: &[Device]) -> Result<Self, Rejection> {
        if u32::try_from(members.len()) != Ok(offer.participants.get()) {
            return Err(Rejection::Scope);
        }
        let inbox = Inbox {
            directory: Directory::open(root)?,
            offer,
            active: descriptor(offer, Admission::Group(members)),
        };
        let guard = inbox.directory.lock()?;
        let recorded = inbox.directory.holds("active", &inbox.active)?;
        drop(guard);
        if recorded {
            Ok(Self(inbox))
        } else {
            Err(Rejection::Scope)
        }
    }

    /// Open the sum with the seeds that all members released in the last protocol
    /// stage, in slot order. Members check the deadline before they release them,
    /// so the server may do this later.
    /// # Errors
    /// Refuses replaced or incomplete rounds, seeds that do not belong to the stored
    /// vectors and storage failures.
    pub fn finish(&self, seeds: &[Seed]) -> Result<SecureSum, Rejection> {
        let Inbox {
            directory,
            offer,
            active,
        } = &self.0;
        let _guard = directory.lock()?;
        if !directory.holds("active", active)? {
            return Err(Rejection::Scope);
        }
        if u32::try_from(seeds.len()) != Ok(offer.participants.get()) {
            return Err(Rejection::Incomplete);
        }
        let size = usize::try_from(offer.coefficients.get()).map_err(|_| Rejection::Shape)?;
        let mut total = vec![0; size + 1];
        for (slot, seed) in (0..).zip(seeds) {
            let name = slot_name(*offer, slot);
            if !directory.contains(&name)? {
                return Err(Rejection::Incomplete);
            }
            let stored = directory.read(&name, DIGEST_BYTES + 4 * total.len())?;
            add_unmasked(&mut total, &stored[DIGEST_BYTES..], *seed);
        }
        SecureSum::from_total(*offer, &total).ok_or(Rejection::Unopened)
    }

    /// Atomically store the signed frame digest, masked weight and masked model values.
    /// # Errors
    /// Rejects any changed field on retry, expired or mismatched rounds and storage failures.
    pub fn accept(
        &self,
        slot: u32,
        submitted: Offer,
        digest: [u8; 32],
        weight: u32,
        coefficients: &[u32],
    ) -> Result<Receipt, Rejection> {
        let mut header = [0; DIGEST_BYTES + 4];
        header[..DIGEST_BYTES].copy_from_slice(&digest);
        header[DIGEST_BYTES..].copy_from_slice(&weight.to_le_bytes());
        self.0.admit(slot, submitted, &header, coefficients, now)
    }
}

fn now() -> Result<u64, Rejection> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .map_err(|_| Rejection::Clock)
}

fn check_time(offer: Offer, seconds: u64) -> Result<(), Rejection> {
    if offer.expired(seconds) {
        Err(Rejection::Expired)
    } else {
        Ok(())
    }
}

fn slot_name(offer: Offer, slot: u32) -> String {
    format!("{}-{slot}.slot", offer.key.round)
}

fn descriptor(offer: Offer, admission: Admission<'_>) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&offer.key.round.to_le_bytes());
    bytes.extend_from_slice(&offer.key.model.base);
    bytes.extend_from_slice(&offer.key.model.adapter_layout);
    bytes.extend_from_slice(&offer.key.model.adapter_version.to_le_bytes());
    bytes.extend_from_slice(&offer.coefficients.get().to_le_bytes());
    bytes.extend_from_slice(&offer.participants.get().to_le_bytes());
    bytes.extend_from_slice(&offer.expires_at_unix_seconds.to_le_bytes());
    match admission {
        Admission::AnySlot => bytes.push(0),
        Admission::Group(members) => {
            bytes.push(1);
            bytes.extend_from_slice(members.as_flattened());
        }
    }
    bytes
}

impl Inbox {
    /// Open or advance an existing coordinator stream. A round number can
    /// never be assigned a second model, participant count or deadline.
    /// # Errors
    /// Rejects stale or inconsistent configuration and storage failures.
    pub fn activate(root: &Path, offer: Offer) -> Result<Self, Rejection> {
        Self::open(root, offer, Admission::AnySlot)
    }

    fn open(root: &Path, offer: Offer, admission: Admission<'_>) -> Result<Self, Rejection> {
        let inbox = Self {
            directory: Directory::open(root)?,
            offer,
            active: descriptor(offer, admission),
        };
        let directory = &inbox.directory;
        let _guard = directory.lock()?;
        if directory.contains("active")? {
            if directory.holds("active", &inbox.active)? {
                directory.sync()?;
                inbox.check_active(now)?;
                return Ok(inbox);
            }
            let mut number = [0; 8];
            File::open(directory.path("active"))?.read_exact(&mut number)?;
            if offer.key.round <= u64::from_le_bytes(number) {
                return Err(Rejection::Scope);
            }
        } else if directory.contains_any(&[".slot", ".closed"])? {
            return Err(Rejection::Scope);
        }
        directory.publish("active", &inbox.active, || check_time(offer, now()?))?;
        Ok(inbox)
    }

    /// Submit an already protected vector under the authenticated slot.
    /// An identical retransmission returns the original outcome without a write.
    /// # Errors
    /// Refuses a different scope, closed round, wrong size, invalid slot,
    /// a conflicting retry or an unreliable clock or filesystem.
    pub fn accept(
        &self,
        slot: u32,
        submitted: Offer,
        protected: &[u32],
    ) -> Result<Receipt, Rejection> {
        self.receive(slot, submitted, protected, now)
    }

    fn receive(
        &self,
        slot: u32,
        submitted: Offer,
        protected: &[u32],
        clock: impl Fn() -> Result<u64, Rejection>,
    ) -> Result<Receipt, Rejection> {
        self.admit(slot, submitted, &[], protected, clock)
    }

    fn admit(
        &self,
        slot: u32,
        submitted: Offer,
        header: &[u8],
        protected: &[u32],
        clock: impl Fn() -> Result<u64, Rejection>,
    ) -> Result<Receipt, Rejection> {
        if !RoundScope::new(self.offer.key).matches(submitted.key) || submitted != self.offer {
            return Err(Rejection::Scope);
        }
        if slot >= self.offer.participants.get() {
            return Err(Rejection::Slot);
        }
        if !self.offer.accepts_length(protected.len()) {
            return Err(Rejection::Shape);
        }
        let deadline = || self.check_active(&clock);
        let _guard = self.directory.lock()?;
        if !self.directory.holds("active", &self.active)? {
            return Err(Rejection::Scope);
        }
        deadline()?;
        let name = slot_name(self.offer, slot);
        let bytes: Vec<_> = header
            .iter()
            .copied()
            .chain(protected.iter().flat_map(|value| value.to_le_bytes()))
            .collect();
        if self.directory.contains(&name)? {
            if self.directory.read(&name, bytes.len())? != bytes {
                return Err(Rejection::Conflict);
            }
            self.directory.sync()?;
            deadline()?;
            return Ok(Receipt::AlreadyStored);
        }
        self.directory.publish(&name, &bytes, deadline)?;
        Ok(Receipt::Stored)
    }

    /// Remember the first observed expiry under the coordinator lock.
    /// A clock correction or a reopened inbox must not enable more writes.
    fn check_active(
        &self,
        clock: impl FnOnce() -> Result<u64, Rejection>,
    ) -> Result<(), Rejection> {
        let closed = format!("{}.closed", self.offer.key.round);
        if self.directory.contains(&closed)? {
            return Err(Rejection::Expired);
        }
        if self.offer.expired(clock()?) {
            File::create_new(self.directory.path(&closed))?.sync_all()?;
            self.directory.sync()?;
            return Err(Rejection::Expired);
        }
        Ok(())
    }
}
