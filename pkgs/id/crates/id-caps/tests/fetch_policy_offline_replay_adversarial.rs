//! Offline-replay verification tests for `id_caps::fetch_policy` (`IDEA-0619`, `Refs #22909`).
//!
//! Covers fail-closed offline replay and fetch-policy invariants:
//! - Freshness TTL boundaries (inclusive `age == ttl`, expired `age == ttl + 1`,
//!   zero TTL, `None` non-replayable rules) and negative clock-skew rejection
//! - Content-addressed BLAKE3 body deduplication and `max_bytes` size caps
//! - `(method, url)` replay isolation and latest-recording replacement
//! - SSRF and DNS-rebinding host-network blocking across IPv4, IPv6,
//!   IPv4-mapped IPv6, and reserved local domain suffixes
//! - Per-hop redirect chain admission, `MAX_REDIRECT_HOPS` limit, and
//!   `https` to `http` downgrade refusal
//! - Path-prefix segment boundaries, scheme/method checks, case-insensitive
//!   credential header stripping, and strict manifest TOML parsing

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};

fn rule_with_ttl(host: &str, max_bytes: u64, freshness_ttl_ms: Option<u64>) -> FetchAllowRule {
    FetchAllowRule {
        host: host.to_owned(),
        schemes: BTreeSet::from(["https".to_owned()]),
        methods: BTreeSet::from(["GET".to_owned()]),
        path_prefixes: vec!["/v1/data".to_owned()],
        max_bytes,
        freshness_ttl_ms,
    }
}

#[test]
fn offline_replay_ttl_boundaries_and_negative_clock_skew_fail_closed() {
    let mut store = RecordingStore::new();
    let ttl_rule = rule_with_ttl("api.example.com", 256, Some(60_000));
    let url = "https://api.example.com/v1/data/item";

    let rec = store
        .record(&ttl_rule, "GET", url, 200, b"payload-v1", 10_000)
        .expect("recording within max_bytes must succeed");
    assert_eq!(rec.body_len, 10);
    assert_eq!(rec.body_digest.len(), 64);

    // Negative clock skew (now_ms < fetched_at_ms) must fail closed.
    assert!(store.replay(&ttl_rule, "GET", url, 9_999).is_none());
    assert!(store.replay(&ttl_rule, "GET", url, 0).is_none());

    // Exact fetch timestamp (age == 0) and exact TTL boundary (age == ttl) replay cleanly.
    let (r0, b0) = store
        .replay(&ttl_rule, "GET", url, 10_000)
        .expect("age 0 must replay");
    assert_eq!(r0.body_digest, rec.body_digest);
    assert_eq!(b0, b"payload-v1");

    let (r_edge, b_edge) = store
        .replay(&ttl_rule, "GET", url, 70_000)
        .expect("age == ttl must replay");
    assert_eq!(r_edge.fetched_at_ms, 10_000);
    assert_eq!(b_edge, b"payload-v1");

    // 1 ms past TTL expires and fails closed.
    assert!(store.replay(&ttl_rule, "GET", url, 70_001).is_none());

    // Rule with freshness_ttl_ms = None never replays.
    let no_replay_rule = rule_with_ttl("api.example.com", 256, None);
    assert!(store.replay(&no_replay_rule, "GET", url, 10_000).is_none());

    // Rule with freshness_ttl_ms = Some(0) replays only at exact fetched_at_ms.
    let zero_ttl_rule = rule_with_ttl("api.example.com", 256, Some(0));
    assert!(store.replay(&zero_ttl_rule, "GET", url, 10_000).is_some());
    assert!(store.replay(&zero_ttl_rule, "GET", url, 10_001).is_none());
}

#[test]
fn offline_replay_recording_store_deduplicates_identical_bodies_and_enforces_max_bytes() {
    let mut store = RecordingStore::new();
    let rule = rule_with_ttl("api.example.com", 8, Some(5_000));

    // Exact max_bytes (8 bytes) is admitted; 9 bytes is refused without mutating the store.
    assert!(check_response_size(&rule, 8).is_ok());
    assert_eq!(
        check_response_size(&rule, 9),
        Err(FetchRefusal::TooLarge {
            bytes: 9,
            max_bytes: 8,
        })
    );
    assert_eq!(
        store.record(
            &rule,
            "GET",
            "https://api.example.com/v1/data/big",
            200,
            b"123456789",
            1_000,
        ),
        Err(FetchRefusal::TooLarge {
            bytes: 9,
            max_bytes: 8,
        })
    );
    assert_eq!(store.body_count(), 0);

    // Identical 8-byte body recorded under two URLs shares a single content-addressed entry.
    let r1 = store
        .record(
            &rule,
            "GET",
            "https://api.example.com/v1/data/a",
            200,
            b"12345678",
            1_000,
        )
        .unwrap();
    let r2 = store
        .record(
            &rule,
            "GET",
            "https://api.example.com/v1/data/b",
            200,
            b"12345678",
            2_000,
        )
        .unwrap();
    assert_eq!(r1.body_digest, r2.body_digest);
    assert_eq!(store.body_count(), 1);

    // Distinct body increments body_count.
    let r3 = store
        .record(
            &rule,
            "GET",
            "https://api.example.com/v1/data/c",
            200,
            b"87654321",
            2_500,
        )
        .unwrap();
    assert_ne!(r3.body_digest, r1.body_digest);
    assert_eq!(store.body_count(), 2);
}

#[test]
fn offline_replay_recording_store_isolates_methods_and_urls_and_updates_latest() {
    let mut store = RecordingStore::new();
    let rule = rule_with_ttl("api.example.com", 128, Some(10_000));
    let url = "https://api.example.com/v1/data/feed";

    store
        .record(&rule, "GET", url, 200, b"first", 1_000)
        .unwrap();
    store
        .record(&rule, "POST", url, 201, b"post-body", 1_500)
        .unwrap();

    // Method isolation: GET and POST do not collide.
    let (_, get_body) = store.replay(&rule, "GET", url, 2_000).unwrap();
    let (post_rec, post_body) = store.replay(&rule, "POST", url, 2_000).unwrap();
    assert_eq!(get_body, b"first");
    assert_eq!(post_body, b"post-body");
    assert_eq!(post_rec.status, 201);

    // Newer GET recording replaces latest for (GET, url).
    store
        .record(&rule, "GET", url, 200, b"second", 3_000)
        .unwrap();
    let (latest_rec, latest_body) = store.replay(&rule, "GET", url, 4_000).unwrap();
    assert_eq!(latest_rec.fetched_at_ms, 3_000);
    assert_eq!(latest_body, b"second");
    assert!(store.replay(&rule, "DELETE", url, 4_000).is_none());
}

#[test]
fn offline_replay_ssrf_and_dns_rebinding_checks_block_host_network_addresses() {
    let policy = FetchPolicy::new(vec![rule_with_ttl("api.example.com", 1024, Some(1_000))])
        .expect("valid policy");

    let blocked_urls = [
        "https://localhost/v1/data",
        "https://localhost./v1/data",
        "https://sub.localhost/v1/data",
        "https://printer.local/v1/data",
        "https://metadata.internal/v1/data",
        "https://127.0.0.1/v1/data",
        "https://10.0.0.1/v1/data",
        "https://172.16.0.1/v1/data",
        "https://192.168.1.1/v1/data",
        "https://169.254.169.254/v1/data",
        "https://100.64.0.1/v1/data",
        "https://198.18.0.1/v1/data",
        "https://[::1]/v1/data",
        "https://[fc00::1]/v1/data",
        "https://[fe80::1]/v1/data",
        "https://[::ffff:127.0.0.1]/v1/data",
    ];
    for url in blocked_urls {
        assert!(
            matches!(
                policy.admit("GET", url),
                Err(FetchRefusal::PrivateAddress(_))
            ),
            "expected PrivateAddress refusal for {url}"
        );
    }

    // DNS-rebinding resolved IP checks.
    let blocked_ips = [
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::new(10, 20, 30, 40)),
        IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
        IpAddr::V4(Ipv4Addr::new(100, 127, 255, 254)),
        IpAddr::V4(Ipv4Addr::new(198, 19, 0, 1)),
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(Ipv6Addr::LOCALHOST),
        IpAddr::V6(Ipv6Addr::new(0xfd12, 0x3456, 0, 0, 0, 0, 0, 1)),
        IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)),
        IpAddr::V6(Ipv4Addr::new(169, 254, 169, 254).to_ipv6_mapped()),
    ];
    for ip in blocked_ips {
        assert!(
            resolved_address_is_host_network(ip),
            "expected host-network denial for {ip}"
        );
    }

    // Public global unicast addresses are allowed.
    assert!(!resolved_address_is_host_network(IpAddr::V4(
        Ipv4Addr::new(93, 184, 216, 34)
    )));
    assert!(!resolved_address_is_host_network(IpAddr::V6(
        Ipv6Addr::new(
            0x2606, 0x2800, 0x0220, 0x0001, 0x0248, 0x1893, 0x25c8, 0x1946
        )
    )));
}

#[test]
fn offline_replay_redirect_chain_enforces_hop_limit_downgrade_and_ssrf_per_hop() {
    let policy = FetchPolicy::new(vec![rule_with_ttl("api.example.com", 512, Some(1_000))])
        .expect("valid policy");

    // HTTPS -> HTTP downgrade fails closed and does not advance hop count.
    let mut downgrade_chain =
        RedirectChain::start(&policy, "GET", "https://api.example.com/v1/data/start").unwrap();
    assert!(matches!(
        downgrade_chain.follow(&policy, "http://api.example.com/v1/data/next"),
        Err(FetchRefusal::Downgrade(_))
    ));
    assert_eq!(downgrade_chain.hops(), 0);

    // Redirect to private address or disallowed host fails closed without advancing hops.
    assert!(matches!(
        downgrade_chain.follow(&policy, "https://169.254.169.254/latest/meta-data"),
        Err(FetchRefusal::PrivateAddress(_))
    ));
    assert!(matches!(
        downgrade_chain.follow(&policy, "https://other.example.com/v1/data/x"),
        Err(FetchRefusal::NotAllowed { .. })
    ));
    assert_eq!(downgrade_chain.hops(), 0);

    // Exactly MAX_REDIRECT_HOPS hops succeed; hop MAX_REDIRECT_HOPS + 1 returns TooManyRedirects.
    let mut hop_chain =
        RedirectChain::start(&policy, "GET", "https://api.example.com/v1/data/0").unwrap();
    for step in 1..=MAX_REDIRECT_HOPS {
        let loc = format!("/v1/data/{step}");
        hop_chain.follow(&policy, &loc).unwrap();
        assert_eq!(hop_chain.hops(), step);
    }
    assert_eq!(hop_chain.current(), "https://api.example.com/v1/data/5");
    assert_eq!(
        hop_chain.follow(&policy, "/v1/data/6"),
        Err(FetchRefusal::TooManyRedirects)
    );
}

#[test]
fn offline_replay_path_prefix_segment_boundary_and_method_scheme_enforcement() {
    let policy = FetchPolicy::new(vec![rule_with_ttl("api.example.com", 512, Some(1_000))])
        .expect("valid policy");

    // Exact prefix and child segment are admitted.
    assert!(
        policy
            .admit("GET", "https://api.example.com/v1/data")
            .is_ok()
    );
    assert!(
        policy
            .admit("GET", "https://api.example.com/v1/data/nested/item")
            .is_ok()
    );

    // Sibling prefix sharing string characters without '/' boundary is refused.
    assert!(matches!(
        policy.admit("GET", "https://api.example.com/v1/data2"),
        Err(FetchRefusal::NotAllowed { .. })
    ));
    assert!(matches!(
        policy.admit("GET", "https://api.example.com/v1/data-private"),
        Err(FetchRefusal::NotAllowed { .. })
    ));

    // Disallowed scheme and method are refused.
    assert!(matches!(
        policy.admit("GET", "http://api.example.com/v1/data"),
        Err(FetchRefusal::NotAllowed { .. })
    ));
    assert!(matches!(
        policy.admit("POST", "https://api.example.com/v1/data"),
        Err(FetchRefusal::NotAllowed { .. })
    ));
}

#[test]
fn offline_replay_credential_header_stripping_is_case_insensitive_and_preserves_other_headers() {
    let mut headers = vec![
        ("Accept".to_owned(), "application/json".to_owned()),
        ("Authorization".to_owned(), "redacted".to_owned()),
        ("COOKIE".to_owned(), "redacted".to_owned()),
        ("User-Agent".to_owned(), "id-replay-test".to_owned()),
        ("Proxy-Authorization".to_owned(), "redacted".to_owned()),
        ("X-Api-Key".to_owned(), "redacted".to_owned()),
        ("X-Auth-Token".to_owned(), "redacted".to_owned()),
        ("X-Trace-Id".to_owned(), "trace-42".to_owned()),
    ];

    let removed = strip_credential_headers(&mut headers);
    assert_eq!(removed.len(), CREDENTIAL_HEADERS.len());
    assert_eq!(
        removed,
        vec![
            "authorization",
            "cookie",
            "proxy-authorization",
            "x-api-key",
            "x-auth-token",
        ]
    );
    assert_eq!(
        headers,
        vec![
            ("Accept".to_owned(), "application/json".to_owned()),
            ("User-Agent".to_owned(), "id-replay-test".to_owned()),
            ("X-Trace-Id".to_owned(), "trace-42".to_owned()),
        ]
    );
}

#[test]
fn offline_replay_manifest_toml_rejects_unknown_fields_and_invalid_rules() {
    let unknown_field = r#"
[purity]
[[purity.fetch_allow]]
host = "api.example.com"
max_bytes = 512
unexpected_key = true
"#;
    assert!(matches!(
        FetchPolicy::from_manifest_toml(unknown_field),
        Err(FetchRefusal::Policy(_))
    ));

    let bad_scheme = r#"
[purity]
[[purity.fetch_allow]]
host = "api.example.com"
schemes = ["ftp"]
max_bytes = 512
"#;
    assert!(matches!(
        FetchPolicy::from_manifest_toml(bad_scheme),
        Err(FetchRefusal::Policy(_))
    ));

    let lowercase_method = r#"
[purity]
[[purity.fetch_allow]]
host = "api.example.com"
methods = ["get"]
max_bytes = 512
"#;
    assert!(matches!(
        FetchPolicy::from_manifest_toml(lowercase_method),
        Err(FetchRefusal::Policy(_))
    ));

    let relative_prefix = r#"
[purity]
[[purity.fetch_allow]]
host = "api.example.com"
path_prefixes = ["v1/data"]
max_bytes = 512
"#;
    assert!(matches!(
        FetchPolicy::from_manifest_toml(relative_prefix),
        Err(FetchRefusal::Policy(_))
    ));
}
