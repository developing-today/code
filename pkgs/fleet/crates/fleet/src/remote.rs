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
  promote <path> [--as ALIAS]
      Make a remote's own connection (path B.D) addressable here. Allowed
      only when every record along the path is promotable; its dials go
      through B and its results report the real path.

Run any subcommand on remotes with
  fleet --on <selector> [--mode map|collect|any|some|first] [--only ok|failed]
        [--tee FILE] [--select EXPR] [--walk [--max-depth N]] <subcommand> [args]
The selector is an alias, a comma list, a glob or `all`. Each result is one
fleet.result/v1 JSON line with remote, path and depth; collect prints one
array. --select applies a jq filter to each line's data. A selector part may
be a dotted path (B.C), run through B. --walk also runs on each target's own
remotes, breadth first, to --max-depth (default 3), once per machine. ssh endpoints are dialled today; iroh and HTTP endpoints are recorded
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
    /// For a promoted remote (D5), its real path from this fleet: the
    /// aliases the dial goes through, ending with its name at its owner.
    /// Empty for a direct remote.
    path: Vec<String>,
}

impl Remote {
    fn to_json(&self) -> Value {
        let mut v = json!({
            "alias": self.alias,
            "endpoint": self.endpoint,
            "auth": self.auth,
            "identity": self.identity,
            "promotable": self.promotable,
            "added_at": self.added_at,
        });
        if !self.path.is_empty() {
            v["path"] = json!(self.path);
        }
        v
    }

    fn from_json(v: &Value) -> Option<Remote> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let alias = s("alias")?;
        if !valid_alias(&alias) {
            return None;
        }
        let path: Vec<String> = v
            .get("path")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        if path.iter().any(|hop| !valid_alias(hop)) {
            return None;
        }
        Some(Remote {
            alias,
            endpoint: s("endpoint")?,
            auth: s("auth"),
            identity: s("identity").filter(|id| !id.trim().is_empty()),
            promotable: v
                .get("promotable")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            added_at: v.get("added_at").and_then(Value::as_u64).unwrap_or(0),
            path,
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
            Outcome::Duplicate => {}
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
    /// A walk reached an already visited machine by a second path (D5);
    /// it is not dialled again.
    Duplicate,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::Unreachable => "unreachable",
            Outcome::Cancelled => "cancelled",
            Outcome::Duplicate => "duplicate",
        }
    }

    fn parse(text: &str) -> Outcome {
        match text {
            "ok" => Outcome::Ok,
            "unreachable" => Outcome::Unreachable,
            "cancelled" => Outcome::Cancelled,
            "duplicate" => Outcome::Duplicate,
            _ => Outcome::Failed,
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
    /// The result's `data` when it came back through a hop, already
    /// parsed out of the hop's own result line; `None` means "parse
    /// `stdout`".
    pub data: Option<Value>,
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
            data: None,
        }
    }

    /// The process exit this result contributes to a fan-out's code.
    fn code(&self) -> i32 {
        match self.outcome {
            Outcome::Ok => 0,
            Outcome::Failed => self.exit.filter(|&c| c != 0).unwrap_or(1),
            Outcome::Unreachable => 69,
            Outcome::Cancelled => 1,
            Outcome::Duplicate => 0,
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
    /// Tests only: answer a dial in-process as `(host, argv)`, in place
    /// of ssh.
    #[cfg(test)]
    pub fake: Option<std::sync::Arc<FakeFleet>>,
}

/// An in-process stand-in for a remote fleet (tests only).
#[cfg(test)]
pub(crate) type FakeFleet = dyn Fn(&str, &[String]) -> DialResult + Send + Sync;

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
    #[cfg(test)]
    fake: Option<std::sync::Arc<FakeFleet>>,
}

impl Dialer<'_> {
    /// Check a remote and resolve its auth route, on the calling
    /// thread, as its connection is about to open. A remote that cannot
    /// be dialled comes back as its final result.
    pub(crate) fn prepare(&self, remote: &Remote) -> Result<Prepared, Box<DialResult>> {
        let endpoint = Endpoint::parse(&remote.endpoint)
            .map_err(|why| Box::new(DialResult::without_dial(Outcome::Failed, why)))?;
        let Endpoint::Ssh { user, host, port } = endpoint else {
            return Err(Box::new(DialResult::without_dial(
                Outcome::Unreachable,
                format!(
                    "{} endpoints are recorded but not dialled until pass 2's identity code lands",
                    endpoint.kind()
                ),
            )));
        };
        let Some(identity) = remote.identity.clone() else {
            return Err(Box::new(DialResult::without_dial(
                Outcome::Unreachable,
                "no expected identity is pinned, and a dial never trusts a key on first use".into(),
            )));
        };
        let ssh = Endpoint::Ssh {
            user: None,
            host: host.clone(),
            port,
        };
        check_identity(&ssh, &identity)
            .map_err(|why| Box::new(DialResult::without_dial(Outcome::Failed, why)))?;
        // The auth route resolves now, per connection, before any dial.
        let key = match remote.auth.as_deref() {
            None => None,
            Some(route) => Some((self.resolve)(route).map_err(|why| {
                Box::new(DialResult::without_dial(
                    Outcome::Failed,
                    format!("auth route `{route}` did not resolve: {why}"),
                ))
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
            #[cfg(test)]
            fake: self.fake.clone(),
        })
    }

    /// Run `fleet <argv>` on one remote, once. There is no retry and no
    /// fallback route: a host key that does not match the pin ends the
    /// target as `unreachable` after a single ssh attempt.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn dial(&self, remote: &Remote, ctx_prefix: &str, argv: &[String]) -> DialResult {
        match self.prepare(remote) {
            Ok(p) => p.run(ctx_prefix, argv, None),
            Err(r) => *r,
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
        #[cfg(test)]
        if let Some(fake) = &self.fake {
            return fake(&self.host, argv);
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
            data: None,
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
        #[cfg(test)]
        fake: None,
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
            Only::Failed => matches!(
                outcome,
                Outcome::Failed | Outcome::Unreachable | Outcome::Cancelled
            ),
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
    /// `--walk` (D5): descend each target's own remotes.
    walk: bool,
    /// `--max-depth`, default 3: the deepest path a walk dials.
    max_depth: usize,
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

const FAN_OUT_FLAGS: &[&str] = &[
    "--on",
    "--mode",
    "--only",
    "--tee",
    "--select",
    "--max-depth",
];

/// The default `--max-depth` for `--walk` (D5).
const DEFAULT_MAX_DEPTH: usize = 3;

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
        walk: false,
        max_depth: DEFAULT_MAX_DEPTH,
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
            "--max-depth" => {
                fo.max_depth = value
                    .parse()
                    .ok()
                    .filter(|&n: &usize| n >= 1)
                    .ok_or_else(|| {
                        usage(format!(
                            "--max-depth `{value}` is not a whole number of 1 or more"
                        ))
                    })?
            }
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
        if args[i] == "--walk" {
            fo.walk = true;
            i += 1;
            continue;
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
            if n >= 2 && rest[n - 1] == "--walk" {
                fo.walk = true;
                rest.truncate(n - 1);
            } else if n >= 3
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

/// One place a fan-out runs: the remote record that is dialled, and
/// the path of aliases from this fleet to the target. A direct remote's
/// path is its own alias; a deeper target (a dotted selector, a promoted
/// remote, a walked child) is reached by running `fleet --on <next> --`
/// on each hop in turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    /// How the caller addressed it: an alias, or a dotted path.
    name: String,
    /// The record dialled: the first hop.
    first: Remote,
    /// The real path, first hop first, the target last.
    path: Vec<String>,
    /// The target's expected identity, when known.
    identity: Option<String>,
}

impl Target {
    fn direct(r: &Remote) -> Target {
        Target {
            name: r.alias.clone(),
            first: r.clone(),
            path: vec![r.alias.clone()],
            identity: r.identity.clone(),
        }
    }

    /// The argv the first hop runs: one `--on <next> --` per further hop,
    /// then the subcommand.
    fn hop_argv(&self, argv: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for next in &self.path[1..] {
            out.extend(["--on".to_string(), next.clone(), "--".to_string()]);
        }
        out.extend(argv.iter().cloned());
        out
    }

    /// The visited-set key (D5): the expected identity, or the path when
    /// no identity is known.
    fn key(&self) -> String {
        self.identity
            .as_deref()
            .filter(|id| !id.trim().is_empty())
            .map(|id| format!("id:{id}"))
            .unwrap_or_else(|| format!("path:{}", self.path.join(".")))
    }
}

/// The target a record stands for: itself, or for a promoted record, its
/// real path through the direct remote it starts at.
fn resolve_record(remotes: &[Remote], r: &Remote) -> Result<Target, String> {
    if r.path.is_empty() {
        return Ok(Target::direct(r));
    }
    let head = &r.path[0];
    let first = remotes
        .iter()
        .find(|x| &x.alias == head && x.path.is_empty())
        .ok_or_else(|| {
            format!(
                "promoted `{}` goes through `{head}`, which is no longer a remote",
                r.alias
            )
        })?;
    Ok(Target {
        name: r.alias.clone(),
        first: first.clone(),
        path: r.path.clone(),
        identity: r.identity.clone(),
    })
}

/// The targets a selector names, in the order it names them, each once.
/// A part is `all`, an alias, a glob over aliases, or a dotted path
/// (`B.C`) that starts at a recorded alias.
fn select(remotes: &[Remote], selector: &str) -> Result<Vec<Target>, String> {
    let mut picked: Vec<Target> = Vec::new();
    let mut push = |t: Target| {
        if !picked.iter().any(|p| p.name == t.name) {
            picked.push(t);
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
            for r in remotes {
                push(resolve_record(remotes, r)?);
            }
        } else if part.contains(['*', '?']) {
            let hits: Vec<&Remote> = remotes
                .iter()
                .filter(|r| glob_match(part.as_bytes(), r.alias.as_bytes()))
                .collect();
            if hits.is_empty() {
                return Err(format!("`{part}` matches no remote"));
            }
            for r in hits {
                push(resolve_record(remotes, r)?);
            }
        } else {
            let mut hops = part.split('.');
            let head = hops.next().unwrap_or_default();
            let r = remotes
                .iter()
                .find(|r| r.alias == head)
                .ok_or_else(|| format!("no remote `{head}`"))?;
            let mut t = resolve_record(remotes, r)?;
            for hop in hops {
                if !valid_alias(hop) {
                    return Err(format!("`{part}` is not a path of aliases"));
                }
                t.path.push(hop.to_string());
                t.identity = None;
            }
            t.name = part.to_string();
            push(t);
        }
    }
    Ok(picked)
}

/// Read a hop's result back: each hop answers with one result line for
/// the next, so the target's own result is the innermost line. A hop
/// that answered without a result line ends the target there, naming
/// the hop.
fn unwrap_hops(mut r: DialResult, path: &[String]) -> DialResult {
    for via in path.iter().take(path.len().saturating_sub(1)) {
        let inner = match r.data.take() {
            Some(v) => Some(v),
            None => serde_json::from_str::<Value>(r.stdout.trim()).ok(),
        }
        .filter(|v| v.get("schema_version").and_then(Value::as_str) == Some("fleet.result/v1"));
        let Some(env) = inner else {
            let why = if !r.detail.is_empty() {
                r.detail.clone()
            } else {
                r.stderr
                    .trim()
                    .lines()
                    .last()
                    .unwrap_or("no result line")
                    .to_string()
            };
            if r.outcome == Outcome::Ok {
                r.outcome = Outcome::Failed;
            }
            r.detail = format!("via {via}: {why}");
            r.stdout.clear();
            return r;
        };
        let text = |k: &str| env.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        r = DialResult {
            outcome: Outcome::parse(&text("outcome")),
            exit: env
                .get("exit")
                .and_then(Value::as_i64)
                .and_then(|x| i32::try_from(x).ok()),
            stdout: String::new(),
            stderr: text("stderr"),
            detail: text("detail"),
            latency_ms: r.latency_ms,
            data: Some(env.get("data").cloned().unwrap_or(Value::Null)),
        };
    }
    r
}

/// One result line: a `fleet.result/v1` envelope with the remote, its
/// path from the caller and its depth. `data` is the remote's stdout,
/// as JSON when it parses and as text otherwise, then put through
/// `--select` when one is given. A projection error turns the line
/// `failed`, with the error as its detail.
fn envelope(target: &Target, result: &mut DialResult, projection: Option<&Projection>) -> Value {
    let out = result.stdout.trim();
    let mut data = match result.data.take() {
        Some(v) => v,
        None if out.is_empty() => Value::Null,
        None => serde_json::from_str(out).unwrap_or_else(|_| Value::String(out.to_string())),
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
        "remote": target.name,
        "path": target.path,
        "depth": target.path.len(),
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

/// How a fan-out settles as results arrive (the D4 table).
struct Settle {
    mode: Mode,
    only: Option<Only>,
    first_code: Option<i32>,
    collected: Vec<Value>,
    held: Vec<Value>,
    winner: bool,
    /// Set when the mode has settled the run (`any` found its success,
    /// `first` met a failure): no further level of a walk starts.
    stopped: bool,
}

impl Settle {
    fn new(fo: &FanOut) -> Settle {
        Settle {
            mode: fo.mode,
            only: fo.only,
            first_code: None,
            collected: Vec::new(),
            held: Vec::new(),
            winner: false,
            stopped: false,
        }
    }

    /// Take one result line. Returns true when the rest of this level
    /// should be cancelled.
    fn take(&mut self, outcome: Outcome, code: i32, line: Value, sink: &mut Sink) -> bool {
        let kept = self.only.is_none_or(|o| o.keeps(outcome));
        let failure = matches!(outcome, Outcome::Failed | Outcome::Unreachable);
        match self.mode {
            Mode::Map | Mode::First | Mode::Collect => {
                if code != 0 && self.first_code.is_none() {
                    self.first_code = Some(code);
                }
                if kept {
                    if self.mode == Mode::Collect {
                        self.collected.push(line);
                    } else {
                        sink.line(&line);
                    }
                }
                if failure && self.mode == Mode::First {
                    self.stopped = true;
                    return true;
                }
                false
            }
            Mode::Any => {
                if self.winner {
                    return false;
                }
                if outcome == Outcome::Ok {
                    self.winner = true;
                    self.stopped = true;
                    if kept {
                        sink.line(&line);
                    }
                    return true;
                }
                if code != 0 && self.first_code.is_none() {
                    self.first_code = Some(code);
                }
                if kept {
                    self.held.push(line);
                }
                false
            }
        }
    }

    fn finish(self, sink: &mut Sink) -> i32 {
        match self.mode {
            Mode::Collect => sink.line(&Value::Array(self.collected)),
            Mode::Any if !self.winner => self.held.iter().for_each(|l| sink.line(l)),
            _ => {}
        }
        match self.mode {
            Mode::Any if self.winner => 0,
            _ => self.first_code.unwrap_or(0),
        }
    }
}

/// Dial every target at once, each with its own argv, and hand each
/// result (read back through its hops) to `on` as it arrives. `on`
/// returns true to cancel the targets still running. Auth routes
/// resolve first, on this thread, per connection.
fn run_level(
    dialer: &Dialer,
    targets: &[Target],
    argvs: &[Vec<String>],
    ctx_prefix: &str,
    mut on: impl FnMut(usize, DialResult) -> bool,
) {
    let cancel = AtomicBool::new(false);
    let prepared: Vec<Result<Prepared, Box<DialResult>>> =
        targets.iter().map(|t| dialer.prepare(&t.first)).collect();
    let (tx, rx) = mpsc::channel::<(usize, DialResult)>();
    std::thread::scope(|s| {
        for (i, p) in prepared.into_iter().enumerate() {
            let tx = tx.clone();
            let cancel = &cancel;
            let argv = &argvs[i];
            s.spawn(move || {
                let r = match p {
                    Ok(p) => p.run(ctx_prefix, argv, Some(cancel)),
                    Err(r) => *r,
                };
                let _ = tx.send((i, r));
            });
        }
        drop(tx);
        for (i, r) in rx {
            if on(i, unwrap_hops(r, &targets[i].path)) {
                cancel.store(true, Ordering::SeqCst);
            }
        }
    });
}

/// The line a walk prints for a second path to a visited machine (D5):
/// not dialled, with the path it was first reached by.
fn duplicate_line(target: &Target, first_path: &[String]) -> Value {
    json!({
        "schema_version": "fleet.result/v1",
        "remote": target.name,
        "path": target.path,
        "depth": target.path.len(),
        "outcome": Outcome::Duplicate.as_str(),
        "exit": null,
        "latency_ms": 0,
        "detail": format!("already reached as {}", first_path.join(".")),
        "duplicate_of": first_path,
        "data": null,
        "stderr": "",
    })
}

/// Run `fo.argv` on every target at once and settle the run by `fo.mode`
/// (the D4 table). With `--walk` (D5), each target that answered `ok` is
/// then asked for its own remotes, and those run next, breadth first,
/// through their parent, down to `--max-depth`; a machine already
/// visited (by identity) is reported `duplicate` and not dialled again.
/// Returns the exit code: 0 when the mode's success condition holds,
/// else the first non-zero code in arrival order.
pub(crate) fn fan_out(
    dialer: &Dialer,
    store: Option<&Store>,
    targets: &[Target],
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
    let mut settle = Settle::new(fo);
    let mut visited: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut level: Vec<Target> = Vec::new();
    for t in targets {
        if fo.walk {
            if let Some(first) = visited.get(&t.key()) {
                let line = duplicate_line(t, first);
                settle.take(Outcome::Duplicate, 0, line, sink);
                continue;
            }
            visited.insert(t.key(), t.path.clone());
        }
        level.push(t.clone());
    }
    while !level.is_empty() && !settle.stopped {
        let argvs: Vec<Vec<String>> = level.iter().map(|t| t.hop_argv(&fo.argv)).collect();
        let mut answered = vec![false; level.len()];
        run_level(dialer, &level, &argvs, ctx_prefix, |i, mut r| {
            let t = &level[i];
            if let Some(st) = store
                && t.path.len() == 1
            {
                let _ = record(st, &t.first.alias, &r);
            }
            let line = envelope(t, &mut r, projection.as_ref());
            answered[i] = r.outcome == Outcome::Ok;
            settle.take(r.outcome, r.code(), line, sink)
        });
        if !fo.walk || settle.stopped {
            break;
        }
        // The next level: the remotes of each target that answered ok,
        // dialled through it, while the path is shorter than the limit.
        let parents: Vec<Target> = level
            .iter()
            .zip(&answered)
            .filter(|(t, ok)| **ok && t.path.len() < fo.max_depth)
            .map(|(t, _)| t.clone())
            .collect();
        let list_argv: Vec<String> = ["remote", "list", "--json"].map(String::from).to_vec();
        let argvs: Vec<Vec<String>> = parents.iter().map(|t| t.hop_argv(&list_argv)).collect();
        let mut children: Vec<Vec<Remote>> = vec![Vec::new(); parents.len()];
        run_level(dialer, &parents, &argvs, ctx_prefix, |i, mut r| {
            if r.outcome == Outcome::Ok {
                let out = r.stdout.trim().to_string();
                let data = r
                    .data
                    .take()
                    .or_else(|| serde_json::from_str(&out).ok())
                    .unwrap_or(Value::Null);
                children[i] = data
                    .as_array()
                    .map(|a| a.iter().filter_map(Remote::from_json).collect())
                    .unwrap_or_default();
            }
            false
        });
        let mut next = Vec::new();
        for (parent, kids) in parents.iter().zip(children) {
            // A promoted record at the parent is reached by its real
            // path already; only direct connections are walked.
            for kid in kids.into_iter().filter(|k| k.path.is_empty()) {
                let mut path = parent.path.clone();
                path.push(kid.alias.clone());
                let t = Target {
                    name: format!("{}.{}", parent.name, kid.alias),
                    first: parent.first.clone(),
                    path,
                    identity: kid.identity.clone(),
                };
                if let Some(first) = visited.get(&t.key()) {
                    let line = duplicate_line(&t, first);
                    settle.take(Outcome::Duplicate, 0, line, sink);
                    continue;
                }
                if parent.path.iter().any(|hop| hop == &kid.alias) {
                    let line = duplicate_line(&t, &parent.path);
                    settle.take(Outcome::Duplicate, 0, line, sink);
                    continue;
                }
                visited.insert(t.key(), t.path.clone());
                next.push(t);
            }
        }
        level = next;
    }
    settle.finish(sink)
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
        path: Vec::new(),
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
                "{:width$}  {}  auth={}  identity={}{}{}",
                r.alias,
                r.endpoint,
                r.auth.as_deref().unwrap_or("none"),
                if r.identity.is_some() {
                    "pinned"
                } else {
                    "none"
                },
                if r.promotable { "  promotable" } else { "" },
                if r.path.is_empty() {
                    String::new()
                } else {
                    format!("  via {}", r.path.join("."))
                },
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
        "alias:      {}\nendpoint:   {} ({kind})\nauth:       {}\nidentity:   {}\npromotable: {}\nadded_at:   {}\ncalls:      {} ({} ok, {} failed, {} unreachable){}",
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
        if r.path.is_empty() {
            String::new()
        } else {
            format!("\npath:       {} (promoted)", r.path.join("."))
        },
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

/// `fleet remote promote <path> [--as ALIAS]` (D5): make a remote's own
/// connection addressable here. Every record along the path must be
/// `promotable`: this fleet's record of the first hop (that remote lets
/// its connections be promoted), and each owner's record of the next
/// hop (that connection allows it). The promoted record keeps its real
/// path, so its dials go through the owner and its results report it.
fn promote(store: &Store, dialer: &Dialer, args: &[String]) -> Result<String, String> {
    let mut path_arg: Option<&String> = None;
    let mut as_alias: Option<String> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--as" {
            as_alias = Some(it.next().ok_or("--as needs an alias")?.clone());
        } else if let Some(v) = a.strip_prefix("--as=") {
            as_alias = Some(v.to_string());
        } else if path_arg.is_none() {
            path_arg = Some(a);
        } else {
            return Err(format!("promote takes one <path>, not `{a}` too"));
        }
    }
    let path_text = path_arg.ok_or("promote takes <path>, such as B.D")?;
    let path: Vec<String> = path_text.split('.').map(str::to_string).collect();
    if path.len() < 2 || !path.iter().all(|p| valid_alias(p)) {
        return Err(format!(
            "`{path_text}` is not a path of two or more aliases, such as B.D"
        ));
    }
    let alias = as_alias.unwrap_or_else(|| path[path.len() - 1].clone());
    if !valid_alias(&alias) {
        return Err(format!(
            "alias `{alias}` must match [A-Za-z_][A-Za-z0-9_-]*"
        ));
    }
    let mut remotes = store.load()?;
    if remotes.iter().any(|r| r.alias == alias) {
        return Err(format!(
            "remote `{alias}` already exists; pick another name with --as"
        ));
    }
    let head = remotes
        .iter()
        .find(|r| r.alias == path[0] && r.path.is_empty())
        .ok_or_else(|| format!("no direct remote `{}`", path[0]))?
        .clone();
    if !head.promotable {
        return Err(format!(
            "`{}` does not let its connections be promoted (its record here is not promotable)",
            head.alias
        ));
    }
    let mut last: Option<Remote> = None;
    for k in 1..path.len() {
        let owner = Target {
            name: path[..k].join("."),
            first: head.clone(),
            path: path[..k].to_vec(),
            identity: None,
        };
        let argv =
            owner.hop_argv(&["remote", "show", path[k].as_str(), "--json"].map(String::from));
        let mut r = unwrap_hops(
            match dialer.prepare(&head) {
                Ok(p) => p.run("", &argv, None),
                Err(r) => *r,
            },
            &owner.path,
        );
        let record = match r.outcome {
            Outcome::Ok => {
                let out = r.stdout.trim().to_string();
                r.data
                    .take()
                    .or_else(|| serde_json::from_str(&out).ok())
                    .as_ref()
                    .and_then(Remote::from_json)
            }
            _ => None,
        }
        .ok_or_else(|| {
            format!(
                "could not read `{}`'s record of `{}`: {}",
                owner.name,
                path[k],
                if r.detail.is_empty() {
                    r.stderr.trim()
                } else {
                    r.detail.as_str()
                }
            )
        })?;
        if !record.promotable {
            return Err(format!(
                "`{}` does not let `{}` be promoted (its record there is not promotable)",
                owner.name, path[k]
            ));
        }
        last = Some(record);
    }
    let last = last.expect("a path of two or more hops reads one record");
    remotes.push(Remote {
        alias: alias.clone(),
        endpoint: last.endpoint,
        auth: None,
        identity: last.identity,
        promotable: false,
        added_at: now_s(),
        path: path.clone(),
    });
    store.save(&remotes)?;
    Ok(format!("promoted {} as {alias}", path.join(".")))
}

fn run_in(store: &Store, args: &[String]) -> i32 {
    run_in_with(store, args, None)
}

fn run_in_with(store: &Store, args: &[String], dialer: Option<&Dialer>) -> i32 {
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
        "promote" => match dialer {
            Some(d) => promote(store, d, rest),
            None => Err("promote needs a dialer".into()),
        },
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

pub fn run(config: &Config, args: &[String]) -> i32 {
    let store = Store::default_paths();
    if args.first().map(String::as_str) == Some("promote") {
        return with_default_dialer(config, |d| run_in_with(&store, args, Some(d)));
    }
    run_in(&store, args)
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
            path: Vec::new(),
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
            fake: None,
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
            fake: None,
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
            fake: None,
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
            fake: None,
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
            fake: None,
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
                path: Vec::new(),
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
            fake: None,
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

    /// A small world of fleets for the walk and promotion tests (D5):
    /// each host's own remotes, answered in-process through the real
    /// `--on` parser, selector, hop reading and envelope.
    struct World {
        remotes: BTreeMap<String, Vec<Remote>>,
        calls: std::sync::Mutex<Vec<(String, Vec<String>)>>,
    }

    fn id_of(host: &str) -> String {
        format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5{host}")
    }

    fn rec(alias: &str, host: &str, promotable: bool) -> Remote {
        Remote {
            alias: alias.into(),
            endpoint: format!("ssh://{host}"),
            auth: None,
            identity: Some(id_of(host)),
            promotable,
            added_at: 1,
            path: Vec::new(),
        }
    }

    fn world_fleet(w: &World, host: &str, argv: &[String]) -> DialResult {
        w.calls
            .lock()
            .unwrap()
            .push((host.to_string(), argv.to_vec()));
        let answer = |code: i32, stdout: String, stderr: &str| DialResult {
            outcome: if code == 0 {
                Outcome::Ok
            } else {
                Outcome::Failed
            },
            exit: Some(code),
            stdout,
            stderr: stderr.into(),
            detail: if code == 0 {
                String::new()
            } else {
                format!("remote fleet exited {code}")
            },
            latency_ms: 1,
            data: None,
        };
        if host.starts_with("down") {
            return DialResult::without_dial(Outcome::Unreachable, "ssh could not connect".into());
        }
        let mine = w.remotes.get(host).cloned().unwrap_or_default();
        let words: Vec<&str> = argv.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["remote", "list", "--json"] => answer(
                0,
                Value::Array(mine.iter().map(Remote::to_json).collect()).to_string(),
                "",
            ),
            ["remote", "show", alias, "--json"] => match mine.iter().find(|r| r.alias == *alias) {
                Some(r) => answer(0, r.to_json().to_string(), ""),
                None => answer(1, String::new(), "no remote"),
            },
            ["--on", ..] => {
                let Ok(fo) = parse_fan_out(argv) else {
                    return answer(2, String::new(), "usage");
                };
                let targets = match select(&mine, &fo.selector) {
                    Ok(t) => t,
                    Err(why) => return answer(2, String::new(), &why),
                };
                let mut lines = String::new();
                let mut code = 0;
                for t in &targets {
                    let next = t.first.endpoint.trim_start_matches("ssh://").to_string();
                    let mut r = unwrap_hops(world_fleet(w, &next, &t.hop_argv(&fo.argv)), &t.path);
                    let line = envelope(t, &mut r, None);
                    if code == 0 {
                        code = r.code();
                    }
                    lines.push_str(&format!("{line}\n"));
                }
                answer(code, lines, "")
            }
            _ => answer(0, json!({"v": host}).to_string(), ""),
        }
    }

    fn world_dialer(dir: &Path, world: World) -> (Dialer<'static>, std::sync::Arc<World>) {
        let w = std::sync::Arc::new(world);
        let w2 = w.clone();
        let fake: std::sync::Arc<FakeFleet> =
            std::sync::Arc::new(move |host: &str, argv: &[String]| world_fleet(&w2, host, argv));
        (
            Dialer {
                ssh_program: PathBuf::from("/nonexistent/ssh"),
                resolve: &resolve_secret,
                connect_timeout_s: 5,
                scratch_root: dir.to_path_buf(),
                fake: Some(fake),
            },
            w,
        )
    }

    fn fan_lines(dialer: &Dialer, remotes: &[Remote], line: &[&str]) -> (Vec<Value>, i32) {
        let fo = parse_fan_out(&args(line)).unwrap();
        let targets = select(remotes, &fo.selector).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let code = {
            let mut sink = Sink {
                out: &mut out,
                tee: None,
            };
            fan_out(dialer, None, &targets, &fo, "", &mut sink)
        };
        let lines = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        (lines, code)
    }

    fn by_name(lines: &[Value]) -> BTreeMap<String, Value> {
        lines
            .iter()
            .map(|l| (l["remote"].as_str().unwrap().to_string(), l.clone()))
            .collect()
    }

    #[test]
    fn walk_dedupes_by_identity() {
        // A diamond: the root has B and C; both have D (one machine,
        // hd); D has B again, a loop back.
        let dir = tmpdir("walk");
        let world = World {
            remotes: BTreeMap::from([
                ("hb".to_string(), vec![rec("D", "hd", false)]),
                (
                    "hc".to_string(),
                    vec![rec("D", "hd", false), rec("E", "downe", false)],
                ),
                ("hd".to_string(), vec![rec("B", "hb", false)]),
            ]),
            calls: Default::default(),
        };
        let (dialer, w) = world_dialer(&dir, world);
        let root = vec![rec("B", "hb", false), rec("C", "hc", false)];

        let (lines, code) = fan_lines(&dialer, &root, &["--on", "all", "--walk", "kv", "get"]);
        let got = by_name(&lines);
        let outcome = |n: &str| got[n]["outcome"].as_str().unwrap().to_string();
        assert_eq!(
            got.keys().cloned().collect::<Vec<_>>(),
            ["B", "B.D", "B.D.B", "C", "C.D", "C.E"],
            "{lines:#?}"
        );
        assert_eq!(outcome("B"), "ok");
        assert_eq!(outcome("B.D"), "ok");
        assert_eq!(got["B.D"]["path"], json!(["B", "D"]));
        assert_eq!(got["B.D"]["depth"], 2);
        assert_eq!(got["B.D"]["data"], json!({"v": "hd"}));
        // The second path to hd is reported, not dialled.
        assert_eq!(outcome("C.D"), "duplicate");
        assert_eq!(got["C.D"]["duplicate_of"], json!(["B", "D"]));
        // The loop back to B ends as a duplicate of B.
        assert_eq!(outcome("B.D.B"), "duplicate");
        assert_eq!(got["B.D.B"]["duplicate_of"], json!(["B"]));
        // An unreachable child is unreachable through its parent.
        assert_eq!(outcome("C.E"), "unreachable");
        assert_eq!(code, 69);
        // The shared machine ran the subcommand once.
        let ran_on_hd = w
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(h, a)| h == "hd" && a.ends_with(&args(&["kv", "get"])))
            .count();
        assert_eq!(ran_on_hd, 1);

        // --max-depth 1 stays at the root's own remotes.
        let (lines, code) = fan_lines(
            &dialer,
            &root,
            &["--on", "all", "kv", "get", "--walk", "--max-depth", "1"],
        );
        assert_eq!(
            by_name(&lines).keys().cloned().collect::<Vec<_>>(),
            ["B", "C"]
        );
        assert_eq!(code, 0);

        // A dotted selector runs through its first hop; a hop that has
        // no such remote ends the target there, naming the hop.
        let (lines, code) = fan_lines(&dialer, &root, &["--on", "B.D,B.X", "kv", "get"]);
        let got = by_name(&lines);
        assert_eq!(got["B.D"]["outcome"], "ok");
        assert_eq!(got["B.X"]["outcome"], "failed");
        assert!(
            got["B.X"]["detail"].as_str().unwrap().starts_with("via B:"),
            "{:?}",
            got["B.X"]
        );
        assert_eq!(code, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn promotion_respects_owner_flag() {
        // The D5 case: A (here) has B; B has C, which refuses, and D,
        // which allows.
        let dir = tmpdir("promote");
        let world = World {
            remotes: BTreeMap::from([(
                "hb".to_string(),
                vec![rec("C", "hc", false), rec("D", "hd", true)],
            )]),
            calls: Default::default(),
        };
        let (dialer, _w) = world_dialer(&dir, world);
        let s = store(&dir);
        s.save(&[rec("B", "hb", true)]).unwrap();

        let err = promote(&s, &dialer, &args(&["B.C"])).unwrap_err();
        assert!(err.contains("`B` does not let `C` be promoted"), "{err}");
        assert_eq!(
            promote(&s, &dialer, &args(&["B.D"])).unwrap(),
            "promoted B.D as D"
        );
        assert!(
            promote(&s, &dialer, &args(&["B.D"])).is_err(),
            "D exists now"
        );
        assert!(promote(&s, &dialer, &args(&["B.Z"])).is_err(), "B has no Z");

        let remotes = s.load().unwrap();
        let d = remotes.iter().find(|r| r.alias == "D").unwrap();
        assert_eq!(d.path, ["B", "D"]);
        assert_eq!(d.identity.as_deref(), Some(id_of("hd").as_str()));
        assert_eq!(d.auth, None, "the auth stays with the owner");

        // The root now exposes B, D, B.C and B.D.
        let names: Vec<String> = select(&remotes, "all,B.C,B.D")
            .unwrap()
            .into_iter()
            .map(|t| t.name)
            .collect();
        assert_eq!(names, ["B", "D", "B.C", "B.D"]);
        // A promoted remote reports its real path and depth.
        let (lines, code) = fan_lines(&dialer, &remotes, &["--on", "D", "kv", "get"]);
        assert_eq!(code, 0);
        assert_eq!(lines[0]["remote"], "D");
        assert_eq!(lines[0]["path"], json!(["B", "D"]));
        assert_eq!(lines[0]["depth"], 2);
        assert_eq!(lines[0]["data"], json!({"v": "hd"}));

        // An owner whose record here is not promotable is refused, named.
        let dir2 = tmpdir("promote-off");
        let s2 = store(&dir2);
        s2.save(&[rec("B", "hb", false)]).unwrap();
        let err = promote(&s2, &dialer, &args(&["B.D"])).unwrap_err();
        assert!(
            err.contains("`B` does not let its connections be promoted"),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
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
                .map(|r| r.name)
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
            fake: None,
        };
        let fo = parse_fan_out(&args(&["--on", "all", "version"])).unwrap();
        let targets: Vec<Target> = fleet_of(&["ok1", "down1"])
            .iter()
            .map(Target::direct)
            .collect();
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

    #[test]
    fn remote_from_json_rejects_invalid_alias_and_path_and_strips_blank_identity() {
        assert!(
            Remote::from_json(&json!({
                "alias": "--inject",
                "endpoint": "ssh://user@host"
            }))
            .is_none()
        );
        assert!(
            Remote::from_json(&json!({
                "alias": "a.b",
                "endpoint": "ssh://user@host"
            }))
            .is_none()
        );
        assert!(
            Remote::from_json(&json!({
                "alias": "good",
                "endpoint": "ssh://user@host",
                "path": ["good", "bad;hop"]
            }))
            .is_none()
        );
        let blank_id = Remote::from_json(&json!({
            "alias": "node1",
            "endpoint": "ssh://user@host",
            "identity": "   "
        }))
        .unwrap();
        assert!(blank_id.identity.is_none());
    }

    #[test]
    fn target_key_separates_identity_and_path_namespaces() {
        let mut spoofed = fleet_of(&["a"])[0].clone();
        spoofed.identity = Some("path:b".to_string());
        let plain = fleet_of(&["b"])[0].clone();
        assert_ne!(
            Target::direct(&spoofed).key(),
            Target::direct(&plain).key(),
            "identity starting with path: must never collide with unpinned path keys"
        );
    }
}
