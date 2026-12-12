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
//! An endpoint can change its own tools. A host whose transport hears an
//! endpoint's `notifications/tools/list_changed` feeds
//! [`GatewayInput::UpstreamChanged`] to [`McpGateway::serve_events`],
//! which runs a tick and relays the change to the client only when the
//! merged list really changed. Upstream-driven ticks are spaced at least
//! [`UPSTREAM_TICK_GAP`] apart, so a noisy endpoint cannot keep the
//! gateway re-reading tool lists.
//!
//! A host that holds a graph can also serve [`NAV_TOOL`], the agent
//! surface of the native navigation API (#7612, record on #5831). It is a
//! thin binding: the call's arguments are the one wire request, the one
//! executor in `id_core::graph::navigation_wire` answers it, and the
//! answer's JSON comes back as the tool result. The CLI and script/API
//! surfaces run the same executor, so the three agree by construction
//! (record Decision 3); only the envelope differs.
//!
//! This surface is separate from the agent-in-worlds bridge in
//! [`crate::mcp_bridge`], which keeps its pinned v1 tool list.

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use id_core::graph::navigation::{Bounds, NavGraph};
use id_core::graph::navigation_wire;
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
/// Read-only tool: one call of the native navigation API (#7612), served
/// when the host supplies a [`McpNavSource`].
pub const NAV_TOOL: &str = "id_nav";

const ALIAS_MAX: usize = 24;

/// The least time between two ticks that endpoint changes start.
pub const UPSTREAM_TICK_GAP: Duration = Duration::from_millis(500);

/// One input to [`McpGateway::serve_events`].
#[derive(Debug)]
pub enum GatewayInput {
    /// One JSON-RPC line from the client.
    Line(String),
    /// An attached endpoint said its tool list changed.
    UpstreamChanged,
    /// The client closed its side.
    Eof,
    /// Reading from the client failed.
    ReadFailed(io::Error),
}

/// Read newline-delimited JSON-RPC from `input` into `inputs` until EOF.
///
/// It ends with [`GatewayInput::Eof`] or [`GatewayInput::ReadFailed`]. A
/// host runs this on its own thread next to [`McpGateway::serve_events`].
/// It stops early when the gateway has gone.
pub fn read_client_lines<R: BufRead>(mut input: R, inputs: &mpsc::Sender<GatewayInput>) {
    let mut line = String::new();
    loop {
        line.clear();
        let next = match input.read_line(&mut line) {
            Ok(0) => GatewayInput::Eof,
            Ok(_) => GatewayInput::Line(std::mem::take(&mut line)),
            Err(e) => GatewayInput::ReadFailed(e),
        };
        let last = !matches!(next, GatewayInput::Line(_));
        if inputs.send(next).is_err() || last {
            return;
        }
    }
}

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

/// The graph [`NAV_TOOL`] walks. The host decides where it comes from.
pub trait McpNavSource {
    /// The graph as this caller may see it, read fresh for each call so
    /// one call reads one snapshot (record Decision 4). It must hold only
    /// what the caller may see: the tool admits every node it is given.
    ///
    /// # Errors
    ///
    /// A message when the graph cannot be read or projected.
    fn graph(&self) -> Result<NavGraph, String>;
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
    nav: Option<Box<dyn McpNavSource>>,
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
            .field("nav", &self.nav.is_some())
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
            nav: None,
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

    /// Serve [`NAV_TOOL`] over `source`. An attached endpoint tool that
    /// would take the same merged name is skipped from the next tick on.
    #[must_use]
    pub fn with_navigation(mut self, source: Box<dyn McpNavSource>) -> Self {
        self.nav = Some(source);
        self.tick();
        self.changed_unsent = false;
        self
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
                if routes.contains_key(&name) || self.is_reserved_name(&name) {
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

    fn is_reserved_name(&self, name: &str) -> bool {
        (self.admin_tools && [ATTACH_TOOL, DETACH_TOOL, STATUS_TOOL].contains(&name))
            || (self.nav.is_some() && name == NAV_TOOL)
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
            self.answer_line(&line, &mut output)?;
        }
    }

    /// Serve the gateway from `inputs` until [`GatewayInput::Eof`].
    ///
    /// Client lines are answered as [`Self::serve_stdio`] answers them.
    /// [`GatewayInput::UpstreamChanged`] runs a tick, at most once per
    /// [`UPSTREAM_TICK_GAP`]; changes that arrive closer together share
    /// one tick. A tick that changed the merged list queues
    /// `tools/list_changed`, sent once the client is initialized. The
    /// gateway also stops when every sender is gone.
    ///
    /// # Errors
    ///
    /// [`GatewayInput::ReadFailed`]'s error, or an I/O error writing to
    /// `output`.
    pub fn serve_events<W: Write>(
        &mut self,
        inputs: &mpsc::Receiver<GatewayInput>,
        mut output: W,
    ) -> io::Result<()> {
        let mut upstream_pending = false;
        let mut last_upstream_tick: Option<Instant> = None;
        loop {
            if upstream_pending {
                let due = last_upstream_tick.map_or(Duration::ZERO, |at| {
                    UPSTREAM_TICK_GAP.saturating_sub(at.elapsed())
                });
                if due.is_zero() {
                    upstream_pending = false;
                    last_upstream_tick = Some(Instant::now());
                    let _ = self.tick();
                    if let Some(notification) = self.take_notification() {
                        writeln!(output, "{notification}")?;
                        output.flush()?;
                    }
                    continue;
                }
                match inputs.recv_timeout(due) {
                    Ok(input) => {
                        if self.take_input(input, &mut upstream_pending, &mut output)? {
                            return Ok(());
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                }
            } else {
                let Ok(input) = inputs.recv() else {
                    return Ok(());
                };
                if self.take_input(input, &mut upstream_pending, &mut output)? {
                    return Ok(());
                }
            }
        }
    }

    /// Act on one input. `Ok(true)` ends the session.
    fn take_input<W: Write>(
        &mut self,
        input: GatewayInput,
        upstream_pending: &mut bool,
        output: &mut W,
    ) -> io::Result<bool> {
        match input {
            GatewayInput::Line(line) => {
                self.answer_line(&line, output)?;
                Ok(false)
            }
            GatewayInput::UpstreamChanged => {
                *upstream_pending = true;
                Ok(false)
            }
            GatewayInput::Eof => Ok(true),
            GatewayInput::ReadFailed(e) => Err(e),
        }
    }

    /// Answer one client line, tick after an attach or detach, and send
    /// any queued `tools/list_changed`.
    fn answer_line<W: Write>(&mut self, line: &str, output: &mut W) -> io::Result<()> {
        let changes_attachments = serde_json::from_str::<Value>(line)
            .ok()
            .is_some_and(|message| {
                message["method"].as_str() == Some("tools/call")
                    && (message["params"]["name"].as_str() == Some(ATTACH_TOOL)
                        || message["params"]["name"].as_str() == Some(DETACH_TOOL))
            });

        if let Some(response) = self.handle_line(line) {
            writeln!(output, "{response}")?;
        }
        if changes_attachments {
            let _ = self.tick();
        }
        if let Some(notification) = self.take_notification() {
            writeln!(output, "{notification}")?;
        }
        output.flush()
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
        if self.nav.is_some() {
            tools.push(nav_tool());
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
        if name == NAV_TOOL
            && let Some(source) = &self.nav
        {
            return Ok(nav_call(source.as_ref(), &arguments));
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

/// The [`NAV_TOOL`] listing. Its input schema is the wire request.
fn nav_tool() -> Value {
    json!({
        "name": NAV_TOOL,
        "description": "Walk this node's graph with the native navigation API: neighbors, \
            backlinks, threads-for-object, history-for-object or a bounded path. Answers \
            come in (created_at, id) order, a page at a time; pass `next` back as `cursor` \
            with the same request for the next page. A bound that cut the answer is named \
            in `truncated`. Read only.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "op": {
                    "type": "string",
                    "enum": ["neighbors", "backlinks", "threads-for-object",
                        "history-for-object", "path"],
                },
                "target": { "type": "string", "description": "The node to start from." },
                "edge_kinds": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Edge kinds to follow, by record name; absent means all.",
                },
                "direction": { "type": "string", "enum": ["out", "in", "both"] },
                "cursor": { "type": "string" },
                "page_size": { "type": "integer", "minimum": 1 },
                "to": { "type": "string", "description": "For path: the node to reach." },
                "max_depth": { "type": "integer", "minimum": 1 },
            },
            "required": ["op", "target"],
            "additionalProperties": false,
        },
        "annotations": { "readOnlyHint": true },
    })
}

/// One [`NAV_TOOL`] call: the arguments are the wire request, and the
/// answer's JSON is both the text and the structured content. A refusal
/// is an answer (`isError`), as on every other surface.
fn nav_call(source: &dyn McpNavSource, arguments: &Value) -> Value {
    let graph = match source.graph() {
        Ok(graph) => graph,
        Err(e) => return text_result(&format!("{NAV_TOOL}: {e}"), true),
    };
    let text = navigation_wire::execute_json(
        &graph,
        &arguments.to_string(),
        &|_| true,
        &Bounds::default(),
    );
    let answer: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let is_error = answer.get("result").and_then(Value::as_str) == Some("error");
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": answer,
        "isError": is_error,
    })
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
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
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

    fn sent(output: &[u8]) -> Vec<Value> {
        String::from_utf8_lossy(output)
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn list_changed_count(messages: &[Value]) -> usize {
        messages
            .iter()
            .filter(|m| m["method"] == "notifications/tools/list_changed")
            .count()
    }

    fn line(value: &Value) -> GatewayInput {
        GatewayInput::Line(format!("{value}\n"))
    }

    fn initialized() -> GatewayInput {
        line(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
    }

    fn attach_line(target: &str) -> GatewayInput {
        line(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": ATTACH_TOOL, "arguments": { "targets": [target] } },
        }))
    }

    #[test]
    fn read_client_lines_sends_each_line_then_eof() {
        let (tx, rx) = mpsc::channel();
        read_client_lines(io::Cursor::new("a\nb\n"), &tx);
        let got: Vec<String> = rx
            .try_iter()
            .map(|input| match input {
                GatewayInput::Line(l) => l,
                GatewayInput::Eof => "EOF".to_owned(),
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        assert_eq!(got, ["a\n", "b\n", "EOF"]);
    }

    #[test]
    fn upstream_signal_without_a_real_change_sends_nothing() {
        let client = Client::default();
        client.serve("iroh://ns/a", &["one"]);
        let mut gw = gateway(&client);
        let (tx, rx) = mpsc::channel();
        for input in [
            initialized(),
            attach_line("ns/a"),
            GatewayInput::UpstreamChanged,
            GatewayInput::Eof,
        ] {
            tx.send(input).unwrap();
        }
        let mut output = Vec::new();
        gw.serve_events(&rx, &mut output).unwrap();
        let messages = sent(&output);
        // The attach answers and announces once; the endpoint's signal
        // re-reads the same list, so nothing more is sent.
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert_eq!(list_changed_count(&messages), 1);
    }

    /// Every read of its one endpoint returns a new tool name.
    #[derive(Clone, Default)]
    struct Shifting {
        reads: Rc<std::cell::Cell<usize>>,
    }

    impl McpEndpointClient for Shifting {
        fn list_tools(&self, _endpoint: &str) -> Result<Vec<Value>, String> {
            let n = self.reads.get() + 1;
            self.reads.set(n);
            Ok(vec![json!({ "name": format!("v{n}") })])
        }

        fn call_tool(
            &self,
            _endpoint: &str,
            _tool: &str,
            _arguments: Value,
        ) -> Result<Value, McpUpstreamError> {
            Ok(text_result("ok", false))
        }
    }

    #[test]
    fn upstream_changes_are_relayed_and_close_ones_share_a_tick() {
        let client = Shifting::default();
        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(Resolver),
            Box::new(client.clone()),
            true,
        );
        let (tx, rx) = mpsc::channel();
        let sender = std::thread::spawn(move || {
            for input in [
                initialized(),
                attach_line("ns/a"),
                GatewayInput::UpstreamChanged,
                GatewayInput::UpstreamChanged,
                GatewayInput::UpstreamChanged,
            ] {
                tx.send(input).unwrap();
            }
            std::thread::sleep(UPSTREAM_TICK_GAP * 3);
            tx.send(GatewayInput::Eof).unwrap();
        });
        let started = Instant::now();
        let mut output = Vec::new();
        gw.serve_events(&rx, &mut output).unwrap();
        sender.join().unwrap();
        let messages = sent(&output);
        // One announcement for the attach, one for the first signal and one
        // shared by the two that came within the gap.
        assert_eq!(list_changed_count(&messages), 3, "{messages:?}");
        assert_eq!(client.reads.get(), 3);
        assert!(started.elapsed() >= UPSTREAM_TICK_GAP);
    }

    #[test]
    fn a_change_before_initialized_waits_for_the_client() {
        let client = Shifting::default();
        let mut gw = McpGateway::new(
            McpAttachRegistry::new(RemovabilityPolicy::default()),
            Box::new(Resolver),
            Box::new(client),
            true,
        );
        let (tx, rx) = mpsc::channel();
        for input in [
            attach_line("ns/a"),
            GatewayInput::UpstreamChanged,
            initialized(),
            GatewayInput::Eof,
        ] {
            tx.send(input).unwrap();
        }
        let mut output = Vec::new();
        gw.serve_events(&rx, &mut output).unwrap();
        let messages = sent(&output);
        // The attach answer, then one notification after initialized.
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert_eq!(list_changed_count(&messages), 1);
        assert_eq!(messages[1]["method"], "notifications/tools/list_changed");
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

    /// The #7612 parity fixture the CLI test also walks: a note shared as
    /// a post on a board, a reply anchored to the note, an edit, a fork,
    /// an author, and a hidden note the navigation source never hands over.
    const NAV_FIXTURE: &str = r#"{
        "nodes": [
            {"id": "note", "kind": "note", "created_at": 1},
            {"id": "board", "kind": "board", "created_at": 2},
            {"id": "post", "kind": "post", "created_at": 3},
            {"id": "reply", "kind": "reply", "created_at": 4},
            {"id": "v2", "kind": "version", "created_at": 6},
            {"id": "fork", "kind": "fork", "created_at": 7},
            {"id": "alice", "kind": "actor", "created_at": 0}
        ],
        "edges": [
            {"kind": "shared-as", "from": "note", "to": "post", "created_at": 10},
            {"kind": "contains", "from": "board", "to": "post", "created_at": 11},
            {"kind": "contains", "from": "post", "to": "reply", "created_at": 12},
            {"kind": "anchored-to", "from": "reply", "to": "note", "created_at": 13},
            {"kind": "edited-as", "from": "note", "to": "v2", "created_at": 14},
            {"kind": "forked-from", "from": "fork", "to": "note", "created_at": 15},
            {"kind": "authored-by", "from": "note", "to": "alice", "created_at": 16}
        ]
    }"#;

    struct Fixture;

    impl McpNavSource for Fixture {
        fn graph(&self) -> Result<NavGraph, String> {
            let wire: navigation_wire::WireGraph =
                serde_json::from_str(NAV_FIXTURE).map_err(|e| e.to_string())?;
            wire.build().map_err(|e| format!("{e:?}"))
        }
    }

    struct Broken;

    impl McpNavSource for Broken {
        fn graph(&self) -> Result<NavGraph, String> {
            Err("event store unreadable".to_owned())
        }
    }

    fn nav_gateway(client: &Client, source: Box<dyn McpNavSource>) -> McpGateway {
        gateway(client).with_navigation(source)
    }

    #[test]
    fn nav_tool_is_listed_only_when_a_source_is_given() {
        let client = Client::default();
        assert!(!names(&mut gateway(&client)).contains(&NAV_TOOL.to_owned()));
        let mut gw = nav_gateway(&client, Box::new(Fixture));
        let reply = gw
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap();
        let tool = reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == NAV_TOOL)
            .cloned()
            .unwrap();
        assert_eq!(tool["annotations"]["readOnlyHint"], json!(true));
        assert_eq!(tool["inputSchema"]["required"], json!(["op", "target"]));
    }

    /// Oracle: the #5831 record, Decision 3. Every operation answers
    /// through the tool exactly as through the JSON API, byte for byte.
    #[test]
    fn nav_tool_answers_as_the_json_api_does() {
        let client = Client::default();
        let mut gw = nav_gateway(&client, Box::new(Fixture));
        let graph = Fixture.graph().unwrap();
        let suite = [
            json!({"op": "neighbors", "target": "note"}),
            json!({"op": "neighbors", "target": "note", "direction": "out",
                "edge_kinds": ["edited-as"]}),
            json!({"op": "backlinks", "target": "note"}),
            json!({"op": "threads-for-object", "target": "note"}),
            json!({"op": "history-for-object", "target": "note"}),
            json!({"op": "path", "target": "fork", "to": "board", "max_depth": 4}),
            json!({"op": "neighbors", "target": "note", "page_size": 1}),
        ];
        for request in suite {
            let via_api = navigation_wire::execute_json(
                &graph,
                &request.to_string(),
                &|_| true,
                &Bounds::default(),
            );
            let reply = call(&mut gw, NAV_TOOL, request.clone());
            assert_eq!(text(&reply), via_api, "{request}");
            assert_eq!(
                reply["result"]["structuredContent"],
                serde_json::from_str::<Value>(&via_api).unwrap()
            );
            assert_eq!(reply["result"]["isError"], json!(false), "{request}");
        }
    }

    #[test]
    fn nav_tool_cursor_walk_continues_with_next() {
        let client = Client::default();
        let mut gw = nav_gateway(&client, Box::new(Fixture));
        let first = call(
            &mut gw,
            NAV_TOOL,
            json!({"op": "neighbors", "target": "note", "page_size": 1}),
        );
        let next = first["result"]["structuredContent"]["next"]
            .as_str()
            .unwrap()
            .to_owned();
        let second = call(
            &mut gw,
            NAV_TOOL,
            json!({"op": "neighbors", "target": "note", "page_size": 1, "cursor": next}),
        );
        assert_eq!(second["result"]["isError"], json!(false));
        assert_ne!(
            first["result"]["structuredContent"]["items"],
            second["result"]["structuredContent"]["items"]
        );
        // A cursor minted for one request is refused for another.
        let other = call(
            &mut gw,
            NAV_TOOL,
            json!({"op": "backlinks", "target": "note", "page_size": 1, "cursor": next}),
        );
        assert_eq!(other["result"]["isError"], json!(true));
        assert_eq!(
            other["result"]["structuredContent"]["code"],
            json!("invalid-cursor")
        );
    }

    #[test]
    fn nav_tool_refusals_are_answers_not_rpc_errors() {
        let client = Client::default();
        let mut gw = nav_gateway(&client, Box::new(Fixture));
        // A node the source never handed over is not found, as an unknown one is.
        for target in ["secret", "nowhere"] {
            let reply = call(
                &mut gw,
                NAV_TOOL,
                json!({"op": "neighbors", "target": target}),
            );
            assert!(reply.get("error").is_none());
            assert_eq!(reply["result"]["isError"], json!(true));
            assert_eq!(
                reply["result"]["structuredContent"]["code"],
                json!("not-found")
            );
        }
        let bad = call(
            &mut gw,
            NAV_TOOL,
            json!({"op": "teleport", "target": "note"}),
        );
        assert_eq!(
            bad["result"]["structuredContent"]["code"],
            json!("bad-request")
        );
        let mut broken = nav_gateway(&client, Box::new(Broken));
        let reply = call(
            &mut broken,
            NAV_TOOL,
            json!({"op": "neighbors", "target": "note"}),
        );
        assert_eq!(reply["result"]["isError"], json!(true));
        assert!(text(&reply).contains("event store unreadable"));
    }

    #[test]
    fn an_endpoint_tool_cannot_shadow_the_nav_tool() {
        let client = Client::default();
        client.serve("iroh://ns/drew/id", &["nav", "other"]);
        let mut gw = nav_gateway(&client, Box::new(Fixture));
        call(&mut gw, ATTACH_TOOL, json!({ "targets": ["ns/drew/id"] }));
        gw.tick();
        assert_eq!(names(&mut gw), [NAV_TOOL, "id_other"]);
        assert!(
            gw.tick_lines()
                .iter()
                .any(|l| l.contains("skipped nav (name id_nav is taken)")),
            "{:?}",
            gw.tick_lines()
        );
        let reply = call(
            &mut gw,
            NAV_TOOL,
            json!({"op": "neighbors", "target": "note"}),
        );
        assert_eq!(reply["result"]["isError"], json!(false));
        assert!(client.calls.borrow().is_empty(), "the call stayed local");
    }
}
