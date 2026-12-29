//! `fleet gh` credential/token cache (developing-today/code#10742).
//!
//! Every `fleet gh` call used to re-resolve secrets, re-sign App
//! JWTs, re-list installations and re-mint installation tokens; the
//! 2026-11-16 closure watchdog could not clear a ~41h backlog in
//! 10 min partly for want of this. The daemon below caches all
//! four, memory-only:
//!
//! * secret resolutions — short TTL ([`SECRET_TTL_SECS`]);
//! * App JWTs — cached within their expiry (the mint reports its
//!   own TTL, already skewed);
//! * installation tokens — cached until shortly before their
//!   `expires_at` (the mint reports its own TTL, already skewed);
//! * installation lists, per App — TTL ([`INSTALLATIONS_TTL_SECS`]).
//!
//! Minting is single-flight per key: concurrent requests for one
//! key block on the in-flight mint instead of duplicating it.
//! Nothing is ever written to disk; a daemon restart is a cold
//! cache, never a stale one.
//!
//! Resilience bounds (code#16826, the `fleet gh` fallback chain):
//! a waiter on an in-flight mint gives up after
//! [`SINGLE_FLIGHT_WAIT`] and receives the cached-failure path —
//! the mint itself is owned by its own thread and continues to
//! its [`MINT_UPSTREAM_TIMEOUT`]-bounded end, populating the
//! cache for the next caller. Mint/resolution failures are
//! cached for [`FAILURE_TTL_SECS`] so a dead upstream is not
//! re-probed by every request queued behind it.
//!
//! The wire is newline-delimited JSON over TCP (one request object
//! per line, one response object per line), so both the localhost
//! daemon and the laptop daemon serve the same client.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long a resolved secret stays cached: secrets can rotate at
/// any time, so the cache only smooths bursts within one watchdog
/// sweep, never pins a value.
pub const SECRET_TTL_SECS: u64 = 60;
/// How long one App's installation list stays cached: installs
/// change only when the App is (un)installed somewhere — minutes
/// stale is harmless (a miss resolves to "no installation", which
/// fails over to the next rotation source with a named error).
pub const INSTALLATIONS_TTL_SECS: u64 = 300;
/// Seconds shaved off a minted credential's own lifetime before it
/// is cached: a JWT or installation token is served only while it
/// still has this much life left.
pub const EXPIRY_SKEW_SECS: u64 = 60;
/// Floor for a cached token TTL: a mint that reports near-zero life
/// is still served once, but never cached beyond one second.
pub const MIN_TOKEN_TTL_SECS: u64 = 1;

/// The fallback chain's timeout budget (code#16826 design §5),
/// one source of truth for the client, the daemon, and status.
/// The client deliberately gives up on a daemon (5s) before the
/// daemon gives up on a mint (single-flight wait 10s, upstream
/// 15s): the daemon keeps minting on its own thread and caches
/// the result, so the next call hits — a client that waits for
/// mints re-creates the convoy behind a stuck upstream that
/// wedged the daemon on 2026-11-29.
/// TCP connect to one cache tier (local or laptop daemon).
pub const TIER_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// One whole daemon request from the client.
pub const TIER_DAEMON_TIMEOUT: Duration = Duration::from_secs(5);
/// One whole Cloudflare tier-3 request (connect+TLS+response).
pub const TIER_CF_TIMEOUT: Duration = Duration::from_secs(8);
/// Total bound on one upstream api.github.com mint call
/// (the connect phase inside it is capped at 5s).
pub const MINT_UPSTREAM_TIMEOUT: Duration = Duration::from_secs(15);
/// Connect phase bound inside a mint call.
pub const MINT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long one waiter blocks on an in-flight mint before the
/// daemon answers with the cached-failure path instead.
pub const SINGLE_FLIGHT_WAIT: Duration = Duration::from_secs(10);
/// Total deadline on one mint, as the flight owner sees it
/// (#20484). Every call inside a mint is bounded on its own, but
/// a secrets-chain resolution plus a JWT plus paged API calls can
/// add up past every caller's budget; this bounds the sum. The
/// mint runs on its own thread: at the deadline the owner answers
/// with the cached-failure path and the flight is cleared, so the
/// next caller after the failure TTL starts a fresh mint, while a
/// late result may still fill the entry cache (never a newer
/// flight's slot).
pub const MINT_TOTAL_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a mint/resolution failure stays cached, daemon-side
/// and (for non-connect classes) client-side: daemon and client
/// layers expire together, so recovery is noticed within half
/// a minute.
pub const FAILURE_TTL_SECS: u64 = 30;
/// Client negative-cache TTL for `connect`-class tier failures:
/// a refused or unreachable address rarely heals in under a
/// minute (the 2026-11-29 laptop `EPERM` case).
pub const NEG_CACHE_TTL_CONNECT_SECS: u64 = 60;
/// Tokens expiring within this window are treated as absent
/// (clock-skew / about-to-die guard for tier-3 hits and status).
pub const TOKEN_SKEW_GUARD_SECS: u64 = 30;
/// Status-probe bound for a TCP daemon tier.
pub const STATUS_PROBE_TIMEOUT_TCP: Duration = Duration::from_secs(2);
/// Status-probe bound for the HTTPS tier (TCP bound + TLS slack).
pub const STATUS_PROBE_TIMEOUT_CF: Duration = Duration::from_secs(3);

/// The wire protocol version. A daemon that does not know a
/// request's version answers `{"ok":false,...}` instead of
/// guessing — a mismatch is loud, never silently served.
pub const PROTOCOL_VERSION: u32 = 1;

/// Raw credential operations, with no caching. `fleet gh`'s
/// provider implements this (secret resolution, JWT signing,
/// installation listing, token minting); both the daemon and the
/// no-daemon in-process fallback compose the same cache over it.
pub trait Backend: Send + Sync {
    /// Resolve a named secret's value (fleet-secrets chain).
    fn resolve_secret(&self, name: &str) -> Result<String, String>;
    /// Sign one App's JWT. Returns the JWT and the seconds it may
    /// be cached (its own lifetime minus [`EXPIRY_SKEW_SECS`]).
    fn sign_jwt(&self, app: &str) -> Result<(String, u64), String>;
    /// List one App's installations as `(owner_login, id)` pairs,
    /// paginated by the implementation.
    fn list_installations(&self, app: &str) -> Result<Vec<(String, i64)>, String>;
    /// Mint an installation token for one installation. Returns the
    /// token and the seconds it may be cached (its `expires_at`
    /// minus [`EXPIRY_SKEW_SECS`], floored at
    /// [`MIN_TOKEN_TTL_SECS`]).
    fn mint_token(&self, app: &str, installation_id: i64) -> Result<(String, u64), String>;
}

struct Entry {
    value: String,
    expires_at: Instant,
}

struct State {
    entries: HashMap<String, Entry>,
    /// Cached mint/resolution failures: key → (error, expiry).
    /// Errors are the backend's value-free strings (source, stage,
    /// HTTP status — never credential material), so serving one
    /// from the cache leaks nothing the direct error would not.
    failures: HashMap<String, (String, Instant)>,
    /// In-flight mints: key → the flight's generation. A mint's
    /// landing touches the flight state only while its own
    /// generation is still the key's current one (#20484).
    inflight: HashMap<String, u64>,
    /// Results landed for flights whose owner is still waiting,
    /// by generation; the owner takes its own.
    landed: HashMap<u64, Result<(String, u64), String>>,
    next_generation: u64,
    hits: u64,
    misses: u64,
    started: Instant,
    /// The mint path's own health, apart from the status plane
    /// (#26144): when the last upstream mint succeeded and failed,
    /// and how many failed in a row since the last success.
    mint: MintRecord,
}

/// Consecutive mint failures, with no success inside
/// [`MINT_DEAD_STALE_SECS`], that make a daemon mint-dead (#26144).
pub const MINT_DEAD_FAILURES: u32 = 3;

/// How recent a success keeps a failing daemon from counting as
/// mint-dead (#26144): a run of failures right after a good mint
/// is an upstream blip, not a daemon that can never mint.
pub const MINT_DEAD_STALE_SECS: u64 = 300;

/// When the daemon last minted, and how its mints have gone since
/// (#26144). Value-free: instants and a count only.
#[derive(Default, Clone, Copy)]
struct MintRecord {
    last_ok: Option<Instant>,
    last_failure: Option<Instant>,
    consecutive_failures: u32,
}

impl MintRecord {
    fn record(&mut self, ok: bool, at: Instant) {
        if ok {
            self.last_ok = Some(at);
            self.consecutive_failures = 0;
        } else {
            self.last_failure = Some(at);
            self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        }
    }
}

/// The mint path's health word (#26144), which the status line
/// carries as `mint=<word>` for the init-ensure gate:
///
/// - `untested`: no mint has landed since the daemon started;
/// - `ok`: the last mint succeeded;
/// - `failing`: the last mint failed, but not yet enough in a row,
///   or a success landed within [`MINT_DEAD_STALE_SECS`];
/// - `dead`: [`MINT_DEAD_FAILURES`] or more failed in a row and no
///   success within [`MINT_DEAD_STALE_SECS`] (a stale proxy
///   credential or a dead upstream). The gate restarts the daemon.
pub fn mint_health(
    consecutive_failures: u32,
    secs_since_ok: Option<u64>,
    any_failure: bool,
) -> &'static str {
    if consecutive_failures == 0 {
        if secs_since_ok.is_some() {
            "ok"
        } else if any_failure {
            "failing"
        } else {
            "untested"
        }
    } else if consecutive_failures >= MINT_DEAD_FAILURES
        && secs_since_ok.is_none_or(|secs| secs > MINT_DEAD_STALE_SECS)
    {
        "dead"
    } else {
        "failing"
    }
}

/// Land one mint's result (#20484). A success always fills the
/// entry cache: a valid token is worth serving even from a flight
/// the owner gave up on. Everything else is guarded by the
/// flight's generation: only the key's current flight clears its
/// in-flight mark, caches a failure, and hands its result to the
/// waiting owner. A late result from an abandoned flight never
/// touches a newer flight's slot.
fn land(
    mu: &Mutex<State>,
    cv: &Condvar,
    key: &str,
    generation: u64,
    minted: Result<(String, u64), String>,
) {
    let mut state = mu.lock().expect("gh cache lock");
    let current = state.inflight.get(key) == Some(&generation);
    let minted = minted.map(|(value, ttl)| (value, ttl.max(MIN_TOKEN_TTL_SECS)));
    // Every landed mint counts toward the mint path's health, a
    // late one from an abandoned flight included: it is still an
    // upstream answer (#26144).
    state.mint.record(minted.is_ok(), Instant::now());
    match &minted {
        Ok((value, ttl)) => {
            if current {
                state.failures.remove(key);
            }
            state.entries.insert(
                key.to_string(),
                Entry {
                    value: value.clone(),
                    expires_at: Instant::now() + Duration::from_secs(*ttl),
                },
            );
        }
        Err(e) => {
            if current {
                state.failures.insert(
                    key.to_string(),
                    (
                        e.clone(),
                        Instant::now() + Duration::from_secs(FAILURE_TTL_SECS),
                    ),
                );
            }
        }
    }
    if current {
        state.inflight.remove(key);
        state.landed.insert(generation, minted);
    }
    cv.notify_all();
}

/// The memory-only cache over a [`Backend`]. Shareable across
/// threads (`Arc<Cache<B>>`); the daemon holds one, and the
/// no-daemon fallback holds a process-local one.
pub struct Cache<B> {
    backend: Arc<B>,
    mu: Arc<Mutex<State>>,
    cv: Arc<Condvar>,
}

impl<B: Backend + 'static> Cache<B> {
    pub fn new(backend: B) -> Cache<B> {
        Cache {
            backend: Arc::new(backend),
            mu: Arc::new(Mutex::new(State {
                entries: HashMap::new(),
                failures: HashMap::new(),
                inflight: HashMap::new(),
                landed: HashMap::new(),
                next_generation: 0,
                hits: 0,
                misses: 0,
                started: Instant::now(),
                mint: MintRecord::default(),
            })),
            cv: Arc::new(Condvar::new()),
        }
    }

    /// The single-flight core: serve a live entry, join an
    /// in-flight mint, or become the minter. Exactly one thread
    /// mints per key; every other thread for that key waits —
    /// bounded by [`SINGLE_FLIGHT_WAIT`] — and then re-reads the
    /// cache. A mint failure is cached for
    /// [`FAILURE_TTL_SECS`]; a waiter whose wait expires receives
    /// that same cached-failure shape while the minter's thread
    /// carries the mint to its own bounded end and populates the
    /// cache (code#16826: one stuck mint must never again convoy
    /// every request behind it).
    fn get_or_mint(
        &self,
        key: &str,
        mint: impl FnOnce(&B) -> Result<(String, u64), String> + Send + 'static,
    ) -> Result<(String, u64), String> {
        self.get_or_mint_with_wait(key, SINGLE_FLIGHT_WAIT, mint)
    }

    /// [`Cache::get_or_mint`] with the single-flight wait made
    /// explicit, so the bound is testable without a 10s test.
    fn get_or_mint_with_wait(
        &self,
        key: &str,
        wait: Duration,
        mint: impl FnOnce(&B) -> Result<(String, u64), String> + Send + 'static,
    ) -> Result<(String, u64), String> {
        self.get_or_mint_bounded(key, wait, MINT_TOTAL_TIMEOUT, mint)
    }

    /// [`Cache::get_or_mint_with_wait`] with the flight owner's
    /// total deadline made explicit too, so it is testable without
    /// a 20s test (#20484).
    fn get_or_mint_bounded(
        &self,
        key: &str,
        wait: Duration,
        total: Duration,
        mint: impl FnOnce(&B) -> Result<(String, u64), String> + Send + 'static,
    ) -> Result<(String, u64), String> {
        let mut state = self.mu.lock().expect("gh cache lock");
        let deadline = Instant::now() + wait;
        loop {
            let hit: Option<(String, u64)> = state
                .entries
                .get(key)
                .filter(|entry| entry.expires_at > Instant::now())
                .map(|entry| {
                    (
                        entry.value.clone(),
                        (entry.expires_at - Instant::now()).as_secs(),
                    )
                });
            if let Some((value, ttl)) = hit {
                state.hits += 1;
                return Ok((value, ttl));
            }
            // A fresh cached failure answers at once — for a
            // waiter whose mint already failed, and for later
            // callers within the TTL alike. A stale one is
            // dropped so this call may retry the mint.
            match state.failures.get(key) {
                Some((error, expires_at)) if *expires_at > Instant::now() => {
                    return Err(error.clone());
                }
                Some(_) => {
                    state.failures.remove(key);
                }
                None => {}
            }
            if !state.inflight.contains_key(key) {
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                // The wait budget is spent. Record the failure
                // shape (a success landing later replaces it —
                // the hit check above runs first) and answer
                // with it; the minter thread is untouched and
                // keeps minting for the next caller. The key's
                // kind only: key names embed secret names and
                // owner logins, which never enter an error that
                // can be served to a different caller.
                let kind = key.split(':').next().unwrap_or("cache");
                let error = format!(
                    "cache: {kind} mint still in flight after {}s; \
                     answering with the cached-failure path (mint continues)",
                    wait.as_secs()
                );
                state.failures.insert(
                    key.to_string(),
                    (
                        error.clone(),
                        Instant::now() + Duration::from_secs(FAILURE_TTL_SECS),
                    ),
                );
                return Err(error);
            }
            let (guard, _timed_out) = self
                .cv
                .wait_timeout(state, remaining)
                .expect("gh cache lock");
            state = guard;
        }
        let generation = state.next_generation;
        state.next_generation += 1;
        state.inflight.insert(key.to_string(), generation);
        state.misses += 1;
        drop(state);
        // The mint runs on its own thread and lands its own result,
        // so the owner below can stop waiting at its deadline
        // without abandoning the cache to a mint that never ends.
        let backend = Arc::clone(&self.backend);
        let mu = Arc::clone(&self.mu);
        let cv = Arc::clone(&self.cv);
        let flight_key = key.to_string();
        let spawned = std::thread::Builder::new()
            .name("gh-cache-mint".to_string())
            .spawn(move || {
                let minted = mint(&backend);
                land(&mu, &cv, &flight_key, generation, minted);
            });
        let kind = key.split(':').next().unwrap_or("cache");
        let mut state = self.mu.lock().expect("gh cache lock");
        if let Err(e) = spawned {
            if state.inflight.get(key) == Some(&generation) {
                state.inflight.remove(key);
            }
            self.cv.notify_all();
            return Err(format!("cache: {kind} mint could not start: {}", e.kind()));
        }
        let owner_deadline = Instant::now() + total;
        loop {
            if let Some(result) = state.landed.remove(&generation) {
                return result;
            }
            let remaining = owner_deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                // The total deadline is spent: clear the flight
                // and cache the failure shape, so waiters answer
                // now and a fresh mint may start after the
                // failure TTL. The detached mint keeps running; a
                // late success still fills the entry cache, and a
                // late failure is dropped (the land guard).
                state.inflight.remove(key);
                let error = format!(
                    "cache: {kind} mint exceeded its {}s total deadline; \
                     answering with the cached-failure path",
                    total.as_secs()
                );
                state.failures.insert(
                    key.to_string(),
                    (
                        error.clone(),
                        Instant::now() + Duration::from_secs(FAILURE_TTL_SECS),
                    ),
                );
                self.cv.notify_all();
                return Err(error);
            }
            let (guard, _timed_out) = self
                .cv
                .wait_timeout(state, remaining)
                .expect("gh cache lock");
            state = guard;
        }
    }

    /// A cached secret resolution ([`SECRET_TTL_SECS`]).
    pub fn secret(&self, name: &str) -> Result<String, String> {
        let owned = name.to_string();
        self.get_or_mint(&format!("secret:{name}"), move |b| {
            b.resolve_secret(&owned).map(|v| (v, SECRET_TTL_SECS))
        })
        .map(|(v, _)| v)
    }

    /// A cached App JWT (within its own expiry, per the mint).
    pub fn jwt(&self, app: &str) -> Result<String, String> {
        let owned = app.to_string();
        self.get_or_mint(&format!("jwt:{app}"), move |b| b.sign_jwt(&owned))
            .map(|(v, _)| v)
    }

    /// A cached installation list for one App
    /// ([`INSTALLATIONS_TTL_SECS`]), as `(owner_login, id)` pairs.
    /// Oracle: the daemon's JSON encoding round-trips the exact
    /// pairs the backend reported (the cache-stores-strings test
    /// below pins this).
    pub fn installations(&self, app: &str) -> Result<Vec<(String, i64)>, String> {
        let owned = app.to_string();
        let (raw, _) = self.get_or_mint(&format!("installations:{app}"), move |b| {
            b.list_installations(&owned).and_then(|pairs| {
                serde_json::to_string(&pairs)
                    .map(|v| (v, INSTALLATIONS_TTL_SECS))
                    .map_err(|e| format!("installations encode error: {e}"))
            })
        })?;
        serde_json::from_str(&raw).map_err(|_| "installations: cache body unparseable".to_string())
    }

    /// A cached installation token (until shortly before its own
    /// expiry, per the mint). The installation id resolves through
    /// the cached installation list, so one call warms both.
    pub fn installation_token(&self, app: &str, owner: &str) -> Result<String, String> {
        let pairs = self.installations(app)?;
        let id = pairs
            .iter()
            .find(|(login, _)| login.eq_ignore_ascii_case(owner))
            .map(|(_, id)| *id)
            .ok_or_else(|| format!("no app installation found for owner '{owner}'"))?;
        let owned = app.to_string();
        self.get_or_mint(&format!("token:{app}:{owner}"), move |b| {
            b.mint_token(&owned, id)
        })
        .map(|(v, _)| v)
    }

    /// The status snapshot: per-kind entry counts, hit/miss
    /// counters, uptime, and the soonest expiry. Key names and
    /// values never leave the daemon — counts only, since key
    /// names carry secret names and owner logins.
    pub fn snapshot(&self) -> serde_json::Value {
        let state = self.mu.lock().expect("gh cache lock");
        let mut kinds: HashMap<&str, u64> = HashMap::new();
        let mut min_ttl: Option<u64> = None;
        let now = Instant::now();
        for (key, entry) in &state.entries {
            let kind = key.split(':').next().unwrap_or("other");
            *kinds.entry(kind).or_default() += 1;
            if entry.expires_at > now {
                let ttl = (entry.expires_at - now).as_secs();
                min_ttl = Some(min_ttl.map_or(ttl, |m: u64| m.min(ttl)));
            }
        }
        serde_json::json!({
            "uptime_secs": state.started.elapsed().as_secs(),
            "hits": state.hits,
            "misses": state.misses,
            "live_entries": state.entries.len(),
            "inflight": state.inflight.len(),
            "kinds": kinds,
            "min_ttl_secs": min_ttl.unwrap_or(0),
            "mint": mint_status(&state.mint, now),
        })
    }
}

/// The status snapshot's `mint` object (#26144): the health word,
/// the failure run, and how long ago the last success and failure
/// landed. Value-free, like the rest of the snapshot.
fn mint_status(record: &MintRecord, now: Instant) -> serde_json::Value {
    let ago = |at: Option<Instant>| at.map(|t| now.saturating_duration_since(t).as_secs());
    let secs_since_ok = ago(record.last_ok);
    serde_json::json!({
        "health": mint_health(
            record.consecutive_failures,
            secs_since_ok,
            record.last_failure.is_some(),
        ),
        "consecutive_failures": record.consecutive_failures,
        "last_ok_secs_ago": secs_since_ok,
        "last_failure_secs_ago": ago(record.last_failure),
    })
}

// ---------------------------------------------------------------------------
// The wire: one JSON object per line each way.
// ---------------------------------------------------------------------------

/// Build a request object for one operation. `op` is `personal`,
/// `jwt`, `token` or `status`; `app`/`owner` qualify `jwt`/`token`,
/// and `name` carries the secret name for the `personal` op (so the
/// daemon never hardcodes which secret personal means).
///
/// Contract asymmetry, load-bearing: `jwt`/`token` responses carry
/// finished tokens, but a `personal` response carries the resolved
/// SECRET ITSELF (for the personal source that is the hosts.yml
/// file) in the `token` field — the daemon is a dumb secret cache
/// for this op and the client parses the credential out of it.
/// Treating a `personal` response as a finished token hands gh the
/// whole hosts.yml as GH_TOKEN (the 2026-11-22 write-path break).
pub fn request(
    op: &str,
    app: Option<&str>,
    owner: Option<&str>,
    name: Option<&str>,
) -> serde_json::Value {
    let mut req = serde_json::json!({"v": PROTOCOL_VERSION, "op": op});
    if let Some(app) = app {
        req["app"] = app.into();
    }
    if let Some(owner) = owner {
        req["owner"] = owner.into();
    }
    if let Some(name) = name {
        req["name"] = name.into();
    }
    req
}

/// Serve one already-parsed request against the cache. Returns the
/// response object; transport errors never reach here (they fail
/// the connection, not the request).
pub fn answer<B: Backend + 'static>(
    cache: &Cache<B>,
    req: &serde_json::Value,
) -> serde_json::Value {
    let err = |message: String| serde_json::json!({"ok": false, "error": message});
    if req.get("v").and_then(|v| v.as_u64()) != Some(u64::from(PROTOCOL_VERSION)) {
        return err(format!(
            "unsupported protocol version (want v{})",
            PROTOCOL_VERSION
        ));
    }
    let op = req.get("op").and_then(|v| v.as_str()).unwrap_or("");
    let app = req.get("app").and_then(|v| v.as_str()).unwrap_or("");
    let owner = req.get("owner").and_then(|v| v.as_str()).unwrap_or("");
    let name = req.get("name").and_then(|v| v.as_str()).unwrap_or("");
    match op {
        "personal" if !name.is_empty() => match cache.secret(name) {
            Ok(value) => ok_token(&value, SECRET_TTL_SECS),
            Err(e) => err(e),
        },
        "jwt" if !app.is_empty() => match cache.jwt(app) {
            Ok(token) => ok_token(&token, 0),
            Err(e) => err(e),
        },
        "token" if !app.is_empty() && !owner.is_empty() => {
            match cache.installation_token(app, owner) {
                Ok(token) => ok_token(&token, 0),
                Err(e) => err(e),
            }
        }
        "status" => serde_json::json!({"ok": true, "status": cache.snapshot()}),
        _ => err(format!(
            "unknown op {op:?} (want personal|jwt|token|status)"
        )),
    }
}

fn ok_token(token: &str, ttl: u64) -> serde_json::Value {
    serde_json::json!({"ok": true, "token": token, "expires_in": ttl})
}

/// Parse a daemon response line: `Ok(token)` on success,
/// `Err(message)` on a daemon-reported failure or an unparseable
/// line (the line is summarized, never echoed: it could carry a
/// token on a buggy day).
pub fn parse_response(line: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(line).map_err(|_| "cache daemon: unparseable response".to_string())
}

/// Extract the token from an `ok` response object.
pub fn response_token(resp: &serde_json::Value) -> Result<String, String> {
    if resp.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        resp.get("token")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| "cache daemon: ok response carried no token".to_string())
    } else {
        Err(resp
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("cache daemon reported failure")
            .to_string())
    }
}

// ---------------------------------------------------------------------------
// Daemon and client.
// ---------------------------------------------------------------------------

/// How long the client waits to connect to one daemon address: a
/// dead localhost listener must fail fast so the laptop dial (or
/// the in-process fallback) starts promptly. Alias of
/// [`TIER_CONNECT_TIMEOUT`], kept under its #10742 name.
pub const CONNECT_TIMEOUT: Duration = TIER_CONNECT_TIMEOUT;
/// How long one daemon request may take from the client
/// (code#16826 design §5): a healthy daemon answers from cache
/// in milliseconds; the only slow path is waiting on a mint,
/// which the client must not do — the daemon keeps minting on
/// its own thread and caches the result for the next call.
/// This was 60s before #16826, which is exactly what made a
/// wedged daemon indistinguishable from a hang.
pub const REQUEST_TIMEOUT: Duration = TIER_DAEMON_TIMEOUT;
/// Pause after a failed accept before accepting again: long
/// enough that a persistent listener error cannot busy-spin the
/// daemon, short enough that a transient one costs a caller
/// nothing measurable (code#17165).
pub const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(50);
/// How long one accepted connection may go without delivering a
/// request line, or block on a response write, before the daemon
/// ends it. A healthy client sends its single request line the
/// moment it connects; the connections that sit silent are the
/// stuck-client herd whose pinned threads and file descriptors
/// are the daemon half of the code#17165 wedge. Generous next to
/// the 5s client budget on purpose: this bounds resource drain,
/// not request latency.
pub const CONN_TIMEOUT: Duration = Duration::from_secs(30);

/// Run the cache daemon forever on `bind` (code#10742
/// `cache-serve`): accept loop, one thread per connection, one
/// JSON request per line. Returns only on bind failure (with the
/// bind error named); per-connection errors end the connection,
/// never the daemon.
pub fn serve<B: Backend + 'static>(backend: B, bind: &str) -> i32 {
    let listener = match TcpListener::bind(bind) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("fleet gh cache-serve: cannot bind '{bind}': {e}");
            return 3;
        }
    };
    serve_listener(backend, listener, bind)
}

/// The daemon body of [`serve`] over an already-bound listener: run
/// the accept loop and block until it breaks. Split out so a test can
/// bind port 0 and keep the listener, rather than probe a port, drop
/// it and race every other process for it before `serve` re-binds
/// (code#11296). `label` names the listener in the failure line.
pub fn serve_listener<B: Backend + 'static>(backend: B, listener: TcpListener, label: &str) -> i32 {
    let (_cache, accept) = serve_on(backend, listener);
    // serve_on's accept loop runs on its own thread and serve_on
    // returns at once; the daemon must not return while that loop
    // is healthy. An earlier serve() fell through to the failure
    // exit below the moment serve_on returned — the process bound,
    // printed the failure line, and died before answering a single
    // request (found live 2026-11-16, task 17509). Join the accept
    // thread instead: serve() returns only when the loop actually
    // breaks, which is the only way to reach the failure exit.
    let _ = accept.join();
    eprintln!("fleet gh cache-serve: listener on '{label}' failed; exiting");
    1
}

/// The accept loop over an already-bound listener, sharing one
/// cache across connections. Exposed for the loopback test; the
/// daemon entry point is [`serve`].
pub fn serve_on<B: Backend + 'static>(
    backend: B,
    listener: TcpListener,
) -> (Arc<Cache<B>>, std::thread::JoinHandle<()>) {
    let cache = Arc::new(Cache::new(backend));
    let cache_worker = Arc::clone(&cache);
    let accept = std::thread::spawn(move || {
        for conn in listener.incoming() {
            match conn {
                Ok(stream) => {
                    let cache = Arc::clone(&cache_worker);
                    std::thread::spawn(move || handle_conn(&cache, stream));
                }
                // An accept error ends one pending connection,
                // never the daemon (serve's contract above): the
                // transient shapes — ECONNABORTED from a client
                // that already hung up, EMFILE while a stuck-client
                // herd drains — all pass, and breaking here is
                // what turned them into a dead daemon that only a
                // restart revives (code#17165). Log, back off
                // briefly so a persistent error cannot spin, and
                // keep accepting.
                Err(e) => {
                    eprintln!("fleet gh cache-serve: accept error (continuing): {e}");
                    std::thread::sleep(ACCEPT_ERROR_BACKOFF);
                }
            }
        }
    });
    (cache, accept)
}

fn handle_conn<B: Backend + 'static>(cache: &Cache<B>, stream: TcpStream) {
    handle_conn_with_timeout(cache, stream, CONN_TIMEOUT);
}

fn handle_conn_with_timeout<B: Backend + 'static>(
    cache: &Cache<B>,
    stream: TcpStream,
    timeout: Duration,
) {
    // Bound the connection's whole life (code#17165): without
    // socket timeouts a client that connects and never finishes
    // a request line pins this thread and one file descriptor
    // forever, and a herd of them starves the accept loop.
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<serde_json::Value>(line) {
            Ok(req) => answer(cache, &req),
            Err(_) => serde_json::json!({"ok": false, "error": "unparseable request"}),
        };
        let stream = reader.get_mut();
        let mut text = serde_json::to_string(&resp).unwrap_or_else(|_| "{}".to_string());
        text.push('\n');
        if stream.write_all(text.as_bytes()).is_err() {
            break;
        }
    }
}

/// Query one daemon address with one request: connect, send, read
/// one response line. Transport failures name the address and the
/// stage, never any credential. `request_timeout` bounds the
/// whole response read: [`REQUEST_TIMEOUT`] (the 5s daemon
/// budget) for the token walk, [`STATUS_PROBE_TIMEOUT_TCP`] for
/// `cache-status`.
pub fn fetch_one(
    addr: &str,
    req: &serde_json::Value,
    connect_timeout: Duration,
    request_timeout: Duration,
) -> Result<serde_json::Value, String> {
    let sock_addr: Vec<std::net::SocketAddr> = addr
        .to_socket_addrs()
        .map_err(|e| format!("cache daemon {addr}: address error: {e}"))?
        .collect();
    let Some(first) = sock_addr.first() else {
        return Err(format!("cache daemon {addr}: address resolved empty"));
    };
    let stream = TcpStream::connect_timeout(first, connect_timeout)
        .map_err(|e| format!("cache daemon {addr}: connect failed: {e}"))?;
    stream
        .set_read_timeout(Some(request_timeout))
        .map_err(|e| format!("cache daemon {addr}: timeout setup failed: {e}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| format!("cache daemon {addr}: timeout setup failed: {e}"))?;
    let mut reader = BufReader::new(stream);
    let mut text = serde_json::to_string(req).unwrap_or_else(|_| "{}".to_string());
    text.push('\n');
    reader
        .get_mut()
        .write_all(text.as_bytes())
        .map_err(|e| format!("cache daemon {addr}: request write failed: {e}"))?;
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("cache daemon {addr}: response read failed: {e}"))?;
    parse_response(line.trim())
}

/// Parse a GitHub `expires_at` (`2026-11-16T12:34:56Z`) into
/// cacheable seconds from now, minus [`EXPIRY_SKEW_SECS`], floored
/// at [`MIN_TOKEN_TTL_SECS`]. Unparseable input falls back to a
/// just-under-an-hour TTL (installation tokens live one hour):
/// a wrong-but-short TTL only re-mints early, never serves dead.
pub fn token_ttl_from_expires_at(expires_at: &str) -> u64 {
    const FALLBACK: u64 = 3500;
    let ttl = parse_rfc3339_z(expires_at).map(|exp| exp.saturating_sub(current_unix()));
    match ttl {
        Some(secs) if secs > EXPIRY_SKEW_SECS => secs - EXPIRY_SKEW_SECS,
        Some(_) => MIN_TOKEN_TTL_SECS,
        None => FALLBACK,
    }
}

/// Parse a GitHub `expires_at` into unix seconds, when it has
/// the RFC 3339 `Z` shape. Public for the tier-3 CF client
/// (code#16826), whose `{token, expires_at}` contract carries
/// the same timestamp shape.
pub fn expires_at_unix(expires_at: &str) -> Option<u64> {
    parse_rfc3339_z(expires_at)
}

fn current_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Minimal `YYYY-MM-DDTHH:MM:SSZ` parser (GitHub's `expires_at`
/// shape): twenty lines beat a datetime dependency for one field.
fn parse_rfc3339_z(s: &str) -> Option<u64> {
    let s = s.trim().strip_suffix('Z')?;
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-');
    let (y, m, day): (i64, i64, i64) = (
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
        d.next()?.parse().ok()?,
    );
    let mut t = time.split(':');
    let (hh, mm, ss): (i64, i64, i64) = (
        t.next()?.parse().ok()?,
        t.next()?.parse().ok()?,
        t.next()?.parse().ok()?,
    );
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    if !(0..24).contains(&hh) || !(0..60).contains(&mm) || !(0..61).contains(&ss) {
        return None;
    }
    // Howard Hinnant's days_from_civil: days since 1970-01-01.
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(days * 86400 + hh * 3600 + mm * 60 + ss).ok()
}

// ---------------------------------------------------------------------------
// Tests. Every test names its oracle (fleet testing doctrine).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A scripted backend: counts mints, sleeps to expose races.
    struct FakeBackend {
        mints: AtomicUsize,
        mint_delay: Duration,
    }

    impl FakeBackend {
        fn new() -> FakeBackend {
            FakeBackend {
                mints: AtomicUsize::new(0),
                mint_delay: Duration::ZERO,
            }
        }

        fn mint_count(&self) -> usize {
            self.mints.load(Ordering::SeqCst)
        }
    }

    impl Backend for FakeBackend {
        fn resolve_secret(&self, _name: &str) -> Result<String, String> {
            self.mints.fetch_add(1, Ordering::SeqCst);
            if !self.mint_delay.is_zero() {
                std::thread::sleep(self.mint_delay);
            }
            Ok("tok-secret".to_string())
        }

        fn sign_jwt(&self, app: &str) -> Result<(String, u64), String> {
            self.mints.fetch_add(1, Ordering::SeqCst);
            Ok((format!("jwt-{app}"), 400))
        }

        fn list_installations(&self, app: &str) -> Result<Vec<(String, i64)>, String> {
            self.mints.fetch_add(1, Ordering::SeqCst);
            Ok(vec![
                ("developing-today".to_string(), 7),
                (app.to_string(), 9),
            ])
        }

        fn mint_token(&self, app: &str, id: i64) -> Result<(String, u64), String> {
            self.mints.fetch_add(1, Ordering::SeqCst);
            if !self.mint_delay.is_zero() {
                std::thread::sleep(self.mint_delay);
            }
            Ok((format!("ghs-{app}-{id}"), 3500))
        }
    }

    // Oracle: the cache contract — a second read of a live key
    // must not mint again; the mint count pins this.
    #[test]
    fn live_entries_do_not_remint() {
        let cache = Cache::new(FakeBackend::new());
        assert_eq!(cache.secret("s").unwrap(), "tok-secret");
        assert_eq!(cache.secret("s").unwrap(), "tok-secret");
        assert_eq!(cache.jwt("fleet").unwrap(), "jwt-fleet");
        assert_eq!(
            cache
                .installation_token("fleet", "developing-today")
                .unwrap(),
            "ghs-fleet-7"
        );
        // secret + jwt + installations-list + token = 4 mints;
        // the repeats above served from cache.
        assert_eq!(
            cache.backend.mint_count(),
            4,
            "each key minted exactly once"
        );
    }

    // Oracle: an unknown owner is a named error, never a mint —
    // the installations list has no such login.
    #[test]
    fn unknown_owner_names_the_owner() {
        let cache = Cache::new(FakeBackend::new());
        let err = cache
            .installation_token("fleet", "nobody-here")
            .unwrap_err();
        assert!(err.contains("nobody-here"), "{err}");
    }

    // Oracle: the single-flight rule — ten threads racing one
    // cold key produce exactly one mint (the delay makes the race
    // real; without single-flight the count would be ten).
    #[test]
    fn concurrent_miss_mints_once() {
        let cache = Arc::new(Cache::new(FakeBackend {
            mints: AtomicUsize::new(0),
            mint_delay: Duration::from_millis(50),
        }));
        let handles: Vec<_> = (0..10)
            .map(|_| {
                let cache = Arc::clone(&cache);
                std::thread::spawn(move || cache.installation_token("fleet", "developing-today"))
            })
            .collect();
        for h in handles {
            assert_eq!(h.join().unwrap().unwrap(), "ghs-fleet-7");
        }
        assert_eq!(
            cache.backend.mint_count(),
            2,
            "single-flight minted once per key"
        );
    }

    // Oracle: RFC 3339 — the parser agrees with `date -u +%s` on
    // GitHub's expires_at shape, and rejects garbage to the
    // just-under-an-hour fallback.
    #[test]
    fn expires_at_vectors() {
        assert_eq!(parse_rfc3339_z("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339_z("2026-01-01T00:00:00Z"), Some(1767225600));
        assert_eq!(parse_rfc3339_z("not a date"), None);
        assert_eq!(parse_rfc3339_z("2026-13-01T00:00:00Z"), None);
        assert_eq!(token_ttl_from_expires_at("not a date"), 3500);
        // An already-dead expiry floors, never underflows.
        assert_eq!(token_ttl_from_expires_at("1970-01-01T00:00:00Z"), 1);
    }

    // Oracle: the kind-only status rule — the snapshot carries
    // counts and TTLs but no key names (which embed secret names
    // and owner logins) and no values.
    #[test]
    fn status_snapshot_leaks_no_names_or_values() {
        let cache = Cache::new(FakeBackend::new());
        cache.secret("super-secret-name").unwrap();
        let snap = cache.snapshot();
        let text = serde_json::to_string(&snap).unwrap();
        assert!(!text.contains("super-secret-name"), "{text}");
        assert!(!text.contains("tok-secret"), "{text}");
        assert_eq!(snap["kinds"]["secret"], 1);
    }

    // Oracle: the loopback round-trip — a real daemon on an
    // ephemeral port answers a real TCP client with the minted
    // token, and a second call is served from the daemon's cache
    // (one backend mint total).
    #[test]
    fn loopback_daemon_serves_the_client() {
        struct Counting {
            mints: std::sync::Arc<AtomicUsize>,
        }
        impl Backend for Counting {
            fn resolve_secret(&self, _n: &str) -> Result<String, String> {
                self.mints.fetch_add(1, Ordering::SeqCst);
                Ok("tok-loopback".to_string())
            }
            fn sign_jwt(&self, _a: &str) -> Result<(String, u64), String> {
                unreachable!()
            }
            fn list_installations(&self, _a: &str) -> Result<Vec<(String, i64)>, String> {
                unreachable!()
            }
            fn mint_token(&self, _a: &str, _i: i64) -> Result<(String, u64), String> {
                unreachable!()
            }
        }
        let mints = std::sync::Arc::new(AtomicUsize::new(0));
        let backend = Counting {
            mints: std::sync::Arc::clone(&mints),
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let _cache = serve_on(backend, listener);
        let addr = format!("127.0.0.1:{port}");
        let req = request("personal", None, None, Some("s"));
        for _ in 0..2 {
            let resp = fetch_one(&addr, &req, Duration::from_secs(2), REQUEST_TIMEOUT).unwrap();
            assert_eq!(response_token(&resp).unwrap(), "tok-loopback");
        }
        assert_eq!(
            mints.load(Ordering::SeqCst),
            1,
            "daemon cached across connections"
        );

        // A bad version is a loud error, never a guess.
        let bad = serde_json::json!({"v": 999u32, "op": "personal"});
        let resp = fetch_one(&addr, &bad, Duration::from_secs(2), REQUEST_TIMEOUT).unwrap();
        assert!(response_token(&resp).is_err());
    }

    // Oracle: code#17165 — a client that connects and never sends
    // a request line does not pin its connection forever: the
    // daemon ends the connection when the connection timeout
    // elapses, returning the thread and the file descriptor.
    #[test]
    fn silent_connection_is_closed_at_the_connection_timeout() {
        struct Never;
        impl Backend for Never {
            fn resolve_secret(&self, _n: &str) -> Result<String, String> {
                unreachable!()
            }
            fn sign_jwt(&self, _a: &str) -> Result<(String, u64), String> {
                unreachable!()
            }
            fn list_installations(&self, _a: &str) -> Result<Vec<(String, i64)>, String> {
                unreachable!()
            }
            fn mint_token(&self, _a: &str, _i: i64) -> Result<(String, u64), String> {
                unreachable!()
            }
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let cache = Cache::new(Never);
            handle_conn_with_timeout(&cache, stream, Duration::from_millis(200));
        });
        // Connect as the stuck client: send nothing, just read.
        // The daemon's close surfaces as a clean EOF (0 bytes).
        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let started = Instant::now();
        let mut buf = [0u8; 1];
        let n = std::io::Read::read(&mut client, &mut buf).unwrap();
        assert_eq!(n, 0, "daemon closed the silent connection");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "closed at the connection timeout, took {:?}",
            started.elapsed()
        );
        server.join().unwrap();
    }

    // Oracle: the daemon ENTRY POINT (serve, what `fleet gh
    // cache-serve` actually runs) stays up and serves: it answers
    // real TCP clients and caches across connections. serve_on alone
    // passing is not proof — serve() once delegated to serve_on's
    // spawned thread and exited immediately (task 17509, 2026-11-16),
    // leaving no daemon listening at all. The test drives
    // serve_listener, which is serve() after its bind, over a
    // listener it keeps: probing a port, dropping it and letting
    // serve() re-bind raced other processes for the port and flaked
    // the amd toplevel build (code#11296).
    #[test]
    fn serve_entry_point_stays_up_and_caches() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        struct ServeCounting {
            mints: std::sync::Arc<AtomicUsize>,
        }
        impl Backend for ServeCounting {
            fn resolve_secret(&self, _n: &str) -> Result<String, String> {
                self.mints.fetch_add(1, Ordering::SeqCst);
                Ok("tok-secret".to_string())
            }
            fn sign_jwt(&self, _a: &str) -> Result<(String, u64), String> {
                unreachable!()
            }
            fn list_installations(&self, _a: &str) -> Result<Vec<(String, i64)>, String> {
                unreachable!()
            }
            fn mint_token(&self, _a: &str, _i: i64) -> Result<(String, u64), String> {
                unreachable!()
            }
        }
        let counter = std::sync::Arc::new(AtomicUsize::new(0));
        let backend = ServeCounting {
            mints: std::sync::Arc::clone(&counter),
        };
        let addr = format!("127.0.0.1:{port}");
        let label = addr.clone();
        let server = std::thread::spawn(move || serve_listener(backend, listener, &label));
        let req = request("personal", None, None, Some("s"));
        // Bounded retry until the daemon thread binds and answers.
        let mut resp = None;
        for _ in 0..50 {
            if let Ok(r) = fetch_one(&addr, &req, Duration::from_millis(200), REQUEST_TIMEOUT) {
                resp = Some(r);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let resp = resp.expect("serve() daemon never answered a client");
        assert_eq!(response_token(&resp).unwrap(), "tok-secret");
        let resp = fetch_one(&addr, &req, Duration::from_secs(2), REQUEST_TIMEOUT).unwrap();
        assert_eq!(response_token(&resp).unwrap(), "tok-secret");
        assert_eq!(
            counter.load(Ordering::SeqCst),
            1,
            "daemon cached across connections"
        );
        assert!(
            !server.is_finished(),
            "serve() returned while its listener was healthy"
        );
    }

    // serve()'s own bind step: an address it cannot bind is a loud
    // exit 3, never a daemon that looks up but listens nowhere. The
    // port is held by this test for the whole call, so there is no
    // window for another process to change the outcome.
    #[test]
    fn serve_exits_3_when_it_cannot_bind() {
        struct Never;
        impl Backend for Never {
            fn resolve_secret(&self, _n: &str) -> Result<String, String> {
                unreachable!()
            }
            fn sign_jwt(&self, _a: &str) -> Result<(String, u64), String> {
                unreachable!()
            }
            fn list_installations(&self, _a: &str) -> Result<Vec<(String, i64)>, String> {
                unreachable!()
            }
            fn mint_token(&self, _a: &str, _i: i64) -> Result<(String, u64), String> {
                unreachable!()
            }
        }
        let held = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = held.local_addr().unwrap().to_string();
        assert_eq!(serve(Never, &addr), 3);
        drop(held);
    }

    // Oracle: code#16826 design §9 — a waiter on an in-flight
    // mint is answered with the cached-failure path within the
    // single-flight wait bound, NOT when the mint finishes; the
    // mint itself continues on its own thread and populates the
    // cache, so the next request after it lands is a hit with no
    // second mint.
    #[test]
    fn single_flight_wait_is_bounded_and_mint_lands_detached() {
        let cache = Arc::new(Cache::new(FakeBackend {
            mints: AtomicUsize::new(0),
            mint_delay: Duration::from_millis(600),
        }));
        // The minter thread: becomes the flight owner.
        let minter_cache = Arc::clone(&cache);
        let minter = std::thread::spawn(move || {
            minter_cache.get_or_mint_with_wait(
                "secret:slow",
                Duration::from_secs(30),
                |b: &FakeBackend| b.resolve_secret("slow").map(|v| (v, 60)),
            )
        });
        // Give the minter a head start so this call is a waiter,
        // not the flight owner.
        std::thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        let waited = cache.get_or_mint_with_wait(
            "secret:slow",
            Duration::from_millis(150),
            |b: &FakeBackend| b.resolve_secret("slow").map(|v| (v, 60)),
        );
        let elapsed = started.elapsed();
        let err = waited.expect_err("a bounded waiter must not wait for the mint");
        assert!(
            err.contains("still in flight"),
            "waiter gets the cached-failure shape, got: {err}"
        );
        assert!(
            elapsed < Duration::from_millis(500),
            "waiter answered within its wait bound + slack, took {elapsed:?}"
        );
        // The mint lands detached; the next call hits the cache.
        assert_eq!(minter.join().unwrap().unwrap().0, "tok-secret");
        assert_eq!(cache.secret("slow").unwrap(), "tok-secret");
        assert_eq!(
            cache.backend.mint_count(),
            1,
            "exactly one mint served minter, waiter, and the later hit"
        );
    }

    // Oracle: #20484 item 1 — the flight owner answers at its
    // total deadline, not when the mint ends, and the deadline
    // failure is cached (a second call inside FAILURE_TTL_SECS
    // answers from it without starting a mint). The mint keeps
    // running detached, and its late success still fills the
    // entry cache, so the next call after it lands is a hit.
    #[test]
    fn owner_answers_at_the_total_deadline_and_a_late_success_lands() {
        let cache = Cache::new(FakeBackend::new());
        let started = Instant::now();
        let owner = cache.get_or_mint_bounded(
            "secret:hang",
            Duration::from_secs(30),
            Duration::from_millis(150),
            |_b: &FakeBackend| {
                std::thread::sleep(Duration::from_millis(600));
                Ok(("late-tok".to_string(), 60))
            },
        );
        let elapsed = started.elapsed();
        let err = owner.expect_err("the owner must not wait past its total deadline");
        assert!(err.contains("exceeded its"), "deadline shape, got: {err}");
        assert!(
            !err.contains("hang"),
            "the error names the key's kind, never the key: {err}"
        );
        assert!(
            elapsed < Duration::from_millis(500),
            "owner answered within its deadline + slack, took {elapsed:?}"
        );
        // Inside the failure TTL: the cached failure answers and
        // no second mint starts.
        let again = cache.get_or_mint_bounded(
            "secret:hang",
            Duration::from_secs(30),
            Duration::from_secs(30),
            |_b: &FakeBackend| panic!("a cached deadline failure must not re-mint"),
        );
        assert_eq!(again.unwrap_err(), err, "the cached failure is the answer");
        // The detached mint lands its success into the entry cache.
        std::thread::sleep(Duration::from_millis(800));
        let hit = cache.get_or_mint_bounded(
            "secret:hang",
            Duration::from_secs(30),
            Duration::from_secs(30),
            |_b: &FakeBackend| panic!("a landed late success must be a hit"),
        );
        assert_eq!(hit.unwrap().0, "late-tok");
    }

    // Oracle: #20484 item 1, the generation guard — a late
    // failure from a flight whose owner gave up must not cache a
    // failure over, or clear the in-flight mark of, a newer
    // flight for the same key; the newer flight's own result is
    // what its owner gets.
    #[test]
    fn a_stale_flight_failure_does_not_clobber_a_newer_flight() {
        let cache = Arc::new(Cache::new(FakeBackend::new()));
        let started = Instant::now();
        // Flight A: the owner gives up at 100ms; the mint fails
        // late, at ~400ms.
        let a = cache.get_or_mint_bounded(
            "secret:k",
            Duration::from_secs(30),
            Duration::from_millis(100),
            |_b: &FakeBackend| {
                std::thread::sleep(Duration::from_millis(400));
                Err("late failure from flight A".to_string())
            },
        );
        assert!(a.unwrap_err().contains("exceeded its"));
        // Drop A's deadline failure so a new flight may start now
        // instead of after FAILURE_TTL_SECS.
        cache.mu.lock().unwrap().failures.remove("secret:k");
        // Flight B: mints for ~900ms and succeeds.
        let b_cache = Arc::clone(&cache);
        let b = std::thread::spawn(move || {
            b_cache.get_or_mint_bounded(
                "secret:k",
                Duration::from_secs(30),
                Duration::from_secs(30),
                |_b: &FakeBackend| {
                    std::thread::sleep(Duration::from_millis(900));
                    Ok(("tok-b".to_string(), 60))
                },
            )
        });
        // Look between A's late landing (~400ms) and B's (~1000ms).
        std::thread::sleep(Duration::from_millis(650).saturating_sub(started.elapsed()));
        {
            let state = cache.mu.lock().unwrap();
            assert!(
                state.inflight.contains_key("secret:k"),
                "A's late landing must not clear B's in-flight mark"
            );
            assert!(
                !state.failures.contains_key("secret:k"),
                "A's late failure must not be cached over B's flight"
            );
            assert!(
                state.landed.is_empty(),
                "A's late result must not be parked for an owner that left"
            );
        }
        assert_eq!(b.join().unwrap().unwrap().0, "tok-b");
        let state = cache.mu.lock().unwrap();
        assert!(state.inflight.is_empty() && state.landed.is_empty());
        assert!(state.entries.contains_key("secret:k"));
    }

    // Oracle: code#16826 design §6 layer 1 — a mint failure is
    // cached (FAILURE_TTL_SECS), so a second call within the TTL
    // answers from the failure cache without re-minting.
    #[test]
    fn mint_failures_are_cached() {
        struct Failing {
            mints: AtomicUsize,
        }
        impl Backend for Failing {
            fn resolve_secret(&self, _n: &str) -> Result<String, String> {
                self.mints.fetch_add(1, Ordering::SeqCst);
                Err("upstream down: HTTP 503".to_string())
            }
            fn sign_jwt(&self, _a: &str) -> Result<(String, u64), String> {
                unreachable!()
            }
            fn list_installations(&self, _a: &str) -> Result<Vec<(String, i64)>, String> {
                unreachable!()
            }
            fn mint_token(&self, _a: &str, _i: i64) -> Result<(String, u64), String> {
                unreachable!()
            }
        }
        let cache = Cache::new(Failing {
            mints: AtomicUsize::new(0),
        });
        let first = cache.secret("s").unwrap_err();
        let second = cache.secret("s").unwrap_err();
        assert_eq!(first, second, "the cached failure is the answer");
        assert_eq!(
            cache.backend.mints.load(Ordering::SeqCst),
            1,
            "the second call was served by the failure cache, not a re-mint"
        );
    }

    // Oracle: #26144 — the health word the init-ensure gate reads.
    // Three failures in a row with no success inside the staleness
    // window is dead; a recent success keeps a failure run at
    // failing; a daemon that has never minted is untested.
    #[test]
    fn mint_health_words() {
        assert_eq!(mint_health(0, None, false), "untested");
        assert_eq!(mint_health(0, Some(10), false), "ok");
        assert_eq!(mint_health(0, Some(10), true), "ok");
        assert_eq!(mint_health(1, None, true), "failing");
        assert_eq!(mint_health(MINT_DEAD_FAILURES - 1, None, true), "failing");
        assert_eq!(mint_health(MINT_DEAD_FAILURES, None, true), "dead");
        assert_eq!(
            mint_health(MINT_DEAD_FAILURES, Some(MINT_DEAD_STALE_SECS), true),
            "failing",
            "a success inside the window is an upstream blip, not a dead daemon"
        );
        assert_eq!(
            mint_health(MINT_DEAD_FAILURES, Some(MINT_DEAD_STALE_SECS + 1), true),
            "dead"
        );
    }

    /// A backend whose secret resolution fails while `down` is set:
    /// the stale-proxy-credential daemon of #26144.
    struct Switchable {
        down: std::sync::atomic::AtomicBool,
    }

    impl Backend for Switchable {
        fn resolve_secret(&self, _n: &str) -> Result<String, String> {
            if self.down.load(Ordering::SeqCst) {
                Err("egress: HTTP 407 proxy authentication required".to_string())
            } else {
                Ok("tok-switch".to_string())
            }
        }
        fn sign_jwt(&self, _a: &str) -> Result<(String, u64), String> {
            unreachable!()
        }
        fn list_installations(&self, _a: &str) -> Result<Vec<(String, i64)>, String> {
            unreachable!()
        }
        fn mint_token(&self, _a: &str, _i: i64) -> Result<(String, u64), String> {
            unreachable!()
        }
    }

    fn switchable(down: bool) -> Cache<Switchable> {
        Cache::new(Switchable {
            down: std::sync::atomic::AtomicBool::new(down),
        })
    }

    // Oracle: #26144 acceptance — a daemon spawned under a stale
    // proxy credential answers status but every mint fails; its
    // status snapshot says mint dead once the failure run is long
    // enough, while the status plane itself still answers.
    #[test]
    fn status_reports_a_mint_dead_daemon() {
        let cache = switchable(true);
        assert_eq!(cache.snapshot()["mint"]["health"], "untested");
        cache.secret("a").unwrap_err();
        let snap = cache.snapshot();
        assert_eq!(snap["mint"]["health"], "failing");
        assert_eq!(snap["mint"]["consecutive_failures"], 1);
        cache.secret("b").unwrap_err();
        cache.secret("c").unwrap_err();
        let snap = cache.snapshot();
        assert_eq!(snap["mint"]["health"], "dead", "{snap}");
        assert_eq!(snap["mint"]["consecutive_failures"], 3);
        assert!(snap["mint"]["last_ok_secs_ago"].is_null());
        assert_eq!(snap["mint"]["last_failure_secs_ago"], 0);
        let text = serde_json::to_string(&snap).unwrap();
        assert!(!text.contains("407"), "no error text in status: {text}");
    }

    // Oracle: #26144 — one good mint clears the failure run, and a
    // run of failures right after a good mint stays failing.
    #[test]
    fn a_good_mint_clears_the_dead_signal() {
        let cache = switchable(true);
        for name in ["a", "b", "c"] {
            cache.secret(name).unwrap_err();
        }
        assert_eq!(cache.snapshot()["mint"]["health"], "dead");
        cache.backend.down.store(false, Ordering::SeqCst);
        assert_eq!(cache.secret("d").unwrap(), "tok-switch");
        let snap = cache.snapshot();
        assert_eq!(snap["mint"]["health"], "ok");
        assert_eq!(snap["mint"]["consecutive_failures"], 0);
        cache.backend.down.store(true, Ordering::SeqCst);
        for name in ["e", "f", "g"] {
            cache.secret(name).unwrap_err();
        }
        assert_eq!(cache.snapshot()["mint"]["health"], "failing");
    }

    // Oracle: code#16826 design §5/§10 — a daemon that accepts
    // and never responds fails the client tier within the
    // daemon request budget (+ slack), instead of hanging the
    // walk. Uses a 300ms budget through the same fetch_one the
    // walk uses with TIER_DAEMON_TIMEOUT.
    #[test]
    fn hanging_daemon_fails_the_client_within_budget() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        // Accept and hold: never read, never answer.
        let hold = std::thread::spawn(move || {
            let mut held = Vec::new();
            for conn in listener.incoming() {
                match conn {
                    Ok(stream) => held.push(stream),
                    Err(_) => break,
                }
            }
            held
        });
        let req = request("status", None, None, None);
        let started = Instant::now();
        let result = fetch_one(
            &addr,
            &req,
            Duration::from_millis(500),
            Duration::from_millis(300),
        );
        let elapsed = started.elapsed();
        assert!(result.is_err(), "a hanging daemon is a tier failure");
        assert!(
            elapsed < Duration::from_secs(2),
            "tier failed within budget + slack, took {elapsed:?}"
        );
        drop(hold);
    }
}
