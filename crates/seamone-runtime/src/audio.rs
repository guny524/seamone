//! App-owned canonical PCM, with exact bounded range reads for the review player.
use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use seamone_core::{capture::MAX_WAV_SAMPLES, review::SampleRange};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufWriter, Cursor, Read, Seek},
    path::{Path, PathBuf},
};

pub const MAX_RECORDING_SAMPLES: u64 = MAX_WAV_SAMPLES as u64;
pub const WINDOW_CLOSED: &str = "창이 닫혀 음성을 저장하지 않았습니다.";

pub fn copy_while_active(
    mut input: impl Read,
    output: &mut impl std::io::Write,
    active: &dyn Fn() -> bool,
) -> std::io::Result<()> {
    const BLOCK_BYTES: u64 = 1024 * 1024;
    while active() {
        if std::io::copy(&mut input.by_ref().take(BLOCK_BYTES), output)? < BLOCK_BYTES {
            return Ok(());
        }
    }
    Err(std::io::Error::other(WINDOW_CLOSED))
}

#[derive(Clone)]
pub struct AudioLibrary {
    root: PathBuf,
}

impl AudioLibrary {
    pub fn new(root: &Path) -> Result<Self, String> {
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        Ok(Self {
            root: root.canonicalize().map_err(|e| e.to_string())?,
        })
    }

    pub fn path(&self, id: &str) -> Result<PathBuf, String> {
        uuid::Uuid::parse_str(id).map_err(|_| "녹음 ID가 잘못됐습니다.".to_owned())?;
        Ok(self.root.join(format!("{id}.wav")))
    }

    pub fn existing_path(&self, id: &str) -> Result<PathBuf, String> {
        let path = self.path(id)?;
        let canonical = path
            .canonicalize()
            .map_err(|_| "앱의 녹음 원본이 없습니다.".to_owned())?;
        if canonical != path || !canonical.is_file() {
            return Err("앱의 녹음 원본 경로가 바뀌었습니다.".into());
        }
        Ok(canonical)
    }

    pub fn scratch_file(&self) -> Result<File, String> {
        tempfile::tempfile_in(&self.root)
            .map_err(|e| format!("음성 임시 파일을 만들지 못했습니다. {e}"))
    }

    pub fn open_source(&self, source: &Path) -> Result<File, String> {
        let source = source
            .canonicalize()
            .map_err(|e| format!("선택한 음성 파일을 열지 못했습니다. {e}"))?;
        if source.starts_with(&self.root) || !source.is_file() {
            return Err("앱의 보관 폴더 밖에 있는 일반 음성 파일을 고르세요.".into());
        }
        File::open(source).map_err(|e| format!("선택한 음성 파일을 열지 못했습니다. {e}"))
    }

    /// Puts the audio in the library and returns its SHA-256.
    pub fn publish(
        &self,
        id: &str,
        audio: &mut StagedAudio,
        active: &dyn Fn() -> bool,
    ) -> Result<String, String> {
        audio.file.rewind().map_err(|e| e.to_string())?;
        self.write_recording(id, active, |file| {
            copy_while_active(&mut audio.file, file, active)
        })
    }

    /// The recording's own path only ever holds a complete file, and a file already there stays.
    fn write_recording(
        &self,
        id: &str,
        active: &dyn Fn() -> bool,
        write: impl FnOnce(&mut File) -> std::io::Result<()>,
    ) -> Result<String, String> {
        let path = self.path(id)?;
        let mut staged = tempfile::Builder::new()
            .suffix(".wav")
            .tempfile_in(&self.root)
            .map_err(|e| e.to_string())?;
        write(staged.as_file_mut()).map_err(|e| e.to_string())?;
        staged.as_file().sync_all().map_err(|e| e.to_string())?;
        let sha256 = digest_while_active(staged.path(), active)?;
        staged
            .persist_noclobber(&path)
            .map_err(|e| e.error.to_string())?;
        Ok(sha256)
    }

    /// Takes over a file that an earlier save left without a recording, if it holds this audio.
    #[cfg(any(
        test,
        feature = "test-support",
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ))]
    pub fn adopt(&self, id: &str, audio: &mut StagedAudio) -> Result<String, String> {
        let sha256 = audio.sha256()?;
        if !self.matches(id, &sha256) {
            return Err("이전 전송의 음성 파일이 현재 묶음과 다릅니다.".into());
        }
        Ok(sha256)
    }

    pub fn matches(&self, id: &str, expected: &str) -> bool {
        self.existing_path(id)
            .and_then(|p| digest(&p))
            .is_ok_and(|actual| actual == expected)
    }

    pub fn open_recording(&self, id: &str, total: u64) -> Result<CanonicalReader, String> {
        let reader = WavReader::open(self.existing_path(id)?).map_err(|e| e.to_string())?;
        check_spec(reader.spec())?;
        if u64::from(reader.duration()) != total || total > MAX_RECORDING_SAMPLES {
            return Err("녹음 길이가 바뀌었습니다.".into());
        }
        Ok(reader)
    }

    pub fn range_wav(&self, id: &str, range: SampleRange, total: u64) -> Result<Vec<u8>, String> {
        range.validate(total).map_err(|e| e.to_string())?;
        let mut reader = self.open_recording(id, total)?;
        reader
            .seek(u32::try_from(range.start).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let mut cursor = Cursor::new(Vec::new());
        let mut writer =
            WavWriter::new(&mut cursor, canonical_spec()).map_err(|e| e.to_string())?;

        for _ in range.start..range.end {
            let value = reader
                .samples::<i16>()
                .next()
                .ok_or("녹음이 중간에서 잘렸습니다.")?
                .map_err(|e| e.to_string())?;
            writer.write_sample(value).map_err(|e| e.to_string())?;
        }
        writer.finalize().map_err(|e| e.to_string())?;
        Ok(cursor.into_inner())
    }
}

pub type CanonicalReader = WavReader<std::io::BufReader<File>>;

#[cfg(any(
    test,
    feature = "test-support",
    all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    )
))]
pub(crate) mod transcription_source;

#[cfg(any(
    test,
    feature = "test-support",
    all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    )
))]
pub(super) mod transcription {
    use super::transcription_source::VerifiedRecording;
    use seamone_asr::{MAX_WINDOW_SAMPLES, TranscribeError, Transcriber};
    use seamone_core::{
        TranscriptSegment,
        speech::{Language, LanguageChoice},
    };
    use std::ops::Range;

    pub(crate) fn check_size(segments: usize, bytes: usize) -> Result<(), String> {
        if segments > 10_000 || bytes > seamone_core::review::MAX_RECORDING_TEXT_BYTES {
            return Err("전사문 크기가 허용 범위를 넘었습니다. 한 녹음에 10,000조각과 2 MiB까지 저장할 수 있습니다. 원본 음성은 보관함에 남아 있습니다.".into());
        }
        Ok(())
    }

    pub(crate) fn check_segment(
        segment: &TranscriptSegment,
        previous_start: u64,
    ) -> Result<(), String> {
        if segment.text.len() > seamone_core::review::MAX_TEXT_BYTES
            || segment.start_ms > segment.end_ms
            || segment.start_ms < previous_start
        {
            return Err("받아쓰기 엔진이 잘못된 조각을 돌려줬습니다.".into());
        }
        Ok(())
    }

    pub(crate) fn transcribe(
        mut reader: VerifiedRecording,
        engine: &mut dyn Transcriber,
        choice: &LanguageChoice,
        mut completed: impl FnMut(&str),
    ) -> Result<(Vec<TranscriptSegment>, Option<Language>), String> {
        let samples = reader.duration() as usize;
        let language = match choice {
            LanguageChoice::Fixed(language) => language.clone(),
            LanguageChoice::Auto => {
                let detected = engine
                    .detect_language(samples, &mut |range| read(&mut reader, range))
                    .map_err(|e| e.to_string())?;
                let Some(code) = detected else {
                    return Ok((Vec::new(), None));
                };
                Language::parse(&code).map_err(|e| e.to_string())?
            }
        };
        let mut segments: Vec<TranscriptSegment> = Vec::new();
        let mut bytes = 0_usize;
        engine
            .transcribe_recording(
                samples,
                Some(language.code()),
                &mut |range| read(&mut reader, range),
                &mut |segment| {
                    bytes = bytes.saturating_add(segment.text.len());
                    check_size(segments.len() + 1, bytes).map_err(TranscribeError::Failed)?;
                    let previous_start = segments.last().map_or(0, |last| last.start_ms);
                    check_segment(&segment, previous_start).map_err(TranscribeError::Failed)?;
                    completed(&segment.text);
                    segments.push(segment);
                    Ok(())
                },
            )
            .map_err(|e| e.to_string())?;
        Ok((segments, Some(language)))
    }

    pub(crate) fn read(
        reader: &mut VerifiedRecording,
        range: Range<usize>,
    ) -> Result<Vec<f32>, TranscribeError> {
        if range.is_empty()
            || range.end > reader.duration() as usize
            || range.len() > MAX_WINDOW_SAMPLES
        {
            return Err(TranscribeError::InvalidInput(
                "전사할 범위를 확인하세요.".into(),
            ));
        }
        let start =
            u32::try_from(range.start).map_err(|e| TranscribeError::InvalidInput(e.to_string()))?;
        reader
            .seek(start)
            .map_err(|e| TranscribeError::Failed(e.to_string()))?;
        let mut chunk = Vec::with_capacity(range.len());
        for sample in reader.samples::<i16>().take(range.len()) {
            let value = sample.map_err(|e| TranscribeError::Failed(e.to_string()))?;
            chunk.push(f32::from(value) / 32_768.0);
        }
        if chunk.len() != range.len() {
            return Err(TranscribeError::Failed(
                "녹음이 중간에서 잘렸습니다.".into(),
            ));
        }
        Ok(chunk)
    }
}

pub struct StagedAudio {
    file: File,
    pub samples: u64,
}

impl StagedAudio {
    #[cfg(any(
        test,
        feature = "test-support",
        target_os = "linux",
        target_os = "macos",
        target_os = "windows"
    ))]
    pub fn sha256(&mut self) -> Result<String, String> {
        self.file.rewind().map_err(|e| e.to_string())?;
        digest_reader(&mut self.file, &|| true)
    }
}

pub struct AudioWriter {
    file: File,
    wav: WavWriter<BufWriter<File>>,
    samples: u64,
}

impl AudioWriter {
    pub fn new(library: &AudioLibrary) -> Result<Self, String> {
        let file = library.scratch_file()?;
        let wav = WavWriter::new(
            BufWriter::new(file.try_clone().map_err(|e| e.to_string())?),
            canonical_spec(),
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            file,
            wav,
            samples: 0,
        })
    }

    pub fn write(&mut self, sample: i16) -> Result<(), String> {
        if self.samples >= MAX_RECORDING_SAMPLES {
            return Err(crate::normalize::LENGTH_ERROR.into());
        }
        self.wav
            .write_sample(sample)
            .map_err(|e| format!("음성 파일에 쓰지 못했습니다. {e}"))?;
        self.samples += 1;
        Ok(())
    }

    pub fn finish(self) -> Result<StagedAudio, String> {
        if self.samples == 0 {
            return Err(crate::normalize::EMPTY_ERROR.into());
        }
        self.wav
            .finalize()
            .map_err(|e| format!("음성 파일을 마무리하지 못했습니다. {e}"))?;
        Ok(StagedAudio {
            file: self.file,
            samples: self.samples,
        })
    }
}

pub fn canonical_spec() -> WavSpec {
    WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    }
}

fn check_spec(spec: WavSpec) -> Result<(), String> {
    if spec != canonical_spec() {
        return Err("16kHz mono PCM16 WAV만 지원합니다. 다른 형식은 먼저 변환하세요.".into());
    }
    Ok(())
}

pub fn digest(path: &Path) -> Result<String, String> {
    digest_while_active(path, &|| true)
}

fn digest_while_active(path: &Path, active: &dyn Fn() -> bool) -> Result<String, String> {
    digest_reader(File::open(path).map_err(|e| e.to_string())?, active)
}

fn digest_reader(file: impl Read, active: &dyn Fn() -> bool) -> Result<String, String> {
    let mut hasher = Sha256::new();
    copy_while_active(file, &mut hasher, active).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_input_tests::fixture;
    use std::io::{ErrorKind, Write};

    #[test]
    fn storage_full_removes_only_the_incomplete_destination_and_allows_retry() {
        let root = fixture();
        let library = AudioLibrary::new(root.path()).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        let mut writer = AudioWriter::new(&library).unwrap();
        writer.write(123).unwrap();
        let mut audio = writer.finish().unwrap();
        audio.file.rewind().unwrap();
        let failure = library.write_recording(&id, &|| true, |file| {
            assert_eq!(
                std::io::copy(&mut Read::by_ref(&mut audio.file).take(8), file)?,
                8
            );
            Err(ErrorKind::StorageFull.into())
        });
        assert!(failure.is_err());
        assert!(!library.path(&id).unwrap().exists());
        let hash = library.publish(&id, &mut audio, &|| true).unwrap();
        assert!(library.matches(&id, &hash));
        assert!(
            library
                .write_recording(&id, &|| true, |file| file.write_all(&[0]))
                .is_err()
        );
        assert!(library.matches(&id, &hash));
        let mut reader = library.open_recording(&id, 1).unwrap();
        assert_eq!(reader.samples::<i16>().next().unwrap().unwrap(), 123);
    }

    #[test]
    fn writer_accepts_the_last_riff_sample_and_refuses_the_next() {
        let root = fixture();
        let library = AudioLibrary::new(root.path()).unwrap();
        let mut writer = AudioWriter::new(&library).unwrap();
        writer.samples = MAX_RECORDING_SAMPLES - 1;
        writer.write(1).unwrap();
        assert_eq!(writer.write(2).unwrap_err(), crate::normalize::LENGTH_ERROR);
        assert_eq!(writer.samples, MAX_RECORDING_SAMPLES);
    }
}
