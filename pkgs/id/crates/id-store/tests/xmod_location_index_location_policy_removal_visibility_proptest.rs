//! Cross-module property-based tests for `location_index`,
//! `location_policy`, and `removal_visibility` (Refs #4405).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::{R2Locator, TypedLocator};
use id_store::location_index::{AccessClass, LocationIndex, LocationState};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_scope_authorization_builders_and_empty_index_views(
        ns in "[a-z][a-z0-9_-]{1,12}",
        tenant in "[a-z][a-z0-9_-]{1,12}",
        public_vis in any::<bool>(),
        unverified_vis in any::<bool>(),
        seed in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let index = LocationIndex::new(&ns, &tenant).unwrap();
        let auth = ScopeAuthorization::for_scope(&ns, &tenant)
            .unwrap()
            .with_public_visible(public_vis)
            .with_unverified_visible(unverified_vis);

        prop_assert_eq!(auth.namespace_id(), ns.as_str());
        prop_assert_eq!(auth.tenant_scope(), tenant.as_str());
        prop_assert_eq!(auth.public_visible(), public_vis);
        prop_assert_eq!(auth.unverified_visible(), unverified_vis);

        let view = auth.view(&index);
        prop_assert!(view.is_visibly_empty(), "assertion failed");
        prop_assert_eq!(view.visible_len(), 0);
        prop_assert!(view.projection().is_empty(), "assertion failed");

        let cid = ContentId::of_bytes(HashProfile::RawBlake3_256, &seed).unwrap();
        let locator = TypedLocator::from(
            R2Locator::new("acct-1", "bucket-1", "objects/missing").unwrap(),
        );
        prop_assert_eq!(view.candidate_count(&cid), 0);
        prop_assert!(view.candidates(&cid).is_empty(), "assertion failed");
        prop_assert_eq!(view.acknowledge(&cid, &locator), AckResult::NotPresent);
        prop_assert_eq!(
            view.acknowledge_external(&cid, &locator),
            ExternalAck::NotVerifiedPresent
        );

        let anon = ScopeAuthorization::anonymous();
        prop_assert!(!anon.public_visible(), "assertion failed");
        prop_assert!(!anon.unverified_visible(), "assertion failed");
        prop_assert!(anon.view(&index).is_visibly_empty(), "assertion failed");
    }

    #[test]
    fn prop_scope_authorization_rejects_empty_scope_labels(
        valid in "[a-z][a-z0-9_-]{1,12}",
    ) {
        prop_assert!(ScopeAuthorization::for_scope("", &valid).is_err(), "assertion failed");
        prop_assert!(ScopeAuthorization::for_scope(&valid, "").is_err(), "assertion failed");
        prop_assert!(ScopeAuthorization::for_scope("", "").is_err(), "assertion failed");
    }

    #[test]
    fn prop_removal_visibility_depends_solely_on_concurrency_and_explicit_hide(
        content_id in "[a-z0-9_-]{1,24}",
        is_doc in any::<bool>(),
        concurrent in any::<bool>(),
        voided in any::<bool>(),
        has_hide in any::<bool>(),
        issuer in "[a-z0-9_-]{1,12}",
        reason in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let kind = if is_doc {
            ContentKind::Document
        } else {
            ContentKind::Tag
        };
        let membership = if voided {
            MembershipState::Voided
        } else {
            MembershipState::Active
        };

        let kept = RemovalVisibility::kept(&content_id, kind, membership);
        prop_assert_eq!(kept.visibility(), Visibility::Visible);
        prop_assert!(kept.is_visible(), "assertion failed");

        let record = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal: concurrent,
            membership,
            hide: if has_hide {
                Some(HideDirective {
                    issued_by: issuer,
                    reason,
                })
            } else {
                None
            },
        };

        let expected_hidden = concurrent && has_hide;
        prop_assert_eq!(record.visibility() == Visibility::Hidden, expected_hidden);
        prop_assert_eq!(record.is_visible(), !expected_hidden);

        let json = serde_json::to_string(&record).unwrap();
        let decoded: RemovalVisibility = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, record);
    }

    #[test]
    fn prop_location_state_and_access_class_token_roundtrip(
        state_idx in 0usize..4,
        class_idx in 0usize..3,
    ) {
        let states = [
            LocationState::Fresh,
            LocationState::Stale,
            LocationState::Deleted,
            LocationState::Unverified,
        ];
        let classes = [
            AccessClass::Scope,
            AccessClass::StoredUnverified,
            AccessClass::Public,
        ];

        let state = states[state_idx];
        let class = classes[class_idx];
        prop_assert_eq!(LocationState::from_token(state.token()).unwrap(), state);
        prop_assert_eq!(AccessClass::from_token(class.token()).unwrap(), class);
    }
}
