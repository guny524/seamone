mod benchmark;
mod wav;

use benchmark::{corpus, measure, peak_rss_bytes};
use seamone_asr::{FakeTranscriber, TranscribeError, Transcriber};
use serde_json::json;
use std::{env, error::Error, num::NonZeroU8, ops::Range, path::Path, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const VAD_DESCRIPTION: &str = "Silero VAD 5.1.2 CPU, 1 thread";

enum Engine<'a> {
    Fake,
    WhisperSmall(&'a Path, NonZeroU8),
}

impl<'a> Engine<'a> {
    fn parse(name: &str, device: &str, threads: &str, model: &'a Path) -> Result<Self> {
        if device != "cpu" {
            return Err("only DEVICE=cpu is supported".into());
        }
        let threads = threads.parse::<NonZeroU8>()?;
        let supplied = !model.as_os_str().is_empty();
        match name {
            "fake" if !supplied && threads.get() == 1 => Ok(Self::Fake),
            "fake" => Err("ENGINE=fake requires THREADS=1 and no MODEL".into()),
            "whisper-small" if supplied => Ok(Self::WhisperSmall(model, threads)),
            "whisper-small" => Err("set MODEL to the pinned ggml-small.bin".into()),
            _ => Err("choose ENGINE=fake or ENGINE=whisper-small".into()),
        }
    }

    fn load(&self) -> Result<Box<dyn Transcriber>> {
        match self {
            Self::Fake => Ok(Box::new(FakeTranscriber::new())),
            Self::WhisperSmall(path, threads) => load_whisper(path, *threads),
        }
    }
}

#[cfg(feature = "bench-whisper")]
fn load_whisper(path: &Path, threads: NonZeroU8) -> Result<Box<dyn Transcriber>> {
    Ok(Box::new(
        seamone_asr::WhisperTranscriber::load_for_benchmark(path, threads)?,
    ))
}

#[cfg(not(feature = "bench-whisper"))]
fn load_whisper(_: &Path, _: NonZeroU8) -> Result<Box<dyn Transcriber>> {
    Err("enable the bench-whisper feature".into())
}

type Selector = dyn FnMut(&[f32]) -> std::result::Result<Vec<Range<usize>>, TranscribeError>;

fn selector(path: &Path) -> Result<Box<Selector>> {
    if path.as_os_str().is_empty() {
        return Ok(Box::new(|pcm| Ok(std::iter::once(0..pcm.len()).collect())));
    }
    #[cfg(feature = "bench-vad")]
    {
        let mut detector = seamone_asr::speech::Detector::load(path)?;
        Ok(Box::new(move |pcm| detector.ranges(pcm)))
    }
    #[cfg(not(feature = "bench-vad"))]
    Err("enable the bench-vad feature".into())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let [flag, vad, audio, labels] = args.as_slice()
        && flag == "--compare-gain"
    {
        let report =
            benchmark::regions::gain::run(Path::new(vad), Path::new(audio), Path::new(labels))?;
        println!("{report}");
        return Ok(());
    }
    let [name, device, threads, model, vad, source, options @ ..] = args.as_slice() else {
        return Err("expected ENGINE DEVICE THREADS MODEL VAD followed by AUDIO_DIR, WAV --regions LABELS, WAV --boundaries, WAV --boundaries-union or WAV --boundaries-union-8s".into());
    };
    let name = name.to_str().ok_or("invalid engine name")?;
    let threads = threads.to_str().ok_or("invalid thread count")?;
    let engine = Engine::parse(
        name,
        device.to_str().ok_or("invalid device")?,
        threads,
        Path::new(model),
    )?;
    let (threads, backend) = match engine {
        Engine::Fake => (1, None),
        Engine::WhisperSmall(_, threads) => (threads.get(), Some("whisper-rs 0.16.0")),
    };
    let mock = backend.is_none();
    let mut report = json!({
        "engine": name,
        "backend": backend,
        "is_mock": mock,
        "model": (!mock).then_some(seamone_asr::MODEL_PROVENANCE),
        "model_sha256": (!mock).then_some(seamone_asr::SMALL_SHA256),
        "device": "cpu",
        "os": env::consts::OS,
        "arch": env::consts::ARCH,
        "threads": threads,
        "vad": (!vad.is_empty()).then_some(VAD_DESCRIPTION),
        "sample_rate_hz": seamone_asr::SAMPLE_RATE_HZ,
    });
    match options {
        [] => {
            let corpus = corpus::load(Path::new(source))?;
            let mut transcriber = engine.load()?;
            let mut select = selector(Path::new(vad))?;
            let result = measure(&corpus, &mut *transcriber, &mut *select, Instant::now)?;
            report["peak_rss_bytes"] = json!(peak_rss_bytes());
            report["dataset"] = json!("google/fleurs ko_kr test");
            report["revision"] = json!(corpus::REVISION);
            report["corpus_sha256"] = json!(corpus::INPUT_SHA256);
            report["language"] = json!("ko");
            report["measurement"] = json!(result);
        }
        [flag] => {
            let detection = benchmark::boundaries::Detection::parse(flag, Path::new(vad))?;
            let recording = benchmark::boundaries::run(&engine, detection, Path::new(source))?;
            report["vad"] = json!(detection.description());
            report["language"] = json!("ko");
            report["wav_sha256"] = json!(recording.wav_sha256);
            report["input_samples"] = json!(recording.input_samples);
            report["timing"] = serde_json::to_value(recording.timing)?;
            report["chunks"] = serde_json::to_value(recording.chunks)?;
            report["decoded_ms"] = serde_json::to_value(recording.decoded_ms)?;
            report["decoder_called"] = serde_json::to_value(recording.decoder_called)?;
        }
        [flag, labels] if flag == "--regions" => {
            report["comparison"] = benchmark::regions::run(
                &engine,
                Path::new(vad),
                Path::new(source),
                Path::new(labels),
            )?;
        }
        _ => return Err("unexpected benchmark options".into()),
    }
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Engine, selector};
    use std::path::Path;

    #[test]
    fn rejects_unavailable_devices_and_mislabelled_models() {
        let empty = Path::new("");
        let model = Path::new("ggml-small.bin");
        for (name, device, threads, path) in [
            ("fake", "metal", "1", empty),
            ("fake", "cpu", "2", empty),
            ("fake", "cpu", "1", model),
            ("whisper-small", "cpu", "4", empty),
            ("whisper-small", "cpu", "0", model),
            ("whisper-small", "cpu", "256", model),
            ("unknown", "cpu", "1", empty),
        ] {
            assert!(Engine::parse(name, device, threads, path).is_err());
        }
        assert!(matches!(
            Engine::parse("fake", "cpu", "1", empty),
            Ok(Engine::Fake)
        ));
        assert!(matches!(Engine::parse("whisper-small", "cpu", "4", model),
            Ok(Engine::WhisperSmall(path, threads)) if path == model && threads.get() == 4));
    }

    #[test]
    fn explicit_models_must_load_and_pass_verification() {
        let invalid = tempfile::NamedTempFile::new().unwrap();
        let engine = Engine::parse("whisper-small", "cpu", "4", invalid.path()).unwrap();
        assert!(engine.load().is_err());
        assert!(selector(invalid.path()).is_err());
        let mut full = selector(Path::new("")).unwrap();
        assert_eq!(
            full(&[0.2; 16]).unwrap(),
            std::iter::once(0..16).collect::<Vec<_>>()
        );
    }
}
