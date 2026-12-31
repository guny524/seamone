//! Private stdin bridge from the authenticated Flower test coordinator.
//! Only the coordinator supplies the round, group, directory and verified slot.
#![forbid(unsafe_code)]

use seamone_fl_contract::{ModelKey, Offer, RoundKey};
use seamone_server::inbox::{MaskedRound, Receipt};
use std::{
    io::{self, Read},
    path::Path,
    process::ExitCode,
};

fn take<const N: usize>(input: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn receive(mut input: impl Read, root: &Path) -> Option<Receipt> {
    let offer = Offer {
        key: RoundKey {
            round: u64::from_le_bytes(take(&mut input)?),
            model: ModelKey {
                base: take(&mut input)?,
                adapter_layout: take(&mut input)?,
                adapter_version: u64::from_le_bytes(take(&mut input)?),
            },
        },
        coefficients: u32::from_le_bytes(take(&mut input)?).try_into().ok()?,
        participants: u32::from_le_bytes(take(&mut input)?).try_into().ok()?,
        expires_at_unix_seconds: u64::from_le_bytes(take(&mut input)?),
    };
    let members: Vec<_> = (0..offer.participants.get())
        .map(|_| take(&mut input))
        .collect::<Option<_>>()?;
    let slot = u32::from_le_bytes(take(&mut input)?);
    let digest = take(&mut input)?;
    let weight = u32::from_le_bytes(take(&mut input)?);
    if !offer.accepts_length(207_460) || slot >= offer.participants.get() {
        return None;
    }
    let mut bytes = vec![0; 207_460 * 4];
    input.read_exact(&mut bytes).ok()?;
    if input.read(&mut [0]).ok()? != 0 {
        return None;
    }
    let values: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect();
    MaskedRound::resume(root, offer, &members)
        .ok()?
        .accept(slot, offer, digest, weight, &values)
        .ok()
}

fn main() -> ExitCode {
    let Some(root) = std::env::args_os().nth(1) else {
        return ExitCode::FAILURE;
    };
    match receive(io::stdin().lock(), Path::new(&root)) {
        Some(Receipt::Stored) => println!("stored"),
        Some(Receipt::AlreadyStored) => println!("duplicate"),
        None => return ExitCode::FAILURE,
    }
    ExitCode::SUCCESS
}
