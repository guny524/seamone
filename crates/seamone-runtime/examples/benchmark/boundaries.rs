mod detection;

use super::validate_spans;
use crate::{Engine, Result, wav::validate_format};
pub(crate) use detection::Detection;
use detection::Detector;
use hound::WavReader;
use seamone_asr::{
    MAX_WINDOW_SAMPLES, RecordingReader, SAMPLE_RATE_HZ, TranscribeError, Transcriber,
};
use seamone_core::TranscriptSegment;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    fs::File,
    io::{self, BufReader, Read, Seek},
    ops::Range,
    path::Path,
    time::Instant,
};

pub(crate) struct Recording {
    pub(crate) wav_sha256: String,
    pub(crate) input_samples: usize,
    pub(crate) chunks: Vec<Chunk>,
    pub(crate) decoded_ms: Vec<Vec<[u64; 2]>>,
    pub(crate) decoder_called: Vec<bool>,
    pub(crate) timing: Timing,
}

#[derive(Serialize)]
pub(crate) struct Timing {
    vad_ns: u64,
    transcription_ns: u64,
}

#[derive(Serialize)]
pub(crate) struct Chunk {
    start: usize,
    end: usize,
    segments: Vec<Line>,
}

#[derive(Serialize)]
struct Line {
    start: usize,
    end: usize,
    text: String,
}

fn failed(message: impl Into<String>) -> TranscribeError {
    TranscribeError::Failed(message.into())
}

fn read_pcm(
    wave: &mut WavReader<impl Read + Seek>,
    range: Range<usize>,
) -> std::result::Result<Vec<f32>, TranscribeError> {
    if range.is_empty() || range.end > wave.duration() as usize || range.len() > MAX_WINDOW_SAMPLES
    {
        return Err(failed("invalid recording read"));
    }
    let start = u32::try_from(range.start).map_err(|e| failed(e.to_string()))?;
    wave.seek(start).map_err(|e| failed(e.to_string()))?;
    let pcm = wave
        .samples::<i16>()
        .take(range.len())
        .map(|v| v.map(|x| f32::from(x) / 32_768.0))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|e| failed(e.to_string()))?;
    if pcm.len() != range.len() {
        return Err(failed("truncated recording"));
    }
    Ok(pcm)
}

type Decode =
    dyn FnMut(&[f32]) -> std::result::Result<Option<Vec<TranscriptSegment>>, TranscribeError>;

struct WindowProbe {
    decode: Box<Decode>,
    decoded_ms: Vec<Option<Vec<[u64; 2]>>>,
}

impl WindowProbe {
    fn load(engine: &Engine<'_>) -> Result<Self> {
        let decode: Box<Decode> = match engine {
            Engine::Fake => {
                let mut engine = seamone_asr::FakeTranscriber::new();
                Box::new(move |audio| engine.transcribe(audio, Some("ko")).map(Some))
            }
            #[cfg(feature = "bench-whisper")]
            Engine::WhisperSmall(path, threads) => {
                let engine = seamone_asr::WhisperTranscriber::load_for_benchmark(path, *threads)?;
                Box::new(move |audio| engine.benchmark_window(audio))
            }
            #[cfg(not(feature = "bench-whisper"))]
            Engine::WhisperSmall(_, _) => return Err("enable the bench-whisper feature".into()),
        };
        Ok(Self {
            decode,
            decoded_ms: Vec::new(),
        })
    }
}

impl Transcriber for WindowProbe {
    fn transcribe(
        &mut self,
        audio: &[f32],
        language: Option<&str>,
    ) -> std::result::Result<Vec<TranscriptSegment>, TranscribeError> {
        if language != Some("ko") {
            return Err(TranscribeError::InvalidInput("expected Korean".into()));
        }
        let lines = (self.decode)(audio)?;
        self.decoded_ms.push(lines.as_ref().map(|output| {
            output
                .iter()
                .map(|line| [line.start_ms, line.end_ms])
                .collect()
        }));
        Ok(lines.unwrap_or_default())
    }
}

impl Chunk {
    fn append(
        &mut self,
        span: &Range<usize>,
        segment: TranscriptSegment,
    ) -> std::result::Result<(), TranscribeError> {
        let position = |ms: u64| {
            usize::try_from(ms)
                .ok()
                .and_then(|t| t.checked_mul(SAMPLE_RATE_HZ as usize / 1000))
                .and_then(|offset| span.start.checked_add(offset))
                .ok_or_else(|| failed("invalid timestamp"))
        };
        let start = position(segment.start_ms)?;
        let end = position(segment.end_ms)?.min(span.end);
        if start < self.start || end > self.end || start >= end {
            return Err(failed("transcript outside the current input window"));
        }
        self.segments.push(Line {
            start,
            end,
            text: segment.text,
        });
        Ok(())
    }
}

fn transcribe(
    engine: &mut dyn Transcriber,
    samples: usize,
    spans: &[Range<usize>],
    read: &mut RecordingReader<'_>,
) -> Result<Vec<Chunk>> {
    validate_spans(spans, samples)?;
    let chunks = RefCell::new(Vec::new());
    for span in spans {
        let mut cursor = 0;
        engine.transcribe_recording(
            span.len(),
            Some("ko"),
            &mut |range| {
                if range.start != cursor || range.is_empty() || range.end > span.len() {
                    return Err(failed("unexpected read order within a speech span"));
                }
                let start = span.start + range.start;
                let end = span.start + range.end;
                let pcm = read(start..end)?;
                chunks.borrow_mut().push(Chunk {
                    start,
                    end,
                    segments: Vec::new(),
                });
                cursor = range.end;
                Ok(pcm)
            },
            &mut |segment| {
                chunks
                    .borrow_mut()
                    .last_mut()
                    .ok_or_else(|| failed("transcript before first read"))?
                    .append(span, segment)
            },
        )?;
        if cursor != span.len() {
            return Err(failed("incomplete speech span").into());
        }
    }
    Ok(chunks.into_inner())
}

fn elapsed_ns(start: Instant, end: Instant) -> Result<u64> {
    let elapsed = end
        .checked_duration_since(start)
        .filter(|duration| !duration.is_zero())
        .ok_or("invalid recording benchmark duration")?;
    Ok(elapsed.as_nanos().try_into()?)
}

fn measure(
    engine: &mut dyn Transcriber,
    samples: usize,
    read: &mut RecordingReader<'_>,
    detector: Option<&mut Detector>,
    mut now: impl FnMut() -> Instant,
) -> Result<(Vec<Chunk>, Timing)> {
    let start = now();
    let (spans, selected_at, vad_ns) = if let Some(detect) = detector {
        let spans = detect(samples, read)?;
        let end = now();
        (spans, end, elapsed_ns(start, end)?)
    } else {
        (std::iter::once(0..samples).collect(), start, 0)
    };
    let chunks = transcribe(engine, samples, &spans, read)?;
    let transcription_ns = if spans.is_empty() {
        0
    } else {
        elapsed_ns(selected_at, now())?
    };
    let timing = Timing {
        vad_ns,
        transcription_ns,
    };
    Ok((chunks, timing))
}

pub(crate) fn run(
    engine: &Engine<'_>,
    detection: Detection<'_>,
    audio: &Path,
) -> Result<Recording> {
    let mut file = File::open(audio)?;
    let modified = file.metadata()?.modified()?;
    let mut digest = Sha256::new();
    io::copy(&mut file, &mut digest)?;
    file.rewind()?;
    let mut wave = WavReader::new(BufReader::new(file))?;
    validate_format(wave.spec())?;
    let input_samples = wave.duration() as usize;
    if input_samples == 0 {
        return Err("empty recording".into());
    }
    let mut read = |range| read_pcm(&mut wave, range);
    let mut detector = detection.load()?;
    let mut transcriber = WindowProbe::load(engine)?;
    let (chunks, timing) = measure(
        &mut transcriber,
        input_samples,
        &mut read,
        detector.as_deref_mut(),
        Instant::now,
    )?;
    if wave.into_inner().get_ref().metadata()?.modified()? != modified {
        return Err("recording changed during evaluation".into());
    }
    let (decoder_called, decoded_ms) = transcriber
        .decoded_ms
        .into_iter()
        .map(|times| (times.is_some(), times.unwrap_or_default()))
        .unzip();
    Ok(Recording {
        wav_sha256: format!("{:x}", digest.finalize()),
        input_samples,
        chunks,
        decoded_ms,
        decoder_called,
        timing,
    })
}

#[cfg(test)]
mod tests;
