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
//! The dial primitive that S3's `fleet --on` runs every subcommand
//! through lives here too. It speaks `ssh://` today; iroh and HTTP
//! endpoints are recorded but not dialled until pass 2's identity code
//! lands. Each dial resolves the auth route when the connection opens,
//! pins the expected host key so a mismatch fails closed as
//! `unreachable` in exactly one attempt, and never writes the secret
//! value to the remotes file, the stats file or a receipt.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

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

Running a subcommand on a remote (`fleet --on <selector> ...`) is a later
slice. ssh endpoints are dialled today; iroh and HTTP endpoints are
recorded and dial as `unreachable` until pass 2's identity code lands.";

/// The alias every pinned host key is filed under in a dial's private
/// known_hosts file (`HostKeyAlias`), so the pin never depends on how
/// the host name resolves.
#[cfg_attr(not(test), allow(dead_code))]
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
struct Store {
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
            "last_seen": self.last_seen,
            "last_outcome": self.last_outcome,
            "last_latency_ms": self.last_latency_ms,
            "total_latency_ms": self.total_latency_ms,
            "mean_latency_ms": self.total_latency_ms.checked_div(self.calls),
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn record(&mut self, result: &DialResult, at: u64) {
        self.calls += 1;
        match result.outcome {
            Outcome::Ok => self.ok += 1,
            Outcome::Failed => self.failed += 1,
            Outcome::Unreachable => self.unreachable += 1,
        }
        // "Last seen" is the last time the peer answered at all.
        if result.outcome != Outcome::Unreachable {
            self.last_seen = Some(at);
        }
        self.last_outcome = Some(result.outcome.as_str().into());
        self.last_latency_ms = Some(result.latency_ms);
        self.total_latency_ms += result.latency_ms;
    }
}

// ---------------------------------------------------------------------
// The dial primitive (S3's `--on` runs through it)
// ---------------------------------------------------------------------

/// A target's outcome, in the D4 vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) enum Outcome {
    Ok,
    Failed,
    Unreachable,
}

impl Outcome {
    #[cfg_attr(not(test), allow(dead_code))]
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::Failed => "failed",
            Outcome::Unreachable => "unreachable",
        }
    }
}

/// One dial's result. `detail` never holds a secret value.
#[derive(Debug, Clone)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct DialResult {
    pub outcome: Outcome,
    pub exit: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub detail: String,
    pub latency_ms: u64,
}

impl DialResult {
    #[cfg_attr(not(test), allow(dead_code))]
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
}

#[cfg_attr(not(test), allow(dead_code))]
/// Resolves an auth route to its value when a connection opens.
pub(crate) type Resolve<'a> = &'a dyn Fn(&str) -> Result<String, String>;

/// How a dial reaches a remote.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Dialer<'a> {
    pub ssh_program: PathBuf,
    pub resolve: Resolve<'a>,
    pub connect_timeout_s: u64,
    /// Where each dial makes its private scratch directory.
    pub scratch_root: PathBuf,
}

/// A dial's private directory (0700) for the pinned known_hosts file
/// and the resolved key; removed when the dial ends, whatever happened.
#[cfg_attr(not(test), allow(dead_code))]
struct Scratch(PathBuf);

#[cfg_attr(not(test), allow(dead_code))]
impl Scratch {
    fn new(root: &Path) -> std::io::Result<Scratch> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir = root.join(format!("fleet-remote-{}-{nanos}", std::process::id()));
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

#[cfg_attr(not(test), allow(dead_code))]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The line the remote shell runs: the caller's context prefix, then
/// remote fleet with the same argv.
#[cfg_attr(not(test), allow(dead_code))]
fn remote_line(ctx_prefix: &str, argv: &[String]) -> String {
    let mut line = format!("{ctx_prefix}fleet");
    for a in argv {
        line.push(' ');
        line.push_str(&shell_quote(a));
    }
    line
}

#[cfg_attr(not(test), allow(dead_code))]
impl Dialer<'_> {
    /// Run `fleet <argv>` on one remote, once. There is no retry and no
    /// fallback route: a host key that does not match the pin ends the
    /// target as `unreachable` after a single ssh attempt.
    pub(crate) fn dial(&self, remote: &Remote, ctx_prefix: &str, argv: &[String]) -> DialResult {
        let endpoint = match Endpoint::parse(&remote.endpoint) {
            Ok(e) => e,
            Err(why) => return DialResult::without_dial(Outcome::Failed, why),
        };
        let Endpoint::Ssh { user, host, port } = endpoint else {
            return DialResult::without_dial(
                Outcome::Unreachable,
                format!(
                    "{} endpoints are recorded but not dialled until pass 2's identity code lands",
                    endpoint.kind()
                ),
            );
        };
        let Some(identity) = remote.identity.as_deref() else {
            return DialResult::without_dial(
                Outcome::Unreachable,
                "no expected identity is pinned, and a dial never trusts a key on first use".into(),
            );
        };
        if let Err(why) = check_identity(
            &Endpoint::Ssh {
                user: None,
                host: host.clone(),
                port,
            },
            identity,
        ) {
            return DialResult::without_dial(Outcome::Failed, why);
        }
        // The auth route resolves now, per connection, before any dial.
        let key = match remote.auth.as_deref() {
            None => None,
            Some(route) => match (self.resolve)(route) {
                Ok(v) => Some(v),
                Err(why) => {
                    return DialResult::without_dial(
                        Outcome::Failed,
                        format!("auth route `{route}` did not resolve: {why}"),
                    );
                }
            },
        };
        let scratch = match Scratch::new(&self.scratch_root) {
            Ok(s) => s,
            Err(e) => {
                return DialResult::without_dial(Outcome::Failed, format!("scratch dir: {e}"));
            }
        };
        let known_hosts =
            match scratch.write("known_hosts", &format!("{HOST_KEY_ALIAS} {identity}\n")) {
                Ok(p) => p,
                Err(e) => {
                    return DialResult::without_dial(Outcome::Failed, format!("known_hosts: {e}"));
                }
            };
        let key_path = match key {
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
        if let Some(p) = port {
            cmd.arg("-p").arg(p.to_string());
        }
        if let Some(u) = &user {
            cmd.arg("-l").arg(u);
        }
        if let Some(k) = &key_path {
            cmd.arg("-i").arg(k).arg("-o").arg("IdentitiesOnly=yes");
        }
        cmd.arg("--").arg(&host).arg(remote_line(ctx_prefix, argv));

        let started = Instant::now();
        let out = cmd.output();
        let latency_ms = started.elapsed().as_millis() as u64;
        drop(scratch);
        let out = match out {
            Ok(o) => o,
            Err(e) => {
                let mut r = DialResult::without_dial(
                    Outcome::Unreachable,
                    format!("{} could not start: {e}", self.ssh_program.display()),
                );
                r.latency_ms = latency_ms;
                return r;
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let exit = out.status.code();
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
#[cfg_attr(not(test), allow(dead_code))]
fn record(store: &Store, alias: &str, result: &DialResult) -> Result<(), String> {
    let mut all = store.load_stats()?;
    all.entry(alias.to_string())
        .or_default()
        .record(result, now_s());
    store.save_stats(&all)
}

/// The dialer S3 uses: the system ssh and fleet's default secret chain.
#[cfg_attr(not(test), allow(dead_code))]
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
}
