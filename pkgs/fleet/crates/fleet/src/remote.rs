//! `fleet remote`: named connections to other fleet instances (design
//! #10393 D3, slice S2).
//!
//! A remote is one unit: an alias, an endpoint, a reference to the
//! fleet secret route that authenticates it (the route name, never its
//! value), the peer identity it must present, and whether it lets a
//! caller promote its own connections (D5, a later slice). The admin
//! verbs here keep that record: `add`, `remove`, `list`, `show` and
//! `stats`.
//!
//! The dial primitive that `fleet --on` runs every subcommand through
//! lives here too, with the fan-out over it (D4, slice S3). It speaks `ssh://` today; iroh and HTTP
//! endpoints are recorded but not dialled until pass 2's identity code
//! lands. Each dial resolves the auth route when the connection opens,
//! pins the expected host key so a mismatch fails closed as
//! `unreachable` in exactly one attempt, and never writes the secret
//! value to the remotes file, the stats file or a receipt.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fleet_config::Config;
use serde_json::{Map, Value, json};

const USAGE: &str = "usage: fleet remote <verb> [args]

Named connections to other fleet instances (design #10393 D3).

  add <alias> <endpoint> [--identity KEY] [--auth ROUTE] [--promotable] [--replace]
      Record a remote. <endpoint> is ssh://[user@]host[:port], an http(s)
      URL, or an iroh node ID or ticket. --identity is the peer's ssh host
      key (\"<keytype> <base64>\") or iroh node ID; ssh remotes need one,
      because a dial never trusts a key on first use. --auth names the
      fleet secret route that holds the ssh private key; the route name is
      stored, never its value.
  remove <alias>            Forget a remote and its stats.
  list [--json]             Every remote.
  show <alias> [--json]     One remote's record and stats.
  stats [<alias>] [--json]  Calls, failures, last seen and latency.

Run any subcommand on remotes with
  fleet --on <selector> [--mode map|collect|any|some|first] [--only ok|failed]
        [--tee FILE] [--select EXPR] <subcommand> [args]
The selector is an alias, a comma list, a glob or `all`. Each result is one
fleet.result/v1 JSON line with remote, path and depth; collect prints one
array. --select applies a jq filter to each line's data. ssh endpoints are dialled today; iroh and HTTP endpoints are recorded
and dial as `unreachable` until pass 2's identity code lands.";

/// The alias every pinned host key is filed under in a dial's private
/// known_hosts file (`HostKeyAlias`), so the pin never depends on how
/// the host name resolves.
const HOST_KEY_ALIAS: &str = "fleet-remote";

/// ssh host key types a pinned identity may name.
const SSH_KEY_TYPES: &[&str] = &[
    "ssh-ed25519",
    "ssh-rsa",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ssh-ed25519@openssh.com",
    "sk-ecdsa-sha2-nistp256@openssh.com",
];

// ---------------------------------------------------------------------
// The record
// ---------------------------------------------------------------------

/// Where a remote is reached.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Endpoint {
    Ssh {
        user: Option<String>,
        host: String,
        port: Option<u16>,
    },
    Http(String),
    Iroh(String),
}

impl Endpoint {
    fn parse(text: &str) -> Result<Endpoint, String> {
        if text.is_empty() || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(format!("endpoint `{text}` is empty or holds whitespace"));
        }
        if let Some(rest) = text.strip_prefix("ssh://") {
            return parse_ssh(rest.strip_suffix('/').unwrap_or(rest))
                .map_err(|why| format!("endpoint `{text}`: {why}"));
        }
        if text.starts_with("http://") || text.starts_with("https://") {
            let host = text.split_once("://").map(|(_, r)| r).unwrap_or("");
            if host.is_empty() || host.starts_with('/') {
                return Err(format!("endpoint `{text}` names no host"));
            }
            return Ok(Endpoint::Http(text.to_string()));
        }
        if text.len() >= 52 && text.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Ok(Endpoint::Iroh(text.to_string()));
        }
        Err(format!(
            "endpoint `{text}` is not ssh://[user@]host[:port], an http(s) URL, or an iroh node ID or ticket"
        ))
    }

    fn kind(&self) -> &'static str {
        match self {
            Endpoint::Ssh { .. } => "ssh",
            Endpoint::Http(_) => "http",
            Endpoint::Iroh(_) => "iroh",
        }
    }
}

fn host_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_'
}

fn parse_ssh(rest: &str) -> Result<Endpoint, String> {
    let (user, hostport) = match rest.rsplit_once('@') {
        Some((u, h)) => (Some(u), h),
        None => (None, rest),
    };
    if let Some(u) = user {
        if u.is_empty()
            || u.starts_with('-')
            || !u
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        {
            return Err(format!("user `{u}` is not a plain login name"));
        }
    }
    let (host, port) = if let Some(inner) = hostport.strip_prefix('[') {
        let (addr, after) = inner
            .split_once(']')
            .ok_or_else(|| "an IPv6 host opens `[` and never closes it".to_string())?;
        if addr.is_empty()
            || !addr
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return Err(format!("`{addr}` is not an IPv6 address"));
        }
        let port = match after {
            "" => None,
            p => Some(p.strip_prefix(':').ok_or("junk after `]`")?),
        };
        (addr.to_string(), port)
    } else {
        match hostport.split_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (hostport.to_string(), None),
        }
    };
    if host.is_empty()
        || host.starts_with('-')
        || !(host.contains(':') || host.chars().all(host_char))
    {
        return Err(format!("host `{host}` is not a host name or address"));
    }
    let port = match port {
        None => None,
        Some(p) => match p.parse::<u16>() {
            Ok(n) if n > 0 => Some(n),
            _ => return Err(format!("port `{p}` is not 1 to 65535")),
        },
    };
    Ok(Endpoint::Ssh {
        user: user.map(str::to_string),
        host,
        port,
    })
}

fn valid_alias(alias: &str) -> bool {
    let mut chars = alias.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Check an expected identity against the endpoint kind it pins.
fn check_identity(endpoint: &Endpoint, identity: &str) -> Result<(), String> {
    match endpoint {
        Endpoint::Ssh { .. } => {
            let mut parts = identity.split(' ');
            let (Some(kind), Some(blob), None) = (parts.next(), parts.next(), parts.next()) else {
                return Err(format!(
                    "identity `{identity}` is not \"<keytype> <base64>\" (one ssh host key, no comment)"
                ));
            };
            if !SSH_KEY_TYPES.contains(&kind) {
                return Err(format!("`{kind}` is not an ssh host key type"));
            }
            if blob.is_empty()
                || !blob
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=')
            {
                return Err("the host key's key data is not base64".into());
            }
            Ok(())
        }
        Endpoint::Http(_) | Endpoint::Iroh(_) => {
            if identity.len() >= 52 && identity.chars().all(|c| c.is_ascii_alphanumeric()) {
                Ok(())
            } else {
                Err(format!("identity `{identity}` is not an iroh node ID"))
            }
        }
    }
}

/// One named remote, as the remotes file holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Remote {
    alias: String,
    endpoint: String,
    /// The fleet secret route that authenticates this connection. The
    /// name only: the value is resolved per dial and written nowhere.
    auth: Option<String>,
    identity: Option<String>,
    promotable: bool,
    added_at: u64,
}

impl Remote {
    fn to_json(&self) -> Value {
        json!({
            "alias": self.alias,
            "endpoint": self.endpoint,
            "auth": self.auth,
            "identity": self.identity,
            "promotable": self.promotable,
            "added_at": self.added_at,
        })
    }

    fn from_json(v: &Value) -> Option<Remote> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Some(Remote {
            alias: s("alias")?,
            endpoint: s("endpoint")?,
            auth: s("auth"),
            identity: s("identity"),
            promotable: v
                .get("promotable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            added_at: v.get("added_at").and_then(Value::as_u64).unwrap_or(0),
        })
    }
}

// ---------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------

/// The remotes file beside fleet.toml, and the stats file under the
/// state dir.
pub(crate) struct Store {
    remotes: PathBuf,
    stats: PathBuf,
}

impl Store {
    fn default_paths() -> Store {
        let config = Config::file_path();
        let dir = config
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        Store {
            remotes: dir.join("remotes.json"),
            stats: Config::state_dir().join("remote-stats.json"),
        }
    }

    fn load(&self) -> Result<Vec<Remote>, String> {
        let Some(v) = read_json(&self.remotes)? else {
            return Ok(Vec::new());
        };
        let list = v
            .get("remotes")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{}: no `remotes` list", self.remotes.display()))?;
        list.iter()
            .map(|r| {
                Remote::from_json(r).ok_or_else(|| {
                    format!(
                        "{}: an entry lacks alias or endpoint",
                        self.remotes.display()
                    )
                })
            })
            .collect()
    }

    fn save(&self, remotes: &[Remote]) -> Result<(), String> {
        let doc = json!({
            "version": 1,
            "remotes": remotes.iter().map(Remote::to_json).collect::<Vec<_>>(),
        });
        write_private(&self.remotes, &doc)
    }

    fn load_stats(&self) -> Result<BTreeMap<String, Stats>, String> {
        let Some(v) = read_json(&self.stats)? else {
            return Ok(BTreeMap::new());
        };
        Ok(v.get("remotes")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(alias, s)| (alias.clone(), Stats::from_json(s)))
                    .collect()
            })
            .unwrap_or_default())
    }

    fn save_stats(&self, stats: &BTreeMap<String, Stats>) -> Result<(), String> {
        let remotes: Map<String, Value> = stats
            .iter()
            .map(|(alias, s)| (alias.clone(), s.to_json()))
            .collect();
        write_private(&self.stats, &json!({"version": 1, "remotes": remotes}))
    }
}

fn read_json(path: &Path) -> Result<Option<Value>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Write a file owner-only (0600), atomically: a sibling temp file
/// renamed over the target.
fn write_private(path: &Path, doc: &Value) -> Result<(), String> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("remotes"),
        std::process::id()
    ));
    let text = serde_json::to_string_pretty(doc).map_err(|e| e.to_string())? + "\n";
    let result = (|| {
        let mut f = open_private(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| format!("{}: {e}", path.display()))
}

fn open_private(path: &Path) -> std::io::Result<fs::File> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

fn now_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------
// Stats
// ---------------------------------------------------------------------

/// Per-remote call counters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Stats {
    calls: u64,
    ok: u64,
    failed: u64,
    unreachable: u64,
    cancelled: u64,
    last_seen: Option<u64>,
    last_outcome: Option<String>,
    last_latency_ms: Option<u64>,
    total_latency_ms: u64,
}

impl Stats {
    fn from_json(v: &Value) -> Stats {
        let n = |k: &str| v.get(k).and_then(Value::as_u64);
        Stats {
            calls: n("calls").unwrap_or(0),
            ok: n("ok").unwrap_or(0),
            failed: n("failed").unwrap_or(0),
            unreachable: n("unreachable").unwrap_or(0),
            cancelled: n("cancelled").unwrap_or(0),
            last_seen: n("last_seen"),
            last_outcome: v
                .get("last_outcome")
                .and_then(Value::as_str)
                .map(str::to_string),
            last_latency_ms: n("last_latency_ms"),
            total_latency_ms: n("total_latency_ms").unwrap_or(0),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "calls": self.calls,
            "ok": self.ok,
            "failed": self.failed,
            "unreachable": self.unreachable,
            "cancelled": self.cancelled,
            "last_seen": self.last_seen,
            "last_outcome": self.last_outcome,
            "last_latency_ms": self.last_latency_ms,
            "total_latency_ms": self.total_latency_ms,
            "mean_latency_ms": self.total_latency_ms.checked_div(self.calls),
        })
    }

    fn record(&mut self, result: &DialResult, at: u64) {
        self.calls += 1;
        match result.outcome {
            Outcome::Ok => self.ok += 1,
            Outcome::Failed => self.failed += 1,
            Outcome::Unreachable => self.unreachable += 1,
            Outcome::Cancelled => self.cancelled += 1,
        }
        // "Last seen" is the last time the peer answered at all.
        if matches!(result.outcome, Outcome::Ok | Outcome::Failed) {
            self.last_seen = Some(at);
        }
        self.last_outcome = Some(result.outcome.as_str().into());
        self.last_latency_ms = Some(result.latency_ms);
        self.total_latency_ms += result.latency_ms;
    }
}

// ---------------------------------------------------------------------
// The dial primitive (`fleet --on` runs through it)
// ---------------------------------------------------------------------

/// A target's outcome, in the D4 vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Ok,
    /// The remote answered with a failure.
    Failed,
    /// It never answered.
    Unreachable,
    /// Another target settled the run first (`any`, `first`).
    Cancelled,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::Unreachable => "unreachable",
            Outcome::Cancelled => "cancelled",
        }
    }
}

/// One dial's result. `detail` never holds a secret value.
#[derive(Debug, Clone)]
pub(crate) struct DialResult {
    pub outcome: Outcome,
    pub exit: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub detail: String,
    pub latency_ms: u64,
}

impl DialResult {
    fn without_dial(outcome: Outcome, detail: String) -> DialResult {
        DialResult {
            outcome,
            exit: None,
            stdout: String::new(),
            stderr: String::new(),
            detail,
            latency_ms: 0,
        }
    }

    /// The process exit this result contributes to a fan-out's code.
    fn code(&self) -> i32 {
        match self.outcome {
            Outcome::Ok => 0,
            Outcome::Failed => self.exit.filter(|&c| c != 0).unwrap_or(1),
            Outcome::Unreachable => 69,
            Outcome::Cancelled => 1,
        }
    }
}

/// Resolves an auth route to its value when a connection opens.
pub(crate) type Resolve<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// How a dial reaches a remote.
pub(crate) struct Dialer<'a> {
    pub ssh_program: PathBuf,
    pub resolve: Resolve<'a>,
    pub connect_timeout_s: u64,
    /// Where each dial makes its private scratch directory.
    pub scratch_root: PathBuf,
}

/// A dial's private directory (0700) for the pinned known_hosts file
/// and the resolved key; removed when the dial ends, whatever happened.
struct Scratch(PathBuf);

impl Scratch {
    fn new(root: &Path) -> std::io::Result<Scratch> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir = root.join(format!(
            "fleet-remote-{}-{nanos}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let mut b = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        b.create(&dir)?;
        Ok(Scratch(dir))
    }

    fn write(&self, name: &str, text: &str) -> std::io::Result<PathBuf> {
        let path = self.0.join(name);
        let mut f = open_private(&path)?;
        f.write_all(text.as_bytes())?;
        Ok(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The line the remote shell runs: the caller's context prefix, then
/// remote fleet with the same argv.
fn remote_line(ctx_prefix: &str, argv: &[String]) -> String {
    let mut line = format!("{ctx_prefix}fleet");
    for a in argv {
        line.push(' ');
        line.push_str(&shell_quote(a));
    }
    line
}

/// Everything one dial needs, with the auth route already resolved.
/// It owns no secret source, so it can run on another thread; the
/// resolved key lives only here and in the dial's scratch file.
pub(crate) struct Prepared {
    ssh_program: PathBuf,
    connect_timeout_s: u64,
    scratch_root: PathBuf,
    user: Option<String>,
    host: String,
    port: Option<u16>,
    identity: String,
    key: Option<String>,
}

impl Dialer<'_> {
    /// Check a remote and resolve its auth route, on the calling
    /// thread, as its connection is about to open. A remote that cannot
    /// be dialled comes back as its final result.
    pub(crate) fn prepare(&self, remote: &Remote) -> Result<Prepared, DialResult> {
        let endpoint = Endpoint::parse(&remote.endpoint)
            .map_err(|why| DialResult::without_dial(Outcome::Failed, why))?;
        let Endpoint::Ssh { user, host, port } = endpoint else {
            return Err(DialResult::without_dial(
                Outcome::Unreachable,
                format!(
                    "{} endpoints are recorded but not dialled until pass 2's identity code lands",
                    endpoint.kind()
                ),
            ));
        };
        let Some(identity) = remote.identity.clone() else {
            return Err(DialResult::without_dial(
                Outcome::Unreachable,
                "no expected identity is pinned, and a dial never trusts a key on first use".into(),
            ));
        };
        let ssh = Endpoint::Ssh {
            user: None,
            host: host.clone(),
            port,
        };
        check_identity(&ssh, &identity)
            .map_err(|why| DialResult::without_dial(Outcome::Failed, why))?;
        // The auth route resolves now, per connection, before any dial.
        let key = match remote.auth.as_deref() {
            None => None,
            Some(route) => Some((self.resolve)(route).map_err(|why| {
                DialResult::without_dial(
                    Outcome::Failed,
                    format!("auth route `{route}` did not resolve: {why}"),
                )
            })?),
        };
        Ok(Prepared {
            ssh_program: self.ssh_program.clone(),
            connect_timeout_s: self.connect_timeout_s,
            scratch_root: self.scratch_root.clone(),
            user,
            host,
            port,
            identity,
            key,
        })
    }

    /// Run `fleet <argv>` on one remote, once. There is no retry and no
    /// fallback route: a host key that does not match the pin ends the
    /// target as `unreachable` after a single ssh attempt.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn dial(&self, remote: &Remote, ctx_prefix: &str, argv: &[String]) -> DialResult {
        match self.prepare(remote) {
            Ok(p) => p.run(ctx_prefix, argv, None),
            Err(r) => r,
        }
    }
}

impl Prepared {
    /// Dial once. When `cancel` is set before or during the dial, the
    /// ssh process is stopped and the result is `cancelled`.
    pub(crate) fn run(
        self,
        ctx_prefix: &str,
        argv: &[String],
        cancel: Option<&AtomicBool>,
    ) -> DialResult {
        let cancelled = || cancel.is_some_and(|c| c.load(Ordering::SeqCst));
        let cancelled_result = || {
            DialResult::without_dial(Outcome::Cancelled, "another target settled the run".into())
        };
        if cancelled() {
            return cancelled_result();
        }
        let scratch = match Scratch::new(&self.scratch_root) {
            Ok(s) => s,
            Err(e) => {
                return DialResult::without_dial(Outcome::Failed, format!("scratch dir: {e}"));
            }
        };
        let known_hosts = match scratch.write(
            "known_hosts",
            &format!("{HOST_KEY_ALIAS} {}\n", self.identity),
        ) {
            Ok(p) => p,
            Err(e) => {
                return DialResult::without_dial(Outcome::Failed, format!("known_hosts: {e}"));
            }
        };
        let key_path = match self.key {
            None => None,
            Some(mut k) => {
                if !k.ends_with('\n') {
                    k.push('\n');
                }
                match scratch.write("key", &k) {
                    Ok(p) => Some(p),
                    Err(e) => {
                        return DialResult::without_dial(Outcome::Failed, format!("key file: {e}"));
                    }
                }
            }
        };

        let mut cmd = Command::new(&self.ssh_program);
        for opt in [
            "BatchMode=yes".to_string(),
            "StrictHostKeyChecking=yes".to_string(),
            format!("UserKnownHostsFile={}", known_hosts.display()),
            "GlobalKnownHostsFile=/dev/null".to_string(),
            format!("HostKeyAlias={HOST_KEY_ALIAS}"),
            "CheckHostIP=no".to_string(),
            "UpdateHostKeys=no".to_string(),
            format!("ConnectTimeout={}", self.connect_timeout_s.clamp(1, 60)),
            "ControlMaster=no".to_string(),
            "ControlPath=none".to_string(),
            "LogLevel=ERROR".to_string(),
        ] {
            cmd.arg("-o").arg(opt);
        }
        if let Some(p) = self.port {
            cmd.arg("-p").arg(p.to_string());
        }
        if let Some(u) = &self.user {
            cmd.arg("-l").arg(u);
        }
        if let Some(k) = &key_path {
            cmd.arg("-i").arg(k).arg("-o").arg("IdentitiesOnly=yes");
        }
        cmd.arg("--")
            .arg(&self.host)
            .arg(remote_line(ctx_prefix, argv))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let started = Instant::now();
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return DialResult::without_dial(
                    Outcome::Unreachable,
                    format!("{} could not start: {e}", self.ssh_program.display()),
                );
            }
        };
        let drain = |pipe: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(mut p) = pipe {
                    let _ = p.read_to_end(&mut buf);
                }
                String::from_utf8_lossy(&buf).into_owned()
            })
        };
        let out = drain(
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let err = drain(
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) if cancelled() => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        let latency_ms = started.elapsed().as_millis() as u64;
        let stdout = out.join().unwrap_or_default();
        let stderr = err.join().unwrap_or_default();
        drop(scratch);
        let Some(status) = status else {
            let mut r = cancelled_result();
            r.latency_ms = latency_ms;
            return r;
        };
        let exit = status.code();
        let (outcome, detail) = match exit {
            Some(0) => (Outcome::Ok, String::new()),
            Some(255) | None => {
                let mismatch = stderr.contains("Host key verification failed")
                    || stderr.contains("REMOTE HOST IDENTIFICATION HAS CHANGED");
                let why = if mismatch {
                    "identity mismatch: the host key is not the pinned one".to_string()
                } else {
                    format!("ssh could not connect: {}", stderr.trim())
                };
                (Outcome::Unreachable, why)
            }
            Some(n) => (Outcome::Failed, format!("remote fleet exited {n}")),
        };
        DialResult {
            outcome,
            exit,
            stdout,
            stderr,
            detail,
            latency_ms,
        }
    }
}

/// The receipt for one dial: what ran where and how it ended. It names
/// the auth route and never its value.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn receipt(remote: &Remote, result: &DialResult) -> Value {
    json!({
        "alias": remote.alias,
        "endpoint": remote.endpoint,
        "auth": remote.auth,
        "outcome": result.outcome.as_str(),
        "exit": result.exit,
        "latency_ms": result.latency_ms,
        "detail": result.detail,
    })
}

/// Add one dial's result to the stats file.
fn record(store: &Store, alias: &str, result: &DialResult) -> Result<(), String> {
    let mut all = store.load_stats()?;
    all.entry(alias.to_string())
        .or_default()
        .record(result, now_s());
    store.save_stats(&all)
}

/// The dialer `--on` uses: the system ssh and fleet's default secret
/// chain.
pub(crate) fn with_default_dialer<T>(config: &Config, f: impl FnOnce(&Dialer) -> T) -> T {
    let resolver = fleet_secrets::Resolver::default_chain(config);
    let resolve = |route: &str| {
        resolver
            .resolve(route)
            .map(|v| v.expose().to_string())
            .map_err(|e| e.to_string())
    };
    let dialer = Dialer {
        ssh_program: PathBuf::from("ssh"),
        resolve: &resolve,
        connect_timeout_s: 10,
        scratch_root: std::env::temp_dir(),
    };
    f(&dialer)
}

// ---------------------------------------------------------------------
// Fan-out: `fleet --on <selector> [--mode M] <subcommand> ...` (D4)
// ---------------------------------------------------------------------

/// The four D4 modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Map,
    Collect,
    Any,
    First,
}

impl Mode {
    fn parse(text: &str) -> Result<Mode, String> {
        match text {
            "map" => Ok(Mode::Map),
            "collect" => Ok(Mode::Collect),
            "any" | "some" => Ok(Mode::Any),
            "first" => Ok(Mode::First),
            other => Err(format!(
                "--mode `{other}` is not map, collect, any (some) or first"
            )),
        }
    }
}

/// `--only ok` keeps ok lines; `--only failed` keeps every other line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Only {
    Ok,
    Failed,
}

impl Only {
    fn keeps(self, outcome: Outcome) -> bool {
        match self {
            Only::Ok => outcome == Outcome::Ok,
            Only::Failed => outcome != Outcome::Ok,
        }
    }
}

/// A parsed `fleet --on ...` invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FanOut {
    selector: String,
    mode: Mode,
    only: Option<Only>,
    tee: Option<PathBuf>,
    select: Option<String>,
    argv: Vec<String>,
}

/// Why a `--on` line was refused before any dial.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FanOutError {
    /// A usage error (exit 2).
    Usage(String),
}

/// D4's projection: a jq filter (jaq) applied to each result line's
/// `data` before it prints. One output replaces `data`; none gives
/// `null`; several give an array of them. A filter that errors on a line
/// marks that line `failed` with the error and the run goes on.
pub(crate) struct Projection {
    filter: jaq_core::compile::Filter<jaq_core::Native<jaq_core::data::JustLut<jaq_json::Val>>>,
}

impl Projection {
    /// Parse and compile `expr`, once, before any dial.
    pub(crate) fn compile(expr: &str) -> Result<Projection, String> {
        use jaq_core::load::{Arena, File, Loader};
        let defs = jaq_core::defs()
            .chain(jaq_std::defs())
            .chain(jaq_json::defs());
        let funs = jaq_core::funs()
            .chain(jaq_std::funs())
            .chain(jaq_json::funs());
        let loader = Loader::new(defs);
        let arena = Arena::default();
        let program = File {
            code: expr,
            path: (),
        };
        let modules = loader
            .load(&arena, program)
            .map_err(|_| format!("--select `{expr}` does not parse as a jq filter"))?;
        let filter = jaq_core::Compiler::default()
            .with_funs(funs)
            .compile(modules)
            .map_err(|_| {
                format!("--select `{expr}` names a filter or variable that is not defined")
            })?;
        Ok(Projection { filter })
    }

    /// Run the filter over `data`.
    pub(crate) fn apply(&self, data: &Value) -> Result<Value, String> {
        use jaq_core::{Ctx, Vars, data::JustLut, unwrap_valr};
        use jaq_json::Val;
        let input = jaq_json::read::parse_single(data.to_string().as_bytes())
            .map_err(|e| format!("select: input: {e}"))?;
        let ctx = Ctx::<JustLut<Val>>::new(&self.filter.lut, Vars::new([]));
        let mut outs = Vec::new();
        for out in self.filter.id.run((ctx, input)).map(unwrap_valr) {
            let v = out.map_err(|e| format!("select: {e}"))?;
            let text = v.to_string();
            outs.push(serde_json::from_str(&text).unwrap_or(Value::String(text)));
        }
        Ok(match outs.len() {
            0 => Value::Null,
            1 => outs.pop().expect("one output"),
            _ => Value::Array(outs),
        })
    }
}

const FAN_OUT_FLAGS: &[&str] = &["--on", "--mode", "--only", "--tee", "--select"];

fn split_flag(token: &str) -> Option<(&str, Option<&str>)> {
    let (flag, inline) = match token.split_once('=') {
        Some((f, v)) => (f, Some(v)),
        None => (token, None),
    };
    FAN_OUT_FLAGS.contains(&flag).then_some((flag, inline))
}

/// Parse `--on SEL [--mode M] [--only ok|failed] [--tee FILE]
/// <subcommand> ...`. The fan-out flags lead the subcommand; as in
/// `fleet --on all kv get <key> --only failed`, they may also close the
/// line. A `--` ends them: everything after it is the subcommand's,
/// unchanged.
pub(crate) fn parse_fan_out(args: &[String]) -> Result<FanOut, FanOutError> {
    let mut fo = FanOut {
        selector: String::new(),
        mode: Mode::Map,
        only: None,
        tee: None,
        select: None,
        argv: Vec::new(),
    };
    let usage = |s: String| FanOutError::Usage(s);
    let apply = |fo: &mut FanOut, flag: &str, value: &str| -> Result<(), FanOutError> {
        match flag {
            "--on" => fo.selector = value.to_string(),
            "--mode" => fo.mode = Mode::parse(value).map_err(usage)?,
            "--only" => {
                fo.only = Some(match value {
                    "ok" => Only::Ok,
                    "failed" => Only::Failed,
                    other => return Err(usage(format!("--only `{other}` is not ok or failed"))),
                })
            }
            "--tee" => fo.tee = Some(PathBuf::from(value)),
            _ => fo.select = Some(value.to_string()),
        }
        Ok(())
    };
    let mut i = 0;
    let mut verbatim = false;
    while i < args.len() {
        if args[i] == "--" {
            verbatim = true;
            i += 1;
            break;
        }
        let Some((flag, inline)) = split_flag(&args[i]) else {
            break;
        };
        let value = match inline {
            Some(v) => v.to_string(),
            None => {
                i += 1;
                args.get(i)
                    .cloned()
                    .ok_or_else(|| usage(format!("{flag} needs a value")))?
            }
        };
        apply(&mut fo, flag, &value)?;
        i += 1;
    }
    let mut rest: Vec<String> = args[i..].to_vec();
    if !verbatim {
        // Trailing fan-out flags, as in Drew's `... --only failed`.
        loop {
            let n = rest.len();
            if n >= 3
                && let Some((flag, None)) = split_flag(&rest[n - 2])
            {
                let value = rest[n - 1].clone();
                apply(&mut fo, flag, &value)?;
                rest.truncate(n - 2);
            } else if n >= 2
                && let Some((flag, Some(value))) = split_flag(&rest[n - 1])
            {
                let value = value.to_string();
                apply(&mut fo, flag, &value)?;
                rest.truncate(n - 1);
            } else {
                break;
            }
        }
    }
    if fo.selector.is_empty() {
        return Err(usage(
            "--on needs a selector: an alias, a comma list, a glob, or all".into(),
        ));
    }
    if rest.is_empty() {
        return Err(usage(
            "--on needs a subcommand to run on the remotes".into(),
        ));
    }
    fo.argv = rest;
    Ok(fo)
}

fn glob_match(pattern: &[u8], text: &[u8]) -> bool {
    match (pattern.first(), text.first()) {
        (None, None) => true,
        (Some(b'*'), _) => {
            glob_match(&pattern[1..], text) || (!text.is_empty() && glob_match(pattern, &text[1..]))
        }
        (Some(b'?'), Some(_)) => glob_match(&pattern[1..], &text[1..]),
        (Some(p), Some(t)) if p == t => glob_match(&pattern[1..], &text[1..]),
        _ => false,
    }
}

/// The remotes a selector names, in the order it names them, each once.
fn select(remotes: &[Remote], selector: &str) -> Result<Vec<Remote>, String> {
    let mut picked: Vec<Remote> = Vec::new();
    let mut push = |r: &Remote| {
        if !picked.iter().any(|p| p.alias == r.alias) {
            picked.push(r.clone());
        }
    };
    for part in selector.split(',').map(str::trim) {
        if part.is_empty() {
            return Err(format!("selector `{selector}` has an empty part"));
        }
        if part == "all" {
            if remotes.is_empty() {
                return Err("`all` names no remotes: none are recorded".into());
            }
            remotes.iter().for_each(&mut push);
        } else if part.contains(['*', '?']) {
            let hits: Vec<&Remote> = remotes
                .iter()
                .filter(|r| glob_match(part.as_bytes(), r.alias.as_bytes()))
                .collect();
            if hits.is_empty() {
                return Err(format!("`{part}` matches no remote"));
            }
            hits.into_iter().for_each(&mut push);
        } else {
            let r = remotes
                .iter()
                .find(|r| r.alias == part)
                .ok_or_else(|| format!("no remote `{part}`"))?;
            push(r);
        }
    }
    Ok(picked)
}

/// One result line: a `fleet.result/v1` envelope with the remote, its
/// path from the caller and its depth. `data` is the remote's stdout,
/// as JSON when it parses and as text otherwise, then put through
/// `--select` when one is given. A projection error turns the line
/// `failed`, with the error as its detail.
fn envelope(remote: &Remote, result: &mut DialResult, projection: Option<&Projection>) -> Value {
    let out = result.stdout.trim();
    let mut data = if out.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(out).unwrap_or_else(|_| Value::String(out.to_string()))
    };
    if let Some(p) = projection {
        match p.apply(&data) {
            Ok(v) => data = v,
            Err(why) => {
                data = Value::Null;
                if result.outcome == Outcome::Ok {
                    result.outcome = Outcome::Failed;
                    result.exit = Some(1);
                }
                result.detail = why;
            }
        }
    }
    json!({
        "schema_version": "fleet.result/v1",
        "remote": remote.alias,
        "path": [remote.alias],
        "depth": 1,
        "outcome": result.outcome.as_str(),
        "exit": result.exit,
        "latency_ms": result.latency_ms,
        "detail": result.detail,
        "data": data,
        "stderr": result.stderr,
    })
}

/// Where result lines go: stdout and, with `--tee`, a file, each line
/// flushed as it arrives.
pub(crate) struct Sink<'a> {
    out: &'a mut dyn Write,
    tee: Option<&'a mut dyn Write>,
}

impl Sink<'_> {
    fn line(&mut self, v: &Value) {
        let text = v.to_string();
        let _ = writeln!(self.out, "{text}");
        let _ = self.out.flush();
        if let Some(t) = self.tee.as_mut() {
            let _ = writeln!(t, "{text}");
            let _ = t.flush();
        }
    }
}

/// Run `fo.argv` on every target at once and settle the run by `fo.mode`
/// (the D4 table). Returns the exit code: 0 when the mode's success
/// condition holds, else the first non-zero code in arrival order.
pub(crate) fn fan_out(
    dialer: &Dialer,
    store: Option<&Store>,
    targets: &[Remote],
    fo: &FanOut,
    ctx_prefix: &str,
    sink: &mut Sink,
) -> i32 {
    let projection = match fo.select.as_deref().map(Projection::compile) {
        None => None,
        Some(Ok(p)) => Some(p),
        Some(Err(why)) => {
            eprintln!("fleet --on: {why}");
            return 2;
        }
    };
    let cancel = AtomicBool::new(false);
    // Auth routes resolve here, on this thread, per connection.
    let prepared: Vec<Result<Prepared, DialResult>> =
        targets.iter().map(|r| dialer.prepare(r)).collect();
    let (tx, rx) = mpsc::channel::<(usize, DialResult)>();
    let mut first_code: Option<i32> = None;
    let mut collected: Vec<Value> = Vec::new();
    let mut held: Vec<Value> = Vec::new();
    let mut winner = false;
    std::thread::scope(|s| {
        for (i, p) in prepared.into_iter().enumerate() {
            let tx = tx.clone();
            let cancel = &cancel;
            let argv = &fo.argv;
            s.spawn(move || {
                let r = match p {
                    Ok(p) => p.run(ctx_prefix, argv, Some(cancel)),
                    Err(r) => r,
                };
                let _ = tx.send((i, r));
            });
        }
        drop(tx);
        for (i, mut r) in rx {
            let remote = &targets[i];
            if let Some(st) = store {
                let _ = record(st, &remote.alias, &r);
            }
            let line = envelope(remote, &mut r, projection.as_ref());
            let kept = fo.only.is_none_or(|o| o.keeps(r.outcome));
            let failure = matches!(r.outcome, Outcome::Failed | Outcome::Unreachable);
            match fo.mode {
                Mode::Map | Mode::First | Mode::Collect => {
                    if r.outcome != Outcome::Ok && first_code.is_none() {
                        first_code = Some(r.code());
                    }
                    if failure && fo.mode == Mode::First {
                        cancel.store(true, Ordering::SeqCst);
                    }
                    if kept {
                        if fo.mode == Mode::Collect {
                            collected.push(line);
                        } else {
                            sink.line(&line);
                        }
                    }
                }
                Mode::Any => {
                    if winner {
                        continue;
                    }
                    if r.outcome == Outcome::Ok {
                        winner = true;
                        cancel.store(true, Ordering::SeqCst);
                        if kept {
                            sink.line(&line);
                        }
                    } else {
                        if first_code.is_none() {
                            first_code = Some(r.code());
                        }
                        if kept {
                            held.push(line);
                        }
                    }
                }
            }
        }
    });
    match fo.mode {
        Mode::Collect => sink.line(&Value::Array(collected)),
        Mode::Any if !winner => held.iter().for_each(|l| sink.line(l)),
        _ => {}
    }
    match fo.mode {
        Mode::Any if winner => 0,
        _ => first_code.unwrap_or(0),
    }
}

/// `fleet --on ...`: parse, select, dial every target, print NDJSON.
pub fn run_on(config: &Config, args: &[String]) -> i32 {
    let fo = match parse_fan_out(args) {
        Ok(fo) => fo,
        Err(FanOutError::Usage(why)) => {
            eprintln!("fleet --on: {why}");
            return 2;
        }
    };
    let store = Store::default_paths();
    let targets = match store.load().and_then(|all| select(&all, &fo.selector)) {
        Ok(t) => t,
        Err(why) => {
            eprintln!("fleet --on: {why}");
            return 2;
        }
    };
    let mut tee_file = match &fo.tee {
        None => None,
        Some(p) => match fs::File::create(p) {
            Ok(f) => Some(f),
            Err(e) => {
                eprintln!("fleet --on: --tee {}: {e}", p.display());
                return 1;
            }
        },
    };
    let ctx_prefix = fleet_config::ctx::Ctx::from_env().shell_prefix();
    let stdout = std::io::stdout();
    let mut lock = stdout.lock();
    let mut sink = Sink {
        out: &mut lock,
        tee: tee_file.as_mut().map(|f| f as &mut dyn Write),
    };
    with_default_dialer(config, |d| {
        fan_out(d, Some(&store), &targets, &fo, &ctx_prefix, &mut sink)
    })
}

// ---------------------------------------------------------------------
// The verbs
// ---------------------------------------------------------------------

struct AddArgs {
    alias: String,
    endpoint: String,
    identity: Option<String>,
    auth: Option<String>,
    promotable: bool,
    replace: bool,
}

fn parse_add(args: &[String]) -> Result<AddArgs, String> {
    let mut positional = Vec::new();
    let mut identity = None;
    let mut auth = None;
    let mut promotable = false;
    let mut replace = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |flag: &str, inline: Option<&str>| -> Result<String, String> {
            match inline {
                Some(v) => Ok(v.to_string()),
                None => it
                    .next()
                    .cloned()
                    .ok_or_else(|| format!("{flag} needs a value")),
            }
        };
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v)),
            _ => (a.as_str(), None),
        };
        match flag {
            "--identity" => identity = Some(value("--identity", inline)?),
            "--auth" => auth = Some(value("--auth", inline)?),
            "--promotable" if inline.is_none() => promotable = true,
            "--replace" if inline.is_none() => replace = true,
            f if f.starts_with('-') => return Err(format!("unknown flag `{a}`")),
            _ => positional.push(a.clone()),
        }
    }
    let [alias, endpoint] = positional.as_slice() else {
        return Err("add takes <alias> <endpoint>".into());
    };
    Ok(AddArgs {
        alias: alias.clone(),
        endpoint: endpoint.clone(),
        identity,
        auth,
        promotable,
        replace,
    })
}

fn add(store: &Store, args: &[String]) -> Result<String, String> {
    let a = parse_add(args)?;
    if !valid_alias(&a.alias) {
        return Err(format!(
            "alias `{}` must match [A-Za-z_][A-Za-z0-9_-]*",
            a.alias
        ));
    }
    let endpoint = Endpoint::parse(&a.endpoint)?;
    if let Some(id) = &a.identity {
        check_identity(&endpoint, id)?;
    } else if matches!(endpoint, Endpoint::Ssh { .. }) {
        return Err(
            "an ssh remote needs --identity \"<keytype> <base64>\": a dial never trusts a host key on first use"
                .into(),
        );
    }
    if let Some(route) = &a.auth {
        fleet_secrets::validate_name(route)
            .map_err(|_| format!("--auth `{route}` is not a fleet secret route name"))?;
    }
    let mut remotes = store.load()?;
    let existing = remotes.iter().position(|r| r.alias == a.alias);
    if existing.is_some() && !a.replace {
        return Err(format!(
            "remote `{}` already exists; pass --replace to change it",
            a.alias
        ));
    }
    let remote = Remote {
        alias: a.alias.clone(),
        endpoint: a.endpoint,
        auth: a.auth,
        identity: a.identity,
        promotable: a.promotable,
        added_at: now_s(),
    };
    let verb = match existing {
        Some(i) => {
            remotes[i] = remote;
            "replaced"
        }
        None => {
            remotes.push(remote);
            "added"
        }
    };
    store.save(&remotes)?;
    Ok(format!("{verb} remote {}", a.alias))
}

fn remove(store: &Store, args: &[String]) -> Result<String, String> {
    let [alias] = args else {
        return Err("remove takes <alias>".into());
    };
    let mut remotes = store.load()?;
    let before = remotes.len();
    remotes.retain(|r| &r.alias != alias);
    if remotes.len() == before {
        return Err(format!("no remote `{alias}`"));
    }
    store.save(&remotes)?;
    let mut stats = store.load_stats()?;
    if stats.remove(alias).is_some() {
        store.save_stats(&stats)?;
    }
    Ok(format!("removed remote {alias}"))
}

fn split_json(args: &[String]) -> (bool, Vec<&String>) {
    let json = args.iter().any(|a| a == "--json");
    (json, args.iter().filter(|a| *a != "--json").collect())
}

fn list(store: &Store, args: &[String]) -> Result<String, String> {
    let (json, rest) = split_json(args);
    if let Some(extra) = rest.first() {
        return Err(format!("list takes no argument `{extra}`"));
    }
    let remotes = store.load()?;
    if json {
        return Ok(Value::Array(remotes.iter().map(Remote::to_json).collect()).to_string());
    }
    if remotes.is_empty() {
        return Ok("no remotes".into());
    }
    let width = remotes.iter().map(|r| r.alias.len()).max().unwrap_or(0);
    Ok(remotes
        .iter()
        .map(|r| {
            format!(
                "{:width$}  {}  auth={}  identity={}{}",
                r.alias,
                r.endpoint,
                r.auth.as_deref().unwrap_or("none"),
                if r.identity.is_some() {
                    "pinned"
                } else {
                    "none"
                },
                if r.promotable { "  promotable" } else { "" },
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn show(store: &Store, args: &[String]) -> Result<String, String> {
    let (json, rest) = split_json(args);
    let [alias] = rest.as_slice() else {
        return Err("show takes <alias>".into());
    };
    let remotes = store.load()?;
    let r = remotes
        .iter()
        .find(|r| &&r.alias == alias)
        .ok_or_else(|| format!("no remote `{alias}`"))?;
    let stats = store.load_stats()?.remove(*alias).unwrap_or_default();
    let kind = Endpoint::parse(&r.endpoint)
        .map(|e| e.kind())
        .unwrap_or("invalid");
    if json {
        let mut v = r.to_json();
        v["kind"] = json!(kind);
        v["stats"] = stats.to_json();
        return Ok(v.to_string());
    }
    Ok(format!(
        "alias:      {}\nendpoint:   {} ({kind})\nauth:       {}\nidentity:   {}\npromotable: {}\nadded_at:   {}\ncalls:      {} ({} ok, {} failed, {} unreachable)",
        r.alias,
        r.endpoint,
        r.auth.as_deref().unwrap_or("none"),
        r.identity.as_deref().unwrap_or("none"),
        r.promotable,
        r.added_at,
        stats.calls,
        stats.ok,
        stats.failed,
        stats.unreachable,
    ))
}

fn stats(store: &Store, args: &[String]) -> Result<String, String> {
    let (json, rest) = split_json(args);
    let remotes = store.load()?;
    let all = store.load_stats()?;
    let aliases: Vec<String> = match rest.as_slice() {
        [] => remotes.iter().map(|r| r.alias.clone()).collect(),
        [alias] => {
            if !remotes.iter().any(|r| &&r.alias == alias) {
                return Err(format!("no remote `{alias}`"));
            }
            vec![(*alias).clone()]
        }
        _ => return Err("stats takes at most one <alias>".into()),
    };
    let rows: Vec<(String, Stats)> = aliases
        .into_iter()
        .map(|a| {
            let s = all.get(&a).cloned().unwrap_or_default();
            (a, s)
        })
        .collect();
    if json {
        let m: Map<String, Value> = rows.iter().map(|(a, s)| (a.clone(), s.to_json())).collect();
        return Ok(Value::Object(m).to_string());
    }
    if rows.is_empty() {
        return Ok("no remotes".into());
    }
    Ok(rows
        .iter()
        .map(|(a, s)| {
            format!(
                "{a}: {} calls, {} ok, {} failed, {} unreachable, last seen {}, last latency {}",
                s.calls,
                s.ok,
                s.failed,
                s.unreachable,
                s.last_seen.map_or("never".into(), |t| t.to_string()),
                s.last_latency_ms
                    .map_or("none".into(), |ms| format!("{ms} ms")),
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

fn run_in(store: &Store, args: &[String]) -> i32 {
    let Some((verb, rest)) = args.split_first() else {
        println!("{USAGE}");
        return 0;
    };
    let result = match verb.as_str() {
        "-h" | "--help" | "help" => {
            println!("{USAGE}");
            return 0;
        }
        "add" => add(store, rest),
        "remove" | "rm" => remove(store, rest),
        "list" | "ls" => list(store, rest),
        "show" => show(store, rest),
        "stats" => stats(store, rest),
        other => {
            eprintln!("fleet remote: unknown verb `{other}`\n\n{USAGE}");
            return 2;
        }
    };
    match result {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(why) => {
            eprintln!("fleet remote {verb}: {why}");
            1
        }
    }
}

pub fn run(_config: &Config, args: &[String]) -> i32 {
    run_in(&Store::default_paths(), args)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST_KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
    const SECRET: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\nc2VjcmV0LXZhbHVlLW5ldmVyLXdyaXR0ZW4=\n-----END OPENSSH PRIVATE KEY-----";

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "fleet-remote-test-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn store(dir: &Path) -> Store {
        Store {
            remotes: dir.join("config/remotes.json"),
            stats: dir.join("state/remote-stats.json"),
        }
    }

    fn args(xs: &[&str]) -> Vec<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }

    /// A stand-in ssh: logs each invocation's arguments, copies the
    /// known_hosts and key files it was given, and behaves as $MODE
    /// says (mismatch: the host key verification failure ssh prints;
    /// ok: prints "remote ran"; exit3: the remote command exits 3).
    fn fake_ssh(dir: &Path, mode: &str) -> PathBuf {
        let path = dir.join("ssh");
        let script = format!(
            r#"#!/bin/sh
log={log}
echo "call $*" >> "$log"
prev=""
for a in "$@"; do
  case "$prev" in
    -o) case "$a" in UserKnownHostsFile=*) cp "${{a#UserKnownHostsFile=}}" {dir}/seen_known_hosts ;; esac ;;
    -i) cp "$a" {dir}/seen_key; echo "keyfile $a" >> "$log" ;;
  esac
  prev="$a"
done
case {mode} in
  mismatch) echo "Host key verification failed." >&2; exit 255 ;;
  ok) echo "remote ran"; exit 0 ;;
  exit3) exit 3 ;;
esac
"#,
            log = dir.join("calls.log").display(),
            dir = dir.display(),
        );
        fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    fn calls(dir: &Path) -> Vec<String> {
        fs::read_to_string(dir.join("calls.log"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("call "))
            .map(str::to_string)
            .collect()
    }

    fn remote(auth: Option<&str>) -> Remote {
        Remote {
            alias: "box".into(),
            endpoint: "ssh://drew@box.example:2222".into(),
            auth: auth.map(str::to_string),
            identity: Some(HOST_KEY.into()),
            promotable: false,
            added_at: 1,
        }
    }

    // The fixture route uses the dot form: a fleet secret route name
    // is one path segment (`fleet_secrets::validate_name`, #5469), so
    // a `/` spelling is refused by `add` — the namespace separator
    // in secret names is `.` (`fleet_secrets::Scope::SEPARATOR`).
    fn resolve_secret(route: &str) -> Result<String, String> {
        if route == "remotes.box-key" {
            Ok(SECRET.to_string())
        } else {
            Err(format!("secret `{route}` not found"))
        }
    }

    #[test]
    fn remote_identity_mismatch_fails_closed() {
        let dir = tmpdir("mismatch");
        let scratch = dir.join("scratch");
        fs::create_dir_all(&scratch).unwrap();
        let dialer = Dialer {
            ssh_program: fake_ssh(&dir, "mismatch"),
            resolve: &resolve_secret,
            connect_timeout_s: 5,
            scratch_root: scratch.clone(),
        };
        let r = dialer.dial(
            &remote(Some("remotes.box-key")),
            "",
            &args(&["kv", "get", "k"]),
        );
        assert_eq!(r.outcome, Outcome::Unreachable, "{r:?}");
        assert!(r.detail.contains("identity mismatch"), "{}", r.detail);
        // Exactly one dial: no retry, no fallback route.
        assert_eq!(calls(&dir).len(), 1, "{:?}", calls(&dir));
        // The dial pinned the expected key, strictly, under the alias.
        let line = &calls(&dir)[0];
        assert!(line.contains("StrictHostKeyChecking=yes"), "{line}");
        assert!(line.contains("BatchMode=yes"), "{line}");
        assert!(line.contains("GlobalKnownHostsFile=/dev/null"), "{line}");
        assert!(
            line.contains(&format!("HostKeyAlias={HOST_KEY_ALIAS}")),
            "{line}"
        );
        assert!(
            line.contains("-p 2222") && line.contains("-l drew"),
            "{line}"
        );
        assert!(line.contains("-- box.example"), "{line}");
        assert!(line.contains("fleet 'kv' 'get' 'k'"), "{line}");
        let pinned = fs::read_to_string(dir.join("seen_known_hosts")).unwrap();
        assert_eq!(pinned, format!("{HOST_KEY_ALIAS} {HOST_KEY}\n"));
        // The scratch directory is gone.
        assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remote_file_never_holds_secret_value() {
        let dir = tmpdir("secret");
        let s = store(&dir);
        let out = add(
            &s,
            &args(&[
                "box",
                "ssh://drew@box.example:2222",
                "--identity",
                HOST_KEY,
                "--auth",
                "remotes.box-key",
            ]),
        )
        .unwrap();
        assert_eq!(out, "added remote box");

        let scratch = dir.join("scratch");
        fs::create_dir_all(&scratch).unwrap();
        let dialer = Dialer {
            ssh_program: fake_ssh(&dir, "ok"),
            resolve: &resolve_secret,
            connect_timeout_s: 5,
            scratch_root: scratch.clone(),
        };
        let r = s.load().unwrap().remove(0);
        let result = dialer.dial(&r, "", &args(&["version"]));
        assert_eq!(result.outcome, Outcome::Ok, "{result:?}");
        assert_eq!(result.stdout, "remote ran\n");
        record(&s, "box", &result).unwrap();
        let receipt = receipt(&r, &result).to_string();

        // The key reached ssh through a private file, then was removed.
        assert_eq!(
            fs::read_to_string(dir.join("seen_key")).unwrap(),
            format!("{SECRET}\n")
        );
        assert_eq!(fs::read_dir(&scratch).unwrap().count(), 0);

        let secret_line = "c2VjcmV0LXZhbHVlLW5ldmVyLXdyaXR0ZW4=";
        let remotes_file = fs::read_to_string(&s.remotes).unwrap();
        let stats_file = fs::read_to_string(&s.stats).unwrap();
        for (what, text) in [
            ("remotes file", &remotes_file),
            ("stats file", &stats_file),
            ("receipt", &receipt),
        ] {
            assert!(
                !text.contains(secret_line),
                "{what} holds the secret: {text}"
            );
            assert!(
                !text.contains("PRIVATE KEY"),
                "{what} holds the secret: {text}"
            );
        }
        assert!(remotes_file.contains("remotes.box-key"), "{remotes_file}");
        assert!(receipt.contains("remotes.box-key"), "{receipt}");
        for text in [&list(&s, &[]).unwrap(), &show(&s, &args(&["box"])).unwrap()] {
            assert!(!text.contains(secret_line), "{text}");
            assert!(text.contains("remotes.box-key"), "{text}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&s.remotes).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let st = &s.load_stats().unwrap()["box"];
        assert_eq!((st.calls, st.ok), (1, 1));
        assert!(st.last_seen.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_secret_fails_naming_the_route_without_dialling() {
        let dir = tmpdir("missing");
        let dialer = Dialer {
            ssh_program: fake_ssh(&dir, "ok"),
            resolve: &resolve_secret,
            connect_timeout_s: 5,
            scratch_root: dir.clone(),
        };
        let r = dialer.dial(&remote(Some("remotes/gone")), "", &args(&["version"]));
        assert_eq!(r.outcome, Outcome::Failed);
        assert!(r.detail.contains("remotes/gone"), "{}", r.detail);
        assert!(calls(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_pinned_identity_and_unbuilt_transports_are_unreachable_without_dialling() {
        let dir = tmpdir("nopin");
        let dialer = Dialer {
            ssh_program: fake_ssh(&dir, "ok"),
            resolve: &resolve_secret,
            connect_timeout_s: 5,
            scratch_root: dir.clone(),
        };
        let mut r = remote(None);
        r.identity = None;
        assert_eq!(dialer.dial(&r, "", &[]).outcome, Outcome::Unreachable);
        let mut h = remote(None);
        h.endpoint = "https://box.example/fleet".into();
        let res = dialer.dial(&h, "", &[]);
        assert_eq!(res.outcome, Outcome::Unreachable);
        assert!(res.detail.contains("pass 2"), "{}", res.detail);
        assert!(calls(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failing_remote_command_is_failed_not_unreachable() {
        let dir = tmpdir("exit3");
        let dialer = Dialer {
            ssh_program: fake_ssh(&dir, "exit3"),
            resolve: &resolve_secret,
            connect_timeout_s: 5,
            scratch_root: dir.clone(),
        };
        let res = dialer.dial(
            &remote(None),
            "export FLEET_CTX_X='1'; ",
            &args(&["kv", "get"]),
        );
        assert_eq!((res.outcome, res.exit), (Outcome::Failed, Some(3)));
        let line = &calls(&dir)[0];
        assert!(
            line.contains("export FLEET_CTX_X='1'; fleet 'kv' 'get'"),
            "{line}"
        );
        assert!(
            !line.contains("-i "),
            "no auth route means no key file: {line}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn endpoints_aliases_and_identities_parse() {
        assert_eq!(
            Endpoint::parse("ssh://box").unwrap(),
            Endpoint::Ssh {
                user: None,
                host: "box".into(),
                port: None
            }
        );
        assert_eq!(
            Endpoint::parse("ssh://u@[::1]:22").unwrap(),
            Endpoint::Ssh {
                user: Some("u".into()),
                host: "::1".into(),
                port: Some(22)
            }
        );
        for bad in [
            "ssh://-oProxyCommand=x",
            "ssh://-l@box",
            "ssh://box:0",
            "ssh://box:99999",
            "ssh://",
            "ssh://a b",
            "ftp://box",
            "box",
            "http://",
        ] {
            assert!(Endpoint::parse(bad).is_err(), "{bad} parsed");
        }
        assert_eq!(Endpoint::parse("https://h/x").unwrap().kind(), "http");
        assert_eq!(Endpoint::parse(&"a".repeat(64)).unwrap().kind(), "iroh");

        for ok in ["a", "_x", "box-1", "Box_2"] {
            assert!(valid_alias(ok), "{ok}");
        }
        for bad in ["", "1box", "-x", "a.b", "a b", "all,x"] {
            assert!(!valid_alias(bad), "{bad}");
        }

        let ssh = Endpoint::parse("ssh://box").unwrap();
        assert!(check_identity(&ssh, HOST_KEY).is_ok());
        assert!(check_identity(&ssh, "ssh-ed25519").is_err());
        assert!(check_identity(&ssh, "ssh-dss AAAA").is_err());
        assert!(check_identity(&ssh, &format!("{HOST_KEY} comment")).is_err());
    }

    #[test]
    fn add_remove_list_show_stats_round_trip() {
        let dir = tmpdir("verbs");
        let s = store(&dir);
        assert_eq!(list(&s, &[]).unwrap(), "no remotes");
        // ssh without a pinned identity is refused.
        assert!(
            add(&s, &args(&["box", "ssh://box"]))
                .unwrap_err()
                .contains("--identity")
        );
        assert!(add(&s, &args(&["1x", "ssh://box", "--identity", HOST_KEY])).is_err());
        assert!(
            add(
                &s,
                &args(&[
                    "box",
                    "ssh://box",
                    "--identity",
                    HOST_KEY,
                    "--auth",
                    "a/../%2f"
                ])
            )
            .is_err()
        );
        add(
            &s,
            &args(&["box", "ssh://box", "--identity", HOST_KEY, "--promotable"]),
        )
        .unwrap();
        add(&s, &args(&["far", "https://far.example/fleet"])).unwrap();
        assert!(
            add(&s, &args(&["box", "ssh://other", "--identity", HOST_KEY]))
                .unwrap_err()
                .contains("--replace")
        );
        assert_eq!(
            add(
                &s,
                &args(&["box", "ssh://other", "--identity", HOST_KEY, "--replace"])
            )
            .unwrap(),
            "replaced remote box"
        );
        let listed: Value = serde_json::from_str(&list(&s, &args(&["--json"])).unwrap()).unwrap();
        assert_eq!(listed.as_array().unwrap().len(), 2);
        assert_eq!(listed[0]["endpoint"], "ssh://other");
        assert_eq!(listed[0]["promotable"], false);
        let shown: Value =
            serde_json::from_str(&show(&s, &args(&["far", "--json"])).unwrap()).unwrap();
        assert_eq!(shown["kind"], "http");
        assert_eq!(shown["stats"]["calls"], 0);
        assert!(show(&s, &args(&["nope"])).is_err());
        assert!(
            stats(&s, &args(&["box"]))
                .unwrap()
                .starts_with("box: 0 calls")
        );
        assert_eq!(remove(&s, &args(&["box"])).unwrap(), "removed remote box");
        assert!(remove(&s, &args(&["box"])).is_err());
        assert_eq!(s.load().unwrap().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A stand-in ssh for fan-out: behaves by the host it is given.
    /// `ok*` prints `{"v":"<host>"}`; `bad*` exits 3; `down*` exits 255
    /// as an unreachable host; `slow*` waits about three seconds, then
    /// answers like `ok`.
    fn fan_ssh(dir: &Path) -> PathBuf {
        let path = dir.join("ssh");
        let script = format!(
            r#"#!/bin/sh
host=""
take=0
for a in "$@"; do
  if [ "$take" = 1 ]; then host="$a"; break; fi
  [ "$a" = "--" ] && take=1
done
echo "call $host" >> {log}
case "$host" in
  ok*) printf '{{"v":"%s"}}\n' "$host"; exit 0 ;;
  bad*) echo "boom" >&2; exit 3 ;;
  down*) echo "ssh: connect to host $host port 22: Connection refused" >&2; exit 255 ;;
  slow*) i=0; while [ $i -lt 30 ]; do sleep 0.1; i=$((i+1)); done; printf '{{"v":"%s"}}\n' "$host"; exit 0 ;;
esac
exit 9
"#,
            log = dir.join("calls.log").display(),
        );
        fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    fn fleet_of(aliases: &[&str]) -> Vec<Remote> {
        aliases
            .iter()
            .map(|a| Remote {
                alias: a.to_string(),
                endpoint: format!("ssh://{a}"),
                auth: None,
                identity: Some(HOST_KEY.into()),
                promotable: false,
                added_at: 1,
            })
            .collect()
    }

    /// Run one fan-out over fake remotes; returns the printed lines,
    /// the tee'd lines, the exit code and the elapsed time.
    fn run_fan(
        dir: &Path,
        aliases: &[&str],
        line: &[&str],
    ) -> (Vec<Value>, Vec<u8>, i32, std::time::Duration) {
        let dialer = Dialer {
            ssh_program: fan_ssh(dir),
            resolve: &resolve_secret,
            connect_timeout_s: 5,
            scratch_root: dir.to_path_buf(),
        };
        let fo = parse_fan_out(&args(line)).unwrap();
        let remotes = fleet_of(aliases);
        let targets = select(&remotes, &fo.selector).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let mut tee: Vec<u8> = Vec::new();
        let started = Instant::now();
        let code = {
            let mut sink = Sink {
                out: &mut out,
                tee: Some(&mut tee),
            };
            fan_out(&dialer, None, &targets, &fo, "", &mut sink)
        };
        let lines = String::from_utf8(out.clone())
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(out, tee, "--tee gets the same lines as stdout");
        (lines, tee, code, started.elapsed())
    }

    fn outcomes(lines: &[Value]) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = lines
            .iter()
            .map(|l| {
                (
                    l["remote"].as_str().unwrap().to_string(),
                    l["outcome"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        v.sort();
        v
    }

    fn pairs(xs: &[(&str, &str)]) -> Vec<(String, String)> {
        xs.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn fanout_modes_match_table() {
        struct Row {
            name: &'static str,
            line: &'static [&'static str],
            lines: &'static [(&'static str, &'static str)],
            code: i32,
        }
        let fleet = ["ok1", "ok2", "bad1", "bad2", "down1", "slow1"];
        let table = [
            Row {
                name: "map: every target ok",
                line: &["--on", "ok1,ok2", "kv", "get", "k"],
                lines: &[("ok1", "ok"), ("ok2", "ok")],
                code: 0,
            },
            Row {
                name: "map: a failure is recorded and the rest continue",
                line: &["--on", "ok1,bad1", "kv", "get", "k"],
                lines: &[("bad1", "failed"), ("ok1", "ok")],
                code: 3,
            },
            Row {
                name: "map: an unreachable host is 69",
                line: &["--on", "ok1,down1", "--mode", "map", "kv", "get"],
                lines: &[("down1", "unreachable"), ("ok1", "ok")],
                code: 69,
            },
            Row {
                name: "any (spelled some): the first success, the rest cancelled",
                line: &["--on", "bad1,ok1,slow1", "--mode", "some", "kv", "get"],
                lines: &[("ok1", "ok")],
                code: 0,
            },
            Row {
                name: "any: every target fails, every failure listed",
                line: &["--on", "bad*", "--mode", "any", "kv", "get"],
                lines: &[("bad1", "failed"), ("bad2", "failed")],
                code: 3,
            },
            Row {
                name: "first: a failure cancels the unfinished",
                line: &["--on", "bad1,slow1", "--mode=first", "kv", "get"],
                lines: &[("bad1", "failed"), ("slow1", "cancelled")],
                code: 3,
            },
            Row {
                name: "first: no failure is success",
                line: &["--on", "ok*", "--mode", "first", "kv", "get"],
                lines: &[("ok1", "ok"), ("ok2", "ok")],
                code: 0,
            },
            Row {
                name: "--only failed, trailing as in Drew's example",
                line: &["--on", "all", "kv", "get", "k", "--only", "failed"],
                lines: &[
                    ("bad1", "failed"),
                    ("bad2", "failed"),
                    ("down1", "unreachable"),
                ],
                code: 3,
            },
            Row {
                name: "--only ok",
                line: &["--on", "ok1,bad1", "--only=ok", "kv", "get"],
                lines: &[("ok1", "ok")],
                code: 3,
            },
        ];
        for row in &table {
            let dir = tmpdir("fan");
            // `all` must not reach the slow host in the --only row, or
            // the row waits on it; select it out explicitly instead.
            let aliases: &[&str] = if row.line.contains(&"all") {
                &["ok1", "bad1", "bad2", "down1"]
            } else {
                &fleet
            };
            let (lines, _, code, elapsed) = run_fan(&dir, aliases, row.line);
            if row.name.starts_with("--only failed") {
                // Exit is the first non-zero code in arrival order:
                // 3 or 69, whichever answered first.
                assert!(code == 3 || code == 69, "{}: code {code}", row.name);
            } else {
                assert_eq!(code, row.code, "{}", row.name);
            }
            assert_eq!(outcomes(&lines), pairs(row.lines), "{}", row.name);
            for l in &lines {
                assert_eq!(l["schema_version"], "fleet.result/v1", "{}", row.name);
                assert_eq!(l["depth"], 1);
                assert_eq!(l["path"], json!([l["remote"]]));
                if l["outcome"] == "ok" {
                    assert_eq!(l["data"], json!({"v": l["remote"]}), "{}", row.name);
                }
            }
            if row.lines.iter().all(|(a, _)| !a.starts_with("slow"))
                && row.line.iter().any(|t| t.contains("slow"))
            {
                // The slow host was cancelled, not waited for.
                assert!(elapsed.as_secs_f64() < 2.5, "{}: {elapsed:?}", row.name);
            }
            if row.lines.iter().any(|(_, o)| *o == "cancelled") {
                assert!(elapsed.as_secs_f64() < 2.5, "{}: {elapsed:?}", row.name);
            }
            let _ = fs::remove_dir_all(&dir);
        }

        // collect: one array when every target has finished.
        let dir = tmpdir("collect");
        let (lines, _, code, _) = run_fan(
            &dir,
            &fleet,
            &["--on", "ok1,bad1", "--mode", "collect", "x"],
        );
        assert_eq!(code, 3);
        assert_eq!(lines.len(), 1);
        let arr = lines[0].as_array().unwrap();
        assert_eq!(outcomes(arr), pairs(&[("bad1", "failed"), ("ok1", "ok")]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn select_error_marks_one_line_failed() {
        let fleet = ["ok1", "ok2", "ok3"];
        let dir = tmpdir("select");
        let (lines, _, code, _) = run_fan(
            &dir,
            &fleet,
            &[
                "--on",
                "ok*",
                "kv",
                "get",
                "--select",
                r#"if .v == "ok2" then error("boom") else .v end"#,
            ],
        );
        assert_eq!(code, 1, "the failed line sets the exit");
        assert_eq!(
            outcomes(&lines),
            pairs(&[("ok1", "ok"), ("ok2", "failed"), ("ok3", "ok")])
        );
        for l in &lines {
            match l["remote"].as_str().unwrap() {
                "ok2" => {
                    assert_eq!(l["data"], Value::Null);
                    assert!(l["detail"].as_str().unwrap().contains("boom"), "{l}");
                }
                other => assert_eq!(l["data"], json!(other)),
            }
        }
        let _ = fs::remove_dir_all(&dir);

        // Several outputs become an array; none becomes null.
        let p = Projection::compile(".v, .v").unwrap();
        assert_eq!(p.apply(&json!({"v": 1})).unwrap(), json!([1, 1]));
        let p = Projection::compile("empty").unwrap();
        assert_eq!(p.apply(&json!({"v": 1})).unwrap(), Value::Null);
        let p = Projection::compile(".a.b | keys").unwrap();
        assert_eq!(
            p.apply(&json!({"a": {"b": {"y": 1, "x": 2}}})).unwrap(),
            json!(["x", "y"])
        );
        // A filter that does not compile stops the run before any dial.
        assert!(Projection::compile(".[").is_err());
        assert!(Projection::compile("no_such_filter").is_err());
        let dir = tmpdir("select-bad");
        let (lines, _, code, _) = run_fan(
            &dir,
            &fleet,
            &["--on", "ok1", "--select", "no_such_filter", "x"],
        );
        assert_eq!((code, lines.len()), (2, 0));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fan_out_parsing_and_selection() {
        let fo = parse_fan_out(&args(&["--on", "a,b", "--", "kv", "--only", "x"])).unwrap();
        assert_eq!(fo.argv, args(&["kv", "--only", "x"]));
        assert_eq!((fo.mode, fo.only), (Mode::Map, None));
        let fo = parse_fan_out(&args(&["--on=a", "--tee", "/tmp/t", "kv", "get"])).unwrap();
        assert_eq!(fo.tee, Some(PathBuf::from("/tmp/t")));
        assert_eq!(fo.argv, args(&["kv", "get"]));
        // A trailing flag never eats the subcommand itself.
        let fo = parse_fan_out(&args(&["--on", "a", "--only", "ok"])).unwrap_err();
        assert!(matches!(fo, FanOutError::Usage(_)), "{fo:?}");
        let fo = parse_fan_out(&args(&["--on", "a", "kv", "get", "--select", ".x"])).unwrap();
        assert_eq!(fo.select.as_deref(), Some(".x"));
        assert_eq!(fo.argv, args(&["kv", "get"]));
        assert!(matches!(
            parse_fan_out(&args(&["--on", "a", "--mode", "all", "kv"])),
            Err(FanOutError::Usage(_))
        ));
        assert!(matches!(
            parse_fan_out(&args(&["--mode", "map", "kv"])),
            Err(FanOutError::Usage(_))
        ));

        let fleet = fleet_of(&["box-1", "box-2", "far"]);
        let names = |sel: &str| -> Vec<String> {
            select(&fleet, sel)
                .unwrap()
                .into_iter()
                .map(|r| r.alias)
                .collect()
        };
        assert_eq!(names("all"), vec!["box-1", "box-2", "far"]);
        assert_eq!(names("far,box-?"), vec!["far", "box-1", "box-2"]);
        assert_eq!(names("box-*,box-1"), vec!["box-1", "box-2"]);
        assert!(select(&fleet, "nope").is_err());
        assert!(select(&fleet, "z*").is_err());
        assert!(select(&fleet, "far,").is_err());
        assert!(select(&[], "all").is_err());
    }

    #[test]
    fn fan_out_records_stats_per_target() {
        let dir = tmpdir("fanstats");
        let s = store(&dir);
        let dialer = Dialer {
            ssh_program: fan_ssh(&dir),
            resolve: &resolve_secret,
            connect_timeout_s: 5,
            scratch_root: dir.clone(),
        };
        let fo = parse_fan_out(&args(&["--on", "all", "version"])).unwrap();
        let targets = fleet_of(&["ok1", "down1"]);
        let mut out = Vec::new();
        let mut sink = Sink {
            out: &mut out,
            tee: None,
        };
        assert_eq!(fan_out(&dialer, Some(&s), &targets, &fo, "", &mut sink), 69);
        let st = s.load_stats().unwrap();
        assert_eq!((st["ok1"].calls, st["ok1"].ok), (1, 1));
        assert_eq!((st["down1"].calls, st["down1"].unreachable), (1, 1));
        assert!(st["ok1"].last_seen.is_some() && st["down1"].last_seen.is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
