// SPDX-License-Identifier: GPL-3.0

//! Reuse a local preview or keep one app-owned Hugo server for the active site.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::{Child, Command},
    sync::Mutex as AsyncMutex,
    task::JoinHandle,
    time::{Instant, sleep, timeout},
};

const PORT: u16 = 1313;
const START_TIMEOUT: Duration = Duration::from_secs(30);
const LOG_LIMIT: usize = 32 * 1024;
type Log = Arc<Mutex<VecDeque<u8>>>;

#[derive(Clone, Default)]
pub struct PreviewServer {
    owned: Arc<AsyncMutex<Option<OwnedPreview>>>,
}

struct OwnedPreview {
    root: PathBuf,
    child: Child,
    log: Log,
    readers: Vec<JoinHandle<()>>,
}

impl Drop for OwnedPreview {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        for reader in &self.readers {
            reader.abort();
        }
    }
}

impl PreviewServer {
    pub async fn ensure_running(&self, root: PathBuf) -> Result<String, String> {
        self.ensure_with(root, "hugo", PORT, START_TIMEOUT).await
    }

    async fn ensure_with(
        &self,
        root: PathBuf,
        program: &str,
        port: u16,
        wait: Duration,
    ) -> Result<String, String> {
        let url = format!("http://127.0.0.1:{port}/");
        // Serialize starts so repeated Browser clicks cannot spawn duplicate servers.
        let mut owned = self.owned.lock().await;
        if owned.as_ref().is_some_and(|server| server.root != root) {
            stop_owned(&mut owned).await;
        }
        if let Some(server) = owned.as_mut() {
            match server.child.try_wait() {
                Ok(Some(_)) => {
                    stop_owned(&mut owned).await;
                }
                Ok(None) => {}
                Err(error) => {
                    stop_owned(&mut owned).await;
                    return Err(format!("Could not inspect Hugo preview: {error}"));
                }
            }
        }
        if responding(port).await {
            return Ok(url);
        }
        if owned.is_none() {
            let mut child = Command::new(program)
                .args(["server", "--buildDrafts", "--bind", "127.0.0.1", "--port"])
                .arg(port.to_string())
                .arg("--baseURL")
                .arg(&url)
                .arg("--renderToMemory")
                .current_dir(&root)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|error| {
                    format!("Could not start Hugo preview: {error}. Check that Hugo is installed.")
                })?;
            let log = Log::default();
            let readers = vec![
                capture(child.stdout.take().expect("piped stdout"), log.clone()),
                capture(child.stderr.take().expect("piped stderr"), log.clone()),
            ];
            *owned = Some(OwnedPreview {
                root,
                child,
                log,
                readers,
            });
        }
        let deadline = Instant::now() + wait;
        loop {
            if let Some(server) = owned.as_mut() {
                if let Some(status) = server
                    .child
                    .try_wait()
                    .map_err(|error| format!("Could not inspect Hugo preview: {error}"))?
                {
                    let output = stop_owned(&mut owned).await;
                    return Err(format!("Hugo preview exited ({status}).\n{output}"));
                }
            }
            if responding(port).await {
                return Ok(url);
            }
            if Instant::now() >= deadline {
                let output = stop_owned(&mut owned).await;
                return Err(format!(
                    "Hugo preview did not become ready at {url} within {} seconds.\n{output}",
                    wait.as_secs()
                ));
            }
            sleep(Duration::from_millis(150)).await;
        }
    }

    /// Never stop an externally started server or a newer project's server.
    pub async fn stop_project(&self, root: &Path) {
        let mut owned = self.owned.lock().await;
        if owned.as_ref().is_some_and(|server| server.root == root) {
            stop_owned(&mut owned).await;
        }
    }

    pub async fn stop(&self) {
        let mut owned = self.owned.lock().await;
        stop_owned(&mut owned).await;
    }
}

async fn responding(port: u16) -> bool {
    let probe = async {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        stream
            .write_all(
                format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .ok()?;
        let mut buf = [0u8; 64];
        let n = stream.read(&mut buf).await.ok()?;
        let line = std::str::from_utf8(&buf[..n]).ok()?;
        let status = line.split_whitespace().nth(1)?.parse::<u16>().ok()?;
        Some(status < 500)
    };
    timeout(Duration::from_millis(500), probe)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

fn capture(mut reader: impl AsyncRead + Unpin + Send + 'static, log: Log) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut buffer = [0u8; 4096];
        while let Ok(count) = reader.read(&mut buffer).await {
            if count == 0 {
                break;
            }
            let mut output = log
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            output.extend(&buffer[..count]);
            while output.len() > LOG_LIMIT {
                output.pop_front();
            }
        }
    })
}

async fn stop_owned(owned: &mut Option<OwnedPreview>) -> String {
    let Some(mut server) = owned.take() else {
        return String::new();
    };
    let _ = timeout(Duration::from_secs(2), server.child.kill()).await;
    for reader in &mut server.readers {
        if timeout(Duration::from_millis(250), &mut *reader)
            .await
            .is_err()
        {
            reader.abort();
        }
    }
    let bytes: Vec<_> = server
        .log
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .copied()
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        net::TcpListener,
        os::unix::fs::PermissionsExt,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    struct Site(PathBuf);
    impl Site {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "cosmic preview {} {}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn script(&self, contents: &str) -> String {
            let path = self.0.join("test-server");
            fs::write(&path, contents).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
            path.to_str().unwrap().into()
        }
    }
    impl Drop for Site {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }
    const SERVER: &str = r#"#!/usr/bin/env python3
import http.server, pathlib, sys, time
with pathlib.Path('starts').open('a') as f: f.write('s')
time.sleep(0.2)
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header('Content-Length', '0')
        self.end_headers()
    def log_message(self, *args): pass
port = int(sys.argv[sys.argv.index('--port') + 1])
http.server.HTTPServer(('127.0.0.1', port), Handler).serve_forever()
"#;
    async fn ready(url: &str) -> bool {
        let port = url
            .trim_start_matches("http://127.0.0.1:")
            .trim_end_matches('/')
            .parse::<u16>()
            .unwrap();
        for _ in 0..50 {
            if responding(port).await {
                return true;
            }
            sleep(Duration::from_millis(50)).await;
        }
        false
    }

    #[tokio::test]
    async fn starts_waits_and_reuses_one_owned_server() {
        let site = Site::new();
        let program = site.script(SERVER);
        let port = free_port();
        let manager = PreviewServer::default();
        let url = manager
            .ensure_with(site.0.clone(), &program, port, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(ready(&url).await);
        let pid = manager.owned.lock().await.as_ref().unwrap().child.id();
        assert_eq!(
            manager
                .ensure_with(site.0.clone(), &program, port, Duration::from_secs(5))
                .await
                .unwrap(),
            url
        );
        assert_eq!(manager.owned.lock().await.as_ref().unwrap().child.id(), pid);
        assert_eq!(fs::read_to_string(site.0.join("starts")).unwrap(), "s");
        manager.stop().await;
        assert!(manager.owned.lock().await.is_none());
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    }

    #[tokio::test]
    async fn reuses_external_server_without_owning_or_stopping_it() {
        let site = Site::new();
        let program = site.script(SERVER);
        let port = free_port();
        let mut external = Command::new(program)
            .arg("--port")
            .arg(port.to_string())
            .current_dir(&site.0)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let url = format!("http://127.0.0.1:{port}/");
        assert!(ready(&url).await);
        let manager = PreviewServer::default();
        assert_eq!(
            manager
                .ensure_with(
                    site.0.clone(),
                    "/missing/hugo",
                    port,
                    Duration::from_secs(5)
                )
                .await
                .unwrap(),
            url
        );
        assert!(manager.owned.lock().await.is_none());
        manager.stop().await;
        assert!(external.try_wait().unwrap().is_none());
        external.kill().await.unwrap();
    }

    #[tokio::test]
    async fn changing_project_stops_only_the_previous_owned_server() {
        let first = Site::new();
        let second = Site::new();
        let program = first.script(SERVER);
        let port = free_port();
        let manager = PreviewServer::default();
        manager
            .ensure_with(first.0.clone(), &program, port, Duration::from_secs(5))
            .await
            .unwrap();
        manager
            .ensure_with(second.0.clone(), &program, port, Duration::from_secs(5))
            .await
            .unwrap();
        manager.stop_project(&first.0).await;
        assert_eq!(manager.owned.lock().await.as_ref().unwrap().root, second.0);
        manager.stop().await;
        assert_eq!(fs::read_to_string(first.0.join("starts")).unwrap(), "s");
        assert_eq!(fs::read_to_string(second.0.join("starts")).unwrap(), "s");
    }

    #[tokio::test]
    async fn startup_errors_include_output_and_clear_owned_child() {
        let site = Site::new();
        let program = site.script("#!/bin/sh\necho 'synthetic Hugo error' >&2\nexit 7\n");
        let manager = PreviewServer::default();
        let error = manager
            .ensure_with(
                site.0.clone(),
                &program,
                free_port(),
                Duration::from_secs(5),
            )
            .await
            .unwrap_err();
        assert!(error.contains("synthetic Hugo error"), "{error}");
        assert!(manager.owned.lock().await.is_none());
        assert!(
            manager
                .ensure_with(
                    site.0.clone(),
                    "/missing/hugo",
                    free_port(),
                    Duration::from_secs(1)
                )
                .await
                .unwrap_err()
                .contains("Could not start")
        );
    }

    #[tokio::test]
    async fn timeout_stops_the_owned_child() {
        let site = Site::new();
        let program = site.script("#!/usr/bin/env python3\nimport time\ntime.sleep(60)\n");
        let manager = PreviewServer::default();
        let error = manager
            .ensure_with(
                site.0.clone(),
                &program,
                free_port(),
                Duration::from_millis(200),
            )
            .await
            .unwrap_err();
        assert!(error.contains("did not become ready"), "{error}");
        assert!(manager.owned.lock().await.is_none());
    }
    #[tokio::test]
    #[ignore = "requires installed Hugo; creates a disposable site inside the repository for Snap access"]
    async fn installed_hugo_starts_serves_and_stops() {
        let site = Site(
            std::env::current_dir()
                .unwrap()
                .join(format!(".hugo-preview-check-{}", std::process::id())),
        );
        fs::create_dir_all(site.0.join("content/posts")).unwrap();
        fs::create_dir_all(site.0.join("layouts")).unwrap();
        fs::write(site.0.join("hugo.toml"), "title = 'Preview test'\n").unwrap();
        fs::write(
            site.0.join("layouts/index.html"),
            "<!doctype html><html><body>Hugo preview is ready</body></html>",
        )
        .unwrap();
        let manager = PreviewServer::default();
        let port = free_port();
        let url = manager
            .ensure_with(site.0.clone(), "hugo", port, Duration::from_secs(10))
            .await
            .unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(
                format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        let mut body = String::new();
        stream.read_to_string(&mut body).await.unwrap();
        assert!(body.contains("Hugo preview is ready"), "{body}");
        assert!(url.contains(&port.to_string()));
        manager.stop().await;
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    }
}
