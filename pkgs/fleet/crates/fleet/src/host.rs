//! `fleet host <name>` — host resolution and selection over the
//! #13717 forms (developing-today/code#14716, transport & pooling
//! design §1.3, work item 1c).
//!
//! Resolving a host name yields candidate members: one per
//! (transport offer × invocation form) — the #13717 matrix as data.
//! Selection among candidates is a pool decision through the
//! fleet-pool primitive (#14721), never a hand-written per-host
//! ladder, and every result names the serving offer and form (the
//! pool's decision log, read back).
//!
//! The host records below mirror the reviewed registry artifact
//! `doc/fleet-machine-registry.yaml` (schema slice 1a, #14714):
//! registry `id`, human names, transport offers (endpoint data and
//! credential NAMES only — never values), and the enrollment table
//! saying which agent classes may use which offers. The broker live
//! overlay (1b, #14715) feeds fresh per-offer health/load into host
//! selection: stale or unhealthy offers are excluded, and measured
//! load is consumed by the pool's least-loaded strategy. Missing load
//! remains unknown (#13611). The run path below fetches that overlay
//! live from the queue broker's `/overlay` route (#14716); the fetch
//! is best-effort, so a broker that does not answer leaves `fleet
//! host` behaving exactly as it did before the wire existed.
//!
//! `fleet laptop` is the N=1 legacy spelling: the name `laptop`
//! resolves to the `amd` record here, exactly as the tiered
//! `fleet laptop` walker serves that host today.

use std::collections::BTreeSet;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use fleet_pool::{LeastLoaded, NodeId, Pool};
use fleet_queue::live_overlay::LiveOverlay;
use serde_json::{Value, json};

use crate::host_creds::{
    self, CheckinParams, HostAuth, binary_on_path, build_http_agent, default_credentials_path,
    detect_local_capabilities, host_checkin, http_request, load_credentials,
    resolve_or_create_instance_id, save_credentials, system_hostname, url_encode_segment,
};
use crate::host_telemetry::{self, CollectOptions};

/// One transport offer on a host record (design §1.2): endpoint data
/// and credential names only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransportOffer {
    pub name: &'static str,
    pub kind: &'static str,
}

/// A host record in the #2179 machine registry (design §1.2).
#[derive(Debug, Clone, Copy)]
pub struct HostRecord {
    /// Registry identity; every credential is bound to this id.
    pub id: &'static str,
    /// Human/DNS names — labels, not identity. The first is the
    /// canonical short name (`fleet host <name>` accepts any).
    pub names: &'static [&'static str],
    pub offers: &'static [TransportOffer],
    /// (agent class, offer names that class may use) — §1.2
    /// enrollment. A class with no row may use no offers.
    pub enrollment: &'static [(&'static str, &'static [&'static str])],
}

const AMD_OFFERS: &[TransportOffer] = &[
    TransportOffer {
        name: "commander-door",
        kind: "commander-door",
    },
    TransportOffer {
        name: "laptop-agent-cf",
        kind: "laptop-agent",
    },
    TransportOffer {
        name: "laptop-agent-tailnet",
        kind: "tsnet",
    },
    TransportOffer {
        name: "ssh",
        kind: "ssh",
    },
];

const AMD_FULL_LADDER: &[&str] = &[
    "laptop-agent-cf",
    "laptop-agent-tailnet",
    "ssh",
    "commander-door",
];

/// The registry as data. Mirrors `doc/fleet-machine-registry.yaml`;
/// a reviewed edit there is the source of truth, this table is its
/// compiled-in read path (the fleet-registry crate's pattern).
pub const HOSTS: &[HostRecord] = &[HostRecord {
    id: "amd-6",
    names: &["amd", "amd-6"],
    offers: AMD_OFFERS,
    enrollment: &[
        ("opencode-lanes", AMD_FULL_LADDER),
        ("muse-seats", AMD_FULL_LADDER),
        ("external-mcp-clients", &["commander-door"]),
    ],
}];

/// The agent class a bare `fleet host <name>` resolves for: this
/// binary's seats are muse seats unless a caller names a class.
pub const DEFAULT_AGENT_CLASS: &str = "muse-seats";

/// The invocation forms an offer kind yields, as #13717 form ids.
/// Every executable offer kind yields its method in both shapes
/// (fleet subcommand, raw command); the tiered T0 and the wrapper
/// T7 are walk shapes over the whole candidate set, not per-offer
/// candidates, so they never appear here.
fn forms_for_kind(kind: &str) -> &'static [&'static str] {
    match kind {
        // T1 commander/fleet, T4 commander/raw.
        "commander-door" => &["T1", "T4"],
        // T2 http/fleet, T5 http/raw — both laptop-agent legs are
        // the http method; the offer distinguishes the leg.
        "laptop-agent" | "tsnet" => &["T2", "T5"],
        // T3 ssh/fleet, T6 ssh/raw.
        "ssh" => &["T3", "T6"],
        // I1 iroh/fleet, I2 iroh/raw. These direct-peer forms are
        // separate from the T0–T7 laptop route matrix.
        "iroh" => &["I1", "I2"],
        _ => &[],
    }
}

/// One candidate member: one (transport offer × invocation form).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostCandidate {
    /// Pool member id: `<host-id>/<offer>/<form>`.
    pub id: String,
    pub offer: &'static str,
    pub kind: &'static str,
    pub form: &'static str,
}

impl HostCandidate {
    /// The label every result names: offer and form together
    /// (design §1.3: every result names the serving form/offer).
    pub fn label(&self) -> String {
        format!("{} via {} ({})", self.form, self.offer, self.kind)
    }
}

/// A completed resolution: the selected candidate plus the pool's
/// decision-log entry that produced it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    pub host_id: &'static str,
    pub candidates: Vec<HostCandidate>,
    pub selected: HostCandidate,
    /// The fleet-pool decision log, read back (member, strategy,
    /// reason) — a pool decision you cannot read back is a bug.
    pub decision: String,
}

/// Find a host record by any of its names, its registry id, or the
/// legacy `laptop` alias for the `amd` record.
pub fn host_record(name: &str) -> Option<&'static HostRecord> {
    let name = if name == "laptop" { "amd" } else { name };
    HOSTS
        .iter()
        .find(|h| h.id == name || h.names.contains(&name))
}

/// The candidate members for a record and agent class: one per
/// (offer the class is enrolled for × invocation form of the
/// offer's kind), in registry order.
pub fn candidates(record: &HostRecord, agent_class: &str) -> Vec<HostCandidate> {
    let allowed: &[&str] = record
        .enrollment
        .iter()
        .find(|(class, _)| *class == agent_class)
        .map(|(_, offers)| *offers)
        .unwrap_or(&[]);
    let mut out = Vec::new();
    for offer in record.offers {
        if !allowed.contains(&offer.name) {
            continue;
        }
        for form in forms_for_kind(offer.kind) {
            out.push(HostCandidate {
                id: format!("{}/{}/{}", record.id, offer.name, form),
                offer: offer.name,
                kind: offer.kind,
                form,
            });
        }
    }
    out
}

/// Resolve without a broker overlay. Load remains unknown and the
/// pool's least-loaded strategy applies its unknown-last rule.
pub fn resolve(name: &str, agent_class: &str, now: u64) -> Option<Resolution> {
    resolve_with_overlay(name, agent_class, now, None)
}

/// Resolve a host and select through the fleet-pool primitive, applying
/// the broker's fresh per-offer liveness when available. With an overlay,
/// offers without a fresh report and offers reported unhealthy are excluded;
/// unknown health remains eligible, while unknown load remains `None`.
pub fn resolve_with_overlay(
    name: &str,
    agent_class: &str,
    now: u64,
    overlay: Option<&LiveOverlay>,
) -> Option<Resolution> {
    let record = host_record(name)?;
    let mut candidates = candidates(record, agent_class);
    if let Some(overlay) = overlay {
        let liveness = overlay.selection_view(record.id, now);
        candidates.retain(|candidate| {
            liveness
                .iter()
                .any(|offer| offer.offer == candidate.offer && offer.healthy != Some(false))
        });
    }
    if candidates.is_empty() {
        return None;
    }
    let mut pool = Pool::new();
    pool.add_group(NodeId::new(record.id), None);
    for candidate in &candidates {
        pool.add_member(
            NodeId::new(candidate.id.clone()),
            Some(&NodeId::new(record.id)),
        );
    }
    // The broker reports per-offer load, shared by that offer's forms.
    // Missing/unmeasured load stays unknown, never zero (#13611).
    let liveness = overlay.map(|overlay| overlay.selection_view(record.id, now));
    let selected_id = pool.select(
        &mut LeastLoaded,
        &|id| {
            let candidate = candidates
                .iter()
                .find(|candidate| candidate.id == id.as_str())?;
            liveness
                .as_ref()?
                .iter()
                .find(|offer| offer.offer == candidate.offer)
                .and_then(|offer| offer.load)
        },
        now,
    )?;
    let selected = candidates
        .iter()
        .find(|c| c.id == selected_id.as_str())?
        .clone();
    let decision = pool
        .decisions()
        .last()
        .map(|d| {
            format!(
                "member={} strategy={} reason={}",
                d.member.as_ref().map(|m| m.as_str()).unwrap_or("none"),
                d.strategy,
                d.reason
            )
        })
        .unwrap_or_default();
    Some(Resolution {
        host_id: record.id,
        candidates,
        selected,
        decision,
    })
}

pub const HOST_USAGE: &str = "\
Usage:
  fleet host connect [options]                 Run host checkin/sync/repair/telemetry loop
  fleet host sync [options]                    Fetch desired-config and report checkin
  fleet host repair [options]                  Verify/repair local transports & capabilities and report checkin
  fleet host list [options]                    List registered hosts from fleet-hosted
  fleet host show <id> [options]               Show one host record and latest telemetry
  fleet host selftest <id> [cap] [options]     Run hosted self-test for all or one capability
  fleet host telemetry [id] [options]          Collect full OS telemetry snapshot (optionally --push)
  fleet host <name> [--class <agent-class>]    Resolve a host name via machine registry + fleet-pool (#14716)

Common control-plane options:
  --host-id ID                                 Override host_id (default: credentials host_id or hostname)
  --hosted-origin URL | --hosted-url URL       Override fleet-hosted origin
  --credentials PATH                           Override 0600 credentials JSON path
  --json                                       Emit raw JSON response (list/show/selftest/sync/repair)

Connect / telemetry options:
  --autosync                                   Fetch desired-config before checkin/telemetry
  --repair                                     Run local transport/capability repair checks
  --interval SEC                               Checkin/sync cadence in seconds (default: 30)
  --telemetry-interval SEC                     Telemetry push cadence in seconds (default: 30)
  --once                                       Run one connect cycle and exit
  --push                                       Push collected telemetry to POST /v1/hosts/:id/telemetry
  --watch-pid PID                              Watch PID for sticky-session liveness (repeatable)
  --watch-pname NAME                           Watch process name for liveness (repeatable)
  --sample-ms MS                               Telemetry two-sample window in ms (default: 200)
  --top-n N                                    Max entries per top_cpu/top_memory/top_disk (default: 10)";

fn usage_error(message: &str) -> i32 {
    eprintln!("fleet host: {message}\n\n{HOST_USAGE}");
    2
}

/// How long `fleet host` waits for the broker's overlay before
/// deciding without it. The fetch is best-effort: selection must
/// never block on, or fail because of, the broker (#14716).
const OVERLAY_FETCH_BUDGET: std::time::Duration = std::time::Duration::from_millis(1_500);

fn unix_now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// The overlay the run path resolves against, rebuilt from the
/// broker's wire selection view. `None` — decide without the
/// overlay — when the view is empty: until producers report, the
/// overlay has nothing to say, and an empty view must not exclude
/// every offer the registry offers.
fn overlay_from_view(
    host_id: &str,
    view: Vec<fleet_queue::live_overlay::OfferLiveness>,
) -> Option<LiveOverlay> {
    if view.is_empty() {
        return None;
    }
    Some(LiveOverlay::from_view(host_id, view))
}

/// Best-effort live overlay for one registry host: the broker's
/// `/overlay` view over the bounded roundtrip. Any failure is
/// `None` — `fleet host` with the broker down behaves exactly as
/// it did before the wire existed.
fn fetch_live_overlay(host_id: &str) -> Option<LiveOverlay> {
    let view = fleet_queue::client::overlay_view(host_id, OVERLAY_FETCH_BUDGET)?;
    overlay_from_view(host_id, view)
}

struct ResolvedControlPlane {
    creds_path: PathBuf,
    creds: Option<Value>,
    hosted_origin: String,
    host_id: String,
    hostname: String,
    instance_id: String,
    auth: HostAuth,
}

fn resolve_control_plane(
    creds_override: Option<&Path>,
    hosted_override: Option<&str>,
    host_id_override: Option<&str>,
) -> ResolvedControlPlane {
    let creds_path = creds_override
        .map(Path::to_path_buf)
        .unwrap_or_else(default_credentials_path);
    let creds = load_credentials(&creds_path).ok();
    let hosted_origin = hosted_override
        .map(str::to_string)
        .or_else(|| {
            creds
                .as_ref()
                .and_then(|c| c.get("hosted_origin"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| host_creds::DEFAULT_FLEET_HOSTED_ORIGIN.to_string());
    let hostname = creds
        .as_ref()
        .and_then(|c| c.get("hostname"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(system_hostname);
    let host_id = host_id_override
        .map(str::to_string)
        .or_else(|| {
            creds
                .as_ref()
                .and_then(|c| c.get("host_id"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| hostname.clone());
    let instance_id = resolve_or_create_instance_id(creds.as_ref());
    let auth = HostAuth::from_env_and_creds(creds.as_ref());

    ResolvedControlPlane {
        creds_path,
        creds,
        hosted_origin,
        host_id,
        hostname,
        instance_id,
        auth,
    }
}

fn fetch_desired_config(
    agent: &ureq::Agent,
    hosted_origin: &str,
    host_id: &str,
    auth: &HostAuth,
) -> Result<Value, String> {
    let url = format!(
        "{}/v1/hosts/{}/desired-config",
        hosted_origin.trim_end_matches('/'),
        url_encode_segment(host_id)
    );
    let mut headers = Vec::new();
    auth.apply_headers(&mut headers);
    let (status, text) = http_request(agent, "GET", &url, &headers, None)?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "GET desired-config failed (HTTP {status}): {}",
            &text[..text.len().min(300)]
        ));
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid desired-config JSON: {e}"))
}

/// Extract watch PID/pname targets from a `desired-config` JSON payload so sticky
/// host sessions stay continuously monitored during `fleet host connect`.
pub fn extract_desired_watch_targets(desired: &Value) -> (Vec<u32>, Vec<String>) {
    let mut pids: BTreeSet<u32> = BTreeSet::new();
    let mut pnames: BTreeSet<String> = BTreeSet::new();

    if let Some(arr) = desired.get("watched_pids").and_then(Value::as_array) {
        for v in arr {
            if let Some(p) = v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                pids.insert(p);
            }
        }
    }
    if let Some(arr) = desired.get("watched_pnames").and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                pnames.insert(s.to_string());
            }
        }
    }
    for list_key in ["watch_targets", "sessions"] {
        if let Some(arr) = desired.get(list_key).and_then(Value::as_array) {
            for item in arr {
                for pk in ["pid", "watch_pid"] {
                    if let Some(p) = item
                        .get(pk)
                        .and_then(Value::as_u64)
                        .and_then(|n| u32::try_from(n).ok())
                    {
                        pids.insert(p);
                    }
                }
                for nk in ["pname", "watch_pname"] {
                    if let Some(s) = item
                        .get(nk)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        pnames.insert(s.to_string());
                    }
                }
            }
        }
    }
    if let Some(caps) = desired.get("capabilities").and_then(Value::as_object) {
        for cap_state in caps.values() {
            if let Some(cfg) = cap_state.get("config").and_then(Value::as_object) {
                if let Some(p) = cfg
                    .get("watch_pid")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                {
                    pids.insert(p);
                }
                if let Some(s) = cfg
                    .get("watch_pname")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    pnames.insert(s.to_string());
                }
                if let Some(arr) = cfg.get("watch_pids").and_then(Value::as_array) {
                    for v in arr {
                        if let Some(p) = v.as_u64().and_then(|n| u32::try_from(n).ok()) {
                            pids.insert(p);
                        }
                    }
                }
                if let Some(arr) = cfg.get("watch_pnames").and_then(Value::as_array) {
                    for v in arr {
                        if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                            pnames.insert(s.to_string());
                        }
                    }
                }
            }
        }
    }

    (pids.into_iter().collect(), pnames.into_iter().collect())
}

fn check_local_tcp(host: &str, port: u16) -> bool {
    let Ok(mut addrs) = (host, port).to_socket_addrs() else {
        return false;
    };
    let Some(addr): Option<SocketAddr> = addrs.next() else {
        return false;
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// Evaluate desired-config capabilities & transports against real local host state.
/// Never fabricates healthy status when required binaries or local listeners are absent.
pub fn reconcile_local_host(desired: &Value, local_caps: &[String]) -> Value {
    let local_set: BTreeSet<&str> = local_caps.iter().map(String::as_str).collect();
    let expected_caps: Vec<String> = desired
        .get("expected_capabilities")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut missing_capabilities = Vec::new();
    for cap in &expected_caps {
        if !local_set.contains(cap.as_str()) {
            missing_capabilities.push(cap.clone());
        }
    }

    let mut transport_checks = Vec::new();
    let mut unhealthy_transports = 0usize;
    if let Some(transports) = desired.get("transports").and_then(Value::as_array) {
        for tr in transports {
            if tr.get("enabled").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            let id = tr.get("id").and_then(Value::as_str).unwrap_or("unnamed");
            let kind = tr.get("kind").and_then(Value::as_str).unwrap_or("unknown");
            let bin_ok = match kind {
                "cloudflare_tunnel" => binary_on_path("cloudflared"),
                "tailscale_relay" => binary_on_path("tailscale"),
                "ssh_relay" => binary_on_path("ssh") || binary_on_path("sshd"),
                "desktop_commander" => {
                    binary_on_path("desktop-commander")
                        || binary_on_path("mcpx")
                        || binary_on_path("npx")
                }
                _ => false,
            };
            let port_check = match (
                tr.get("target_address").and_then(Value::as_str),
                tr.get("port")
                    .and_then(Value::as_u64)
                    .and_then(|p| u16::try_from(p).ok()),
            ) {
                (Some(addr), Some(port)) if addr == "127.0.0.1" || addr == "localhost" => {
                    Some(check_local_tcp(addr, port))
                }
                _ => None,
            };
            let ok = bin_ok && port_check.unwrap_or(true);
            if !ok {
                unhealthy_transports += 1;
            }
            transport_checks.push(json!({
                "id": id,
                "kind": kind,
                "binary_present": bin_ok,
                "local_port_reachable": port_check,
                "ok": ok,
            }));
        }
    }

    let healthy = missing_capabilities.is_empty() && unhealthy_transports == 0;
    let status = if healthy { "online" } else { "degraded" };
    json!({
        "healthy": healthy,
        "recommended_status": status,
        "expected_capabilities": expected_caps,
        "missing_capabilities": missing_capabilities,
        "transport_checks": transport_checks,
    })
}

fn persist_assigned_host_id(cp: &mut ResolvedControlPlane, checkin_resp: &Value) {
    if let Some(hid) = checkin_resp
        .get("host")
        .and_then(|h| h.get("host_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        cp.host_id = hid.to_string();
        if let Some(creds) = cp.creds.as_mut()
            && let Some(map) = creds.as_object_mut()
        {
            map.insert("host_id".into(), json!(hid));
            let _ = save_credentials(&cp.creds_path, creds);
        }
    }
}

fn run_connect(args: &[String]) -> i32 {
    let mut autosync = false;
    let mut repair = false;
    let mut interval_sec: u64 = 30;
    let mut telemetry_interval_sec: u64 = 30;
    let mut once = false;
    let mut host_id_override: Option<String> = None;
    let mut hosted_override: Option<String> = None;
    let mut creds_override: Option<PathBuf> = None;
    let mut watch_pids: Vec<u32> = Vec::new();
    let mut watch_pnames: Vec<String> = Vec::new();
    let mut sample_ms: u64 = 200;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{HOST_USAGE}");
                return 0;
            }
            "--autosync" => {
                autosync = true;
                i += 1;
            }
            "--repair" => {
                repair = true;
                i += 1;
            }
            "--once" => {
                once = true;
                i += 1;
            }
            "--interval" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--interval requires seconds");
                };
                match v.parse::<u64>() {
                    Ok(n) if n >= 1 => interval_sec = n,
                    _ => return usage_error(&format!("invalid --interval '{v}'")),
                }
                i += 2;
            }
            "--telemetry-interval" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--telemetry-interval requires seconds");
                };
                match v.parse::<u64>() {
                    Ok(n) if n >= 1 => telemetry_interval_sec = n,
                    _ => return usage_error(&format!("invalid --telemetry-interval '{v}'")),
                }
                i += 2;
            }
            "--host-id" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--host-id requires a value");
                };
                host_id_override = Some(v.clone());
                i += 2;
            }
            "--hosted-origin" | "--hosted-url" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--hosted-origin requires a URL");
                };
                hosted_override = Some(v.clone());
                i += 2;
            }
            "--credentials" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--credentials requires a path");
                };
                creds_override = Some(PathBuf::from(v));
                i += 2;
            }
            "--watch-pid" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--watch-pid requires a PID");
                };
                match v.parse::<u32>() {
                    Ok(pid) => watch_pids.push(pid),
                    Err(_) => return usage_error(&format!("invalid --watch-pid '{v}'")),
                }
                i += 2;
            }
            "--watch-pname" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--watch-pname requires a process name");
                };
                watch_pnames.push(v.clone());
                i += 2;
            }
            "--sample-ms" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--sample-ms requires milliseconds");
                };
                match v.parse::<u64>() {
                    Ok(ms) if ms >= 20 => sample_ms = ms,
                    _ => return usage_error(&format!("invalid --sample-ms '{v}'")),
                }
                i += 2;
            }
            other => return usage_error(&format!("unknown connect option {other:?}")),
        }
    }

    match execute_connect_loop(ConnectConfig {
        autosync,
        repair,
        interval_sec,
        telemetry_interval_sec,
        once,
        host_id_override,
        hosted_override,
        creds_override,
        watch_pids,
        watch_pnames,
        sample_ms,
    }) {
        Ok(out) => {
            println!("{out}");
            0
        }
        Err(msg) => {
            eprintln!("fleet host connect: {msg}");
            1
        }
    }
}

struct ConnectConfig {
    autosync: bool,
    repair: bool,
    interval_sec: u64,
    telemetry_interval_sec: u64,
    once: bool,
    host_id_override: Option<String>,
    hosted_override: Option<String>,
    creds_override: Option<PathBuf>,
    watch_pids: Vec<u32>,
    watch_pnames: Vec<String>,
    sample_ms: u64,
}

fn execute_connect_cycle(
    agent: &ureq::Agent,
    cp: &mut ResolvedControlPlane,
    cfg: &ConnectConfig,
    run_sync: bool,
    run_telemetry: bool,
) -> Result<Value, String> {
    let mut desired_cfg: Option<Value> = None;
    let mut repair_report: Option<Value> = None;
    let mut checkin_resp: Option<Value> = None;
    let mut telemetry_resp: Option<Value> = None;

    let mut merged_pids: BTreeSet<u32> = cfg.watch_pids.iter().copied().collect();
    let mut merged_pnames: BTreeSet<String> = cfg.watch_pnames.iter().cloned().collect();

    if run_sync || cfg.autosync || cfg.repair {
        if cp.host_id != "auto"
            && let Ok(desired) =
                fetch_desired_config(agent, &cp.hosted_origin, &cp.host_id, &cp.auth)
        {
            let (d_pids, d_pnames) = extract_desired_watch_targets(&desired);
            merged_pids.extend(d_pids);
            merged_pnames.extend(d_pnames);
            desired_cfg = Some(desired);
        }

        let local_caps = detect_local_capabilities();
        let mut status_str = "online".to_string();
        if cfg.repair
            && let Some(ref desired) = desired_cfg
        {
            let report = reconcile_local_host(desired, &local_caps);
            if let Some(st) = report.get("recommended_status").and_then(Value::as_str) {
                status_str = st.to_string();
            }
            repair_report = Some(report);
        }

        let target = if cp.host_id.is_empty() {
            "auto"
        } else {
            cp.host_id.as_str()
        };
        let expected_caps: Vec<String> = desired_cfg
            .as_ref()
            .and_then(|d| d.get("expected_capabilities"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let disallow_extra = desired_cfg
            .as_ref()
            .and_then(|d| d.get("disallow_extra_capabilities"))
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let ci = host_checkin(
            agent,
            &cp.hosted_origin,
            target,
            &cp.auth,
            &CheckinParams {
                host_id: Some(target),
                hostname: &cp.hostname,
                instance_id: &cp.instance_id,
                status: &status_str,
                capabilities: &local_caps,
                expected_capabilities: &expected_caps,
                disallow_extra_capabilities: disallow_extra,
                auto_pools: &[],
            },
        )?;
        persist_assigned_host_id(cp, &ci);
        checkin_resp = Some(ci);
    }

    if run_telemetry {
        let opts = CollectOptions {
            sample_ms: cfg.sample_ms,
            top_n: 10,
            watch_pids: merged_pids.into_iter().collect(),
            watch_pnames: merged_pnames.into_iter().collect(),
        };
        let snap = host_telemetry::collect_snapshot_with_options(&cp.host_id, &cp.hostname, &opts);
        let push =
            host_telemetry::push_snapshot(agent, &cp.hosted_origin, &cp.host_id, &cp.auth, &snap)?;
        telemetry_resp = Some(push);
    }

    Ok(json!({
        "ok": true,
        "host_id": cp.host_id,
        "hostname": cp.hostname,
        "desired_config_fetched": desired_cfg.is_some(),
        "repair_report": repair_report,
        "checkin": checkin_resp,
        "telemetry": telemetry_resp,
    }))
}

fn execute_connect_loop(cfg: ConnectConfig) -> Result<Value, String> {
    let agent = build_http_agent(Duration::from_secs(30));
    let mut cp = resolve_control_plane(
        cfg.creds_override.as_deref(),
        cfg.hosted_override.as_deref(),
        cfg.host_id_override.as_deref(),
    );

    if cfg.once {
        return execute_connect_cycle(&agent, &mut cp, &cfg, true, true);
    }

    let sync_every = Duration::from_secs(cfg.interval_sec);
    let telem_every = Duration::from_secs(cfg.telemetry_interval_sec);
    let sleep_step = sync_every.min(telem_every).min(Duration::from_secs(5));
    let mut last_sync = Instant::now() - sync_every;
    let mut last_telem = Instant::now() - telem_every;

    loop {
        let now = Instant::now();
        let do_sync = now.duration_since(last_sync) >= sync_every;
        let do_telem = now.duration_since(last_telem) >= telem_every;
        if do_sync || do_telem {
            match execute_connect_cycle(&agent, &mut cp, &cfg, do_sync, do_telem) {
                Ok(out) => println!("{out}"),
                Err(e) => eprintln!("fleet host connect cycle error: {e}"),
            }
            if do_sync {
                last_sync = Instant::now();
            }
            if do_telem {
                last_telem = Instant::now();
            }
        }
        std::thread::sleep(sleep_step);
    }
}

fn parse_common_host_opts(
    args: &[String],
    allow_host_id: bool,
) -> Result<(Option<String>, Option<String>, Option<PathBuf>, bool), i32> {
    let mut host_id = None;
    let mut hosted = None;
    let mut creds = None;
    let mut as_json = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{HOST_USAGE}");
                return Err(0);
            }
            "--host-id" if allow_host_id => {
                let Some(v) = args.get(i + 1) else {
                    return Err(usage_error("--host-id requires a value"));
                };
                host_id = Some(v.clone());
                i += 2;
            }
            "--hosted-origin" | "--hosted-url" => {
                let Some(v) = args.get(i + 1) else {
                    return Err(usage_error("--hosted-origin requires a URL"));
                };
                hosted = Some(v.clone());
                i += 2;
            }
            "--credentials" => {
                let Some(v) = args.get(i + 1) else {
                    return Err(usage_error("--credentials requires a path"));
                };
                creds = Some(PathBuf::from(v));
                i += 2;
            }
            "--json" => {
                as_json = true;
                i += 1;
            }
            other => return Err(usage_error(&format!("unknown option {other:?}"))),
        }
    }
    Ok((host_id, hosted, creds, as_json))
}

fn execute_sync_or_repair(
    repair: bool,
    host_id: Option<&str>,
    hosted: Option<&str>,
    creds: Option<&Path>,
) -> Result<Value, String> {
    let agent = build_http_agent(Duration::from_secs(30));
    let mut cp = resolve_control_plane(creds, hosted, host_id);
    let desired = fetch_desired_config(&agent, &cp.hosted_origin, &cp.host_id, &cp.auth)?;
    let local_caps = detect_local_capabilities();
    let repair_report = if repair {
        Some(reconcile_local_host(&desired, &local_caps))
    } else {
        None
    };
    let status = repair_report
        .as_ref()
        .and_then(|r| r.get("recommended_status"))
        .and_then(Value::as_str)
        .unwrap_or("online");
    let expected_caps: Vec<String> = desired
        .get("expected_capabilities")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let disallow_extra = desired
        .get("disallow_extra_capabilities")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let checkin = host_checkin(
        &agent,
        &cp.hosted_origin,
        &cp.host_id,
        &cp.auth,
        &CheckinParams {
            host_id: Some(&cp.host_id),
            hostname: &cp.hostname,
            instance_id: &cp.instance_id,
            status,
            capabilities: &local_caps,
            expected_capabilities: &expected_caps,
            disallow_extra_capabilities: disallow_extra,
            auto_pools: &[],
        },
    )?;
    persist_assigned_host_id(&mut cp, &checkin);

    Ok(json!({
        "ok": true,
        "action": if repair { "repair" } else { "sync" },
        "host_id": cp.host_id,
        "desired_config": desired,
        "repair_report": repair_report,
        "checkin": checkin,
    }))
}

fn run_sync_or_repair(args: &[String], repair: bool) -> i32 {
    let (host_id, hosted, creds, _as_json) = match parse_common_host_opts(args, true) {
        Ok(v) => v,
        Err(code) => return code,
    };
    match execute_sync_or_repair(
        repair,
        host_id.as_deref(),
        hosted.as_deref(),
        creds.as_deref(),
    ) {
        Ok(val) => {
            println!("{val}");
            0
        }
        Err(msg) => {
            eprintln!(
                "fleet host {}: {msg}",
                if repair { "repair" } else { "sync" }
            );
            1
        }
    }
}

fn execute_list(hosted: Option<&str>, creds: Option<&Path>) -> Result<Value, String> {
    let agent = build_http_agent(Duration::from_secs(30));
    let cp = resolve_control_plane(creds, hosted, None);
    let url = format!("{}/v1/hosts", cp.hosted_origin.trim_end_matches('/'));
    let mut headers = Vec::new();
    cp.auth.apply_headers(&mut headers);
    let (status, text) = http_request(&agent, "GET", &url, &headers, None)?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "GET /v1/hosts failed (HTTP {status}): {}",
            &text[..text.len().min(300)]
        ));
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid /v1/hosts JSON: {e}"))
}

fn run_list(args: &[String]) -> i32 {
    let (_, hosted, creds, as_json) = match parse_common_host_opts(args, false) {
        Ok(v) => v,
        Err(code) => return code,
    };
    match execute_list(hosted.as_deref(), creds.as_deref()) {
        Ok(val) => {
            if as_json {
                println!("{val}");
            } else {
                println!(
                    "{:<24} {:<20} {:<10} {:<8} CAPABILITIES",
                    "HOST_ID", "HOSTNAME", "STATUS", "ENABLED"
                );
                if let Some(hosts) = val.get("hosts").and_then(Value::as_array) {
                    for h in hosts {
                        let id = h.get("host_id").and_then(Value::as_str).unwrap_or("-");
                        let hn = h.get("hostname").and_then(Value::as_str).unwrap_or("-");
                        let st = h.get("status").and_then(Value::as_str).unwrap_or("-");
                        let en = h.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                        let caps: Vec<&str> = h
                            .get("capabilities")
                            .and_then(Value::as_object)
                            .map(|m| m.keys().map(String::as_str).collect())
                            .unwrap_or_default();
                        println!("{id:<24} {hn:<20} {st:<10} {en:<8} {}", caps.join(","));
                    }
                }
            }
            0
        }
        Err(msg) => {
            eprintln!("fleet host list: {msg}");
            1
        }
    }
}

fn execute_show(id: &str, hosted: Option<&str>, creds: Option<&Path>) -> Result<Value, String> {
    let agent = build_http_agent(Duration::from_secs(30));
    let cp = resolve_control_plane(creds, hosted, Some(id));
    let url = format!(
        "{}/v1/hosts/{}",
        cp.hosted_origin.trim_end_matches('/'),
        url_encode_segment(id)
    );
    let mut headers = Vec::new();
    cp.auth.apply_headers(&mut headers);
    let (status, text) = http_request(&agent, "GET", &url, &headers, None)?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "GET /v1/hosts/{id} failed (HTTP {status}): {}",
            &text[..text.len().min(300)]
        ));
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid /v1/hosts/{id} JSON: {e}"))
}

fn run_show(args: &[String]) -> i32 {
    if args.first().is_some_and(|a| a == "--help" || a == "-h") {
        println!("{HOST_USAGE}");
        return 0;
    }
    let Some(id) = args.first().filter(|a| !a.starts_with('-')) else {
        return usage_error("fleet host show requires <id>");
    };
    let (_, hosted, creds, as_json) = match parse_common_host_opts(&args[1..], false) {
        Ok(v) => v,
        Err(code) => return code,
    };
    match execute_show(id, hosted.as_deref(), creds.as_deref()) {
        Ok(val) => {
            if as_json {
                println!("{val}");
            } else {
                let host = &val["host"];
                println!(
                    "host_id:  {}",
                    host.get("host_id").and_then(Value::as_str).unwrap_or(id)
                );
                println!(
                    "hostname: {}",
                    host.get("hostname").and_then(Value::as_str).unwrap_or("-")
                );
                println!(
                    "status:   {}",
                    host.get("status").and_then(Value::as_str).unwrap_or("-")
                );
                println!(
                    "backend:  {}",
                    val.get("telemetry_backend")
                        .and_then(Value::as_str)
                        .unwrap_or("-")
                );
                if let Some(t) = val.get("telemetry").filter(|v| v.is_object()) {
                    println!(
                        "telemetry: captured_at={} cpu={}% ram={}% disk={}%",
                        t.get("captured_at").and_then(Value::as_str).unwrap_or("-"),
                        t["cpu"]["total_util_pct"],
                        t["ram"]["used_pct"],
                        t["disk"]["used_pct"],
                    );
                }
            }
            0
        }
        Err(msg) => {
            eprintln!("fleet host show: {msg}");
            1
        }
    }
}

fn execute_selftest(
    id: &str,
    capability: Option<&str>,
    hosted: Option<&str>,
    creds: Option<&Path>,
) -> Result<Value, String> {
    let agent = build_http_agent(Duration::from_secs(60));
    let cp = resolve_control_plane(creds, hosted, Some(id));
    let url = format!(
        "{}/v1/hosts/{}/selftest",
        cp.hosted_origin.trim_end_matches('/'),
        url_encode_segment(id)
    );
    let body = match capability {
        Some(cap) => json!({ "capability": cap }).to_string(),
        None => "{}".to_string(),
    };
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    cp.auth.apply_headers(&mut headers);
    let (status, text) = http_request(&agent, "POST", &url, &headers, Some(&body))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "POST /v1/hosts/{id}/selftest failed (HTTP {status}): {}",
            &text[..text.len().min(300)]
        ));
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid selftest JSON: {e}"))
}

fn run_selftest(args: &[String]) -> i32 {
    if args.first().is_some_and(|a| a == "--help" || a == "-h") {
        println!("{HOST_USAGE}");
        return 0;
    }
    let mut id: Option<String> = None;
    let mut capability: Option<String> = None;
    let mut hosted: Option<String> = None;
    let mut creds: Option<PathBuf> = None;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{HOST_USAGE}");
                return 0;
            }
            "--hosted-origin" | "--hosted-url" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--hosted-origin requires a URL");
                };
                hosted = Some(v.clone());
                i += 2;
            }
            "--credentials" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--credentials requires a path");
                };
                creds = Some(PathBuf::from(v));
                i += 2;
            }
            "--json" => {
                as_json = true;
                i += 1;
            }
            other if other.starts_with('-') => {
                return usage_error(&format!("unknown selftest option {other:?}"));
            }
            pos => {
                if id.is_none() {
                    id = Some(pos.to_string());
                } else if capability.is_none() {
                    capability = Some(pos.to_string());
                } else {
                    return usage_error(&format!("unexpected extra argument {pos:?}"));
                }
                i += 1;
            }
        }
    }
    let Some(id) = id else {
        return usage_error("fleet host selftest requires <id> [capability]");
    };

    match execute_selftest(
        &id,
        capability.as_deref(),
        hosted.as_deref(),
        creds.as_deref(),
    ) {
        Ok(val) => {
            let all_ok = val
                .get("results")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .all(|r| r.get("ok").and_then(Value::as_bool) == Some(true))
                })
                .unwrap_or(true);
            if as_json {
                println!("{val}");
            } else if let Some(results) = val.get("results").and_then(Value::as_array) {
                for r in results {
                    let ok = r.get("ok").and_then(Value::as_bool).unwrap_or(false);
                    let cap = r.get("capability").and_then(Value::as_str).unwrap_or("-");
                    let tr = r
                        .get("transport_used")
                        .and_then(Value::as_str)
                        .unwrap_or("none");
                    let lat = r.get("latency_ms").and_then(Value::as_u64).unwrap_or(0);
                    let detail = r.get("detail").and_then(Value::as_str).unwrap_or("");
                    println!(
                        "[{}] {cap} via {tr} ({lat}ms): {detail}",
                        if ok { "PASS" } else { "FAIL" }
                    );
                }
            }
            if all_ok { 0 } else { 1 }
        }
        Err(msg) => {
            eprintln!("fleet host selftest: {msg}");
            1
        }
    }
}

fn execute_telemetry(
    id_arg: Option<&str>,
    push: bool,
    hosted: Option<&str>,
    creds: Option<&Path>,
    opts: &CollectOptions,
) -> Result<Value, String> {
    let cp = resolve_control_plane(creds, hosted, id_arg);
    let snap = host_telemetry::collect_snapshot_with_options(&cp.host_id, &cp.hostname, opts);
    if push {
        let agent = build_http_agent(Duration::from_secs(30));
        let resp =
            host_telemetry::push_snapshot(&agent, &cp.hosted_origin, &cp.host_id, &cp.auth, &snap)?;
        Ok(json!({
            "ok": true,
            "pushed": true,
            "response": resp,
            "snapshot": snap,
        }))
    } else {
        Ok(snap)
    }
}

fn run_telemetry(args: &[String]) -> i32 {
    let mut id_arg: Option<String> = None;
    let mut push = false;
    let mut hosted: Option<String> = None;
    let mut creds: Option<PathBuf> = None;
    let mut watch_pids: Vec<u32> = Vec::new();
    let mut watch_pnames: Vec<String> = Vec::new();
    let mut sample_ms: u64 = 200;
    let mut top_n: usize = 10;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                println!("{HOST_USAGE}");
                return 0;
            }
            "--push" => {
                push = true;
                i += 1;
            }
            "--hosted-origin" | "--hosted-url" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--hosted-origin requires a URL");
                };
                hosted = Some(v.clone());
                i += 2;
            }
            "--credentials" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--credentials requires a path");
                };
                creds = Some(PathBuf::from(v));
                i += 2;
            }
            "--watch-pid" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--watch-pid requires a PID");
                };
                match v.parse::<u32>() {
                    Ok(pid) => watch_pids.push(pid),
                    Err(_) => return usage_error(&format!("invalid --watch-pid '{v}'")),
                }
                i += 2;
            }
            "--watch-pname" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--watch-pname requires a process name");
                };
                watch_pnames.push(v.clone());
                i += 2;
            }
            "--sample-ms" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--sample-ms requires milliseconds");
                };
                match v.parse::<u64>() {
                    Ok(ms) if ms >= 20 => sample_ms = ms,
                    _ => return usage_error(&format!("invalid --sample-ms '{v}'")),
                }
                i += 2;
            }
            "--top-n" => {
                let Some(v) = args.get(i + 1) else {
                    return usage_error("--top-n requires an integer");
                };
                match v.parse::<usize>() {
                    Ok(n) if (1..=50).contains(&n) => top_n = n,
                    _ => return usage_error(&format!("invalid --top-n '{v}'")),
                }
                i += 2;
            }
            other if other.starts_with('-') => {
                return usage_error(&format!("unknown telemetry option {other:?}"));
            }
            pos => {
                if id_arg.is_some() {
                    return usage_error(&format!("unexpected extra argument {pos:?}"));
                }
                id_arg = Some(pos.to_string());
                i += 1;
            }
        }
    }

    let opts = CollectOptions {
        sample_ms,
        top_n,
        watch_pids,
        watch_pnames,
    };
    match execute_telemetry(
        id_arg.as_deref(),
        push,
        hosted.as_deref(),
        creds.as_deref(),
        &opts,
    ) {
        Ok(val) => {
            println!("{val}");
            0
        }
        Err(msg) => {
            eprintln!("fleet host telemetry: {msg}");
            1
        }
    }
}

/// `fleet host …` — dispatches control-plane subcommands (`connect`, `sync`,
/// `repair`, `list`, `show`, `selftest`, `telemetry`) or falls through to
/// legacy `#14716` machine-registry host resolution (`fleet host <name> [--class <class>]`).
pub fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("connect") => return run_connect(&args[1..]),
        Some("sync") => return run_sync_or_repair(&args[1..], false),
        Some("repair") => return run_sync_or_repair(&args[1..], true),
        Some("list") => return run_list(&args[1..]),
        Some("show") => return run_show(&args[1..]),
        Some("selftest") => return run_selftest(&args[1..]),
        Some("telemetry") => return run_telemetry(&args[1..]),
        Some("--help" | "-h" | "help") => {
            println!("{HOST_USAGE}");
            return 0;
        }
        _ => {}
    }

    let mut name: Option<&str> = None;
    let mut agent_class = DEFAULT_AGENT_CLASS;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" | "help" => {
                println!("{HOST_USAGE}");
                return 0;
            }
            "--class" => {
                let Some(value) = args.get(i + 1) else {
                    return usage_error("--class needs an agent class");
                };
                agent_class = value;
                i += 2;
            }
            other if other.starts_with('-') => {
                return usage_error(&format!("unknown argument {other:?}"));
            }
            other => {
                if name.is_some() {
                    return usage_error(&format!("unexpected extra argument {other:?}"));
                }
                name = Some(other);
                i += 1;
            }
        }
    }
    let Some(name) = name else {
        return usage_error("a subcommand or host name is required");
    };
    // #14716: when the broker answers with a live overlay for the
    // record, selection runs against it (freshness judged on this
    // machine's clock); otherwise resolution is the pre-wire call,
    // unchanged.
    let resolution = match host_record(name) {
        Some(record) => match fetch_live_overlay(record.id) {
            Some(overlay) => {
                resolve_with_overlay(name, agent_class, unix_now_seconds(), Some(&overlay))
            }
            None => resolve(name, agent_class, 0),
        },
        None => resolve(name, agent_class, 0),
    };
    match resolution {
        Some(resolution) => {
            println!("host: {} ({})", name, resolution.host_id);
            for candidate in &resolution.candidates {
                let marker = if candidate.id == resolution.selected.id {
                    "*"
                } else {
                    " "
                };
                println!("{marker} {}", candidate.label());
            }
            println!("selected: {}", resolution.selected.label());
            println!("decision: {}", resolution.decision);
            0
        }
        None => {
            eprintln!(
                "fleet host: no candidates for {name:?} as {agent_class} \
                 (unknown host, or the class is enrolled for no offers)"
            );
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Oracle (design §1.3): resolving a host yields one candidate
    // per (transport offer × invocation form).
    #[test]
    fn candidates_are_one_per_offer_times_form() {
        let record = host_record("amd").expect("amd record");
        let got = candidates(record, "muse-seats");
        assert_eq!(got.len(), 8, "4 offers × 2 forms: {got:?}");
        let mut ids: Vec<&str> = got.iter().map(|c| c.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 8, "candidate ids are unique: {got:?}");
    }

    // Oracle (design #13752 §1.3): an iroh offer yields its direct-peer
    // invocation forms, one candidate for the fleet and raw command shapes.
    #[test]
    fn iroh_offer_yields_direct_peer_invocation_forms() {
        const IROH_OFFERS: &[TransportOffer] = &[TransportOffer {
            name: "iroh-peer",
            kind: "iroh",
        }];
        const IROH_ENROLLMENT: &[(&str, &[&str])] = &[("opencode-lanes", &["iroh-peer"])];
        const SYNTHETIC_HOST: HostRecord = HostRecord {
            id: "iroh-test-host",
            names: &["iroh-test-host"],
            offers: IROH_OFFERS,
            enrollment: IROH_ENROLLMENT,
        };

        let got = candidates(&SYNTHETIC_HOST, "opencode-lanes");
        assert_eq!(
            got.iter()
                .map(|candidate| candidate.form)
                .collect::<Vec<_>>(),
            ["I1", "I2"],
            "one iroh offer has fleet and raw invocation forms: {got:?}"
        );
        assert_eq!(got[0].id, "iroh-test-host/iroh-peer/I1");
        assert_eq!(got[1].id, "iroh-test-host/iroh-peer/I2");
    }

    // Oracle (design §1.2): enrollment gates offers per agent
    // class — hosted MCP clients speak HTTPS only and get the
    // public door alone.
    #[test]
    fn enrollment_limits_external_mcp_clients_to_the_door() {
        let record = host_record("amd").expect("amd record");
        let got = candidates(record, "external-mcp-clients");
        assert_eq!(got.len(), 2, "commander-door × T1/T4: {got:?}");
        assert!(got.iter().all(|c| c.offer == "commander-door"));
        assert!(candidates(record, "no-such-class").is_empty());
    }

    // Oracle (acceptance #14716): `fleet laptop` keeps working as
    // an alias for the `amd` record.
    #[test]
    fn laptop_alias_resolves_to_the_amd_record() {
        assert_eq!(host_record("laptop").map(|h| h.id), Some("amd-6"));
        let via_alias = resolve("laptop", "muse-seats", 0).expect("alias resolves");
        let via_name = resolve("amd", "muse-seats", 0).expect("name resolves");
        assert_eq!(via_alias, via_name);
    }

    // Oracle (acceptance #14716): selection is a pool decision and
    // every result names the serving form/offer.
    #[test]
    fn resolution_names_the_serving_offer_and_form() {
        let resolution = resolve("amd", "muse-seats", 7).expect("resolves");
        assert!(resolution.candidates.contains(&resolution.selected));
        let label = resolution.selected.label();
        assert!(
            label.contains(resolution.selected.offer) && label.contains(resolution.selected.form),
            "label names offer and form: {label}"
        );
        assert!(
            resolution.decision.contains(&resolution.selected.id)
                && resolution.decision.contains("strategy=least-loaded"),
            "decision log names the selected member: {}",
            resolution.decision
        );
    }

    // Oracle (overlay contract #14715 + selection contract #14716):
    // only fresh, non-unhealthy offers are candidates, and the pool's
    // least-loaded strategy consumes the overlay's measured load.
    #[test]
    fn fresh_overlay_health_and_load_drive_pool_selection() {
        use fleet_queue::live_overlay::OfferReport;

        let mut overlay = LiveOverlay::new();
        overlay.record(
            "amd-6",
            OfferReport {
                offer: "commander-door".to_owned(),
                seen_at: 1_000,
                load: Some(0.9),
                healthy: Some(true),
            },
        );
        overlay.record(
            "amd-6",
            OfferReport {
                offer: "laptop-agent-cf".to_owned(),
                seen_at: 1_000,
                load: Some(0.2),
                healthy: Some(true),
            },
        );
        overlay.record(
            "amd-6",
            OfferReport {
                offer: "laptop-agent-tailnet".to_owned(),
                seen_at: 1_000,
                load: Some(0.0),
                healthy: Some(false),
            },
        );
        overlay.record(
            "amd-6",
            OfferReport {
                offer: "ssh".to_owned(),
                seen_at: 1_000 - fleet_queue::live_overlay::LIVE_OVERLAY_TTL_SECONDS - 1,
                load: Some(0.1),
                healthy: Some(true),
            },
        );

        let resolution = resolve_with_overlay("amd", "muse-seats", 1_000, Some(&overlay))
            .expect("two fresh healthy offers remain selectable");
        assert!(
            resolution
                .candidates
                .iter()
                .all(|candidate| candidate.offer != "laptop-agent-tailnet"
                    && candidate.offer != "ssh")
        );
        assert_eq!(resolution.selected.offer, "laptop-agent-cf");
        assert!(resolution.decision.contains("strategy=least-loaded"));
    }

    // Oracle (#14716 run-path wiring): an empty wire view means
    // the overlay has nothing to say — the run path decides
    // without it. A non-empty view becomes the store selection
    // consumes, so offers the broker did not report fresh are
    // excluded exactly as with a locally recorded overlay.
    #[test]
    fn overlay_from_view_applies_only_a_nonempty_view() {
        use fleet_queue::live_overlay::OfferLiveness;

        assert!(overlay_from_view("amd-6", Vec::new()).is_none());

        let overlay = overlay_from_view(
            "amd-6",
            vec![OfferLiveness {
                offer: "ssh".to_owned(),
                last_seen: 1_000,
                load: Some(0.1),
                healthy: Some(true),
            }],
        )
        .expect("a non-empty view applies");
        let resolution = resolve_with_overlay("amd", "muse-seats", 1_000, Some(&overlay))
            .expect("the one reported offer remains selectable");
        assert!(
            resolution
                .candidates
                .iter()
                .all(|candidate| candidate.offer == "ssh")
        );
        assert_eq!(resolution.selected.offer, "ssh");
    }

    #[test]
    fn unknown_host_resolves_to_nothing() {
        assert!(host_record("no-such-host").is_none());
        assert!(resolve("no-such-host", "muse-seats", 0).is_none());
    }

    // Oracle (P1-3): full mock-HTTP integration tests covering all 7 fleet host control-plane
    // subcommands (connect --once --autosync --repair, sync, repair, list, show, selftest, telemetry --push)
    // and desired-config watch target merging.
    #[test]
    fn oracle_all_7_host_control_plane_subcommands_wire_contracts() {
        use std::collections::HashMap;
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        use std::thread;

        let my_pid = std::process::id();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let origin = format!("http://127.0.0.1:{port}");

        // Expect 10 sequential requests across all 7 subcommands:
        //  1-3: connect --once --autosync --repair -> GET desired-config, POST checkin, POST telemetry
        //  4-5: sync -> GET desired-config, POST checkin
        //  6-7: repair -> GET desired-config, POST checkin
        //  8:   list -> GET /v1/hosts
        //  9:   show -> GET /v1/hosts/host-ctrl-1
        // 10:   selftest -> POST /v1/hosts/host-ctrl-1/selftest
        // 11:   telemetry --push -> POST /v1/hosts/host-ctrl-1/telemetry
        let handle = thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..11 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(&stream);
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let mut headers = HashMap::new();
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    let n = reader.read_line(&mut line).unwrap();
                    if n == 0 || line == "\r\n" || line == "\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        let kl = k.trim().to_ascii_lowercase();
                        let vv = v.trim().to_string();
                        if kl == "content-length" {
                            content_len = vv.parse().unwrap_or(0);
                        }
                        headers.insert(kl, vv);
                    }
                }
                let mut body_bytes = vec![0u8; content_len];
                if content_len > 0 {
                    reader.read_exact(&mut body_bytes).unwrap();
                }
                drop(reader);

                // Every control-plane request carries persisted host credentials headers.
                assert_eq!(
                    headers.get("authorization").map(String::as_str),
                    Some("Bearer ctrl_token_secret")
                );
                assert_eq!(
                    headers.get("x-fleet-client-id").map(String::as_str),
                    Some("mcpx_ctrl_cid")
                );
                assert_eq!(
                    headers.get("x-fleet-client-secret").map(String::as_str),
                    Some("ctrl_client_secret")
                );

                let body_str = String::from_utf8_lossy(&body_bytes).to_string();
                seen.push((method.clone(), path.clone()));

                let resp_body = match (method.as_str(), path.as_str()) {
                    ("GET", "/v1/hosts/host-ctrl-1/desired-config") => json!({
                        "ok": true,
                        "host_id": "host-ctrl-1",
                        "enabled": true,
                        "expected_capabilities": ["shell", "nonexistent_cap_xyz"],
                        "disallow_extra_capabilities": false,
                        "transports": [
                            { "id": "t1", "kind": "ssh_relay", "enabled": true, "priority": 1 }
                        ],
                        "sessions": [
                            { "watch_pid": my_pid, "watch_pname": "missing_session_proc_xyz" }
                        ],
                        "updated_at": "2026-12-31T20:00:00Z"
                    })
                    .to_string(),
                    ("POST", "/v1/hosts/host-ctrl-1/checkin") => {
                        let parsed: Value = serde_json::from_str(&body_str).unwrap();
                        assert_eq!(parsed["hostname"], "ctrl-host");
                        json!({
                            "ok": true,
                            "created": false,
                            "deduplicated": true,
                            "host": { "host_id": "host-ctrl-1", "hostname": "ctrl-host", "status": parsed["status"] },
                            "enrolled_pools": [],
                            "skipped_pools": [],
                            "warnings": []
                        })
                        .to_string()
                    }
                    ("POST", "/v1/hosts/host-ctrl-1/telemetry") => {
                        let parsed: Value = serde_json::from_str(&body_str).unwrap();
                        assert_eq!(parsed["host_id"], "host-ctrl-1");
                        assert!(parsed["top_memory"].is_array());
                        // On connect cycle (with desired-config watch merge), verify my_pid is alive!
                        let watched = parsed["watched_processes"].as_array().unwrap();
                        assert!(
                            watched.iter().any(|w| w["pid"] == my_pid && w["alive"] == true),
                            "watched_processes must include alive PID {my_pid}: {watched:?}"
                        );
                        json!({
                            "ok": true,
                            "host_id": "host-ctrl-1",
                            "telemetry_backend": "turso_hrana",
                            "captured_at": parsed["captured_at"]
                        })
                        .to_string()
                    }
                    ("GET", "/v1/hosts") => json!({
                        "ok": true,
                        "telemetry_backend": "turso_hrana",
                        "hosts": [
                            { "host_id": "host-ctrl-1", "hostname": "ctrl-host", "status": "online", "enabled": true, "capabilities": { "shell": {} } }
                        ]
                    })
                    .to_string(),
                    ("GET", "/v1/hosts/host-ctrl-1") => json!({
                        "ok": true,
                        "host": { "host_id": "host-ctrl-1", "hostname": "ctrl-host", "status": "online" },
                        "telemetry": { "captured_at": "2026-12-31T20:00:00Z", "cpu": { "total_util_pct": 12.5 }, "ram": { "used_pct": 45.0 }, "disk": { "used_pct": 30.0 } },
                        "telemetry_backend": "turso_hrana"
                    })
                    .to_string(),
                    ("POST", "/v1/hosts/host-ctrl-1/selftest") => {
                        let parsed: Value = serde_json::from_str(&body_str).unwrap();
                        assert_eq!(parsed["capability"], "builds");
                        json!({
                            "ok": true,
                            "host_id": "host-ctrl-1",
                            "results": [
                                { "capability": "builds", "ok": true, "transport_used": "cloudflare_tunnel", "latency_ms": 42, "detail": "ok", "tested_at": "2026-12-31T20:00:00Z" }
                            ]
                        })
                        .to_string()
                    }
                    other => panic!("unexpected mock request: {other:?}"),
                };

                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
                stream.flush().unwrap();
            }
            seen
        });

        let dir = std::env::temp_dir().join(format!("fleet-host-ctrl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cred_path = dir.join("credentials.json");
        save_credentials(
            &cred_path,
            &json!({
                "version": 1,
                "host_id": "host-ctrl-1",
                "hostname": "ctrl-host",
                "hosted_origin": origin,
                "client_id": "mcpx_ctrl_cid",
                "client_secret": "ctrl_client_secret",
                "access_token": "ctrl_token_secret",
            }),
        )
        .unwrap();

        let cred_s = cred_path.display().to_string();

        // 1. connect --once --autosync --repair
        let connect_out = execute_connect_loop(ConnectConfig {
            autosync: true,
            repair: true,
            interval_sec: 30,
            telemetry_interval_sec: 30,
            once: true,
            host_id_override: None,
            hosted_override: None,
            creds_override: Some(cred_path.clone()),
            watch_pids: vec![],
            watch_pnames: vec![],
            sample_ms: 25,
        })
        .expect("connect --once succeeds");
        assert_eq!(connect_out["ok"], true);
        assert_eq!(connect_out["desired_config_fetched"], true);
        assert_eq!(
            connect_out["repair_report"]["missing_capabilities"],
            json!(["nonexistent_cap_xyz"])
        );
        assert_eq!(
            connect_out["repair_report"]["recommended_status"],
            "degraded"
        );

        // 2. sync
        let sync_out = execute_sync_or_repair(false, None, None, Some(&cred_path)).unwrap();
        assert_eq!(sync_out["action"], "sync");

        // 3. repair
        let repair_out = execute_sync_or_repair(true, None, None, Some(&cred_path)).unwrap();
        assert_eq!(repair_out["action"], "repair");
        assert_eq!(repair_out["repair_report"]["healthy"], false);

        // 4. list
        let list_out = execute_list(None, Some(&cred_path)).unwrap();
        assert_eq!(list_out["hosts"].as_array().unwrap().len(), 1);

        // 5. show
        let show_out = execute_show("host-ctrl-1", None, Some(&cred_path)).unwrap();
        assert_eq!(show_out["host"]["host_id"], "host-ctrl-1");

        // 6. selftest
        let st_out =
            execute_selftest("host-ctrl-1", Some("builds"), None, Some(&cred_path)).unwrap();
        assert_eq!(st_out["results"][0]["ok"], true);

        // 7. telemetry --push (via CLI run() to also exercise argument parsing!)
        let rc = run(&[
            "telemetry".into(),
            "host-ctrl-1".into(),
            "--push".into(),
            "--credentials".into(),
            cred_s,
            "--watch-pid".into(),
            my_pid.to_string(),
            "--sample-ms".into(),
            "25".into(),
        ]);
        assert_eq!(rc, 0);

        let seen = handle.join().unwrap();
        assert_eq!(seen.len(), 11);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
