//! queue-broker — the repo-health queue as a resident laptop service
//! (code#5362). Sandbox clients reach it only through the session
//! proxy.
//!
//! Protocol: POST /<command> with a JSON args object; response is a
//! JSON envelope {ok:true, ...} or {ok:false, exit, error} where exit
//! mirrors repo-queue.py's exit codes (2 validation, 3 config, 4 HTTP,
//! 5 no row). Auth: X-Agent-Token header.
//!
//! Env: QUEUE_BROKER_BIND (default 100.99.113.103:4801),
//!      QUEUE_BROKER_SOCKET (Unix socket dual-bind, #6216; default
//!      ~/.config/queue-broker/broker.sock via fleet-config),
//!      QUEUE_BROKER_TOKEN_FILE (default ~/.config/queue-broker/token),
//!      QUEUE_BROKER_SECRETS_URL (default http://100.99.113.103:4800,
//!      or unix://<path> for the secrets broker's socket, #6218),
//!      QUEUE_BROKER_SECRETS_TOKEN_FILE (default ~/.config/secrets-broker/token),
//!      QUEUE_BROKER_DOOR_URL + QUEUE_BROKER_DOOR_TOKEN_FILE (optional,
//!      hosted-door probes at POST /door-health,
//!      POST /door-list, POST /door-show for per-task rows, the
//!      POST /door-shadow dual-read comparison,
//!      POST /door-timeline for per-task event history, and the
//!      POST /door-enqueue and POST /door-claim write probes in the
//!      CF-2b shadow comparison.
//!      The broker live overlay (#14716) is served at
//!      POST /overlay-report (record one offer liveness report)
//!      and POST /overlay (the selection read path: one host's
//!      fresh offers).
//!
//! QUEUE_BROKER_DOOR_LIVE=1 opts the core lifecycle into the hosted
//! D1 door after shadow verification. Unset or 0 keeps the native
//! path. Native-only verbs and coordinator work use the D1 gateway
//! through the existing Hrana adapter. Never retry a door operation
//! against another backend after an ambiguous failure.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use fleet_secrets::{Resolver, SecretError, SecretSource, SecretValue};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

struct State {
    secrets_url: String,
    secrets_token: String,
    agent: ureq::Agent,
    /// Explicit probes work in both modes. Live forwarding requires
    /// a separate, startup-validated switch (#14987).
    hosted_door: Option<HostedQueueDoor>,
    door_live: bool,
    /// Filled by the startup thread once the Turso token resolves and
    /// the schema is ensured (#12247); until then queue verbs answer
    /// exit 3 with `turso_pending`.
    turso: std::sync::OnceLock<crate::turso_queue::TursoBackend>,
    /// Why the backend is not ready yet: the latest startup failure.
    turso_pending: Mutex<String>,
    /// Last trust-bundle observations by direct-TCP peer IP and presented
    /// version. Keeping versions separate prevents a newer process on the
    /// same host from hiding an older process during rollover. `None` records
    /// an authenticated TLS request that made no valid version claim.
    trust_bundle_clients: Mutex<BTreeMap<(IpAddr, Option<u32>), TrustBundleClientReport>>,
    /// #13765: the coordinator sweep must never overlap itself — a
    /// slow GitHub pass skips instead of piling a second grant loop
    /// onto the same counters.
    coord_sweep_running: Mutex<bool>,
    /// #36376 idle backoff for the reprioritize-sync retry poll:
    /// (next due unix second, consecutive empty polls). The retry
    /// used to run on EVERY broker dispatch (133k polls in 35h,
    /// almost all empty); now an empty poll backs off exponentially
    /// and a non-empty one re-arms immediately.
    reprioritize_retry: Mutex<(u64, u32)>,
    /// The broker live overlay (#14715 store, #14716 wire):
    /// per-host, per-offer liveness reported over `/overlay-report`
    /// and served to selection over `/overlay`. Runtime state
    /// only — never written into the registry file.
    live_overlay: Mutex<crate::live_overlay::LiveOverlay>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TrustBundleClientReport {
    last_seen_unix: u64,
}

/// Hosted lifecycle calls and diagnostic probes share this client.
struct HostedQueueDoor {
    base_url: String,
    token: String,
    agent: ureq::Agent,
}

// Probes may point at staging. Live traffic and the native coordinator
// must use the same production D1 plane.
fn live_door_config(mode: &str, door: Option<&str>, gateway: &str) -> Result<bool, String> {
    match mode.trim() {
        "" | "0" => Ok(false),
        "1" if door == Some("https://fleet-hosted.developing-today.workers.dev")
            && gateway.trim_end_matches('/') == crate::turso_queue::DEFAULT_TURSO_URL =>
        {
            Ok(true)
        }
        "1" => {
            Err("live queue routing needs the fleet-hosted door and fleet-queue D1 gateway".into())
        }
        _ => Err("QUEUE_BROKER_DOOR_LIVE must be 0 or 1".into()),
    }
}

// Never exchange an Actions agent JWT for a broker service credential.
// Native placement, outbox and reprioritization keep their local hooks.
fn live_door_verb(path: &str) -> Option<&str> {
    let verb = path.strip_prefix('/')?;
    match verb {
        "health" | "list" | "show" | "events-list" | "timeline" | "enqueue" | "claim" | "lane"
        | "bind" | "heartbeat" | "checkpoint" | "park" | "wake" | "release" | "block"
        | "unblock" | "quarantine-recheck" | "cancel" | "fail" | "revive" | "complete" => {
            Some(verb)
        }
        _ => None,
    }
}

impl HostedQueueDoor {
    fn from_env(agent: ureq::Agent) -> Result<Option<Self>, String> {
        let url = std::env::var("QUEUE_BROKER_DOOR_URL").ok();
        let token_file = std::env::var("QUEUE_BROKER_DOOR_TOKEN_FILE").ok();
        match (url, token_file) {
            (None, None) => Ok(None),
            (Some(url), Some(token_file)) => {
                let url = url.trim().trim_end_matches('/');
                if !url.starts_with("https://") || url.len() <= "https://".len() {
                    return Err("QUEUE_BROKER_DOOR_URL must be an HTTPS origin".into());
                }
                let token = crate::token_file::load_token_file(&token_file)?;
                Ok(Some(Self {
                    base_url: url.to_string(),
                    token,
                    agent,
                }))
            }
            (Some(_), None) => {
                Err("QUEUE_BROKER_DOOR_URL requires QUEUE_BROKER_DOOR_TOKEN_FILE".into())
            }
            (None, Some(_)) => {
                Err("QUEUE_BROKER_DOOR_TOKEN_FILE requires QUEUE_BROKER_DOOR_URL".into())
            }
        }
    }

    fn health(&self, request: &Value) -> Result<Value, String> {
        self.forward("health", request)
    }

    /// HTTP 200 carries both success and broker refusals.
    fn forward(&self, verb: &str, request: &Value) -> Result<Value, String> {
        let url = format!("{}/v1/queue/{verb}", self.base_url);
        let mut response = self
            .agent
            .post(&url)
            .header("Authorization", &format!("Bearer {}", self.token))
            .send_json(request.clone())
            .map_err(|e| format!("hosted queue door {verb} request failed: {e}"))?;
        if response.status().as_u16() != 200 {
            return Err(format!(
                "hosted queue door {verb} returned HTTP {}",
                response.status()
            ));
        }
        let envelope = response
            .body_mut()
            .read_json::<Value>()
            .map_err(|e| format!("hosted queue door {verb} response was invalid JSON: {e}"))?;
        if !envelope.get("ok").is_some_and(Value::is_boolean) {
            return Err(format!(
                "hosted queue door {verb} returned no broker envelope"
            ));
        }
        Ok(envelope)
    }
}

/// The ids of one `/list` row set that the other side does not
/// carry, ascending, capped so a fully diverged plane cannot blow
/// up the envelope.
const SHADOW_DIFF_SAMPLE: usize = 25;

/// The stable base-projection fields the shadow comparison checks
/// for content drift on rows both planes carry (#14987 CF-2b):
/// exactly the shared `/list` base projection (LIST_BASE_KEYS in
/// the hosted worker, mirrored by the native rich projection since
/// #14317), minus the `id` the rows are matched on. Volatile rich
/// fields (lease_until, claimed_at, progress, …) move under live
/// traffic by design and are never compared; a field one side does
/// not carry is a projection gap, not row drift, so only fields
/// present on both rows are compared.
const SHADOW_CONTENT_KEYS: [&str; 8] = [
    "queue",
    "title",
    "priority",
    "status",
    "dedupe_key",
    "created_at",
    "not_before",
    "platform",
];

/// Compare the two `/list` envelopes a shadow read returns —
/// local Turso plane first, hosted door second — by task id and,
/// for ids both planes carry, by row content (#14987 CF-2b shadow
/// window). Reports the counts each plane answered, the ids
/// present on exactly one side, the shared rows whose stable
/// base-projection content drifted (with per-field counts), and
/// whether the planes diverge; `complete` is false when either
/// window is truncated or a row carries no numeric id, so a
/// partial read can never certify equality.
fn shadow_diff(local: &Value, door: &Value) -> Result<Value, String> {
    let local_rows =
        crate::client::list_rows(local).map_err(|e| format!("local /list unreadable: {e}"))?;
    let door_rows =
        crate::client::list_rows(door).map_err(|e| format!("door /list unreadable: {e}"))?;
    fn ids(rows: &[Value]) -> (BTreeSet<i64>, usize) {
        let set: BTreeSet<i64> = rows
            .iter()
            .filter_map(|row| row.get("id")?.as_i64())
            .collect();
        let unkeyed = rows.len() - set.len();
        (set, unkeyed)
    }
    let (local_ids, unkeyed_local) = ids(&local_rows);
    let (door_ids, unkeyed_door) = ids(&door_rows);
    let mut only_in_turso: Vec<i64> = local_ids.difference(&door_ids).copied().collect();
    let mut only_in_door: Vec<i64> = door_ids.difference(&local_ids).copied().collect();
    only_in_turso.truncate(SHADOW_DIFF_SAMPLE);
    only_in_door.truncate(SHADOW_DIFF_SAMPLE);
    // Content layer: for ids both planes carry, compare the stable
    // base-projection fields both rows carry. The CF-2 evidence
    // baseline was rows agreeing, not just ids present — an id-set
    // match with a drifted status would otherwise certify parity
    // the planes do not have.
    fn by_id<'a>(rows: &'a [Value]) -> BTreeMap<i64, &'a Value> {
        rows.iter()
            .filter_map(|row| row.get("id")?.as_i64().map(|id| (id, row)))
            .collect()
    }
    let local_by_id = by_id(&local_rows);
    let door_by_id = by_id(&door_rows);
    let mut drifted: Vec<i64> = Vec::new();
    let mut drift_fields: BTreeMap<&str, usize> = BTreeMap::new();
    for id in local_ids.intersection(&door_ids) {
        let (Some(local_row), Some(door_row)) = (local_by_id.get(id), door_by_id.get(id)) else {
            continue;
        };
        let mut row_drifted = false;
        for key in SHADOW_CONTENT_KEYS {
            if let (Some(a), Some(b)) = (local_row.get(key), door_row.get(key)) {
                if a != b {
                    row_drifted = true;
                    *drift_fields.entry(key).or_insert(0) += 1;
                }
            }
        }
        if row_drifted {
            drifted.push(*id);
        }
    }
    let drifted_rows = drifted.len();
    drifted.truncate(SHADOW_DIFF_SAMPLE);
    let truncated = |resp: &Value| {
        resp.get("truncated")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    let complete = !truncated(local) && !truncated(door) && unkeyed_local == 0 && unkeyed_door == 0;
    // Unkeyed rows cannot be matched across planes, so they count
    // as divergence: the evidence is insufficient to cut over on.
    // A shared row whose content drifted is divergence of the same
    // kind: the planes do not agree on the row.
    let divergent = !only_in_turso.is_empty()
        || !only_in_door.is_empty()
        || unkeyed_local > 0
        || unkeyed_door > 0
        || drifted_rows > 0;
    Ok(json!({
        "divergent": divergent,
        "complete": complete,
        "turso_rows": local_rows.len(),
        "door_rows": door_rows.len(),
        "turso_total": crate::client::list_total(local),
        "door_total": crate::client::list_total(door),
        "only_in_turso": only_in_turso,
        "only_in_door": only_in_door,
        "unkeyed_turso_rows": unkeyed_local,
        "unkeyed_door_rows": unkeyed_door,
        "drifted_rows": drifted_rows,
        "drifted": drifted,
        "drift_fields": drift_fields,
    }))
}

/// Dual-read shadow comparison for the CF-2b shadow window
/// (#14987): answer the same `/list` request from the local Turso
/// plane (the path live traffic uses) and from the hosted door,
/// and report the divergence the cutover decision needs. Read-only:
/// neither plane is written, and live traffic keeps using Turso.
fn door_shadow(st: &State, req: &Value) -> Value {
    let Some(door) = st.hosted_door.as_ref() else {
        return fail(3, "hosted queue door is not configured");
    };
    let Some(turso) = st.turso.get() else {
        let why = st
            .turso_pending
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        return fail(3, format!("queue backend not ready: {why}"));
    };
    let local = crate::turso_queue::dispatch(turso, "/list", req);
    let remote = match door.forward("list", req) {
        Ok(resp) => resp,
        Err(e) => return fail(3, e),
    };
    match shadow_diff(&local, &remote) {
        Ok(diff) => ok(diff),
        Err(e) => fail(3, format!("shadow comparison: {e}")),
    }
}

/// The queue broker's secrets-by-name source: a direct HTTP call to
/// the secrets broker on this host (the two brokers are colocated;
/// no session proxy sits between them). The wire exchange is the
/// established one — GET /secret/<name> with the X-Agent-Token
/// header — and the error strings preserve the standalone broker's
/// wording inside the platform crate's error shape.
///
/// BT-2 (#14400): the TCP leg carries the same TLS posture as the
/// queue leg, under the secrets leg's own knobs
/// (`SECRETS_BROKER_TLS_TRUST_STORE`,
/// `SECRETS_BROKER_TLS_BREAK_GLASS=secrets-broker`). With a trust
/// store configured the exchange runs over a validated TLS stream
/// — fail closed, no plaintext fallback — and presents the active
/// bundle version, so the secrets broker's health surface records
/// the client in its trust-bundle inventory (design §6). With
/// neither knob set the leg is the Phase 0 ureq exchange,
/// byte-for-byte as before.
pub(crate) struct DirectSecrets {
    pub(crate) url: String,
    pub(crate) token: String,
    pub(crate) agent: ureq::Agent,
}

impl SecretSource for DirectSecrets {
    fn source_name(&self) -> &'static str {
        "secrets-broker"
    }

    fn resolve(&self, name: &str) -> Result<SecretValue, SecretError> {
        if let Some(socket) = self.url.strip_prefix("unix://") {
            return self.resolve_uds(name, socket);
        }
        // The posture resolves per connection, exactly like the
        // queue leg: a trust rollover lands without a restart.
        let posture = crate::broker_tls::BrokerTlsClient::from_env_for(
            crate::broker_tls::BrokerTlsLeg::SecretsBroker,
        )
        .map_err(|detail| SecretError::Unavailable {
            source: "secrets-broker",
            name: name.to_string(),
            detail,
        })?;
        self.resolve_tcp(name, &posture)
    }
}

impl DirectSecrets {
    /// The TCP leg under an already-resolved posture. `Plain`
    /// keeps the established ureq exchange; any configured
    /// posture runs the exchange over the wrapped stream.
    pub(crate) fn resolve_tcp(
        &self,
        name: &str,
        posture: &crate::broker_tls::BrokerTlsClient,
    ) -> Result<SecretValue, SecretError> {
        let unavailable = |detail: String| SecretError::Unavailable {
            source: "secrets-broker",
            name: name.to_string(),
            detail,
        };
        if matches!(posture, crate::broker_tls::BrokerTlsClient::Plain) {
            let url = format!("{}/secret/{}", self.url, name);
            let mut resp = self
                .agent
                .get(&url)
                .header("X-Agent-Token", &self.token)
                .call()
                .map_err(|e| unavailable(format!("secrets broker unreachable: {e}")))?;
            let status = resp.status().as_u16();
            let text = resp.body_mut().read_to_string().unwrap_or_default();
            return secret_from_response(name, status, &text);
        }
        let rest = self.url.strip_prefix("http://").ok_or_else(|| {
            unavailable(format!(
                "secrets broker TLS posture requires an http:// broker URL, got {:?}",
                self.url
            ))
        })?;
        let hostport = rest.trim_end_matches('/');
        if hostport.is_empty() || hostport.contains('/') {
            return Err(unavailable(format!(
                "bad secrets broker URL {:?}",
                self.url
            )));
        }
        let host = hostport
            .rsplit_once(':')
            .map(|(h, _)| h)
            .unwrap_or(hostport);
        let host = host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .unwrap_or(host);
        use std::net::ToSocketAddrs as _;
        let addr = hostport
            .to_socket_addrs()
            .map_err(|e| unavailable(format!("cannot resolve secrets broker at {hostport}: {e}")))?
            .next()
            .ok_or_else(|| unavailable(format!("cannot resolve secrets broker at {hostport}")))?;
        self.resolve_tcp_stream(name, posture, &addr, host, hostport)
    }

    /// The stream half of the BT-2 TCP leg: connect to `addr`,
    /// wrap under the posture verifying `verify_host`, and run
    /// the exchange (its HTTP Host header is `host_header`).
    /// Split from [`Self::resolve_tcp`] because a socket dial
    /// and a TLS identity are genuinely different inputs — in
    /// production both come from the broker URL (a tailnet IP
    /// whose SAN the leaf carries); the synthetic-estate tests
    /// dial loopback while verifying the tailnet identity, the
    /// same split the broker_tls and laptop-agent suites use.
    pub(crate) fn resolve_tcp_stream(
        &self,
        name: &str,
        posture: &crate::broker_tls::BrokerTlsClient,
        addr: &std::net::SocketAddr,
        verify_host: &str,
        host_header: &str,
    ) -> Result<SecretValue, SecretError> {
        let unavailable = |detail: String| SecretError::Unavailable {
            source: "secrets-broker",
            name: name.to_string(),
            detail,
        };
        let stream = std::net::TcpStream::connect_timeout(addr, std::time::Duration::from_secs(30))
            .map_err(|e| unavailable(format!("cannot connect to secrets broker at {addr}: {e}")))?;
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(90)))
            .ok();
        stream
            .set_write_timeout(Some(std::time::Duration::from_secs(60)))
            .ok();
        let mut stream = posture
            .wrap(stream, verify_host)
            .map_err(|e| unavailable(e))?;
        exchange_over_stream(
            &mut stream,
            name,
            host_header,
            &self.token,
            posture.bundle_version(),
        )
    }
}

/// One GET /secret/<name> exchange over an already-connected
/// stream — the UDS leg and the BT-2 TLS TCP leg share it, so
/// the wire shape cannot drift between transports. `version`
/// is the acknowledged trust-bundle version to present; only a
/// validated TLS leg presents one, so the broker records no
/// trust observation for UDS or plaintext exchanges (design §6).
fn exchange_over_stream(
    stream: &mut (impl std::io::Read + std::io::Write),
    name: &str,
    host: &str,
    token: &str,
    version: Option<u32>,
) -> Result<SecretValue, SecretError> {
    let unavailable = |detail: String| SecretError::Unavailable {
        source: "secrets-broker",
        name: name.to_string(),
        detail,
    };
    let version = version
        .map(|v| format!("X-Fleet-Trust-Bundle-Version: {v}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "GET /secret/{name} HTTP/1.1\r\nHost: {host}\r\nX-Agent-Token: {token}\r\n{version}Connection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| unavailable(format!("secrets broker unreachable: {e}")))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| unavailable(format!("secrets broker unreachable: {e}")))?;
    let text_raw = String::from_utf8_lossy(&raw).into_owned();
    let mut parts = text_raw.splitn(2, "\r\n\r\n");
    let head = parts.next().unwrap_or("");
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let text = parts.next().unwrap_or("").to_string();
    secret_from_response(name, status, &text)
}

impl DirectSecrets {
    /// The UDS leg (#6218): the same GET /secret/<name> exchange
    /// over the secrets broker's Unix socket -- its handler is
    /// transport-agnostic (uds_http), so routes and auth are
    /// identical. A connect failure falls back to the TCP endpoint
    /// within the same resolve (the #6218 stale-socket rule).
    fn resolve_uds(&self, name: &str, socket: &str) -> Result<SecretValue, SecretError> {
        let mut stream = match std::os::unix::net::UnixStream::connect(socket) {
            Ok(stream) => stream,
            Err(_) => {
                let tcp = DirectSecrets {
                    url: "http://100.99.113.103:4800".to_string(),
                    token: self.token.clone(),
                    agent: self.agent.clone(),
                };
                return tcp.resolve(name);
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(90))).ok();
        // The shared stream exchange with no version presented:
        // UDS legs never take TLS and record no trust
        // observation (design §6).
        exchange_over_stream(&mut stream, name, "localhost", &self.token, None)
    }
}

/// The response tail both DirectSecrets legs share: 404 is
/// NotFound, >=300 is Unavailable, a 2xx body must carry `value`.
fn secret_from_response(name: &str, status: u16, text: &str) -> Result<SecretValue, SecretError> {
    let unavailable = |detail: String| SecretError::Unavailable {
        source: "secrets-broker",
        name: name.to_string(),
        detail,
    };
    if status == 404 {
        return Err(SecretError::NotFound {
            source: "secrets-broker",
            name: name.to_string(),
        });
    }
    if status >= 300 {
        return Err(unavailable(format!(
            "secrets broker HTTP {status} for {name}: {}",
            trim(text, 200)
        )));
    }
    let v: Value = serde_json::from_str(text)
        .map_err(|e| unavailable(format!("secrets broker bad JSON for {name}: {e}")))?;
    v.get("value")
        .and_then(|x| x.as_str())
        .map(|s| SecretValue::from_resolved(s.to_string()))
        .ok_or(SecretError::Unavailable {
            source: "secrets-broker",
            name: name.to_string(),
            detail: format!("secrets broker response for {name} has no value"),
        })
}

/// The queue broker's secrets-broker endpoint (#6218): an explicit
/// QUEUE_BROKER_SECRETS_URL wins (http:// or unix:// form); without
/// one, fleet-config's probe-based choice for the secrets-broker
/// role decides -- a live role socket selects the UDS endpoint,
/// otherwise the historical TCP default.
fn default_secrets_url(explicit: Option<String>) -> String {
    if let Some(u) = explicit {
        if !u.trim().is_empty() {
            return u;
        }
    }
    let cfg = fleet_config::Config::load().unwrap_or_default();
    match cfg.role_transport_choice("secrets-broker") {
        Some(fleet_config::RoleTransport::Socket(socket)) => {
            format!("unix://{}", socket.display())
        }
        _ => "http://100.99.113.103:4800".to_string(),
    }
}

fn trim(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// One duration field of a request, validated before the RPC
/// (#6420): the broker is the trust boundary for non-CLI callers, so
/// an out-of-range value is rejected with the same usage error the
/// client itself raises (design #6448 Phase 3: reject, not clamp).
/// An absent or null field stays absent — the SQL defaults apply,
/// exactly as before. A field that is PRESENT but not an i64 (a
/// float, a string, an integer beyond i64) is rejected, never
/// treated as absent: before this guard it reached the SQL integer
/// parameter and failed there, and silently defaulting it would
/// mutate the task on a value the caller never chose (Codex
/// finding on PR #8425).
fn duration_field(req: &Value, field: &str, flag: &str, max: i64) -> Result<Option<i64>, String> {
    let raw = match req.get(field) {
        None => return Ok(None),
        Some(v) if v.is_null() => return Ok(None),
        Some(v) => v,
    };
    match raw.as_i64() {
        Some(v) => crate::client::validate_duration(flag, v, max).map(Some),
        None => Err(format!(
            "argument --{flag}: value {raw} out of range 1..={max}"
        )),
    }
}

/// The `/claim` lease, validated before the RPC (#6420).
fn lease_seconds(req: &Value) -> Result<Option<i64>, String> {
    duration_field(
        req,
        "lease_seconds",
        "lease-seconds",
        crate::client::LEASE_SECONDS_MAX,
    )
}

/// The `/heartbeat` extend, validated before the RPC (#6420).
fn extend_seconds(req: &Value) -> Result<Option<i64>, String> {
    duration_field(
        req,
        "extend_seconds",
        "extend-seconds",
        crate::client::EXTEND_SECONDS_MAX,
    )
}

/// The `/park` delay, validated before the RPC (#6420).
fn delay_seconds(req: &Value) -> Result<Option<i64>, String> {
    duration_field(
        req,
        "delay_seconds",
        "delay-seconds",
        crate::client::DELAY_SECONDS_MAX,
    )
}

/// The duration guard for one request path (#6420), run at the top
/// of `dispatch`: the broker is the trust boundary for non-CLI
/// callers, and the Turso backend dispatches verbatim.
fn validate_durations(path: &str, req: &Value) -> Result<(), String> {
    match path {
        "/claim" | "/claim-flow" => lease_seconds(req).map(|_| ()),
        "/heartbeat" => extend_seconds(req).map(|_| ()),
        "/park" => delay_seconds(req).map(|_| ()),
        "/reprioritize" => crate::validate::resolve_priority(
            req.get("priority").unwrap_or(&Value::Null),
            "priority",
        )
        .map(|_| ()),
        _ => Ok(()),
    }
}

/// The not_before gate (#6426): /park and /revive carry a raw
/// not_before that dispatch forwards to the RPC (or the turso
/// backend), and /list carries one as a filter (#9027 — unvalidated,
/// a garbage value silently narrowed the Turso listing) — validate
/// it BEFORE either, with the same rule the
/// packet validator applies on /enqueue (validate_packet runs
/// inside both /enqueue handlers ahead of their RPC call). An
/// absent or null not_before is untouched; a present one must be a
/// non-empty RFC 3339 timestamp no more than 366 days out.
fn validate_request_not_before(path: &str, req: &Value) -> Result<(), String> {
    if !matches!(path, "/park" | "/revive" | "/list") {
        return Ok(());
    }
    match req.get("not_before").filter(|v| !v.is_null()) {
        Some(nb) => crate::validate::validate_not_before(nb, "not_before"),
        None => Ok(()),
    }
}

fn ok(fields: Value) -> Value {
    let mut m = json!({"ok": true});
    if let (Some(dst), Some(src)) = (m.as_object_mut(), fields.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    m
}

fn fail(exit: i32, msg: impl Into<String>) -> Value {
    json!({"ok": false, "exit": exit, "error": msg.into()})
}

/// The GitHub token the dep rechecker authenticates with,
/// resolved by name through the secrets broker like every other
/// broker credential (#8276).
const GH_DEP_TOKEN_SECRET: &str = "github.developing-today-code-automation";

/// #8276: the production DepProbe — GitHub state reads for the
/// dep rechecker, inside the broker process. The token resolves
/// by name through the secrets Resolver (the same one the Turso
/// token uses) and is cached for ten minutes; the value never
/// leaves this process. Every transport/auth failure maps to
/// DepObs::Failed — a broken checker never clears a gate; only
/// a block's max TTL can release it then. A 404 maps to Broken:
/// the reference does not exist, and a typo'd gate must not
/// become a life sentence.
struct GhDepProbe {
    // The secrets coordinates, not a Resolver: fleet_secrets'
    // Resolver is not Send/Sync, and the probe lives behind an
    // Arc<dyn DepProbe>. The source is rebuilt per resolve,
    // exactly like the broker builds its own per backend.
    secrets_url: String,
    secrets_token: String,
    agent: ureq::Agent,
    token: Mutex<Option<(String, std::time::Instant)>>,
}

impl GhDepProbe {
    fn token(&self) -> Result<String, String> {
        let mut slot = self.token.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((tok, at)) = &*slot {
            if at.elapsed() < std::time::Duration::from_secs(600) {
                return Ok(tok.clone());
            }
        }
        let source = DirectSecrets {
            url: self.secrets_url.clone(),
            token: self.secrets_token.clone(),
            agent: self.agent.clone(),
        };
        let v = source
            .resolve(GH_DEP_TOKEN_SECRET)
            .map_err(|e| format!("github token resolve failed: {e}"))?;
        let tok = v.expose().to_string();
        *slot = Some((tok.clone(), std::time::Instant::now()));
        Ok(tok)
    }

    fn get_json(&self, path: &str) -> Result<Value, crate::turso_queue::DepObs> {
        self.get_json_within(path, None)
    }

    /// get_json with an optional per-request timeout (#10626: the
    /// claim-time staleness lookup must never queue a claim behind
    /// a slow GitHub).
    fn get_json_within(
        &self,
        path: &str,
        timeout: Option<std::time::Duration>,
    ) -> Result<Value, crate::turso_queue::DepObs> {
        use crate::turso_queue::DepObs;
        let tok = self.token().map_err(DepObs::Failed)?;
        let url = format!("https://api.github.com{path}");
        let mut req = self.agent.get(&url);
        if let Some(limit) = timeout {
            req = req.config().timeout_global(Some(limit)).build();
        }
        let mut resp = match req
            .header("Authorization", &format!("Bearer {tok}"))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "fleet-queue-broker")
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => {
                return Err(DepObs::Broken(format!("github 404 for {path}")));
            }
            Err(ureq::Error::StatusCode(code)) => {
                return Err(DepObs::Failed(format!("github http {code} for {path}")));
            }
            Err(e) => {
                return Err(DepObs::Failed(format!("github request failed: {e}")));
            }
        };
        let status = resp.status().as_u16();
        if status == 404 {
            return Err(DepObs::Broken(format!("github 404 for {path}")));
        }
        if !(200..300).contains(&status) {
            return Err(DepObs::Failed(format!("github http {status} for {path}")));
        }
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| DepObs::Failed(format!("github response unreadable: {e}")))?;
        serde_json::from_str(&text)
            .map_err(|e| DepObs::Failed(format!("github response not json: {e}")))
    }
}

impl crate::turso_queue::DepProbe for GhDepProbe {
    fn probe_issue(&self, repo: &str, number: i64) -> crate::turso_queue::DepObs {
        use crate::turso_queue::DepObs;
        match self.get_json(&format!("/repos/{repo}/issues/{number}")) {
            Ok(v) => {
                let state = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
                if state == "closed" {
                    DepObs::Cleared("issue closed".to_string())
                } else {
                    DepObs::Open(format!("issue {state}"))
                }
            }
            Err(o) => o,
        }
    }

    fn probe_pr(&self, repo: &str, number: i64) -> crate::turso_queue::DepObs {
        use crate::turso_queue::DepObs;
        match self.get_json(&format!("/repos/{repo}/pulls/{number}")) {
            Ok(v) => {
                let merged = v.get("merged").and_then(|m| m.as_bool()).unwrap_or(false);
                let state = v.get("state").and_then(|s| s.as_str()).unwrap_or("");
                if merged {
                    DepObs::Cleared("pr merged".to_string())
                } else if state == "closed" {
                    DepObs::Cleared("pr closed without merge".to_string())
                } else {
                    DepObs::Open(format!("pr {state}"))
                }
            }
            Err(o) => o,
        }
    }

    fn probe_landing(
        &self,
        kind: crate::turso_queue::LinkKind,
        repo: &str,
        number: i64,
    ) -> crate::turso_queue::Landing {
        use crate::turso_queue::{Landing, LinkKind};
        let path = match kind {
            LinkKind::Issue => format!("/repos/{repo}/issues/{number}"),
            LinkKind::Pr => format!("/repos/{repo}/pulls/{number}"),
        };
        let v =
            match self.get_json_within(&path, Some(crate::turso_queue::STALENESS_LOOKUP_TIMEOUT)) {
                Ok(v) => v,
                Err(o) => return Landing::Unknown(format!("{o:?}")),
            };
        landing_from_json(kind, &v)
    }

    fn probe_ci(&self, repo: &str, run_id: i64) -> crate::turso_queue::DepObs {
        use crate::turso_queue::DepObs;
        match self.get_json(&format!("/repos/{repo}/actions/runs/{run_id}")) {
            Ok(v) => {
                let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
                if status == "completed" {
                    let conclusion = v
                        .get("conclusion")
                        .and_then(|s| s.as_str())
                        .unwrap_or("unknown");
                    DepObs::Cleared(format!("run completed: {conclusion}"))
                } else {
                    DepObs::Open(format!("run {status}"))
                }
            }
            Err(o) => o,
        }
    }
}

/// #13765: the production coordinator GitHub surface — the
/// broker's live load/run reads for the placement sweep, over the
/// same broker-owned token as the dep probe. Every read carries a
/// bounded per-request timeout (the staleness-lookup budget), so a
/// slow GitHub never queues a broker request behind the sweep.
struct BrokerCoordGh {
    secrets_url: String,
    secrets_token: String,
    agent: ureq::Agent,
    token: Mutex<Option<(String, std::time::Instant)>>,
    /// One sweep pass's responses by path: the run counts and the
    /// live run ids come from the same per_page=100 list read, so a
    /// pass costs 2 reads per repo instead of 4.
    pass: Mutex<std::collections::HashMap<String, Value>>,
}

/// ETag cache for the coordinator's GitHub reads, kept across sweep
/// passes: a repeat read sends If-None-Match, and GitHub's 304 answer
/// does not count against the token's hourly REST limit. Without it
/// the 20-second sweep spent ~2,900 of the shared 5,000 calls an hour.
fn coord_etag_cache() -> &'static Mutex<std::collections::HashMap<String, (String, Value)>> {
    static CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<String, (String, Value)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

impl BrokerCoordGh {
    fn token(&self) -> Result<String, String> {
        let mut slot = self.token.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((tok, at)) = &*slot {
            if at.elapsed() < std::time::Duration::from_secs(600) {
                return Ok(tok.clone());
            }
        }
        let source = DirectSecrets {
            url: self.secrets_url.clone(),
            token: self.secrets_token.clone(),
            agent: self.agent.clone(),
        };
        let v = source
            .resolve(GH_DEP_TOKEN_SECRET)
            .map_err(|e| format!("github token resolve failed: {e}"))?;
        let tok = v.expose().to_string();
        *slot = Some((tok.clone(), std::time::Instant::now()));
        Ok(tok)
    }

    fn get_json(&self, path: &str) -> Result<Value, String> {
        if let Some(v) = self
            .pass
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(path)
        {
            return Ok(v.clone());
        }
        let v = self.fetch_json(path)?;
        self.pass
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(path.to_string(), v.clone());
        Ok(v)
    }

    fn fetch_json(&self, path: &str) -> Result<Value, String> {
        use std::time::Duration as D;
        let tok = self.token()?;
        let url = format!("https://api.github.com{path}");
        let cached = coord_etag_cache()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(path)
            .cloned();
        let req = self
            .agent
            .get(&url)
            .config()
            .timeout_global(Some(
                crate::turso_queue::STALENESS_LOOKUP_TIMEOUT.max(D::from_secs(2)),
            ))
            .build();
        let mut req = req
            .header("Authorization", &format!("Bearer {tok}"))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "fleet-queue-broker");
        if let Some((etag, _)) = &cached {
            req = req.header("If-None-Match", etag);
        }
        let mut resp = req
            .call()
            .map_err(|e| format!("github request failed for {path}: {e}"))?;
        let status = resp.status().as_u16();
        if status == 304 {
            if let Some((_, body)) = cached {
                return Ok(body);
            }
            return Err(format!("github 304 without a cached body for {path}"));
        }
        if status == 404 {
            return Err(format!("github 404 for {path}"));
        }
        if !(200..300).contains(&status) {
            return Err(format!("github http {status} for {path}"));
        }
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|h| h.to_str().ok())
            .map(str::to_string);
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("github response unreadable: {e}"))?;
        let v: Value =
            serde_json::from_str(&text).map_err(|e| format!("github response not json: {e}"))?;
        if let Some(etag) = etag {
            let mut cache = coord_etag_cache().lock().unwrap_or_else(|p| p.into_inner());
            // Bounded: run-detail paths come and go; the list reads
            // are a fixed handful per runner repo.
            if cache.len() > 512 {
                cache.clear();
            }
            cache.insert(path.to_string(), (etag, v.clone()));
        }
        Ok(v)
    }

    fn total_for(&self, repo: &str, status: &str) -> Result<i64, String> {
        // Same path as ids_for: total_count rides on the per_page=100
        // list, so this is answered from the pass cache.
        let v = self.get_json(&format!(
            "/repos/{repo}/actions/runs?status={status}&per_page=100"
        ))?;
        v.get("total_count")
            .and_then(|t| t.as_i64())
            .ok_or_else(|| format!("{repo} ({status}): HTTP 200 without total_count"))
    }

    fn ids_for(&self, repo: &str, status: &str) -> Result<Vec<i64>, String> {
        let v = self.get_json(&format!(
            "/repos/{repo}/actions/runs?status={status}&per_page=100"
        ))?;
        let total = v
            .get("total_count")
            .and_then(|n| n.as_i64())
            .ok_or_else(|| format!("{repo} ({status}): run list without total_count"))?;
        let runs = v
            .get("workflow_runs")
            .and_then(|r| r.as_array())
            .ok_or_else(|| format!("{repo} ({status}): run list without workflow_runs"))?;
        // This request deliberately reads one page. If GitHub says more
        // rows exist than it returned, treat the owner live set as partial;
        // the coordinator must not infer completion from an omitted ID.
        if total < 0 || total as usize != runs.len() {
            return Err(format!(
                "{repo} ({status}): incomplete run list ({}/{total})",
                runs.len()
            ));
        }
        let mut ids = Vec::with_capacity(runs.len());
        for run in runs {
            let id = run
                .get("id")
                .and_then(|i| i.as_i64())
                .filter(|id| *id > 0)
                .ok_or_else(|| format!("{repo} ({status}): run list contains an invalid id"))?;
            ids.push(id);
        }
        Ok(ids)
    }
}

impl crate::turso_queue::CoordGh for BrokerCoordGh {
    fn load_counts(&self, repo: &str) -> Result<(i64, i64), String> {
        Ok((
            self.total_for(repo, "in_progress")?,
            self.total_for(repo, "queued")?,
        ))
    }

    fn live_run_ids(&self, repo: &str) -> Result<Vec<i64>, String> {
        let mut ids = self.ids_for(repo, "in_progress")?;
        ids.extend(self.ids_for(repo, "queued")?);
        ids.sort_unstable();
        ids.dedup();
        Ok(ids)
    }

    fn run_state(
        &self,
        repo: &str,
        run_id: i64,
    ) -> Result<crate::turso_queue::CoordRunState, String> {
        use crate::turso_queue::CoordRunState;
        let v = self.get_json(&format!("/repos/{repo}/actions/runs/{run_id}"))?;
        if v.get("id").and_then(|id| id.as_i64()) != Some(run_id) {
            return Ok(CoordRunState::Unknown);
        }
        match v.get("status").and_then(|s| s.as_str()) {
            Some("queued" | "in_progress" | "waiting" | "pending" | "requested") => {
                Ok(CoordRunState::Live)
            }
            Some("completed") => match v.get("conclusion").and_then(|s| s.as_str()) {
                Some("success") => Ok(CoordRunState::Succeeded),
                Some(
                    "failure" | "cancelled" | "timed_out" | "skipped" | "neutral" | "stale"
                    | "action_required" | "startup_failure",
                ) => Ok(CoordRunState::OtherTerminal),
                _ => Ok(CoordRunState::Unknown),
            },
            _ => Ok(CoordRunState::Unknown),
        }
    }

    fn run_actual_minutes(&self, repo: &str, run_id: i64) -> Result<Option<f64>, String> {
        let v = self.get_json(&format!("/repos/{repo}/actions/runs/{run_id}"))?;
        let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("");
        if status != "completed" {
            return Ok(None);
        }
        let (Some(start), Some(end)) = (
            v.get("run_started_at").and_then(|s| s.as_str()),
            v.get("updated_at").and_then(|s| s.as_str()),
        ) else {
            return Ok(None);
        };
        // Whole minutes rounded up, at least one (the sweep's
        // shared helper); malformed stamps leave the claim alone.
        Ok(crate::turso_queue::coord_minutes_between(start, end))
    }
}

/// #10626: a GitHub issue or pull JSON as a staleness landing. An
/// issue landed when it closed (any reason: no work remains); a PR
/// landed only when it merged — a PR closed unmerged leaves the work
/// open. A terminal state without its timestamp infers nothing.
pub(crate) fn landing_from_json(
    kind: crate::turso_queue::LinkKind,
    v: &Value,
) -> crate::turso_queue::Landing {
    use crate::turso_queue::{Landing, LinkKind};
    let field = |k: &str| v.get(k).and_then(|s| s.as_str()).unwrap_or("").to_string();
    match kind {
        LinkKind::Issue => match field("state").as_str() {
            "closed" => match field("closed_at") {
                at if at.is_empty() => {
                    Landing::Unknown("closed issue with no closed_at".to_string())
                }
                at => Landing::Landed {
                    state: match field("state_reason") {
                        r if r.is_empty() => "closed".to_string(),
                        r => format!("closed ({r})"),
                    },
                    at,
                },
            },
            "open" => Landing::Open,
            other => Landing::Unknown(format!("issue state {other:?}")),
        },
        LinkKind::Pr => match field("merged_at") {
            at if !at.is_empty() => Landing::Landed {
                state: "merged".to_string(),
                at,
            },
            _ if matches!(field("state").as_str(), "open" | "closed") => Landing::Open,
            _ => Landing::Unknown(format!("pr state {:?}", field("state"))),
        },
    }
}

/// #8568 (PM-stack notifications Phase 1): after a block lands,
/// if it was an escalated-to-user block carrying a needs_user
/// payload (legacy key `needs_drew` still read, #13507 A1),
/// raise the alert into the PM aggregator's throat from
/// inside the broker process — the same fixed wire contract the
/// CLI half posts (crate::needs_user). The intake token resolves
/// by name through the in-process secrets source this broker
/// already uses for every other credential (DirectSecrets: the
/// colocated secrets broker). Fire-and-forget on a spawned
/// thread: the block response never waits on the throat, and a
/// failure is logged to stderr only — it never fails the block.
/// The throat dedupes by (source, key), so the CLI half and this
/// half posting for the same block is safe. This half goes live
/// only when the broker binary is replaced (the coordinated
/// switch); until then the CLI half is the live path.
fn maybe_raise_needs_user(st: &State, req: &Value, resp: &Value) {
    if resp.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return;
    }
    if req.get("reason_class").and_then(|v| v.as_str()) != Some("escalated-to-user") {
        return;
    }
    let blocker = req.get("blocker").and_then(|v| v.as_str()).unwrap_or("");
    let Some(nd) = crate::needs_user::from_block_request(req, blocker) else {
        return;
    };
    let secrets_url = st.secrets_url.clone();
    let secrets_token = st.secrets_token.clone();
    let agent = st.agent.clone();
    std::thread::spawn(move || {
        let resolver = Resolver::new(vec![Box::new(DirectSecrets {
            url: secrets_url,
            token: secrets_token,
            agent: agent.clone(),
        })]);
        let raised = resolver
            .resolve(crate::needs_user::ALERTS_INTAKE_TOKEN_SECRET)
            .map_err(|e| e.to_string())
            .and_then(|token| crate::needs_user::post_needs_user(token.expose(), &nd));
        match raised {
            Ok(_) => crate::log::info(
                "queue-broker",
                &format!("needs-drew raised for ledger item {}", nd.ledger_id),
            ),
            Err(e) => crate::log::info(
                "queue-broker",
                &format!("needs-drew throat post failed: {e}"),
            ),
        }
    });
}

/// #13774: the actions-exec agent verbs authenticate with the
/// job's GitHub OIDC JWT instead of the broker token — the agent
/// runs on a public runner and never holds the broker token. A
/// JWT-shaped X-Agent-Token (three base64url segments) on one of
/// these paths passes the token gate; the verb then verifies the
/// JWT against GitHub's JWKS and binds its claims to the session
/// row before acting. Any other call on these paths still needs
/// the broker token.
const ACTIONS_EXEC_AGENT_PATHS: [&str; 5] = [
    "/actions-exec-register",
    "/actions-exec-poll",
    "/actions-exec-io",
    "/actions-exec-result",
    "/actions-exec-close",
];

fn actions_exec_agent_call(path: &str, provided_token: Option<&str>) -> bool {
    if !ACTIONS_EXEC_AGENT_PATHS.contains(&path) {
        return false;
    }
    let Some(token) = provided_token else {
        return false;
    };
    let mut parts = token.split('.');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(h), Some(p), Some(s), None) => {
            !h.is_empty()
                && !p.is_empty()
                && !s.is_empty()
                && token
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        }
        _ => false,
    }
}

/// #13774: an extension request raises its tier's push on the
/// PM surface (fire-and-forget, the /block pattern): tier 1's
/// notification, tier 2's deny-window warning, tier 3's manual
/// ask. The verb has already recorded (or, tier 1, applied) the
/// request; this post is what puts it in front of Drew.
fn maybe_raise_actions_exec_extension(st: &State, resp: &Value) {
    if resp.get("requested").and_then(|v| v.as_bool()) != Some(true) {
        return;
    }
    let (Some(handle), Some(host_repo)) = (
        resp.get("handle").and_then(|v| v.as_str()),
        resp.get("host_repo").and_then(|v| v.as_str()),
    ) else {
        return;
    };
    let s = |k: &str| {
        resp.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let i = |k: &str, d: i64| resp.get(k).and_then(|v| v.as_i64()).unwrap_or(d);
    let info = crate::needs_user::ExtensionAlert {
        key: s("alert_key"),
        handle: handle.to_string(),
        context: resp
            .get("context")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        host_repo: host_repo.to_string(),
        workflow: s("workflow"),
        seat: s("seat"),
        run_id: resp.get("run_id").and_then(|v| v.as_i64()),
        run_attempt: resp.get("run_attempt").and_then(|v| v.as_i64()),
        created_at: s("created_at"),
        granted_s: i("granted_s", 0),
        elapsed_s: i("elapsed_s", 0),
        lease_until: s("lease_until"),
        max_until: s("max_until"),
        extend_s: i("extend_s", 1800),
        tier: i("tier", 3),
        ext_count_before: i("ext_count", 0),
        ext_total_s_before: i("ext_total_s", 0),
        decide_after: resp
            .get("decide_after")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        grace_until: s("grace_until"),
        reason: s("reason"),
    };
    let body = crate::needs_user::build_extension_alert_body(&info);
    let secrets_url = st.secrets_url.clone();
    let secrets_token = st.secrets_token.clone();
    let agent = st.agent.clone();
    std::thread::spawn(move || {
        let resolver = Resolver::new(vec![Box::new(DirectSecrets {
            url: secrets_url,
            token: secrets_token,
            agent: agent.clone(),
        })]);
        let raised = resolver
            .resolve(crate::needs_user::ALERTS_INTAKE_TOKEN_SECRET)
            .map_err(|e| e.to_string())
            .and_then(|token| {
                crate::needs_user::post_plain_alert_to(
                    &crate::needs_user::alerts_url(),
                    token.expose(),
                    &body,
                )
            });
        match raised {
            Ok(_) => crate::log::info("queue-broker", "actions-exec extension alert raised"),
            Err(e) => crate::log::info(
                "queue-broker",
                &format!("actions-exec extension alert failed: {e}"),
            ),
        }
    });
}

/// Broker-owned GitHub synchronization for a committed reprioritize.
/// Queue state is never rolled back on an API failure; the durable
/// retry row and task event are written instead. The sync owns the
/// band-label set (BAND_LABELS): it adds the label naming the
/// task's current band and removes any band label naming a
/// different one, so the projection is faithful — a task stored at
/// 15 projects `expedite`, never `priority/high` (#16857) — and the
/// label naming the current band is never removed. Unrelated
/// labels are outside this operation's write set.
fn sync_reprioritized(st: &State, t: &crate::turso_queue::TursoBackend, resp: &Value) {
    let Some(row) = resp.get("row") else { return };
    let id = row.get("id").and_then(Value::as_i64).unwrap_or(0);
    let payload = row.get("payload").unwrap_or(&Value::Null);
    let Some(number) = payload.pointer("/issue/number").and_then(Value::as_i64) else {
        return; // queue-only task; no linked issue
    };
    let Some(repo) = payload.get("repo").and_then(Value::as_str) else {
        return;
    };
    let Some(priority) = row.get("priority").and_then(Value::as_i64) else {
        return;
    };
    let Some(label) = crate::validate::band_label_for_priority(priority) else {
        return;
    };
    let category = crate::validate::category_for_priority(priority).unwrap_or("unknown");
    let attempt = (|| -> Result<(), String> {
        let resolver = Resolver::new(vec![Box::new(DirectSecrets {
            url: st.secrets_url.clone(),
            token: st.secrets_token.clone(),
            agent: st.agent.clone(),
        })]);
        let token = resolver
            .resolve(GH_DEP_TOKEN_SECRET)
            .map_err(|e| e.to_string())?;
        let base = format!("https://api.github.com/repos/{repo}/issues/{number}");
        let get = st
            .agent
            .get(&base)
            .header("Authorization", &format!("Bearer {}", token.expose()))
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "fleet-queue-broker")
            .call()
            .map_err(|e| format!("github_read_failed: {e}"))?;
        let issue: Value = get
            .into_body()
            .read_json()
            .map_err(|e| format!("github_read_failed: {e}"))?;
        let names: Vec<String> = issue
            .get("labels")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|l| l.get("name").and_then(Value::as_str).map(str::to_owned))
            .collect();
        for old in names
            .iter()
            .filter(|n| crate::validate::BAND_LABELS.contains(&n.as_str()) && n.as_str() != label)
        {
            let url = format!("{base}/labels/{}", old.replace('/', "%2F"));
            st.agent
                .delete(&url)
                .header("Authorization", &format!("Bearer {}", token.expose()))
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", "fleet-queue-broker")
                .call()
                .map_err(|e| format!("github_label_remove_failed: {e}"))?;
        }
        if !names.iter().any(|n| n == label) {
            st.agent
                .post(&format!("{base}/labels"))
                .header("Authorization", &format!("Bearer {}", token.expose()))
                .header("Accept", "application/vnd.github+json")
                .header("User-Agent", "fleet-queue-broker")
                .send_json(json!({"labels": [label]}))
                .map_err(|e| format!("github_label_add_failed: {e}"))?;
        }
        // Update lineage.priority only inside an existing metadata block.
        if let Some(body) = issue.get("body").and_then(Value::as_str) {
            if let (Some(start), Some(end)) = (
                body.find("<!-- pm-metadata:start -->"),
                body.find("<!-- pm-metadata:end -->"),
            ) {
                if end > start {
                    let block = &body[start..end];
                    if let Some(open) = block.find("```json") {
                        let json_start = open + "```json".len();
                        if let Some(relative_close) = block[json_start..].find("```") {
                            let close = json_start + relative_close;
                            let mut metadata: Value =
                                serde_json::from_str(block[json_start..close].trim())
                                    .map_err(|e| format!("pm_metadata_parse_failed: {e}"))?;
                            if metadata.get("lineage").is_some_and(Value::is_object) {
                                metadata["lineage"]["priority"] = json!(category);
                                let replacement = format!(
                                    "```json\n{}\n```",
                                    serde_json::to_string_pretty(&metadata).unwrap_or_default()
                                );
                                let patched = format!(
                                    "{}{}{}",
                                    &body[..start],
                                    block.replacen(&block[open..close + 3], &replacement, 1),
                                    &body[end..]
                                );
                                st.agent
                                    .patch(&base)
                                    .header("Authorization", &format!("Bearer {}", token.expose()))
                                    .header("Accept", "application/vnd.github+json")
                                    .header("User-Agent", "fleet-queue-broker")
                                    .send_json(json!({"body": patched}))
                                    .map_err(|e| format!("github_metadata_update_failed: {e}"))?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    })();
    // Do not acknowledge an older sync if another reprioritize landed
    // while the GitHub request was in flight. The durable intent for
    // the newer category remains pending and will reconcile from the
    // current task row on the next broker request.
    let still_current = crate::turso_queue::get_task(t, id)
        .ok()
        .flatten()
        .and_then(|current| current.get("priority").and_then(Value::as_i64))
        == Some(priority);
    if attempt.is_ok() && still_current {
        let _ = t.exec("UPDATE tasks SET progress = json_set(COALESCE(progress, '{}'), '$.reprioritize_sync_pending', false) WHERE id = ?", &[
            crate::turso_queue::Arg::Int(id),
        ]);
        let _ = t.exec("UPDATE reprioritize_sync_outbox SET state = 'done', updated_at = ? WHERE task_id = ? AND issue = ? AND state = 'pending'", &[
            crate::turso_queue::Arg::Text(crate::turso_queue::now_iso()), crate::turso_queue::Arg::Int(id), crate::turso_queue::Arg::Int(number),
        ]);
    }
    if let Err(error) = attempt {
        let now = crate::turso_queue::now_iso();
        let error_class = error.split(':').next().unwrap_or("github_sync_failed");
        let pending = t.query_objs("SELECT id FROM reprioritize_sync_outbox WHERE task_id = ? AND issue = ? AND state = 'pending' LIMIT 1", &[
            crate::turso_queue::Arg::Int(id), crate::turso_queue::Arg::Int(number),
        ], &[]).unwrap_or_default();
        if pending.is_empty() {
            let _ = t.exec("INSERT INTO reprioritize_sync_outbox (task_id, repo, issue, category, label, state, attempts, available_at, last_error_class, created_at, updated_at) VALUES (?, ?, ?, ?, ?, 'pending', 0, ?, ?, ?, ?)", &[
            crate::turso_queue::Arg::Int(id), crate::turso_queue::Arg::Text(repo.to_owned()), crate::turso_queue::Arg::Int(number),
            crate::turso_queue::Arg::Text(category.to_owned()), crate::turso_queue::Arg::Text(label.to_owned()), crate::turso_queue::Arg::Text(now.clone()),
            crate::turso_queue::Arg::Text(error_class.to_owned()), crate::turso_queue::Arg::Text(now.clone()), crate::turso_queue::Arg::Text(now.clone()),
        ]);
        } else {
            let _ = t.exec("UPDATE reprioritize_sync_outbox SET attempts = attempts + 1, available_at = ?, last_error_class = ?, updated_at = ? WHERE task_id = ? AND issue = ? AND state = 'pending'", &[
            crate::turso_queue::Arg::Text(crate::turso_queue::iso(crate::turso_queue::now_unix() + 30)), crate::turso_queue::Arg::Text(error_class.to_owned()), crate::turso_queue::Arg::Text(now.clone()), crate::turso_queue::Arg::Int(id), crate::turso_queue::Arg::Int(number),
        ]);
        }
        let detail = json!({"error_class": error_class, "issue": number, "category": category});
        let _ = t.exec("INSERT INTO events (worker_id, task_id, kind, detail, created_at) VALUES ('queue-broker', ?, 'reprioritize_sync_pending', ?, ?)", &[
            crate::turso_queue::Arg::Int(id), crate::turso_queue::Arg::Text(detail.to_string()), crate::turso_queue::Arg::Text(now),
        ]);
        let _ = crate::log::info(
            "queue-broker",
            &format!("reprioritize GitHub sync pending for task {id}: {error_class}"),
        );
    }
}

/// Retry due sync intents before serving the next broker call. A
/// retry uses the latest task row (if it still exists), so a newer
/// reprioritize supersedes an older pending category cleanly.
/// #36376: idle-backoff schedule for the reprioritize-sync retry
/// poll — 30s after the first empty poll, doubling to a 5-minute
/// cap. A poll that finds pending work resets the streak, so real
/// sync latency is unchanged; only the empty polling collapses.
fn reprioritize_retry_delay_secs(empty_streak: u32) -> u64 {
    (30u64 << empty_streak.min(4)).min(300)
}

fn retry_reprioritize_sync(st: &State, t: &crate::turso_queue::TursoBackend) {
    // Gate first: dispatch calls this on every verb, so the common
    // path must be a mutex check, not a D1 query through the gateway.
    let now = now_unix_seconds();
    {
        let mut gate = st
            .reprioritize_retry
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if now < gate.0 {
            return;
        }
        // Claim this slot before querying so concurrent dispatches
        // do not all poll at once when the gate opens.
        gate.0 = now + reprioritize_retry_delay_secs(gate.1);
    }
    let Ok(rows) = t.query_objs("SELECT task_id FROM reprioritize_sync_outbox WHERE state = 'pending' AND available_at <= ? ORDER BY id LIMIT 20", &[
        crate::turso_queue::Arg::Text(crate::turso_queue::now_iso()),
    ], &[]) else { return };
    {
        let mut gate = st
            .reprioritize_retry
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if rows.is_empty() {
            gate.1 = gate.1.saturating_add(1);
            gate.0 = now + reprioritize_retry_delay_secs(gate.1);
        } else {
            gate.1 = 0;
            gate.0 = now;
        }
    }
    for r in rows {
        let id = r.get("task_id").and_then(Value::as_i64).unwrap_or(0);
        if let Ok(Some(row)) = crate::turso_queue::get_task(t, id) {
            sync_reprioritized(st, t, &json!({"row": row}));
        }
    }
}

/// Cursor form of `/history-since` for the PM projector. The original
/// timestamp filter remains available to older callers; `after_id` is
/// the monotonic resume point so equal-second history rows cannot be
/// skipped or replayed as the feed advances.
fn dispatch_history_since_cursor(t: &crate::turso_queue::TursoBackend, req: &Value) -> Value {
    let Some(after_id) = req.get("after_id").and_then(Value::as_i64) else {
        return fail(2, "history-since: after_id must be an integer");
    };
    if after_id < 0 {
        return fail(2, "history-since: after_id must be non-negative");
    }
    let limit = req
        .get("limit")
        .and_then(Value::as_i64)
        .unwrap_or(200)
        .clamp(1, 50_000) as usize;
    let task_id = req.get("task_id").and_then(Value::as_i64);
    let since = req.get("since").and_then(Value::as_str);
    let mut sql = "SELECT id, event_id, task_id, kind, from_status, to_status, from_priority, \
                   to_priority, actor, session_id, model_provider, model_id, detail, source, created_at \
                   FROM task_history WHERE id > ?"
        .to_string();
    let mut args = vec![crate::turso_queue::Arg::Int(after_id)];
    if let Some(id) = task_id {
        sql.push_str(" AND task_id = ?");
        args.push(crate::turso_queue::Arg::Int(id));
    }
    if let Some(since) = since {
        sql.push_str(" AND created_at >= ?");
        args.push(crate::turso_queue::Arg::Text(since.to_string()));
    }
    sql.push_str(&format!(" ORDER BY id ASC LIMIT {}", limit + 1));
    match t.query_objs(&sql, &args, &["detail"]) {
        Ok(rows) => history_cursor_page(rows, after_id, limit, task_id),
        Err(e) => fail(2, e),
    }
}

fn history_cursor_page(
    mut rows: Vec<Value>,
    after_id: i64,
    limit: usize,
    task_id: Option<i64>,
) -> Value {
    rows.retain(|row| {
        row.get("id")
            .and_then(Value::as_i64)
            .is_some_and(|id| id > after_id)
    });
    rows.sort_by_key(|row| row.get("id").and_then(Value::as_i64).unwrap_or(i64::MAX));
    let has_more = rows.len() > limit;
    rows.truncate(limit);
    let next_cursor = rows
        .last()
        .and_then(|row| row.get("id"))
        .and_then(Value::as_i64)
        .unwrap_or(after_id);
    ok(json!({
        "rows": rows,
        "task_id": task_id,
        "next_cursor": next_cursor,
        "has_more": has_more
    }))
}

const TRUST_BUNDLE_VERSION_HEADER: &str = "X-Fleet-Trust-Bundle-Version";

/// Record an authenticated TLS TCP peer's presented version, or an unverified
/// observation when it makes no single positive version claim. The version
/// is client-reported, not a client identity or a server-side validation
/// result. Plaintext, UDS, unauthenticated requests, and missing peer IPs
/// cannot create either kind of observation.
fn record_trust_bundle_client(
    clients: &mut BTreeMap<(IpAddr, Option<u32>), TrustBundleClientReport>,
    transport: crate::uds_http::RequestTransport,
    headers: &[(String, String)],
    authenticated: bool,
    now_unix: u64,
) -> bool {
    if !authenticated || transport.kind != crate::uds_http::RequestTransportKind::TcpTls {
        return false;
    }
    let Some(client_ip) = transport.peer_ip else {
        return false;
    };
    let mut version_headers = headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case(TRUST_BUNDLE_VERSION_HEADER));
    let version = match (version_headers.next(), version_headers.next()) {
        (None, None) => None,
        (Some((_, raw_version)), None) => raw_version
            .parse::<u32>()
            .ok()
            .filter(|version| *version > 0),
        _ => None,
    };

    clients
        .entry((client_ip, version))
        .and_modify(|report| {
            report.last_seen_unix = report.last_seen_unix.max(now_unix);
        })
        .or_insert(TrustBundleClientReport {
            last_seen_unix: now_unix,
        });
    true
}

fn trust_bundle_health_payload(
    clients: &BTreeMap<(IpAddr, Option<u32>), TrustBundleClientReport>,
    now_unix: u64,
) -> Value {
    let clients = clients
        .iter()
        .map(|((client_ip, version), report)| {
            json!({
                "client_ip": client_ip.to_string(),
                "trust_bundle_version": version,
                "version_status": if version.is_some() { "presented" } else { "unverified" },
                "last_seen_unix": report.last_seen_unix,
                "age_seconds": now_unix.saturating_sub(report.last_seen_unix),
            })
        })
        .collect::<Vec<_>>();
    json!({"service": "queue-broker", "trust_bundle_clients": clients})
}

fn queue_broker_health(st: &State) -> Value {
    let clients = st
        .trust_bundle_clients
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut health = trust_bundle_health_payload(&clients, now_unix_seconds());
    health["door_live"] = json!(st.door_live);
    health
}

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

/// The host id both overlay routes key on: the registry `id`,
/// required and non-empty — the overlay is keyed by registry id
/// (#14715), never by a human name, so a report or read under a
/// name the registry does not know is a caller error, not a
/// second key space.
fn overlay_host(req: &Value) -> Result<String, String> {
    req.get("host")
        .and_then(Value::as_str)
        .filter(|host| !host.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "overlay routes need a non-empty \"host\" (the registry id)".to_string())
}

/// POST /overlay-report (#14716): record one offer liveness
/// report into the broker overlay. The report's `seen_at`
/// defaults to the broker's clock; aged-out entries are pruned
/// on the way in so the store cannot accumulate silence.
fn overlay_report(st: &State, req: &Value) -> Value {
    let host = match overlay_host(req) {
        Ok(host) => host,
        Err(e) => return fail(2, e),
    };
    let now = now_unix_seconds();
    let report = match crate::live_overlay::OfferReport::from_wire(req, now) {
        Ok(report) => report,
        Err(e) => return fail(2, e),
    };
    let offer = report.offer.clone();
    let mut overlay = st
        .live_overlay
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    overlay.record(&host, report);
    overlay.prune(now);
    ok(json!({
        "host": host,
        "offer": offer,
        "hosts": overlay.host_count(),
    }))
}

/// POST /overlay (#14716): the selection read path over the
/// wire — the host's fresh offers at the broker's clock, in
/// offer-name order, load still optional (unknown is null,
/// never 0, #13611). An unknown host, or one whose offers have
/// all aged out, answers an empty `offers` list: absence is the
/// signal, and it is not an error.
fn overlay_view(st: &State, req: &Value) -> Value {
    let host = match overlay_host(req) {
        Ok(host) => host,
        Err(e) => return fail(2, e),
    };
    let now = now_unix_seconds();
    let overlay = st
        .live_overlay
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let offers: Vec<Value> = overlay
        .selection_view(&host, now)
        .iter()
        .map(crate::live_overlay::OfferLiveness::to_wire)
        .collect();
    ok(json!({
        "host": host,
        "now": now,
        "ttl_seconds": crate::live_overlay::LIVE_OVERLAY_TTL_SECONDS,
        "offers": offers,
    }))
}

fn dispatch(st: &State, path: &str, req: &Value) -> Value {
    if let Err(e) = validate_durations(path, req) {
        return fail(2, e);
    }
    if let Err(e) = validate_request_not_before(path, req) {
        return fail(2, e);
    }
    if st.door_live {
        if let Some(verb) = live_door_verb(path) {
            let Some(door) = &st.hosted_door else {
                return fail(3, "live queue door is not configured");
            };
            let response = door.forward(verb, req).unwrap_or_else(|e| fail(3, e));
            if path == "/block" {
                maybe_raise_needs_user(st, req, &response);
            }
            return response;
        }
    }
    match path {
        "/validate" => {
            let packet = req.get("packet").cloned().unwrap_or(Value::Null);
            let (errors, warnings) = crate::validate::validate_packet(&packet);
            ok(json!({"errors": errors, "warnings": warnings}))
        }
        "/healthz" => ok(queue_broker_health(st)),
        "/overlay" => overlay_view(st, req),
        "/overlay-report" => overlay_report(st, req),
        "/door-health" => match &st.hosted_door {
            Some(door) => door.health(req).unwrap_or_else(|e| fail(3, e)),
            None => fail(3, "hosted queue door is not configured"),
        },
        "/door-list" => match &st.hosted_door {
            Some(door) => door.forward("list", req).unwrap_or_else(|e| fail(3, e)),
            None => fail(3, "hosted queue door is not configured"),
        },
        "/door-show" => match &st.hosted_door {
            Some(door) => door.forward("show", req).unwrap_or_else(|e| fail(3, e)),
            None => fail(3, "hosted queue door is not configured"),
        },
        "/door-shadow" => door_shadow(st, req),
        "/door-timeline" => match &st.hosted_door {
            Some(door) => door.forward("timeline", req).unwrap_or_else(|e| fail(3, e)),
            None => fail(3, "hosted queue door is not configured"),
        },
        "/door-enqueue" => match &st.hosted_door {
            Some(door) => door.forward("enqueue", req).unwrap_or_else(|e| fail(3, e)),
            None => fail(3, "hosted queue door is not configured"),
        },
        "/door-claim" => match &st.hosted_door {
            Some(door) => door.forward("claim", req).unwrap_or_else(|e| fail(3, e)),
            None => fail(3, "hosted queue door is not configured"),
        },
        _ => {
            let Some(turso) = st.turso.get() else {
                let why = st
                    .turso_pending
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_default();
                return fail(3, format!("queue backend not ready: {why}"));
            };
            retry_reprioritize_sync(st, turso);
            // The worker id arrives over the broker's authenticated
            // (X-Agent-Token) channel, like every other lifecycle
            // verb — that is the authenticated caller identity the
            // reprioritized event records as actor. A legacy `actor`
            // string without a worker is promoted for back-compat;
            // a caller-provided actor never overrides the worker.
            let mut effective_req = req.clone();
            if path == "/reprioritize" {
                let has_worker = effective_req
                    .get("worker")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty());
                if !has_worker {
                    if let Some(a) = effective_req
                        .get("actor")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                    {
                        if !a.trim().is_empty() {
                            effective_req["worker"] = json!(a);
                        }
                    }
                }
            }
            let resp = if path == "/history-since" && effective_req.get("after_id").is_some() {
                dispatch_history_since_cursor(turso, &effective_req)
            } else {
                crate::turso_queue::dispatch(turso, path, &effective_req)
            };
            if path == "/reprioritize" && resp.get("ok").and_then(Value::as_bool) == Some(true) {
                sync_reprioritized(st, turso, &resp);
            }
            // #8568: the broker-side needs-drew raise for an
            // escalated block (fire-and-forget).
            if path == "/block" {
                maybe_raise_needs_user(st, req, &resp);
            }
            // #13774: the emergency-extension needs-drew raise.
            if path == "/actions-exec-extend-request" {
                maybe_raise_actions_exec_extension(st, &resp);
            }
            resp
        }
    }
}

fn token_matches(provided: Option<&str>, expected: &str) -> bool {
    // #6320 defence in depth: an empty expected token never authenticates,
    // not even against an empty X-Agent-Token header.
    if expected.is_empty() {
        return false;
    }
    provided.map(|v| v == expected).unwrap_or(false)
}

fn hex_identity(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256_identity(bytes: &[u8]) -> String {
    hex_identity(&Sha256::digest(bytes))
}

fn phase2_pairing_log_line(
    request: &crate::uds_http::HttpRequest,
    enabled: bool,
    precheck: &str,
) -> Option<String> {
    let path = request.target.split('?').next().unwrap_or("");
    if !enabled
        || request.transport.kind != crate::uds_http::RequestTransportKind::TcpTls
        || (request.method == "GET" && path == "/healthz")
    {
        return None;
    }
    let cert_identity = request
        .transport
        .client_cert_fingerprint
        .as_ref()
        .map(|fingerprint| hex_identity(fingerprint))
        .unwrap_or_else(|| "none".to_string());
    let token_identity = request
        .header("X-Agent-Token")
        .map(|token| sha256_identity(token.as_bytes()))
        .unwrap_or_else(|| "missing".to_string());
    Some(format!(
        "BT-6 client identity pairing cert_sha256={cert_identity} token_sha256={token_identity} precheck={precheck}"
    ))
}

fn log_phase2_pairing(request: &crate::uds_http::HttpRequest, enabled: bool, precheck: &str) {
    if let Some(line) = phase2_pairing_log_line(request, enabled, precheck) {
        let _ = crate::log::info("queue-broker", &line);
    }
}

/// Pre-body gate for the broker transports (#6515, PR #6514 thread
/// 4492609604). Oracle: an unauthorized or oversized request is
/// refused from its headers alone, before a single body byte is
/// read — an unauthenticated client can no longer stream a large or
/// unfinished body and hold the connection until the handler's 401.
/// Returns the refusal to send, or `None` to proceed to the body.
/// The only unauthenticated route is the health probe, mirroring
/// `handle_request`.
fn pre_body_refusal(
    method: &str,
    target: &str,
    provided_token: Option<&str>,
    token: &str,
    content_length: Option<u64>,
) -> Option<(u16, Value)> {
    let path = target.split('?').next().unwrap_or("");
    if method == "GET" && path == "/healthz" {
        return None;
    }
    if !actions_exec_agent_call(path, provided_token) && !token_matches(provided_token, token) {
        return Some((401, json!({"error": "unauthorized"})));
    }
    if let Some(n) = content_length {
        if n > crate::uds_http::MAX_BODY_BYTES as u64 {
            return Some((413, json!({"error": "request body too large"})));
        }
    }
    None
}

/// #14191: attribute every queue event this request writes to the
/// context id its `X-Fleet-Ctx-*` headers carry (none: no change).
fn request_ctx_scope(
    req: &crate::uds_http::HttpRequest,
) -> crate::turso_queue::ctx_scope::CtxScope {
    let ctx = fleet_config::ctx::Ctx::from_headers(
        req.headers.iter().map(|(k, v)| (k.as_str(), v.as_str())),
    );
    crate::turso_queue::ctx_scope::enter(ctx.id())
}

/// Transport-agnostic request handling (#6216): the TCP loop adapts
/// tiny_http requests to this function and the UDS loop adapts
/// Unix-socket requests; routes and auth are identical on both
/// transports by construction. Returns (status, JSON body).
fn handle_request(st: &State, token: &str, request: &crate::uds_http::HttpRequest) -> (u16, Value) {
    let path = request.target.split('?').next().unwrap_or("");
    let provided_token = request.header("X-Agent-Token");
    if request.method == "GET" && path == "/healthz" {
        // This unauthenticated endpoint is a liveness probe. Keep rollout
        // inventory behind the ordinary broker-token POST route below.
        return (200, ok(json!({"service": "queue-broker"})));
    }

    let token_authenticated = token_matches(provided_token, token);
    if !actions_exec_agent_call(path, provided_token) && !token_authenticated {
        return (401, json!({"error": "unauthorized"}));
    }
    if request.method != "POST" {
        return (405, json!({"error": "POST only"}));
    }
    // Only the ordinary broker token path is used for the trust-version
    // report. OIDC action calls remain authenticated by their own verifier,
    // but are not bundle-health clients. The transport metadata is set by
    // the TCP/UDS adapters, never by request headers.
    if token_authenticated {
        let mut clients = st
            .trust_bundle_clients
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        record_trust_bundle_client(
            &mut clients,
            request.transport,
            &request.headers,
            true,
            now_unix_seconds(),
        );
    }

    match std::str::from_utf8(&request.body) {
        Ok(buf) => {
            let mut parsed: Value = serde_json::from_str(buf).unwrap_or(Value::Null);
            // #13774: _oidc_jwt is broker-injected, never
            // client-supplied — strip any spoofed copy from
            // every body, then inject the header token on
            // agent-path calls for the verbs to verify.
            if let Some(obj) = parsed.as_object_mut() {
                obj.remove("_oidc_jwt");
                if actions_exec_agent_call(path, provided_token) {
                    if let Some(tok) = provided_token {
                        obj.insert("_oidc_jwt".to_string(), Value::String(tok.to_string()));
                    }
                }
            }
            (200, dispatch(st, path, &parsed))
        }
        Err(e) => (
            400,
            json!({"ok": false, "exit": 2, "error": format!("bad body: {e}")}),
        ),
    }
}

pub fn run() -> i32 {
    let bind =
        std::env::var("QUEUE_BROKER_BIND").unwrap_or_else(|_| "100.99.113.103:4801".to_string());
    let home = match crate::home::from_env() {
        Ok(home) => home,
        Err(error) => {
            eprintln!("queue-broker: {error}");
            return 2;
        }
    };
    let token_file = std::env::var("QUEUE_BROKER_TOKEN_FILE")
        .unwrap_or_else(|_| format!("{home}/.config/queue-broker/token"));
    let token = match crate::token_file::load_token_file(&token_file) {
        Ok(v) => v,
        Err(e) => {
            crate::log::info("queue-broker", &e);
            return 3;
        }
    };
    let secrets_url = default_secrets_url(std::env::var("QUEUE_BROKER_SECRETS_URL").ok());
    let secrets_token_file = std::env::var("QUEUE_BROKER_SECRETS_TOKEN_FILE")
        .unwrap_or_else(|_| format!("{home}/.config/secrets-broker/token"));
    let secrets_token = match crate::token_file::load_token_file(&secrets_token_file) {
        Ok(v) => v,
        Err(e) => {
            crate::log::info("queue-broker", &e);
            return 3;
        }
    };

    // Platform root store, not webpki-roots alone: this agent
    // carries the broker's GitHub dep-probe reads, and a broker
    // running behind a TLS-intercepting egress proxy presents
    // the proxy's CA, which only the platform store carries
    // (code#13122; same fix as fleet's gh.rs App leg).
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(90)))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let hosted_door = match HostedQueueDoor::from_env(agent.clone()) {
        Ok(door) => door,
        Err(error) => {
            crate::log::info("queue-broker", &error);
            return 3;
        }
    };
    // Turso is the only queue backend: QUEUE_BROKER_BACKEND unset
    // (or empty) means turso; any other value is a config error.
    if let Ok(v) = std::env::var("QUEUE_BROKER_BACKEND") {
        let v = v.trim();
        if !v.is_empty() && !v.eq_ignore_ascii_case("turso") {
            crate::log::info(
                "queue-broker",
                &format!(
                    "QUEUE_BROKER_BACKEND={v} is not supported; turso is the only queue backend"
                ),
            );
            return 3;
        }
    }
    // A Turso token file, when named, is a local config read: a
    // missing or unreadable file stays a startup config error.
    let turso_url = std::env::var("QUEUE_BROKER_TURSO_URL")
        .unwrap_or_else(|_| crate::turso_queue::DEFAULT_TURSO_URL.to_string());
    let mode = match std::env::var("QUEUE_BROKER_DOOR_LIVE") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(_) => {
            crate::log::info("queue-broker", "invalid QUEUE_BROKER_DOOR_LIVE");
            return 3;
        }
    };
    let door_live = match live_door_config(
        &mode,
        hosted_door.as_ref().map(|door| door.base_url.as_str()),
        &turso_url,
    ) {
        Ok(live) => live,
        Err(error) => {
            crate::log::info("queue-broker", &error);
            return 3;
        }
    };
    let turso_token_from_file = match std::env::var("QUEUE_BROKER_TURSO_TOKEN_FILE") {
        Ok(f) => match crate::token_file::load_token_file(&f) {
            Ok(v) => Some(v),
            Err(e) => {
                crate::log::info("queue-broker", &e);
                return 3;
            }
        },
        Err(_) => None,
    };

    let state = Arc::new(State {
        secrets_url,
        secrets_token,
        agent,
        hosted_door,
        door_live,
        turso: std::sync::OnceLock::new(),
        turso_pending: Mutex::new("starting".to_string()),
        trust_bundle_clients: Mutex::new(BTreeMap::new()),
        coord_sweep_running: Mutex::new(false),
        reprioritize_retry: Mutex::new((0, 0)),
        live_overlay: Mutex::new(crate::live_overlay::LiveOverlay::new()),
    });

    // #15533: the tailnet address may not exist yet at boot
    // (Tailscale assigns it after us); retry EADDRNOTAVAIL within
    // the bind-guard budget instead of burning the restart budget.
    let server = match crate::bind_guard::tcp_bind_with_retry("queue-broker", &bind) {
        Ok(server) => server,
        Err(e) => {
            crate::log::info("queue-broker", &format!("cannot bind {bind}: {e:?}"));
            return 3;
        }
    };
    crate::log::info("queue-broker", &format!("listening on {bind}"));

    // #12247: bind first, then bring the Turso backend up on a
    // startup thread, so /healthz and /validate answer at once and
    // queue verbs answer exit 3 with the latest startup error until
    // the backend is ready. A backend that cannot come up within the
    // retry budget still exits the broker with 3, so a supervisor
    // restarts it exactly as when the backend came up before bind.
    {
        let st = Arc::clone(&state);
        std::thread::spawn(move || {
            match start_turso_backend(&st, turso_url, turso_token_from_file) {
                Ok(backend) => {
                    crate::log::info(
                        "queue-broker",
                        &format!("queue backend: turso ({})", backend.url()),
                    );
                    let _ = st.turso.set(backend);
                }
                Err(e) => {
                    crate::log::info("queue-broker", &e);
                    std::process::exit(3);
                }
            }
        });
    }

    // #13765: the coordinator sweep, on its own thread beside the
    // #12247 startup thread: every COORD_SWEEP_INTERVAL_SECS (20s
    // default, COORD_SWEEP_INTERVAL_SECS override) it refreshes the
    // true load view, expires stale holds, settles finished
    // Blacksmith runs, recomputes the counters, and grants the
    // waitlist FIFO. The pass skips when the backend is not ready
    // yet or the previous pass is still running (a slow GitHub
    // never piles a second grant loop onto the same counters),
    // and every leg inside the sweep is failure-tolerant, so the
    // thread itself never dies — it logs the pass summary.
    {
        let st = Arc::clone(&state);
        std::thread::spawn(move || {
            let interval = std::env::var("COORD_SWEEP_INTERVAL_SECS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v > 0)
                .unwrap_or(crate::turso_queue::COORD_SWEEP_INTERVAL_SECS);
            loop {
                std::thread::sleep(Duration::from_secs(interval));
                let Some(turso) = st.turso.get() else {
                    continue;
                };
                let already = st
                    .coord_sweep_running
                    .lock()
                    .map(|mut g| std::mem::replace(&mut *g, true))
                    .unwrap_or(true);
                if already {
                    continue;
                }
                let gh = BrokerCoordGh {
                    secrets_url: st.secrets_url.clone(),
                    secrets_token: st.secrets_token.clone(),
                    agent: st.agent.clone(),
                    token: Mutex::new(None),
                    pass: Mutex::new(std::collections::HashMap::new()),
                };
                let now = crate::turso_queue::now_iso();
                let sum = crate::turso_queue::coordinator_sweep(turso, &gh, &now);
                if let Ok(mut g) = st.coord_sweep_running.lock() {
                    *g = false;
                }
                crate::log::info("queue-broker", &format!("coord sweep: {sum}"));
            }
        });
    }

    // Dual-bind (#6216): the same handler over a Unix socket. A bind
    // failure or a live owner degrades to TCP only, never to exit:
    // the TCP listener is the established surface.
    let socket_path = fleet_config::Config::load()
        .unwrap_or_default()
        .queue_broker_socket();
    match crate::uds_http::bind_socket(&socket_path) {
        Ok(Some(listener)) => {
            let st = Arc::clone(&state);
            let tok = token.clone();
            crate::log::info(
                "queue-broker",
                &format!("listening on uds {}", socket_path.display()),
            );
            std::thread::spawn(move || {
                let pre_tok = tok.clone();
                crate::uds_http::serve_with_precheck(
                    listener,
                    move |head| {
                        // #6515: same pre-body gate as the TCP loop.
                        let content_length = head
                            .header("Content-Length")
                            .and_then(|v| v.parse::<u64>().ok());
                        pre_body_refusal(
                            &head.method,
                            &head.target,
                            head.header("X-Agent-Token"),
                            &pre_tok,
                            content_length,
                        )
                        .map(|(status, value)| {
                            (
                                status,
                                serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec()),
                            )
                        })
                    },
                    move |req| {
                        let _ctx = request_ctx_scope(req);
                        let (status, value) = handle_request(&st, &tok, req);
                        crate::uds_http::log_ctx_trip("queue-broker", req, status);
                        (
                            status,
                            serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec()),
                        )
                    },
                );
            });
        }
        Ok(None) => crate::log::info(
            "queue-broker",
            &format!(
                "uds {} already owned by a live broker; TCP only",
                socket_path.display()
            ),
        ),
        Err(e) => crate::log::info(
            "queue-broker",
            &format!("cannot bind uds {}: {e}; TCP only", socket_path.display()),
        ),
    }

    // BT-3 (#14401): Phase 1 TLS on the TCP leg, additive and
    // default-off (design rules M1/M2). A half-configured or
    // unusable leaf is a startup config error, never a silent
    // plaintext fallback.
    let broker_tls = match crate::broker_tls::BrokerTlsServer::from_env() {
        Ok(tls) => tls,
        Err(e) => {
            crate::log::info("queue-broker", &e);
            return 3;
        }
    };
    if broker_tls.is_some() {
        crate::log::info(
            "queue-broker",
            "TLS server authentication on the TCP leg (BT-3 Phase 1): presenting the \
             broker-server leaf; token auth unchanged; plaintext Phase 0 connections \
             still accepted on the same port and logged",
        );
    }
    if broker_tls
        .as_ref()
        .is_some_and(|server| server.client_auth_optional())
    {
        crate::log::info(
            "queue-broker",
            "BT-6 optional broker-client verification is enabled; bearer-token authorization remains required",
        );
    }

    let pre_token = token.clone();
    let phase2_pairing_enabled = broker_tls
        .as_ref()
        .is_some_and(|server| server.client_auth_optional());
    let precheck = move |head: &crate::uds_http::HttpRequest| {
        let refusal = pre_body_refusal(
            &head.method,
            &head.target,
            head.header("X-Agent-Token"),
            &pre_token,
            head.header("Content-Length")
                .and_then(|v| v.parse::<u64>().ok()),
        );
        let outcome = match refusal.as_ref().map(|(status, _)| *status) {
            None => "passed",
            Some(401) => "unauthorized",
            Some(413) => "oversized",
            Some(_) => "refused",
        };
        log_phase2_pairing(head, phase2_pairing_enabled, outcome);
        refusal.map(|(status, value)| {
            (
                status,
                serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec()),
            )
        })
    };
    let handler = move |req: &crate::uds_http::HttpRequest| {
        let _ctx = request_ctx_scope(req);
        let (status, value) = handle_request(&state, &token, req);
        crate::uds_http::log_ctx_trip("queue-broker", req, status);
        (
            status,
            serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec()),
        )
    };
    match broker_tls {
        Some(tls) => crate::tcp_http::serve_tls(server, tls, precheck, handler),
        None => crate::tcp_http::serve(server, precheck, handler),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn coordinator_sweep_run_detail_parser_requires_correlated_known_result() {
        use crate::turso_queue::{CoordGh, CoordRunState};
        // Oracle: cached GitHub response fixtures exercise the production
        // adapter without credentials or a network. Only the requested ID
        // with completed/success proves a successful terminal run.
        for (body, expected) in [
            (
                json!({"id": 7, "status": "completed", "conclusion": "success"}),
                CoordRunState::Succeeded,
            ),
            (
                json!({"id": 8, "status": "completed", "conclusion": "success"}),
                CoordRunState::Unknown,
            ),
            (
                json!({"status": "completed", "conclusion": "success"}),
                CoordRunState::Unknown,
            ),
            (
                json!({"id": 7, "status": "in_progress"}),
                CoordRunState::Live,
            ),
            (json!({"id": 7, "status": "queued"}), CoordRunState::Live),
            (
                json!({"id": 7, "status": "completed", "conclusion": "failure"}),
                CoordRunState::OtherTerminal,
            ),
            (
                json!({"id": 7, "status": "completed", "conclusion": "cancelled"}),
                CoordRunState::OtherTerminal,
            ),
            (
                json!({"id": 7, "status": "completed", "conclusion": "new_result"}),
                CoordRunState::Unknown,
            ),
            (
                json!({"id": 7, "status": "completed", "conclusion": null}),
                CoordRunState::Unknown,
            ),
            (
                json!({"id": 7, "status": "unexpected"}),
                CoordRunState::Unknown,
            ),
        ] {
            let gh = BrokerCoordGh {
                secrets_url: String::new(),
                secrets_token: String::new(),
                agent: ureq::agent(),
                token: Mutex::new(None),
                pass: Mutex::new(std::collections::HashMap::from([(
                    "/repos/test/runner/actions/runs/7".to_string(),
                    body.clone(),
                )])),
            };
            assert_eq!(gh.run_state("test/runner", 7), Ok(expected), "{body}");
        }
    }

    #[test]
    fn coordinator_sweep_live_list_parser_rejects_partial_or_malformed_evidence() {
        // Oracle: each count and every positive ID must match the complete
        // page; missing/truncated/malformed data is not an empty live set.
        for (body, expected) in [
            (json!({"total_count": 0, "workflow_runs": []}), Some(vec![])),
            (
                json!({"total_count": 1, "workflow_runs": [{"id": 7}]}),
                Some(vec![7]),
            ),
            (
                json!({"total_count": 101, "workflow_runs": [{"id": 7}]}),
                None,
            ),
            (json!({"workflow_runs": []}), None),
            (json!({"total_count": 0}), None),
            (
                json!({"total_count": 1, "workflow_runs": [{"id": 0}]}),
                None,
            ),
        ] {
            let gh = BrokerCoordGh {
                secrets_url: String::new(),
                secrets_token: String::new(),
                agent: ureq::agent(),
                token: Mutex::new(None),
                pass: Mutex::new(std::collections::HashMap::from([(
                    "/repos/test/runner/actions/runs?status=queued&per_page=100".to_string(),
                    body.clone(),
                )])),
            };
            assert_eq!(gh.ids_for("test/runner", "queued").ok(), expected, "{body}");
        }
    }

    fn test_state() -> State {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        State {
            secrets_url: String::new(),
            secrets_token: String::new(),
            agent,
            hosted_door: None,
            door_live: false,
            turso: std::sync::OnceLock::new(),
            turso_pending: Mutex::new("test backend".to_string()),
            trust_bundle_clients: Mutex::new(BTreeMap::new()),
            coord_sweep_running: Mutex::new(false),
            reprioritize_retry: Mutex::new((0, 0)),
            live_overlay: Mutex::new(crate::live_overlay::LiveOverlay::new()),
        }
    }

    fn claim_test_agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into()
    }

    // tcp_http::serve and the reused Hrana double have no shutdown seam, so
    // their loopback listeners/threads remain until test-process exit. The
    // Hrana double's SQLite file is left in the system temp directory because
    // it cannot be safely removed while its unjoinable server thread runs.
    // Avoid adding production shutdown APIs solely for this fixture.
    fn start_test_broker(
        fixture: &crate::turso_queue::hrana_double::Double,
    ) -> (String, Arc<State>) {
        let state = Arc::new(test_state());
        state
            .turso
            .set(crate::turso_queue::TursoBackend::new(
                fixture.url.clone(),
                "test".to_string(),
                claim_test_agent(),
            ))
            .ok()
            .expect("install disposable backend");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handler_state = Arc::clone(&state);
        std::thread::spawn(move || {
            crate::tcp_http::serve(
                listener,
                |head| {
                    pre_body_refusal(
                        &head.method,
                        &head.target,
                        head.header("X-Agent-Token"),
                        "broker-test-token",
                        head.header("Content-Length").and_then(|v| v.parse().ok()),
                    )
                    .map(|(status, value)| (status, serde_json::to_vec(&value).unwrap()))
                },
                move |req| {
                    let (status, value) = handle_request(&handler_state, "broker-test-token", req);
                    (status, serde_json::to_vec(&value).unwrap())
                },
            );
        });
        (format!("http://{addr}"), state)
    }

    fn concurrent_claim_requests(
        endpoint: &str,
        count: usize,
        token: &'static str,
    ) -> Vec<(String, u16, Value)> {
        let start = Arc::new(std::sync::Barrier::new(count));
        let threads: Vec<_> = (0..count)
            .map(|i| {
                let endpoint = endpoint.to_string();
                let start = Arc::clone(&start);
                std::thread::spawn(move || {
                    let agent = claim_test_agent();
                    let worker = format!("worker-{i}");
                    start.wait();
                    let response = agent
                        .post(&format!("{endpoint}/claim"))
                        .header("X-Agent-Token", token)
                        .send_json(json!({
                            "worker": worker.clone(),
                            "queue": "repo",
                            "lease_seconds": 3600,
                        }))
                        .expect("claim HTTP response");
                    let status = response.status().as_u16();
                    let body = response.into_body().read_json::<Value>().unwrap();
                    (worker, status, body)
                })
            })
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().expect("claim request thread"))
            .collect()
    }

    fn assert_durable_claim(
        fixture: &crate::turso_queue::hrana_double::Double,
        id: i64,
        worker: &str,
        response_lease_until: &str,
    ) {
        let conn = crate::turso_queue::hrana_double::direct(fixture);
        let (status, holder, task_lease): (String, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT status, worker_id, lease_until FROM tasks WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("durable task row");
        assert_eq!(status, "claimed");
        assert_eq!(holder.as_deref(), Some(worker));
        assert_eq!(task_lease.as_deref(), Some(response_lease_until));

        let (lease_task_id, lease_worker, lease_until): (i64, String, String) = conn
            .query_row(
                "SELECT task_id, worker_id, lease_until FROM leases WHERE task_id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("durable lease row");
        assert_eq!(lease_task_id, id);
        assert_eq!(lease_worker, worker);
        assert_eq!(lease_until, response_lease_until);

        let (event_count, event_worker): (i64, Option<String>) = conn
            .query_row(
                "SELECT COUNT(*), MIN(worker_id) FROM events \
                 WHERE task_id = ?1 AND kind = 'claimed'",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("claimed-event row");
        assert_eq!(event_count, 1, "one durable claimed event");
        assert_eq!(event_worker.as_deref(), Some(worker));
    }

    #[test]
    fn concurrent_http_claims_have_exactly_one_durable_winner_13602() {
        // Oracle (#13602): count response task envelopes, not HTTP success
        // statuses or affected-row counts. Concurrent requests must claim
        // each eligible task at most once, and the committed lease and event
        // must agree with grants returned over the actual broker socket. The
        // Hrana test double serializes transport requests; this is a
        // correctness oracle, not a throughput measurement.
        let fixture = crate::turso_queue::hrana_double::start(
            "broker-13602-single",
            crate::turso_queue::hrana_double::Fault::None,
        );
        let id = crate::turso_queue::hrana_double::seed_claimable(
            &fixture,
            "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:13602001",
        );
        let (base, _state) = start_test_broker(&fixture);
        let responses = concurrent_claim_requests(&base, 8, "broker-test-token");
        let mut grants = Vec::new();
        let mut no_task_count = 0;
        for (caller, status, body) in &responses {
            assert_eq!(*status, 200, "claim response: {body}");
            assert_eq!(body["ok"], true, "claim envelope: {body}");
            assert!(body.get("row").is_some(), "claim row envelope: {body}");
            if body["row"].is_null() {
                no_task_count += 1;
                continue;
            }
            assert_eq!(
                body["row"]["worker_id"],
                caller.as_str(),
                "grant holder matches caller"
            );
            let lease_until = body["row"]["lease_until"]
                .as_str()
                .expect("grant includes lease expiry")
                .to_string();
            grants.push((
                caller.clone(),
                body["row"]["id"].as_i64().expect("grant id"),
                lease_until,
            ));
        }
        assert_eq!(grants.len(), 1, "one task produces exactly one grant");
        assert_eq!(grants[0].1, id);
        assert_eq!(no_task_count, 7, "seven explicit no-task envelopes");
        assert_durable_claim(&fixture, id, &grants[0].0, &grants[0].2);
    }

    #[test]
    fn concurrent_http_claims_grant_eight_distinct_durable_tasks_13602() {
        // Oracle: with eight eligible tasks, each response grants one
        // different task and every returned row has a committed lease/event.
        let fixture = crate::turso_queue::hrana_double::start(
            "broker-13602-eight",
            crate::turso_queue::hrana_double::Fault::None,
        );
        let ids: Vec<_> = (1..=8)
            .map(|suffix| {
                crate::turso_queue::hrana_double::seed_claimable(
                    &fixture,
                    &format!("repo-health:v1:fix:developing-today/code:issue:7709:dispatch:13602{suffix:03}"),
                )
            })
            .collect();
        let (base, _state) = start_test_broker(&fixture);
        let responses = concurrent_claim_requests(&base, 8, "broker-test-token");
        let grants: Vec<_> = responses
            .iter()
            .map(|(caller, status, body)| {
                assert_eq!(*status, 200, "claim response: {body}");
                assert_eq!(body["ok"], true, "claim envelope: {body}");
                assert_eq!(
                    body["row"]["worker_id"],
                    caller.as_str(),
                    "grant holder matches caller"
                );
                let id = body["row"]["id"].as_i64().expect("one granted row");
                let lease_until = body["row"]["lease_until"]
                    .as_str()
                    .expect("grant includes lease expiry")
                    .to_string();
                (caller.clone(), id, lease_until)
            })
            .collect();
        let distinct: std::collections::BTreeSet<_> = grants.iter().map(|grant| grant.1).collect();
        assert_eq!(grants.len(), 8, "eight response-level grants");
        assert_eq!(distinct.len(), 8, "no task is granted twice");
        assert_eq!(distinct, ids.iter().copied().collect());
        for (caller, id, lease_until) in grants {
            assert_durable_claim(&fixture, id, &caller, &lease_until);
        }
    }

    #[test]
    fn unauthorized_http_claim_does_not_mutate_queue_13602() {
        // Oracle: actual TCP admission rejects an unauthorized claim with
        // HTTP 401 before any queue state or event is written.
        let fixture = crate::turso_queue::hrana_double::start(
            "broker-13602-unauthorized",
            crate::turso_queue::hrana_double::Fault::None,
        );
        let id = crate::turso_queue::hrana_double::seed_claimable(
            &fixture,
            "repo-health:v1:fix:developing-today/code:issue:7709:dispatch:13602099",
        );
        let (base, _state) = start_test_broker(&fixture);
        let before = crate::turso_queue::hrana_double::direct(&fixture);
        let before: (String, i64) = before
            .query_row(
                "SELECT status, (SELECT COUNT(*) FROM events WHERE task_id = tasks.id) FROM tasks WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let agent = claim_test_agent();
        let response = agent
            .post(&format!("{base}/claim"))
            .header("X-Agent-Token", "wrong-token")
            .send_json(json!({"worker": "unauthorized", "queue": "repo", "lease_seconds": 3600}))
            .expect("unauthorized HTTP response");
        assert_eq!(response.status().as_u16(), 401);
        let after = crate::turso_queue::hrana_double::direct(&fixture);
        let after: (String, i64) = after
            .query_row(
                "SELECT status, (SELECT COUNT(*) FROM events WHERE task_id = tasks.id) FROM tasks WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(after, before, "unauthorized request leaves DB unchanged");
    }

    #[test]
    fn bt6_pairing_log_correlates_certificate_and_token_without_logging_tokens() {
        // Oracle: TLS pairing telemetry contains stable SHA-256 identities
        // for both the verified certificate and presented token, never the
        // raw token; plaintext and UDS do not claim a certificate identity.
        let token = "service-token-never-log";
        let fingerprint = [0x5au8; 32];
        let request = crate::uds_http::HttpRequest {
            method: "POST".into(),
            target: "/test".into(),
            headers: vec![("X-Agent-Token".into(), token.into())],
            body: vec![],
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::TcpTls,
                peer_ip: Some("127.0.0.1".parse().unwrap()),
                client_cert_fingerprint: Some(fingerprint),
            },
        };
        let line = phase2_pairing_log_line(&request, true, "passed").unwrap();
        assert!(line.contains(&hex_identity(&fingerprint)));
        assert!(line.contains(&sha256_identity(token.as_bytes())));
        assert!(line.contains("precheck=passed"));
        assert!(!line.contains(token));
        eprintln!("BT6_SYNTHETIC_EVIDENCE broker=queue-broker-pairing-logger {line}");
        assert_eq!(phase2_pairing_log_line(&request, false, "passed"), None);

        let health = crate::uds_http::HttpRequest {
            method: "GET".into(),
            target: "/healthz".into(),
            headers: request.headers.clone(),
            body: request.body.clone(),
            transport: request.transport,
        };
        assert_eq!(phase2_pairing_log_line(&health, true, "passed"), None);

        let plaintext = crate::uds_http::HttpRequest {
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::TcpPlain,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
            ..request
        };
        assert_eq!(phase2_pairing_log_line(&plaintext, true, "passed"), None);
    }

    // Oracle (#14716 acceptance, criterion 1): the overlay is
    // exposed through the broker wire surface — a report recorded
    // over /overlay-report is what /overlay serves to selection,
    // and a stale report ages out of the wire view too.
    #[test]
    fn overlay_routes_round_trip_a_report_into_the_selection_view() {
        let st = test_state();
        let resp = dispatch(&st, "/overlay", &json!({"host": "amd-6"}));
        assert_eq!(resp["ok"], json!(true));
        assert_eq!(
            resp["offers"],
            json!([]),
            "unknown host: empty, not an error"
        );

        let resp = dispatch(
            &st,
            "/overlay-report",
            &json!({"host": "amd-6", "offer": "ssh", "load": 0.25, "healthy": true}),
        );
        assert_eq!(resp["ok"], json!(true), "{resp}");

        let resp = dispatch(&st, "/overlay", &json!({"host": "amd-6"}));
        assert_eq!(resp["ok"], json!(true));
        let offers = resp["offers"].as_array().expect("offers list");
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0]["offer"], "ssh");
        assert_eq!(offers[0]["load"], json!(0.25));
        assert_eq!(offers[0]["healthy"], json!(true));

        // A report stamped beyond the TTL never appears.
        let resp = dispatch(
            &st,
            "/overlay-report",
            &json!({
                "host": "amd-6",
                "offer": "commander-door",
                "seen_at": now_unix_seconds()
                    - crate::live_overlay::LIVE_OVERLAY_TTL_SECONDS
                    - 1,
            }),
        );
        assert_eq!(resp["ok"], json!(true), "{resp}");
        let resp = dispatch(&st, "/overlay", &json!({"host": "amd-6"}));
        let offers = resp["offers"].as_array().expect("offers list");
        assert_eq!(offers.len(), 1, "stale report aged out: {offers:?}");
        assert_eq!(offers[0]["offer"], "ssh");
    }

    // Oracle: the overlay is keyed by registry id; a missing host
    // or a malformed report is a validation refusal (exit 2),
    // never a silent write under a wrong key.
    #[test]
    fn overlay_routes_require_a_host_and_a_valid_report() {
        let st = test_state();
        for (path, req) in [
            ("/overlay", json!({})),
            ("/overlay", json!({"host": ""})),
            ("/overlay-report", json!({"offer": "ssh"})),
            ("/overlay-report", json!({"host": "amd-6"})),
            (
                "/overlay-report",
                json!({"host": "amd-6", "offer": "ssh", "load": "high"}),
            ),
        ] {
            let resp = dispatch(&st, path, &req);
            assert_eq!(resp["ok"], json!(false), "{path} {req}: {resp}");
            assert_eq!(resp["exit"], json!(2), "{path} {req}: {resp}");
        }
    }

    #[test]
    fn health_serializes_stale_client_version_and_age() {
        // Oracle: an old client's presented version remains visible with
        // last-seen and age data, so a rollover operator can identify it.
        let client_ip = "100.64.0.12".parse::<IpAddr>().unwrap();
        let reports = BTreeMap::from([
            (
                (client_ip, Some(7)),
                TrustBundleClientReport {
                    last_seen_unix: 100,
                },
            ),
            (
                (client_ip, Some(8)),
                TrustBundleClientReport {
                    last_seen_unix: 9_000,
                },
            ),
        ]);

        assert_eq!(
            trust_bundle_health_payload(&reports, 10_000),
            json!({
                "service": "queue-broker",
                "trust_bundle_clients": [
                    {
                        "client_ip": "100.64.0.12",
                        "trust_bundle_version": 7,
                        "version_status": "presented",
                        "last_seen_unix": 100,
                        "age_seconds": 9_900
                    },
                    {
                        "client_ip": "100.64.0.12",
                        "trust_bundle_version": 8,
                        "version_status": "presented",
                        "last_seen_unix": 9_000,
                        "age_seconds": 1_000
                    }
                ]
            })
        );
    }

    proptest! {
        #[test]
        fn trust_version_observation_requires_tls_auth_and_peer(
            kind in 0u8..3,
            authenticated in any::<bool>(),
            has_peer in any::<bool>(),
            has_header in any::<bool>(),
            version in any::<u32>(),
            malformed in any::<bool>(),
            duplicate in any::<bool>(),
        ) {
            // Oracle: only an authenticated TLS request with a server-
            // observed peer can create an observation. One positive,
            // unambiguous header records a presented version; every other
            // such request is visible as unverified.
            let kind = match kind {
                0 => crate::uds_http::RequestTransportKind::Uds,
                1 => crate::uds_http::RequestTransportKind::TcpPlain,
                _ => crate::uds_http::RequestTransportKind::TcpTls,
            };
            let client_ip = "100.64.0.12".parse::<IpAddr>().unwrap();
            let transport = crate::uds_http::RequestTransport {
                kind,
                peer_ip: has_peer.then_some(client_ip),
                client_cert_fingerprint: None,
            };
            let mut headers = has_header
                .then(|| {
                    (
                        TRUST_BUNDLE_VERSION_HEADER.to_string(),
                        if malformed {
                            "not-a-version".to_string()
                        } else {
                            version.to_string()
                        },
                    )
                })
                .into_iter()
                .collect::<Vec<_>>();
            if duplicate && has_header {
                headers.push((
                    TRUST_BUNDLE_VERSION_HEADER.to_string(),
                    version.to_string(),
                ));
            }
            let mut reports = BTreeMap::new();

            let recorded = record_trust_bundle_client(
                &mut reports,
                transport,
                &headers,
                authenticated,
                1234,
            );
            let expected_observation = kind == crate::uds_http::RequestTransportKind::TcpTls
                && authenticated
                && has_peer;
            prop_assert_eq!(recorded, expected_observation);
            prop_assert_eq!(reports.len(), usize::from(expected_observation));
            if expected_observation {
                let expected_version = if has_header && !duplicate && !malformed && version > 0 {
                    Some(version)
                } else {
                    None
                };
                let report = reports.get(&(client_ip, expected_version)).unwrap();
                prop_assert_eq!(report.last_seen_unix, 1234);
            }
        }
    }

    #[test]
    fn handler_records_only_authorized_tls_version_and_health_returns_it() {
        // Oracle: the direct-TCP TLS+token request updates health; a wrong
        // token, plaintext header spoof, and UDS header do not create a
        // version report; a later TLS request without a version is retained
        // separately as an unverified observation.
        let state = test_state();
        let client_ip = "100.64.0.12".parse::<IpAddr>().unwrap();
        let request = |kind, token: &str, version: Option<&str>| {
            let mut headers = vec![("X-Agent-Token".to_string(), token.to_string())];
            if let Some(version) = version {
                headers.push((TRUST_BUNDLE_VERSION_HEADER.to_string(), version.to_string()));
            }
            crate::uds_http::HttpRequest {
                method: "POST".to_string(),
                target: "/validate".to_string(),
                headers,
                body: br#"{"packet":{}}"#.to_vec(),
                transport: crate::uds_http::RequestTransport {
                    kind,
                    peer_ip: Some(client_ip),
                    client_cert_fingerprint: None,
                },
            }
        };

        let tls = request(
            crate::uds_http::RequestTransportKind::TcpTls,
            "token",
            Some("17"),
        );
        assert_eq!(handle_request(&state, "token", &tls).0, 200);
        let report = queue_broker_health(&state)["trust_bundle_clients"][0].clone();
        assert_eq!(report["client_ip"], "100.64.0.12");
        assert_eq!(report["trust_bundle_version"], 17);

        let bad_token = request(
            crate::uds_http::RequestTransportKind::TcpTls,
            "wrong",
            Some("99"),
        );
        assert_eq!(handle_request(&state, "token", &bad_token).0, 401);
        let plain = request(
            crate::uds_http::RequestTransportKind::TcpPlain,
            "token",
            Some("99"),
        );
        assert_eq!(handle_request(&state, "token", &plain).0, 200);
        let uds = request(
            crate::uds_http::RequestTransportKind::Uds,
            "token",
            Some("99"),
        );
        assert_eq!(handle_request(&state, "token", &uds).0, 200);
        let break_glass = request(crate::uds_http::RequestTransportKind::TcpTls, "token", None);
        assert_eq!(handle_request(&state, "token", &break_glass).0, 200);

        let clients = &queue_broker_health(&state)["trust_bundle_clients"];
        assert_eq!(clients.as_array().unwrap().len(), 2);
        let clients = clients.as_array().unwrap();
        assert!(clients.iter().any(|client| {
            client["trust_bundle_version"] == 17 && client["version_status"] == "presented"
        }));
        assert!(clients.iter().any(|client| {
            client["trust_bundle_version"].is_null() && client["version_status"] == "unverified"
        }));

        let mut authenticated_health =
            request(crate::uds_http::RequestTransportKind::TcpTls, "token", None);
        authenticated_health.target = "/healthz".to_string();
        let (status, health) = handle_request(&state, "token", &authenticated_health);
        assert_eq!(status, 200);
        assert_eq!(health, ok(queue_broker_health(&state)));
    }

    #[test]
    fn unauthenticated_get_healthz_only_reports_liveness() {
        // Oracle: a public liveness probe never exposes peer IPs, versions,
        // or last-seen timestamps from the authenticated rollout inventory.
        let state = test_state();
        let client_ip = "100.64.0.12".parse::<IpAddr>().unwrap();
        state.trust_bundle_clients.lock().unwrap().insert(
            (client_ip, Some(17)),
            TrustBundleClientReport {
                last_seen_unix: 1234,
            },
        );
        let request = crate::uds_http::HttpRequest {
            method: "GET".to_string(),
            target: "/healthz".to_string(),
            headers: Vec::new(),
            body: Vec::new(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::TcpPlain,
                peer_ip: Some(client_ip),
                client_cert_fingerprint: None,
            },
        };

        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body, ok(json!({"service": "queue-broker"})));
        assert!(body.get("trust_bundle_clients").is_none());
    }

    #[test]
    fn door_health_uses_authenticated_hosted_queue_contract() {
        // Oracle: the hosted queue door contract is POST
        // /v1/queue/health with a Bearer service token and the original
        // JSON request; its broker-envelope response is returned intact.
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            let body_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0, "client closed before sending the request");
                request.extend_from_slice(&buffer[..count]);
                if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..header_end]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    let end = header_end + 4 + content_length;
                    if request.len() >= end {
                        break end;
                    }
                }
            };
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 21\r\nconnection: close\r\n\r\n{\"ok\":true,\"rows\":[]}",
                )
                .unwrap();
            String::from_utf8(request[..body_end].to_vec()).unwrap()
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let door = HostedQueueDoor {
            base_url: format!("http://{address}"),
            token: "service-token".into(),
            agent,
        };

        let response = door
            .health(&json!({"queue": "repo-health-code-pilot"}))
            .unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/queue/health HTTP/1.1\r\n"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer service-token\r\n")
        );
        assert!(
            request.contains("repo-health-code-pilot"),
            "hosted request includes the requested queue: {request:?}"
        );
        assert_eq!(response, json!({"ok": true, "rows": []}));
    }

    #[test]
    fn door_list_forwards_authenticated_hosted_queue_contract() {
        // Oracle (#14987 CF-2b shadow read): the broker forwards a
        // read-only list probe as POST /v1/queue/list with a Bearer
        // service token and the original JSON request; the door's
        // broker-envelope response is returned intact so a shadow
        // comparison can diff it against the Turso plane.
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            let body_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0, "client closed before sending the request");
                request.extend_from_slice(&buffer[..count]);
                if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..header_end]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    let end = header_end + 4 + content_length;
                    if request.len() >= end {
                        break end;
                    }
                }
            };
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 21\r\nconnection: close\r\n\r\n{\"ok\":true,\"rows\":[]}",
                )
                .unwrap();
            String::from_utf8(request[..body_end].to_vec()).unwrap()
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let door = HostedQueueDoor {
            base_url: format!("http://{address}"),
            token: "service-token".into(),
            agent,
        };

        let response = door
            .forward("list", &json!({"queue": "repo-health-code-pilot"}))
            .unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/queue/list HTTP/1.1\r\n"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer service-token\r\n")
        );
        assert!(
            request.contains("repo-health-code-pilot"),
            "hosted request includes the requested queue: {request:?}"
        );
        assert_eq!(response, json!({"ok": true, "rows": []}));
    }

    #[test]
    fn shadow_diff_reports_id_set_divergence() {
        // Oracle (#14987 CF-2b shadow window): identical id sets
        // certify no divergence; an id on exactly one side is
        // reported on that side; a truncated window or an unkeyed
        // row withholds the completeness certificate.
        let local =
            json!({"ok": true, "rows": [{"id": 1}, {"id": 2}], "total": 2, "truncated": false});
        let door =
            json!({"ok": true, "rows": [{"id": 2}, {"id": 3}], "total": 2, "truncated": false});
        let diff = shadow_diff(&local, &door).unwrap();
        assert_eq!(diff["divergent"], json!(true));
        assert_eq!(diff["complete"], json!(true));
        assert_eq!(diff["turso_rows"], json!(2));
        assert_eq!(diff["door_rows"], json!(2));
        assert_eq!(diff["only_in_turso"], json!([1]));
        assert_eq!(diff["only_in_door"], json!([3]));

        let same =
            json!({"ok": true, "rows": [{"id": 1}, {"id": 2}], "total": 2, "truncated": false});
        let diff = shadow_diff(&same, &same).unwrap();
        assert_eq!(diff["divergent"], json!(false));
        assert_eq!(diff["complete"], json!(true));

        let truncated = json!({"ok": true, "rows": [{"id": 1}], "total": 2, "truncated": true});
        let diff = shadow_diff(&same, &truncated).unwrap();
        assert_eq!(diff["divergent"], json!(true));
        assert_eq!(diff["complete"], json!(false));

        let unkeyed = json!({"ok": true, "rows": [{"id": 1}, {"title": "no id"}], "total": 2, "truncated": false});
        let diff = shadow_diff(&unkeyed, &unkeyed).unwrap();
        assert_eq!(diff["divergent"], json!(true));
        assert_eq!(diff["complete"], json!(false));
        assert_eq!(diff["unkeyed_turso_rows"], json!(1));

        assert!(shadow_diff(&json!({"ok": true}), &same).is_err());
        assert!(shadow_diff(&same, &json!({"ok": true})).is_err());
    }

    #[test]
    fn shadow_diff_reports_row_content_drift() {
        // Oracle (#14987 CF-2b shadow window, content layer): the
        // id-set comparison alone certifies membership, not parity —
        // two planes can carry the same ids while a shared row's
        // content has drifted (the CF-2 evidence baseline was rows
        // agreeing, not just ids present). A shared row whose stable
        // base-projection fields differ is reported as drift, with
        // the per-field counts the cutover evidence needs.
        let local = json!({"ok": true, "rows": [
            {"id": 1, "queue": "q", "title": "a", "priority": "high", "status": "queued",
             "dedupe_key": "k1", "created_at": "2026-11-25T00:00:00Z", "not_before": null,
             "platform": "fleet"},
            {"id": 2, "queue": "q", "title": "b", "priority": "normal", "status": "done",
             "dedupe_key": "k2", "created_at": "2026-11-25T00:00:00Z", "not_before": null,
             "platform": "fleet"}
        ], "total": 2, "truncated": false});
        let door = json!({"ok": true, "rows": [
            {"id": 1, "queue": "q", "title": "a", "priority": "high", "status": "claimed",
             "dedupe_key": "k1", "created_at": "2026-11-25T00:00:00Z", "not_before": null,
             "platform": "fleet"},
            {"id": 2, "queue": "q", "title": "b", "priority": "normal", "status": "done",
             "dedupe_key": "k2", "created_at": "2026-11-25T00:00:00Z", "not_before": null,
             "platform": "fleet"}
        ], "total": 2, "truncated": false});
        let diff = shadow_diff(&local, &door).unwrap();
        assert_eq!(diff["divergent"], json!(true));
        assert_eq!(diff["complete"], json!(true));
        assert_eq!(diff["only_in_turso"], json!([]));
        assert_eq!(diff["only_in_door"], json!([]));
        assert_eq!(diff["drifted_rows"], json!(1));
        assert_eq!(diff["drifted"], json!([1]));
        assert_eq!(diff["drift_fields"], json!({"status": 1}));

        // Identical content on both planes: no drift, no divergence.
        let diff = shadow_diff(&local, &local).unwrap();
        assert_eq!(diff["divergent"], json!(false));
        assert_eq!(diff["drifted_rows"], json!(0));
        assert_eq!(diff["drifted"], json!([]));
        assert_eq!(diff["drift_fields"], json!({}));

        // A field present on only one side is a projection gap, not
        // row drift: the comparison covers the fields both rows
        // carry. Volatile rich fields (lease_until) move under live
        // traffic by design and are never compared.
        let sparse = json!({"ok": true, "rows": [
            {"id": 1, "status": "queued", "lease_until": "2026-11-29T00:00:00Z"},
            {"id": 2, "status": "done", "lease_until": "2026-11-29T00:00:00Z"}
        ], "total": 2, "truncated": false});
        let diff = shadow_diff(&sparse, &local).unwrap();
        assert_eq!(diff["drifted_rows"], json!(0));
        assert_eq!(diff["divergent"], json!(false));
    }

    #[test]
    fn door_shadow_without_door_is_config_error() {
        // Oracle: POST /door-shadow without QUEUE_BROKER_DOOR_URL
        // configured answers exit 3, mirroring /door-health and
        // /door-list.
        let state = test_state();
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: "/door-shadow".to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"queue":"q"}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };
        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["exit"], json!(3));
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .contains("not configured")
        );
    }

    #[test]
    fn door_shadow_without_backend_is_not_ready() {
        // Oracle: POST /door-shadow with the door configured but
        // the Turso backend still resolving answers exit 3 without
        // touching the network — the backend check runs before any
        // door call.
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let mut state = test_state();
        state.hosted_door = Some(HostedQueueDoor {
            base_url: "https://door.invalid".into(),
            token: "service-token".into(),
            agent,
        });
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: "/door-shadow".to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"queue":"q"}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };
        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["exit"], json!(3));
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .contains("backend not ready")
        );
    }

    #[test]
    fn door_list_without_door_is_config_error() {
        // Oracle: POST /door-list without QUEUE_BROKER_DOOR_URL
        // configured answers exit 3, mirroring /door-health.
        let state = test_state();
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: "/door-list".to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"queue":"q"}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };
        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["exit"], json!(3));
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .contains("not configured")
        );
    }

    #[test]
    fn door_timeline_forwards_authenticated_hosted_queue_contract() {
        // Oracle (#14942 CF-2 shadow read): the broker forwards a
        // read-only timeline probe as POST /v1/queue/timeline with a
        // Bearer service token and the original JSON request; the
        // door's broker-envelope response is returned intact so a
        // shadow comparison can diff one task's event history
        // against the Turso plane.
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            let body_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0, "client closed before sending the request");
                request.extend_from_slice(&buffer[..count]);
                if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..header_end]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    let end = header_end + 4 + content_length;
                    if request.len() >= end {
                        break end;
                    }
                }
            };
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 23\r\nconnection: close\r\n\r\n{\"ok\":true,\"events\":[]}",
                )
                .unwrap();
            String::from_utf8(request[..body_end].to_vec()).unwrap()
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let door = HostedQueueDoor {
            base_url: format!("http://{address}"),
            token: "service-token".into(),
            agent,
        };

        let response = door
            .forward("timeline", &json!({"task_id": 23710}))
            .unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/queue/timeline HTTP/1.1\r\n"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer service-token\r\n")
        );
        assert!(
            request.contains("23710"),
            "hosted request includes the requested task: {request:?}"
        );
        assert_eq!(response, json!({"ok": true, "events": []}));
    }

    #[test]
    fn door_timeline_without_door_is_config_error() {
        // Oracle: POST /door-timeline without QUEUE_BROKER_DOOR_URL
        // configured answers exit 3, mirroring /door-health and
        // /door-list.
        let state = test_state();
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: "/door-timeline".to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"task_id":23710}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };
        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["exit"], json!(3));
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .contains("not configured")
        );
    }

    #[test]
    fn door_show_forwards_authenticated_hosted_queue_contract() {
        // Oracle (#14942 CF-2b shadow read): the broker forwards a
        // read-only show probe as POST /v1/queue/show with a Bearer
        // service token and the original JSON request; the door's
        // broker-envelope response is returned intact so a shadow
        // comparison can diff one task row against the Turso plane.
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            let body_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0, "client closed before sending the request");
                request.extend_from_slice(&buffer[..count]);
                if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..header_end]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    let end = header_end + 4 + content_length;
                    if request.len() >= end {
                        break end;
                    }
                }
            };
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 23\r\nconnection: close\r\n\r\n{\"ok\":true,\"task\":null}",
                )
                .unwrap();
            String::from_utf8(request[..body_end].to_vec()).unwrap()
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let door = HostedQueueDoor {
            base_url: format!("http://{address}"),
            token: "service-token".into(),
            agent,
        };

        let response = door.forward("show", &json!({"task_id": 23710})).unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/queue/show HTTP/1.1\r\n"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer service-token\r\n")
        );
        assert!(
            request.contains("23710"),
            "hosted request includes the requested task id: {request:?}"
        );
        assert_eq!(response, json!({"ok": true, "task": null}));
    }

    #[test]
    fn door_show_without_door_is_config_error() {
        // Oracle: POST /door-show without QUEUE_BROKER_DOOR_URL
        // configured answers exit 3, mirroring /door-health and
        // /door-list.
        let state = test_state();
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: "/door-show".to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"task_id":23710}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };
        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["exit"], json!(3));
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .contains("not configured")
        );
    }

    #[test]
    fn door_claim_forwards_authenticated_hosted_queue_contract() {
        // Oracle: probes and opted-in live traffic carry the same claim.
        check_door_claim(false, "/door-claim", "200 OK");
        check_door_claim(true, "/claim", "200 OK");
        check_door_claim(true, "/claim", "503 Service Unavailable");
    }

    #[test]
    fn live_door_requires_matching_plane_and_only_forwards_shared_verbs() {
        // Oracle: startup rejects split planes and anonymous agent routes stay local.
        let door = Some("https://fleet-hosted.developing-today.workers.dev");
        let gateway = crate::turso_queue::DEFAULT_TURSO_URL;
        assert_eq!(live_door_config("", door, gateway), Ok(false));
        assert_eq!(live_door_config("0", None, gateway), Ok(false));
        assert_eq!(live_door_config("1", door, gateway), Ok(true));
        assert!(live_door_config("1", None, gateway).is_err());
        assert!(live_door_config("1", door, "https://legacy.invalid").is_err());
        assert!(live_door_config("yes", door, gateway).is_err());
        for path in ACTIONS_EXEC_AGENT_PATHS {
            assert_eq!(live_door_verb(path), None);
        }
        for path in [
            "/overlay",
            "/healthz",
            "/door-shadow",
            "//claim",
            "/unknown",
        ] {
            assert_eq!(live_door_verb(path), None);
        }
        let mut state = test_state();
        assert_eq!(queue_broker_health(&state)["door_live"], false);
        state.door_live = true;
        assert_eq!(dispatch(&state, "/healthz", &json!({}))["door_live"], true);
        let refused = dispatch(&state, "/claim", &json!({}));
        assert_eq!(refused["error"], "live queue door is not configured");
    }

    fn check_door_claim(live: bool, target: &str, http: &'static str) {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            let body_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0, "client closed before sending the request");
                request.extend_from_slice(&buffer[..count]);
                if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..header_end]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    let end = header_end + 4 + content_length;
                    if request.len() >= end {
                        break end;
                    }
                }
            };
            let body = r#"{"ok":true,"claimed":{"id":23710}}"#;
            write!(
                stream,
                "HTTP/1.1 {http}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            String::from_utf8(request[..body_end].to_vec()).unwrap()
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let mut state = test_state();
        state.door_live = live;
        state.hosted_door = Some(HostedQueueDoor {
            base_url: format!("http://{address}"),
            token: "service-token".into(),
            agent,
        });
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: target.to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"worker":"worker-1","lane":"oc-code-02","repo":"code"}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };

        let (status, response) = handle_request(&state, "token", &request);
        let forwarded = server.join().unwrap();
        assert_eq!(status, 200);
        assert!(forwarded.starts_with("POST /v1/queue/claim HTTP/1.1\r\n"));
        assert!(
            forwarded
                .to_ascii_lowercase()
                .contains("authorization: bearer service-token\r\n")
        );
        assert!(
            forwarded.contains("worker-1"),
            "caller payload forwarded: {forwarded:?}"
        );
        assert!(
            forwarded.contains("oc-code-02"),
            "lane forwarded: {forwarded:?}"
        );
        if http == "200 OK" {
            assert_eq!(response, json!({"ok": true, "claimed": {"id": 23710}}));
        } else {
            // A failed claim must surface the upstream failure, never fall
            // through to the local backend (which would say "not ready").
            assert_eq!(response["exit"], 3);
            assert!(response["error"].as_str().unwrap().contains("HTTP 503"));
        }
    }

    #[test]
    fn door_claim_without_door_is_config_error() {
        // Oracle: an explicit /door-claim probe without hosted-door
        // configuration fails closed with the same exit-3 contract as
        // the other door probes.
        let state = test_state();
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: "/door-claim".to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"worker":"worker-1","lane":"oc-code-02"}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };
        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["exit"], json!(3));
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .contains("not configured")
        );
    }

    #[test]
    fn door_enqueue_forwards_authenticated_hosted_queue_contract() {
        // Oracle (#14987 CF-2b first write probe): the broker forwards an
        // enqueue probe as POST /v1/queue/enqueue with a Bearer service
        // token and the original JSON request; the door's
        // broker-envelope response is returned intact. Live /enqueue
        // traffic still uses Turso — only explicit /door-enqueue calls
        // reach the door.
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 1024];
            let body_end = loop {
                let count = stream.read(&mut buffer).unwrap();
                assert_ne!(count, 0, "client closed before sending the request");
                request.extend_from_slice(&buffer[..count]);
                if let Some(header_end) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..header_end]);
                    let content_length = headers
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("content-length")
                                .then(|| value.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    let end = header_end + 4 + content_length;
                    if request.len() >= end {
                        break end;
                    }
                }
            };
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 26\r\nconnection: close\r\n\r\n{\"ok\":true,\"row\":{\"id\":1}}",
                )
                .unwrap();
            String::from_utf8(request[..body_end].to_vec()).unwrap()
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let door = HostedQueueDoor {
            base_url: format!("http://{address}"),
            token: "service-token".into(),
            agent,
        };

        let response = door
            .forward("enqueue", &json!({"queue": "repo-health-code-pilot"}))
            .unwrap();
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /v1/queue/enqueue HTTP/1.1\r\n"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer service-token\r\n")
        );
        assert!(
            request.contains("repo-health-code-pilot"),
            "hosted request includes the requested queue: {request:?}"
        );
        assert_eq!(response, json!({"ok": true, "row": {"id": 1}}));
    }

    #[test]
    fn door_enqueue_without_door_is_config_error() {
        // Oracle: POST /door-enqueue without QUEUE_BROKER_DOOR_URL
        // configured answers exit 3, mirroring /door-health and
        // /door-list.
        let state = test_state();
        let request = crate::uds_http::HttpRequest {
            method: "POST".to_string(),
            target: "/door-enqueue".to_string(),
            headers: vec![("X-Agent-Token".to_string(), "token".to_string())],
            body: br#"{"queue":"q"}"#.to_vec(),
            transport: crate::uds_http::RequestTransport {
                kind: crate::uds_http::RequestTransportKind::Uds,
                peer_ip: None,
                client_cert_fingerprint: None,
            },
        };
        let (status, body) = handle_request(&state, "token", &request);
        assert_eq!(status, 200);
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["exit"], json!(3));
        assert!(
            body["error"]
                .as_str()
                .unwrap_or("")
                .contains("not configured")
        );
    }

    #[test]
    fn landing_from_json_10626() {
        use crate::turso_queue::{Landing, LinkKind};
        let closed = json!({"state": "closed", "closed_at": "2026-10-25T00:00:00Z", "state_reason": "completed"});
        assert_eq!(
            landing_from_json(LinkKind::Issue, &closed),
            Landing::Landed {
                state: "closed (completed)".into(),
                at: "2026-10-25T00:00:00Z".into()
            }
        );
        assert_eq!(
            landing_from_json(LinkKind::Issue, &json!({"state": "open"})),
            Landing::Open
        );
        assert!(matches!(
            landing_from_json(LinkKind::Issue, &json!({"state": "closed"})),
            Landing::Unknown(_)
        ));
        assert!(matches!(
            landing_from_json(LinkKind::Issue, &json!({})),
            Landing::Unknown(_)
        ));
        let merged = json!({"state": "closed", "merged_at": "2026-11-01T00:00:00Z"});
        assert_eq!(
            landing_from_json(LinkKind::Pr, &merged),
            Landing::Landed {
                state: "merged".into(),
                at: "2026-11-01T00:00:00Z".into()
            }
        );
        // Closed unmerged leaves the work open.
        assert_eq!(
            landing_from_json(LinkKind::Pr, &json!({"state": "closed", "merged_at": null})),
            Landing::Open
        );
        assert_eq!(
            landing_from_json(LinkKind::Pr, &json!({"state": "open"})),
            Landing::Open
        );
    }

    #[test]
    fn park_and_revive_not_before_are_gated_before_the_rpc() {
        // #6426: /park and /revive forwarded a raw not_before to the
        // RPC unchecked. The dispatch gate rejects garbage and
        // far-future values; absent/null and valid values pass, and
        // other verbs are untouched by the gate.
        for path in ["/park", "/revive", "/list"] {
            for bad in [
                json!("banana"),
                json!(""),
                json!(42),
                json!("9999-01-01T00:00:00Z"),
            ] {
                let req = json!({"not_before": bad});
                let err = validate_request_not_before(path, &req)
                    .err()
                    .expect("invalid not_before must be rejected");
                assert!(err.contains("not_before"), "error names the field: {err}");
            }
            assert!(validate_request_not_before(path, &json!({})).is_ok());
            assert!(validate_request_not_before(path, &json!({"not_before": Value::Null})).is_ok());
            assert!(
                validate_request_not_before(path, &json!({"not_before": "2020-01-01T00:00:00Z"}))
                    .is_ok()
            );
        }
        // A verb without a not_before surface is not gated.
        assert!(validate_request_not_before("/claim", &json!({"not_before": "banana"})).is_ok());
    }

    #[test]
    fn pre_body_refusal_decides_from_headers_alone() {
        // #6515 oracle (thread 4492609604): the gate's answer
        // depends only on method/target/token/declared length —
        // never on body bytes — so an unauthorized or oversized
        // request is refused before its body is read.
        let over = crate::uds_http::MAX_BODY_BYTES as u64 + 1;
        // Unauthorized: refused even with an enormous declared body.
        assert_eq!(
            pre_body_refusal("POST", "/claim", None, "tok", Some(over)).map(|r| r.0),
            Some(401)
        );
        assert_eq!(
            pre_body_refusal("POST", "/claim", Some("wrong"), "tok", None).map(|r| r.0),
            Some(401)
        );
        // Authorized but oversized: 413.
        assert_eq!(
            pre_body_refusal("POST", "/claim", Some("tok"), "tok", Some(over)).map(|r| r.0),
            Some(413)
        );
        // Authorized and within cap (or undeclared): proceeds.
        assert_eq!(
            pre_body_refusal("POST", "/claim", Some("tok"), "tok", Some(2)),
            None
        );
        assert_eq!(
            pre_body_refusal("POST", "/claim", Some("tok"), "tok", None),
            None
        );
        // The health probe stays unauthenticated, as in handle_request.
        assert_eq!(pre_body_refusal("GET", "/healthz", None, "tok", None), None);
    }

    #[test]
    fn secrets_url_explicit_wins_and_default_is_a_known_endpoint() {
        // #6218: QUEUE_BROKER_SECRETS_URL beats probe selection in
        // both forms; empty counts as unset; the default is either
        // the probed socket endpoint or the historical TCP one.
        assert_eq!(
            default_secrets_url(Some("http://127.0.0.1:9".to_string())),
            "http://127.0.0.1:9"
        );
        assert_eq!(
            default_secrets_url(Some("unix:///tmp/s.sock".to_string())),
            "unix:///tmp/s.sock"
        );
        let default = default_secrets_url(Some("  ".to_string()));
        assert!(
            default == "http://100.99.113.103:4800" || default.starts_with("unix://"),
            "unexpected default endpoint: {default}"
        );
        let default_none = default_secrets_url(None);
        assert_eq!(default_none, default);
    }

    #[test]
    fn secret_from_response_maps_statuses() {
        // #6218: the shared tail of both DirectSecrets legs.
        let ok = secret_from_response("n", 200, "{\"value\":\"v1\"}").expect("200 resolves");
        assert_eq!(ok.expose(), "v1");
        assert!(matches!(
            secret_from_response("n", 404, ""),
            Err(SecretError::NotFound { .. })
        ));
        assert!(matches!(
            secret_from_response("n", 500, "boom"),
            Err(SecretError::Unavailable { .. })
        ));
        assert!(matches!(
            secret_from_response("n", 200, "{}"),
            Err(SecretError::Unavailable { .. })
        ));
    }

    #[test]
    fn direct_secrets_resolves_over_a_unix_socket() {
        // #6218: the UDS leg speaks the same GET /secret/<name>
        // exchange the TCP leg makes with ureq.
        use std::io::{Read, Write};
        let dir = std::env::temp_dir().join(format!("fleet-queue-uds-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let socket = dir.join("secrets.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("bind socket");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let body = "{\"value\":\"uds-secret\"}";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(resp.as_bytes()).expect("write reply");
        });
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let source = DirectSecrets {
            url: format!("unix://{}", socket.display()),
            token: "test-token".to_string(),
            agent,
        };
        let value = source.resolve("some-name").expect("UDS resolve succeeds");
        assert_eq!(value.expose(), "uds-secret");
        server.join().expect("server thread");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn duration_fields_reject_out_of_range_before_the_rpc() {
        // #6420: a raw caller could send a born-expired lease, a
        // self-lapsing heartbeat extend, or a park delay in the past
        // straight to the RPC. The broker rejects all three with the
        // client's usage error before any RPC is built.
        for bad in [0, -1, 86_401, i64::MAX] {
            let err = lease_seconds(&json!({"lease_seconds": bad}))
                .err()
                .expect("out-of-range lease_seconds must be rejected");
            assert!(
                err.contains("--lease-seconds"),
                "error names the flag: {err}"
            );
            let err = extend_seconds(&json!({"extend_seconds": bad}))
                .err()
                .expect("out-of-range extend_seconds must be rejected");
            assert!(
                err.contains("--extend-seconds"),
                "error names the flag: {err}"
            );
        }
        for bad in [0, -1, 604_801, i64::MAX] {
            let err = delay_seconds(&json!({"delay_seconds": bad}))
                .err()
                .expect("out-of-range delay_seconds must be rejected");
            assert!(
                err.contains("--delay-seconds"),
                "error names the flag: {err}"
            );
        }
        assert_eq!(
            lease_seconds(&json!({"lease_seconds": 2700})),
            Ok(Some(2700))
        );
        assert_eq!(
            extend_seconds(&json!({"extend_seconds": 900})),
            Ok(Some(900))
        );
        assert_eq!(
            delay_seconds(&json!({"delay_seconds": 1200})),
            Ok(Some(1200))
        );
        // Absent fields stay absent (SQL defaults apply, as before).
        assert_eq!(lease_seconds(&json!({})), Ok(None));
        assert_eq!(extend_seconds(&json!({})), Ok(None));
        assert_eq!(delay_seconds(&json!({})), Ok(None));
        // Present but not an i64 (beyond-i64 integer, float, string)
        // is rejected, never silently defaulted (Codex finding on
        // PR #8425): before this guard such a value failed at the
        // SQL integer parameter instead.
        for bad in [json!(9223372036854775808u64), json!(1.5), json!("2700")] {
            let err = lease_seconds(&json!({"lease_seconds": bad}))
                .err()
                .expect("present-but-invalid lease_seconds must be rejected");
            assert!(
                err.contains("--lease-seconds"),
                "error names the flag: {err}"
            );
            let err = extend_seconds(&json!({"extend_seconds": bad}))
                .err()
                .expect("present-but-invalid extend_seconds must be rejected");
            assert!(
                err.contains("--extend-seconds"),
                "error names the flag: {err}"
            );
            let err = delay_seconds(&json!({"delay_seconds": bad}))
                .err()
                .expect("present-but-invalid delay_seconds must be rejected");
            assert!(
                err.contains("--delay-seconds"),
                "error names the flag: {err}"
            );
        }
        // The dispatch-level guard fires per path before the Turso
        // dispatch (Codex finding on PR #8425), and leaves
        // unrelated paths alone.
        assert!(validate_durations("/claim", &json!({"lease_seconds": 0})).is_err());
        assert!(validate_durations("/heartbeat", &json!({"extend_seconds": -1})).is_err());
        assert!(validate_durations("/park", &json!({"delay_seconds": 604_801})).is_err());
        assert_eq!(
            validate_durations("/claim", &json!({"lease_seconds": 2700})),
            Ok(())
        );
        assert_eq!(validate_durations("/heartbeat", &json!({})), Ok(()));
        assert_eq!(
            validate_durations("/list", &json!({"lease_seconds": 0})),
            Ok(())
        );
    }
}

/// The Turso backend's startup (#12247), run after bind: the token
/// (from the named file, or by name from the secrets broker within
/// the startup retry budget), the dep probe (#8276) and the schema.
/// Each failure is recorded in `turso_pending`, so a queue verb that
/// arrives first reports why the backend is not ready.
fn start_turso_backend(
    st: &State,
    url: String,
    token_from_file: Option<String>,
) -> Result<crate::turso_queue::TursoBackend, String> {
    let note = |why: String| {
        if let Ok(mut pending) = st.turso_pending.lock() {
            *pending = why;
        }
    };
    let token = match token_from_file {
        Some(token) => token,
        None => {
            let resolver = Resolver::new(vec![Box::new(DirectSecrets {
                url: st.secrets_url.clone(),
                token: st.secrets_token.clone(),
                agent: st.agent.clone(),
            })]);
            match resolve_with_startup_retry_observed(
                &resolver,
                crate::turso_queue::TURSO_TOKEN_SECRET_NAME,
                Duration::from_secs(30),
                |e| note(format!("turso backend token resolve: {e}")),
            ) {
                Ok(v) => v.expose().to_string(),
                Err(e) => {
                    let msg =
                        format!("turso backend token resolve failed after 30s of retries: {e}");
                    note(msg.clone());
                    return Err(msg);
                }
            }
        }
    };
    let mut backend = crate::turso_queue::TursoBackend::new(url, token, st.agent.clone());
    // #8276: the dep rechecker's GitHub window, authenticated by name
    // through the same secrets broker as the Turso token above.
    backend.set_gh_probe(Arc::new(GhDepProbe {
        secrets_url: st.secrets_url.clone(),
        secrets_token: st.secrets_token.clone(),
        agent: st.agent.clone(),
        token: Mutex::new(None),
    }));
    if let Err(e) = backend.ensure_schema() {
        let msg = format!("turso backend schema ensure failed: {e}");
        note(msg.clone());
        return Err(msg);
    }
    Ok(backend)
}

#[cfg(test)]
fn resolve_with_startup_retry(
    resolver: &Resolver,
    name: &str,
    budget: Duration,
) -> Result<SecretValue, SecretError> {
    resolve_with_startup_retry_observed(resolver, name, budget, |_| {})
}

/// Resolve `name` through `resolver`, retrying until `budget`
/// elapses. Startup only: a co-hosted or freshly started
/// secrets-broker binds before its first vault refresh completes
/// and answers 503 while its cache is cold, so a one-shot resolve
/// races its readiness and the whole serve list exits (#8394
/// Codex P2). Bounded: once the budget is spent the last error is
/// returned and the caller fails exactly as the one-shot did.
/// Each failed attempt is passed to `observe` (#12247), so the
/// broker can say why its backend is not ready yet.
fn resolve_with_startup_retry_observed(
    resolver: &Resolver,
    name: &str,
    budget: Duration,
    observe: impl Fn(&SecretError),
) -> Result<SecretValue, SecretError> {
    let deadline = std::time::Instant::now() + budget;
    loop {
        match resolver.resolve(name) {
            Ok(v) => return Ok(v),
            Err(e) => {
                observe(&e);
                if std::time::Instant::now() >= deadline {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

#[cfg(test)]
mod startup_retry_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A source that answers Unavailable for the first `fail_first`
    /// calls, then resolves — the cold secrets-broker shape.
    struct FlakySource {
        calls: AtomicUsize,
        fail_first: usize,
    }

    impl SecretSource for FlakySource {
        fn source_name(&self) -> &'static str {
            "flaky-test"
        }
        fn resolve(&self, name: &str) -> Result<SecretValue, SecretError> {
            if self.calls.fetch_add(1, Ordering::SeqCst) < self.fail_first {
                return Err(SecretError::Unavailable {
                    source: "flaky-test",
                    name: name.to_string(),
                    detail: "cold cache".to_string(),
                });
            }
            Ok(SecretValue::from_resolved("tok".to_string()))
        }
    }

    #[test]
    fn startup_retry_outlasts_a_cold_source() {
        let resolver = Resolver::new(vec![Box::new(FlakySource {
            calls: AtomicUsize::new(0),
            fail_first: 3,
        })]);
        let v = resolve_with_startup_retry(&resolver, "some.token", Duration::from_secs(5))
            .expect("retry should reach the warmed source");
        assert_eq!(v.expose(), "tok");
    }

    #[test]
    fn startup_retry_gives_up_within_budget() {
        let resolver = Resolver::new(vec![Box::new(FlakySource {
            calls: AtomicUsize::new(0),
            fail_first: usize::MAX,
        })]);
        let start = std::time::Instant::now();
        let r = resolve_with_startup_retry(&resolver, "some.token", Duration::from_millis(300));
        assert!(r.is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}

#[cfg(test)]
mod reprioritize_sync_tests {
    /// T3/T4 contract pins (#14100): the GitHub sync leg runs after
    /// the queue commit, touches only the band labels (BAND_LABELS,
    /// #16857), sets lineage.priority only inside an existing
    /// pm-metadata block, and records failures as pending + outbox
    /// without rolling back the queue change.
    const SRC: &str = include_str!("queue_broker.rs");

    fn sync_fn() -> &'static str {
        let start = SRC
            .find("fn sync_reprioritized")
            .expect("sync_reprioritized must exist");
        let rest = &SRC[start..];
        let end = rest
            .find("\nfn retry_reprioritize_sync")
            .expect("retry fn follows");
        &rest[..end]
    }

    #[test]
    fn sync_touches_only_priority_labels() {
        let f = sync_fn();
        // Removal is scoped to the band-label table (BAND_LABELS: the
        // four priority/* categories plus expedite / next-up), and
        // the label naming the current band is never removed (#16857).
        assert!(f.contains("BAND_LABELS.contains("), "{f}");
        assert!(f.contains("!= label"), "current band label kept: {f}");
        // The added label is the stored value's band projection, so
        // 15/25 project to expedite / next-up instead of being
        // rewritten to a priority/* category (#16857, #7030).
        assert!(f.contains("band_label_for_priority"), "{f}");
        assert!(
            !f.contains("validate::label_for_priority"),
            "must not project through the category-only mapping: {f}"
        );
        // The superseded #14100-era prefix filter could never match
        // expedite / next-up for removal; pin its absence so the
        // #16857 write-back regression cannot return silently.
        assert!(
            !f.contains("starts_with(\"priority/\")"),
            "prefix filter superseded by BAND_LABELS (#16857)"
        );
    }

    #[test]
    fn sync_sets_lineage_only_inside_an_existing_block() {
        let f = sync_fn();
        assert!(f.contains("pm-metadata:start"), "reads existing block");
        assert!(
            f.contains("[\"lineage\"][\"priority\"]"),
            "sets lineage.priority"
        );
        assert!(
            f.contains("get(\"lineage\").is_some_and(Value::is_object)"),
            "never creates a block speculatively"
        );
    }

    #[test]
    fn queue_change_never_rolls_back_and_failure_is_recorded() {
        // The sync runs only after a committed queue write.
        assert!(
            SRC.contains("if path == \"/reprioritize\" && resp.get(\"ok\")"),
            "sync is post-commit only"
        );
        let f = sync_fn();
        // Failure path: pending event + durable outbox row, and the
        // success path clears the visible marker only when no newer
        // reprioritize landed meanwhile.
        assert!(f.contains("reprioritize_sync_pending"), "pending event");
        assert!(
            f.contains("INSERT INTO reprioritize_sync_outbox"),
            "durable intent"
        );
        assert!(
            f.contains("still_current"),
            "no stale clear of a newer intent"
        );
        // The retry runs ahead of serving, from the latest task row.
        assert!(SRC.contains("retry_reprioritize_sync(st, turso)"));
    }

    #[test]
    fn retry_poll_backs_off_when_idle_36376() {
        // Oracle: empty polls back off 30s -> 5min cap; the gate is
        // checked before the D1 query so dispatch stays cheap.
        assert_eq!(super::reprioritize_retry_delay_secs(0), 30);
        assert_eq!(super::reprioritize_retry_delay_secs(1), 60);
        assert_eq!(super::reprioritize_retry_delay_secs(2), 120);
        assert_eq!(super::reprioritize_retry_delay_secs(3), 240);
        assert_eq!(super::reprioritize_retry_delay_secs(4), 300);
        assert_eq!(super::reprioritize_retry_delay_secs(99), 300);
        let retry = SRC
            .split("fn retry_reprioritize_sync")
            .nth(1)
            .expect("retry fn exists");
        // rustfmt splits the lock chain across lines; the field name
        // alone still pins gate-before-query ordering.
        let gate_at = retry.find("reprioritize_retry").expect("gate");
        let query_at = retry.find("query_objs").expect("query");
        assert!(gate_at < query_at, "idle gate precedes the D1 poll");
    }
}

#[cfg(test)]
/// BT-2 (#14400) secrets-leg tests: a synthetic estate —
/// a fleet-cert root set → Base issuer → `broker-server`
/// leaf → trust bundle staged, acknowledged and activated —
/// then the real `DirectSecrets` client exchange over the
/// real `tcp_http::serve_tls` broker leg.
mod bt2_secrets_tls {
    use crate::broker_tls::{BrokerTlsClient, BrokerTlsLeg, BrokerTlsServer};
    use fleet_cert::algorithm::AlgorithmId;
    use fleet_cert::bundle::{load_bundle, read_artifact};
    use fleet_cert::engine;
    use fleet_cert::graph::CrossSigningMode;
    use fleet_cert::model::{
        IssuerCreateRequest, IssuerPurpose, LeafIssueRequest, RootCreateRequest, SignerSource,
    };
    use fleet_cert::timeparse::{CalendarDuration, Rfc3339};
    use fleet_cert::trust::{
        TrustExportRequest, acknowledge, activate, export_trust_bundle, stage_bundle,
    };
    use fleet_secrets::SecretError;
    use std::net::TcpListener;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    const NB: &str = "2026-01-01T00:00:00Z";
    const LEAF_NB: &str = "2026-11-01T00:00:00Z";
    const AT: &str = "2026-11-20T00:00:00Z";
    const TOKEN: &str = "tok";

    fn ts(s: &str) -> Rfc3339 {
        Rfc3339::parse(s).unwrap()
    }

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "fleet-queue-bt2-secrets-{tag}-{}-{nanos}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Estate {
        /// Trust store with the estate's v1 bundle activated.
        store: PathBuf,
        /// The estate's root set (for later bundle exports).
        root_dir: PathBuf,
        /// Leaf chain PEM (leaf + issuer) for the broker.
        chain_pem: Vec<u8>,
        /// The broker host's PKCS#8 key PEM.
        key_pem: String,
    }

    fn build_estate(tmp: &TempDir, tag: &str, org: &str) -> Estate {
        let root_dir = tmp.path().join(format!("{tag}-roots"));
        engine::create_root_set(
            &RootCreateRequest {
                set_name: None,
                base_domain: None,
                organization: org.into(),
                country: "US".into(),
                algorithms: vec![AlgorithmId::P256],
                generation: 1,
                partition: "A".into(),
                cross_signing: CrossSigningMode::Both,
                not_before: ts(NB),
                not_after: ts("2046-01-01T00:00:00Z"),
                cross_not_after: None,
                allow_legacy_root_strength: false,
                private_store: None,
            },
            &root_dir,
        )
        .unwrap();
        let issuer_dir = tmp.path().join(format!("{tag}-issuer"));
        engine::create_issuer_set(
            &IssuerCreateRequest {
                root_bundle: root_dir.clone(),
                root_signer: SignerSource {
                    key_dir: root_dir.join("private/keys"),
                },
                name: "Base".into(),
                purpose: IssuerPurpose::General,
                ou: None,
                slots: vec![(AlgorithmId::P256, "a".to_string())],
                cross_signing: CrossSigningMode::RootsOnly,
                not_before: ts(NB),
                not_after: ts("2031-01-01T00:00:00Z"),
                allow_legacy_root_strength: false,
                permitted_dns: vec![],
                private_store: None,
            },
            &issuer_dir,
        )
        .unwrap();

        // The broker host's own key + CSR (design §4: the key
        // is generated on the host that runs the broker and
        // never moves; the issuer only ever sees the CSR).
        let host_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let csr_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        let csr = csr_params.serialize_request(&host_key).unwrap();
        let csr_path = tmp.path().join(format!("{tag}-broker.csr.pem"));
        std::fs::write(&csr_path, csr.pem().unwrap()).unwrap();

        let leaf_dir = tmp.path().join(format!("{tag}-leaf"));
        engine::issue_leaf(
            &LeafIssueRequest {
                issuer_bundle: issuer_dir.clone(),
                issuer_signer: SignerSource {
                    key_dir: issuer_dir.join("private/keys"),
                },
                profile: "broker-server".into(),
                name: "secrets-broker".into(),
                common_name: None,
                dns_names: vec!["secrets-broker.internal".into()],
                // The broker-server profile's issuance policy
                // requires tailnet IP SANs; the leaf is served on
                // loopback and validation keys off the DNS name
                // (the house estate pattern).
                ip_addresses: vec!["100.99.113.103".parse().unwrap()],
                csr: Some(csr_path),
                key_algorithm: None,
                issuer_algorithm: Some(AlgorithmId::P256),
                issuer_partition: None,
                not_before: ts(LEAF_NB),
                not_after: CalendarDuration::days(90).add_to(ts(LEAF_NB)).unwrap(),
                private_store: None,
            },
            &leaf_dir,
        )
        .unwrap();

        // The chain the broker presents: its leaf, then the
        // issuing Base cert.
        let leaf_bundle = load_bundle(&leaf_dir).unwrap();
        let leaf_record = leaf_bundle
            .manifest
            .certificates
            .iter()
            .find(|r| r.role == "leaf")
            .unwrap();
        let mut chain_pem = read_artifact(&leaf_bundle, &leaf_record.cert_path).unwrap();
        let issuer_bundle = load_bundle(&issuer_dir).unwrap();
        for record in &issuer_bundle.manifest.certificates {
            if record.role == "issuer" {
                chain_pem.extend(read_artifact(&issuer_bundle, &record.cert_path).unwrap());
            }
        }

        // BT-2: export the trust bundle from the root set and
        // run the two-phase rollover into a client store.
        let store = tmp.path().join(format!("{tag}-store"));
        activate_bundle_version(&root_dir, &store, 1, tmp, tag);

        Estate {
            store,
            root_dir,
            chain_pem,
            key_pem: host_key.serialize_pem(),
        }
    }

    /// Export bundle `version` from the root set and run the
    /// two-phase rollover (stage → acknowledge → activate)
    /// into `store`.
    fn activate_bundle_version(
        root_dir: &Path,
        store: &Path,
        version: u32,
        tmp: &TempDir,
        tag: &str,
    ) {
        let bundle_dir = tmp.path().join(format!("{tag}-trust-bundle-v{version}"));
        export_trust_bundle(
            &TrustExportRequest {
                root_bundles: vec![root_dir.to_path_buf()],
                version,
                name: "Fleet Trust Bundle".into(),
                at: ts(AT),
            },
            &bundle_dir,
        )
        .unwrap();
        stage_bundle(store, &bundle_dir).unwrap();
        acknowledge(store, None, ts(AT)).unwrap();
        activate(store, None).unwrap();
    }

    /// Serve a secrets-shaped handler on a loopback port,
    /// recording the trust-bundle version each request
    /// presented (or None) in `seen`.
    fn serve_recording(
        estate: &Estate,
        tls: bool,
        seen: Arc<Mutex<Vec<Option<String>>>>,
    ) -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let precheck = |req: &crate::uds_http::HttpRequest| {
            if req.header("X-Agent-Token") == Some(TOKEN) {
                None
            } else {
                Some((401, br#"{"error":"bad token"}"#.to_vec()))
            }
        };
        let handler = move |req: &crate::uds_http::HttpRequest| {
            seen.lock().unwrap().push(
                req.header("X-Fleet-Trust-Bundle-Version")
                    .map(str::to_string),
            );
            if req.target == "/secret/alpha" {
                (200, br#"{"value":"v-alpha"}"#.to_vec())
            } else {
                (404, br#"{"error":"not found"}"#.to_vec())
            }
        };
        if tls {
            let server = Arc::new(
                BrokerTlsServer::from_pem(&estate.chain_pem, estate.key_pem.as_bytes()).unwrap(),
            );
            std::thread::spawn(move || {
                crate::tcp_http::serve_tls(listener, server, precheck, handler);
            });
        } else {
            std::thread::spawn(move || {
                crate::tcp_http::serve(listener, precheck, handler);
            });
        }
        addr
    }

    fn client(addr: std::net::SocketAddr) -> super::DirectSecrets {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        super::DirectSecrets {
            url: format!("http://{addr}"),
            token: TOKEN.into(),
            agent,
        }
    }

    #[test]
    fn secrets_client_validates_presents_and_rolls_over() {
        // Oracle (BT-2 acceptance, design §6): a client whose
        // trust store holds the estate's bundle resolves over
        // validated TLS and presents the active bundle
        // version; after the two-phase rollover activates v2
        // in the same store, the next resolve — no client
        // restart, the posture re-reads the store per
        // connection — presents v2, so a broker sees stale
        // and current clients side by side.
        let tmp = TempDir::new("rollover");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = serve_recording(&estate, true, Arc::clone(&seen));
        let client = client(addr);
        // Dial loopback, verify the leaf's tailnet identity —
        // the resolve_tcp_stream split (in production both come
        // from the broker URL).
        let resolve = |posture: &BrokerTlsClient| {
            client.resolve_tcp_stream("alpha", posture, &addr, "100.99.113.103", &addr.to_string())
        };

        let posture =
            BrokerTlsClient::validate_from_store_for(&estate.store, BrokerTlsLeg::SecretsBroker)
                .unwrap();
        assert_eq!(posture.bundle_version(), Some(1));
        let value = resolve(&posture).unwrap();
        assert_eq!(value.expose(), "v-alpha");
        assert_eq!(seen.lock().unwrap().clone(), vec![Some("1".to_string())]);

        activate_bundle_version(&estate.root_dir, &estate.store, 2, &tmp, "a");
        let posture =
            BrokerTlsClient::validate_from_store_for(&estate.store, BrokerTlsLeg::SecretsBroker)
                .unwrap();
        assert_eq!(posture.bundle_version(), Some(2));
        let value = resolve(&posture).unwrap();
        assert_eq!(value.expose(), "v-alpha");
        assert_eq!(
            seen.lock().unwrap().clone(),
            vec![Some("1".to_string()), Some("2".to_string())]
        );
    }

    #[test]
    fn secrets_client_fails_closed_on_an_untrusted_leaf() {
        // Oracle: with a trust store whose anchors come from
        // a different estate, the resolve is refused at the
        // TLS handshake — the request never reaches the
        // broker, and there is no plaintext fallback even
        // though the broker dual-accepts plaintext on the
        // same port.
        let tmp = TempDir::new("failclosed");
        let estate_a = build_estate(&tmp, "a", "Test Org A LLC");
        let estate_b = build_estate(&tmp, "b", "Test Org B LLC");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = serve_recording(&estate_b, true, Arc::clone(&seen));
        let client = client(addr);
        let posture =
            BrokerTlsClient::validate_from_store_for(&estate_a.store, BrokerTlsLeg::SecretsBroker)
                .unwrap();
        let err = client.resolve_tcp("alpha", &posture).unwrap_err();
        match err {
            SecretError::Unavailable { detail, .. } => {
                assert!(detail.contains("TLS validation failed"), "{detail}");
                assert!(detail.contains("fail closed"), "{detail}");
                assert!(detail.contains("secrets-broker"), "{detail}");
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn secrets_client_plain_posture_stays_phase0() {
        // Oracle: with no trust store configured the leg is
        // the Phase 0 plaintext exchange and presents no
        // bundle version, so the broker records no trust
        // observation for it (design §6).
        let tmp = TempDir::new("plain");
        let estate = build_estate(&tmp, "a", "Test Org A LLC");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = serve_recording(&estate, false, Arc::clone(&seen));
        let client = client(addr);
        let value = client
            .resolve_tcp("alpha", &BrokerTlsClient::Plain)
            .unwrap();
        assert_eq!(value.expose(), "v-alpha");
        assert_eq!(seen.lock().unwrap().clone(), vec![None]);
    }
}

#[cfg(test)]
mod history_since_cursor_contract_tests {
    use super::*;

    // Oracle: the PM projector resumes from a task_history id cursor,
    // receives rows in strictly increasing id order, and knows whether
    // another page remains.
    const SRC: &str = include_str!("queue_broker.rs");

    #[test]
    fn history_since_accepts_after_id_and_returns_page_cursor() {
        let marker = ["fn dispatch_history_", "since_cursor("].concat();
        let start = SRC
            .find(&marker)
            .expect("queue-broker cursor route must exist");
        let rest = &SRC[start..];
        let end = rest
            .find("\nfn dispatch(")
            .expect("cursor route must end at the next function");
        let route = &rest[..end];
        assert!(
            route.contains("id > ?"),
            "cursor excludes ids already seen: {route}"
        );
        assert!(
            route.contains("ORDER BY id ASC"),
            "pages are stable: {route}"
        );
        assert!(
            route.contains("next_cursor"),
            "the client can advance: {route}"
        );
        assert!(
            route.contains("has_more"),
            "the client can drain another page: {route}"
        );
        assert!(
            SRC.contains("path == \"/history-since\" && effective_req.get(\"after_id\").is_some()"),
            "after_id requests use the monotonic cursor route"
        );
    }

    #[test]
    fn cursor_pages_advance_without_replaying_seen_rows() {
        let first = history_cursor_page(
            vec![
                json!({"id": 42, "task_id": 8}),
                json!({"id": 40, "task_id": 7}),
                json!({"id": 41, "task_id": 7}),
            ],
            39,
            2,
            None,
        );
        assert_eq!(
            first["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["id"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            vec![40, 41],
            "oracle: an ID cursor returns the next two unseen history rows in ascending order"
        );
        assert_eq!(first["next_cursor"], 41);
        assert_eq!(first["has_more"], true);

        let second = history_cursor_page(
            vec![json!({"id": 40}), json!({"id": 42})],
            first["next_cursor"].as_i64().unwrap(),
            2,
            None,
        );
        assert_eq!(second["rows"], json!([{"id": 42}]));
        assert_eq!(second["next_cursor"], 42);
        assert_eq!(second["has_more"], false);
    }
}
