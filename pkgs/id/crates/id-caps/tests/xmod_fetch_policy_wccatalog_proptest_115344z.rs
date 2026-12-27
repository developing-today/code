//! Cross-module property-based tests for `fetch_policy` and `world_caps::catalog`
//! (#4403, #25105).
//!
//! Covers:
//! - `FetchPolicy::admit` scheme/method/path-prefix allowlisting and private-address refusal
//! - `strip_credential_headers` case-insensitive removal of every `CREDENTIAL_HEADERS` entry
//! - `RedirectChain` hop ceiling (`MAX_REDIRECT_HOPS`) and HTTPS->HTTP downgrade refusal
//! - `RecordingStore` size-cap enforcement, content-addressed deduplication, and TTL replay
//! - `world_caps::catalog` invariants (`CATALOG`, `PRODUCTION_CATALOG_ENTRIES`, `CATALOG_ENTRIES`,
//!   and `PROVIDER_REGISTRY` agreement)
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};

use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RecordingStore, RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};
use id_caps::world_caps::{
    CATALOG, CATALOG_ENTRIES, CLIENT_CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES,
    PROVIDER_REGISTRY, is_known,
};
use proptest::prelude::*;

fn sample_rule(max_bytes: u64, ttl_ms: Option<u64>) -> FetchAllowRule {
    FetchAllowRule {
        host: "api.example.org".to_owned(),
        schemes: BTreeSet::from(["https".to_owned()]),
        methods: BTreeSet::from(["GET".to_owned()]),
        path_prefixes: vec!["/v1/".to_owned()],
        max_bytes,
        freshness_ttl_ms: ttl_ms,
    }
}

#[test]
fn world_caps_catalog_entries_match_registry_and_have_unique_names() {
    assert!(!CATALOG.is_empty());
    assert_eq!(CATALOG.len(), PRODUCTION_CATALOG_ENTRIES.len());
    assert!(
        CATALOG_ENTRIES.len() >= PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len()
    );

    let mut seen = BTreeSet::new();
    for entry in CATALOG_ENTRIES {
        assert!(
            seen.insert(entry.name),
            "duplicate catalog provider name: {}",
            entry.name
        );
        assert!(is_known(entry.name));
        let looked_up = PROVIDER_REGISTRY.get(entry.name);
        assert!(looked_up.is_some());
        assert_eq!(looked_up.unwrap().name, entry.name);
    }

    for &legacy_name in CATALOG {
        assert!(seen.contains(legacy_name));
    }
}

proptest! {
    #[test]
    fn prop_fetch_policy_admit_and_private_address_refusal(
        suffix in "[a-z0-9_-]{1,12}",
        loopback_last in 1u8..=254u8,
    ) {
        let policy = FetchPolicy::new(vec![sample_rule(4096, Some(10_000))]).unwrap();
        let allowed_url = format!("https://api.example.org/v1/{suffix}");
        let rule = policy.admit("GET", &allowed_url).unwrap();
        prop_assert_eq!(rule.host.as_str(), "api.example.org");

        // Wrong path prefix is refused.
        let wrong_path = format!("https://api.example.org/v2/{suffix}");
        prop_assert!(matches!(
            policy.admit("GET", &wrong_path),
            Err(FetchRefusal::NotAllowed { .. })
        ), "expected NotAllowed for the wrong path");

        // Wrong method is refused.
        prop_assert!(matches!(
            policy.admit("POST", &allowed_url),
            Err(FetchRefusal::NotAllowed { .. })
        ), "expected NotAllowed for POST");

        // Loopback IPv4 is always classified as host network.
        let loopback = IpAddr::V4(Ipv4Addr::new(127, 0, 0, loopback_last));
        prop_assert!(resolved_address_is_host_network(loopback));
    }

    #[test]
    fn prop_strip_credential_headers_removes_all_sensitive_headers(
        safe_val in "[a-z0-9]{1,16}",
        secret_val in "[a-z0-9]{1,16}",
    ) {
        let mut headers = vec![
            ("X-Custom-Safe".to_owned(), safe_val.clone()),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        for &cred in CREDENTIAL_HEADERS {
            headers.push((cred.to_ascii_uppercase(), secret_val.clone()));
        }

        let stripped = strip_credential_headers(&mut headers);
        prop_assert_eq!(stripped.len(), CREDENTIAL_HEADERS.len());
        prop_assert_eq!(headers.len(), 2);
        prop_assert_eq!(headers[0].0.as_str(), "X-Custom-Safe");
        prop_assert_eq!(headers[0].1.as_str(), safe_val.as_str());
    }

    #[test]
    fn prop_redirect_chain_enforces_hop_limit_and_no_downgrade(
        hops_attempted in 1usize..=8usize,
    ) {
        let policy = FetchPolicy::new(vec![sample_rule(1024, None)]).unwrap();
        let mut chain = RedirectChain::start(&policy, "GET", "https://api.example.org/v1/start")
            .unwrap();
        prop_assert_eq!(chain.hops(), 0);

        // HTTPS -> HTTP downgrade is always refused.
        let downgrade = chain.follow(&policy, "http://api.example.org/v1/plain");
        prop_assert!(matches!(downgrade, Err(FetchRefusal::Downgrade(_))));
        prop_assert_eq!(chain.hops(), 0);

        // Following valid HTTPS redirects succeeds up to MAX_REDIRECT_HOPS, then TooManyRedirects.
        for step in 1..=hops_attempted {
            let next = format!("/v1/hop-{step}");
            let res = chain.follow(&policy, &next);
            if step <= MAX_REDIRECT_HOPS {
                prop_assert!(res.is_ok());
                prop_assert_eq!(chain.hops(), step);
                prop_assert!(chain.current().ends_with(&next));
            } else {
                prop_assert_eq!(res, Err(FetchRefusal::TooManyRedirects));
                prop_assert_eq!(chain.hops(), MAX_REDIRECT_HOPS);
            }
        }
    }

    #[test]
    fn prop_recording_store_size_dedup_and_ttl_replay(
        max_bytes in 8u64..=64u64,
        ttl_ms in 1u64..=5_000u64,
        fetched_at in 1_000u64..=100_000u64,
        elapsed in 0u64..=10_000u64,
        body in prop::collection::vec(any::<u8>(), 0..=80),
    ) {
        let rule = sample_rule(max_bytes, Some(ttl_ms));
        let body_len = u64::try_from(body.len()).unwrap_or(u64::MAX);
        let size_check = check_response_size(&rule, body_len);

        let mut store = RecordingStore::new();
        let url1 = "https://api.example.org/v1/a";
        let url2 = "https://api.example.org/v1/b";

        let rec_res = store.record(&rule, "GET", url1, 200, &body, fetched_at);
        if body_len > max_bytes {
            prop_assert_eq!(
                size_check,
                Err(FetchRefusal::TooLarge {
                    bytes: body_len,
                    max_bytes,
                })
            );
            prop_assert_eq!(
                rec_res,
                Err(FetchRefusal::TooLarge {
                    bytes: body_len,
                    max_bytes,
                })
            );
            prop_assert_eq!(store.body_count(), 0);
        } else {
            prop_assert!(size_check.is_ok());
            let rec1 = rec_res.unwrap();
            prop_assert_eq!(rec1.body_len, body_len);
            prop_assert_eq!(store.body_count(), 1);

            // Recording identical body under another URL deduplicates storage.
            let rec2 = store.record(&rule, "GET", url2, 200, &body, fetched_at).unwrap();
            prop_assert_eq!(&rec1.body_digest, &rec2.body_digest);
            prop_assert_eq!(store.body_count(), 1);

            // Replay succeeds iff fetched_at <= now_ms and now_ms - fetched_at <= ttl_ms.
            let now_ms = fetched_at.saturating_add(elapsed);
            let replayed = store.replay(&rule, "GET", url1, now_ms);
            if elapsed <= ttl_ms {
                let (rep, bytes) = replayed.unwrap();
                prop_assert_eq!(rep.body_digest.as_str(), rec1.body_digest.as_str());
                prop_assert_eq!(bytes, body.as_slice());
            } else {
                prop_assert!(replayed.is_none());
            }

            // Clock before fetched_at never replays.
            prop_assert!(store.replay(&rule, "GET", url1, fetched_at - 1).is_none());
        }
    }
}
