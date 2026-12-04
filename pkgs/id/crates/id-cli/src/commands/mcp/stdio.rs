//! Stdio endpoints for `id mcp serve` (design #10405 D3, slice S3c).
//!
//! The operator names local MCP servers with `--stdio NAME=COMMAND`. Each
//! one is the target `stdio:NAME`. [`StdioEndpoints`] resolves only those
//! configured names, so a runtime `id_mcp_attach` can attach a name the
//! operator chose but can never start a command of its own.
//!
//! [`StdioEndpointClient`] starts each endpoint's command with `sh -c` the
//! first time it is needed, runs the MCP handshake, and keeps the child for
//! later calls. A child that has exited is started again on the next use.
//! When the client was built [`StdioEndpointClient::with_change_signal`],
//! an endpoint's own `notifications/tools/list_changed` calls that signal,
//! so the gateway can re-read tool lists and tell its client.
//! Dropping the client closes every child's stdin, then stops its process
//! group.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use id_caps::mcp_attach::{McpPublicationResolver, McpResolution};
use id_caps::mcp_gateway::{McpEndpointClient, McpUpstreamError, PROTOCOL_VERSIONS};
use serde_json::{Value, json};

/// The target prefix for a configured stdio endpoint.
pub const STDIO_PREFIX: &str = "stdio:";

const LIST_TIMEOUT: Duration = Duration::from_secs(30);
const CALL_TIMEOUT: Duration = Duration::from_mins(30);
const MAX_LIST_PAGES: usize = 1000;
const NAME_MAX: usize = 64;

/// The configured stdio endpoints, by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StdioEndpoints {
    commands: BTreeMap<String, String>,
}

impl StdioEndpoints {
    /// Parse `--stdio NAME=COMMAND` values. A name is 1 to 64 characters
    /// of `[A-Za-z0-9_-]`, names are unique, and the command is not empty.
    ///
    /// # Errors
    ///
    /// A message naming the first value that breaks one of those rules.
    pub fn parse<I, S>(values: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut commands = BTreeMap::new();
        for value in values {
            let value = value.as_ref();
            let Some((name, command)) = value.split_once('=') else {
                return Err(format!("--stdio {value:?} is not NAME=COMMAND"));
            };
            let name = name.trim();
            let command = command.trim();
            if name.is_empty()
                || name.len() > NAME_MAX
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(format!(
                    "--stdio name {name:?} must be 1 to {NAME_MAX} characters of letters, digits, '_' or '-'"
                ));
            }
            if command.is_empty() {
                return Err(format!("--stdio {name} has an empty command"));
            }
            if commands
                .insert(name.to_owned(), command.to_owned())
                .is_some()
            {
                return Err(format!("--stdio name {name} is given twice"));
            }
        }
        Ok(Self { commands })
    }

    /// The attach target for every configured name, in name order.
    #[must_use]
    pub fn targets(&self) -> Vec<String> {
        self.commands
            .keys()
            .map(|name| format!("{STDIO_PREFIX}{name}"))
            .collect()
    }

    /// The command configured for `name`.
    #[must_use]
    pub fn command(&self, name: &str) -> Option<&str> {
        self.commands.get(name).map(String::as_str)
    }
}

impl McpPublicationResolver for StdioEndpoints {
    fn resolve(&self, target: &str) -> McpResolution {
        match target.strip_prefix(STDIO_PREFIX) {
            Some(name) if self.commands.contains_key(name) => McpResolution::Mcp {
                endpoint: name.to_owned(),
            },
            Some(name) => McpResolution::Unresolved {
                reason: format!("no stdio endpoint named {name} is configured"),
            },
            None => McpResolution::Unresolved {
                reason: format!("graph publication resolution is not configured for {target}"),
            },
        }
    }
}

/// Called when an endpoint says its tool list changed.
#[derive(Clone)]
pub struct ChangeSignal(Arc<dyn Fn() + Send + Sync>);

impl ChangeSignal {
    /// A signal that runs `notify`.
    pub fn new(notify: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(notify))
    }

    fn raise(&self) {
        (self.0)();
    }
}

impl std::fmt::Debug for ChangeSignal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ChangeSignal")
    }
}

/// Talks to configured stdio endpoints, one child per endpoint name.
#[derive(Debug)]
pub struct StdioEndpointClient {
    endpoints: StdioEndpoints,
    sessions: Mutex<HashMap<String, Arc<StdioSession>>>,
    on_change: Option<ChangeSignal>,
}

impl StdioEndpointClient {
    /// A client for `endpoints`. Nothing starts until first use.
    #[must_use]
    pub fn new(endpoints: StdioEndpoints) -> Self {
        Self {
            endpoints,
            sessions: Mutex::new(HashMap::new()),
            on_change: None,
        }
    }

    /// A client for `endpoints` that raises `on_change` whenever one of
    /// them sends `notifications/tools/list_changed`.
    #[must_use]
    pub fn with_change_signal(endpoints: StdioEndpoints, on_change: ChangeSignal) -> Self {
        Self {
            on_change: Some(on_change),
            ..Self::new(endpoints)
        }
    }

    /// The live session for `endpoint`, started now if there is none or
    /// the last one exited.
    fn session(&self, endpoint: &str) -> Result<Arc<StdioSession>, String> {
        let mut sessions = lock(&self.sessions);
        if let Some(session) = sessions.get(endpoint)
            && session.alive()
        {
            return Ok(Arc::clone(session));
        }
        sessions.remove(endpoint);
        let command = self
            .endpoints
            .command(endpoint)
            .ok_or_else(|| format!("no stdio endpoint named {endpoint} is configured"))?;
        let session = Arc::new(
            StdioSession::start(command, self.on_change.clone())
                .map_err(|e| format!("stdio endpoint {endpoint}: {e}"))?,
        );
        sessions.insert(endpoint.to_owned(), Arc::clone(&session));
        Ok(session)
    }
}

impl McpEndpointClient for StdioEndpointClient {
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
        let session = self.session(endpoint)?;
        let mut tools = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen = std::collections::HashSet::new();
        for _ in 0..MAX_LIST_PAGES {
            let params = cursor
                .as_ref()
                .map_or_else(|| json!({}), |cursor| json!({ "cursor": cursor }));
            let page = session
                .request("tools/list", &params, LIST_TIMEOUT)
                .map_err(|e| match e {
                    McpUpstreamError::Rpc(object) => format!("tools/list refused: {object}"),
                    McpUpstreamError::Transport(message) => message,
                })?;
            match page.get("tools") {
                Some(Value::Array(items)) => tools.extend(items.iter().cloned()),
                _ => return Err("tools/list answered without a tools array".to_owned()),
            }
            match page.get("nextCursor").and_then(Value::as_str) {
                Some(next) if !next.is_empty() => {
                    if !seen.insert(next.to_owned()) {
                        return Err(format!("tools/list repeated the cursor {next}"));
                    }
                    cursor = Some(next.to_owned());
                }
                _ => return Ok(tools),
            }
        }
        Err(format!("tools/list ran past {MAX_LIST_PAGES} pages"))
    }

    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        let session = self
            .session(endpoint)
            .map_err(McpUpstreamError::Transport)?;
        session.request(
            "tools/call",
            &json!({ "name": tool, "arguments": arguments }),
            CALL_TIMEOUT,
        )
    }
}

type SharedStdin = Arc<Mutex<Option<ChildStdin>>>;
type Pending = Arc<Mutex<HashMap<u64, mpsc::Sender<Value>>>>;

/// One running stdio endpoint after a completed handshake.
#[derive(Debug)]
struct StdioSession {
    child: Mutex<Child>,
    stdin: SharedStdin,
    next_id: AtomicU64,
    pending: Pending,
    alive: Arc<AtomicBool>,
}

impl StdioSession {
    /// Start `command` with `sh -c` in its own process group, leave a
    /// reader thread routing responses, and run the MCP handshake.
    fn start(command: &str, on_change: Option<ChangeSignal>) -> Result<Self, String> {
        let mut shell = Command::new("sh");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            shell.process_group(0);
        }
        let mut child = shell
            .arg("-c")
            .arg(command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("cannot start: {e}"))?;
        let stdin: SharedStdin = Arc::new(Mutex::new(child.stdin.take()));
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("no stdout pipe".to_owned());
        };
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        {
            let stdin = Arc::clone(&stdin);
            let pending = Arc::clone(&pending);
            let alive = Arc::clone(&alive);
            std::thread::spawn(move || {
                read_endpoint(stdout, &stdin, &pending, &alive, on_change.as_ref());
            });
        }
        let session = Self {
            child: Mutex::new(child),
            stdin,
            next_id: AtomicU64::new(1),
            pending,
            alive,
        };
        let init = session
            .request(
                "initialize",
                &json!({
                    "protocolVersion": PROTOCOL_VERSIONS[0],
                    "capabilities": {},
                    "clientInfo": { "name": "id", "version": env!("CARGO_PKG_VERSION") },
                }),
                LIST_TIMEOUT,
            )
            .map_err(|e| match e {
                McpUpstreamError::Rpc(object) => format!("initialize refused: {object}"),
                McpUpstreamError::Transport(message) => format!("initialize: {message}"),
            })?;
        let spoken = init.get("protocolVersion").and_then(Value::as_str);
        if !spoken.is_some_and(|version| PROTOCOL_VERSIONS.contains(&version)) {
            return Err(format!(
                "initialize answered protocol {}, and id speaks {}",
                spoken.unwrap_or("(none)"),
                PROTOCOL_VERSIONS.join(", ")
            ));
        }
        write_line(
            &session.stdin,
            &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .map_err(|e| format!("initialized: {e}"))?;
        Ok(session)
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn request(
        &self,
        method: &str,
        params: &Value,
        timeout: Duration,
    ) -> Result<Value, McpUpstreamError> {
        if !self.alive() {
            return Err(McpUpstreamError::Transport("exited".to_owned()));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (reply_to, reply) = mpsc::channel();
        lock(&self.pending).insert(id, reply_to);
        // The reader marks the session dead before it clears pending, so
        // a sender registered after that clear is caught here.
        if !self.alive() {
            lock(&self.pending).remove(&id);
            return Err(McpUpstreamError::Transport("exited".to_owned()));
        }
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        if let Err(e) = write_line(&self.stdin, &message) {
            lock(&self.pending).remove(&id);
            return Err(McpUpstreamError::Transport(e));
        }
        match reply.recv_timeout(timeout) {
            Ok(response) => response.get("error").map_or_else(
                || Ok(response.get("result").cloned().unwrap_or(Value::Null)),
                |object| Err(McpUpstreamError::Rpc(object.clone())),
            ),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&id);
                Err(McpUpstreamError::Transport(format!(
                    "{method} timed out after {}s",
                    timeout.as_secs()
                )))
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(McpUpstreamError::Transport(format!(
                "exited during {method}"
            ))),
        }
    }
}

impl Drop for StdioSession {
    fn drop(&mut self) {
        // Closing stdin asks a well-behaved server to exit. Then the
        // endpoint's process group gets SIGTERM, a second to go, and
        // SIGKILL, so nothing the endpoint started outlives the gateway.
        lock(&self.stdin).take();
        let mut child = lock(&self.child);
        let _ = exited_within(&mut child, Duration::from_millis(200));
        #[cfg(unix)]
        if let Ok(pid) = libc::pid_t::try_from(child.id()) {
            // The group id is the shell's pid; the kernel does not hand
            // that pid out again while the group has members.
            // SAFETY: kill(2) on our own child's process group.
            unsafe {
                libc::kill(-pid, libc::SIGTERM);
            }
            let _ = exited_within(&mut child, Duration::from_secs(1));
            // SAFETY: as above.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn exited_within(child: &mut Child, wait: Duration) -> bool {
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
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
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

/// The reader thread of one endpoint: route responses to their waiting
/// request and answer the endpoint's own requests (`ping`; anything else
/// is `-32601`). `notifications/tools/list_changed` raises `on_change`;
/// other notifications are ignored.
fn read_endpoint(
    stdout: ChildStdout,
    stdin: &SharedStdin,
    pending: &Pending,
    alive: &AtomicBool,
    on_change: Option<&ChangeSignal>,
) {
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match (
            message.get("method").and_then(Value::as_str),
            message.get("id"),
        ) {
            (Some(method), Some(id)) => {
                let answer = if method == "ping" {
                    json!({ "jsonrpc": "2.0", "id": id, "result": {} })
                } else {
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32601, "message": format!("method not found: {method}") },
                    })
                };
                let _ = write_line(stdin, &answer);
            }
            (None, Some(id)) => {
                let waiting = id.as_u64().and_then(|id| lock(pending).remove(&id));
                if let Some(reply_to) = waiting {
                    let _ = reply_to.send(message);
                }
            }
            (Some("notifications/tools/list_changed"), None) => {
                if let Some(signal) = on_change {
                    signal.raise();
                }
            }
            _ => {}
        }
    }
    alive.store(false, Ordering::SeqCst);
    // Dropping the senders wakes every waiting request with an error.
    lock(pending).clear();
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// A one-tool MCP server in `sh`: answers `initialize`, one
    /// `tools/list` page and `tools/call` of `echo` with the call's id.
    const FAKE: &str = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"fake"}}}\n' "$id" ;;
    *'"tools/list"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}}\n' "$id" ;;
    *'"tools/call"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"called %s"}]}}\n' "$id" "$id" ;;
  esac
done"#;

    #[test]
    fn parse_accepts_names_and_refuses_bad_values() {
        let endpoints = StdioEndpoints::parse(["fleet=fleet mcp serve", "b-2 = cat "]).unwrap();
        assert_eq!(endpoints.targets(), ["stdio:b-2", "stdio:fleet"]);
        assert_eq!(endpoints.command("b-2"), Some("cat"));
        for bad in ["nocommand", "=cat", "a b=cat", "x=", "x=cat"] {
            let values = if bad == "x=cat" {
                vec!["x=cat", "x=cat"]
            } else {
                vec![bad]
            };
            assert!(
                StdioEndpoints::parse(values).is_err(),
                "{bad} should be refused"
            );
        }
    }

    #[test]
    fn stdio_resolver_resolves_only_configured_names() {
        let endpoints = StdioEndpoints::parse(["fake=cat"]).unwrap();
        assert_eq!(
            endpoints.resolve("stdio:fake"),
            McpResolution::Mcp {
                endpoint: "fake".to_owned()
            }
        );
        assert!(matches!(
            endpoints.resolve("stdio:rm -rf /"),
            McpResolution::Unresolved { reason } if reason.contains("no stdio endpoint")
        ));
        assert!(matches!(
            endpoints.resolve("some/world"),
            McpResolution::Unresolved { reason } if reason.contains("graph publication")
        ));
    }

    #[test]
    fn stdio_client_lists_and_calls_through_the_child() {
        let endpoints = StdioEndpoints::parse([format!("fake={FAKE}")]).unwrap();
        let client = StdioEndpointClient::new(endpoints);
        let tools = client.list_tools("fake").unwrap();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], "echo");
        let result = client.call_tool("fake", "echo", json!({})).unwrap();
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("called ")
        );
        // The same child serves both requests: one handshake, then ids 2 and 3.
        assert_eq!(result["content"][0]["text"], "called 3");
    }

    #[test]
    fn an_endpoint_list_changed_raises_the_change_signal() {
        // FAKE, plus a list_changed notification sent after every tools/list.
        let noisy = FAKE.replace(
            r#"*'"tools/list"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}}\n' "$id" ;;"#,
            r#"*'"tools/list"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","inputSchema":{"type":"object"}}]}}\n{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}\n' "$id" ;;"#,
        );
        assert_ne!(noisy, FAKE);
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let client = StdioEndpointClient::with_change_signal(
            StdioEndpoints::parse([format!("fake={noisy}")]).unwrap(),
            ChangeSignal::new(move || {
                let _ = lock(&tx).send(());
            }),
        );
        assert_eq!(client.list_tools("fake").unwrap().len(), 1);
        rx.recv_timeout(Duration::from_secs(10))
            .expect("the endpoint's list_changed raised the signal");
        // A client built without a signal ignores the same notification.
        let quiet =
            StdioEndpointClient::new(StdioEndpoints::parse([format!("fake={noisy}")]).unwrap());
        assert_eq!(quiet.list_tools("fake").unwrap().len(), 1);
    }

    #[test]
    fn stdio_client_reports_an_endpoint_that_exits() {
        let client = StdioEndpointClient::new(StdioEndpoints::parse(["gone=exit 0"]).unwrap());
        let error = client.list_tools("gone").unwrap_err();
        assert!(error.contains("stdio endpoint gone"), "{error}");
        let unknown = client.call_tool("other", "x", json!({})).unwrap_err();
        assert!(
            matches!(&unknown, McpUpstreamError::Transport(message) if message.contains("no stdio endpoint named other")),
            "{unknown:?}"
        );
    }
}
