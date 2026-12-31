#![cfg(all(feature = "speech-analysis", not(target_arch = "wasm32")))]

use seamone_asr::speech::{Detector, SpeakerEncoder};
use sherpa_onnx::Wave;
use std::{env, path::Path};

#[test]
#[ignore = "requires pinned model files and a public 16 kHz mono speech clip"]
fn public_speech_and_padded_silence_on_cpu() {
    let mut vad = Detector::load(Path::new(&env::var("SEAMONE_VAD").unwrap())).unwrap();
    assert!(SpeakerEncoder::load(Path::new(&env::var("SEAMONE_VAD").unwrap())).is_err());
    let speaker = SpeakerEncoder::load(Path::new(&env::var("SEAMONE_CAMPLUS").unwrap())).unwrap();
    let clip = Wave::read(&env::var("SEAMONE_SPEECH_WAV").unwrap()).unwrap();
    assert_eq!(clip.sample_rate(), 16_000);
    let quiet = vec![0.0; 48_000];
    assert_eq!(
        vad.ranges(&quiet).unwrap(),
        [] as [std::ops::Range<usize>; 0]
    );
    let padded = [quiet.as_slice(), clip.samples(), &quiet].concat();
    let ranges = vad.ranges(&padded).unwrap();
    assert_ne!(ranges, [] as [std::ops::Range<usize>; 0]);
    assert!(
        ranges
            .iter()
            .all(|s| s.start >= 32_000 && s.end <= padded.len() - 32_000)
    );
    assert!(ranges.windows(2).all(|w| w[0].end < w[1].start));
    let mut meeting = vec![0.0; 18 * 16_000];
    meeting.extend_from_slice(clip.samples());
    meeting.extend_from_slice(&quiet);
    let later = vad.ranges(&meeting).unwrap();
    assert!(later.iter().any(|span| span.start < 20 * 16_000));
    assert!(later.iter().any(|span| span.end > 20 * 16_000));
    assert!(
        later
            .iter()
            .all(|span| span.start >= 17 * 16_000 && span.end <= meeting.len() - 32_000)
    );
    assert!(later.windows(2).all(|w| w[0].end < w[1].start));
    let embedding = speaker.encode(clip.samples()).unwrap();
    let repeated = speaker.encode(clip.samples()).unwrap();
    assert!(embedding.reference_distance(&[repeated]).unwrap() < 0.0001);
    assert!(speaker.encode(&quiet).is_err());
    assert!(speaker.encode(&vec![0.25; 8_000]).is_err());
    let start = ranges[0].start;
    let half_second = &padded[start..start + 8_000];
    assert!(speaker.encode(&half_second[..7_999]).is_err());
    speaker.encode(half_second).unwrap();
    assert_eq!(
        vad.ranges(&quiet).unwrap(),
        [] as [std::ops::Range<usize>; 0]
    );
}
