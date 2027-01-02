//! Property-based audit tests for `id_store::location_policy` (Pass 5 Batch 9).
//!
//! Covers scope authorization, privacy non-interference, and existence
//! acknowledgements (#9083, #9115, #10271):
//! - `ScopeAuthorization::for_scope` label bounds (`1..=MAX_LABEL_BYTES`) and
//!   `anonymous()` defaults
//! - Exact visibility truth table across `(same_scope, public_visible, unverified_visible, access_class)`
//! - Privacy non-interference: unauthorized entries are indistinguishable from absent ones
//!   across `candidates`, `candidate_count`, `entry`, `visible_len`, `projection`,
//!   `acknowledge`, and `acknowledge_external`
//! - `AckResult` and `ExternalAck` coalescing invariants across all four `LocationState`s
//! - Projection order and provenance/lineage preservation

use proptest::prelude::*;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_core::signed_envelope::EnvelopeId;

use id_store::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationState, MAX_LABEL_BYTES, ScopeCursor,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn opt_access_class_strategy() -> impl Strategy<Value = Option<AccessClass>> {
    prop_oneof![
        Just(Some(AccessClass::Public)),
        Just(Some(AccessClass::Scope)),
        Just(Some(AccessClass::StoredUnverified)),
        Just(None),
    ]
}

fn location_state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn make_entry(
    cid_byte: u8,
    loc_idx: u8,
    access_class: Option<AccessClass>,
    state: LocationState,
    observed_at: u64,
) -> Result<LocationEntry, TestCaseError> {
    let content_id = ContentId::new(HashProfile::RawBlake3_256, [cid_byte; 32]);
    let locator = TypedLocator::parse_tagged(&format!("laptop/host-a/files/f-{loc_idx:03}.bin"))
        .map_err(err_case)?;
    let env_id = EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [cid_byte.wrapping_add(1); 32],
    ));
    let (asserted_by, asserted_generation, tombstoned_by) = match access_class {
        Some(_) => (Some(env_id), Some(1), None),
        None => (None, None, Some(env_id)),
    };
    Ok(LocationEntry {
        content_id,
        locator,
        state,
        occurrence_ref: Some(format!("occ-{loc_idx}")),
        source_version_ref: Some(format!("ver-{cid_byte}")),
        observed_at,
        access_class,
        signer: "signer-1".to_owned(),
        asserted_by,
        asserted_generation,
        tombstoned_by,
    })
}

fn expected_visible(
    same_scope: bool,
    public_visible: bool,
    unverified_visible: bool,
    access_class: Option<AccessClass>,
) -> bool {
    match access_class {
        Some(AccessClass::Public) => public_visible || same_scope,
        Some(AccessClass::Scope) | None => same_scope,
        Some(AccessClass::StoredUnverified) => same_scope && unverified_visible,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn scope_authorization_label_bounds_match_max_label_bytes(
        ns_len in 0_usize..=(MAX_LABEL_BYTES + 16),
        tenant_len in 0_usize..=(MAX_LABEL_BYTES + 16),
    ) {
        let ns = "n".repeat(ns_len);
        let tenant = "t".repeat(tenant_len);
        let res = ScopeAuthorization::for_scope(ns, tenant);
        let should_ok = ns_len > 0
            && ns_len <= MAX_LABEL_BYTES
            && tenant_len > 0
            && tenant_len <= MAX_LABEL_BYTES;
        prop_assert_eq!(res.is_ok(), should_ok);

        let anon = ScopeAuthorization::anonymous();
        prop_assert_eq!(anon.namespace_id(), "");
        prop_assert_eq!(anon.tenant_scope(), "");
        prop_assert!(!anon.public_visible());
        prop_assert!(!anon.unverified_visible());
    }

    #[test]
    fn privacy_visibility_matrix_exact_equivalence(
        same_scope in any::<bool>(),
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
        access_class in opt_access_class_strategy(),
        state in location_state_strategy(),
    ) {
        let entry = make_entry(7, 1, access_class, state, 1_700_000_000)?;
        let index = LocationIndex::from_entries(
            "ns-target",
            "tenant-target",
            ScopeCursor {
                head_generation: None,
                head_snapshot_id: None,
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            None,
            vec![entry.clone()],
        )
        .map_err(err_case)?;

        let auth = if same_scope {
            ScopeAuthorization::for_scope("ns-target", "tenant-target").map_err(err_case)?
        } else {
            ScopeAuthorization::for_scope("ns-other", "tenant-other").map_err(err_case)?
        }
        .with_public_visible(public_visible)
        .with_unverified_visible(unverified_visible);

        let expected = expected_visible(same_scope, public_visible, unverified_visible, access_class);
        prop_assert_eq!(auth.is_visible(&index, &entry), expected);

        let view = auth.view(&index);
        prop_assert_eq!(view.visible_len(), usize::from(expected));
        prop_assert_eq!(view.is_visibly_empty(), !expected);
        prop_assert_eq!(view.candidate_count(&entry.content_id), usize::from(expected));
        prop_assert_eq!(view.entry(&entry.content_id, &entry.locator).is_some(), expected);
    }

    #[test]
    fn non_interference_unauthorized_entries_indistinguishable_from_absent(
        same_scope in any::<bool>(),
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
        specs in proptest::collection::vec(
            (0_u8..4_u8, opt_access_class_strategy(), location_state_strategy()),
            1..=10,
        ),
    ) {
        let mut all_entries = Vec::with_capacity(specs.len());
        let mut authorized_only = Vec::with_capacity(specs.len());

        for (idx, (cid_byte, access_class, state)) in specs.into_iter().enumerate() {
            let loc_idx = u8::try_from(idx).map_err(err_case)?;
            let entry = make_entry(cid_byte, loc_idx, access_class, state, 10_000 + u64::from(loc_idx))?;
            if expected_visible(same_scope, public_visible, unverified_visible, access_class) {
                authorized_only.push(entry.clone());
            }
            all_entries.push(entry);
        }

        let full_index = LocationIndex::from_entries(
            "ns-ni",
            "tenant-ni",
            ScopeCursor {
                head_generation: None,
                head_snapshot_id: None,
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            None,
            all_entries.clone(),
        )
        .map_err(err_case)?;
        let filtered_index = LocationIndex::from_entries(
            "ns-ni",
            "tenant-ni",
            ScopeCursor {
                head_generation: None,
                head_snapshot_id: None,
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            None,
            authorized_only,
        )
        .map_err(err_case)?;

        let auth = if same_scope {
            ScopeAuthorization::for_scope("ns-ni", "tenant-ni").map_err(err_case)?
        } else {
            ScopeAuthorization::anonymous()
        }
        .with_public_visible(public_visible)
        .with_unverified_visible(unverified_visible);

        let full_view = auth.view(&full_index);
        let filtered_view = auth.view(&filtered_index);

        prop_assert_eq!(full_view.visible_len(), filtered_view.visible_len());
        prop_assert_eq!(full_view.is_visibly_empty(), filtered_view.is_visibly_empty());
        prop_assert_eq!(full_view.projection(), filtered_view.projection());

        for cid_byte in 0_u8..4_u8 {
            let cid = ContentId::new(HashProfile::RawBlake3_256, [cid_byte; 32]);
            prop_assert_eq!(full_view.candidate_count(&cid), filtered_view.candidate_count(&cid));
            prop_assert_eq!(full_view.candidates(&cid), filtered_view.candidates(&cid));
        }

        for entry in &all_entries {
            prop_assert_eq!(
                full_view.entry(&entry.content_id, &entry.locator),
                filtered_view.entry(&entry.content_id, &entry.locator)
            );
            prop_assert_eq!(
                full_view.acknowledge(&entry.content_id, &entry.locator),
                filtered_view.acknowledge(&entry.content_id, &entry.locator)
            );
            prop_assert_eq!(
                full_view.acknowledge_external(&entry.content_id, &entry.locator),
                filtered_view.acknowledge_external(&entry.content_id, &entry.locator)
            );
        }
    }

    #[test]
    fn acknowledge_and_external_ack_coalescing_invariants(
        same_scope in any::<bool>(),
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
        access_class in opt_access_class_strategy(),
        state in location_state_strategy(),
    ) {
        let entry = make_entry(9, 2, access_class, state, 42_000)?;
        let index = LocationIndex::from_entries(
            "ns-ack",
            "tenant-ack",
            ScopeCursor {
                head_generation: None,
                head_snapshot_id: None,
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            None,
            vec![entry.clone()],
        )
        .map_err(err_case)?;

        let auth = if same_scope {
            ScopeAuthorization::for_scope("ns-ack", "tenant-ack").map_err(err_case)?
        } else {
            ScopeAuthorization::anonymous()
        }
        .with_public_visible(public_visible)
        .with_unverified_visible(unverified_visible);

        let view = auth.view(&index);
        let visible = expected_visible(same_scope, public_visible, unverified_visible, access_class);
        let internal = view.acknowledge(&entry.content_id, &entry.locator);
        let external = view.acknowledge_external(&entry.content_id, &entry.locator);

        let expected_internal = if !visible {
            AckResult::NotPresent
        } else {
            match state {
                LocationState::Fresh => AckResult::VerifiedPresent,
                LocationState::Unverified => AckResult::Indeterminate,
                LocationState::Stale | LocationState::Deleted => AckResult::NotPresent,
            }
        };
        prop_assert_eq!(internal, expected_internal);

        let expected_external = match expected_internal {
            AckResult::VerifiedPresent => ExternalAck::VerifiedPresent,
            AckResult::NotPresent | AckResult::Indeterminate => ExternalAck::NotVerifiedPresent,
        };
        prop_assert_eq!(external, expected_external);
    }

    #[test]
    fn projection_preserves_key_order_and_provenance(
        specs in proptest::collection::vec(
            (0_u8..5_u8, opt_access_class_strategy(), location_state_strategy(), any::<u64>()),
            1..=8,
        ),
    ) {
        let mut entries = Vec::with_capacity(specs.len());
        for (idx, (cid_byte, access_class, state, observed_at)) in specs.into_iter().enumerate() {
            let loc_idx = u8::try_from(idx).map_err(err_case)?;
            entries.push(make_entry(cid_byte, loc_idx, access_class, state, observed_at)?);
        }

        let index = LocationIndex::from_entries(
            "ns-proj",
            "tenant-proj",
            ScopeCursor {
                head_generation: None,
                head_snapshot_id: None,
                last_tombstone_basis: None,
                last_tombstone_sequence: None,
            },
            None,
            entries,
        )
        .map_err(err_case)?;

        let auth = ScopeAuthorization::for_scope("ns-proj", "tenant-proj").map_err(err_case)?;
        let view = auth.view(&index);
        let proj = view.projection();
        let iter_entries: Vec<LocationEntry> = view.visible_entries().cloned().collect();

        prop_assert_eq!(&proj, &iter_entries);
        prop_assert_eq!(view.visible_len(), proj.len());
        prop_assert_eq!(view.is_visibly_empty(), proj.is_empty());

        for item in &proj {
            let fetched = view
                .entry(&item.content_id, &item.locator)
                .ok_or_else(|| TestCaseError::fail("projected entry must be retrievable"))?;
            prop_assert_eq!(fetched, item);
        }
    }
}
