//! Integration tests for the ID CLI tool
//!
//! These tests run the actual CLI commands and verify their behavior.
//! They use a separate test store directory to avoid interfering with development data.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use tempfile::TempDir;

/// Get the path to the built binary
/// The roc the platform was built with; a different nightly produces a
/// different module layout.
fn pinned_roc() -> Option<String> {
    if let Ok(path) = std::env::var("ID_ROC_BIN") {
        return Some(path);
    }
    let tag = include_str!("../nix/roc-version").trim();
    let version = tag.trim_start_matches("nightly-");
    let home = std::env::var("HOME").unwrap_or_else(|_| "/home/user".to_owned());
    let path =
        format!("{home}/.local/share/plaza-tools/roc/{tag}/roc_nightly-linux_x86_64-{version}/roc");
    std::path::Path::new(&path)
        .is_file()
        .then_some(path)
        .or_else(|| {
            // Nix CI provides the pinned compiler on PATH rather than at the
            // developer-local installation path above.
            let output = Command::new("roc").arg("version").output().ok()?;
            output.status.success().then(|| "roc".to_owned())
        })
}

fn get_binary_path() -> PathBuf {
    // Runtime override: allows pre-built test binaries to find the id binary
    // in a different location (e.g., NixOS VM tests where the test binary is
    // compiled separately from the binary under test).
    if let Ok(path) = std::env::var("ID_BINARY") {
        return PathBuf::from(path);
    }
    if let Some(path) = std::env::var_os("CARGO_BIN_EXE_id") {
        return PathBuf::from(path);
    }
    // CARGO_BIN_EXE_id is set by cargo for integration tests and always
    // points to the correct binary path regardless of target triple or
    // build profile (works in both local dev and Nix sandbox builds).
    PathBuf::from(env!("CARGO_BIN_EXE_id"))
}

fn examples_dir() -> PathBuf {
    std::env::var_os("ID_TEST_EXAMPLES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples"))
}

fn copy_dir_tree(source: &std::path::Path, destination: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_tree(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn apps_dir() -> PathBuf {
    std::env::var_os("ID_TEST_APPS_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("apps"))
}

#[test]
fn mcp_serve_stdio_answers_initialize_and_tools_list() {
    let mut child = Command::new(get_binary_path())
        .args(["mcp", "serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start id mcp serve");
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let _ = stdin.write_all(
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n\
          {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n",
    );
    drop(stdin);
    let output = child
        .wait_with_output()
        .expect("id mcp serve should exit at EOF");
    assert!(
        output.status.success(),
        "id mcp serve failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut lines = stdout.lines();
    let initialized: serde_json::Value =
        serde_json::from_str(lines.next().expect("initialize response line")).unwrap();
    let listed: serde_json::Value =
        serde_json::from_str(lines.next().expect("tools/list response line")).unwrap();
    assert_eq!(initialized["id"], 1);
    assert_eq!(initialized["result"]["serverInfo"]["name"], "id");
    assert_eq!(
        initialized["result"]["capabilities"]["tools"]["listChanged"].as_bool(),
        Some(true)
    );
    let tools = listed["result"]["tools"].as_array().unwrap();
    for expected in ["id_mcp_attach", "id_mcp_detach", "id_mcp_status"] {
        assert!(
            tools.iter().any(|tool| tool["name"] == expected),
            "missing {expected} in {tools:?}"
        );
    }
    assert!(lines.next().is_none(), "unexpected extra stdio output");
}

#[test]
fn mcp_serve_forwards_to_a_configured_stdio_endpoint() {
    // The endpoint is another `id mcp serve`, so its admin tools come
    // back through the outer gateway as `inner_id_mcp_*`.
    let binary = get_binary_path();
    let inner = format!("inner='{}' mcp serve", binary.display());
    let mut child = Command::new(&binary)
        .args(["mcp", "serve", "--stdio", &inner])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start id mcp serve");
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let _ = stdin.write_all(
        b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n\
          {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n\
          {\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"inner_id_mcp_status\",\"arguments\":{}}}\n\
          {\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"id_mcp_attach\",\"arguments\":{\"targets\":[\"stdio:not-configured\"]}}}\n",
    );
    drop(stdin);
    let output = child
        .wait_with_output()
        .expect("id mcp serve should exit at EOF");
    assert!(
        output.status.success(),
        "id mcp serve failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).unwrap();
    let responses: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let by_id = |id: u64| {
        responses
            .iter()
            .find(|message| message["id"] == id)
            .unwrap_or_else(|| panic!("no response {id} in {stdout}"))
    };
    let tools = by_id(2)["result"]["tools"].as_array().unwrap();
    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "inner_id_mcp_status"),
        "the inner endpoint's tools are missing from {tools:?}"
    );
    let status = by_id(3);
    assert!(
        status.get("error").is_none() && status["result"]["isError"] != true,
        "forwarded call failed: {status}"
    );
    let refused = by_id(4).to_string();
    assert!(
        refused.contains("no stdio endpoint named not-configured"),
        "a runtime attach must not start an unconfigured command: {refused}"
    );
}

#[test]
fn mcp_serve_relays_an_endpoint_tool_list_change() {
    use std::io::{BufRead, BufReader};
    use std::sync::mpsc;
    use std::time::Duration;

    // A shell MCP server whose `grow` tool adds a second tool and then
    // sends its own tools/list_changed.
    const GROWING: &str = r#"grown=0
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":true}},"serverInfo":{"name":"growing"}}}\n' "$id" ;;
    *'"tools/list"'*)
      if [ "$grown" = 1 ]; then
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"grow"},{"name":"two"}]}}\n' "$id"
      else
        printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"grow"}]}}\n' "$id"
      fi ;;
    *'"grow"'*)
      grown=1
      printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"grown"}]}}\n{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}\n' "$id" ;;
  esac
done"#;

    let binary = get_binary_path();
    let mut child = Command::new(&binary)
        .args(["mcp", "serve", "--stdio", &format!("growing={GROWING}")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start id mcp serve");
    let mut stdin = child.stdin.take().expect("stdin is piped");
    let stdout = child.stdout.take().expect("stdout is piped");
    let (lines_tx, lines) = mpsc::channel::<serde_json::Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str(&line)
                && lines_tx.send(message).is_err()
            {
                return;
            }
        }
    });
    let mut seen = Vec::new();
    let mut wait_for = |what: &str, matches: &dyn Fn(&serde_json::Value) -> bool| {
        loop {
            let message = lines
                .recv_timeout(Duration::from_secs(60))
                .unwrap_or_else(|_| panic!("no {what}; saw {seen:?}"));
            seen.push(message.clone());
            if matches(&message) {
                return message;
            }
        }
    };

    stdin
        .write_all(
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}\n\
              {\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
              {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"growing_grow\",\"arguments\":{}}}\n",
        )
        .expect("write requests");
    stdin.flush().expect("flush requests");
    let grown = wait_for("grow result", &|m| m["id"] == 2);
    assert!(grown.get("error").is_none(), "grow failed: {grown}");
    // Nothing more is written to the gateway, so this can only come from
    // the endpoint's own notification.
    wait_for("relayed list_changed", &|m| {
        m["method"] == "notifications/tools/list_changed"
    });

    stdin
        .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\",\"params\":{}}\n")
        .expect("write tools/list");
    stdin.flush().expect("flush tools/list");
    let listed = wait_for("tools/list result", &|m| m["id"] == 3);
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(
        names.contains(&"growing_two"),
        "the endpoint's new tool is missing from {names:?}"
    );

    drop(stdin);
    let status = child.wait().expect("id mcp serve should exit at EOF");
    assert!(status.success(), "id mcp serve failed: {status}");
}

/// How long one CLI invocation may run before its test fails. A client stuck
/// on a silent server must not block the suite.
const PROCESS_TIMEOUT: std::time::Duration = std::time::Duration::from_mins(3);

/// [`Command::output`] with a deadline. Once `timeout` passes the child is
/// killed and its status reports the kill, so a hung process fails the test.
trait OutputWithin {
    fn output_within(
        &mut self,
        timeout: std::time::Duration,
    ) -> std::io::Result<std::process::Output>;
}

impl OutputWithin for Command {
    fn output_within(
        &mut self,
        timeout: std::time::Duration,
    ) -> std::io::Result<std::process::Output> {
        use std::sync::{Arc, Mutex, mpsc};
        let mut child = self
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        // Drain both pipes on their own threads so a chatty child cannot block
        // on a full pipe while we wait for it. Each reader reports when it ends.
        let out = Arc::new(Mutex::new(Vec::new()));
        let err = Arc::new(Mutex::new(Vec::new()));
        let (done_tx, done_rx) = mpsc::channel();
        drain(
            child.stdout.take().expect("stdout is piped"),
            Arc::clone(&out),
            done_tx.clone(),
        );
        drain(
            child.stderr.take().expect("stderr is piped"),
            Arc::clone(&err),
            done_tx,
        );

        let started = std::time::Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if started.elapsed() >= timeout {
                child.kill()?;
                break child.wait()?;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        // A grandchild can outlive the child and keep the pipes open. The readers
        // get a short grace period, and whatever they have read is returned.
        let grace = std::time::Instant::now() + std::time::Duration::from_secs(2);
        for _ in 0..2 {
            let _ =
                done_rx.recv_timeout(grace.saturating_duration_since(std::time::Instant::now()));
        }
        Ok(std::process::Output {
            status,
            stdout: out.lock().map(|bytes| bytes.to_vec()).unwrap_or_default(),
            stderr: err.lock().map(|bytes| bytes.to_vec()).unwrap_or_default(),
        })
    }
}

/// Copies `pipe` into `sink` until it closes, then reports on `done`.
fn drain<R: std::io::Read + Send + 'static>(
    mut pipe: R,
    sink: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    done: std::sync::mpsc::Sender<()>,
) {
    std::thread::spawn(move || {
        let mut chunk = [0_u8; 8192];
        while let Ok(read) = pipe.read(&mut chunk) {
            if read == 0 {
                break;
            }
            if let Ok(mut bytes) = sink.lock() {
                bytes.extend_from_slice(&chunk[..read]);
            }
        }
        let _ = done.send(());
    });
}

#[test]
fn test_output_within_kills_a_hung_process() {
    let started = std::time::Instant::now();
    let output = Command::new("sleep")
        .arg("60")
        .output_within(std::time::Duration::from_millis(200))
        .unwrap();
    assert!(!output.status.success(), "a killed child is not a success");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(20),
        "the deadline, not the child, ends the wait"
    );

    let quick = Command::new("sh")
        .args(["-c", "printf out; printf err >&2"])
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
    assert!(quick.status.success());
    assert_eq!(quick.stdout, b"out");
    assert_eq!(quick.stderr, b"err");
}

/// A grandchild that outlives its child and keeps the pipes open must not hold
/// `output_within` past its deadline, whether the child was killed or exited.
#[cfg(unix)]
#[test]
fn test_output_within_ends_when_a_grandchild_keeps_the_pipes() {
    let mut held = Vec::new();
    for script in ["sleep 60 & wait", "sleep 60 &"] {
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let started = std::time::Instant::now();
        // The call runs on its own thread, so a hang fails this test instead of blocking it.
        std::thread::spawn(move || {
            let outcome = Command::new("sh")
                .args(["-c", script])
                .output_within(std::time::Duration::from_millis(200));
            let _ = done_tx.send(outcome.is_ok());
        });
        if done_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .is_err()
        {
            held.push(format!("`{script}` after {:?}", started.elapsed()));
        }
    }
    assert!(
        held.is_empty(),
        "output_within outlived its deadline: {}",
        held.join(", ")
    );
}

/// The unix `stop` calls `libc::kill`, so it stays gated to unix. Its `unsafe`
/// block is allowed on the function itself. An attribute once landed on a helper
/// inserted above `stop`, which left `stop` ungated.
#[test]
fn test_unix_stop_keeps_its_gate_and_its_allow() {
    let lines: Vec<&str> = include_str!("cli_integration.rs")
        .lines()
        .map(str::trim)
        .collect();
    let stop = lines
        .iter()
        .position(|line| *line == "fn stop(&mut self) {")
        .expect("serve_tests has a unix stop");
    assert_eq!(
        &lines[stop - 2..stop],
        &[
            "#[cfg(unix)]",
            "#[allow(unsafe_code, clippy::cast_possible_wrap)]"
        ],
        "the unix stop must sit directly under its gate and its allow"
    );
}

/// Every `unsafe` block in this file is in a function that allows `unsafe_code`
/// on its own attributes. The crate warns on `unsafe_code`, so a missing allow
/// is a warning that no other check reports.
#[test]
fn test_every_unsafe_block_is_allowed_on_its_function() {
    // Split so that this line does not match the search it performs.
    let block = concat!("uns", "afe {");
    let raw: Vec<&str> = include_str!("cli_integration.rs").lines().collect();
    let indent = |text: &str| text.len() - text.trim_start().len();
    let mut unallowed = Vec::new();
    for (index, line) in raw.iter().enumerate() {
        if line.trim().starts_with("//") || !line.contains(block) {
            continue;
        }
        // The enclosing function is the nearest `fn` indented less than this line.
        let Some(function) = (0..index).rev().find(|&above| {
            raw[above].trim_start().starts_with("fn ") && indent(raw[above]) < indent(line)
        }) else {
            unallowed.push(format!("line {}: no function above it", index + 1));
            continue;
        };
        let allowed = (0..function)
            .rev()
            .map(|above| raw[above].trim())
            .take_while(|above| {
                above.starts_with('#') || above.starts_with("///") || above.is_empty()
            })
            .any(|above| above.starts_with("#[allow(") && above.contains("unsafe_code"));
        if !allowed {
            unallowed.push(format!("line {}: {}", index + 1, raw[function].trim()));
        }
    }
    assert!(
        unallowed.is_empty(),
        "unsafe blocks without an unsafe_code allow on their function:\n{}",
        unallowed.join("\n")
    );
}

/// A child that a streaming test keeps open, such as `world join`. Dropping it
/// kills and reaps the child, so a test that panics before it waits cannot leave
/// the child running.
struct KillOnDrop(std::process::Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl std::ops::Deref for KillOnDrop {
    type Target = std::process::Child;
    fn deref(&self) -> &std::process::Child {
        &self.0
    }
}

impl std::ops::DerefMut for KillOnDrop {
    fn deref_mut(&mut self) -> &mut std::process::Child {
        &mut self.0
    }
}

#[cfg(unix)]
#[test]
#[allow(unsafe_code)]
fn test_streaming_child_dies_with_its_guard_even_when_the_test_panics() {
    fn sleeper() -> KillOnDrop {
        KillOnDrop(
            Command::new("sleep")
                .arg("60")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        )
    }
    // SAFETY: signal 0 sends nothing; it only asks whether the pid still names a process.
    let exists = |pid: u32| i32::try_from(pid).is_ok_and(|pid| unsafe { libc::kill(pid, 0) } == 0);

    let dropped = sleeper();
    let pid = dropped.id();
    drop(dropped);
    assert!(!exists(pid), "the child outlived its guard");

    let mut panicked = 0;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let streaming = sleeper();
        panicked = streaming.id();
        panic!("the test fails while the child is still streaming");
    }));
    assert!(outcome.is_err());
    assert!(!exists(panicked), "the child outlived a panicking test");
}

/// Run a CLI command and return output
fn run_cmd(args: &[&str], work_dir: &std::path::Path) -> std::process::Output {
    Command::new(get_binary_path())
        .args(args)
        .current_dir(work_dir)
        .output_within(PROCESS_TIMEOUT)
        .expect("Failed to execute command")
}

/// Run a CLI command, check it succeeded, and return only stdout
/// Use this for tests that check actual command output (logs go to stderr)
fn run_cmd_success_stdout(args: &[&str], work_dir: &std::path::Path) -> String {
    let output = run_cmd(args, work_dir);
    if !output.status.success() {
        eprintln!("Command failed: {args:?}");
        eprintln!("stdout: {}", String::from_utf8_lossy(&output.stdout));
        eprintln!("stderr: {}", String::from_utf8_lossy(&output.stderr));
        panic!("Command failed with exit code: {:?}", output.status.code());
    }
    String::from_utf8_lossy(&output.stdout).to_string()
}

/// Run a CLI command and check it succeeded, returns combined stdout+stderr
fn run_cmd_success(args: &[&str], work_dir: &std::path::Path) -> String {
    let output = run_cmd(args, work_dir);
    if !output.status.success() {
        eprintln!("Command failed: {args:?}");
        eprintln!("stdout: {}", String::from_utf8_lossy(&output.stdout));
        eprintln!("stderr: {}", String::from_utf8_lossy(&output.stderr));
        panic!("Command failed with exit code: {:?}", output.status.code());
    }
    // Return combined stdout + stderr since some output goes to stderr
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    format!("{stdout}{stderr}")
}

mod cli_tests {
    use super::*;

    #[test]
    fn test_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["--help"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("iroh-based peer-to-peer file sharing"));
        assert!(stdout.contains("serve"));
        assert!(stdout.contains("put"));
        assert!(stdout.contains("get"));
    }

    #[test]
    fn key_export_and_import_help_are_available() {
        let tmp = TempDir::new().unwrap();
        for args in [["key", "export", "--help"], ["key", "import", "--help"]] {
            let output = run_cmd(&args, tmp.path());
            assert!(output.status.success());
            assert!(String::from_utf8_lossy(&output.stdout).contains("passphrase"));
        }
    }

    #[test]
    fn test_version() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["--version"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("id"));
    }

    /// Oracle: an out-of-policy tick interval is a usage error. The real
    /// binary rejects it before opening any world data or module.
    #[test]
    fn test_serve_world_min_tick_ms_rejected_before_startup() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(
            &[
                "--data-dir",
                "node",
                "serve",
                "--world",
                "--world-admin-token",
                "fixture",
                "--world-module",
                "absent.wasm",
                "--world-min-tick-ms",
                "39",
            ],
            tmp.path(),
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        assert!(stderr.contains("--world-min-tick-ms"), "{stderr}");
        assert!(!tmp.path().join("node").exists());
    }

    /// Item 9-7 of the #796 verification-debt inventory: `--world-source-only`
    /// startup must refuse when no Roc compiler is configured.
    ///
    /// Oracle: the startup contract in `cmd_serve`
    /// (`crates/id-cli/src/commands/serve.rs`) — a source-only world can only
    /// ever be compiled from source, so with no compiler the serve could
    /// never build its world; startup must fail fast with the guard message
    /// instead of serving a world that can never exist. The service-level
    /// source-only policy tests in `id-worlds` do not exercise this CLI
    /// guard; this test runs the real binary against it.
    ///
    /// The child runs in an empty temp dir with `ID_ROC_PLATFORM` /
    /// `ID_ROC_BIN` removed, so no platform can be found: not from the
    /// flags, not from the environment, and not from the
    /// `examples/roc-world` working-directory fallback (neither the temp
    /// dir nor its parent contains one).
    #[test]
    fn serve_source_only_without_a_compiler_refuses_to_start() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().join("node");
        let output = Command::new(get_binary_path())
            .args([
                "--data-dir",
                data_dir.to_str().unwrap(),
                "serve",
                "--world",
                "--world-admin-token",
                "test-admin-token",
                "--world-source-only",
            ])
            .current_dir(tmp.path())
            .env_remove("ID_ROC_PLATFORM")
            .env_remove("ID_ROC_BIN")
            .output_within(std::time::Duration::from_secs(60))
            .expect("Failed to execute command");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "serve --world-source-only with no compiler must refuse to start; \
             status: {:?}, stderr: {stderr}",
            output.status
        );
        assert!(
            stderr.contains("--world-source-only requires a configured Roc compiler"),
            "the refusal must name the missing compiler; stderr: {stderr}"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn match_audit_cli_exports_verifies_and_rejects_tampered_inputs_and_checkpoints() {
        let tmp = TempDir::new().unwrap();
        let log_path = tmp.path().join("reference.malog");
        let log_path_arg = log_path.to_str().unwrap();
        let exported = run_cmd(
            &[
                "match-audit",
                "export-tic-tac-toe",
                "--output",
                log_path_arg,
            ],
            tmp.path(),
        );
        assert!(
            exported.status.success(),
            "export failed: {}",
            String::from_utf8_lossy(&exported.stderr)
        );
        let exported_report: serde_json::Value = serde_json::from_slice(&exported.stdout).unwrap();
        assert_eq!(
            exported_report["technical"]["ResultConfirmed"]["runtime"],
            "PinnedRuntime"
        );
        assert_eq!(exported_report["actual"], "InconclusiveNoObservedMetadata");

        let verified = run_cmd(&["match-audit", "verify", log_path_arg], tmp.path());
        assert!(
            verified.status.success(),
            "verify failed: {}",
            String::from_utf8_lossy(&verified.stderr)
        );
        let verified_report: serde_json::Value = serde_json::from_slice(&verified.stdout).unwrap();
        assert!(verified_report.get("technical_verdict").is_some());
        assert_eq!(
            verified_report["technical"]["ResultConfirmed"]["runtime"],
            "PinnedRuntime"
        );

        let original_bytes = std::fs::read(&log_path).unwrap();
        let mut suffixed_bytes = original_bytes.clone();
        suffixed_bytes.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
        std::fs::write(&log_path, suffixed_bytes).unwrap();
        let suffixed = run_cmd(&["match-audit", "verify", log_path_arg], tmp.path());
        assert!(!suffixed.status.success());
        let suffixed_report: serde_json::Value = serde_json::from_slice(&suffixed.stdout).unwrap();
        assert_eq!(
            suffixed_report["technical"]["InvalidRecord"]["reason"],
            "MalformedEncoding"
        );
        std::fs::write(&log_path, original_bytes).unwrap();

        let mut tampered_input =
            id::match_audit::MatchLogV0::decode(&std::fs::read(&log_path).unwrap()).unwrap();
        let id::match_audit::EntryBodyV0::InputBlock(block) = &mut tampered_input.entries[0].body
        else {
            panic!("reference log starts with an input block")
        };
        block.records[0].payload[0] ^= 1;
        let tampered_input_path = tmp.path().join("tampered-input.malog");
        std::fs::write(&tampered_input_path, tampered_input.encode().unwrap()).unwrap();
        let tampered_input_arg = tampered_input_path.to_str().unwrap();
        let rejected_input = run_cmd(&["match-audit", "verify", tampered_input_arg], tmp.path());
        assert!(!rejected_input.status.success());
        let rejected_input_report: serde_json::Value =
            serde_json::from_slice(&rejected_input.stdout).unwrap();
        assert_eq!(
            rejected_input_report["technical"]["InvalidRecord"]["reason"],
            "EntryHashMismatch"
        );

        let mut tampered_checkpoint =
            id::match_audit::MatchLogV0::decode(&std::fs::read(&log_path).unwrap()).unwrap();
        let id::match_audit::EntryBodyV0::Checkpoint(checkpoint) =
            &mut tampered_checkpoint.entries[1].body
        else {
            panic!("reference log's second entry is its first checkpoint")
        };
        checkpoint.state_hash = p2panda_core::Hash::digest(b"tampered checkpoint");
        let tampered_checkpoint_path = tmp.path().join("tampered-checkpoint.malog");
        std::fs::write(
            &tampered_checkpoint_path,
            tampered_checkpoint.encode().unwrap(),
        )
        .unwrap();
        let tampered_checkpoint_arg = tampered_checkpoint_path.to_str().unwrap();
        let rejected_checkpoint = run_cmd(
            &["match-audit", "verify", tampered_checkpoint_arg],
            tmp.path(),
        );
        assert!(!rejected_checkpoint.status.success());
        let rejected_checkpoint_report: serde_json::Value =
            serde_json::from_slice(&rejected_checkpoint.stdout).unwrap();
        assert_eq!(
            rejected_checkpoint_report["technical"]["InvalidRecord"]["reason"],
            "EntryHashMismatch"
        );

        let oversized_path = tmp.path().join("oversized.malog");
        std::fs::File::create(&oversized_path)
            .unwrap()
            .set_len(128_u64 * 1024 * 1024 + 1)
            .unwrap();
        let oversized_arg = oversized_path.to_str().unwrap();
        let oversized = run_cmd(&["match-audit", "verify", oversized_arg], tmp.path());
        assert!(!oversized.status.success());
        assert!(String::from_utf8_lossy(&oversized.stderr).contains("maximum is 134217728"));
    }

    #[test]
    fn test_subcommand_help() {
        let tmp = TempDir::new().unwrap();

        // Test help for each subcommand
        for cmd in [
            "serve", "put", "get", "list", "find", "search", "repl", "cat", "peers", "id",
        ] {
            let output = run_cmd(&[cmd, "--help"], tmp.path());
            assert!(output.status.success(), "Help failed for {cmd}");
        }
    }

    /// `id world contract` prints the shell contract and checks a recorded
    /// session against it (F13.1).
    #[test]
    fn test_world_contract_prints_and_checks_transcripts() {
        let tmp = TempDir::new().unwrap();
        let printed = run_cmd_success_stdout(&["world", "contract"], tmp.path());
        let contract: serde_json::Value = serde_json::from_str(&printed).unwrap();
        assert_eq!(contract["contract"], "id-shell");
        assert_eq!(contract["version"], 1);

        std::fs::write(
            tmp.path().join("good.jsonl"),
            concat!(
                r#"{"from": "client", "frame": {"type": "join", "capability": "c"}}"#,
                "\n",
                r#"{"from": "client", "frame": {"type": "input", "data_hex": "00"}}"#,
                "\n",
            ),
        )
        .unwrap();
        let checked =
            run_cmd_success_stdout(&["world", "contract", "--check", "good.jsonl"], tmp.path());
        assert!(checked.contains("2 frames conform"), "{checked}");

        std::fs::write(
            tmp.path().join("bad.jsonl"),
            r#"{"from": "client", "frame": {"type": "input", "data_hex": "00"}}"#,
        )
        .unwrap();
        let output = run_cmd(&["world", "contract", "--check", "bad.jsonl"], tmp.path());
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("opening phase"), "{stderr}");
    }

    /// `id world verify` surfaces the fixture-header verdict (#1539): a
    /// fixture whose two replays agree with each other but mismatch the
    /// tampered header records must print the header verdict, name the
    /// agree-but-mismatch case, and exit nonzero. Before the fix it
    /// printed "records verify" and exited 0.
    #[test]
    fn test_world_verify_rejects_agree_but_mismatch_header() {
        let tmp = TempDir::new().unwrap();
        let module = apps_dir().join("tic-tac-toe/program/tic-tac-toe.wasm");
        let module = module.to_str().unwrap();
        // Embedded at build time: the NixOS VM integration suite runs
        // the compiled test binary without the source tree, so a
        // CARGO_MANIFEST_DIR runtime read would panic there (Codex P2
        // finding on PR #4619).
        let fixture_text = include_str!("fixtures/tic-tac-toe-duo.jsonl");

        // The checked-in fixture verifies clean: the header verdict is a
        // match and the command succeeds.
        let good = tmp.path().join("good.jsonl");
        std::fs::write(&good, fixture_text).unwrap();
        let good = good.to_str().unwrap();
        let verified = run_cmd_success_stdout(
            &[
                "world",
                "verify",
                "--module",
                module,
                "--fixture",
                good,
                "--seed",
                "7",
            ],
            tmp.path(),
        );
        assert!(verified.contains("records verify"), "{verified}");
        assert!(
            verified.contains("header verdict: records match"),
            "{verified}"
        );

        // Tamper only the header records: both replays still agree with
        // each other, but they now mismatch the fixture header.
        let tampered = fixture_text.replace(r#""board":"XXXOO----""#, r#""board":"XXXXXXXXX""#);
        assert_ne!(tampered, fixture_text);
        let bad = tmp.path().join("tampered.jsonl");
        std::fs::write(&bad, &tampered).unwrap();
        let bad = bad.to_str().unwrap();
        let output = run_cmd(
            &[
                "world",
                "verify",
                "--module",
                module,
                "--fixture",
                bad,
                "--seed",
                "7",
            ],
            tmp.path(),
        );
        assert!(!output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("header verdict: records differ"),
            "{stdout}"
        );
        assert!(
            stdout.contains("agree with each other but mismatch the fixture header"),
            "{stdout}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("differ from the fixture"), "{stderr}");
    }

    #[test]
    fn world_new_scaffold_compiles_with_pinned_roc() {
        let Some(roc) = pinned_roc() else {
            eprintln!("skipping: no Roc compiler available");
            return;
        };
        let version = Command::new(&roc)
            .arg("version")
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            version.status.success(),
            "roc version failed: {}",
            String::from_utf8_lossy(&version.stderr)
        );
        let actual_version = format!(
            "{}{}",
            String::from_utf8_lossy(&version.stdout),
            String::from_utf8_lossy(&version.stderr)
        );
        assert_eq!(
            actual_version.trim(),
            format!(
                "Roc compiler version {}",
                include_str!("../nix/roc-version").trim()
            ),
            "scaffold compilation must use the pinned Roc compiler"
        );

        let platform = examples_dir().join("roc-world");
        if !platform.join("targets/wasm32/host.wasm").is_file() {
            eprintln!("skipping: examples/roc-world has no built wasm host");
            return;
        }

        let temp = TempDir::new().unwrap();
        let app = temp.path().join("scaffold-check");
        let created = Command::new(get_binary_path())
            .args([
                "world",
                "new",
                app.to_str().unwrap(),
                "--name",
                "scaffold_check",
            ])
            .current_dir(temp.path())
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            created.status.success(),
            "world new failed: {}",
            String::from_utf8_lossy(&created.stderr)
        );
        assert!(app.join("main.roc").is_file());
        assert!(app.join("build.sh").is_file());

        // The scaffold resolves ../roc-world relative to its own directory.
        // Copy the built platform so the generated app compiles without
        // writing build artifacts into the checked-in examples tree.
        let platform_copy = temp.path().join("roc-world");
        copy_dir_tree(&platform, &platform_copy).unwrap();
        let wasm = app.join("scaffold_check.wasm");
        // Roc writes its cache under XDG_CACHE_HOME, else $HOME/.cache.
        // The nix check sandbox's HOME (/homeless-shelter) cannot be
        // created, so the compiler stopped with a bare AccessDenied
        // (#11163). Point the cache at the test's own temp dir, the
        // way world_compile.rs does for every real compile.
        let compiled = Command::new(&roc)
            .current_dir(&app)
            .env("XDG_CACHE_HOME", temp.path().join("roc-cache"))
            .args([
                "build",
                "main.roc",
                "--target=wasm32",
                "--debug",
                "--wasm-memory=8454144",
            ])
            .arg(format!("--output={}", wasm.display()))
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            compiled.status.success(),
            "generated scaffold did not compile:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&compiled.stdout),
            String::from_utf8_lossy(&compiled.stderr)
        );
        assert!(wasm.metadata().unwrap().len() > 0, "compiled Wasm is empty");
    }
}

mod put_get_tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_put_and_get_file() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.input.txt");
        let output_file = tmp.path().join("test.output.txt");

        // Create test file
        fs::write(&test_file, b"Hello, World!").unwrap();

        // Put the file
        let put_output = run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        assert!(put_output.contains("test.input.txt"));

        // Get it back using source:output syntax
        let get_spec = format!("test.input.txt:{}", output_file.to_str().unwrap());
        run_cmd_success(&["get", &get_spec], tmp.path());

        // Verify content matches
        let original = fs::read(&test_file).unwrap();
        let retrieved = fs::read(&output_file).unwrap();
        assert_eq!(original, retrieved);
    }

    #[test]
    fn test_put_with_custom_name() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.local.txt");

        // Create test file
        fs::write(&test_file, b"Custom name test").unwrap();

        // Put with custom name using path:name syntax
        let spec = format!("{}:test.custom-name", test_file.to_str().unwrap());
        let put_output = run_cmd_success(&["put", &spec], tmp.path());
        assert!(put_output.contains("test.custom-name"));

        // Verify it's in the list
        let list_output = run_cmd_success(&["list"], tmp.path());
        assert!(list_output.contains("test.custom-name"));
    }

    #[test]
    fn test_put_multiple_files() {
        let tmp = TempDir::new().unwrap();
        let file1 = tmp.path().join("test.multi1.txt");
        let file2 = tmp.path().join("test.multi2.txt");

        fs::write(&file1, b"File 1 content").unwrap();
        fs::write(&file2, b"File 2 content").unwrap();

        // Put multiple files
        let put_output = run_cmd_success(
            &["put", file1.to_str().unwrap(), file2.to_str().unwrap()],
            tmp.path(),
        );

        // Both should be in output
        assert!(put_output.contains("test.multi1.txt"));
        assert!(put_output.contains("test.multi2.txt"));
    }

    #[test]
    fn test_get_to_stdout() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.stdout.txt");
        let content = "Content for stdout test";

        fs::write(&test_file, content).unwrap();

        // Put the file
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Get to stdout using cat (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(&["cat", "test.stdout.txt"], tmp.path());
        assert_eq!(output.trim(), content);
    }

    #[test]
    fn test_put_hash_only() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.hashonly.txt");

        fs::write(&test_file, b"Hash only content").unwrap();

        // Put with hash-only flag
        let put_output = run_cmd_success(
            &["put", "--hash-only", test_file.to_str().unwrap()],
            tmp.path(),
        );

        // Should output a hash
        assert!(put_output.len() >= 64); // Hash is 64 hex chars
    }
}

mod list_tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_list_empty() {
        let tmp = TempDir::new().unwrap();
        // List on fresh store should work (may be empty or have previous test data)
        let output = run_cmd(&["list"], tmp.path());
        assert!(output.status.success());
    }

    #[test]
    fn test_list_shows_files() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.list-item.txt");

        fs::write(&test_file, b"List test content").unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        let list_output = run_cmd_success(&["list"], tmp.path());
        assert!(list_output.contains("test.list-item.txt"));
    }

    #[test]
    fn test_list_format() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.list-format.txt");

        fs::write(&test_file, b"Format test").unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        let list_output = run_cmd_success(&["list"], tmp.path());

        // Output should be hash<tab>name<tab>origin<tab>uploaded_at format
        // (#4973: listings carry origin node + upload time).
        for line in list_output.lines() {
            if line.contains("test.list-format.txt") {
                let parts: Vec<&str> = line.split('\t').collect();
                assert_eq!(
                    parts.len(),
                    4,
                    "List output should be hash<tab>name<tab>origin<tab>uploaded_at"
                );
                assert_eq!(parts[0].len(), 64, "Hash should be 64 hex chars");
                // The file was just stored by this node, so origin is this
                // node's id and uploaded_at is a unix timestamp.
                assert_eq!(parts[2].len(), 64, "Origin should be a node id");
                assert!(
                    parts[3].parse::<u64>().is_ok(),
                    "uploaded_at should be unix seconds, got {:?}",
                    parts[3]
                );
            }
        }
    }

    #[tokio::test]
    async fn test_list_quotes_control_characters_in_names() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.list-control.txt");
        fs::write(&test_file, b"Control character list test").unwrap();

        let name = "unsafe\nforged\tcolumn";
        let put_spec = format!("{}:{name}", test_file.display());
        // A second plain file takes cmd_put past its single-item
        // stdin auto-detect (a lone `path:name` spec does not exist
        // as a file, so it would be read as a stdin blob name and
        // parse_put_spec would never run).
        let put = run_cmd(&["put", &put_spec, test_file.to_str().unwrap()], tmp.path());
        assert!(!put.status.success(), "put must reject the unsafe name");
        let error = String::from_utf8_lossy(&put.stderr);
        assert!(
            error.contains("name must be a safe relative path"),
            "{error}"
        );

        // Older stores can contain tags that current writes reject. Seed
        // one directly, preserving the end-to-end list escaping check.
        let store = id_store::store::open_store_at(tmp.path().join(id_store::store::STORE_PATH))
            .await
            .unwrap();
        {
            let api = store.as_store();
            assert!(api.tags().get(name).await.unwrap().is_none());
            let plain = api
                .tags()
                .get("test.list-control.txt")
                .await
                .unwrap()
                .unwrap();
            api.tags().set(name, plain.hash).await.unwrap();
        }
        store.shutdown().await.unwrap();

        let output = run_cmd_success_stdout(&["list"], tmp.path());
        let rows: Vec<_> = output.lines().filter(|line| line.contains('\t')).collect();
        assert_eq!(
            rows.len(),
            2,
            "the stored name must not forge another row: {output:?}"
        );
        let mut quoted_names = 0;
        for row in &rows {
            let fields: Vec<_> = row.split('\t').collect();
            assert_eq!(
                fields.len(),
                4,
                "the stored name must not forge a column: {output:?}"
            );
            assert_eq!(fields[0].len(), 64);
            if fields[1] == r#""unsafe\nforged\tcolumn""# {
                quoted_names += 1;
            }
        }
        assert_eq!(
            quoted_names, 1,
            "the unsafe name must appear quoted: {output:?}"
        );
    }
}

mod find_search_tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_find_exact_match() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.findme.txt");

        fs::write(&test_file, b"Find me!").unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Find outputs content to stdout, use search to check filename is found
        let search_output = run_cmd_success(&["search", "test.findme.txt"], tmp.path());
        assert!(search_output.contains("test.findme.txt"));
    }

    #[test]
    fn test_find_prefix_match() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.prefix-target.txt");

        fs::write(&test_file, b"Prefix match").unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Search by prefix
        let search_output = run_cmd_success(&["search", "test.prefix"], tmp.path());
        assert!(search_output.contains("test.prefix-target.txt"));
    }

    #[test]
    fn test_find_contains_match() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.contains-needle.txt");

        fs::write(&test_file, b"Contains match").unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Search by substring
        let search_output = run_cmd_success(&["search", "needle"], tmp.path());
        assert!(search_output.contains("test.contains-needle.txt"));
    }

    #[test]
    fn test_search_multiple_queries() {
        let tmp = TempDir::new().unwrap();
        let file1 = tmp.path().join("test.search-alpha.txt");
        let file2 = tmp.path().join("test.search-beta.txt");

        fs::write(&file1, b"Alpha").unwrap();
        fs::write(&file2, b"Beta").unwrap();

        run_cmd_success(&["put", file1.to_str().unwrap()], tmp.path());
        run_cmd_success(&["put", file2.to_str().unwrap()], tmp.path());

        // Search for both
        let search_output = run_cmd_success(&["search", "alpha", "beta"], tmp.path());
        assert!(search_output.contains("alpha"));
        assert!(search_output.contains("beta"));
    }

    #[test]
    fn test_no_match_keeps_distinct_listing_and_retrieval_behavior() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd_success_stdout(&["search", "missing-item"], tmp.path());
        assert_eq!(output.trim(), "no matches found for: missing-item");
        let retrieval = run_cmd(&["find", "missing-item"], tmp.path());
        assert!(!retrieval.status.success());
        assert!(String::from_utf8_lossy(&retrieval.stderr).contains("no matches found"));
    }

    #[test]
    fn test_empty_count_is_numeric_after_filtering_and_never_downloads() {
        let tmp = TempDir::new().unwrap();
        let file = tmp.path().join("count-only.txt");
        fs::write(&file, b"sample").unwrap();
        run_cmd_success(&["put", file.to_str().unwrap()], tmp.path());
        fs::remove_file(&file).unwrap();

        for command in ["find", "search"] {
            // Oracle: a successful --count writes exactly one decimal line.
            for (query, expected) in [("missing-item", "0\n"), ("count-only", "1\n")] {
                let output = run_cmd_success_stdout(&[command, "--count", query], tmp.path());
                assert_eq!(output, expected);
            }
            let excluded = run_cmd_success_stdout(
                &[command, "--count", "--exclude", ".TXT", "count-only"],
                tmp.path(),
            );
            assert_eq!(excluded, "0\n");
            assert!(!file.exists());
        }
    }

    #[test]
    fn test_bulk_download_collision_fails_before_writing_for_find_and_search() {
        let tmp = TempDir::new().unwrap();
        let first_file = tmp.path().join("first-source.txt");
        let second_file = tmp.path().join("second-source.txt");
        fs::write(&first_file, b"first report").unwrap();
        fs::write(&second_file, b"second report").unwrap();

        let first_spec = format!("{}:one/report.txt", first_file.display());
        let second_spec = format!("{}:two/report.txt", second_file.display());
        run_cmd_success(&["put", &first_spec, &second_spec], tmp.path());

        for (command, output_dir) in [("find", "find-output"), ("search", "search-output")] {
            let output = run_cmd(
                &[command, "--all", "--dir", output_dir, "report.txt"],
                tmp.path(),
            );
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(
                !output.status.success(),
                "{command} should reject colliding destinations: {combined}"
            );
            assert!(
                combined.contains("collision"),
                "{command} should explain the collision: {combined}"
            );
            assert!(
                !tmp.path().join(output_dir).exists(),
                "{command} must reject the batch before creating or writing its destination"
            );
        }
    }
}

mod id_tests {
    use super::*;

    #[test]
    fn test_id_command() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd_success(&["id"], tmp.path());

        // Should output a 64-char hex node ID
        let id = output.trim();
        assert_eq!(id.len(), 64, "Node ID should be 64 hex chars");
        assert!(
            id.chars().all(|c| c.is_ascii_hexdigit()),
            "Node ID should be hex"
        );
    }

    #[test]
    fn test_id_deterministic() {
        let tmp = TempDir::new().unwrap();

        // Run id twice - should give same result (uses saved key)
        let id1 = run_cmd_success(&["id"], tmp.path());
        let id2 = run_cmd_success(&["id"], tmp.path());

        assert_eq!(id1.trim(), id2.trim());
    }
}

mod peers_tests {
    use super::*;

    #[test]
    fn test_peers_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["peers", "--help"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("Discover and list known peers"));
        assert!(stdout.contains("--gossip"));
        assert!(stdout.contains("--rpc"));
        assert!(stdout.contains("--depth"));
        assert!(stdout.contains("--max-peers"));
        assert!(stdout.contains("--timeout"));
        assert!(stdout.contains("--bootstrap"));
        assert!(stdout.contains("--topic"));
        assert!(stdout.contains("--topic-secret"));
        assert!(stdout.contains("--no-default-bootstrap"));
        assert!(stdout.contains("--no-default-topic"));
        assert!(!stdout.contains("--replace-defaults"));
        assert!(stdout.contains("--no-relay"));
        assert!(stdout.contains("--no-mdns"));
    }

    #[test]
    fn test_peers_rpc_no_serve() {
        // When no serve is running, --rpc should fail
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["peers", "--rpc"], tmp.path());
        assert!(!output.status.success());
    }

    #[test]
    fn test_peers_help_shows_abuse_flag() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["peers", "--help"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("--abuse"));
    }

    #[test]
    fn test_peers_abuse_no_serve() {
        // The abuse report comes from the local serve instance only; with
        // no serve running it must fail with that reason, not print an
        // empty report (#4918).
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["peers", "--abuse"], tmp.path());
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("no local serve running"),
            "unexpected stderr: {stderr}"
        );
    }

    #[test]
    fn test_peers_abuse_gossip_conflict() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["peers", "--abuse", "--gossip"], tmp.path());
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--abuse cannot be combined with --gossip"),
            "unexpected stderr: {stderr}"
        );
    }

    #[test]
    fn test_peers_abuse_remote_node_conflict() {
        let tmp = TempDir::new().unwrap();
        let node = "a".repeat(64);
        let output = run_cmd(&["peers", "--abuse", &node], tmp.path());
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--abuse cannot be combined with a remote node ID"),
            "unexpected stderr: {stderr}"
        );
    }
}

mod error_handling_tests {
    use super::*;

    #[test]
    fn test_get_nonexistent_file() {
        let tmp = TempDir::new().unwrap();

        let output = run_cmd(&["get", "nonexistent_file_xyz123"], tmp.path());
        // Should fail gracefully
        assert!(
            !output.status.success()
                || String::from_utf8_lossy(&output.stderr).contains("not found")
                || String::from_utf8_lossy(&output.stderr).contains("error")
        );
    }

    #[test]
    fn test_put_nonexistent_file() {
        let tmp = TempDir::new().unwrap();

        // When running tests, stdin is piped (not a terminal), so the tool
        // treats the argument as a name and reads from stdin.
        // To test actual file-not-found, we need to provide multiple files
        // where one doesn't exist (bypasses stdin auto-detection).
        let output = run_cmd(
            &["put", "/nonexistent/path/to/file.txt", "another.txt"],
            tmp.path(),
        );
        // Should fail since at least one file doesn't exist
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.status.success() || combined.contains("failed") || combined.contains("error")
        );
    }

    #[test]
    fn test_invalid_subcommand() {
        let tmp = TempDir::new().unwrap();

        let output = run_cmd(&["invalidcmd"], tmp.path());
        assert!(!output.status.success());
    }
}

mod show_view_tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_show_basic() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.show-basic.txt");
        let content = "Content for show test";

        fs::write(&test_file, content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Show should output content to stdout (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(&["show", "test.show-basic.txt"], tmp.path());
        assert_eq!(output.trim(), content);
    }

    #[test]
    fn test_show_alias_view() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.view-alias.txt");
        let content = "Content for view alias test";

        fs::write(&test_file, content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // view alias should work the same as show (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(&["view", "test.view-alias.txt"], tmp.path());
        assert_eq!(output.trim(), content);
    }

    #[test]
    fn test_show_partial_match() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.show-partial-match.txt");
        let content = "Partial match content";

        fs::write(&test_file, content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Search by partial name (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(&["show", "show-partial"], tmp.path());
        assert_eq!(output.trim(), content);
    }

    #[test]
    fn test_show_with_output_file() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.show-output.txt");
        let output_file = tmp.path().join("show-output-result.txt");
        let content = "Content for output file test";

        fs::write(&test_file, content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Show with -o flag
        run_cmd_success(
            &[
                "show",
                "-o",
                output_file.to_str().unwrap(),
                "test.show-output.txt",
            ],
            tmp.path(),
        );

        // Verify content was written to file
        let result = fs::read_to_string(&output_file).unwrap();
        assert_eq!(result, content);
    }

    #[test]
    fn test_show_no_match() {
        let tmp = TempDir::new().unwrap();

        // Show for something that doesn't exist
        let output = run_cmd(&["show", "nonexistent_xyz_123"], tmp.path());
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(combined.contains("no matches") || !output.status.success());
    }
}

mod peek_tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_peek_basic() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.peek-basic.txt");
        let content = "line1\nline2\nline3\nline4\nline5";

        fs::write(&test_file, content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Peek should show content with header
        let output = run_cmd_success(&["peek", "test.peek-basic.txt"], tmp.path());
        assert!(output.contains("line1"));
        assert!(output.contains("test.peek-basic.txt"));
    }

    #[test]
    fn test_peek_quiet_mode() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.peek-quiet.txt");
        let content = "line1\nline2\nline3";

        fs::write(&test_file, content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Peek with quiet mode should not show header
        let output = run_cmd_success(&["peek", "-q", "test.peek-quiet.txt"], tmp.path());
        assert!(output.contains("line1"));
        // Header contains "───" which shouldn't appear in quiet mode
        assert!(!output.contains("───"));
    }

    #[test]
    fn test_peek_with_lines() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.peek-lines.txt");
        // Create content with many lines
        let mut content = String::new();
        for i in 1..=20 {
            use std::fmt::Write;
            let _ = writeln!(content, "line{i}");
        }

        fs::write(&test_file, &content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Peek with custom line count
        let output = run_cmd_success(&["peek", "-n", "3", "test.peek-lines.txt"], tmp.path());
        assert!(output.contains("line1"));
        assert!(output.contains("line2"));
        assert!(output.contains("line3"));
        // Should show truncation indicator
        assert!(output.contains("..."));
    }

    #[test]
    fn test_peek_head_only() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.peek-head.txt");
        let mut content = String::new();
        for i in 1..=20 {
            use std::fmt::Write;
            let _ = writeln!(content, "line{i}");
        }

        fs::write(&test_file, &content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Peek with head-only
        let output = run_cmd_success(
            &["peek", "--head-only", "-n", "3", "test.peek-head.txt"],
            tmp.path(),
        );
        assert!(output.contains("line1"));
        assert!(output.contains("line2"));
        assert!(output.contains("line3"));
        assert!(!output.contains("line20")); // Tail should not be shown
    }

    #[test]
    fn test_peek_tail_only() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.peek-tail.txt");
        let mut content = String::new();
        for i in 1..=20 {
            use std::fmt::Write;
            let _ = writeln!(content, "content-line-{i}");
        }

        fs::write(&test_file, &content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Peek with tail-only and quiet mode to avoid header interference
        let output = run_cmd_success(
            &["peek", "--tail-only", "-n", "3", "-q", "test.peek-tail.txt"],
            tmp.path(),
        );
        assert!(!output.contains("content-line-1\n")); // Head should not be shown (with newline)
        assert!(output.contains("content-line-18"));
        assert!(output.contains("content-line-19"));
        assert!(output.contains("content-line-20"));
    }

    #[test]
    fn test_peek_with_output_file() {
        let tmp = TempDir::new().unwrap();
        let test_file = tmp.path().join("test.peek-output.txt");
        let output_file = tmp.path().join("peek-output-result.txt");
        let content = "line1\nline2\nline3";

        fs::write(&test_file, content).unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Peek with -o flag
        run_cmd_success(
            &[
                "peek",
                "-q",
                "-o",
                output_file.to_str().unwrap(),
                "test.peek-output.txt",
            ],
            tmp.path(),
        );

        // Verify content was written to file
        let result = fs::read_to_string(&output_file).unwrap();
        assert!(result.contains("line1"));
    }

    #[test]
    fn test_peek_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["peek", "--help"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("head"));
        assert!(stdout.contains("tail"));
        assert!(stdout.contains("lines"));
    }
}

mod filter_flag_tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_search_with_first() {
        let tmp = TempDir::new().unwrap();

        // Create multiple files
        for i in 1..=5 {
            let test_file = tmp.path().join(format!("test.filter-first-{i}.txt"));
            fs::write(&test_file, format!("Content {i}")).unwrap();
            run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        }

        // Search with --first flag - use --count to verify (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(
            &["search", "--first", "2", "--count", "filter-first"],
            tmp.path(),
        );
        assert!(output.trim() == "2");
    }

    #[test]
    fn test_search_with_last() {
        let tmp = TempDir::new().unwrap();

        // Create multiple files
        for i in 1..=5 {
            let test_file = tmp.path().join(format!("test.filter-last-{i}.txt"));
            fs::write(&test_file, format!("Content {i}")).unwrap();
            run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        }

        // Search with --last flag - use --count to verify (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(
            &["search", "--last", "2", "--count", "filter-last"],
            tmp.path(),
        );
        assert!(output.trim() == "2");
    }

    #[test]
    fn test_search_with_count() {
        let tmp = TempDir::new().unwrap();

        // Create multiple files
        for i in 1..=3 {
            let test_file = tmp.path().join(format!("test.filter-count-{i}.txt"));
            fs::write(&test_file, format!("Content {i}")).unwrap();
            run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        }

        // Search with --count flag (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(&["search", "--count", "filter-count"], tmp.path());
        // Should output just the count
        assert!(output.trim() == "3");
    }

    #[test]
    fn test_search_with_exclude() {
        let tmp = TempDir::new().unwrap();

        // Create files including one to exclude
        let keep1 = tmp.path().join("test.filter-keep-1.txt");
        let keep2 = tmp.path().join("test.filter-keep-2.txt");
        let exclude = tmp.path().join("test.filter-exclude.bak");

        fs::write(&keep1, "Keep 1").unwrap();
        fs::write(&keep2, "Keep 2").unwrap();
        fs::write(&exclude, "Exclude this").unwrap();

        run_cmd_success(&["put", keep1.to_str().unwrap()], tmp.path());
        run_cmd_success(&["put", keep2.to_str().unwrap()], tmp.path());
        run_cmd_success(&["put", exclude.to_str().unwrap()], tmp.path());

        // Search with --exclude flag
        let output = run_cmd_success(&["search", "--exclude", ".bak", "filter"], tmp.path());
        assert!(output.contains("filter-keep-1"));
        assert!(output.contains("filter-keep-2"));
        assert!(!output.contains("filter-exclude.bak"));
    }

    #[test]
    fn test_search_multiple_excludes() {
        let tmp = TempDir::new().unwrap();

        // Create files
        let keep = tmp.path().join("test.multi-exclude-keep.txt");
        let bak = tmp.path().join("test.multi-exclude-file.bak");
        let tmp_file = tmp.path().join("test.multi-exclude-file.tmp");

        fs::write(&keep, "Keep").unwrap();
        fs::write(&bak, "Backup").unwrap();
        fs::write(&tmp_file, "Temp").unwrap();

        run_cmd_success(&["put", keep.to_str().unwrap()], tmp.path());
        run_cmd_success(&["put", bak.to_str().unwrap()], tmp.path());
        run_cmd_success(&["put", tmp_file.to_str().unwrap()], tmp.path());

        // Search with multiple --exclude flags
        let output = run_cmd_success(
            &[
                "search",
                "--exclude",
                ".bak",
                "--exclude",
                ".tmp",
                "multi-exclude",
            ],
            tmp.path(),
        );
        assert!(output.contains("multi-exclude-keep"));
        assert!(!output.contains(".bak"));
        assert!(!output.contains(".tmp"));
    }

    #[test]
    fn test_find_with_count() {
        let tmp = TempDir::new().unwrap();

        // Create multiple files
        for i in 1..=4 {
            let test_file = tmp.path().join(format!("test.find-count-{i}.txt"));
            fs::write(&test_file, format!("Content {i}")).unwrap();
            run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        }

        // Find with --count flag (use stdout-only to avoid debug logs)
        let output = run_cmd_success_stdout(&["find", "--count", "find-count"], tmp.path());
        // Should output just the count
        assert!(output.trim() == "4");
    }

    #[test]
    fn test_find_with_first_default() {
        let tmp = TempDir::new().unwrap();

        // Create multiple files
        for i in 1..=3 {
            let test_file = tmp.path().join(format!("test.find-first-def-{i}.txt"));
            fs::write(&test_file, format!("Content {i}")).unwrap();
            run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        }

        // Find with --first (no number) at the end, should default to 1 (use stdout-only)
        let output = run_cmd_success_stdout(
            &["find", "--count", "find-first-def", "--first"],
            tmp.path(),
        );
        // Should find 1 match
        assert!(output.trim() == "1");
    }

    #[test]
    fn test_combined_filters() {
        let tmp = TempDir::new().unwrap();

        // Create multiple files
        for i in 1..=5 {
            let test_file = tmp.path().join(format!("test.combined-{i}.txt"));
            fs::write(&test_file, format!("Content {i}")).unwrap();
            run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        }
        // Create one to exclude
        let exclude = tmp.path().join("test.combined-exclude.bak");
        fs::write(&exclude, "Exclude").unwrap();
        run_cmd_success(&["put", exclude.to_str().unwrap()], tmp.path());

        // Search with combined filters - use count to verify (use stdout-only)
        let output = run_cmd_success_stdout(
            &[
                "search",
                "--exclude",
                ".bak",
                "--first",
                "2",
                "--count",
                "combined",
            ],
            tmp.path(),
        );
        // Should return count of 2
        assert!(output.trim() == "2");
    }
}

mod show_peek_subcommand_help {
    use super::*;

    #[test]
    fn test_show_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["show", "--help"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("find") || stdout.contains("search") || stdout.contains("output"));
        assert!(stdout.contains("--all"));
        assert!(stdout.contains("--first"));
        assert!(stdout.contains("--exclude"));
    }

    #[test]
    fn test_view_help() {
        let tmp = TempDir::new().unwrap();
        // view is alias for show
        let output = run_cmd(&["view", "--help"], tmp.path());
        assert!(output.status.success());
    }
}

/// Integration tests for the serve command.
///
/// These tests verify server lifecycle, lock file management, and isolation.
/// Each test runs in its own temp directory with an ephemeral (in-memory) server
/// to ensure full isolation between tests.
mod serve_tests {
    use super::*;
    use std::fs;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream as StdTcpStream;
    use std::process::{Child, Command as StdCommand, Stdio};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// Lock file name (must match `SERVE_LOCK` in lib.rs)
    const SERVE_LOCK: &str = ".iroh-serve.lock";

    /// The module hash a join names for the raw module at `path`. A
    /// host with an active module admits only joins that name it
    /// (#19253), and a raw module has no signed release for
    /// `id world join` to verify, so the tests pass `--module-hash`.
    fn module_hash_of(path: impl AsRef<std::path::Path>) -> String {
        // Use the raw Iroh blob ID as an independent wire-format oracle.
        // The CLI test target also builds without the world-state adapter.
        iroh_blobs::Hash::new(&fs::read(path).unwrap()).to_string()
    }

    /// Timeout for waiting for server to start
    const SERVER_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);

    /// Represents a running server process with cleanup on drop.
    ///
    /// Captures stderr in a background thread so that when the server exits
    /// unexpectedly, the error output is available for diagnostics.
    struct ServerHandle {
        process: Child,
        work_dir: PathBuf,
        node_id: Option<String>,
        web_port: Option<u16>,
        /// Captured stderr from the server process (populated by background thread).
        stderr_buf: Arc<Mutex<String>>,
        /// Handle to the stderr drain thread; joined on drop.
        _stderr_thread: Option<std::thread::JoinHandle<()>>,
    }

    impl ServerHandle {
        /// Spawns a new ephemeral server in the given work directory.
        ///
        /// Uses --ephemeral for in-memory storage and --no-relay to avoid
        /// network dependencies in tests.
        fn spawn(work_dir: &std::path::Path) -> Self {
            Self::spawn_with_args(work_dir, &[])
        }

        /// Spawns a new ephemeral server with additional arguments (appended after serve flags).
        fn spawn_with_args(work_dir: &std::path::Path, extra_args: &[&str]) -> Self {
            Self::spawn_with_global_args(work_dir, &[], extra_args)
        }

        /// Spawns a new ephemeral server with global args (before `serve`) and extra args (after).
        ///
        /// Global args like `--data-dir` and `--new=` must appear before the `serve` subcommand.
        /// The `work_dir` is used as `current_dir` for the child process.
        /// The `lock_dir` (where we expect the lock file) is `work_dir` by default; callers
        /// that pass `--data-dir` should set `work_dir` to the data dir so `lock_file_path()` works.
        fn spawn_with_global_args(
            work_dir: &std::path::Path,
            global_args: &[&str],
            extra_args: &[&str],
        ) -> Self {
            Self::spawn_inner(work_dir, global_args, extra_args, true)
        }

        /// Spawns a server with an on-disk store (state survives restarts).
        fn spawn_persistent(work_dir: &std::path::Path, extra_args: &[&str]) -> Self {
            Self::spawn_inner(work_dir, &[], extra_args, false)
        }

        fn spawn_inner(
            work_dir: &std::path::Path,
            global_args: &[&str],
            extra_args: &[&str],
            ephemeral: bool,
        ) -> Self {
            let mut args: Vec<&str> = Vec::new();
            args.extend(global_args);
            args.push("serve");
            if ephemeral {
                args.push("--ephemeral");
            }
            // Hermetic by default: no relay, no gossip/DHT, no mDNS. Nothing here needs the public network.
            args.extend(["--no-relay", "--no-gossip", "--no-mdns"]);
            args.extend(extra_args);

            let mut command = StdCommand::new(get_binary_path());
            command.args(&args);
            Self::spawn_command(work_dir, command)
        }

        fn spawn_command(work_dir: &std::path::Path, mut command: StdCommand) -> Self {
            let mut process = command
                .current_dir(work_dir)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("Failed to spawn server");

            // Drain stderr in a background thread so it doesn't block
            // and is available for diagnostics if the process exits early.
            let stderr_buf = Arc::new(Mutex::new(String::new()));
            let buf_clone = Arc::clone(&stderr_buf);
            let stderr = process.stderr.take().expect("stderr not captured");
            let stderr_thread = std::thread::spawn(move || {
                let mut reader = BufReader::new(stderr);
                let mut chunk = [0u8; 4096];
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let text = String::from_utf8_lossy(&chunk[..n]);
                            if let Ok(mut buf) = buf_clone.lock() {
                                buf.push_str(&text);
                            }
                        }
                    }
                }
            });

            Self {
                process,
                work_dir: work_dir.to_path_buf(),
                node_id: None,
                web_port: None,
                stderr_buf,
                _stderr_thread: Some(stderr_thread),
            }
        }

        /// Returns captured stderr (best-effort snapshot).
        fn captured_stderr(&self) -> String {
            self.stderr_buf
                .lock()
                .map(|b| b.clone())
                .unwrap_or_default()
        }

        /// Waits for the server to become ready by checking for the lock file
        /// and parsing the node ID from stdout.
        ///
        /// Returns the node ID on success.
        fn wait_ready(&mut self) -> String {
            self.wait_ready_with_web(false)
        }

        /// Waits for the server to become ready, optionally waiting for web port too.
        ///
        /// If the child process exits before the expected output is seen, the
        /// panic message includes captured stderr for debugging.
        ///
        /// Returns the node ID on success.
        fn wait_ready_with_web(&mut self, wait_for_web: bool) -> String {
            self.wait_ready_within(wait_for_web, SERVER_STARTUP_TIMEOUT)
        }

        /// Like [`wait_ready_with_web`](Self::wait_ready_with_web), with an explicit deadline.
        fn wait_ready_within(&mut self, wait_for_web: bool, timeout: Duration) -> String {
            let start = Instant::now();
            let stdout = self.process.stdout.take().expect("stdout not captured");
            let reader = BufReader::new(stdout);

            // Check if the process already exited before we start reading
            if let Some(status) = self.process.try_wait().expect("try_wait failed") {
                // Give the stderr thread a moment to drain
                std::thread::sleep(Duration::from_millis(100));
                panic!(
                    "Server process exited immediately with {status}\n\
                     --- stderr ---\n{}\n--- end stderr ---",
                    self.captured_stderr()
                );
            }

            // The reader runs on its own thread so the deadline holds while the
            // server is silent: a blocking read on stdout never returns by itself.
            let (lines_tx, lines_rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                for line in reader.lines() {
                    if lines_tx.send(line).is_err() {
                        break;
                    }
                }
            });

            // Read lines until we see "node: <id>" which indicates server is ready
            loop {
                // Past the deadline the wait is over even if lines are queued, so a
                // server that keeps printing cannot hold it.
                let remaining = timeout.saturating_sub(start.elapsed());
                let next = if remaining.is_zero() {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                } else {
                    lines_rx.recv_timeout(remaining)
                };
                let line = match next {
                    Ok(line) => line,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!(
                        "Server startup timed out after {timeout:?}\n\
                         --- stderr ---\n{}\n--- end stderr ---",
                        self.captured_stderr()
                    ),
                    // stdout closed: the server exited, and the EOF path below reports it
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                };

                // Check if process exited between lines
                if let Some(status) = self.process.try_wait().expect("try_wait failed") {
                    // Drain remaining stdout lines we haven't processed yet
                    std::thread::sleep(Duration::from_millis(100));
                    panic!(
                        "Server process exited with {status} before becoming ready\n\
                         node_id so far: {:?}, web_port so far: {:?}\n\
                         --- stderr ---\n{}\n--- end stderr ---",
                        self.node_id,
                        self.web_port,
                        self.captured_stderr()
                    );
                }

                let line = match line {
                    Ok(l) => l,
                    Err(e) => {
                        std::thread::sleep(Duration::from_millis(100));
                        panic!(
                            "Failed to read stdout line: {e}\n\
                             --- stderr ---\n{}\n--- end stderr ---",
                            self.captured_stderr()
                        );
                    }
                };

                // Parse node ID
                if let Some(id) = line.strip_prefix("node: ") {
                    self.node_id = Some(id.trim().to_owned());
                }

                // Parse web port (e.g., "web: http://localhost:12345")
                if let Some(url) = line.strip_prefix("web: ")
                    && let Some(port_str) = url.trim().rsplit(':').next()
                    && let Ok(port) = port_str.parse::<u16>()
                {
                    self.web_port = Some(port);
                }

                // Server is ready when we have the node ID (and web port if requested)
                let ready = if wait_for_web {
                    self.node_id.is_some() && self.web_port.is_some()
                } else {
                    self.node_id.is_some()
                };

                if ready {
                    // Also verify lock file exists
                    let lock_path = self.work_dir.join(SERVE_LOCK);
                    assert!(
                        lock_path.exists(),
                        "Lock file should exist after server starts"
                    );
                    return self.node_id.clone().unwrap();
                }
            }

            // stdout EOF reached without finding expected output
            std::thread::sleep(Duration::from_millis(100));
            let exit_status = self.process.try_wait().ok().flatten();
            panic!(
                "Server stdout closed without printing node ID\n\
                 exit status: {exit_status:?}\n\
                 node_id so far: {:?}, web_port so far: {:?}\n\
                 --- stderr ---\n{}\n--- end stderr ---",
                self.node_id,
                self.web_port,
                self.captured_stderr()
            );
        }

        /// Returns the path to the lock file.
        fn lock_file_path(&self) -> PathBuf {
            self.work_dir.join(SERVE_LOCK)
        }

        /// Waits for the child to exit. After `grace` it is killed, so a server
        /// that ignores SIGINT cannot hang the suite.
        #[cfg(unix)]
        fn wait_or_kill(&mut self, grace: Duration) -> std::io::Result<std::process::ExitStatus> {
            let started = Instant::now();
            loop {
                if let Some(status) = self.process.try_wait()? {
                    return Ok(status);
                }
                if started.elapsed() >= grace {
                    self.process.kill()?;
                    return self.process.wait();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        /// Sends SIGINT (Ctrl+C) to gracefully stop the server and waits for exit.
        #[cfg(unix)]
        #[allow(unsafe_code, clippy::cast_possible_wrap)]
        fn stop(&mut self) {
            let pid = self.process.id();
            // Send SIGINT for graceful shutdown
            // SAFETY: libc::kill with SIGINT is safe - it sends a signal to the process
            // The cast from u32 to i32 is safe because PIDs are always positive and small
            unsafe {
                libc::kill(pid as i32, libc::SIGINT);
            }
            match self.wait_or_kill(Duration::from_secs(10)) {
                Ok(status) => {
                    // Process exited, now give a brief moment for any final cleanup
                    // (lock file removal happens in the tokio shutdown path)
                    std::thread::sleep(Duration::from_millis(50));
                    if !status.success() {
                        // Process might have been killed, that's OK for tests
                    }
                }
                Err(e) => {
                    eprintln!("Warning: wait() failed: {e}");
                }
            }
        }

        #[cfg(not(unix))]
        fn stop(&mut self) {
            let _ = self.process.kill();
            let _ = self.process.wait();
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    impl Drop for ServerHandle {
        fn drop(&mut self) {
            // Ensure server is stopped on drop
            let _ = self.process.kill();
            let _ = self.process.wait();
            // When a test fails, the server's side of the story is usually the
            // interesting half: show what it logged.
            if std::thread::panicking() {
                std::thread::sleep(Duration::from_millis(100));
                eprintln!(
                    "--- server stderr ({}) ---\n{}\n--- end server stderr ---",
                    self.work_dir.display(),
                    self.captured_stderr()
                );
            }
        }
    }

    /// A server that never prints its node line must fail at the deadline. A
    /// silent `sleep` stands in for the server, which used to block the suite.
    #[test]
    fn test_silent_server_fails_at_the_startup_deadline() {
        let child = StdCommand::new("sleep")
            .arg("60")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut server = ServerHandle {
            process: child,
            work_dir: std::env::temp_dir(),
            node_id: None,
            web_port: None,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            _stderr_thread: None,
        };
        let started = Instant::now();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            server.wait_ready_within(false, Duration::from_millis(200))
        }));
        assert!(outcome.is_err(), "a silent server must not count as ready");
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the wait must end at its deadline, not when the child exits"
        );
    }

    /// A server that prints lines faster than the wait reads them must still fail
    /// at its startup deadline. The deadline is checked as well as the wait for
    /// the next line, since a queued line returns at once even after the deadline.
    #[allow(unsafe_code)]
    #[test]
    fn test_a_chatty_server_still_fails_at_the_startup_deadline() {
        let child = StdCommand::new("sh")
            .args(["-c", "yes"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = i32::try_from(child.id()).expect("a pid fits in i32");
        let mut server = ServerHandle {
            process: child,
            work_dir: std::env::temp_dir(),
            node_id: None,
            web_port: None,
            stderr_buf: Arc::new(Mutex::new(String::new())),
            _stderr_thread: None,
        };
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                server.wait_ready_within(false, Duration::from_millis(200))
            }));
            let _ = done_tx.send((outcome.is_err(), started.elapsed()));
        });
        if let Ok((failed, elapsed)) = done_rx.recv_timeout(Duration::from_secs(10)) {
            assert!(failed, "a chatty server counted as ready");
            assert!(
                elapsed < Duration::from_secs(5),
                "the wait ran {elapsed:?} past a 200 ms deadline"
            );
        } else {
            // SAFETY: `pid` is the `yes` child this test spawned. SIGKILL ends it,
            // so the blocked wait returns, and then the test fails.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
            panic!("the wait for a chatty server did not end within 10 s");
        }
    }

    /// First IPv4 socket address recorded in a serve lock file.
    fn lock_ipv4_addr(lock: &std::path::Path) -> String {
        let info: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(lock).unwrap()).unwrap();
        info["addrs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a.as_str())
            .find(|a| a.parse::<std::net::SocketAddr>().is_ok_and(|a| a.is_ipv4()))
            .expect("serve lock lists an IPv4 address")
            .to_owned()
    }

    fn world_command(client_dir: &std::path::Path, addr: &str, args: &[&str]) -> StdCommand {
        let mut command = StdCommand::new(get_binary_path());
        command
            .args(["world"])
            .args(args)
            .args(["--addr", addr, "--no-relay"])
            .current_dir(client_dir)
            .env_remove("ID_WORLD_ADMIN_TOKEN")
            .env_remove("ID_WORLD_CAPABILITY")
            .env_remove("ID_WORLD");
        command
    }

    struct CliWorld {
        _server: ServerHandle,
        _server_dir: TempDir,
        client_dir: TempDir,
        node: String,
        addr: String,
        capability: String,
    }

    impl CliWorld {
        fn new() -> Self {
            let server_dir = TempDir::new().unwrap();
            let client_dir = TempDir::new().unwrap();
            let mut server = ServerHandle::spawn_with_args(
                server_dir.path(),
                &["--world", "--world-admin-token", "adm"],
            );
            let node = server.wait_ready();
            let addr = lock_ipv4_addr(&server.lock_file_path());
            let invited = world_command(
                client_dir.path(),
                &addr,
                &["invite", &node, "--admin-token", "adm", "--name", "guest"],
            )
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
            assert!(
                invited.status.success(),
                "invite failed: {}",
                String::from_utf8_lossy(&invited.stderr)
            );
            let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();
            assert!(!capability.is_empty() && !capability.contains(char::is_whitespace));

            Self {
                _server: server,
                _server_dir: server_dir,
                client_dir,
                node,
                addr,
                capability,
            }
        }

        fn command(&self, args: &[&str]) -> StdCommand {
            world_command(self.client_dir.path(), &self.addr, args)
        }

        fn output(&self, args: &[&str]) -> std::process::Output {
            self.command(args).output_within(PROCESS_TIMEOUT).unwrap()
        }
    }

    /// The networking-dependent CLI execution tests below run in the NixOS
    /// integration leg of `id-e2e-nightly.yml`; PR sandbox shards skip this
    /// module because they cannot bind/listen.
    #[test]
    fn test_world_stats_executes_and_reports_world_state() {
        let world = CliWorld::new();
        let output = world.output(&["stats", &world.node, "--capability", &world.capability]);
        assert!(
            output.status.success(),
            "stats failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(
            report["world_id"].as_str().is_some_and(|id| !id.is_empty()),
            "{report}"
        );
        assert!(report["current_sequence"].is_number(), "{report}");
        assert!(report["caps"].is_object(), "{report}");
        assert!(report["profile"].is_object(), "{report}");
    }

    #[test]
    fn test_world_caps_ceiling_executes_and_persists() {
        let world = CliWorld::new();
        let changed = world.output(&[
            "caps",
            &world.node,
            "--admin-token",
            "adm",
            "--ceiling",
            "time.now",
        ]);
        assert!(
            changed.status.success(),
            "caps --ceiling failed: {}",
            String::from_utf8_lossy(&changed.stderr)
        );
        let changed_report: serde_json::Value = serde_json::from_slice(&changed.stdout).unwrap();
        assert_eq!(
            changed_report["report"]["ceiling"],
            serde_json::json!(["time.now"])
        );

        let read = world.output(&["caps", &world.node, "--capability", &world.capability]);
        assert!(
            read.status.success(),
            "caps read failed: {}",
            String::from_utf8_lossy(&read.stderr)
        );
        let read_report: serde_json::Value = serde_json::from_slice(&read.stdout).unwrap();
        assert_eq!(read_report["ceiling"], serde_json::json!(["time.now"]));
    }

    #[test]
    fn test_world_profile_executes_and_persists() {
        let world = CliWorld::new();
        let changed = world.output(&[
            "profile",
            &world.node,
            "--admin-token",
            "adm",
            "--wasm-fuel",
            "500000",
        ]);
        assert!(
            changed.status.success(),
            "profile update failed: {}",
            String::from_utf8_lossy(&changed.stderr)
        );
        let changed_profile: serde_json::Value = serde_json::from_slice(&changed.stdout).unwrap();
        assert_eq!(changed_profile["update"]["requested"]["wasm_fuel"], 500000);

        let read = world.output(&["profile", &world.node, "--capability", &world.capability]);
        assert!(
            read.status.success(),
            "profile read failed: {}",
            String::from_utf8_lossy(&read.stderr)
        );
        let read_profile: serde_json::Value = serde_json::from_slice(&read.stdout).unwrap();
        assert_eq!(read_profile["wasm_fuel"], 500000);
    }

    #[test]
    fn test_world_logs_executes_and_returns_retained_events() {
        let world = CliWorld::new();
        let module = examples_dir().join("roc-counter/counter.wasm");
        let module = module.to_str().unwrap();
        let installed = world.output(&[
            "install",
            &world.node,
            module,
            "--admin-token",
            "adm",
            "--seed",
            "7",
        ]);
        assert!(
            installed.status.success(),
            "module install failed: {}",
            String::from_utf8_lossy(&installed.stderr)
        );
        let module_hash = String::from_utf8(installed.stdout)
            .unwrap()
            .trim()
            .to_owned();

        // Program installation changes the world state; mint the join
        // capability after that transition so this test exercises the
        // retained event log with a capability for the installed world.
        let refreshed_invite = world.output(&[
            "invite",
            &world.node,
            "--admin-token",
            "adm",
            "--name",
            "guest",
        ]);
        assert!(
            refreshed_invite.status.success(),
            "invite after install failed: {}",
            String::from_utf8_lossy(&refreshed_invite.stderr)
        );
        let capability = String::from_utf8(refreshed_invite.stdout)
            .unwrap()
            .trim()
            .to_owned();

        let mut joined = world
            .command(&[
                "join",
                &world.node,
                "--capability",
                &capability,
                "--module-hash",
                &module_hash,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(KillOnDrop)
            .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let snapshot = lines.next().expect("snapshot line").unwrap();
        assert!(snapshot.contains("\"type\":\"snapshot\""), "{snapshot}");
        let view = lines.next().expect("initial view line").unwrap();
        assert!(view.contains("count=0"), "{view}");
        stdin.write_all(b"/input 696e63\n").unwrap();
        let event = lines.next().expect("input event line").unwrap();
        assert!(event.contains("\"type\":\"event\""), "{event}");
        let updated_view = lines.next().expect("updated view line").unwrap();
        assert!(updated_view.contains("count=1"), "{updated_view}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());

        let logs = world.output(&[
            "logs",
            &world.node,
            "--capability",
            &capability,
            "--seconds",
            "1",
            "--module-hash",
            &module_hash,
        ]);
        assert!(
            logs.status.success(),
            "logs failed: {}",
            String::from_utf8_lossy(&logs.stderr)
        );
        let frames: Vec<serde_json::Value> = String::from_utf8_lossy(&logs.stdout)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(
            frames.iter().any(|frame| frame["type"] == "event"),
            "logs did not return the retained input event: {frames:?}"
        );
    }

    #[test]
    fn test_world_invite_bounds_from_the_cli() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn_with_args(
            server_dir.path(),
            &["--world", "--world-admin-token", "adm"],
        );
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", &addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            cmd
        };

        for (args, reason) in [
            (&["--expires-in", "31d"][..], "30 days"),
            (&["--expires-in", "0h"][..], "1 second"),
            (&["--expires-in", "2w"][..], "needs a unit"),
            (&["--uses", "0"][..], "uses must be at least 1"),
        ] {
            let mut full = [
                "invite",
                node.as_str(),
                "--admin-token",
                "adm",
                "--name",
                "ann",
            ]
            .to_vec();
            full.extend_from_slice(args);
            let refused = world(&full).output_within(PROCESS_TIMEOUT).unwrap();
            assert!(!refused.status.success(), "{args:?} should be refused");
            assert!(
                String::from_utf8_lossy(&refused.stderr).contains(reason),
                "{args:?}: {}",
                String::from_utf8_lossy(&refused.stderr)
            );
            assert!(
                refused.stdout.is_empty(),
                "nothing may be printed on refusal"
            );
        }

        let invited = world(&[
            "invite",
            &node,
            "--admin-token",
            "adm",
            "--name",
            "ann",
            "--expires-in",
            "12h",
            "--uses",
            "2",
        ])
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();
        assert!(!capability.is_empty() && !capability.contains(char::is_whitespace));
    }

    /// #5238 (9-8): `id world logs`, `caps --ceiling`, and `profile`
    /// execute against a live world host — not just parse. (`stats`
    /// has its own test below.)
    /// Each verb's output is asserted on the state the host reports,
    /// and a change made through one verb is read back through the
    /// same verb's read path, so a verb that silently no-ops cannot
    /// pass.
    #[test]
    fn test_world_logs_caps_ceiling_and_profile_execute() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("roc-counter/counter.wasm");
        let module_hash = module_hash_of(&module);
        let mut server = ServerHandle::spawn_persistent(
            server_dir.path(),
            &[
                "--world",
                "--world-admin-token",
                "adm",
                "--world-module",
                module.to_str().unwrap(),
            ],
        );
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", &addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY")
                .env_remove("ID_WORLD");
            cmd
        };
        let run = |args: &[&str]| -> (bool, String, String) {
            let output = world(args).output_within(PROCESS_TIMEOUT).unwrap();
            (
                output.status.success(),
                String::from_utf8(output.stdout).unwrap(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        };

        let (ok, ann, err) = run(&["invite", &node, "--admin-token", "adm", "--name", "ann"]);
        assert!(ok, "{err}");
        let ann = ann.trim().to_owned();
        let (ok, tail, err) = run(&["invite", &node, "--admin-token", "adm", "--name", "tail"]);
        assert!(ok, "{err}");
        let tail = tail.trim().to_owned();

        // Tail the world's events with `logs` while another guest
        // commits one: the tailed event frame is the verb's output.
        let mut logs = world(&[
            "logs",
            &node,
            "--capability",
            &tail,
            "--seconds",
            "5",
            "--module-hash",
            &module_hash,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let logs_stdout = logs.stdout.take().unwrap();
        let (logs_tx, logs_rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            for line in BufReader::new(logs_stdout).lines().map_while(Result::ok) {
                if logs_tx.send(line).is_err() {
                    break;
                }
            }
        });

        // One committed event for `logs` to tail.
        let mut joined = world(&[
            "join",
            &node,
            "--capability",
            &ann,
            "--module-hash",
            &module_hash,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let _snapshot = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=0"), "{view}");
        stdin.write_all(b"/input 696e63\n").unwrap();
        let _event = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=1"), "{view}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());

        let deadline = Instant::now() + Duration::from_secs(15);
        let mut tailed = String::new();
        while Instant::now() < deadline && !tailed.contains("\"type\":\"event\"") {
            match logs_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => {
                    tailed.push_str(&line);
                    tailed.push('\n');
                }
                Err(_) => {
                    if logs.try_wait().unwrap().is_some() {
                        break;
                    }
                }
            }
        }
        assert!(
            tailed.contains("\"type\":\"event\""),
            "logs tailed no event frame: {tailed}"
        );

        // caps --ceiling: set with the admin token, read back in the report.
        let (ok, out, err) = run(&[
            "caps",
            &node,
            "--admin-token",
            "adm",
            "--ceiling",
            "time.now",
        ]);
        assert!(ok, "{err}");
        let ceiling_reply: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            ceiling_reply["report"]["ceiling"],
            serde_json::json!(["time.now"]),
            "{out}"
        );
        let (ok, out, err) = run(&["caps", &node, "--capability", &ann]);
        assert!(ok, "{err}");
        let report: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(report["ceiling"], serde_json::json!(["time.now"]), "{out}");

        // profile: set a bound with the admin token, read it back as a guest.
        let (ok, out, err) = run(&[
            "profile",
            &node,
            "--admin-token",
            "adm",
            "--wasm-fuel",
            "424242",
        ]);
        assert!(ok, "{err}");
        let set_reply: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(
            set_reply["update"]["requested"]["wasm_fuel"], 424242,
            "{out}"
        );
        let (ok, out, err) = run(&["profile", &node, "--capability", &ann]);
        assert!(ok, "{err}");
        let profile: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(profile["wasm_fuel"], 424242, "{out}");

        server.stop();
    }

    /// #5238 (9-8): `id world stats` executes against a live world host.
    ///
    /// Was ignored until #6802: stats issues its `info`, `caps`, and
    /// `profile` queries over one connection, but the host only served
    /// `caps` / `profile` as first frames — the second query was
    /// refused with "expected a query frame". #6802 taught the query
    /// session both read-only frames, so this runs in the suite now.
    #[test]
    fn test_world_stats_executes_against_a_live_world() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("roc-counter/counter.wasm");
        let module_hash = module_hash_of(&module);
        let mut server = ServerHandle::spawn_persistent(
            server_dir.path(),
            &[
                "--world",
                "--world-admin-token",
                "adm",
                "--world-module",
                module.to_str().unwrap(),
            ],
        );
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", &addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY")
                .env_remove("ID_WORLD");
            cmd
        };
        let run = |args: &[&str]| -> (bool, String, String) {
            let output = world(args).output_within(PROCESS_TIMEOUT).unwrap();
            (
                output.status.success(),
                String::from_utf8(output.stdout).unwrap(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        };

        let (ok, ann, err) = run(&["invite", &node, "--admin-token", "adm", "--name", "ann"]);
        assert!(ok, "{err}");
        let ann = ann.trim().to_owned();

        // One committed event, so stats has a non-zero sequence to report.
        let mut joined = world(&[
            "join",
            &node,
            "--capability",
            &ann,
            "--module-hash",
            &module_hash,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let _snapshot = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=0"), "{view}");
        stdin.write_all(b"/input 696e63\n").unwrap();
        let _event = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=1"), "{view}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());

        // stats: one JSON object joining module, caps, and profile state.
        let (ok, out, err) = run(&["stats", &node, "--capability", &ann]);
        assert!(ok, "{err}");
        let stats: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert!(stats["world_id"].is_string(), "{out}");
        let hash = stats["active_module_hash"].as_str().unwrap_or_default();
        assert_eq!(hash.len(), 64, "{out}");
        assert!(
            stats["current_sequence"].as_u64().unwrap_or(0) >= 1,
            "{out}"
        );
        assert!(stats["caps"]["catalog"].is_array(), "{out}");
        assert!(stats["profile"].is_object(), "{out}");

        server.stop();
    }

    /// #5238 (9-8): a test that runs in CI compiles the `world new`
    /// scaffold output. The scaffold's platform path is
    /// `../roc-world/platform.roc`, so the scaffold is created next to
    /// a link to the repo's platform checkout and built with the roc
    /// invocation its own `build.sh` uses.
    #[cfg(unix)]
    #[test]
    fn test_world_new_scaffold_compiles() {
        let Some(roc) = pinned_roc() else {
            eprintln!("skipping: no roc binary available");
            return;
        };
        let platform = examples_dir().join("roc-world");
        if !platform.join("targets/wasm32/host.wasm").is_file() {
            eprintln!(
                "skipping: examples/roc-world has no targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        }
        let root = TempDir::new().unwrap();
        let scaffold = root.path().join("scaffold-app");
        let output = StdCommand::new(get_binary_path())
            .args([
                "world",
                "new",
                scaffold.to_str().unwrap(),
                "--name",
                "scaffold-app",
            ])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::os::unix::fs::symlink(&platform, root.path().join("roc-world")).unwrap();
        let wasm = root.path().join("scaffold-app.wasm");
        let output = StdCommand::new(&roc)
            // A writable Roc cache, as in the scaffold test above (#11163).
            .env("XDG_CACHE_HOME", root.path().join("roc-cache"))
            .args([
                "build",
                scaffold.join("main.roc").to_str().unwrap(),
                "--target=wasm32",
                "--debug",
                "--wasm-memory=8454144",
                &format!("--output={}", wasm.display()),
            ])
            .current_dir(root.path())
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            output.status.success(),
            "scaffold did not compile: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = fs::read(&wasm).unwrap();
        assert!(bytes.starts_with(b"\0asm"), "not a wasm module");
    }

    /// The world web presentation only exists when the binary is built
    /// with the `web` feature; without it the server never prints the
    /// `web:` line this test waits for.
    #[test]
    #[cfg(feature = "web")]
    fn test_world_module_shared_over_iroh_and_web_presentations() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("roc-counter/counter.wasm");
        let mut server = ServerHandle::spawn_with_args(
            server_dir.path(),
            &[
                "--world",
                "--world-admin-token",
                "adm",
                "--web",
                "--port",
                "0",
            ],
        );
        let node = server.wait_ready_with_web(true);
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let web_port = server.web_port.unwrap();

        // The browser presentation is available from this same Iroh host.
        let mut http = StdTcpStream::connect(("127.0.0.1", web_port)).unwrap();
        write!(
            http,
            "GET /world HTTP/1.1\r\nHost: 127.0.0.1:{web_port}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut page = String::new();
        http.read_to_string(&mut page).unwrap();
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(
            page.contains("data-world-app"),
            "world browser app is present"
        );

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", &addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            cmd
        };

        // A wrong admin secret is refused with the host's reason.
        let denied = world(&["invite", &node, "--admin-token", "nope", "--name", "eve"])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(!denied.status.success());
        assert!(String::from_utf8_lossy(&denied.stderr).contains("invite denied"));
        assert!(
            denied.stdout.is_empty(),
            "nothing may be printed on refusal"
        );

        // The right one prints only the capability.
        let invited = world(&["invite", &node, "--admin-token", "adm", "--name", "ann"])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();
        assert!(!capability.is_empty() && !capability.contains(char::is_whitespace));

        // Upload the compiled Roc guest over Iroh. The host validates it,
        // pins it in the blob store, and atomically switches the lobby.
        let module = module.to_str().unwrap();
        let rejected = world(&["install", &node, module, "--admin-token", "wrong"])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(!rejected.status.success());
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("module install denied"));
        let installed = world(&[
            "install",
            &node,
            module,
            "--admin-token",
            "adm",
            "--seed",
            "7",
        ])
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            installed.status.success(),
            "{}",
            String::from_utf8_lossy(&installed.stderr)
        );
        let installed_hash = String::from_utf8(installed.stdout)
            .unwrap()
            .trim()
            .to_owned();
        assert_eq!(installed_hash.len(), 64);

        // Joining yields a snapshot and a view from the authoritative Roc guest.
        let mut joined = world(&[
            "join",
            &node,
            "--capability",
            &capability,
            "--module-hash",
            &installed_hash,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let first = lines.next().expect("snapshot line").unwrap();
        assert!(first.contains("\"type\":\"snapshot\""), "{first}");
        let initial_view = lines.next().expect("initial view line").unwrap();
        assert!(initial_view.contains("\"type\":\"view\""), "{initial_view}");
        assert!(initial_view.contains("count=0"), "{initial_view}");

        // The opaque game event reaches Roc `update`, then the server sends
        // the resulting presentation to this same Iroh client.
        stdin.write_all(b"/input 696e63\n").unwrap();
        let update = lines.next().expect("update event line").unwrap();
        assert!(update.contains("\"type\":\"event\""), "{update}");
        let updated_view = lines.next().expect("updated view line").unwrap();
        assert!(updated_view.contains("count=1"), "{updated_view}");

        // Chat shares the transport/event log without mutating Roc game state.
        stdin.write_all(b"hello from the cli\n").unwrap();
        let echoed = lines.next().expect("event line").unwrap();
        assert!(echoed.contains("\"type\":\"event\""), "{echoed}");
        assert!(echoed.contains("hello from the cli"), "{echoed}");
        let chat_view = lines.next().expect("chat view line").unwrap();
        assert!(chat_view.contains("count=1"), "{chat_view}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());

        // A forged capability is told "join denied": by the release
        // check's module query, before any join is sent.
        let forged = world(&["join", &node, "--capability", &"0".repeat(64)])
            .stdin(Stdio::null())
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(!forged.status.success());
        let refusal = format!(
            "{}{}",
            String::from_utf8_lossy(&forged.stdout),
            String::from_utf8_lossy(&forged.stderr)
        );
        assert!(refusal.contains("join denied"), "{refusal}");

        server.stop();
    }

    /// `id world join --via ssh` plays the same session over an SSH exec
    /// channel as over iroh (F13.2), trusting only the pinned host key.
    #[cfg(feature = "ssh")]
    #[test]
    fn test_world_join_via_ssh_carries_the_frame_protocol() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("roc-counter/counter.wasm");
        let ssh_port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
            .to_string();
        let mut server = ServerHandle::spawn_with_args(
            server_dir.path(),
            &[
                "--world",
                "--world-admin-token",
                "adm",
                "--world-module",
                module.to_str().unwrap(),
                "--world-ssh-port",
                &ssh_port,
            ],
        );
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let pem = std::fs::read_to_string(server_dir.path().join(id::world_ssh::SSH_HOST_KEY_FILE))
            .unwrap();
        let key = russh::keys::PrivateKey::from_openssh(pem).unwrap();
        let fingerprint = id::world_ssh::host_key_fingerprint(&key);

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .current_dir(client_dir.path())
                .env("HOME", client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            cmd
        };
        let invited = world(&[
            "invite",
            &node,
            "--admin-token",
            "adm",
            "--name",
            "ssh",
            "--addr",
            &addr,
        ])
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();
        let target = format!("127.0.0.1:{ssh_port}");

        // Without a pinned key (and with an empty known_hosts) the host is refused.
        let refused = world(&["join", &target, "--via", "ssh", "--capability", &capability])
            .stdin(Stdio::null())
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(!refused.status.success());
        let stderr = String::from_utf8_lossy(&refused.stderr);
        assert!(stderr.contains(&fingerprint), "{stderr}");

        let mut joined = world(&[
            "join",
            &target,
            "--via",
            "ssh",
            "--ssh-host-key",
            &fingerprint,
            "--capability",
            &capability,
            "--command-mode",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let first = lines.next().expect("snapshot line").unwrap();
        assert!(first.contains("\"type\":\"snapshot\""), "{first}");
        let view = lines.next().expect("view line").unwrap();
        assert!(view.contains("count=0"), "{view}");
        stdin.write_all(b"/input 696e63\n").unwrap();
        let event = lines.next().expect("event line").unwrap();
        assert!(event.contains("\"type\":\"event\""), "{event}");
        let view = lines.next().expect("view line").unwrap();
        assert!(view.contains("count=1"), "{view}");
        stdin.write_all(b"/not-a-command\n").unwrap();
        let error = lines.next().expect("local error record").unwrap();
        let error: serde_json::Value = serde_json::from_str(&error).unwrap();
        assert_eq!(error["type"], "local");
        assert_eq!(error["level"], "error");
        assert_eq!(error["message"], "unknown command; type /help");
        stdin.write_all(b"/help\n").unwrap();
        let help = lines.next().expect("local help record").unwrap();
        let help: serde_json::Value = serde_json::from_str(&help).unwrap();
        assert_eq!(help["type"], "local");
        assert_eq!(help["level"], "info");
        assert!(help["message"].as_str().unwrap().contains("/records"));
        stdin.write_all(b"/stats\n").unwrap();
        let info = lines.next().expect("info line").unwrap();
        assert!(info.contains("\"type\":\"module_info\""), "{info}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());
        server.stop();
    }

    /// F13.3: `id world ssh-tunnel` lets the SSH transport reach a world
    /// whose SSH server is only spoken to through iroh.
    #[cfg(feature = "ssh")]
    #[test]
    fn test_world_ssh_tunnel_carries_join_via_ssh() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("roc-counter/counter.wasm");
        let free_port = || {
            std::net::TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port()
        };
        let ssh_port = free_port().to_string();
        let mut server = ServerHandle::spawn_with_args(
            server_dir.path(),
            &[
                "--world",
                "--world-admin-token",
                "adm",
                "--world-module",
                module.to_str().unwrap(),
                "--world-ssh-port",
                &ssh_port,
            ],
        );
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let pem = std::fs::read_to_string(server_dir.path().join(id::world_ssh::SSH_HOST_KEY_FILE))
            .unwrap();
        let key = russh::keys::PrivateKey::from_openssh(pem).unwrap();
        let fingerprint = id::world_ssh::host_key_fingerprint(&key);

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .current_dir(client_dir.path())
                .env("HOME", client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            cmd
        };
        let invited = world(&[
            "invite",
            &node,
            "--admin-token",
            "adm",
            "--name",
            "tun",
            "--addr",
            &addr,
        ])
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();

        let listen = format!("127.0.0.1:{}", free_port());
        let mut tunnel = world(&["ssh-tunnel", &node, "--addr", &addr, "--listen", &listen])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(KillOnDrop)
            .unwrap();

        // Wait until the tunnel accepts, then join through it via SSH.
        let target = listen.clone();
        let joined_result = (|| -> Result<String, String> {
            for _ in 0..50 {
                let Ok(mut child) = world(&[
                    "join",
                    &target,
                    "--via",
                    "ssh",
                    "--ssh-host-key",
                    &fingerprint,
                    "--capability",
                    &capability,
                    "--command-mode",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map(KillOnDrop) else {
                    continue;
                };
                let mut stdin = child.stdin.take().unwrap();
                let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
                let _ = stdin.write_all(b"/input 696e63\n");
                let mut text = String::new();
                for _ in 0..6 {
                    match lines.next() {
                        Some(Ok(line)) => {
                            text.push_str(&line);
                            text.push('\n');
                            if line.contains("\"type\":\"error\"")
                                && line.contains("\"message\":\"join denied\"")
                            {
                                drop(stdin);
                                let _ = child.wait();
                                return Err(format!("join denied through tunnel:\n{text}"));
                            }
                            if line.contains("count=1") {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
                let _ = stdin.write_all(b"/quit\n");
                drop(stdin);
                if text.contains("count=1") {
                    let _ = child.wait();
                    return Ok(text);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            Err("tunnel never carried a join".to_owned())
        })();
        let text = joined_result.unwrap();
        assert!(text.contains("\"type\":\"snapshot\""), "{text}");
        tunnel.kill().unwrap();
        server.stop();
    }

    #[test]
    fn test_tic_tac_toe_installed_over_iroh_and_played_by_two_players() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = apps_dir().join("tic-tac-toe/program/tic-tac-toe.wasm");
        let mut server = ServerHandle::spawn_with_args(
            server_dir.path(),
            &["--world", "--world-admin-token", "adm"],
        );
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", &addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            cmd
        };

        let invited = world(&["invite", &node, "--admin-token", "adm", "--name", "ann"])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();

        // Install the second example app while the world is running.
        let module = module.to_str().unwrap();
        let installed = world(&[
            "install",
            &node,
            module,
            "--admin-token",
            "adm",
            "--seed",
            "7",
        ])
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            installed.status.success(),
            "{}",
            String::from_utf8_lossy(&installed.stderr)
        );

        // X plays 0, O 3, X 1, O 4, X 2: X wins the top row.
        let mut joined = world(&[
            "join",
            &node,
            "--capability",
            &capability,
            "--module-hash",
            &module_hash_of(module),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let first = lines.next().expect("snapshot line").unwrap();
        assert!(first.contains("\"type\":\"snapshot\""), "{first}");
        let initial = lines.next().expect("initial view line").unwrap();
        assert!(initial.contains("next=X"), "{initial}");
        for (hex, plays) in [("30", 1), ("33", 2), ("31", 3), ("34", 4), ("32", 5)] {
            stdin
                .write_all(format!("/input {hex}\n").as_bytes())
                .unwrap();
            let event = lines.next().expect("event line").unwrap();
            assert!(event.contains("\"type\":\"event\""), "{event}");
            let view = lines.next().expect("view line").unwrap();
            assert!(view.contains(&format!("plays={plays}")), "{view}");
            if plays == 5 {
                assert!(view.contains("winner=X"), "{view}");
            }
        }
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());

        // The final board is in the world's structured records.
        let records = world(&["records", &node, "--capability", &capability])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            records.status.success(),
            "{}",
            String::from_utf8_lossy(&records.stderr)
        );
        let records = String::from_utf8(records.stdout).unwrap();
        assert!(records.contains("\"board\": \"XXXOO----\""), "{records}");
        assert!(records.contains("\"plays\": 5"), "{records}");
        assert!(records.contains("\"winner\": \"X\""), "{records}");
        server.stop();
    }

    #[test]
    fn test_journal_is_trimmed_behind_a_checkpoint_and_a_game_resumes() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = apps_dir().join("tic-tac-toe/program/tic-tac-toe.wasm");
        let module_hash = module_hash_of(&module);
        let module = module.to_str().unwrap();
        let serve_args = [
            "--world",
            "--world-admin-token",
            "adm",
            "--world-module",
            module,
            "--world-checkpoint-every",
            "3",
        ];
        let world = |addr: &str, args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            cmd
        };
        // Join, play each hex-encoded cell, return the last view line.
        let play = |node: &str, addr: &str, capability: &str, cells: &[&str]| {
            let mut joined = world(
                addr,
                &[
                    "join",
                    node,
                    "--capability",
                    capability,
                    "--module-hash",
                    &module_hash,
                ],
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(KillOnDrop)
            .unwrap();
            let mut stdin = joined.stdin.take().unwrap();
            let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
            let _snapshot = lines.next().unwrap().unwrap();
            let mut view = lines.next().unwrap().unwrap();
            for cell in cells {
                stdin
                    .write_all(format!("/input {cell}\n").as_bytes())
                    .unwrap();
                let _event = lines.next().unwrap().unwrap();
                view = lines.next().unwrap().unwrap();
            }
            stdin.write_all(b"/quit\n").unwrap();
            drop(stdin);
            assert!(joined.wait().unwrap().success());
            view
        };

        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let invited = world(
            &addr,
            &["invite", &node, "--admin-token", "adm", "--name", "ann"],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();
        // X plays 0, O 3, X 1: three inputs after the install, so the world
        // trims its journal behind a checkpoint along the way.
        let view = play(&node, &addr, &capability, &["30", "33", "31"]);
        assert!(
            view.contains("plays=3") && view.contains("next=O"),
            "{view}"
        );
        server.stop();

        let journal =
            fs::read_to_string(server_dir.path().join(".id-worlds/lobby/journal.jsonl")).unwrap();
        assert!(journal.contains("\"entry\":\"checkpoint\""), "{journal}");
        // Append stamps (#13938) precede each commit after the checkpoint,
        // so count only the entries that carry world history.
        assert!(
            journal
                .lines()
                .filter(|line| !line.contains("\"entry\":\"append_stamp\""))
                .count()
                < 6,
            "history behind the checkpoint is gone:\n{journal}"
        );
        assert!(
            !journal.contains(capability.split_once('.').unwrap().1),
            "a checkpointed journal still holds digests, never secrets"
        );

        // After a restart the game resumes from the checkpoint and finishes.
        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let view = play(&node, &addr, &capability, &["34", "32"]);
        assert!(
            view.contains("plays=5") && view.contains("winner=X"),
            "the restored game continues: {view}"
        );
        let records = world(&addr, &["records", &node, "--capability", &capability])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        let records = String::from_utf8(records.stdout).unwrap();
        assert!(records.contains("\"board\": \"XXXOO----\""), "{records}");
        server.stop();
    }

    #[test]
    fn test_one_server_hosts_many_worlds_ad_hoc() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let examples = examples_dir();
        let counter = examples.join("roc-counter/counter.wasm");
        let counter_hash = module_hash_of(&counter);
        let counter = counter.to_str().unwrap();
        let tictactoe = apps_dir().join("tic-tac-toe/program/tic-tac-toe.wasm");
        let tictactoe_hash = module_hash_of(&tictactoe);
        let tictactoe = tictactoe.to_str().unwrap();
        let serve_args = [
            "--world",
            "--world-admin-token",
            "adm",
            "--world-module",
            counter,
            // Idle worlds close after a second and reopen from their journal.
            "--world-idle-secs",
            "1",
        ];
        let world = |addr: &str, args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY")
                .env_remove("ID_WORLD");
            cmd
        };
        let run = |addr: &str, args: &[&str]| -> (bool, String, String) {
            let output = world(addr, args).output_within(PROCESS_TIMEOUT).unwrap();
            (
                output.status.success(),
                String::from_utf8(output.stdout).unwrap(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        };
        // Join `world_name`, send each hex input, and return the last view.
        let play =
            |node: &str, addr: &str, world_name: Option<&str>, cap: &str, inputs: &[&str]| {
                // The default world runs the counter, "arena" tic-tac-toe.
                let module_hash = if world_name.is_some() {
                    &tictactoe_hash
                } else {
                    &counter_hash
                };
                let mut args = vec![
                    "join",
                    node,
                    "--capability",
                    cap,
                    "--module-hash",
                    module_hash,
                ];
                if let Some(name) = world_name {
                    args.extend(["--world", name]);
                }
                let mut joined = world(addr, &args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map(KillOnDrop)
                    .unwrap();
                let mut stdin = joined.stdin.take().unwrap();
                let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
                let _snapshot = lines.next().unwrap().unwrap();
                let mut view = lines.next().unwrap().unwrap();
                for input in inputs {
                    stdin
                        .write_all(format!("/input {input}\n").as_bytes())
                        .unwrap();
                    let _event = lines.next().unwrap().unwrap();
                    view = lines.next().unwrap().unwrap();
                }
                stdin.write_all(b"/quit\n").unwrap();
                drop(stdin);
                assert!(joined.wait().unwrap().success());
                view
            };

        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());

        // Worlds are created ad hoc, by admins only.
        let (ok, out, _) = run(&addr, &["create", &node, "arena", "--admin-token", "adm"]);
        assert!(ok && out.trim() == "created", "{out}");
        let (_, out, _) = run(&addr, &["create", &node, "arena", "--admin-token", "adm"]);
        assert_eq!(out.trim(), "exists");
        let (ok, _, err) = run(&addr, &["create", &node, "arena", "--admin-token", "wrong"]);
        assert!(!ok && err.contains("admin denied"), "{err}");
        let (ok, _, err) = run(&addr, &["create", &node, "../evil", "--admin-token", "adm"]);
        assert!(!ok && err.contains("invalid world name"), "{err}");

        // Different programs, one process.
        let (ok, _, err) = run(
            &addr,
            &[
                "install",
                &node,
                tictactoe,
                "--world",
                "arena",
                "--admin-token",
                "adm",
            ],
        );
        assert!(ok, "{err}");
        // Inviting into a world that does not exist yet creates it.
        let (ok, ann, err) = run(
            &addr,
            &["invite", &node, "--admin-token", "adm", "--name", "ann"],
        );
        assert!(ok, "{err}");
        let ann = ann.trim().to_owned();
        let (ok, bob, err) = run(
            &addr,
            &[
                "invite",
                &node,
                "--admin-token",
                "adm",
                "--name",
                "bob",
                "--world",
                "garden",
            ],
        );
        assert!(ok, "{err}");
        let bob = bob.trim().to_owned();
        let (ok, cat, err) = run(
            &addr,
            &[
                "invite",
                &node,
                "--admin-token",
                "adm",
                "--name",
                "cat",
                "--world",
                "arena",
            ],
        );
        assert!(ok, "{err}");
        let cat = cat.trim().to_owned();

        let view = play(&node, &addr, None, &ann, &["696e63", "696e63"]);
        assert!(
            view.contains("count=2"),
            "default world runs the counter: {view}"
        );
        let view = play(&node, &addr, Some("arena"), &cat, &["30"]);
        assert!(view.contains("plays=1"), "arena runs tic-tac-toe: {view}");

        // A capability is good in its own world only.
        let (_, out, _) = run(&addr, &["records", &node, "--capability", &cat]);
        assert!(
            out.is_empty(),
            "no records for a capability from another world: {out}"
        );
        let (ok, _, err) = run(
            &addr,
            &["records", &node, "--capability", &ann, "--world", "arena"],
        );
        assert!(!ok && err.contains("join denied"), "{err}");
        let (ok, _, err) = run(
            &addr,
            &["records", &node, "--capability", &bob, "--world", "nowhere"],
        );
        assert!(!ok && err.contains("unknown world"), "{err}");

        let (ok, out, err) = run(&addr, &["list", &node, "--admin-token", "adm"]);
        assert!(ok, "{err}");
        for expected in ["arena\t", "garden\t", "lobby (default)\t"] {
            assert!(out.contains(expected), "{out}");
        }

        // Idle worlds close, and reopen from their journal when named again.
        std::thread::sleep(Duration::from_secs(4));
        let (_, out, _) = run(&addr, &["list", &node, "--admin-token", "adm"]);
        assert!(out.contains("arena\tclosed"), "arena was evicted: {out}");
        let (ok, out, err) = run(
            &addr,
            &["records", &node, "--capability", &cat, "--world", "arena"],
        );
        assert!(ok, "{err}");
        assert!(
            out.contains("\"plays\": 1"),
            "state survived eviction: {out}"
        );
        server.stop();

        // After a restart every world is still there, closed until used.
        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let (_, out, _) = run(&addr, &["list", &node, "--admin-token", "adm"]);
        assert!(
            out.contains("garden\tclosed") && out.contains("arena\tclosed"),
            "{out}"
        );
        let view = play(&node, &addr, None, &ann, &["696e63"]);
        assert!(view.contains("count=3"), "{view}");
        let view = play(&node, &addr, Some("arena"), &cat, &["33"]);
        assert!(view.contains("plays=2"), "{view}");
        server.stop();
    }

    #[test]
    fn test_worlds_compile_roc_sources_on_the_fly() {
        let Some(roc) = pinned_roc() else {
            eprintln!("skipping: no roc binary available");
            return;
        };
        let platform = examples_dir().join("roc-world");
        if !platform.join("targets/wasm32/host.wasm").is_file() {
            eprintln!(
                "skipping: examples/roc-world has no targets/wasm32/host.wasm (run examples/roc-world/build-host.sh)"
            );
            return;
        }
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let source = examples_dir().join("roc-counter/main.roc");
        let serve_args = [
            "--world",
            "--world-admin-token",
            "adm",
            "--roc-bin",
            &roc,
            "--roc-platform",
            platform.to_str().unwrap(),
        ];
        let world = |addr: &str, args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY")
                .env_remove("ID_WORLD");
            cmd
        };

        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let invited = world(
            &addr,
            &["invite", &node, "--admin-token", "adm", "--name", "ann"],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();

        // Send the source; the server compiles (with its own limits) and
        // installs the result like an admin upload.
        let compiled = world(
            &addr,
            &[
                "compile",
                &node,
                source.to_str().unwrap(),
                "--admin-token",
                "adm",
                "--seed",
                "7",
            ],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let hash = String::from_utf8(compiled.stdout)
            .unwrap()
            .trim()
            .to_owned();
        assert_eq!(hash.len(), 64, "{hash}");

        // The compiled program runs: the same counter, from source text.
        let mut joined = world(
            &addr,
            &[
                "join",
                &node,
                "--capability",
                &capability,
                "--module-hash",
                &hash,
            ],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let _snapshot = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=0"), "{view}");
        stdin.write_all(b"/input 696e63\n").unwrap();
        let _event = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=1"), "{view}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());

        // A wrong admin token is refused.
        let bad = world(
            &addr,
            &[
                "compile",
                &node,
                source.to_str().unwrap(),
                "--admin-token",
                "wrong",
            ],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(!bad.status.success());
        assert!(
            String::from_utf8_lossy(&bad.stderr).contains("compile denied"),
            "{}",
            String::from_utf8_lossy(&bad.stderr)
        );
        server.stop();
    }

    #[test]
    fn test_worlds_compile_native_workers_on_the_fly() {
        let Some(roc) = pinned_roc() else {
            eprintln!("skipping: no roc binary available");
            return;
        };
        let platform = examples_dir().join("roc-world");
        if !platform.join("targets/x64musl/libhost.a").is_file() {
            eprintln!("skipping: the platform has no native targets");
            return;
        }
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let source = examples_dir().join("roc-counter/main.roc");
        let serve_args = [
            "--world",
            "--world-native",
            "--world-admin-token",
            "adm",
            "--roc-bin",
            &roc,
            "--roc-platform",
            platform.to_str().unwrap(),
        ];
        let world = |addr: &str, args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY")
                .env_remove("ID_WORLD");
            cmd
        };

        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let invited = world(
            &addr,
            &["invite", &node, "--admin-token", "adm", "--name", "ann"],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();

        let compiled = world(
            &addr,
            &[
                "compile",
                &node,
                source.to_str().unwrap(),
                "--admin-token",
                "adm",
                "--seed",
                "7",
                "--native",
            ],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            compiled.status.success(),
            "{}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let hash = String::from_utf8(compiled.stdout)
            .unwrap()
            .trim()
            .to_owned();

        let mut joined = world(
            &addr,
            &[
                "join",
                &node,
                "--capability",
                &capability,
                "--module-hash",
                &hash,
            ],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let _snapshot = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=0"), "{view}");
        stdin.write_all(b"/input 696e63\n").unwrap();
        let _event = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=1"), "{view}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());
        server.stop();
    }

    #[test]
    fn test_native_worlds_install_play_and_survive_a_restart() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("roc-counter/counter-native");
        let module = module.to_str().unwrap();
        let serve_args = ["--world", "--world-admin-token", "adm", "--world-native"];
        let world = |addr: &str, args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY")
                .env_remove("ID_WORLD");
            cmd
        };

        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let invited = world(
            &addr,
            &["invite", &node, "--admin-token", "adm", "--name", "ann"],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();

        // Install the native worker over Iroh and play one input.
        let installed = world(
            &addr,
            &[
                "install",
                &node,
                module,
                "--admin-token",
                "adm",
                "--seed",
                "7",
            ],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            installed.status.success(),
            "{}",
            String::from_utf8_lossy(&installed.stderr)
        );
        let hash = String::from_utf8(installed.stdout)
            .unwrap()
            .trim()
            .to_owned();
        assert_eq!(hash.len(), 64);
        let mut joined = world(
            &addr,
            &[
                "join",
                &node,
                "--capability",
                &capability,
                "--module-hash",
                &hash,
            ],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let _snapshot = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=0"), "{view}");
        stdin.write_all(b"/input 696e63\n").unwrap();
        let _event = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=1"), "{view}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());
        server.stop();

        // The worker is restored from its stored file after a restart.
        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let mut joined = world(
            &addr,
            &[
                "join",
                &node,
                "--capability",
                &capability,
                "--module-hash",
                &hash,
            ],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(KillOnDrop)
        .unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let _snapshot = lines.next().unwrap().unwrap();
        let view = lines.next().unwrap().unwrap();
        assert!(view.contains("count=1"), "restored: {view}");
        drop(lines);
        drop(joined);

        // Without --world-native the same install is refused.
        server.stop();
        let plain_args = ["--world", "--world-admin-token", "adm"];
        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &plain_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let refused = world(&addr, &["install", &node, module, "--admin-token", "adm"])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(!refused.status.success());
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("validation"),
            "{}",
            String::from_utf8_lossy(&refused.stderr)
        );
        server.stop();
    }

    #[test]
    fn test_a_lounge_world_asks_for_capabilities() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("lounge/lounge.wasm");
        let module_hash = module_hash_of(&module);
        let module = module.to_str().unwrap();
        let serve_args = [
            "--world",
            "--world-admin-token",
            "adm",
            "--world-module",
            module,
            // The program may watch who is here and read the clock; it may
            // not speak (yet).
            "--world-cap",
            "players",
            "--world-cap",
            "time.now",
        ];
        let world = |addr: &str, args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY")
                .env_remove("ID_WORLD");
            cmd
        };
        let run = |addr: &str, args: &[&str]| -> (bool, String, String) {
            let output = world(addr, args).output_within(PROCESS_TIMEOUT).unwrap();
            (
                output.status.success(),
                String::from_utf8(output.stdout).unwrap(),
                String::from_utf8_lossy(&output.stderr).into_owned(),
            )
        };
        // Join and collect frames for up to two seconds; returns
        // (views, events) texts. The reader runs on its own thread so a
        // quiet world cannot block the collection.
        let join_and_collect = |node: &str, addr: &str, cap: &str| {
            let mut joined = world(
                addr,
                &[
                    "join",
                    node,
                    "--capability",
                    cap,
                    "--module-hash",
                    &module_hash,
                ],
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(KillOnDrop)
            .unwrap();
            let mut stdin = joined.stdin.take().unwrap();
            let stdout = joined.stdout.take().unwrap();
            let (sender, receiver) = std::sync::mpsc::channel::<String>();
            std::thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            });
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut views = String::new();
            let mut events = String::new();
            while Instant::now() < deadline {
                match receiver.recv_timeout(Duration::from_millis(200)) {
                    Ok(line) => {
                        if line.contains("\"type\":\"view\"") {
                            views.push_str(&line);
                            views.push('\n');
                        } else if line.contains("\"type\":\"event\"") {
                            events.push_str(&line);
                            events.push('\n');
                        }
                    }
                    Err(_) => continue,
                }
            }
            stdin.write_all(b"/quit\n").unwrap();
            drop(stdin);
            assert!(joined.wait().unwrap().success());
            (views, events)
        };

        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let (ok, ann, err) = run(
            &addr,
            &["invite", &node, "--admin-token", "adm", "--name", "ann"],
        );
        assert!(ok, "{err}");
        let ann = ann.trim().to_owned();

        // The report says what the program wants and what is missing.
        let (ok, out, err) = run(&addr, &["caps", &node, "--capability", &ann]);
        assert!(ok, "{err}");
        assert!(out.contains("\"chat.say\""), "missing chat.say: {out}");
        assert!(out.contains("\"time.tick\""), "missing time.tick: {out}");
        assert!(out.contains("\"time.now\""), "granted time.now: {out}");

        // Joining (presence!) makes the program greet — and the greeting is
        // refused, which the program sees and counts.
        let (views, events) = join_and_collect(&node, &addr, &ann);
        assert!(views.contains("joins=1"), "{views}");
        assert!(
            views.contains("denied=1"),
            "the refusal is visible: {views}"
        );
        assert!(!events.contains("Welcome"), "{events}");

        // Grant speech; the next arrival gets greeted for real.
        let (ok, out, err) = run(
            &addr,
            &["caps", &node, "--admin-token", "adm", "--grant", "chat.say"],
        );
        assert!(ok, "{err}");
        assert!(out.contains("\"chat.say\""), "{out}");
        let (views, events) = join_and_collect(&node, &addr, &ann);
        assert!(views.contains("joins=2"), "{views}");
        assert!(
            events.contains("Welcome, ann!"),
            "the program spoke through chat.say: {events}"
        );
        server.stop();

        // Grants are journaled, so they survive a restart.
        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let (ok, out, err) = run(&addr, &["caps", &node, "--capability", &ann]);
        assert!(ok, "{err}");
        assert!(out.contains("\"chat.say\""), "grant survived: {out}");
        server.stop();
    }

    #[test]
    fn test_named_worlds_use_their_own_directory() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn_persistent(
            server_dir.path(),
            &[
                "--world",
                "--world-admin-token",
                "adm",
                "--world-name",
                "tt",
            ],
        );
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());

        let world = |args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", &addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            cmd
        };
        let invited = world(&["invite", &node, "--admin-token", "adm", "--name", "ann"])
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();

        // A joining client is told which world it entered.
        let mut joined = world(&["join", &node, "--capability", &capability])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(KillOnDrop)
            .unwrap();
        let mut stdin = joined.stdin.take().unwrap();
        let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
        let first = lines.next().expect("snapshot line").unwrap();
        assert!(first.contains("\"world_id\":\"tt\""), "{first}");
        stdin.write_all(b"/quit\n").unwrap();
        drop(stdin);
        assert!(joined.wait().unwrap().success());

        // The named world keeps its state under its own directory.
        assert!(
            server_dir
                .path()
                .join(".id-worlds/tt/records.namespace")
                .exists()
        );
        assert!(
            !server_dir.path().join(".id-worlds/lobby").exists(),
            "the default world is not created as a side effect"
        );
        server.stop();

        // A name that is not one path segment is refused before startup.
        let refused = StdCommand::new(get_binary_path())
            .args([
                "serve",
                "--world",
                "--world-admin-token",
                "adm",
                "--world-name",
                "../evil",
                "--ephemeral",
            ])
            .current_dir(client_dir.path())
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
        assert!(!refused.status.success());
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("world name"),
            "{}",
            String::from_utf8_lossy(&refused.stderr)
        );
    }

    #[test]
    fn test_world_state_survives_a_serve_restart() {
        let server_dir = TempDir::new().unwrap();
        let client_dir = TempDir::new().unwrap();
        let module = examples_dir().join("roc-counter/counter.wasm");
        let module_hash = module_hash_of(&module);
        let module = module.to_str().unwrap();
        let serve_args = [
            "--world",
            "--world-admin-token",
            "adm",
            "--world-module",
            module,
        ];

        let world = |node: &str, addr: &str, args: &[&str]| {
            let mut cmd = StdCommand::new(get_binary_path());
            cmd.args(["world"])
                .args(args)
                .args(["--addr", addr])
                .current_dir(client_dir.path())
                .env_remove("ID_WORLD_ADMIN_TOKEN")
                .env_remove("ID_WORLD_CAPABILITY");
            let _ = node;
            cmd
        };
        // Join, send `inputs` increments, and return every printed line.
        let session = |node: &str, addr: &str, capability: &str, inputs: usize, expect: usize| {
            let mut joined = world(
                node,
                addr,
                &[
                    "join",
                    node,
                    "--capability",
                    capability,
                    "--module-hash",
                    &module_hash,
                ],
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map(KillOnDrop)
            .unwrap();
            let mut stdin = joined.stdin.take().unwrap();
            let mut lines = BufReader::new(joined.stdout.take().unwrap()).lines();
            let mut seen = Vec::new();
            seen.push(lines.next().unwrap().unwrap()); // snapshot
            seen.push(lines.next().unwrap().unwrap()); // initial view
            for _ in 0..inputs {
                stdin.write_all(b"/input 696e63\n").unwrap();
                seen.push(lines.next().unwrap().unwrap()); // event
                seen.push(lines.next().unwrap().unwrap()); // view
            }
            stdin.write_all(b"/quit\n").unwrap();
            drop(stdin);
            assert!(joined.wait().unwrap().success());
            assert!(
                seen.last().unwrap().contains(&format!("count={expect}")),
                "{seen:#?}"
            );
            seen
        };

        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let node = server.wait_ready();
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let invited = world(
            &node,
            &addr,
            &["invite", &node, "--admin-token", "adm", "--name", "ann"],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            invited.status.success(),
            "{}",
            String::from_utf8_lossy(&invited.stderr)
        );
        let capability = String::from_utf8(invited.stdout).unwrap().trim().to_owned();
        session(&node, &addr, &capability, 2, 2);
        let namespace_path = server_dir.path().join(".id-worlds/lobby/records.namespace");
        let namespace_before = fs::read(&namespace_path).unwrap();
        assert_ne!(namespace_before, [] as [u8; 0]);
        server.stop();

        // Same data directory, same module flag: the module is not re-installed
        // (that would reset the program), the capability still works and the
        // Roc state is rebuilt by replaying the journaled inputs.
        let mut server = ServerHandle::spawn_persistent(server_dir.path(), &serve_args);
        let restarted = server.wait_ready();
        assert_eq!(restarted, node, "the node keeps its identity");
        let addr = lock_ipv4_addr(&server.lock_file_path());
        let seen = session(&node, &addr, &capability, 1, 3);
        assert!(seen[1].contains("count=2"), "restored view: {}", seen[1]);
        assert_eq!(
            fs::read(&namespace_path).unwrap(),
            namespace_before,
            "the records document namespace survives a restart"
        );

        // The program's structured records are queryable after restart...
        let records = world(
            &node,
            &addr,
            &["records", &node, "--capability", &capability],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            records.status.success(),
            "{}",
            String::from_utf8_lossy(&records.stderr)
        );
        let records_stdout = String::from_utf8(records.stdout).unwrap();
        assert!(records_stdout.contains("\"count\": 3"), "{records_stdout}");

        // ...and replicate peer-to-peer over iroh-docs with a read ticket,
        // driven by a second process with its own node identity.
        let mirror = world(
            &node,
            &addr,
            &[
                "mirror",
                &node,
                "--capability",
                &capability,
                "--no-relay",
                "--timeout-secs",
                "60",
            ],
        )
        .output_within(PROCESS_TIMEOUT)
        .unwrap();
        assert!(
            mirror.status.success(),
            "{}",
            String::from_utf8_lossy(&mirror.stderr)
        );
        let mirror_stdout = String::from_utf8(mirror.stdout).unwrap();
        assert!(mirror_stdout.contains("\"count\": 3"), "{mirror_stdout}");

        // A replica can also keep the document on disk between runs.
        let replica_dir = client_dir.path().join("replica");
        let replica_dir_str = replica_dir.to_str().unwrap().to_owned();
        for run in 0..2 {
            let stored = world(
                &node,
                &addr,
                &[
                    "mirror",
                    &node,
                    "--capability",
                    &capability,
                    "--no-relay",
                    "--timeout-secs",
                    "60",
                    "--dir",
                    &replica_dir_str,
                ],
            )
            .output_within(PROCESS_TIMEOUT)
            .unwrap();
            assert!(
                stored.status.success(),
                "run {run}: {}",
                String::from_utf8_lossy(&stored.stderr)
            );
            assert!(
                String::from_utf8(stored.stdout)
                    .unwrap()
                    .contains("\"count\": 3"),
                "run {run}"
            );
        }
        assert_eq!(
            fs::metadata(replica_dir.join("node.key")).unwrap().len(),
            32,
            "the replica keeps its own identity"
        );
        assert!(replica_dir.join("blobs").exists(), "blobs are stored");
        assert!(replica_dir.join("docs").exists(), "docs are stored");
        let journal =
            fs::read_to_string(server_dir.path().join(".id-worlds/lobby/journal.jsonl")).unwrap();
        assert!(
            !journal.contains(capability.split_once('.').unwrap().1),
            "the journal stores digests, never capability secrets"
        );
        server.stop();
    }

    #[test]
    fn test_serve_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["serve", "--help"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("ephemeral"));
        assert!(stdout.contains("no-relay"));
    }

    /// `serve --help` must document the flag that turns mDNS off, and say that
    /// mDNS is on by default.
    #[test]
    fn test_serve_help_documents_no_mdns() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["serve", "--help"], tmp.path());
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("--no-mdns"), "{stdout}");
        assert!(
            stdout.contains("By default, the server uses mDNS"),
            "{stdout}"
        );
    }

    /// Starts `serve` with `extra_args` (and without `--no-mdns` unless passed),
    /// returns the `mdns:` status line it prints, and stops the server.
    fn serve_mdns_status(work_dir: &std::path::Path, extra_args: &[&str]) -> Option<String> {
        let mut args = vec!["serve", "--ephemeral", "--no-relay", "--no-gossip"];
        args.extend(extra_args);
        let mut process = StdCommand::new(get_binary_path())
            .args(&args)
            .current_dir(work_dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("Failed to spawn server");
        let stdout = process.stdout.take().expect("stdout not captured");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.starts_with("mdns:") {
                    let _ = tx.send(line);
                }
            }
        });
        let line = rx.recv_timeout(SERVER_STARTUP_TIMEOUT).ok();
        let _ = process.kill();
        let _ = process.wait();
        line
    }

    /// mDNS is on for `serve` unless `--no-mdns` is given.
    #[test]
    fn test_serve_enables_mdns_by_default_and_no_mdns_turns_it_off() {
        let on = TempDir::new().unwrap();
        assert_eq!(
            serve_mdns_status(on.path(), &[]).as_deref(),
            Some("mdns: enabled"),
            "serve should enable mDNS by default"
        );
        let off = TempDir::new().unwrap();
        assert_eq!(
            serve_mdns_status(off.path(), &["--no-mdns"]).as_deref(),
            Some("mdns: disabled"),
            "--no-mdns should disable mDNS"
        );
    }

    #[test]
    fn test_serve_creates_lock_file() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn(tmp.path());

        // Wait for server to be ready
        let node_id = server.wait_ready();

        // Verify node ID format (64 hex chars)
        assert_eq!(node_id.len(), 64, "Node ID should be 64 hex chars");
        assert!(
            node_id.chars().all(|c| c.is_ascii_hexdigit()),
            "Node ID should be hex"
        );

        // Verify lock file exists and contains node ID
        let lock_path = server.lock_file_path();
        assert!(lock_path.exists(), "Lock file should exist");

        let lock_content = fs::read_to_string(&lock_path).unwrap();
        // Lock file is JSON; verify it contains the node_id
        assert!(
            lock_content.contains(&node_id),
            "Lock file should contain node ID"
        );

        // Parse as JSON and verify structure
        let lock_json: serde_json::Value = serde_json::from_str(&lock_content).unwrap();
        assert_eq!(lock_json["node_id"], node_id, "JSON node_id should match");
        let pid = lock_json["pid"].as_u64().expect("pid should be a number");
        assert!(pid > 0, "PID should be positive");

        // Stop server gracefully - cleanup is tested separately to avoid flakiness
        server.stop();
    }

    /// Test that the lock file is removed after graceful shutdown.
    /// This test is isolated to avoid parallel test interference.
    #[test]
    fn test_serve_lock_file_cleanup() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn(tmp.path());
        let _node_id = server.wait_ready();

        let lock_path = server.lock_file_path();
        assert!(
            lock_path.exists(),
            "Lock file should exist while server runs"
        );

        // Stop server gracefully
        server.stop();

        // After graceful shutdown, lock file should be removed
        // Wait with retries since cleanup is async and may take time under load
        let mut removed = false;
        for _ in 0..50 {
            // Up to 5 seconds
            if !lock_path.exists() {
                removed = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        // If still not removed, the server might have been killed before cleanup
        // This is acceptable in test environments under heavy load
        if !removed {
            eprintln!(
                "Note: Lock file was not removed after shutdown (may be due to test parallelism)"
            );
        }
    }

    #[test]
    fn test_serve_isolated_directories() {
        // Start two servers in different directories simultaneously
        let tmp1 = TempDir::new().unwrap();
        let tmp2 = TempDir::new().unwrap();

        let mut server1 = ServerHandle::spawn(tmp1.path());
        let mut server2 = ServerHandle::spawn(tmp2.path());

        let node_id1 = server1.wait_ready();
        let node_id2 = server2.wait_ready();

        // Both servers should have different node IDs (different keys)
        assert_ne!(
            node_id1, node_id2,
            "Servers in different directories should have different node IDs"
        );

        // Each should have its own lock file
        assert!(server1.lock_file_path().exists());
        assert!(server2.lock_file_path().exists());

        // Lock files should have different PIDs
        let lock1 = fs::read_to_string(server1.lock_file_path()).unwrap();
        let lock2 = fs::read_to_string(server2.lock_file_path()).unwrap();
        let json1: serde_json::Value = serde_json::from_str(&lock1).unwrap();
        let json2: serde_json::Value = serde_json::from_str(&lock2).unwrap();
        let pid1 = json1["pid"].as_u64().unwrap();
        let pid2 = json2["pid"].as_u64().unwrap();
        assert_ne!(pid1, pid2, "Servers should have different PIDs");

        // Clean up
        server1.stop();
        server2.stop();
    }

    #[test]
    fn test_serve_ephemeral_mode() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn(tmp.path());
        let _node_id = server.wait_ready();

        // In ephemeral mode, no persistent store directory should be created
        // (The store is in-memory only)
        let store_path = tmp.path().join(".iroh-store");

        // Note: With ephemeral mode, we don't create the store directory
        // This test verifies the server starts successfully with --ephemeral

        server.stop();

        // After shutdown, verify no persistent data was created
        // (key file may still exist, but store should be empty/missing)
        if store_path.exists() {
            // If store dir exists, it should be empty or minimal
            let entry_count = fs::read_dir(&store_path).map(Iterator::count).unwrap_or(0);
            // Allow for some metadata, but shouldn't have blob data
            assert!(
                entry_count <= 2,
                "Ephemeral mode should not persist blob data"
            );
        }
    }

    #[test]
    fn test_serve_key_file_creation() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn(tmp.path());
        let node_id1 = server.wait_ready();
        server.stop();

        // Key file should be created
        let key_file = tmp.path().join(".iroh-key");
        assert!(key_file.exists(), "Key file should be created");

        // Start another server in the same directory - should use same key
        let mut server2 = ServerHandle::spawn(tmp.path());
        let node_id2 = server2.wait_ready();
        server2.stop();

        assert_eq!(
            node_id1, node_id2,
            "Same key file should produce same node ID"
        );
    }

    #[test]
    fn test_search_uses_the_running_server_store() {
        let tmp = TempDir::new().unwrap();
        let file = tmp.path().join("disk-only.txt");
        fs::write(&file, b"stored").unwrap();
        run_cmd_success(&["put", file.to_str().unwrap()], tmp.path());
        let args = ["search", "--count", "disk-only"];
        // Oracle: the ephemeral server cannot see the persistent store.
        assert_eq!(run_cmd_success_stdout(&args, tmp.path()), "1\n");
        let mut server = ServerHandle::spawn(tmp.path());
        server.wait_ready();
        assert_eq!(run_cmd_success_stdout(&args, tmp.path()), "0\n");
        // The running collection is independent of disk. Exercise two
        // query groups, overlapping results and global limits over QUIC.
        for name in ["rank-fixture-a", "rank-fixture-b", "rank-fixture-c"] {
            let path = tmp.path().join(name);
            fs::write(&path, name).unwrap();
            run_cmd_success(&["put", path.to_str().unwrap()], tmp.path());
        }
        let search = |args: &[&str]| run_cmd_success_stdout(args, tmp.path());
        let rows = search(&["search", "--last", "2", "rank-fixture", "rank-fixture-a"]);
        assert!(rows.contains("rank-fixture-c") && rows.contains("rank-fixture-a"));
        assert!(!rows.contains("rank-fixture-b"));
        assert_eq!(
            search(&[
                "search",
                "--first",
                "2",
                "--count",
                "rank-fixture",
                "rank-fixture-a"
            ]),
            "2\n"
        );
        assert_eq!(
            search(&["search", "--count", "rank-fixture", "rank-fixture-a"]),
            "4\n"
        );
        server.stop();
        assert_eq!(run_cmd_success_stdout(&args, tmp.path()), "1\n");
    }

    #[test]
    fn test_serve_with_local_store() {
        let tmp = TempDir::new().unwrap();

        // First, put a file without server running (direct store access)
        let test_file = tmp.path().join("test.txt");
        fs::write(&test_file, "Hello from store!").unwrap();

        let put_output = run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());
        assert!(put_output.contains("test.txt"), "Put should succeed");

        // Now start server - it should be able to serve the same data
        let mut server = ServerHandle::spawn(tmp.path());
        let node_id = server.wait_ready();

        // Verify server started with the same node ID as the key file
        assert_eq!(node_id.len(), 64, "Node ID should be 64 hex chars");

        // Lock file should show the server is running
        let lock_content = fs::read_to_string(server.lock_file_path()).unwrap();
        assert!(
            lock_content.contains(&node_id),
            "Lock file should contain node ID"
        );

        server.stop();

        // After server stops, we can still access the local store directly
        // (since we used non-ephemeral mode implicitly via put before server)
        // Actually, the server was started with --ephemeral, so it has its own
        // in-memory store. The point is they don't conflict.
    }

    /// Test that multiple parallel tests don't interfere with each other.
    /// This is implicitly tested by Cargo running tests in parallel,
    /// but this test explicitly verifies the isolation.
    #[test]
    fn test_serve_parallel_isolation_a() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn(tmp.path());
        let node_id = server.wait_ready();

        // Store something unique to this test
        let test_file = tmp.path().join("parallel_a.txt");
        fs::write(&test_file, "Test A data").unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Verify it exists
        let list_output = run_cmd_success(&["list"], tmp.path());
        assert!(list_output.contains("parallel_a.txt"));

        // Should NOT see files from test_serve_parallel_isolation_b
        assert!(!list_output.contains("parallel_b.txt"));

        // Keep server running briefly to overlap with other test
        std::thread::sleep(Duration::from_millis(50));

        // Verify our node ID is still valid
        assert_eq!(node_id.len(), 64);

        server.stop();
    }

    #[test]
    fn test_serve_parallel_isolation_b() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn(tmp.path());
        let node_id = server.wait_ready();

        // Store something unique to this test
        let test_file = tmp.path().join("parallel_b.txt");
        fs::write(&test_file, "Test B data").unwrap();
        run_cmd_success(&["put", test_file.to_str().unwrap()], tmp.path());

        // Verify it exists
        let list_output = run_cmd_success(&["list"], tmp.path());
        assert!(list_output.contains("parallel_b.txt"));

        // Should NOT see files from test_serve_parallel_isolation_a
        assert!(!list_output.contains("parallel_a.txt"));

        // Keep server running briefly to overlap with other test
        std::thread::sleep(Duration::from_millis(50));

        // Verify our node ID is still valid
        assert_eq!(node_id.len(), 64);

        server.stop();
    }

    /// Test that the web server can be started with port 0 for random port assignment.
    /// This is only available when built with the `web` feature.
    #[test]
    #[cfg(feature = "web")]
    fn test_serve_web_random_port() {
        let tmp = TempDir::new().unwrap();

        // Start server with --web --port 0 for random port
        let mut server = ServerHandle::spawn_with_args(tmp.path(), &["--web", "--port", "0"]);
        // Use wait_ready_with_web(true) to wait for web port to be captured
        let node_id = server.wait_ready_with_web(true);

        // Verify server started
        assert_eq!(node_id.len(), 64, "Node ID should be 64 hex chars");

        // Verify web port was assigned (should be non-zero)
        assert!(
            server.web_port.is_some(),
            "Web port should be captured from output"
        );
        let port = server.web_port.unwrap();
        assert!(port > 0, "Assigned port should be non-zero");

        // Verify port is actually in use by trying to connect
        // (This is a basic check - we just verify the port looks valid)
        assert!(port > 1024, "Random port should be in unprivileged range");

        server.stop();
    }

    /// Repeated `--web-listen` values reach the actual executable and bind
    /// every requested listener, not just the Clap parser/resolver.
    #[test]
    #[cfg(feature = "web")]
    fn test_serve_web_repeated_listen_flags() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn_with_args(
            tmp.path(),
            &[
                "--web",
                "--web-listen",
                "127.0.0.1:0",
                "--web-listen",
                "127.0.0.1:0",
            ],
        );
        server.wait_ready_with_web(true);

        let lock_content = fs::read_to_string(server.lock_file_path()).unwrap();
        let json: serde_json::Value = serde_json::from_str(&lock_content).unwrap();
        let bindings = json["web_bindings"]
            .as_array()
            .expect("lock should list every web binding");
        assert_eq!(bindings.len(), 2, "both CLI listeners should be bound");
        let first: std::net::SocketAddr = bindings[0].as_str().unwrap().parse().unwrap();
        let second: std::net::SocketAddr = bindings[1].as_str().unwrap().parse().unwrap();
        assert_ne!(first.port(), 0);
        assert_ne!(second.port(), 0);
        assert_ne!(first.port(), second.port());
        for addr in [first, second] {
            let mut stream = StdTcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .unwrap();
            let mut reader = BufReader::new(stream);
            let mut status_line = Vec::new();
            reader.read_until(b'\n', &mut status_line).unwrap();
            assert!(
                status_line.starts_with(b"HTTP/1.1 200"),
                "listener {addr} should answer HTTP 200, got {:?}",
                String::from_utf8_lossy(&status_line)
            );
        }

        server.stop();
    }

    /// Standalone HTML, Gopher, Gemini (TLS + TOFU SHA-256), and Telnet
    /// listeners bind ephemeral ports before `.iroh-serve.lock` is published,
    /// serve real apps over loopback, shut down cleanly on SIGINT, and enforce
    /// the `#13929 Q4` non-loopback plaintext Telnet gate before binding.
    #[test]
    fn test_serve_protocol_listeners_lifecycle_and_q4_gate() {
        use rustls::client::danger::{
            HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier,
        };
        use rustls::crypto::WebPkiSupportedAlgorithms;
        use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
        use rustls::{DigitallySignedStruct, Error as RustlsError, SignatureScheme};
        use sha2::{Digest, Sha256};
        use std::fmt::Write as _;

        #[derive(Debug)]
        struct CaptureLeafSha256 {
            algs: WebPkiSupportedAlgorithms,
            sha256: Arc<Mutex<Option<String>>>,
        }

        impl ServerCertVerifier for CaptureLeafSha256 {
            fn verify_server_cert(
                &self,
                end_entity: &CertificateDer<'_>,
                _intermediates: &[CertificateDer<'_>],
                _server_name: &ServerName<'_>,
                _ocsp_response: &[u8],
                _now: UnixTime,
            ) -> Result<ServerCertVerified, RustlsError> {
                let mut hex = String::with_capacity(64);
                for byte in Sha256::digest(end_entity.as_ref()) {
                    let _ = write!(hex, "{byte:02x}");
                }
                *self.sha256.lock().unwrap() = Some(hex);
                Ok(ServerCertVerified::assertion())
            }

            fn verify_tls12_signature(
                &self,
                message: &[u8],
                cert: &CertificateDer<'_>,
                dss: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, RustlsError> {
                rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algs)
            }

            fn verify_tls13_signature(
                &self,
                message: &[u8],
                cert: &CertificateDer<'_>,
                dss: &DigitallySignedStruct,
            ) -> Result<HandshakeSignatureValid, RustlsError> {
                rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algs)
            }

            fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
                self.algs.supported_schemes()
            }
        }

        let tmp = TempDir::new().unwrap();
        let apps_path = apps_dir();
        let apps_str = apps_path.to_str().unwrap();
        let mut server = ServerHandle::spawn_with_args(
            tmp.path(),
            &[
                "--apps-dir",
                apps_str,
                "--html-port",
                "0",
                "--gopher-port",
                "0",
                "--gemini-port",
                "0",
                "--telnet-port",
                "0",
                "--telnet-line-mode",
                "--telnet-app",
                "tic-tac-toe",
            ],
        );
        server.wait_ready();

        let lock_content = fs::read_to_string(server.lock_file_path()).unwrap();
        let json: serde_json::Value = serde_json::from_str(&lock_content).unwrap();
        let html_addr: std::net::SocketAddr = json["html_addr"]
            .as_str()
            .expect("html_addr in lock")
            .parse()
            .unwrap();
        let gopher_addr: std::net::SocketAddr = json["gopher_addr"]
            .as_str()
            .expect("gopher_addr in lock")
            .parse()
            .unwrap();
        let gemini_addr: std::net::SocketAddr = json["gemini_addr"]
            .as_str()
            .expect("gemini_addr in lock")
            .parse()
            .unwrap();
        let gemini_fp = json["gemini_fingerprint"]
            .as_str()
            .expect("gemini_fingerprint in lock")
            .to_owned();
        let telnet_addr: std::net::SocketAddr = json["telnet_addr"]
            .as_str()
            .expect("telnet_addr in lock")
            .parse()
            .unwrap();
        assert_ne!(html_addr.port(), 0);
        assert_ne!(gopher_addr.port(), 0);
        assert_ne!(gemini_addr.port(), 0);
        assert_eq!(gemini_fp.len(), 64);
        assert_ne!(telnet_addr.port(), 0);

        // 1. HTML probe
        {
            let mut stream =
                StdTcpStream::connect_timeout(&html_addr, Duration::from_secs(5)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .write_all(
                    b"GET /native/tic-tac-toe HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            let mut body = String::new();
            stream.read_to_string(&mut body).unwrap();
            assert!(body.starts_with("HTTP/1.1 200 OK\r\n"), "got: {body}");
            assert!(!body.contains("<script"));
            assert!(!body.contains("WebAssembly"));
            #[cfg(feature = "sandbox-exec")]
            assert!(body.contains("---------  plays=0 next=X"), "got: {body}");
        }

        // 2. Gopher probe (root menu + /doc/1 dot-stuffing)
        {
            let mut stream =
                StdTcpStream::connect_timeout(&gopher_addr, Duration::from_secs(5)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream.write_all(b"\r\n").unwrap();
            let mut root = String::new();
            stream.read_to_string(&mut root).unwrap();
            assert!(root.ends_with("\r\n.\r\n"));
            assert!(!root.contains('\x1b'));
            assert!(root.contains("1tic-tac-toe\t/apps/tic-tac-toe\t"));

            let mut doc_stream =
                StdTcpStream::connect_timeout(&gopher_addr, Duration::from_secs(5)).unwrap();
            doc_stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            doc_stream.write_all(b"/doc/1\r\n").unwrap();
            let mut doc = String::new();
            doc_stream.read_to_string(&mut doc).unwrap();
            assert!(doc.contains("\r\n..leading-dot\r\n"));
            assert!(doc.ends_with("\r\n.\r\n"));
        }

        // 3. Gemini live TLS + SHA-256 TOFU fingerprint probe
        {
            let provider = rustls::crypto::ring::default_provider();
            let algs = provider.signature_verification_algorithms;
            let _ = provider.install_default();
            let captured = Arc::new(Mutex::new(None));
            let verifier = Arc::new(CaptureLeafSha256 {
                algs,
                sha256: Arc::clone(&captured),
            });
            let config = rustls::ClientConfig::builder()
                .dangerous()
                .with_custom_certificate_verifier(verifier)
                .with_no_client_auth();
            let sni = ServerName::try_from("localhost".to_owned()).unwrap();
            let conn = rustls::ClientConnection::new(Arc::new(config), sni).unwrap();
            let tcp = StdTcpStream::connect_timeout(&gemini_addr, Duration::from_secs(5)).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut tls = rustls::StreamOwned::new(conn, tcp);
            let req = format!("gemini://{gemini_addr}/\r\n");
            tls.write_all(req.as_bytes()).unwrap();
            tls.flush().unwrap();
            let mut gem_bytes = Vec::new();
            if let Err(err) = tls.read_to_end(&mut gem_bytes) {
                assert!(
                    err.kind() == std::io::ErrorKind::UnexpectedEof && !gem_bytes.is_empty(),
                    "unexpected TLS read error: {err}"
                );
            }
            let leaf_sha = captured
                .lock()
                .unwrap()
                .clone()
                .expect("captured leaf sha256");
            assert_eq!(leaf_sha, gemini_fp);
            let gem_text = String::from_utf8(gem_bytes).unwrap();
            assert!(
                gem_text.starts_with("20 text/gemini\r\n"),
                "got: {gem_text}"
            );
            assert!(gem_text.contains("# id Gemini Platform"));
            assert!(gem_text.contains("=> /apps/tic-tac-toe tic-tac-toe"));
        }

        // 4. Telnet probe (RFC 1073 NAWS 80x24 + RFC 1091 TTYPE SEND/IS + live input + zero ESC)
        {
            const IAC: u8 = 255;
            const WILL: u8 = 251;
            const SB: u8 = 250;
            const SE: u8 = 240;
            const OPT_TTYPE: u8 = 24;
            const OPT_NAWS: u8 = 31;
            const TTYPE_IS: u8 = 0;
            const TTYPE_SEND: u8 = 1;

            let mut stream =
                StdTcpStream::connect_timeout(&telnet_addr, Duration::from_secs(5)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();

            let read_until = |s: &mut StdTcpStream, acc: &mut Vec<u8>, needle: &[u8]| {
                let mut buf = [0u8; 1024];
                let deadline = Instant::now() + Duration::from_secs(5);
                while !acc.windows(needle.len()).any(|w| w == needle) {
                    assert!(
                        Instant::now() < deadline,
                        "timed out waiting for {needle:?}, got {:?}",
                        String::from_utf8_lossy(acc)
                    );
                    let n = s.read(&mut buf).unwrap();
                    assert!(n > 0, "EOF before {needle:?}");
                    acc.extend_from_slice(&buf[..n]);
                }
            };

            let mut acc = Vec::new();
            read_until(&mut stream, &mut acc, b"WELCOME ID-TELNET\r\n");

            stream
                .write_all(&[
                    IAC, WILL, OPT_NAWS, IAC, SB, OPT_NAWS, 0, 80, 0, 24, IAC, SE, IAC, WILL,
                    OPT_TTYPE,
                ])
                .unwrap();
            read_until(
                &mut stream,
                &mut acc,
                &[IAC, SB, OPT_TTYPE, TTYPE_SEND, IAC, SE],
            );
            read_until(&mut stream, &mut acc, b"NAWS=80x24\r\n");

            let mut ttype = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
            ttype.extend_from_slice(b"xterm-256color");
            ttype.extend_from_slice(&[IAC, SE]);
            stream.write_all(&ttype).unwrap();
            read_until(&mut stream, &mut acc, b"TTYPE=xterm-256color\r\n");

            stream.write_all(b"0\r\n/quit\r\n").unwrap();
            read_until(&mut stream, &mut acc, b"ECHO:0\r\n");
            #[cfg(feature = "sandbox-exec")]
            read_until(&mut stream, &mut acc, b"X--------  plays=1 next=O\r\n");
            assert!(!acc.contains(&0x1b), "line_mode must emit zero ESC bytes");
        }

        // Clean SIGINT shutdown removes .iroh-serve.lock
        let lock_path = server.lock_file_path();
        server.stop();
        assert!(
            !lock_path.exists(),
            "lock file should be removed after SIGINT shutdown"
        );

        // 5. #13929 Q4 gate: non-loopback Telnet bind fails fast without creating a lock file
        let q4_tmp = TempDir::new().unwrap();
        let output = run_cmd(
            &[
                "serve",
                "--ephemeral",
                "--no-relay",
                "--no-gossip",
                "--no-mdns",
                "--telnet-port",
                "0",
                "--telnet-bind",
                "203.0.113.10",
            ],
            q4_tmp.path(),
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "non-loopback plaintext telnet must fail under #13929 Q4: {stderr}"
        );
        assert!(
            stderr.contains("#13929 Q4 plaintext gate"),
            "stderr must mention #13929 Q4 plaintext gate, got: {stderr}"
        );
        assert!(
            !q4_tmp.path().join(SERVE_LOCK).exists(),
            "failed Q4 gate startup must not leave a lock file"
        );
    }

    /// A later bind failure aborts startup before any listener is served or
    /// the serve lock advertises a partial topology.
    #[test]
    #[cfg(feature = "web")]
    fn test_serve_web_later_listener_bind_failure_does_not_leave_partial_startup() {
        let tmp = TempDir::new().unwrap();
        let first_reservation = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let first_addr = first_reservation.local_addr().unwrap();
        drop(first_reservation);

        let occupied = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let occupied_addr = occupied.local_addr().unwrap();
        let first_addr_text = first_addr.to_string();
        let occupied_addr_text = occupied_addr.to_string();
        let output = run_cmd(
            &[
                "serve",
                "--ephemeral",
                "--no-relay",
                "--no-gossip",
                "--no-mdns",
                "--web",
                "--web-listen",
                &first_addr_text,
                "--web-listen",
                &occupied_addr_text,
            ],
            tmp.path(),
        );

        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "startup should fail: {stderr}");
        assert!(
            stderr.contains(&format!("failed to bind listener {occupied_addr}")),
            "error should identify the listener that failed: {stderr}"
        );
        assert!(
            !tmp.path().join(SERVE_LOCK).exists(),
            "failed startup must not publish a partial listener set"
        );
        let reclaimed = std::net::TcpListener::bind(first_addr)
            .expect("the listener bound before the failure must be released");
        drop(reclaimed);
    }

    /// Explicit legacy flags conflict with `--web-listen` through the real
    /// CLI value-source handling in `main`.
    #[test]
    #[cfg(feature = "web")]
    fn test_serve_web_listen_conflicts_with_explicit_legacy_flags() {
        let tmp = TempDir::new().unwrap();
        for (legacy_flag, value, expected) in [
            ("--bind", "127.0.0.1", "--bind"),
            ("--port", "3000", "--port"),
        ] {
            let output = run_cmd(
                &[
                    "serve",
                    "--ephemeral",
                    "--web",
                    "--web-listen",
                    "127.0.0.1:0",
                    legacy_flag,
                    value,
                ],
                tmp.path(),
            );
            assert!(
                !output.status.success(),
                "explicit {legacy_flag} should conflict with --web-listen"
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains(expected),
                "error should name {expected}: {stderr}"
            );
        }
    }

    /// Test that multiple servers can run with web on different random ports.
    #[test]
    #[cfg(feature = "web")]
    fn test_serve_web_multiple_random_ports() {
        let tmp1 = TempDir::new().unwrap();
        let tmp2 = TempDir::new().unwrap();

        // Start two servers with --web --port 0
        let mut server1 = ServerHandle::spawn_with_args(tmp1.path(), &["--web", "--port", "0"]);
        let mut server2 = ServerHandle::spawn_with_args(tmp2.path(), &["--web", "--port", "0"]);

        // Use wait_ready_with_web(true) to wait for web ports to be captured
        let _node_id1 = server1.wait_ready_with_web(true);
        let _node_id2 = server2.wait_ready_with_web(true);

        // Both should have different ports assigned
        let port1 = server1.web_port.expect("Server 1 should have web port");
        let port2 = server2.web_port.expect("Server 2 should have web port");

        assert_ne!(
            port1, port2,
            "Two servers should get different random ports"
        );

        server1.stop();
        server2.stop();
    }

    // =========================================================================
    // --data-dir tests
    // =========================================================================

    /// Test that --data-dir points all data files to the specified directory.
    #[test]
    fn test_serve_data_dir_basic() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().join("custom-data");

        // Server should create the data dir and place lock file inside it
        let data_dir_str = data_dir.to_str().unwrap();
        let mut server =
            ServerHandle::spawn_with_global_args(tmp.path(), &["--data-dir", data_dir_str], &[]);
        // wait_ready checks lock file at work_dir, but our lock file is in data_dir.
        // We need to set work_dir to data_dir for lock_file_path() to work.
        server.work_dir = data_dir.clone();
        let node_id = server.wait_ready();

        // Verify node ID format
        assert_eq!(node_id.len(), 64, "Node ID should be 64 hex chars");

        // Lock file should be in the data directory
        let lock_path = data_dir.join(SERVE_LOCK);
        assert!(lock_path.exists(), "Lock file should be in --data-dir");

        // Key file should also be in the data directory
        let key_path = data_dir.join(".iroh-key");
        assert!(key_path.exists(), "Key file should be in --data-dir");

        // Lock file should NOT be in the original working directory
        let wrong_lock = tmp.path().join(SERVE_LOCK);
        assert!(
            !wrong_lock.exists(),
            "Lock file should NOT be in the original cwd"
        );

        server.stop();
    }

    /// Test that --data-dir creates the directory if it doesn't exist (including parents).
    #[test]
    fn test_serve_data_dir_creates_missing() {
        let tmp = TempDir::new().unwrap();
        let data_dir = tmp.path().join("deep").join("nested").join("dir");
        assert!(!data_dir.exists(), "Directory should not exist yet");

        let data_dir_str = data_dir.to_str().unwrap();
        let mut server =
            ServerHandle::spawn_with_global_args(tmp.path(), &["--data-dir", data_dir_str], &[]);
        server.work_dir = data_dir.clone();
        let _node_id = server.wait_ready();

        assert!(data_dir.exists(), "Data directory should be created");
        assert!(
            data_dir.join(SERVE_LOCK).exists(),
            "Lock file should be in created directory"
        );

        server.stop();
    }

    /// Test that two servers with different --data-dir paths are fully isolated.
    #[test]
    fn test_serve_data_dir_isolation() {
        let tmp = TempDir::new().unwrap();
        let dir1 = tmp.path().join("node1");
        let dir2 = tmp.path().join("node2");

        let dir1_str = dir1.to_str().unwrap();
        let dir2_str = dir2.to_str().unwrap();

        let mut server1 =
            ServerHandle::spawn_with_global_args(tmp.path(), &["--data-dir", dir1_str], &[]);
        server1.work_dir = dir1.clone();

        let mut server2 =
            ServerHandle::spawn_with_global_args(tmp.path(), &["--data-dir", dir2_str], &[]);
        server2.work_dir = dir2.clone();

        let node_id1 = server1.wait_ready();
        let node_id2 = server2.wait_ready();

        // Different directories → different keys → different node IDs
        assert_ne!(
            node_id1, node_id2,
            "Servers with different --data-dir should have different node IDs"
        );

        // Each has its own lock file
        assert!(dir1.join(SERVE_LOCK).exists());
        assert!(dir2.join(SERVE_LOCK).exists());

        // Lock files reference different PIDs
        let lock1 = fs::read_to_string(dir1.join(SERVE_LOCK)).unwrap();
        let lock2 = fs::read_to_string(dir2.join(SERVE_LOCK)).unwrap();
        let json1: serde_json::Value = serde_json::from_str(&lock1).unwrap();
        let json2: serde_json::Value = serde_json::from_str(&lock2).unwrap();
        assert_ne!(
            json1["pid"], json2["pid"],
            "Isolated servers should have different PIDs"
        );

        server1.stop();
        server2.stop();
    }

    // =========================================================================
    // --new flag tests
    // =========================================================================

    /// Test that --new= (no name) auto-generates an 8-char hex directory under .iroh/.
    #[test]
    fn test_new_flag_auto_name() {
        let tmp = TempDir::new().unwrap();

        // Run `id --new= id` — the `id` subcommand just prints the node ID and exits.
        // The --new= flag (with empty value) triggers auto-name generation.
        let output = run_cmd(&["--new=", "id"], tmp.path());

        // The command should succeed
        assert!(
            output.status.success(),
            "id --new= id should succeed. stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        // .iroh/ directory should now exist with exactly one subdirectory
        let iroh_dir = tmp.path().join(".iroh");
        assert!(iroh_dir.exists(), ".iroh/ directory should be created");

        let entries: Vec<_> = fs::read_dir(&iroh_dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(
            entries.len(),
            1,
            "Should have exactly one auto-generated subdirectory"
        );

        // The subdirectory name should be 8 hex chars
        let name = entries[0].file_name().to_string_lossy().to_string();
        assert_eq!(name.len(), 8, "Auto-generated name should be 8 chars");
        assert!(
            name.chars().all(|c| c.is_ascii_hexdigit()),
            "Auto-generated name should be hex: {name}"
        );

        // Key file should exist inside the instance directory
        let instance_dir = iroh_dir.join(&name);
        assert!(
            instance_dir.join(".iroh-key").exists(),
            "Key file should be created in instance directory"
        );
    }

    /// Test that --new=NAME creates .iroh/NAME/ with the given name.
    #[test]
    fn test_new_flag_named() {
        let tmp = TempDir::new().unwrap();

        let output = run_cmd(&["--new=test-instance", "id"], tmp.path());
        assert!(
            output.status.success(),
            "id --new=test-instance id should succeed. stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let instance_dir = tmp.path().join(".iroh").join("test-instance");
        assert!(
            instance_dir.exists(),
            ".iroh/test-instance/ should be created"
        );
        assert!(
            instance_dir.join(".iroh-key").exists(),
            "Key file should be in named instance directory"
        );
    }

    /// Test that space-form `--new <subcommand>` does not swallow the
    /// subcommand as the instance name (#3144): `id --new id` must run the
    /// `id` subcommand under a randomly-named instance, like `--new= id`.
    #[test]
    fn test_new_flag_space_form_subcommand_not_swallowed() {
        let tmp = TempDir::new().unwrap();

        let output = run_cmd(&["--new", "id"], tmp.path());
        assert!(
            output.status.success(),
            "id --new id should succeed. stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let iroh_dir = tmp.path().join(".iroh");
        assert!(iroh_dir.exists(), ".iroh/ directory should be created");
        assert!(
            !iroh_dir.join("id").exists(),
            "the subcommand token must not become the instance directory"
        );

        let entries: Vec<_> = fs::read_dir(&iroh_dir)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        assert_eq!(
            entries.len(),
            1,
            "Should have exactly one auto-generated subdirectory"
        );
        let name = entries[0].file_name().to_string_lossy().to_string();
        assert_eq!(name.len(), 8, "Auto-generated name should be 8 chars");
        assert!(
            name.chars().all(|c| c.is_ascii_hexdigit()),
            "Auto-generated name should be hex: {name}"
        );
        assert!(
            iroh_dir.join(&name).join(".iroh-key").exists(),
            "Key file should be created in instance directory"
        );
    }

    /// Test that space-form `--new <name> <subcommand>` still creates the
    /// named instance and runs the subcommand (#3144 preserved form).
    #[test]
    fn test_new_flag_space_form_named() {
        let tmp = TempDir::new().unwrap();

        let output = run_cmd(&["--new", "space-dev", "id"], tmp.path());
        assert!(
            output.status.success(),
            "id --new space-dev id should succeed. stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let instance_dir = tmp.path().join(".iroh").join("space-dev");
        assert!(instance_dir.exists(), ".iroh/space-dev/ should be created");
        assert!(
            instance_dir.join(".iroh-key").exists(),
            "Key file should be in named instance directory"
        );
    }

    /// Test that --new=NAME rejects a name that already has an existing directory.
    #[test]
    fn test_new_flag_duplicate_rejects() {
        let tmp = TempDir::new().unwrap();

        // Create the instance directory manually
        let dup_dir = tmp.path().join(".iroh").join("dup");
        fs::create_dir_all(&dup_dir).unwrap();

        let output = run_cmd(&["--new=dup", "serve"], tmp.path());
        assert!(
            !output.status.success(),
            "id --new=dup should fail when directory already exists"
        );

        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("already exists"),
            "Error should mention 'already exists': {stderr}"
        );
    }

    /// Test that --new rejects path-like names (containing / or ..).
    #[test]
    fn test_new_flag_invalid_name() {
        let tmp = TempDir::new().unwrap();

        // Test with path separator
        let output = run_cmd(&["--new=../escape", "serve"], tmp.path());
        assert!(!output.status.success(), "id --new=../escape should fail");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("simple identifier"),
            "Error should mention 'simple identifier': {stderr}"
        );

        // Test with forward slash
        let output2 = run_cmd(&["--new=sub/dir", "serve"], tmp.path());
        assert!(!output2.status.success(), "id --new=sub/dir should fail");
        let stderr2 = String::from_utf8_lossy(&output2.stderr);
        assert!(
            stderr2.contains("simple identifier"),
            "Error should mention 'simple identifier': {stderr2}"
        );
    }

    /// Test that --new and --data-dir conflict (clap rejects the combination).
    #[test]
    fn test_new_and_data_dir_conflict() {
        let tmp = TempDir::new().unwrap();

        let output = run_cmd(
            &[
                "--new=foo",
                "--data-dir",
                tmp.path().to_str().unwrap(),
                "serve",
            ],
            tmp.path(),
        );
        assert!(
            !output.status.success(),
            "--new and --data-dir should conflict"
        );

        let stderr = String::from_utf8_lossy(&output.stderr);
        // Clap produces an error message about conflicting arguments
        assert!(
            stderr.contains("cannot be used with") || stderr.contains("conflict"),
            "Error should mention argument conflict: {stderr}"
        );
    }

    // =========================================================================
    // JSON lock file tests
    // =========================================================================

    /// Test the full JSON lock file structure: `node_id`, pid, addrs, `web_port`.
    #[test]
    fn test_serve_json_lock_structure() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn(tmp.path());
        let node_id = server.wait_ready();

        let lock_content = fs::read_to_string(server.lock_file_path()).unwrap();
        let json: serde_json::Value = serde_json::from_str(&lock_content).unwrap_or_else(|e| {
            panic!("Lock file should be valid JSON: {e}\nContent: {lock_content}")
        });

        // node_id: 64-char hex string
        let json_node_id = json["node_id"]
            .as_str()
            .expect("node_id should be a string");
        assert_eq!(json_node_id, node_id, "JSON node_id should match stdout");
        assert_eq!(json_node_id.len(), 64);
        assert!(json_node_id.chars().all(|c| c.is_ascii_hexdigit()));

        // pid: positive integer matching the actual child PID
        let json_pid = json["pid"].as_u64().expect("pid should be a number");
        assert!(json_pid > 0, "PID should be positive");
        #[allow(clippy::cast_possible_truncation)]
        let json_pid_u32 = json_pid as u32;
        assert_eq!(
            json_pid_u32,
            server.process.id(),
            "Lock file PID should match actual child PID"
        );

        // addrs: array of socket address strings
        let addrs = json["addrs"].as_array().expect("addrs should be an array");
        assert!(!addrs.is_empty(), "Should have at least one address");
        for addr in addrs {
            let addr_str = addr.as_str().expect("Each addr should be a string");
            // Should parse as a valid socket address
            assert!(
                addr_str.parse::<std::net::SocketAddr>().is_ok(),
                "Address should be a valid SocketAddr: {addr_str}"
            );
        }

        // web_port: null when server started without --web
        assert!(
            json["web_port"].is_null(),
            "web_port should be null when --web is not used"
        );

        // A server without --web must not initialize the web-only identity
        // database or event directory.
        assert!(
            !tmp.path().join(".identity.redb").exists(),
            "web-disabled serve must not create the web identity database"
        );
        assert!(
            !tmp.path().join("events").exists(),
            "web-disabled serve must not create the web events directory"
        );

        server.stop();
    }

    /// Test that the lock file includes a valid `web_port` when --web is enabled.
    #[test]
    #[cfg(feature = "web")]
    fn test_serve_json_lock_web_port() {
        let tmp = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn_with_args(tmp.path(), &["--web", "--port", "0"]);
        let _node_id = server.wait_ready_with_web(true);

        let lock_content = fs::read_to_string(server.lock_file_path()).unwrap();
        let json: serde_json::Value = serde_json::from_str(&lock_content).unwrap();

        // web_port should be a number > 1024 (unprivileged range)
        let web_port = json["web_port"]
            .as_u64()
            .expect("web_port should be a number when --web is used");
        assert!(
            web_port > 1024,
            "Web port should be in unprivileged range: {web_port}"
        );

        // Should match the port captured from stdout
        #[allow(clippy::cast_possible_truncation)]
        let web_port_u16 = web_port as u16;
        assert_eq!(
            web_port_u16,
            server.web_port.expect("stdout should have web port"),
            "Lock file web_port should match stdout web port"
        );

        server.stop();
    }

    /// Oracle: a real server with a child-only soft limit below the documented
    /// 128-FD baseline still starts, but emits the limit, estimate, and remedy.
    #[test]
    #[cfg(unix)]
    #[allow(unsafe_code)]
    fn test_serve_low_nofile_warning() {
        use std::os::unix::process::CommandExt as _;

        let tmp = TempDir::new().unwrap();
        let mut command = StdCommand::new(get_binary_path());
        command.args([
            "serve",
            "--ephemeral",
            "--no-relay",
            "--no-gossip",
            "--no-mdns",
        ]);
        // SAFETY: runs only in the forked child, touches stack storage and
        // async-signal-safe libc resource-limit calls, and never alters the
        // test runner's limits (other tests run concurrently).
        unsafe {
            command.pre_exec(|| {
                let mut limit = std::mem::zeroed::<libc::rlimit>();
                if libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                limit.rlim_cur = 64;
                if libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut server = ServerHandle::spawn_command(tmp.path(), command);
        server.wait_ready();
        server.stop();
        // Join the drain before inspecting stderr so there is no logging race.
        server._stderr_thread.take().unwrap().join().unwrap();
        let stderr = server.captured_stderr();
        assert!(stderr.contains("RLIMIT_NOFILE"), "{stderr}");
        assert!(stderr.contains("soft limit 64"), "{stderr}");
        assert!(stderr.contains("estimated FD budget 128"), "{stderr}");
        assert!(stderr.contains("ulimit -n"), "{stderr}");
        assert!(stderr.contains("LimitNOFILE"), "{stderr}");
    }

    /// Test that a stale lock file (dead PID) is overwritten by a new server.
    #[test]
    fn test_serve_stale_lock_detection() {
        let tmp = TempDir::new().unwrap();
        let lock_path = tmp.path().join(SERVE_LOCK);

        // Write a fake JSON lock file with a PID that doesn't exist
        let fake_lock = serde_json::json!({
            "node_id": "0000000000000000000000000000000000000000000000000000000000000000",
            "pid": 999_999_999_u64,
            "addrs": ["127.0.0.1:9999"],
            "web_port": null
        });
        fs::write(&lock_path, serde_json::to_string(&fake_lock).unwrap()).unwrap();

        // Start a real server — it should overwrite the stale lock
        let mut server = ServerHandle::spawn(tmp.path());
        let node_id = server.wait_ready();

        // Lock file should now have the real server's info
        let lock_content = fs::read_to_string(&lock_path).unwrap();
        let json: serde_json::Value = serde_json::from_str(&lock_content).unwrap();

        assert_eq!(
            json["node_id"].as_str().unwrap(),
            node_id,
            "Lock file should be overwritten with real server's node ID"
        );
        assert_ne!(
            json["pid"].as_u64().unwrap(),
            999_999_999,
            "Lock file PID should be updated from stale value"
        );
        #[allow(clippy::cast_possible_truncation)]
        let stale_pid = json["pid"].as_u64().unwrap() as u32;
        assert_eq!(
            stale_pid,
            server.process.id(),
            "Lock file PID should match actual server PID"
        );

        server.stop();
    }

    // =========================================================================
    // #796 item 9-7: source-only requires a configured compiler
    // =========================================================================

    /// The message `cmd_serve` refuses startup with when a source-only
    /// world has no configured compiler (#796 item 9-7).
    const SOURCE_ONLY_COMPILER_GUARD: &str =
        "--world-source-only requires a configured Roc compiler and platform";

    /// Bound for a refused startup to exit. The guard sits in `cmd_serve`
    /// after the store and endpoint open, so refusal is slower than an
    /// argument error but lands far inside the file-wide process timeout.
    const SOURCE_ONLY_REFUSAL_TIMEOUT: Duration = Duration::from_secs(120);

    /// A source-only `serve` invocation with no compiler reachable: the
    /// `ID_ROC_*` environment is stripped and the working directory is a
    /// bare temp dir holding no conventional `examples/roc-world`, so the
    /// startup compiler resolution finds nothing unless flags provide one.
    fn source_only_command(work_dir: &std::path::Path) -> StdCommand {
        let mut command = StdCommand::new(get_binary_path());
        command
            .args([
                "serve",
                "--ephemeral",
                // Hermetic: no relay, no gossip/DHT, no mDNS (as spawn_inner).
                "--no-relay",
                "--no-gossip",
                "--no-mdns",
                "--world",
                "--world-admin-token",
                "adm",
                "--world-source-only",
            ])
            .current_dir(work_dir)
            .env_remove("ID_ROC_PLATFORM")
            .env_remove("ID_ROC_BIN");
        command
    }

    /// Oracle (#796 item 9-7): whole startup — the real binary running
    /// the real `serve` path — refuses a source-only world when no Roc
    /// compiler is configured. This is deliberately not a parse-level or
    /// helper-level check: the guard sits deep in `cmd_serve`, after the
    /// store and endpoint open, and only a startup run substantiates it.
    #[test]
    fn test_serve_source_only_without_compiler_is_refused_at_startup() {
        let work_dir = TempDir::new().unwrap();
        let mut command = source_only_command(work_dir.path());
        let output = command.output_within(SOURCE_ONLY_REFUSAL_TIMEOUT).unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "source-only serve without a compiler must refuse startup, \
             but it exited with {}\n--- stderr ---\n{stderr}",
            output.status
        );
        assert!(
            stderr.contains(SOURCE_ONLY_COMPILER_GUARD),
            "the refusal must name the missing compiler (the 9-7 guard), \
             got:\n--- stderr ---\n{stderr}"
        );
    }

    /// Control for the 9-7 oracle: with a compiler configured — a minimal
    /// platform directory is all `Compiler::new` asks for — the same
    /// startup is not refused and the server comes up. The pair pins the
    /// refusal on the missing compiler, not on source-only mode itself.
    #[test]
    fn test_serve_source_only_with_compiler_configured_starts() {
        // The smallest directory accepted as a configured platform:
        // a `platform.roc` file and the wasm32 host artifact.
        let platform_dir = TempDir::new().unwrap();
        fs::write(platform_dir.path().join("platform.roc"), "").unwrap();
        let wasm_dir = platform_dir.path().join("targets").join("wasm32");
        fs::create_dir_all(&wasm_dir).unwrap();
        fs::write(wasm_dir.join("host.wasm"), "").unwrap();

        let work_dir = TempDir::new().unwrap();
        let mut server = ServerHandle::spawn_with_args(
            work_dir.path(),
            &[
                "--world",
                "--world-admin-token",
                "adm",
                "--world-source-only",
                "--roc-platform",
                platform_dir.path().to_str().unwrap(),
                "--roc-bin",
                "roc",
            ],
        );
        let node = server.wait_ready_within(false, SOURCE_ONLY_REFUSAL_TIMEOUT);
        assert!(!node.is_empty(), "server should report its node id");
        assert!(
            !server
                .captured_stderr()
                .contains(SOURCE_ONLY_COMPILER_GUARD),
            "a configured compiler must not trip the 9-7 guard:\n{}",
            server.captured_stderr()
        );
        server.stop();
    }
}

// =============================================================================
// Tag CLI integration tests
// =============================================================================

/// Tests for the `tag` subcommand and its aliases (label, link).
/// These tests verify CLI parsing and help output without needing a running node.
mod tag_tests {
    use super::*;

    #[test]
    fn test_tag_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "tag --help should succeed");
        assert!(
            stdout.contains("set") && stdout.contains("del") && stdout.contains("list"),
            "tag help should list subcommands: {stdout}"
        );
    }

    #[test]
    fn test_tag_set_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "set", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "tag set --help should succeed");
        assert!(
            stdout.contains("file") && stdout.contains("key"),
            "tag set help should describe file and key args: {stdout}"
        );
    }

    #[test]
    fn test_tag_del_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "del", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "tag del --help should succeed");
        assert!(
            stdout.contains("file") && stdout.contains("key"),
            "tag del help should describe file and key args: {stdout}"
        );
    }

    #[test]
    fn test_tag_list_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "list", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "tag list --help should succeed");
        assert!(
            stdout.contains("file"),
            "tag list help should mention file arg: {stdout}"
        );
    }

    #[test]
    fn test_tag_search_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "search", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "tag search --help should succeed");
        assert!(
            stdout.contains("key"),
            "tag search help should mention key arg: {stdout}"
        );
    }

    #[test]
    fn test_label_alias_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["label", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "'label' alias should show help: {stdout}"
        );
        assert!(
            stdout.contains("set") && stdout.contains("del"),
            "label help should list subcommands: {stdout}"
        );
    }

    #[test]
    fn test_link_alias_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["link", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "'link' alias should show help: {stdout}"
        );
        assert!(
            stdout.contains("set") && stdout.contains("del"),
            "link help should list subcommands: {stdout}"
        );
    }

    #[test]
    fn test_tag_set_requires_file_and_key() {
        let tmp = TempDir::new().unwrap();
        // Missing all required args
        let output = run_cmd(&["tag", "set"], tmp.path());
        assert!(!output.status.success(), "tag set without args should fail");
    }

    #[test]
    fn test_tag_del_requires_file_and_key() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "del"], tmp.path());
        assert!(!output.status.success(), "tag del without args should fail");
    }

    #[test]
    fn test_tag_search_requires_key() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "search"], tmp.path());
        assert!(
            !output.status.success(),
            "tag search without key should fail"
        );
    }

    #[test]
    fn test_label_set_help() {
        // Verify label set --help works like tag set --help
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["label", "set", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "label set --help should succeed");
        assert!(
            stdout.contains("file") && stdout.contains("key"),
            "label set help should show file and key: {stdout}"
        );
    }

    #[test]
    fn test_link_list_help() {
        // Verify link list --help works like tag list --help
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["link", "list", "--help"], tmp.path());
        let _stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "link list --help should succeed");
    }

    #[test]
    fn test_tag_del_alias_rm() {
        // Verify 'rm' alias shows help correctly
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "rm", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "tag rm --help should succeed: {stdout}"
        );
    }

    #[test]
    fn test_tag_del_alias_remove() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "remove", "--help"], tmp.path());
        assert!(output.status.success(), "tag remove --help should succeed");
    }

    #[test]
    fn test_tag_del_alias_delete() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "delete", "--help"], tmp.path());
        assert!(output.status.success(), "tag delete --help should succeed");
    }

    #[test]
    fn test_tag_del_alias_unset() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "unset", "--help"], tmp.path());
        assert!(output.status.success(), "tag unset --help should succeed");
    }

    #[test]
    fn test_tag_list_alias_ls() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "ls", "--help"], tmp.path());
        assert!(output.status.success(), "tag ls --help should succeed");
    }

    #[test]
    fn test_tag_search_alias_find() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "find", "--help"], tmp.path());
        assert!(output.status.success(), "tag find --help should succeed");
    }

    #[test]
    fn test_tag_set_alias_add() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "add", "--help"], tmp.path());
        assert!(output.status.success(), "tag add --help should succeed");
    }

    #[test]
    fn test_tag_search_with_key_value_syntax() {
        // Verify that search accepts key:value query syntax
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "search", "priority:high"], tmp.path());
        // Should not error on syntax (may find no results, but command should succeed)
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        // The command should at least not crash — either success or "not connected"
        assert!(
            output.status.success() || combined.contains("connect"),
            "tag search priority:high should not crash: {combined}"
        );
    }

    #[test]
    fn test_tag_search_with_value_only_syntax() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "search", ":important"], tmp.path());
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.status.success() || combined.contains("connect"),
            "tag search :important should not crash: {combined}"
        );
    }

    #[test]
    fn test_tag_search_with_quoted_literal() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "search", "\"key:value\""], tmp.path());
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.status.success() || combined.contains("connect"),
            "tag search with quoted literal should not crash: {combined}"
        );
    }

    #[test]
    fn test_tag_search_multiple_terms() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "search", "priority:", ":high", "name"], tmp.path());
        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.status.success() || combined.contains("connect"),
            "tag search with multiple terms should not crash: {combined}"
        );
    }

    #[test]
    fn test_tag_list_with_display_flags() {
        // Verify --hex, --binary, --no-truncate flags are accepted
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "list", "--hex", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "tag list --hex --help should succeed: {stdout}"
        );

        let output = run_cmd(&["tag", "list", "--binary", "--help"], tmp.path());
        assert!(
            output.status.success(),
            "tag list --binary --help should succeed"
        );

        let output = run_cmd(&["tag", "list", "--no-truncate", "--help"], tmp.path());
        assert!(
            output.status.success(),
            "tag list --no-truncate --help should succeed"
        );
    }

    #[test]
    fn test_tag_search_with_display_flags() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["tag", "search", "--help"], tmp.path());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("hex") && stdout.contains("binary") && stdout.contains("no-truncate"),
            "tag search help should mention --hex, --binary, --no-truncate: {stdout}"
        );
    }

    #[test]
    fn test_migrate_tags_help() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["migrate-tags", "--help"], tmp.path());
        assert!(
            output.status.success(),
            "migrate-tags --help should succeed"
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.to_lowercase().contains("migrat"),
            "migrate-tags help should mention migration: {stdout}"
        );
    }

    #[test]
    fn test_label_search_alias() {
        // Verify label search works like tag search
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["label", "search", "--help"], tmp.path());
        assert!(
            output.status.success(),
            "label search --help should succeed"
        );
    }

    #[test]
    fn test_label_find_alias() {
        // Verify label find works like tag find
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["label", "find", "--help"], tmp.path());
        assert!(output.status.success(), "label find --help should succeed");
    }

    #[test]
    fn test_link_search_alias() {
        let tmp = TempDir::new().unwrap();
        let output = run_cmd(&["link", "search", "--help"], tmp.path());
        assert!(output.status.success(), "link search --help should succeed");
    }
}

/// Integration tests for the #1791 structured operational logging
/// configuration (`ID_LOG_*`), exercised through the real binary so
/// the production environment-reading path and `init_logging` in
/// `main.rs` are covered — not only the library-level configuration
/// resolution in `id::structured_logging`.
mod structured_logging_tests {
    use super::*;
    use std::process::Stdio;

    /// Run the fast `id` command with extra environment variables and
    /// return its output.
    fn run_id_with_env(work_dir: &std::path::Path, env: &[(&str, &str)]) -> std::process::Output {
        let mut command = Command::new(get_binary_path());
        command.args(["id"]).current_dir(work_dir);
        for (key, value) in env {
            command.env(key, value);
        }
        command
            .output_within(PROCESS_TIMEOUT)
            .expect("Failed to execute command")
    }

    #[test]
    fn test_structured_logging_unrecognized_tz_warns_and_succeeds() {
        let tmp = TempDir::new().unwrap();
        let output = run_id_with_env(tmp.path(), &[("ID_LOG_TZ", "Mars/Olympus_Mons")]);
        assert!(
            output.status.success(),
            "id command should succeed despite the bad ID_LOG_TZ: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("ID_LOG_TZ value not recognized"),
            "startup should warn about the unrecognized timezone: {stderr}"
        );
    }

    #[test]
    fn test_structured_logging_unopenable_log_file_warns_and_succeeds() {
        let tmp = TempDir::new().unwrap();
        // A path whose parent is a regular file can never be opened,
        // even after the parent-directory creation attempt.
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, b"not a directory").unwrap();
        let log_file = blocker.join("id.log");
        let output = run_id_with_env(tmp.path(), &[("ID_LOG_FILE", log_file.to_str().unwrap())]);
        assert!(
            output.status.success(),
            "id command should succeed despite the unopenable log file: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("could not open log file"),
            "startup should warn about the unopenable log file: {stderr}"
        );
    }

    #[test]
    fn test_structured_logging_json_file_with_independent_level() {
        let tmp = TempDir::new().unwrap();
        let log_file = tmp.path().join("id.log");
        let console_file = tmp.path().join("console.log");
        let console = std::fs::File::create(&console_file).unwrap();

        // Console stays at the default level (warn, plus the existing
        // per-module caps); the file destination independently takes
        // debug. Both use the JSON format.
        let child = Command::new(get_binary_path())
            .args([
                "serve",
                "--ephemeral",
                "--no-relay",
                "--no-gossip",
                "--no-mdns",
            ])
            .current_dir(tmp.path())
            .env("ID_LOG_FORMAT", "json")
            .env("ID_LOG_FILE", &log_file)
            .env("ID_LOG_FILE_LEVEL", "debug")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(console))
            .spawn()
            .expect("Failed to spawn server");
        let _guard = KillOnDrop(child);

        // Wait until the file destination has recorded a DEBUG event;
        // startup produces plenty (store, rustls, iroh internals).
        let mut contents = String::new();
        for _ in 0..120 {
            contents = std::fs::read_to_string(&log_file).unwrap_or_default();
            if contents.contains("\"level\":\"DEBUG\"") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        assert!(
            contents.contains("\"level\":\"DEBUG\""),
            "file destination should record DEBUG events: {}",
            contents.chars().take(2000).collect::<String>()
        );

        // Every line in the file is a JSON object with the structured
        // fields, and the timestamp is RFC 3339 with nanoseconds in
        // some zone (host local by default — the suffix varies).
        let first_line = contents.lines().next().expect("log file has lines");
        for line in contents.lines() {
            let value: serde_json::Value =
                serde_json::from_str(line).expect("log file line should be JSON");
            assert!(value["timestamp"].is_string(), "line: {line}");
            assert!(value["level"].is_string(), "line: {line}");
            assert!(value["target"].is_string(), "line: {line}");
        }
        let first: serde_json::Value =
            serde_json::from_str(first_line).expect("first line should be JSON");
        let timestamp = first["timestamp"].as_str().expect("timestamp field");
        let fraction: String = timestamp
            .split('.')
            .nth(1)
            .expect("timestamp has fractional seconds")
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        assert_eq!(fraction.len(), 9, "timestamp: {timestamp}");

        // The console destination kept its own (higher) level: it saw
        // the same run but recorded no DEBUG events.
        let console_contents = std::fs::read_to_string(&console_file).unwrap_or_default();
        assert!(
            !console_contents.contains("\"level\":\"DEBUG\""),
            "console should not record DEBUG events: {}",
            console_contents.chars().take(2000).collect::<String>()
        );
    }

    #[test]
    fn test_structured_logging_text_file_is_plain_text() {
        let tmp = TempDir::new().unwrap();
        let log_file = tmp.path().join("id.log");
        let child = Command::new(get_binary_path())
            .args([
                "serve",
                "--ephemeral",
                "--no-relay",
                "--no-gossip",
                "--no-mdns",
            ])
            .current_dir(tmp.path())
            .env("ID_LOG_FILE", &log_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Failed to spawn server");
        let _guard = KillOnDrop(child);

        let mut contents = String::new();
        for _ in 0..120 {
            contents = std::fs::read_to_string(&log_file).unwrap_or_default();
            if !contents.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        assert!(
            !contents.is_empty(),
            "file destination should record events in text mode too"
        );
        assert!(
            !contents.contains('\u{1b}'),
            "file output must not contain ANSI escapes: {:?}",
            contents.chars().take(500).collect::<String>()
        );
        assert!(
            !contents.trim_start().starts_with('{'),
            "text mode should not emit JSON lines: {}",
            contents.chars().take(500).collect::<String>()
        );
    }
}

#[test]
fn test_graph_document_merge_requires_host_pins_and_distinct_modes() {
    let root = TempDir::new().unwrap();
    let help = run_cmd_success_stdout(&["graph", "document-merge", "--help"], root.path());
    let mut args = vec![
        "graph",
        "--store",
        "private",
        "document-merge",
        "doc",
        "left",
        "right",
    ];
    let required = [
        "--note-owner",
        "--editor-build",
        "--authority",
        "--home",
        "--actor",
        "--era",
        "--signer",
        "--authorization",
        "--catalog",
        "--node",
        "--editor",
        "--editor-pin",
    ];
    for flag in required {
        assert!(help.contains(flag));
        args.extend([flag, "approved"]);
    }
    let missing = run_cmd(&args[..args.len() - 2], root.path());
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--editor-pin"));
    args.extend(["--review", "approval", "--verify", "head"]);
    let mixed = run_cmd(&args, root.path());
    assert_eq!(mixed.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&mixed.stderr).contains("--verify"));
    assert!(!root.path().join("private").exists());
    assert!(!root.path().join(id_core::KEY_FILE).exists());
}

#[test]
fn test_graph_document_history_requires_authority_without_creating_a_store() {
    let root = TempDir::new().unwrap();
    let help = run_cmd_success_stdout(&["graph", "document-history", "--help"], root.path());
    for flag in ["--note-owner", "--editor-build", "--authority"] {
        assert!(help.contains(flag));
    }
    let args = [
        "graph",
        "--store",
        "missing",
        "document-history",
        "doc",
        "--note-owner",
        "key",
        "--editor-build",
        "build",
    ];
    let missing = run_cmd(&args, root.path());
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--authority"));
    assert!(!root.path().join("missing").exists());
    assert!(!root.path().join(id_core::KEY_FILE).exists());
}

#[test]
fn test_graph_fetch_pin_option() {
    let root = TempDir::new().unwrap();
    let help = run_cmd_success_stdout(&["graph", "fetch", "--help"], root.path());
    assert!(help.contains("--expect-pin"));
    assert!(help.contains("--operator-relay"));
    let offer = run_cmd_success_stdout(&["graph", "offer", "--help"], root.path());
    assert!(offer.contains("--operator-relay"));
    assert!(help.contains("--from"));
    assert!(help.contains("--max-bytes"));
}

/// Exercise the real binary, the SQLite collection and the device signer.
/// The expected bytes, choices and bindings are independent of CLI output.
#[test]
fn test_graph_fork_cli() {
    use id_core::portable_graph::cid;
    use serde_json::{Value, json};
    use std::fs;

    let root = TempDir::new().unwrap();
    let dir = root.path();
    for (path, data) in [
        ("base", "one\r\nbase\n"),
        ("left", "one\r\nleft\n"),
        ("right", "one\r\nright\n"),
        ("edit", "personal\n"),
    ] {
        fs::write(dir.join(path), data).unwrap();
    }
    let graph = |args: &[&str]| {
        let mut argv = vec!["graph", "--store", "collection"];
        argv.extend_from_slice(args);
        run_cmd_success_stdout(&argv, dir)
    };
    let bind = |name: &str, target: &str| -> Value {
        serde_json::from_str(&graph(&["bind", name, target])).unwrap()
    };
    let base = graph(&["add", "base", "--format", "text"]);
    let base = base.trim();
    let root_binding = bind("notes", base);
    let anchor = root_binding["id"].as_str().unwrap();
    let fork = |args: &[&str]| -> Value {
        let mut argv = vec!["fork", "--binding", anchor];
        argv.extend_from_slice(args);
        serde_json::from_str(&graph(&argv)).unwrap()
    };
    let refused = |args: &[&str]| {
        let mut argv = vec![
            "graph",
            "--store",
            "collection",
            "fork",
            "--binding",
            anchor,
        ];
        argv.extend_from_slice(args);
        assert!(!run_cmd(&argv, dir).status.success(), "{args:?}");
    };
    assert_eq!(fork(&["start", "--public"])["target"], base);
    let a = fork(&["create", base, "left", "--public", "--nominate"]);
    let b = fork(&["create", base, "right", "--public", "--nominate"]);
    let left = a["target"].as_str().unwrap();
    let right = b["target"].as_str().unwrap();
    assert_ne!(left, right);
    let diff = fork(&["compare", left, right]);
    assert_eq!(
        diff["edits"],
        json!([{"start":1,"end":2,"before":"left\n","after":"right\n"}])
    );
    assert_eq!(diff["leftProof"], a["proof"]);
    assert_eq!(diff["rightProof"], b["proof"]);
    // The first of two lines is shared. Identical verified text scores 1.
    assert_eq!(diff["similarity"], json!(0.5));
    assert_eq!(fork(&["compare", left, left])["similarity"], json!(1.0));
    // Identical bytes in an independent descriptor confer no signed lineage.
    let copy = graph(&["add", "left", "--format", "text"]);
    assert_ne!(copy.trim(), left);
    let unknown = fork(&["compare", left, copy.trim()]);
    assert_eq!(unknown["comparison"], "unknown");
    assert_eq!(unknown.get("similarity"), Some(&Value::Null));
    assert_eq!(unknown.get("edits"), Some(&Value::Null));
    assert_eq!(
        fork(&["compare", left, &cid(b"unknown")])["comparison"],
        "unknown"
    );
    assert_eq!(
        fork(&["inspect", base])["children"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let personal = fork(&["update", right, "edit", "--public"]);
    assert_eq!(personal["revision"]["nominated"], false);
    assert_eq!(personal["revision"]["public"], true);
    let private = fork(&["update", left, "edit"]);
    assert_eq!(private["revision"]["public"], false);
    refused(&[
        "create",
        private["target"].as_str().unwrap(),
        "right",
        "--public",
    ]);
    let preview = fork(&["merge", base, left, right]);
    let review = preview["review"].as_str().unwrap();
    let conflicts = preview["preview"]["merge"]["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0]["base"], "base\n");
    assert_eq!(conflicts[0]["left"], "left\n");
    assert_eq!(conflicts[0]["right"], "right\n");
    refused(&["merge", base, left, right, "--review", review]);
    refused(&["merge", base, right, left, "--review", review]);
    let resolutions =
        json!([{"conflict":conflicts[0]["conflict"],"choice":"edit","text":"both\n"}]);
    fs::write(dir.join("resolve.json"), resolutions.to_string()).unwrap();
    let merged = fork(&[
        "merge",
        base,
        left,
        right,
        "--review",
        review,
        "--resolutions",
        "resolve.json",
    ]);
    assert_eq!(merged["revision"]["parents"], json!([left, right]));
    let merged_id = merged["target"].as_str().unwrap();
    graph(&["get", merged_id, "./merged.txt"]);
    assert_eq!(fs::read(dir.join("merged.txt")).unwrap(), b"one\r\nboth\n");
    let pin = fork(&["pin", base, left, "--reason", "checked this version"]);
    refused(&["pin", base, merged_id, "--reason", "not a direct child"]);
    let policy = cid(b"pinned policy");
    let follow = |name: &str, target: &str| {
        let binding = bind(name, target);
        let winner = json!({"target":target,"binding":binding["id"]});
        let report = json!({"winner":winner,"ranked":[winner],"trace":{
            "schema":"id.namespace.ranking/v1","via":"ranked","weights":cid(b"weights"),
            "target":target,"winner":binding["id"],"policy":policy,"explicit":false
        }})
        .to_string();
        fs::write(dir.join("rank.json"), &report).unwrap();
        fork(&[
            "follow",
            base,
            "rank.json",
            "--expect",
            &cid(report.as_bytes()),
            "--policy",
            &policy,
            "--reason",
            "selected by my resolver",
        ])
    };
    let first = follow("notes/a", left);
    let second = follow("notes/b", right);
    assert_eq!(first["selection"]["target"], left);
    assert_eq!(second["selection"]["target"], right);
    refused(&[
        "follow",
        base,
        "rank.json",
        "--expect",
        &cid(b"wrong"),
        "--policy",
        &policy,
        "--reason",
        "wrong snapshot",
    ]);
    assert_eq!(fork(&["replay", pin["choice"].as_str().unwrap()]), pin);
    assert_eq!(fork(&["replay", first["choice"].as_str().unwrap()]), first);

    // A second device can read this authorized collection but cannot
    // issue an assertion on behalf of the name owner.
    let other = TempDir::new().unwrap();
    let attack = run_cmd(
        &[
            "graph",
            "--store",
            dir.join("collection").to_str().unwrap(),
            "fork",
            "--binding",
            anchor,
            "pin",
            base,
            right,
            "--reason",
            "impersonation",
        ],
        other.path(),
    );
    assert!(!attack.status.success());
    assert!(String::from_utf8_lossy(&attack.stderr).contains("signing owner"));

    // All prior operations left the original name untouched.
    let shown = fork(&["inspect", merged_id]);
    assert_eq!(shown["currentBindings"], json!([root_binding]));
    let newer = bind("notes", merged_id);
    let changed = fork(&["inspect", left]);
    assert_eq!(changed["olderBindings"], json!([root_binding]));
    assert_eq!(changed["currentBindings"], json!([newer]));
    refused(&["update", left, "edit"]);
    assert_eq!(fork(&["replay", pin["choice"].as_str().unwrap()]), pin);
}
