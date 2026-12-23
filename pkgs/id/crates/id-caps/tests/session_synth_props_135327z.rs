//! Property-based tests for `id_caps::session_synth::synth` offer-set
//! intersection semilattice laws, storage scope/mode meet, and fail-closed
//! rejection of unregistered capabilities.

use std::collections::BTreeMap;

use id_caps::cap_expr::{CapOfferSet, ParamVal};
use id_caps::session_synth::manifest::{StorageAccessMode, StorageScopeKind, StorageScopePolicy};
use id_caps::session_synth::synth::intersect_offer_sets;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn offer_with_kv_bounds(max_keys: i64, max_item_bytes: i64) -> CapOfferSet {
    let mut params = BTreeMap::new();
    params.insert("max_keys".to_owned(), ParamVal::Int(max_keys));
    params.insert("max_item_bytes".to_owned(), ParamVal::Int(max_item_bytes));
    let mut caps = BTreeMap::new();
    caps.insert("kv.set".to_owned(), params);
    CapOfferSet { caps }
}

fn arb_scope_str() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["per-world-user", "per-world", "per-user"])
}

fn arb_mode_str() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["ro", "rw"])
}

fn scope_rank(s: &str) -> u8 {
    match s {
        "per-world-user" => 0,
        "per-world" => 1,
        "per-user" => 2,
        _ => 255,
    }
}

fn mode_rank(s: &str) -> u8 {
    match s {
        "ro" => 0,
        "rw" => 1,
        _ => 255,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_intersect_offer_sets_numeric_bounds_forms_meet_semilattice(
        k1 in 1i64..=10_000i64,
        b1 in 1i64..=1_000_000i64,
        k2 in 1i64..=10_000i64,
        b2 in 1i64..=1_000_000i64,
        k3 in 1i64..=10_000i64,
        b3 in 1i64..=1_000_000i64,
    ) {
        let a = offer_with_kv_bounds(k1, b1);
        let b = offer_with_kv_bounds(k2, b2);
        let c = offer_with_kv_bounds(k3, b3);

        let ab = intersect_offer_sets(&a, &b, None, &PROVIDER_REGISTRY);
        let ba = intersect_offer_sets(&b, &a, None, &PROVIDER_REGISTRY);
        prop_assert!(ab.is_ok());
        prop_assert_eq!(&ab, &ba);

        let aa = intersect_offer_sets(&a, &a, None, &PROVIDER_REGISTRY);
        prop_assert_eq!(aa, Ok(a.clone()));

        if let Ok(ab_val) = ab {
            let params = ab_val.caps.get("kv.set");
            prop_assert!(params.is_some());
            if let Some(p) = params {
                prop_assert_eq!(p.get("max_keys"), Some(&ParamVal::Int(k1.min(k2))));
                prop_assert_eq!(p.get("max_item_bytes"), Some(&ParamVal::Int(b1.min(b2))));
            }

            let ab_c = intersect_offer_sets(&ab_val, &c, None, &PROVIDER_REGISTRY);
            let bc = intersect_offer_sets(&b, &c, None, &PROVIDER_REGISTRY);
            prop_assert!(bc.is_ok());
            if let Ok(bc_val) = bc {
                let a_bc = intersect_offer_sets(&a, &bc_val, None, &PROVIDER_REGISTRY);
                prop_assert_eq!(ab_c, a_bc);
            }
        }
    }

    #[test]
    fn prop_intersect_offer_sets_sandbox_scope_and_mode_never_widen(
        scope_a in arb_scope_str(),
        scope_b in arb_scope_str(),
        mode_a in arb_mode_str(),
        mode_b in arb_mode_str(),
        bytes_a in 1i64..=1_000_000i64,
        bytes_b in 1i64..=1_000_000i64,
    ) {
        let make = |sc: &str, md: &str, mb: i64| {
            let mut p = BTreeMap::new();
            p.insert("scope".to_owned(), ParamVal::Str(sc.to_owned()));
            p.insert("mode".to_owned(), ParamVal::Str(md.to_owned()));
            p.insert("max_bytes".to_owned(), ParamVal::Int(mb));
            let mut caps = BTreeMap::new();
            caps.insert("fs.sandbox.write".to_owned(), p);
            CapOfferSet { caps }
        };

        let a = make(scope_a, mode_a, bytes_a);
        let b = make(scope_b, mode_b, bytes_b);

        let ab = intersect_offer_sets(&a, &b, None, &PROVIDER_REGISTRY);
        let ba = intersect_offer_sets(&b, &a, None, &PROVIDER_REGISTRY);
        prop_assert!(ab.is_ok());
        prop_assert_eq!(&ab, &ba);

        if let Ok(out) = ab {
            if let Some(p) = out.caps.get("fs.sandbox.write") {
                if let Some(ParamVal::Str(out_scope)) = p.get("scope") {
                    prop_assert_eq!(
                        scope_rank(out_scope),
                        scope_rank(scope_a).min(scope_rank(scope_b))
                    );
                } else {
                    prop_assert!(false, "missing scope in intersected output");
                }
                if let Some(ParamVal::Str(out_mode)) = p.get("mode") {
                    prop_assert_eq!(
                        mode_rank(out_mode),
                        mode_rank(mode_a).min(mode_rank(mode_b))
                    );
                } else {
                    prop_assert!(false, "missing mode in intersected output");
                }
                prop_assert_eq!(p.get("max_bytes"), Some(&ParamVal::Int(bytes_a.min(bytes_b))));
            } else {
                prop_assert!(false, "missing fs.sandbox.write in intersected output");
            }
        }

        // Strictest storage override clamps scope to per-world-user and mode to ro.
        let override_policy = StorageScopePolicy {
            scope: StorageScopeKind::PerWorldUser,
            mode: StorageAccessMode::Ro,
            max_bytes: Some(bytes_a.min(bytes_b) as u64),
            max_files: None,
        };
        let clamped = intersect_offer_sets(&a, &b, Some(&override_policy), &PROVIDER_REGISTRY);
        prop_assert!(clamped.is_ok());
        if let Ok(out) = clamped {
            if let Some(p) = out.caps.get("fs.sandbox.write") {
                prop_assert_eq!(
                    p.get("scope"),
                    Some(&ParamVal::Str("per-world-user".to_owned()))
                );
                prop_assert_eq!(p.get("mode"), Some(&ParamVal::Str("ro".to_owned())));
            }
        }
    }

    #[test]
    fn prop_intersect_offer_sets_rejects_unregistered_capability(
        unknown_cap in "[a-z]{3,8}\\.unregistered_135327z",
        in_left in any::<bool>(),
    ) {
        let mut bad_caps = BTreeMap::new();
        bad_caps.insert(unknown_cap, BTreeMap::new());
        let bad = CapOfferSet { caps: bad_caps };
        let good = offer_with_kv_bounds(10, 1024);

        let res = if in_left {
            intersect_offer_sets(&bad, &good, None, &PROVIDER_REGISTRY)
        } else {
            intersect_offer_sets(&good, &bad, None, &PROVIDER_REGISTRY)
        };
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_intersect_offer_sets_disjoint_valid_caps_yields_empty(
        max_keys in 1i64..=1000i64,
    ) {
        let a = offer_with_kv_bounds(max_keys, 1024);
        let mut b_caps = BTreeMap::new();
        b_caps.insert("kv.get".to_owned(), BTreeMap::new());
        let b = CapOfferSet { caps: b_caps };

        let ab = intersect_offer_sets(&a, &b, None, &PROVIDER_REGISTRY);
        prop_assert!(ab.is_ok());
        if let Ok(out) = ab {
            prop_assert!(out.caps.is_empty());
        }
    }
}
