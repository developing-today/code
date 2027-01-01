//! Property-based tests for `id_store::instance_persistence` (`GamePersistenceStore`).
//!
//! Covers BLAKE3 blob content-addressed round-trips, instance creation with
//! epoch fencing (`write_lease_epoch == 0` fail-closed), policy promotion and
//! fail-closed demotion protection, `delete_fresh_instance`, and full
//! `export_snapshot` / `import_snapshot` round-trips.

use id_core::game_persistence::InstancePersistencePolicy;
use id_store::instance_persistence::{
    GAME_PERSISTENCE_SCHEMA_VERSION, GamePersistenceStore, GamePersistenceStoreError,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        1..=32,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "id-0".to_owned()))
}

fn pinned_permanent_policy() -> InstancePersistencePolicy {
    // Sibling form (instance_persistence_lifecycle_gc_offline_replay.rs
    // `permanent_policy`): PinnedPermanent is a struct variant now
    // (id-core game_persistence.rs:225).
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "audit-064220".to_owned(),
        pinned_by: [0x99_u8; 32],
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    }
}

fn policy_strategy() -> impl Strategy<Value = InstancePersistencePolicy> {
    prop_oneof![
        Just(InstancePersistencePolicy::default_ephemeral()),
        Just(InstancePersistencePolicy::default_autosaved()),
        Just(pinned_permanent_policy()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_blob_put_and_get_verified_roundtrip(
        payload in prop::collection::vec(any::<u8>(), 0..=4096),
    ) {
        let store = match GamePersistenceStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("in_memory failed: {err}"))),
        };
        let digest = match store.put_blob(&payload) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("put_blob failed: {err}"))),
        };
        let fetched = match store.get_blob_verified(&digest) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("get_blob_verified failed: {err}"))),
        };
        prop_assert_eq!(fetched, Some(payload));
        prop_assert_eq!(GAME_PERSISTENCE_SCHEMA_VERSION, 1);
    }

    #[test]
    fn prop_create_get_and_delete_fresh_instance_roundtrip(
        instance_id in ident_strategy(),
        app_id in ident_strategy(),
        world_id in ident_strategy(),
        policy in policy_strategy(),
        epoch in 1_u64..=10_000,
        now_mono_ms in 1_u64..=1_000_000,
    ) {
        let store = match GamePersistenceStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("in_memory failed: {err}"))),
        };
        let created = match store.create_instance(
            instance_id.clone(),
            app_id.clone(),
            world_id.clone(),
            policy.clone(),
            epoch,
            now_mono_ms,
        ) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("create_instance failed: {err}"))),
        };
        prop_assert_eq!(created.instance_id.as_str(), instance_id.as_str());
        prop_assert_eq!(created.app_id.as_str(), app_id.as_str());
        prop_assert_eq!(created.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(&created.policy, &policy);

        let fetched = match store.get_instance(&instance_id) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("get_instance failed: {err}"))),
        };
        prop_assert_eq!(fetched, Some(created));

        let deleted = match store.delete_fresh_instance(&instance_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("delete_fresh_instance failed: {err}"))),
        };
        prop_assert!(deleted);

        let after_delete = match store.get_instance(&instance_id) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("get_instance after delete failed: {err}"))),
        };
        prop_assert!(after_delete.is_none());
    }

    #[test]
    fn prop_create_instance_rejects_zero_write_epoch(
        instance_id in ident_strategy(),
        app_id in ident_strategy(),
        world_id in ident_strategy(),
        policy in policy_strategy(),
    ) {
        let store = match GamePersistenceStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("in_memory failed: {err}"))),
        };
        let err = store.create_instance(instance_id, app_id, world_id, policy, 0, 1);
        prop_assert!(err.is_err());
    }

    #[test]
    fn prop_policy_promotion_and_fail_closed_demotion(
        instance_id in ident_strategy(),
        actor in prop::array::uniform32(any::<u8>()),
        now_mono_ms in 1_u64..=100_000,
    ) {
        let store = match GamePersistenceStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("in_memory failed: {err}"))),
        };
        if let Err(err) = store.create_instance(
            instance_id.clone(),
            "app-1",
            "world-1",
            InstancePersistencePolicy::default_ephemeral(),
            1,
            now_mono_ms,
        ) {
            return Err(TestCaseError::fail(format!("create_instance failed: {err}")));
        }

        // Promotion Ephemeral -> PinnedPermanent succeeds even with allow_demotion = false
        let (promoted, _rec) = match store.transition_policy(
            &instance_id,
            pinned_permanent_policy(),
            "user pinned instance",
            actor,
            false,
            now_mono_ms.saturating_add(1),
        ) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("promotion failed: {err}"))),
        };
        prop_assert_eq!(promoted.policy, pinned_permanent_policy());

        // Demotion PinnedPermanent -> AutoSaved fails closed when allow_demotion == false
        let denied = store.transition_policy(
            &instance_id,
            InstancePersistencePolicy::default_autosaved(),
            "attempt without demotion flag",
            actor,
            false,
            now_mono_ms.saturating_add(2),
        );
        prop_assert!(denied.is_err());

        // Demotion succeeds when allow_demotion == true and reason is non-empty
        let (demoted, _) = match store.transition_policy(
            &instance_id,
            InstancePersistencePolicy::default_autosaved(),
            "explicit operator demotion",
            actor,
            true,
            now_mono_ms.saturating_add(3),
        ) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("explicit demotion failed: {err}"))),
        };
        prop_assert_eq!(demoted.policy, InstancePersistencePolicy::default_autosaved());

        let history = match store.policy_history(&instance_id) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("policy_history failed: {err}"))),
        };
        prop_assert_eq!(history.len(), 2);
    }

    #[test]
    fn prop_snapshot_export_and_import_roundtrip(
        instance_id in ident_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..=256),
    ) {
        let src = match GamePersistenceStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("src in_memory failed: {err}"))),
        };
        if let Err(err) = src.create_instance(
            instance_id.clone(),
            "app-snap",
            "world-snap",
            InstancePersistencePolicy::default_autosaved(),
            1,
            10,
        ) {
            return Err(TestCaseError::fail(format!("create_instance failed: {err}")));
        }
        let digest = match src.put_blob(&payload) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("put_blob failed: {err}"))),
        };
        let snapshot = match src.export_snapshot() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("export_snapshot failed: {err}"))),
        };

        let dst = match GamePersistenceStore::in_memory() {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("dst in_memory failed: {err}"))),
        };
        if let Err(err) = dst.import_snapshot(&snapshot) {
            return Err(TestCaseError::fail(format!("import_snapshot failed: {err}")));
        }

        let imported_inst = match dst.get_instance(&instance_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("get_instance failed: {err}"))),
        };
        prop_assert!(imported_inst.is_some());

        let imported_blob = match dst.get_blob_verified(&digest) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("get_blob_verified failed: {err}"))),
        };
        prop_assert_eq!(imported_blob, Some(payload));

        let missing = dst.transition_policy(
            "nonexistent-instance-id",
            pinned_permanent_policy(),
            "check missing",
            [0_u8; 32],
            false,
            11,
        );
        prop_assert!(matches!(missing, Err(GamePersistenceStoreError::InstanceNotFound(_))));
    }
}
