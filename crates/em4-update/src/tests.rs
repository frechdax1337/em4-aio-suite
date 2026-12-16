//! End-to-end tests against a tiny local HTTP server standing in for GitHub.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use super::*;

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

struct Server {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    routes: Routes,
    hits: Arc<Mutex<Vec<String>>>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let routes: Routes = Arc::default();
        let hits: Arc<Mutex<Vec<String>>> = Arc::default();
        let thread = {
            let (stop, routes, hits) = (stop.clone(), routes.clone(), hits.clone());
            thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(stream) = stream {
                        serve(stream, &routes, &hits);
                    }
                }
            })
        };
        Server {
            addr,
            stop,
            routes,
            hits,
            thread: Some(thread),
        }
    }

    fn base(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn route(&self, path: &str, status: u16, body: impl Into<Vec<u8>>) {
        self.routes
            .lock()
            .unwrap()
            .insert(path.to_owned(), (status, body.into()));
    }

    fn hits(&self) -> Vec<String> {
        self.hits.lock().unwrap().clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(
    mut stream: TcpStream,
    routes: &Mutex<HashMap<String, (u16, Vec<u8>)>>,
    hits: &Mutex<Vec<String>>,
) {
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => request.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&request);
    let path = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_owned();
    hits.lock().unwrap().push(path.clone());
    let (status, body) = routes
        .lock()
        .unwrap()
        .get(&path)
        .cloned()
        .unwrap_or((404, b"not found".to_vec()));
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
}

fn hash_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    sums::hex(&Sha256::digest(bytes))
}

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// A feed with one release `v0.3.0` whose installer is `payload`.
fn feed(server: &Server, payload: &[u8], listed_hash: &str, announced_size: u64) {
    let base = server.base();
    let name = "em4-aio-suite-v0.3.0-setup.exe";
    let releases = format!(
        r#"[{{"tag_name":"v0.3.0","html_url":"{base}/page","body":"n","assets":[
            {{"name":"{name}","browser_download_url":"{base}/download/v0.3.0/{name}","size":{announced_size}}},
            {{"name":"SHA256SUMS.txt","browser_download_url":"{base}/download/v0.3.0/SHA256SUMS.txt","size":0}}]}}]"#
    );
    server.route("/repos/o/r/releases?per_page=30", 200, releases);
    server.route(&format!("/download/v0.3.0/{name}"), 200, payload);
    server.route(
        "/download/v0.3.0/SHA256SUMS.txt",
        200,
        format!("{listed_hash}  {name}\n"),
    );
}

fn updater(server: &Server, current: &str) -> Updater {
    Updater::new(Source::local_test_server(&server.base()), v(current))
}

#[test]
fn check_finds_the_newer_release() {
    let server = Server::start();
    feed(&server, b"payload", &hash_of(b"payload"), 7);
    let update = updater(&server, "0.2.0").check().unwrap().unwrap();
    assert_eq!(update.version, v("0.3.0"));
    assert!(update.installer.is_some() && update.checksums.is_some());
}

#[test]
fn check_reports_nothing_when_up_to_date() {
    let server = Server::start();
    feed(&server, b"payload", &hash_of(b"payload"), 7);
    assert_eq!(updater(&server, "0.3.0").check().unwrap(), None);
}

#[test]
fn http_errors_are_mapped() {
    let server = Server::start();
    server.route("/repos/o/r/releases?per_page=30", 403, "limit");
    assert!(matches!(
        updater(&server, "0.2.0").check(),
        Err(Error::RateLimited)
    ));
    server.route("/repos/o/r/releases?per_page=30", 500, "boom");
    assert!(matches!(
        updater(&server, "0.2.0").check(),
        Err(Error::Status(500))
    ));
}

#[test]
fn verified_download_lands_under_its_final_name() {
    let server = Server::start();
    let payload = vec![7u8; 100_000];
    feed(&server, &payload, &hash_of(&payload), payload.len() as u64);
    let updater = updater(&server, "0.2.0");
    let update = updater.check().unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();

    let mut last = (0, 0);
    let path = updater
        .download_installer(&update, dir.path(), &mut |done, total| last = (done, total))
        .unwrap();

    assert_eq!(path, dir.path().join("em4-aio-suite-v0.3.0-setup.exe"));
    assert_eq!(fs::read(&path).unwrap(), payload);
    assert_eq!(last, (100_000, 100_000));
    let names: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(names.len(), 1, "no .part file left");
}

#[test]
fn wrong_checksum_deletes_the_download() {
    let server = Server::start();
    feed(&server, b"tampered", &hash_of(b"original"), 8);
    let updater = updater(&server, "0.2.0");
    let update = updater.check().unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();

    let err = updater
        .download_installer(&update, dir.path(), &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, Error::ChecksumMismatch { .. }), "{err}");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn size_that_differs_from_the_announcement_is_refused() {
    let server = Server::start();
    // announced 4 bytes, delivered 8
    feed(&server, b"12345678", &hash_of(b"12345678"), 4);
    let updater = updater(&server, "0.2.0");
    let update = updater.check().unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let err = updater
        .download_installer(&update, dir.path(), &mut |_, _| {})
        .unwrap_err();
    assert!(
        matches!(err, Error::BadSize { .. } | Error::Network(_)),
        "{err}"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn checksum_file_must_list_the_installer() {
    let server = Server::start();
    feed(&server, b"payload", &hash_of(b"payload"), 7);
    server.route(
        "/download/v0.3.0/SHA256SUMS.txt",
        200,
        format!("{}  other-file.zip\n", hash_of(b"payload")),
    );
    let updater = updater(&server, "0.2.0");
    let update = updater.check().unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let err = updater
        .download_installer(&update, dir.path(), &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, Error::NoChecksum), "{err}");
    assert!(
        !server.hits().iter().any(|p| p.ends_with("-setup.exe")),
        "the installer must not even be fetched without a checksum"
    );
}

#[test]
fn urls_outside_the_release_downloads_are_refused() {
    let server = Server::start();
    feed(&server, b"payload", &hash_of(b"payload"), 7);
    let updater = updater(&server, "0.2.0");
    let mut update = updater.check().unwrap().unwrap();
    update.installer.as_mut().unwrap().url = format!("{}/elsewhere/setup.exe", server.base());
    let dir = tempfile::tempdir().unwrap();
    let err = updater
        .download_installer(&update, dir.path(), &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, Error::UntrustedUrl(_)), "{err}");
    assert!(server.hits().iter().all(|p| !p.starts_with("/elsewhere")));
}

#[test]
fn asset_names_cannot_escape_the_target_folder() {
    let server = Server::start();
    feed(&server, b"payload", &hash_of(b"payload"), 7);
    let updater = updater(&server, "0.2.0");
    let mut update = updater.check().unwrap().unwrap();
    update.installer.as_mut().unwrap().name = "..\\evil-setup.exe".to_owned();
    let dir = tempfile::tempdir().unwrap();
    let err = updater
        .download_installer(&update, dir.path(), &mut |_, _| {})
        .unwrap_err();
    assert!(matches!(err, Error::UntrustedUrl(_)), "{err}");
}

#[test]
fn release_without_installer_cannot_be_downloaded() {
    let server = Server::start();
    server.route(
        "/repos/o/r/releases?per_page=30",
        200,
        r#"[{"tag_name":"v0.3.0","html_url":"x","assets":[]}]"#,
    );
    let updater = updater(&server, "0.2.0");
    let update = updater.check().unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        updater.download_installer(&update, dir.path(), &mut |_, _| {}),
        Err(Error::NoInstaller)
    ));
}

#[test]
fn prereleases_follow_the_running_version() {
    let beta = Updater::new(Source::github("o/r"), v("0.2.0-beta.1"));
    assert!(beta.include_prereleases);
    let stable = Updater::new(Source::github("o/r"), v("0.2.0"));
    assert!(!stable.include_prereleases);
    assert!(stable.with_prereleases(true).include_prereleases);
}

#[test]
fn github_source_only_trusts_its_own_release_downloads() {
    let updater = Updater::new(Source::github("owner/repo"), v("0.1.0"));
    assert!(
        updater
            .check_url("https://github.com/owner/repo/releases/download/v1/a-setup.exe")
            .is_ok()
    );
    for bad in [
        "https://github.com/other/repo/releases/download/v1/a-setup.exe",
        "https://github.com.evil.example/owner/repo/releases/download/v1/a",
        "http://github.com/owner/repo/releases/download/v1/a",
        "https://example.com/a-setup.exe",
    ] {
        assert!(updater.check_url(bad).is_err(), "{bad}");
    }
}

/// Talks to the real GitHub API (read-only). Run by hand: `cargo test -p em4-update -- --ignored`.
#[test]
#[ignore = "needs network access"]
fn the_real_release_list_is_understood() {
    let updater = Updater::new(Source::github("frechdax1337/em4-aio-suite"), v("0.0.1"))
        .with_prereleases(true);
    let update = updater.check().unwrap().expect("the project has releases");
    assert!(update.tag.starts_with('v'), "{}", update.tag);
    assert!(update.version >= v("0.2.0-beta.2"), "{}", update.version);
    assert!(
        update
            .page_url
            .starts_with("https://github.com/frechdax1337/em4-aio-suite/")
    );
    println!(
        "newest release: {} (installer: {:?})",
        update.tag,
        update.installer.map(|a| a.name)
    );

    // a stable client never sees pre-releases
    let stable = Updater::new(Source::github("frechdax1337/em4-aio-suite"), v("0.0.1"));
    if let Some(update) = stable.check().unwrap() {
        assert!(!update.prerelease);
    }
}
