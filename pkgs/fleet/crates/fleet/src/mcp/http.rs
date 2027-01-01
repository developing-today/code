//! An `--attach-*` upstream reached over MCP Streamable HTTP (design
//! #10405, D1 "Optional attach at start").
//!
//! Every message to the server is one `POST` of a JSON-RPC message to
//! the endpoint URL with `Accept: application/json, text/event-stream`.
//! The answer to a request is either one JSON body or an SSE stream
//! whose `data:` events carry the response and anything the server
//! sends before it. A `notifications/tools/list_changed` inside such a
//! stream triggers the same refresh a stdio upstream's does; a `ping`
//! is answered. The `Mcp-Session-Id` the server returns on
//! `initialize` goes on every later message, with the protocol version
//! both sides agreed, and the session is ended with `DELETE` when the
//! server stops. A server that answers 404 to a message carrying the
//! session has ended it, so the upstream drops out of the list.
//!
//! Not in this slice: the optional `GET` stream for messages the server
//! starts on its own.
//!
//! Authorization (F30, #32235): an upstream may carry an optional
//! [`AuthSource`] naming an environment variable or secret-store
//! reference. Raw bearer tokens are never accepted in URLs, CLI argv,
//! `Debug` output, or error messages. This module also provides the
//! credential-free diagnostic probe classifier ([`classify_probe`] and
//! [`probe_endpoint`]).

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use serde_json::{Value, json};

use super::{
    CALL_TIMEOUT, Event, LIST_TIMEOUT, PROTOCOL_VERSIONS, Upstream, UpstreamError, list_pages, lock,
};

/// How long the closing `DELETE` may take before the server gives up on
/// it.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Upper bound on JSON-RPC messages parsed from a single HTTP or SSE reply body
/// so a replayed or malformed stream cannot trigger unbounded fanout.
const MAX_REPLY_MESSAGES: usize = 1024;

/// Maximum byte length accepted for an `Mcp-Session-Id` header value.
const MAX_SESSION_ID_BYTES: usize = 512;

/// Validate a server-supplied `Mcp-Session-Id` header value: non-empty,
/// bounded in length, and restricted to visible ASCII (`0x21..=0x7e`) so
/// replayed headers cannot inject whitespace or control characters.
fn sanitize_session_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_SESSION_ID_BYTES
        || !trimmed.bytes().all(|b| (0x21..=0x7e).contains(&b))
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Extract the unique JSON-RPC response matching `id` from `messages`.
/// Fails closed if a replayed batch or SSE stream carries duplicate responses
/// for the same request id.
fn select_reply_answer(messages: &[Value], id: u64) -> Result<Option<Value>, String> {
    let mut answer: Option<Value> = None;
    for message in messages {
        if message.get("id").and_then(Value::as_u64) == Some(id) && message.get("method").is_none()
        {
            if answer.is_some() {
                return Err(format!("duplicate JSON-RPC response for request {id}"));
            }
            answer = Some(message.clone());
        }
    }
    Ok(answer)
}

/// Resolver callback used to look up a Bearer token from an [`AuthSource`].
pub type AuthResolver = Arc<dyn Fn(&AuthSource) -> Option<String> + Send + Sync>;

/// Where an optional Bearer token for [`HttpUpstream`] is resolved from.
///
/// Holds ONLY the reference name (env var name or secret-store key
/// reference), never a raw token value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthSource {
    /// Resolve the Bearer token from this environment variable name.
    EnvVar(String),
    /// Resolve the Bearer token by name from a secret store.
    SecretStoreRef(String),
}

impl AuthSource {
    /// Validate and construct an [`AuthSource::EnvVar`].
    pub fn env_var(name: impl Into<String>) -> Result<Self, String> {
        let name = name.into();
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return Err("auth env var name must be 1..=128 characters".to_string());
        }
        let mut chars = trimmed.chars();
        let first_ok = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        let rest_ok = chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !first_ok || !rest_ok || looks_like_raw_token(trimmed) {
            return Err(
                "auth env var name must be an identifier (not a raw bearer token)".to_string(),
            );
        }
        Ok(AuthSource::EnvVar(trimmed.to_string()))
    }

    /// Validate and construct an [`AuthSource::SecretStoreRef`].
    pub fn secret_store_ref(name: impl Into<String>) -> Result<Self, String> {
        let name = name.into();
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.len() > 128 {
            return Err("auth secret-store reference must be 1..=128 characters".to_string());
        }
        let chars_ok = trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '/'));
        if !chars_ok || looks_like_raw_token(trimmed) {
            return Err(
                "auth secret-store reference must be a key name (not a raw bearer token)"
                    .to_string(),
            );
        }
        Ok(AuthSource::SecretStoreRef(trimmed.to_string()))
    }

    /// Build an optional [`AuthSource`] from either an env var name or a
    /// secret-store reference (never both).
    pub fn from_names(
        env_var: Option<&str>,
        secret_ref: Option<&str>,
    ) -> Result<Option<Self>, String> {
        match (env_var, secret_ref) {
            (Some(_), Some(_)) => {
                Err("specify either auth env var name or secret-store ref, not both".to_string())
            }
            (Some(name), None) => AuthSource::env_var(name).map(Some),
            (None, Some(name)) => AuthSource::secret_store_ref(name).map(Some),
            (None, None) => Ok(None),
        }
    }

    /// Human-readable non-secret label for diagnostics and `Debug`.
    pub fn label(&self) -> String {
        match self {
            AuthSource::EnvVar(name) => format!("env:{name}"),
            AuthSource::SecretStoreRef(name) => format!("secret:{name}"),
        }
    }
}

fn looks_like_raw_token(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.starts_with("bearer ")
        || lower.starts_with("eyj")
        || lower.starts_with("ghp_")
        || lower.starts_with("ghs_")
        || lower.starts_with("gho_")
        || lower.starts_with("github_pat_")
        || lower.starts_with("mcpx_")
        || lower.starts_with("sk-")
        || lower.contains("token=")
}

fn default_auth_resolver() -> AuthResolver {
    Arc::new(|source: &AuthSource| match source {
        AuthSource::EnvVar(name) => std::env::var(name).ok(),
        // Secret-store lookups are injected by the caller when wired to
        // fleet-secrets; absent an injected resolver, omit cleanly.
        AuthSource::SecretStoreRef(_) => None,
    })
}

/// Reject endpoint URLs that embed credentials in userinfo or query strings.
pub fn validate_endpoint_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "endpoint URL must use http:// or https://".to_string())?;
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("endpoint URL must not contain whitespace or control characters".to_string());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("endpoint URL is missing a host".to_string());
    }
    if authority.contains('@') {
        return Err("endpoint URL must not embed credentials".to_string());
    }
    if let Some(query) = trimmed.split_once('?').map(|(_, q)| q) {
        let lower = query.to_ascii_lowercase();
        for forbidden in [
            "token=",
            "access_token=",
            "refresh_token=",
            "bootstrap_token=",
            "bearer=",
            "api_key=",
            "authorization=",
        ] {
            if lower.contains(forbidden) {
                return Err(
                    "endpoint URL query string must not carry credentials or tokens".to_string(),
                );
            }
        }
    }
    Ok(())
}

/// Redact `secret` (when non-empty) from a diagnostic/error string.
fn redact_value(text: &str, secret: Option<&str>) -> String {
    match secret.filter(|s| !s.is_empty()) {
        Some(s) => text.replace(s, "[REDACTED]"),
        None => text.to_string(),
    }
}

/// One HTTP response, as far as this client reads it.
struct Reply {
    status: u16,
    session: Option<String>,
    body: String,
}

pub struct HttpUpstream {
    alias: String,
    url: String,
    agent: ureq::Agent,
    auth: Option<AuthSource>,
    auth_resolver: AuthResolver,
    session: Mutex<Option<String>>,
    protocol: String,
    next_id: AtomicU64,
    alive: AtomicBool,
    events: mpsc::Sender<Event>,
}

impl fmt::Debug for HttpUpstream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpUpstream")
            .field("alias", &self.alias)
            .field("url", &self.url)
            .field("auth", &self.auth.as_ref().map(AuthSource::label))
            .field("protocol", &self.protocol)
            .field("alive", &self.alive())
            .finish()
    }
}

impl HttpUpstream {
    /// Run the MCP handshake with the server at `url` without auth headers.
    /// Request ids count up from 1, as a stdio upstream's do.
    pub fn attach(
        alias: &str,
        url: &str,
        events: mpsc::Sender<Event>,
    ) -> Result<HttpUpstream, String> {
        Self::attach_with_auth(alias, url, None, events)
    }

    /// Run the MCP handshake using an optional [`AuthSource`] resolved
    /// through environment variables at request time.
    pub fn attach_with_auth(
        alias: &str,
        url: &str,
        auth: Option<AuthSource>,
        events: mpsc::Sender<Event>,
    ) -> Result<HttpUpstream, String> {
        Self::attach_with_resolver(alias, url, auth, default_auth_resolver(), events)
    }

    /// Run the MCP handshake with an optional [`AuthSource`] and an
    /// explicit resolver callback (for secret-store wiring and tests).
    pub fn attach_with_resolver(
        alias: &str,
        url: &str,
        auth: Option<AuthSource>,
        auth_resolver: AuthResolver,
        events: mpsc::Sender<Event>,
    ) -> Result<HttpUpstream, String> {
        validate_endpoint_url(url)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        let mut upstream = HttpUpstream {
            alias: alias.to_string(),
            url: url.to_string(),
            agent,
            auth,
            auth_resolver,
            session: Mutex::new(None),
            protocol: PROTOCOL_VERSIONS[0].to_string(),
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            events,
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
                UpstreamError::Rpc(object) => {
                    format!(
                        "initialize refused: {}",
                        sanitize_probe_text(&object.to_string(), &[])
                    )
                }
                UpstreamError::Transport(message) => {
                    format!("initialize: {}", sanitize_probe_text(&message, &[]))
                }
            })?;
        let spoken = init.get("protocolVersion").and_then(Value::as_str);
        match spoken {
            Some(version) if PROTOCOL_VERSIONS.contains(&version) => {
                upstream.protocol = version.to_string();
            }
            _ => {
                return Err(format!(
                    "initialize answered protocol {}, and fleet speaks {}",
                    spoken.unwrap_or("(none)"),
                    PROTOCOL_VERSIONS.join(", ")
                ));
            }
        }
        let reply = upstream
            .post(
                &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
                LIST_TIMEOUT,
            )
            .map_err(|e| format!("initialized: {e}"))?;
        if !(200..300).contains(&reply.status) {
            return Err(format!("initialized: HTTP {}", reply.status));
        }
        Ok(upstream)
    }

    fn resolve_bearer_token(&self) -> Result<Option<String>, String> {
        let Some(source) = &self.auth else {
            return Ok(None);
        };
        let Some(raw) = (self.auth_resolver)(source) else {
            return Ok(None);
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(format!(
                "resolved bearer token from {} contains invalid whitespace or control characters",
                source.label()
            ));
        }
        Ok(Some(trimmed.to_string()))
    }

    fn post(&self, message: &Value, timeout: Duration) -> Result<Reply, String> {
        let session = lock(&self.session).clone();
        let bearer = self.resolve_bearer_token()?;
        let mut request = self
            .agent
            .post(&self.url)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .header("Accept", "application/json, text/event-stream")
            .content_type("application/json");
        if let Some(token) = &bearer {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        if let Some(session) = &session {
            request = request
                .header("Mcp-Session-Id", session)
                .header("MCP-Protocol-Version", &self.protocol);
        }
        let mut response = request
            .send(message.to_string())
            .map_err(|e| format!("HTTP: {}", redact_value(&e.to_string(), bearer.as_deref())))?;
        let status = response.status().as_u16();
        let returned = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .and_then(sanitize_session_id);
        let body = response.body_mut().read_to_string().map_err(|e| {
            format!(
                "HTTP reply unreadable: {}",
                redact_value(&e.to_string(), bearer.as_deref())
            )
        })?;
        if status == 404 && session.is_some() {
            // The server ended the session: this upstream is gone.
            if self.alive.swap(false, Ordering::SeqCst) {
                let _ = self.events.send(Event::UpstreamClosed(self.alias.clone()));
            }
        }
        Ok(Reply {
            status,
            session: returned,
            body,
        })
    }

    fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, UpstreamError> {
        if !self.alive() {
            return Err(UpstreamError::Transport("session ended".to_string()));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let reply = self
            .post(&message, timeout)
            .map_err(UpstreamError::Transport)?;
        if method == "initialize"
            && let Some(session) = reply.session
        {
            *lock(&self.session) = Some(session);
        }
        if !(200..300).contains(&reply.status) {
            return Err(UpstreamError::Transport(format!("HTTP {}", reply.status)));
        }
        let messages = reply_messages(&reply.body);
        let answer = select_reply_answer(&messages, id)
            .map_err(|detail| UpstreamError::Transport(format!("{method}: {detail}")))?;
        for message in &messages {
            if message.get("id").and_then(Value::as_u64) == Some(id)
                && message.get("method").is_none()
            {
                continue;
            }
            self.server_message(message);
        }
        match answer {
            Some(response) => match response.get("error") {
                Some(object) => Err(UpstreamError::Rpc(object.clone())),
                None => Ok(response.get("result").cloned().unwrap_or(Value::Null)),
            },
            None => Err(UpstreamError::Transport(format!(
                "{method}: the reply carried no response to request {id}"
            ))),
        }
    }

    /// Something the server sent beside the response: a list change to
    /// relay, a ping to answer, anything else ignored.
    fn server_message(&self, message: &Value) {
        match message.get("method").and_then(Value::as_str) {
            Some("notifications/tools/list_changed") => {
                let _ = self.events.send(Event::UpstreamChanged);
            }
            Some("ping") => {
                if let Some(id) = message.get("id") {
                    let _ = self.post(
                        &json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
                        LIST_TIMEOUT,
                    );
                }
            }
            _ => {}
        }
    }
}

/// The JSON-RPC messages in one reply body: the `data:` of each SSE
/// event, or the whole body when it is plain JSON. A batch array is
/// flattened. Anything that does not parse is skipped.
fn reply_messages(body: &str) -> Vec<Value> {
    let mut messages = Vec::new();
    let mut push = |text: &str| {
        if messages.len() >= MAX_REPLY_MESSAGES {
            return;
        }
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Array(items)) => {
                let remaining = MAX_REPLY_MESSAGES.saturating_sub(messages.len());
                messages.extend(items.into_iter().take(remaining));
            }
            Ok(value) => messages.push(value),
            Err(_) => {}
        }
    };
    let trimmed = body.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        push(trimmed);
        return messages;
    }
    let mut data = String::new();
    for line in body.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            if !data.is_empty() {
                push(&data);
                data.clear();
            }
        } else if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        }
    }
    if !data.is_empty() {
        push(&data);
    }
    messages
}

impl Upstream for HttpUpstream {
    fn alias(&self) -> &str {
        &self.alias
    }

    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    fn list_tools(&self) -> Result<Vec<Value>, String> {
        list_pages(|params| self.request("tools/list", params, LIST_TIMEOUT))
    }

    fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, UpstreamError> {
        self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
            CALL_TIMEOUT,
        )
    }
}

impl Drop for HttpUpstream {
    fn drop(&mut self) {
        // End the session so the server can free it; a server that does
        // not allow this answers 405, which is fine.
        let Some(session) = lock(&self.session).take() else {
            return;
        };
        if !self.alive() {
            return;
        }
        let mut request = self
            .agent
            .delete(&self.url)
            .config()
            .timeout_global(Some(CLOSE_TIMEOUT))
            .build()
            .header("Mcp-Session-Id", &session)
            .header("MCP-Protocol-Version", &self.protocol);
        if let Ok(Some(token)) = self.resolve_bearer_token() {
            request = request.header("Authorization", &format!("Bearer {token}"));
        }
        let _ = request.call();
    }
}

/// Credential-free health probe classification covering the five #32235
/// failure modes plus `Healthy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthProbeClass {
    Healthy,
    MissingConnector,
    PermissionDenied,
    BrokerOutage,
    StaleMirrorOrRateLimit,
    RunnerFailure,
}

impl HealthProbeClass {
    pub fn as_str(self) -> &'static str {
        match self {
            HealthProbeClass::Healthy => "healthy",
            HealthProbeClass::MissingConnector => "missing_connector",
            HealthProbeClass::PermissionDenied => "permission_denied",
            HealthProbeClass::BrokerOutage => "broker_outage",
            HealthProbeClass::StaleMirrorOrRateLimit => "stale_mirror_or_rate_limit",
            HealthProbeClass::RunnerFailure => "runner_failure",
        }
    }

    pub fn is_healthy(self) -> bool {
        self == HealthProbeClass::Healthy
    }
}

/// Transport-layer failure kind observed during a probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeTransportError {
    Dns,
    ConnectionRefused,
    Timeout,
    Tls,
    Other,
}

/// Input signals to [`classify_probe`]. Never carries raw tokens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProbeInput {
    pub endpoint_configured: bool,
    pub http_status: Option<u16>,
    pub www_authenticate: Option<String>,
    pub has_resource_metadata: bool,
    pub retry_after: Option<String>,
    pub rate_limit_remaining: Option<u64>,
    pub stale: Option<bool>,
    pub read_only_mode: Option<bool>,
    pub error_kind: Option<ProbeTransportError>,
    pub error_code: Option<String>,
    pub runner_status: Option<String>,
    pub detail: Option<String>,
}

/// Credential-free probe classification result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeReport {
    pub class: HealthProbeClass,
    pub healthy: bool,
    pub http_status: Option<u16>,
    pub stale: bool,
    pub read_only_mode: bool,
    pub reason: String,
    pub action: &'static str,
}

impl ProbeReport {
    pub fn to_json(&self) -> Value {
        json!({
            "class": self.class.as_str(),
            "healthy": self.healthy,
            "http_status": self.http_status,
            "stale": self.stale,
            "read_only_mode": self.read_only_mode,
            "reason": self.reason,
            "action": self.action,
        })
    }
}

/// Strip bearer tokens, known credential prefixes, query-string secrets,
/// and any caller-supplied secret values from diagnostic text.
pub fn sanitize_probe_text(input: &str, extra_secrets: &[&str]) -> String {
    let mut out = input.to_string();
    for secret in extra_secrets {
        if !secret.is_empty() {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    // Redact "Bearer <value>" case-insensitively while preserving prefix.
    let mut result = String::with_capacity(out.len());
    let mut cursor = 0;
    let lower = out.to_ascii_lowercase();
    while let Some(rel) = lower[cursor..].find("bearer ") {
        let start = cursor + rel;
        result.push_str(&out[cursor..start]);
        result.push_str("Bearer [REDACTED]");
        let after = start + "bearer ".len();
        let end = out[after..]
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | '}'))
            .map(|i| after + i)
            .unwrap_or(out.len());
        cursor = end;
    }
    result.push_str(&out[cursor..]);

    // Redact token-like whitespace/punctuation-delimited words.
    let mut cleaned = String::with_capacity(result.len());
    let mut word_start = None;
    for (idx, ch) in result.char_indices() {
        let is_sep = ch.is_whitespace() || matches!(ch, '"' | '\'' | ',' | ';' | '&' | ')' | '}');
        if is_sep {
            if let Some(start) = word_start.take() {
                push_sanitized_segment(&mut cleaned, &result[start..idx]);
            }
            cleaned.push(ch);
        } else if word_start.is_none() {
            word_start = Some(idx);
        }
    }
    if let Some(start) = word_start {
        push_sanitized_segment(&mut cleaned, &result[start..]);
    }
    cleaned
}

fn is_secret_query_key(key: &str) -> bool {
    let lk = key.to_ascii_lowercase();
    let trimmed = lk.trim_start_matches(['?', '&']);
    matches!(
        trimmed,
        "token"
            | "access_token"
            | "refresh_token"
            | "bootstrap_token"
            | "api_key"
            | "apikey"
            | "x-api-key"
            | "x_api_key"
            | "x-auth-token"
            | "x_auth_token"
            | "access_key"
            | "key"
            | "auth"
            | "authorization"
            | "bearer"
            | "secret"
            | "client_secret"
            | "password"
            | "passwd"
            | "private_key"
            | "credential"
            | "credentials"
    )
}

fn push_sanitized_query(out: &mut String, query: &str) {
    for (idx, part) in query.split('&').enumerate() {
        if idx > 0 {
            out.push('&');
        }
        if let Some((key, val)) = part.split_once('=') {
            if is_secret_query_key(key) || looks_like_raw_token(val) {
                out.push_str(key);
                out.push_str("=[REDACTED]");
            } else {
                out.push_str(part);
            }
        } else if looks_like_raw_token(part) {
            out.push_str("[REDACTED]");
        } else {
            out.push_str(part);
        }
    }
}

fn push_sanitized_fragment(out: &mut String, frag: &str) {
    for (idx, part) in frag.split('#').enumerate() {
        if idx > 0 {
            out.push('#');
        }
        if part.contains('=') {
            push_sanitized_query(out, part);
        } else if looks_like_raw_token(part) {
            out.push_str("[REDACTED]");
        } else {
            out.push_str(part);
        }
    }
}

fn push_sanitized_atom(out: &mut String, segment: &str) {
    if let Some((before_q, rest)) = segment.split_once('?') {
        if looks_like_raw_token(before_q) {
            out.push_str("[REDACTED]");
        } else {
            out.push_str(before_q);
        }
        out.push('?');
        push_sanitized_query(out, rest);
        return;
    }
    if segment.contains('&') && segment.contains('=') {
        push_sanitized_query(out, segment);
        return;
    }
    if let Some((key, val)) = segment.split_once('=') {
        if is_secret_query_key(key) || looks_like_raw_token(val) {
            out.push_str(key);
            out.push_str("=[REDACTED]");
            return;
        }
    }
    if looks_like_raw_token(segment) {
        out.push_str("[REDACTED]");
    } else {
        out.push_str(segment);
    }
}

fn push_sanitized_segment(out: &mut String, segment: &str) {
    if let Some((before_f, frag)) = segment.split_once('#') {
        push_sanitized_atom(out, before_f);
        out.push('#');
        push_sanitized_fragment(out, frag);
        return;
    }
    push_sanitized_atom(out, segment);
}

/// Deterministic, credential-free classifier distinguishing all five
/// #32235 failure classes plus `Healthy`.
pub fn classify_probe(input: &ProbeInput) -> ProbeReport {
    let sanitized_detail = input
        .detail
        .as_deref()
        .map(|d| sanitize_probe_text(d, &[]))
        .filter(|d| !d.is_empty());
    let code = input
        .error_code
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let runner_state = input
        .runner_status
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let www_auth_lower = input
        .www_authenticate
        .as_deref()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let stale = input.stale.unwrap_or(false);
    let read_only_mode = input.read_only_mode.unwrap_or(false);

    let report = |class: HealthProbeClass, reason: String, action: &'static str| ProbeReport {
        class,
        healthy: class.is_healthy(),
        http_status: input.http_status,
        stale: stale
            || class == HealthProbeClass::StaleMirrorOrRateLimit && input.http_status != Some(429),
        read_only_mode,
        reason: sanitize_probe_text(&reason, &[]),
        action,
    };

    if !input.endpoint_configured {
        return report(
            HealthProbeClass::MissingConnector,
            sanitized_detail
                .unwrap_or_else(|| "MCP connector endpoint is not configured".to_string()),
            "install or configure the MCP connector URL",
        );
    }

    if let Some(err_kind) = input.error_kind {
        let kind_label = match err_kind {
            ProbeTransportError::Dns => "DNS lookup failed",
            ProbeTransportError::ConnectionRefused => "connection refused",
            ProbeTransportError::Timeout => "request timed out",
            ProbeTransportError::Tls => "TLS handshake failed",
            ProbeTransportError::Other => "transport unreachable",
        };
        return report(
            HealthProbeClass::BrokerOutage,
            sanitized_detail
                .map(|d| format!("broker {kind_label}: {d}"))
                .unwrap_or_else(|| format!("broker {kind_label}")),
            "check mcpx / fleet-hosted availability and retry",
        );
    }

    if input.http_status == Some(429)
        || input.retry_after.is_some()
        || input.rate_limit_remaining == Some(0)
        || stale
        || read_only_mode
    {
        let reason = if input.http_status == Some(429) || input.retry_after.is_some() {
            "rate limited (HTTP 429 / Retry-After)".to_string()
        } else if input.rate_limit_remaining == Some(0) {
            "GitHub API rate limit exhausted".to_string()
        } else if read_only_mode {
            "mirror is operating in read-only fallback mode".to_string()
        } else {
            "mirror snapshot is stale".to_string()
        };
        return report(
            HealthProbeClass::StaleMirrorOrRateLimit,
            sanitized_detail
                .map(|d| format!("{reason}: {d}"))
                .unwrap_or(reason),
            "back off on writes and wait for mirror refresh or rate-limit reset",
        );
    }

    if matches!(
        code.as_str(),
        "connector_missing"
            | "connector_not_installed"
            | "endpoint_not_found"
            | "missing_resource_metadata"
    ) || matches!(input.http_status, Some(404 | 410))
    {
        return report(
            HealthProbeClass::MissingConnector,
            sanitized_detail.unwrap_or_else(|| {
                "MCP connector endpoint or resource metadata not found".to_string()
            }),
            "verify connector installation and OAuth resource metadata endpoint",
        );
    }

    // A 401 with a WWW-Authenticate header lacking resource_metadata and
    // lacking OAuth error hints indicates a missing/unconfigured MCP endpoint.
    let unadvertised_401 = input.http_status == Some(401)
        && !input.has_resource_metadata
        && input.www_authenticate.is_some()
        && !www_auth_lower.contains("resource_metadata")
        && !www_auth_lower.contains("insufficient_scope")
        && !www_auth_lower.contains("invalid_token")
        && code.is_empty();
    if unadvertised_401 {
        return report(
            HealthProbeClass::MissingConnector,
            sanitized_detail.unwrap_or_else(|| {
                "endpoint returned 401 without MCP resource_metadata".to_string()
            }),
            "point the client at an OAuth-enabled MCP endpoint",
        );
    }

    if matches!(input.http_status, Some(401 | 403))
        || matches!(
            code.as_str(),
            "insufficient_scope"
                | "invalid_token"
                | "revoked"
                | "revoked_agent"
                | "forbidden"
                | "forbidden_capability"
                | "wrong_repo"
                | "repo_not_allowed"
                | "access_denied"
        )
    {
        let reason = if !code.is_empty() {
            format!("permission denied ({code})")
        } else {
            format!(
                "permission denied (HTTP {})",
                input.http_status.unwrap_or(403)
            )
        };
        return report(
            HealthProbeClass::PermissionDenied,
            sanitized_detail
                .map(|d| format!("{reason}: {d}"))
                .unwrap_or(reason),
            "re-enroll or verify granted scopes, repo allowlist, and agent revocation status",
        );
    }

    if matches!(input.http_status, Some(500..=599)) {
        return report(
            HealthProbeClass::BrokerOutage,
            sanitized_detail.unwrap_or_else(|| {
                format!("broker returned HTTP {}", input.http_status.unwrap_or(500))
            }),
            "check mcpx / fleet-hosted service health and retry",
        );
    }

    if matches!(
        runner_state.as_str(),
        "failure" | "failed" | "timed_out" | "cancelled" | "unavailable" | "offline" | "error"
    ) || matches!(
        code.as_str(),
        "runner_failure" | "runner_unavailable" | "workflow_failed" | "dispatch_failed"
    ) {
        let reason = if !runner_state.is_empty() {
            format!("runner/workflow failure ({runner_state})")
        } else {
            format!("runner/workflow failure ({code})")
        };
        return report(
            HealthProbeClass::RunnerFailure,
            sanitized_detail
                .map(|d| format!("{reason}: {d}"))
                .unwrap_or(reason),
            "inspect the dispatched workflow run receipt and runner pool health",
        );
    }

    if let Some(status) = input.http_status
        && !(200..300).contains(&status)
    {
        return report(
            HealthProbeClass::MissingConnector,
            sanitized_detail.unwrap_or_else(|| format!("unexpected HTTP status {status}")),
            "verify MCP endpoint URL and protocol compatibility",
        );
    }

    report(
        HealthProbeClass::Healthy,
        sanitized_detail.unwrap_or_else(|| "probe checks passed".to_string()),
        "none",
    )
}

/// Run a single credential-free HTTP GET probe against `url` (never sends
/// `Authorization` headers) and classify the outcome.
pub fn probe_endpoint(url: &str, timeout: Duration) -> ProbeReport {
    if url.trim().is_empty() {
        return classify_probe(&ProbeInput {
            endpoint_configured: false,
            ..Default::default()
        });
    }
    if let Err(err) = validate_endpoint_url(url) {
        return classify_probe(&ProbeInput {
            endpoint_configured: false,
            detail: Some(err),
            ..Default::default()
        });
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(timeout))
        .http_status_as_error(false)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let result = agent
        .get(url)
        .config()
        .timeout_global(Some(timeout))
        .build()
        .header("Accept", "application/json")
        .call();
    match result {
        Ok(mut response) => {
            let status = response.status().as_u16();
            let www_authenticate = response
                .headers()
                .get("www-authenticate")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let has_resource_metadata = www_authenticate
                .as_deref()
                .is_some_and(|w| w.to_ascii_lowercase().contains("resource_metadata"));
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let rate_limit_remaining = response
                .headers()
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok());
            let body = response.body_mut().read_to_string().unwrap_or_default();
            let parsed = serde_json::from_str::<Value>(&body).ok();
            let stale = parsed
                .as_ref()
                .and_then(|v| v.get("stale"))
                .and_then(Value::as_bool);
            let read_only_mode = parsed
                .as_ref()
                .and_then(|v| v.get("read_only_mode").or_else(|| v.get("read_only")))
                .and_then(Value::as_bool)
                .filter(|b| *b && status != 200);
            let error_code = parsed
                .as_ref()
                .and_then(|v| v.get("error"))
                .and_then(Value::as_str)
                .map(str::to_string);
            classify_probe(&ProbeInput {
                endpoint_configured: true,
                http_status: Some(status),
                www_authenticate,
                has_resource_metadata,
                retry_after,
                rate_limit_remaining,
                stale,
                read_only_mode,
                error_code,
                ..Default::default()
            })
        }
        Err(err) => {
            let msg = err.to_string();
            let lower = msg.to_ascii_lowercase();
            let error_kind = if lower.contains("timeout") || lower.contains("timed out") {
                ProbeTransportError::Timeout
            } else if lower.contains("dns") || lower.contains("name or service") {
                ProbeTransportError::Dns
            } else if lower.contains("refused") {
                ProbeTransportError::ConnectionRefused
            } else if lower.contains("tls") || lower.contains("certificate") {
                ProbeTransportError::Tls
            } else {
                ProbeTransportError::Other
            };
            classify_probe(&ProbeInput {
                endpoint_configured: true,
                error_kind: Some(error_kind),
                detail: Some(msg),
                ..Default::default()
            })
        }
    }
}

#[cfg(test)]
mod tests {
    //! Oracles:
    //! - Existing Streamable HTTP framing tests (JSON vs SSE).
    //! - AuthSource safety invariant: only reference names accepted; raw tokens,
    //!   JWTs, `Bearer ` prefixes, userinfo URLs, and query-string tokens rejected.
    //! - Zero-leak invariant: `Debug` output, errors, and `ProbeReport` JSON
    //!   never contain resolved token values.
    //! - Probe classifier oracle: each of the five #32235 failure classes plus
    //!   `Healthy` maps deterministically from its documented signals.

    use super::super::is_http_endpoint;
    use super::*;
    use proptest::prelude::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    struct AuthMockServer {
        url: String,
        auth_headers: Arc<Mutex<Vec<Option<String>>>>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl AuthMockServer {
        fn start(expected: usize) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
            let addr = listener.local_addr().expect("local addr");
            let auth_headers = Arc::new(Mutex::new(Vec::new()));
            let log = Arc::clone(&auth_headers);
            let handle = thread::spawn(move || {
                for idx in 0..expected {
                    let (mut stream, _) = listener.accept().expect("accept");
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let auth = raw.lines().find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        if k.eq_ignore_ascii_case("authorization") {
                            Some(v.trim().to_string())
                        } else {
                            None
                        }
                    });
                    log.lock().unwrap().push(auth);
                    let body = if idx == 0 {
                        json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":PROTOCOL_VERSIONS[0]}}).to_string()
                    } else {
                        String::new()
                    };
                    let status = if idx == 0 { "200 OK" } else { "202 Accepted" };
                    let extra = if idx == 0 {
                        "Mcp-Session-Id: sess-1\r\n"
                    } else {
                        ""
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                }
            });
            Self {
                url: format!("http://{addr}/mcp"),
                auth_headers,
                handle: Some(handle),
            }
        }

        fn headers(&self) -> Vec<Option<String>> {
            self.auth_headers.lock().unwrap().clone()
        }
    }

    impl Drop for AuthMockServer {
        fn drop(&mut self) {
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    #[test]
    fn http_endpoints_are_told_from_commands() {
        assert!(is_http_endpoint("http://127.0.0.1:7777/mcp"));
        assert!(is_http_endpoint("https://example.test/mcp"));
        assert!(!is_http_endpoint("mcpx serve"));
        assert!(!is_http_endpoint("sh -c 'curl http://x'"));
    }

    #[test]
    fn a_json_body_is_one_message() {
        let messages = reply_messages(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        assert_eq!(messages, vec![json!({"jsonrpc":"2.0","id":3,"result":{}})]);
    }

    #[test]
    fn sse_events_are_read_in_order_and_split_data_lines_join() {
        let body = "event: message\r\ndata: {\"jsonrpc\":\"2.0\",\r\ndata: \"method\":\"notifications/tools/list_changed\"}\r\n\r\n: comment\nid: 7\ndata:{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\n\n";
        let messages = reply_messages(body);
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert_eq!(messages[0]["method"], "notifications/tools/list_changed");
        assert_eq!(messages[1]["id"], 2);
    }

    #[test]
    fn an_sse_event_without_its_blank_line_still_counts() {
        let messages = reply_messages("data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}");
        assert_eq!(messages.len(), 1);
    }

    #[test]
    fn sanitize_session_id_rejects_blank_control_chars_and_oversized_values() {
        assert_eq!(
            sanitize_session_id("  sess-abc_123  "),
            Some("sess-abc_123".to_string())
        );
        assert_eq!(sanitize_session_id(""), None);
        assert_eq!(sanitize_session_id("   "), None);
        assert_eq!(sanitize_session_id("sess\r\nX-Injected: 1"), None);
        assert_eq!(sanitize_session_id("sess with space"), None);
        assert_eq!(sanitize_session_id("sess\0nul"), None);
        let too_long = "a".repeat(MAX_SESSION_ID_BYTES + 1);
        assert_eq!(sanitize_session_id(&too_long), None);
    }

    #[test]
    fn select_reply_answer_rejects_duplicate_response_ids() {
        let dup = vec![
            json!({"jsonrpc": "2.0", "id": 7, "result": {"ok": true}}),
            json!({"jsonrpc": "2.0", "id": 7, "result": {"ok": false}}),
        ];
        let err = select_reply_answer(&dup, 7).expect_err("duplicate response id must fail closed");
        assert!(err.contains("duplicate JSON-RPC response"));

        let single = vec![
            json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}),
            json!({"jsonrpc": "2.0", "id": 7, "result": {"ok": true}}),
        ];
        let found = select_reply_answer(&single, 7)
            .expect("single response")
            .expect("present");
        assert_eq!(found["result"]["ok"], true);
    }

    #[test]
    fn reply_messages_caps_fanout_at_max_reply_messages() {
        let mut body = String::from("[");
        for i in 0..(MAX_REPLY_MESSAGES + 25) {
            if i > 0 {
                body.push(',');
            }
            body.push_str(&format!(r#"{{"jsonrpc":"2.0","id":{i},"result":{{}}}}"#));
        }
        body.push(']');
        let messages = reply_messages(&body);
        assert_eq!(messages.len(), MAX_REPLY_MESSAGES);
    }

    #[test]
    fn attaches_bearer_header_from_resolver_and_never_leaks_in_debug() {
        // Oracle: F30 auth invariant — Authorization: Bearer attached on POST and DELETE,
        // while Debug prints only the reference name and never the raw secret.
        let secret = "super-secret-fixture-token-987654";
        let server = AuthMockServer::start(3);
        let (tx, _rx) = mpsc::channel();
        let auth = AuthSource::env_var("FLEET_MCP_TEST_TOKEN").unwrap();
        let resolver: AuthResolver = Arc::new(move |src| match src {
            AuthSource::EnvVar(k) if k == "FLEET_MCP_TEST_TOKEN" => Some(secret.to_string()),
            _ => None,
        });
        let upstream =
            HttpUpstream::attach_with_resolver("fleet", &server.url, Some(auth), resolver, tx)
                .unwrap();
        let debug = format!("{upstream:?}");
        assert!(debug.contains("env:FLEET_MCP_TEST_TOKEN"), "{debug}");
        assert!(
            !debug.contains(secret),
            "Debug must never expose raw bearer token: {debug}"
        );
        drop(upstream);
        assert_eq!(
            server.headers(),
            vec![
                Some(format!("Bearer {secret}")),
                Some(format!("Bearer {secret}")),
                Some(format!("Bearer {secret}")),
            ]
        );
    }

    #[test]
    fn omits_authorization_header_cleanly_when_unset() {
        // Oracle: F30 unset env var / missing secret-store ref omits Authorization header.
        let server = AuthMockServer::start(3);
        let (tx, _rx) = mpsc::channel();
        let auth = AuthSource::secret_store_ref("fleet.mcp.access-token").unwrap();
        let resolver: AuthResolver = Arc::new(|_| None);
        let upstream =
            HttpUpstream::attach_with_resolver("fleet", &server.url, Some(auth), resolver, tx)
                .unwrap();
        drop(upstream);
        assert_eq!(server.headers(), vec![None, None, None]);
    }

    #[test]
    fn rejects_raw_tokens_in_auth_source_and_endpoint_urls() {
        // Oracle: F30 zero-secret-in-argv/URL invariant.
        for bad_env in [
            "",
            "Bearer abc",
            "eyJhbGciOiJSUzI1NiJ9.payload.sig",
            "ghp_1234567890",
            "mcpx_abc123",
            "FLEET-TOKEN",
            "1BAD",
        ] {
            assert!(
                AuthSource::env_var(bad_env).is_err(),
                "expected rejection for env var {bad_env:?}"
            );
        }
        assert!(AuthSource::secret_store_ref("Bearer xyz").is_err());
        assert!(AuthSource::secret_store_ref("eyJhbGciOi.x.y").is_err());
        assert!(AuthSource::from_names(Some("TOK_A"), Some("ref.a")).is_err());

        for bad_url in [
            "https://user:pass@mcpx.security.cab/mcp",
            "https://mcpx.security.cab/mcp?token=abc",
            "https://mcpx.security.cab/mcp?access_token=abc",
            "https://mcpx.security.cab/mcp?bootstrap_token=abc",
            "ftp://mcpx.security.cab/mcp",
        ] {
            assert!(
                validate_endpoint_url(bad_url).is_err(),
                "expected rejection for url {bad_url:?}"
            );
        }
    }

    #[test]
    fn classifies_all_five_failure_modes_and_healthy() {
        // Oracle: #32235 credential-free probe classification matrix.
        let healthy = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(200),
            ..Default::default()
        });
        assert_eq!(healthy.class, HealthProbeClass::Healthy);
        assert!(healthy.healthy);

        let missing_unconfigured = classify_probe(&ProbeInput::default());
        assert_eq!(
            missing_unconfigured.class,
            HealthProbeClass::MissingConnector
        );

        let missing_404 = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(404),
            ..Default::default()
        });
        assert_eq!(missing_404.class, HealthProbeClass::MissingConnector);

        let missing_no_metadata = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(401),
            www_authenticate: Some("Bearer realm=\"other\"".to_string()),
            has_resource_metadata: false,
            ..Default::default()
        });
        assert_eq!(
            missing_no_metadata.class,
            HealthProbeClass::MissingConnector
        );

        let perm_401_metadata = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(401),
            www_authenticate: Some(
                "Bearer resource_metadata=\"https://mcpx.security.cab/.well-known/oauth-protected-resource\""
                    .to_string(),
            ),
            has_resource_metadata: true,
            ..Default::default()
        });
        assert_eq!(perm_401_metadata.class, HealthProbeClass::PermissionDenied);

        let perm_403 = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(403),
            error_code: Some("insufficient_scope".to_string()),
            ..Default::default()
        });
        assert_eq!(perm_403.class, HealthProbeClass::PermissionDenied);

        let outage_503 = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(503),
            ..Default::default()
        });
        assert_eq!(outage_503.class, HealthProbeClass::BrokerOutage);

        let outage_timeout = classify_probe(&ProbeInput {
            endpoint_configured: true,
            error_kind: Some(ProbeTransportError::Timeout),
            ..Default::default()
        });
        assert_eq!(outage_timeout.class, HealthProbeClass::BrokerOutage);

        let rate_429 = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(429),
            retry_after: Some("60".to_string()),
            ..Default::default()
        });
        assert_eq!(rate_429.class, HealthProbeClass::StaleMirrorOrRateLimit);

        let stale_mirror = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(200),
            stale: Some(true),
            read_only_mode: Some(true),
            ..Default::default()
        });
        assert_eq!(stale_mirror.class, HealthProbeClass::StaleMirrorOrRateLimit);
        assert!(stale_mirror.stale);
        assert!(stale_mirror.read_only_mode);

        let runner_fail = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(200),
            runner_status: Some("failure".to_string()),
            ..Default::default()
        });
        assert_eq!(runner_fail.class, HealthProbeClass::RunnerFailure);
    }

    #[test]
    fn probe_report_sanitizes_embedded_credentials() {
        // Oracle: zero-leak invariant — probe outputs contain no bearer tokens,
        // JWTs, or token-prefixed secrets.
        let secret = "mcpx_live_fixture_secret_value";
        let report = classify_probe(&ProbeInput {
            endpoint_configured: true,
            http_status: Some(401),
            error_code: Some("invalid_token".to_string()),
            detail: Some(format!(
                "Authorization: Bearer abc.def.ghi failed for {secret} and token=rawval123"
            )),
            ..Default::default()
        });
        let rendered = report.to_json().to_string();
        assert!(!rendered.contains("abc.def.ghi"), "{rendered}");
        assert!(!rendered.contains(secret), "{rendered}");
        assert!(!rendered.contains("rawval123"), "{rendered}");
        assert!(rendered.contains("[REDACTED]"), "{rendered}");
    }

    #[test]
    fn sanitize_probe_text_redacts_url_query_secret_params() {
        // Oracle: Challenger 2 #6 — every &-separated secret query param is redacted independently.
        let cases = [
            (
                "GET https://example.com/mcp?api_key=SECRET_KEY_12345 failed",
                "SECRET_KEY_12345",
            ),
            (
                "GET https://example.com/mcp?secret=SECRET_VAL_12345 failed",
                "SECRET_VAL_12345",
            ),
            (
                "GET https://example.com/mcp?client_secret=SECRET_CS_12345 failed",
                "SECRET_CS_12345",
            ),
            (
                "GET https://example.com/mcp?api_key=SECRET_KEY_12345&foo=bar failed",
                "SECRET_KEY_12345",
            ),
            (
                "GET https://example.com/mcp?foo=bar&access_token=AT_VAL_999&apikey=AK_VAL_888 failed",
                "AT_VAL_999",
            ),
            (
                "GET https://example.com/mcp?foo=bar&apikey=AK_VAL_888#frag",
                "AK_VAL_888",
            ),
            (
                "GET https://example.com/mcp?password=PW_VAL_777&auth=AUTH_VAL_666 failed",
                "PW_VAL_777",
            ),
            (
                "GET https://example.com/mcp?password=PW_VAL_777&auth=AUTH_VAL_666 failed",
                "AUTH_VAL_666",
            ),
            (
                "GET https://example.com/mcp?key=KEY_VAL_555 failed",
                "KEY_VAL_555",
            ),
            (
                "GET https://example.com/mcp?page=1#api_key=SECRET_FRAG2 failed",
                "SECRET_FRAG2",
            ),
            (
                "GET https://example.com/mcp#access_token=SECRET_FRAG1 failed",
                "SECRET_FRAG1",
            ),
            (
                "GET https://example.com/mcp?page=1&x-api-key=SECRET_XAPI failed",
                "SECRET_XAPI",
            ),
            (
                "GET https://example.com/mcp?page=1&x_api_key=SECRET_XAPI2 failed",
                "SECRET_XAPI2",
            ),
            (
                "GET https://example.com/mcp?page=1&x-auth-token=SECRET_XAUTH failed",
                "SECRET_XAUTH",
            ),
            (
                "GET https://example.com/mcp?page=1&x_auth_token=SECRET_XAUTH2 failed",
                "SECRET_XAUTH2",
            ),
        ];
        for (input, secret) in cases {
            let out = sanitize_probe_text(input, &[]);
            assert!(!out.contains(secret), "leaked {secret} in {out:?}");
            assert!(out.contains("[REDACTED]"), "missing [REDACTED] in {out:?}");
        }
        // Non-secret param remains intact
        let mixed = sanitize_probe_text(
            "GET https://example.com/mcp?api_key=SECRET_KEY_12345&foo=bar failed",
            &[],
        );
        assert_eq!(
            mixed,
            "GET https://example.com/mcp?api_key=[REDACTED]&foo=bar failed"
        );
        let frag_mixed = sanitize_probe_text(
            "GET https://example.com/mcp?page=1#api_key=SECRET_FRAG2 failed",
            &[],
        );
        assert_eq!(
            frag_mixed,
            "GET https://example.com/mcp?page=1#api_key=[REDACTED] failed"
        );
    }

    proptest! {
        #[test]
        fn sanitize_probe_text_never_retains_bearer_secret(
            tok in "[A-Za-z0-9._-]{8,32}",
        ) {
            // Oracle: zero-leak property — any "Bearer <tok>" sequence is redacted.
            let raw = format!("auth failed with Bearer {tok}; retry later");
            let out = sanitize_probe_text(&raw, &[]);
            prop_assert!(!out.contains(&tok), "leaked token in: {out}");
            prop_assert!(out.contains("Bearer [REDACTED]"));
        }

        #[test]
        fn server_5xx_without_rate_limit_or_stale_is_broker_outage(
            status in 500u16..=599u16,
        ) {
            // Oracle: #32235 classification invariant — 5xx responses map to BrokerOutage.
            let report = classify_probe(&ProbeInput {
                endpoint_configured: true,
                http_status: Some(status),
                ..Default::default()
            });
            prop_assert_eq!(report.class, HealthProbeClass::BrokerOutage);
            prop_assert!(!report.healthy);
        }
    }
}
