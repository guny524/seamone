//! The samples used by the optimizer must come from the same byte stream as the digest.
use crate::audio::{AudioLibrary, canonical_spec};
use seamone_core::review::EligibleExample;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufReader, Read},
};

struct VerifiedInput<'a> {
    file: BufReader<File>,
    digest: Sha256,
    interrupted: &'a dyn Fn() -> bool,
}

impl Read for VerifiedInput<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if (self.interrupted)() {
            return Err(io::Error::other("전경 작업에 양보합니다."));
        }
        let count = self.file.read(buf)?;
        self.digest.update(&buf[..count]);
        Ok(count)
    }
}

pub(super) fn read(
    library: &AudioLibrary,
    example: &EligibleExample,
    expected: &str,
    interrupted: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    let segment = example.segment();
    let file =
        File::open(library.existing_path(&segment.recording_id)?).map_err(|e| e.to_string())?;
    let input = VerifiedInput {
        file: BufReader::new(file),
        digest: Sha256::new(),
        interrupted,
    };
    let wav = hound::WavReader::new(input).map_err(|e| e.to_string())?;
    let range = segment.range;
    range
        .validate(u64::from(wav.duration()))
        .map_err(|e| e.to_string())?;
    if wav.spec() != canonical_spec() {
        return Err("보관한 음성 형식이 바뀌었습니다.".into());
    }
    let mut input = wav.into_inner();
    let mut skip = input.by_ref().take(range.start * 2);
    io::copy(&mut skip, &mut io::sink()).map_err(|e| e.to_string())?;
    let size = usize::try_from((range.end - range.start) * 2).map_err(|e| e.to_string())?;
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    io::copy(&mut input, &mut io::sink()).map_err(|e| e.to_string())?;
    if format!("{:x}", input.digest.finalize()) != expected {
        return Err("검수한 원본과 학습 음성이 다릅니다.".into());
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.0)
        .collect())
}
