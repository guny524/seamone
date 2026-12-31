use crate::{Result, wav::read_samples};
use hound::WavReader;
use seamone_asr::SAMPLE_RATE_HZ;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub(crate) const REVISION: &str = "70bb2e84b976b7e960aa89f1c648e09c59f894dd";
pub(crate) const INPUT_SHA256: &str =
    "59c8733dbfc8d2587ba6d2c5e1ad4c73a44e312c658d6fc395b48aac4ce937f2";
const CLIPS: usize = 10;

fn names(manifest: &Value) -> Result<Vec<&str>> {
    let set = &manifest["sets"]["fleurs_ko"];
    if set["source"] != "google/fleurs"
        || set["split"] != "test"
        || set["language"] != "ko"
        || set["revision"] != REVISION
    {
        return Err("unexpected FLEURS source, split, language or revision".into());
    }
    let ids = set["ids"]
        .as_array()
        .and_then(|ids| ids.get(..CLIPS))
        .ok_or("missing FLEURS ids")?;
    ids.iter()
        .map(|id| {
            let name = id.as_str().ok_or("invalid FLEURS id")?;
            if !name
                .strip_suffix(".wav")
                .is_some_and(|stem| !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()))
            {
                return Err("expected a numeric FLEURS WAV filename".into());
            }
            Ok(name)
        })
        .collect()
}

fn checked_clips(dir: &Path, names: &[&str], expected: &str) -> Result<Vec<Vec<f32>>> {
    let mut hash = Sha256::new();
    let mut clips = Vec::with_capacity(names.len());
    for name in names {
        let reader =
            WavReader::open(dir.join(name)).map_err(|e| format!("cannot open {name}: {e}"))?;
        if !(1..=30 * SAMPLE_RATE_HZ).contains(&reader.duration()) {
            return Err(format!("invalid FLEURS clip length for {name}").into());
        }
        let clip = read_samples(reader)?;
        hash.update(name.as_bytes());
        hash.update(u64::try_from(clip.len())?.to_le_bytes());
        for sample in &clip {
            hash.update(sample.to_le_bytes());
        }
        clips.push(clip);
    }
    if format!("{:x}", hash.finalize()) != expected {
        return Err("FLEURS audio or order differs from the pinned sample".into());
    }
    Ok(clips)
}

pub(crate) fn load(dir: &Path) -> Result<Vec<Vec<f32>>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let manifest = serde_json::from_slice(&fs::read(root.join("model_eval/data/eval_ids.json"))?)?;
    checked_clips(dir, &names(&manifest)?, INPUT_SHA256)
}

#[cfg(test)]
mod tests {
    use super::{CLIPS, REVISION, checked_clips, names};
    use hound::{SampleFormat, WavSpec, WavWriter};
    use serde_json::json;
    use std::path::Path;

    const DIGEST: &str = "2f6d9c46f053e7b393df63edc7d64783ef2c8aff6165b76ed44ab93c870dd6fd";

    fn write_clip(path: &Path, rate: u32, samples: &[i16]) {
        let mut writer = WavWriter::create(
            path,
            WavSpec {
                channels: 1,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
            },
        )
        .unwrap();
        for &value in samples {
            writer.write_sample(value).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn checks_input_identity_even_when_duration_matches() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("1.wav");
        let read = || checked_clips(dir.path(), &["1.wav"], DIGEST);
        assert!(read().is_err());
        write_clip(&path, 16_000, &[i16::MIN, 0, 16_384]);
        assert_eq!(read().unwrap(), [vec![-1.0, 0.0, 0.5]]);
        write_clip(&path, 16_000, &[i16::MIN, 1, 16_384]);
        assert!(read().unwrap_err().to_string().contains("differs"));
        write_clip(&path, 8_000, &[i16::MIN, 0, 16_384]);
        assert!(read().unwrap_err().to_string().contains("16 kHz"));
        write_clip(&path, 16_000, &[]);
        assert!(read().unwrap_err().to_string().contains("length"));
    }

    #[test]
    fn pins_the_first_ten_test_clips_in_manifest_order() {
        let ids = (1..=CLIPS + 1)
            .map(|i| format!("{i}.wav"))
            .collect::<Vec<_>>();
        let mut manifest = json!({"sets": {"fleurs_ko": {
            "language":"ko", "split":"test", "source":"google/fleurs", "revision":REVISION, "ids":ids
        }}});
        assert_eq!(names(&manifest).unwrap(), &ids[..CLIPS]);
        manifest["sets"]["fleurs_ko"]["split"] = json!("train");
        assert!(names(&manifest).is_err());
        manifest["sets"]["fleurs_ko"]["split"] = json!("test");
        manifest["sets"]["fleurs_ko"]["ids"][0] = json!("../1.wav");
        assert!(names(&manifest).is_err());
        manifest["sets"]["fleurs_ko"]["ids"] = json!(&ids[..CLIPS - 1]);
        assert!(names(&manifest).is_err());
    }
}
