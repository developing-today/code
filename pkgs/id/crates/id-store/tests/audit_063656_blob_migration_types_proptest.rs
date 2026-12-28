#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::blob_migration::types`
//! (`pkgs/id/crates/id-store/src/blob_migration/types.rs`).
//!
//! Validates canonical wire tag bijectivity, strict lifecycle ordering,
//! active pin value semantics, `UnpinSourceOutcome` distinctness, and
//! fail-closed `BlobMigrationStoreError` display invariants.

use std::collections::{BTreeSet, HashSet};

use id_core::content_id::raw_content_id;
use id_core::graph::blob_migration::MigrationPlanId;
use id_core::signed_envelope::EnvelopeId;
use id_store::blob_migration::{
    ActiveMigrationPin, BlobMigrationStoreError, MAX_ABORT_REASON_BYTES, MigrationState,
    UnpinSourceOutcome,
};
use proptest::prelude::*;

const ALL_STATES: [MigrationState; 5] = [
    MigrationState::Planned,
    MigrationState::Staged,
    MigrationState::Committed,
    MigrationState::SourceUnpinned,
    MigrationState::Aborted,
];

fn arb_state() -> impl Strategy<Value = MigrationState> {
    prop::sample::select(ALL_STATES.to_vec())
}

#[test]
fn migration_state_tags_are_unique_bijective_and_ordered() {
    assert_eq!(MAX_ABORT_REASON_BYTES, 256);
    assert_ne!(
        UnpinSourceOutcome::Unpinned,
        UnpinSourceOutcome::AlreadyUnpinned
    );

    let mut seen_tags = HashSet::new();
    let mut ordered_states = BTreeSet::new();
    for (idx, state) in ALL_STATES.iter().copied().enumerate() {
        let tag = state.as_str();
        assert!(seen_tags.insert(tag), "duplicate wire tag {tag}");
        assert_eq!(MigrationState::from_str_tag(tag), Some(state));
        assert!(ordered_states.insert(state));
        if idx > 0 {
            assert!(ALL_STATES[idx - 1] < state);
        }
    }
    assert_eq!(seen_tags.len(), 5);
    assert_eq!(ordered_states.len(), 5);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn from_str_tag_rejects_all_non_canonical_strings(raw in "\\PC{0,48}") {
        let canonical = ["planned", "staged", "committed", "source_unpinned", "aborted"];
        let parsed = MigrationState::from_str_tag(&raw);
        if canonical.contains(&raw.as_str()) {
            let state = parsed.expect("canonical tag must parse");
            prop_assert_eq!(state.as_str(), raw.as_str());
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn from_str_tag_rejects_case_and_whitespace_mutations(
        state in arb_state(),
        leading in "[ \\t\\n]{0,3}",
        trailing in "[ \\t\\n]{0,3}",
        uppercase in any::<bool>(),
    ) {
        let base = state.as_str();
        let mutated = if uppercase {
            format!("{leading}{}{trailing}", base.to_ascii_uppercase())
        } else {
            format!("{leading}{base}{trailing}")
        };
        if mutated == base {
            prop_assert_eq!(MigrationState::from_str_tag(&mutated), Some(state));
        } else {
            prop_assert_eq!(MigrationState::from_str_tag(&mutated), None);
        }
    }

    #[test]
    fn active_migration_pin_preserves_fields_and_equality(
        plan_bytes in any::<[u8; 32]>(),
        state in arb_state(),
        src_payload in prop::collection::vec(any::<u8>(), 0..64),
        dst_payload in prop::option::of(prop::collection::vec(any::<u8>(), 0..64)),
        updated_mono_ms in any::<u64>(),
    ) {
        let plan_id = MigrationPlanId::new(plan_bytes);
        let source_content_id = raw_content_id(&src_payload);
        let source_blob_id = EnvelopeId::from_content_id(source_content_id);
        let (target_blob_id, target_content_id) = match dst_payload {
            Some(bytes) => {
                let cid = raw_content_id(&bytes);
                (Some(EnvelopeId::from_content_id(cid)), Some(cid))
            }
            None => (None, None),
        };

        let pin = ActiveMigrationPin {
            plan_id,
            state,
            source_blob_id,
            source_content_id,
            target_blob_id,
            target_content_id,
            updated_mono_ms,
        };
        let cloned = pin.clone();
        prop_assert_eq!(&pin, &cloned);
        let pin_debug = format!("{:?}", pin);
        prop_assert!(!pin_debug.is_empty());
        prop_assert_eq!(pin.plan_id.as_bytes(), &plan_bytes);
        prop_assert_eq!(pin.updated_mono_ms, updated_mono_ms);
    }

    #[test]
    fn store_error_display_is_non_empty_and_embeds_context(
        plan_bytes in any::<[u8; 32]>(),
        other_plan_bytes in any::<[u8; 32]>(),
        from in arb_state(),
        to in arb_state(),
        detail in "[a-zA-Z0-9 _:-]{1,48}",
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let plan_id = MigrationPlanId::new(plan_bytes);
        let other_id = MigrationPlanId::new(other_plan_bytes);
        let cid = raw_content_id(&payload);
        let env_id = EnvelopeId::from_content_id(cid);

        let errors = [
            BlobMigrationStoreError::Storage(detail.clone()),
            BlobMigrationStoreError::MigrationNotFound(plan_id),
            BlobMigrationStoreError::SourceBlobNotFound(env_id),
            BlobMigrationStoreError::SourcePayloadNotFound(cid),
            BlobMigrationStoreError::Conflict {
                plan_id,
                detail: detail.clone(),
            },
            BlobMigrationStoreError::InvalidStateTransition { plan_id, from, to },
            BlobMigrationStoreError::ConcurrentMigrationActive {
                source_blob_id: env_id,
                active_plan_id: other_id,
            },
            BlobMigrationStoreError::InvalidAbortReason,
            BlobMigrationStoreError::CorruptRecord {
                detail: detail.clone(),
            },
        ];

        for err in &errors {
            let rendered = err.to_string();
            prop_assert!(!rendered.is_empty());
        }
        prop_assert!(errors[0].to_string().contains(&detail));
        prop_assert!(errors[4].to_string().contains(&detail));
        prop_assert!(errors[8].to_string().contains(&detail));
        prop_assert!(errors[7].to_string().contains("256"));
    }
}
