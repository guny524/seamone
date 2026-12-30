mod wav;

use hound::WavReader;
use seamone_asr::{
    TranscribeError,
    speech::{Detector, SpeakerEncoder, VoiceEmbedding},
};
use std::{env, error::Error, fmt::Write, ops::Range, path::Path};

fn read_clip(path: &str) -> Result<Vec<f32>, Box<dyn Error>> {
    wav::read_samples(WavReader::open(path)?)
}

fn read_reference(model: &SpeakerEncoder, path: &str) -> Result<VoiceEmbedding, Box<dyn Error>> {
    Ok(model.encode(&read_clip(path)?)?)
}

fn span_report(
    samples: &[f32],
    spans: &[Range<usize>],
    compare: impl Fn(&[f32]) -> Result<f64, TranscribeError>,
) -> Result<String, Box<dyn Error>> {
    let mut report = format!("spans={}\n", spans.len());
    for span in spans {
        let clip = samples.get(span.clone()).ok_or("invalid speech range")?;
        write!(
            report,
            "start_sample={} end_sample={} ",
            span.start, span.end
        )?;
        match compare(clip) {
            Ok(distance) => writeln!(report, "cosine_distance={distance:.6}")?,
            Err(TranscribeError::InvalidInput(_)) => writeln!(report, "status=unavailable")?,
            Err(error) => {
                return Err(
                    format!("원본 샘플 {}..{} 비교 실패 ({error})", span.start, span.end).into(),
                );
            }
        }
    }
    Ok(report)
}

fn main() -> Result<(), Box<dyn Error>> {
    let paths: Vec<_> = env::args().skip(1).collect();
    let (vad, args) = match paths.as_slice() {
        [flag, vad, args @ ..] if flag == "--by-span" => (Some(vad), args),
        args => (None, args),
    };
    let [model, query, first, rest @ ..] = args else {
        return Err("usage: compare_voices [--by-span SILERO] MODEL QUERY.wav REFERENCE.wav [REFERENCE.wav ...]".into());
    };
    let encoder = SpeakerEncoder::load(Path::new(model))?;
    let samples = read_clip(query)
        .map_err(|error| format!("비교 대상 음성을 처리할 수 없습니다 ({error})"))?;
    let references = std::iter::once(first)
        .chain(rest)
        .enumerate()
        .map(|(index, path)| {
            read_reference(&encoder, path).map_err(|error| {
                format!("{}번째 참조 음성을 처리할 수 없습니다 ({error})", index + 1)
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let compare = |clip: &[f32]| {
        encoder
            .encode(clip)?
            .reference_distance(&references)
            .ok_or_else(|| TranscribeError::Failed("참조 음성이 없습니다".into()))
    };
    if let Some(vad) = vad {
        let spans = Detector::load(Path::new(vad))?.ranges(&samples)?;
        let report = span_report(&samples, &spans, compare)?;
        print!("{report}");
    } else {
        let distance = compare(&samples)
            .map_err(|error| format!("비교 대상 음성을 처리할 수 없습니다 ({error})"))?;
        println!("cosine_distance={distance:.6}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_unscored_spans_and_original_sample_offsets() {
        let samples = [0.0, 0.25, 0.5, 0.0, 0.75, 0.0, 0.125, 1.0];
        let report = span_report(&samples, &[1..3, 4..5, 6..8], |clip| {
            if clip.len() < 2 {
                return Err(TranscribeError::InvalidInput("too short".into()));
            }
            Ok(clip.iter().copied().map(f64::from).sum())
        })
        .unwrap();
        assert_eq!(
            report,
            "spans=3\n\
             start_sample=1 end_sample=3 cosine_distance=0.750000\n\
             start_sample=4 end_sample=5 status=unavailable\n\
             start_sample=6 end_sample=8 cosine_distance=1.125000\n"
        );
    }

    #[test]
    fn silence_never_calls_the_encoder_and_engine_failures_are_not_skips() {
        let empty = span_report(&[0.0; 16], &[], |_| unreachable!()).unwrap();
        assert_eq!(empty, "spans=0\n");
        let spans = [0..1, 2..4];
        let error = span_report(&[0.5; 4], &spans, |clip| {
            if clip.len() == 1 {
                Ok(0.0)
            } else {
                Err(TranscribeError::Failed("encoder".into()))
            }
        })
        .unwrap_err();
        assert!(error.to_string().contains("encoder"));
        assert!(error.to_string().contains("2..4"));
        assert!(span_report(&[0.5; 3], &spans, |_| Ok(0.0)).is_err());
    }
}
