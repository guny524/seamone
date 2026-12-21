//! Durable admission for one coordinator stream on a local filesystem.
//! The coordinator owns the directory, active offer, clock and slot assignment.
//! Transport must authenticate each slot and supply protected field elements.
//! This layer checks shape and replay, not the cryptographic contents.

use crate::RoundScope;
use seamone_fl_contract::Offer;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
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
    root: PathBuf,
    offer: Offer,
    active: Vec<u8>,
}

/// Binds every slot in a round to the same secure aggregation session.
/// The coordinator authenticates the participant before calling this type.
pub struct MaskedRound(Inbox);

impl MaskedRound {
    /// Open or resume a single secure aggregation session.
    /// # Errors
    /// Refuses a changed session for the same round and all ordinary admission errors.
    pub fn activate(root: &Path, offer: Offer, session: [u8; 32]) -> Result<Self, Rejection> {
        Inbox::open(root, offer, Some(session)).map(Self)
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
        let mut header = [0; 36];
        header[..32].copy_from_slice(&digest);
        header[32..].copy_from_slice(&weight.to_le_bytes());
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

fn descriptor(offer: Offer, session: Option<[u8; 32]>) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&offer.key.round.to_le_bytes());
    bytes.extend_from_slice(&offer.key.model.base);
    bytes.extend_from_slice(&offer.key.model.adapter_layout);
    bytes.extend_from_slice(&offer.coefficients.get().to_le_bytes());
    bytes.extend_from_slice(&offer.participants.get().to_le_bytes());
    bytes.extend_from_slice(&offer.expires_at_unix_seconds.to_le_bytes());
    bytes.push(u8::from(session.is_some()));
    bytes.extend_from_slice(&session.unwrap_or_default());
    bytes
}

impl Inbox {
    /// Open or advance an existing coordinator stream. A round number can
    /// never be assigned a second model, participant count or deadline.
    /// # Errors
    /// Rejects stale or inconsistent configuration and storage failures.
    pub fn activate(root: &Path, offer: Offer) -> Result<Self, Rejection> {
        Self::open(root, offer, None)
    }

    fn open(root: &Path, offer: Offer, session: Option<[u8; 32]>) -> Result<Self, Rejection> {
        fs::create_dir_all(root)?;
        let inbox = Self {
            root: root.canonicalize()?,
            offer,
            active: descriptor(offer, session),
        };
        let _guard = inbox.lock()?;
        let active = inbox.root.join("active");
        if active.try_exists()? {
            let current = read_record(&active, inbox.active.len())?;
            if current == inbox.active {
                inbox.sync()?;
                inbox.check_active(now)?;
                return Ok(inbox);
            }
            let number = current.first_chunk::<8>().ok_or(Rejection::Scope)?;
            if offer.key.round <= u64::from_le_bytes(*number) {
                return Err(Rejection::Scope);
            }
        } else {
            for entry in fs::read_dir(&inbox.root)? {
                let name = entry?.file_name();
                let name = name.to_string_lossy();
                if name.ends_with(".slot") || name.ends_with(".closed") {
                    return Err(Rejection::Scope);
                }
            }
        }
        inbox.publish(&active, &inbox.active, || check_time(offer, now()?))?;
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
        let _guard = self.lock()?;
        if read_record(&self.root.join("active"), self.active.len())? != self.active {
            return Err(Rejection::Scope);
        }
        deadline()?;
        let path = self
            .root
            .join(format!("{}-{slot}.slot", self.offer.key.round));
        let bytes: Vec<_> = header
            .iter()
            .copied()
            .chain(protected.iter().flat_map(|value| value.to_le_bytes()))
            .collect();
        if path.try_exists()? {
            if read_record(&path, bytes.len())? != bytes {
                return Err(Rejection::Conflict);
            }
            self.sync()?;
            deadline()?;
            return Ok(Receipt::AlreadyStored);
        }
        self.publish(&path, &bytes, deadline)?;
        Ok(Receipt::Stored)
    }

    /// Remember the first observed expiry under the coordinator lock.
    /// A clock correction or a reopened inbox must not enable more writes.
    fn check_active(
        &self,
        clock: impl FnOnce() -> Result<u64, Rejection>,
    ) -> Result<(), Rejection> {
        let closed = self.root.join(format!("{}.closed", self.offer.key.round));
        if closed.try_exists()? {
            return Err(Rejection::Expired);
        }
        if self.offer.expired(clock()?) {
            File::create_new(closed)?.sync_all()?;
            self.sync()?;
            return Err(Rejection::Expired);
        }
        Ok(())
    }

    fn lock(&self) -> io::Result<File> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join("lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn publish(
        &self,
        path: &Path,
        bytes: &[u8],
        ready: impl FnOnce() -> Result<(), Rejection>,
    ) -> Result<(), Rejection> {
        let pending = self.root.join("pending");
        match fs::remove_file(&pending) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        let result: Result<(), Rejection> = (|| {
            let mut file = File::create_new(&pending)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            ready()?;
            fs::rename(&pending, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&pending);
        }
        result?;
        self.sync()?;
        Ok(())
    }

    fn sync(&self) -> io::Result<()> {
        #[cfg(unix)]
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }
}

fn read_record(path: &Path, len: usize) -> io::Result<Vec<u8>> {
    let file = File::open(path)?;
    if file.metadata()?.len() != len as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len];
    (&file).read_exact(&mut bytes)?;
    Ok(bytes)
}
