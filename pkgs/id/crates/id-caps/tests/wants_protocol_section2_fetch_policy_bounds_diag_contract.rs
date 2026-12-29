//! Contract tests for `WANTS_PROTOCOL.md` §2 (`## 2. Enforced Limits`):
//! diagnostic precedence, exact `MAX_HTTP_FETCH_URL_BYTES` / `MAX_REDIRECT_HOPS`
//! boundaries, CIDR edge classification, and `RecordingStore` TTL edge corners
//! in `id_caps::fetch_policy`.
//!
//! Refs #20792, #20785, #22909, #28216.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::fetch_policy::{
    FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS, RecordingStore, RedirectChain,
    resolved_address_is_host_network,
};
use id_caps::world_caps::{MAX_HTTP_FETCH_REDIRECTS, MAX_HTTP_FETCH_URL_BYTES};

fn make_rule(
    host: &str,
    schemes: &[&str],
    methods: &[&str],
    path_prefixes: &[&str],
    max_bytes: u64,
    freshness_ttl_ms: Option<u64>,
) -> FetchAllowRule {
    FetchAllowRule {
        host: String::from(host),
        schemes: schemes.iter().map(|s| String::from(*s)).collect(),
        methods: methods.iter().map(|m| String::from(*m)).collect(),
        path_prefixes: path_prefixes.iter().map(|p| String::from(*p)).collect(),
        max_bytes,
        freshness_ttl_ms,
    }
}

fn https_url_of_len(prefix: &str, total_len: usize) -> Result<String, String> {
    if total_len < prefix.len() {
        return Err(format!(
            "target length {total_len} is shorter than prefix length {}",
            prefix.len()
        ));
    }
    Ok(format!("{prefix}{}", "a".repeat(total_len - prefix.len())))
}

#[test]
fn fetch_policy_new_enforces_field_validation_precedence_and_empty_collection_rejections()
-> Result<(), String> {
    // 1. Invalid host beats invalid schemes, methods, and path_prefixes.
    let bad_host = make_rule("https://api.example.com", &[], &[], &[], 64, None);
    match FetchPolicy::new(vec![bad_host]) {
        Err(FetchRefusal::Policy(msg)) => {
            assert!(
                msg.contains("not a url"),
                "expected host error before scheme/method/prefix errors, got: {msg}"
            );
        }
        other => return Err(format!("expected Policy host error, got {other:?}")),
    }

    // 2. Empty or non-http(s) schemes beat empty/lowercase methods and bad path_prefixes.
    for bad_schemes in [&[][..], &["ws"][..]] {
        let rule = make_rule("api.example.com", bad_schemes, &[], &[], 64, None);
        match FetchPolicy::new(vec![rule]) {
            Err(FetchRefusal::Policy(msg)) => {
                assert!(
                    msg.contains("schemes must be http or https"),
                    "expected schemes error before method/prefix errors, got: {msg}"
                );
            }
            other => return Err(format!("expected Policy schemes error, got {other:?}")),
        }
    }

    // 3. Empty methods, empty-string method, or non-uppercase method beat bad path_prefixes.
    for bad_methods in [&[][..], &[""][..], &["GET", "post"][..], &["GET1"][..]] {
        let rule = make_rule(
            "api.example.com",
            &["https"],
            bad_methods,
            &["relative"],
            64,
            None,
        );
        match FetchPolicy::new(vec![rule]) {
            Err(FetchRefusal::Policy(msg)) => {
                assert!(
                    msg.contains("methods must be uppercase names"),
                    "expected methods error before prefix error, got: {msg}"
                );
            }
            other => return Err(format!("expected Policy methods error, got {other:?}")),
        }
    }

    // 4. Empty path_prefixes or prefix without leading '/' fails with path prefix diagnostic.
    for bad_prefixes in [&[][..], &["v1/weather"][..]] {
        let rule = make_rule(
            "api.example.com",
            &["https"],
            &["GET"],
            bad_prefixes,
            64,
            None,
        );
        match FetchPolicy::new(vec![rule]) {
            Err(FetchRefusal::Policy(msg)) => {
                assert!(
                    msg.contains("path prefixes must start with /"),
                    "expected path_prefixes error, got: {msg}"
                );
            }
            other => {
                return Err(format!(
                    "expected Policy path_prefixes error, got {other:?}"
                ));
            }
        }
    }

    Ok(())
}

#[test]
fn fetch_policy_admit_enforces_2048_byte_url_ceiling_precedence_and_rule_order()
-> Result<(), String> {
    let policy = FetchPolicy::new(vec![
        make_rule(
            "api.example.com",
            &["https"],
            &["GET"],
            &["/v1/weather/"],
            128,
            Some(5_000),
        ),
        make_rule("api.example.com", &["https"], &["GET"], &["/"], 4_096, None),
    ])
    .map_err(|err| format!("valid policy should construct: {err}"))?;

    // Exact MAX_HTTP_FETCH_URL_BYTES (2048) is admitted; 2049 fails with BadUrl.
    let exact_url = https_url_of_len(
        "https://api.example.com/v1/weather/",
        MAX_HTTP_FETCH_URL_BYTES,
    )?;
    assert_eq!(exact_url.len(), MAX_HTTP_FETCH_URL_BYTES);
    let matched = policy
        .admit("GET", &exact_url)
        .map_err(|err| format!("expected 2048-byte URL to be admitted: {err}"))?;
    assert_eq!(matched.max_bytes, 128);
    assert_eq!(matched.freshness_ttl_ms, Some(5_000));

    let over_url = https_url_of_len(
        "https://api.example.com/v1/weather/",
        MAX_HTTP_FETCH_URL_BYTES + 1,
    )?;
    assert_eq!(over_url.len(), MAX_HTTP_FETCH_URL_BYTES + 1);
    assert!(
        matches!(policy.admit("GET", &over_url), Err(FetchRefusal::BadUrl(_))),
        "expected 2049-byte URL to fail with BadUrl"
    );

    // Trailing slash on prefix "/v1/weather/" still matches exact "/v1/weather" and rejects sibling.
    let exact_prefix = policy
        .admit("GET", "https://api.example.com/v1/weather")
        .map_err(|err| format!("expected trailing-slash prefix to match exact path: {err}"))?;
    assert_eq!(exact_prefix.max_bytes, 128);
    let fallback_rule = policy
        .admit("GET", "https://api.example.com/v1/weatherman")
        .map_err(|err| format!("expected sibling path to fall through to second rule: {err}"))?;
    assert_eq!(fallback_rule.max_bytes, 4_096);

    // Precedence: BadUrl (credentials / non-http scheme / overlong) beats PrivateAddress.
    for bad_private_url in [
        "https://user:pass@127.0.0.1/",
        "ftp://127.0.0.1/",
        "not a url",
    ] {
        assert!(
            matches!(
                policy.admit("GET", bad_private_url),
                Err(FetchRefusal::BadUrl(_))
            ),
            "expected BadUrl before PrivateAddress for {bad_private_url}"
        );
    }

    // Precedence: PrivateAddress beats NotAllowed even on an empty policy.
    let empty_policy = FetchPolicy::default();
    assert!(
        matches!(
            empty_policy.admit("GET", "https://127.0.0.1/"),
            Err(FetchRefusal::PrivateAddress(_))
        ),
        "expected PrivateAddress before NotAllowed on empty policy"
    );

    Ok(())
}

#[test]
fn redirect_chain_enforces_hop_limit_and_downgrade_precedence_and_pins_redirect_divergence()
-> Result<(), String> {
    // Pin documented Section 2.2 divergence: Level-5 fetch policy allows 5 hops vs 3 for http.fetch.
    assert_eq!(MAX_REDIRECT_HOPS, 5);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert!(MAX_REDIRECT_HOPS > MAX_HTTP_FETCH_REDIRECTS);

    let policy = FetchPolicy::new(vec![make_rule(
        "api.example.com",
        &["http", "https"],
        &["GET"],
        &["/"],
        512,
        None,
    )])
    .map_err(|err| format!("valid policy should construct: {err}"))?;

    // http -> https upgrade is permitted when both schemes are allowed.
    let mut upgrade_chain = RedirectChain::start(&policy, "GET", "http://api.example.com/start")
        .map_err(|err| format!("http start should pass: {err}"))?;
    upgrade_chain
        .follow(&policy, "https://api.example.com/upgraded")
        .map_err(|err| format!("http -> https upgrade should pass: {err}"))?;
    assert_eq!(upgrade_chain.hops(), 1);
    assert_eq!(upgrade_chain.current(), "https://api.example.com/upgraded");

    // Precedence: Downgrade (https -> http) beats PrivateAddress and NotAllowed.
    assert!(
        matches!(
            upgrade_chain.follow(&policy, "http://127.0.0.1/secret"),
            Err(FetchRefusal::Downgrade(_))
        ),
        "expected Downgrade before PrivateAddress on https -> http://127.0.0.1/"
    );
    assert!(
        matches!(
            upgrade_chain.follow(&policy, "http://evil.example.com/leak"),
            Err(FetchRefusal::Downgrade(_))
        ),
        "expected Downgrade before NotAllowed on https -> http://evil.example.com/"
    );

    // Reach MAX_REDIRECT_HOPS (5), then verify TooManyRedirects beats Downgrade and PrivateAddress.
    for step in 2..=MAX_REDIRECT_HOPS {
        upgrade_chain
            .follow(&policy, &format!("/hop/{step}"))
            .map_err(|err| format!("expected hop {step} to succeed: {err}"))?;
    }
    assert_eq!(upgrade_chain.hops(), MAX_REDIRECT_HOPS);
    for location in [
        "http://127.0.0.1/secret",
        "https://127.0.0.1/",
        "http://[::1]/",
    ] {
        assert_eq!(
            upgrade_chain.follow(&policy, location),
            Err(FetchRefusal::TooManyRedirects),
            "expected TooManyRedirects before Downgrade/PrivateAddress for {location}"
        );
    }

    Ok(())
}

#[test]
fn host_network_cidr_edges_and_recording_store_zero_ttl_overwrite_semantics() -> Result<(), String>
{
    // Exact CIDR boundary pairs: (address, expected_is_host_network).
    let ipv4_edges = [
        (Ipv4Addr::new(0, 255, 255, 255), true),
        (Ipv4Addr::new(1, 0, 0, 0), false),
        (Ipv4Addr::new(100, 63, 255, 255), false),
        (Ipv4Addr::new(100, 64, 0, 0), true),
        (Ipv4Addr::new(100, 127, 255, 255), true),
        (Ipv4Addr::new(100, 128, 0, 0), false),
        (Ipv4Addr::new(198, 17, 255, 255), false),
        (Ipv4Addr::new(198, 18, 0, 0), true),
        (Ipv4Addr::new(198, 19, 255, 255), true),
        (Ipv4Addr::new(198, 20, 0, 0), false),
        (Ipv4Addr::new(224, 0, 0, 1), true),
        (Ipv4Addr::new(255, 255, 255, 255), true),
    ];
    for (addr, expected) in ipv4_edges {
        assert_eq!(
            resolved_address_is_host_network(IpAddr::V4(addr)),
            expected,
            "unexpected host-network classification for IPv4 {addr}"
        );
    }

    let ipv6_edges = [
        (Ipv6Addr::new(0xfbff, 0, 0, 0, 0, 0, 0, 1), false),
        (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), true),
        (
            Ipv6Addr::new(
                0xfdff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            ),
            true,
        ),
        (Ipv6Addr::new(0xfe00, 0, 0, 0, 0, 0, 0, 1), false),
        (Ipv6Addr::new(0xfe7f, 0, 0, 0, 0, 0, 0, 1), false),
        (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), true),
        (
            Ipv6Addr::new(
                0xfebf, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            ),
            true,
        ),
        (Ipv6Addr::new(0xfec0, 0, 0, 0, 0, 0, 0, 1), false),
    ];
    for (addr, expected) in ipv6_edges {
        assert_eq!(
            resolved_address_is_host_network(IpAddr::V6(addr)),
            expected,
            "unexpected host-network classification for IPv6 {addr}"
        );
    }

    // RecordingStore with freshness_ttl_ms = Some(0): replays only at exact fetched_at_ms.
    let zero_ttl_rule = FetchAllowRule {
        host: String::from("api.example.com"),
        schemes: BTreeSet::from([String::from("https")]),
        methods: BTreeSet::from([String::from("GET")]),
        path_prefixes: vec![String::from("/")],
        max_bytes: 32,
        freshness_ttl_ms: Some(0),
    };
    let mut store = RecordingStore::new();
    let url = "https://api.example.com/status";
    store
        .record(&zero_ttl_rule, "GET", url, 200, b"first", 500)
        .map_err(|err| format!("first record failed: {err}"))?;
    let (rec, body) = store
        .replay(&zero_ttl_rule, "GET", url, 500)
        .ok_or_else(|| String::from("expected exact-timestamp replay with ttl=0"))?;
    assert_eq!(rec.fetched_at_ms, 500);
    assert_eq!(body, b"first");
    assert!(store.replay(&zero_ttl_rule, "GET", url, 501).is_none());

    // Overwriting latest for the same (method, url) keeps both distinct bodies content-addressed.
    store
        .record(&zero_ttl_rule, "GET", url, 201, b"second", 600)
        .map_err(|err| format!("second record failed: {err}"))?;
    assert_eq!(store.body_count(), 2);
    let (latest_rec, latest_body) = store
        .replay(&zero_ttl_rule, "GET", url, 600)
        .ok_or_else(|| String::from("expected overwritten latest replay at 600ms"))?;
    assert_eq!(latest_rec.status, 201);
    assert_eq!(latest_body, b"second");

    Ok(())
}
