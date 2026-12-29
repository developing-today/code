//! Property-based audit suite for [`id_store::location_policy`] (#10271, #9115, #4405).
//!
//! Validates query-time privacy invariants over populated [`LocationIndex`] instances:
//! 1. View projection, iterator, and candidate-count consistency across all
//!    authorization grant combinations with state/access-class preservation (A-9115.2).
//! 2. Zero-leakage indistinguishability: adding arbitrary unauthorized entries
//!    leaves every view output (`visible_len`, `projection`, `candidates`,
//!    `candidate_count`, `entry`, `acknowledge`, `acknowledge_external`) identical.
//! 3. Full internal [`AckResult`] and coalesced [`ExternalAck`] matrix (A-9115.1).
//! 4. Grant monotonicity under widening and anonymous `unverified_visible` isolation.
//! 5. Multi-byte UTF-8 `MAX_LABEL_BYTES` boundary checks and swapped-scope isolation.

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationState, MAX_LABEL_BYTES, ScopeCursor,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use proptest::prelude::*;

fn arb_access_class() -> impl Strategy<Value = Option<AccessClass>> {
    prop_oneof![
        Just(Some(AccessClass::Public)),
        Just(Some(AccessClass::Scope)),
        Just(Some(AccessClass::StoredUnverified)),
        Just(None),
    ]
}

fn arb_state() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

const fn empty_cursor() -> ScopeCursor {
    ScopeCursor {
        head_generation: None,
        head_snapshot_id: None,
        last_tombstone_basis: None,
        last_tombstone_sequence: None,
    }
}

fn make_content_id(tag: u8) -> ContentId {
    let mut digest = [0u8; 32];
    digest[0] = tag;
    digest[31] = tag.wrapping_mul(37).wrapping_add(11);
    ContentId::new(HashProfile::RawBlake3_256, digest)
}

fn make_locator(slot: u16) -> Result<TypedLocator, TestCaseError> {
    let raw = format!("laptop/local/blobs/slot-{slot:04}");
    TypedLocator::parse_tagged(&raw)
        .map_err(|err| TestCaseError::fail(format!("locator parse failed: {err:?}")))
}

fn make_entry(
    content_tag: u8,
    slot: u16,
    state: LocationState,
    access_class: Option<AccessClass>,
) -> Result<LocationEntry, TestCaseError> {
    Ok(LocationEntry {
        content_id: make_content_id(content_tag),
        locator: make_locator(slot)?,
        state,
        occurrence_ref: None,
        source_version_ref: None,
        observed_at: 1_700_000_000 + u64::from(slot),
        access_class,
        signer: format!("signer-{slot}"),
        asserted_by: None,
        asserted_generation: None,
        tombstoned_by: None,
    })
}

fn build_index(
    ns: &str,
    tenant: &str,
    entries: Vec<LocationEntry>,
) -> Result<LocationIndex, TestCaseError> {
    LocationIndex::from_entries(ns, tenant, empty_cursor(), None, entries)
        .map_err(|err| TestCaseError::fail(format!("from_entries failed: {err:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_authorized_view_projection_and_count_consistency(
        specs in prop::collection::vec((0u8..4, arb_state(), arb_access_class()), 0..=16),
        caller_kind in 0u8..4,
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
    ) {
        let mut entries = Vec::with_capacity(specs.len());
        for (idx, (content_tag, state, access_class)) in specs.into_iter().enumerate() {
            let slot = u16::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            entries.push(make_entry(content_tag, slot, state, access_class)?);
        }
        let index = build_index("ns-alpha", "tenant-one", entries)?;

        let auth = match caller_kind {
            0 => ScopeAuthorization::for_scope("ns-alpha", "tenant-one"),
            1 => ScopeAuthorization::for_scope("ns-beta", "tenant-one"),
            2 => ScopeAuthorization::for_scope("ns-alpha", "tenant-two"),
            _ => Ok(ScopeAuthorization::anonymous()),
        }
        .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err:?}")))?
        .with_public_visible(public_visible)
        .with_unverified_visible(unverified_visible);

        let view = auth.view(&index);
        let projection = view.projection();
        let iter_entries: Vec<LocationEntry> = view.visible_entries().cloned().collect();

        prop_assert_eq!(&projection, &iter_entries);
        prop_assert_eq!(view.visible_len(), projection.len());
        prop_assert_eq!(view.is_visibly_empty(), projection.is_empty());

        for entry in &projection {
            prop_assert!(auth.is_visible(&index, entry));
            let fetched = view.entry(&entry.content_id, &entry.locator);
            prop_assert_eq!(fetched, Some(entry));
        }

        let mut total_candidates = 0usize;
        for tag in 0u8..4 {
            let cid = make_content_id(tag);
            let candidates = view.candidates(&cid);
            prop_assert_eq!(view.candidate_count(&cid), candidates.len());
            total_candidates += candidates.len();
            for candidate in candidates {
                prop_assert_eq!(candidate.content_id, cid);
                prop_assert!(auth.is_visible(&index, candidate));
            }
        }
        prop_assert_eq!(total_candidates, view.visible_len());
    }

    #[test]
    fn prop_unauthorized_entries_indistinguishable_from_absent(
        specs in prop::collection::vec((0u8..4, arb_state(), arb_access_class()), 1..=16),
        same_scope in any::<bool>(),
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
    ) {
        let mut all_entries = Vec::with_capacity(specs.len());
        for (idx, (content_tag, state, access_class)) in specs.into_iter().enumerate() {
            let slot = u16::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            all_entries.push(make_entry(content_tag, slot, state, access_class)?);
        }

        let full_index = build_index("ns-prod", "tenant-a", all_entries.clone())?;
        let auth = if same_scope {
            ScopeAuthorization::for_scope("ns-prod", "tenant-a")
        } else {
            ScopeAuthorization::for_scope("ns-other", "tenant-b")
        }
        .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err:?}")))?
        .with_public_visible(public_visible)
        .with_unverified_visible(unverified_visible);

        let visible_only: Vec<LocationEntry> = all_entries
            .iter()
            .filter(|entry| auth.is_visible(&full_index, entry))
            .cloned()
            .collect();
        let filtered_index = build_index("ns-prod", "tenant-a", visible_only)?;

        let full_view = auth.view(&full_index);
        let filtered_view = auth.view(&filtered_index);

        prop_assert_eq!(full_view.visible_len(), filtered_view.visible_len());
        prop_assert_eq!(full_view.is_visibly_empty(), filtered_view.is_visibly_empty());
        prop_assert_eq!(full_view.projection(), filtered_view.projection());

        for tag in 0u8..4 {
            let cid = make_content_id(tag);
            prop_assert_eq!(
                full_view.candidate_count(&cid),
                filtered_view.candidate_count(&cid)
            );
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
    fn prop_acknowledge_and_external_coalescing_matrix(
        content_tag in 0u8..8,
        state in arb_state(),
        access_class in arb_access_class(),
        same_scope in any::<bool>(),
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
    ) {
        let entry = make_entry(content_tag, 0, state, access_class)?;
        let index = build_index("ns-ack", "tenant-ack", vec![entry.clone()])?;

        let auth = if same_scope {
            ScopeAuthorization::for_scope("ns-ack", "tenant-ack")
                .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err:?}")))?
        } else {
            ScopeAuthorization::anonymous()
        }
        .with_public_visible(public_visible)
        .with_unverified_visible(unverified_visible);

        let view = auth.view(&index);
        let visible = auth.is_visible(&index, &entry);
        let ack = view.acknowledge(&entry.content_id, &entry.locator);
        let ext = view.acknowledge_external(&entry.content_id, &entry.locator);

        let expected_ack = if !visible {
            AckResult::NotPresent
        } else {
            match state {
                LocationState::Fresh => AckResult::VerifiedPresent,
                LocationState::Unverified => AckResult::Indeterminate,
                LocationState::Stale | LocationState::Deleted => AckResult::NotPresent,
            }
        };
        let expected_ext = match expected_ack {
            AckResult::VerifiedPresent => ExternalAck::VerifiedPresent,
            AckResult::NotPresent | AckResult::Indeterminate => ExternalAck::NotVerifiedPresent,
        };

        prop_assert_eq!(ack, expected_ack);
        prop_assert_eq!(ext, expected_ext);
    }

    #[test]
    fn prop_grant_monotonicity_and_anonymous_unverified_isolation(
        specs in prop::collection::vec((0u8..4, arb_state(), arb_access_class()), 1..=12),
        same_scope in any::<bool>(),
    ) {
        let mut entries = Vec::with_capacity(specs.len());
        for (idx, (content_tag, state, access_class)) in specs.into_iter().enumerate() {
            let slot = u16::try_from(idx)
                .map_err(|err| TestCaseError::fail(format!("u16 conversion failed: {err}")))?;
            entries.push(make_entry(content_tag, slot, state, access_class)?);
        }
        let index = build_index("ns-mono", "tenant-mono", entries)?;

        let base = if same_scope {
            ScopeAuthorization::for_scope("ns-mono", "tenant-mono")
                .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err:?}")))?
                .with_public_visible(false)
                .with_unverified_visible(false)
        } else {
            ScopeAuthorization::anonymous()
        };
        let widened_pub = base.clone().with_public_visible(true);
        let widened_unv = base.clone().with_unverified_visible(true);
        let widened_both = base
            .clone()
            .with_public_visible(true)
            .with_unverified_visible(true);

        let v_base = base.view(&index);
        let v_pub = widened_pub.view(&index);
        let v_unv = widened_unv.view(&index);
        let v_both = widened_both.view(&index);

        prop_assert!(v_base.visible_len() <= v_pub.visible_len());
        prop_assert!(v_base.visible_len() <= v_unv.visible_len());
        prop_assert!(v_pub.visible_len() <= v_both.visible_len());
        prop_assert!(v_unv.visible_len() <= v_both.visible_len());

        for entry in v_base.visible_entries() {
            prop_assert!(v_both.entry(&entry.content_id, &entry.locator).is_some());
            prop_assert_eq!(
                v_base.acknowledge(&entry.content_id, &entry.locator),
                v_both.acknowledge(&entry.content_id, &entry.locator)
            );
        }

        // Anonymous caller with unverified_visible=true must still never see StoredUnverified.
        let anon_unv = ScopeAuthorization::anonymous().with_unverified_visible(true);
        let v_anon_unv = anon_unv.view(&index);
        prop_assert!(v_anon_unv.is_visibly_empty());
    }

    #[test]
    fn prop_utf8_byte_length_bounds_and_swapped_scope_isolation(
        two_byte_chars in 1usize..=MAX_LABEL_BYTES,
        ns_suffix in 1u16..500,
        delta in 1u16..500,
    ) {
        // Each 'é' is 2 UTF-8 bytes; check_label must enforce byte length <= MAX_LABEL_BYTES.
        let label = "é".repeat(two_byte_chars);
        let byte_len = label.len();
        let res = ScopeAuthorization::for_scope(label, "valid-tenant");
        if byte_len <= MAX_LABEL_BYTES {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(res.is_err());
        }

        // Swapped (namespace, tenant) must never match (tenant, namespace) when distinct.
        let ns = format!("id-ns-{ns_suffix}");
        let tenant = format!("id-ns-{}", ns_suffix + delta);
        let scope_entry = make_entry(1, 0, LocationState::Fresh, Some(AccessClass::Scope))?;
        let index = build_index(&ns, &tenant, vec![scope_entry.clone()])?;

        let swapped = ScopeAuthorization::for_scope(tenant, ns)
            .map_err(|err| TestCaseError::fail(format!("for_scope failed: {err:?}")))?;
        let view = swapped.view(&index);
        prop_assert!(!swapped.is_visible(&index, &scope_entry));
        prop_assert!(view.is_visibly_empty());
        prop_assert_eq!(
            view.acknowledge(&scope_entry.content_id, &scope_entry.locator),
            AckResult::NotPresent
        );
    }
}
