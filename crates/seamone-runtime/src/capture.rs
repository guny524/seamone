//! The input thread owns the stream from open through release. IPC only handles session state.
use crate::{
    audio::{AudioLibrary, AudioWriter, MAX_RECORDING_SAMPLES, StagedAudio},
    normalize::{InputRate, Normalizer, channel_average, check_input, finite, input_capacity},
    training::ForegroundGuard,
};
use cpal::{
    Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig, StreamError,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use num_traits::ToPrimitive;
use rtrb::{Consumer, Producer, RingBuffer};
use seamone_core::{
    capture::{MAX_RECORDING_SECONDS, Status},
    review::{RecordingInfo, SAMPLE_RATE},
};
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const RUNNING: u8 = 0;
const SAVE: u8 = 1;
const DISCARD: u8 = 2;
const PAUSE_TO_CLOSE: u8 = 3;
const OVERFLOW: u8 = 1;
const DISCONNECTED: u8 = 2;
const INPUT_ERROR: u8 = 3;
const WINDOW_CLOSED: &str = "창이 닫혀 녹음을 저장하지 않았습니다.";
const CLOSE_PAUSED: &str = "창을 닫기 전에 녹음을 멈췄습니다.";
const STALLED: &str =
    "마이크에서 음성 샘플을 받지 못했습니다. 기본 입력 장치와 녹음 권한을 확인하세요.";
const QUEUE_FRAMES: usize = 65_536;
const INPUT_TIMEOUT: Duration = Duration::from_secs(3);
const INPUT_POLL: Duration = Duration::from_millis(5);
const FRAMES_BEFORE_CONTROL_CHECK: u16 = 1_024;

#[derive(Default)]
pub struct Recorder {
    state: Mutex<State>,
    #[cfg(any(test, feature = "test-support"))]
    fake: Option<FakeInput>,
}

#[cfg(any(test, feature = "test-support"))]
struct FakeInput {
    ready: Arc<AtomicBool>,
    refuse_save: Arc<AtomicBool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Library,
    Keyboard,
}

#[derive(Default)]
struct State {
    closed: bool,
    session: Option<Session>,
}

struct Session {
    origin: Origin,
    control: Arc<Control>,
    pending: Pending,
}

enum Pending {
    Input(JoinHandle<Result<Option<StagedAudio>, String>>),
    Retry(StagedAudio),
    Finishing,
}

struct Control {
    id: String,
    request: AtomicU8,
    fault: AtomicU8,
    has_audio: AtomicBool,
    tenths: AtomicU32,
    paused: AtomicBool,
    level: AtomicU8,
    status: Mutex<Status>,
}

impl Control {
    fn new() -> Self {
        let id = uuid::Uuid::new_v4().to_string();
        Self {
            status: Mutex::new(Status::Starting {
                session_id: id.clone(),
            }),
            id,
            request: AtomicU8::new(RUNNING),
            fault: AtomicU8::new(0),
            has_audio: AtomicBool::new(false),
            tenths: AtomicU32::new(0),
            paused: AtomicBool::new(false),
            level: AtomicU8::new(0),
        }
    }

    fn status(&self) -> Status {
        let status = self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Status::Recording { session_id, .. } = &*status else {
            return status.clone();
        };
        let time = self.tenths.load(Ordering::Relaxed);
        let elapsed_seconds = time / 10;
        let tenth = u8::try_from(time % 10).unwrap_or_default();
        let session_id = session_id.clone();
        if self.paused.load(Ordering::Acquire) {
            Status::Paused {
                session_id,
                elapsed_seconds,
                tenth,
            }
        } else {
            Status::Recording {
                session_id,
                elapsed_seconds,
                tenth,
                level: self.level.load(Ordering::Relaxed),
            }
        }
    }

    fn set_status(&self, status: Status) {
        *self
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = status;
    }

    fn discarded(&self) -> bool {
        self.request.load(Ordering::Acquire) == DISCARD
    }

    fn input_fault(&self) -> Option<&'static str> {
        match self.fault.load(Ordering::Acquire) {
            OVERFLOW => {
                Some("마이크 입력을 제때 저장하지 못했습니다. 다른 작업을 닫고 다시 녹음하세요.")
            }
            DISCONNECTED => Some("마이크 연결이 끊겼습니다. 다시 연결한 뒤 녹음하세요."),
            INPUT_ERROR => Some("마이크 입력에 실패했습니다. 입력 장치와 녹음 권한을 확인하세요."),
            _ => None,
        }
    }
}

impl Recorder {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn status(&self, origin: Origin) -> Status {
        let state = self.state();
        let Some(session) = state
            .session
            .as_ref()
            .filter(|session| session.origin == origin)
        else {
            return Status::Idle;
        };
        if matches!(session.pending, Pending::Finishing) {
            Status::Finishing {
                session_id: session.control.id.clone(),
            }
        } else {
            session.control.status()
        }
    }

    pub(crate) fn start(
        &self,
        origin: Origin,
        library: AudioLibrary,
        foreground: ForegroundGuard,
    ) -> Result<Status, String> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(fake) = &self.fake {
            let ready = Arc::clone(&fake.ready);
            return self.start_using(origin, library, foreground, move |control| {
                while !ready.load(Ordering::Acquire) {
                    if control.discarded() {
                        return Ok(None);
                    }
                    thread::sleep(INPUT_POLL);
                }
                if control.discarded() {
                    return Ok(None);
                }
                let (mut producer, consumer) = RingBuffer::new(16_000);
                for _ in 0..16_000 {
                    producer.push(0.25).unwrap();
                }
                Ok(Some(Input {
                    stream: (),
                    consumer,
                    rate: check_input(16_000, 1)?,
                }))
            });
        }
        self.start_using(origin, library, foreground, |control| {
            open_native_input(&control)
        })
    }

    fn start_using<S: 'static>(
        &self,
        origin: Origin,
        library: AudioLibrary,
        foreground: ForegroundGuard,
        open: impl FnOnce(Arc<Control>) -> Result<Option<Input<S>>, String> + Send + 'static,
    ) -> Result<Status, String> {
        let mut state = self.state();
        if state.closed {
            return Err(WINDOW_CLOSED.into());
        }
        if state.session.as_ref().is_some_and(|session| {
            !matches!(session.pending, Pending::Input(_))
                || !matches!(session.control.status(), Status::Failed { .. })
        }) {
            return Err("진행 중인 녹음을 저장하거나 취소하세요.".into());
        }
        let control = Arc::new(Control::new());
        let worker = Arc::clone(&control);
        let thread = thread::Builder::new()
            .name("seamone-input".into())
            .spawn(move || {
                let result = record(&library, &worker, MAX_RECORDING_SAMPLES, open);
                drop(foreground);
                if let Err(message) = &result {
                    worker.set_status(Status::Failed {
                        message: message.clone(),
                    });
                }
                result
            })
            .map_err(|e| format!("녹음을 시작하지 못했습니다. {e}"))?;
        state.session = Some(Session {
            origin,
            control: Arc::clone(&control),
            pending: Pending::Input(thread),
        });
        Ok(control.status())
    }

    pub(crate) fn pause(&self, id: &str, paused: bool) -> Result<Status, String> {
        let state = self.state();
        let session = state
            .session
            .as_ref()
            .filter(|session| session.origin == Origin::Library && session.control.id == id)
            .ok_or("현재 긴 녹음과 요청한 녹음이 다릅니다.")?;
        let control = &session.control;
        if !matches!(session.pending, Pending::Input(_))
            || control.request.load(Ordering::Acquire) != RUNNING
            || !matches!(
                control.status(),
                Status::Recording { .. } | Status::Paused { .. }
            )
        {
            return Err("일시 정지하거나 다시 시작할 수 있는 녹음이 없습니다.".into());
        }
        control.paused.store(paused, Ordering::Release);
        Ok(control.status())
    }

    pub(crate) fn finish(
        &self,
        origin: Origin,
        id: &str,
        save: bool,
        commit: impl FnOnce(&mut StagedAudio, &dyn Fn() -> bool) -> Result<RecordingInfo, String>,
    ) -> Result<Option<RecordingInfo>, String> {
        let (pending, control, save) = {
            let mut state = self.state();
            let session = state
                .session
                .as_mut()
                .filter(|session| session.origin == origin && session.control.id == id)
                .ok_or("이 녹음은 이미 끝났습니다.")?;
            if matches!(session.pending, Pending::Finishing) {
                return Err("이 녹음을 이미 마무리하고 있습니다.".into());
            }
            let status = session.control.status();
            if origin == Origin::Library
                && save
                && matches!(status, Status::Starting { .. } | Status::Failed { .. })
            {
                return Err(match status {
                    Status::Failed { message } => message,
                    _ => "마이크가 시작될 때까지 기다리세요.".into(),
                });
            }
            let save = save
                && (!matches!(status, Status::Starting { .. })
                    || session.control.has_audio.load(Ordering::Acquire));
            session
                .control
                .request
                .store(if save { SAVE } else { DISCARD }, Ordering::Release);
            (
                std::mem::replace(&mut session.pending, Pending::Finishing),
                Arc::clone(&session.control),
                save,
            )
        };
        let mut staged = match pending {
            Pending::Input(thread) => thread
                .join()
                .map_err(|_| "녹음을 마무리하지 못했습니다. 다시 시작하세요.".to_owned())
                .and_then(|result| result),
            Pending::Retry(audio) => Ok(Some(audio)),
            Pending::Finishing => unreachable!(),
        };
        let result = if save {
            match &mut staged {
                Ok(Some(audio)) if !control.discarded() => {
                    let publish = || {
                        #[cfg(any(test, feature = "test-support"))]
                        if self
                            .fake
                            .as_ref()
                            .is_some_and(|fake| fake.refuse_save.load(Ordering::Acquire))
                        {
                            return Err("시험 저장 실패".into());
                        }
                        commit(audio, &|| !control.discarded()).map(Some)
                    };
                    publish()
                }
                Err(error) => Err(error.clone()),
                Ok(_) => Err(WINDOW_CLOSED.into()),
            }
        } else {
            Ok(None)
        };
        let mut state = self.state();
        if let Some(session) = state
            .session
            .as_mut()
            .filter(|session| session.control.id == id)
        {
            if let (Err(error), Ok(Some(audio))) = (&result, staged)
                && !control.discarded()
            {
                control.set_status(Status::Interrupted {
                    session_id: id.into(),
                    elapsed_seconds: u32::try_from(audio.samples / SAMPLE_RATE)
                        .unwrap_or(MAX_RECORDING_SECONDS),
                    reason: format!(
                        "보관함에 녹음을 저장하지 못했습니다. 다시 저장하거나 취소하세요. {error}"
                    ),
                });
                session.pending = Pending::Retry(audio);
            } else {
                state.session = None;
            }
        }
        result
    }

    pub fn close(&self) {
        Self::discard_on_close(&mut self.state());
    }

    pub fn request_close(&self) -> bool {
        let mut state = self.state();
        if let Some(session) = &state.session {
            let control = &session.control;
            if control.has_audio.load(Ordering::Acquire)
                && !control.discarded()
                && !matches!(control.status(), Status::Failed { .. })
            {
                let _ = control.request.compare_exchange(
                    RUNNING,
                    PAUSE_TO_CLOSE,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
                return false;
            }
        }
        Self::discard_on_close(&mut state);
        true
    }

    fn discard_on_close(state: &mut State) {
        state.closed = true;
        if let Some(session) = state.session.take() {
            session.control.request.store(DISCARD, Ordering::Release);
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn fake() -> Self {
        Self::controlled(
            Arc::new(AtomicBool::new(true)),
            Arc::new(AtomicBool::new(false)),
        )
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn controlled(ready: Arc<AtomicBool>, refuse_save: Arc<AtomicBool>) -> Self {
        Self {
            fake: Some(FakeInput { ready, refuse_save }),
            state: Mutex::default(),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.close();
    }
}

struct Input<S> {
    stream: S,
    consumer: Consumer<f64>,
    rate: InputRate,
}

fn record<S>(
    library: &AudioLibrary,
    control: &Arc<Control>,
    sample_capacity: u64,
    open: impl FnOnce(Arc<Control>) -> Result<Option<Input<S>>, String>,
) -> Result<Option<StagedAudio>, String> {
    if control.discarded() {
        return Ok(None);
    }
    let mut output = AudioWriter::new(library)?;
    let Some(Input {
        stream,
        mut consumer,
        rate,
    }) = open(Arc::clone(control))?
    else {
        return Ok(None);
    };
    let mut converter = Normalizer::new(rate);
    let mut write = |sample| output.write(sample);
    let mut last_input = Instant::now();
    let mut frames = 0;
    let limit = input_capacity(rate.hz(), sample_capacity);
    let mut interruption = None;
    while control.request.load(Ordering::Acquire) == RUNNING && frames < limit {
        if let Some(reason) = control.input_fault() {
            interruption = Some(reason);
            break;
        }
        let mut count = 0;
        let mut peak = 0.0_f64;
        for _ in 0..(limit - frames).min(u64::from(FRAMES_BEFORE_CONTROL_CHECK)) {
            let Ok(sample) = consumer.pop() else { break };
            peak = peak.max(sample.abs());
            converter.push(sample, &mut write)?;
            count += 1;
        }
        if count > 0 {
            if frames == 0 {
                control.has_audio.store(true, Ordering::Release);
                control.set_status(Status::Recording {
                    session_id: control.id.clone(),
                    elapsed_seconds: 0,
                    tenth: 0,
                    level: 0,
                });
            }
            frames += count;
            control.tenths.store(
                u32::try_from(frames * 10 / u64::from(rate.hz()))
                    .unwrap_or(MAX_RECORDING_SECONDS * 10),
                Ordering::Relaxed,
            );
            control.level.store(
                (peak.min(1.0) * 100.0).round().to_u8().unwrap_or_default(),
                Ordering::Relaxed,
            );
            last_input = Instant::now();
        } else if control.paused.load(Ordering::Acquire) {
            last_input = Instant::now();
            thread::sleep(INPUT_POLL);
        } else if last_input.elapsed() >= INPUT_TIMEOUT {
            interruption = Some(STALLED);
            break;
        } else {
            thread::sleep(INPUT_POLL);
        }
    }
    drop(stream);
    if control.discarded() {
        return Ok(None);
    }
    interruption = interruption.or_else(|| control.input_fault());
    while frames < limit && !control.discarded() {
        let Ok(sample) = consumer.pop() else { break };
        converter.push(sample, &mut write)?;
        frames += 1;
    }
    if control.discarded() {
        return Ok(None);
    }
    if frames == 0
        && let Some(reason) = interruption
    {
        return Err(reason.into());
    }
    control.has_audio.store(frames > 0, Ordering::Release);
    converter.finish(write)?;
    let recorded = output.finish()?;
    let request = control.request.load(Ordering::Acquire);
    if matches!(request, RUNNING | PAUSE_TO_CLOSE) {
        let session_id = control.id.clone();
        let status = match interruption.or((request == PAUSE_TO_CLOSE).then_some(CLOSE_PAUSED)) {
            Some(reason) => Status::Interrupted {
                session_id,
                elapsed_seconds: u32::try_from(frames / u64::from(rate.hz()))
                    .unwrap_or(MAX_RECORDING_SECONDS),
                reason: reason.into(),
            },
            None => Status::LimitReached { session_id },
        };
        control.set_status(status);
    }
    Ok(Some(recorded))
}

struct NativeStream(Stream);

impl Drop for NativeStream {
    fn drop(&mut self) {
        // The same input thread pauses and drops the non-Send, non-Sync CPAL stream.
        let _ = self.0.pause();
    }
}

fn open_native_input(control: &Arc<Control>) -> Result<Option<Input<NativeStream>>, String> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or("기본 마이크가 없습니다. 입력 장치를 연결하고 시스템에서 기본으로 선택하세요.")?;
    #[cfg(target_os = "macos")]
    authorize_macos(control)?;
    if control.discarded() {
        return Ok(None);
    }
    let supported = device.default_input_config().map_err(|e| {
        format!("기본 마이크 설정을 읽지 못했습니다. 입력 장치와 권한을 확인하세요. {e}")
    })?;
    let config = supported.config();
    let rate = check_input(config.sample_rate.0, usize::from(config.channels))?;
    let (producer, consumer) = RingBuffer::new(QUEUE_FRAMES);
    macro_rules! build {
        ($sample:ty) => {
            input_stream::<$sample>(&device, &config, producer, Arc::clone(control))
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::I8 => build!(i8),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I64 => build!(i64),
        SampleFormat::U8 => build!(u8),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U32 => build!(u32),
        SampleFormat::U64 => build!(u64),
        SampleFormat::F32 => build!(f32),
        SampleFormat::F64 => build!(f64),
        other => return Err(format!("지원하지 않는 마이크 샘플 형식입니다. {other}")),
    }
    .map_err(|e| {
        format!("마이크를 열지 못했습니다. 기본 입력 장치와 녹음 권한을 확인하세요. {e}")
    })?;
    let stream = NativeStream(stream);
    if control.discarded() {
        return Ok(None);
    }
    stream.0.play().map_err(|e| {
        format!("마이크를 시작하지 못했습니다. 입력 장치와 녹음 권한을 확인하세요. {e}")
    })?;
    Ok(Some(Input {
        stream,
        consumer,
        rate,
    }))
}

struct InputBuffer {
    producer: Producer<f64>,
    channels: u16,
    frames: u64,
    limit: u64,
}

impl InputBuffer {
    fn push<T: Sample>(&mut self, input: &[T], control: &Control)
    where
        f64: FromSample<T>,
    {
        for frame in input.chunks_exact(usize::from(self.channels)) {
            if self.frames == self.limit
                || control.request.load(Ordering::Acquire) != RUNNING
                || control.fault.load(Ordering::Acquire) != 0
                || control.paused.load(Ordering::Acquire)
            {
                break;
            }
            let sum = frame
                .iter()
                .map(|&sample| finite(sample.to_sample::<f64>()))
                .sum();
            let mono = channel_average(sum, self.channels);
            if self.producer.push(mono).is_err() {
                control.fault.store(OVERFLOW, Ordering::Release);
                break;
            }
            if self.frames == 0 {
                control.has_audio.store(true, Ordering::Release);
            }
            self.frames += 1;
        }
    }
}

fn input_stream<T: Sample + SizedSample>(
    device: &Device,
    config: &StreamConfig,
    producer: Producer<f64>,
    control: Arc<Control>,
) -> Result<Stream, cpal::BuildStreamError>
where
    f64: FromSample<T>,
{
    let mut buffer = InputBuffer {
        producer,
        channels: config.channels,
        frames: 0,
        limit: input_capacity(config.sample_rate.0, MAX_RECORDING_SAMPLES),
    };
    let faults = Arc::clone(&control);
    device.build_input_stream(
        config,
        move |input: &[T], _| buffer.push(input, &control),
        move |error| {
            faults.fault.store(
                if matches!(error, StreamError::DeviceNotAvailable) {
                    DISCONNECTED
                } else {
                    INPUT_ERROR
                },
                Ordering::Release,
            );
        },
        None,
    )
}

#[cfg(target_os = "macos")]
fn authorize_macos(control: &Control) -> Result<(), String> {
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
    use std::sync::mpsc::{self, RecvTimeoutError};

    const DENIED: &str = "마이크 접근이 허용되지 않았습니다. 시스템 설정의 개인정보 보호 및 보안에서 마이크 권한을 확인하세요.";
    if !objc2::available!(macos = 10.14) || control.discarded() {
        return Ok(());
    }
    // SAFETY: AVFoundation provides this immutable framework constant on the checked macOS version.
    let media = unsafe { AVMediaTypeAudio }.ok_or(DENIED)?;
    // SAFETY: media is the non-null AVFoundation audio media type.
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) } {
        AVAuthorizationStatus::Authorized => Ok(()),
        AVAuthorizationStatus::NotDetermined => {
            let (reply, result) = mpsc::channel();
            let completion = block2::RcBlock::new(move |allowed: objc2::runtime::Bool| {
                let _ = reply.send(allowed.as_bool());
            });
            // SAFETY: AVFoundation copies the heap block for its asynchronous callback; the block owns its sender.
            unsafe {
                AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &completion);
            };
            while !control.discarded() {
                match result.recv_timeout(Duration::from_millis(50)) {
                    Ok(true) => return Ok(()),
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(false) | Err(RecvTimeoutError::Disconnected) => return Err(DENIED.into()),
                }
            }
            Ok(())
        }
        _ => Err(DENIED.into()),
    }
}

#[cfg(test)]
mod tests;
