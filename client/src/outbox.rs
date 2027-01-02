//! Durable record of the one contribution a device may make to a round.
//! Noise and the signed request are stored before transport can see them, so a
//! restarted process sends the same bytes or nothing. Files stay on the device.

use crate::{
    AcceptedRound, ModelKey, Offer,
    contribution::{Failure, NOISE_BOUND, NoisyUpdate, RADIUS},
    evaluation::EvaluatedUpdate,
};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

/// The slot and roster digest the coordinator assigned to this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    pub slot: u32,
    pub session: [u8; 32],
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The installed adapter differs from the offer, or the offer, roster or slot
    /// differs from the one already recorded.
    Scope,
    /// The review, source or adapter changed after this round was recorded.
    Superseded,
    Expired,
    /// This device already finished or left the round.
    Closed,
    /// No evaluated change received noise for this place, so nothing may be sent.
    Unevaluated,
    Update(Failure),
    Storage(io::ErrorKind),
}

impl From<io::Error> for Refusal {
    fn from(error: io::Error) -> Self {
        Self::Storage(error.kind())
    }
}

/// One device's place in one round. Use one directory per learning task.
///
/// Only an evaluated change can be stored for sending.
///
/// ```
/// use seamone_client::{evaluation::EvaluatedUpdate, outbox::Outbox};
/// use std::io;
///
/// type Entropy = fn(&mut [u8]) -> io::Result<()>;
///
/// fn store(outbox: &Outbox, update: EvaluatedUpdate<'_>, now: u64, entropy: Entropy) {
///     let _ = outbox.sample_once(update, now, entropy);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use seamone_client::{LocalUpdate, outbox::Outbox};
/// use std::io;
///
/// type Entropy = fn(&mut [u8]) -> io::Result<()>;
///
/// fn store(outbox: &Outbox, update: LocalUpdate<'_>, now: u64, entropy: Entropy) {
///     let _ = outbox.sample_once(update, now, entropy);
/// }
/// ```
pub struct Outbox {
    root: PathBuf,
    offer: Offer,
    slot: u32,
    active: Vec<u8>,
}

impl Outbox {
    /// Open or resume this device's place in a round. `evidence` identifies the
    /// exact review, source and adapter that currently allow the contribution.
    /// # Errors
    /// Refuses an offer for another installed adapter, other settings for a recorded
    /// round, changed evidence, a round that expired or was closed, and storage
    /// failures. Changed evidence and expiry also erase what was stored.
    pub fn begin(
        root: &Path,
        installed: ModelKey,
        offer: Offer,
        seat: Seat,
        evidence: [u8; 32],
        now: u64,
    ) -> Result<Self, Refusal> {
        if installed != offer.key.model {
            return Err(Refusal::Scope);
        }
        let outbox = Self::locate(root, offer, seat, evidence)?;
        let _guard = outbox.lock()?;
        match outbox.recorded()? {
            Recorded::Same { evidence: true } => outbox.check_open(now)?,
            Recorded::Same { evidence: false } => {
                outbox.retire(offer.key.round)?;
                return Err(Refusal::Superseded);
            }
            Recorded::Earlier(round) => outbox.advance(Some(round), now)?,
            Recorded::Nothing => outbox.advance(None, now)?,
            Recorded::Other => return Err(Refusal::Scope),
        }
        Ok(outbox)
    }

    /// Finish or leave a round for good and erase its noise and request. Call this
    /// when the round is over or the library no longer allows the contribution.
    /// A round this device never recorded has nothing to erase.
    /// # Errors
    /// Refuses other settings for a recorded round and storage failures.
    pub fn close(root: &Path, offer: Offer, seat: Seat) -> Result<(), Refusal> {
        let outbox = Self::locate(root, offer, seat, [0; 32])?;
        let _guard = outbox.lock()?;
        match outbox.recorded()? {
            Recorded::Same { .. } => Ok(outbox.retire(offer.key.round)?),
            Recorded::Earlier(_) | Recorded::Nothing => Ok(()),
            Recorded::Other => Err(Refusal::Scope),
        }
    }

    fn locate(root: &Path, offer: Offer, seat: Seat, evidence: [u8; 32]) -> Result<Self, Refusal> {
        if seat.slot >= offer.participants.get() {
            return Err(Refusal::Scope);
        }
        create_directory(root)?;
        Ok(Self {
            root: root.canonicalize()?,
            offer,
            slot: seat.slot,
            active: [&settings(offer, seat)[..], &evidence].concat(),
        })
    }

    fn recorded(&self) -> Result<Recorded, Refusal> {
        let Some(current) = read(&self.root.join("active"))? else {
            return if self.round_files()?.is_empty() {
                Ok(Recorded::Nothing)
            } else {
                Err(Refusal::Storage(io::ErrorKind::InvalidData))
            };
        };
        let round = current
            .first_chunk::<8>()
            .map(|bytes| u64::from_le_bytes(*bytes))
            .filter(|_| current.len() == self.active.len())
            .ok_or(Refusal::Storage(io::ErrorKind::InvalidData))?;
        let shared = current.len() - 32;
        Ok(if current[..shared] == self.active[..shared] {
            Recorded::Same {
                evidence: current == self.active,
            }
        } else if round < self.offer.key.round {
            Recorded::Earlier(round)
        } else {
            Recorded::Other
        })
    }

    /// Return the stored noisy input, or draw the noise once and store it first.
    /// The round is marked as drawn before the noise is stored. When the noise is lost
    /// at any later point, or its write fails, this device sits the round out.
    ///
    /// `entropy` must fill the whole slice from the operating system's cryptographic
    /// generator. Anyone who can predict these bytes can subtract the noise.
    /// # Errors
    /// Refuses closed, expired or replaced rounds, failed sampling, damaged or lost
    /// files and storage failures.
    pub fn sample_once(
        &self,
        evaluated: EvaluatedUpdate<'_>,
        now: u64,
        entropy: impl FnMut(&mut [u8]) -> io::Result<()>,
    ) -> Result<NoisyUpdate, Refusal> {
        let _guard = self.enter(now)?;
        if let Some(stored) = self.stored_sample()? {
            return Ok(stored);
        }
        let offer = self.offer;
        let mut sample = AcceptedRound(offer)
            .sample_update(evaluated, self.slot, now, entropy)
            .map_err(Refusal::Update)?;
        let values = sample
            .local_input(offer, self.slot, now)
            .map_err(Refusal::Update)?;
        let bytes: Vec<_> = (self.active.iter().copied())
            .chain(values.iter().flat_map(|value| value.to_le_bytes()))
            .collect();
        self.publish(&self.path("drawn"), &[])?;
        self.publish(&self.path("sample"), &bytes)?;
        Ok(sample)
    }

    /// Reload the noisy input after a restart, without evaluating or sampling again.
    /// # Errors
    /// Refuses closed, expired or replaced rounds and damaged or lost files.
    pub fn sampled(&self, now: u64) -> Result<Option<NoisyUpdate>, Refusal> {
        let _guard = self.enter(now)?;
        self.stored_sample()
    }

    /// Store the first protected request and return it. Later calls return the
    /// first request whatever they pass, because the server may already have it.
    /// The reservation is persisted first: if the request file is then lost, this
    /// device refuses to replace it.
    /// # Errors
    /// Refuses rounds without the stored noise of an evaluated change, empty
    /// requests, closed, expired or replaced rounds and storage failures.
    pub fn seal(&self, request: &[u8], now: u64) -> Result<Vec<u8>, Refusal> {
        let _guard = self.enter(now)?;
        if self.stored_sample()?.is_none() {
            return Err(Refusal::Unevaluated);
        }
        if let Some(first) = self.read_sealed()? {
            return Ok(first);
        }
        if request.is_empty() {
            return Err(Refusal::Storage(io::ErrorKind::InvalidInput));
        }
        self.publish(&self.path(SEAL_STARTED), &[])?;
        self.publish(&self.path("sealed"), request)?;
        Ok(request.to_vec())
    }

    /// The request to resend after a restart, if one was stored before the stop.
    /// # Errors
    /// Refuses closed, expired or replaced rounds and damaged or lost files.
    pub fn sealed(&self, now: u64) -> Result<Option<Vec<u8>>, Refusal> {
        let _guard = self.enter(now)?;
        self.stored_sample()?;
        self.read_sealed()
    }

    fn read_sealed(&self) -> Result<Option<Vec<u8>>, Refusal> {
        let mark = self.path(SEAL_STARTED);
        let started = mark.try_exists()?;
        match read(&self.path("sealed"))? {
            Some(bytes) if !bytes.is_empty() => {
                if !started {
                    self.publish(&mark, &[])?;
                }
                Ok(Some(bytes))
            }
            None if !started => Ok(None),
            _ => Err(Refusal::Storage(io::ErrorKind::InvalidData)),
        }
    }

    fn enter(&self, now: u64) -> Result<File, Refusal> {
        let guard = self.lock()?;
        if read(&self.root.join("active"))?.as_ref() != Some(&self.active) {
            return Err(Refusal::Scope);
        }
        self.check_open(now)?;
        Ok(guard)
    }

    /// Remember the first observed expiry, so that a clock correction or another
    /// restart cannot reopen the round. A stop while erasing is finished here.
    fn check_open(&self, now: u64) -> Result<(), Refusal> {
        let closed = self.path("closed").try_exists()?;
        if closed || self.offer.expired(now) {
            self.retire(self.offer.key.round)?;
            return Err(if closed {
                Refusal::Closed
            } else {
                Refusal::Expired
            });
        }
        Ok(())
    }

    /// Close the previous round before replacing it. A stop at any point leaves
    /// either the old round closed or the new round active, never two open rounds.
    fn advance(&self, previous: Option<u64>, now: u64) -> Result<(), Refusal> {
        if self.offer.expired(now) {
            return Err(Refusal::Expired);
        }
        if let Some(previous) = previous {
            self.retire(previous)?;
        }
        self.publish(&self.root.join("active"), &self.active)?;
        for path in self.round_files()? {
            fs::remove_file(path)?;
        }
        self.sync()?;
        Ok(())
    }

    fn retire(&self, round: u64) -> io::Result<()> {
        let closed = self.root.join(format!("{round}.closed"));
        if !closed.try_exists()? {
            self.publish(&closed, &[])?;
        }
        for kind in KINDS {
            match fs::remove_file(self.root.join(format!("{round}.{kind}"))) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => (),
            }
        }
        self.sync()
    }

    fn round_files(&self) -> io::Result<Vec<PathBuf>> {
        let mut paths = fs::read_dir(&self.root)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<_>>>()?;
        paths.retain(|path| {
            path.extension()
                .and_then(|kind| kind.to_str())
                .is_some_and(|kind| kind == "closed" || KINDS.contains(&kind))
        });
        Ok(paths)
    }

    /// The noise drawn for this exact offer, roster, slot and evidence. The mark or a
    /// request without it means that the file was lost. Drawing again would then let
    /// two different noisy versions of one change leave the device.
    fn stored_sample(&self) -> Result<Option<NoisyUpdate>, Refusal> {
        let damaged = Refusal::Storage(io::ErrorKind::InvalidData);
        let drawn = self.path("drawn").try_exists()?;
        let bytes = match read(&self.path("sample"))? {
            Some(bytes) if drawn => bytes,
            None if !drawn
                && !self.path(SEAL_STARTED).try_exists()?
                && !self.path("sealed").try_exists()? =>
            {
                return Ok(None);
            }
            _ => return Err(damaged),
        };
        let Some(bytes) = bytes.strip_prefix(self.active.as_slice()) else {
            return Err(damaged);
        };
        let offer = self.offer;
        let (values, rest) = bytes.as_chunks::<4>();
        let values: Vec<_> = values.iter().copied().map(i32::from_le_bytes).collect();
        let limit = (RADIUS + NOISE_BOUND).unsigned_abs();
        if !rest.is_empty()
            || !offer.accepts_length(values.len())
            || values.iter().any(|value| value.unsigned_abs() > limit)
        {
            return Err(damaged);
        }
        Ok(Some(NoisyUpdate::restore(offer, self.slot, values)))
    }

    fn path(&self, kind: &str) -> PathBuf {
        self.root.join(format!("{}.{kind}", self.offer.key.round))
    }

    fn lock(&self) -> io::Result<File> {
        let file = private_file()
            .create(true)
            .truncate(false)
            .open(self.root.join("lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn publish(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let pending = self.root.join("pending");
        match fs::remove_file(&pending) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => (),
        }
        let mut file = private_file().create_new(true).open(&pending)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&pending, path)?;
        self.sync()
    }

    fn sync(&self) -> io::Result<()> {
        #[cfg(unix)]
        File::open(&self.root)?.sync_all()?;
        Ok(())
    }
}

/// Persisted before the first request, so a lost request cannot be replaced.
/// Legacy nonempty requests acquire this mark before their bytes are returned.
const SEAL_STARTED: &str = "seal_started";

/// What a round leaves until it is closed: noise and request reservations and their bytes.
const KINDS: [&str; 4] = ["drawn", "sample", SEAL_STARTED, "sealed"];

/// What the directory last recorded, compared with the round being opened.
enum Recorded {
    Nothing,
    Same { evidence: bool },
    Earlier(u64),
    Other,
}

fn settings(offer: Offer, seat: Seat) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&offer.key.round.to_le_bytes());
    bytes.extend_from_slice(&offer.key.model.base);
    bytes.extend_from_slice(&offer.key.model.adapter_layout);
    bytes.extend_from_slice(&offer.key.model.adapter_version.to_le_bytes());
    bytes.extend_from_slice(&offer.coefficients.get().to_le_bytes());
    bytes.extend_from_slice(&offer.participants.get().to_le_bytes());
    bytes.extend_from_slice(&offer.expires_at_unix_seconds.to_le_bytes());
    bytes.extend_from_slice(&seat.slot.to_le_bytes());
    bytes.extend_from_slice(&seat.session);
    bytes
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn private_file() -> fs::OpenOptions {
    let mut options = File::options();
    options.read(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

fn create_directory(root: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(root)
}
