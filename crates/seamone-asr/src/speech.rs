//! Recording-local CPU speech detection and speaker comparison for 16 kHz mono audio.
use crate::{TranscribeError, check_input};
use sha2::{Digest, Sha256};
use sherpa_onnx::{
    SileroVadModelConfig, SpeakerEmbeddingExtractor, SpeakerEmbeddingExtractorConfig,
    VadModelConfig, VoiceActivityDetector,
};
use std::{
    fs::File,
    io::{self, Read},
    ops::Range,
    path::Path,
};

pub const VAD_FILE: &str = "silero_vad.onnx";
const VAD_HASH: &str = include_str!("../silero-v5.1.2.sha256");
const SPEAKER_EXPORTS: &[&str] = &[
    "aa3cfc16963a10586a9393f5035d6d6b57e98d358b347f80c2a30bf4f00ceba2",
    "53cab20ba8f2eb2f6e2d89ecc18e88ef3222169b61b4419cbc13666744a4574b",
];
const RATE: usize = 16_000;
const BLOCK: usize = 20 * RATE;
const CONTEXT: usize = RATE;

pub(crate) fn verify_model(path: &Path, expected: &[&str]) -> Result<(), TranscribeError> {
    verify_model_unless(path, expected, || false).map(|_| ())
}

/// Returns `false` without a verdict when `interrupted` holds between two blocks.
pub(crate) fn verify_model_unless(
    path: &Path,
    expected: &[&str],
    interrupted: impl Fn() -> bool,
) -> Result<bool, TranscribeError> {
    let unavailable = |e: io::Error| TranscribeError::ModelUnavailable(e.to_string());
    let mut file = File::open(path).map_err(unavailable)?;
    let mut hash = Sha256::new();
    loop {
        if interrupted() {
            return Ok(false);
        }
        if io::copy(&mut file.by_ref().take(65_536), &mut hash).map_err(unavailable)? == 0 {
            break;
        }
    }
    if !expected.contains(&format!("{:x}", hash.finalize()).as_str()) {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("모델");
        return Err(TranscribeError::ModelUnavailable(format!(
            "{name} 파일의 SHA-256이 일치하지 않습니다."
        )));
    }
    Ok(true)
}

fn model_path(path: &Path, digests: &[&str]) -> Result<String, TranscribeError> {
    verify_model(path, digests)?;
    path.to_str()
        .filter(|s| !s.contains('\0'))
        .map(str::to_owned)
        .ok_or_else(|| TranscribeError::ModelUnavailable("모델 경로를 읽을 수 없습니다".into()))
}

pub struct Detector(VoiceActivityDetector);

impl Detector {
    /// # Errors
    /// Returns an error if the pinned Silero v5.1.2 ONNX model cannot be opened.
    pub fn load(path: &Path) -> Result<Self, TranscribeError> {
        let config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: Some(model_path(path, &[VAD_HASH.trim()])?),
                threshold: 0.5,
                min_speech_duration: 0.064,
                min_silence_duration: 0.5,
                window_size: 512,
                max_speech_duration: 24.0,
            },
            sample_rate: 16_000,
            num_threads: 1,
            provider: Some("cpu".into()),
            ..VadModelConfig::default()
        };
        VoiceActivityDetector::create(&config, 25.0)
            .map(Self)
            .ok_or_else(|| TranscribeError::ModelUnavailable("Silero VAD 초기화 실패".into()))
    }

    /// Returns disjoint half-open ranges on the original recording clock.
    /// # Errors
    /// Returns an error for invalid PCM or invalid native segment offsets.
    pub fn ranges(&mut self, audio: &[f32]) -> Result<Vec<Range<usize>>, TranscribeError> {
        self.ranges_from(audio.len(), |range| Ok(&audio[range]))
    }

    /// Reads a long evaluation recording with the same bounded context as desktop inference.
    /// # Errors
    /// Returns a read error, invalid PCM or invalid native segment offsets.
    #[cfg(feature = "bench-vad")]
    pub fn benchmark_ranges(
        &mut self,
        samples: usize,
        read: &mut crate::RecordingReader<'_>,
    ) -> Result<Vec<Range<usize>>, TranscribeError> {
        self.ranges_from(samples, read)
    }

    pub(crate) fn ranges_from<Buffer: AsRef<[f32]>>(
        &mut self,
        samples: usize,
        read: impl FnMut(Range<usize>) -> Result<Buffer, TranscribeError>,
    ) -> Result<Vec<Range<usize>>, TranscribeError> {
        ranges_in_blocks(samples, read, |audio| self.speech_in(audio))
    }

    /// Speech ranges relative to the start of one bounded block.
    fn speech_in(&mut self, audio: &[f32]) -> Result<Vec<Range<usize>>, TranscribeError> {
        self.0.reset();
        for frame in audio.chunks(512) {
            self.0.accept_waveform(frame);
        }
        self.0.flush();
        let mut found = Vec::new();
        while let Some(segment) = self.0.front() {
            let start = usize::try_from(segment.start())
                .map_err(|e| TranscribeError::Failed(e.to_string()))?;
            found.push(start..start.saturating_add(segment.samples().len()));
            self.0.pop();
        }
        Ok(found)
    }
}

/// Detects speech in 20-second blocks with a second of context on either side, then places the
/// padded ranges on the recording clock.
fn ranges_in_blocks<Buffer: AsRef<[f32]>>(
    samples: usize,
    mut read: impl FnMut(Range<usize>) -> Result<Buffer, TranscribeError>,
    mut detect: impl FnMut(&[f32]) -> Result<Vec<Range<usize>>, TranscribeError>,
) -> Result<Vec<Range<usize>>, TranscribeError> {
    if samples == 0 {
        return Err(TranscribeError::InvalidInput("음성이 비어 있다".into()));
    }
    let mut ranges = Vec::new();
    for left in (0..samples).step_by(BLOCK) {
        let right = left.saturating_add(BLOCK).min(samples);
        let origin = left.saturating_sub(CONTEXT);
        let limit = right.saturating_add(CONTEXT).min(samples);
        let buffer = read(origin..limit)?;
        let audio = buffer.as_ref();
        if audio.len() != limit - origin {
            return Err(TranscribeError::Failed(
                "녹음의 길이가 바뀌었습니다.".into(),
            ));
        }
        check_input(audio, None)?;
        if audio.iter().any(|x| x.abs() > 1.0) {
            return Err(TranscribeError::InvalidInput(
                "16 kHz mono 정규화 PCM이 필요합니다".into(),
            ));
        }
        for speech in detect(audio)? {
            if speech.end > audio.len() {
                return Err(TranscribeError::Failed(
                    "VAD 구간이 입력 범위를 벗어났습니다".into(),
                ));
            }
            let from = (origin + speech.start).saturating_sub(4_800);
            let to = (origin + speech.end).saturating_add(1_920).min(samples);
            if from < to {
                ranges.push((from / 16 * 16)..to);
            }
        }
    }
    Ok(merge_ranges(ranges))
}

fn merge_ranges(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_unstable_by_key(|range| range.start);
    ranges.dedup_by(|later, earlier| {
        if later.start > earlier.end {
            return false;
        }
        earlier.end = earlier.end.max(later.end);
        true
    });
    ranges
}

fn validate_speaker_input(audio: &[f32]) -> Result<(), TranscribeError> {
    check_input(audio, None)?;
    if audio.len() < RATE / 2 {
        return Err(TranscribeError::InvalidInput(
            "16 kHz mono 음성 0.5초 이상이 필요합니다".into(),
        ));
    }
    if audio.len() > i32::MAX as usize {
        return Err(TranscribeError::InvalidInput(format!(
            "화자 비교는 표본을 최대 {}개까지 처리합니다",
            i32::MAX
        )));
    }
    if audio.iter().any(|x| x.abs() > 1.0) {
        return Err(TranscribeError::InvalidInput(
            "음성 표본의 진폭은 -1부터 1 사이여야 합니다".into(),
        ));
    }
    if !audio.windows(2).any(|pair| (pair[0] - pair[1]).abs() > 0.0) {
        return Err(TranscribeError::InvalidInput(
            "모든 표본 값이 같아 화자를 비교할 수 없습니다".into(),
        ));
    }
    Ok(())
}

pub struct SpeakerEncoder(SpeakerEmbeddingExtractor);

impl SpeakerEncoder {
    /// # Errors
    /// Returns an error for missing, incompatible or unreadable CAM++ weights.
    pub fn load(path: &Path) -> Result<Self, TranscribeError> {
        let config = SpeakerEmbeddingExtractorConfig {
            model: Some(model_path(path, SPEAKER_EXPORTS)?),
            num_threads: 1,
            provider: Some("cpu".into()),
            ..SpeakerEmbeddingExtractorConfig::default()
        };
        SpeakerEmbeddingExtractor::create(&config)
            .filter(|extractor| extractor.dim() == 192)
            .map(Self)
            .ok_or_else(|| TranscribeError::ModelUnavailable("CAM++ 초기화 실패".into()))
    }

    /// # Errors
    /// Requires at least 500 ms of nonconstant mono audio, with finite PCM samples
    /// in [-1, 1] and a sample count that fits in i32. Rejects an invalid speaker vector.
    pub fn encode(&self, audio: &[f32]) -> Result<VoiceEmbedding, TranscribeError> {
        validate_speaker_input(audio)?;
        let invalid = || TranscribeError::Failed("화자 벡터를 계산할 수 없습니다".into());
        let stream = self.0.create_stream().ok_or_else(invalid)?;
        stream.accept_waveform(16_000, audio);
        stream.input_finished();
        if !self.0.is_ready(&stream) {
            return Err(invalid());
        }
        let encoded = self.0.compute(&stream).ok_or_else(invalid)?;
        let norm = encoded
            .iter()
            .map(|v| f64::from(*v).powi(2))
            .sum::<f64>()
            .sqrt();
        if encoded.len() != 192 || !norm.is_finite() || norm <= f64::EPSILON {
            return Err(invalid());
        }
        Ok(VoiceEmbedding(
            encoded.iter().map(|x| f64::from(*x) / norm).collect(),
        ))
    }
}

pub struct VoiceEmbedding(Vec<f64>);

impl VoiceEmbedding {
    /// Mean of the three smallest cosine distances to reference clips from one speaker.
    #[must_use]
    pub fn reference_distance(&self, references: &[Self]) -> Option<f64> {
        let mut distances: Vec<_> = references
            .iter()
            .map(|r| {
                let cosine: f64 = self.0.iter().zip(&r.0).map(|(a, b)| a * b).sum();
                1.0 - cosine.clamp(-1.0, 1.0)
            })
            .collect();
        distances.sort_by(f64::total_cmp);
        let nearest = &distances[..distances.len().min(3)];
        let count = u32::try_from(nearest.len()).ok()?;
        (count > 0).then(|| nearest.iter().sum::<f64>() / f64::from(count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_hash_covers_every_block_and_stops_between_blocks_without_a_verdict() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/speech-tests");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("{}.bin", std::process::id()));
        let mut weights: Vec<u8> = (0..=u8::MAX).cycle().take(3 * 65_536 + 7).collect();
        let digest = format!("{:x}", Sha256::digest(&weights));
        std::fs::write(&path, &weights).unwrap();
        let complete = verify_model(&path, &[&digest]);
        let checks = std::cell::Cell::new(0);
        let stopped = verify_model_unless(&path, &["another digest"], || {
            checks.set(checks.get() + 1);
            checks.get() == 3
        });
        *weights.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &weights).unwrap();
        let damaged = verify_model(&path, &[&digest]);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(complete, Ok(()));
        assert_eq!(stopped, Ok(false));
        assert_eq!(checks.get(), 3);
        assert!(matches!(damaged, Err(TranscribeError::ModelUnavailable(_))));
    }

    #[test]
    fn context_can_recover_earlier_speech_and_bridge_multiple_spans() {
        let detected = vec![
            640..800,
            320..480,
            1000..1200,
            160..352,
            224..256,
            320..480,
            480..640,
        ];
        assert_eq!(merge_ranges(detected), [160..800, 1000..1200]);
    }

    fn nonzero_runs(audio: &[f32]) -> Vec<Range<usize>> {
        let mut at = 0;
        audio
            .chunk_by(|a, b| (a.abs() > 0.0) == (b.abs() > 0.0))
            .filter_map(|run| {
                let start = at;
                at += run.len();
                (run[0].abs() > 0.0).then_some(start..at)
            })
            .collect()
    }

    fn detected(samples: usize, speech: &[Range<usize>]) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let mut audio = vec![0.0; samples];
        for range in speech {
            audio[range.clone()].fill(1.0 / 32_768.0);
        }
        let mut reads = Vec::new();
        let ranges = ranges_in_blocks(
            samples,
            |range| {
                reads.push(range.clone());
                Ok(&audio[range])
            },
            |block| Ok(nonzero_runs(block)),
        )
        .unwrap();
        (ranges, reads)
    }

    #[test]
    fn quiet_speech_across_a_block_boundary_is_one_range_on_the_recording_clock() {
        let quiet = BLOCK - 4_000..BLOCK + 4_000;
        let samples = 2 * BLOCK + 1;
        let (ranges, reads) = detected(samples, std::slice::from_ref(&quiet));
        let padded = quiet.start - 4_800..quiet.end + 1_920;
        assert_eq!(ranges, [padded]);
        assert_eq!(
            reads,
            [
                0..BLOCK + CONTEXT,
                BLOCK - CONTEXT..samples,
                2 * BLOCK - CONTEXT..samples
            ]
        );
        let whole = 0..samples;
        assert_eq!(detected(samples, std::slice::from_ref(&whole)).0, [whole]);
    }

    #[test]
    fn short_speech_at_either_end_stays_inside_the_recording_and_silence_has_no_range() {
        let samples = BLOCK + 17;
        let last = samples - 1..samples;
        let (ranges, _) = detected(samples, &[0..1, 40_001..40_002, last]);
        assert_eq!(
            ranges,
            [
                0..1_921,
                35_200..41_922,
                (samples - 1 - 4_800) / 16 * 16..samples
            ]
        );
        assert_eq!(detected(samples, &[]).0, [] as [Range<usize>; 0]);
        let one = 0..1;
        assert_eq!(detected(1, std::slice::from_ref(&one)).0, [one]);
    }

    #[test]
    fn a_changed_recording_or_invalid_block_never_reaches_the_detector() {
        let scan = |samples, part: &[f32]| {
            ranges_in_blocks(
                samples,
                |_| Ok(part.to_vec()),
                |_| -> Result<Vec<Range<usize>>, TranscribeError> { unreachable!() },
            )
        };
        assert!(matches!(
            scan(0, &[]),
            Err(TranscribeError::InvalidInput(_))
        ));
        assert!(matches!(
            scan(3, &[0.0; 2]),
            Err(TranscribeError::Failed(_))
        ));
        for invalid in [f32::NAN, 1.01, -1.01] {
            assert!(matches!(
                scan(2, &[0.0, invalid]),
                Err(TranscribeError::InvalidInput(_))
            ));
        }
        let outside = ranges_in_blocks(2, |_| Ok([0.1; 2]), |_| Ok(vec![0..1, 1..3]));
        assert!(
            matches!(outside, Err(TranscribeError::Failed(message)) if message.contains("범위"))
        );
        let failed = TranscribeError::Failed("읽기 실패".into());
        assert_eq!(
            ranges_in_blocks(
                2,
                |_| Err::<Vec<f32>, _>(failed.clone()),
                |_| Ok(Vec::new())
            ),
            Err(failed)
        );
    }

    #[test]
    fn speaker_input_rejects_constant_pcm_without_a_loudness_threshold() {
        let mut input = vec![0.0; RATE / 2];
        assert!(validate_speaker_input(&input).is_err());
        input.fill(0.25);
        assert!(validate_speaker_input(&input).is_err());
        input[0] += 1.0 / 32_768.0;
        assert!(validate_speaker_input(&input).is_ok());
        assert!(validate_speaker_input(&input[..input.len() - 1]).is_err());
        input[0] = -1.0;
        input[1] = 1.0;
        assert!(validate_speaker_input(&input).is_ok());
        input[0] = -1.1;
        assert!(matches!(
            validate_speaker_input(&input),
            Err(TranscribeError::InvalidInput(message)) if message.contains("진폭")
        ));
    }

    #[test]
    fn a_distant_reference_does_not_overrule_the_three_nearest() {
        let same = || VoiceEmbedding(vec![1.0, 0.0]);
        let references = [VoiceEmbedding(vec![-1.0, 0.0]), same(), same(), same()];
        assert_eq!(same().reference_distance(&[]), None);
        assert_eq!(same().reference_distance(&references), Some(0.0));
        assert_eq!(same().reference_distance(&references[..1]), Some(2.0));
    }
}
