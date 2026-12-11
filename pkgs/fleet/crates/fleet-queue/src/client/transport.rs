//! broker/direct transport for the repo-queue client (split from client.rs, #8588).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::process::exit;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use super::*;

pub(super) const QUEUE_BROKER_PORT: u64 = 4801;
pub(super) const DEFAULT_QUEUE: &str = "repo-health-code-shadow";
pub(super) const DEFAULT_WORKER: &str = "repo-worker-code";
pub(super) const TELEMETRY_FIELDS: [&str; 4] = ["pool", "model", "effort", "cost_usd"];
pub(super) const TERMINAL_STATUSES: [&str; 3] = ["done", "cancelled", "failed"];

pub(super) fn home() -> String {
    crate::home::from_env().unwrap_or_else(|error| die(3, error))
}

pub(super) fn eprint(s: &str) {
    eprintln!("{s}");
}

pub(super) fn die(code: i32, msg: &str) -> ! {
    eprintln!("repo-queue: {msg}");
    exit(code);
}

pub(super) fn print_json(v: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(v).unwrap_or_else(|_| "null".to_string())
    );
}

// ---------------------------------------------------------------------------
// Session-proxy transport
// ---------------------------------------------------------------------------

pub(super) fn broker_sock() -> String {
    // #6218: ask fleet-config instead of hardcoding the path --
    // env beats the config file beats the compiled-in default,
    // which is the same path broker_sock_from_home builds. A
    // config load error falls back to the home-anchored default.
    match fleet_config::Config::load() {
        Ok(cfg) => cfg.broker_socket().to_string_lossy().into_owned(),
        Err(_) => broker_sock_from_home(Some(&home())).unwrap_or_else(|error| die(3, error)),
    }
}

pub(super) fn broker_sock_from_home(home_dir: Option<&str>) -> Result<String, &'static str> {
    let home = crate::home::resolve(home_dir)?;
    Ok(format!("{home}/.cache/laptop-agent/broker.sock"))
}

// ---------------------------------------------------------------------------
// Direct-broker transport (on-laptop use: the opencode claimant and
// the worker sessions it launches run on the same host as the
// queue-broker, where no session proxy exists). Selected by
// REPO_QUEUE_BROKER_URL or ~/.config/repo-queue/broker-url; the token
// comes from REPO_QUEUE_TOKEN_FILE or ~/.config/queue-broker/token.
// With neither configured, the session-proxy transport below is used,
// exactly as before.
// ---------------------------------------------------------------------------

pub(super) fn direct_broker_url() -> Option<String> {
    if let Ok(u) = std::env::var("REPO_QUEUE_BROKER_URL") {
        let u = u.trim().to_string();
        if !u.is_empty() {
            return Some(u);
        }
    }
    let p = format!("{}/.config/repo-queue/broker-url", home());
    if let Ok(s) = std::fs::read_to_string(&p) {
        let u = s.trim().to_string();
        if !u.is_empty() {
            return Some(u);
        }
    }
    None
}

/// The direct route to the queue-broker (#6218): its TCP
/// listener, or its Unix socket (the broker dual-binds both,
/// #6216). Selected by [`direct_route`].
#[derive(Debug, PartialEq, Eq)]
pub(super) enum DirectRoute {
    Tcp(String),
    Unix(std::path::PathBuf),
}

/// Parse a configured broker URL into a route: `unix://<path>`
/// selects the socket; anything else keeps the historical
/// `http://host:port` TCP reading (validated in the TCP leg).
pub(super) fn route_from_configured_url(url: &str) -> Result<DirectRoute, String> {
    if let Some(p) = url.strip_prefix("unix://") {
        if p.is_empty() {
            return Err(format!("bad broker URL {url:?}"));
        }
        return Ok(DirectRoute::Unix(std::path::PathBuf::from(p)));
    }
    Ok(DirectRoute::Tcp(url.to_string()))
}

/// Which direct route, if any (#6218): an explicitly configured
/// URL (env or broker-url file) wins; otherwise fleet-config's
/// probe-based choice for the queue-broker role -- a live role
/// socket selects UDS, the TCP choice keeps today's behavior
/// (None: the session-proxy route below IS the sandbox's TCP
/// route, and sandbox consumers are untouched by design).
pub(super) fn direct_route() -> Option<DirectRoute> {
    if let Some(url) = direct_broker_url() {
        return match route_from_configured_url(&url) {
            Ok(route) => Some(route),
            Err(e) => die(3, &e),
        };
    }
    let cfg = fleet_config::Config::load().unwrap_or_default();
    match cfg.role_transport_choice("queue-broker") {
        Some(fleet_config::RoleTransport::Socket(socket)) => Some(DirectRoute::Unix(socket)),
        _ => None,
    }
}

pub(super) fn direct_token() -> Result<String, String> {
    let token_file_env = std::env::var("REPO_QUEUE_TOKEN_FILE").ok();
    let home_env = std::env::var("HOME").ok();
    let token_file = token_file_from_env(token_file_env.as_deref(), home_env.as_deref())
        .unwrap_or_else(|error| die(3, error));
    let token = crate::token_file::load_token_file(&token_file)?;
    Ok(token.trim().to_string())
}

/// Decode one complete HTTP chunked body. The direct transports read
/// through connection close, so an incomplete chunk is a definite
/// truncation rather than a request for more bytes.
pub(super) fn decode_chunked_body(mut rest: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoded = Vec::new();
    loop {
        let line_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| {
                "queue-broker response truncated inside a chunk-size line".to_string()
            })?;
        let line = std::str::from_utf8(&rest[..line_end])
            .map_err(|_| "queue-broker response has a non-ASCII chunk-size line".to_string())?;
        let size_field = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_field, 16).map_err(|_| {
            format!("queue-broker response has malformed chunk size {size_field:?}")
        })?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            loop {
                if rest.starts_with(b"\r\n") {
                    rest = &rest[2..];
                    if !rest.is_empty() {
                        return Err(
                            "queue-broker response has bytes after the terminal chunk".into()
                        );
                    }
                    return Ok(decoded);
                }
                let trailer_end = rest
                    .windows(2)
                    .position(|window| window == b"\r\n")
                    .ok_or_else(|| {
                        "queue-broker response truncated inside chunk trailers".to_string()
                    })?;
                if !rest[..trailer_end].contains(&b':') {
                    return Err("queue-broker response has a malformed chunk trailer".into());
                }
                rest = &rest[trailer_end + 2..];
            }
        }
        let chunk_end = size
            .checked_add(2)
            .ok_or_else(|| "queue-broker response chunk size overflow".to_string())?;
        if rest.len() < chunk_end {
            return Err("queue-broker response truncated inside a chunk".into());
        }
        if &rest[size..chunk_end] != b"\r\n" {
            return Err("queue-broker response chunk is missing its CRLF terminator".into());
        }
        decoded.extend_from_slice(&rest[..size]);
        rest = &rest[chunk_end..];
    }
}

/// #21579: HTTP statuses that mean the edge/tunnel, not the broker,
/// answered — a read may be retried; the status stays in the text.
fn is_transient_status(status: u64) -> bool {
    matches!(status, 502 | 503 | 504 | 530)
}

fn http_error(status: u64, msg: String) -> String {
    if is_transient_status(status) {
        format!("queue-broker transient HTTP {status}: {msg}")
    } else {
        msg
    }
}

/// #21579: read-only verbs a transient transport failure may retry.
/// Writes (e.g. /claim) are never blind-retried here.
fn is_read_only_verb(path: &str) -> bool {
    matches!(
        path,
        "/list" | "/meta" | "/note-list" | "/stack-list" | "/events-list" | "/health" | "/status"
    )
}

fn is_transient_transport_error(e: &str) -> bool {
    e.starts_with("queue-broker transient HTTP ")
        || e.starts_with("cannot connect to queue-broker")
        || e.starts_with("cannot connect to session proxy")
        || e.starts_with("queue-broker read failed")
        || e.starts_with("queue-broker write failed")
        || e.starts_with("session proxy read failed")
        || e.starts_with("session proxy write failed")
        || [502, 503, 504, 530]
            .iter()
            .any(|s| e == &format!("queue-broker answered HTTP {s}"))
}

/// Small cap so fallback arming (#6741) is delayed by seconds, not
/// the full statement-timeout policy.
const TRANSIENT_MAX_ATTEMPTS: u32 = 3;

/// The response handling both direct legs share: status line,
/// transfer framing, JSON body. A 401 or >=400 is an Err carrying
/// the broker's message, never a die: `broker_roundtrip` must be
/// able to fall through to the hosted door (#17074) when a native
/// leg answers with an error — the laptop-down shape, where the
/// local route answers but the broker behind it does not. Callers
/// without a configured door still surface the same message at
/// exit 3 via `call_result`. A malformed successful JSON body is
/// never converted to `Value::Null`: callers must not mistake it
/// for an empty result.
pub(super) fn finish_direct_response(raw: &[u8]) -> Result<Value, String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("queue-broker bad reply")?;
    let head_txt = String::from_utf8_lossy(&raw[..split]).to_string();
    let status: u64 = head_txt
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| "queue-broker answered with a malformed status line".to_string())?;
    let mut transfer_codings = Vec::new();
    let mut content_length = None;
    for line in head_txt.lines().skip(1) {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("transfer-encoding") {
                transfer_codings.extend(
                    value
                        .split(',')
                        .map(|coding| coding.trim().to_ascii_lowercase())
                        .filter(|coding| !coding.is_empty()),
                );
            } else if name.eq_ignore_ascii_case("content-length") {
                for part in value.split(',') {
                    let length: usize = part.trim().parse().map_err(|_| {
                        format!("queue-broker response has malformed Content-Length {value:?}")
                    })?;
                    match content_length {
                        None => content_length = Some(length),
                        Some(previous) if previous == length => {}
                        Some(previous) => {
                            return Err(format!(
                                "queue-broker response has conflicting Content-Length values {previous} and {length}"
                            ));
                        }
                    }
                }
            }
        }
    }
    let wire_body = &raw[split + 4..];
    let decoded_body = match (content_length, transfer_codings.as_slice()) {
        (Some(expected), []) => {
            if wire_body.len() != expected {
                return Err(format!(
                    "queue-broker response truncated: Content-Length {expected}, received {} body bytes",
                    wire_body.len()
                ));
            }
            wire_body.to_vec()
        }
        (None, []) => wire_body.to_vec(),
        (None, [coding]) if coding == "chunked" => decode_chunked_body(wire_body)?,
        (Some(_), _) => {
            return Err(
                "queue-broker response has both Content-Length and Transfer-Encoding".into(),
            );
        }
        _ => {
            return Err(format!(
                "queue-broker response has unsupported Transfer-Encoding: {}",
                transfer_codings.join(", ")
            ));
        }
    };
    let parsed_body: Result<Value, _> = serde_json::from_slice(&decoded_body);
    if status == 401 {
        return Err("queue-broker rejected the client token (HTTP 401)".to_string());
    }
    if status >= 400 {
        let resp_body: Value = parsed_body.unwrap_or(Value::Null);
        let msg = resp_body
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("queue-broker error")
            .to_string();
        return Err(http_error(status, msg));
    }
    parsed_body.map_err(|error| {
        format!("queue-broker answered HTTP {status} with invalid JSON body: {error}")
    })
}

/// #14188: the caller's FLEET_CTX_* record as raw `X-Fleet-Ctx-*`
/// header lines for the hand-written direct legs (empty when there
/// is no context — absence is representable, never an error).
fn ctx_header_lines() -> String {
    fleet_config::ctx::Ctx::from_env().header_lines()
}

/// #14188: the same record on a session-proxy frame (`ctx`), which
/// the proxy forwards as `X-Fleet-Ctx-*` headers. Omitted when empty.
fn with_ctx_frame(mut frame: Value) -> Value {
    if let (Some(obj), Some(ctx)) = (
        frame.as_object_mut(),
        fleet_config::ctx::Ctx::from_env().to_frame(),
    ) {
        obj.insert("ctx".to_string(), json!(ctx));
    }
    frame
}

/// The host part of a `host:port` broker address — the name
/// the broker's BT-1 leaf must carry as a SAN (its tailnet IP
/// or its `.internal` DNS name) for TLS validation (BT-3).
fn broker_host(hostport: &str) -> &str {
    let host = hostport
        .rsplit_once(':')
        .map(|(h, _)| h)
        .unwrap_or(hostport);
    host.strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host)
}

/// The version of the active, verified trust bundle presented to the
/// broker on direct TCP requests. Routes without validated TLS must
/// leave this header out.
fn trust_bundle_version_header(version: Option<u32>) -> String {
    version
        .map(|version| format!("X-Fleet-Trust-Bundle-Version: {version}\r\n"))
        .unwrap_or_default()
}

pub(super) fn direct_tcp_roundtrip(url: &str, path: &str, body: &Value) -> Result<Value, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or("broker URL must be http://host:port")?;
    let hostport = rest.trim_end_matches('/');
    if hostport.is_empty() || hostport.contains('/') {
        return Err(format!("bad broker URL {url:?}"));
    }
    let token = direct_token()?;
    let payload = serde_json::to_vec(body).unwrap();
    let s = TcpStream::connect(hostport)
        .map_err(|e| format!("cannot connect to queue-broker at {hostport}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(300))).ok();
    s.set_write_timeout(Some(Duration::from_secs(60))).ok();
    // BT-3 (#14401): with a trust store configured the leg is
    // TLS and the broker leaf is validated, fail closed; with
    // neither knob set this is the Phase 0 plaintext stream.
    let mode = crate::broker_tls::BrokerTlsClient::from_env()?;
    let trust_bundle_version = trust_bundle_version_header(mode.bundle_version());
    let mut s = mode.wrap(s, broker_host(hostport))?;
    let ctx = ctx_header_lines();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {hostport}\r\nX-Agent-Token: {token}\r\n{trust_bundle_version}{ctx}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    s.write_all(head.as_bytes())
        .and_then(|_| s.write_all(&payload))
        .map_err(|e| format!("queue-broker write failed: {e}"))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)
        .map_err(|e| format!("queue-broker read failed: {e}"))?;
    finish_direct_response(&raw)
}

/// The UDS leg of the direct path (#6218): the same HTTP/1.1
/// exchange over the queue-broker's Unix socket. The broker's
/// handler is transport-agnostic (uds_http), so the wire surface
/// -- routes, token auth, JSON envelope -- is identical.
pub(super) fn direct_uds_roundtrip(
    socket: &std::path::Path,
    path: &str,
    body: &Value,
) -> Result<Value, String> {
    let token = direct_token()?;
    let payload = serde_json::to_vec(body).unwrap();
    let mut s = UnixStream::connect(socket).map_err(|e| {
        format!(
            "cannot connect to queue-broker at unix://{}: {e}",
            socket.display()
        )
    })?;
    s.set_read_timeout(Some(Duration::from_secs(300))).ok();
    s.set_write_timeout(Some(Duration::from_secs(60))).ok();
    let ctx = ctx_header_lines();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nX-Agent-Token: {token}\r\n{ctx}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );
    s.write_all(head.as_bytes())
        .and_then(|_| s.write_all(&payload))
        .map_err(|e| format!("queue-broker write failed: {e}"))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)
        .map_err(|e| format!("queue-broker read failed: {e}"))?;
    finish_direct_response(&raw)
}

// ---------------------------------------------------------------------------
// Hosted-door transport (#17074): the fleet-hosted Worker is a peer
// front door onto the same queue (POST /v1/queue/<verb>, Bearer
// service token), for seats with no tailnet route to the laptop
// broker. Selected only when explicitly configured —
// REPO_QUEUE_HOSTED_URL or ~/.config/repo-queue/hosted-url — and
// only as the last leg: the direct and session-proxy transports
// keep priority where they answer. The door token is resolved by
// name from the secrets plane (fleet.hosted-queue-token), like
// every other fleet credential; REPO_QUEUE_HOSTED_TOKEN is the
// env override, mirroring the env-first convention elsewhere.
// ---------------------------------------------------------------------------

pub(super) const HOSTED_QUEUE_TOKEN_SECRET: &str = "fleet.hosted-queue-token";

/// The verbs the hosted door serves: a mirror of QUEUE_VERBS in
/// pkgs/fleet/hosted-worker/src/queue.ts. Anything else the native
/// broker serves (the /claim-flow composite, the sweep) has no
/// hosted counterpart and is refused here by name rather than
/// sent to a door 404.
pub(super) const HOSTED_QUEUE_VERBS: [&str; 59] = [
    "validate",
    "enqueue",
    "claim",
    "lane",
    "bind",
    "heartbeat",
    "checkpoint",
    "park",
    "release",
    "wake",
    "block",
    "unblock",
    "dep-recheck",
    "cancel",
    "fail",
    "complete",
    "list",
    "show",
    "timeline",
    "health",
    "revive",
    "events-append",
    "events-seen",
    "events-count",
    "events-prune",
    // #18245: the broker path for the events read; the door serves
    // it as an alias of its "timeline" verb.
    "events-list",
    // #18257: the outbox read-only pair; the door serves both over
    // the creation_outbox rows its store models. The outbox write
    // verbs stay native-only.
    "outbox-list",
    "outbox-metrics",
    // #18255: the read-only query bundle. The door's meta serves
    // only its read ops (get, keys) and refuses set/unset by name,
    // so a meta write routed door-first fails cleanly instead of
    // landing anywhere.
    "meta",
    "staleness",
    "needs-user",
    "signal-count",
    "lane-share-rows",
    // #18256: the annotation family; the door serves notes + links
    // over its task_notes / queue_links store extension.
    "note-add",
    "note-edit",
    "note-remove",
    "note-list",
    "link-add",
    "link-remove",
    "link-list",
    // #18272: repair; the door serves the native repair verb over
    // the same store (slice of #18230's update/recheck family).
    "repair",
    // #18282: manual-only-update; the door serves the native
    // manual_only_update verb (slice of #18230's family).
    "manual-only-update",
    // #18274: reprioritize + quarantine-recheck + time-recheck;
    // the door serves the native update/recheck verbs (slice of
    // #18230's family).
    "reprioritize",
    "quarantine-recheck",
    "time-recheck",
    // #18274: resume-update + resolution-backfill; the door
    // serves the family's last two verbs over the store column
    // extension (resume_session_id + the resolution columns).
    "resume-update",
    "resolution-backfill",
    // #18230: the actions-exec seat family; the door serves the
    // session verbs over its D1 session store (the engine port in
    // pkgs/fleet/hosted-worker/src/actions-exec.ts). The agent
    // verbs (register/poll/io/result) are not queue verbs: the
    // runner reaches them at the broker_url root, and a seat
    // dispatching through the door names the Worker as broker_url.
    "actions-exec-open",
    "actions-exec-bind",
    "actions-exec-command",
    "actions-exec-stream",
    "actions-exec-renew",
    "actions-exec-extend-request",
    "actions-exec-extend-decide",
    "actions-exec-close",
    // #18276: the merge-intent stack family; the door serves all
    // four verbs over the merge_intents rows its store models
    // (slice of #18230).
    "stack-record",
    "stack-list",
    "stack-transition",
    "stack-restack",
];

/// Hosted-door selection, pure over the two configured values so
/// it is testable: the env value wins over the file value; either
/// empty means unconfigured.
pub(super) fn hosted_queue_url_from(env: Option<&str>, file: Option<&str>) -> Option<String> {
    for candidate in [env, file] {
        if let Some(u) = candidate {
            let u = u.trim().trim_end_matches('/');
            if !u.is_empty() {
                return Some(u.to_string());
            }
        }
    }
    None
}

pub(super) fn hosted_queue_url() -> Option<String> {
    let env = std::env::var("REPO_QUEUE_HOSTED_URL").ok();
    let file = std::fs::read_to_string(format!("{}/.config/repo-queue/hosted-url", home())).ok();
    hosted_queue_url_from(env.as_deref(), file.as_deref())
}

fn hosted_token() -> Result<String, String> {
    if let Ok(t) = std::env::var("REPO_QUEUE_HOSTED_TOKEN") {
        let t = t.trim().to_string();
        if !t.is_empty() {
            return Ok(t);
        }
    }
    let cfg = fleet_config::Config::load().unwrap_or_default();
    fleet_secrets::Resolver::default_chain(&cfg)
        .resolve(HOSTED_QUEUE_TOKEN_SECRET)
        .map(|v| v.expose().trim().to_string())
        .map_err(|e| {
            format!(
                "hosted queue door token ({HOSTED_QUEUE_TOKEN_SECRET}) could not be resolved \
                 from the secrets plane: {e}"
            )
        })
}

/// The Authorization header value for the hosted door: the RFC 6750
/// scheme, one space, then the token byte for byte. Built by join so
/// the value is exactly the token — any placeholder or decoration
/// here makes the door answer 401 for a valid token (found live
/// during the #17074 proof, where the header carried a redaction
/// placeholder left in the source).
pub(super) fn hosted_auth_value(token: &str) -> String {
    ["Bearer", token].join(" ")
}

pub(super) fn hosted_roundtrip(base: &str, path: &str, body: &Value) -> Result<Value, String> {
    let (status, text) = hosted_exchange(base, path, body)?;
    finish_hosted_response(status, &text, base)
}

/// The hosted door as the LAST leg (#17074): a plumbing refusal
/// (401 or another >= 400) dies with exit 3, exactly as before
/// #18230, because no leg remains to fall back to. A transport
/// failure or an unparseable 200 stays an Err, as it always was.
fn hosted_roundtrip_last_leg(base: &str, path: &str, body: &Value) -> Result<Value, String> {
    let (status, text) = hosted_exchange(base, path, body)?;
    finish_hosted_response(status, &text, base).map_err(|e| {
        if status >= 400 {
            die(3, &e);
        }
        e
    })
}

/// One POST to the hosted door: the HTTP status and the body text.
/// Refuses native-only verbs by name before any token is resolved.
fn hosted_exchange(base: &str, path: &str, body: &Value) -> Result<(u64, String), String> {
    let verb = path.trim_start_matches('/');
    if !HOSTED_QUEUE_VERBS.contains(&verb) {
        return Err(format!(
            "the hosted queue door has no /{verb} verb (a native-broker-only route); \
             the hosted route cannot serve this call"
        ));
    }
    let token = hosted_token()?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let url = format!("{base}/v1/queue/{verb}");
    let auth_value = hosted_auth_value(&token);
    let mut req = agent
        .post(&url)
        .header("Authorization", &auth_value)
        .header("Content-Type", "application/json");
    for (name, value) in fleet_config::ctx::Ctx::from_env().header_pairs() {
        req = req.header(name, value);
    }
    let mut resp = req
        .send_json(body)
        .map_err(|e| format!("cannot reach the hosted queue door at {base}: {e}"))?;
    let status = resp.status().as_u16() as u64;
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("hosted queue door read failed: {e}"))?;
    Ok((status, text))
}

/// The hosted door answers every verb outcome at HTTP 200 with the
/// broker envelope as the body (hosted-worker routes/queue.ts), so
/// a 200 is returned as-is — {ok:false} envelopes included; the
/// caller branches on the envelope, not the transport status.
/// Plumbing refusals keep the Worker's idiom: a 401 is a rejected
/// token and other >= 400 statuses name their error. Both come
/// back as Err (#18230), so a door-first caller can fall back to
/// the native legs; the last-leg caller dies with exit 3 on them,
/// exactly as the direct legs treat them.
///
/// A served envelope gains one additive key, `hosted_door`, naming
/// the door that answered (#17074 item 3 — the same additive-key
/// pattern as the mode line): consumers read the fields they know,
/// and route-reporting callers (`fleet queue health`, and through
/// it `fleet agent doctor`) can name the route instead of a bare
/// "answers".
pub(super) fn finish_hosted_response(status: u64, text: &str, base: &str) -> Result<Value, String> {
    let parsed: Result<Value, _> = serde_json::from_str(text);
    if status == 401 {
        return Err("hosted queue door rejected the service token (HTTP 401)".to_string());
    }
    if status >= 400 {
        let msg = parsed
            .as_ref()
            .ok()
            .and_then(|v| v.get("error"))
            .and_then(|e| e.as_str())
            .unwrap_or("hosted queue door error")
            .to_string();
        return Err(format!(
            "hosted queue door at {base} answered HTTP {status}: {msg}"
        ));
    }
    let mut parsed = parsed.map_err(|e| {
        format!("hosted queue door answered HTTP {status} with invalid JSON body: {e}")
    })?;
    if let Some(obj) = parsed.as_object_mut() {
        obj.insert("hosted_door".to_string(), json!(base));
    }
    Ok(parsed)
}

/// Route order for one verb (#18230): which leg `broker_roundtrip`
/// consults first. Pure over its three inputs so the selection is
/// testable without touching env, files, or the network.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum RouteOrder {
    DoorFirst,
    NativeFirst,
}

pub(super) fn route_order(
    hosted_configured: bool,
    has_direct_route: bool,
    verb: &str,
) -> RouteOrder {
    // #18230: a seat with a hosted door configured and NO direct
    // broker route reaches its broker only through the session
    // proxy to the laptop — when the laptop is down every native
    // attempt burns the proxy timeout (measured 25–60 s per call)
    // before the door answers. Such a seat consults the door
    // first for door-served verbs. Seats WITH a direct route
    // (laptop / direct-route seats) keep native-first, unchanged,
    // and native-only verbs never go to the door first (the door
    // refuses them by name).
    if hosted_configured && !has_direct_route && HOSTED_QUEUE_VERBS.contains(&verb) {
        RouteOrder::DoorFirst
    } else {
        RouteOrder::NativeFirst
    }
}

pub(super) fn broker_roundtrip(path: &str, body: &Value) -> Result<Value, String> {
    let verb = path.trim_start_matches('/');
    let hosted = hosted_queue_url();
    if route_order(hosted.is_some(), direct_route().is_some(), verb) == RouteOrder::DoorFirst {
        let base = hosted.expect("door-first implies a configured door");
        // Door first; a door transport failure still falls back
        // to the native legs, so a door outage never strands a
        // call the laptop route could have served.
        return match hosted_roundtrip(&base, path, body) {
            Ok(v) => Ok(v),
            Err(_) => broker_roundtrip_native(path, body),
        };
    }
    match broker_roundtrip_native(path, body) {
        Ok(v) => Ok(v),
        Err(e) => match hosted {
            // #17074: with a direct route (or a native-only verb)
            // the hosted door remains the last leg — consulted
            // only when the native routes did not answer.
            Some(base) => hosted_roundtrip_last_leg(&base, path, body),
            None => Err(e),
        },
    }
}

pub(super) fn broker_roundtrip_native(path: &str, body: &Value) -> Result<Value, String> {
    match direct_route() {
        Some(DirectRoute::Tcp(url)) => return direct_tcp_roundtrip(&url, path, body),
        Some(DirectRoute::Unix(socket)) => match direct_uds_roundtrip(&socket, path, body) {
            Ok(v) => return Ok(v),
            // #6218 acceptance: a failed socket attempt falls back
            // to TCP within the same connection attempt -- here the
            // session-proxy route below, the sandbox's TCP route.
            Err(_) => {}
        },
        None => {}
    }
    let payload = json!({
        "method": "POST",
        "path": path,
        "body": body,
        "port": QUEUE_BROKER_PORT,
        "token_file": format!("{}/tools/queue-broker-token", home()),
    });
    let payload = with_ctx_frame(payload);
    let data = serde_json::to_vec(&payload).unwrap();
    for attempt in 0..2 {
        match unix_roundtrip(&data) {
            Ok(resp) => {
                let status = resp.get("status").and_then(|s| s.as_u64()).unwrap_or(0);
                let body = resp.get("body").cloned().unwrap_or(Value::Null);
                // #17074: an HTTP error from the proxy is an Err,
                // not a die — the proxy answering while the broker
                // behind it is unreachable is exactly the outage
                // shape the hosted door exists for, and
                // `broker_roundtrip` can only fall through on Err.
                if status == 401 {
                    return Err("queue-broker rejected the client token (HTTP 401)".to_string());
                }
                if status >= 400 {
                    let msg = body
                        .get("error")
                        .and_then(|e| e.as_str())
                        .unwrap_or("session proxy error")
                        .to_string();
                    return Err(http_error(status, msg));
                }
                return Ok(body);
            }
            Err(e) => {
                if attempt == 0 {
                    spawn_broker();
                    continue;
                }
                return Err(e);
            }
        }
    }
    Err("unreachable".to_string())
}

pub(super) fn unix_roundtrip(data: &[u8]) -> Result<Value, String> {
    let mut s = UnixStream::connect(broker_sock())
        .map_err(|e| format!("cannot connect to session proxy: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(660))).ok();
    s.set_write_timeout(Some(Duration::from_secs(60))).ok();
    s.write_all(&(data.len() as u64).to_be_bytes())
        .and_then(|_| s.write_all(data))
        .map_err(|e| format!("session proxy write failed: {e}"))?;
    let mut hdr = [0u8; 8];
    s.read_exact(&mut hdr)
        .map_err(|e| format!("session proxy read failed: {e}"))?;
    let n = u64::from_be_bytes(hdr) as usize;
    let mut buf = vec![0u8; n];
    s.read_exact(&mut buf)
        .map_err(|e| format!("session proxy read failed: {e}"))?;
    serde_json::from_slice(&buf).map_err(|e| format!("session proxy bad reply: {e}"))
}

/// #13146: the bounded, never-dying sibling of [`broker_roundtrip`]
/// for best-effort callers (the placement session mirror). Same
/// route selection, but: every timeout is the caller's budget, HTTP
/// error statuses come back as Err instead of dying with exit 3,
/// a malformed configured broker URL degrades to Err instead of
/// dying, and the session broker is never auto-spawned — a caller
/// that can proceed without the broker must never be able to fail
/// or stall on it.
pub(crate) fn broker_roundtrip_bounded(
    path: &str,
    body: &Value,
    budget: Duration,
) -> Result<Value, String> {
    if let Some(url) = direct_broker_url() {
        return match route_from_configured_url(&url)? {
            DirectRoute::Tcp(u) => bounded_tcp_roundtrip(&u, path, body, budget),
            DirectRoute::Unix(s) => bounded_uds_roundtrip(&s, path, body, budget),
        };
    }
    let cfg = fleet_config::Config::load().unwrap_or_default();
    if let Some(fleet_config::RoleTransport::Socket(socket)) =
        cfg.role_transport_choice("queue-broker")
    {
        // Mirror broker_roundtrip: a failed socket attempt falls
        // back to the session-proxy route within the same call.
        if let Ok(v) = bounded_uds_roundtrip(&socket, path, body, budget) {
            return Ok(v);
        }
    }
    bounded_proxy_roundtrip(path, body, budget)
}

/// The direct HTTP exchange with caller-bounded timeouts, shared
/// by the bounded TCP and UDS legs.
fn bounded_direct_exchange<S: Read + Write>(
    mut s: S,
    host: &str,
    path: &str,
    body: &Value,
    token: &str,
    trust_bundle_version: Option<u32>,
) -> Result<Value, String> {
    let payload = serde_json::to_vec(body).unwrap();
    let ctx = ctx_header_lines();
    let trust_bundle_version = trust_bundle_version_header(trust_bundle_version);
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nX-Agent-Token: {token}\r\n{trust_bundle_version}{ctx}\
         Content-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        payload.len()
    );
    s.write_all(head.as_bytes())
        .and_then(|_| s.write_all(&payload))
        .map_err(|e| format!("queue-broker write failed: {e}"))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw)
        .map_err(|e| format!("queue-broker read failed: {e}"))?;
    finish_bounded_response(&raw)
}

/// Status handling for the bounded legs: an HTTP error status is
/// an Err here, never a die — the bounded legs keep their own
/// status pre-check so their error text stays status-only, and
/// [`finish_direct_response`] only ever sees success statuses.
fn finish_bounded_response(raw: &[u8]) -> Result<Value, String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("queue-broker bad reply")?;
    let head_txt = String::from_utf8_lossy(&raw[..split]).to_string();
    let status: u64 = head_txt
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(|| "queue-broker answered with a malformed status line".to_string())?;
    if status >= 400 {
        return Err(format!("queue-broker answered HTTP {status}"));
    }
    finish_direct_response(raw)
}

fn bounded_tcp_roundtrip(
    url: &str,
    path: &str,
    body: &Value,
    budget: Duration,
) -> Result<Value, String> {
    use std::net::ToSocketAddrs as _;
    let rest = url
        .strip_prefix("http://")
        .ok_or("broker URL must be http://host:port")?;
    let hostport = rest.trim_end_matches('/');
    if hostport.is_empty() || hostport.contains('/') {
        return Err(format!("bad broker URL {url:?}"));
    }
    let token = direct_token()?;
    let addr = hostport
        .to_socket_addrs()
        .map_err(|e| format!("cannot resolve queue-broker at {hostport}: {e}"))?
        .next()
        .ok_or_else(|| format!("cannot resolve queue-broker at {hostport}"))?;
    let s = TcpStream::connect_timeout(&addr, budget)
        .map_err(|e| format!("cannot connect to queue-broker at {hostport}: {e}"))?;
    s.set_read_timeout(Some(budget)).ok();
    s.set_write_timeout(Some(budget)).ok();
    // BT-3 (#14401): same TLS posture as the unbounded leg.
    let mode = crate::broker_tls::BrokerTlsClient::from_env()?;
    let trust_bundle_version = mode.bundle_version();
    let s = mode.wrap(s, broker_host(hostport))?;
    bounded_direct_exchange(s, hostport, path, body, &token, trust_bundle_version)
}

fn bounded_uds_roundtrip(
    socket: &std::path::Path,
    path: &str,
    body: &Value,
    budget: Duration,
) -> Result<Value, String> {
    let token = direct_token()?;
    let mut s = UnixStream::connect(socket).map_err(|e| {
        format!(
            "cannot connect to queue-broker at unix://{}: {e}",
            socket.display()
        )
    })?;
    s.set_read_timeout(Some(budget)).ok();
    s.set_write_timeout(Some(budget)).ok();
    bounded_direct_exchange(&mut s, "localhost", path, body, &token, None)
}

/// The session-proxy leg, bounded: one attempt, no broker spawn,
/// and a proxy HTTP error is an Err (the unbounded leg dies on it).
fn bounded_proxy_roundtrip(path: &str, body: &Value, budget: Duration) -> Result<Value, String> {
    let payload = json!({
        "method": "POST",
        "path": path,
        "body": body,
        "port": QUEUE_BROKER_PORT,
        "token_file": format!("{}/tools/queue-broker-token", home()),
    });
    let payload = with_ctx_frame(payload);
    let data = serde_json::to_vec(&payload).unwrap();
    let mut s = UnixStream::connect(broker_sock())
        .map_err(|e| format!("cannot connect to session proxy: {e}"))?;
    s.set_read_timeout(Some(budget)).ok();
    s.set_write_timeout(Some(budget)).ok();
    s.write_all(&(data.len() as u64).to_be_bytes())
        .and_then(|_| s.write_all(&data))
        .map_err(|e| format!("session proxy write failed: {e}"))?;
    let mut hdr = [0u8; 8];
    s.read_exact(&mut hdr)
        .map_err(|e| format!("session proxy read failed: {e}"))?;
    let n = u64::from_be_bytes(hdr) as usize;
    let mut buf = vec![0u8; n];
    s.read_exact(&mut buf)
        .map_err(|e| format!("session proxy read failed: {e}"))?;
    let resp: Value =
        serde_json::from_slice(&buf).map_err(|e| format!("session proxy bad reply: {e}"))?;
    let status = resp.get("status").and_then(|s| s.as_u64()).unwrap_or(0);
    let resp_body = resp.get("body").cloned().unwrap_or(Value::Null);
    if status >= 400 {
        let msg = resp_body
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("session proxy error")
            .to_string();
        return Err(msg);
    }
    Ok(resp_body)
}

/// Which broker program to auto-start: a sibling `fleet` binary
/// next to the running one wins (step 3, #5431 — `fleet proxy
/// serve` is the Python broker's successor); the standalone
/// broker builds from the fleet-brokers rollback package have no
/// fleet beside them and keep the Python spawn below.
pub(super) fn broker_program() -> (String, Vec<String>) {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return broker_program_in(dir);
        }
    }
    python_broker_program()
}

pub(super) fn python_broker_program() -> (String, Vec<String>) {
    (
        "python3".to_string(),
        vec![format!("{}/tools/laptop-agent-broker.py", home())],
    )
}

/// The selection rule, pure over the directory beside the running
/// binary so it is testable without touching the real install
/// (#5758): a sibling `fleet` binary ALWAYS wins — no auto-start
/// path may spawn the Python broker while a fleet binary exists;
/// Python is the fallback for the standalone rollback builds that
/// ship without one.
pub(super) fn broker_program_in(dir: &std::path::Path) -> (String, Vec<String>) {
    let fleet = dir.join("fleet");
    if fleet.exists() {
        return (
            fleet.to_string_lossy().into_owned(),
            vec!["proxy".to_string(), "serve".to_string()],
        );
    }
    python_broker_program()
}

pub(super) fn spawn_broker() {
    let dir = format!("{}/.cache/laptop-agent", home());
    let _ = std::fs::create_dir_all(&dir);
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("{dir}/broker.log"));
    let (out, err) = match log {
        Ok(f) => (
            std::process::Stdio::from(f.try_clone().unwrap()),
            std::process::Stdio::from(f),
        ),
        Err(_) => (std::process::Stdio::null(), std::process::Stdio::null()),
    };
    let (program, prefix_args) = broker_program();
    let _ = std::process::Command::new(program)
        .args(prefix_args)
        .stdout(out)
        .stderr(err)
        .stdin(std::process::Stdio::null())
        .spawn();
    for _ in 0..50 {
        if std::path::Path::new(&broker_sock()).exists() {
            // Give the listener a moment to accept.
            std::thread::sleep(Duration::from_millis(100));
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// POST one queue-broker command; dies (exit 3) when the broker path
/// is unavailable, otherwise returns the response envelope (which may
/// itself be {ok:false, exit, error} — the caller decides).
pub(super) fn call_result(path: &str, body: &Value) -> Result<Value, (i32, String)> {
    call_result_with(
        path,
        body,
        broker_roundtrip,
        crate::backoff::sleep_after_failure,
    )
}

fn call_result_with(
    path: &str,
    body: &Value,
    roundtrip: impl Fn(&str, &Value) -> Result<Value, String>,
    sleep: impl Fn(u32) -> std::time::Duration,
) -> Result<Value, (i32, String)> {
    // #6450 posture (crate::backoff — the one shared policy): a
    // broker envelope carrying a 57014 / PGRST002-class error is
    // retried with exponential backoff + jitter instead of dying on
    // the caller. Safe for writes: a 57014 means Postgres cancelled
    // the statement, so the write rolled back and cannot
    // double-apply (enqueue dedupe keys are a second belt).
    // /claim-flow invariant (#5757-A, Codex P1 on PR #8493): this
    // whole-request retry is safe ONLY because both brokers answer
    // any post-claim-commit lane/bind failure as a partial SUCCESS
    // (ok envelope + `claim_flow_partial`), never as a retryable
    // error — a retryable error out of /claim-flow can therefore
    // only come from the claim step itself, whose statement rolled
    // back. Do not weaken the broker side of this invariant.
    let mut attempt: u32 = 0;
    let mut transient_attempt: u32 = 0;
    loop {
        match roundtrip(path, body) {
            Ok(v) => {
                let retryable = v.get("ok").and_then(|o| o.as_bool()) == Some(false)
                    && v.get("error")
                        .and_then(|e| e.as_str())
                        .map(crate::backoff::is_retryable)
                        .unwrap_or(false);
                if retryable && attempt + 1 < crate::backoff::MAX_ATTEMPTS {
                    sleep(attempt);
                    attempt += 1;
                    continue;
                }
                return Ok(v);
            }
            Err(e) => {
                // #21579: bounded retry, read-only verbs only.
                if is_read_only_verb(path)
                    && is_transient_transport_error(&e)
                    && transient_attempt + 1 < TRANSIENT_MAX_ATTEMPTS
                {
                    sleep(transient_attempt);
                    transient_attempt += 1;
                    continue;
                }
                if transient_attempt > 0 {
                    eprintln!(
                        "repo-queue: {path} failed after {} transient retries: {e}",
                        transient_attempt
                    );
                }
                return Err((3, e));
            }
        }
    }
}

pub(super) fn call(path: &str, body: &Value) -> Value {
    match call_result(path, body) {
        Ok(v) => v,
        Err((code, msg)) => die(code, &msg),
    }
}

// ---------------------------------------------------------------------------
// Permanent fallback arming (#6741; Drew's master plan, 2026-11-06:
// "encounter any issue -> fallback"). The GitHub fallback is not an
// outage-only mode any more: for the work verbs (claim, heartbeat,
// checkpoint, complete, health), ANY primary-store failure — broker
// unreachable, or an error envelope from the broker — switches the
// caller to the GitHub fallback for that work instead of dying.
// The switch is machine-readable: one JSON object on stdout with
// "fallback": true, and exit code FALLBACK_SWITCH_EXIT, so a worker
// loop can branch on it without parsing prose. Set
// REPO_QUEUE_NO_FALLBACK_SWITCH=1 to restore the plain die-on-error
// behavior (operator escape hatch).
// ---------------------------------------------------------------------------

pub(super) const FALLBACK_SWITCH_EXIT: i32 = 6;

pub(super) fn fallback_switch_enabled() -> bool {
    std::env::var("REPO_QUEUE_NO_FALLBACK_SWITCH")
        .map(|v| v != "1")
        .unwrap_or(true)
}

pub(super) fn fallback_switch_json(verb: &str, code: i32, msg: &str) -> Value {
    // #8581: the switch IS the db-degraded route — carry the
    // contract's mode line (selected through route_for from the
    // store-down legs) so a worker loop reads the mode and route
    // from the same envelope it already branches on.
    json!({
        "ok": false,
        "fallback": true,
        "switch_to": "github-fallback",
        "verb": verb,
        "mode_line": mode_line_for(verb, legs_store_down()).json_value(),
        "broker_exit": code,
        "error": msg,
        "hint": "continue this work with: fleet queue fallback scan|claim|heartbeat|release|unblock",
    })
}

pub(super) fn fallback_switch(verb: &str, code: i32, msg: &str) -> ! {
    eprint(&format!(
        "repo-queue: primary queue store failed on {verb} (exit {code}): {msg};          switching this work to the GitHub fallback"
    ));
    print_json(&fallback_switch_json(verb, code, msg));
    exit(FALLBACK_SWITCH_EXIT);
}

pub(super) fn call_fb(path: &str, body: &Value) -> Value {
    match call_result(path, body) {
        Ok(v) => v,
        Err((code, msg)) => {
            if fallback_switch_enabled() {
                fallback_switch(path, code, &msg)
            } else {
                die(code, &msg)
            }
        }
    }
}

/// One broker attempt for the routed verbs (#16874): `Ok` is the
/// served envelope; `Err` is the store-down outcome — a transport
/// failure, or an {ok:false} envelope — as the (exit, message)
/// pair the fallback switch reports. Unlike `call_fb` /
/// `unwrap_ok_fb` this never exits: the caller gives the local
/// replica its chance to serve first (the `local-replica` route)
/// and hands only an unserved down outcome to [`broker_down`].
pub(super) fn call_routed(path: &str, body: &Value) -> Result<Value, (i32, String)> {
    match call_result(path, body) {
        Ok(v) => {
            if v.get("ok").and_then(|o| o.as_bool()) == Some(false) {
                let code = v.get("exit").and_then(|e| e.as_i64()).unwrap_or(4) as i32;
                let msg = v
                    .get("error")
                    .and_then(|e| e.as_str())
                    .unwrap_or("queue-broker error")
                    .to_string();
                Err((code, msg))
            } else {
                Ok(v)
            }
        }
        Err(e) => Err(e),
    }
}

/// The store-down outcome when no route served the verb: the
/// #6741 fallback switch, or the plain die when the operator
/// disabled it — the same ending `call_fb` / `unwrap_ok_fb`
/// reach inline.
pub(super) fn broker_down(verb: &str, down: (i32, String)) -> ! {
    let (code, msg) = down;
    if fallback_switch_enabled() {
        fallback_switch(verb, code, &msg);
    }
    die(code, &msg)
}

pub(super) fn unwrap_ok_fb(resp: Value, verb: &str) -> Value {
    if resp.get("ok").and_then(|o| o.as_bool()) == Some(false) {
        let code = resp.get("exit").and_then(|e| e.as_i64()).unwrap_or(4) as i32;
        let msg = resp
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("queue-broker error")
            .to_string();
        if fallback_switch_enabled() {
            fallback_switch(verb, code, &msg);
        }
        die(code, &msg);
    }
    resp
}

/// Unwrap an envelope: on {ok:false} print the error and exit with its
/// code; otherwise return the envelope for field extraction.
pub(super) fn unwrap_ok(resp: Value) -> Value {
    if resp.get("ok").and_then(|o| o.as_bool()) == Some(false) {
        let code = resp.get("exit").and_then(|e| e.as_i64()).unwrap_or(4) as i32;
        let msg = resp
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("queue-broker error")
            .to_string();
        die(code, &msg);
    }
    resp
}

pub(super) fn require_row(resp: &Value, fn_name: &str) -> Value {
    let row = resp.get("row").cloned().unwrap_or(Value::Null);
    if row.is_null() {
        die(
            5,
            &format!(
                "{fn_name}: no matching claimed row (task not claimed by this worker, or already terminal)"
            ),
        );
    }
    row
}

pub(super) fn row_or_ledger(resp: &Value, fn_name: &str, verb: &str) {
    let row = served_row(require_row(resp, fn_name), verb);
    // Broker envelope extras a caller must not lose: the triage
    // completion follow-on (#7016) rides alongside the row.
    let follow_on = resp.get("follow_on_task_id");
    match (resp.get("lane_ledger"), follow_on) {
        (Some(ledger), None) => {
            print_json(&json!({"task": row, "lane_ledger": ledger}));
        }
        (Some(ledger), Some(fid)) => {
            print_json(&json!({
                "task": row, "lane_ledger": ledger, "follow_on_task_id": fid
            }));
        }
        (None, Some(fid)) => {
            print_json(&json!({"task": row, "follow_on_task_id": fid}));
        }
        (None, None) => {
            print_json(&row);
        }
    }
}

#[cfg(test)]
mod bounded_tests {
    use super::*;

    #[test]
    fn bounded_exchange_times_out_on_a_silent_peer() {
        // Oracle (#13146): the bounded leg gives up within its
        // budget when the peer accepts but never answers — the
        // unbounded legs would wait out their 300s read timeout,
        // and the session-proxy leg would die(3) on an error.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (_sock, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_secs(2));
        });
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(300))).ok();
        s.set_write_timeout(Some(Duration::from_millis(300))).ok();
        let started = std::time::Instant::now();
        let out = bounded_direct_exchange(
            &mut s,
            "127.0.0.1",
            "/placement-get",
            &json!({"handle": "fp_x"}),
            "test-token",
            None,
        );
        assert!(out.is_err(), "{out:?}");
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "bounded leg took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn bounded_response_maps_http_error_to_err_not_death() {
        // Oracle: an HTTP error status is data (Err) for the
        // bounded caller; a success status parses as usual.
        let raw = b"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\n\
                    Content-Length: 24\r\n\r\n{\"error\": \"unauthorized\"}";
        let out = finish_bounded_response(raw);
        assert!(matches!(out, Err(ref e) if e.contains("401")), "{out:?}");
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                    Content-Length: 7\r\n\r\n{\"a\":1}";
        let out = finish_bounded_response(raw).unwrap();
        assert_eq!(out, json!({"a": 1}));
    }

    #[test]
    fn hosted_url_selection_prefers_env_then_file() {
        // Oracle (#17074): the env value wins, the file value is
        // the fallback, blanks count as unconfigured, and a
        // trailing slash never reaches the request URL.
        assert_eq!(
            hosted_queue_url_from(
                Some(" https://door.example/ "),
                Some("https://file.example")
            ),
            Some("https://door.example".to_string())
        );
        assert_eq!(
            hosted_queue_url_from(None, Some("https://file.example")),
            Some("https://file.example".to_string())
        );
        assert_eq!(hosted_queue_url_from(Some("  "), Some("")), None);
        assert_eq!(hosted_queue_url_from(None, None), None);
    }

    #[test]
    fn route_order_is_door_first_only_for_doorless_direct_seats() {
        // Oracle (#18230): door-first requires all three — a
        // configured door, no direct broker route, and a
        // door-served verb. A direct-route (laptop) seat stays
        // native-first; an unconfigured seat has no door to prefer;
        // a native-only verb never goes to the door first.
        assert_eq!(route_order(true, false, "health"), RouteOrder::DoorFirst);
        assert_eq!(route_order(true, false, "claim"), RouteOrder::DoorFirst);
        assert_eq!(route_order(true, true, "health"), RouteOrder::NativeFirst);
        assert_eq!(route_order(false, false, "health"), RouteOrder::NativeFirst);
        assert_eq!(
            route_order(true, false, "claim-flow"),
            RouteOrder::NativeFirst
        );
    }

    #[test]
    fn hosted_response_plumbing_refusals_are_errs() {
        // Oracle (#18230, salvaged from superseded PR #18251):
        // a 401 and a >= 400 plumbing refusal from the hosted door
        // come back as Err carrying the same text the pre-#18230
        // code died with, so the last-leg surface is unchanged
        // while a door-first caller can fall back to the native
        // legs instead of dying on a door-side refusal.
        let out = finish_hosted_response(401, "{}", "https://door.example");
        assert!(
            matches!(&out, Err(e) if e.contains("rejected the service token")),
            "{out:?}"
        );
        let out = finish_hosted_response(
            503,
            "{\"error\":\"queue_store_not_configured\"}",
            "https://door.example",
        );
        assert!(
            matches!(&out, Err(e) if e.contains("HTTP 503") && e.contains("queue_store_not_configured")),
            "{out:?}"
        );
    }

    #[test]
    fn hosted_route_refuses_native_only_verbs_by_name() {
        // Oracle (#17074): /claim-flow is a native-broker
        // composite with no hosted counterpart; the hosted route
        // refuses it by name instead of sending it to a door 404.
        // The refusal precedes token resolution, so no secrets
        // plane is touched here.
        let out = hosted_roundtrip("https://door.example", "/claim-flow", &json!({}));
        assert!(
            matches!(&out, Err(e) if e.contains("/claim-flow") && e.contains("hosted")),
            "{out:?}"
        );
    }

    #[test]
    fn hosted_response_passes_the_envelope_through_at_200() {
        // Oracle (#17074): the door answers every verb outcome at
        // HTTP 200 with the broker envelope as the body — success
        // and {ok:false} alike pass through, because callers branch
        // on the envelope, not the status. The one addition is the
        // `hosted_door` marker naming the door that answered
        // (item 3: route reporting for health/doctor).
        let out = finish_hosted_response(200, "{\"ok\":true,\"row\":{}}", "https://door.example")
            .unwrap();
        assert_eq!(
            out,
            json!({"ok": true, "row": {}, "hosted_door": "https://door.example"})
        );
        let out = finish_hosted_response(
            200,
            "{\"ok\":false,\"exit\":4,\"error\":\"no eligible task\"}",
            "https://door.example",
        )
        .unwrap();
        assert_eq!(out.get("ok"), Some(&json!(false)));
        assert_eq!(out.get("hosted_door"), Some(&json!("https://door.example")));
        // A malformed successful body is an Err, never a Null the
        // caller could mistake for an empty result.
        assert!(finish_hosted_response(200, "not json", "https://door.example").is_err());
    }

    #[test]
    fn hosted_auth_value_is_scheme_space_token() {
        // Oracle: RFC 6750 section 2 — the scheme, one space, then
        // the token byte for byte, nothing added. Regression guard
        // for the live #17074 failure in which the header carried a
        // redaction placeholder and the door rejected a valid token
        // with 401 while the same token over curl answered 200.
        assert_eq!(hosted_auth_value("abc123"), ["Bearer", "abc123"].join(" "));
        assert!(!hosted_auth_value("abc123").contains("redacted"));
    }

    #[test]
    fn trust_bundle_version_header_only_claims_a_validated_bundle() {
        // Oracle: direct TCP can report only the version returned by
        // BrokerTlsClient::bundle_version; plaintext, UDS, and
        // break-glass modes produce None and emit no claim.
        assert_eq!(
            trust_bundle_version_header(Some(17)),
            "X-Fleet-Trust-Bundle-Version: 17\r\n"
        );
        assert!(trust_bundle_version_header(None).is_empty());
    }

    #[test]
    fn read_only_verb_retries_transient_530_and_write_does_not() {
        // Oracle (#21579): /list retried after a 530 succeeds next
        // attempt; /claim is never blind-retried.
        let calls = std::cell::Cell::new(0);
        let out = call_result_with(
            "/list",
            &json!({}),
            |_, _| {
                calls.set(calls.get() + 1);
                if calls.get() == 1 {
                    Err("queue-broker transient HTTP 530: tunnel".to_string())
                } else {
                    Ok(json!({"ok": true}))
                }
            },
            |_| std::time::Duration::ZERO,
        );
        assert_eq!(out.unwrap(), json!({"ok": true}));
        assert_eq!(calls.get(), 2);

        let calls = std::cell::Cell::new(0);
        let out = call_result_with(
            "/claim",
            &json!({}),
            |_, _| {
                calls.set(calls.get() + 1);
                Err("queue-broker transient HTTP 530: tunnel".to_string())
            },
            |_| std::time::Duration::ZERO,
        );
        assert!(out.is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn transient_status_keeps_status_in_error_text() {
        let raw = b"HTTP/1.1 530 Origin\r\nContent-Length: 2\r\n\r\n{}";
        let err = finish_direct_response(raw).unwrap_err();
        assert!(err.starts_with("queue-broker transient HTTP 530:"), "{err}");
        assert!(!is_transient_transport_error("queue-broker error"));
    }
}
