//! The JSON-RPC face of ID's general MCP server (design #10405 D2, D3).
//!
//! [`McpGateway`] serves the Model Context Protocol over the attach
//! registry in [`crate::mcp_attach`]. Each attached endpoint's tools are
//! listed as `<alias>_<tool>`, where the alias comes from the target, and
//! calls are forwarded through an [`McpEndpointClient`] the host supplies.
//! The gateway owns no transport: the host feeds it one JSON-RPC line at a
//! time and writes back what it returns, over stdio, iroh or anything else.
//!
//! Changes follow the registry's tick boundary. Admin attach and detach
//! (when enabled) only stage a change; [`McpGateway::tick`] applies it,
//! re-reads every attached endpoint's tool list and, when the merged list
//! really changed, queues one `notifications/tools/list_changed` for a
//! client that has sent `notifications/initialized`. A host that runs
//! calls concurrently takes a [`McpRoute`] first, so a call keeps the
//! endpoint it started with even if a later tick detaches it.
//!
//! This surface is separate from the agent-in-worlds bridge in
//! [`crate::mcp_bridge`], which keeps its pinned v1 tool list.

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

use serde_json::{Value, json};

use crate::mcp_attach::{AttachOrigin, McpAttachRegistry, McpPublicationResolver, McpTickSnapshot};

/// MCP protocol versions the gateway speaks, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

/// Admin tool: stage runtime attaches.
pub const ATTACH_TOOL: &str = "id_mcp_attach";
/// Admin tool: stage a runtime detach.
pub const DETACH_TOOL: &str = "id_mcp_detach";
/// Admin tool: list attached entries with origin and removability.
pub const STATUS_TOOL: &str = "id_mcp_status";

const ALIAS_MAX: usize = 24;

/// Why a forwarded call produced no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpUpstreamError {
    /// The endpoint answered with a JSON-RPC error object, passed through.
    Rpc(Value),
    /// The endpoint could not be reached or did not answer.
    Transport(String),
}

/// Talks to attached MCP endpoints. The host decides the transport.
pub trait McpEndpointClient {
    /// The endpoint's full tool list, pages joined.
    ///
    /// # Errors
    ///
    /// A message when the list could not be read.
    fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String>;

    /// Call `tool` on `endpoint` with `arguments`.
    ///
    /// # Errors
    ///
    /// [`McpUpstreamError`] when the endpoint refused or did not answer.
    fn call_tool(
        &self,
        endpoint: &str,
        tool: &str,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError>;
}

/// Where a merged tool name routes, fixed at the tick it was taken in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpRoute {
    /// The tick whose snapshot this route came from.
    pub tick: u64,
    /// The attached target.
    pub target: String,
    /// The endpoint serving it.
    pub endpoint: String,
    /// The tool's own name on that endpoint.
    pub original: String,
}

/// The alias a target's tools are listed under: the last path segment,
/// lower-cased, with anything outside `[a-z0-9]` turned into `_`, cut to
/// 24 characters. Empty segments fall back to `mcp`.
#[must_use]
pub fn alias_for(target: &str) -> String {
    let segment = target
        .trim()
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default();
    let mut alias: String = segment
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(ALIAS_MAX)
        .collect();
    let trimmed = alias.trim_matches('_').len();
    if trimmed == 0 {
        alias = "mcp".to_owned();
    }
    alias
}

/// The general MCP server over one attach registry.
pub struct McpGateway {
    registry: McpAttachRegistry,
    resolver: Box<dyn McpPublicationResolver>,
    client: Box<dyn McpEndpointClient>,
    admin_tools: bool,
    snapshot: McpTickSnapshot,
    /// Each attached target's last successful tool list.
    inventories: BTreeMap<String, Vec<Value>>,
    list: Vec<Value>,
    routes: BTreeMap<String, McpRoute>,
    /// What the last tick reported, one line per target or skip.
    tick_lines: Vec<String>,
    client_ready: bool,
    changed_unsent: bool,
}

impl std::fmt::Debug for McpGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpGateway")
            .field("tick", &self.snapshot.tick)
            .field("attached", &self.snapshot.entries.len())
            .field("tools", &self.list.len())
            .field("admin_tools", &self.admin_tools)
            .finish_non_exhaustive()
    }
}

impl McpGateway {
    /// A gateway over `registry`. The first tick runs now and is the
    /// baseline: it announces nothing.
    pub fn new(
        registry: McpAttachRegistry,
        resolver: Box<dyn McpPublicationResolver>,
        client: Box<dyn McpEndpointClient>,
        admin_tools: bool,
    ) -> Self {
        let mut gateway = Self {
            registry,
            resolver,
            client,
            admin_tools,
            snapshot: McpTickSnapshot {
                tick: 0,
                entries: BTreeMap::new(),
                list_changed: false,
            },
            inventories: BTreeMap::new(),
            list: Vec::new(),
            routes: BTreeMap::new(),
            tick_lines: Vec::new(),
            client_ready: false,
            changed_unsent: false,
        };
        gateway.tick();
        gateway.changed_unsent = false;
        gateway
    }

    /// The registry, for hosts that attach at start (config, flags, fleet
    /// boot) before the first client connects.
    pub fn registry_mut(&mut self) -> &mut McpAttachRegistry {
        &mut self.registry
    }

    /// The snapshot the gateway serves now.
    #[must_use]
    pub const fn snapshot(&self) -> &McpTickSnapshot {
        &self.snapshot
    }

    /// What the last tick saw, one line per target or skipped tool.
    #[must_use]
    pub fn tick_lines(&self) -> &[String] {
        &self.tick_lines
    }

    /// Apply staged changes, re-read every attached endpoint's tools and
    /// rebuild the merged list. Returns whether the merged list changed.
    /// An endpoint whose list cannot be read keeps its last list.
    pub fn tick(&mut self) -> bool {
        self.snapshot = self.registry.begin_tick();
        let mut lines = Vec::new();
        self.inventories
            .retain(|target, _| self.snapshot.entries.contains_key(target));
        for (target, entry) in &self.snapshot.entries {
            match self.client.list_tools(&entry.endpoint) {
                Ok(tools) => {
                    self.inventories.insert(target.clone(), tools);
                }
                Err(e) => lines.push(format!("{target}: list failed ({e}); kept its last list")),
            }
        }
        let mut list = Vec::new();
        let mut routes = BTreeMap::new();
        for (target, entry) in &self.snapshot.entries {
            let alias = alias_for(target);
            let mut count = 0usize;
            for tool in self.inventories.get(target).into_iter().flatten() {
                let Some(original) = tool.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let name = format!("{alias}_{original}");
                if routes.contains_key(&name) || self.is_admin_name(&name) {
                    lines.push(format!(
                        "{target}: skipped {original} (name {name} is taken)"
                    ));
                    continue;
                }
                let mut tool = tool.clone();
                tool["name"] = json!(name);
                if tool.get("inputSchema").is_none() {
                    tool["inputSchema"] = json!({ "type": "object" });
                }
                routes.insert(
                    name,
                    McpRoute {
                        tick: self.snapshot.tick,
                        target: target.clone(),
                        endpoint: entry.endpoint.clone(),
                        original: original.to_owned(),
                    },
                );
                list.push(tool);
                count += 1;
            }
            lines.push(format!("{target}: {count} tools as {alias}_*"));
        }
        list.sort_by(|a, b| {
            let name = |t: &Value| t["name"].as_str().unwrap_or_default().to_owned();
            name(a).cmp(&name(b))
        });
        let changed = list != self.list || !same_routes(&routes, &self.routes);
        if changed {
            self.changed_unsent = true;
        }
        self.list = list;
        self.routes = routes;
        self.tick_lines = lines;
        changed
    }

    fn is_admin_name(&self, name: &str) -> bool {
        self.admin_tools && [ATTACH_TOOL, DETACH_TOOL, STATUS_TOOL].contains(&name)
    }

    /// Where `name` routes in the current snapshot. A host running calls
    /// concurrently takes this before the call so a later tick cannot
    /// move it.
    #[must_use]
    pub fn route(&self, name: &str) -> Option<McpRoute> {
        self.routes.get(name).cloned()
    }

    /// Forward a call along a route taken earlier.
    ///
    /// # Errors
    ///
    /// [`McpUpstreamError`] from the endpoint.
    pub fn call_route(
        &self,
        route: &McpRoute,
        arguments: Value,
    ) -> Result<Value, McpUpstreamError> {
        self.client
            .call_tool(&route.endpoint, &route.original, arguments)
    }

    /// The `list_changed` notification, once per change, and only after
    /// the client sent `notifications/initialized`.
    pub fn take_notification(&mut self) -> Option<Value> {
        if !(self.client_ready && self.changed_unsent) {
            return None;
        }
        self.changed_unsent = false;
        Some(json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))
    }

    /// Serve the gateway over newline-delimited JSON-RPC on `input` and `output`.
    ///
    /// Each input line is one JSON-RPC message. Responses are written as one JSON line and
    /// flushed before the next input is read. The host advances a registry tick after attach
    /// and detach calls, then sends any queued `tools/list_changed` notification. EOF ends the
    /// session cleanly. Graph resolution and endpoint transport remain host-supplied.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if reading a request or writing a response fails.
    pub fn serve_stdio<R, W>(&mut self, mut input: R, mut output: W) -> io::Result<()>
    where
        R: BufRead,
        W: Write,
    {
        let mut line = String::new();
        loop {
            line.clear();
            if input.read_line(&mut line)? == 0 {
                return Ok(());
            }

            let changes_attachments =
                serde_json::from_str::<Value>(&line)
                    .ok()
                    .is_some_and(|message| {
                        message["method"].as_str() == Some("tools/call")
                            && (message["params"]["name"].as_str() == Some(ATTACH_TOOL)
                                || message["params"]["name"].as_str() == Some(DETACH_TOOL))
                    });

            if let Some(response) = self.handle_line(&line) {
                writeln!(output, "{response}")?;
            }
            if changes_attachments {
                let _ = self.tick();
            }
            if let Some(notification) = self.take_notification() {
                writeln!(output, "{notification}")?;
            }
            output.flush()?;
        }
    }

    /// Answer one JSON-RPC line. `None` for notifications and for
    /// responses the client sends, which get no reply.
    pub fn handle_line(&mut self, line: &str) -> Option<Value> {
        let message: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => return Some(rpc_error(Value::Null, -32700, &format!("parse error: {e}"))),
        };
        let Some(object) = message.as_object() else {
            return Some(rpc_error(
                Value::Null,
                -32600,
                "invalid request: expected one JSON-RPC object per line",
            ));
        };
        let id = object.get("id").cloned();
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            return match id {
                Some(_) if object.contains_key("result") || object.contains_key("error") => None,
                Some(id) => Some(rpc_error(id, -32600, "invalid request: no method")),
                None => None,
            };
        };
        if method == "notifications/initialized" {
            self.client_ready = true;
        }
        let id = id?;
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        Some(match method {
            "initialize" => success(id, Self::initialize(&params)),
            "ping" => success(id, json!({})),
            "tools/list" => success(id, self.list()),
            "tools/call" => match self.call(&params) {
                Ok(result) => success(id, result),
                Err(CallError::Invalid(message)) => rpc_error(id, -32602, &message),
                Err(CallError::Upstream(object)) => {
                    json!({ "jsonrpc": "2.0", "id": id, "error": object })
                }
            },
            other => rpc_error(id, -32601, &format!("method not found: {other}")),
        })
    }

    fn initialize(params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str);
        let version = asked
            .filter(|v| PROTOCOL_VERSIONS.contains(v))
            .unwrap_or(PROTOCOL_VERSIONS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": true } },
            "serverInfo": { "name": "id", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Tools named <alias>_<tool> come from an MCP that an ID or URI \
                attached here publishes. Attach and detach land at the next tick, and the \
                server sends tools/list_changed when the list really changes.",
        })
    }

    /// The merged `tools/list` result.
    #[must_use]
    pub fn list(&self) -> Value {
        let mut tools = Vec::new();
        if self.admin_tools {
            tools.push(json!({
                "name": ATTACH_TOOL,
                "description": "Attach the MCP each ID or URI publishes. Entries that \
                    publish none are reported as not-mcp and skipped. Lands at the next tick.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "targets": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["targets"],
                    "additionalProperties": false,
                },
            }));
            tools.push(json!({
                "name": DETACH_TOOL,
                "description": "Detach one attached ID or URI at the next tick. Refused, \
                    naming the origin, when its origin is not removable at runtime.",
                "inputSchema": {
                    "type": "object",
                    "properties": { "target": { "type": "string" } },
                    "required": ["target"],
                    "additionalProperties": false,
                },
            }));
            tools.push(json!({
                "name": STATUS_TOOL,
                "description": "List attached entries with their origin, endpoint and \
                    whether a runtime detach is allowed.",
                "inputSchema": { "type": "object", "additionalProperties": false },
            }));
        }
        tools.extend(self.list.iter().cloned());
        json!({ "tools": tools })
    }

    fn call(&mut self, params: &Value) -> Result<Value, CallError> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| CallError::Invalid("tools/call needs a tool name".to_owned()))?;
        let arguments = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if self.admin_tools {
            match name {
                ATTACH_TOOL => return self.admin_attach(&arguments),
                DETACH_TOOL => return self.admin_detach(&arguments),
                STATUS_TOOL => return Ok(text_result(&self.status_text(), false)),
                _ => {}
            }
        }
        let route = self
            .route(name)
            .ok_or_else(|| CallError::Invalid(format!("unknown tool: {name}")))?;
        match self.call_route(&route, arguments) {
            Ok(result) => Ok(result),
            Err(McpUpstreamError::Rpc(object)) => Err(CallError::Upstream(object)),
            Err(McpUpstreamError::Transport(message)) => {
                Ok(text_result(&format!("{}: {message}", route.target), true))
            }
        }
    }

    fn admin_attach(&mut self, arguments: &Value) -> Result<Value, CallError> {
        let Some(items) = arguments.get("targets").and_then(Value::as_array) else {
            return Err(CallError::Invalid(format!(
                "{ATTACH_TOOL}: targets must be an array of strings"
            )));
        };
        let mut targets = Vec::with_capacity(items.len());
        for item in items {
            let target = item.as_str().ok_or_else(|| {
                CallError::Invalid(format!("{ATTACH_TOOL}: every target must be a string"))
            })?;
            targets.push(target.to_owned());
        }
        let report =
            self.registry
                .attach(&targets, AttachOrigin::AdminRuntime, self.resolver.as_ref());
        let mut lines = Vec::new();
        for target in &report.staged {
            lines.push(format!("{target}: staged; lands at the next tick"));
        }
        for target in &report.already_attached {
            lines.push(format!("{target}: already attached"));
        }
        for target in &report.not_mcp {
            lines.push(format!("{target}: not-mcp, skipped"));
        }
        for (target, reason) in &report.unresolved {
            lines.push(format!("{target}: unresolved ({reason}), skipped"));
        }
        for target in &report.invalid {
            lines.push(format!("{target:?}: invalid target, skipped"));
        }
        Ok(text_result(&lines.join("\n"), false))
    }

    fn admin_detach(&mut self, arguments: &Value) -> Result<Value, CallError> {
        let target = arguments
            .get("target")
            .and_then(Value::as_str)
            .ok_or_else(|| CallError::Invalid(format!("{DETACH_TOOL}: target must be a string")))?;
        Ok(match self.registry.detach(target) {
            Ok(()) => text_result(
                &format!("{target}: detach staged; lands at the next tick"),
                false,
            ),
            Err(refusal) => text_result(&format!("{target}: refused: {refusal}"), true),
        })
    }

    fn status_text(&self) -> String {
        if self.snapshot.entries.is_empty() {
            return format!("tick {}: nothing attached", self.snapshot.tick);
        }
        let mut lines = vec![format!("tick {}", self.snapshot.tick)];
        for (target, entry) in &self.snapshot.entries {
            let removable = if self.registry.removable(entry.origin) {
                "removable"
            } else {
                "not removable"
            };
            lines.push(format!(
                "{target}\t{}\t{}\t{removable}",
                entry.origin, entry.endpoint
            ));
        }
        if self.registry.has_staged() {
            lines.push("changes staged for the next tick".to_owned());
        }
        lines.join("\n")
    }
}

fn same_routes(a: &BTreeMap<String, McpRoute>, b: &BTreeMap<String, McpRoute>) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|((na, ra), (nb, rb))| {
            na == nb
                && ra.target == rb.target
                && ra.endpoint == rb.endpoint
                && ra.original == rb.original
        })
}

enum CallError {
    Invalid(String),
    Upstream(Value),
}

fn text_result(text: &str, is_error: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::mcp_attach::{McpResolution, RemovabilityPolicy};

    struct Resolver;

    impl McpPublicationResolver for Resolver {
        fn resolve(&self, target: &str) -> McpResolution {
            if target.starts_with("doc/") {
                McpResolution::NotMcp
            } else if target.starts_with("gone/") {
                McpResolution::Unresolved {
                    reason: "no such entry".to_owned(),
                }
            } else {
                McpResolution::Mcp {
                    endpoint: format!("iroh://{target}"),
                }
            }
        }
    }

    #[derive(Clone, Default)]
    struct Client {
        tools: Rc<RefCell<BTreeMap<String, Vec<&'static str>>>>,
        calls: Rc<RefCell<Vec<(String, String)>>>,
    }

    impl Client {
        fn serve(&self, endpoint: &str, tools: &[&'static str]) {
            self.tools
                .borrow_mut()
                .insert(endpoint.to_owned(), tools.to_vec());
        }
    }

    impl McpEndpointClient for Client {
        fn list_tools(&self, endpoint: &str) -> Result<Vec<Value>, String> {
            self.tools
                .borrow()
                .get(endpoint)
                .map(|names| names.iter().map(|n| json!({ "name": n })).collect())
                .ok_or_else(|| "unreachable".to_owned())
        }

        fn call_tool(
            &self,
            endpoint: &str,
            tool: &str,
            arguments: Value,
        ) -> Result<Value, McpUpstreamError> {
            self.calls
                .borrow_mut()
                .push((endpoint.to_owned(), tool.to_owned()));
            Ok(text_result(
                &format!("{endpoint} {tool} {arguments}"),
                false,
            ))
        }
    }

    fn gateway(client: &Client) -> McpGateway {
        McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(Resolver),
            Box::new(client.clone()),
            true,
        )
    }

    fn call(gw: &mut McpGateway, name: &str, arguments: Value) -> Value {
        let line = json!({
            "jsonrpc": "2.0", "id": 7, "method": "tools/call",
            "params": { "name": name, "arguments": arguments },
        });
        gw.handle_line(&line.to_string()).unwrap()
    }

    fn names(gw: &mut McpGateway) -> Vec<String> {
        let reply = gw
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap();
        reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .filter(|n| !n.starts_with("id_mcp_"))
            .collect()
    }

    fn text(reply: &Value) -> String {
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn alias_takes_the_last_segment_and_sanitises_it() {
        assert_eq!(alias_for("ns/drew/Notes-Bot"), "notes_bot");
        assert_eq!(
            alias_for("blake3:ABCDEF0123456789abcdef0123456789"),
            "abcdef0123456789abcdef01"
        );
        assert_eq!(alias_for("ns/x/"), "x");
        assert_eq!(alias_for("///"), "mcp");
    }

    #[test]
    fn gateway_lists_only_mcp_publishing_targets_under_their_alias() {
        let client = Client::default();
        client.serve("iroh://ns/drew/notes", &["search", "read"]);
        let mut gw = gateway(&client);
        let reply = call(
            &mut gw,
            ATTACH_TOOL,
            json!({ "targets": ["ns/drew/notes", "doc/readme", "gone/x"] }),
        );
        let report = text(&reply);
        assert!(report.contains("ns/drew/notes: staged"), "{report}");
        assert!(report.contains("doc/readme: not-mcp, skipped"), "{report}");
        assert!(report.contains("gone/x: unresolved"), "{report}");
        assert!(names(&mut gw).is_empty(), "attach waits for the tick");
        assert!(gw.tick());
        assert_eq!(names(&mut gw), ["notes_read", "notes_search"]);
    }

    #[test]
    fn calls_route_to_the_endpoint_under_the_original_name() {
        let client = Client::default();
        client.serve("iroh://ns/drew/notes", &["search"]);
        let mut gw = gateway(&client);
        call(
            &mut gw,
            ATTACH_TOOL,
            json!({ "targets": ["ns/drew/notes"] }),
        );
        gw.tick();
        let reply = call(&mut gw, "notes_search", json!({ "q": "x" }));
        assert_eq!(reply["result"]["isError"], json!(false));
        assert_eq!(
            client.calls.borrow().as_slice(),
            [("iroh://ns/drew/notes".to_owned(), "search".to_owned())]
        );
        let unknown = call(&mut gw, "notes_nope", json!({}));
        assert_eq!(unknown["error"]["code"], json!(-32602));
    }

    #[test]
    fn detach_lands_at_tick_and_notifies_once_after_initialized() {
        let client = Client::default();
        client.serve("iroh://ns/a", &["one"]);
        let mut gw = gateway(&client);
        call(&mut gw, ATTACH_TOOL, json!({ "targets": ["ns/a"] }));
        gw.tick();
        assert_eq!(gw.take_notification(), None, "client not ready yet");
        assert!(
            gw.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
                .is_none()
        );
        assert!(gw.take_notification().is_some());
        assert_eq!(gw.take_notification(), None);

        let reply = call(&mut gw, DETACH_TOOL, json!({ "target": "ns/a" }));
        assert_eq!(reply["result"]["isError"], json!(false));
        assert_eq!(names(&mut gw), ["a_one"], "detach waits for the tick");
        assert!(gw.tick());
        assert!(names(&mut gw).is_empty());
        assert!(gw.take_notification().is_some());
        assert!(!gw.tick(), "nothing changed");
        assert_eq!(gw.take_notification(), None);
    }

    #[test]
    fn upstream_list_change_is_a_real_change() {
        let client = Client::default();
        client.serve("iroh://ns/a", &["one"]);
        let mut gw = gateway(&client);
        call(&mut gw, ATTACH_TOOL, json!({ "targets": ["ns/a"] }));
        gw.tick();
        assert!(!gw.tick());
        client.serve("iroh://ns/a", &["one", "two"]);
        assert!(gw.tick());
        assert_eq!(names(&mut gw), ["a_one", "a_two"]);
    }

    #[test]
    fn config_entry_detach_is_refused_naming_the_origin() {
        let client = Client::default();
        client.serve("iroh://ns/pinned", &["t"]);
        let mut gw = gateway(&client);
        gw.registry_mut()
            .attach(["ns/pinned"], AttachOrigin::Config, &Resolver);
        gw.tick();
        let reply = call(&mut gw, DETACH_TOOL, json!({ "target": "ns/pinned" }));
        assert_eq!(reply["result"]["isError"], json!(true));
        assert!(text(&reply).contains("config"), "{}", text(&reply));
        let status = text(&call(&mut gw, STATUS_TOOL, json!({})));
        assert!(
            status.contains("ns/pinned\tconfig\tiroh://ns/pinned\tnot removable"),
            "{status}"
        );
    }

    #[test]
    fn a_route_taken_before_detach_keeps_its_endpoint() {
        let client = Client::default();
        client.serve("iroh://ns/a", &["one"]);
        let mut gw = gateway(&client);
        call(&mut gw, ATTACH_TOOL, json!({ "targets": ["ns/a"] }));
        gw.tick();
        let route = gw.route("a_one").unwrap();
        call(&mut gw, DETACH_TOOL, json!({ "target": "ns/a" }));
        gw.tick();
        assert_eq!(gw.route("a_one"), None);
        assert!(gw.call_route(&route, json!({})).is_ok());
        assert_eq!(client.calls.borrow().len(), 1);
    }

    #[test]
    fn alias_collisions_are_skipped_and_reported() {
        let client = Client::default();
        client.serve("iroh://ns/one/x", &["t"]);
        client.serve("iroh://ns/two/x", &["t"]);
        let mut gw = gateway(&client);
        call(
            &mut gw,
            ATTACH_TOOL,
            json!({ "targets": ["ns/one/x", "ns/two/x"] }),
        );
        gw.tick();
        assert_eq!(names(&mut gw), ["x_t"]);
        assert!(
            gw.tick_lines()
                .iter()
                .any(|l| l.contains("skipped t (name x_t is taken)")),
            "{:?}",
            gw.tick_lines()
        );
    }

    #[test]
    fn without_admin_tools_the_list_has_only_attached_tools() {
        let client = Client::default();
        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(Resolver),
            Box::new(client),
            false,
        );
        let reply = gw
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap();
        assert_eq!(reply["result"]["tools"], json!([]));
        let init = gw
            .handle_line(
                r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2024-11-05"}}"#,
            )
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], json!("2024-11-05"));
        assert_eq!(
            init["result"]["capabilities"]["tools"]["listChanged"],
            json!(true)
        );
    }
}
