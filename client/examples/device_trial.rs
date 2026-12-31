//! Private stdin bridge from one simulated device to its evaluation and outbox.
//! The caller supplies the clock, the library's evidence and evaluation results.
#![forbid(unsafe_code)]

use seamone_client::{
    LocalUpdate, ModelKey, Offer, RoundKey,
    contribution::NoisyUpdate,
    evaluation::{Evaluator, Exclusion, Measurement, Metric, Unavailable},
    outbox::{Outbox, Refusal, Seat},
};
use std::{
    fmt::Debug,
    fs::File,
    io::{self, Read, Write},
    path::Path,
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

fn floats(input: &mut impl Read, count: u32) -> io::Result<Vec<f32>> {
    (0..count)
        .map(|_| take(input).map(f32::from_le_bytes))
        .collect()
}

fn digests(input: &mut impl Read) -> io::Result<Vec<[u8; 32]>> {
    let count = number(input)?;
    (0..count).map(|_| take(input)).collect()
}

fn model(input: &mut impl Read) -> io::Result<ModelKey> {
    Ok(ModelKey {
        base: take(input)?,
        adapter_layout: take(input)?,
        adapter_version: u64::from_le_bytes(take(input)?),
    })
}

/// One place in one round, the current evidence and the current time.
struct Request {
    offer: Offer,
    seat: Seat,
    evidence: [u8; 32],
    now: u64,
}

impl Request {
    fn read(input: &mut impl Read) -> Result<Self, Failed> {
        let round = u64::from_le_bytes(take(input)?);
        let offer = Offer {
            key: RoundKey {
                round,
                model: model(input)?,
            },
            coefficients: number(input)?.try_into()?,
            participants: number(input)?.try_into()?,
            expires_at_unix_seconds: u64::from_le_bytes(take(input)?),
        };
        Ok(Self {
            offer,
            seat: Seat {
                session: take(input)?,
                slot: number(input)?,
            },
            evidence: take(input)?,
            now: u64::from_le_bytes(take(input)?),
        })
    }

    fn begin(&self, root: &Path, installed: ModelKey) -> Result<Outbox, Failed> {
        refusal(Outbox::begin(
            root,
            installed,
            self.offer,
            self.seat,
            self.evidence,
            self.now,
        ))
    }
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

fn system_entropy(bytes: &mut [u8]) -> io::Result<()> {
    File::open("/dev/urandom")?.read_exact(bytes)
}

/// The stored noisy integers of this device, for its own protection step only.
fn local_input(sample: &mut NoisyUpdate, request: &Request) -> Result<Vec<u8>, Failed> {
    let values = refusal(sample.local_input(request.offer, request.seat.slot, request.now))?;
    Ok(values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect())
}

fn report(output: &mut impl Write, passed: bool, record: &str) -> Result<(), Failed> {
    output.write_all(&[u8::from(passed)])?;
    output.write_all(&u32::try_from(record.len())?.to_le_bytes())?;
    output.write_all(record.as_bytes())?;
    Ok(output.flush()?)
}

/// Evaluate one change, report the outcome, then wait for a place in a round.
fn contribute(
    root: &Path,
    input: &mut impl Read,
    output: &mut impl Write,
) -> Result<Vec<u8>, Failed> {
    let installed = model(input)?;
    let count = number(input)?;
    let current = floats(input, count)?;
    let change = floats(input, count)?;
    let trained_on = digests(input)?;
    let withheld = digests(input)?;
    let mut evaluator = Remote {
        set: take(input)?,
        input,
        output,
    };
    let local = refusal(LocalUpdate::check(installed, current.len(), &change))?;
    let evaluated = match local.evaluate(&current, &trained_on, &withheld, &mut evaluator) {
        Ok(evaluated) => evaluated,
        Err(Exclusion::Quality(judgement)) => {
            report(output, false, &judgement.to_string())?;
            return Ok(Vec::new());
        }
        Err(reason) => {
            report(output, false, &format!("{reason:?}"))?;
            return Ok(Vec::new());
        }
    };
    report(output, true, &evaluated.judgement().to_string())?;
    let request = Request::read(input)?;
    let outbox = request.begin(root, installed)?;
    let mut sample = refusal(outbox.sample_once(evaluated, request.now, system_entropy))?;
    local_input(&mut sample, &request)
}

fn run(root: &Path, command: &str) -> Result<(), Failed> {
    let mut input = io::BufReader::new(io::stdin().lock());
    let mut output = io::BufWriter::new(io::stdout().lock());
    if command == "contribute" {
        let sample = contribute(root, &mut input, &mut output)?;
        output.write_all(&sample)?;
        return Ok(output.flush()?);
    }
    let request = Request::read(&mut input)?;
    let mut payload = Vec::new();
    input.read_to_end(&mut payload)?;
    if command == "close" {
        return refusal(Outbox::close(root, request.offer, request.seat));
    }
    let outbox = request.begin(root, request.offer.key.model)?;
    let answer = match command {
        "check" => Vec::new(),
        "sampled" => match refusal(outbox.sampled(request.now))? {
            Some(mut sample) => local_input(&mut sample, &request)?,
            None => return refusal(Err(Refusal::Unevaluated)),
        },
        "seal" => refusal(outbox.seal(&payload, request.now))?,
        "sealed" => refusal(outbox.sealed(request.now))?.unwrap_or_default(),
        _ => return Err("unknown command".into()),
    };
    output.write_all(&answer)?;
    Ok(output.flush()?)
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let [root, command] = arguments.as_slice() else {
        return ExitCode::FAILURE;
    };
    match run(Path::new(root), command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprint!("{reason}");
            ExitCode::FAILURE
        }
    }
}
