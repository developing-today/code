//! Property-based audit tests for `id_store::location_policy` (slice 114344).
//!
//! Validates `ScopeAuthorization::for_scope` label-length boundaries, the full
//! four-class visibility truth table (`Public`, `Scope`, `StoredUnverified`,
//! tombstone `None`) across same-scope, cross-scope, and anonymous callers,
//! and empty-view acknowledgement invariants.
//!
//! Refs #9083, #9115, #10271, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationState, MAX_LABEL_BYTES,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use proptest::prelude::*;

fn make_entry(
    digest: [u8; 32],
    state: LocationState,
    access_class: Option<AccessClass>,
) -> LocationEntry {
    LocationEntry {
        content_id: ContentId::new(HashProfile::RawBlake3_256, digest),
        locator: TypedLocator::parse_tagged("laptop/local/blobs/audit").unwrap(),
        state,
        occurrence_ref: None,
        source_version_ref: None,
        observed_at: 1_700_000_000,
        access_class,
        signer: "signer-114344".to_owned(),
        asserted_by: None,
        asserted_generation: None,
        tombstoned_by: None,
    }
}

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

proptest! {
    #[test]
    fn for_scope_enforces_exact_label_length_bounds(
        ns_len in 1usize..=MAX_LABEL_BYTES,
        tenant_len in 1usize..=MAX_LABEL_BYTES,
        extra in 1usize..=32usize,
    ) {
        let ns = "n".repeat(ns_len);
        let tenant = "t".repeat(tenant_len);
        let auth = ScopeAuthorization::for_scope(ns.clone(), tenant.clone()).unwrap();
        prop_assert_eq!(auth.namespace_id(), ns.as_str());
        prop_assert_eq!(auth.tenant_scope(), tenant.as_str());
        prop_assert!(!auth.public_visible());
        prop_assert!(auth.unverified_visible());

        // Empty labels fail closed.
        prop_assert!(ScopeAuthorization::for_scope("", tenant.clone()).is_err());
        prop_assert!(ScopeAuthorization::for_scope(ns.clone(), "").is_err());

        // Overlong labels (> MAX_LABEL_BYTES) fail closed.
        let over = "x".repeat(MAX_LABEL_BYTES + extra);
        prop_assert!(ScopeAuthorization::for_scope(over.clone(), tenant).is_err());
        prop_assert!(ScopeAuthorization::for_scope(ns, over).is_err());
    }

    #[test]
    fn visibility_truth_table_holds_for_scoped_and_anonymous_callers(
        idx_ns in "[a-z][a-z0-9-]{1,8}",
        idx_tenant in "[a-z][a-z0-9-]{1,8}",
        caller_ns in "[a-z][a-z0-9-]{1,8}",
        caller_tenant in "[a-z][a-z0-9-]{1,8}",
        public_visible in any::<bool>(),
        unverified_visible in any::<bool>(),
        access_class in arb_access_class(),
        state in arb_state(),
        digest in prop::array::uniform32(any::<u8>()),
    ) {
        let index = LocationIndex::new(idx_ns.clone(), idx_tenant.clone()).unwrap();
        let entry = make_entry(digest, state, access_class);

        let same_scope = caller_ns == idx_ns && caller_tenant == idx_tenant;
        let scoped = ScopeAuthorization::for_scope(caller_ns, caller_tenant)
            .unwrap()
            .with_public_visible(public_visible)
            .with_unverified_visible(unverified_visible);

        let expected_scoped = match access_class {
            Some(AccessClass::Public) => public_visible || same_scope,
            Some(AccessClass::Scope) | None => same_scope,
            Some(AccessClass::StoredUnverified) => same_scope && unverified_visible,
        };
        prop_assert_eq!(scoped.is_visible(&index, &entry), expected_scoped);

        // Anonymous callers never match any non-empty index scope: they can see
        // ONLY Public entries when public_visible is explicitly enabled.
        let anon = ScopeAuthorization::anonymous()
            .with_public_visible(public_visible)
            .with_unverified_visible(unverified_visible);
        let expected_anon = matches!(access_class, Some(AccessClass::Public)) && public_visible;
        prop_assert_eq!(anon.is_visible(&index, &entry), expected_anon);

        // Empty index view always reports empty and NotPresent / NotVerifiedPresent.
        let view = scoped.view(&index);
        prop_assert!(view.is_visibly_empty());
        prop_assert_eq!(view.visible_len(), 0);
        prop_assert_eq!(view.candidate_count(&entry.content_id), 0);
        prop_assert_eq!(view.acknowledge(&entry.content_id, &entry.locator), AckResult::NotPresent);
        prop_assert_eq!(
            view.acknowledge_external(&entry.content_id, &entry.locator),
            ExternalAck::NotVerifiedPresent
        );
    }
}
