//! Fixes who takes part before any protected value is sent. A device whose own
//! change did not pass its evaluation does not join and gives no reason, so a
//! round starts only when enough of the other invited devices do.

use seamone_fl_contract::{Offer, RoundKey};
use std::{collections::BTreeSet, num::NonZeroU32};

#[cfg(test)]
mod tests;

/// The public signing key that identifies an invited device.
pub type Device = [u8; 32];

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The invitation is repeated, smaller than the minimum or too large to sum.
    Invitation,
    /// The device was not invited to this round.
    Unknown,
    /// The device evaluated its change for another adapter version or round.
    Scope,
    /// Too few devices joined, so nothing may be collected.
    TooFew { joined: usize, minimum: NonZeroU32 },
}

/// Devices invited to one round. Joining is possible until the group is fixed.
#[derive(Debug)]
pub struct Enrollment {
    key: RoundKey,
    coefficients: NonZeroU32,
    invited: Vec<Device>,
    minimum: NonZeroU32,
    joined: BTreeSet<usize>,
}

/// The fixed group. Only a closed enrollment makes one, and only such a group can
/// start to collect protected values.
///
/// ```compile_fail,E0451
/// use seamone_fl_contract::Offer;
/// use seamone_server::cohort::{Cohort, Device};
///
/// fn invent(offer: Offer, members: Vec<Device>) -> Cohort {
///     Cohort { offer, members }
/// }
/// ```
#[derive(Debug, PartialEq, Eq)]
pub struct Cohort {
    offer: Offer,
    members: Vec<Device>,
}

impl Cohort {
    #[must_use]
    pub const fn offer(&self) -> Offer {
        self.offer
    }

    /// A device's slot is its position here.
    #[must_use]
    pub fn members(&self) -> &[Device] {
        &self.members
    }
}

impl Enrollment {
    /// Invite devices to a round that needs at least `minimum` of them.
    /// # Errors
    /// Refuses a minimum below two, repeated devices and groups that are smaller
    /// than the minimum or whose sum could overflow.
    pub fn open(
        key: RoundKey,
        coefficients: NonZeroU32,
        invited: Vec<Device>,
        minimum: NonZeroU32,
    ) -> Result<Self, Refusal> {
        let largest = offer(key, coefficients, invited.len(), 0).and_then(Offer::sum_limit);
        if largest.is_none()
            || minimum.get() < 2
            || invited.len() < minimum.get() as usize
            || invited.iter().collect::<BTreeSet<_>>().len() != invited.len()
        {
            return Err(Refusal::Invitation);
        }
        Ok(Self {
            key,
            coefficients,
            invited,
            minimum,
            joined: BTreeSet::new(),
        })
    }

    /// Record an authenticated device whose change passed its own evaluation.
    /// Joining again has no effect.
    /// # Errors
    /// Refuses devices without an invitation and changes for another version or round.
    pub fn join(&mut self, device: Device, evaluated: RoundKey) -> Result<(), Refusal> {
        let place = self
            .invited
            .iter()
            .position(|invited| *invited == device)
            .ok_or(Refusal::Unknown)?;
        if evaluated != self.key {
            return Err(Refusal::Scope);
        }
        self.joined.insert(place);
        Ok(())
    }

    /// Fix the group and the deadline for its protected values.
    /// # Errors
    /// Stops the round when fewer devices than the minimum joined.
    pub fn close(self, expires_at_unix_seconds: u64) -> Result<Cohort, Refusal> {
        let too_few = Refusal::TooFew {
            joined: self.joined.len(),
            minimum: self.minimum,
        };
        if self.joined.len() < self.minimum.get() as usize {
            return Err(too_few);
        }
        let offer = offer(
            self.key,
            self.coefficients,
            self.joined.len(),
            expires_at_unix_seconds,
        )
        .ok_or(too_few)?;
        let members = self.joined.iter().map(|&place| self.invited[place]);
        Ok(Cohort {
            offer,
            members: members.collect(),
        })
    }
}

fn offer(
    key: RoundKey,
    coefficients: NonZeroU32,
    participants: usize,
    expires_at_unix_seconds: u64,
) -> Option<Offer> {
    Some(Offer {
        key,
        coefficients,
        participants: u32::try_from(participants).ok()?.try_into().ok()?,
        expires_at_unix_seconds,
    })
}
