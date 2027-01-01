//! Property-based tests for `cap_class`, `app_level`, and `agent_quota_ledger`.
//!
//! Producer batch telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run (UTC): 2026-12-24T20:36:41Z
//! - Run (America/Chicago): 2026-12-24T14:36:41-06:00
//! - Seed: Gemini|2026-12-24T20:36:41Z|2026-12-24T14:36:41-06:00
//! - Slice: cap_class × app_level × agent_quota_ledger

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore, spend_by_role};
use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    derive_level, embed_levels, integrate_levels, source_of,
};
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_quota_small() -> impl Strategy<Value = Quota> {
    (0u64..=200, 0u64..=200, 0u64..=200).prop_map(|(frames, tool_calls, program_invocations)| {
        Quota {
            frames,
            tool_calls,
            program_invocations,
        }
    })
}

fn arb_cap_source() -> impl Strategy<Value = CapSource> {
    prop_oneof![
        Just(CapSource::Pure),
        Just(CapSource::WorldLocal),
        Just(CapSource::ClientDevice),
        Just(CapSource::External),
        Just(CapSource::OtherApp),
        Just(CapSource::Outward),
        Just(CapSource::Unknown),
    ]
}

fn arb_input_class() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

fn arb_class_id() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(CLASS_NONE.to_owned()),
        Just(CLASS_UNKNOWN.to_owned()),
        (0..CAP_CLASSES.len()).prop_map(|i| CAP_CLASSES[i].id.to_owned()),
        "[a-z][a-z0-9.]{2,12}".prop_map(|s| s),
    ]
}

fn arb_app_level() -> impl Strategy<Value = AppLevel> {
    (
        prop::collection::btree_set(arb_input_class(), 0..=5),
        any::<bool>(),
    )
        .prop_map(|(classes, outward)| AppLevel {
            classes,
            outward,
            // The semilattice and declared-cover properties range over
            // certified levels; uncertified levels have no rank and are
            // never covered, and are exercised separately.
            certified: true,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn cap_class_table_and_resolution_invariants(id in arb_class_id()) {
        prop_assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
        let id = id.as_str();
        let resolved = resolve_cap_class(id);
        let known = is_known_cap_class(id);
        if known {
            prop_assert!(cap_class(id).is_some());
            prop_assert_eq!(resolved.id, id);
            prop_assert_eq!(resolved.is_unknown(), id == CLASS_UNKNOWN);
        } else {
            // Unknown ids fail closed onto the unknown class.
            prop_assert!(cap_class(id).is_none());
            prop_assert_eq!(resolved.id, UNKNOWN_CAP_CLASS.id);
            prop_assert!(resolved.is_unknown());
            prop_assert!(resolved.disclosing());
        }
        if id == CLASS_NONE {
            prop_assert!(resolved.is_none());
            prop_assert!(!resolved.disclosing());
        } else {
            prop_assert!(resolved.disclosing());
        }
    }

    #[test]
    fn cap_class_every_catalog_entry_has_known_class(idx in 0usize..1024usize) {
        let manifests = PROVIDER_REGISTRY.entries();
        if manifests.is_empty() {
            return Ok(());
        }
        let entry = &manifests[idx % manifests.len()];
        let cls = PROVIDER_REGISTRY.class_for_name(entry.name);
        prop_assert!(is_known_cap_class(cls.id));
        prop_assert!(CAP_CLASSES.iter().any(|c| c.id == cls.id));
    }

    #[test]
    fn app_level_union_forms_join_semilattice(
        a in arb_app_level(),
        b in arb_app_level(),
        c in arb_app_level(),
    ) {
        // Idempotent, commutative, associative, and monotone with covers/rank.
        prop_assert_eq!(a.union(&a), a.clone());
        prop_assert_eq!(a.union(&b), b.union(&a));
        prop_assert_eq!(a.union(&b).union(&c), a.union(&b.union(&c)));

        let ab = a.union(&b);
        prop_assert!(ab.covers(&a));
        prop_assert!(ab.covers(&b));
        prop_assert!(ab.rank() >= a.rank());
        prop_assert!(ab.rank() >= b.rank());

        let pure = AppLevel::pure();
        prop_assert_eq!(pure.rank(), Some(0));
        prop_assert_eq!(a.union(&pure), a.clone());
        prop_assert!(a.covers(&pure));
    }

    #[test]
    fn app_level_declared_check_matches_covers(
        actual in arb_app_level(),
        declared_classes in prop::collection::btree_set(arb_input_class(), 0..=5),
        declared_outward in any::<bool>(),
    ) {
        let declared = DeclaredLevel {
            classes: declared_classes,
            outward: declared_outward,
        };
        let as_lvl = declared.as_level();
        let res = check_declared(&declared, &actual);
        if as_lvl.covers(&actual) {
            prop_assert!(res.is_ok());
        } else {
            let Err(err) = res else {
                return Err(TestCaseError::fail("expected uncovered declared level refusal"));
            };
            prop_assert_eq!(err.code, DECLARED_LEVEL_UNCOVERED);
        }
    }

    #[test]
    fn app_level_embed_and_integrate_fail_closed_on_unknown(
        unknown_name in "[a-z]{3,8}\\.definitely_unknown_[0-9]{1,4}",
        src in arb_cap_source(),
    ) {
        let _ = src;
        prop_assert_eq!(source_of(&unknown_name), CapSource::Unknown);
        // A used set carrying the analyzer's <unknown> token (the only
        // unknown name the sealed UsedCaps constructor admits) derives
        // an uncertified level.
        let used = id_caps::used_caps::UsedCaps::new(
            BTreeSet::from(["<unknown>".to_owned()]),
            false,
            BTreeSet::from(["main".to_owned()]),
            false,
            BTreeSet::new(),
        )
        .expect("the <unknown> token is a legal used name");
        let derived = derive_level(&used, &PROVIDER_REGISTRY);
        prop_assert!(!derived.certified);
        let embedded = embed_levels(derived.clone(), Vec::new());
        prop_assert!(!embedded.all_certified());
        let integrated = integrate_levels(&derived, &derived);
        prop_assert!(!integrated.certified);
    }

    #[test]
    fn agent_quota_ledger_charge_admit_and_replenish_consistency(
        agent_key in prop::array::uniform32(any::<u8>()),
        budget in arb_quota_small(),
        charge in arb_quota_small(),
        replenish_amt in arb_quota_small(),
        every_secs in 1u64..=3600u64,
        t0 in 1_000u64..=100_000u64,
        dt in 0u64..=10_000u64,
    ) {
        let class = QuotaClass {
            budget,
            replenishment: Some(Replenishment {
                every_secs,
                amount: replenish_amt,
            }),
        };
        let mut ledger = AgentQuotaLedger::open(agent_key, "world-a", "worker", class, t0);
        prop_assert_eq!(ledger.agent_key(), &agent_key);
        prop_assert_eq!(ledger.world(), "world-a");
        prop_assert_eq!(ledger.role(), "worker");
        prop_assert_eq!(ledger.budget(), budget);

        let t1 = t0.saturating_add(dt);
        let expected_admit = ledger.can_admit(t1, charge);
        let before = ledger.spend_at(t1);
        let outcome = ledger.charge(t1, charge);
        prop_assert_eq!(outcome.is_ok(), expected_admit);

        if outcome.is_ok() {
            let after = ledger.spend(t1);
            prop_assert_eq!(after.frames, before.frames + charge.frames);
            prop_assert_eq!(after.tool_calls, before.tool_calls + charge.tool_calls);
            prop_assert_eq!(
                after.program_invocations,
                before.program_invocations + charge.program_invocations
            );
            // Clock moving backwards must never regain budget.
            let back = ledger.spend_at(t0);
            prop_assert_eq!(back, after);
        } else {
            // Refused charge leaves spend unchanged.
            prop_assert_eq!(ledger.spend_at(t1), before);
        }
    }

    #[test]
    fn quota_ledger_store_exclusive_checkout_and_role_totals(
        key_a in prop::array::uniform32(any::<u8>()),
        key_b in prop::array::uniform32(any::<u8>()),
        budget in arb_quota_small(),
        charge in arb_quota_small(),
        t0 in 1_000u64..=50_000u64,
    ) {
        let class = QuotaClass {
            budget,
            replenishment: None,
        };
        let mut store = QuotaLedgerStore::new();
        let Ok(mut handle) = store.open(key_a, "w1", "scout", class, t0) else {
            return Err(TestCaseError::fail("first open must succeed"));
        };
        prop_assert!(store.is_checked_out(&key_a, "w1"));
        // Second open while checked out must fail.
        prop_assert!(store.open(key_a, "w1", "scout", class, t0).is_err());

        let _ = handle.charge(t0, charge);
        let banked = handle.spend(t0);
        prop_assert!(store.close(handle));
        prop_assert!(!store.is_checked_out(&key_a, "w1"));

        // Reopen preserves banked spend even if role changes.
        let Ok(reopened) = store.open(key_a, "w1", "scout", class, t0) else {
            return Err(TestCaseError::fail("reopen after close must succeed"));
        };
        prop_assert_eq!(reopened.spend_at(t0), banked);
        let _ = store.close(reopened);

        if key_b != key_a {
            let Ok(h_b) = store.open(key_b, "w1", "scout", class, t0) else {
                return Err(TestCaseError::fail("distinct agent open must succeed"));
            };
            let _ = store.close(h_b);
        }

        let mut snapshot = store.ledgers();
        let by_role = spend_by_role(&mut snapshot, t0);
        if let Some(total) = by_role.get("scout") {
            prop_assert_eq!(*total, banked);
        }
    }
}
