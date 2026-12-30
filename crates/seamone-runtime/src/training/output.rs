//! Adapt the frozen Whisper decoder to the device's round check.
use crate::store::Store;
use seamone_asr::{OutputAdapter, SMALL_SHA256};
use seamone_client::{LocalUpdate, ModelKey};
use sha2::{Digest, Sha256};

/// The setting that names the shared adapter installed on this device.
const INSTALLED_VERSION: &str = "adapter_version";

/// The version that a round must add this device's change to. A device that never
/// installed a shared adapter runs version 0, the base model alone.
pub(crate) fn installed_version(store: &Store) -> Result<u64, String> {
    store
        .setting(INSTALLED_VERSION)?
        .map_or(Ok(0), |version| version.parse())
        .map_err(|_| "설치된 어댑터의 버전이 잘못됐습니다.".into())
}

pub(super) fn encode(adapter: &OutputAdapter, installed: u64) -> Result<Vec<u8>, String> {
    checked(adapter, installed)?;
    Ok(adapter.encode())
}

/// Check a local change and name the installed version it belongs to.
pub(crate) fn checked(adapter: &OutputAdapter, installed: u64) -> Result<LocalUpdate<'_>, String> {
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
        adapter_version: installed,
    };
    LocalUpdate::check(
        key,
        OutputAdapter::COEFFICIENT_COUNT,
        adapter.coefficients(),
    )
    .map_err(|_| "학습한 어댑터의 크기나 값이 잘못됐습니다.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store_tests::Fixture;

    #[test]
    fn a_change_belongs_to_the_version_that_the_device_has_installed() {
        let fixture = Fixture::new();
        let mut bytes = OutputAdapter::LAYOUT_TAG.to_vec();
        bytes.extend_from_slice(SMALL_SHA256.as_bytes());
        bytes.resize(OutputAdapter::ENCODED_LEN, 0);
        let adapter = OutputAdapter::decode(&bytes).unwrap();
        let labeled = || {
            let installed = installed_version(&fixture.store())?;
            checked(&adapter, installed).map(|update| update.model().adapter_version)
        };
        assert_eq!(labeled(), Ok(0));
        for version in [7, u64::MAX] {
            let store = fixture.store();
            store
                .set_setting(INSTALLED_VERSION, &version.to_string())
                .unwrap();
            drop(store);
            assert_eq!(labeled(), Ok(version));
        }
        for damaged in ["", "-1", "7.0", "18446744073709551616"] {
            fixture
                .store()
                .set_setting(INSTALLED_VERSION, damaged)
                .unwrap();
            assert!(labeled().is_err(), "{damaged}");
        }
    }
}
