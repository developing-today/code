//! Cross-module property-based tests for `fetch_policy` and `cap_class`
//! (batch 20261227-044856z, Refs #4403, Refs #25105).

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};

use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
    UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class, resolve_cap_class,
};
use id_caps::fetch_policy::{
    FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS, RecordingStore, RedirectChain,
    check_response_size, resolved_address_is_host_network, strip_credential_headers,
};
use proptest::prelude::*;

fn https_rule(host: &str, max_bytes: u64, ttl_ms: Option<u64>) -> FetchAllowRule {
    FetchAllowRule {
        host: host.to_owned(),
        schemes: BTreeSet::from(["https".to_owned()]),
        methods: BTreeSet::from(["GET".to_owned()]),
        path_prefixes: vec!["/api/".to_owned()],
        max_bytes,
        freshness_ttl_ms: ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `FetchPolicy` admits allowed HTTPS paths, rejects HTTPS->HTTP downgrades
    /// and redirects beyond `MAX_REDIRECT_HOPS`, and enforces `max_bytes` and
    /// `freshness_ttl_ms` deterministically in `RecordingStore`.
    #[test]
    fn fetch_policy_redirect_and_recording_replay_invariants(
        max_bytes in 16u64..128,
        ttl_ms in 10u64..5_000,
        age_ms in 0u64..8_000,
        body in proptest::collection::vec(any::<u8>(), 1..160),
        slug in "[a-z][a-z0-9]{1,8}",
    ) {
        let host = format!("{slug}.example.com");
        let rule = https_rule(&host, max_bytes, Some(ttl_ms));
        let Ok(policy) = FetchPolicy::new(vec![rule.clone()]) else {
            return Err(TestCaseError::fail("FetchPolicy::new rejected valid rule"));
        };
        let start_url = format!("https://{host}/api/v1");
        prop_assert!(policy.admit("GET", &start_url).is_ok());
        prop_assert!(matches!(
            policy.admit("POST", &start_url),
            Err(FetchRefusal::NotAllowed { .. })
        ), "expected NotAllowed");

        // Redirect chain enforces downgrade refusal and MAX_REDIRECT_HOPS.
        let Ok(mut chain) = RedirectChain::start(&policy, "GET", &start_url) else {
            return Err(TestCaseError::fail("RedirectChain::start failed"));
        };
        let downgrade = format!("http://{host}/api/v2");
        prop_assert!(matches!(
            chain.follow(&policy, &downgrade),
            Err(FetchRefusal::Downgrade(_))
        ));
        for hop in 1..=MAX_REDIRECT_HOPS {
            let next = format!("https://{host}/api/hop-{hop}");
            prop_assert!(chain.follow(&policy, &next).is_ok());
            prop_assert_eq!(chain.hops(), hop);
        }
        prop_assert_eq!(
            chain.follow(&policy, &format!("https://{host}/api/overflow")),
            Err(FetchRefusal::TooManyRedirects)
        );

        // RecordingStore enforces max_bytes and TTL window.
        let mut store = RecordingStore::new();
        let t0 = 1_000_000u64;
        let len = body.len() as u64;
        let size_check = check_response_size(&rule, len);
        let rec_res = store.record(&rule, "GET", &start_url, 200, &body, t0);
        prop_assert_eq!(size_check.is_ok(), rec_res.is_ok());
        if len <= max_bytes {
            let Ok(rec) = rec_res else {
                return Err(TestCaseError::fail("in-limit record failed"));
            };
            prop_assert_eq!(rec.body_len, len);
            prop_assert_eq!(store.body_count(), 1);
            let now = t0.saturating_add(age_ms);
            let replayed = store.replay(&rule, "GET", &start_url, now);
            if age_ms <= ttl_ms {
                let Some((r, bytes)) = replayed else {
                    return Err(TestCaseError::fail("fresh recording was not replayed"));
                };
                prop_assert_eq!(r.body_digest.as_str(), rec.body_digest.as_str());
                prop_assert_eq!(bytes, body.as_slice());
            } else {
                prop_assert!(replayed.is_none());
            }
        } else {
            prop_assert!(matches!(rec_res, Err(FetchRefusal::TooLarge { .. })), "expected TooLarge");
        }
    }

    /// Loopback and RFC1918 IPv4 addresses are always classified as host-network
    /// addresses, and `strip_credential_headers` removes credential headers
    /// case-insensitively while preserving benign headers.
    #[test]
    fn host_network_guard_and_credential_header_stripping(
        b in any::<u8>(),
        c in any::<u8>(),
        d in any::<u8>(),
        custom_val in "[a-zA-Z0-9_-]{1,20}",
    ) {
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(127, b, c, d))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(10, b, c, d))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(192, 168, c, d))));
        prop_assert!(!resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))));

        let mut headers = vec![
            ("Authorization".to_owned(), "Bearer secret".to_owned()),
            ("cookie".to_owned(), "sid=123".to_owned()),
            ("X-Custom".to_owned(), custom_val.clone()),
        ];
        let stripped = strip_credential_headers(&mut headers);
        prop_assert_eq!(stripped.len(), 2);
        prop_assert_eq!(headers, vec![("X-Custom".to_owned(), custom_val)]);
    }

    /// Every entry in `CAP_CLASSES` resolves identically via `cap_class` and
    /// `resolve_cap_class`, `CLASS_NET_OUT` is known and disclosing, `CLASS_NONE`
    /// is non-disclosing, and unrecognized IDs fall back fail-closed to `UNKNOWN_CAP_CLASS`.
    #[test]
    fn cap_class_table_and_unknown_fallback_invariants(
        suffix in "[a-z0-9]{1,16}",
    ) {
        prop_assert!(CAP_CLASS_TABLE_VERSION >= 3);
        let net_out = resolve_cap_class(CLASS_NET_OUT);
        prop_assert_eq!(net_out.id, CLASS_NET_OUT);
        prop_assert!(net_out.disclosing());
        prop_assert!(!net_out.is_none());
        prop_assert!(!net_out.is_unknown());

        let none_cls = resolve_cap_class(CLASS_NONE);
        prop_assert!(none_cls.is_none());
        prop_assert!(!none_cls.disclosing());

        for entry in CAP_CLASSES {
            prop_assert!(is_known_cap_class(entry.id));
            prop_assert_eq!(cap_class(entry.id), Some(entry));
            prop_assert_eq!(resolve_cap_class(entry.id), entry);
        }

        let bogus = format!("x.unregistered.{suffix}");
        prop_assert!(!is_known_cap_class(&bogus));
        prop_assert_eq!(cap_class(&bogus), None);
        let resolved = resolve_cap_class(&bogus);
        prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
        prop_assert_eq!(resolved.id, CLASS_UNKNOWN);
        prop_assert!(resolved.is_unknown());
        prop_assert!(resolved.disclosing());
    }
}
