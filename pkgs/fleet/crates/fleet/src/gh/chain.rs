//! The `fleet gh` fallback chain (code#16826): the tier list,
//! the tier-3 Cloudflare token client, per-tier failure classes,
//! and the client-side negative cache.
//!
//! The chain, walked in list order per rotation candidate:
//! T1 local cache daemon (TCP) → T2 Cloudflare token endpoint
//! (HTTPS) → T3 laptop cache daemon (TCP) → T4 in-process direct
//! resolution (the provider's local leg, in `gh.rs`). A tier that
//! fails — connect, timeout, protocol or HTTP error — is left
//! immediately for the next tier: no sleeps, no retries inside a
//! walk. The timeout budget lives in `gh_cache`
//! (`TIER_CONNECT_TIMEOUT`, `TIER_DAEMON_TIMEOUT`,
//! `TIER_CF_TIMEOUT`, …) as one source of truth.
//!
//! Tier 3's contract (fixed by the Worker lane): HTTPS
//! `GET <base>/token`, `Authorization: Bearer <bearer>`, success
//! is HTTP 200 with JSON `{"token": "…", "expires_at": "<RFC
//! 3339>"}`. The Worker mints fleet-App installation tokens and
//! accepts `?owner=<login>` to select the installation, which
//! the client passes for fleet-App candidates. The bearer is
//! resolved from the secrets broker BY NAME at call time
//! (`[gh] cache_cf_token_name`); its value never appears in
//! config, logs, errors, or status output — errors here carry a
//! failure class and, at most, an HTTP status.

use crate::gh_cache;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// One entry in the chain: a TCP cache daemon, or the HTTPS
/// Cloudflare token endpoint. Position in the list is chain
/// position, so an operator can reorder tiers with the existing
/// `--cache-addr` / `FLEET_GH_CACHE` lists and no new flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheTier {
    Tcp(String),
    Https(String),
}

impl CacheTier {
    /// The tier's identity in errors, status lines, and the
    /// negative-cache stamp file: the configured entry itself
    /// (an address or a URL — configuration, never a secret).
    pub fn key(&self) -> &str {
        match self {
            CacheTier::Tcp(addr) => addr,
            CacheTier::Https(url) => url,
        }
    }
}

/// Parse one `--cache-addr` / `FLEET_GH_CACHE` entry: an
/// `https://` entry is a tier-3 endpoint; `http://` is a hard
/// error (a bearer-authenticated token endpoint is never spoken
/// to in clear); anything else is a TCP daemon address, with
/// the default port applied by the caller as today.
pub fn parse_tier_entry(raw: &str) -> Result<CacheTier, String> {
    let entry = raw.trim();
    if let Some(rest) = entry.strip_prefix("https://") {
        if rest.is_empty() {
            return Err("https cache entry needs a host".to_string());
        }
        return Ok(CacheTier::Https(entry.trim_end_matches('/').to_string()));
    }
    if entry.starts_with("http://") {
        return Err(format!(
            "cache entry '{entry}' must be https:// \
             (the token endpoint is bearer-authenticated)"
        ));
    }
    Ok(CacheTier::Tcp(entry.to_string()))
}

/// Why one tier attempt failed. The class drives the negative
/// cache TTL and is what the ALL-DOWN error and `cache-status`
/// report — never a token, a bearer, or a response body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TierFail {
    Connect,
    Timeout,
    HttpStatus(u16),
    BadBody,
    ExpiredToken,
    /// The tier cannot be attempted as configured (no CF URL in
    /// the chain, or no bearer name configured). The string
    /// names the missing piece, never a value.
    NotConfigured(String),
    /// The broker could not resolve the bearer name.
    Broker,
    /// A TCP daemon answered with an error payload (its own
    /// mint/resolution failure, already failure-cached by the
    /// daemon). The string is the daemon's value-free error.
    Daemon(String),
    /// Any other transport failure, described value-free.
    Other(String),
}

impl TierFail {
    /// The stable class word recorded in the negative-cache
    /// stamp file and printed in tier reports.
    pub fn class(&self) -> &'static str {
        match self {
            TierFail::Connect => "connect",
            TierFail::Timeout => "timeout",
            TierFail::HttpStatus(_) => "http-status",
            TierFail::BadBody => "bad-body",
            TierFail::ExpiredToken => "expired-token",
            TierFail::NotConfigured(_) => "not-configured",
            TierFail::Broker => "broker",
            TierFail::Daemon(_) => "daemon-error",
            TierFail::Other(_) => "other",
        }
    }

    /// A one-line, value-free description for stderr/status.
    pub fn describe(&self) -> String {
        match self {
            TierFail::Connect => "connect failed".to_string(),
            TierFail::Timeout => "timed out".to_string(),
            TierFail::HttpStatus(status) => format!("http {status}"),
            TierFail::BadBody => "response body unparseable".to_string(),
            TierFail::ExpiredToken => "token inside the 30s expiry skew guard".to_string(),
            TierFail::NotConfigured(what) => format!("not configured: {what}"),
            TierFail::Broker => "bearer name unresolved in the secrets broker".to_string(),
            TierFail::Daemon(error) => error.clone(),
            TierFail::Other(error) => error.clone(),
        }
    }

    /// Whether this failure belongs in the cross-invocation
    /// negative cache (design §6 layer 3 lists exactly these
    /// classes: `connect` at 60s; `timeout` / `http-status` /
    /// `bad-body` at 30s). A daemon's error answer is NOT
    /// stamped: the daemon failure-caches per key, and another
    /// key may hit the same daemon a moment later.
    pub fn stampable(&self) -> bool {
        matches!(
            self,
            TierFail::Connect | TierFail::Timeout | TierFail::HttpStatus(_) | TierFail::BadBody
        )
    }
}

/// The negative-cache TTL for one failure class (design §6.3).
pub fn neg_ttl_secs(class: &str) -> u64 {
    if class == "connect" {
        gh_cache::NEG_CACHE_TTL_CONNECT_SECS
    } else {
        gh_cache::FAILURE_TTL_SECS
    }
}

// ---------------------------------------------------------------------------
// Client cross-invocation negative cache (design §6 layer 3).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct NegEntry {
    class: String,
    failed_at_unix: u64,
}

/// The stamp file: `gh-tier-failures.json` in the fleet cache
/// dir, mapping a tier's configured identity to its last
/// failure class + timestamp. It holds tier ids, classes, and
/// timestamps only — no token values, no bearer, no key names.
/// Every operation is best-effort: a corrupt or unreadable file
/// is an empty cache, and a failed write never fails the call.
#[derive(Debug)]
pub struct NegCache {
    path: Option<PathBuf>,
    entries: HashMap<String, NegEntry>,
}

impl NegCache {
    /// Load the default stamp file (XDG cache dir).
    pub fn load() -> NegCache {
        Self::at(default_stamp_path())
    }

    /// Load a stamp file at an explicit path (tests); `None`
    /// disables the cache (in-memory only, never persisted).
    /// The file shape is a JSON object mapping tier key →
    /// `{"class": …, "failed_at_unix": …}`; anything else is a
    /// corrupt file, hence an empty cache. (Hand-rolled over
    /// serde_json::Value: the `gh` feature does not link serde
    /// derives.)
    pub fn at(path: Option<PathBuf>) -> NegCache {
        let entries = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|value| {
                value.as_object().map(|map| {
                    map.iter()
                        .filter_map(|(key, entry)| {
                            Some((
                                key.clone(),
                                NegEntry {
                                    class: entry.get("class")?.as_str()?.to_string(),
                                    failed_at_unix: entry.get("failed_at_unix")?.as_u64()?,
                                },
                            ))
                        })
                        .collect::<HashMap<String, NegEntry>>()
                })
            })
            .unwrap_or_default();
        NegCache { path, entries }
    }

    /// The failure class recorded for `key`, when it is still
    /// inside its TTL at `now_unix`.
    pub fn fresh_failure(&self, key: &str, now_unix: u64) -> Option<&str> {
        let entry = self.entries.get(key)?;
        let ttl = neg_ttl_secs(&entry.class);
        (now_unix < entry.failed_at_unix.saturating_add(ttl)).then(|| entry.class.as_str())
    }

    /// Record a tier failure and persist, best-effort.
    pub fn record(&mut self, key: &str, class: &str, now_unix: u64) {
        self.entries.insert(
            key.to_string(),
            NegEntry {
                class: class.to_string(),
                failed_at_unix: now_unix,
            },
        );
        self.save();
    }

    /// A hit clears the tier's entry (design §6.3).
    pub fn clear(&mut self, key: &str) {
        if self.entries.remove(key).is_some() {
            self.save();
        }
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let map: serde_json::Map<String, serde_json::Value> = self
            .entries
            .iter()
            .map(|(key, entry)| {
                (
                    key.clone(),
                    serde_json::json!({
                        "class": entry.class,
                        "failed_at_unix": entry.failed_at_unix,
                    }),
                )
            })
            .collect();
        if let Ok(text) = serde_json::to_string(&serde_json::Value::Object(map)) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// `$XDG_CACHE_HOME/fleet/gh-tier-failures.json`, falling back
/// to `~/.cache/fleet/…`.
pub fn default_stamp_path() -> Option<PathBuf> {
    let base = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(|home| PathBuf::from(home).join(".cache"))
        })?;
    Some(base.join("fleet").join("gh-tier-failures.json"))
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Tier 3: the Cloudflare token client.
// ---------------------------------------------------------------------------

/// A tier-3 hit: one installation token and its expiry (unix
/// seconds, from the Worker's `expires_at`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfToken {
    pub token: String,
    pub expires_at_unix: u64,
}

/// The tier-3 HTTP client: platform root store (the sandbox's
/// TLS-intercepting egress proxy CA lives there, the same
/// reason `RawMinter`'s client uses it — see gh.rs), the whole
/// request bounded by the caller's budget, connect by 2s.
pub fn cf_agent(budget: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(budget))
        .timeout_connect(Some(gh_cache::TIER_CONNECT_TIMEOUT))
        .http_status_as_error(false)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

/// Parse and validate a tier-3 response body against the
/// contract: `{token, expires_at}`, with `expires_at` at least
/// the skew guard in the future — a token expiring sooner is
/// `FAIL(expired-token)`, because handing `gh` a dead token
/// wastes the one thing the chain buys: time.
pub fn parse_cf_body(body: &str, now: u64) -> Result<CfToken, TierFail> {
    let parsed: serde_json::Value = serde_json::from_str(body).map_err(|_| TierFail::BadBody)?;
    let token = parsed
        .get("token")
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())
        .ok_or(TierFail::BadBody)?;
    let expires_at = parsed
        .get("expires_at")
        .and_then(|v| v.as_str())
        .ok_or(TierFail::BadBody)?;
    let expires_at_unix = gh_cache::expires_at_unix(expires_at).ok_or(TierFail::BadBody)?;
    if expires_at_unix < now.saturating_add(gh_cache::TOKEN_SKEW_GUARD_SECS) {
        return Err(TierFail::ExpiredToken);
    }
    Ok(CfToken {
        token: token.to_string(),
        expires_at_unix,
    })
}

/// Percent-encode a query value: owner logins are `[A-Za-z0-9-]`
/// in practice, but the encoder does not rely on that.
fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Fetch one token from the tier-3 endpoint. `bearer` is the
/// already-resolved bearer value: it is placed in the
/// Authorization header and nowhere else — never in the URL,
/// an error, or a log line. `owner` selects the installation
/// via the Worker's `?owner=` parameter when the caller knows
/// which installation it needs (fleet-App candidates).
pub fn fetch_cf_token(
    agent: &ureq::Agent,
    base: &str,
    bearer: &str,
    owner: Option<&str>,
    budget: Duration,
) -> Result<CfToken, TierFail> {
    let mut url = format!("{}/token", base.trim_end_matches('/'));
    if let Some(owner) = owner {
        url.push_str(&format!("?owner={}", url_encode(owner)));
    }
    let started = Instant::now();
    let mut resp = agent
        .get(&url)
        .header("Authorization", &format!("Bearer {bearer}"))
        .header("Accept", "application/json")
        .call()
        .map_err(|e| classify_cf_error(&e, started.elapsed(), budget))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(TierFail::HttpStatus(status));
    }
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| classify_cf_error(&e, started.elapsed(), budget))?;
    parse_cf_body(&body, now_unix())
}

/// Classify a tier-3 transport failure by shape and elapsed
/// time: an error that consumed the whole request budget is a
/// timeout whatever its io kind; a refusal before any bytes is
/// a connect failure. The error's own text is never propagated
/// (it can carry the request line; classes are what callers
/// act on).
fn classify_cf_error<E: std::fmt::Display>(
    error: &E,
    elapsed: Duration,
    budget: Duration,
) -> TierFail {
    let text = error.to_string().to_lowercase();
    // An error that consumed (nearly) the caller's whole budget
    // is a timeout, whatever io kind ureq wrapped it in.
    let slack = Duration::from_millis(500).min(budget / 4);
    if elapsed >= budget.saturating_sub(slack)
        || text.contains("timed out")
        || text.contains("timeout")
    {
        TierFail::Timeout
    } else if text.contains("connect")
        || text.contains("dns")
        || text.contains("resolve")
        || text.contains("refused")
    {
        TierFail::Connect
    } else {
        TierFail::Other("cf request transport failure".to_string())
    }
}

// ---------------------------------------------------------------------------
// Tests. Every test names its oracle (fleet testing doctrine).
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // Oracle: design §8 — entry kinds in the existing lists: a
    // bare host is a TCP tier (port defaulting stays the
    // caller's job, as today), `https://…` is a CF tier with
    // the trailing slash tolerated, `http://…` is a hard error.
    #[test]
    fn tier_entry_parsing() {
        assert_eq!(
            parse_tier_entry("127.0.0.1").unwrap(),
            CacheTier::Tcp("127.0.0.1".to_string())
        );
        assert_eq!(
            parse_tier_entry("laptop.example:9999").unwrap(),
            CacheTier::Tcp("laptop.example:9999".to_string())
        );
        assert_eq!(
            parse_tier_entry("https://fleet-gh-cache.example.workers.dev/").unwrap(),
            CacheTier::Https("https://fleet-gh-cache.example.workers.dev".to_string())
        );
        assert!(parse_tier_entry("http://fleet-gh-cache.example.workers.dev").is_err());
        assert!(parse_tier_entry("https://").is_err());
    }

    // Oracle: design §6.3 TTLs — `connect` failures hold 60s,
    // the other stampable classes 30s; a hit at the boundary
    // is outside the TTL.
    #[test]
    fn negative_cache_ttls_by_class() {
        assert_eq!(neg_ttl_secs("connect"), 60);
        assert_eq!(neg_ttl_secs("timeout"), 30);
        assert_eq!(neg_ttl_secs("http-status"), 30);
        assert_eq!(neg_ttl_secs("bad-body"), 30);
        let dir = std::env::temp_dir().join(format!("fleet-gh-neg-test-{}", std::process::id()));
        let path = dir.join("gh-tier-failures.json");
        let mut cache = NegCache::at(Some(path.clone()));
        cache.record("127.0.0.1:4802", "connect", 1_000);
        cache.record("https://cf.example", "timeout", 1_000);
        assert_eq!(
            cache.fresh_failure("127.0.0.1:4802", 1_059),
            Some("connect")
        );
        assert_eq!(cache.fresh_failure("127.0.0.1:4802", 1_060), None);
        assert_eq!(
            cache.fresh_failure("https://cf.example", 1_029),
            Some("timeout")
        );
        assert_eq!(cache.fresh_failure("https://cf.example", 1_030), None);
        // A fresh load from the same stamp file sees the same
        // entries (the file is the cross-invocation carrier).
        let reloaded = NegCache::at(Some(path.clone()));
        assert_eq!(
            reloaded.fresh_failure("127.0.0.1:4802", 1_010),
            Some("connect")
        );
        // A hit clears the entry, in memory and on disk.
        cache.clear("127.0.0.1:4802");
        assert_eq!(cache.fresh_failure("127.0.0.1:4802", 1_010), None);
        let reloaded = NegCache::at(Some(path));
        assert_eq!(reloaded.fresh_failure("127.0.0.1:4802", 1_010), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Oracle: design §6.3 — a corrupt stamp file is an empty
    // cache, never an error.
    #[test]
    fn negative_cache_corrupt_file_is_empty() {
        let dir = std::env::temp_dir().join(format!("fleet-gh-neg-corrupt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gh-tier-failures.json");
        std::fs::write(&path, "{not json").unwrap();
        let cache = NegCache::at(Some(path));
        assert_eq!(cache.fresh_failure("anything", 1_000), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// RFC 3339 for `unix`, in the GitHub `expires_at` shape —
    /// the inverse of the parser under test, computed from the
    /// known epoch vector (2026-01-01T00:00:00Z = 1767225600,
    /// pinned in gh_cache's tests).
    fn rfc3339(unix: u64) -> String {
        // Full civil-date conversion (Hinnant's civil_from_days,
        // the inverse of the parser's days_from_civil). Callers
        // pass both the fixed 2026-01-01 vectors below and real
        // now_unix() values; a formatter pinned to 2026-01-01
        // with an ever-growing hour field produces strings the
        // parser rightly rejects (code#16826: the loopback
        // contract test fed it now+3600 and got BadBody).
        let days = (unix / 86400) as i64;
        let secs = unix % 86400;
        let (hh, mm, ss) = (secs / 3600, (secs % 3600) / 60, secs % 60);
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let mut y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        if m <= 2 {
            y += 1;
        }
        format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
    }

    // Oracle: the tier-3 contract (design §3) — a 200 body with
    // a fresh token parses; a token inside the 30s skew guard
    // is FAIL(expired-token); malformed bodies are
    // FAIL(bad-body). The token value is asserted by equality
    // here in-process only; it never enters an error.
    #[test]
    fn cf_body_contract() {
        let now = 1_767_225_600u64;
        let fresh = format!(
            "{{\"token\":\"ghs-test\",\"expires_at\":\"{}\"}}",
            rfc3339(now + 3600)
        );
        let tok = parse_cf_body(&fresh, now).unwrap();
        assert_eq!(tok.token, "ghs-test");
        assert_eq!(tok.expires_at_unix, now + 3600);
        let dying = format!(
            "{{\"token\":\"ghs-test\",\"expires_at\":\"{}\"}}",
            rfc3339(now + 10)
        );
        assert_eq!(parse_cf_body(&dying, now), Err(TierFail::ExpiredToken));
        assert_eq!(parse_cf_body("not json", now), Err(TierFail::BadBody));
        assert_eq!(
            parse_cf_body("{\"expires_at\":\"x\"}", now),
            Err(TierFail::BadBody)
        );
    }

    // Oracle: design §10 — the CF client sends the bearer as an
    // Authorization header (asserted server-side, over a plain
    // loopback HTTP stand-in for the HTTPS endpoint; TLS is the
    // production agent's job, the header/body contract is this
    // function's), parses a fresh token as a HIT, maps a 503
    // to FAIL(http-status), and a hanging server to
    // FAIL(timeout) within the CF budget. The test agent is
    // built with a 400ms budget through the same builder the
    // production 8s budget uses.
    #[test]
    fn cf_client_contract_over_loopback() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        // A scripted one-shot HTTP server: records the request
        // line + Authorization header, then runs `respond`.
        fn serve_once(
            respond: impl Fn(&mut std::net::TcpStream) + Send + 'static,
        ) -> (String, std::thread::JoinHandle<Vec<String>>) {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = format!("http://{}", listener.local_addr().unwrap());
            let handle = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut seen = Vec::new();
                let mut line = String::new();
                loop {
                    line.clear();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    seen.push(line.trim().to_string());
                }
                respond(&mut stream);
                seen
            });
            (addr, handle)
        }

        let test_agent = cf_agent(Duration::from_millis(400));

        // 200 + fresh token ⇒ HIT, bearer asserted server-side.
        let fresh_body = format!(
            "{{\"token\":\"ghs-loop\",\"expires_at\":\"{}\"}}",
            rfc3339(now_unix() + 3600)
        );
        let (addr, server) = serve_once(move |stream| {
            let resp = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{}",
                fresh_body.len(),
                fresh_body
            );
            let _ = stream.write_all(resp.as_bytes());
        });
        let tok = fetch_cf_token(
            &test_agent,
            &addr,
            "bearer-test-value",
            Some("some-owner"),
            Duration::from_millis(400),
        )
        .unwrap();
        assert_eq!(tok.token, "ghs-loop");
        let seen = server.join().unwrap();
        assert!(
            seen.iter()
                .any(|l| l.starts_with("GET /token?owner=some-owner")),
            "request line carries the owner selection: {seen:?}"
        );
        assert!(
            seen.iter()
                .any(|l| l.eq_ignore_ascii_case("authorization: Bearer bearer-test-value")),
            "bearer travelled as an Authorization header only: {seen:?}"
        );

        // 503 ⇒ FAIL(http-status).
        let (addr, server) = serve_once(|stream| {
            let _ =
                stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\n\r\n");
        });
        assert_eq!(
            fetch_cf_token(
                &test_agent,
                &addr,
                "bearer-test-value",
                None,
                Duration::from_millis(400)
            ),
            Err(TierFail::HttpStatus(503))
        );
        let _ = server.join();

        // A server that accepts and hangs ⇒ FAIL(timeout)
        // within the budget + slack.
        let (addr, server) = serve_once(|_stream| {
            std::thread::sleep(Duration::from_secs(2));
        });
        let started = Instant::now();
        let result = fetch_cf_token(
            &test_agent,
            &addr,
            "bearer-test-value",
            None,
            Duration::from_millis(400),
        );
        assert_eq!(result, Err(TierFail::Timeout));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "hanging CF endpoint failed within budget + slack"
        );
        drop(server);
    }
}
