#![forbid(unsafe_code)]
//! Contract tests for `id_caps::fetch_policy` (IDEA-0619, Refs #22909).
//!
//! Documents and verifies the Level 5 declarative fetch policy, enforced limits
//! (`MAX_REDIRECT_HOPS`, `max_bytes`, `freshness_ttl_ms`, `CREDENTIAL_HEADERS`),
//! SSRF host-network refusal, per-hop redirect admission, and content-addressed
//! response recording against `WANTS_PROTOCOL.md` `## 2. Enforced Limits`
//! (Refs #20792, Refs #20785, Refs #28216).

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};

const SAMPLE_MANIFEST: &str = r#"
[purity]
[[purity.fetch_allow]]
host = "API.Example.COM"
path_prefixes = ["/v1/weather"]
max_bytes = 1024
freshness_ttl_ms = 60000

[[purity.fetch_allow]]
host = "upload.example.com:8443"
schemes = ["https"]
methods = ["POST"]
max_bytes = 16
"#;

fn sample_policy() -> Result<FetchPolicy, String> {
    FetchPolicy::from_manifest_toml(SAMPLE_MANIFEST)
        .map_err(|err| format!("failed to parse sample manifest: {err}"))
}

#[test]
fn manifest_toml_parsing_defaults_canonicalization_and_strict_rejection() -> Result<(), String> {
    let empty = FetchPolicy::from_manifest_toml("")
        .map_err(|err| format!("empty manifest should succeed: {err}"))?;
    if !empty.rules().is_empty() {
        return Err(format!(
            "expected 0 rules for empty manifest, got {}",
            empty.rules().len()
        ));
    }

    let policy = sample_policy()?;
    if policy.rules().len() != 2 {
        return Err(format!("expected 2 rules, got {}", policy.rules().len()));
    }
    let weather = &policy.rules()[0];
    if weather.host != "api.example.com" {
        return Err(format!(
            "expected canonicalized host \"api.example.com\", got {}",
            weather.host
        ));
    }
    if weather.schemes != BTreeSet::from(["https".to_owned()]) {
        return Err(format!("unexpected default schemes: {:?}", weather.schemes));
    }
    if weather.methods != BTreeSet::from(["GET".to_owned()]) {
        return Err(format!("unexpected default methods: {:?}", weather.methods));
    }
    if weather.freshness_ttl_ms != Some(60_000) {
        return Err(format!(
            "unexpected freshness_ttl_ms: {:?}",
            weather.freshness_ttl_ms
        ));
    }
    let upload = &policy.rules()[1];
    if upload.path_prefixes != vec!["/".to_owned()] {
        return Err(format!(
            "unexpected default path_prefixes: {:?}",
            upload.path_prefixes
        ));
    }
    if upload.freshness_ttl_ms.is_some() {
        return Err("expected default freshness_ttl_ms to be None".to_owned());
    }

    for invalid in [
        "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\nunknown_key = true",
        "[purity]\n[[purity.fetch_allow]]\nhost = \"https://a.example\"\nmax_bytes = 1",
        "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\nschemes = [\"ftp\"]",
        "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\nmethods = [\"get\"]",
        "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"\nmax_bytes = 1\npath_prefixes = [\"v1\"]",
        "[purity]\n[[purity.fetch_allow]]\nhost = \"a.example\"",
    ] {
        match FetchPolicy::from_manifest_toml(invalid) {
            Err(FetchRefusal::Policy(_)) => {}
            other => {
                return Err(format!(
                    "expected FetchRefusal::Policy for invalid manifest, got {other:?}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn admit_enforces_exact_host_port_scheme_method_and_segment_boundary_paths() -> Result<(), String> {
    let policy = sample_policy()?;

    let admitted = policy
        .admit("GET", "https://api.example.com/v1/weather")
        .map_err(|err| format!("expected exact prefix match to admit: {err}"))?;
    if admitted.max_bytes != 1024 {
        return Err(format!(
            "expected max_bytes=1024, got {}",
            admitted.max_bytes
        ));
    }
    policy
        .admit("GET", "https://api.example.com/v1/weather/today")
        .map_err(|err| format!("expected sub-path match to admit: {err}"))?;
    policy
        .admit("POST", "https://upload.example.com:8443/drop")
        .map_err(|err| format!("expected explicit port POST rule to admit: {err}"))?;

    for (method, url) in [
        ("GET", "https://api.example.com/v1/weatherman"),
        ("GET", "https://api.example.com/v2/weather"),
        ("GET", "http://api.example.com/v1/weather"),
        ("POST", "https://api.example.com/v1/weather"),
        ("GET", "https://api.example.com:8443/v1/weather"),
        ("GET", "https://evil.example.com/v1/weather"),
        ("GET", "https://upload.example.com:8443/drop"),
    ] {
        match policy.admit(method, url) {
            Err(FetchRefusal::NotAllowed { method: m, url: u }) => {
                if m != method || u != url {
                    return Err(format!(
                        "NotAllowed payload mismatch: got ({m}, {u}), expected ({method}, {url})"
                    ));
                }
            }
            other => {
                return Err(format!(
                    "expected FetchRefusal::NotAllowed for {method} {url}, got {other:?}"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn ssrf_host_network_refusal_overrides_permissive_rules_and_checks_resolved_ips()
-> Result<(), String> {
    let hosts = [
        "127.0.0.1",
        "10.1.2.3",
        "169.254.169.254",
        "100.64.0.1",
        "198.18.0.1",
        "0.0.0.0",
        "[::1]",
        "[fd00::1]",
        "localhost",
        "db.internal",
        "printer.local",
    ];
    let rules: Vec<FetchAllowRule> = hosts
        .iter()
        .map(|host| FetchAllowRule {
            host: (*host).to_owned(),
            schemes: BTreeSet::from(["https".to_owned()]),
            methods: BTreeSet::from(["GET".to_owned()]),
            path_prefixes: vec!["/".to_owned()],
            max_bytes: 16,
            freshness_ttl_ms: None,
        })
        .collect();
    let policy = FetchPolicy::new(rules)
        .map_err(|err| format!("permissive policy construction failed: {err}"))?;

    for url in [
        "https://127.0.0.1/",
        "https://10.1.2.3/",
        "https://169.254.169.254/latest/meta-data",
        "https://100.64.0.1/",
        "https://198.18.0.1/",
        "https://0.0.0.0/",
        "https://[::1]/",
        "https://[fd00::1]/",
        "https://[::ffff:127.0.0.1]/",
        "https://localhost/",
        "https://db.internal/",
        "https://printer.local./",
    ] {
        match policy.admit("GET", url) {
            Err(FetchRefusal::PrivateAddress(_)) => {}
            other => {
                return Err(format!(
                    "expected FetchRefusal::PrivateAddress for {url}, got {other:?}"
                ));
            }
        }
    }

    let blocked_ips = [
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)),
        IpAddr::V6(Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 1)),
        IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)),
        IpAddr::V6(Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped()),
    ];
    for ip in blocked_ips {
        if !resolved_address_is_host_network(ip) {
            return Err(format!("expected {ip} to be classified as host network"));
        }
    }

    let public_ips = [
        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
        IpAddr::V6(Ipv6Addr::new(
            0x2606, 0x2800, 0x0220, 0x0001, 0x0248, 0x1893, 0x25c8, 0x1946,
        )),
    ];
    for ip in public_ips {
        if resolved_address_is_host_network(ip) {
            return Err(format!(
                "expected public {ip} not to be classified as host network"
            ));
        }
    }
    Ok(())
}

#[test]
fn strip_credential_headers_removes_all_five_case_insensitively_in_order() -> Result<(), String> {
    let expected_const = [
        "authorization",
        "cookie",
        "proxy-authorization",
        "x-api-key",
        "x-auth-token",
    ];
    if CREDENTIAL_HEADERS != expected_const {
        return Err(format!(
            "CREDENTIAL_HEADERS drifted: got {CREDENTIAL_HEADERS:?}, expected {expected_const:?}"
        ));
    }

    let mut headers = vec![
        ("Accept".to_owned(), "application/json".to_owned()),
        ("Authorization".to_owned(), "Bearer secret".to_owned()),
        ("COOKIE".to_owned(), "sid=123".to_owned()),
        ("User-Agent".to_owned(), "id-caps-test".to_owned()),
        ("Proxy-Authorization".to_owned(), "Basic abc".to_owned()),
        ("X-Api-Key".to_owned(), "key-1".to_owned()),
        ("X-AUTH-TOKEN".to_owned(), "tok-2".to_owned()),
    ];
    let removed = strip_credential_headers(&mut headers);
    let expected_removed: Vec<String> = expected_const.iter().map(|s| (*s).to_owned()).collect();
    if removed != expected_removed {
        return Err(format!(
            "removed credential headers mismatch: got {removed:?}, expected {expected_removed:?}"
        ));
    }
    let expected_remaining = vec![
        ("Accept".to_owned(), "application/json".to_owned()),
        ("User-Agent".to_owned(), "id-caps-test".to_owned()),
    ];
    if headers != expected_remaining {
        return Err(format!(
            "remaining headers mismatch: got {headers:?}, expected {expected_remaining:?}"
        ));
    }
    Ok(())
}

#[test]
fn redirect_chain_enforces_per_hop_admission_https_downgrade_and_hop_limit() -> Result<(), String> {
    if MAX_REDIRECT_HOPS != 5 {
        return Err(format!(
            "expected MAX_REDIRECT_HOPS == 5, got {MAX_REDIRECT_HOPS}"
        ));
    }

    let policy = sample_policy()?;
    let mut chain = RedirectChain::start(&policy, "GET", "https://api.example.com/v1/weather/a")
        .map_err(|err| format!("RedirectChain::start failed: {err}"))?;
    if chain.hops() != 0 || chain.current() != "https://api.example.com/v1/weather/a" {
        return Err(format!(
            "unexpected initial chain state: hops={}, current={}",
            chain.hops(),
            chain.current()
        ));
    }

    chain
        .follow(&policy, "/v1/weather/b")
        .map_err(|err| format!("expected relative allowed redirect to succeed: {err}"))?;
    if chain.hops() != 1 || chain.current() != "https://api.example.com/v1/weather/b" {
        return Err("redirect chain did not advance cleanly on hop 1".to_owned());
    }

    match chain.follow(&policy, "https://evil.example.com/v1/weather") {
        Err(FetchRefusal::NotAllowed { .. }) => {}
        other => {
            return Err(format!(
                "expected NotAllowed on disallowed host, got {other:?}"
            ));
        }
    }
    match chain.follow(&policy, "http://api.example.com/v1/weather/c") {
        Err(FetchRefusal::Downgrade(_)) => {}
        other => return Err(format!("expected Downgrade on https->http, got {other:?}")),
    }
    match chain.follow(&policy, "https://127.0.0.1/") {
        Err(FetchRefusal::PrivateAddress(_)) => {}
        other => {
            return Err(format!(
                "expected PrivateAddress on loopback redirect, got {other:?}"
            ));
        }
    }
    if chain.hops() != 1 || chain.current() != "https://api.example.com/v1/weather/b" {
        return Err("refused redirects must not mutate hops or current URL".to_owned());
    }

    for hop in 2..=MAX_REDIRECT_HOPS {
        chain
            .follow(&policy, "/v1/weather/next")
            .map_err(|err| format!("expected hop {hop} to succeed: {err}"))?;
    }
    if chain.hops() != MAX_REDIRECT_HOPS {
        return Err(format!(
            "expected {} hops, got {}",
            MAX_REDIRECT_HOPS,
            chain.hops()
        ));
    }
    match chain.follow(&policy, "/v1/weather/overflow") {
        Err(FetchRefusal::TooManyRedirects) => {}
        other => return Err(format!("expected TooManyRedirects, got {other:?}")),
    }
    Ok(())
}

#[test]
fn recording_store_enforces_max_bytes_deduplicates_blake3_and_respects_freshness_ttl()
-> Result<(), String> {
    let policy = sample_policy()?;
    let weather = &policy.rules()[0];
    let upload = &policy.rules()[1];

    check_response_size(upload, 16)
        .map_err(|err| format!("exact max_bytes boundary should pass: {err}"))?;
    match check_response_size(upload, 17) {
        Err(FetchRefusal::TooLarge {
            bytes: 17,
            max_bytes: 16,
        }) => {}
        other => return Err(format!("expected TooLarge(17, 16), got {other:?}")),
    }

    let mut store = RecordingStore::new();
    let url_a = "https://api.example.com/v1/weather/today";
    let url_b = "https://api.example.com/v1/weather/copy";

    let rec_a = store
        .record(weather, "GET", url_a, 200, b"sunny", 1_000)
        .map_err(|err| format!("recording url_a failed: {err}"))?;
    let rec_b = store
        .record(weather, "GET", url_b, 200, b"sunny", 1_000)
        .map_err(|err| format!("recording url_b failed: {err}"))?;

    if store.body_count() != 1 {
        return Err(format!(
            "expected identical bodies to deduplicate to 1, got {}",
            store.body_count()
        ));
    }
    if rec_a.body_digest.len() != 64
        || !rec_a.body_digest.bytes().all(|b| b.is_ascii_hexdigit())
        || rec_a.body_digest != rec_b.body_digest
    {
        return Err(format!(
            "unexpected BLAKE3 hex digest: {}",
            rec_a.body_digest
        ));
    }

    let (replayed, body) = store
        .replay(weather, "GET", url_a, 61_000)
        .ok_or_else(|| "expected replay at exact TTL boundary (61_000 ms) to succeed".to_owned())?;
    if replayed != &rec_a || body != b"sunny" {
        return Err("replayed recording or body mismatch".to_owned());
    }
    if store.replay(weather, "GET", url_a, 61_001).is_some() {
        return Err("expected replay past TTL (61_001 ms) to return None".to_owned());
    }
    if store.replay(weather, "GET", url_a, 999).is_some() {
        return Err("expected replay before fetched_at_ms (999 ms) to return None".to_owned());
    }
    if store.replay(upload, "GET", url_a, 1_000).is_some() {
        return Err("expected rule with freshness_ttl_ms=None never to replay".to_owned());
    }

    let err = match store.record(
        upload,
        "POST",
        "https://upload.example.com:8443/x",
        200,
        &[0_u8; 17],
        0,
    ) {
        Err(refusal) => refusal,
        Ok(rec) => return Err(format!("expected TooLarge error, got Ok({rec:?})")),
    };
    let as_std_err: &dyn std::error::Error = &err;
    if as_std_err.to_string() != "response of 17 bytes is over the 16-byte limit" {
        return Err(format!("unexpected TooLarge Display: {as_std_err}"));
    }
    Ok(())
}
