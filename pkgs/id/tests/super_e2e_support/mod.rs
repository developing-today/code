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

    /// Verify an HTTP `416 Range Not Satisfiable` response (`ORA-BAO-STREAM`).
    #[allow(clippy::too_many_arguments)]
    pub fn assert_http_range_416(
        &mut self,
        status: u16,
        accept_ranges: Option<&str>,
        content_range: Option<&str>,
        content_length: Option<&str>,
        nosniff: Option<&str>,
        csp: Option<&str>,
        body: &[u8],
        total_len: usize,
    ) {
        let ora = OracleId::OraBaoStream.as_str();
        assert_eq!(
            status, 416,
            "[{}] {ora}: expected HTTP 416, got {status}",
            self.case_id
        );
        assert_eq!(
            accept_ranges.map(str::to_ascii_lowercase).as_deref(),
            Some("bytes"),
            "[{}] {ora}: 416 missing Accept-Ranges: bytes (got {accept_ranges:?})",
            self.case_id,
        );
        let expected_cr = format!("bytes */{total_len}");
        assert_eq!(
            content_range,
            Some(expected_cr.as_str()),
            "[{}] {ora}: 416 Content-Range mismatch",
            self.case_id,
        );
        assert_eq!(
            content_length,
            Some("0"),
            "[{}] {ora}: 416 Content-Length must be 0 (got {content_length:?})",
            self.case_id,
        );
        assert!(
            body.is_empty(),
            "[{}] {ora}: 416 body must be empty",
            self.case_id
        );
        assert_eq!(
            nosniff.map(str::to_ascii_lowercase).as_deref(),
            Some("nosniff"),
            "[{}] {ora}: 416 missing X-Content-Type-Options: nosniff",
            self.case_id,
        );
        assert_eq!(
            csp,
            Some("default-src 'none'; sandbox"),
            "[{}] {ora}: 416 missing sandbox CSP (got {csp:?})",
            self.case_id,
        );
        self.record_assertion();
    }

    /// Verify local compute latency SLA (`p99 <= ceiling`; `>=100ms` also requires a valid issue ref).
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
        let p99_idx = (sorted.len() * 99).div_ceil(100).saturating_sub(1);
        let p99 = sorted[p99_idx];
        assert!(
            p99 <= p99_ceiling_us,
            "[{}] {}: local p99={p99}us > ceiling {p99_ceiling_us}us",
            self.case_id,
            OracleId::OraScaleLat.as_str()
        );
        if p99 >= 100_000 {
            let has_issue = open_latency_issue.is_some_and(is_valid_issue_ref);
            assert!(
                has_issue,
                "[{}] {}: local p99={p99}us >= 100ms without valid GitHub issue reference",
                self.case_id,
                OracleId::OraScaleLat.as_str()
            );
        }
        self.record_assertion();
    }

    /// Verify a stale/unauthorized cursor or query fails closed with an expected error (`ORA-GRAPH-QUERY`).
    pub fn assert_cursor_rejected<T: std::fmt::Debug, E: std::fmt::Debug>(
        &mut self,
        res: &Result<T, E>,
        expected_substring: &str,
        context: &str,
    ) {
        assert!(
            !expected_substring.trim().is_empty(),
            "[{}] {}: expected_substring cannot be empty",
            self.case_id,
            OracleId::OraGraphQuery.as_str(),
        );
        match res {
            Ok(val) => panic!(
                "[{}] {}: expected fail-closed error for {context}, got Ok({val:?})",
                self.case_id,
                OracleId::OraGraphQuery.as_str(),
            ),
            Err(err) => {
                let dbg = format!("{err:?}");
                assert!(
                    dbg.contains(expected_substring),
                    "[{}] {}: expected error containing '{expected_substring}' for {context}, got {dbg}",
                    self.case_id,
                    OracleId::OraGraphQuery.as_str(),
                );
            }
        }
        self.record_assertion();
    }

    /// Verify a measured child/server peak RSS record stays strictly under `max_kib`
    /// and never measures PID `0` or the test process itself (`ORA-SCALE-LAT`).
    pub fn assert_peak_rss_ceiling(&mut self, rss: &ChildPeakRss, max_kib: u64, context: &str) {
        let ora = OracleId::OraScaleLat.as_str();
        assert!(
            rss.pid != 0,
            "[{}] {ora}: invalid child pid=0 for {context}",
            self.case_id,
        );
        assert_ne!(
            rss.pid,
            std::process::id(),
            "[{}] {ora}: refusing self-PID RSS measurement (pid={}) for {context}",
            self.case_id,
            rss.pid,
        );
        assert!(
            rss.vm_hwm_kib > 0,
            "[{}] {ora}: child VmHWM must be > 0 KiB for {context} (pid={})",
            self.case_id,
            rss.pid,
        );
        assert!(
            max_kib > 0,
            "[{}] {ora}: max_kib ceiling must be > 0 KiB for {context}",
            self.case_id,
        );
        assert!(
            rss.vm_hwm_kib <= max_kib,
            "[{}] {ora}: child peak VmHWM={} KiB exceeded ceiling {max_kib} KiB for {context} (pid={}, ru_maxrss_kib={:?})",
            self.case_id,
            rss.vm_hwm_kib,
            rss.pid,
            rss.ru_maxrss_kib,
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

const GITHUB_ISSUE_URL_PREFIX: &str = "https://github.com/developing-today/code/issues/";

fn is_positive_u64_ascii(digits: &str) -> bool {
    !digits.is_empty()
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit())
        && digits.parse::<u64>().is_ok_and(|n| n >= 1)
}

/// Validates a GitHub issue reference (`#<positive_u64>` or canonical `developing-today/code` issue URL).
#[must_use]
pub fn is_valid_issue_ref(raw: &str) -> bool {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('#') {
        return is_positive_u64_ascii(rest);
    }
    if let Some(rest) = trimmed.strip_prefix(GITHUB_ISSUE_URL_PREFIX) {
        return is_positive_u64_ascii(rest);
    }
    false
}

impl Drop for OracleTracker {
    fn drop(&mut self) {
        if !self.finished && !std::thread::panicking() {
            panic!(
                "[{}] ({}) tracker dropped without calling finish() (assertions={})",
                self.case_id,
                self.oracle.as_str(),
                self.assertions
            );
        }
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Pure resolver for the `id` CLI binary path.
///
/// If any of `ID_BIN`, `CARGO_BIN_EXE_id`, or `ID_BINARY` is explicitly set,
/// fails closed when empty/whitespace, nonexistent, non-file, or non-executable
/// without falling back to default paths.
///
/// Precedence matches JS `clients.mjs` and Python `super_e2e_suite.py`:
/// `ID_BIN` -> `CARGO_BIN_EXE_id` -> `ID_BINARY`.
pub fn resolve_id_binary_with<F>(
    mut get_env: F,
    fallback_paths: &[PathBuf],
) -> Result<PathBuf, String>
where
    F: FnMut(&str) -> Option<std::ffi::OsString>,
{
    for key in ["ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY"] {
        if let Some(val) = get_env(key) {
            let text = val.to_string_lossy();
            if text.trim().is_empty() {
                return Err(format!(
                    "Explicit {key} is empty or whitespace-only: {text:?}"
                ));
            }
            let p = PathBuf::from(&val);
            if !is_executable_file(&p) {
                return Err(format!(
                    "Explicit {key}={text:?} does not exist, is not a regular file, or is not executable"
                ));
            }
            return Ok(p);
        }
    }
    for p in fallback_paths {
        if is_executable_file(p) {
            return Ok(p.clone());
        }
    }
    Err(
        "Could not locate compiled `id` binary; build with `cargo build --manifest-path pkgs/id/Cargo.toml --bin id`"
            .to_owned(),
    )
}

/// Resolve the compiled `id` binary path from env or Cargo build output.
/// Prefers `target/debug/id` before `target/release/id` to avoid stale release binaries.
#[must_use]
pub fn id_binary() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut fallbacks = Vec::new();
    if let Some(compile_exe) = option_env!("CARGO_BIN_EXE_id") {
        fallbacks.push(PathBuf::from(compile_exe));
    }
    fallbacks.push(manifest_dir.join("target/debug/id"));
    fallbacks.push(manifest_dir.join("target/release/id"));
    resolve_id_binary_with(|k| std::env::var_os(k), &fallbacks)
        .unwrap_or_else(|err| panic!("{err}"))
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
    let writer = stdin_bytes.map(|input| {
        let mut stdin = child.stdin.take().expect("stdin piped");
        let owned = input.to_vec();
        std::thread::spawn(move || match stdin.write_all(&owned) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {}
            Err(err) => panic!("write stdin: {err}"),
        })
    });
    let out = child.wait_with_output().expect("wait id CLI");
    if let Some(handle) = writer {
        handle.join().expect("stdin writer thread panicked");
    }
    let wall_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
    CliOutput {
        exit_code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        stdout_bytes: out.stdout,
        wall_us,
    }
}

/// Measured peak resident memory for a dedicated child process.
///
/// `vm_hwm_kib` read from Linux `/proc/<pid>/status` while the child is alive
/// post-`exec` is authoritative. On some Linux kernels `rusage.ru_maxrss` from
/// `wait4` can reflect the parent's RSS inherited across `fork()`, so it is
/// recorded as supplemental telemetry only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChildPeakRss {
    /// OS process ID of the measured child (never `0` or `std::process::id()`).
    pub pid: u32,
    /// Authoritative post-`exec` peak RSS (`VmHWM`) in KiB from `/proc/<pid>/status`.
    pub vm_hwm_kib: u64,
    /// Instantaneous RSS (`VmRSS`) in KiB observed alongside `VmHWM`, if present.
    pub vm_rss_kib: Option<u64>,
    /// Supplemental `rusage.ru_maxrss` in KiB returned by Linux `wait4`, if collected.
    pub ru_maxrss_kib: Option<u64>,
}

fn validate_child_pid(pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Err("child pid cannot be 0".to_owned());
    }
    if pid == std::process::id() {
        return Err(format!(
            "refusing to measure test runner self-PID {pid} (must measure child PID)"
        ));
    }
    Ok(())
}

fn parse_proc_status_kib_field(status_text: &str, field: &str) -> Result<u64, String> {
    let prefix = format!("{field}:");
    let mut found: Option<u64> = None;
    for line in status_text.split('\n') {
        if let Some(rest) = line.strip_prefix(&prefix) {
            if found.is_some() {
                return Err(format!("duplicate {field} line in /proc status"));
            }
            if !rest.starts_with([' ', '\t']) {
                return Err(format!(
                    "missing whitespace after ':' on {field} line: {line:?}"
                ));
            }
            if rest.ends_with(|c: char| c.is_whitespace()) {
                return Err(format!(
                    "unexpected trailing whitespace on {field} line: {line:?}"
                ));
            }
            let mut parts = rest.split_ascii_whitespace();
            let Some(num_str) = parts.next() else {
                return Err(format!("missing numeric value on {field} line: {line:?}"));
            };
            let Some(unit) = parts.next() else {
                return Err(format!("missing unit on {field} line: {line:?}"));
            };
            if parts.next().is_some() {
                return Err(format!(
                    "unexpected trailing tokens on {field} line: {line:?}"
                ));
            }
            if unit != "kB" {
                return Err(format!("expected unit 'kB' on {field} line, got {unit:?}"));
            }
            if num_str.is_empty()
                || num_str.starts_with('0')
                || !num_str.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(format!(
                    "invalid {field} value (expected positive decimal without leading zeros): {num_str:?}"
                ));
            }
            let val = num_str
                .parse::<u64>()
                .map_err(|err| format!("invalid {field} integer {num_str:?}: {err}"))?;
            if val == 0 {
                return Err(format!("{field} value must be > 0 KiB"));
            }
            found = Some(val);
        }
    }
    found.ok_or_else(|| format!("missing {field}: line in /proc status"))
}

/// Strictly parse `VmHWM: <positive-u64> kB` from Linux `/proc/<pid>/status` text.
pub fn parse_proc_status_vm_hwm_kib(status_text: &str) -> Result<u64, String> {
    parse_proc_status_kib_field(status_text, "VmHWM")
}

/// Strictly parse `VmRSS: <positive-u64> kB` from Linux `/proc/<pid>/status` text.
pub fn parse_proc_status_vm_rss_kib(status_text: &str) -> Result<u64, String> {
    parse_proc_status_kib_field(status_text, "VmRSS")
}

/// Read `(VmHWM, Option<VmRSS>)` in KiB for a live non-self child PID on Linux.
///
/// Returns `Ok((vm_hwm, None))` when `VmRSS:` is absent; returns `Err` when
/// `VmRSS:` is present and malformed.
pub fn read_child_status_rss(pid: u32) -> Result<(u64, Option<u64>), String> {
    validate_child_pid(pid)?;
    #[cfg(target_os = "linux")]
    {
        let path = format!("/proc/{pid}/status");
        let text =
            std::fs::read_to_string(&path).map_err(|err| format!("read {path} failed: {err}"))?;
        let vm_hwm = parse_proc_status_vm_hwm_kib(&text)?;
        let vm_rss = if text.split('\n').any(|line| line.starts_with("VmRSS:")) {
            Some(parse_proc_status_vm_rss_kib(&text)?)
        } else {
            None
        };
        Ok((vm_hwm, vm_rss))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        Err("read_child_status_rss requires Linux /proc/<pid>/status".to_owned())
    }
}

/// Read authoritative `VmHWM` peak RSS in KiB for a live non-self child PID.
pub fn read_child_vm_hwm_kib(pid: u32) -> Result<u64, String> {
    read_child_status_rss(pid).map(|(hwm, _)| hwm)
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
const fn decode_wait_status(status: libc::c_int) -> i32 {
    if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else if libc::WIFSIGNALED(status) {
        -libc::WTERMSIG(status)
    } else {
        -1
    }
}

/// Reap a non-self child PID via Linux `wait4`, returning `(exit_code, ru_maxrss_kib)`.
///
/// Note: on Linux `rusage.ru_maxrss` is reported in KiB and can occasionally
/// reflect parent RSS inherited across `fork()` on some kernels. Prefer
/// [`read_child_vm_hwm_kib`] sampled while the child is alive post-`exec`.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn wait4_child_ru_maxrss_kib(pid: u32) -> Result<(i32, Option<u64>), String> {
    validate_child_pid(pid)?;
    let raw_pid =
        i32::try_from(pid).map_err(|err| format!("child pid {pid} overflows pid_t: {err}"))?;
    let mut status: libc::c_int = 0;
    // SAFETY: `libc::rusage` is a plain C struct where all-zero bytes is valid.
    let mut rusage: libc::rusage = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: `raw_pid` is a validated positive child PID owned by this process,
        // and `status` / `rusage` are valid writable stack pointers.
        let rc = unsafe { libc::wait4(raw_pid, &raw mut status, 0, &raw mut rusage) };
        if rc == -1 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(format!("wait4({pid}) failed: {err}"));
        }
        if rc != raw_pid {
            return Err(format!("wait4({pid}) returned unexpected pid {rc}"));
        }
        let maxrss = u64::try_from(rusage.ru_maxrss).ok().filter(|&v| v > 0);
        return Ok((decode_wait_status(status), maxrss));
    }
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn try_wait4_child_ru_maxrss_kib(pid: u32) -> Result<Option<(i32, Option<u64>)>, String> {
    validate_child_pid(pid)?;
    let raw_pid =
        i32::try_from(pid).map_err(|err| format!("child pid {pid} overflows pid_t: {err}"))?;
    let mut status: libc::c_int = 0;
    // SAFETY: `libc::rusage` is a plain C struct where all-zero bytes is valid.
    let mut rusage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `raw_pid` is a validated positive child PID owned by this process,
    // and `status` / `rusage` are valid writable stack pointers.
    let rc = unsafe { libc::wait4(raw_pid, &raw mut status, libc::WNOHANG, &raw mut rusage) };
    if rc == 0 {
        return Ok(None);
    }
    if rc == -1 {
        let err = std::io::Error::last_os_error();
        if err.kind() == std::io::ErrorKind::Interrupted {
            return Ok(None);
        }
        return Err(format!("wait4({pid}, WNOHANG) failed: {err}"));
    }
    if rc != raw_pid {
        return Err(format!(
            "wait4({pid}, WNOHANG) returned unexpected pid {rc}"
        ));
    }
    let maxrss = u64::try_from(rusage.ru_maxrss).ok().filter(|&v| v > 0);
    Ok(Some((decode_wait_status(status), maxrss)))
}

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn terminate_child_gracefully_with_wait4(
    pid: u32,
    grace: Duration,
) -> Result<(i32, Option<u64>), String> {
    validate_child_pid(pid)?;
    let raw_pid =
        i32::try_from(pid).map_err(|err| format!("child pid {pid} overflows pid_t: {err}"))?;
    // SAFETY: `raw_pid` is a validated positive child PID owned by this process.
    let _ = unsafe { libc::kill(raw_pid, libc::SIGTERM) };
    let deadline = Instant::now() + grace;
    while Instant::now() < deadline {
        if let Some(res) = try_wait4_child_ru_maxrss_kib(pid)? {
            return Ok(res);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: `raw_pid` is still unreaped and owned by this process.
    let _ = unsafe { libc::kill(raw_pid, libc::SIGKILL) };
    wait4_child_ru_maxrss_kib(pid)
}

type ChildWaitOutcome = (i32, Option<u64>, Option<(u64, Option<u64>)>);

/// Spawn `cmd` and measure its live post-`exec` `VmHWM` peak RSS while draining
/// stdio pipes concurrently, then reap via `wait4` to capture `ru_maxrss_kib`.
///
/// Fails closed if `VmHWM` cannot be observed before the child exits.
pub fn run_child_with_peak_rss(
    cmd: &mut Command,
    stdin_bytes: Option<&[u8]>,
) -> Result<(CliOutput, ChildPeakRss), String> {
    let t0 = Instant::now();
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("spawn child failed: {err}"))?;
    let pid = child.id();
    if let Err(err) = validate_child_pid(pid) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err);
    }

    let writer = stdin_bytes.map(|input| {
        let mut stdin = child.stdin.take().expect("stdin piped");
        let owned = input.to_vec();
        std::thread::spawn(move || match stdin.write_all(&owned) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::BrokenPipe => {}
            Err(err) => panic!("write child stdin: {err}"),
        })
    });
    let mut stdout_pipe = child.stdout.take().expect("stdout piped");
    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let mut stderr_pipe = child.stderr.take().expect("stderr piped");
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });

    let wait_res: Result<ChildWaitOutcome, String> = {
        #[cfg(target_os = "linux")]
        {
            const MAX_MISSING_HWM_POLLS: u32 = 50;
            let status_path = format!("/proc/{pid}/status");
            let mut last_rss: Option<(u64, Option<u64>)> = None;
            let mut missing_hwm_polls: u32 = 0;
            loop {
                if let Ok(text) = std::fs::read_to_string(&status_path) {
                    let has_hwm = text.split('\n').any(|l| l.starts_with("VmHWM:"));
                    let has_rss = text.split('\n').any(|l| l.starts_with("VmRSS:"));
                    if has_hwm {
                        let vm_hwm = match parse_proc_status_vm_hwm_kib(&text) {
                            Ok(v) => v,
                            Err(err) => break Err(err),
                        };
                        let vm_rss = if has_rss {
                            match parse_proc_status_vm_rss_kib(&text) {
                                Ok(v) => Some(v),
                                Err(err) => break Err(err),
                            }
                        } else {
                            None
                        };
                        last_rss = Some((vm_hwm, vm_rss));
                        missing_hwm_polls = 0;
                    } else {
                        if has_rss && let Err(err) = parse_proc_status_vm_rss_kib(&text) {
                            break Err(err);
                        }
                        let is_zombie_or_dead = text.split('\n').any(|l| {
                            l.starts_with("State:")
                                && (l.contains("Z (zombie)") || l.contains("X (dead)"))
                        });
                        if !is_zombie_or_dead {
                            // Kernel exit_mm() drops VmHWM before exit_notify() marks Z (zombie).
                            missing_hwm_polls = missing_hwm_polls.saturating_add(1);
                            if missing_hwm_polls >= MAX_MISSING_HWM_POLLS {
                                match try_wait4_child_ru_maxrss_kib(pid) {
                                    Ok(Some((exit_code, ru_maxrss_kib))) => {
                                        break Ok((exit_code, ru_maxrss_kib, last_rss));
                                    }
                                    Ok(None) => {
                                        break Err("missing VmHWM: line in /proc status".to_owned());
                                    }
                                    Err(err) => break Err(err),
                                }
                            }
                        }
                    }
                }
                match try_wait4_child_ru_maxrss_kib(pid) {
                    Ok(Some((exit_code, ru_maxrss_kib))) => {
                        break Ok((exit_code, ru_maxrss_kib, last_rss));
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                    Err(err) => break Err(err),
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            child
                .wait()
                .map(|status| (status.code().unwrap_or(-1), None, None))
                .map_err(|err| format!("wait child failed: {err}"))
        }
    };

    if let Err(err) = wait_res {
        let _ = child.kill();
        let _ = child.wait();
        if let Some(handle) = writer {
            let _ = handle.join();
        }
        let _ = stdout_thread.join();
        let _ = stderr_thread.join();
        return Err(err);
    }
    let (exit_code, ru_maxrss_kib, last_rss) = wait_res?;

    let writer_res = writer.map(|handle| {
        handle
            .join()
            .map_err(|err| format!("stdin writer thread panicked: {err:?}"))
    });
    let stdout_res = stdout_thread
        .join()
        .map_err(|err| format!("stdout reader thread panicked: {err:?}"));
    let stderr_res = stderr_thread
        .join()
        .map_err(|err| format!("stderr reader thread panicked: {err:?}"));
    drop(child);

    if let Some(res) = writer_res {
        res?;
    }
    let stdout_bytes = stdout_res?;
    let stderr_bytes = stderr_res?;

    let wall_us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
    let Some((vm_hwm_kib, vm_rss_kib)) = last_rss else {
        return Err(format!(
            "child pid={pid} exited before /proc/{pid}/status VmHWM could be sampled (ru_maxrss_kib={ru_maxrss_kib:?})"
        ));
    };

    Ok((
        CliOutput {
            exit_code,
            stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
            stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
            stdout_bytes,
            wall_us,
        },
        ChildPeakRss {
            pid,
            vm_hwm_kib,
            vm_rss_kib,
            ru_maxrss_kib,
        },
    ))
}

struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    const fn new(child: Child) -> Self {
        Self { child: Some(child) }
    }

    fn child_mut(&mut self) -> &mut Child {
        self.child.as_mut().expect("child still guarded")
    }

    fn into_inner(mut self) -> Child {
        self.child.take().expect("child still guarded")
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

const MAX_STDERR_BYTES: usize = 1024 * 1024;

fn decode_stderr_buf(buf: &Arc<Mutex<Vec<u8>>>) -> String {
    buf.lock()
        .map(|g| String::from_utf8_lossy(&g).into_owned())
        .unwrap_or_default()
}

/// Managed real `id serve` child process over an isolated `--data-dir`.
#[derive(Debug)]
pub struct SuperIdServer {
    _dir: TempDir,
    data_dir: PathBuf,
    child: Option<Child>,
    stderr_buf: Arc<Mutex<Vec<u8>>>,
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

    fn spawn_in_dir(dir: TempDir, data_dir: PathBuf, ephemeral: bool, extra_args: &[&str]) -> Self {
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
        let mut guard = ChildGuard::new(
            Command::new(id_binary())
                .args(&args)
                .current_dir(&data_dir)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn id serve"),
        );

        let stderr_buf = Arc::new(Mutex::new(Vec::new()));
        let buf_clone = Arc::clone(&stderr_buf);
        let mut stderr = guard.child_mut().stderr.take().expect("stderr piped");
        let stderr_thread = std::thread::spawn(move || {
            let mut chunk = [0_u8; 4096];
            loop {
                match stderr.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if let Ok(mut buf) = buf_clone.lock() {
                            let remaining = MAX_STDERR_BYTES.saturating_sub(buf.len());
                            if remaining > 0 {
                                let take = n.min(remaining);
                                buf.extend_from_slice(&chunk[..take]);
                            }
                        }
                    }
                }
            }
        });

        let stdout = guard.child_mut().stdout.take().expect("stdout piped");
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
            if let Some(status) = guard.child_mut().try_wait().expect("try_wait") {
                std::thread::sleep(Duration::from_millis(50));
                let err = decode_stderr_buf(&stderr_buf);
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
                Ok(Err(_)) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if node_id.is_some() && (!expect_web || web_port.is_some()) {
                break;
            }
        }

        // Also cross-check `.iroh-serve.lock` for web_port if stdout matched early.
        let lock_path = data_dir.join(".iroh-serve.lock");
        if expect_web
            && web_port.is_none()
            && lock_path.is_file()
            && let Ok(text) = std::fs::read_to_string(&lock_path)
            && let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(p) = json["web_port"].as_u64()
        {
            web_port = u16::try_from(p).ok();
        }

        let err = decode_stderr_buf(&stderr_buf);
        let node_id =
            node_id.unwrap_or_else(|| panic!("id serve did not emit node ID\nstderr:\n{err}"));
        if expect_web && web_port.is_none() {
            panic!("id serve --web did not emit web port\nstderr:\n{err}");
        }

        Self {
            _dir: dir,
            data_dir,
            child: Some(guard.into_inner()),
            stderr_buf,
            _stderr_thread: stderr_thread,
            node_id,
            web_port,
        }
    }

    /// OS process ID of the managed `id serve` child process.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.as_ref().expect("server child still live").id()
    }

    /// Read live post-`exec` `VmHWM` peak RSS in KiB for this server child process.
    pub fn child_vm_hwm_kib(&self) -> Result<u64, String> {
        read_child_vm_hwm_kib(self.pid())
    }

    /// Sample live `VmHWM` while the server is alive, terminate it cleanly, and
    /// reap it via `wait4` so `Drop` never double-waits.
    pub fn shutdown_with_peak_rss(mut self) -> Result<ChildPeakRss, String> {
        let pid = self
            .child
            .as_ref()
            .ok_or_else(|| "server child already reaped".to_owned())?
            .id();
        // Validate PID and sample /proc status BEFORE taking `self.child` so any
        // error leaves the handle in place for `Drop` to kill and reap it.
        validate_child_pid(pid)?;
        let (vm_hwm_kib, vm_rss_kib) = read_child_status_rss(pid)?;
        let mut child = self
            .child
            .take()
            .ok_or_else(|| "server child already reaped".to_owned())?;
        #[cfg(target_os = "linux")]
        let ru_maxrss_kib = match terminate_child_gracefully_with_wait4(pid, Duration::from_secs(5))
        {
            Ok((_exit_code, maxrss)) => {
                drop(child);
                maxrss
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err);
            }
        };
        #[cfg(not(target_os = "linux"))]
        let ru_maxrss_kib: Option<u64> = {
            let _ = child.kill();
            let _ = child.wait();
            None
        };
        Ok(ChildPeakRss {
            pid,
            vm_hwm_kib,
            vm_rss_kib,
            ru_maxrss_kib,
        })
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
        decode_stderr_buf(&self.stderr_buf)
    }
}

impl Drop for SuperIdServer {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
