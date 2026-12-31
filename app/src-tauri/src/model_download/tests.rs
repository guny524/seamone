use super::{MODEL_URL, ModelDownload, REDIRECTS, Source, may_follow};
use seamone_core::model::{Action, DIGEST_MISMATCH, Download};
use seamone_runtime::LibraryService;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri_plugin_http::reqwest::Url;

#[derive(Clone, Copy)]
enum Serve {
    Ranges,
    IgnoreRanges,
    DropFirstAfter(usize),
    NotFound,
    Redirect,
    Trickle,
    /// Sends the first 1000 bytes and the rest only after `Server::release`.
    Stall,
    /// Answers a range with a Content-Range whose total size is one byte too long.
    WrongTotal,
    /// Ignores the range and answers only after `Server::release`.
    Late,
    /// Sends the whole body as one chunk and the closing chunk only after `Server::release`.
    Chunked,
    /// Redirects to itself until the client gives up, starting after `Server::release`.
    RedirectLoop,
}

struct Server {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
    gate: Arc<AtomicBool>,
}

impl Server {
    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn release(&self) {
        self.gate.store(true, Ordering::SeqCst);
    }
}

/// Where the test server listens and whether a held answer may go on.
struct Origin {
    address: String,
    gate: Arc<AtomicBool>,
}

impl Origin {
    fn wait(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.gate.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

fn body() -> Arc<Vec<u8>> {
    Arc::new(
        (0..5000_u32)
            .map(|i| u8::try_from(i % 251).unwrap())
            .collect(),
    )
}

fn serve(body: Arc<Vec<u8>>, mode: Serve) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&requests);
    let gate = Arc::new(AtomicBool::new(false));
    let origin = Origin {
        address: address.to_string(),
        gate: Arc::clone(&gate),
    };
    std::thread::spawn(move || {
        for (index, stream) in listener.incoming().enumerate() {
            let Ok(stream) = stream else { return };
            let (path, start) = read_request(&stream);
            log.lock().unwrap().push(format!(
                "{path} {}",
                start.map_or("-".into(), |s| s.to_string())
            ));
            answer(stream, &body, mode, index, &path, start, &origin);
        }
    });
    Server {
        url: format!("http://{address}/model"),
        requests,
        gate,
    }
}

fn read_request(stream: &TcpStream) -> (String, Option<usize>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        head.push(line.trim_end().to_ascii_lowercase());
    }
    let path = head
        .first()
        .and_then(|line| line.split(' ').nth(1))
        .unwrap_or_default()
        .to_owned();
    let start = head.iter().find_map(|line| {
        line.strip_prefix("range: bytes=")
            .and_then(|range| range.trim_end_matches('-').parse().ok())
    });
    (path, start)
}

fn answer(
    mut stream: TcpStream,
    body: &[u8],
    mode: Serve,
    index: usize,
    path: &str,
    start: Option<usize>,
    origin: &Origin,
) {
    let address = &origin.address;
    let full = |stream: &mut TcpStream, send: usize| {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(&body[..send]).unwrap();
    };
    let ranged = |stream: &mut TcpStream| match start {
        Some(start) => {
            write!(
                stream,
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{}/{}\r\nConnection: close\r\n\r\n",
                body.len() - start,
                body.len() - 1,
                body.len()
            )
            .unwrap();
            stream.write_all(&body[start..]).unwrap();
        }
        None => full(stream, body.len()),
    };
    match mode {
        Serve::IgnoreRanges => full(&mut stream, body.len()),
        Serve::DropFirstAfter(send) if index == 0 => full(&mut stream, send),
        Serve::NotFound => stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap(),
        Serve::Redirect if path == "/model" => write!(
            stream,
            "HTTP/1.1 302 Found\r\nLocation: http://{address}/cdn\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap(),
        Serve::Ranges | Serve::DropFirstAfter(_) | Serve::Redirect => ranged(&mut stream),
        Serve::Stall => {
            full(&mut stream, 1000);
            stream.flush().unwrap();
            origin.wait();
            let _ = stream.write_all(&body[1000..]);
        }
        Serve::Chunked => {
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(body).unwrap();
            stream.write_all(b"\r\n").unwrap();
            stream.flush().unwrap();
            origin.wait();
            let _ = stream.write_all(b"0\r\n\r\n");
        }
        Serve::RedirectLoop => {
            origin.wait();
            let _ = write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: http://{address}/model\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
        Serve::WrongTotal => match start {
            Some(start) => {
                write!(
                    stream,
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{}/{}\r\nConnection: close\r\n\r\n",
                    body.len() - start,
                    body.len() - 1,
                    body.len() + 1
                )
                .unwrap();
                stream.write_all(&body[start..]).unwrap();
            }
            None => full(&mut stream, body.len()),
        },
        Serve::Late => {
            origin.wait();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
        }
        Serve::Trickle => {
            full(&mut stream, 0);
            for piece in body.chunks(100) {
                stream.write_all(piece).unwrap();
                stream.flush().unwrap();
                std::thread::sleep(Duration::from_millis(15));
            }
        }
    }
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn folder() -> (tempfile::TempDir, PathBuf) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-tests");
    fs::create_dir_all(&root).unwrap();
    let dir = tempfile::tempdir_in(root).unwrap();
    let models = dir.path().join("models");
    (dir, models)
}

fn source(server: &Server, retry: Duration) -> Source {
    Source {
        url: server.url.clone(),
        bytes: 5000,
        retry,
        stall: Duration::from_secs(5),
        hosts: &["127.0.0.1"],
    }
}

fn exact(expected: Arc<Vec<u8>>) -> super::Verify {
    Box::new(move |path| {
        if fs::read(path).map_err(|e| e.to_string())? == *expected {
            Ok(())
        } else {
            Err(DIGEST_MISMATCH.into())
        }
    })
}

fn wait_for(download: &ModelDownload, done: impl Fn(&Download) -> bool) -> Download {
    settle(download, Duration::from_secs(10), done)
}

fn settle(download: &ModelDownload, limit: Duration, done: impl Fn(&Download) -> bool) -> Download {
    let deadline = Instant::now() + limit;
    loop {
        let state = download.state();
        if done(&state) {
            return state;
        }
        assert!(Instant::now() < deadline, "state stayed {state:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ready(download: &ModelDownload) {
    wait_for(download, |state| *state == Download::Ready);
}

fn eventually(done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "condition never held");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_first_run_downloads_the_whole_file_and_keeps_only_the_verified_model() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::Ranges);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    ready(&download);
    assert_eq!(fs::read(models.join("ggml-small.bin")).unwrap(), *body());
    assert!(!models.join("ggml-small.bin.part").exists());
    assert_eq!(server.requests(), ["/model -"]);
    assert_eq!(download.control(Action::Cancel), Download::Ready);
}

#[test]
fn a_slow_steady_transfer_longer_than_the_stall_limit_finishes_in_one_request() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::Trickle);
    let stall = Duration::from_millis(200);
    let started = Instant::now();
    let download = ModelDownload::open(
        models,
        Source {
            stall,
            ..source(&server, Duration::from_secs(60))
        },
        exact(body()),
    );
    ready(&download);
    assert!(started.elapsed() > stall * 2);
    assert_eq!(server.requests(), ["/model -"]);
}

#[test]
fn a_dropped_connection_waits_for_the_network_and_resumes_from_the_received_bytes() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::DropFirstAfter(1000));
    let download = ModelDownload::open(
        models,
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    assert_eq!(
        wait_for(&download, |state| matches!(
            state,
            Download::WaitingForNetwork { .. }
        )),
        Download::WaitingForNetwork {
            received: 1000,
            total: 5000
        }
    );
    download.control(Action::Start);
    ready(&download);
    assert_eq!(server.requests(), ["/model -", "/model 1000"]);
}

#[test]
fn the_network_wait_retries_on_its_own() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::DropFirstAfter(1000));
    let download = ModelDownload::open(
        models,
        source(&server, Duration::from_millis(20)),
        exact(body()),
    );
    ready(&download);
    assert_eq!(server.requests(), ["/model -", "/model 1000"]);
}

#[test]
fn a_server_that_ignores_the_range_restarts_the_file_from_zero() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin.part"), vec![0_u8; 1000]).unwrap();
    let server = serve(body(), Serve::IgnoreRanges);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    ready(&download);
    assert_eq!(fs::read(models.join("ggml-small.bin")).unwrap(), *body());
    assert_eq!(server.requests(), ["/model 1000"]);
}

#[test]
fn a_resume_asks_the_pinned_address_again_and_follows_its_redirect() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin.part"), &body()[..1000]).unwrap();
    let server = serve(body(), Serve::Redirect);
    let download = ModelDownload::open(
        models,
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    ready(&download);
    assert_eq!(server.requests(), ["/model 1000", "/cdn 1000"]);
}

#[test]
fn pause_keeps_the_partial_file_and_start_resumes_it() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::DropFirstAfter(1000));
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    wait_for(&download, |state| {
        matches!(state, Download::WaitingForNetwork { .. })
    });
    download.control(Action::Pause);
    assert_eq!(
        wait_for(&download, |state| matches!(state, Download::Paused { .. })),
        Download::Paused {
            received: 1000,
            total: 5000
        }
    );
    assert_eq!(
        fs::metadata(models.join("ggml-small.bin.part"))
            .unwrap()
            .len(),
        1000
    );
    assert_eq!(
        download.control(Action::Pause),
        Download::Paused {
            received: 1000,
            total: 5000
        }
    );
    assert_eq!(
        download.control(Action::Start),
        Download::Downloading {
            received: 1000,
            total: 5000
        }
    );
    ready(&download);
}

#[test]
fn cancel_deletes_the_partial_file_and_reports_nothing_received() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::DropFirstAfter(1000));
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    wait_for(&download, |state| {
        matches!(state, Download::WaitingForNetwork { .. })
    });
    download.control(Action::Cancel);
    assert_eq!(
        wait_for(&download, |state| matches!(state, Download::Missing { .. })),
        Download::Missing {
            received: 0,
            total: 5000
        }
    );
    assert!(!models.join("ggml-small.bin.part").exists());
}

#[test]
fn a_rejected_file_is_deleted_and_the_reason_is_shown() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::Ranges);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(Arc::new(vec![1, 2, 3])),
    );
    assert_eq!(
        wait_for(&download, |state| matches!(state, Download::Failed { .. })),
        Download::Failed {
            received: 0,
            total: 5000,
            reason: format!("{DIGEST_MISMATCH} 받은 파일은 지웠습니다.")
        }
    );
    assert!(!models.join("ggml-small.bin").exists());
    assert!(!models.join("ggml-small.bin.part").exists());
}

#[test]
fn a_missing_address_fails_instead_of_retrying() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::NotFound);
    let download = ModelDownload::open(
        models,
        source(&server, Duration::from_millis(20)),
        exact(body()),
    );
    let Download::Failed { reason, .. } =
        wait_for(&download, |state| matches!(state, Download::Failed { .. }))
    else {
        unreachable!()
    };
    assert!(reason.contains("404"), "{reason}");
    assert_eq!(server.requests(), ["/model -"]);
}

#[test]
fn a_model_left_by_an_earlier_run_is_verified_without_a_request() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin"), &*body()).unwrap();
    let server = serve(body(), Serve::NotFound);
    let download = ModelDownload::open(
        models,
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    ready(&download);
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn a_damaged_model_left_by_an_earlier_run_is_downloaded_again() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin"), [9_u8; 10]).unwrap();
    let server = serve(body(), Serve::Ranges);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    ready(&download);
    assert_eq!(fs::read(models.join("ggml-small.bin")).unwrap(), *body());
    assert_eq!(server.requests(), ["/model -"]);
}

#[test]
fn a_build_without_an_engine_reports_unavailable() {
    let download = ModelDownload::unavailable();
    assert_eq!(download.state(), Download::Unavailable);
    assert_eq!(download.control(Action::Start), Download::Unavailable);
}

#[test]
fn a_check_that_fails_for_another_reason_keeps_the_model_and_a_retry_checks_it_again() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin"), &*body()).unwrap();
    let server = serve(body(), Serve::NotFound);
    let checks = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&checks);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        Box::new(move |_| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                Err("모델 경로를 저장하지 못했습니다.".into())
            } else {
                Ok(())
            }
        }),
    );
    assert_eq!(
        wait_for(&download, |state| matches!(state, Download::Failed { .. })),
        Download::Failed {
            received: 5000,
            total: 5000,
            reason: "모델 경로를 저장하지 못했습니다.".into()
        }
    );
    assert!(models.join("ggml-small.bin").exists());
    assert_eq!(download.control(Action::Start), Download::Verifying);
    ready(&download);
    assert_eq!(checks.load(Ordering::SeqCst), 2);
    assert_eq!(server.requests(), Vec::<String>::new());
}

#[test]
fn a_cancel_after_a_kept_model_failed_its_check_deletes_that_model_too() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin"), &*body()).unwrap();
    let server = serve(body(), Serve::NotFound);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        Box::new(|_| Err("모델 경로를 저장하지 못했습니다.".into())),
    );
    wait_for(&download, |state| matches!(state, Download::Failed { .. }));
    assert_eq!(
        download.control(Action::Cancel),
        Download::Missing {
            received: 0,
            total: 5000
        }
    );
    assert!(!models.join("ggml-small.bin").exists());
}

#[test]
fn a_cancel_is_kept_when_pause_and_start_follow_before_the_transfer_sees_them() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::Stall);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    wait_for(&download, |state| {
        *state
            == Download::Downloading {
                received: 1000,
                total: 5000,
            }
    });
    download.control(Action::Cancel);
    download.control(Action::Pause);
    download.control(Action::Start);
    server.release();
    assert_eq!(
        wait_for(&download, |state| !matches!(
            state,
            Download::Downloading { .. }
        )),
        Download::Missing {
            received: 0,
            total: 5000
        }
    );
    assert!(!models.join("ggml-small.bin.part").exists());
    assert_eq!(server.requests(), ["/model -"]);
}

#[test]
fn a_pause_while_the_request_waits_keeps_the_partial_file_even_if_the_range_is_ignored() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin.part"), &body()[..1000]).unwrap();
    let server = serve(body(), Serve::Late);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    eventually(|| !server.requests().is_empty());
    download.control(Action::Pause);
    server.release();
    assert_eq!(
        wait_for(&download, |state| matches!(state, Download::Paused { .. })),
        Download::Paused {
            received: 1000,
            total: 5000
        }
    );
    assert_eq!(
        fs::read(models.join("ggml-small.bin.part")).unwrap(),
        body()[..1000]
    );
}

#[test]
fn a_range_answer_with_another_total_size_restarts_the_file_instead_of_appending() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin.part"), &body()[..1000]).unwrap();
    let server = serve(body(), Serve::WrongTotal);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    ready(&download);
    assert_eq!(fs::read(models.join("ggml-small.bin")).unwrap(), *body());
    assert_eq!(server.requests(), ["/model 1000", "/model -"]);
}

#[test]
fn a_redirect_stays_on_hugging_face_over_https_within_the_hop_limit() {
    let url = |text: &str| Url::parse(text).unwrap();
    let hugging_face = Source::pinned().hosts;
    let pinned = url(MODEL_URL);
    let from_pinned = std::slice::from_ref(&pinned);
    let cdn = url("https://us.aws.cdn.hf.co/xet-bridge-us/model");
    assert!(may_follow(&cdn, from_pinned, hugging_face));
    assert!(may_follow(
        &url("https://huggingface.co/other"),
        from_pinned,
        hugging_face
    ));
    assert!(!may_follow(
        &url("http://us.aws.cdn.hf.co/model"),
        from_pinned,
        hugging_face
    ));
    assert!(!may_follow(
        &url("https://cdn.example/model"),
        from_pinned,
        hugging_face
    ));
    assert!(!may_follow(
        &url("https://evilhf.co/model"),
        from_pinned,
        hugging_face
    ));
    assert!(!may_follow(
        &url("http://127.0.0.1/cdn"),
        &[url("http://127.0.0.1/model")],
        hugging_face
    ));
    assert!(may_follow(
        &url("http://127.0.0.1/cdn"),
        &[url("http://127.0.0.1/model")],
        &["127.0.0.1"]
    ));
    assert!(may_follow(
        &cdn,
        &vec![pinned.clone(); REDIRECTS],
        hugging_face
    ));
    assert!(!may_follow(
        &cdn,
        &vec![pinned; REDIRECTS + 1],
        hugging_face
    ));
}

#[test]
fn a_cancel_after_the_last_bytes_and_before_the_check_deletes_the_file() {
    let (_dir, models) = folder();
    let server = serve(body(), Serve::Chunked);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    wait_for(&download, |state| {
        *state
            == Download::Downloading {
                received: 5000,
                total: 5000,
            }
    });
    download.control(Action::Cancel);
    server.release();
    assert_eq!(
        wait_for(&download, |state| !matches!(
            state,
            Download::Downloading { .. }
        )),
        Download::Missing {
            received: 0,
            total: 5000
        }
    );
    assert!(!models.join("ggml-small.bin.part").exists());
    assert!(!models.join("ggml-small.bin").exists());
}

#[test]
fn a_cancel_that_meets_a_failed_request_still_deletes_the_partial_file() {
    let (_dir, models) = folder();
    fs::create_dir_all(&models).unwrap();
    fs::write(models.join("ggml-small.bin.part"), &body()[..1000]).unwrap();
    let server = serve(body(), Serve::RedirectLoop);
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    eventually(|| !server.requests().is_empty());
    download.control(Action::Cancel);
    server.release();
    assert_eq!(
        wait_for(&download, |state| !matches!(
            state,
            Download::Downloading { .. }
        )),
        Download::Missing {
            received: 0,
            total: 5000
        }
    );
    assert!(!models.join("ggml-small.bin.part").exists());
    assert!(server.requests().len() > 1);
}

#[cfg(unix)]
#[test]
fn a_cancel_that_cannot_delete_the_partial_file_reports_it_instead_of_nothing_received() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, models) = folder();
    let server = serve(body(), Serve::DropFirstAfter(1000));
    let download = ModelDownload::open(
        models.clone(),
        source(&server, Duration::from_secs(60)),
        exact(body()),
    );
    wait_for(&download, |state| {
        matches!(state, Download::WaitingForNetwork { .. })
    });
    download.control(Action::Pause);
    wait_for(&download, |state| matches!(state, Download::Paused { .. }));
    fs::set_permissions(&models, fs::Permissions::from_mode(0o555)).unwrap();
    let state = download.control(Action::Cancel);
    fs::set_permissions(&models, fs::Permissions::from_mode(0o755)).unwrap();
    let Download::Failed {
        received, reason, ..
    } = state
    else {
        panic!("{state:?}")
    };
    assert_eq!(received, 1000);
    assert!(reason.contains("지우지 못했습니다"), "{reason}");
    assert!(models.join("ggml-small.bin.part").exists());
}

/// Downloads the pinned model from Hugging Face, pauses once and resumes from the partial file,
/// then lets the runtime check its SHA-256 and record it.
///
/// Run with `SEAMONE_REAL_MODEL_DIR=<empty folder> cargo test -p seamone --features
/// desktop-whisper the_pinned_model -- --ignored`; the checked model stays in that folder.
#[test]
#[ignore = "downloads the 488 MB Whisper small model from Hugging Face into SEAMONE_REAL_MODEL_DIR"]
fn the_pinned_model_downloads_resumes_and_is_accepted_by_the_runtime() {
    const PAUSE_AFTER: u64 = 32 * 1024 * 1024;
    assert!(
        LibraryService::inference_available(),
        "build with the desktop-whisper feature"
    );
    let models =
        PathBuf::from(std::env::var("SEAMONE_REAL_MODEL_DIR").expect("SEAMONE_REAL_MODEL_DIR"));
    let model = models.join("ggml-small.bin");
    let part = models.join("ggml-small.bin.part");
    assert!(
        !model.exists() && !part.exists(),
        "SEAMONE_REAL_MODEL_DIR must not hold a model yet"
    );
    let (library, _) = folder();
    let service = Arc::new(LibraryService::open(library.path()).unwrap());
    let checker = Arc::clone(&service);
    let source = Source::pinned();
    let total = source.bytes;
    let download = ModelDownload::open(
        models,
        source,
        Box::new(move |path| checker.select_model(path)),
    );
    settle(
        &download,
        Duration::from_secs(600),
        |state| matches!(state, Download::Downloading { received, .. } if *received >= PAUSE_AFTER),
    );
    download.control(Action::Pause);
    let Download::Paused { received: kept, .. } =
        settle(&download, Duration::from_secs(120), |state| {
            matches!(state, Download::Paused { .. })
        })
    else {
        panic!("the download did not pause");
    };
    assert_eq!(fs::metadata(&part).unwrap().len(), kept);
    download.control(Action::Start);
    let deadline = Instant::now() + Duration::from_mins(30);
    loop {
        let state = download.state();
        match &state {
            Download::Ready => break,
            Download::Verifying => {}
            Download::Downloading { received, .. }
            | Download::WaitingForNetwork { received, .. }
            | Download::Paused { received, .. } => assert!(
                *received >= kept,
                "the transfer restarted at {received} instead of resuming from {kept}"
            ),
            _ => panic!("the download ended as {state:?}"),
        }
        assert!(Instant::now() < deadline, "state stayed {state:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::metadata(&model).unwrap().len(), total);
    assert!(!part.exists());
}
