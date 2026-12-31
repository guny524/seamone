//! Local candidates stay separate from active inference and network transport.
mod input;
#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
pub(crate) mod output;
use crate::store::Store;
use seamone_core::review::EligibleExample;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc,
};

/// 학습 엔진은 저장소에서 원본과 확인된 수정본을 대조한 뒤 넘겨주는 예시를 받는다.
///
/// ```
/// use seamone_core::review::{EligibleExample, Segment};
/// use seamone_runtime::LocalTrainer;
///
/// fn train(trainer: &mut dyn LocalTrainer, example: &EligibleExample, draft: &Segment, audio: &[f32]) {
///     let _ = trainer.train(example, audio);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use seamone_core::review::{EligibleExample, Segment};
/// use seamone_runtime::LocalTrainer;
///
/// fn train(trainer: &mut dyn LocalTrainer, example: &EligibleExample, draft: &Segment, audio: &[f32]) {
///     let _ = trainer.train(draft, audio);
/// }
/// ```
pub trait LocalTrainer: Send {
    /// Produces a local candidate, never activates a production model or sends data.
    /// # Errors
    /// 학습 입력을 처리하거나 결과를 만드는 데 실패하면 오류를 돌려준다
    fn train(&mut self, example: &EligibleExample, audio: &[f32]) -> Result<String, String>;
}

#[derive(Default)]
pub struct Foreground {
    stopped: AtomicBool,
    active: AtomicUsize,
    generation: AtomicU64,
}

pub struct ForegroundGuard(Arc<Foreground>);
impl Drop for ForegroundGuard {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Foreground {
    fn interrupted(&self, generation: u64) -> bool {
        self.stopped.load(Ordering::SeqCst)
            || self.active.load(Ordering::SeqCst) != 0
            || self.generation.load(Ordering::SeqCst) != generation
    }

    pub fn enter(self: &Arc<Self>) -> ForegroundGuard {
        self.active.fetch_add(1, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst);
        ForegroundGuard(Arc::clone(self))
    }
}

pub struct BackgroundWork {
    wake: Option<mpsc::SyncSender<()>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    pub foreground: Arc<Foreground>,
}

impl BackgroundWork {
    pub fn new(store: &Arc<Mutex<Store>>, trainer: Option<Box<dyn LocalTrainer>>) -> Self {
        let mut trainer = trainer;
        let foreground = Arc::new(Foreground::default());
        if trainer.is_none() && !crate::inference::available() {
            return Self {
                wake: None,
                thread: Mutex::new(None),
                foreground,
            };
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        let store = Arc::downgrade(store);
        let activity = Arc::clone(&foreground);
        let thread = std::thread::spawn(move || {
            while let Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) =
                receiver.recv_timeout(std::time::Duration::from_secs(30))
            {
                if activity.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Some(store) = store.upgrade() else {
                    break;
                };
                if let Some(trainer) = trainer.as_deref_mut() {
                    while run_next(&store, &activity, trainer).unwrap_or(false) {}
                } else {
                    #[cfg(all(
                        feature = "desktop-whisper",
                        not(any(target_os = "android", target_os = "ios"))
                    ))]
                    let _ = run_device_jobs(&store, &activity);
                }
            }
        });
        let work = Self {
            wake: Some(sender),
            thread: Mutex::new(Some(thread)),
            foreground,
        };
        work.notify();
        work
    }

    pub(super) fn shutdown(&self) {
        self.foreground.stopped.store(true, Ordering::SeqCst);
        self.notify();
        if let Ok(mut slot) = self.thread.lock()
            && let Some(worker) = slot.take()
        {
            let _ = worker.join();
        }
    }

    pub fn notify(&self) {
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
    }
}

impl Drop for BackgroundWork {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(all(
    feature = "desktop-whisper",
    not(any(target_os = "android", target_os = "ios"))
))]
fn run_device_jobs(store: &Mutex<Store>, foreground: &Foreground) -> Result<(), String> {
    let generation = foreground.generation.load(Ordering::SeqCst);
    let interrupted = || foreground.interrupted(generation);
    if interrupted() {
        return Ok(());
    }
    let (path, installed) = {
        let store = store.lock().map_err(|e| e.to_string())?;
        let Some(path) = store.training_model()? else {
            return Ok(());
        };
        (path, output::installed_version(&store)?)
    };
    let Some(model) = seamone_asr::WhisperTranscriber::load_for_training(
        std::path::Path::new(&path),
        interrupted,
    )
    .map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    while !interrupted()
        && run_candidate(store, foreground, |example, audio, stop| {
            model
                .fit_output_adapter(example, audio, "ko", stop)
                .and_then(|result| {
                    result
                        .map(|adapter| output::Trained::new(adapter, installed))
                        .transpose()
                        .map(|trained| trained.map(|trained| trained.encode()))
                })
        })?
    {}
    Ok(())
}

pub fn run_next(
    store: &Mutex<Store>,
    foreground: &Foreground,
    trainer: &mut dyn LocalTrainer,
) -> Result<bool, String> {
    run_job(
        store,
        foreground,
        |example, audio, _| trainer.train(example, audio).map(Some),
        |store, example, id, _, _| store.publish(example, &id),
    )
}

#[cfg(any(
    test,
    all(
        feature = "desktop-whisper",
        not(any(target_os = "android", target_os = "ios"))
    )
))]
pub(super) fn run_candidate(
    store: &Mutex<Store>,
    foreground: &Foreground,
    train: impl FnOnce(&EligibleExample, &[f32], &dyn Fn() -> bool) -> Result<Option<Vec<u8>>, String>,
) -> Result<bool, String> {
    run_job(
        store,
        foreground,
        train,
        |store, example, bytes, digest, interrupted| {
            store.commit_adapter(example, &bytes, digest, interrupted)
        },
    )
}

fn run_job<T>(
    store: &Mutex<Store>,
    foreground: &Foreground,
    train: impl FnOnce(&EligibleExample, &[f32], &dyn Fn() -> bool) -> Result<Option<T>, String>,
    publish: impl FnOnce(
        &mut Store,
        &EligibleExample,
        T,
        String,
        &dyn Fn() -> bool,
    ) -> Result<(), String>,
) -> Result<bool, String> {
    let generation = foreground.generation.load(Ordering::SeqCst);
    let interrupted = || foreground.interrupted(generation);
    if interrupted() {
        return Ok(false);
    }
    let (example, library, digest) = {
        let store = store.lock().map_err(|e| e.to_string())?;
        let Some(example) = store.next_job()? else {
            return Ok(false);
        };
        let digest = match store.training_digest(&example) {
            Ok(digest) => digest,
            Err(error) => {
                store.retry_job(&example, &error)?;
                return Err(error);
            }
        };
        (example, store.audio.clone(), digest)
    };
    let last_renewal = std::cell::Cell::new(std::time::Instant::now());
    let lost = std::cell::Cell::new(false);
    let interrupted = || {
        if interrupted() || lost.get() {
            return true;
        }
        if last_renewal.get().elapsed() >= std::time::Duration::from_secs(150) {
            let renewed = store
                .lock()
                .is_ok_and(|s| s.renew_job(&example).unwrap_or(false));
            if !renewed {
                lost.set(true);
                return true;
            }
            last_renewal.set(std::time::Instant::now());
        }
        false
    };
    let output = (|| {
        if interrupted() {
            return Ok(None);
        }
        let audio = input::read(&library, &example, &digest, &interrupted)?;
        if interrupted() {
            return Ok(None);
        }
        train(&example, &audio, &interrupted)
    })();
    let mut store = store.lock().map_err(|e| e.to_string())?;
    if foreground.interrupted(generation) || lost.get() {
        store.defer_job(&example)?;
        return Ok(false);
    }
    match output {
        Ok(Some(weights)) => {
            let stopped = || foreground.interrupted(generation);
            if let Err(error) = publish(&mut store, &example, weights, digest, &stopped) {
                if stopped() {
                    store.defer_job(&example)?;
                    return Ok(false);
                }
                store.retry_job(&example, &error)?;
                return Err(error);
            }
            Ok(true)
        }
        Ok(None) => {
            store.wait_for_compatible_model(&example)?;
            Ok(true)
        }
        Err(error) => {
            store.retry_job(&example, &error)?;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{playback_evidence::mutate_after_playback, store_tests::Fixture};
    use seamone_core::review::{Action, Request, Verdict};
    use std::time::Duration;

    struct BlockingTrainer {
        started: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
    }

    impl LocalTrainer for BlockingTrainer {
        fn train(&mut self, _: &EligibleExample, _: &[f32]) -> Result<String, String> {
            self.started.send(()).unwrap();
            self.release.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok("late".into())
        }
    }

    fn confirmed(fixture: &Fixture) -> (Store, seamone_core::review::Segment) {
        let (mut store, segment) = fixture.transcribed();
        let saved = mutate_after_playback(
            &mut store,
            &Request {
                event_id: uuid::Uuid::new_v4().to_string(),
                segment_id: segment.id,
                expected_revision: segment.revision,
                action: Action::Judge {
                    verdict: Verdict::Yes,
                },
            },
        )
        .unwrap();
        (store, saved)
    }

    #[test]
    fn foreground_arriving_during_the_final_write_rolls_back_and_requeues_once() {
        let fixture = Fixture::new();
        let (store, saved) = confirmed(&fixture);
        let store = Mutex::new(store);
        let activity = Arc::new(Foreground::default());
        let committed = run_job(
            &store,
            &activity,
            |_, _, _| Ok(Some(vec![9])),
            |store, example, bytes, digest, stopped| {
                store.commit_adapter(example, &bytes, digest, &|| {
                    drop(activity.enter());
                    stopped()
                })
            },
        )
        .unwrap();
        assert!(!committed);
        drop(store);
        let reopened = fixture.store();
        let example = reopened.eligible(&saved.id, saved.revision).unwrap();
        assert!(reopened.candidate(&example).unwrap().is_none());
        let store = Mutex::new(reopened);
        assert!(run_candidate(&store, &activity, |_, _, _| Ok(Some(vec![4]))).unwrap());
        assert!(!run_candidate(&store, &activity, |_, _, _| unreachable!()).unwrap());
        assert_eq!(
            store.lock().unwrap().candidate(&example).unwrap(),
            Some(vec![4])
        );
    }

    #[test]
    fn closing_during_training_releases_the_claim_without_committing() {
        let fixture = Fixture::new();
        let (store, saved) = confirmed(&fixture);
        let store = Arc::new(Mutex::new(store));
        let (started, ready) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let work = BackgroundWork::new(
            &store,
            Some(Box::new(BlockingTrainer {
                started,
                release: wait,
            })),
        );
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let activity = Arc::clone(&work.foreground);
        let closer = std::thread::spawn(move || drop(work));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !activity.stopped.load(Ordering::SeqCst) {
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        }
        release.send(()).unwrap();
        closer.join().unwrap();
        assert_eq!(
            fixture.store().next_job().unwrap().unwrap().segment(),
            &saved
        );
    }
}
