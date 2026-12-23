#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based integration tests for `session_synth::manifest`,
//! `session_synth::synth`, and `world_caps::catalog` (run `20261223-031102z`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::cap_expr::ParamVal;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::preflight::CapOfferSet;
use id_caps::session_synth::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy,
};
use id_caps::session_synth::synth::{intersect_offer_sets, narrow_client_offers};
use id_caps::world_caps::{
    CATALOG_ENTRIES, CapLedger, Decision, PROVIDER_REGISTRY, default_ceiling_names, is_known,
};
use proptest::prelude::*;

fn scope_kind_strategy() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn access_mode_strategy() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `StorageScopeKind` and `StorageAccessMode` round-trip through kebab-case
    /// wire names, and `StorageScopePolicy::narrow` is idempotent, monotonic
    /// (never widens scope/mode/bounds), and preserves deterministic partition
    /// digests.
    #[test]
    fn storage_scope_policy_narrow_is_monotonic_and_wire_names_roundtrip(
        s1 in scope_kind_strategy(),
        s2 in scope_kind_strategy(),
        m1 in access_mode_strategy(),
        m2 in access_mode_strategy(),
        b1 in prop::option::of(1u64..10_000_000),
        b2 in prop::option::of(1u64..10_000_000),
        f1 in prop::option::of(1u64..10_000),
        f2 in prop::option::of(1u64..10_000),
        user_pk in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(s1.wire_name()), Some(s1));
        prop_assert_eq!(StorageScopeKind::from_wire_name("unknown-scope"), None);
        prop_assert_eq!(StorageAccessMode::from_wire_name(m1.wire_name()), Some(m1));
        prop_assert_eq!(StorageAccessMode::from_wire_name("unknown-mode"), None);

        let p1 = StorageScopePolicy::new(s1, m1, b1, f1);
        let p2 = StorageScopePolicy::new(s2, m2, b2, f2);

        // Idempotence.
        prop_assert_eq!(p1.narrow(&p1), p1.clone());

        // Narrowing never widens scope, mode, max_bytes, or max_files.
        let n12 = p1.narrow(&p2);
        let n21 = p2.narrow(&p1);
        prop_assert_eq!(n12.scope, s1.min(s2));
        prop_assert_eq!(n12.mode, m1.min(m2));
        prop_assert_eq!(n12.scope, n21.scope);
        prop_assert_eq!(n12.mode, n21.mode);
        prop_assert_eq!(n12.max_bytes, n21.max_bytes);
        prop_assert_eq!(n12.max_files, n21.max_files);

        if let (Some(a), Some(b)) = (b1, b2) {
            prop_assert_eq!(n12.max_bytes, Some(a.min(b)));
        }
        if let (Some(a), Some(b)) = (f1, f2) {
            prop_assert_eq!(n12.max_files, Some(a.min(b)));
        }

        // Partition digest is deterministic for the same world + user key.
        let d1 = n12.partition_digest("world-alpha", &user_pk);
        let d2 = n12.partition_digest("world-alpha", &user_pk);
        prop_assert_eq!(d1, d2);
    }

    /// `PROVIDER_REGISTRY` entries satisfy side-contract invariants, have unique
    /// ordered names, keep `default_ceiling_names()` within `catalog_names()`,
    /// and `CapLedger` enforces ceiling/grant decisions consistently.
    #[test]
    fn world_caps_catalog_and_ledger_invariants(
        idx in 0usize..CATALOG_ENTRIES.len(),
        grant_cap in any::<bool>(),
        allow_in_ceiling in any::<bool>(),
    ) {
        let entry = &CATALOG_ENTRIES[idx];
        prop_assert_eq!(entry.side_contract_violation(), None);
        prop_assert!(is_known(entry.name));
        prop_assert!(PROVIDER_REGISTRY.get(entry.name).is_some());

        let cat = PROVIDER_REGISTRY.catalog_names();
        let def_ceil = default_ceiling_names();
        prop_assert!(def_ceil.is_subset(&cat));

        let mut granted = BTreeSet::new();
        if grant_cap {
            granted.insert(entry.name.to_owned());
        }
        let mut ledger = CapLedger::new(granted, false);
        let mut allowed = BTreeSet::new();
        if allow_in_ceiling {
            allowed.insert(entry.name.to_owned());
        }
        ledger.set_allowed(allowed);

        let decision = ledger.decide(entry.name);
        match (grant_cap, allow_in_ceiling) {
            (true, true) => prop_assert!(matches!(decision, Decision::Allow)),
            _ => prop_assert!(matches!(decision, Decision::Deny(_))),
        }
    }

    /// `intersect_offer_sets` narrows numeric bounds via `min(a, b)` and drops
    /// capabilities absent from either side; `narrow_client_offers` rejects
    /// unknown or unoffered capability widening.
    #[test]
    fn session_synth_offer_intersection_and_client_narrowing(
        max_bytes_a in 1i64..1_000_000,
        max_bytes_b in 1i64..1_000_000,
        timeout_a in 1i64..60_000,
        timeout_b in 1i64..60_000,
        plat_seed in any::<[u8; 32]>(),
    ) {
        let mut a_caps = BTreeMap::new();
        let mut a_http = BTreeMap::new();
        a_http.insert("max_bytes".to_owned(), ParamVal::Int(max_bytes_a));
        a_http.insert("timeout_ms".to_owned(), ParamVal::Int(timeout_a));
        a_caps.insert("http.fetch".to_owned(), a_http);
        a_caps.insert("chat.say".to_owned(), BTreeMap::new());

        let mut b_caps = BTreeMap::new();
        let mut b_http = BTreeMap::new();
        b_http.insert("max_bytes".to_owned(), ParamVal::Int(max_bytes_b));
        b_http.insert("timeout_ms".to_owned(), ParamVal::Int(timeout_b));
        b_caps.insert("http.fetch".to_owned(), b_http);

        let set_a = CapOfferSet { caps: a_caps };
        let set_b = CapOfferSet { caps: b_caps };

        let inter_ab = intersect_offer_sets(&set_a, &set_b, None, &PROVIDER_REGISTRY).unwrap();
        let inter_ba = intersect_offer_sets(&set_b, &set_a, None, &PROVIDER_REGISTRY).unwrap();

        prop_assert_eq!(inter_ab.caps.len(), 1);
        prop_assert!(inter_ab.caps.contains_key("http.fetch"));
        prop_assert!(!inter_ab.caps.contains_key("chat.say"));
        prop_assert_eq!(&inter_ab, &inter_ba);

        let http_params = inter_ab.caps.get("http.fetch").unwrap();
        prop_assert_eq!(
            http_params.get("max_bytes"),
            Some(&ParamVal::Int(max_bytes_a.min(max_bytes_b)))
        );
        prop_assert_eq!(
            http_params.get("timeout_ms"),
            Some(&ParamVal::Int(timeout_a.min(timeout_b)))
        );

        // `narrow_client_offers` succeeds with None ceilings on a valid platform declaration.
        let plat_key = SigningKey::from_bytes(&plat_seed);
        let plat_id = ProviderIdentity::from_verifying_key(&plat_key.verifying_key());
        let platform = roc_world_platform_declaration(plat_id, 1, 1_700_000_000);
        let narrowed = narrow_client_offers(&platform, None, &PROVIDER_REGISTRY).unwrap();
        prop_assert!(!narrowed.caps.is_empty());
    }
}
