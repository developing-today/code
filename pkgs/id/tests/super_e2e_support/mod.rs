//! Shared test support, real `id` process harness, and decidable oracle validators
//! for the `super_e2e_*` integration suites.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(dead_code, unused_imports)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// Canonical oracle identifiers shared with the JS/Playwright Super E2E suite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OracleId {
    /// Git, CI, docs, and static security gate oracle.
    OraGitCi,
    /// Store port, capability, Ed25519 signature, and canonical CBOR oracle.
    OraPortCap,
    /// BLAKE3/Bao verified streaming and HTTP 206 byte-range oracle.
    OraBaoStream,
    /// Graph differential query, keyset cursor, and low-disclosure oracle.
    OraGraphQuery,
    /// Scale curve and local compute latency SLA (`<1ms`/`<10ms`/`>=100ms`) oracle.
    OraScaleLat,
    /// Multi-host parity (`CLI == /v1/runs == Browser`) and MCU strip oracle.
    OraMultiHost,
    /// WebSocket binary framing, monotonic sequence, and backpressure oracle.
    OraWsBinary,
    /// Universal `id.run/v1` replay and determinism oracle.
    OraRunReplay,
    /// Leaderboard provenance and Pool exclusion oracle.
    OraRankTrust,
    /// Authoritative world persistence and convergence oracle.
    OraWorldAuth,
    /// Access control, instance ACL, and zero-NPC oracle.
    OraAccessAcl,
}

impl OracleId {
    /// Exact canonical `ORA-*` string identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OraGitCi => "ORA-GIT-CI",
            Self::OraPortCap => "ORA-PORT-CAP",
            Self::OraBaoStream => "ORA-BAO-STREAM",
            Self::OraGraphQuery => "ORA-GRAPH-QUERY",
            Self::OraScaleLat => "ORA-SCALE-LAT",
            Self::OraMultiHost => "ORA-MULTI-HOST",
            Self::OraWsBinary => "ORA-WS-BINARY",
            Self::OraRunReplay => "ORA-RUN-REPLAY",
            Self::OraRankTrust => "ORA-RANK-TRUST",
            Self::OraWorldAuth => "ORA-WORLD-AUTH",
            Self::OraAccessAcl => "ORA-ACCESS-ACL",
        }
    }
}

/// Non-vacuous assertion tracker ensuring every E2E test executes real oracle checks.
#[derive(Debug)]
pub struct OracleTracker {
    case_id: String,
    oracle: OracleId,
    assertions: usize,
    finished: bool,
}

impl OracleTracker {
    /// Create a new tracker for `case_id` bound to `oracle`.
    #[must_use]
    pub fn new(case_id: impl Into<String>, oracle: OracleId) -> Self {
        Self {
            case_id: case_id.into(),
            oracle,
            assertions: 0,
            finished: false,
        }
    }

    /// Record one executed non-vacuous assertion.
    pub const fn record_assertion(&mut self) {
        self.assertions += 1;
    }

    /// Number of oracle assertions recorded so far.
    #[must_use]
    pub const fn assertion_count(&self) -> usize {
        self.assertions
    }

    /// Verify a `content/raw-blake3-256.<64hex>` identifier matches `bytes` (`ORA-BAO-STREAM`).
    pub fn assert_content_id(&mut self, bytes: &[u8], content_id: &str) {
        let expected_hex = blake3::hash(bytes).to_hex();
        let expected = format!("content/raw-blake3-256.{expected_hex}");
        assert_eq!(
            content_id,
            expected,
            "[{}] {}: expected ContentId {expected}, got {content_id}",
            self.case_id,
            OracleId::OraBaoStream.as_str()
        );
        self.record_assertion();
    }

    /// Verify an HTTP `206 Partial Content` range readback against `full_bytes` (`ORA-BAO-STREAM`).
    pub fn assert_http_range_206(
        &mut self,
        status: u16,
        accept_ranges: Option<&str>,
        content_range: Option<&str>,
        body: &[u8],
        full_bytes: &[u8],
        start: usize,
        end_inclusive: usize,
    ) {
        assert_eq!(
            status,
            206,
            "[{}] {}: expected HTTP 206 Partial Content, got {status}",
            self.case_id,
            OracleId::OraBaoStream.as_str()
        );
        assert_eq!(
            accept_ranges.map(str::to_ascii_lowercase).as_deref(),
            Some("bytes"),
            "[{}] {}: missing Accept-Ranges: bytes (got {accept_ranges:?})",
            self.case_id,
            OracleId::OraBaoStream.as_str()
        );
        let expected_cr = format!("bytes {start}-{end_inclusive}/{}", full_bytes.len());
        assert_eq!(
            content_range,
            Some(expected_cr.as_str()),
            "[{}] {}: Content-Range mismatch",
            self.case_id,
            OracleId::OraBaoStream.as_str()
        );
        let expected_slice = &full_bytes[start..=end_inclusive];
        assert_eq!(
            blake3::hash(body),
            blake3::hash(expected_slice),
            "[{}] {}: 206 slice BLAKE3 digest mismatch",
            self.case_id,
            OracleId::OraBaoStream.as_str()
        );
        self.record_assertion();
    }

    /// Verify local compute latency SLA (`<1ms`/`<10ms`; `>=100ms` forbidden without issue link).
    pub fn assert_latency_sla(
        &mut self,
        samples_us: &[u64],
        p99_ceiling_us: u64,
        open_latency_issue: Option<&str>,
    ) {
        assert!(
            !samples_us.is_empty(),
            "[{}] {}: latency sample vector cannot be empty",
            self.case_id,
            OracleId::OraScaleLat.as_str()
        );
        let mut sorted = samples_us.to_vec();
        sorted.sort_unstable();
        let p99_idx = ((sorted.len() * 99) / 100).min(sorted.len() - 1);
        let p99 = sorted[p99_idx];
        if p99 >= 100_000 {
            let has_issue = open_latency_issue.is_some_and(|s| !s.trim().is_empty());
            assert!(
                has_issue,
                "[{}] {}: local p99={p99}us >= 100ms without open GitHub issue reference",
                self.case_id,
                OracleId::OraScaleLat.as_str()
            );
        } else {
            assert!(
                p99 < p99_ceiling_us,
                "[{}] {}: local p99={p99}us >= ceiling {p99_ceiling_us}us",
                self.case_id,
                OracleId::OraScaleLat.as_str()
            );
        }
        self.record_assertion();
    }

    /// Verify a stale/unauthorized cursor or query fails closed (`ORA-GRAPH-QUERY`).
    pub fn assert_cursor_rejected<T: std::fmt::Debug, E: std::fmt::Debug>(
        &mut self,
        res: &Result<T, E>,
        context: &str,
    ) {
        assert!(
            res.is_err(),
            "[{}] {}: expected fail-closed error for {context}, got Ok({:?})",
            self.case_id,
            OracleId::OraGraphQuery.as_str(),
            res
        );
        self.record_assertion();
    }

    /// Mark the tracker completed and assert at least one assertion executed.
    pub fn finish(mut self) {
        self.finished = true;
        assert!(
            self.assertions > 0,
            "[{}] ({}) vacuous test blocked: 0 oracle assertions recorded",
            self.case_id,
            self.oracle.as_str()
        );
    }
}

impl Drop for OracleTracker {
    fn drop(&mut self) {
        if !self.finished && !std::thread::panicking() && self.assertions == 0 {
            panic!(
                "[{}] ({}) vacuous test blocked in Drop: 0 oracle assertions recorded",
                self.case_id,
                self.oracle.as_str()
            );
        }
    }
}

/// Resolve the compiled `id` binary path from env or Cargo build output.
#[must_use]
pub fn id_binary() -> PathBuf {
    for key in ["ID_BIN", "ID_BINARY", "CARGO_BIN_EXE_id"] {
        if let Some(val) = std::env::var_os(key) {
            let p = PathBuf::from(val);
            if p.is_file() {
                return p;
            }
        }
    }
    if let Some(compile_exe) = option_env!("CARGO_BIN_EXE_id") {
        let p = PathBuf::from(compile_exe);
        if p.is_file() {
            return p;
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in ["target/release/id", "target/debug/id"] {
        let p = manifest_dir.join(rel);
        if p.is_file() {
            return p;
        }
    }
    panic!(
        "Could not locate compiled `id` binary; build with `cargo build --manifest-path pkgs/id/Cargo.toml --bin id`"
    );
}

/// Output captured from a synchronous `id` CLI subprocess invocation.
#[derive(Debug, Clone)]
pub struct CliOutput {
    /// Exit status code (or `-1` if terminated by signal).
    pub exit_code: i32,
    /// Captured UTF-8 stdout.
    pub stdout: String,
    /// Captured UTF-8 stderr.
    pub stderr: String,
    /// Raw stdout bytes.
    pub stdout_bytes: Vec<u8>,
    /// Elapsed wall microseconds.
    pub wall_us: u64,
}

/// Execute the real `id` binary with `args` inside `work_dir`.
pub fn run_id_cli(work_dir: &Path, args: &[&str], stdin_bytes: Option<&[u8]>) -> CliOutput {
    let t0 = Instant::now();
    let mut cmd = Command::new(id_binary());
    cmd.args(args)
        .current_dir(work_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().expect("spawn id CLI");
    if let Some(input) = stdin_bytes {
        let mut stdin = child.stdin.take().expect("stdin piped");
        stdin.write_all(input).expect("write stdin");
    }
    let out = child.wait_with_output().expect("wait id CLI");
    let wall_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
    CliOutput {
        exit_code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        stdout_bytes: out.stdout,
        wall_us,
    }
}

/// Managed real `id serve` child process over an isolated `--data-dir`.
#[derive(Debug)]
pub struct SuperIdServer {
    _dir: TempDir,
    data_dir: PathBuf,
    child: Child,
    stderr_buf: Arc<Mutex<String>>,
    _stderr_thread: std::thread::JoinHandle<()>,
    /// Discovered 64-hex node ID.
    pub node_id: String,
    /// Bound web listener port, if `--web` was enabled.
    pub web_port: Option<u16>,
}

impl SuperIdServer {
    /// Spawn an ephemeral hermetic `id serve` with optional extra flags (e.g. `--web --port 0`).
    pub fn spawn(extra_args: &[&str]) -> Self {
        let dir = tempfile::tempdir().expect("tempdir for id serve");
        let data_dir = dir.path().to_path_buf();
        Self::spawn_in_dir(dir, data_dir, true, extra_args)
    }

    /// Spawn a persistent `id serve` in `data_dir` (for restart/durability tests).
    pub fn spawn_persistent_in(data_dir: PathBuf, extra_args: &[&str]) -> Self {
        let dummy = tempfile::tempdir().expect("dummy tempdir");
        Self::spawn_in_dir(dummy, data_dir, false, extra_args)
    }

    fn spawn_in_dir(
        dir: TempDir,
        data_dir: PathBuf,
        ephemeral: bool,
        extra_args: &[&str],
    ) -> Self {
        let mut args: Vec<String> = vec![
            "--data-dir".to_owned(),
            data_dir.display().to_string(),
            "serve".to_owned(),
        ];
        if ephemeral {
            args.push("--ephemeral".to_owned());
        }
        args.extend(
            ["--no-relay", "--no-gossip", "--no-mdns"]
                .into_iter()
                .map(str::to_owned),
        );
        args.extend(extra_args.iter().map(|s| (*s).to_owned()));

        let expect_web = extra_args.iter().any(|a| *a == "--web");
        let mut child = Command::new(id_binary())
            .args(&args)
            .current_dir(&data_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn id serve");

        let stderr_buf = Arc::new(Mutex::new(String::new()));
        let buf_clone = Arc::clone(&stderr_buf);
        let mut stderr = child.stderr.take().expect("stderr piped");
        let stderr_thread = std::thread::spawn(move || {
            let mut chunk = [0_u8; 4096];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let s = String::from_utf8_lossy(&chunk[..n]);
                        if let Ok(mut guard) = buf_clone.lock() {
                            guard.push_str(&s);
                        }
                    }
                }
            }
        });

        let stdout = child.stdout.take().expect("stdout piped");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

        let deadline = Instant::now() + Duration::from_secs(30);
        let mut node_id: Option<String> = None;
        let mut web_port: Option<u16> = None;

        while Instant::now() < deadline {
            if let Some(status) = child.try_wait().expect("try_wait") {
                std::thread::sleep(Duration::from_millis(50));
                let err = stderr_buf.lock().map(|g| g.clone()).unwrap_or_default();
                panic!("id serve exited early with {status}\nstderr:\n{err}");
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(remaining.min(Duration::from_millis(200))) {
                Ok(Ok(line)) => {
                    if let Some(id) = line.strip_prefix("node: ") {
                        node_id = Some(id.trim().to_owned());
                    } else if let Some(rest) = line.strip_prefix("web: http://") {
                        let host_port = rest.split('/').next().unwrap_or("");
                        if let Some(port_str) = host_port.rsplit(':').next()
                            && let Ok(port) = port_str.parse::<u16>()
                        {
                            web_port = Some(port);
                        }
                    }
                }
                Ok(Err(_)) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if node_id.is_some() && (!expect_web || web_port.is_some()) {
                break;
            }
        }

        // Also cross-check `.iroh-serve.lock` for web_port if stdout matched early.
        let lock_path = data_dir.join(".iroh-serve.lock");
        if expect_web && web_port.is_none() && lock_path.is_file() {
            if let Ok(text) = std::fs::read_to_string(&lock_path)
                && let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
                && let Some(p) = json["web_port"].as_u64()
            {
                web_port = u16::try_from(p).ok();
            }
        }

        let err = stderr_buf.lock().map(|g| g.clone()).unwrap_or_default();
        let node_id = node_id.unwrap_or_else(|| panic!("id serve did not emit node ID\nstderr:\n{err}"));
        if expect_web && web_port.is_none() {
            panic!("id serve --web did not emit web port\nstderr:\n{err}");
        }

        Self {
            _dir: dir,
            data_dir,
            child,
            stderr_buf,
            _stderr_thread: stderr_thread,
            node_id,
            web_port,
        }
    }

    /// Data directory path for this server instance.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Base HTTP URL (`http://127.0.0.1:<port>`) when `--web` is active.
    #[must_use]
    pub fn base_url(&self) -> String {
        let port = self.web_port.expect("web_port requires --web");
        format!("http://127.0.0.1:{port}")
    }

    /// Socket address (`127.0.0.1:<port>`) when `--web` is active.
    #[must_use]
    pub fn web_addr(&self) -> SocketAddr {
        let port = self.web_port.expect("web_port requires --web");
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    /// Captured stderr output so far.
    #[must_use]
    pub fn stderr_snapshot(&self) -> String {
        self.stderr_buf.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl Drop for SuperIdServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Read current process resident set size in bytes on Linux via `/proc/self/statm`.
#[must_use]
pub fn current_rss_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages = text.split_whitespace().nth(1)?.parse::<u64>().ok()?;
    Some(pages * 4096)
}
