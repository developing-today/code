//! Property-based audit suite for `id_store::blob_migration::types`
//! (`pkgs/id/crates/id-store/src/blob_migration/types.rs`).
//!
//! Refs #4405.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T14:30:46Z,
//! local=2026-12-29T08:30:46-06:00.

use std::collections::BTreeSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use id_core::graph::blob_migration::MigrationPlanId;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use id_store::blob_migration::{
    ActiveMigrationPin, BlobMigrationStore, BlobMigrationStoreError, MAX_ABORT_REASON_BYTES,
    MigrationState, UnpinSourceOutcome,
};
use id_store::blob_object_store::BlobObjectStore;
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_state() -> impl Strategy<Value = MigrationState> {
    prop_oneof![
        Just(MigrationState::Planned),
        Just(MigrationState::Staged),
        Just(MigrationState::Committed),
        Just(MigrationState::SourceUnpinned),
        Just(MigrationState::Aborted),
    ]
}

fn arb_active_state() -> impl Strategy<Value = MigrationState> {
    prop_oneof![
        Just(MigrationState::Planned),
        Just(MigrationState::Staged),
        Just(MigrationState::Committed),
    ]
}

fn hash_of<T: Hash>(v: &T) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_migration_state_tag_bijection_ord_hash_and_case_sensitivity(
        a in arb_state(),
        b in arb_state(),
        unknown in "[A-Za-z0-9_-]{1,24}".prop_filter("exclude canonical tags", |s| {
            !matches!(
                s.as_str(),
                "planned" | "staged" | "committed" | "source_unpinned" | "aborted"
            )
        }),
    ) {
        let tag_a = a.as_str();
        prop_assert_eq!(MigrationState::from_str_tag(tag_a), Some(a));
        prop_assert_eq!(MigrationState::from_str_tag(&tag_a.to_ascii_uppercase()), None);
        prop_assert_eq!(MigrationState::from_str_tag(&unknown), None);

        if a == b {
            prop_assert_eq!(hash_of(&a), hash_of(&b));
            prop_assert_eq!(a.cmp(&b), std::cmp::Ordering::Equal);
        } else {
            prop_assert_ne!(a.as_str(), b.as_str());
            prop_assert_eq!(a.cmp(&b), b.cmp(&a).reverse());
        }
    }

    #[test]
    fn prop_active_migration_pin_clone_eq_and_debug_invariants(
        plan_bytes in prop::array::uniform32(any::<u8>()),
        src_blob in prop::array::uniform32(any::<u8>()),
        src_cid in prop::array::uniform32(any::<u8>()),
        dst_blob in prop::option::of(prop::array::uniform32(any::<u8>())),
        dst_cid in prop::option::of(prop::array::uniform32(any::<u8>())),
        state in arb_active_state(),
        updated_mono_ms in any::<u64>(),
    ) {
        let pin = ActiveMigrationPin {
            plan_id: MigrationPlanId::new(plan_bytes),
            state,
            source_blob_id: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                src_blob,
            )),
            source_content_id: ContentId::new(HashProfile::RawBlake3_256, src_cid),
            target_blob_id: dst_blob.map(|d| {
                EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, d))
            }),
            target_content_id: dst_cid.map(|d| ContentId::new(HashProfile::RawBlake3_256, d)),
            updated_mono_ms,
        };
        let cloned = pin.clone();
        prop_assert_eq!(&pin, &cloned);
        let dbg_str = format!("{pin:?}");
        prop_assert!(dbg_str.contains("ActiveMigrationPin"));
        prop_assert!(dbg_str.contains(&updated_mono_ms.to_string()));
    }

    #[test]
    fn prop_unpin_source_outcome_copy_eq_and_distinctness(flag in any::<bool>()) {
        let o = if flag {
            UnpinSourceOutcome::Unpinned
        } else {
            UnpinSourceOutcome::AlreadyUnpinned
        };
        let copy = o;
        prop_assert_eq!(o, copy);
        prop_assert_ne!(
            UnpinSourceOutcome::Unpinned,
            UnpinSourceOutcome::AlreadyUnpinned
        );
        let o_debug = format!("{o:?}");
        prop_assert!(!o_debug.is_empty());
    }

    #[test]
    fn prop_error_display_messages_are_non_empty_and_carry_context(
        plan_bytes in prop::array::uniform32(any::<u8>()),
        other_bytes in prop::array::uniform32(any::<u8>()),
        detail in "[A-Za-z0-9 _.-]{1,32}",
        from in arb_state(),
        to in arb_state(),
    ) {
        let plan_id = MigrationPlanId::new(plan_bytes);
        let other_id = MigrationPlanId::new(other_bytes);
        let env_id = EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            plan_bytes,
        ));
        let cid = ContentId::new(HashProfile::RawBlake3_256, other_bytes);

        let samples = vec![
            BlobMigrationStoreError::Storage(detail.clone()).to_string(),
            BlobMigrationStoreError::MigrationNotFound(plan_id).to_string(),
            BlobMigrationStoreError::SourceBlobNotFound(env_id).to_string(),
            BlobMigrationStoreError::SourcePayloadNotFound(cid).to_string(),
            BlobMigrationStoreError::Conflict {
                plan_id,
                detail: detail.clone(),
            }
            .to_string(),
            BlobMigrationStoreError::InvalidStateTransition { plan_id, from, to }.to_string(),
            BlobMigrationStoreError::ConcurrentMigrationActive {
                source_blob_id: env_id,
                active_plan_id: other_id,
            }
            .to_string(),
            BlobMigrationStoreError::InvalidAbortReason.to_string(),
            BlobMigrationStoreError::CorruptRecord {
                detail: detail.clone(),
            }
            .to_string(),
        ];

        for msg in &samples {
            prop_assert!(!msg.is_empty());
        }
        prop_assert!(samples.first().is_some_and(|m| m.contains(&detail)));
        let unique: BTreeSet<&String> = samples.iter().collect();
        prop_assert!(unique.len() >= 8);
    }

    #[test]
    fn prop_max_abort_reason_bytes_boundary_enforced_by_store(
        plan_bytes in prop::array::uniform32(any::<u8>()),
        valid_len in 1usize..=MAX_ABORT_REASON_BYTES,
        over_len in (MAX_ABORT_REASON_BYTES + 1)..=(MAX_ABORT_REASON_BYTES + 40),
        now_ms in any::<u64>(),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let store = BlobObjectStore::open(dir.path().join("types_bounds.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mig = BlobMigrationStore::new(&store);
        let plan_id = MigrationPlanId::new(plan_bytes);

        let valid = "x".repeat(valid_len);
        prop_assert!(matches!(
            mig.abort_migration(&plan_id, &valid, now_ms),
            Err(BlobMigrationStoreError::MigrationNotFound(id)) if id == plan_id
        ));

        let too_long = "x".repeat(over_len);
        prop_assert!(matches!(
            mig.abort_migration(&plan_id, &too_long, now_ms),
            Err(BlobMigrationStoreError::InvalidAbortReason)
        ));
    }
}
