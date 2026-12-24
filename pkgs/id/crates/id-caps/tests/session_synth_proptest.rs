#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_caps::session_synth::synth` (`#20785`, `#4403`).
//!
//! Covers strict non-widening parameter intersection lattices (`intersect_offer_sets`)
//! for numeric upper bounds, `http.fetch` host/method intersections, and `fs.sandbox`
//! scope/mode narrowing with `StorageScopePolicy`, plus `narrow_client_offers`
//! anti-widening and disallowed-capability fail-closed invariants.

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapOfferSet, ParamVal};
use id_caps::declaration::ProviderIdentity;
use id_caps::session_synth::{
    SessionSynthError, StorageAccessMode, StorageScopeKind, StorageScopePolicy,
    cli_terminal_platform_declaration, intersect_offer_sets, narrow_client_offers,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn offer_with(cap: &str, params: BTreeMap<String, ParamVal>) -> CapOfferSet {
    let mut caps = BTreeMap::new();
    caps.insert(cap.to_owned(), params);
    CapOfferSet { caps }
}

fn scope_strategy() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn mode_strategy() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn host_subset_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(
        prop_oneof![
            Just("api.example.com".to_owned()),
            Just("API.EXAMPLE.COM".to_owned()),
            Just("cdn.example.org:8443".to_owned()),
            Just("files.example.net".to_owned()),
            Just("metrics.example.io:443".to_owned()),
        ],
        1..=5,
    )
}

fn method_subset_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(
        prop_oneof![
            Just("GET".to_owned()),
            Just("get".to_owned()),
            Just("HEAD".to_owned()),
            Just("POST".to_owned()),
            Just("PUT".to_owned()),
            Just("DELETE".to_owned()),
            Just("PATCH".to_owned()),
            Just("OPTIONS".to_owned()),
        ],
        1..=4,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// Numeric upper bounds on `kv.set` (`max_bytes`, `max_keys`, `max_item_bytes`)
    /// intersect via `min(a, b)`: commutative, idempotent, and never widening.
    #[test]
    fn prop_kv_upper_bounds_intersection_commutative_and_non_widening(
        a_bytes in 0_i64..=10_000_000_i64,
        b_bytes in 0_i64..=10_000_000_i64,
        a_keys in 0_i64..=100_000_i64,
        b_keys in 0_i64..=100_000_i64,
        a_item in 0_i64..=1_000_000_i64,
        b_item in 0_i64..=1_000_000_i64,
    ) {
        let mut pa = BTreeMap::new();
        pa.insert("max_bytes".to_owned(), ParamVal::Int(a_bytes));
        pa.insert("max_keys".to_owned(), ParamVal::Int(a_keys));
        pa.insert("max_item_bytes".to_owned(), ParamVal::Int(a_item));

        let mut pb = BTreeMap::new();
        pb.insert("max_bytes".to_owned(), ParamVal::Int(b_bytes));
        pb.insert("max_keys".to_owned(), ParamVal::Int(b_keys));
        pb.insert("max_item_bytes".to_owned(), ParamVal::Int(b_item));

        let oa = offer_with("kv.set", pa);
        let ob = offer_with("kv.set", pb);

        let ab = intersect_offer_sets(&oa, &ob, None, &PROVIDER_REGISTRY).unwrap();
        let ba = intersect_offer_sets(&ob, &oa, None, &PROVIDER_REGISTRY).unwrap();
        prop_assert_eq!(&ab, &ba);

        let idem = intersect_offer_sets(&ab, &ab, None, &PROVIDER_REGISTRY).unwrap();
        prop_assert_eq!(&ab, &idem);

        let params = ab.caps.get("kv.set").unwrap();
        prop_assert_eq!(params.get("max_bytes"), Some(&ParamVal::Int(a_bytes.min(b_bytes))));
        prop_assert_eq!(params.get("max_keys"), Some(&ParamVal::Int(a_keys.min(b_keys))));
        prop_assert_eq!(params.get("max_item_bytes"), Some(&ParamVal::Int(a_item.min(b_item))));
    }

    /// `http.fetch` host allowlists and HTTP methods intersect canonically,
    /// commutatively, and fail closed when the host or method intersection is empty
    /// or when one side omits `allow`.
    #[test]
    fn prop_http_fetch_intersection_commutative_and_fail_closed(
        hosts_a in host_subset_strategy(),
        hosts_b in host_subset_strategy(),
        methods_a in method_subset_strategy(),
        methods_b in method_subset_strategy(),
        max_redirects_a in 0_i64..=16_i64,
        max_redirects_b in 0_i64..=16_i64,
        timeout_a in 1_i64..=60_000_i64,
        timeout_b in 1_i64..=60_000_i64,
    ) {
        let mut pa = BTreeMap::new();
        pa.insert("allow".to_owned(), ParamVal::StrList(hosts_a));
        pa.insert("methods".to_owned(), ParamVal::StrList(methods_a));
        pa.insert("max_redirects".to_owned(), ParamVal::Int(max_redirects_a));
        pa.insert("timeout_ms".to_owned(), ParamVal::Int(timeout_a));

        let mut pb = BTreeMap::new();
        pb.insert("allow".to_owned(), ParamVal::StrList(hosts_b));
        pb.insert("methods".to_owned(), ParamVal::StrList(methods_b));
        pb.insert("max_redirects".to_owned(), ParamVal::Int(max_redirects_b));
        pb.insert("timeout_ms".to_owned(), ParamVal::Int(timeout_b));

        let oa = offer_with("http.fetch", pa.clone());
        let ob = offer_with("http.fetch", pb);

        let ab = intersect_offer_sets(&oa, &ob, None, &PROVIDER_REGISTRY);
        let ba = intersect_offer_sets(&ob, &oa, None, &PROVIDER_REGISTRY);
        prop_assert_eq!(ab.is_ok(), ba.is_ok());
        if let (Ok(ok_ab), Ok(ok_ba)) = (ab, ba) {
            prop_assert_eq!(&ok_ab, &ok_ba);
            let params = ok_ab.caps.get("http.fetch").unwrap();
            prop_assert_eq!(
                params.get("max_redirects"),
                Some(&ParamVal::Int(max_redirects_a.min(max_redirects_b)))
            );
            prop_assert_eq!(
                params.get("timeout_ms"),
                Some(&ParamVal::Int(timeout_a.min(timeout_b)))
            );
            if let Some(ParamVal::StrList(allow)) = params.get("allow") {
                prop_assert!(!allow.is_empty());
            } else {
                prop_assert!(false, "expected non-empty allow list");
            }
        }

        // Omitting `allow` on one side must fail closed with ParameterIntersection.
        let mut no_allow = pa;
        no_allow.remove("allow");
        let o_no_allow = offer_with("http.fetch", no_allow);
        let omitted = intersect_offer_sets(&oa, &o_no_allow, None, &PROVIDER_REGISTRY);
        prop_assert!(matches!(
            omitted,
            Err(SessionSynthError::ParameterIntersection { ref param, .. }) if param == "allow"
        ), "expected Err");
    }

    /// `fs.sandbox.read` scope (`per-world-user < per-world < per-user`) and mode
    /// (`ro < rw`) meet via lattice minimum and never widen under `StorageScopePolicy`.
    #[test]
    fn prop_fs_sandbox_scope_mode_lattice_meet_and_override(
        scope_a in scope_strategy(),
        scope_b in scope_strategy(),
        scope_override in scope_strategy(),
        mode_a in mode_strategy(),
        mode_b in mode_strategy(),
        mode_override in mode_strategy(),
        max_bytes_a in 0_i64..=10_000_000_i64,
        max_bytes_b in 0_i64..=10_000_000_i64,
        override_bytes in 0_u64..=10_000_000_u64,
    ) {
        let mut pa = BTreeMap::new();
        pa.insert("scope".to_owned(), ParamVal::Str(scope_a.wire_name().to_owned()));
        pa.insert("mode".to_owned(), ParamVal::Str(mode_a.wire_name().to_owned()));
        pa.insert("max_bytes".to_owned(), ParamVal::Int(max_bytes_a));

        let mut pb = BTreeMap::new();
        pb.insert("scope".to_owned(), ParamVal::Str(scope_b.wire_name().to_owned()));
        pb.insert("mode".to_owned(), ParamVal::Str(mode_b.wire_name().to_owned()));
        pb.insert("max_bytes".to_owned(), ParamVal::Int(max_bytes_b));

        let policy = StorageScopePolicy {
            scope: scope_override,
            mode: mode_override,
            max_bytes: Some(override_bytes),
            max_files: None,
            disclosure: "proptest override".to_owned(),
        };

        let oa = offer_with("fs.sandbox.read", pa);
        let ob = offer_with("fs.sandbox.read", pb);

        let ab = intersect_offer_sets(&oa, &ob, Some(&policy), &PROVIDER_REGISTRY).unwrap();
        let ba = intersect_offer_sets(&ob, &oa, Some(&policy), &PROVIDER_REGISTRY).unwrap();
        prop_assert_eq!(&ab, &ba);

        let params = ab.caps.get("fs.sandbox.read").unwrap();
        let expected_scope = scope_a.min(scope_b).min(scope_override);
        // Production forces Ro for fs.sandbox.read after the meet
        // (a read cap never carries a write mode).
        let expected_mode = StorageAccessMode::Ro;
        let expected_bytes = max_bytes_a
            .min(max_bytes_b)
            .min(i64::try_from(override_bytes).unwrap_or(i64::MAX));

        prop_assert_eq!(
            params.get("scope"),
            Some(&ParamVal::Str(expected_scope.wire_name().to_owned()))
        );
        prop_assert_eq!(
            params.get("mode"),
            Some(&ParamVal::Str(expected_mode.wire_name().to_owned()))
        );
        prop_assert_eq!(params.get("max_bytes"), Some(&ParamVal::Int(expected_bytes)));
    }

    /// `narrow_client_offers` rejects any client parameter ceiling that attempts to
    /// inject a capability not offered by `client_platform`, and rejects disallowed
    /// capability names (`*`, `<unknown>`, `RegistryProbe`, unregistered).
    #[test]
    fn prop_narrow_client_offers_rejects_widening_and_disallowed(
        bad_name in prop_oneof![
            Just("*".to_owned()),
            Just("<unknown>".to_owned()),
            Just("RegistryProbe".to_owned()),
            Just("unregistered.cap.probe".to_owned()),
        ],
    ) {
        let decl = cli_terminal_platform_declaration(ProviderIdentity([7u8; 32]), 1, 1_700_000_000);

        // Disallowed name in client_param_ceilings must fail closed with DisallowedCapability.
        let bad_ceilings = offer_with(&bad_name, BTreeMap::new());
        let err = narrow_client_offers(&decl, Some(&bad_ceilings), &PROVIDER_REGISTRY);
        prop_assert!(matches!(
            err,
            Err(SessionSynthError::DisallowedCapability { ref capability, .. }) if capability == &bad_name
        ), "expected Err");

        // Any valid registered capability absent from `decl.offered_capabilities` must
        // fail closed with `ClientOfferWidening`.
        let unoffered = ["loc.position", "speech.capture", "client.notify"]
            .into_iter()
            .find(|c| !decl.offered_capabilities.iter().any(|o| o == c));
        if let Some(cap) = unoffered {
            let widen = offer_with(cap, BTreeMap::new());
            let widen_err = narrow_client_offers(&decl, Some(&widen), &PROVIDER_REGISTRY);
            prop_assert!(matches!(
                widen_err,
                Err(SessionSynthError::ClientOfferWidening { cap: ref got }) if got == cap
            ), "expected Err");
        }
    }
}
