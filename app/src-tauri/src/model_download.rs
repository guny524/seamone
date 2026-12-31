//! First-run download of the pinned Whisper small model into the app data folder.
//!
//! The file is written to a `.part` file, resumed with HTTP ranges and renamed once its size is
//! complete. The runtime then checks its SHA-256 before it records the model; only a file whose
//! digest differs is deleted, so a failure to record a good file keeps it for the next check.
use seamone_core::model::{Action, DIGEST_MISMATCH, Download, MODEL_BYTES};
use seamone_runtime::LibraryService;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_http::reqwest::{
    StatusCode, Url,
    blocking::{Client, Response},
    header::{CONTENT_RANGE, RANGE},
    redirect::Policy,
};

/// The pinned Hugging Face revision named in README 3-2; every attempt starts here, never at a signed CDN URL.
pub(crate) const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/80da2d8bfee42b0e836fc3a9890373e5defc00a6/ggml-small.bin";
const FILE_NAME: &str = "ggml-small.bin";
const PART_NAME: &str = "ggml-small.bin.part";
const CHUNK: usize = 64 * 1024;
/// Redirect hops followed from the pinned address, the same limit as reqwest's default policy.
const REDIRECTS: usize = 10;

/// Checks a complete file and records it as the model, or explains why it is rejected.
pub(crate) type Verify = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

pub(crate) struct Source {
    pub url: String,
    pub bytes: u64,
    /// Wait before reconnecting after a network failure.
    pub retry: Duration,
    /// Longest wait for a connection or for the next bytes of the body.
    pub stall: Duration,
    /// Domains, with their subdomains, that the address may redirect to.
    pub hosts: &'static [&'static str],
}

impl Source {
    fn pinned() -> Self {
        Self {
            url: MODEL_URL.into(),
            bytes: MODEL_BYTES,
            retry: Duration::from_secs(5),
            stall: Duration::from_secs(30),
            hosts: &["huggingface.co", "hf.co"],
        }
    }
}

/// Starts the download of the pinned model when this build can transcribe.
pub(crate) fn open<R: Runtime>(app: &AppHandle<R>, folder: PathBuf) -> ModelDownload {
    if !LibraryService::inference_available() {
        return ModelDownload::unavailable();
    }
    let app = app.clone();
    ModelDownload::open(
        folder,
        Source::pinned(),
        Box::new(move |path| app.state::<LibraryService>().select_model(path)),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Request {
    Run,
    Pause,
    Cancel,
    RetryNow,
}

struct Shared {
    state: Download,
    request: Request,
    worker: bool,
}

struct Inner {
    source: Source,
    folder: PathBuf,
    verify: Verify,
    shared: Mutex<Shared>,
    wake: Condvar,
}

/// Downloads the model on its own thread; the UI reads the state and sends start, pause and cancel.
pub(crate) struct ModelDownload(Option<Arc<Inner>>);

enum End {
    Paused,
    Cancelled,
    Failed(String),
}

enum Stop {
    End(End),
    Network,
    Restart,
}

impl From<End> for Stop {
    fn from(end: End) -> Self {
        Self::End(end)
    }
}

/// What the runtime's check of a complete file decided.
enum Check {
    /// Ready, or a failure that leaves the file in place for the next check.
    Settled(Download),
    /// The digest differed and the file is gone; the reason is for the person.
    Removed(String),
}

impl ModelDownload {
    /// A build without a transcription engine downloads nothing.
    pub(crate) const fn unavailable() -> Self {
        Self(None)
    }

    /// Checks a model left by an earlier run, or starts downloading one, without blocking the caller.
    pub(crate) fn open(folder: PathBuf, source: Source, verify: Verify) -> Self {
        let inner = Arc::new(Inner {
            shared: Mutex::new(Shared {
                state: Download::Missing {
                    received: 0,
                    total: source.bytes,
                },
                request: Request::Run,
                worker: false,
            }),
            source,
            folder,
            verify,
            wake: Condvar::new(),
        });
        let this = Self(Some(inner));
        this.control(Action::Start);
        this
    }

    pub(crate) fn state(&self) -> Download {
        self.0
            .as_ref()
            .map_or(Download::Unavailable, |inner| inner.lock().state.clone())
    }

    /// Applies an action and returns the state right after it; a running transfer applies pause and
    /// cancel after its current read, and a pending cancel is not replaced by a later action.
    pub(crate) fn control(&self, action: Action) -> Download {
        let Some(inner) = &self.0 else {
            return Download::Unavailable;
        };
        let mut shared = inner.lock();
        if matches!(shared.state, Download::Ready | Download::Verifying) {
            return shared.state.clone();
        }
        match (action, shared.worker) {
            (Action::Start, true) => inner.ask(&mut shared, Request::RetryNow),
            (Action::Pause, true) => inner.ask(&mut shared, Request::Pause),
            (Action::Cancel, true) => inner.ask(&mut shared, Request::Cancel),
            (Action::Start, false) => {
                shared.request = Request::Run;
                shared.worker = true;
                shared.state = inner.resume_state();
                let worker = Arc::clone(inner);
                std::thread::spawn(move || worker.run());
            }
            (Action::Cancel, false) => shared.state = inner.discard(),
            (Action::Pause, false) => {}
        }
        shared.state.clone()
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn part(&self) -> PathBuf {
        self.folder.join(PART_NAME)
    }

    fn model(&self) -> PathBuf {
        self.folder.join(FILE_NAME)
    }

    fn received(&self) -> u64 {
        fs::metadata(self.part()).map_or(0, |meta| meta.len())
    }

    fn resume_state(&self) -> Download {
        if self.model().is_file() {
            return Download::Verifying;
        }
        Download::Downloading {
            received: self.received().min(self.source.bytes),
            total: self.source.bytes,
        }
    }

    fn set(&self, state: Download) {
        self.lock().state = state;
    }

    /// Passes a request to the running transfer; a pending cancel is never replaced.
    fn ask(&self, shared: &mut Shared, request: Request) {
        if shared.request != Request::Cancel {
            shared.request = request;
        }
        self.wake.notify_all();
    }

    /// Deletes the partial file and a complete file the runtime has not accepted, or reports why
    /// one is still there.
    fn discard(&self) -> Download {
        let total = self.source.bytes;
        match remove(&self.part()).and_then(|()| remove(&self.model())) {
            Ok(()) => Download::Missing { received: 0, total },
            Err(reason) => Download::Failed {
                received: self.received(),
                total,
                reason,
            },
        }
    }

    fn run(self: Arc<Self>) {
        let finished = self.fetch();
        self.end(finished);
    }

    fn fetch(&self) -> Download {
        let total = self.source.bytes;
        if self.model().is_file() {
            match self.check() {
                Check::Settled(state) => return state,
                Check::Removed(_) => self.set(Download::Downloading {
                    received: self.received(),
                    total,
                }),
            }
        }
        match self.transfer() {
            Ok(()) => match self.check() {
                Check::Settled(state) => state,
                Check::Removed(reason) => Download::Failed {
                    received: 0,
                    total,
                    reason,
                },
            },
            Err(End::Paused) => Download::Paused {
                received: self.received(),
                total,
            },
            Err(End::Cancelled) => self.discard(),
            Err(End::Failed(reason)) => Download::Failed {
                received: self.received(),
                total,
                reason,
            },
        }
    }

    /// Publishes the final state; a cancel that arrived while the transfer was ending, after a
    /// pause or a failure had already stopped it, still deletes what was received.
    fn end(&self, state: Download) {
        let mut shared = self.lock();
        let cancelled = shared.request == Request::Cancel
            && !matches!(state, Download::Ready | Download::Missing { .. });
        shared.state = if cancelled { self.discard() } else { state };
        shared.request = Request::Run;
        shared.worker = false;
    }

    /// Lets the runtime check and record the complete file; deletes it only when its digest differs.
    fn check(&self) -> Check {
        let model = self.model();
        let total = self.source.bytes;
        match (self.verify)(&model) {
            Ok(()) => Check::Settled(Download::Ready),
            Err(reason) if reason == DIGEST_MISMATCH => match remove(&model) {
                Ok(()) => Check::Removed(format!("{reason} 받은 파일은 지웠습니다.")),
                Err(error) => Check::Settled(Download::Failed {
                    received: total,
                    total,
                    reason: format!("{reason} {error}"),
                }),
            },
            Err(reason) => Check::Settled(Download::Failed {
                received: total,
                total,
                reason,
            }),
        }
    }

    fn transfer(&self) -> Result<(), End> {
        fs::create_dir_all(&self.folder)
            .map_err(|e| End::Failed(format!("모델을 저장할 폴더를 만들지 못했습니다. {e}")))?;
        let hosts = self.source.hosts;
        let client = Client::builder()
            .connect_timeout(self.source.stall)
            .timeout(self.source.stall)
            .redirect(Policy::custom(move |attempt| {
                if may_follow(attempt.url(), attempt.previous(), hosts) {
                    attempt.follow()
                } else {
                    attempt.error("모델 주소가 허용하지 않은 주소로 넘겼습니다.")
                }
            }))
            .build()
            .map_err(|e| End::Failed(format!("내려받기를 준비하지 못했습니다. {e}")))?;
        loop {
            match self.attempt(&client) {
                Ok(()) => break,
                Err(Stop::Restart) => {}
                Err(Stop::Network) => self.wait_for_network()?,
                Err(Stop::End(end)) => return Err(end),
            }
        }
        self.begin_check()?;
        fs::rename(self.part(), self.model())
            .map_err(|e| End::Failed(format!("받은 모델 파일을 옮기지 못했습니다. {e}")))
    }

    /// Moves to verifying unless a pause or cancel arrived since the last read; from here on
    /// `control` leaves the state alone, so no request is lost.
    fn begin_check(&self) -> Result<(), End> {
        let mut shared = self.lock();
        stop_for(shared.request)?;
        shared.state = Download::Verifying;
        Ok(())
    }

    fn wait_for_network(&self) -> Result<(), End> {
        let total = self.source.bytes;
        let received = self.received();
        let mut shared = self.lock();
        shared.state = Download::WaitingForNetwork { received, total };
        let (mut shared, _) = self
            .wake
            .wait_timeout_while(shared, self.source.retry, |shared| {
                shared.request == Request::Run
            })
            .unwrap_or_else(PoisonError::into_inner);
        stop_for(shared.request)?;
        shared.request = Request::Run;
        shared.state = Download::Downloading { received, total };
        Ok(())
    }

    fn requested_stop(&self) -> Result<(), End> {
        stop_for(self.lock().request)
    }

    fn attempt(&self, client: &Client) -> Result<(), Stop> {
        self.requested_stop()?;
        let total = self.source.bytes;
        let mut received = self.received();
        if received > total {
            File::create(self.part()).map_err(|error| disk(&error))?;
            received = 0;
        }
        if received == total {
            OpenOptions::new()
                .append(true)
                .open(self.part())
                .and_then(|file| file.sync_all())
                .map_err(|error| disk(&error))?;
            return Ok(());
        }
        let mut request = client.get(&self.source.url);
        if received > 0 {
            request = request.header(RANGE, format!("bytes={received}-"));
        }
        let response = request.send().map_err(|error| {
            if error.is_redirect() {
                End::Failed(
                    "모델 주소가 Hugging Face 밖이나 HTTPS가 아닌 주소로 넘기거나 너무 여러 번 넘겨 내려받기를 멈췄습니다."
                        .into(),
                )
                .into()
            } else {
                Stop::Network
            }
        })?;
        self.requested_stop()?;
        let status = response.status();
        let mut file = match status {
            StatusCode::PARTIAL_CONTENT if range_matches(&response, received, total) => {
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.part())
                    .map_err(|error| disk(&error))?
            }
            StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE if received > 0 => {
                File::create(self.part()).map_err(|error| disk(&error))?;
                return Err(Stop::Restart);
            }
            StatusCode::OK => {
                if let Some(length) = response.content_length().filter(|length| *length != total) {
                    return Err(End::Failed(format!(
                        "서버가 알려 준 모델 크기({length} 바이트)가 고정한 크기({total} 바이트)와 다릅니다."
                    ))
                    .into());
                }
                received = 0;
                File::create(self.part()).map_err(|error| disk(&error))?
            }
            status if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS => {
                return Err(Stop::Network);
            }
            status => {
                return Err(End::Failed(format!(
                    "모델 주소가 {status} 로 답했습니다. 앱을 새 판으로 바꿔야 할 수 있습니다."
                ))
                .into());
            }
        };
        self.copy(response, &mut file, received)
    }

    fn copy(&self, mut response: Response, file: &mut File, mut received: u64) -> Result<(), Stop> {
        let total = self.source.bytes;
        let mut buffer = vec![0; CHUNK];
        loop {
            self.requested_stop()?;
            let read = response.read(&mut buffer).map_err(|_| Stop::Network)?;
            if read == 0 {
                break;
            }
            received += u64::try_from(read).unwrap_or(u64::MAX);
            if received > total {
                let reason = "서버가 고정한 크기보다 긴 파일을 보냈습니다.";
                return Err(End::Failed(
                    remove(&self.part())
                        .map_or_else(|error| format!("{reason} {error}"), |()| reason.into()),
                )
                .into());
            }
            file.write_all(&buffer[..read])
                .map_err(|error| disk(&error))?;
            self.set(Download::Downloading { received, total });
        }
        file.sync_all().map_err(|error| disk(&error))?;
        if received < total {
            return Err(Stop::Network);
        }
        Ok(())
    }
}

fn stop_for(request: Request) -> Result<(), End> {
    match request {
        Request::Pause => Err(End::Paused),
        Request::Cancel => Err(End::Cancelled),
        Request::Run | Request::RetryNow => Ok(()),
    }
}

/// True when a 206 answer covers exactly the bytes from `start` to the end of the pinned size.
fn range_matches(response: &Response, start: u64, total: u64) -> bool {
    response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|range| range == format!("bytes {start}-{}/{total}", total.saturating_sub(1)))
}

/// True for a hop within the limit to one of `hosts` or their subdomains that does not leave
/// HTTPS once the chain has used it.
fn may_follow(next: &Url, previous: &[Url], hosts: &[&str]) -> bool {
    let trusted = next.host_str().is_some_and(|host| {
        hosts.iter().any(|allowed| {
            host == *allowed
                || host
                    .strip_suffix(allowed)
                    .is_some_and(|rest| rest.ends_with('.'))
        })
    });
    previous.len() <= REDIRECTS
        && trusted
        && (next.scheme() == "https" || previous.iter().all(|url| url.scheme() != "https"))
}

/// Deletes a file the download owns; one that is already gone counts as deleted.
fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(format!(
            "받은 모델 파일을 지우지 못했습니다. 폴더 권한을 확인하세요. {error}"
        )),
        _ => Ok(()),
    }
}

fn disk(error: &std::io::Error) -> Stop {
    End::Failed(format!(
        "모델 파일을 쓰지 못했습니다. 디스크 공간과 권한을 확인하세요. {error}"
    ))
    .into()
}

#[cfg(test)]
mod tests;
