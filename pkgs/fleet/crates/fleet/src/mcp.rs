//! `fleet mcp serve --standalone` — design #10405 D1 and D2, slices S1
//! and S2.
//!
//! Fleet itself as a basic MCP server over stdio (newline-delimited
//! JSON-RPC 2.0). The tool list is generated from the registry: one
//! tool per command of every domain this invocation can use (the
//! compiled set, narrowed by the invocation name's profile and by
//! config-disabled domains), named `fleet_<domain>_<verb>` with hyphens
//! folded to underscores. A domain the build cannot run is never
//! listed, so the server cannot advertise what this build cannot do.
//!
//! A call runs the same binary under the same invocation name as a
//! child process (`fleet <domain> <verb> <args…>`, stdin closed) and
//! returns its stdout and stderr as text, with `isError` set on a
//! non-zero exit. There is no exec runtime.
//!
//! S2 (D1 "Optional attach at start", D2): `--attach-id <endpoint>` and
//! `--attach-mcpx <endpoint>` each connect once at start, read
//! `tools/list` and add the far side's tools as `<alias>_<tool>` (D6:
//! aliases `id` and `mcpx`; a second registration of an alias in use
//! gets `_1`, `_2`). An endpoint is a command that speaks MCP on its
//! stdin and stdout (`mcpx serve`, say), started with `sh -c`. Refresh
//! re-pulls `tools/list` from the attached upstreams only, on any of
//! three triggers: an upstream's `notifications/tools/list_changed`,
//! the `fleet_mcp_refresh` tool, and SIGHUP. The merged list is diffed
//! and the client gets one `notifications/tools/list_changed` only when
//! the set changed. Refresh never attaches a provider and nothing is
//! added or removed at runtime (D1 "What it does not do"); an upstream
//! that exits drops out of the list.
//!
//! Not built yet: the default mode that registers into mcpx (it refuses
//! and names `--standalone`; there is no silent fallback), registering
//! fleet on an attached upstream, HTTP endpoints for `--attach-*`, and
//! the loopback HTTP transport.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use fleet_registry::Domain;
use serde_json::{Value, json};

const EXIT_OK: i32 = 0;
const EXIT_USAGE: i32 = 2;
const EXIT_UNAVAILABLE: i32 = 69;

/// Protocol revisions this server speaks. A client asking for one of
/// them gets it back; anything else gets the newest.
const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// The tool a client calls to re-read the attached upstreams (D2). It
/// is listed only when something is attached: with nothing attached
/// there is nothing to refresh.
pub const REFRESH_TOOL: &str = "fleet_mcp_refresh";

/// How long an upstream gets to answer `initialize` and `tools/list`.
const LIST_TIMEOUT: Duration = Duration::from_secs(30);
/// The most `tools/list` pages one refresh reads from one upstream.
const MAX_LIST_PAGES: usize = 1000;
/// How long a forwarded `tools/call` may run.
const CALL_TIMEOUT: Duration = Duration::from_secs(30 * 60);

pub const USAGE: &str = "\
fleet mcp serve --standalone — fleet as an MCP server over stdio (design #10405)

Usage: fleet mcp serve --standalone [--attach-id <endpoint>] [--attach-mcpx <endpoint>]

Speaks newline-delimited JSON-RPC 2.0 (MCP) on stdin/stdout. Tools are
generated from this invocation's effective domain set, one per command,
named fleet_<domain>_<verb>; each takes {\"args\": [string, ...]} and runs
`fleet <domain> <verb> <args...>` with stdin closed.

--attach-id / --attach-mcpx connect once at start to an MCP server and add
its tools as id_<tool> / mcpx_<tool>. The endpoint is a command that speaks
MCP on stdin/stdout (for example `mcpx serve`), run with sh -c. Each flag
may repeat; a second attach under the same alias becomes mcpx_1, mcpx_2.
With an attach, the fleet_mcp_refresh tool and SIGHUP re-read the attached
upstreams, as does an upstream's tools/list_changed notification; the
client gets one tools/list_changed only when the merged list changed.

The default mode (registering into mcpx and forwarding) is not built yet:
`fleet mcp serve` without --standalone refuses (exit 69) rather than
falling back silently.";

/// One generated tool: its MCP name and the argv prefix it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// `[domain]` or `[domain, verb]`.
    pub argv: Vec<String>,
}

/// The tool name for a domain command: `fleet_<domain>[_<verb>]`, with
/// hyphens folded to underscores.
pub fn tool_name(domain: &str, verb: Option<&str>) -> String {
    let mut name = format!("fleet_{domain}");
    if let Some(verb) = verb {
        name.push('_');
        name.push_str(verb);
    }
    name.replace('-', "_")
}

/// Tools for the given (usable) domains. The mcp domain itself is
/// never listed: a server that can start servers is not a tool.
pub fn tools_for<'a>(domains: impl IntoIterator<Item = &'a Domain>) -> Vec<Tool> {
    let mut tools = Vec::new();
    for d in domains {
        if d.name == "mcp" {
            continue;
        }
        if d.subcommands.is_empty() {
            tools.push(Tool {
                name: tool_name(d.name, None),
                description: format!("fleet {}: {}", d.name, d.summary),
                argv: vec![d.name.to_string()],
            });
            continue;
        }
        for verb in d.subcommands {
            tools.push(Tool {
                name: tool_name(d.name, Some(verb)),
                description: format!(
                    "Runs `fleet {} {verb} <args...>`. Domain: {}",
                    d.name, d.summary
                ),
                argv: vec![d.name.to_string(), verb.to_string()],
            });
        }
    }
    tools
}

/// One `--attach-*` request: the default alias (D6) and the endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachSpec {
    pub alias: &'static str,
    pub endpoint: String,
}

/// The parsed `fleet mcp serve` command line.
#[derive(Debug, PartialEq, Eq)]
enum ServeArgs {
    Help,
    Serve {
        standalone: bool,
        attach: Vec<AttachSpec>,
    },
}

fn parse_serve_args<'a>(mut rest: impl Iterator<Item = &'a str>) -> Result<ServeArgs, String> {
    let mut standalone = false;
    let mut attach = Vec::new();
    while let Some(arg) = rest.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--attach-") => (flag, Some(value)),
            _ => (arg, None),
        };
        match flag {
            "--standalone" => standalone = true,
            "-h" | "--help" => return Ok(ServeArgs::Help),
            "--attach-id" | "--attach-mcpx" => {
                let alias = if flag == "--attach-id" { "id" } else { "mcpx" };
                let endpoint = match inline {
                    Some(value) => value.to_string(),
                    None => match rest.next() {
                        Some(next) if next.starts_with('-') => {
                            return Err(format!("{flag} needs an endpoint; got the option {next}"));
                        }
                        Some(next) => next.to_string(),
                        None => return Err(format!("{flag} needs an endpoint")),
                    },
                };
                if endpoint.trim().is_empty() {
                    return Err(format!("{flag} needs a non-empty endpoint"));
                }
                if endpoint.starts_with("http://") || endpoint.starts_with("https://") {
                    return Err(format!(
                        "{flag} {endpoint}: HTTP endpoints are not built yet; pass a command \
                         that speaks MCP on stdin and stdout, such as `mcpx serve`"
                    ));
                }
                attach.push(AttachSpec { alias, endpoint });
            }
            other => {
                return Err(format!(
                    "unexpected argument '{other}' for 'fleet mcp serve'"
                ));
            }
        }
    }
    Ok(ServeArgs::Serve { standalone, attach })
}

/// Entry point for `fleet mcp …`.
pub fn run(args: &[String], tools: Vec<Tool>, invoked_as: &str) -> i32 {
    let mut rest = args.iter().map(String::as_str);
    match rest.next() {
        Some("serve") => {}
        Some("-h") | Some("--help") | Some("help") | None => {
            println!("{USAGE}");
            return EXIT_OK;
        }
        Some(other) => {
            eprintln!("error: 'fleet mcp' has one command, serve; got '{other}'");
            eprintln!();
            eprintln!("{USAGE}");
            return EXIT_USAGE;
        }
    }
    let (standalone, attach) = match parse_serve_args(rest) {
        Ok(ServeArgs::Help) => {
            println!("{USAGE}");
            return EXIT_OK;
        }
        Ok(ServeArgs::Serve { standalone, attach }) => (standalone, attach),
        Err(message) => {
            eprintln!("error: {message}");
            eprintln!();
            eprintln!("{USAGE}");
            return EXIT_USAGE;
        }
    };
    if !standalone {
        eprintln!(
            "fleet mcp serve: the default mode registers fleet into mcpx and forwards, \
             and that mode is not built yet, so no mcpx is reachable from here; there \
             is no silent fallback. Run `fleet mcp serve --standalone` for fleet's own \
             stdio MCP server."
        );
        return EXIT_UNAVAILABLE;
    }

    if !attach.is_empty() {
        install_attach_signals();
    }
    let (events, inbox) = mpsc::channel();
    let mut upstreams: Vec<Box<dyn Upstream>> = Vec::new();
    let mut taken: Vec<String> = Vec::new();
    for spec in &attach {
        let alias = free_alias(spec.alias, &taken);
        match StdioUpstream::attach(&alias, &spec.endpoint, events.clone()) {
            Ok(upstream) => {
                eprintln!(
                    "fleet mcp serve: attached {} as {alias} (`{}`)",
                    spec.alias, spec.endpoint
                );
                taken.push(alias);
                upstreams.push(Box::new(upstream));
            }
            Err(message) => {
                eprintln!(
                    "fleet mcp serve: cannot attach {} (`{}`): {message}",
                    spec.alias, spec.endpoint
                );
                return EXIT_UNAVAILABLE;
            }
        }
    }
    let (server, baseline) = Server::build(tools, upstreams);
    if !baseline.failed.is_empty() {
        for line in &baseline.lines {
            eprintln!("fleet mcp serve: {line}");
        }
        eprintln!(
            "fleet mcp serve: cannot attach {}: the first tools/list failed",
            baseline.failed.join(", ")
        );
        return EXIT_UNAVAILABLE;
    }
    let child_name = invoked_as.to_string();
    serve(
        server,
        move |argv: &[String]| run_child(&child_name, argv),
        events,
        inbox,
    )
}

/// D6: the alias itself when free, else the first free `_1`, `_2`, ….
pub fn free_alias(alias: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == alias) {
        return alias.to_string();
    }
    (1..)
        .map(|n| format!("{alias}_{n}"))
        .find(|candidate| !taken.iter().any(|t| t == candidate))
        .expect("an unbounded suffix range always has a free name")
}

/// What one tool call produced.
pub struct CallOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

fn run_child(invoked_as: &str, argv: &[String]) -> Result<CallOutput, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate fleet: {e}"))?;
    let mut command = Command::new(exe);
    // Same invocation name, so a profile ceiling (fleet-serve, …)
    // narrows the child exactly as it narrowed this server.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.arg0(invoked_as);
    }
    let output = command
        .args(argv)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("cannot run fleet: {e}"))?;
    Ok(CallOutput {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// What the serve loop waits on: client lines and upstream news.
pub enum Event {
    ClientLine(String),
    ClientClosed,
    ClientFailed(String),
    /// An upstream sent `notifications/tools/list_changed`.
    UpstreamChanged,
    /// An upstream's stdout reached end of file.
    UpstreamClosed(String),
}

static SIGHUP_SEEN: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_sighup(_signal: libc::c_int) {
    SIGHUP_SEEN.store(true, Ordering::SeqCst);
}

/// Signals once something is attached. SIGHUP is a refresh trigger
/// (D2). SIGPIPE is ignored: main restores its default disposition,
/// and an upstream that exits between a liveness check and a write
/// must fail that one request, not kill the server. Without an attach
/// both keep their defaults.
fn install_attach_signals() {
    #[cfg(unix)]
    {
        let handler: extern "C" fn(libc::c_int) = on_sighup;
        // SAFETY: the handler only stores to an atomic, which is
        // async-signal-safe; SIG_IGN is a plain disposition change.
        unsafe {
            libc::signal(libc::SIGHUP, handler as libc::sighandler_t);
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        }
    }
}

/// The stdio loop: one JSON-RPC message per line in, one response per
/// request out, plus `list_changed` when the merged list changed. Ends
/// cleanly at end of input.
fn serve(
    mut server: Server,
    runner: impl Fn(&[String]) -> Result<CallOutput, String>,
    events: mpsc::Sender<Event>,
    inbox: mpsc::Receiver<Event>,
) -> i32 {
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let event = match line {
                Ok(line) => Event::ClientLine(line),
                Err(e) => {
                    let _ = events.send(Event::ClientFailed(e.to_string()));
                    return;
                }
            };
            if events.send(event).is_err() {
                return;
            }
        }
        let _ = events.send(Event::ClientClosed);
    });
    let stdout = std::io::stdout();
    let emit = |message: &Value| -> bool {
        let mut out = stdout.lock();
        serde_json::to_writer(&mut out, message)
            .map_err(std::io::Error::other)
            .and_then(|()| out.write_all(b"\n"))
            .and_then(|()| out.flush())
            .is_ok()
    };
    loop {
        match inbox.recv_timeout(Duration::from_millis(200)) {
            Ok(Event::ClientLine(line)) => {
                if line.trim().is_empty() {
                    continue;
                }
                if let Some(response) = server.handle_line(&line, &runner) {
                    if !emit(&response) {
                        // The client went away; nothing left to answer.
                        return EXIT_OK;
                    }
                }
            }
            Ok(Event::ClientClosed) => return EXIT_OK,
            Ok(Event::ClientFailed(e)) => {
                eprintln!("fleet mcp serve: reading stdin: {e}");
                return 1;
            }
            Ok(Event::UpstreamChanged) => {
                server.refresh();
            }
            Ok(Event::UpstreamClosed(alias)) => {
                eprintln!("fleet mcp serve: upstream {alias} exited; its tools are withdrawn");
                server.refresh();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return EXIT_OK,
        }
        if SIGHUP_SEEN.swap(false, Ordering::SeqCst) {
            server.refresh();
        }
        if let Some(notification) = server.take_notification() {
            if !emit(&notification) {
                return EXIT_OK;
            }
        }
    }
}

/// Why a forwarded call did not produce a result.
#[derive(Debug, Clone, PartialEq)]
pub enum UpstreamError {
    /// The upstream answered with a JSON-RPC error object.
    Rpc(Value),
    /// The upstream did not answer: it exited, timed out or the pipe
    /// broke.
    Transport(String),
}

/// An attached MCP server, as the standalone server sees it.
pub trait Upstream {
    fn alias(&self) -> &str;
    fn alive(&self) -> bool;
    /// The upstream's full tool list, pages joined.
    fn list_tools(&self) -> Result<Vec<Value>, String>;
    fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, UpstreamError>;
}

/// One upstream tool on the merged list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Remote {
    upstream: usize,
    original: String,
}

pub struct Server {
    tools: Vec<Tool>,
    by_name: BTreeMap<String, usize>,
    upstreams: Vec<Box<dyn Upstream>>,
    /// Each upstream's last successful `tools/list`, as it sent it.
    inventories: Vec<Vec<Value>>,
    /// Upstream tools as listed, renamed to `<alias>_<tool>`, sorted
    /// by name.
    remote_list: Vec<Value>,
    remote: BTreeMap<String, Remote>,
    /// The client sent `notifications/initialized`, so notifications
    /// may go out.
    client_ready: bool,
    /// The merged list changed and the client has not been told.
    changed_unsent: bool,
}

/// What a refresh saw, per upstream and overall.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshReport {
    pub lines: Vec<String>,
    pub changed: bool,
    /// Aliases whose list could not be read this time.
    pub failed: Vec<String>,
}

impl Server {
    pub fn new(tools: Vec<Tool>) -> Server {
        Server::with_upstreams(tools, Vec::new())
    }

    /// A server with upstreams attached at start. Their first lists
    /// are the baseline: nothing is announced for them.
    pub fn with_upstreams(tools: Vec<Tool>, upstreams: Vec<Box<dyn Upstream>>) -> Server {
        Server::build(tools, upstreams).0
    }

    /// As [`Server::with_upstreams`], also returning the baseline
    /// refresh, so a start can refuse an upstream whose first list
    /// failed.
    pub fn build(tools: Vec<Tool>, upstreams: Vec<Box<dyn Upstream>>) -> (Server, RefreshReport) {
        let by_name = tools
            .iter()
            .enumerate()
            .map(|(i, t)| (t.name.clone(), i))
            .collect();
        let inventories = vec![Vec::new(); upstreams.len()];
        let mut server = Server {
            tools,
            by_name,
            upstreams,
            inventories,
            remote_list: Vec::new(),
            remote: BTreeMap::new(),
            client_ready: false,
            changed_unsent: false,
        };
        let report = server.refresh();
        server.changed_unsent = false;
        (server, report)
    }

    /// The aliases attached at start, in order. Refresh never changes
    /// this set (D2).
    pub fn attached(&self) -> Vec<String> {
        self.upstreams
            .iter()
            .map(|u| u.alias().to_string())
            .collect()
    }

    /// Re-read `tools/list` from every attached, live upstream and
    /// rebuild the merged list. An upstream whose list cannot be read
    /// keeps its last successful list; one that has exited loses it.
    /// The merged list is sorted by name, and a change is a change of
    /// any published tool or of the upstream a name routes to.
    pub fn refresh(&mut self) -> RefreshReport {
        let mut lines = Vec::new();
        let mut failed = Vec::new();
        for (index, upstream) in self.upstreams.iter().enumerate() {
            let alias = upstream.alias();
            if !upstream.alive() {
                if !self.inventories[index].is_empty() {
                    lines.push(format!("{alias}: exited; tools withdrawn"));
                }
                self.inventories[index].clear();
                continue;
            }
            match upstream.list_tools() {
                Ok(tools) => self.inventories[index] = tools,
                Err(e) => {
                    lines.push(format!("{alias}: list failed ({e}); kept its last list"));
                    failed.push(alias.to_string());
                }
            }
        }
        let mut list = Vec::new();
        let mut remote = BTreeMap::new();
        for (index, upstream) in self.upstreams.iter().enumerate() {
            let alias = upstream.alias();
            let mut count = 0;
            for tool in &self.inventories[index] {
                let Some(original) = tool.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let name = format!("{alias}_{original}");
                if self.by_name.contains_key(&name)
                    || name == REFRESH_TOOL
                    || remote.contains_key(&name)
                {
                    lines.push(format!(
                        "{alias}: skipped {original} (name {name} is taken)"
                    ));
                    continue;
                }
                let mut tool = tool.clone();
                tool["name"] = json!(name);
                if tool.get("inputSchema").is_none() {
                    tool["inputSchema"] = json!({ "type": "object" });
                }
                remote.insert(
                    name,
                    Remote {
                        upstream: index,
                        original: original.to_string(),
                    },
                );
                list.push(tool);
                count += 1;
            }
            lines.push(format!("{alias}: {count} tools"));
        }
        list.sort_by(|a, b| {
            let name = |t: &Value| t["name"].as_str().unwrap_or_default().to_string();
            name(a).cmp(&name(b))
        });
        let changed = list != self.remote_list || remote != self.remote;
        if changed {
            self.changed_unsent = true;
        }
        self.remote_list = list;
        self.remote = remote;
        RefreshReport {
            lines,
            changed,
            failed,
        }
    }

    /// The `list_changed` notification, once per change, and only after
    /// the client is ready for notifications.
    pub fn take_notification(&mut self) -> Option<Value> {
        if !(self.client_ready && self.changed_unsent) {
            return None;
        }
        self.changed_unsent = false;
        Some(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))
    }

    /// Answer one line. `None` for notifications (and responses a
    /// client sends us), which get no reply.
    pub fn handle_line(
        &mut self,
        line: &str,
        runner: &impl Fn(&[String]) -> Result<CallOutput, String>,
    ) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        let Some(object) = message.as_object() else {
            return Some(error(
                Value::Null,
                -32600,
                "invalid request: expected one JSON-RPC object per line",
            ));
        };
        let id = object.get("id").cloned();
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            // A response (result/error) from the client: nothing to say.
            return match id {
                Some(_) if object.contains_key("result") || object.contains_key("error") => None,
                Some(id) => Some(error(id, -32600, "invalid request: no method")),
                None => None,
            };
        };
        if method == "notifications/initialized" {
            self.client_ready = true;
        }
        // Notifications (no id) never get a reply.
        let id = id?;
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        Some(match method {
            "initialize" => success(id, self.initialize(&params)),
            "ping" => success(id, json!({})),
            "tools/list" => success(id, self.list()),
            "tools/call" => match self.call(&params, runner) {
                Ok(result) => success(id, result),
                Err(CallError::Invalid(message)) => error(id, -32602, &message),
                Err(CallError::Upstream(object)) => {
                    json!({ "jsonrpc": "2.0", "id": id, "error": object })
                }
            },
            other => error(id, -32601, &format!("method not found: {other}")),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str);
        let version = asked
            .filter(|v| PROTOCOL_VERSIONS.contains(v))
            .unwrap_or(PROTOCOL_VERSIONS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": true } },
            "serverInfo": { "name": "fleet", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Each fleet_* tool runs one fleet command: pass its remaining \
                arguments as {\"args\": [...]}. Pass [\"--help\"] for a command's usage. \
                Tools named <alias>_<tool> come from an attached MCP server.",
        })
    }

    pub fn list(&self) -> Value {
        let mut tools: Vec<Value> = self
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "args": {
                                "type": "array",
                                "items": { "type": "string" },
                                "description": format!(
                                    "Arguments after `fleet {}`.", t.argv.join(" ")
                                ),
                            }
                        },
                        "additionalProperties": false,
                    },
                })
            })
            .collect();
        if !self.upstreams.is_empty() {
            tools.push(json!({
                "name": REFRESH_TOOL,
                "description": "Re-read tools/list from the MCP servers attached at start \
                    and announce a change. Never attaches a new server.",
                "inputSchema": { "type": "object", "additionalProperties": false },
            }));
        }
        tools.extend(self.remote_list.iter().cloned());
        json!({ "tools": tools })
    }

    fn call(
        &mut self,
        params: &Value,
        runner: &impl Fn(&[String]) -> Result<CallOutput, String>,
    ) -> Result<Value, CallError> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| CallError::Invalid("tools/call needs a tool name".to_string()))?;
        if name == REFRESH_TOOL && !self.upstreams.is_empty() {
            let report = self.refresh();
            let mut text = report.lines.join("\n");
            text.push_str(if report.changed {
                "\nlist changed"
            } else {
                "\nlist unchanged"
            });
            return Ok(json!({ "content": [{ "type": "text", "text": text }], "isError": false }));
        }
        if let Some(entry) = self.remote.get(name) {
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let upstream = &self.upstreams[entry.upstream];
            return match upstream.call_tool(&entry.original, arguments) {
                Ok(result) => Ok(result),
                Err(UpstreamError::Rpc(object)) => Err(CallError::Upstream(object)),
                Err(UpstreamError::Transport(message)) => Ok(json!({
                    "content": [{
                        "type": "text",
                        "text": format!("{}: {message}", upstream.alias()),
                    }],
                    "isError": true,
                })),
            };
        }
        let tool = self
            .by_name
            .get(name)
            .map(|&i| &self.tools[i])
            .ok_or_else(|| CallError::Invalid(format!("unknown tool: {name}")))?;
        let mut argv = tool.argv.clone();
        match params.get("arguments").and_then(|a| a.get("args")) {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) => {
                for item in items {
                    let arg = item.as_str().ok_or_else(|| {
                        CallError::Invalid(format!("{name}: every entry of args must be a string"))
                    })?;
                    argv.push(arg.to_string());
                }
            }
            Some(_) => {
                return Err(CallError::Invalid(format!(
                    "{name}: args must be an array of strings"
                )));
            }
        }
        Ok(match runner(&argv) {
            Ok(out) => {
                let mut content = Vec::new();
                if !out.stdout.is_empty() {
                    content.push(json!({ "type": "text", "text": out.stdout }));
                }
                if !out.stderr.is_empty() {
                    content.push(
                        json!({ "type": "text", "text": format!("stderr:\n{}", out.stderr) }),
                    );
                }
                if out.code != 0 {
                    content.push(
                        json!({ "type": "text", "text": format!("exit status: {}", out.code) }),
                    );
                }
                if content.is_empty() {
                    content.push(json!({ "type": "text", "text": "" }));
                }
                json!({ "content": content, "isError": out.code != 0 })
            }
            Err(message) => json!({
                "content": [{ "type": "text", "text": message }],
                "isError": true,
            }),
        })
    }
}

enum CallError {
    /// Bad request from the client: `-32602`.
    Invalid(String),
    /// An upstream's own JSON-RPC error object, passed through.
    Upstream(Value),
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

type Pending = Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>;
type SharedStdin = Arc<Mutex<Option<ChildStdin>>>;

/// An upstream MCP server run as a child, spoken to over its stdin and
/// stdout. Request ids count up from 1: `initialize` is 1, the first
/// `tools/list` is 2.
pub struct StdioUpstream {
    alias: String,
    child: Mutex<Child>,
    stdin: SharedStdin,
    next_id: AtomicU64,
    pending: Pending,
    alive: Arc<AtomicBool>,
}

impl StdioUpstream {
    /// Start `endpoint` with `sh -c`, run the MCP handshake and leave a
    /// reader thread that answers pings, routes responses and reports
    /// `list_changed` and end of file on `events`.
    pub fn attach(
        alias: &str,
        endpoint: &str,
        events: mpsc::Sender<Event>,
    ) -> Result<StdioUpstream, String> {
        let mut command = Command::new("sh");
        // Its own process group, so shutdown reaches whatever the
        // shell started, not only the shell.
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command
            .arg("-c")
            .arg(endpoint)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("cannot start: {e}"))?;
        let stdin: SharedStdin = Arc::new(Mutex::new(child.stdin.take()));
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("no stdout pipe".to_string());
        };
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        {
            let alias = alias.to_string();
            let stdin = Arc::clone(&stdin);
            let pending = Arc::clone(&pending);
            let alive = Arc::clone(&alive);
            std::thread::spawn(move || read_upstream(alias, stdout, stdin, pending, alive, events));
        }
        let upstream = StdioUpstream {
            alias: alias.to_string(),
            child: Mutex::new(child),
            stdin,
            next_id: AtomicU64::new(1),
            pending,
            alive,
        };
        let init = upstream
            .request(
                "initialize",
                json!({
                    "protocolVersion": PROTOCOL_VERSIONS[0],
                    "capabilities": {},
                    "clientInfo": { "name": "fleet", "version": env!("CARGO_PKG_VERSION") },
                }),
                LIST_TIMEOUT,
            )
            .map_err(|e| match e {
                UpstreamError::Rpc(object) => format!("initialize refused: {object}"),
                UpstreamError::Transport(message) => format!("initialize: {message}"),
            })?;
        let spoken = init.get("protocolVersion").and_then(Value::as_str);
        if !spoken.is_some_and(|v| PROTOCOL_VERSIONS.contains(&v)) {
            return Err(format!(
                "initialize answered protocol {}, and fleet speaks {}",
                spoken.unwrap_or("(none)"),
                PROTOCOL_VERSIONS.join(", ")
            ));
        }
        upstream
            .send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .map_err(|e| format!("initialized: {e}"))?;
        Ok(upstream)
    }

    fn send(&self, message: &Value) -> Result<(), String> {
        write_line(&self.stdin, message)
    }

    fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, UpstreamError> {
        if !self.alive() {
            return Err(UpstreamError::Transport("exited".to_string()));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (reply_to, reply) = mpsc::channel();
        lock(&self.pending).insert(id, reply_to);
        // The reader marks the upstream dead before it clears pending,
        // so a sender registered after that clear is caught here.
        if !self.alive() {
            lock(&self.pending).remove(&id);
            return Err(UpstreamError::Transport("exited".to_string()));
        }
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if let Err(e) = self.send(&message) {
            lock(&self.pending).remove(&id);
            return Err(UpstreamError::Transport(e));
        }
        match reply.recv_timeout(timeout) {
            Ok(response) => match response.get("error") {
                Some(object) => Err(UpstreamError::Rpc(object.clone())),
                None => Ok(response.get("result").cloned().unwrap_or(Value::Null)),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&id);
                Err(UpstreamError::Transport(format!(
                    "{method} timed out after {}s",
                    timeout.as_secs()
                )))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(UpstreamError::Transport(format!("exited during {method}")))
            }
        }
    }
}

impl Upstream for StdioUpstream {
    fn alias(&self) -> &str {
        &self.alias
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn list_tools(&self) -> Result<Vec<Value>, String> {
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..MAX_LIST_PAGES {
            let params = match &cursor {
                Some(cursor) => json!({ "cursor": cursor }),
                None => json!({}),
            };
            let page = self
                .request("tools/list", params, LIST_TIMEOUT)
                .map_err(|e| match e {
                    UpstreamError::Rpc(object) => format!("tools/list refused: {object}"),
                    UpstreamError::Transport(message) => message,
                })?;
            match page.get("tools") {
                Some(Value::Array(items)) => tools.extend(items.iter().cloned()),
                _ => return Err("tools/list answered without a tools array".to_string()),
            }
            match page.get("nextCursor").and_then(Value::as_str) {
                Some(next) if !next.is_empty() => {
                    if !seen.insert(next.to_string()) {
                        return Err(format!("tools/list repeated the cursor {next}"));
                    }
                    cursor = Some(next.to_string());
                }
                _ => return Ok(tools),
            }
        }
        Err(format!("tools/list ran past {MAX_LIST_PAGES} pages"))
    }

    fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, UpstreamError> {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
            CALL_TIMEOUT,
        )
    }
}

impl Drop for StdioUpstream {
    fn drop(&mut self) {
        // Closing stdin asks a well-behaved server to exit. Then the
        // endpoint's process group gets SIGTERM, a second to go, and
        // SIGKILL, so nothing the endpoint started outlives the server.
        lock(&self.stdin).take();
        let mut child = lock(&self.child);
        let exited = |child: &mut Child, wait: Duration| -> bool {
            let deadline = Instant::now() + wait;
            loop {
                if !matches!(child.try_wait(), Ok(None)) {
                    return true;
                }
                if Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let _ = exited(&mut child, Duration::from_millis(200));
        #[cfg(unix)]
        {
            // The group id is the shell's pid; the kernel does not hand
            // that pid out again while the group has members.
            let group = -(child.id() as libc::pid_t);
            // SAFETY: kill(2) on our own child's process group.
            unsafe {
                libc::kill(group, libc::SIGTERM);
            }
            let _ = exited(&mut child, Duration::from_secs(1));
            unsafe {
                libc::kill(group, libc::SIGKILL);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write_line(stdin: &SharedStdin, message: &Value) -> Result<(), String> {
    let mut guard = lock(stdin);
    let pipe = guard.as_mut().ok_or("stdin is closed")?;
    let mut line = serde_json::to_vec(message).map_err(|e| e.to_string())?;
    line.push(b'\n');
    pipe.write_all(&line)
        .and_then(|()| pipe.flush())
        .map_err(|e| e.to_string())
}

/// The reader thread of one upstream: route responses to their waiting
/// request, answer the upstream's own requests (`ping`; anything else
/// is `-32601`), report `list_changed`, and report end of file.
fn read_upstream(
    alias: String,
    stdout: std::process::ChildStdout,
    stdin: SharedStdin,
    pending: Pending,
    alive: Arc<AtomicBool>,
    events: mpsc::Sender<Event>,
) {
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(e) => {
                eprintln!("fleet mcp serve: {alias} sent a line that is not JSON ({e})");
                continue;
            }
        };
        match (
            message.get("method").and_then(Value::as_str),
            message.get("id"),
        ) {
            (Some(method), Some(id)) => {
                let answer = if method == "ping" {
                    success(id.clone(), json!({}))
                } else {
                    error(id.clone(), -32601, &format!("method not found: {method}"))
                };
                let _ = write_line(&stdin, &answer);
            }
            (Some("notifications/tools/list_changed"), None) => {
                let _ = events.send(Event::UpstreamChanged);
            }
            (Some(_), None) => {}
            (None, Some(id)) => {
                let waiting = id.as_u64().and_then(|id| lock(&pending).remove(&id));
                if let Some(reply_to) = waiting {
                    let _ = reply_to.send(message);
                }
            }
            (None, None) => {}
        }
    }
    alive.store(false, Ordering::SeqCst);
    // Dropping the senders wakes every waiting request with an error.
    lock(&pending).clear();
    let _ = events.send(Event::UpstreamClosed(alias));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn domain(name: &'static str, subcommands: &'static [&'static str]) -> Domain {
        Domain {
            name,
            summary: "s",
            capabilities: &[],
            primary: fleet_registry::Capability::ProxyConnect,
            aliases: &[],
            subcommands,
        }
    }

    fn echo(argv: &[String]) -> Result<CallOutput, String> {
        Ok(CallOutput {
            code: if argv.iter().any(|a| a == "fail") {
                3
            } else {
                0
            },
            stdout: argv.join(" "),
            stderr: String::new(),
        })
    }

    fn fleet_tools() -> Vec<Tool> {
        let domains = [
            domain("dispatch-test", &["scan", "submit"]),
            domain("host", &[]),
            domain("mcp", &["serve"]),
        ];
        tools_for(domains.iter())
    }

    fn server() -> Server {
        Server::new(fleet_tools())
    }

    /// An in-process upstream whose list the test edits.
    struct Fake {
        alias: String,
        tools: Rc<RefCell<Vec<&'static str>>>,
        alive: Rc<RefCell<bool>>,
    }

    impl Upstream for Fake {
        fn alias(&self) -> &str {
            &self.alias
        }
        fn alive(&self) -> bool {
            *self.alive.borrow()
        }
        fn list_tools(&self) -> Result<Vec<Value>, String> {
            Ok(self
                .tools
                .borrow()
                .iter()
                .map(|name| json!({ "name": name, "description": "d" }))
                .collect())
        }
        fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, UpstreamError> {
            if name == "refuse" {
                return Err(UpstreamError::Rpc(
                    json!({ "code": -32000, "message": "no" }),
                ));
            }
            Ok(json!({ "content": [{ "type": "text", "text": format!("{name} {arguments}") }] }))
        }
    }

    fn fake(alias: &str, tools: &Rc<RefCell<Vec<&'static str>>>) -> Box<dyn Upstream> {
        Box::new(Fake {
            alias: alias.to_string(),
            tools: Rc::clone(tools),
            alive: Rc::new(RefCell::new(true)),
        })
    }

    fn names(server: &Server) -> Vec<String> {
        server.list()["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn names_fold_hyphens_and_skip_the_mcp_domain() {
        let names: Vec<_> = server().tools.iter().map(|t| t.name.clone()).collect();
        assert_eq!(
            names,
            [
                "fleet_dispatch_test_scan",
                "fleet_dispatch_test_submit",
                "fleet_host"
            ]
        );
    }

    #[test]
    fn initialize_declares_list_changed_and_echoes_a_known_version() {
        let reply = server()
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(
            reply["result"]["capabilities"]["tools"]["listChanged"],
            true
        );
        let reply = server()
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[test]
    fn notifications_get_no_reply_and_unknown_methods_are_32601() {
        let mut s = server();
        assert!(
            s.handle_line(
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                &echo
            )
            .is_none()
        );
        let reply = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":"x","method":"resources/list"}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(reply["error"]["code"], -32601);
        assert_eq!(reply["id"], "x");
        let reply = s.handle_line("not json", &echo).unwrap();
        assert_eq!(reply["error"]["code"], -32700);
    }

    #[test]
    fn call_runs_the_command_and_marks_failures() {
        let mut s = server();
        let ok = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"fleet_dispatch_test_scan","arguments":{"args":["--json"]}}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(ok["result"]["isError"], false);
        assert_eq!(
            ok["result"]["content"][0]["text"],
            "dispatch-test scan --json"
        );
        let bad = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"fleet_host","arguments":{"args":["fail"]}}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        let unknown = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"fleet_mcp_serve"}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(unknown["error"]["code"], -32602);
        let typed = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"fleet_host","arguments":{"args":[1]}}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(typed["error"]["code"], -32602);
    }

    #[test]
    fn no_attach_lists_no_refresh_tool() {
        assert!(!names(&server()).iter().any(|n| n == REFRESH_TOOL));
    }

    #[test]
    fn second_registration_of_an_alias_gets_a_suffix() {
        let mut taken = Vec::new();
        for _ in 0..3 {
            let alias = free_alias("mcpx", &taken);
            taken.push(alias);
        }
        assert_eq!(taken, ["mcpx", "mcpx_1", "mcpx_2"]);
        assert_eq!(free_alias("id", &taken), "id");
    }

    #[test]
    fn parse_attach_flags() {
        assert_eq!(
            parse_serve_args(
                [
                    "--standalone",
                    "--attach-mcpx",
                    "mcpx serve",
                    "--attach-id=id mcp"
                ]
                .into_iter()
            ),
            Ok(ServeArgs::Serve {
                standalone: true,
                attach: vec![
                    AttachSpec {
                        alias: "mcpx",
                        endpoint: "mcpx serve".to_string()
                    },
                    AttachSpec {
                        alias: "id",
                        endpoint: "id mcp".to_string()
                    },
                ],
            })
        );
        assert!(parse_serve_args(["--attach-id"].into_iter()).is_err());
        let http = parse_serve_args(["--attach-mcpx", "http://127.0.0.1:1/mcp"].into_iter());
        assert!(
            http.unwrap_err()
                .contains("HTTP endpoints are not built yet")
        );
    }

    #[test]
    fn upstream_tools_are_prefixed_and_calls_are_forwarded() {
        let tools = Rc::new(RefCell::new(vec!["read", "refuse"]));
        let alive = Rc::new(RefCell::new(true));
        let upstream = Fake {
            alias: "mcpx".to_string(),
            tools: Rc::clone(&tools),
            alive: Rc::clone(&alive),
        };
        let mut s = Server::with_upstreams(fleet_tools(), vec![Box::new(upstream)]);
        let listed = names(&s);
        assert!(listed.contains(&REFRESH_TOOL.to_string()));
        assert!(listed.contains(&"mcpx_read".to_string()));
        let reply = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"mcpx_read","arguments":{"path":"a"}}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(
            reply["result"]["content"][0]["text"],
            r#"read {"path":"a"}"#
        );
        let refused = s
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"mcpx_refuse"}}"#,
                &echo,
            )
            .unwrap();
        assert_eq!(refused["error"]["code"], -32000);
        // An upstream that exited takes its tools with it.
        *alive.borrow_mut() = false;
        assert!(s.refresh().changed);
        assert!(!names(&s).iter().any(|n| n.starts_with("mcpx_")));
    }

    #[test]
    fn one_notification_per_real_change_and_none_before_the_client_is_ready() {
        let tools = Rc::new(RefCell::new(vec!["a"]));
        let mut s = Server::with_upstreams(fleet_tools(), vec![fake("mcpx", &tools)]);
        // The start-time list is the baseline: nothing to announce.
        assert!(s.take_notification().is_none());
        tools.borrow_mut().push("b");
        assert!(s.refresh().changed);
        // Not before the client finished its handshake.
        assert!(s.take_notification().is_none());
        s.handle_line(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            &echo,
        );
        assert!(!s.refresh().changed);
        assert!(s.take_notification().is_some());
        assert!(s.take_notification().is_none());
    }

    #[test]
    fn refresh_keeps_the_attached_set() {
        let tools = Rc::new(RefCell::new(vec!["a"]));
        let mut s = Server::with_upstreams(fleet_tools(), vec![fake("mcpx", &tools)]);
        let before = s.attached();
        let reply = s
            .handle_line(
                &format!(
                    r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{REFRESH_TOOL}"}}}}"#
                ),
                &echo,
            )
            .unwrap();
        assert_eq!(reply["result"]["isError"], false);
        assert_eq!(s.attached(), before);
        assert_eq!(before, ["mcpx"]);
    }
}
