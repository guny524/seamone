use super::{AudioLibrary, MAX_RECORDING_SAMPLES, check_spec};
use hound::WavReader;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
};

const BLOCK_BYTES: u64 = 1024 * 1024;
const SOURCE_CHANGED: &str = "보관함의 음성 파일이 원본과 다릅니다.";

pub(crate) type VerifiedRecording = WavReader<BufReader<VerifiedReader>>;

pub(crate) struct PreparedSource {
    file: File,
    samples: u64,
    expected_hash: String,
}

impl PreparedSource {
    pub(crate) fn open(
        library: &AudioLibrary,
        id: &str,
        samples: u64,
        expected_hash: String,
    ) -> Result<Self, String> {
        let file = File::open(library.existing_path(id)?).map_err(|e| e.to_string())?;
        Ok(Self {
            file,
            samples,
            expected_hash,
        })
    }

    pub(crate) fn verify(self) -> Result<VerifiedRecording, String> {
        let verified = VerifiedReader::admit(self.file, &self.expected_hash)?;
        let reader = WavReader::new(BufReader::new(verified)).map_err(|e| e.to_string())?;
        check_spec(reader.spec())?;
        if u64::from(reader.duration()) != self.samples || self.samples > MAX_RECORDING_SAMPLES {
            return Err("녹음 길이가 바뀌었습니다.".into());
        }
        Ok(reader)
    }
}

pub(crate) struct VerifiedReader {
    file: File,
    length: u64,
    position: u64,
    hashes: Vec<[u8; 32]>,
    block: Vec<u8>,
    loaded: Option<u64>,
}

fn block_len(remaining: u64) -> io::Result<usize> {
    usize::try_from(remaining.min(BLOCK_BYTES)).map_err(io::Error::other)
}

impl VerifiedReader {
    fn admit(mut file: File, expected: &str) -> Result<Self, String> {
        let length = file.metadata().map_err(|e| e.to_string())?.len();
        // RIFF uses a 32-bit size for the file contents after the 8-byte prefix.
        if length > u64::from(u32::MAX) + 8 {
            return Err(SOURCE_CHANGED.into());
        }
        let mut hashes = Vec::new();
        let mut block = vec![0; block_len(length).map_err(|e| e.to_string())?];
        let mut full = Sha256::new();
        let mut remaining = length;
        while remaining > 0 {
            let count = block_len(remaining).map_err(|e| e.to_string())?;
            file.read_exact(&mut block[..count])
                .map_err(|e| e.to_string())?;
            let bytes = &block[..count];
            full.update(bytes);
            hashes.push(Sha256::digest(bytes).into());
            remaining -= u64::try_from(count).map_err(|e| e.to_string())?;
        }
        if format!("{:x}", full.finalize()) != expected {
            return Err(SOURCE_CHANGED.into());
        }
        Ok(Self {
            file,
            length,
            position: 0,
            hashes,
            block,
            loaded: None,
        })
    }

    fn load(&mut self, index: u64) -> io::Result<()> {
        if self.loaded == Some(index) {
            return Ok(());
        }
        self.loaded = None;
        let start = index * BLOCK_BYTES;
        let count = block_len(self.length - start)?;
        let expected = self.hashes[usize::try_from(index).map_err(io::Error::other)?];
        self.file.seek(SeekFrom::Start(start))?;
        self.file.read_exact(&mut self.block[..count])?;
        let actual: [u8; 32] = Sha256::digest(&self.block[..count]).into();
        if actual != expected {
            return Err(io::Error::new(io::ErrorKind::InvalidData, SOURCE_CHANGED));
        }
        self.loaded = Some(index);
        Ok(())
    }
}

impl Read for VerifiedReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.position >= self.length {
            return Ok(0);
        }
        let index = self.position / BLOCK_BYTES;
        self.load(index)?;
        let offset = usize::try_from(self.position % BLOCK_BYTES).map_err(io::Error::other)?;
        let remaining = block_len(self.length - index * BLOCK_BYTES)? - offset;
        let count = output.len().min(remaining);
        output[..count].copy_from_slice(&self.block[offset..offset + count]);
        self.position += u64::try_from(count).map_err(io::Error::other)?;
        Ok(count)
    }
}

impl Seek for VerifiedReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let position = match from {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::Current(offset) => self.position.checked_add_signed(offset),
            SeekFrom::End(offset) => self.length.checked_add_signed(offset),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid WAV seek"))?;
        self.position = position;
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn verified_reader_crosses_blocks_and_never_exposes_a_failed_reload() {
        let mut file = tempfile::tempfile().unwrap();
        let block = usize::try_from(BLOCK_BYTES).unwrap();
        let mut bytes = vec![7; block * 2 + 3];
        bytes[block..block * 2].fill(19);
        bytes[block * 2..].fill(31);
        file.write_all(&bytes).unwrap();
        file.rewind().unwrap();
        let mut writer = file.try_clone().unwrap();
        let expected = format!("{:x}", Sha256::digest(&bytes));
        let mut reader = VerifiedReader::admit(file, &expected).unwrap();

        reader.seek(SeekFrom::Start(BLOCK_BYTES - 2)).unwrap();
        let mut pair = [0; 4];
        reader.read_exact(&mut pair).unwrap();
        assert_eq!(pair, [7, 7, 19, 19]);
        reader.seek(SeekFrom::End(-3)).unwrap();
        let mut tail = [0; 3];
        reader.read_exact(&mut tail).unwrap();
        assert_eq!(tail, [31; 3]);
        assert_eq!(reader.read(&mut pair).unwrap(), 0);
        assert!(reader.seek(SeekFrom::End(-i64::MAX)).is_err());

        writer.seek(SeekFrom::Start(BLOCK_BYTES)).unwrap();
        writer.write_all(&[99]).unwrap();
        reader.seek(SeekFrom::Start(BLOCK_BYTES)).unwrap();
        let mut sample = [0];
        assert_eq!(
            reader.read(&mut sample).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            reader.read(&mut sample).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(sample, [0]);

        writer.seek(SeekFrom::Start(BLOCK_BYTES)).unwrap();
        writer.write_all(&[19]).unwrap();
        reader.read_exact(&mut sample).unwrap();
        assert_eq!(sample, [19]);
    }
}
