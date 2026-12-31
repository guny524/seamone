//! Private stdin bridge from the test coordinator to enrollment and releases.
//! It receives public keys, the seeds of the sum's masks and evaluation counts. It
//! opens the sum itself from the round that enrollment started.
#![forbid(unsafe_code)]

use seamone_fl_contract::{
    ModelKey, Offer, RoundKey,
    evaluation::{Evaluator, Measurement, Metric, Unavailable},
};
use seamone_server::{
    cohort::Enrollment,
    inbox::MaskedRound,
    release::{InstallFailed, Installer, Refusal, Releases},
};
use std::{
    fmt::Debug,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

type Failed = Box<dyn std::error::Error>;

fn take<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn number(input: &mut impl Read) -> io::Result<u32> {
    take(input).map(u32::from_le_bytes)
}

fn keys(input: &mut impl Read) -> io::Result<Vec<[u8; 32]>> {
    let count = number(input)?;
    (0..count).map(|_| take(input)).collect()
}

fn round(input: &mut impl Read) -> io::Result<RoundKey> {
    let round = u64::from_le_bytes(take(input)?);
    Ok(RoundKey {
        round,
        model: ModelKey {
            base: take(input)?,
            adapter_layout: take(input)?,
            adapter_version: u64::from_le_bytes(take(input)?),
        },
    })
}

fn refusal<T>(result: Result<T, impl Debug>) -> Result<T, Failed> {
    result.map_err(|reason| format!("{reason:?}").into())
}

/// Sends each adapter to the caller and reads back the error counts.
struct Remote<'a, R, W> {
    set: [u8; 32],
    input: &'a mut R,
    output: &'a mut W,
}

impl<R: Read, W: Write> Remote<'_, R, W> {
    fn exchange(&mut self, adapter: &[f32]) -> io::Result<Option<Vec<Measurement>>> {
        for value in adapter {
            self.output.write_all(&value.to_le_bytes())?;
        }
        self.output.flush()?;
        let count = number(self.input)?;
        if count == u32::MAX {
            return Ok(None);
        }
        (0..count)
            .map(|_| {
                let [first, second, metric] = take(self.input)?;
                Ok(Measurement {
                    language: [first, second].map(char::from).iter().collect(),
                    metric: match metric {
                        b'C' => Metric::Character,
                        b'W' => Metric::Word,
                        b'N' => Metric::Name,
                        b'D' => Metric::Number,
                        _ => return Err(io::ErrorKind::InvalidData.into()),
                    },
                    errors: u64::from_le_bytes(take(self.input)?),
                    total: u64::from_le_bytes(take(self.input)?),
                })
            })
            .collect::<io::Result<_>>()
            .map(Some)
    }
}

impl<R: Read, W: Write> Evaluator for Remote<'_, R, W> {
    fn set_version(&self) -> [u8; 32] {
        self.set
    }

    fn measure(&mut self, adapter: &[f32]) -> Result<Vec<Measurement>, Unavailable> {
        self.exchange(adapter).ok().flatten().ok_or(Unavailable)
    }
}

/// Overwrites the deployed file in place, so a stop leaves a mixed version.
struct Deployment {
    path: PathBuf,
    stop_halfway: bool,
}

impl Deployment {
    fn write(&self, version: u64, adapter: &[f32]) -> io::Result<()> {
        let mut file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&self.path)?;
        file.write_all(&version.to_le_bytes())?;
        let (first, rest) = adapter.split_at(adapter.len() / 2);
        for part in [first, rest] {
            let bytes: Vec<_> = part.iter().flat_map(|value| value.to_le_bytes()).collect();
            file.write_all(&bytes)?;
            file.sync_all()?;
            if self.stop_halfway {
                std::process::exit(3);
            }
        }
        Ok(())
    }
}

impl Installer for Deployment {
    fn install(&mut self, version: u64, adapter: &[f32]) -> Result<(), InstallFailed> {
        self.write(version, adapter).map_err(|_| InstallFailed)
    }
}

/// Fix the group and start to collect its protected values in `root`.
fn enroll(root: &Path, input: &mut impl Read) -> Result<Vec<u8>, Failed> {
    let key = round(input)?;
    let coefficients = number(input)?.try_into()?;
    let minimum = number(input)?.try_into()?;
    let expires = u64::from_le_bytes(take(input)?);
    let mut enrollment = refusal(Enrollment::open(key, coefficients, keys(input)?, minimum))?;
    for device in keys(input)? {
        refusal(enrollment.join(device, key))?;
    }
    let cohort = refusal(enrollment.close(expires))?;
    refusal(MaskedRound::activate(root, &cohort))?;
    Ok(cohort.members().concat())
}

fn release(
    root: &Path,
    rounds: &Path,
    command: &str,
    input: &mut impl Read,
    output: &mut impl Write,
) -> Result<Vec<u8>, Failed> {
    let base = take(input)?;
    let layout = take(input)?;
    let coefficients = number(input)?.try_into()?;
    let releases = refusal(Releases::open(root, base, layout, coefficients))?;
    let mut deployment = Deployment {
        path: root.join("deployed"),
        stop_halfway: command == "release-and-stop",
    };
    if command == "installed" {
        let installed = refusal(releases.installed())?;
        let version = installed.key.adapter_version.to_le_bytes();
        let values = installed.coefficients.iter().flat_map(|x| x.to_le_bytes());
        return Ok(version.into_iter().chain(values).collect());
    }
    if command == "recover" {
        let key = refusal(releases.recover(&mut deployment))?;
        return Ok(key.adapter_version.to_le_bytes().to_vec());
    }
    let offer = Offer {
        key: round(input)?,
        coefficients,
        participants: number(input)?.try_into()?,
        expires_at_unix_seconds: u64::from_le_bytes(take(input)?),
    };
    let round = refusal(MaskedRound::resume(rounds, offer, &keys(input)?))?;
    let sum = refusal(round.finish(&keys(input)?))?;
    let candidate = refusal(releases.propose(&sum))?;
    let mut evaluator = Remote {
        set: take(input)?,
        input,
        output,
    };
    let approved = match releases.judge(candidate, &mut evaluator) {
        Ok(approved) => approved,
        Err(Refusal::Rejected(judgement)) => return Ok(judgement.to_string().into_bytes()),
        Err(reason) => return refusal(Err(reason)),
    };
    let record = approved.judgement().to_string();
    refusal(releases.apply(&approved, &mut deployment))?;
    Ok(record.into_bytes())
}

fn run(root: &Path, rounds: &Path, command: &str) -> Result<(), Failed> {
    let mut input = io::BufReader::new(io::stdin().lock());
    let mut output = io::BufWriter::new(io::stdout().lock());
    let answer = match command {
        "enroll" => enroll(rounds, &mut input)?,
        "installed" | "recover" | "release" | "release-and-stop" => {
            fs::create_dir_all(root)?;
            release(root, rounds, command, &mut input, &mut output)?
        }
        _ => return Err("unknown command".into()),
    };
    output.write_all(&answer)?;
    Ok(output.flush()?)
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let [root, rounds, command] = arguments.as_slice() else {
        return ExitCode::FAILURE;
    };
    match run(Path::new(root), Path::new(rounds), command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprint!("{reason}");
            ExitCode::FAILURE
        }
    }
}
