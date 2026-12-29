#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::location_policy` (`ScopeAuthorization`,
//! `AuthorizedLocations`, `AckResult`, and `ExternalAck`).

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::{LocatorKind, TypedLocator};
use id_store::location_index::{LocationIndex, LocationIndexError, MAX_LABEL_BYTES};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use proptest::prelude::*;

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}".prop_map(String::from)
}

proptest! {
    #[test]
    fn for_scope_accepts_valid_labels_and_sets_defaults(
        ns in label_strategy(),
        tenant in label_strategy(),
    ) {
        let auth = ScopeAuthorization::for_scope(ns.clone(), tenant.clone()).unwrap();
        prop_assert_eq!(auth.namespace_id(), ns.as_str());
        prop_assert_eq!(auth.tenant_scope(), tenant.as_str());
        prop_assert!(!auth.public_visible());
        prop_assert!(auth.unverified_visible());

        let widened = auth.clone().with_public_visible(true).with_unverified_visible(false);
        prop_assert!(widened.public_visible());
        prop_assert!(!widened.unverified_visible());
    }

    #[test]
    fn for_scope_rejects_empty_or_overlong_labels(
        valid in label_strategy(),
        extra in 1usize..32,
        bad_ns in any::<bool>(),
        too_long in any::<bool>(),
    ) {
        let bad = if too_long {
            "x".repeat(MAX_LABEL_BYTES + extra)
        } else {
            String::new()
        };
        let res = if bad_ns {
            ScopeAuthorization::for_scope(bad, valid)
        } else {
            ScopeAuthorization::for_scope(valid, bad)
        };
        prop_assert!(matches!(res, Err(LocationIndexError::Field { .. })), "expected Err");
    }

    #[test]
    fn empty_index_view_returns_empty_and_not_present_acks(
        ns in label_strategy(),
        tenant in label_strategy(),
        digest in any::<[u8; 32]>(),
        loc_suffix in "[a-z0-9]{4,12}",
    ) {
        let index = LocationIndex::new(ns.clone(), tenant.clone()).unwrap();
        let cid = ContentId::new(HashProfile::RawBlake3_256, digest);
        let locator = TypedLocator::new(LocatorKind::LocalPath, format!("/tmp/{loc_suffix}"))
            .unwrap();

        let scoped = ScopeAuthorization::for_scope(ns, tenant).unwrap();
        let anon = ScopeAuthorization::anonymous().with_public_visible(true);

        for auth in [&scoped, &anon] {
            let view = auth.view(&index);
            prop_assert!(view.is_visibly_empty());
            prop_assert_eq!(view.visible_len(), 0);
            prop_assert_eq!(view.candidate_count(&cid), 0);
            prop_assert!(view.candidates(&cid).is_empty());
            prop_assert!(view.projection().is_empty());
            prop_assert_eq!(view.entry(&cid, &locator), None);
            prop_assert_eq!(view.acknowledge(&cid, &locator), AckResult::NotPresent);
            prop_assert_eq!(
                view.acknowledge_external(&cid, &locator),
                ExternalAck::NotVerifiedPresent
            );
        }
    }
}
