// SPDX-License-Identifier: GPL-3.0

//! Small, bounded subprocess adapter for short Hugo and Git commands.

use std::{ffi::OsString, path::PathBuf, process::Stdio, time::Duration};

use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::Command,
    time,
};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_OUTPUT_LIMIT: usize = 256 * 1024;
const TRUNCATION_NOTICE: &str = "\n[output truncated]";

/// One executable invocation, with arguments kept separate from the program.
#[derive(Clone, Debug)]
pub struct CommandRequest {
    pub project_root: PathBuf,
    pub generation: u64,
    pub operation_id: u64,
    pub program: OsString,
    pub args: Vec<OsString>,
}

/// Captured result for a [`CommandRequest`].
#[derive(Clone, Debug)]
pub struct CommandResult {
    pub project_root: PathBuf,
    pub generation: u64,
    pub operation_id: u64,
    pub success: bool,
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
}

/// Run a short command off the UI thread, retaining at most 256 KiB per stream.
/// Both pipes continue to drain after their retained buffers reach the limit.
pub async fn run(request: CommandRequest) -> CommandResult {
    run_with_limits(request, DEFAULT_TIMEOUT, DEFAULT_OUTPUT_LIMIT).await
}

async fn run_with_limits(
    request: CommandRequest,
    timeout: Duration,
    output_limit: usize,
) -> CommandResult {
    let deadline = time::Instant::now() + timeout;
    let mut command = Command::new(&request.program);
    command
        .args(&request.args)
        .current_dir(&request.project_root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return result_for(
                request,
                false,
                None,
                String::new(),
                String::new(),
                Some(format!("could not start command: {error}")),
            );
        }
    };

    let stdout = child.stdout.take().expect("stdout was piped");
    let stderr = child.stderr.take().expect("stderr was piped");
    let mut stdout_reader = tokio::spawn(drain_limited(stdout, output_limit));
    let mut stderr_reader = tokio::spawn(drain_limited(stderr, output_limit));

    let (status, mut error) = match time::timeout_at(deadline, child.wait()).await {
        Ok(Ok(status)) => (Some(status), None),
        Ok(Err(wait_error)) => (
            None,
            Some(format!(
                "could not wait for command to finish: {wait_error}"
            )),
        ),
        Err(_) => {
            let kill_error = child.kill().await.err();
            let reap_error = child.wait().await.err();
            let mut message = format!("command timed out after {} seconds", timeout.as_secs_f64());
            if let Some(error) = kill_error {
                message.push_str(&format!("; could not kill child: {error}"));
            }
            if let Some(error) = reap_error {
                message.push_str(&format!("; could not reap child: {error}"));
            }
            (None, Some(message))
        }
    };

    let (stdout_result, stderr_result) = tokio::join!(
        time::timeout_at(deadline, &mut stdout_reader),
        time::timeout_at(deadline, &mut stderr_reader),
    );
    let stdout_timed_out = stdout_result.is_err();
    let stderr_timed_out = stderr_result.is_err();
    if stdout_timed_out {
        stdout_reader.abort();
    }
    if stderr_timed_out {
        stderr_reader.abort();
    }
    if stdout_timed_out || stderr_timed_out {
        let message = format!(
            "command output pipes did not close before the {} second timeout",
            timeout.as_secs_f64()
        );
        merge_error(&mut error, message);
    }
    // Reap aborted reader tasks. They are canceled immediately and cannot hold
    // this operation beyond its deadline.
    if stdout_timed_out {
        let _ = stdout_reader.await;
    }
    if stderr_timed_out {
        let _ = stderr_reader.await;
    }
    let stdout = finish_reader_result(stdout_result, "stdout", &mut error);
    let stderr = finish_reader_result(stderr_result, "stderr", &mut error);
    let stdout = format_capture(stdout);
    let stderr = format_capture(stderr);
    let success = status.as_ref().is_some_and(|status| status.success()) && error.is_none();
    let status_code = status.and_then(|status| status.code());
    result_for(request, success, status_code, stdout, stderr, error)
}

fn result_for(
    request: CommandRequest,
    success: bool,
    status: Option<i32>,
    stdout: String,
    stderr: String,
    error: Option<String>,
) -> CommandResult {
    CommandResult {
        project_root: request.project_root,
        generation: request.generation,
        operation_id: request.operation_id,
        success,
        status,
        stdout,
        stderr,
        error,
    }
}

struct CapturedOutput {
    bytes: Vec<u8>,
    truncated: bool,
}

async fn drain_limited<R: AsyncRead + Unpin>(
    mut reader: R,
    limit: usize,
) -> std::io::Result<CapturedOutput> {
    let mut bytes = Vec::with_capacity(limit.min(8192));
    let mut buffer = [0_u8; 8192];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(bytes.len());
        let retained = read.min(remaining);
        bytes.extend_from_slice(&buffer[..retained]);
        truncated |= retained < read;
    }
    Ok(CapturedOutput { bytes, truncated })
}

fn finish_reader_result(
    result: Result<
        Result<std::io::Result<CapturedOutput>, tokio::task::JoinError>,
        time::error::Elapsed,
    >,
    stream_name: &str,
    error: &mut Option<String>,
) -> CapturedOutput {
    match result {
        Ok(Ok(Ok(captured))) => captured,
        Ok(Ok(Err(read_error))) => {
            merge_error(error, format!("could not read {stream_name}: {read_error}"));
            CapturedOutput {
                bytes: Vec::new(),
                truncated: false,
            }
        }
        Ok(Err(join_error)) => {
            merge_error(
                error,
                format!("could not collect {stream_name}: {join_error}"),
            );
            CapturedOutput {
                bytes: Vec::new(),
                truncated: false,
            }
        }
        Err(_) => CapturedOutput {
            bytes: Vec::new(),
            truncated: false,
        },
    }
}

fn merge_error(error: &mut Option<String>, message: String) {
    match error {
        Some(existing) => {
            existing.push_str("; ");
            existing.push_str(&message);
        }
        None => *error = Some(message),
    }
}

fn format_capture(captured: CapturedOutput) -> String {
    let mut text = String::from_utf8_lossy(&captured.bytes).into_owned();
    if captured.truncated {
        text.push_str(TRUNCATION_NOTICE);
    }
    text
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString,
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        time::Duration,
    };

    use super::{CommandRequest, run_with_limits};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cosmic-hugo-command-test-{}-{label}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create disposable test directory");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn request(root: &std::path::Path, args: &[&str]) -> CommandRequest {
        CommandRequest {
            project_root: root.to_owned(),
            generation: 17,
            operation_id: 23,
            program: OsString::from("/bin/sh"),
            args: args.iter().map(OsString::from).collect(),
        }
    }

    #[tokio::test]
    async fn runs_with_a_spaced_working_directory_and_separate_arguments() {
        let root = TempDir::new("project with spaces");
        let result = run_with_limits(
            request(
                &root.0,
                &[
                    "-c",
                    "printf '%s|' \"$(pwd)\"; printf '%s' \"$1\"",
                    "test",
                    "argument with spaces",
                ],
            ),
            Duration::from_secs(2),
            1024,
        )
        .await;

        assert!(result.success);
        assert!(result.stdout.contains("project with spaces-"));
        assert!(result.stdout.ends_with("|argument with spaces"));
        assert_eq!(result.generation, 17);
        assert_eq!(result.operation_id, 23);
        assert_eq!(result.project_root, root.0);
    }

    #[tokio::test]
    async fn reports_missing_executable() {
        let root = TempDir::new("missing-executable");
        let mut request = request(&root.0, &[]);
        request.program = OsString::from("/definitely/not/a/real/executable");
        let result = run_with_limits(request, Duration::from_secs(2), 1024).await;

        assert!(!result.success);
        assert_eq!(result.status, None);
        assert!(
            result
                .error
                .as_deref()
                .unwrap()
                .contains("could not start command")
        );
    }

    #[tokio::test]
    async fn captures_stderr_and_nonzero_exit_status() {
        let root = TempDir::new("stderr");
        let result = run_with_limits(
            request(
                &root.0,
                &["-c", "printf 'out'; printf 'problem' >&2; exit 7"],
            ),
            Duration::from_secs(2),
            1024,
        )
        .await;

        assert!(!result.success);
        assert_eq!(result.status, Some(7));
        assert_eq!(result.stdout, "out");
        assert_eq!(result.stderr, "problem");
        assert_eq!(result.error, None);
    }

    #[tokio::test]
    async fn bounds_retained_output_and_marks_truncation() {
        let root = TempDir::new("bounded-output");
        let result = run_with_limits(
            request(
                &root.0,
                &[
                    "-c",
                    "i=0; while [ \"$i\" -lt 20000 ]; do printf x; i=$((i+1)); done",
                ],
            ),
            Duration::from_secs(2),
            128,
        )
        .await;

        assert!(result.success);
        assert!(result.stdout.starts_with(&"x".repeat(128)));
        assert!(result.stdout.ends_with("[output truncated]"));
        assert!(result.stdout.len() < 256);
    }

    #[tokio::test]
    async fn kills_and_reaps_a_timed_out_command() {
        let root = TempDir::new("timeout");
        let result = run_with_limits(
            request(&root.0, &["-c", "exec sleep 5"]),
            Duration::from_millis(40),
            1024,
        )
        .await;

        assert!(!result.success);
        assert_eq!(result.status, None);
        assert!(result.error.as_deref().unwrap().contains("timed out"));
    }

    #[tokio::test]
    async fn bounds_pipe_wait_when_a_grandchild_inherits_the_pipes() {
        let root = TempDir::new("inherited-pipes");
        let start = tokio::time::Instant::now();
        let result = run_with_limits(
            request(&root.0, &["-c", "sleep 0.25 & exit 0"]),
            Duration::from_millis(40),
            1024,
        )
        .await;

        assert!(!result.success);
        assert_eq!(result.status, Some(0));
        assert!(
            result
                .error
                .as_deref()
                .unwrap()
                .contains("output pipes did not close")
        );
        assert!(start.elapsed() < Duration::from_secs(1));
    }
}
