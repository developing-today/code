//! Cross-module property-based tests coupling `used_caps` and `fetch_policy`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T23:58:27Z
//! - Timestamp (America/Chicago): 2026-12-25T17:58:27-06:00
//! - Seed: `Gemini|2026-12-25T23:58:27Z|2026-12-25T17:58:27-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, check_response_size,
    resolved_address_is_host_network, strip_credential_headers,
};
use id_caps::used_caps::UsedCaps;
use proptest::prelude::*;

fn arb_cap_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("time.now".to_owned()),
        Just("http.fetch".to_owned()),
        Just("chat.say".to_owned()),
        Just("client.notify".to_owned()),
        Just("fs.sandbox.read".to_owned()),
    ]
}

proptest! {
    /// `UsedCaps::new` refuses `certified = true` (analyzer-sealed invariant),
    /// round-trips uncertified records through `to_record_string`/`parse_record`,
    /// and partitions `used` cleanly into pure vs impure sets.
    #[test]
    fn used_caps_sealed_certification_and_record_roundtrip(
        used in prop::collection::btree_set(arb_cap_name(), 0..=5),
        declared in prop::collection::btree_set(arb_cap_name(), 0..=5),
        subject in "[a-z][a-z0-9._-]{1,16}",
        partial in any::<bool>(),
    ) {
        let entry_points = BTreeSet::from(["main".to_owned()]);
        // Public constructor must never mint a certified record.
        let sealed = UsedCaps::new(
            used.clone(),
            true,
            entry_points.clone(),
            partial,
            BTreeSet::new(),
        );
        prop_assert!(sealed.is_err());

        let record = UsedCaps::new(
            used.clone(),
            false,
            entry_points,
            partial,
            BTreeSet::new(),
        );
        prop_assert!(record.is_ok());
        if let Ok(uc) = record {
            prop_assert!(!uc.certified());
            prop_assert!(!uc.is_certified_pure());
            prop_assert_eq!(uc.used(), &used);
            prop_assert_eq!(uc.partial(), partial);

            let serialized = uc.to_record_string(&subject);
            let parsed = UsedCaps::parse_record(&serialized);
            prop_assert_eq!(parsed.ok(), Some((subject, uc.clone())));

            let part = uc.partition_by_purity();
            prop_assert!(part.used_pure.is_disjoint(&part.used_impure));
            prop_assert_eq!(part.used_pure.len() + part.used_impure.len(), used.len());

            let pairing = uc.pair_with_declared(&declared);
            prop_assert!(pairing.under_declared.is_subset(&used));
            prop_assert!(pairing.under_declared.is_disjoint(&declared));
        }
    }

    /// `FetchPolicy` enforces allowlisted host/scheme/method/prefix matching,
    /// `check_response_size` enforces `bytes <= max_bytes`, loopback/private
    /// addresses are classified as host network, and `strip_credential_headers`
    /// removes every credential header case-insensitively.
    #[test]
    fn fetch_policy_allowlist_size_and_credential_stripping(
        max_bytes in 1u64..=1_048_576u64,
        delta in 1u64..=1_024u64,
        loopback_octet in 1u8..=254u8,
        safe_val in "[a-z0-9]{1,12}",
    ) {
        let rule = FetchAllowRule {
            host: "api.example.com".to_owned(),
            schemes: BTreeSet::from(["https".to_owned()]),
            methods: BTreeSet::from(["GET".to_owned()]),
            path_prefixes: vec!["/v1/".to_owned()],
            max_bytes,
            freshness_ttl_ms: None,
        };
        let policy = FetchPolicy::new(vec![rule.clone()]);
        prop_assert!(policy.is_ok());
        if let Ok(pol) = policy {
            prop_assert!(pol.admit("GET", "https://api.example.com/v1/items").is_ok());
            prop_assert!(pol.admit("POST", "https://api.example.com/v1/items").is_err());
            prop_assert!(pol.admit("GET", "http://api.example.com/v1/items").is_err());
            prop_assert!(pol.admit("GET", "https://api.example.com/v2/items").is_err());
            prop_assert!(pol.admit("GET", "https://other.example.com/v1/items").is_err());
        }

        prop_assert!(check_response_size(&rule, max_bytes).is_ok());
        prop_assert!(check_response_size(&rule, max_bytes.saturating_add(delta)).is_err());

        prop_assert!(resolved_address_is_host_network(IpAddr::V4(Ipv4Addr::new(
            127, 0, 0, loopback_octet,
        ))));
        prop_assert!(resolved_address_is_host_network(IpAddr::V6(Ipv6Addr::LOCALHOST)));

        let mut headers: Vec<(String, String)> = CREDENTIAL_HEADERS
            .iter()
            .map(|h| (h.to_ascii_uppercase(), "secret".to_owned()))
            .collect();
        headers.push(("X-Custom-Safe".to_owned(), safe_val));

        let stripped = strip_credential_headers(&mut headers);
        prop_assert_eq!(stripped.len(), CREDENTIAL_HEADERS.len());
        prop_assert_eq!(headers.len(), 1);
        prop_assert_eq!(headers[0].0.as_str(), "X-Custom-Safe");
    }
}
