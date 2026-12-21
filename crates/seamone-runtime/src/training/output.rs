//! Adapt the frozen Whisper decoder to the device's round check.
use seamone_asr::{OutputAdapter, SMALL_SHA256};
use seamone_client::{LocalUpdate, ModelKey};
use sha2::{Digest, Sha256};

pub(super) fn encode(adapter: &OutputAdapter) -> Result<Vec<u8>, String> {
    checked(adapter)?;
    Ok(adapter.encode())
}

pub(crate) fn checked(adapter: &OutputAdapter) -> Result<LocalUpdate<'_>, String> {
    let mut base = [0; 32];
    let invalid = "기준 모델의 SHA-256 값이 올바르지 않습니다.";
    if SMALL_SHA256.len() != 2 * base.len() {
        return Err(invalid.into());
    }
    for (byte, pair) in base
        .iter_mut()
        .zip(SMALL_SHA256.as_bytes().as_chunks::<2>().0)
    {
        let digits = std::str::from_utf8(pair).map_err(|_| invalid)?;
        *byte = u8::from_str_radix(digits, 16).map_err(|_| invalid)?;
    }
    let key = ModelKey {
        base,
        adapter_layout: Sha256::digest(OutputAdapter::LAYOUT_TAG).into(),
    };
    LocalUpdate::check(
        key,
        OutputAdapter::COEFFICIENT_COUNT,
        adapter.coefficients(),
    )
    .map_err(|_| "학습한 어댑터의 크기나 값이 잘못됐습니다.".into())
}
