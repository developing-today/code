//! Property-based audit suite for `id_store::location_policy` (run 003534).
//!
//! Audited module: `pkgs/id/crates/id-store/src/location_policy.rs`
//! Refs #10271, #9115, #9083, #4405, #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{
    AccessClass, LocationEntry, LocationIndex, LocationIndexError, LocationState, MAX_LABEL_BYTES,
};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use proptest::prelude::*;

fn sample_entry(access_class: Option<AccessClass>, state: LocationState) -> LocationEntry {
    LocationEntry {
        content_id: ContentId::new(HashProfile::RawBlake3_256, [0x42; 32]),
        locator: TypedLocator::parse_tagged("laptop/host/tmp/sample.bin").expect("valid locator"),
        state,
        occurrence_ref: None,
        source_version_ref: None,
        observed_at: 1,
        access_class,
        signer: "test-signer".to_owned(),
        asserted_by: None,
        asserted_generation: None,
        tombstoned_by: None,
    }
}

fn access_class_strategy() -> impl Strategy<Value = Option<AccessClass>> {
    prop_oneof![
        Just(Some(AccessClass::Public)),
        Just(Some(AccessClass::Scope)),
        Just(Some(AccessClass::StoredUnverified)),
        Just(None),
    ]
}

fn state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ScopeAuthorization::for_scope` accepts labels in `1..=MAX_LABEL_BYTES`
    /// and rejects empty or over-long labels for either field.
    #[test]
    fn for_scope_label_length_boundaries(
        ns_len in 0usize..=(MAX_LABEL_BYTES + 8),
        tenant_len in 0usize..=(MAX_LABEL_BYTES + 8),
    ) {
        let ns = "n".repeat(ns_len);
        let tenant = "t".repeat(tenant_len);
        let res = ScopeAuthorization::for_scope(ns.clone(), tenant.clone());

        let valid_ns = (1..=MAX_LABEL_BYTES).contains(&ns_len);
        let valid_tenant = (1..=MAX_LABEL_BYTES).contains(&tenant_len);

        if valid_ns && valid_tenant {
            let auth = res.expect("valid scope labels");
            prop_assert_eq!(auth.namespace_id(), ns.as_str());
            prop_assert_eq!(auth.tenant_scope(), tenant.as_str());
            prop_assert!(!auth.public_visible());
            prop_assert!(auth.unverified_visible());
        } else {
            let err = res.unwrap_err();
            let expected_field = if !valid_ns { "namespace" } else { "tenant_scope" };
            let matched = matches!(
                err,
                LocationIndexError::Field { field, .. } if field == expected_field
            );
            prop_assert!(matched);
        }
    }

    /// `is_visible` matches the exact privacy matrix across same-scope, cross-scope,
    /// and anonymous callers for every `AccessClass` and `LocationState`.
    #[test]
    fn visibility_matrix_matches_privacy_rule(
        ns in "[a-z0-9_-]{1,12}",
        tenant in "[a-z0-9_-]{1,12}",
        other_ns in "[a-z0-9_-]{1,12}",
        other_tenant in "[a-z0-9_-]{1,12}",
        public_grant in any::<bool>(),
        unverified_grant in any::<bool>(),
        access_class in access_class_strategy(),
        state in state_strategy(),
    ) {
        let index = LocationIndex::new(ns.clone(), tenant.clone()).expect("valid index");
        let entry = sample_entry(access_class, state);

        // 1. Same-scope caller
        let same_auth = ScopeAuthorization::for_scope(ns.clone(), tenant.clone())
            .expect("valid scope")
            .with_public_visible(public_grant)
            .with_unverified_visible(unverified_grant);
        let expected_same = match access_class {
            Some(AccessClass::Public | AccessClass::Scope) | None => true,
            Some(AccessClass::StoredUnverified) => unverified_grant,
        };
        prop_assert_eq!(same_auth.is_visible(&index, &entry), expected_same);

        // 2. Arbitrary other-scope caller
        let other_auth = ScopeAuthorization::for_scope(other_ns.clone(), other_tenant.clone())
            .expect("valid other scope")
            .with_public_visible(public_grant)
            .with_unverified_visible(unverified_grant);
        let covers = other_ns == ns && other_tenant == tenant;
        let expected_other = match access_class {
            Some(AccessClass::Public) => public_grant || covers,
            Some(AccessClass::Scope) | None => covers,
            Some(AccessClass::StoredUnverified) => covers && unverified_grant,
        };
        prop_assert_eq!(other_auth.is_visible(&index, &entry), expected_other);

        // 3. Anonymous caller never covers a real scope
        let anon = ScopeAuthorization::anonymous()
            .with_public_visible(public_grant)
            .with_unverified_visible(unverified_grant);
        let expected_anon = matches!(access_class, Some(AccessClass::Public)) && public_grant;
        prop_assert_eq!(anon.is_visible(&index, &entry), expected_anon);
    }

    /// Empty `LocationIndex` views consistently report zero counts, empty projection,
    /// `NotPresent` internal ack, and `NotVerifiedPresent` external ack.
    #[test]
    fn empty_index_view_and_ack_invariants(
        ns in "[a-z0-9_-]{1,12}",
        tenant in "[a-z0-9_-]{1,12}",
        digest_byte in any::<u8>(),
        public_grant in any::<bool>(),
        unverified_grant in any::<bool>(),
    ) {
        let index = LocationIndex::new(ns.clone(), tenant.clone()).expect("valid index");
        let auth = ScopeAuthorization::for_scope(ns, tenant)
            .expect("valid scope")
            .with_public_visible(public_grant)
            .with_unverified_visible(unverified_grant);
        let view = auth.view(&index);
        let cid = ContentId::new(HashProfile::RawBlake3_256, [digest_byte; 32]);
        let loc = TypedLocator::parse_tagged("laptop/host/tmp/absent.bin").expect("valid locator");

        prop_assert!(view.is_visibly_empty());
        prop_assert_eq!(view.visible_len(), 0);
        prop_assert!(view.projection().is_empty());
        prop_assert_eq!(view.candidate_count(&cid), 0);
        prop_assert!(view.candidates(&cid).is_empty());
        prop_assert!(view.entry(&cid, &loc).is_none());
        prop_assert_eq!(view.acknowledge(&cid, &loc), AckResult::NotPresent);
        prop_assert_eq!(view.acknowledge_external(&cid, &loc), ExternalAck::NotVerifiedPresent);
    }
}
