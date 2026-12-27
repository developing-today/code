//! Cross-module property-based tests coupling `storage_binding` and `lock_diff`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): 2026-12-25T23:58:27Z
//! - Timestamp (America/Chicago): 2026-12-25T17:58:27-06:00
//! - Seed: `Gemini|2026-12-25T23:58:27Z|2026-12-25T17:58:27-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockEffect, assess_effect, diff_locks};
use id_caps::storage_binding::{
    STORAGE_BINDING_SCHEMA, StoragePlane, StoreBackend, StoreDurability, bind_storage_needs,
    storage_plane_from_toml,
};
use id_caps::storage_needs::StorageNeeds;
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        Just(LockExpr::Role("visitor".to_owned())),
        Just(LockExpr::Role("builder".to_owned())),
        Just(LockExpr::Tag("verified".to_owned())),
    ]
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        any::<[u8; 32]>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(agent, has_visitor, has_tag)| {
            let mut roles = BTreeSet::new();
            if has_visitor {
                roles.insert("visitor".to_owned());
            }
            let mut tags = BTreeSet::new();
            if has_tag {
                tags.insert("verified".to_owned());
            }
            AdmissionFacts {
                agent,
                keys: BTreeSet::new(),
                roles,
                tags,
                members: BTreeSet::new(),
                scopes: None,
            }
        })
}

proptest! {
    /// Every `StoreBackend` and `StoreDurability` variant round-trips cleanly
    /// through `as_str` and `parse`, unknown strings fail closed to `None`,
    /// empty `StorageNeeds` binds launch-ready with zero shortfalls against
    /// an empty `StoragePlane`, and malformed TOML is rejected.
    #[test]
    fn storage_binding_enum_roundtrips_and_empty_plane(
        backend_idx in 0usize..StoreBackend::ALL.len(),
        dur_idx in 0usize..StoreDurability::ALL.len(),
        unknown_token in "unknown_[a-z0-9]{1,12}",
    ) {
        prop_assert_eq!(STORAGE_BINDING_SCHEMA, "id.storage-binding/v1");

        let backend = StoreBackend::ALL[backend_idx];
        prop_assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        prop_assert_eq!(StoreBackend::parse(&unknown_token), None);

        let dur = StoreDurability::ALL[dur_idx];
        prop_assert_eq!(StoreDurability::parse(dur.as_str()), Some(dur));
        prop_assert_eq!(StoreDurability::parse(&unknown_token), None);

        let needs = StorageNeeds::default();
        let plane = StoragePlane::default();
        let report = bind_storage_needs(&needs, &plane);
        prop_assert!(report.is_launch_ready(&needs));
        prop_assert_eq!(report.shortfall_count(), 0);
        prop_assert_eq!(report.bound_store(&unknown_token), None);

        let bad_toml = format!("not_valid_toml = [ {unknown_token}");
        prop_assert!(storage_plane_from_toml(&bad_toml).is_err());
    }

    /// `diff_locks` omits unchanged verbs and `assess_effect` treats an
    /// unlocked verb identically to `LockExpr::Const(true)`.
    #[test]
    fn lock_diff_missing_lock_equals_const_true(
        verb in arb_verb(),
        other_expr in arb_lock_expr(),
        probes in prop::collection::vec(arb_facts(), 1..=6),
    ) {
        let mut unlocked = DomainLocks::new();
        let mut const_true = DomainLocks::new();
        const_true.insert(verb, LockExpr::Const(true));

        let eff = assess_effect(&unlocked, &const_true, verb, &probes);
        prop_assert_eq!(eff, LockEffect::Neutral);
        prop_assert!(eff.is_neutral());

        // Adding the exact same lock on another verb to both sides keeps diff
        // restricted strictly to `verb`.
        let other_verb = match verb {
            Verb::Enter => Verb::Use,
            Verb::Use => Verb::Speak,
            Verb::Speak => Verb::Build,
            Verb::Build => Verb::Delegate,
            Verb::Delegate => Verb::Enter,
        };
        unlocked.insert(other_verb, other_expr.clone());
        const_true.insert(other_verb, other_expr);

        let changes = diff_locks(&unlocked, &const_true);
        prop_assert_eq!(changes.len(), 1);
        prop_assert_eq!(changes[0].verb(), verb);
        prop_assert!(changes[0].is_added());
    }
}
