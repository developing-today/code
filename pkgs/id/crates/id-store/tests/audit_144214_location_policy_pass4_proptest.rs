//! Pass 4 property-based audit suite for `id_store::location_policy` (run `144214`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T14:42:14Z
//! - Local timestamp: 2026-12-30T08:42:14-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T14:42:14Z|2026-12-30T08:42:14-06:00`
//! - Refs: #10271, #9083, #9115
//!
//! Invariants covered:
//! 1. `ScopeAuthorization::for_scope` accepts valid labels (1..=MAX_LABEL_BYTES), sets default
//!    grants (`public_visible == false`, `unverified_visible == true`), and rejects empty or
//!    oversized labels fail-closed with `LocationIndexError::Field`.
//! 2. `ScopeAuthorization::anonymous()` has empty scope and both grants disabled by default;
//!    `with_public_visible` and `with_unverified_visible` toggle grants independently.
//! 3. Empty `LocationIndex` views return `is_visibly_empty() == true`, zero counts, empty
//!    projections, `AckResult::NotPresent`, and `ExternalAck::NotVerifiedPresent` for both
//!    scoped and anonymous callers.

use id_core::id_shape::{ContentId, HashProfile};
use id_core::location_ref::TypedLocator;
use id_store::location_index::{LocationIndex, LocationIndexError, MAX_LABEL_BYTES};
use id_store::location_policy::{AckResult, ExternalAck, ScopeAuthorization};
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._:/-]{0,23}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_scope_authorization_defaults_and_builder_toggles(
        ns in label_strategy(),
        tenant in label_strategy(),
        pub_flag in any::<bool>(),
        unv_flag in any::<bool>(),
    ) {
        let auth = ScopeAuthorization::for_scope(ns.clone(), tenant.clone()).map_err(err_case)?;
        prop_assert_eq!(auth.namespace_id(), ns.as_str());
        prop_assert_eq!(auth.tenant_scope(), tenant.as_str());
        prop_assert!(!auth.public_visible());
        prop_assert!(auth.unverified_visible());

        let configured = auth
            .with_public_visible(pub_flag)
            .with_unverified_visible(unv_flag);
        prop_assert_eq!(configured.public_visible(), pub_flag);
        prop_assert_eq!(configured.unverified_visible(), unv_flag);

        let anon = ScopeAuthorization::anonymous();
        prop_assert_eq!(anon.namespace_id(), "");
        prop_assert_eq!(anon.tenant_scope(), "");
        prop_assert!(!anon.public_visible());
        prop_assert!(!anon.unverified_visible());
    }

    #[test]
    fn prop_scope_authorization_rejects_empty_and_overlong_labels(
        valid in label_strategy(),
        extra in 1usize..=24usize,
        bad_ns in any::<bool>(),
        oversize in any::<bool>(),
    ) {
        let bad = if oversize {
            "z".repeat(MAX_LABEL_BYTES + extra)
        } else {
            String::new()
        };
        let res = if bad_ns {
            ScopeAuthorization::for_scope(bad, valid)
        } else {
            ScopeAuthorization::for_scope(valid, bad)
        };
        prop_assert!(matches!(res, Err(LocationIndexError::Field { .. })), "expected a field refusal");
    }

    #[test]
    fn prop_empty_index_authorized_view_returns_absent_invariants(
        ns_a in label_strategy(),
        ns_b in label_strategy(),
        tenant in label_strategy(),
        digest in any::<[u8; 32]>(),
        suffix in "[a-z0-9]{4,14}",
    ) {
        let index = LocationIndex::new(ns_a.clone(), tenant.clone()).map_err(err_case)?;
        let cid = ContentId::new(HashProfile::RawBlake3_256, digest);
        let locator =
            TypedLocator::parse_tagged(&format!("laptop/local/tmp/{suffix}")).map_err(err_case)?;

        let own_scope = ScopeAuthorization::for_scope(ns_a, tenant.clone()).map_err(err_case)?;
        let other_scope = ScopeAuthorization::for_scope(ns_b, tenant).map_err(err_case)?;
        let anon_pub = ScopeAuthorization::anonymous().with_public_visible(true);

        for auth in [&own_scope, &other_scope, &anon_pub] {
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
