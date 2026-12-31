//! Frozen Whisper output W with a rank-four update B(PW). P is shared across devices.
//! The decoder exposes z = Wh, so the fixed factor can be evaluated as Pz without
//! materializing W or storing hidden states. Only B receives a gradient.
use super::WhisperTranscriber;
use crate::{SMALL_SHA256, check_input};
use seamone_core::review::EligibleExample;

const RANK: usize = 4;
const VOCAB: usize = 51_865;
const LAYOUT: &[u8] = b"seamone/whisper-small/output-paired-v1/r4/f32le/";

/// A single verified example's local update, never an active model.
pub struct OutputAdapter {
    rows: Vec<[f32; RANK]>,
}

impl OutputAdapter {
    /// Identifies the fixed projection, shape, coefficient order and encoding.
    pub const LAYOUT_TAG: &'static [u8] = LAYOUT;
    pub const COEFFICIENT_COUNT: usize = VOCAB * RANK;

    /// The trainable factor in the order used by the local file.
    #[must_use]
    pub fn coefficients(&self) -> &[f32] {
        self.rows.as_flattened()
    }

    /// Byte length of this layout, including the layout tag and frozen model identity.
    pub const ENCODED_LEN: usize =
        LAYOUT.len() + SMALL_SHA256.len() + Self::COEFFICIENT_COUNT * size_of::<f32>();

    /// Serialize the frozen model identity, projection layout and trainable factor.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::ENCODED_LEN);
        bytes.extend_from_slice(LAYOUT);
        bytes.extend_from_slice(SMALL_SHA256.as_bytes());
        for value in self.rows.iter().flatten() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    /// Reload a local output projection update.
    /// # Errors
    /// Rejects an unknown layout or base, wrong dimensions and non-finite coefficients.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let data = bytes
            .strip_prefix(LAYOUT)
            .and_then(|data| data.strip_prefix(SMALL_SHA256.as_bytes()))
            .filter(|data| data.len() == Self::COEFFICIENT_COUNT * size_of::<f32>())
            .ok_or("어댑터 형식이나 기준 모델이 다릅니다.")?;
        let mut rows = vec![[0.0; RANK]; VOCAB];
        for (value, bytes) in rows.iter_mut().flatten().zip(data.as_chunks::<4>().0) {
            *value = f32::from_le_bytes(*bytes);
            if !value.is_finite() {
                return Err("유한하지 않은 가중치입니다.".into());
            }
        }
        Ok(Self { rows })
    }

    /// Apply the rank-four correction to one frozen decoder output.
    /// # Errors
    /// Rejects mismatched vocabulary sizes and invalid logits.
    pub fn corrected(&self, logits: &[f32]) -> Result<Vec<f32>, String> {
        let x = project(logits)?;
        let result: Vec<_> = logits
            .iter()
            .zip(&self.rows)
            .map(|(logit, row)| {
                logit
                    + row
                        .iter()
                        .zip(x)
                        .map(|(b, feature)| b * feature)
                        .sum::<f32>()
            })
            .collect();
        if !result.iter().all(|value| value.is_finite()) {
            return Err("어댑터 적용 결과가 유한하지 않습니다.".into());
        }
        Ok(result)
    }
}

fn project(logits: &[f32]) -> Result<[f32; RANK], String> {
    if logits.len() != VOCAB || !logits.iter().all(|value| value.is_finite()) {
        return Err("Whisper small의 출력 크기나 값이 잘못됐습니다.".into());
    }
    Ok(std::array::from_fn(|column| {
        let mut sum = 0.0;
        for index in 0..128 {
            let offset = (column * 128 + index) * 96;
            sum += logits[offset] - logits[offset + 47];
        }
        sum / 16.0
    }))
}

struct Gradient {
    rows: Vec<[f32; RANK]>,
    energy: f32,
}

impl Gradient {
    fn zero() -> Self {
        Self {
            rows: vec![[0.0; RANK]; VOCAB],
            energy: 0.0,
        }
    }

    fn observe(&mut self, logits: &[f32], target: usize) -> Result<(), String> {
        let features = project(logits)?;
        if target >= VOCAB {
            return Err("어휘에 없는 전사 토큰입니다.".into());
        }
        self.energy += features.iter().map(|x| x * x).sum::<f32>();
        let peak = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let total: f32 = logits.iter().map(|logit| (logit - peak).exp()).sum();
        for (token, (row, logit)) in self.rows.iter_mut().zip(logits).enumerate() {
            let error = (logit - peak).exp() / total - f32::from(token == target);
            for (entry, x) in row.iter_mut().zip(features) {
                *entry += error * x;
            }
        }
        Ok(())
    }

    fn step(mut self) -> Result<OutputAdapter, String> {
        if !self.energy.is_finite() || self.energy <= 0.0 {
            return Err("어댑터 학습에 쓸 수 있는 특징이 없습니다.".into());
        }
        let mut changed = false;
        for value in self.rows.iter_mut().flatten() {
            *value /= -self.energy.max(1.0);
            if !value.is_finite() {
                return Err("어댑터 변경량이 유한하지 않습니다.".into());
            }
            changed |= *value != 0.0;
        }
        if !changed {
            return Err("어댑터 변경량이 없습니다.".into());
        }
        Ok(OutputAdapter { rows: self.rows })
    }
}

impl WhisperTranscriber {
    /// Train B once from a complete confirmed segment by teacher forcing on the CPU,
    /// prompting the decoder with the language of its recording.
    /// A foreground interruption discards this example before the next decoder step.
    /// Returns no update on interruption or when the entire verified pair cannot fit.
    /// # Errors
    /// Rejects a mismatched source and failed decoder or optimizer steps.
    pub fn fit_output_adapter(
        &self,
        example: &EligibleExample,
        audio: &[f32],
        interrupted: impl Fn() -> bool,
    ) -> Result<Option<OutputAdapter>, String> {
        let language = example.language().code();
        check_input(audio, Some(language)).map_err(|e| e.to_string())?;
        let segment = example.segment();
        if audio.len() > 30 * 16_000 || segment.text.contains('\0') {
            return Ok(None);
        }
        if u64::try_from(audio.len()).ok() != segment.range.end.checked_sub(segment.range.start)
            || audio.iter().any(|v| v.abs() > 1.0)
        {
            return Err("확인한 구간 전체가 인코더 입력 범위에 들어와야 합니다.".into());
        }
        let context = &self.context;
        let language = whisper_rs::get_lang_id(language).ok_or("지원하지 않는 언어입니다.")?;
        let prompt = [
            context.token_sot(),
            context.token_lang(language),
            context.token_transcribe(),
            context.token_not(),
        ];
        let text = format!(" {}", segment.text.trim());
        let mut labels = context
            .tokenize(&text, text.len())
            .map_err(|e| e.to_string())?;
        let capacity = usize::try_from(context.n_text_ctx()).map_err(|e| e.to_string())?;
        if labels.is_empty()
            || labels.len() + prompt.len() > capacity
            || labels.iter().any(|&id| id < 0 || id >= context.token_eot())
        {
            return Ok(None);
        }
        labels.push(context.token_eot());
        if interrupted() {
            return Ok(None);
        }
        let mut state = context.create_state().map_err(|e| e.to_string())?;
        state.pcm_to_mel(audio, 1).map_err(|e| e.to_string())?;
        if interrupted() {
            return Ok(None);
        }
        state.encode(0, 1).map_err(|e| e.to_string())?;
        let mut gradient = Gradient::zero();
        let inputs = prompt.into_iter().chain(labels.iter().copied());
        for (position, token) in inputs.take(prompt.len() + labels.len() - 1).enumerate() {
            if interrupted() {
                return Ok(None);
            }
            state
                .decode(&[token], position, 1)
                .map_err(|e| e.to_string())?;
            if position + 1 >= prompt.len() {
                let target = labels[position + 1 - prompt.len()];
                gradient.observe(
                    state.get_logits().map_err(|e| e.to_string())?,
                    usize::try_from(target).map_err(|e| e.to_string())?,
                )?;
            }
        }
        gradient.step().map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_target_gains_probability_after_reload_and_the_base_stays_frozen() {
        let mut logits = vec![0.0; VOCAB];
        logits[0] = 1.0;
        let original = logits.clone();
        let mut gradient = Gradient::zero();
        gradient.observe(&logits, 21).unwrap();
        let trained = gradient.step().unwrap();
        let saved = trained.encode();
        assert_eq!(saved.len(), OutputAdapter::ENCODED_LEN);
        let restored = OutputAdapter::decode(&saved).unwrap();
        let output = restored.corrected(&logits).unwrap();
        assert_eq!(trained.corrected(&logits).unwrap(), output);
        assert_eq!(logits, original);
        let probability = |z: &[f32]| z[21].exp() / z.iter().map(|x| x.exp()).sum::<f32>();
        assert!(probability(&output) > probability(&logits));
    }

    #[test]
    fn bad_gradients_and_corrupt_candidates_cannot_be_used() {
        let mut logits = vec![0.0; VOCAB];
        let mut gradient = Gradient::zero();
        assert!(gradient.observe(&logits, VOCAB).is_err());
        assert!(gradient.observe(&logits[1..], 1).is_err());
        logits[0] = f32::NAN;
        assert!(gradient.observe(&logits, 1).is_err());
        assert!(gradient.step().is_err());
        let mut bytes = OutputAdapter {
            rows: vec![[0.0; RANK]; VOCAB],
        }
        .encode();
        assert!(OutputAdapter::decode(&bytes[1..]).is_err());
        bytes[LAYOUT.len()] ^= 1;
        assert!(OutputAdapter::decode(&bytes).is_err());
        bytes[LAYOUT.len()] ^= 1;
        let start = bytes.len() - 4;
        bytes[start..].copy_from_slice(&f32::INFINITY.to_le_bytes());
        assert!(OutputAdapter::decode(&bytes).is_err());
    }
}
