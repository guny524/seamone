//! Owns the phone's native output stream for one read-only listening session.

use super::cursor::Cursor;
use crate::playback_evidence::{Clock, preview_sound};
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, RingBuffer};
use seamone_core::{
    playback::{Action, PreviewSpeed, State, Status},
    review::SampleRange,
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};

const LOST_SESSION: &str = "재생이 바뀌었습니다. 현재 구간을 다시 여세요.";
const OUTPUT_FAILED: &str = "휴대폰의 음성 출력이 중단됐습니다. 음성을 다시 여세요.";

#[derive(Default)]
pub(crate) struct Preview(Mutex<Option<Session>>);

impl Preview {
    fn current(&self) -> Result<MutexGuard<'_, Option<Session>>, String> {
        self.0.lock().map_err(|_| LOST_SESSION.into())
    }

    pub(crate) fn start(
        &self,
        wav: &[u8],
        range: SampleRange,
        speed: PreviewSpeed,
    ) -> Result<Status, String> {
        let (samples, clock) = preview_sound(wav, range, speed)?;
        let mut current = self.current()?;
        current.take();
        let session = Session {
            id: uuid::Uuid::new_v4().to_string(),
            start: range.start,
            clock,
            output: Output::start(samples)?,
        };
        let status = session.status();
        *current = Some(session);
        Ok(status)
    }

    pub(crate) fn control(&self, id: &str, action: Action) -> Result<Status, String> {
        let mut current = self.current()?;
        let session = current
            .as_mut()
            .filter(|active| active.id == id)
            .ok_or(LOST_SESSION)?;
        if action == Action::Stop {
            current.take();
            return Ok(Status::default());
        }
        let action = match action {
            Action::Seek { at } => Action::Seek {
                at: session.clock.output_position(at)? - session.start,
            },
            other => other,
        };
        if session.output.progress.failed.load(Ordering::Acquire) {
            return Err(OUTPUT_FAILED.into());
        }
        session
            .output
            .commands
            .push(action)
            .map_err(|_| "재생 조작이 밀렸습니다. 잠시 뒤 다시 조작하세요.")?;
        Ok(session.status())
    }

    pub(crate) fn status(&self) -> Result<Status, String> {
        Ok(self
            .current()?
            .as_ref()
            .map_or_else(Status::default, Session::status))
    }

    pub(crate) fn close(&self) {
        if let Ok(mut current) = self.current() {
            current.take();
        }
    }
}

struct Session {
    id: String,
    start: u64,
    clock: Clock,
    output: Output,
}

impl Session {
    fn status(&self) -> Status {
        let progress = &self.output.progress;
        let (position, state) = progress.position_state();
        let failed = progress.failed.load(Ordering::Acquire);
        Status {
            session: Some(self.id.clone()),
            state: if failed { State::Failed } else { state },
            position: self.clock.source_position(self.start + position),
            heard: false,
            error: failed.then(|| OUTPUT_FAILED.into()),
        }
    }
}

#[derive(Default)]
struct Progress {
    output: AtomicU64,
    failed: AtomicBool,
}

impl Progress {
    fn publish(&self, position: u64, state: State) {
        let code = match state {
            State::Playing => 0,
            State::Paused => 1,
            State::Finished => 2,
            _ => 3,
        };
        self.output.store((position << 2) | code, Ordering::Release);
    }

    fn position_state(&self) -> (u64, State) {
        let value = self.output.load(Ordering::Acquire);
        let state = match value & 3 {
            0 => State::Playing,
            1 => State::Paused,
            2 => State::Finished,
            _ => State::Failed,
        };
        (value >> 2, state)
    }
}

struct Output {
    commands: Producer<Action>,
    progress: Arc<Progress>,
    close: mpsc::Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl Output {
    fn start(samples: Vec<f32>) -> Result<Self, String> {
        let (commands, controls) = RingBuffer::new(32);
        let (close, closed) = mpsc::channel();
        let (ready, opened) = mpsc::sync_channel(1);
        let progress = Arc::new(Progress::default());
        let callback_progress = Arc::clone(&progress);
        let worker = thread::Builder::new()
            .spawn(move || match open(samples, controls, callback_progress) {
                Ok(stream) => {
                    if ready.send(Ok(())).is_ok() {
                        let _ = closed.recv();
                    }
                    drop(stream);
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            })
            .map_err(|error| error.to_string())?;
        match opened.recv() {
            Ok(Ok(())) => Ok(Self {
                commands,
                progress,
                close,
                worker: Some(worker),
            }),
            result => {
                let _ = worker.join();
                Err(result
                    .ok()
                    .and_then(Result::err)
                    .unwrap_or_else(|| OUTPUT_FAILED.into()))
            }
        }
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.close.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn open(
    source: Vec<f32>,
    controls: Consumer<Action>,
    progress: Arc<Progress>,
) -> Result<Stream, String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("휴대폰의 기본 음성 출력 장치를 찾지 못했습니다.")?;
    let supported = device
        .default_output_config()
        .map_err(|error| error.to_string())?;
    let config = supported.config();
    let cursor = Cursor::new(source, config.sample_rate.0, config.channels)?;
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, &config, cursor, controls, progress),
        SampleFormat::I16 => build::<i16>(&device, &config, cursor, controls, progress),
        _ => return Err("휴대폰의 음성 출력 형식을 지원하지 않습니다.".into()),
    }?;
    stream.play().map_err(|error| error.to_string())?;
    Ok(stream)
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: &StreamConfig,
    mut cursor: Cursor,
    mut controls: Consumer<Action>,
    progress: Arc<Progress>,
) -> Result<Stream, String> {
    let failed = Arc::clone(&progress);
    device
        .build_output_stream(
            config,
            move |output: &mut [T], _| {
                while let Ok(action) = controls.pop() {
                    cursor.apply(action);
                }
                let (position, state) = cursor.fill_output(output, T::from_sample);
                progress.publish(position, state);
            },
            move |_| failed.failed.store(true, Ordering::Release),
            None,
        )
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silent_wav(samples: u16) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        let mut wav = hound::WavWriter::new(&mut bytes, crate::audio::canonical_spec()).unwrap();
        for _ in 0..samples {
            wav.write_sample(0_i16).unwrap();
        }
        wav.finalize().unwrap();
        bytes.into_inner()
    }

    #[test]
    fn preview_reports_source_position_without_granting_review_evidence() {
        let range = SampleRange {
            start: 320,
            end: 640,
        };
        for (speed, sought, frames) in [
            (PreviewSpeed::Normal, 80, 320),
            (PreviewSpeed::OnePointTwo, 66, 267),
            (PreviewSpeed::OnePointFive, 53, 214),
        ] {
            let (sound, clock) = preview_sound(&silent_wav(320), range, speed).unwrap();
            assert_eq!(sound.len() as u64, frames);
            let (commands, mut requests) = RingBuffer::new(32);
            let (close, closed) = mpsc::channel();
            let progress = Arc::new(Progress::default());
            let preview = Preview(Mutex::new(Some(Session {
                id: "active".into(),
                start: range.start,
                clock,
                output: Output {
                    commands,
                    progress: Arc::clone(&progress),
                    close,
                    worker: None,
                },
            })));
            assert!(
                preview
                    .start(b"broken WAV", SampleRange { start: 0, end: 1 }, speed)
                    .is_err()
            );
            assert_eq!(preview.status().unwrap().position, 320);
            assert!(preview.control("stale", Action::Stop).is_err());
            assert!(preview.control("active", Action::Seek { at: 641 }).is_err());
            preview.control("active", Action::Seek { at: 400 }).unwrap();
            assert_eq!(requests.pop(), Ok(Action::Seek { at: sought }));

            progress.publish(frames, State::Finished);
            let status = preview.status().unwrap();
            assert_eq!(status.position, 640);
            assert_eq!(status.state, State::Finished);
            assert!(!status.heard);
            progress.failed.store(true, Ordering::Release);
            assert_eq!(preview.status().unwrap().state, State::Failed);
            assert!(preview.control("active", Action::Play).is_err());
            assert_eq!(
                preview.control("active", Action::Stop).unwrap(),
                Status::default()
            );
            assert_eq!(closed.recv(), Ok(()));
            preview.close();
        }
    }
}
