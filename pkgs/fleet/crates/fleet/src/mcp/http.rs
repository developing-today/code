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
//! starts on its own, and authorization headers.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, mpsc};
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
        if message.get("id").and_then(Value::as_u64) == Some(id)
            && message.get("method").is_none()
        {
            if answer.is_some() {
                return Err(format!("duplicate JSON-RPC response for request {id}"));
            }
            answer = Some(message.clone());
        }
    }
    Ok(answer)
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
    session: Mutex<Option<String>>,
    protocol: String,
    next_id: AtomicU64,
    alive: AtomicBool,
    events: mpsc::Sender<Event>,
}

impl HttpUpstream {
    /// Run the MCP handshake with the server at `url`. Request ids count
    /// up from 1, as a stdio upstream's do.
    pub fn attach(
        alias: &str,
        url: &str,
        events: mpsc::Sender<Event>,
    ) -> Result<HttpUpstream, String> {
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
                UpstreamError::Rpc(object) => format!("initialize refused: {object}"),
                UpstreamError::Transport(message) => format!("initialize: {message}"),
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

    fn post(&self, message: &Value, timeout: Duration) -> Result<Reply, String> {
        let session = lock(&self.session).clone();
        let mut request = self
            .agent
            .post(&self.url)
            .config()
            .timeout_global(Some(timeout))
            .build()
            .header("Accept", "application/json, text/event-stream")
            .content_type("application/json");
        if let Some(session) = &session {
            request = request
                .header("Mcp-Session-Id", session)
                .header("MCP-Protocol-Version", &self.protocol);
        }
        let mut response = request
            .send(message.to_string())
            .map_err(|e| format!("HTTP: {e}"))?;
        let status = response.status().as_u16();
        let returned = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .and_then(sanitize_session_id);
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("HTTP reply unreadable: {e}"))?;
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
        let _ = self
            .agent
            .delete(&self.url)
            .config()
            .timeout_global(Some(CLOSE_TIMEOUT))
            .build()
            .header("Mcp-Session-Id", &session)
            .header("MCP-Protocol-Version", &self.protocol)
            .call();
    }
}

#[cfg(test)]
mod tests {
    use super::super::is_http_endpoint;
    use super::*;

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
        assert_eq!(sanitize_session_id("  sess-abc_123  "), Some("sess-abc_123".to_string()));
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
}
