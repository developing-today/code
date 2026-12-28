//! Property-based tests for `session_synth::manifest` storage-scope policies
//! and `platform_context` capability-ceiling enforcement.
//!
//! Covers:
//! - `StorageScopeKind` and `StorageAccessMode` wire-name round-trips and rejection of unknown names.
//! - `StorageScopePolicy::narrow` semilattice laws (commutativity, associativity, idempotency,
//!   monotonicity on scope, mode, `max_bytes`, and `max_files`).
//! - `StorageScopePolicy::partition_digest` domain separation across `PerWorldUser`, `PerWorld`,
//!   and `PerUser`.
//! - `CeilingTable`, `check_library`, and `PlatformContext` grant/require/narrow invariants,
//!   including widening rejection and unknown-target rejection.

use std::collections::BTreeSet;

use id_caps::declaration::ContractVersion;
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use id_caps::session_synth::manifest::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy,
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

fn arb_storage_policy() -> impl Strategy<Value = StorageScopePolicy> {
    (
        arb_scope_kind(),
        arb_access_mode(),
        prop::option::of(0_u64..=1_000_000_u64),
        prop::option::of(0_u64..=10_000_u64),
    )
        .prop_map(|(scope, mode, max_bytes, max_files)| {
            StorageScopePolicy::new(scope, mode, max_bytes, max_files)
        })
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    "[a-z]{2,8}\\.[a-z]{2,8}"
}

proptest! {
    #[test]
    fn storage_scope_and_mode_wire_names_roundtrip(
        scope in arb_scope_kind(),
        mode in arb_access_mode(),
        bogus in "[A-Z0-9]{2,10}",
    ) {
        prop_assert_eq!(StorageScopeKind::from_wire_name(scope.wire_name()), Some(scope));
        prop_assert_eq!(StorageAccessMode::from_wire_name(mode.wire_name()), Some(mode));
        prop_assert_eq!(StorageScopeKind::from_wire_name(&bogus), None);
        prop_assert_eq!(StorageAccessMode::from_wire_name(&bogus), None);
    }

    #[test]
    fn storage_scope_policy_narrow_forms_a_meet_semilattice(
        a in arb_storage_policy(),
        b in arb_storage_policy(),
        c in arb_storage_policy(),
    ) {
        // Idempotency
        prop_assert_eq!(a.narrow(&a), a.clone());
        // Commutativity
        prop_assert_eq!(a.narrow(&b), b.narrow(&a));
        // Associativity
        prop_assert_eq!(a.narrow(&b).narrow(&c), a.narrow(&b.narrow(&c)));
        // Monotonicity on scope & mode
        let ab = a.narrow(&b);
        prop_assert!(ab.scope <= a.scope && ab.scope <= b.scope);
        prop_assert!(ab.mode <= a.mode && ab.mode <= b.mode);
        if let (Some(ab_b), Some(a_b)) = (ab.max_bytes, a.max_bytes) {
            prop_assert!(ab_b <= a_b);
        }
        if let (Some(ab_f), Some(a_f)) = (ab.max_files, a.max_files) {
            prop_assert!(ab_f <= a_f);
        }
    }

    #[test]
    fn partition_digest_respects_scope_invariance_and_separation(
        w1 in "[a-z0-9-]{2,12}",
        w2 in "[a-z0-9-]{2,12}",
        pk1 in any::<[u8; 32]>(),
        pk2 in any::<[u8; 32]>(),
        mode in arb_access_mode(),
    ) {
        let p_wu = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, mode, None, None);
        let p_w = StorageScopePolicy::new(StorageScopeKind::PerWorld, mode, None, None);
        let p_u = StorageScopePolicy::new(StorageScopeKind::PerUser, mode, None, None);

        // PerWorld is invariant to user_pk; PerUser is invariant to world_id.
        prop_assert_eq!(p_w.partition_digest(&w1, &pk1), p_w.partition_digest(&w1, &pk2));
        prop_assert_eq!(p_u.partition_digest(&w1, &pk1), p_u.partition_digest(&w2, &pk1));

        // Distinct scope kinds always domain-separate even on identical inputs.
        prop_assert_ne!(p_wu.partition_digest(&w1, &pk1), p_w.partition_digest(&w1, &pk1));
        prop_assert_ne!(p_wu.partition_digest(&w1, &pk1), p_u.partition_digest(&w1, &pk1));
        prop_assert_ne!(p_w.partition_digest(&w1, &pk1), p_u.partition_digest(&w1, &pk1));

        if w1 != w2 {
            prop_assert_ne!(p_w.partition_digest(&w1, &pk1), p_w.partition_digest(&w2, &pk1));
            prop_assert_ne!(p_wu.partition_digest(&w1, &pk1), p_wu.partition_digest(&w2, &pk1));
        }
        if pk1 != pk2 {
            prop_assert_ne!(p_u.partition_digest(&w1, &pk1), p_u.partition_digest(&w1, &pk2));
            prop_assert_ne!(p_wu.partition_digest(&w1, &pk1), p_wu.partition_digest(&w1, &pk2));
        }
    }

    #[test]
    fn platform_context_grant_require_and_narrow_enforce_ceilings(
        platform in "[a-z]{3,10}",
        major in 1_u32..=5_u32,
        minor in 0_u32..=10_u32,
        ceiling_caps in prop::collection::btree_set(arb_cap_name(), 1..6),
        extra_cap in "zextra\\.[a-z]{3,8}",
        policy_a in arb_storage_policy(),
        policy_b in arb_storage_policy(),
    ) {
        let target = PlatformTarget::new(platform.clone(), ContractVersion { major, minor });
        let unknown_target = PlatformTarget::new(
            platform,
            ContractVersion { major: major + 10, minor },
        );

        let mut table = CeilingTable::new();
        table.set(target.clone(), ceiling_caps.iter().cloned());

        // Library requiring a subset of ceiling has zero violations.
        let ok_manifest = LibraryManifest {
            name: "pure-lib".to_owned(),
            requires: ceiling_caps.clone(),
            targets: vec![target.clone()],
        };
        prop_assert!(check_library(&ok_manifest, &table).is_empty());

        // Library requiring an extra cap or unknown target produces exact violations.
        let mut bad_reqs = ceiling_caps.clone();
        bad_reqs.insert(extra_cap.clone());
        let bad_manifest = LibraryManifest {
            name: "over-lib".to_owned(),
            requires: bad_reqs,
            targets: vec![target.clone(), unknown_target.clone()],
        };
        let violations = check_library(&bad_manifest, &table);
        prop_assert!(violations.iter().any(|v| matches!(
            v,
            CeilingViolation::AboveCeiling { target: t, capability: c }
                if t == &target && c == &extra_cap
        )), "expected AboveCeiling");
        prop_assert!(violations.iter().any(|v| matches!(
            v,
            CeilingViolation::UnknownTarget(t) if t == &unknown_target
        )));

        // Grant within ceiling succeeds; require & narrow preserve subset invariant.
        let ctx = match PlatformContext::grant(&table, target.clone(), ceiling_caps.iter().cloned()) {
            Ok(c) => c,
            Err(e) => return Err(TestCaseError::fail(format!("valid grant failed: {e:?}"))),
        };
        prop_assert_eq!(ctx.target(), &target);
        prop_assert_eq!(ctx.granted(), &ceiling_caps);
        for cap in &ceiling_caps {
            prop_assert!(ctx.require(cap).is_ok());
        }
        prop_assert!(matches!(
            ctx.require(&extra_cap),
            Err(ContextError::NotGranted(ref c)) if c == &extra_cap
        ));

        // Narrowing to any subset succeeds; widening fails with ContextError::Widening.
        let subset: BTreeSet<String> = ceiling_caps.iter().take(1).cloned().collect();
        let narrowed = match ctx.narrow(subset.iter().cloned()) {
            Ok(n) => n,
            Err(e) => return Err(TestCaseError::fail(format!("valid narrow failed: {e:?}"))),
        };
        prop_assert_eq!(narrowed.granted(), &subset);
        prop_assert!(matches!(
            narrowed.narrow([extra_cap.as_str()]),
            Err(ContextError::Widening(ref c)) if c == &extra_cap
        ));

        // Joint attenuation check: narrowing both PlatformContext and StorageScopePolicy
        // preserves monotonicity on both axes.
        let joint_policy = policy_a.narrow(&policy_b);
        prop_assert!(narrowed.granted().is_subset(ctx.granted()));
        prop_assert!(joint_policy.scope <= policy_a.scope);
        prop_assert!(joint_policy.mode <= policy_a.mode);
    }
}
