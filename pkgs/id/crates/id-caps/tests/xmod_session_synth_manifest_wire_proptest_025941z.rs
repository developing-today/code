//! Cross-module property-based tests for `session_synth::{manifest, synth, wire_serde}`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T02:59:41Z
//! - Run America/Chicago: 2026-12-23T20:59:41-06:00
//! - Seed: Gemini|2026-12-24T02:59:41Z|2026-12-23T20:59:41-06:00

use id_caps::session_synth::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy,
};
use id_caps::session_synth::wire_serde::{
    CapOfferSetWire, CapRequirementsToml, ContractVersionWire,
};
use proptest::prelude::*;

fn arb_scope_kind() -> impl Strategy<Value = StorageScopeKind> {
    prop_oneof![
        Just(StorageScopeKind::PerWorldUser),
        Just(StorageScopeKind::PerWorld),
        Just(StorageScopeKind::PerUser),
    ]
}

fn arb_access_mode() -> impl Strategy<Value = StorageAccessMode> {
    prop_oneof![Just(StorageAccessMode::Ro), Just(StorageAccessMode::Rw)]
}

fn arb_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope_kind(),
        arb_access_mode(),
        any::<Option<u64>>(),
        any::<Option<u64>>(),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

proptest! {
    #[test]
    fn storage_scope_and_mode_wire_names_round_trip(
        scope in arb_scope_kind(),
        mode in arb_access_mode(),
        bogus in "[A-Z0-9]{1,12}",
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(scope.wire_name()), Some(scope));
        prop_assert_eq!(StorageAccessMode::from_wire_name(mode.wire_name()), Some(mode));
        prop_assert_eq!(StorageScopeKind::from_wire_name(&bogus), None);
        prop_assert_eq!(StorageAccessMode::from_wire_name(&bogus), None);
    }

    #[test]
    fn storage_scope_policy_narrow_forms_a_meet_semilattice(
        a in arb_policy(),
        b in arb_policy(),
        c in arb_policy(),
    ) {
        // Idempotence
        prop_assert_eq!(a.narrow(&a), a.clone());
        // Commutativity
        prop_assert_eq!(a.narrow(&b), b.narrow(&a));
        // Associativity
        prop_assert_eq!(a.narrow(&b).narrow(&c), a.narrow(&b.narrow(&c)));

        // Monotonicity on scope, mode, and optional ceilings
        let ab = a.narrow(&b);
        prop_assert!(ab.scope <= a.scope);
        prop_assert!(ab.scope <= b.scope);
        prop_assert!(ab.mode <= a.mode);
        prop_assert!(ab.mode <= b.mode);
        if let (Some(ab_b), Some(a_b)) = (ab.max_bytes, a.max_bytes) {
            prop_assert!(ab_b <= a_b);
        }
        if let (Some(ab_f), Some(a_f)) = (ab.max_files, a.max_files) {
            prop_assert!(ab_f <= a_f);
        }
        prop_assert!(ab.disclosure.contains(ab.scope.wire_name()));
    }

    #[test]
    fn partition_digest_respects_scope_isolation(
        mode in arb_access_mode(),
        w1 in "[a-z0-9]{1,16}",
        w2 in "[a-z0-9]{1,16}",
        u1 in any::<[u8; 32]>(),
        u2 in any::<[u8; 32]>(),
    ) {
        let p_world_user = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, mode, None, None);
        let p_world = StorageScopePolicy::new(StorageScopeKind::PerWorld, mode, None, None);
        let p_user = StorageScopePolicy::new(StorageScopeKind::PerUser, mode, None, None);

        // PerWorld ignores user_pk; PerUser ignores world_id.
        prop_assert_eq!(p_world.partition_digest(&w1, &u1), p_world.partition_digest(&w1, &u2));
        prop_assert_eq!(p_user.partition_digest(&w1, &u1), p_user.partition_digest(&w2, &u1));

        // PerWorldUser separates distinct (world, user) pairs.
        if w1 != w2 {
            prop_assert_ne!(
                p_world_user.partition_digest(&w1, &u1),
                p_world_user.partition_digest(&w2, &u1)
            );
        }
        if u1 != u2 {
            prop_assert_ne!(
                p_world_user.partition_digest(&w1, &u1),
                p_world_user.partition_digest(&w1, &u2)
            );
        }
    }

    #[test]
    fn contract_version_wire_round_trips_json(major in any::<u32>(), minor in any::<u32>()) {
        let wire = ContractVersionWire { major, minor };
        let encoded = serde_json::to_string(&wire);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<ContractVersionWire, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(wire));
        }
    }
}

#[test]
fn empty_cap_requirements_and_offer_set_wire_round_trip() {
    let empty_req = CapRequirementsToml::empty_v1();
    let doc_res = empty_req.to_requirements_doc();
    assert!(doc_res.is_ok());
    if let Ok(doc) = doc_res {
        let back = CapRequirementsToml::from_requirements_doc(&doc);
        assert_eq!(back.to_requirements_doc().ok(), Some(doc));
    }

    let empty_offers = CapOfferSetWire::default();
    let round_tripped = CapOfferSetWire::from_offer_set(&empty_offers.to_offer_set());
    assert_eq!(round_tripped, empty_offers);
}
