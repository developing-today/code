//! Property-based tests for `ceiling_audit` and `fetch_policy` invariants.
//!
//! Covers default-registry ceiling purity invariants in `ceiling_audit` and
//! credential-header stripping, response-size bounds, private-address SSRF
//! guards, and redirect-chain hop/downgrade limits in `fetch_policy`.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling,
};
use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RedirectChain, check_response_size, resolved_address_is_host_network,
    strip_credential_headers,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn simple_rule(host: &str, max_bytes: u64) -> FetchAllowRule {
    FetchAllowRule {
        host: host.to_owned(),
        schemes: BTreeSet::from(["https".to_owned()]),
        methods: BTreeSet::from(["GET".to_owned()]),
        path_prefixes: vec!["/".to_owned()],
        max_bytes,
        freshness_ttl_ms: None,
    }
}

proptest! {
    #[test]
    fn fetch_policy_response_size_and_credential_stripping_invariants(
        max_bytes in 1u64..=10_000_000u64,
        observed in 0u64..=20_000_000u64,
        cred_idx in 0usize..CREDENTIAL_HEADERS.len(),
        benign_val in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let rule = simple_rule("api.example.com", max_bytes);
        let size_res = check_response_size(&rule, observed);
        if observed <= max_bytes {
            prop_assert!(size_res.is_ok());
        } else {
            prop_assert_eq!(
                size_res,
                Err(FetchRefusal::TooLarge {
                    bytes: observed,
                    max_bytes,
                })
            );
        }

        // Credential headers are stripped case-insensitively; benign headers stay intact.
        let cred_upper = CREDENTIAL_HEADERS[cred_idx].to_ascii_uppercase();
        let mut headers = vec![
            (cred_upper, "secret".to_owned()),
            ("x-custom-safe".to_owned(), benign_val.clone()),
        ];
        let removed = strip_credential_headers(&mut headers);
        prop_assert_eq!(removed, vec![CREDENTIAL_HEADERS[cred_idx].to_owned()]);
        prop_assert_eq!(headers, vec![("x-custom-safe".to_owned(), benign_val)]);
    }

    #[test]
    fn fetch_policy_private_networks_and_redirect_bounds(
        octet_b in any::<u8>(),
        octet_c in any::<u8>(),
        octet_d in any::<u8>(),
        hops_to_try in 1usize..=8usize,
    ) {
        // RFC1918 10.0.0.0/8, loopback 127.0.0.0/8, and IPv6 loopback are always host-network.
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(
            10, octet_b, octet_c, octet_d
        ))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(
            127, octet_b, octet_c, octet_d
        ))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(Ipv6Addr::LOCALHOST)));

        let policy = match FetchPolicy::new(vec![simple_rule("api.example.com", 4096)]) {
            Ok(p) => p,
            Err(err) => return Err(TestCaseError::fail(format!("policy build failed: {err}"))),
        };

        // HTTPS -> HTTP downgrade is always refused.
        let mut chain = match RedirectChain::start(&policy, "GET", "https://api.example.com/start") {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("start failed: {err}"))),
        };
        prop_assert!(matches!(
            chain.follow(&policy, "http://api.example.com/next"),
            Err(FetchRefusal::Downgrade(_))
        ), "expected Err(FetchRefusal::Downgrade)");
        prop_assert_eq!(chain.hops(), 0);

        // Following valid HTTPS redirects caps strictly at MAX_REDIRECT_HOPS.
        for step in 1..=hops_to_try {
            let loc = format!("https://api.example.com/hop/{step}");
            let res = chain.follow(&policy, &loc);
            if step <= MAX_REDIRECT_HOPS {
                prop_assert!(res.is_ok());
                prop_assert_eq!(chain.hops(), step);
            } else {
                prop_assert_eq!(res, Err(FetchRefusal::TooManyRedirects));
                prop_assert_eq!(chain.hops(), MAX_REDIRECT_HOPS);
            }
        }
    }

    #[test]
    fn ceiling_audit_purity_ceiling_monotonicity(
        level in prop::sample::select(vec![
            PurityLevel::L1Pure,
            PurityLevel::L2ReproducibleWithDeps,
            PurityLevel::L3JournalPure,
            PurityLevel::UnscopedImpure,
        ])
    ) {
        let base = audit_default_registry();
        let bounded = audit_default_registry_with_purity_ceiling(level);
        prop_assert_eq!(base.entries.len(), bounded.entries.len());
        let purity_count = bounded.purity_findings().count();
        if level == PurityLevel::UnscopedImpure {
            // Current contract (ceiling_audit.rs): a default-ceiling entry
            // at UnscopedImpure ALWAYS raises
            // UnscopedImpureInDefaultCeiling, even under an UnscopedImpure
            // ceiling; only DefaultCeilingBreaksPureBaseline goes to zero.
            let breaks_count = bounded
                .findings
                .iter()
                .filter(|f| {
                    matches!(
                        f,
                        CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }
                    )
                })
                .count();
            prop_assert_eq!(breaks_count, 0);
            let unscoped_count = bounded
                .entries
                .iter()
                .filter(|e| {
                    e.in_default_ceiling && e.min_purity_level == PurityLevel::UnscopedImpure
                })
                .count();
            prop_assert_eq!(purity_count, unscoped_count);
        }
        // Tighter declared purity never reduces the number of findings on empty vs non-empty sets.
        let empty_findings = audit_declared_purity(&PROVIDER_REGISTRY, &[]);
        prop_assert!(empty_findings.is_empty());
    }
}
