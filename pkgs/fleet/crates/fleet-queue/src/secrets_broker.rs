//! secrets-broker — resident Bitwarden Secrets Manager cache (code#5362).
//!
//! Fetches the vault's secrets ONCE per TTL via the `bws` CLI on the
//! laptop and serves them to token-authed local consumers, replacing the
//! per-secret `bws secret get` refresh that made hundreds of
//! repo-queue.py invocation pay 10-40 s. Binds the laptop tailnet IP
//! only; consumers reach it through the sandbox session proxy.
//!
//! Backend selection (#14151): this broker is Bitwarden-only by
//! decision. 1Password stays a client-chain-only source in the
//! fleet-secrets crate (`OpSource` with its own self-loaded
//! service-account token): a broker op backend would need a second
//! per-seat credential, a second refresh loop, and a merge rule for
//! names present in both vaults, while the client chain already
//! resolves the same names locally. The `/secrets` listing here
//! therefore never carries a 1Password-only name.
//!
//! Endpoints (header `X-Agent-Token` required except /health):
//!   GET /health        -> {ok, serving, secrets, last_refresh_unix,
//!                          last_refresh_leg, refreshing,
//!                          refresh_progress, oldest_secret_age_seconds}
//!                          | 503 while `serving` is false (no successful
//!                          refresh yet, #10868). `last_refresh_leg` is
//!                          the leg that served the last successful
//!                          refresh (`peer` | `upstream-delta` |
//!                          `upstream-full`, #13948 S5), null before
//!                          the first success. While a refresh is in
//!                          flight, refresh_progress is {started_unix,
//!                          fetched, total}; it is null when idle (#13081).
//!   GET /secrets       -> {names: [...]}
//!   GET /secrets?prefix=P -> {names: [...]} holding only names that
//!                          start with `P.` (#10358 D6); an empty
//!                          `prefix=` is refused (400). `&project=<id>`
//!                          (or alone) narrows further to names whose
//!                          recorded Bitwarden project is that id
//!                          (#10358 S3); an empty `project=` is a 400
//!   GET /secret/<name> -> {key, value, fetched_at_unix, age_seconds,
//!                          source} | 404 | 503 (not loaded yet)
//!   POST /put          -> one-store-node put escalation (#18693,
//!                          #13948 S5 §5.5): body {name, value}; the
//!                          broker dual-writes through its seat's
//!                          stores (Bitwarden commit first, then the
//!                          1Password mirror, both stamped) and
//!                          answers name-only outcome JSON —
//!                          {name, committed, propagation, stores,
//!                          pending_record} — never the value. A
//!                          committed put is installed into the
//!                          cache at once, so it reads back without
//!                          a refresh tick. Served only with
//!                          SECRETS_BROKER_PUT=1; unauthenticated
//!                          callers are refused by the pre-body gate
//!                          before either store is touched.
//!
//! Every cached value carries the time the broker last fetched it
//! from Bitwarden (#6767), and /secret/<name> exposes that age plus
//! the value's source (cache vs a just-now read-through), so a
//! rotation runbook can tell whether it is verifying the broker or
//! Bitwarden itself. A refresh validates the complete one-call list
//! before atomically replacing the cache; any failed or partial list
//! preserves the previous values and watermark (#5504). A rotation
//! therefore lands within one TTL of the edit, bounded and observable
//! via the exposed age.
//!
//! A miss on a loaded cache is not final: the broker reads through
//! to Bitwarden for that one name (single-flighted per name) and
//! serves what it finds, so a secret minted moments ago is visible
//! immediately instead of at the next TTL refresh (#6275).
//!
//! The heal contract (#13081): a supervisor that restarts this
//! broker on a health verdict (the sandbox init-ensure prelude is
//! the live one) must not restart it while a refresh is in flight
//! and making progress — `refreshing` true with a present
//! `refresh_progress` whose `fetched` count advances between
//! probes, or a `secrets` count that reaches `refresh_progress.total`
//! when the one-call list lands. A first refresh over the whole
//! vault is a single `bws secret list` (seconds, #13948 S1), so the
//! patience window is sized to one list call plus install — not to
//! hundreds of per-secret fetches. Restart is for a broker that is
//! absent, not refreshing and not serving, or still not serving
//! after that window with no progress inside it.
//!
//! Env: SECRETS_BROKER_BIND (default 100.99.113.103:4800),
//!      SECRETS_BROKER_SOCKET (Unix socket dual-bind, #6216; default
//!      ~/.config/secrets-broker/broker.sock via fleet-config),
//!      SECRETS_BROKER_TOKEN_FILE (default ~/.config/secrets-broker/token),
//!      SECRETS_BROKER_TLS_CERT_FILE + SECRETS_BROKER_TLS_KEY_FILE
//!      (optional PEM identity on TCP only; unset preserves plaintext;
//!      configured TCP dual-accepts TLS and Phase 0 plaintext), and
//!      SECRETS_BROKER_TLS_CLIENT_TRUST_STORE (optional active BT-2
//!      trust store; requests, but does not require, a verified
//!      broker-client leaf on TLS connections). Authenticated
//!      /health adds trust_bundle_clients (peer IP, presented version,
//!      last-seen and age); public health retains its historical payload.
//!      Presented is client-reported, not a server-verified validation claim.
//!      Client TLS adoption and local independent renewal remain separate;
//!      production enablement stays gated on #9155.
//!      SECRETS_BROKER_WATERMARK_FILE (default
//!      ~/.config/secrets-broker/watermark, #13948 S2),
//!      SECRETS_BROKER_CACHE_FILE (default
//!      ~/.config/secrets-broker/cache/last-good-cache.json; owner-only
//!      atomic snapshot of the last-good secret set, ChaCha20-Poly1305
//!      sealed under a key derived from the broker token — values are
//!      never written in the clear; a pre-sealing version-1 plaintext
//!      snapshot is still read once for migration and rewritten sealed
//!      on the next persist; override must be absolute),
//!      SECRETS_BROKER_TTL_S (default 900, minimum 30 — validated
//!      at startup, #5860),
//!      FLEET_BINARY_TRANSITION_LOCK_FILE (default
//!      ~/tools/.muse-binary-transition.lock; shared with the Muse
//!      binary keeper to exclude refresh during its gate/swap/health interval),
//!      SECRETS_BROKER_PUT (1/true enables POST /put, #18693; off
//!      by default — the operator enables it on the dual-store
//!      broker seat as the rollout step).
//!
//! S2 delta refresh (#13948 §5.1): each refresh is still the single
//! `bws secret list` call S1 landed, but entries are applied by
//! `revisionDate` against a durable watermark — the previous
//! successful refresh's start time minus WATERMARK_SKEW_S overlap,
//! persisted atomically to the watermark file and reloaded at
//! startup. Entries newer than the watermark are installed, the rest
//! are untouched, ids absent from the list are deleted. The
//! persisted watermark is the SINGLE quantity the peer chain
//! consumes (S3 exposes it, S4 compares and adopts it); no second
//! un-skewed timestamp exists.
//!
//! Socket self-heal (durability fix, 2026-12-10): a seat supervisor
//! that restarts the broker can unlink the UDS socket file while
//! this process still holds the listening socket — the file is then
//! gone for the rest of the process's life and every socket health
//! check fails against a healthy broker, which reads as "broker
//! down" and invites more restarts. When this process bound the
//! socket itself, a watchdog re-binds it if the file disappears; if
//! a live broker owns the path by then, the watchdog stands down.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

static CACHE_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static CACHE_PERSIST_LOCK: Mutex<()> = Mutex::new(());

/// One cached secret: its value plus when the broker last fetched
/// it from Bitwarden (#6767). The age is what lets a consumer (or a
/// rotation runbook) distinguish "the broker is serving a value N
/// seconds old" from "Bitwarden itself holds this value". The `id`
/// is the Bitwarden secret id from the last list that carried this
/// name; it is what deletion-by-id-diff compares (#13948 S2). A
/// read-through install (#6275) does not know the id, so it stores
/// an empty id, which the delta apply retains conservatively — an
/// unknown id can never prove absence.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct CachedSecret {
    id: String,
    value: String,
    fetched_at_unix: u64,
}

/// One complete cache snapshot, separate from the watermark-only file.
/// Secret values are sensitive and must only be written to a private
/// owner-readable state file.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct PersistedCache {
    version: u32,
    secrets: HashMap<String, CachedSecret>,
    projects: HashMap<String, String>,
    last_refresh: Option<u64>,
    last_refresh_leg: Option<String>,
}

/// On-disk envelope for a snapshot (cache file format version 2): the
/// `PersistedCache` JSON, ChaCha20-Poly1305 sealed under a key derived
/// from the broker token. The file never carries a value — or a name —
/// in the clear, so the snapshot is only readable by a process holding
/// the broker token, the same credential that already gates every
/// read. Sealing is the broker's own mechanism (ring, the crate's
/// crypto stack); the owner-only file/directory discipline below is
/// kept as the second layer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct SealedCacheFile {
    version: u32,
    sealed: String,
}

const SEALED_CACHE_FILE_VERSION: u32 = 2;

/// Derive the cache sealing key from the broker token. The domain
/// separator keeps this key independent of every other use of the
/// token (bearer auth compares the token itself, never a hash of it).
fn sealed_cache_key(token: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"fleet-secrets-broker sealed cache v2\0");
    hasher.update(token.as_bytes());
    hasher.finalize().into()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Seal a snapshot payload. Output is hex(nonce || ciphertext||tag)
/// with a fresh random nonce per seal.
fn seal_cache_payload(token: &str, plaintext: &[u8]) -> Result<String, String> {
    use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
    use ring::rand::{SecureRandom, SystemRandom};
    let key = sealed_cache_key(token);
    let unbound =
        UnboundKey::new(&CHACHA20_POLY1305, &key).map_err(|_| "cache key rejected".to_string())?;
    let key = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; 12];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| "cache nonce generation failed".to_string())?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut buffer = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut buffer)
        .map_err(|_| "cache seal failed".to_string())?;
    let mut out = nonce_bytes.to_vec();
    out.extend_from_slice(&buffer);
    Ok(hex_encode(&out))
}

/// Open a payload produced by `seal_cache_payload`. Any mismatch —
/// wrong token, tampered bytes, truncation — is an error, never a
/// partial plaintext.
fn open_cache_payload(token: &str, sealed_hex: &str) -> Result<Vec<u8>, String> {
    use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
    let raw = hex_decode(sealed_hex.trim()).ok_or("cache payload is not hex")?;
    if raw.len() <= 12 {
        return Err("cache payload too short".to_string());
    }
    let (nonce_bytes, ciphertext) = raw.split_at(12);
    let key = sealed_cache_key(token);
    let unbound =
        UnboundKey::new(&CHACHA20_POLY1305, &key).map_err(|_| "cache key rejected".to_string())?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::try_assume_unique_for_key(nonce_bytes)
        .map_err(|_| "cache nonce invalid".to_string())?;
    let mut buffer = ciphertext.to_vec();
    let plain = key
        .open_in_place(nonce, Aad::empty(), &mut buffer)
        .map_err(|_| "cache open failed (wrong token or tampered)".to_string())?;
    Ok(plain.to_vec())
}

/// One in-flight refresh's progress (#13081): the unix time it
/// started, the fetches completed so far (either outcome — a
/// completed fetch is forward motion through the list), and the
/// total the authoritative list carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RefreshProgress {
    started_unix: u64,
    fetched: usize,
    total: usize,
}

struct State {
    secrets: RwLock<HashMap<String, CachedSecret>>,
    /// The durable watermark of the last successful refresh (#13948
    /// S2). Also the `last_upstream_refresh_at` peers see (S3).
    last_refresh: RwLock<Option<u64>>,
    /// Whether the peer verbs are served (#13948 S3, §8). Off by
    /// default: with it off, /peer/status is an unknown route and the
    /// broker behaves as it did before S3.
    peer_status_enabled: bool,
    /// Trusted peer's HTTP base URL; sync remains dark unless the S3
    /// peer-status flag is enabled and this URL is configured.
    peer_url: Option<String>,
    peer_token: String,
    /// Whether the one-store-node put escalation is served
    /// (#18693, #13948 S5 §5.5). Off by default: with it off,
    /// POST /put is an unknown route and the broker behaves as it
    /// did before the escalation existed. Enabling it is the
    /// operator's rollout step; no code path enables it implicitly.
    put_enabled: bool,
    /// The dual-store writer a POST /put drives (#18693): on the
    /// laptop this is the seat's own fleet-config stores (Bitwarden
    /// primary + 1Password mirror, the pair `fleet secrets put`
    /// writes locally). `None` refuses the route with a 503 naming
    /// the missing writer — a broker never half-writes.
    put_writer: Option<Arc<dyn PutWriter>>,
    /// The most recent vault-refresh failure, cleared by the next
    /// successful refresh. Served on the not-loaded 503 so a client
    /// can see WHY the broker has no secrets (#10743) instead of
    /// retry-looping a bare "not loaded yet". Status-only text by
    /// construction (BwsRunner discipline): never vault material.
    last_refresh_error: RwLock<Option<String>>,
    /// Which leg served the last successful refresh (#13948 S5
    /// §5.4): `peer`, `upstream-delta`, or `upstream-full`. `None`
    /// before the first success. Survives failures (a failed refresh
    /// keeps the previous leg) and is published on /health and
    /// /peer/status so `fleet secrets refresh` can report it.
    last_refresh_leg: RwLock<Option<String>>,
    refreshing: RwLock<bool>,
    /// The in-flight refresh's progress (#13081): when it started,
    /// how many of the vault's fetches it has completed, and how
    /// many the authoritative list carries. Present only while a
    /// refresh is in flight; /health publishes it so a supervising
    /// heal can tell a slow-but-advancing refresh from a wedged
    /// one before it reaches for a restart.
    refresh_progress: RwLock<Option<RefreshProgress>>,
    /// In-flight read-through fetches, one gate per name (#6275):
    /// the first misser fetches from Bitwarden; concurrent missers
    /// for the same name wait on the gate instead of stampeding the
    /// vault with duplicate list+get pairs.
    inflight: Mutex<HashMap<String, Arc<FetchGate>>>,
    /// The Bitwarden project each cached name belongs to, from the
    /// `projectId` of the list entry that carried it (#10358 S3).
    /// A name absent here has an unknown project (a read-through
    /// install, or a listing without project ids): a `project=`
    /// listing never returns it, so a project-scoped caller sees
    /// only names proven to be in its project. Kept beside the
    /// cache, not inside it, so refresh/watermark semantics are
    /// untouched (#13948).
    projects: RwLock<HashMap<String, String>>,
    // Peer IP + presented version, not an authenticated client identity.
    trust_bundle_clients: Mutex<std::collections::BTreeMap<(std::net::IpAddr, Option<u32>), u64>>,
}

/// Restore a persisted cache into a fresh broker state.
fn restore_cache_snapshot(state: &Arc<State>, path: &std::path::Path) -> Result<bool, String> {
    let Some(snapshot) = read_cache_snapshot_file(path, &state.peer_token)? else {
        return Ok(false);
    };
    *state.secrets.write().unwrap() = snapshot.secrets;
    *state.projects.write().unwrap() = snapshot.projects;
    *state.last_refresh.write().unwrap() = snapshot.last_refresh;
    *state.last_refresh_leg.write().unwrap() = snapshot.last_refresh_leg;
    Ok(true)
}

/// Only authenticated TLS observations enter the inventory. Versions are
/// client-reported, never a server-verified claim about client validation.
fn handle_http(
    state: &Arc<State>,
    token: &str,
    req: &crate::uds_http::HttpRequest,
) -> (u16, Value) {
    if token_matches(req.header("X-Agent-Token"), token)
        && req.transport.kind == crate::uds_http::RequestTransportKind::TcpTls
        && let Some(ip) = req.transport.peer_ip
    {
        let mut versions = req
            .headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("X-Fleet-Trust-Bundle-Version"));
        let version = match (versions.next(), versions.next()) {
            (Some((_, raw)), None) => raw.parse::<u32>().ok().filter(|v| *v > 0),
            _ => None,
        };
        let now = now_unix();
        state
            .trust_bundle_clients
            .lock()
            .unwrap()
            .entry((ip, version))
            .and_modify(|seen| *seen = (*seen).max(now))
            .or_insert(now);
    }
    handle_request_with_body(
        state,
        token,
        &req.method,
        &req.target,
        req.header("X-Agent-Token"),
        &req.body,
    )
}

/// The outcome slot of one in-flight read-through fetch: the leader
/// stores its result and notifies; waiters clone the result out.
struct FetchGate {
    result: Mutex<Option<Result<Option<String>, String>>>,
    done: Condvar,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn bws_token() -> Option<String> {
    if let Ok(t) = std::env::var("BWS_ACCESS_TOKEN") {
        if !t.trim().is_empty() {
            return Some(t.trim().to_string());
        }
    }
    let home = crate::home::from_env().ok()?;
    for rel in [".config/bitwarden/access-token", ".config/bws/access-token"] {
        if let Ok(t) = std::fs::read_to_string(format!("{home}/{rel}")) {
            if !t.trim().is_empty() {
                return Some(t.trim().to_string());
            }
        }
    }
    None
}

/// Deadline for one `bws` child (#10871). A child that never returns
/// must fail its fetch, or its worker never finishes, the refresh's
/// join never returns, and the `refreshing` guard stays set forever.
const BWS_CHILD_TIMEOUT: Duration = Duration::from_secs(60);

/// Runs `bws` for the vault refresh, through the platform crate's
/// CommandRunner discipline (fleet-secrets, design §1): stdout on
/// success; on failure the error carries the exit status only —
/// never stderr, which could quote vault material. (The standalone
/// broker included a trimmed stderr excerpt in this log-only error;
/// the port deliberately adopts the stricter platform rule.)
struct BwsRunner {
    token: String,
    timeout: Duration,
}

impl fleet_secrets::CommandRunner for BwsRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
        // A bare `bws` spawn dies with NotFound when the broker was
        // launched under a stripped PATH (#10743); resolve through
        // the well-known install locations instead.
        let resolved;
        let program: &std::path::Path = if program == "bws" {
            resolved = fleet_secrets::resolve_bws_program();
            &resolved
        } else {
            std::path::Path::new(program)
        };
        let mut child = Command::new(program)
            .args(args)
            .env("BWS_ACCESS_TOKEN", &self.token)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("spawn failed: {}", e.kind()))?;
        let mut pipe = child.stdout.take();
        let reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(out) = pipe.as_mut() {
                let _ = std::io::Read::read_to_end(out, &mut buf);
            }
            buf
        });
        let deadline = std::time::Instant::now() + self.timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if std::time::Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("timed out after {}s", self.timeout.as_secs()));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => return Err(format!("wait failed: {}", e.kind())),
            }
        };
        let stdout = reader.join().unwrap_or_default();
        if !status.success() {
            return Err(status.to_string());
        }
        String::from_utf8(stdout).map_err(|_| "output not utf8".to_string())
    }
}

fn bws_run(args: &[&str], token: &str) -> Result<String, String> {
    let runner = BwsRunner {
        token: token.to_string(),
        timeout: BWS_CHILD_TIMEOUT,
    };
    bws_run_with(&runner, args)
}

fn bws_run_with(
    runner: &dyn fleet_secrets::CommandRunner,
    args: &[&str],
) -> Result<String, String> {
    runner
        .run("bws", args)
        .map_err(|e| format!("bws {} failed: {e}", args.join(" ")))
}

/// Parse and verify a peer's full-set payload. Project metadata is kept
/// beside the cache (S3), so a full S4 adoption must move it with the
/// corresponding names and values when project-scoped listings are enabled.
fn parse_peer_secrets(
    token: &str,
    rows: &[Value],
    expected_count: u64,
    expected_hash: &str,
) -> Result<(HashMap<String, CachedSecret>, HashMap<String, String>), String> {
    if rows.len() as u64 != expected_count {
        return Err("peer payload count does not match status".into());
    }
    let mut adopted = HashMap::with_capacity(rows.len());
    let mut projects = HashMap::with_capacity(rows.len());
    for row in rows {
        let name = row["name"].as_str().ok_or("peer secret missing name")?;
        let value = row["value"].as_str().ok_or("peer secret missing value")?;
        let id = row["id"].as_str().unwrap_or("");
        adopted.insert(
            name.to_string(),
            CachedSecret {
                id: id.to_string(),
                value: value.to_string(),
                fetched_at_unix: now_unix(),
            },
        );
        if let Some(project) = row["projectId"].as_str().filter(|p| !p.is_empty()) {
            projects.insert(name.to_string(), project.to_string());
        }
    }
    let (verified_hash, count) = keyed_set_hash(token, &adopted);
    if count as u64 != expected_count {
        return Err("peer payload contains duplicate secret names".into());
    }
    if verified_hash != expected_hash {
        return Err("peer payload hash did not match advertised status".into());
    }
    Ok((adopted, projects))
}

/// Ask the trusted peer for its keyed status, then pull its complete set
/// only when it is newer and differs. `Ok(None)` means use the upstream
/// delta/full fallback; `Ok(Some(n))` means the peer served this cycle.
fn peer_sync(state: &Arc<State>) -> Result<Option<usize>, String> {
    let started = std::time::Instant::now();
    if !state.peer_status_enabled {
        return Ok(None);
    }
    let Some(base) = state.peer_url.as_deref() else {
        return Ok(None);
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .into();
    let request = |path: &str| {
        agent
            .get(&format!("{base}{path}"))
            .header("X-Agent-Token", &state.peer_token)
            .call()
            .map_err(|e| format!("peer {path} request failed: {e}"))
    };
    let mut status = match request("/peer/status") {
        Ok(r) => r,
        Err(e) => {
            crate::log::info(
                "secrets-broker",
                &format!("peer unavailable; upstream fallback: {e}"),
            );
            return Ok(None);
        }
    };
    let body: Value = status
        .body_mut()
        .read_json()
        .map_err(|_| "peer status response invalid".to_string())?;
    let peer_hash = body["set_hash"]
        .as_str()
        .ok_or("peer status missing set hash")?;
    let peer_watermark = body["last_upstream_refresh_at"].as_u64();
    let local_watermark = *state.last_refresh.read().unwrap();
    let (local_hash, local_count) =
        keyed_set_hash(&state.peer_token, &state.secrets.read().unwrap());
    let peer_count = body["count"].as_u64().unwrap_or(0);
    if peer_hash == local_hash {
        // The set is already equal, so no payload is needed; advancing
        // the watermark still prevents a later stale peer from appearing
        // newer after this broker observes the peer's fresher state.
        if let Some(peer) = peer_watermark
            && local_watermark.is_none_or(|local| peer > local)
        {
            *state.last_refresh.write().unwrap() = Some(peer);
            if let Err(e) = persist_watermark(peer) {
                crate::log::info(
                    "secrets-broker",
                    &format!("synced peer watermark persist failed: {e}"),
                );
            }
        }
        crate::log::info(
            "secrets-broker",
            &format!(
                "peer sync: synced count {local_count}, hash {}, elapsed_ms {}",
                &local_hash[..12],
                started.elapsed().as_millis()
            ),
        );
        return Ok(Some(local_count));
    }
    if peer_watermark.is_none_or(|peer| local_watermark.is_some_and(|local| peer <= local)) {
        crate::log::info(
            "secrets-broker",
            &format!("peer stale or watermark unavailable (count {peer_count}); upstream fallback"),
        );
        return Ok(None);
    }
    let mut response = match request("/peer/secrets") {
        Ok(r) => r,
        Err(e) => {
            crate::log::info(
                "secrets-broker",
                &format!("peer pull failed; upstream fallback: {e}"),
            );
            return Ok(None);
        }
    };
    let payload: Value = response
        .body_mut()
        .read_json()
        .map_err(|_| "peer secrets response invalid".to_string())?;
    let rows = payload["secrets"]
        .as_array()
        .ok_or("peer secrets payload missing list")?;
    let (adopted, adopted_projects) =
        parse_peer_secrets(&state.peer_token, rows, peer_count, peer_hash)?;
    let count = adopted.len();
    let verified_hash = peer_hash;
    // Match the lock order used by upstream refresh and project-scoped
    // listing: project metadata first, then the cache itself.
    let mut projects = state.projects.write().unwrap();
    let mut secrets = state.secrets.write().unwrap();
    *projects = adopted_projects;
    *secrets = adopted;
    drop(secrets);
    drop(projects);
    let watermark = peer_watermark.unwrap();
    *state.last_refresh.write().unwrap() = Some(watermark);
    if let Err(e) = persist_watermark(watermark) {
        crate::log::info(
            "secrets-broker",
            &format!("peer adopted; watermark persist failed: {e}"),
        );
    }
    crate::log::info(
        "secrets-broker",
        &format!(
            "peer sync: adopted {count} secrets, hash {}, elapsed_ms {}",
            &verified_hash[..12],
            started.elapsed().as_millis()
        ),
    );
    Ok(Some(count))
}

/// One full vault refresh: one `bws secret list` call carrying values,
/// validated strictly, then installed atomically (#13948 S1).
fn refresh(state: &Arc<State>) -> Result<usize, String> {
    refresh_with_upstream(state, do_refresh)
}

/// Shared refresh coordinator with an injected upstream operation. Keeping
/// the operation boundary explicit lets tests prove that a failed fetch
/// leaves both the serving map and its persisted snapshot untouched.
fn refresh_with_upstream(
    state: &Arc<State>,
    upstream_refresh: impl FnOnce(&Arc<State>) -> Result<usize, String>,
) -> Result<usize, String> {
    let lock_path = shared_transition_lock_path()?;
    refresh_with_upstream_at_lock(state, upstream_refresh, &lock_path)
}

fn shared_transition_lock_path() -> Result<std::path::PathBuf, String> {
    if let Some(path) = std::env::var_os("FLEET_BINARY_TRANSITION_LOCK_FILE") {
        return Ok(std::path::PathBuf::from(path));
    }
    let home = crate::home::from_env().map_err(|error| error.to_string())?;
    Ok(std::path::PathBuf::from(home).join("tools/.muse-binary-transition.lock"))
}

#[cfg(unix)]
fn try_shared_transition_lock(path: &std::path::Path) -> Result<std::fs::File, String> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create transition-lock directory: {error}"))?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .mode(0o600)
        .open(path)
        .map_err(|error| format!("open transition lock: {error}"))?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::EWOULDBLOCK)
            || error.raw_os_error() == Some(libc::EAGAIN)
        {
            return Err("shared transition lock busy".into());
        }
        return Err(format!("acquire transition lock: {error}"));
    }
    Ok(file)
}

#[cfg(not(unix))]
fn try_shared_transition_lock(_path: &std::path::Path) -> Result<std::fs::File, String> {
    Err("shared transition locking requires Unix flock".into())
}

fn refresh_with_upstream_at_lock(
    state: &Arc<State>,
    upstream_refresh: impl FnOnce(&Arc<State>) -> Result<usize, String>,
    lock_path: &std::path::Path,
) -> Result<usize, String> {
    // Do not advertise a refresh until its shared admission lock is held.
    // A keeper holding the same lock may then trust refreshing=false and
    // complete its gate/swap/health interval without a refresh entering.
    let _transition_lock = try_shared_transition_lock(lock_path)?;
    {
        let mut r = state.refreshing.write().unwrap();
        if *r {
            return Err("refresh already in progress".into());
        }
        *r = true;
    }
    let (leg, result) = match peer_sync(state) {
        Ok(Some(count)) => (Some("peer"), Ok(count)),
        Ok(None) => {
            // The upstream leg the delta loop is about to take
            // (#13948 §5.1): a broker with no watermark yet does a
            // full apply, otherwise a delta apply. Read before the
            // refresh advances the watermark.
            let full = state.last_refresh.read().unwrap().is_none();
            let leg = if full {
                "upstream-full"
            } else {
                "upstream-delta"
            };
            (Some(leg), upstream_refresh(state))
        }
        Err(e) => (None, Err(e)),
    };
    // The refresh-error bookkeeping lives here, in the one shared
    // operation, so every caller records it — the background loop
    // AND the manual POST /refresh path, whose caller discards the
    // result (CodeRabbit review, #10757). The guard rejection
    // above returns before this point and never overwrites the
    // recorded error: a rejected overlap is not an attempt. The
    // serving leg advances only on success: a failed refresh keeps
    // the previous leg, so `refresh` never reports a leg that did
    // not serve.
    match &result {
        Ok(_) => {
            *state.last_refresh_error.write().unwrap() = None;
            *state.last_refresh_leg.write().unwrap() = leg.map(str::to_string);
            if let Err(error) = persist_cache_snapshot(state) {
                crate::log::info(
                    "secrets-broker",
                    &format!("last-good cache persist failed: {error}"),
                );
                *state.last_refresh_error.write().unwrap() =
                    Some("last-good cache persistence failed".to_string());
            }
        }
        Err(e) => *state.last_refresh_error.write().unwrap() = Some(e.clone()),
    }
    end_refresh_progress(state);
    *state.refreshing.write().unwrap() = false;
    result
}

/// Open the in-flight refresh's progress record (#13081): called
/// once the authoritative list has landed, so `total` is the real
/// vault size a heal sizes its patience against.
fn begin_refresh_progress(state: &Arc<State>, total: usize) {
    *state.refresh_progress.write().unwrap() = Some(RefreshProgress {
        started_unix: now_unix(),
        fetched: 0,
        total,
    });
}

/// Count one completed fetch against the in-flight refresh
/// (#13081). Either outcome counts: the fetch finished, so the
/// refresh is one step further through the list. A wedged refresh
/// is precisely one whose count stops moving.
fn note_refresh_fetch(state: &Arc<State>) {
    if let Some(p) = state.refresh_progress.write().unwrap().as_mut() {
        p.fetched += 1;
    }
}

/// Close the in-flight refresh's progress record (#13081): the
/// record exists only while a refresh is in flight, so a heal
/// never mistakes a finished refresh's final count for live
/// progress.
fn end_refresh_progress(state: &Arc<State>) {
    *state.refresh_progress.write().unwrap() = None;
}

/// Parse the `bws secret list` entries strictly: every entry must
/// carry a string `id`, `key`, and `value`. The list response is the
/// complete refresh payload, so any malformed entry fails the whole
/// parse before the cache is touched (#5504).
fn parse_list_entries(list: &Value) -> Result<Vec<(String, String, String)>, String> {
    let arr = list.as_array().ok_or("bws list is not an array")?;
    let mut items = Vec::with_capacity(arr.len());
    for (i, s) in arr.iter().enumerate() {
        let id = s
            .get("id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("bws list entry {i} has a missing or non-string id"))?;
        let key = s
            .get("key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("bws list entry {i} has a missing or non-string key"))?;
        let value = s
            .get("value")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("bws list entry {i} has a missing or non-string value"))?;
        items.push((id.to_string(), key.to_string(), value.to_string()));
    }
    Ok(items)
}

/// Skew overlap subtracted from the refresh start to form the
/// durable watermark (#13948 §5.1, Drew's "from maybe just before
/// the last refresh started"). A change timestamped during the
/// refresh window is never skipped: the next refresh's filter is
/// `revisionDate > watermark`, and the watermark sits a full skew
/// behind the start of the refresh that produced it, so an entry
/// revised mid-refresh still reads as newer. 60 s covers a whole
/// one-call list refresh (seconds, S1) with wide margin without
/// re-applying meaningful history on every tick.
pub const WATERMARK_SKEW_S: u64 = 60;

/// Default watermark file: alongside the broker token, under the
/// same `~/.config/secrets-broker` directory. Overridable with
/// `SECRETS_BROKER_WATERMARK_FILE` (tests point it at a temp dir).
fn watermark_file_path() -> Option<String> {
    if let Ok(p) = std::env::var("SECRETS_BROKER_WATERMARK_FILE") {
        if !p.trim().is_empty() {
            return Some(p);
        }
    }
    let home = crate::home::from_env().ok()?;
    Some(format!("{home}/.config/secrets-broker/watermark"))
}

/// Load the durable watermark written by the previous process, if
/// any. A missing or unreadable file is a cold start (full apply),
/// never a failure: re-applying the whole list is always safe, it
/// just costs one full install.
fn load_watermark() -> Option<u64> {
    let path = watermark_file_path()?;
    let raw = std::fs::read_to_string(&path).ok()?;
    raw.trim().parse::<u64>().ok()
}

/// Persist the watermark atomically (write-temp-then-rename), so a
/// broker killed mid-refresh restarts into the pre-refresh watermark
/// and pre-refresh set, never a torn file (#13948 S2, #5504). The
/// file carries a bare decimal unix time plus newline; it names no
/// secret and holds no vault material. Best-effort at the call site:
/// a persist failure is logged and the in-memory watermark still
/// advances — the next process start simply falls back to a full
/// apply, which is safe.
fn persist_watermark(watermark: u64) -> Result<(), String> {
    let path = watermark_file_path().ok_or("no watermark file path (HOME unset)")?;
    let tmp = format!("{path}.tmp-{}", std::process::id());
    std::fs::write(&tmp, format!("{watermark}\n"))
        .map_err(|e| format!("watermark write failed: {}", e.kind()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("watermark rename failed: {}", e.kind()))?;
    Ok(())
}

/// The last-good cache contains secret values, unlike the watermark.
/// Keep it beside the broker token and watermark, with an override for
/// tests and installations that use a non-default state directory.
fn cache_file_path() -> Result<std::path::PathBuf, String> {
    if let Ok(path) = std::env::var("SECRETS_BROKER_CACHE_FILE")
        && !path.trim().is_empty()
    {
        let path = std::path::PathBuf::from(path);
        if !path.is_absolute() {
            return Err("SECRETS_BROKER_CACHE_FILE must be an absolute path".to_string());
        }
        return Ok(path);
    }
    let home = crate::home::from_env().map_err(|_| "no cache path (HOME unset)".to_string())?;
    Ok(std::path::PathBuf::from(home).join(".config/secrets-broker/cache/last-good-cache.json"))
}

#[cfg(unix)]
fn set_owner_private_permissions(path: &std::path::Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .map_err(|error| format!("cache permission update failed: {}", error.kind()))
}

#[cfg(not(unix))]
fn set_owner_private_permissions(_path: &std::path::Path, _mode: u32) -> Result<(), String> {
    Ok(())
}

fn ensure_private_cache_directory(path: &std::path::Path) -> Result<(), String> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(path)
                .map_err(|error| format!("cache directory create failed: {}", error.kind()))?;
            set_owner_private_permissions(path, 0o700)?;
            std::fs::symlink_metadata(path)
                .map_err(|error| format!("cache directory metadata failed: {}", error.kind()))?
        }
        Err(error) => {
            return Err(format!("cache directory metadata failed: {}", error.kind()));
        }
    };
    if !metadata.file_type().is_dir() {
        return Err("cache parent is not a regular directory".to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("cache directory permissions are not owner-only".to_string());
        }
    }
    Ok(())
}

/// Decode cache file bytes into a snapshot. The sealed envelope
/// (format version 2) is the only form written now; a version-1
/// plaintext snapshot written by a pre-sealing build is still read —
/// once, for migration — and the next persist rewrites it sealed.
/// A snapshot is only valid complete: version 1 payload with a
/// successful-refresh watermark.
fn decode_cache_snapshot(bytes: &[u8], token: &str) -> Result<PersistedCache, String> {
    let snapshot = if let Ok(envelope) = serde_json::from_slice::<SealedCacheFile>(bytes) {
        if envelope.version != SEALED_CACHE_FILE_VERSION {
            return Err(format!(
                "unsupported sealed cache version {}",
                envelope.version
            ));
        }
        let plain = open_cache_payload(token, &envelope.sealed)?;
        serde_json::from_slice::<PersistedCache>(&plain).map_err(|error| {
            format!(
                "sealed cache decode failed at line {} column {}",
                error.line(),
                error.column()
            )
        })?
    } else {
        serde_json::from_slice::<PersistedCache>(bytes).map_err(|error| {
            format!(
                "cache decode failed at line {} column {}",
                error.line(),
                error.column()
            )
        })?
    };
    if snapshot.version != 1 {
        return Err(format!(
            "unsupported cache snapshot version {}",
            snapshot.version
        ));
    }
    if snapshot.last_refresh.is_none() {
        return Err("cache snapshot has no successful-refresh watermark".to_string());
    }
    Ok(snapshot)
}

/// Read a complete persisted snapshot. Missing or invalid state is a cold
/// start; a permissive or non-regular file is rejected rather than serving
/// secret material from an unexpected path.
fn read_cache_snapshot_file(
    path: &std::path::Path,
    token: &str,
) -> Result<Option<PersistedCache>, String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or("cache path has no parent directory")?;
    let parent_metadata = match std::fs::symlink_metadata(parent) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!("cache parent metadata failed: {}", error.kind()));
        }
    };
    if !parent_metadata.file_type().is_dir() {
        return Err("cache parent is not a regular directory".to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if parent_metadata.permissions().mode() & 0o077 != 0 {
            return Err("cache directory permissions are not owner-only".to_string());
        }
    }
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cache metadata read failed: {}", error.kind())),
    };
    if !metadata.file_type().is_file() {
        return Err("cache path is not a regular file".to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("cache file permissions are not owner-only".to_string());
        }
    }
    let bytes =
        std::fs::read(path).map_err(|error| format!("cache read failed: {}", error.kind()))?;
    Ok(Some(decode_cache_snapshot(&bytes, token)?))
}

/// Atomically write a complete snapshot. The temporary file is created
/// with owner-only access in the same private directory as the final file;
/// rename never exposes a partially written cache.
fn write_cache_snapshot_file(
    path: &std::path::Path,
    snapshot: &PersistedCache,
    token: &str,
) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or("cache path has no parent directory")?;
    ensure_private_cache_directory(parent)?;
    let inner =
        serde_json::to_vec(snapshot).map_err(|error| format!("cache encode failed: {error}"))?;
    let envelope = SealedCacheFile {
        version: SEALED_CACHE_FILE_VERSION,
        sealed: seal_cache_payload(token, &inner)?,
    };
    let bytes =
        serde_json::to_vec(&envelope).map_err(|error| format!("cache encode failed: {error}"))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("cache path has no utf8 filename")?;
    let sequence = CACHE_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".{name}.tmp-{}-{sequence}", std::process::id()));
    let write_result = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|error| format!("cache temp create failed: {}", error.kind()))?;
        file.write_all(&bytes)
            .map_err(|error| format!("cache temp write failed: {}", error.kind()))?;
        file.sync_all()
            .map_err(|error| format!("cache temp sync failed: {}", error.kind()))?;
        drop(file);
        std::fs::rename(&temporary, path)
            .map_err(|error| format!("cache atomic rename failed: {}", error.kind()))?;
        set_owner_private_permissions(path, 0o600)?;
        #[cfg(unix)]
        std::fs::File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|error| format!("cache directory sync failed: {}", error.kind()))?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    write_result
}

fn cache_snapshot(state: &State) -> PersistedCache {
    // Match the broker's project -> cache lock order and hold every
    // snapshot field stable until the clone is complete.
    let projects = state.projects.read().unwrap();
    let secrets = state.secrets.read().unwrap();
    let last_refresh = state.last_refresh.read().unwrap();
    let last_refresh_leg = state.last_refresh_leg.read().unwrap();
    PersistedCache {
        version: 1,
        secrets: secrets.clone(),
        projects: projects.clone(),
        last_refresh: *last_refresh,
        last_refresh_leg: last_refresh_leg.clone(),
    }
}

fn persist_cache_snapshot(state: &State) -> Result<(), String> {
    let _writer = CACHE_PERSIST_LOCK.lock().unwrap();
    let snapshot = cache_snapshot(state);
    if snapshot.last_refresh.is_none() {
        // A read-through or put before the first complete refresh is not
        // yet a full last-good set, so it must not seed a restart cache.
        return Ok(());
    }
    let path = cache_file_path()?;
    write_cache_snapshot_file(&path, &snapshot, &state.peer_token)
}

/// Parse an RFC 3339 timestamp (`bws secret list` `revisionDate`,
/// e.g. `2026-10-07T07:23:52.457179600Z`) to unix seconds, without a
/// date-time crate (none in the workspace). Accepts `Z` and numeric
/// `±HH:MM` offsets, with or without a fractional second part.
/// Returns `None` on any shape it does not recognise; callers treat
/// an unparseable stamp as "changed" (apply the entry), never as a
/// reason to skip it.
fn parse_rfc3339_unix(s: &str) -> Option<u64> {
    let s = s.trim();
    // RFC 3339 is ASCII-only. Reject anything else up front so the
    // byte slicing below (`split_at`, `&tail[1..3]`) can never hit a
    // non-char-boundary and panic on a malformed `revisionDate`
    // (#21001, issue: the function promises `None`, never a panic).
    if !s.is_ascii() {
        return None;
    }
    let (dt, offset_s): (&str, i64) =
        if let Some(z) = s.strip_suffix('Z').or_else(|| s.strip_suffix('z')) {
            (z, 0)
        } else if s.len() >= 6 {
            let (head, tail) = s.split_at(s.len() - 6);
            let (sign_b, hh, mm) = (tail.as_bytes()[0], &tail[1..3], &tail[4..6]);
            if (sign_b != b'+' && sign_b != b'-') || &tail[3..4] != ":" {
                return None;
            }
            let hh: i64 = hh.parse().ok()?;
            let mm: i64 = mm.parse().ok()?;
            let off = hh * 3600 + mm * 60;
            (head, if sign_b == b'+' { off } else { -off })
        } else {
            return None;
        };
    let (date, time) = dt.split_once('T').or_else(|| dt.split_once('t'))?;
    let d: Vec<&str> = date.split('-').collect();
    let (y, mo, d): (i64, i64, i64) = match d.as_slice() {
        [y, mo, d] => (y.parse().ok()?, mo.parse().ok()?, d.parse().ok()?),
        _ => return None,
    };
    let time = time.split('.').next()?;
    let t: Vec<&str> = time.split(':').collect();
    let (h, mi, se): (i64, i64, i64) = match t.as_slice() {
        [h, mi, se] => (h.parse().ok()?, mi.parse().ok()?, se.parse().ok()?),
        _ => return None,
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 60 {
        return None;
    }
    // days_from_civil (Howard Hinnant): days since 1970-01-01.
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let secs = days * 86400 + h * 3600 + mi * 60 + se - offset_s;
    u64::try_from(secs).ok()
}

/// One `bws secret list` entry's revision stamp, if present and
/// parseable. A missing or unparseable `revisionDate` is NOT a
/// validation failure — the entry is applied conservatively (it may
/// have changed; skipping it would risk serving stale). Only
/// id/key/value strictness can fail a refresh (#5504).
fn entry_revision_unix(entry: &Value) -> Option<u64> {
    entry
        .get("revisionDate")
        .and_then(|v| v.as_str())
        .and_then(parse_rfc3339_unix)
}

/// A fully validated list entry plus its revision stamp (None =
/// missing/unparseable, apply conservatively).
type DeltaEntry = (String, String, String, Option<u64>);

/// Validate the whole list strictly (id/key/value, #5504) and attach
/// each entry's revision stamp. Any malformed entry fails the whole
/// parse before the cache is touched.
fn parse_delta_entries(list: &Value) -> Result<Vec<DeltaEntry>, String> {
    let items = parse_list_entries(list)?;
    let arr = list.as_array().ok_or("bws list is not an array")?;
    Ok(items
        .into_iter()
        .zip(arr.iter())
        .map(|((id, key, value), raw)| (id, key, value, entry_revision_unix(raw)))
        .collect())
}

/// The outcome of one delta apply: how many listed entries were
/// installed, how many cached names were evicted by the id-set diff,
/// and the total the cache holds now. Logged by the refresh loop as
/// names/counts only — never values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DeltaOutcome {
    applied: usize,
    deleted: usize,
    total: usize,
}

/// Apply one validated list as a delta against `watermark`
/// (#13948 §5.1): entries with `revisionDate` after the watermark —
/// or with no parseable stamp — are installed; every other entry is
/// untouched (its cached value AND its fetch time survive); ids
/// absent from the list are deleted locally. `watermark == None` is
/// the cold-start full load: every entry is installed.
///
/// Atomicity: the new map is built entirely from the read lock's
/// snapshot plus the validated entries, then swapped in under one
/// write lock together with the watermark advance. A failed or
/// partial list never reaches this function, so it can never evict
/// (#5504); a broker killed before the swap restarts into the
/// pre-refresh set and watermark.
fn apply_delta_refresh(
    state: &Arc<State>,
    entries: &[DeltaEntry],
    watermark: Option<u64>,
    fetched_at_unix: u64,
    watermark_new: u64,
) -> DeltaOutcome {
    let listed_keys: std::collections::HashSet<&str> =
        entries.iter().map(|(_, key, _, _)| key.as_str()).collect();
    let old = state.secrets.read().unwrap();
    let mut next: HashMap<String, CachedSecret> = HashMap::with_capacity(entries.len());
    let mut applied = 0usize;
    for (id, key, value, rev) in entries {
        let changed = match (watermark, rev) {
            (None, _) => true,
            (_, None) => true,
            (Some(wm), Some(r)) => *r > wm,
        };
        if changed {
            applied += 1;
            next.insert(
                key.clone(),
                CachedSecret {
                    id: id.clone(),
                    value: value.clone(),
                    fetched_at_unix,
                },
            );
        } else if let Some(kept) = old.get(key) {
            next.insert(key.clone(), kept.clone());
        } else {
            // Below-or-at the watermark but not previously cached
            // (e.g. evicted read-through, or a first refresh racing
            // a concurrent read-through): install it — the listing
            // is authoritative for the value it carries.
            applied += 1;
            next.insert(
                key.clone(),
                CachedSecret {
                    id: id.clone(),
                    value: value.clone(),
                    fetched_at_unix,
                },
            );
        }
    }
    // Deletion by id-set diff: a cached NAME the authoritative list
    // no longer carries is dropped when its Bitwarden id is known
    // (hence provably absent — the id set is the existence proof) and
    // retained when its id is unknown (read-through installs with no
    // recorded id: absence cannot be proven for them, and the next
    // refresh carrying their name normalises them).
    for (key, kept) in old.iter() {
        if listed_keys.contains(key.as_str()) {
            continue;
        }
        if kept.id.is_empty() {
            next.insert(key.clone(), kept.clone());
        }
    }
    // Evicted names: cached before, gone now.
    let deleted = old.keys().filter(|k| !next.contains_key(*k)).count();
    let total = next.len();
    drop(old);
    *state.secrets.write().unwrap() = next;
    // The persisted watermark is the SINGLE quantity the peer chain
    // consumes (S3 exposes it as `last_upstream_refresh_at`, S4
    // compares and adopts it): refresh-start minus the skew overlap.
    // No second un-skewed timestamp is kept for peer comparison.
    *state.last_refresh.write().unwrap() = Some(watermark_new);
    DeltaOutcome {
        applied,
        deleted,
        total,
    }
}
/// Resolve one key to its id in a `bws secret list` payload.
/// Ok(None) is a definite "not in the vault"; a key-matching entry
/// whose id is missing or non-string is a source failure (Err), not
/// an absence (#6568) — reporting it as not-in-vault would send
/// consumers a 404 for a secret that exists.
fn resolve_list_id(list: &Value, name: &str) -> Result<Option<String>, String> {
    let arr = list.as_array().ok_or("bws list is not an array")?;
    for s in arr {
        if s.get("key").and_then(|k| k.as_str()) == Some(name) {
            return match s.get("id").and_then(|i| i.as_str()) {
                Some(id) => Ok(Some(id.to_string())),
                None => Err(format!(
                    "bws list entry for key {name:?} has a missing or non-string id"
                )),
            };
        }
    }
    Ok(None)
}

fn do_refresh(state: &Arc<State>) -> Result<usize, String> {
    let started = std::time::Instant::now();
    // The watermark is the START of the last successful refresh minus
    // the skew overlap (#13948 §5.1): record the start before the one
    // `bws secret list` call lands, so a change timestamped during
    // the refresh window still reads as newer on the next tick.
    let started_unix = now_unix();
    let watermark = *state.last_refresh.read().unwrap();
    let token = bws_token().ok_or("no Bitwarden access token available")?;
    let list_raw = bws_run(&["secret", "list", "-o", "json"], &token);
    do_refresh_from_list(state, started, started_unix, watermark, list_raw)
}

fn do_refresh_from_list(
    state: &Arc<State>,
    started: std::time::Instant,
    started_unix: u64,
    watermark: Option<u64>,
    list_raw: Result<String, String>,
) -> Result<usize, String> {
    let list_raw = list_raw?;
    let list: Value =
        serde_json::from_str(&list_raw).map_err(|e| format!("bws list not json: {e}"))?;
    let entries = parse_delta_entries(&list)?;
    let total = entries.len();
    // The complete list (including values) has landed and validated.
    // No cache mutation happens until validation is complete, so a
    // partial/failed list leaves the previous cache and watermark
    // untouched (#5504).
    begin_refresh_progress(state, total);
    for _ in 0..total {
        note_refresh_fetch(state);
    }
    let fetched_at_unix = now_unix();
    let watermark_new = started_unix.saturating_sub(WATERMARK_SKEW_S);
    let outcome = apply_delta_refresh(state, &entries, watermark, fetched_at_unix, watermark_new);
    // #10358 S3: record each listed name's project from the same
    // validated list, then drop project records for names the cache
    // no longer holds. A listed entry without a string `projectId`
    // clears any stale record — its project is unknown, and a
    // `project=` listing must not claim it.
    if let Some(arr) = list.as_array() {
        let mut projects = state.projects.write().unwrap();
        for entry in arr {
            let (Some(key), project) = (
                entry.get("key").and_then(|v| v.as_str()),
                entry.get("projectId").and_then(|v| v.as_str()),
            ) else {
                continue;
            };
            match project {
                Some(p) if !p.is_empty() => {
                    projects.insert(key.to_string(), p.to_string());
                }
                _ => {
                    projects.remove(key);
                }
            }
        }
        let cached = state.secrets.read().unwrap();
        projects.retain(|name, _| cached.contains_key(name));
    }
    // Durability is best-effort after a successful apply: the
    // in-memory watermark has already advanced, and a persist failure
    // merely degrades the next process start to a full apply (safe).
    if let Err(e) = persist_watermark(watermark_new) {
        crate::log::info("secrets-broker", &format!("watermark persist failed: {e}"));
    } else {
        let leg = if watermark.is_none() {
            "upstream-full"
        } else {
            "upstream-delta"
        };
        crate::log::info(
            "secrets-broker",
            &format!(
                "{leg}: applied {} of {}, deleted {}, total {}, elapsed_ms {}",
                outcome.applied,
                total,
                outcome.deleted,
                outcome.total,
                started.elapsed().as_millis()
            ),
        );
    }
    Ok(outcome.total)
}

/// Atomically replace the cache with one fully validated list result.
/// Cold-start/full-load install path and the S1 back-compat seam:
/// failed or partial list results never reach this function,
/// preserving the prior cache and `last_refresh` (#5504). The
/// recorded `now` is the watermark the caller computed
/// (refresh-start minus skew); tests pass fixed times through.
fn install_list_refresh(state: &Arc<State>, items: &[(String, String, String)], now: u64) -> usize {
    let fetched_at_unix = now;
    let secrets = items
        .iter()
        .map(|(id, key, value)| {
            (
                key.clone(),
                CachedSecret {
                    id: id.clone(),
                    value: value.clone(),
                    fetched_at_unix,
                },
            )
        })
        .collect::<HashMap<_, _>>();
    let total = secrets.len();
    *state.secrets.write().unwrap() = secrets;
    *state.last_refresh.write().unwrap() = Some(now);
    total
}

/// Validate a complete list before applying it. Keeping parsing and
/// install behind this seam lets the regression test prove malformed
/// list payloads are non-mutating, not merely rejected by the parser.
#[cfg(test)]
fn apply_list_refresh(state: &Arc<State>, list: &Value, now: u64) -> Result<usize, String> {
    let items = parse_list_entries(list)?;
    Ok(install_list_refresh(state, &items, now))
}

fn configured_bws_project_id() -> Option<String> {
    let config = fleet_config::Config::load().unwrap_or_default();
    let clean = |value: Option<String>| {
        value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    clean(std::env::var("FLEET_BWS_PROJECT_ID").ok())
        .or_else(|| clean(config.secrets.bws_project_id))
}

fn resolve_id_from_bws_list(
    runner: &dyn fleet_secrets::CommandRunner,
    args: &[&str],
    name: &str,
) -> Result<Option<String>, String> {
    let list_raw = bws_run_with(runner, args)?;
    let list: Value =
        serde_json::from_str(&list_raw).map_err(|e| format!("bws list not json: {e}"))?;
    resolve_list_id(&list, name)
}

/// Resolve the key to its id, then fetch its value for a single cache
/// miss (#6275). The configured write project is the first probe: new
/// secrets minted through Fleet land there, and `bws secret list
/// <project-id>` avoids downloading every vault secret. If the name is
/// not in that project, retain the existing cross-project behavior by
/// checking the full list before declaring it absent. A failed targeted
/// probe is a source failure, never evidence of absence.
fn fetch_one_with_runner(
    name: &str,
    project_id: Option<&str>,
    runner: &dyn fleet_secrets::CommandRunner,
) -> Result<Option<String>, String> {
    let id = if let Some(project_id) = project_id {
        let project_args = ["secret", "list", project_id, "-o", "json"];
        match resolve_id_from_bws_list(runner, &project_args, name)? {
            Some(id) => Some(id),
            None => resolve_id_from_bws_list(runner, &["secret", "list", "-o", "json"], name)?,
        }
    } else {
        resolve_id_from_bws_list(runner, &["secret", "list", "-o", "json"], name)?
    };
    let Some(id) = id else {
        return Ok(None);
    };
    let got_raw = bws_run_with(runner, &["secret", "get", &id, "-o", "json"])?;
    let got: Value =
        serde_json::from_str(&got_raw).map_err(|e| format!("bws get not json: {e}"))?;
    match got.get("value").and_then(|v| v.as_str()) {
        Some(v) => Ok(Some(v.to_string())),
        None => Err("bws get response has no string value".to_string()),
    }
}

fn fetch_one(name: &str) -> Result<Option<String>, String> {
    let token = bws_token().ok_or("no Bitwarden access token available")?;
    let runner = BwsRunner {
        token,
        timeout: BWS_CHILD_TIMEOUT,
    };
    fetch_one_with_runner(name, configured_bws_project_id().as_deref(), &runner)
}

/// Read-through on a cache miss (#6275; Drew 2026-11-05: "broker
/// should go get the secret pass through"): fetch the one name from
/// Bitwarden and install it in the cache, so a just-minted secret
/// resolves immediately. Only the fetch's success is cached — a
/// not-found or a failure is returned but never installed, so the
/// next miss retries against the source.
fn fetch_through(state: &Arc<State>, name: &str) -> Result<Option<String>, String> {
    fetch_through_with(state, name, &fetch_one)
}

fn fetch_through_with(
    state: &Arc<State>,
    name: &str,
    fetch: &dyn Fn(&str) -> Result<Option<String>, String>,
) -> Result<Option<String>, String> {
    // A refresh (or an earlier fetch) may have landed the value
    // since the caller missed.
    if let Some(c) = state.secrets.read().unwrap().get(name) {
        return Ok(Some(c.value.clone()));
    }
    // Join the in-flight fetch for this name, or become its leader.
    let (gate, leader) = {
        let mut inflight = state.inflight.lock().unwrap();
        match inflight.get(name) {
            Some(g) => (Arc::clone(g), false),
            None => {
                let g = Arc::new(FetchGate {
                    result: Mutex::new(None),
                    done: Condvar::new(),
                });
                inflight.insert(name.to_string(), Arc::clone(&g));
                (g, true)
            }
        }
    };
    if !leader {
        let mut result = gate.result.lock().unwrap();
        while result.is_none() {
            result = gate.done.wait(result).unwrap();
        }
        return result.clone().unwrap();
    }
    let result = fetch(name);
    match &result {
        Ok(Some(v)) => {
            state.secrets.write().unwrap().insert(
                name.to_string(),
                CachedSecret {
                    // Read-through knows the value but not the id
                    // (fetch_one resolves it internally and drops
                    // it): empty id, retained conservatively by the
                    // delta's id-set diff until a list carries it.
                    id: String::new(),
                    value: v.clone(),
                    fetched_at_unix: now_unix(),
                },
            );
            if let Err(error) = persist_cache_snapshot(state) {
                crate::log::info(
                    "secrets-broker",
                    &format!("last-good cache persist after read-through failed: {error}"),
                );
            }
            crate::log::info(
                "secrets-broker",
                &format!("read-through: fetched {name:?} from Bitwarden on a cache miss"),
            );
        }
        Ok(None) => crate::log::info(
            "secrets-broker",
            &format!("read-through: {name:?} is not in Bitwarden"),
        ),
        Err(e) => crate::log::info(
            "secrets-broker",
            &format!("read-through: fetch of {name:?} failed: {e}"),
        ),
    }
    *gate.result.lock().unwrap() = Some(result.clone());
    gate.done.notify_all();
    state.inflight.lock().unwrap().remove(name);
    result
}

/// HMAC-SHA256 (RFC 2104) over sha2, which fleet-queue already
/// depends on; no extra crate for one keyed hash.
fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        let mut h = Sha256::new();
        h.update(key);
        block[..32].copy_from_slice(&h.finalize());
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let ipad: Vec<u8> = block.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = block.iter().map(|b| b ^ 0x5c).collect();
    let mut inner = Sha256::new();
    inner.update(&ipad);
    inner.update(msg);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(&opad);
    outer.update(&inner);
    let mut out = [0u8; 32];
    out.copy_from_slice(&outer.finalize());
    out
}

/// Keyed whole-set hash (#13948 §5.3): names sorted, each (name,
/// value) pair HMAC'd under the peer token, the pair hashes
/// concatenated in name order and HMAC'd again. Keyed, so a leaked
/// set hash does not let an attacker test low-entropy values offline.
/// Returns the hex digest and the number of secrets it covers.
fn keyed_set_hash(token: &str, secrets: &HashMap<String, CachedSecret>) -> (String, usize) {
    let mut names: Vec<&String> = secrets.keys().collect();
    names.sort();
    let mut pairs = Vec::with_capacity(names.len() * 32);
    for name in &names {
        let mut msg = name.as_bytes().to_vec();
        msg.push(0);
        msg.extend_from_slice(secrets[*name].value.as_bytes());
        pairs.extend_from_slice(&hmac_sha256(token.as_bytes(), &msg));
    }
    let set = hmac_sha256(token.as_bytes(), &pairs);
    let hex: String = set.iter().map(|b| format!("{b:02x}")).collect();
    (hex, names.len())
}
fn token_matches(provided: Option<&str>, expected: &str) -> bool {
    // #6320 defence in depth: an empty expected token never authenticates,
    // not even against an empty X-Agent-Token header.
    if expected.is_empty() {
        return false;
    }
    provided.map(|v| v == expected).unwrap_or(false)
}

/// Pre-body gate for the broker transports (#6515, PR #6514 thread
/// 4492609604). Oracle: an unauthorized or oversized request is
/// refused from its headers alone, before a single body byte is
/// read. Returns the refusal to send, or `None` to proceed to the
/// body. The only unauthenticated route is the health probe,
/// mirroring `handle_request`.
fn pre_body_refusal(
    method: &str,
    target: &str,
    provided_token: Option<&str>,
    token: &str,
    content_length: Option<u64>,
) -> Option<(u16, Value)> {
    let path = target.split('?').next().unwrap_or("");
    if method == "GET" && path == "/health" {
        return None;
    }
    if !token_matches(provided_token, token) {
        return Some((401, json!({"error": "unauthorized"})));
    }
    if let Some(n) = content_length {
        if n > crate::uds_http::MAX_BODY_BYTES as u64 {
            return Some((413, json!({"error": "request body too large"})));
        }
    }
    None
}

/// The dual-store writer a broker `POST /put` drives (#18693): one
/// call performs the stamped dual write of [`fleet_secrets::dual_put`]
/// (Bitwarden primary is the commit point, 1Password the mirror).
/// The seam the /put tests drive with a fake writer. Errors are
/// value-free by the platform discipline (SecretError shapes carry
/// store names and statuses, never values).
trait PutWriter: Send + Sync {
    fn put(&self, name: &str, value: &str) -> Result<fleet_secrets::PutReport, String>;
}

/// The production put writer: the broker seat's own fleet-config
/// stores, resolved fresh per call so a seat provisioned after the
/// broker started still writes. A seat missing either store refuses
/// by name — the escalation exists precisely for nodes that hold
/// only one store, and this broker must hold both.
struct ConfigPutWriter;

impl PutWriter for ConfigPutWriter {
    fn put(&self, name: &str, value: &str) -> Result<fleet_secrets::PutReport, String> {
        let config = fleet_config::Config::load().unwrap_or_default();
        let primary = fleet_secrets::BwsStore::from_config(&config).ok_or_else(|| {
            "dual-store writer unavailable: no Bitwarden project is configured on this broker seat"
                .to_string()
        })?;
        let mirror =
            fleet_secrets::OpStore::from_config_or_discovery(&config).ok_or_else(|| {
                "dual-store writer unavailable: no 1Password vault resolves on this broker seat"
                    .to_string()
            })?;
        fleet_secrets::dual_put(&primary, &mirror, name, value).map_err(|e| e.to_string())
    }
}

/// Parse a `POST /put` body (#18693): exactly `{name, value}`, both
/// non-empty strings. Anything else is a 400 whose text names the
/// shape, never the content — a refused body is not echoed.
fn parse_put_body(body: &[u8]) -> Result<(String, String), &'static str> {
    let parsed: Value =
        serde_json::from_slice(body).map_err(|_| "put body must be a JSON object")?;
    let name = parsed
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("put body needs a non-empty string \"name\"")?;
    let value = parsed
        .get("value")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("put body needs a non-empty string \"value\"")?;
    Ok((name.to_string(), value.to_string()))
}

/// Handle an authenticated `POST /put` (#18693): dual-write through
/// the state's writer, install a committed write into the cache so
/// it reads back without a refresh tick, and answer the name-only
/// outcome. Statuses: 200 when the primary committed (propagation
/// complete or pending), 400 for a malformed body, 502 when the
/// primary write failed (nothing landed), 503 when this broker has
/// no writer. The audit line and every response field carry names,
/// store kinds and counts only — never the value.
fn handle_put(state: &Arc<State>, body: &[u8]) -> (u16, Value) {
    let (name, value) = match parse_put_body(body) {
        Ok(pair) => pair,
        Err(message) => return (400, json!({"error": message})),
    };
    let writer = match &state.put_writer {
        Some(writer) => Arc::clone(writer),
        None => {
            return (
                503,
                json!({"error": "put writer not configured on this broker"}),
            );
        }
    };
    match writer.put(&name, &value) {
        Ok(report) => {
            // The primary committed (dual_put only returns Ok past
            // the primary write): serve the new value from cache at
            // once. The id is unknown until the next list refresh —
            // the empty id a read-through install also carries, so
            // the delta apply can never read it as an absence proof.
            let previous_id = state
                .secrets
                .read()
                .unwrap()
                .get(&name)
                .map(|c| c.id.clone())
                .unwrap_or_default();
            state.secrets.write().unwrap().insert(
                name.clone(),
                CachedSecret {
                    id: previous_id,
                    value,
                    fetched_at_unix: now_unix(),
                },
            );
            if let Err(error) = persist_cache_snapshot(state) {
                crate::log::info(
                    "secrets-broker",
                    &format!("last-good cache persist after put failed: {error}"),
                );
            }
            if report.both_landed() {
                crate::log::info(
                    "secrets-broker",
                    &format!("put {name}: committed, propagation complete"),
                );
                (
                    200,
                    json!({
                        "name": name,
                        "committed": true,
                        "propagation": "complete",
                        "stores": {"bitwarden": "ok", "1password": "ok"},
                        "pending_record": false,
                    }),
                )
            } else {
                let (failed_kind, detail) = report
                    .failed
                    .clone()
                    .unwrap_or_else(|| ("1password", "unknown failure".to_string()));
                let pending_left = matches!(report.pending_record, Some(Ok(())));
                crate::log::info(
                    "secrets-broker",
                    &format!("put {name}: committed, propagation pending ({failed_kind} failed)"),
                );
                (
                    200,
                    json!({
                        "name": name,
                        "committed": true,
                        "propagation": "pending",
                        "stores": {"bitwarden": "ok", failed_kind: "failed"},
                        "failed_store": failed_kind,
                        "detail": detail,
                        "pending_record": pending_left,
                    }),
                )
            }
        }
        Err(detail) => {
            crate::log::info(
                "secrets-broker",
                &format!("put {name}: refused before commit ({detail})"),
            );
            (502, json!({"error": detail}))
        }
    }
}

/// Transport-agnostic request handling (#6216): the TCP loop adapts
/// tiny_http requests to this function and the UDS loop adapts
/// Unix-socket requests; routes and auth are identical on both
/// transports by construction. Returns (status, JSON body). The
/// request body is part of the shared shape: POST /refresh ignores
/// its body; POST /put (#18693) is the one route that reads it.
fn handle_request(
    state: &Arc<State>,
    token: &str,
    method: &str,
    url: &str,
    provided_token: Option<&str>,
) -> (u16, Value) {
    handle_request_with_body(state, token, method, url, provided_token, &[])
}

fn handle_request_with_body(
    state: &Arc<State>,
    token: &str,
    method: &str,
    url: &str,
    provided_token: Option<&str>,
    body: &[u8],
) -> (u16, Value) {
    handle_request_with_body_and_readthrough(
        state,
        token,
        method,
        url,
        provided_token,
        body,
        &fetch_through,
    )
}

fn handle_request_with_body_and_readthrough(
    state: &Arc<State>,
    token: &str,
    method: &str,
    url: &str,
    provided_token: Option<&str>,
    body: &[u8],
    readthrough: &dyn Fn(&Arc<State>, &str) -> Result<Option<String>, String>,
) -> (u16, Value) {
    let path = url.split('?').next().unwrap_or("").to_string();
    if method == "GET" && path == "/health" {
        let now = now_unix();
        let oldest_secret_age_seconds = state
            .secrets
            .read()
            .unwrap()
            .values()
            .map(|c| now.saturating_sub(c.fetched_at_unix))
            .max();
        let last_refresh_unix = state.last_refresh.read().unwrap().clone();
        let serving = last_refresh_unix.is_some();
        // The in-flight refresh's progress (#13081): an object
        // while a refresh is running, null when idle, so a heal
        // reading this body can apply the refreshing-aware
        // patience rule instead of a bare not-serving verdict.
        let refresh_progress = state.refresh_progress.read().unwrap().map(|p| {
            json!({
                "started_unix": p.started_unix,
                "fetched": p.fetched,
                "total": p.total,
            })
        });
        let mut body = json!({
            "ok": serving,
            "serving": serving,
            "secrets": state.secrets.read().unwrap().len(),
            "last_refresh_unix": last_refresh_unix,
            "last_refresh_leg": *state.last_refresh_leg.read().unwrap(),
            "refreshing": *state.refreshing.read().unwrap(),
            "refresh_progress": refresh_progress,
            "oldest_secret_age_seconds": oldest_secret_age_seconds,
        });
        if token_matches(provided_token, token) {
            body["trust_bundle_clients"] = Value::Array(state.trust_bundle_clients.lock().unwrap()
                .iter().map(|((ip, version), seen)| json!({
                    "client_ip": ip.to_string(),
                    "trust_bundle_version": version,
                    "version_status": if version.is_some() { "presented" } else { "unverified" },
                    "last_seen_unix": seen,
                    "age_seconds": now.saturating_sub(*seen),
                })).collect());
        }
        (if serving { 200 } else { 503 }, body)
    } else if !token_matches(provided_token, token) {
        (401, json!({"error": "unauthorized"}))
    } else if method == "GET" && path == "/secrets" {
        // #10358 D6: a scoped caller sends `?prefix=P` and is answered
        // only the cached names under `P.`, so unscoped names never
        // cross the socket to it. The cache itself is unchanged.
        // #10358 S3 (D8): `?project=<id>` beside it answers only names
        // whose recorded Bitwarden project is that id; a name with no
        // recorded project is never claimed by a project filter.
        let lead = match secrets_list_prefix(url) {
            Ok(None) => None,
            Ok(Some(prefix)) => Some(format!("{prefix}.")),
            Err(message) => return (400, json!({"error": message})),
        };
        let project = match secrets_list_project(url) {
            Ok(project) => project,
            Err(message) => return (400, json!({"error": message})),
        };
        let projects = state.projects.read().unwrap();
        let mut names: Vec<String> = state
            .secrets
            .read()
            .unwrap()
            .keys()
            .filter(|name| lead.as_deref().is_none_or(|l| name.starts_with(l)))
            .filter(|name| {
                project
                    .as_deref()
                    .is_none_or(|p| projects.get(name.as_str()).map(String::as_str) == Some(p))
            })
            .cloned()
            .collect();
        names.sort();
        (200, json!({"names": names}))
    } else if method == "GET" && path == "/peer/secrets" && state.peer_status_enabled {
        let projects = state.projects.read().unwrap();
        let secrets = state.secrets.read().unwrap();
        let mut entries: Vec<_> = secrets
            .iter()
            .map(|(name, cached)| {
                json!({
                    "name": name,
                    "id": cached.id,
                    "value": cached.value,
                    "fetched_at_unix": cached.fetched_at_unix,
                    "projectId": projects.get(name),
                })
            })
            .collect();
        entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        (200, json!({"secrets": entries}))
    } else if method == "GET" && path == "/peer/status" && state.peer_status_enabled {
        let (set_hash, count) = keyed_set_hash(token, &state.secrets.read().unwrap());
        (
            200,
            json!({
                "set_hash": set_hash,
                "last_upstream_refresh_at": *state.last_refresh.read().unwrap(),
                "last_refresh_leg": *state.last_refresh_leg.read().unwrap(),
                "count": count,
            }),
        )
    } else if method == "POST" && path == "/refresh" {
        let st = Arc::clone(state);
        std::thread::spawn(move || {
            let _ = refresh(&st);
        });
        (202, json!({"ok": true, "refresh": "started"}))
    } else if method == "POST" && path == "/put" && state.put_enabled {
        // #18693: the auth check above has already run — an
        // unauthenticated caller was refused before this route, and
        // the transports' pre-body gate refused it before the body
        // was read, so neither store is touched on a refusal.
        handle_put(state, body)
    } else if method == "GET" && path.starts_with("/secret/") {
        let name = path.trim_start_matches("/secret/").to_string();
        let name = url_decode(&name);
        let cached = state.secrets.read().unwrap().get(&name).cloned();
        match cached {
            Some(c) => (
                200,
                json!({
                    "key": name,
                    "value": c.value,
                    "fetched_at_unix": c.fetched_at_unix,
                    "age_seconds": now_unix().saturating_sub(c.fetched_at_unix),
                    "source": "cache",
                }),
            ),
            None => {
                if state.last_refresh.read().unwrap().is_none() {
                    let mut body = json!({"error": "secrets not loaded yet"});
                    if let Some(e) = state.last_refresh_error.read().unwrap().clone() {
                        body["refresh_error"] = json!(e);
                    }
                    (503, body)
                } else {
                    // A miss on a loaded cache reads through to
                    // Bitwarden for this one name (#6275) before the
                    // name is declared absent: a secret minted since
                    // the last refresh resolves now, not at the next
                    // TTL tick. A source failure is a loud 502, never
                    // a silent 404-as-if-absent.
                    match readthrough(state, &name) {
                        Ok(Some(v)) => (
                            200,
                            json!({
                                "key": name,
                                "value": v,
                                "fetched_at_unix": now_unix(),
                                "age_seconds": 0,
                                "source": "bitwarden-read-through",
                            }),
                        ),
                        Ok(None) => (404, json!({"error": "no such secret"})),
                        Err(_) => (502, json!({"error": "bitwarden read-through failed"})),
                    }
                }
            }
        }
    } else {
        (404, json!({"error": "not found"}))
    }
}

/// Default vault-refresh interval when SECRETS_BROKER_TTL_S is unset.
pub const DEFAULT_TTL_S: u64 = 900;

/// Smallest accepted SECRETS_BROKER_TTL_S. One interval costs a full
/// vault refresh (one `bws secret list`, #13948 S1); below this floor
/// the loop spends its life inside bws — at 0 it never sleeps at all
/// (#5860 measured ~110 full refreshes/sec).
/// Startup refuses smaller values rather than clamping: a broker
/// silently running at a different rate than configured is its own
/// surprise on the credential path.
pub const MIN_TTL_S: u64 = 30;

/// The outcome of parsing SECRETS_BROKER_TTL_S: the interval to run
/// with, plus a warning the caller must surface when the operator's
/// value could not be honored as written.
#[derive(Debug)]
pub struct TtlParse {
    pub ttl_s: u64,
    pub warning: Option<String>,
}

/// Parse and validate SECRETS_BROKER_TTL_S (#5860). Pure, so the policy
/// is pinned by unit tests:
/// - unset -> DEFAULT_TTL_S, no warning (the documented default);
/// - unparseable -> DEFAULT_TTL_S with a warning naming the value —
///   never the old silent fallback;
/// - parsed but below MIN_TTL_S (including 0) -> Err naming the
///   variable, the value, and the minimum; startup refuses to run.
pub fn parse_ttl_s(raw: Option<&str>) -> Result<TtlParse, String> {
    let Some(raw) = raw else {
        return Ok(TtlParse {
            ttl_s: DEFAULT_TTL_S,
            warning: None,
        });
    };
    match raw.trim().parse::<u64>() {
        Ok(v) if v < MIN_TTL_S => Err(format!(
            "SECRETS_BROKER_TTL_S={raw:?} is below the minimum of {MIN_TTL_S}s: one interval is a full vault refresh, and 0 spins that loop with no sleep at all (#5860) — refusing to start"
        )),
        Ok(v) => Ok(TtlParse {
            ttl_s: v,
            warning: None,
        }),
        Err(_) => Ok(TtlParse {
            ttl_s: DEFAULT_TTL_S,
            warning: Some(format!(
                "SECRETS_BROKER_TTL_S={raw:?} is not a valid number of seconds; using the default of {DEFAULT_TTL_S}s"
            )),
        }),
    }
}

/// How often the socket watchdog checks that the UDS socket file
/// this process bound still exists (durability fix, 2026-12-10).
const UDS_SOCKET_WATCHDOG_INTERVAL: Duration = Duration::from_secs(20);

/// Serve one bound UDS listener with the broker's handler. Shared by
/// the initial bind in `run` and the socket watchdog's re-bind, so
/// both serve the identical surface.
fn spawn_uds_server(listener: std::os::unix::net::UnixListener, state: &Arc<State>, token: &str) {
    let st = Arc::clone(state);
    let tok = token.to_string();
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
                let (status, value) = handle_http(&st, &tok, req);
                crate::uds_http::log_ctx_trip("secrets-broker", req, status);
                (
                    status,
                    serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec()),
                )
            },
        );
    });
}

pub fn run() -> i32 {
    // Stage-2 broker resilience: on the sandbox the broker is a
    // local capability, never a LAN surface — force loopback
    // regardless of the environment, so a stale or widened
    // SECRETS_BROKER_BIND can never expose the vault off-host.
    // The spawn in `fleet init` sets the loopback bind explicitly;
    // this is the second enforcement, at the bind itself.
    let sandbox = std::env::var("FLEET_LOCATION")
        .ok()
        .is_some_and(|v| v.trim() == "sandbox");
    let bind = if sandbox {
        "127.0.0.1:4800".to_string()
    } else {
        std::env::var("SECRETS_BROKER_BIND").unwrap_or_else(|_| "100.99.113.103:4800".to_string())
    };
    let home = match crate::home::from_env() {
        Ok(home) => home,
        Err(error) => {
            eprintln!("secrets-broker: {error}");
            return 2;
        }
    };
    let token_file = std::env::var("SECRETS_BROKER_TOKEN_FILE")
        .unwrap_or_else(|_| format!("{home}/.config/secrets-broker/token"));
    let token = match crate::token_file::load_token_file(&token_file) {
        Ok(v) => v,
        Err(e) => {
            crate::log::info("secrets-broker", &e);
            return 3;
        }
    };
    let ttl_s = match parse_ttl_s(std::env::var("SECRETS_BROKER_TTL_S").ok().as_deref()) {
        Ok(parsed) => {
            if let Some(warning) = &parsed.warning {
                crate::log::info("secrets-broker", warning);
                eprintln!("secrets-broker: {warning}");
            }
            parsed.ttl_s
        }
        Err(error) => {
            eprintln!("secrets-broker: {error}");
            return 2;
        }
    };

    // Validate optional identity before starting any refresh or listener.
    let tls = match crate::broker_tls::BrokerTlsServer::from_env_prefix("SECRETS_BROKER") {
        Ok(tls) => tls,
        Err(error) => {
            eprintln!("secrets-broker: {error}");
            return 2;
        }
    };
    let phase2_pairing_enabled = tls
        .as_ref()
        .is_some_and(|server| server.client_auth_optional());
    if phase2_pairing_enabled {
        crate::log::info(
            "secrets-broker",
            "BT-6 optional broker-client verification is enabled; bearer-token authorization remains required",
        );
    }

    // A watermark without the matching last-good cache cannot establish
    // that this process is serving. Restore both from the complete cache
    // snapshot, or cold-start with a full upstream refresh.
    let cache_path = match cache_file_path() {
        Ok(path) => Some(path),
        Err(error) => {
            crate::log::info(
                "secrets-broker",
                &format!("last-good cache path unavailable: {error}"),
            );
            None
        }
    };
    let legacy_watermark_exists = load_watermark().is_some();
    let peer_status_enabled = std::env::var("SECRETS_BROKER_PEER_STATUS")
        .map(|v| matches!(v.as_str(), "1" | "true"))
        .unwrap_or(false);
    let peer_url = std::env::var("SECRETS_BROKER_PEER_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| v.trim_end_matches('/').to_string());
    // #18693: the put escalation stays dark until the operator
    // enables it on a broker whose seat holds both stores.
    let put_enabled = std::env::var("SECRETS_BROKER_PUT")
        .map(|v| matches!(v.as_str(), "1" | "true"))
        .unwrap_or(false);
    let state = Arc::new(State {
        secrets: RwLock::new(HashMap::new()),
        last_refresh: RwLock::new(None),
        peer_status_enabled,
        peer_url,
        peer_token: token.clone(),
        put_enabled,
        put_writer: if put_enabled {
            Some(Arc::new(ConfigPutWriter) as Arc<dyn PutWriter>)
        } else {
            None
        },
        last_refresh_error: RwLock::new(None),
        last_refresh_leg: RwLock::new(None),
        refreshing: RwLock::new(false),
        refresh_progress: RwLock::new(None),
        inflight: Mutex::new(HashMap::new()),
        projects: RwLock::new(HashMap::new()),
        trust_bundle_clients: Mutex::new(std::collections::BTreeMap::new()),
    });
    let restored_cache = match cache_path.as_deref() {
        Some(path) => match restore_cache_snapshot(&state, path) {
            Ok(restored) => restored,
            Err(error) => {
                crate::log::info(
                    "secrets-broker",
                    &format!("last-good cache restore skipped: {error}"),
                );
                false
            }
        },
        None => false,
    };
    if restored_cache {
        crate::log::info(
            "secrets-broker",
            &format!(
                "restored last-good cache with {} secrets",
                state.secrets.read().unwrap().len()
            ),
        );
    } else if legacy_watermark_exists {
        crate::log::info(
            "secrets-broker",
            "watermark exists without a last-good cache; performing a cold-start refresh",
        );
    }

    // Background refresh loop: initial load + TTL refresh,
    // stale-while-revalidate (the cache keeps serving during a refresh,
    // and a failed refresh keeps the old values).
    {
        let state = Arc::clone(&state);
        std::thread::spawn(move || {
            loop {
                match refresh(&state) {
                    Ok(n) => crate::log::info("secrets-broker", &format!("refreshed {n} secrets")),
                    Err(e) => crate::log::info("secrets-broker", &format!("refresh failed: {e}")),
                }
                std::thread::sleep(Duration::from_secs(ttl_s));
            }
        });
    }

    // #15533: same tailnet-race guard as queue-broker above.
    let server = match crate::bind_guard::tcp_bind_with_retry("secrets-broker", &bind) {
        Ok(server) => server,
        Err(e) => {
            crate::log::info("secrets-broker", &format!("cannot bind {bind}: {e:?}"));
            return 3;
        }
    };
    crate::log::info("secrets-broker", &format!("listening on {bind}"));

    // Dual-bind (#6216): the same handler over a Unix socket. A bind
    // failure or a live owner degrades to TCP only, never to exit:
    // the TCP listener is the established surface.
    let socket_path = fleet_config::Config::load()
        .unwrap_or_default()
        .secrets_broker_socket();
    let uds_owned = match crate::uds_http::bind_socket(&socket_path) {
        Ok(Some(listener)) => {
            crate::log::info(
                "secrets-broker",
                &format!("listening on uds {}", socket_path.display()),
            );
            spawn_uds_server(listener, &state, &token);
            true
        }
        Ok(None) => {
            crate::log::info(
                "secrets-broker",
                &format!(
                    "uds {} already owned by a live broker; TCP only",
                    socket_path.display()
                ),
            );
            false
        }
        Err(e) => {
            crate::log::info(
                "secrets-broker",
                &format!("cannot bind uds {}: {e}; TCP only", socket_path.display()),
            );
            false
        }
    };
    if uds_owned {
        // Socket self-heal (durability fix, 2026-12-10): a seat
        // supervisor restarting the broker can unlink this socket
        // file while this process still holds the listening socket
        // (e.g. it kills by pattern, sleeps briefly, removes the
        // file, and its replacement spawn then dies on the TCP bind
        // because this process never exited). The kernel listener
        // keeps the old inode, but every path-based health check
        // fails from then on, which reads as "broker down" and
        // invites more restarts. If the file disappears, re-bind:
        // `bind_socket` re-checks liveness first, so if another live
        // broker has taken the path over in the meantime, this
        // watchdog stands down instead of fighting over it.
        let watch_state = Arc::clone(&state);
        let watch_token = token.clone();
        let watch_path = socket_path.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(UDS_SOCKET_WATCHDOG_INTERVAL);
                if watch_path.exists() {
                    continue;
                }
                match crate::uds_http::bind_socket(&watch_path) {
                    Ok(Some(listener)) => {
                        crate::log::info(
                            "secrets-broker",
                            &format!(
                                "uds socket file {} was removed externally; re-bound",
                                watch_path.display()
                            ),
                        );
                        spawn_uds_server(listener, &watch_state, &watch_token);
                    }
                    Ok(None) => {
                        crate::log::info(
                            "secrets-broker",
                            &format!(
                                "uds {} is now owned by a live broker; socket watchdog standing down",
                                watch_path.display()
                            ),
                        );
                        break;
                    }
                    Err(e) => crate::log::info(
                        "secrets-broker",
                        &format!(
                            "uds re-bind of {} failed: {e}; will retry",
                            watch_path.display()
                        ),
                    ),
                }
            }
        });
    }

    let pre_token = token.clone();
    let phase2_pairing_enabled = phase2_pairing_enabled;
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
        let (status, value) = handle_http(&state, &token, req);
        crate::uds_http::log_ctx_trip("secrets-broker", req, status);
        (
            status,
            serde_json::to_vec(&value).unwrap_or_else(|_| b"{}".to_vec()),
        )
    };
    if let Some(tls) = tls {
        crate::tcp_http::serve_tls(server, tls, precheck, handler);
    } else {
        crate::tcp_http::serve(server, precheck, handler);
    }
    0
}

/// The `prefix` query parameter of a `GET /secrets` target (#10358
/// D6): `Ok(None)` when absent, `Err` when present but empty. Only
/// `%XX` decodes, as in a path segment.
fn secrets_list_prefix(url: &str) -> Result<Option<String>, &'static str> {
    secrets_list_param(url, "prefix", "empty prefix")
}

fn phase2_pairing_log_line(
    request: &crate::uds_http::HttpRequest,
    precheck: &str,
) -> Option<String> {
    if request.transport.kind != crate::uds_http::RequestTransportKind::TcpTls {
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
    if enabled {
        if let Some(line) = phase2_pairing_log_line(request, precheck) {
            crate::log::info("secrets-broker", &line);
        }
    }
}

fn hex_identity(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256_identity(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex_identity(&Sha256::digest(bytes))
}

/// The `project` query parameter of a `GET /secrets` target (#10358
/// S3): `Ok(None)` when absent, `Err` when present but empty.
fn secrets_list_project(url: &str) -> Result<Option<String>, &'static str> {
    secrets_list_param(url, "project", "empty project")
}

/// One named query parameter of a request target: the first
/// occurrence wins; `%XX` decodes, as in a path segment.
fn secrets_list_param(
    url: &str,
    param: &str,
    empty_error: &'static str,
) -> Result<Option<String>, &'static str> {
    let Some((_, query)) = url.split_once('?') else {
        return Ok(None);
    };
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if key == param {
            let decoded = url_decode(value);
            if decoded.is_empty() {
                return Err(empty_error);
            }
            return Ok(Some(decoded));
        }
    }
    Ok(None)
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        // A path segment is not a form query: '+' is a literal plus
        // here (RFC 3986), never a space. Only %XX decodes (issue #5584).
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::handle_http;
    use super::{
        CachedSecret, DEFAULT_TTL_S, DeltaOutcome, MIN_TTL_S, PersistedCache, PutWriter, State,
        WATERMARK_SKEW_S, apply_delta_refresh, apply_list_refresh, begin_refresh_progress,
        cache_snapshot, do_refresh_from_list, end_refresh_progress, entry_revision_unix,
        fetch_one_with_runner, fetch_through_with, handle_request, handle_request_with_body,
        handle_request_with_body_and_readthrough, hmac_sha256, install_list_refresh,
        keyed_set_hash, load_watermark, note_refresh_fetch, now_unix, open_cache_payload,
        parse_delta_entries, parse_list_entries, parse_peer_secrets, parse_rfc3339_unix,
        parse_ttl_s, persist_watermark, pre_body_refusal, read_cache_snapshot_file,
        refresh_with_upstream, refresh_with_upstream_at_lock, resolve_list_id,
        restore_cache_snapshot, seal_cache_payload, secrets_list_prefix, secrets_list_project,
        try_shared_transition_lock, url_decode, write_cache_snapshot_file,
    };
    use serde_json::{Value, json};
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    struct TargetedLookupRunner {
        calls: StdMutex<Vec<Vec<String>>>,
        project_listing: Result<String, String>,
        full_listing: Result<String, String>,
        get: Result<String, String>,
    }

    impl fleet_secrets::CommandRunner for TargetedLookupRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
            assert_eq!(program, "bws");
            self.calls
                .lock()
                .unwrap()
                .push(args.iter().map(|arg| (*arg).to_string()).collect());
            match args {
                ["secret", "list", project, "-o", "json"] if *project == "project-fixture" => {
                    self.project_listing.clone()
                }
                ["secret", "list", "-o", "json"] => self.full_listing.clone(),
                ["secret", "get", "id-fixture", "-o", "json"] => self.get.clone(),
                _ => Err("unexpected fake bws command".to_string()),
            }
        }
    }

    fn targeted_lookup_runner(
        project_listing: Result<String, String>,
        full_listing: Result<String, String>,
        get: Result<String, String>,
    ) -> TargetedLookupRunner {
        TargetedLookupRunner {
            calls: StdMutex::new(Vec::new()),
            project_listing,
            full_listing,
            get,
        }
    }

    #[test]
    fn pre_body_refusal_decides_from_headers_alone() {
        // #6515 oracle (thread 4492609604): the gate's answer
        // depends only on method/target/token/declared length —
        // never on body bytes — so an unauthorized or oversized
        // request is refused before its body is read.
        let over = crate::uds_http::MAX_BODY_BYTES as u64 + 1;
        assert_eq!(
            pre_body_refusal("POST", "/refresh", None, "tok", Some(over)).map(|r| r.0),
            Some(401)
        );
        assert_eq!(
            pre_body_refusal("POST", "/refresh", Some("tok"), "tok", Some(over)).map(|r| r.0),
            Some(413)
        );
        assert_eq!(
            pre_body_refusal("POST", "/refresh", Some("tok"), "tok", Some(0)),
            None
        );
        // The health probe stays unauthenticated, as in handle_request.
        assert_eq!(pre_body_refusal("GET", "/health", None, "tok", None), None);
    }

    #[test]
    fn phase2_optional_client_certificate_logs_pairing_and_keeps_token_auth() {
        use super::phase2_pairing_log_line;
        use crate::broker_tls::BrokerTlsServer;
        use crate::uds_http::RequestTransport;
        use rcgen::{
            BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair, SanType,
        };
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
        use sha2::{Digest, Sha256};
        use std::io::{Read, Write};
        use std::net::{IpAddr, TcpListener, TcpStream};
        use std::sync::mpsc;

        // Oracle: the real TCP/TLS adapter supplies a CA-verified
        // broker-client leaf to the pairing log; an unknown cert/token
        // pairing with a valid token is accepted, while a wrong token
        // remains unauthorized. The log contains hashes only.
        let root_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut root_params = CertificateParams::new(vec!["fleet-test-root".into()]).unwrap();
        root_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let root = root_params.self_signed(&root_key).unwrap();
        let issuer = rcgen::Issuer::new(root_params, &root_key);

        let client_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut client_params =
            CertificateParams::new(vec!["broker-client.internal".into()]).unwrap();
        client_params.is_ca = IsCa::ExplicitNoCa;
        client_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
        client_params.subject_alt_names.push(SanType::IpAddress(
            "100.99.113.50".parse::<IpAddr>().unwrap(),
        ));
        let client_leaf = client_params.signed_by(&client_key, &issuer).unwrap();
        let client_chain_pem = format!("{}{}", client_leaf.pem(), root.pem());
        let expected_fingerprint: [u8; 32] = Sha256::digest(client_leaf.der().as_ref()).into();
        let client_key_pem = client_key.serialize_pem();

        let server_cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let server = Arc::new(
            BrokerTlsServer::from_pem_with_client_roots(
                server_cert.cert.pem().as_bytes(),
                server_cert.signing_key.serialize_pem().as_bytes(),
                root.pem().as_bytes(),
            )
            .unwrap(),
        );
        let mut server_roots = rustls::RootCertStore::empty();
        server_roots.add(server_cert.cert.der().clone()).unwrap();
        let client_certs: Vec<CertificateDer<'static>> =
            CertificateDer::pem_slice_iter(client_chain_pem.as_bytes())
                .collect::<Result<_, _>>()
                .unwrap();
        let client_key = PrivateKeyDer::from_pem_slice(client_key_pem.as_bytes()).unwrap();
        let client_config = Arc::new(
            rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(server_roots)
            .with_client_auth_cert(client_certs, client_key)
            .unwrap(),
        );

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let state = empty_state();
        let (logs_tx, logs_rx) = mpsc::channel();
        let (transport_tx, transport_rx) = mpsc::channel::<RequestTransport>();
        let server_state = Arc::clone(&state);
        std::thread::spawn(move || {
            crate::tcp_http::serve_tls(
                listener,
                server,
                move |request| {
                    let refusal = pre_body_refusal(
                        &request.method,
                        &request.target,
                        request.header("X-Agent-Token"),
                        "secrets-token",
                        request
                            .header("Content-Length")
                            .and_then(|v| v.parse().ok()),
                    );
                    let outcome = match refusal.as_ref().map(|(status, _)| *status) {
                        None => "passed",
                        Some(401) => "unauthorized",
                        Some(413) => "oversized",
                        Some(_) => "refused",
                    };
                    if let Some(line) = phase2_pairing_log_line(request, outcome) {
                        let _ = logs_tx.send(line);
                    }
                    refusal.map(|(status, body)| (status, serde_json::to_vec(&body).unwrap()))
                },
                move |request| {
                    let _ = transport_tx.send(request.transport);
                    let result = handle_http(&server_state, "secrets-token", request);
                    (result.0, serde_json::to_vec(&result.1).unwrap())
                },
            )
        });

        let send_request = |client_config: Arc<rustls::ClientConfig>, token: &str| {
            let stream = TcpStream::connect(address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let connection = rustls::ClientConnection::new(
                Arc::clone(&client_config),
                "localhost".try_into().unwrap(),
            )
            .unwrap();
            let mut stream = rustls::StreamOwned::new(connection, stream);
            write!(
                stream,
                "GET /secrets HTTP/1.1\r\nHost: localhost\r\nX-Agent-Token: {token}\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            response
        };

        let mut anonymous_roots = rustls::RootCertStore::empty();
        anonymous_roots.add(server_cert.cert.der().clone()).unwrap();
        let anonymous_config = Arc::new(
            rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(anonymous_roots)
            .with_no_client_auth(),
        );
        let anonymous = send_request(anonymous_config, "secrets-token");
        assert!(anonymous.starts_with("HTTP/1.1 200"), "{anonymous}");
        let anonymous_transport = transport_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(anonymous_transport.client_cert_fingerprint, None);
        let anonymous_log = logs_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("TLS request should emit a Phase 2 identity log");
        assert!(
            anonymous_log.contains("cert_sha256=none"),
            "{anonymous_log}"
        );

        let accepted = send_request(Arc::clone(&client_config), "secrets-token");
        assert!(accepted.starts_with("HTTP/1.1 200"), "{accepted}");
        let accepted_transport = transport_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            accepted_transport.client_cert_fingerprint,
            Some(expected_fingerprint),
            "the TLS request must carry the verified broker-client leaf"
        );
        let accepted_log = logs_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let cert_hash = expected_fingerprint
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let token_hash = Sha256::digest(b"secrets-token")
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert!(accepted_log.contains(&cert_hash), "{accepted_log}");
        assert!(accepted_log.contains(&token_hash), "{accepted_log}");
        assert!(!accepted_log.contains("secrets-token"), "{accepted_log}");
        eprintln!("BT6_SYNTHETIC_EVIDENCE broker=secrets-broker {accepted_log}");

        let refused = send_request(client_config, "wrong-token");
        assert!(refused.starts_with("HTTP/1.1 401"), "{refused}");
        let refused_log = logs_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(refused_log.contains(&cert_hash), "{refused_log}");
        assert!(
            refused_log.contains("precheck=unauthorized"),
            "{refused_log}"
        );
        eprintln!("BT6_SYNTHETIC_EVIDENCE broker=secrets-broker {refused_log}");
    }

    /// A fake put writer for the #18693 route tests: records every
    /// call (name only in assertions; the value is compared, never
    /// printed) and answers with a scripted outcome.
    struct FakePutWriter {
        calls: std::sync::Mutex<Vec<(String, String)>>,
        outcome: Result<fleet_secrets::PutReport, String>,
    }

    impl PutWriter for FakePutWriter {
        fn put(&self, name: &str, value: &str) -> Result<fleet_secrets::PutReport, String> {
            self.calls
                .lock()
                .unwrap()
                .push((name.to_string(), value.to_string()));
            self.outcome.clone()
        }
    }

    fn put_state(
        outcome: Result<fleet_secrets::PutReport, String>,
    ) -> (Arc<State>, Arc<FakePutWriter>) {
        let writer = Arc::new(FakePutWriter {
            calls: std::sync::Mutex::new(Vec::new()),
            outcome,
        });
        let mut state = empty_state_with_peer_status_enabled(true);
        let mutable = Arc::get_mut(&mut state).expect("fresh state is uniquely held");
        mutable.put_enabled = true;
        mutable.put_writer = Some(writer.clone() as Arc<dyn PutWriter>);
        (state, writer)
    }

    fn both_landed_report() -> fleet_secrets::PutReport {
        fleet_secrets::PutReport {
            landed: vec!["bitwarden", "1password"],
            failed: None,
            pending_record: None,
        }
    }

    #[test]
    fn put_route_refuses_unauthenticated_before_the_writer() {
        // #18693 oracle: an unauthenticated POST /put is refused
        // (401 in the handler; the transports' pre-body gate refuses
        // it even earlier) and the writer is never called — neither
        // store is touched.
        let (state, writer) = put_state(Ok(both_landed_report()));
        let body = br#"{"name":"alpha","value":"canary"}"#;
        let (status, _) = handle_request_with_body(&state, "tok", "POST", "/put", None, body);
        assert_eq!(status, 401);
        let (status, _) =
            handle_request_with_body(&state, "tok", "POST", "/put", Some("wrong"), body);
        assert_eq!(status, 401);
        assert!(writer.calls.lock().unwrap().is_empty());
        // The pre-body gate refuses /put from headers alone, too.
        assert_eq!(
            pre_body_refusal("POST", "/put", None, "tok", Some(10)).map(|r| r.0),
            Some(401)
        );
    }

    #[test]
    fn put_route_is_dark_until_enabled() {
        // #18693 oracle: with the flag off, POST /put is the same
        // 404 as any unknown route, even authenticated.
        let state = empty_state();
        let (status, _) = handle_request_with_body(
            &state,
            "tok",
            "POST",
            "/put",
            Some("tok"),
            br#"{"name":"alpha","value":"canary"}"#,
        );
        assert_eq!(status, 404);
    }

    #[test]
    fn put_route_commits_and_installs_into_the_cache() {
        // #18693 oracle: a both-landed put answers committed /
        // propagation complete with store names only, and the value
        // is served from the cache immediately (no refresh tick).
        let (state, writer) = put_state(Ok(both_landed_report()));
        let (status, body) = handle_request_with_body(
            &state,
            "tok",
            "POST",
            "/put",
            Some("tok"),
            br#"{"name":"alpha","value":"canary-value"}"#,
        );
        assert_eq!(status, 200);
        assert_eq!(body["committed"], json!(true));
        assert_eq!(body["propagation"], json!("complete"));
        assert_eq!(body["pending_record"], json!(false));
        assert!(
            !body.to_string().contains("canary-value"),
            "the put response must never carry the value"
        );
        assert_eq!(writer.calls.lock().unwrap().len(), 1);
        let (status, got) = handle_request(&state, "tok", "GET", "/secret/alpha", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(got["value"], json!("canary-value"));
        assert_eq!(got["source"], json!("cache"));
    }

    #[test]
    fn put_route_reports_mirror_failure_as_committed_pending() {
        // #18693 oracle: a mirror failure after the primary commit
        // answers committed / propagation pending, names the failed
        // store, records whether the pending record was left, and
        // still never carries the value.
        let report = fleet_secrets::PutReport {
            landed: vec!["bitwarden"],
            failed: Some(("1password", "op exit status".to_string())),
            pending_record: Some(Ok(())),
        };
        let (state, _) = put_state(Ok(report));
        let (status, body) = handle_request_with_body(
            &state,
            "tok",
            "POST",
            "/put",
            Some("tok"),
            br#"{"name":"alpha","value":"canary-value"}"#,
        );
        assert_eq!(status, 200);
        assert_eq!(body["committed"], json!(true));
        assert_eq!(body["propagation"], json!("pending"));
        assert_eq!(body["failed_store"], json!("1password"));
        assert_eq!(body["pending_record"], json!(true));
        assert!(!body.to_string().contains("canary-value"));
    }

    #[test]
    fn put_route_primary_failure_and_bad_bodies_land_nothing() {
        // #18693 oracle: a writer error (the primary failed) is a
        // 502 and installs nothing; malformed bodies are 400s the
        // writer never sees.
        let (state, writer) = put_state(Err("bitwarden unavailable".to_string()));
        let (status, _) = handle_request_with_body(
            &state,
            "tok",
            "POST",
            "/put",
            Some("tok"),
            br#"{"name":"alpha","value":"canary"}"#,
        );
        assert_eq!(status, 502);
        assert!(
            state.secrets.read().unwrap().get("alpha").is_none(),
            "a refused put must not install a cache entry"
        );
        for bad in [
            &b""[..],
            b"not json",
            br#"{"name":"alpha"}"#,
            br#"{"name":"","value":"x"}"#,
            br#"{"name":"alpha","value":""}"#,
        ] {
            let (status, _) =
                handle_request_with_body(&state, "tok", "POST", "/put", Some("tok"), bad);
            assert_eq!(status, 400, "body {bad:?} must be refused");
        }
        assert_eq!(
            writer.calls.lock().unwrap().len(),
            1,
            "only the well-formed body reached the writer"
        );
    }
    use proptest::prelude::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, RwLock};

    fn empty_state() -> Arc<State> {
        empty_state_with_peer_status_enabled(true)
    }

    fn empty_state_with_peer_status_enabled(enabled: bool) -> Arc<State> {
        Arc::new(State {
            secrets: RwLock::new(HashMap::new()),
            last_refresh: RwLock::new(Some(1)),
            peer_status_enabled: enabled,
            peer_url: None,
            peer_token: "tok".into(),
            put_enabled: false,
            put_writer: None,
            last_refresh_error: RwLock::new(None),
            last_refresh_leg: RwLock::new(None),
            refreshing: RwLock::new(false),
            refresh_progress: RwLock::new(None),
            inflight: Mutex::new(HashMap::new()),
            projects: RwLock::new(HashMap::new()),
            trust_bundle_clients: Mutex::new(std::collections::BTreeMap::new()),
        })
    }

    fn private_cache_test_dir(label: &str) -> std::path::PathBuf {
        let directory = std::env::temp_dir().join(format!(
            "secrets-broker-cache-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir(&directory).unwrap();
        super::set_owner_private_permissions(&directory, 0o700).unwrap();
        directory
    }

    #[test]
    fn persisted_cache_restores_full_served_set_before_upstream_refresh() {
        // Oracle: after restart, health is serving and /secrets returns
        // the exact persisted set before any upstream refresh is run.
        let directory = private_cache_test_dir("restore");
        let path = directory.join("last-good-cache.json");
        let snapshot = PersistedCache {
            version: 1,
            secrets: HashMap::from([
                (
                    "alpha".to_string(),
                    CachedSecret {
                        id: "id-alpha".to_string(),
                        value: "alpha-value".to_string(),
                        fetched_at_unix: 1_700_000_010,
                    },
                ),
                (
                    "beta".to_string(),
                    CachedSecret {
                        id: "id-beta".to_string(),
                        value: "beta-value".to_string(),
                        fetched_at_unix: 1_700_000_020,
                    },
                ),
            ]),
            projects: HashMap::from([
                ("alpha".to_string(), "project-a".to_string()),
                ("beta".to_string(), "project-b".to_string()),
            ]),
            last_refresh: Some(1_700_000_000),
            last_refresh_leg: Some("upstream-full".to_string()),
        };
        write_cache_snapshot_file(&path, &snapshot, "tok").unwrap();
        let state = empty_state();

        let restored = restore_cache_snapshot(&state, &path).expect("cache file is valid");
        assert!(restored, "a valid last-good cache must restore at startup");
        assert_eq!(*state.secrets.read().unwrap(), snapshot.secrets);
        assert_eq!(*state.projects.read().unwrap(), snapshot.projects);
        assert_eq!(*state.last_refresh.read().unwrap(), snapshot.last_refresh);
        assert_eq!(
            *state.last_refresh_leg.read().unwrap(),
            snapshot.last_refresh_leg
        );

        let (_, health) = handle_request(&state, "tok", "GET", "/health", Some("tok"));
        assert_eq!(health["serving"], true);
        assert_eq!(health["last_refresh_unix"], 1_700_000_000);
        assert_eq!(health["last_refresh_leg"], "upstream-full");
        let (_, listing) = handle_request(&state, "tok", "GET", "/secrets", Some("tok"));
        assert_eq!(listing["names"].as_array().unwrap().len(), 2);
        assert!(
            listing["names"]
                .as_array()
                .unwrap()
                .contains(&json!("alpha"))
        );
        assert!(
            listing["names"]
                .as_array()
                .unwrap()
                .contains(&json!("beta"))
        );
        let (_, secret) = handle_request(&state, "tok", "GET", "/secret/alpha", Some("tok"));
        assert_eq!(secret["value"], "alpha-value");
        assert_eq!(secret["fetched_at_unix"], 1_700_000_010);
        assert_eq!(secret["source"], "cache");
        let (_, project_listing) = handle_request(
            &state,
            "tok",
            "GET",
            "/secrets?project=project-a",
            Some("tok"),
        );
        assert_eq!(project_listing["names"], json!(["alpha"]));

        std::fs::remove_dir_all(directory).unwrap();
    }

    fn canary_snapshot() -> PersistedCache {
        PersistedCache {
            version: 1,
            secrets: HashMap::from([(
                "alpha".to_string(),
                CachedSecret {
                    id: "id-alpha".to_string(),
                    value: "alpha-value-cleartext-canary".to_string(),
                    fetched_at_unix: 1_700_000_010,
                },
            )]),
            projects: HashMap::from([("alpha".to_string(), "project-a".to_string())]),
            last_refresh: Some(1_700_000_000),
            last_refresh_leg: Some("upstream-full".to_string()),
        }
    }

    #[test]
    fn sealed_cache_file_never_contains_names_or_values_in_the_clear() {
        // Oracle: the bytes on disk contain neither a secret value nor
        // a secret name — the snapshot only exists sealed — and the
        // same file restores under the same token.
        let directory = private_cache_test_dir("sealed-content");
        let path = directory.join("last-good-cache.json");
        let snapshot = canary_snapshot();
        write_cache_snapshot_file(&path, &snapshot, "tok").unwrap();
        let raw = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert!(
            !raw.contains("alpha-value-cleartext-canary"),
            "cache file must not contain a value in the clear"
        );
        assert!(
            !raw.contains("alpha"),
            "cache file must not contain a name in the clear"
        );
        assert!(
            raw.contains("\"sealed\""),
            "cache file is a sealed envelope"
        );
        let state = empty_state();
        assert!(restore_cache_snapshot(&state, &path).unwrap());
        assert_eq!(
            state.secrets.read().unwrap()["alpha"].value,
            "alpha-value-cleartext-canary"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn sealed_cache_refuses_wrong_token_and_tampering() {
        // Oracle: a snapshot sealed under one token does not open
        // under another, and a single flipped hex digit is refused.
        let directory = private_cache_test_dir("sealed-refusal");
        let path = directory.join("last-good-cache.json");
        write_cache_snapshot_file(&path, &canary_snapshot(), "tok").unwrap();
        assert!(
            read_cache_snapshot_file(&path, "other-token").is_err(),
            "wrong token must refuse the snapshot"
        );
        let mut raw = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        let pos = raw
            .rfind(|c: char| c.is_ascii_hexdigit())
            .expect("sealed payload is hex");
        let replacement = if raw.as_bytes()[pos] == b'0' {
            "1"
        } else {
            "0"
        };
        raw.replace_range(pos..pos + 1, replacement);
        std::fs::write(&path, &raw).unwrap();
        assert!(
            read_cache_snapshot_file(&path, "tok").is_err(),
            "tampered snapshot must be refused"
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn legacy_plaintext_cache_still_restores_for_migration() {
        // Oracle: a version-1 plaintext snapshot (written by a
        // pre-sealing build) restores, and re-persisting the same
        // snapshot produces a sealed file.
        let directory = private_cache_test_dir("legacy-migration");
        let path = directory.join("last-good-cache.json");
        let snapshot = canary_snapshot();
        std::fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
        super::set_owner_private_permissions(&path, 0o600).unwrap();
        let state = empty_state();
        assert!(restore_cache_snapshot(&state, &path).unwrap());
        assert_eq!(*state.secrets.read().unwrap(), snapshot.secrets);
        write_cache_snapshot_file(&path, &snapshot, "tok").unwrap();
        let raw = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert!(raw.contains("\"sealed\""), "re-persisted cache is sealed");
        assert!(!raw.contains("alpha-value-cleartext-canary"));
        std::fs::remove_dir_all(directory).unwrap();
    }

    proptest! {
        #[test]
        fn seal_open_round_trips_any_payload(
            token in "[ -~]{1,64}",
            payload in prop::collection::vec(any::<u8>(), 0..512),
        ) {
            // Oracle: opening a sealed payload under the same token
            // returns exactly the bytes that were sealed.
            let sealed = seal_cache_payload(&token, &payload).unwrap();
            prop_assert_eq!(open_cache_payload(&token, &sealed).unwrap(), payload);
        }

        #[test]
        fn seal_open_refuses_any_other_token(
            token in "[ -~]{1,64}",
            other in "[ -~]{1,64}",
            payload in prop::collection::vec(any::<u8>(), 1..128),
        ) {
            // Oracle: a payload sealed under one token never opens
            // under a different one.
            prop_assume!(token != other);
            let sealed = seal_cache_payload(&token, &payload).unwrap();
            prop_assert!(open_cache_payload(&other, &sealed).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn uds_socket_rebinds_after_external_unlink() {
        // Oracle: after an external actor removes the socket file of a
        // live listener, bind_socket re-binds the same path — the step
        // the socket watchdog performs.
        let directory = private_cache_test_dir("uds-rebind");
        let path = directory.join("broker.sock");
        let first = crate::uds_http::bind_socket(&path)
            .unwrap()
            .expect("first bind owns the socket");
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        let second = crate::uds_http::bind_socket(&path)
            .unwrap()
            .expect("re-bind after unlink owns the socket again");
        assert!(path.exists());
        drop(first);
        drop(second);
        std::fs::remove_dir_all(directory).unwrap();
    }

    proptest! {
        #[test]
        fn persisted_cache_json_round_trips_every_secret_field(
            rows in prop::collection::vec(
                ("[a-z]{1,8}", "[a-z]{1,8}", "[A-Za-z0-9_-]{1,24}", any::<u64>()),
                0..16
            ),
            project_rows in prop::collection::vec(("[a-z]{1,8}", "[a-z]{1,8}"), 0..16),
            last_refresh in prop::option::of(any::<u64>()),
            last_refresh_leg in prop::option::of("[a-z-]{1,16}"),
        ) {
            // Oracle: JSON round-trip preserves each generated secret's
            // id, value and age, plus its project and refresh metadata.
            let secrets = rows.into_iter().map(|(name, id, value, fetched_at_unix)| {
                (name, CachedSecret { id, value, fetched_at_unix })
            }).collect::<HashMap<_, _>>();
            let projects = project_rows.into_iter().collect::<HashMap<_, _>>();
            let snapshot = PersistedCache {
                version: 1,
                secrets,
                projects,
                last_refresh,
                last_refresh_leg,
            };
            let bytes = serde_json::to_vec(&snapshot).expect("snapshot serializes");
            let restored: PersistedCache =
                serde_json::from_slice(&bytes).expect("snapshot deserializes");
            prop_assert_eq!(restored, snapshot);
        }
    }

    #[cfg(unix)]
    #[test]
    fn persisted_cache_file_and_directory_are_owner_only() {
        // Oracle: the cache directory exposes no group/world access and
        // the file exposes no access outside its owner.
        use std::os::unix::fs::PermissionsExt;

        let directory = private_cache_test_dir("permissions");
        let path = directory.join("last-good-cache.json");
        let snapshot = PersistedCache {
            version: 1,
            secrets: HashMap::from([(
                "alpha".to_string(),
                CachedSecret {
                    id: "id-alpha".to_string(),
                    value: "fixture-only".to_string(),
                    fetched_at_unix: 1,
                },
            )]),
            projects: HashMap::new(),
            last_refresh: Some(1),
            last_refresh_leg: Some("upstream-full".to_string()),
        };

        write_cache_snapshot_file(&path, &snapshot, "tok").expect("snapshot persists");
        assert_eq!(
            std::fs::metadata(&directory).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn upstream_timeout_preserves_last_good_memory_and_disk_cache() {
        // Oracle: the refresh error path leaves the exact serving map and
        // persisted snapshot unchanged.
        let directory = private_cache_test_dir("timeout");
        let path = directory.join("last-good-cache.json");
        let state = seeded_state_ids(&[
            ("id-alpha", "alpha", "alpha-value", 100),
            ("id-beta", "beta", "beta-value", 200),
        ]);
        state
            .projects
            .write()
            .unwrap()
            .insert("alpha".to_string(), "project-a".to_string());
        *state.last_refresh.write().unwrap() = Some(300);
        *state.last_refresh_leg.write().unwrap() = Some("upstream-full".to_string());
        write_cache_snapshot_file(&path, &cache_snapshot(&state), "tok")
            .expect("seed disk snapshot");
        let before_memory = cache_snapshot(&state);
        let before_disk = std::fs::read(&path).unwrap();

        let result = refresh_with_upstream_at_lock(
            &state,
            |_| Err("bws secret list failed: timed out after 60s".to_string()),
            &directory.join("transition.lock"),
        );

        assert!(result.unwrap_err().contains("timed out"));
        assert_eq!(cache_snapshot(&state), before_memory);
        assert_eq!(std::fs::read(&path).unwrap(), before_disk);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn partial_refresh_preserves_last_good_memory_and_disk_cache() {
        // Oracle: a malformed, partial upstream list never replaces the
        // in-memory set or the atomically persisted last-good snapshot.
        let directory = private_cache_test_dir("partial-refresh");
        let path = directory.join("last-good-cache.json");
        let state = seeded_state_ids(&[
            ("id-alpha", "alpha", "alpha-value", 100),
            ("id-beta", "beta", "beta-value", 200),
        ]);
        state
            .projects
            .write()
            .unwrap()
            .insert("alpha".to_string(), "project-a".to_string());
        *state.last_refresh.write().unwrap() = Some(300);
        *state.last_refresh_leg.write().unwrap() = Some("upstream-full".to_string());
        write_cache_snapshot_file(&path, &cache_snapshot(&state), "tok")
            .expect("seed disk snapshot");
        let before_memory = cache_snapshot(&state);
        let before_disk = std::fs::read(&path).unwrap();
        let partial = json!([
            {"id": "id-alpha", "key": "alpha", "value": "new-alpha"},
            {"id": "id-beta", "key": "beta"}
        ]);

        let result = refresh_with_upstream_at_lock(
            &state,
            |state| {
                do_refresh_from_list(
                    state,
                    std::time::Instant::now(),
                    400,
                    Some(300),
                    Ok(partial.to_string()),
                )
            },
            &directory.join("transition.lock"),
        );

        assert!(result.is_err(), "a partial list must be refused");
        assert_eq!(cache_snapshot(&state), before_memory);
        assert_eq!(std::fs::read(&path).unwrap(), before_disk);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn shared_transition_lock_excludes_refresh_and_keeper_swap_interval() {
        // Oracle: when the keeper owns the shared lock, refresh admission
        // refuses before setting refreshing or invoking upstream. Conversely,
        // an admitted refresh holds the same OS lock until its operation ends.
        let directory = private_cache_test_dir("transition-lock");
        let lock_path = directory.join("transition.lock");
        let state = empty_state();
        let keeper_lock = try_shared_transition_lock(&lock_path).unwrap();
        let mut upstream_called = false;
        let refused = refresh_with_upstream_at_lock(
            &state,
            |_| {
                upstream_called = true;
                Ok(1)
            },
            &lock_path,
        );
        assert!(refused.unwrap_err().contains("transition lock busy"));
        assert!(
            !upstream_called,
            "a refresh must not enter while keeper holds the lock"
        );
        assert!(!*state.refreshing.read().unwrap());
        drop(keeper_lock);

        let in_refresh = refresh_with_upstream_at_lock(
            &state,
            |_| {
                assert!(
                    try_shared_transition_lock(&lock_path).is_err(),
                    "a keeper must not enter while refresh admission owns the lock"
                );
                Err("fixture refresh complete".into())
            },
            &lock_path,
        );
        assert_eq!(in_refresh.unwrap_err(), "fixture refresh complete");
        assert!(!*state.refreshing.read().unwrap());
        assert!(try_shared_transition_lock(&lock_path).is_ok());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn authenticated_health_exposes_trust_bundle_observations() {
        // Oracle: authenticated health includes the BT-2 observation list;
        // public liveness never publishes peer/version inventory.
        let state = empty_state();
        let (_, body) = handle_request(&state, "tok", "GET", "/health", Some("tok"));
        assert_eq!(body["trust_bundle_clients"], json!([]));
        let (_, public) = handle_request(&state, "tok", "GET", "/health", None);
        assert!(public.get("trust_bundle_clients").is_none());
    }

    proptest::proptest! {
        #[test]
        fn trust_health_never_promotes_unvalidated_transports(version in 1u32..u32::MAX, tls in proptest::bool::ANY, authenticated in proptest::bool::ANY, uds in proptest::bool::ANY) {
            // Oracle invariant: only token-authenticated TCP TLS can add a
            // presented version, regardless of a forged header on other legs.
            use crate::uds_http::{HttpRequest, RequestTransport, RequestTransportKind};
            let state = empty_state();
            let request = HttpRequest {
                method: "GET".into(), target: "/health".into(), body: vec![],
                headers: vec![("X-Agent-Token".into(), if authenticated { "tok" } else { "wrong" }.into()), ("X-Fleet-Trust-Bundle-Version".into(), version.to_string())],
                transport: RequestTransport { kind: if uds { RequestTransportKind::Uds } else if tls { RequestTransportKind::TcpTls } else { RequestTransportKind::TcpPlain }, peer_ip: Some("127.0.0.1".parse().unwrap()), client_cert_fingerprint: None },
            };
            handle_http(&state, "tok", &request);
            proptest::prop_assert_eq!(state.trust_bundle_clients.lock().unwrap().len(), usize::from(authenticated && tls && !uds));
        }
    }

    #[test]
    fn trust_health_real_tls_and_plaintext_boundary() {
        // Oracle: real rustls authenticated requests retain both stale and
        // current presented versions; plaintext and wrong tokens add nothing.
        use std::io::{Read, Write};
        let state = empty_state();
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
        let server = Arc::new(
            crate::broker_tls::BrokerTlsServer::from_pem(
                cert.cert.pem().as_bytes(),
                cert.signing_key.serialize_pem().as_bytes(),
            )
            .unwrap(),
        );
        let mut roots = rustls::RootCertStore::empty();
        roots.add(cert.cert.der().clone()).unwrap();
        let config = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
        let config = Arc::new(config);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let observed = Arc::clone(&state);
        std::thread::spawn(move || {
            crate::tcp_http::serve_tls(
                listener,
                server,
                |req| {
                    pre_body_refusal(
                        &req.method,
                        &req.target,
                        req.header("X-Agent-Token"),
                        "tok",
                        None,
                    )
                    .map(|(status, body)| (status, serde_json::to_vec(&body).unwrap()))
                },
                move |req| {
                    let (status, body) = handle_http(&observed, "tok", req);
                    (status, serde_json::to_vec(&body).unwrap())
                },
            )
        });
        let request = |version: Option<u32>, token: &str, tls: bool| {
            let stream = std::net::TcpStream::connect(address).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut stream: crate::broker_tls::BoxedStream = if tls {
                let conn = rustls::ClientConnection::new(
                    Arc::clone(&config),
                    "localhost".try_into().unwrap(),
                )
                .unwrap();
                Box::new(rustls::StreamOwned::new(conn, stream))
            } else {
                Box::new(stream)
            };
            let version = version
                .map(|v| format!("X-Fleet-Trust-Bundle-Version: {v}\r\n"))
                .unwrap_or_default();
            write!(stream, "GET /health HTTP/1.1\r\nHost: localhost\r\nX-Agent-Token: {token}\r\n{version}Connection: close\r\n\r\n").unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).unwrap();
            serde_json::from_str::<Value>(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
        };
        request(Some(7), "tok", true);
        request(Some(8), "tok", true);
        request(Some(99), "wrong", true);
        request(Some(99), "tok", false);
        let health = request(None, "tok", true);
        let reports = health["trust_bundle_clients"].as_array().unwrap();
        assert_eq!(reports.len(), 3);
        for version in [7, 8] {
            assert!(reports.iter().any(|r| r["trust_bundle_version"] == version
                && r["version_status"] == "presented"
                && r["last_seen_unix"].is_u64()));
        }
        assert!(reports.iter().any(|r| r["trust_bundle_version"].is_null() && r["version_status"] == "unverified"));
        assert!(
            request(Some(99), "wrong", true)
                .get("trust_bundle_clients")
                .is_none()
        );
    }

    #[cfg(feature = "queue-broker")]
    #[test]
    fn direct_secrets_client_presents_its_bundle_version_to_health() {
        // Oracle (BT-2, #14400): the queue broker's real secrets
        // client, validating against a BT-2 trust store, resolves
        // a secret from this broker over TLS and is recorded in
        // the trust-bundle inventory with the version it
        // presented — the health surface a rollover watches.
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
        let ts = |s: &str| Rfc3339::parse(s).unwrap();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!(
            "fleet-secrets-bt2-client-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&tmp).unwrap();

        let root_dir = tmp.join("roots");
        engine::create_root_set(
            &RootCreateRequest {
                set_name: None,
                base_domain: None,
                organization: "Test Org A LLC".into(),
                country: "US".into(),
                algorithms: vec![AlgorithmId::P256],
                generation: 1,
                partition: "A".into(),
                cross_signing: CrossSigningMode::Both,
                not_before: ts("2026-01-01T00:00:00Z"),
                not_after: ts("2046-01-01T00:00:00Z"),
                allow_legacy_root_strength: false,
                private_store: None,
            },
            &root_dir,
        )
        .unwrap();
        let issuer_dir = tmp.join("issuer");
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
                not_before: ts("2026-01-01T00:00:00Z"),
                not_after: ts("2031-01-01T00:00:00Z"),
                allow_legacy_root_strength: false,
                permitted_dns: vec![],
                private_store: None,
            },
            &issuer_dir,
        )
        .unwrap();
        let host_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let csr_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        let csr = csr_params.serialize_request(&host_key).unwrap();
        let csr_path = tmp.join("broker.csr.pem");
        std::fs::write(&csr_path, csr.pem().unwrap()).unwrap();
        let leaf_dir = tmp.join("leaf");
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
                // broker-server issuance policy requires tailnet
                // IP SANs; served on loopback, validated by name.
                ip_addresses: vec!["100.99.113.103".parse().unwrap()],
                csr: Some(csr_path),
                key_algorithm: None,
                issuer_algorithm: Some(AlgorithmId::P256),
                issuer_partition: None,
                not_before: ts("2026-11-01T00:00:00Z"),
                not_after: CalendarDuration::days(90)
                    .add_to(ts("2026-11-01T00:00:00Z"))
                    .unwrap(),
                private_store: None,
            },
            &leaf_dir,
        )
        .unwrap();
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
        let bundle_dir = tmp.join("trust-bundle");
        export_trust_bundle(
            &TrustExportRequest {
                root_bundles: vec![root_dir],
                version: 1,
                name: "Fleet Trust Bundle".into(),
                at: ts("2026-11-20T00:00:00Z"),
            },
            &bundle_dir,
        )
        .unwrap();
        let store = tmp.join("store");
        stage_bundle(&store, &bundle_dir).unwrap();
        acknowledge(&store, None, ts("2026-11-20T00:00:00Z")).unwrap();
        activate(&store, None).unwrap();

        let state = empty_state();
        install_list_refresh(
            &state,
            &[(
                "id-a".to_string(),
                "alpha".to_string(),
                "v-alpha".to_string(),
            )],
            7,
        );
        let server = Arc::new(
            crate::broker_tls::BrokerTlsServer::from_pem(
                &chain_pem,
                host_key.serialize_pem().as_bytes(),
            )
            .unwrap(),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let observed = Arc::clone(&state);
        std::thread::spawn(move || {
            crate::tcp_http::serve_tls(
                listener,
                server,
                |req| {
                    pre_body_refusal(
                        &req.method,
                        &req.target,
                        req.header("X-Agent-Token"),
                        "tok",
                        None,
                    )
                    .map(|(status, body)| (status, serde_json::to_vec(&body).unwrap()))
                },
                move |req| {
                    let (status, body) = handle_http(&observed, "tok", req);
                    (status, serde_json::to_vec(&body).unwrap())
                },
            )
        });

        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let client = crate::queue_broker::DirectSecrets {
            url: format!("http://{address}"),
            token: "tok".to_string(),
            agent,
        };
        let posture = crate::broker_tls::BrokerTlsClient::validate_from_store_for(
            &store,
            crate::broker_tls::BrokerTlsLeg::SecretsBroker,
        )
        .unwrap();
        // Dial loopback, verify the leaf's tailnet identity (in
        // production both come from the broker URL).
        let value = client
            .resolve_tcp_stream(
                "alpha",
                &posture,
                &address,
                "100.99.113.103",
                &address.to_string(),
            )
            .unwrap();
        assert_eq!(value.expose(), "v-alpha");
        let clients = state.trust_bundle_clients.lock().unwrap();
        assert!(
            clients.keys().any(|(_, version)| *version == Some(1)),
            "oracle: the validated client is recorded with presented version 1: {clients:?}"
        );
        drop(clients);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn broker_leaf_renews_locally_while_secret_serving_is_unavailable() {
        // Oracle (BT-5, M4): a CSR-issued secrets-broker leaf renews
        // through fleet-cert's explicit local signer path while this
        // broker has never served a successful refresh. The broker's
        // /health and /secret routes remain unavailable before and
        // after the renewal; no broker HTTP or BWS path participates.
        use fleet_cert::algorithm::AlgorithmId;
        use fleet_cert::bundle::load_bundle;
        use fleet_cert::engine;
        use fleet_cert::graph::CrossSigningMode;
        use fleet_cert::model::{
            IssuerCreateRequest, IssuerPurpose, LeafIssueRequest, LeafRenewRequest,
            RootCreateRequest, SignerSource,
        };
        use fleet_cert::timeparse::{CalendarDuration, Rfc3339};

        let ts = |s: &str| Rfc3339::parse(s).unwrap();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp = std::env::temp_dir().join(format!(
            "fleet-secrets-bt5-m4-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&tmp).unwrap();

        // The empty state models the secret-serving leg being unavailable:
        // no successful refresh has populated this broker.
        let state = empty_state();
        *state.last_refresh.write().unwrap() = None;
        assert_eq!(handle_request(&state, "tok", "GET", "/health", None).0, 503);
        assert_eq!(
            handle_request(&state, "tok", "GET", "/secret/alpha", Some("tok")).0,
            503
        );

        let root_dir = tmp.join("roots");
        engine::create_root_set(
            &RootCreateRequest {
                set_name: None,
                base_domain: None,
                organization: "Test Org A LLC".into(),
                country: "US".into(),
                algorithms: vec![AlgorithmId::P256],
                generation: 1,
                partition: "A".into(),
                cross_signing: CrossSigningMode::Both,
                not_before: ts("2026-01-01T00:00:00Z"),
                not_after: ts("2046-01-01T00:00:00Z"),
                allow_legacy_root_strength: false,
                private_store: None,
            },
            &root_dir,
        )
        .unwrap();
        let issuer_dir = tmp.join("base-issuer");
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
                not_before: ts("2026-01-01T00:00:00Z"),
                not_after: ts("2031-01-01T00:00:00Z"),
                allow_legacy_root_strength: false,
                permitted_dns: vec![],
                private_store: None,
            },
            &issuer_dir,
        )
        .unwrap();

        let host_key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let csr = rcgen::CertificateParams::new(Vec::<String>::new())
            .unwrap()
            .serialize_request(&host_key)
            .unwrap();
        let csr_path = tmp.join("secrets-broker.csr.pem");
        std::fs::write(&csr_path, csr.pem().unwrap()).unwrap();
        let leaf_dir = tmp.join("secrets-broker-leaf");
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
                ip_addresses: vec!["100.99.113.103".parse().unwrap()],
                csr: Some(csr_path),
                key_algorithm: None,
                issuer_algorithm: Some(AlgorithmId::P256),
                issuer_partition: None,
                not_before: ts("2026-11-01T00:00:00Z"),
                not_after: CalendarDuration::days(90)
                    .add_to(ts("2026-11-01T00:00:00Z"))
                    .unwrap(),
                private_store: None,
            },
            &leaf_dir,
        )
        .unwrap();
        let before = load_bundle(&leaf_dir).unwrap();
        assert_eq!(before.manifest.key_location, "host-local");
        assert!(
            before
                .manifest
                .files
                .iter()
                .all(|f| f.visibility != "private")
        );
        assert!(!leaf_dir.join("private").exists());

        // This is the same local fleet-cert operation the host invokes
        // directly. The explicit signer is the local Base issuer bundle;
        // the secrets broker has no serving state or credential input.
        let renewed_dir = tmp.join("secrets-broker-leaf-r2");
        let renewed = engine::renew_leaf(
            &LeafRenewRequest {
                leaf_bundle: leaf_dir,
                issuer_bundle: issuer_dir.clone(),
                issuer_signer: SignerSource {
                    key_dir: issuer_dir.join("private/keys"),
                },
                not_before: ts("2026-12-01T00:00:00Z"),
                not_after: ts("2027-03-01T00:00:00Z"),
                allow_key_reuse: true,
            },
            &renewed_dir,
        )
        .unwrap();
        assert_eq!(renewed.revision, 2);
        assert_eq!(renewed.key_location, "host-local");
        assert!(renewed.files.iter().all(|f| f.visibility != "private"));
        assert_eq!(
            renewed.predecessor.as_deref(),
            Some(before.manifest.bundle_id.as_str())
        );
        assert!(!renewed_dir.join("private").exists());

        // Renewal did not start or populate the secrets-serving path.
        assert_eq!(handle_request(&state, "tok", "GET", "/health", None).0, 503);
        assert_eq!(
            handle_request(&state, "tok", "GET", "/secret/alpha", Some("tok")).0,
            503
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn health_reports_serving_only_after_a_successful_refresh() {
        // oracle (#10868): a live process whose refresh never
        // succeeded (stripped PATH, bws unspawnable) is not serving,
        // so the health probe must fail and init-ensure can replace
        // it; a loaded broker answers 200 with serving=true.
        let state = empty_state();
        *state.last_refresh.write().unwrap() = None;
        let (status, body) = handle_request(&state, "tok", "GET", "/health", None);
        assert_eq!(status, 503);
        assert_eq!(body["serving"], false);
        assert_eq!(body["ok"], false);
        assert!(body.get("refresh_error").is_none());

        *state.last_refresh.write().unwrap() = Some(1);
        let (status, body) = handle_request(&state, "tok", "GET", "/health", None);
        assert_eq!(status, 200);
        assert_eq!(body["serving"], true);
        assert_eq!(body["ok"], true);
    }

    #[test]
    fn refresh_leg_is_published_on_health_and_peer_status() {
        // oracle (#13948 S5 §5.4): before the first successful
        // refresh both surfaces carry a null leg; a recorded leg is
        // published verbatim. `fleet secrets refresh` reports this
        // field, so a leg that never served must never appear.
        let state = empty_state();
        let (_, health) = handle_request(&state, "tok", "GET", "/health", None);
        assert!(health.get("last_refresh_leg").is_some());
        assert!(health["last_refresh_leg"].is_null());
        let (_, status) = handle_request(&state, "tok", "GET", "/peer/status", Some("tok"));
        assert!(status["last_refresh_leg"].is_null());

        *state.last_refresh_leg.write().unwrap() = Some("peer".to_string());
        let (_, health) = handle_request(&state, "tok", "GET", "/health", None);
        assert_eq!(health["last_refresh_leg"], "peer");
        let (_, status) = handle_request(&state, "tok", "GET", "/peer/status", Some("tok"));
        assert_eq!(status["last_refresh_leg"], "peer");
    }

    #[test]
    fn health_publishes_refresh_progress_only_while_refreshing() {
        // oracle (#13081): a heal deciding whether to restart a
        // not-yet-serving broker must be able to see that a first
        // refresh is in flight and how far through the vault it
        // is. In flight, /health carries the progress record
        // (start, fetched, total); idle, the field is null — a
        // finished refresh's final count is never mistaken for
        // live progress.
        let state = empty_state();
        *state.last_refresh.write().unwrap() = None;
        let (_, body) = handle_request(&state, "tok", "GET", "/health", None);
        assert_eq!(body["refresh_progress"], serde_json::Value::Null);

        *state.refreshing.write().unwrap() = true;
        begin_refresh_progress(&state, 221);
        note_refresh_fetch(&state);
        note_refresh_fetch(&state);
        let (status, body) = handle_request(&state, "tok", "GET", "/health", None);
        assert_eq!(status, 503);
        assert_eq!(body["serving"], false);
        assert_eq!(body["refreshing"], true);
        assert_eq!(body["refresh_progress"]["total"], 221);
        assert_eq!(body["refresh_progress"]["fetched"], 2);
        assert!(
            body["refresh_progress"]["started_unix"].as_u64().is_some(),
            "progress carries its start: {body}"
        );

        end_refresh_progress(&state);
        let (_, body) = handle_request(&state, "tok", "GET", "/health", None);
        assert_eq!(body["refresh_progress"], serde_json::Value::Null);
    }

    #[test]
    fn atomic_install_serves_the_whole_set_at_once() {
        // Oracle (#13948 S1): the one-call refresh swaps the whole
        // cache at once — a loaded broker serves every listed name,
        // and `serving` flips with the completed install.
        let state = empty_state();
        *state.last_refresh.write().unwrap() = None;
        let n = install_list_refresh(
            &state,
            &[
                ("id-a".to_string(), "alpha".to_string(), "v-a".to_string()),
                ("id-b".to_string(), "beta".to_string(), "v-b".to_string()),
            ],
            7,
        );
        assert_eq!(n, 2);
        let (status, body) = handle_request(&state, "tok", "GET", "/secret/alpha", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(body["fetched_at_unix"], 7);
        let (status, _) = handle_request(&state, "tok", "GET", "/secret/beta", Some("tok"));
        assert_eq!(status, 200);
    }

    #[test]
    fn secrets_list_answers_a_prefix_with_only_its_names() {
        // #10358 S2 (D6): scoped list, refused empty prefix, unscoped
        // list unchanged.
        let state = empty_state();
        install_list_refresh(
            &state,
            &[
                ("1".to_string(), "alpha".to_string(), "v".to_string()),
                ("2".to_string(), "42.alpha".to_string(), "v".to_string()),
                ("3".to_string(), "42.42.x".to_string(), "v".to_string()),
                ("4".to_string(), "420.y".to_string(), "v".to_string()),
                ("5".to_string(), "43.z".to_string(), "v".to_string()),
            ],
            7,
        );
        let (status, body) =
            handle_request(&state, "tok", "GET", "/secrets?prefix=42", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(body["names"], json!(["42.42.x", "42.alpha"]));
        let (status, body) = handle_request(&state, "tok", "GET", "/secrets?prefix=", Some("tok"));
        assert_eq!(status, 400);
        assert_eq!(body["error"], "empty prefix");
        let (status, body) = handle_request(&state, "tok", "GET", "/secrets", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(
            body["names"],
            json!(["42.42.x", "42.alpha", "420.y", "43.z", "alpha"])
        );
        // A dotted prefix matches as a whole, and the token still gates
        // the scoped form.
        let (status, body) =
            handle_request(&state, "tok", "GET", "/secrets?prefix=42.42", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(body["names"], json!(["42.42.x"]));
        let (status, _) = handle_request(&state, "tok", "GET", "/secrets?prefix=42", None);
        assert_eq!(status, 401);
    }

    #[test]
    fn secrets_list_answers_a_project_with_only_its_names() {
        // #10358 S3 (D8): a project filter answers only names whose
        // recorded project is that id; a name with no recorded
        // project is never claimed, and the filters compose.
        let state = empty_state();
        install_list_refresh(
            &state,
            &[
                ("1".to_string(), "alpha".to_string(), "v".to_string()),
                ("2".to_string(), "42.alpha".to_string(), "v".to_string()),
                ("3".to_string(), "beta".to_string(), "v".to_string()),
            ],
            7,
        );
        {
            let mut projects = state.projects.write().unwrap();
            projects.insert("alpha".to_string(), "proj-1".to_string());
            projects.insert("42.alpha".to_string(), "proj-1".to_string());
            projects.insert("beta".to_string(), "proj-2".to_string());
        }
        let (status, body) =
            handle_request(&state, "tok", "GET", "/secrets?project=proj-1", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(body["names"], json!(["42.alpha", "alpha"]));
        let (status, body) = handle_request(
            &state,
            "tok",
            "GET",
            "/secrets?prefix=42&project=proj-1",
            Some("tok"),
        );
        assert_eq!(status, 200);
        assert_eq!(body["names"], json!(["42.alpha"]));
        let (status, body) = handle_request(
            &state,
            "tok",
            "GET",
            "/secrets?prefix=42&project=proj-2",
            Some("tok"),
        );
        assert_eq!(status, 200);
        assert_eq!(body["names"], json!([]));
        let (status, body) = handle_request(&state, "tok", "GET", "/secrets?project=", Some("tok"));
        assert_eq!(status, 400);
        assert_eq!(body["error"], "empty project");
        // A name whose project record is removed drops out of every
        // project listing but stays in the unfiltered one.
        state.projects.write().unwrap().remove("beta");
        let (status, body) =
            handle_request(&state, "tok", "GET", "/secrets?project=proj-2", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(body["names"], json!([]));
        let (status, body) = handle_request(&state, "tok", "GET", "/secrets", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(body["names"], json!(["42.alpha", "alpha", "beta"]));
    }

    #[test]
    fn secrets_list_prefix_parses_the_query() {
        assert_eq!(secrets_list_prefix("/secrets"), Ok(None));
        assert_eq!(secrets_list_prefix("/secrets?x=1"), Ok(None));
        assert_eq!(
            secrets_list_prefix("/secrets?prefix=42"),
            Ok(Some("42".to_string()))
        );
        assert_eq!(
            secrets_list_prefix("/secrets?x=1&prefix=a%26b"),
            Ok(Some("a&b".to_string()))
        );
        assert_eq!(secrets_list_prefix("/secrets?prefix="), Err("empty prefix"));
        assert_eq!(secrets_list_prefix("/secrets?prefix"), Err("empty prefix"));
        // #10358 S3: project parses the same way, beside prefix.
        assert_eq!(secrets_list_project("/secrets"), Ok(None));
        assert_eq!(
            secrets_list_project("/secrets?prefix=42&project=p%2D1"),
            Ok(Some("p-1".to_string()))
        );
        assert_eq!(
            secrets_list_project("/secrets?project="),
            Err("empty project")
        );
    }

    #[test]
    fn refresh_progress_counts_completions_and_stops_at_the_end() {
        // oracle (#13081): the fetched count is the heal's motion
        // signal — it advances once per completed fetch and the
        // record closes with the refresh, so a wedged refresh
        // (count frozen across probes) is distinguishable from a
        // slow one (count advancing).
        let state = empty_state();
        begin_refresh_progress(&state, 3);
        for want in 1..=3 {
            note_refresh_fetch(&state);
            let p = state.refresh_progress.read().unwrap().expect("in flight");
            assert_eq!(p.fetched, want);
            assert_eq!(p.total, 3);
        }
        end_refresh_progress(&state);
        assert!(state.refresh_progress.read().unwrap().is_none());
        // A stray completion outside a refresh records nothing.
        note_refresh_fetch(&state);
        assert!(state.refresh_progress.read().unwrap().is_none());
    }

    #[test]
    fn not_loaded_503_names_the_refresh_failure() {
        // oracle (#10743): a broker that has never loaded because
        // its refresh is failing says why on the 503, so a client
        // surfaces the cause instead of a bare "not loaded yet".
        let state = empty_state();
        *state.last_refresh.write().unwrap() = None;
        *state.last_refresh_error.write().unwrap() =
            Some("bws secret list -o json failed: spawn failed: entity not found".to_string());
        let (status, body) = handle_request(&state, "tok", "GET", "/secret/alpha", Some("tok"));
        assert_eq!(status, 503);
        assert_eq!(body["error"], "secrets not loaded yet");
        assert_eq!(
            body["refresh_error"],
            "bws secret list -o json failed: spawn failed: entity not found"
        );
    }

    #[test]
    fn targeted_project_readthrough_survives_full_list_timeout_and_reports_its_source() {
        // Oracle: when the named secret is in the configured project,
        // a project-scoped list plus `secret get` succeeds even though
        // the full-vault list would time out; the HTTP result retains
        // its read-through source and the fixture value stays test-only.
        let state = empty_state();
        *state.last_refresh.write().unwrap() = Some(1);
        let runner = targeted_lookup_runner(
            Ok(json!([{"id":"id-fixture","key":"new.name"}]).to_string()),
            Err("timed out after 60s".to_string()),
            Ok(json!({"value":"fixture-value-not-a-secret"}).to_string()),
        );
        let fetch = |name: &str| fetch_one_with_runner(name, Some("project-fixture"), &runner);
        let readthrough =
            |state: &std::sync::Arc<State>, name: &str| fetch_through_with(state, name, &fetch);

        let (status, body) = handle_request_with_body_and_readthrough(
            &state,
            "tok",
            "GET",
            "/secret/new.name",
            Some("tok"),
            &[],
            &readthrough,
        );

        assert_eq!(status, 200);
        assert_eq!(body["value"], "fixture-value-not-a-secret");
        assert_eq!(body["source"], "bitwarden-read-through");
        assert_eq!(
            *runner.calls.lock().unwrap(),
            vec![
                vec!["secret", "list", "project-fixture", "-o", "json"],
                vec!["secret", "get", "id-fixture", "-o", "json"],
            ]
        );
    }

    #[test]
    fn targeted_lookup_absence_checks_the_global_list_before_returning_not_found() {
        // Oracle: absence from the configured write project alone is
        // not treated as global absence; the existing cross-project
        // check still determines the broker's 404 path.
        let state = empty_state();
        *state.last_refresh.write().unwrap() = Some(1);
        let runner = targeted_lookup_runner(
            Ok("[]".to_string()),
            Ok("[]".to_string()),
            Ok("{}".to_string()),
        );
        let fetch = |name: &str| fetch_one_with_runner(name, Some("project-fixture"), &runner);
        let readthrough =
            |state: &std::sync::Arc<State>, name: &str| fetch_through_with(state, name, &fetch);
        let (status, body) = handle_request_with_body_and_readthrough(
            &state,
            "tok",
            "GET",
            "/secret/absent.name",
            Some("tok"),
            &[],
            &readthrough,
        );
        assert_eq!(status, 404);
        assert_eq!(body["error"], "no such secret");
        assert_eq!(
            *runner.calls.lock().unwrap(),
            vec![
                vec!["secret", "list", "project-fixture", "-o", "json"],
                vec!["secret", "list", "-o", "json"],
            ]
        );
    }

    #[test]
    fn targeted_lookup_failure_remains_a_source_error() {
        // Oracle: an unavailable project-scoped lookup cannot become a
        // false 404, and it does not silently retry through the slow
        // full-vault listing path.
        let state = empty_state();
        *state.last_refresh.write().unwrap() = Some(1);
        let runner = targeted_lookup_runner(
            Err("timed out after 60s".to_string()),
            Ok("[]".to_string()),
            Ok("{}".to_string()),
        );
        let fetch = |name: &str| fetch_one_with_runner(name, Some("project-fixture"), &runner);
        let readthrough =
            |state: &std::sync::Arc<State>, name: &str| fetch_through_with(state, name, &fetch);
        let (status, body) = handle_request_with_body_and_readthrough(
            &state,
            "tok",
            "GET",
            "/secret/new.name",
            Some("tok"),
            &[],
            &readthrough,
        );
        assert_eq!(status, 502);
        assert_eq!(body["error"], "bitwarden read-through failed");
        assert_eq!(
            *runner.calls.lock().unwrap(),
            vec![vec!["secret", "list", "project-fixture", "-o", "json"]]
        );
    }

    #[test]
    fn read_through_installs_the_fetched_value_in_the_cache() {
        let state = empty_state();
        let calls = AtomicUsize::new(0);
        let fetch = |_: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(Some("fixture-value-not-a-secret".to_string()))
        };
        let v = fetch_through_with(&state, "new.name", &fetch).unwrap();
        assert_eq!(v.as_deref(), Some("fixture-value-not-a-secret"));
        assert_eq!(
            state
                .secrets
                .read()
                .unwrap()
                .get("new.name")
                .map(|c| c.value.as_str()),
            Some("fixture-value-not-a-secret")
        );
        // Second read is a cache hit: no further fetch.
        let v = fetch_through_with(&state, "new.name", &fetch).unwrap();
        assert_eq!(v.as_deref(), Some("fixture-value-not-a-secret"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn read_through_not_found_is_returned_but_never_cached() {
        let state = empty_state();
        let calls = AtomicUsize::new(0);
        let fetch = |_: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(None)
        };
        assert_eq!(fetch_through_with(&state, "absent.name", &fetch), Ok(None));
        assert!(!state.secrets.read().unwrap().contains_key("absent.name"));
        // No negative caching: the next miss asks the source again.
        assert_eq!(fetch_through_with(&state, "absent.name", &fetch), Ok(None));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn read_through_failure_is_returned_but_never_cached() {
        let state = empty_state();
        let fetch = |_: &str| Err("exit status 1".to_string());
        let err = fetch_through_with(&state, "any.name", &fetch).unwrap_err();
        assert_eq!(err, "exit status 1");
        assert!(!state.secrets.read().unwrap().contains_key("any.name"));
    }

    #[test]
    fn concurrent_misses_for_one_name_fetch_exactly_once() {
        let state = empty_state();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let state = Arc::clone(&state);
            let calls = Arc::clone(&calls);
            handles.push(std::thread::spawn(move || {
                let fetch = |_: &str| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    Ok(Some("fixture-value-not-a-secret".to_string()))
                };
                fetch_through_with(&state, "hot.name", &fetch)
            }));
        }
        for h in handles {
            let v = h.join().unwrap().unwrap();
            assert_eq!(v.as_deref(), Some("fixture-value-not-a-secret"));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn url_decode_keeps_plus_literal_in_a_path_segment() {
        // A secret name containing + is client-legal (fleet-secrets
        // validate_name permits it) and reaches the broker raw; decoding
        // it to a space looked the name up under the wrong spelling.
        assert_eq!(url_decode("a+b"), "a+b");
        assert_eq!(url_decode("+"), "+");
    }

    #[test]
    fn url_decode_still_decodes_percent_escapes() {
        assert_eq!(url_decode("a%2Bb"), "a+b");
        assert_eq!(url_decode("a%20b"), "a b");
        assert_eq!(url_decode("alpha"), "alpha");
        // Malformed escapes stay literal.
        assert_eq!(url_decode("a%2"), "a%2");
        assert_eq!(url_decode("a%zz"), "a%zz");
    }

    #[test]
    fn parse_list_entries_keeps_well_formed_entries_in_order() {
        let list = serde_json::json!([
            {"id": "id-1", "key": "alpha", "value": "x"},
            {"id": "id-2", "key": "beta", "value": "y"}
        ]);
        assert_eq!(
            parse_list_entries(&list).unwrap(),
            vec![
                ("id-1".to_string(), "alpha".to_string(), "x".to_string()),
                ("id-2".to_string(), "beta".to_string(), "y".to_string())
            ]
        );
    }

    #[test]
    fn parse_list_entries_fails_whole_on_a_malformed_entry() {
        // #6568/#5504: any entry with a missing or non-string id,
        // key, or value fails the parse, so a refresh can never
        // install a partial listing and evict a cached secret.
        for bad in [
            serde_json::json!([{"key": "alpha"}]),
            serde_json::json!([{"id": 7, "key": "alpha", "value": "x"}]),
            serde_json::json!([{"id": "id-1", "value": "x"}]),
            serde_json::json!([{"id": "id-1", "key": 7, "value": "x"}]),
            serde_json::json!([{"id": "id-1", "key": "alpha"}]),
            serde_json::json!([{"id": "id-1", "key": "alpha", "value": 7}]),
            serde_json::json!([{"id": "id-1", "key": "alpha", "value": "x"}, {"id": "id-2", "key": "beta"}]),
        ] {
            assert!(parse_list_entries(&bad).is_err(), "accepted {bad}");
        }
        assert!(parse_list_entries(&serde_json::json!({"not": "array"})).is_err());
    }

    #[test]
    fn resolve_list_id_distinguishes_absent_from_malformed() {
        let list = serde_json::json!([
            {"id": "id-1", "key": "alpha"},
            {"id": "id-2", "key": "beta"}
        ]);
        assert_eq!(
            resolve_list_id(&list, "beta").unwrap(),
            Some("id-2".to_string())
        );
        assert_eq!(resolve_list_id(&list, "absent").unwrap(), None);
        assert_eq!(
            resolve_list_id(&serde_json::json!([]), "alpha").unwrap(),
            None
        );
        // #6568: a key-matching entry with a missing or non-string
        // id is a source failure, not "not in the vault".
        let missing = serde_json::json!([{"key": "alpha"}]);
        assert!(resolve_list_id(&missing, "alpha").is_err());
        let non_string = serde_json::json!([{"id": 7, "key": "alpha"}]);
        assert!(resolve_list_id(&non_string, "alpha").is_err());
        assert!(resolve_list_id(&serde_json::json!({"not": "array"}), "alpha").is_err());
    }

    fn seeded_state(entries: &[(&str, &str, u64)]) -> Arc<State> {
        let state = empty_state();
        {
            let mut secrets = state.secrets.write().unwrap();
            for (k, v, at) in entries {
                secrets.insert(
                    k.to_string(),
                    CachedSecret {
                        // Fixture predates id tracking: unknown id,
                        // retained conservatively by the delta diff.
                        id: String::new(),
                        value: v.to_string(),
                        fetched_at_unix: *at,
                    },
                );
            }
        }
        state
    }

    /// S2 fixture: cache entries with known Bitwarden ids, as a
    /// successful refresh would leave them.
    fn seeded_state_ids(entries: &[(&str, &str, &str, u64)]) -> Arc<State> {
        let state = empty_state();
        {
            let mut secrets = state.secrets.write().unwrap();
            for (id, k, v, at) in entries {
                secrets.insert(
                    k.to_string(),
                    CachedSecret {
                        id: id.to_string(),
                        value: v.to_string(),
                        fetched_at_unix: *at,
                    },
                );
            }
        }
        state
    }

    #[test]
    fn install_list_refresh_replaces_cache_and_drops_delisted() {
        // Oracle (#13948 S1): a validated complete list replaces the
        // whole cache; a cached name absent from the list is evicted
        // (the list is authoritative for existence, #6568) and the
        // successful-refresh watermark advances.
        let state = seeded_state(&[("alpha", "old-alpha", 100), ("gamma", "old-gamma", 100)]);
        let n = install_list_refresh(
            &state,
            &[
                (
                    "id-a".to_string(),
                    "alpha".to_string(),
                    "new-alpha".to_string(),
                ),
                (
                    "id-d".to_string(),
                    "delta".to_string(),
                    "fresh-delta".to_string(),
                ),
            ],
            200,
        );
        assert_eq!(n, 2);
        let secrets = state.secrets.read().unwrap();
        assert_eq!(
            secrets.get("alpha"),
            Some(&CachedSecret {
                id: "id-a".to_string(),
                value: "new-alpha".to_string(),
                fetched_at_unix: 200
            })
        );
        assert!(!secrets.contains_key("gamma"));
        assert_eq!(secrets.get("delta").map(|c| c.fetched_at_unix), Some(200));
        assert_eq!(*state.last_refresh.read().unwrap(), Some(200));
    }

    #[test]
    fn failed_or_partial_list_refresh_applies_nothing() {
        // Oracle (#5504): if the upstream list is malformed/partial,
        // neither cached values nor the successful-refresh watermark
        // change. A valid complete list may evict a delisted name, but
        // only after every entry has validated.
        let state = seeded_state(&[("alpha", "old-alpha", 100), ("beta", "old-beta", 100)]);
        let partial = serde_json::json!([
            {"id": "id-a", "key": "alpha", "value": "new-alpha"},
            {"id": "id-b", "key": "beta"}
        ]);

        assert!(apply_list_refresh(&state, &partial, 200).is_err());
        let secrets = state.secrets.read().unwrap();
        assert_eq!(secrets.len(), 2);
        assert_eq!(
            secrets
                .get("alpha")
                .map(|s| (s.value.as_str(), s.fetched_at_unix)),
            Some(("old-alpha", 100))
        );
        assert_eq!(
            secrets
                .get("beta")
                .map(|s| (s.value.as_str(), s.fetched_at_unix)),
            Some(("old-beta", 100))
        );
        assert_eq!(*state.last_refresh.read().unwrap(), Some(1));
    }

    #[test]
    fn secret_response_exposes_age_and_source() {
        // #6767: a rotation runbook must be able to tell whether it
        // is verifying the broker or Bitwarden — the cache response
        // names its source and the value's fetch time and age.
        let at = now_unix() - 120;
        let state = seeded_state(&[("alpha", "fixture-value-not-a-secret", at)]);
        let (status, body) = handle_request(&state, "tok", "GET", "/secret/alpha", Some("tok"));
        assert_eq!(status, 200);
        assert_eq!(body["source"], "cache");
        assert_eq!(body["fetched_at_unix"], at);
        let age = body["age_seconds"].as_u64().expect("age present");
        assert!((120..130).contains(&age), "age {age}");
    }

    #[test]
    fn rfc3339_parses_the_live_bws_revision_shape() {
        // Oracle: `bws secret list` revisionDate looks like
        // 2026-10-07T07:23:52.457179600Z (9-digit fraction, Z).
        let live = parse_rfc3339_unix("2026-10-07T07:23:52.457179600Z").expect("live shape");
        assert_eq!(
            live,
            parse_rfc3339_unix("2026-10-07T07:23:52Z").expect("plain")
        );
        assert_eq!(
            live,
            parse_rfc3339_unix("2026-10-07T09:23:52+02:00").expect("offset")
        );
        assert_eq!(
            parse_rfc3339_unix("2026-10-07T09:23:52+02:00").expect("offset"),
            parse_rfc3339_unix("2026-10-07T07:23:52Z").expect("z")
        );
        // Absolute anchor (verified against `date -u -d`): 2026-01-01T00:00:00Z.
        assert_eq!(parse_rfc3339_unix("2026-01-01T00:00:00Z"), Some(1767225600));
        for bad in [
            "",
            "not-a-date",
            "2026-13-01T00:00:00Z",
            "2026-01-01 00:00:00",
            "2026-01-01T25:00:00Z",
            // Non-ASCII must return None, never panic (#21001): the
            // pre-fix `split_at`/`&tail[1..3]` byte slicing panicked on
            // inputs whose multi-byte characters straddle those offsets.
            "ééé",
            "2026-01-01T00:00:00+éé:00",
            "2026-01-01T00:00:00Zé",
            "2026-01-01T00:00:00+02:0é",
        ] {
            assert_eq!(parse_rfc3339_unix(bad), None, "reject {bad}");
        }
    }

    #[test]
    fn delta_refresh_applies_exactly_the_changed_entry() {
        // Proof (1): one secret changed upstream → exactly one entry
        // applied; the untouched entry keeps its old value AND its
        // old fetch time; the delisted id is evicted.
        let state = seeded_state_ids(&[
            ("id-a", "alpha", "old-alpha", 100),
            ("id-b", "beta", "old-beta", 100),
            ("id-g", "gamma", "old-gamma", 100),
        ]);
        let entries = vec![
            (
                "id-a".to_string(),
                "alpha".to_string(),
                "new-alpha-upstream".to_string(),
                Some(900),
            ),
            (
                "id-b".to_string(),
                "beta".to_string(),
                "new-beta".to_string(),
                Some(1100),
            ),
        ];
        let out = apply_delta_refresh(&state, &entries, Some(1000), 2000, 1940);
        assert_eq!(
            out,
            DeltaOutcome {
                applied: 1,
                deleted: 1,
                total: 2
            }
        );
        let secrets = state.secrets.read().unwrap();
        // Below-watermark entry: value and fetch time untouched.
        assert_eq!(
            secrets
                .get("alpha")
                .map(|c| (c.value.as_str(), c.fetched_at_unix)),
            Some(("old-alpha", 100))
        );
        assert_eq!(
            secrets
                .get("beta")
                .map(|c| (c.value.as_str(), c.fetched_at_unix)),
            Some(("new-beta", 2000))
        );
        assert!(!secrets.contains_key("gamma"));
        // Single quantity: the watermark advances to start-minus-skew.
        assert_eq!(*state.last_refresh.read().unwrap(), Some(1940));
    }

    #[test]
    fn delta_refresh_with_no_changes_is_a_noop_beyond_the_list_call() {
        // Proof (2): nothing newer than the watermark → zero applies,
        // zero evictions, cached fetch times bit-identical; the
        // watermark still advances to the new refresh start-minus-skew.
        let state = seeded_state_ids(&[
            ("id-a", "alpha", "old-alpha", 100),
            ("id-b", "beta", "old-beta", 100),
        ]);
        let entries = vec![
            (
                "id-a".to_string(),
                "alpha".to_string(),
                "old-alpha".to_string(),
                Some(500),
            ),
            (
                "id-b".to_string(),
                "beta".to_string(),
                "old-beta".to_string(),
                Some(900),
            ),
        ];
        let out = apply_delta_refresh(&state, &entries, Some(1000), 2000, 1940);
        assert_eq!(
            out,
            DeltaOutcome {
                applied: 0,
                deleted: 0,
                total: 2
            }
        );
        let secrets = state.secrets.read().unwrap();
        assert_eq!(
            secrets
                .get("alpha")
                .map(|c| (c.value.as_str(), c.fetched_at_unix)),
            Some(("old-alpha", 100))
        );
        assert_eq!(
            secrets
                .get("beta")
                .map(|c| (c.value.as_str(), c.fetched_at_unix)),
            Some(("old-beta", 100))
        );
        assert_eq!(*state.last_refresh.read().unwrap(), Some(1940));
    }

    #[test]
    fn delta_refresh_entry_without_a_stamp_is_applied_conservatively() {
        // A missing/unparseable revisionDate is not a validation
        // failure and never skips the entry — it may have changed.
        let list = serde_json::json!([
            {"id": "id-a", "key": "alpha", "value": "v-a"},
            {"id": "id-b", "key": "beta", "value": "v-b", "revisionDate": "not-a-date"}
        ]);
        let entries = parse_delta_entries(&list).expect("stamps never fail validation");
        assert_eq!(entries[0].3, None);
        assert_eq!(entries[1].3, None);
        let state = seeded_state_ids(&[("id-a", "alpha", "old-a", 100)]);
        let out = apply_delta_refresh(&state, &entries, Some(1000), 2000, 1940);
        assert_eq!(out.applied, 2);
        assert_eq!(
            state
                .secrets
                .read()
                .unwrap()
                .get("alpha")
                .map(|c| c.value.as_str()),
            Some("v-a")
        );
    }

    #[test]
    fn delta_refresh_retains_unknown_id_entries_it_cannot_prove_absent() {
        // Read-through installs (#6275) carry no Bitwarden id; the
        // id-set diff cannot prove them absent, so they survive a
        // refresh that does not list their name.
        let state = seeded_state(&[("rt-name", "rt-value", 100)]);
        let entries = vec![(
            "id-a".to_string(),
            "alpha".to_string(),
            "v-a".to_string(),
            Some(500),
        )];
        let out = apply_delta_refresh(&state, &entries, Some(1000), 2000, 1940);
        assert_eq!(out.deleted, 0);
        assert!(state.secrets.read().unwrap().contains_key("rt-name"));
    }

    #[test]
    fn malformed_delta_list_applies_nothing_including_the_watermark() {
        // Proof (#5504) at the delta gate: a partial list fails
        // before the cache is touched — values, fetch times, and the
        // watermark are all bit-identical afterwards.
        let state = seeded_state_ids(&[("id-a", "alpha", "old-alpha", 100)]);
        *state.last_refresh.write().unwrap() = Some(1000);
        let partial = serde_json::json!([
            {"id": "id-a", "key": "alpha", "value": "new-alpha", "revisionDate": "2026-01-01T00:00:00Z"},
            {"id": "id-b", "key": "beta"}
        ]);
        assert!(parse_delta_entries(&partial).is_err());
        let secrets = state.secrets.read().unwrap();
        assert_eq!(secrets.len(), 1);
        assert_eq!(
            secrets
                .get("alpha")
                .map(|c| (c.value.as_str(), c.fetched_at_unix)),
            Some(("old-alpha", 100))
        );
        assert_eq!(*state.last_refresh.read().unwrap(), Some(1000));
    }

    #[test]
    fn skew_window_change_is_still_applied_on_the_next_refresh() {
        // Proof (4, skew): the watermark is refresh-start minus
        // WATERMARK_SKEW_S, so an entry revised DURING the refresh
        // window (after start, before the list lands) still reads as
        // newer on the following tick.
        assert_eq!(WATERMARK_SKEW_S, 60);
        let start = 2000u64;
        let watermark_new = start - WATERMARK_SKEW_S;
        let state = seeded_state_ids(&[("id-a", "alpha", "old-a", 100)]);
        // Entry revised at 1990: inside the skew window behind start.
        let entries = vec![(
            "id-a".to_string(),
            "alpha".to_string(),
            "mid-refresh-value".to_string(),
            entry_revision_unix(&serde_json::json!({"revisionDate": "1970-01-01T00:33:10Z"})),
        )];
        assert_eq!(entries[0].3, Some(1990));
        let out = apply_delta_refresh(&state, &entries, Some(1000), 2100, watermark_new);
        assert_eq!(out.applied, 1);
        assert_eq!(*state.last_refresh.read().unwrap(), Some(watermark_new));
        // And the NEXT refresh, filtering against the persisted
        // watermark, still sees it as newer (1990 > 1940): re-apply
        // is idempotent, never a skip.
        let out2 = apply_delta_refresh(&state, &entries, Some(watermark_new), 2200, 2140);
        assert_eq!(out2.applied, 1);
        assert_eq!(
            state
                .secrets
                .read()
                .unwrap()
                .get("alpha")
                .map(|c| c.value.as_str()),
            Some("mid-refresh-value")
        );
    }

    #[test]
    fn watermark_round_trips_through_the_file_atomically() {
        // Proof (3/4, durability): persist + reload returns the exact
        // watermark; a torn write can never leave a half file behind
        // (write-temp-then-rename) — simulated here by asserting the
        // file bytes are exactly the decimal form.
        let dir = std::env::temp_dir().join(format!("wm-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("watermark");
        // SAFETY: the watermark path override is test-only and no
        // other test in this module reads it concurrently.
        unsafe {
            std::env::set_var(
                "SECRETS_BROKER_WATERMARK_FILE",
                path.to_string_lossy().to_string(),
            );
        }
        persist_watermark(1940).expect("persist");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1940\n");
        assert_eq!(load_watermark(), Some(1940));
        // A garbage file is a cold start, never a crash.
        std::fs::write(&path, "torn-half").unwrap();
        assert_eq!(load_watermark(), None);
        std::fs::remove_dir_all(&dir).ok();
        unsafe {
            std::env::remove_var("SECRETS_BROKER_WATERMARK_FILE");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// PBT (#6568/#5504, testing doctrine): the strict list parser
        /// succeeds iff every generated entry has string `id`, `key`,
        /// and `value` fields, and on success output exactly preserves
        /// those triples in order. Oracle: well-formedness recomputed
        /// from the generated payload itself.
        #[test]
        fn parse_list_entries_succeeds_iff_every_entry_is_well_formed(
            entries in proptest::collection::vec(
                (0u8..3, 0u8..3, 0u8..3, "[a-z]{0,6}", "[a-z]{0,6}", "[a-z]{0,6}"),
                0..12,
            )
        ) {
            let list = serde_json::Value::Array(
                entries
                    .into_iter()
                    .map(|(id_kind, key_kind, value_kind, id_s, key_s, value_s)| {
                        let mut obj = serde_json::Map::new();
                        match id_kind {
                            1 => {
                                obj.insert("id".to_string(), serde_json::json!(id_s));
                            }
                            2 => {
                                obj.insert("id".to_string(), serde_json::json!(42));
                            }
                            _ => {}
                        }
                        match key_kind {
                            1 => {
                                obj.insert("key".to_string(), serde_json::json!(key_s));
                            }
                            2 => {
                                obj.insert("key".to_string(), serde_json::json!(true));
                            }
                            _ => {}
                        }
                        match value_kind {
                            1 => {
                                obj.insert("value".to_string(), serde_json::json!(value_s));
                            }
                            2 => {
                                obj.insert("value".to_string(), serde_json::json!(true));
                            }
                            _ => {}
                        }
                        serde_json::Value::Object(obj)
                    })
                    .collect(),
            );
            let expected: Option<Vec<(String, String, String)>> = list
                .as_array()
                .unwrap()
                .iter()
                .map(|s| {
                    match (
                        s.get("id").and_then(|v| v.as_str()),
                        s.get("key").and_then(|v| v.as_str()),
                        s.get("value").and_then(|v| v.as_str()),
                    ) {
                        (Some(i), Some(k), Some(v)) => {
                            Some((i.to_string(), k.to_string(), v.to_string()))
                        }
                        _ => None,
                    }
                })
                .collect();
            match expected {
                Some(pairs) => prop_assert_eq!(parse_list_entries(&list).unwrap(), pairs),
                None => prop_assert!(parse_list_entries(&list).is_err()),
            }
        }
    }

    #[test]
    fn ttl_unset_uses_the_documented_default() {
        let parsed = parse_ttl_s(None).expect("unset is valid");
        assert_eq!(parsed.ttl_s, DEFAULT_TTL_S);
        assert_eq!(parsed.warning, None);
    }

    #[test]
    fn ttl_valid_values_are_honored() {
        for (raw, want) in [("900", 900), ("60", 60), ("30", MIN_TTL_S), (" 120 ", 120)] {
            let parsed = parse_ttl_s(Some(raw)).expect("valid value");
            assert_eq!(parsed.ttl_s, want, "raw={raw:?}");
            assert_eq!(parsed.warning, None);
        }
    }

    #[test]
    fn ttl_zero_and_below_minimum_are_refused() {
        // #5860: TTL_S=0 spun the refresh loop at ~110 full vault
        // refreshes/sec. The refusal names the variable and the value.
        for raw in ["0", "1", "29"] {
            let err = parse_ttl_s(Some(raw)).expect_err("below-minimum must refuse");
            assert!(err.contains("SECRETS_BROKER_TTL_S"), "error: {err}");
            assert!(err.contains(raw), "error: {err}");
        }
    }

    fn sh_runner(timeout: Duration) -> super::BwsRunner {
        super::BwsRunner {
            token: "tok".to_string(),
            timeout,
        }
    }

    #[test]
    fn bws_child_that_never_exits_fails_at_the_deadline() {
        // #10871 oracle: a child that never exits must come back as
        // an error near its deadline, not block its caller forever.
        use fleet_secrets::CommandRunner;
        let started = std::time::Instant::now();
        let err = sh_runner(Duration::from_millis(300))
            .run("/bin/sh", &["-c", "exec sleep 600"])
            .expect_err("a hung child must fail");
        assert!(err.contains("timed out"), "error: {err}");
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn bws_child_within_the_deadline_returns_its_stdout() {
        use fleet_secrets::CommandRunner;
        let out = sh_runner(Duration::from_secs(20))
            .run("/bin/sh", &["-c", "printf '{\"value\":\"x\"}'"])
            .expect("a prompt child succeeds");
        assert_eq!(out, "{\"value\":\"x\"}");
    }

    #[test]
    fn bws_child_failure_reports_only_the_exit_status() {
        use fleet_secrets::CommandRunner;
        let err = sh_runner(Duration::from_secs(20))
            .run("/bin/sh", &["-c", "echo vault-material >&2; exit 3"])
            .expect_err("a non-zero exit is an error");
        assert!(!err.contains("vault-material"), "error: {err}");
    }

    #[test]
    fn ttl_garbage_defaults_with_a_warning_naming_the_value() {
        for raw in ["abc", "60s", "-5", ""] {
            let parsed = parse_ttl_s(Some(raw)).expect("garbage falls back, never refuses");
            assert_eq!(parsed.ttl_s, DEFAULT_TTL_S, "raw={raw:?}");
            let warning = parsed.warning.expect("the fallback must not be silent");
            assert!(
                warning.contains("SECRETS_BROKER_TTL_S"),
                "warning: {warning}"
            );
            assert!(warning.contains(raw), "warning: {warning}");
        }
    }

    fn set_of(pairs: &[(&str, &str)]) -> HashMap<String, CachedSecret> {
        pairs
            .iter()
            .map(|(n, v)| {
                (
                    n.to_string(),
                    CachedSecret {
                        id: format!("id-{n}"),
                        value: v.to_string(),
                        fetched_at_unix: 0,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn peer_set_hash_is_equal_for_equal_sets_regardless_of_insertion_order() {
        let a = set_of(&[("alpha", "1"), ("beta", "2")]);
        let b = set_of(&[("beta", "2"), ("alpha", "1")]);
        assert_eq!(keyed_set_hash("tok", &a), keyed_set_hash("tok", &b));
        assert_eq!(keyed_set_hash("tok", &a).1, 2);
    }

    #[test]
    fn peer_set_hash_changes_when_one_value_flips() {
        let a = set_of(&[("alpha", "1"), ("beta", "2")]);
        let b = set_of(&[("alpha", "1"), ("beta", "3")]);
        assert_ne!(keyed_set_hash("tok", &a).0, keyed_set_hash("tok", &b).0);
    }

    #[test]
    fn peer_set_hash_is_keyed_by_the_peer_token() {
        let a = set_of(&[("alpha", "1")]);
        assert_ne!(keyed_set_hash("tok", &a).0, keyed_set_hash("other", &a).0);
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_case_1() {
        let key = [0x0bu8; 20];
        let out: String = hmac_sha256(&key, b"Hi There")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            out,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn peer_status_returns_keyed_set_metadata_to_an_authenticated_peer() {
        let state = empty_state();
        let secrets = set_of(&[("alpha", "1"), ("beta", "2")]);
        *state.secrets.write().unwrap() = secrets.clone();
        *state.last_refresh.write().unwrap() = Some(42);

        let (status, body) = handle_request(&state, "tok", "GET", "/peer/status", Some("tok"));

        assert_eq!(status, 200);
        assert_eq!(body["set_hash"], keyed_set_hash("tok", &secrets).0);
        assert_eq!(body["count"], 2);
        assert_eq!(body["last_upstream_refresh_at"], 42);
    }

    #[test]
    fn peer_full_set_is_authenticated_and_contains_the_complete_cache() {
        let state = empty_state();
        *state.secrets.write().unwrap() = set_of(&[("alpha", "one"), ("beta", "two")]);
        state.projects.write().unwrap().extend([
            ("alpha".into(), "project-a".into()),
            ("beta".into(), "project-b".into()),
        ]);
        let (status, body) = handle_request(&state, "tok", "GET", "/peer/secrets", Some("tok"));
        assert_eq!(status, 200);
        let rows = body["secrets"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["name"], "alpha");
        assert_eq!(rows[1]["name"], "beta");
        assert_eq!(rows[0]["id"], "id-alpha");
        assert_eq!(rows[1]["id"], "id-beta");
        assert_eq!(rows[0]["projectId"], "project-a");
        assert_eq!(rows[1]["projectId"], "project-b");
    }

    #[test]
    fn peer_full_set_adoption_preserves_project_metadata() {
        let secrets = set_of(&[("alpha", "one"), ("beta", "two")]);
        let (set_hash, count) = keyed_set_hash("tok", &secrets);
        let rows = vec![
            json!({"name":"alpha","id":"id-alpha","value":"one","projectId":"project-a"}),
            json!({"name":"beta","id":"id-beta","value":"two","projectId":"project-b"}),
        ];

        let (adopted, projects) = parse_peer_secrets("tok", &rows, count as u64, &set_hash)
            .expect("the advertised hash and count match the complete peer set");
        assert_eq!(keyed_set_hash("tok", &adopted).0, set_hash);
        assert_eq!(projects.get("alpha").map(String::as_str), Some("project-a"));
        assert_eq!(projects.get("beta").map(String::as_str), Some("project-b"));
    }

    #[test]
    fn peer_status_refuses_missing_or_wrong_peer_tokens() {
        let state = empty_state();

        for provided in [None, Some("wrong")] {
            let (status, body) = handle_request(&state, "tok", "GET", "/peer/status", provided);
            assert_eq!(status, 401);
            assert_eq!(body["error"], "unauthorized");
        }
    }

    #[test]
    fn peer_status_is_not_routed_when_the_feature_is_disabled() {
        let state = empty_state_with_peer_status_enabled(false);

        let (status, body) = handle_request(&state, "tok", "GET", "/peer/status", Some("tok"));

        assert_eq!(status, 404);
        assert_eq!(body["error"], "not found");
    }
}
