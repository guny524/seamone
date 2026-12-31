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

/// The identity of a shared adapter version that runs on the frozen decoder.
fn model_key(adapter_version: u64) -> Result<ModelKey, String> {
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
    Ok(ModelKey {
        base,
        adapter_layout: Sha256::digest(OutputAdapter::LAYOUT_TAG).into(),
        adapter_version,
    })
}

/// A local change and the installed version it was trained from. Both are in one
/// file, and its name covers both, so a change never moves to another version.
pub(crate) struct Trained {
    adapter: OutputAdapter,
    version: u64,
}

impl Trained {
    /// Byte length of a stored change: the adapter, then its version.
    #[cfg(test)]
    pub(crate) const ENCODED_LEN: usize = OutputAdapter::ENCODED_LEN + size_of::<u64>();

    /// `version` is the one that was installed when training started.
    pub(crate) fn new(adapter: OutputAdapter, version: u64) -> Result<Self, String> {
        let trained = Self { adapter, version };
        trained.update()?;
        Ok(trained)
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut bytes = self.adapter.encode();
        bytes.extend_from_slice(&self.version.to_le_bytes());
        bytes
    }

    /// Check the change under the version it was trained from.
    fn update(&self) -> Result<LocalUpdate<'_>, String> {
        LocalUpdate::check(
            model_key(self.version)?,
            OutputAdapter::COEFFICIENT_COUNT,
            self.adapter.coefficients(),
        )
        .map_err(|_| "학습한 어댑터의 크기나 값이 잘못됐습니다.".into())
    }
}

/// Reads a stored change back for a round.
#[cfg(test)]
impl Trained {
    /// A file without a version is refused, because the version cannot be guessed.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (adapter, version) = bytes
            .split_last_chunk()
            .ok_or("학습 결과에 기준 버전이 없습니다.")?;
        Self::new(
            OutputAdapter::decode(adapter)?,
            u64::from_le_bytes(*version),
        )
    }

    pub(crate) const fn adapter(&self) -> &OutputAdapter {
        &self.adapter
    }

    /// The change for a round of the version it was trained from, which must still be
    /// the installed one.
    pub(crate) fn current(&self, store: &Store) -> Result<LocalUpdate<'_>, String> {
        if installed_version(store)? == self.version {
            self.update()
        } else {
            Err("학습한 뒤 설치된 어댑터의 버전이 바뀌었습니다.".into())
        }
    }
}

/// The adapter that a round must start from to match this device now.
#[cfg(test)]
pub(crate) fn installed_model(store: &Store) -> Result<ModelKey, String> {
    model_key(installed_version(store)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        playback_evidence::mutate_after_playback,
        store_tests::Fixture,
        training::{Foreground, run_candidate},
    };
    use seamone_core::review::{Action, Request, Verdict};
    use std::sync::Mutex;

    fn adapter() -> OutputAdapter {
        let mut bytes = OutputAdapter::LAYOUT_TAG.to_vec();
        bytes.extend_from_slice(SMALL_SHA256.as_bytes());
        bytes.resize(OutputAdapter::ENCODED_LEN, 0);
        OutputAdapter::decode(&bytes).unwrap()
    }

    fn install(store: &Store, version: &str) {
        store.set_setting(INSTALLED_VERSION, version).unwrap();
    }

    #[test]
    fn a_change_belongs_to_the_version_that_the_device_has_installed() {
        let fixture = Fixture::new();
        let labeled = || {
            let store = fixture.store();
            let stored = Trained::new(adapter(), installed_version(&store)?)?.encode();
            let trained = Trained::decode(&stored)?;
            let model = trained.current(&store)?.model();
            assert_eq!(model, installed_model(&store)?);
            Ok::<_, String>(model.adapter_version)
        };
        assert_eq!(labeled(), Ok(0));
        for version in [7, u64::MAX] {
            install(&fixture.store(), &version.to_string());
            assert_eq!(labeled(), Ok(version));
        }
        for damaged in ["", "-1", "7.0", "18446744073709551616"] {
            install(&fixture.store(), damaged);
            assert!(labeled().is_err(), "{damaged}");
        }
    }

    #[test]
    fn a_stored_change_keeps_the_version_it_was_trained_from() {
        let fixture = Fixture::new();
        let store = fixture.store();
        let stored = Trained::new(adapter(), 7).unwrap().encode();
        assert_eq!(stored.len(), Trained::ENCODED_LEN);
        let trained = Trained::decode(&stored).unwrap();
        assert_eq!(trained.update().unwrap().model().adapter_version, 7);
        for other in ["0", "6", "8"] {
            install(&store, other);
            assert!(trained.current(&store).is_err(), "{other}");
        }
        install(&store, "7");
        assert!(trained.current(&store).is_ok());

        for damaged in [&adapter().encode()[..], &stored[1..], &stored[..7], &[]] {
            assert!(Trained::decode(damaged).is_err());
        }
    }

    #[test]
    fn a_version_installed_during_training_does_not_take_over_the_result() {
        let fixture = Fixture::new();
        let (mut store, segment) = fixture.transcribed();
        let request = Request {
            event_id: "confirm".into(),
            segment_id: segment.id,
            expected_revision: segment.revision,
            action: Action::Judge {
                verdict: Verdict::Yes,
            },
        };
        let saved = mutate_after_playback(&mut store, &request).unwrap();
        let started_from = installed_version(&store).unwrap();
        let store = Mutex::new(store);
        let trained = run_candidate(&store, &Foreground::default(), |_, _, _| {
            install(&fixture.store(), "7");
            Trained::new(adapter(), started_from).map(|trained| Some(trained.encode()))
        });
        assert_eq!(trained, Ok(true));
        drop(store);

        let store = fixture.store();
        let example = store.eligible(&saved.id, saved.revision).unwrap();
        let stored = store.candidate(&example).unwrap().unwrap();
        let trained = Trained::decode(&stored).unwrap();
        assert_eq!(trained.update().unwrap().model().adapter_version, 0);
        assert_eq!(installed_version(&store), Ok(7));
        assert!(trained.current(&store).is_err());
    }
}
