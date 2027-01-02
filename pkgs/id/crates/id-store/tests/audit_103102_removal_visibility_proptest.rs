//! Property-based invariants for `id_store::removal_visibility`
//! (audit batch `103102`, 2026-12-28T10:31:02Z).
//!
//! Covers:
//! - Exact policy oracle: `Visibility::Hidden` iff `concurrent_with_removal && hide.is_some()`,
//!   completely independent of `MembershipState` (`Active` vs `Voided`) and `ContentKind`.
//! - `RemovalVisibility::kept()` constructor defaults (`concurrent_with_removal == true`,
//!   `hide == None`, `is_visible() == true`).
//! - Serde JSON round-trip preservation of equality, `skip_serializing_if` omission of
//!   `hide: None`, and `deny_unknown_fields` rejection on both `RemovalVisibility` and
//!   `HideDirective`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn arb_kind() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn arb_membership() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

fn arb_hide() -> impl Strategy<Value = Option<HideDirective>> {
    proptest::option::of(
        ("[a-zA-Z0-9_-]{1,24}", "[a-zA-Z0-9 _.-]{1,48}")
            .prop_map(|(issued_by, reason)| HideDirective { issued_by, reason }),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn visibility_oracle_depends_solely_on_concurrency_and_explicit_hide(
        content_id in "[a-zA-Z0-9_-]{1,32}",
        kind in arb_kind(),
        concurrent_with_removal in any::<bool>(),
        membership in arb_membership(),
        hide in arb_hide(),
    ) {
        let rec = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal,
            membership,
            hide,
        };
        let expected = if rec.concurrent_with_removal && rec.hide.is_some() {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        prop_assert_eq!(rec.visibility(), expected);
        prop_assert_eq!(rec.is_visible(), expected == Visibility::Visible);

        // Flipping membership state never alters visibility.
        let mut flipped = rec.clone();
        flipped.membership = match rec.membership {
            MembershipState::Active => MembershipState::Voided,
            MembershipState::Voided => MembershipState::Active,
        };
        prop_assert_eq!(flipped.visibility(), rec.visibility());
    }

    #[test]
    fn kept_constructor_and_serde_roundtrip_preserve_visibility_and_reject_unknown_fields(
        content_id in "[a-zA-Z0-9_-]{1,32}",
        kind in arb_kind(),
        membership in arb_membership(),
        hide in arb_hide(),
        extra_key in "extra_[a-z]{1,10}",
    ) {
        let kept = RemovalVisibility::kept(content_id.clone(), kind, membership);
        prop_assert!(kept.concurrent_with_removal);
        prop_assert!(kept.hide.is_none());
        prop_assert!(kept.is_visible());

        // `hide: None` is omitted from serialized JSON.
        let kept_json = serde_json::to_string(&kept).unwrap();
        prop_assert!(!kept_json.contains("\"hide\""));
        let kept_back: RemovalVisibility = serde_json::from_str(&kept_json).unwrap();
        prop_assert_eq!(kept_back, kept);

        let rec = RemovalVisibility {
            content_id,
            kind,
            concurrent_with_removal: true,
            membership,
            hide,
        };
        let mut val = serde_json::to_value(&rec).unwrap();
        let decoded: RemovalVisibility = serde_json::from_value(val.clone()).unwrap();
        prop_assert_eq!(decoded.visibility(), rec.visibility());
        prop_assert_eq!(decoded, rec.clone());

        // Unknown field on RemovalVisibility is rejected by #[serde(deny_unknown_fields)].
        val.as_object_mut()
            .unwrap()
            .insert(extra_key.clone(), serde_json::json!(123));
        prop_assert!(serde_json::from_value::<RemovalVisibility>(val).is_err());

        // Unknown field on HideDirective is also rejected.
        if let Some(dir) = rec.hide {
            let mut dval = serde_json::to_value(&dir).unwrap();
            dval.as_object_mut()
                .unwrap()
                .insert(extra_key, serde_json::json!("unexpected"));
            prop_assert!(serde_json::from_value::<HideDirective>(dval).is_err());
        }
    }
}
