//! Property-based tests for `http_request`, `agent_majority`, and `world_powers`.
//!
//! Producer batch telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run (UTC): 2026-12-24T21:49:36Z
//! - Run (America/Chicago): 2026-12-24T15:49:36-06:00
//! - Seed: Gemini|2026-12-24T21:49:36Z|2026-12-24T15:49:36-06:00
//! - Slice: http_request × agent_majority × world_powers

use std::collections::BTreeMap;

use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, ProfileStore, ReviewProminence, VISITOR_ROLE, VisitorError,
    WorldProfile, starter_visitor_role,
};
use id_caps::http_request::{
    HostHeaderBinding, HttpMethod, SAFE_REQUEST_HEADERS, SAFE_RESPONSE_HEADERS,
    filter_response_headers, validate_host_header_bindings, validate_http_request,
};
use id_caps::role_config::RoleRegistry;
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_http_method() -> impl Strategy<Value = HttpMethod> {
    prop_oneof![
        Just(HttpMethod::Get),
        Just(HttpMethod::Post),
        Just(HttpMethod::Put),
        Just(HttpMethod::Patch),
        Just(HttpMethod::Delete),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn http_method_parse_case_insensitive_and_body_rules(
        method in arb_http_method(),
        lowercase in any::<bool>(),
        body_text in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let raw = if lowercase {
            method.as_str().to_ascii_lowercase()
        } else {
            method.as_str().to_owned()
        };
        let Ok(parsed) = HttpMethod::parse(&raw) else {
            return Err(TestCaseError::fail("known HTTP method must parse"));
        };
        prop_assert_eq!(parsed, method);
        prop_assert_eq!(parsed.allows_body(), method != HttpMethod::Get);
        prop_assert_eq!(parsed.idempotent(), !matches!(method, HttpMethod::Post | HttpMethod::Patch));

        // validate_http_request rejects GET with body and accepts non-GET with body.
        let args = serde_json::json!({
            "url": "https://example.com/api/v1/items",
            "method": raw,
            "body": body_text,
        });
        let res = validate_http_request(&args);
        if method == HttpMethod::Get {
            prop_assert!(res.is_err());
        } else {
            let Ok(req) = res else {
                return Err(TestCaseError::fail("non-GET request with body must validate"));
            };
            prop_assert_eq!(req.method, method);
            prop_assert_eq!(req.host, "example.com");
            prop_assert_eq!(req.body, body_text.into_bytes());
        }
    }

    #[test]
    fn http_request_rejects_disallowed_headers_and_filters_responses(
        bad_header in "x-secret-[a-z]{3,10}",
        val in "[a-zA-Z0-9._-]{1,24}",
        safe_idx in 0usize..64usize,
    ) {
        // Arbitrary custom headers outside SAFE_REQUEST_HEADERS are refused.
        let args = serde_json::json!({
            "url": "https://example.com/resource",
            "headers": {
                bad_header.clone(): val.clone(),
            }
        });
        prop_assert!(validate_http_request(&args).is_err());

        // Safe request headers pass validation and are lowercased.
        let safe_req = SAFE_REQUEST_HEADERS[safe_idx % SAFE_REQUEST_HEADERS.len()];
        let ok_args = serde_json::json!({
            "url": "https://example.com/resource",
            "headers": {
                safe_req.to_ascii_uppercase(): val.clone(),
            }
        });
        let Ok(req) = validate_http_request(&ok_args) else {
            return Err(TestCaseError::fail("safe request header must pass"));
        };
        prop_assert_eq!(req.headers, vec![(safe_req.to_owned(), val.clone())]);

        // Response header filter keeps only SAFE_RESPONSE_HEADERS and drops unknown headers.
        let safe_resp = SAFE_RESPONSE_HEADERS[safe_idx % SAFE_RESPONSE_HEADERS.len()];
        let raw_headers = vec![
            (safe_resp.to_ascii_uppercase(), val.clone()),
            (bad_header, "leaked".to_owned()),
        ];
        let filtered = filter_response_headers(raw_headers.iter().map(|(k, v)| (k.as_str(), v.as_bytes())));
        prop_assert_eq!(filtered.len(), 1);
        prop_assert_eq!(filtered.get(safe_resp).map(String::as_str), Some(val.as_str()));

        // Duplicate host header bindings on the same entry+header are rejected.
        let dup = vec![
            HostHeaderBinding {
                entry: "example.com".to_owned(),
                header: "Authorization".to_owned(),
                secret: "api_key_a".to_owned(),
            },
            HostHeaderBinding {
                entry: "example.com".to_owned(),
                header: "authorization".to_owned(),
                secret: "api_key_b".to_owned(),
            },
        ];
        prop_assert!(validate_host_header_bindings(&dup).is_err());
    }

    #[test]
    fn agent_majority_profile_store_enforces_owner_and_cadence(
        other_actor in "non_owner_[a-z0-9]{2,8}",
        cadence in 1u64..=86_400u64,
        t0 in 1_000u64..=50_000u64,
    ) {
        let mut reg = RoleRegistry::new("world-maj");
        let visitor_role = starter_visitor_role();
        prop_assert_eq!(visitor_role.name.as_str(), VISITOR_ROLE);
        let _ = reg.upsert(visitor_role, "owner-1", t0);

        let mut store = ProfileStore::new("world-maj", "owner-1");
        prop_assert_eq!(store.version(), 0);
        prop_assert!(!store.profile().agent_majority);

        // Non-owner cannot change profile, and refusal is audited.
        let mut prof = WorldProfile::agent_majority();
        prof.visitor_defaults.summary_cadence_secs = cadence;
        let denied = store.set(&reg, &other_actor, prof.clone(), t0 + 1);
        prop_assert_eq!(denied, Err(VisitorError::NotOwner));
        prop_assert_eq!(store.events().len(), 1);

        // Zero summary cadence is rejected even for owner.
        let mut zero_cadence = prof.clone();
        zero_cadence.visitor_defaults.summary_cadence_secs = 0;
        prop_assert_eq!(
            store.set(&reg, "owner-1", zero_cadence, t0 + 2),
            Err(VisitorError::BadProfile)
        );

        // Valid owner update bumps version and persists profile.
        let Ok(ver) = store.set(&reg, "owner-1", prof, t0 + 3) else {
            return Err(TestCaseError::fail("valid owner profile set must succeed"));
        };
        prop_assert_eq!(ver, 1);
        prop_assert!(store.profile().agent_majority);
        prop_assert_eq!(store.profile().visitor_defaults.review_prominence, ReviewProminence::Prominent);
        prop_assert!(DEFAULT_SUMMARY_CADENCE_SECS > 0);
        let _ = store.to_json();
    }

    #[test]
    fn world_powers_bitmask_algebra_and_name_roundtrip(
        raw_a in 0u16..=u16::MAX,
        raw_b in 0u16..=u16::MAX,
        tag in "[a-z0-9_-]{1,16}",
    ) {
        let all = WorldPowers::all_recognized();
        let parsed_a = WorldPowers::from_bits(raw_a);
        prop_assert_eq!(parsed_a.is_some(), (raw_a & !all.bits()) == 0);

        let a = WorldPowers::from_bits(raw_a & all.bits()).unwrap_or(WorldPowers::EMPTY);
        let b = WorldPowers::from_bits(raw_b & all.bits()).unwrap_or(WorldPowers::EMPTY);

        // Boolean algebra invariants.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.difference(b).intersect(b).is_empty());
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);
        prop_assert_eq!(a.count(), a.bits().count_ones());

        // Name round-trip.
        let names: Vec<&str> = a.names().collect();
        let Ok(roundtrip) = WorldPowers::from_names(names).ok_or(()) else {
            return Err(TestCaseError::fail("valid power names must round-trip"));
        };
        prop_assert_eq!(roundtrip, a);

        // Tag-change power mapping.
        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }

        // Implied + effective powers are always subsets of all_recognized.
        let implied = WorldPowers::implied_by(WorldScopes::all_recognized());
        let eff = WorldPowers::effective(WorldScopes::all_recognized(), a);
        prop_assert!(eff.contains(implied));
        prop_assert!(eff.contains(a));
        prop_assert!(all.contains(eff));
        let _unused: BTreeMap<String, String> = BTreeMap::new();
    }
}
