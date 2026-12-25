#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `policy`, `admission`,
//! `read_authority`, and `removal_visibility`.

use id_store::admission::{
    HookId, MAX_ANNOTATION_BYTES_PER_HOOK, MAX_ANNOTATIONS_PER_HOOK, MAX_ANNOTATIONS_TOTAL,
    OperationId,
};
use id_store::notes::{NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use id_store::policy::History;
use id_store::read_authority::{ReadDefaults, ReadLevel, resolve_read};
use id_store::removal_visibility::{
    ContentKind, HideDirective, MembershipState, RemovalVisibility, Visibility,
};
use proptest::prelude::*;

fn arb_history() -> impl Strategy<Value = History> {
    prop_oneof![
        Just(History::Full),
        (1u32..=10_000).prop_map(History::Recent),
        Just(History::FromJoin),
        Just(History::Causal),
    ]
}

fn arb_access() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        any::<[u8; 32]>().prop_map(|user| {
            NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User(user),
                role: NoteRole::Read,
            }])
        }),
    ]
}

fn arb_content_kind() -> impl Strategy<Value = ContentKind> {
    prop_oneof![Just(ContentKind::Document), Just(ContentKind::Tag)]
}

fn arb_membership() -> impl Strategy<Value = MembershipState> {
    prop_oneof![Just(MembershipState::Active), Just(MembershipState::Voided)]
}

proptest! {
    #[test]
    fn policy_history_serde_json_roundtrip(history in arb_history()) {
        let json = serde_json::to_string(&history).unwrap();
        let decoded: History = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, history);
    }

    #[test]
    fn admission_ids_accept_non_empty_and_reject_empty(
        id in "[a-zA-Z0-9._:-]{1,64}",
    ) {
        let op = OperationId::new(id.clone()).unwrap();
        prop_assert_eq!(op.as_str(), id.as_str());
        let hook = HookId::new(id.clone()).unwrap();
        prop_assert_eq!(hook.as_str(), id.as_str());

        prop_assert!(OperationId::new("").is_err());
        prop_assert!(HookId::new("").is_err());
    }

    #[test]
    fn read_authority_precedence_is_strictly_hierarchical(
        object in prop::option::of(arb_access()),
        user_default in prop::option::of(arb_access()),
        server_default in prop::option::of(arb_access()),
    ) {
        let defaults = ReadDefaults {
            user_default: user_default.clone(),
            server_default: server_default.clone(),
        };
        let resolved = resolve_read(object.as_ref(), &defaults);
        if let Some(obj) = object {
            prop_assert_eq!(resolved.level, ReadLevel::Object);
            prop_assert_eq!(resolved.access, obj);
        } else if let Some(u) = user_default {
            prop_assert_eq!(resolved.level, ReadLevel::UserDefault);
            prop_assert_eq!(resolved.access, u);
        } else if let Some(s) = server_default {
            prop_assert_eq!(resolved.level, ReadLevel::ServerConfig);
            prop_assert_eq!(resolved.access, s);
        } else {
            prop_assert_eq!(resolved.level, ReadLevel::Public);
            prop_assert_eq!(resolved.access, NoteAccess::Public);
        }
    }

    #[test]
    fn removal_visibility_hides_only_when_concurrent_and_explicitly_hidden(
        content_id in "[a-z0-9_-]{1,32}",
        kind in arb_content_kind(),
        concurrent_with_removal in any::<bool>(),
        membership in arb_membership(),
        hide_reason in prop::option::of("[a-z ]{1,32}"),
    ) {
        let hide = hide_reason.map(|reason| HideDirective {
            issued_by: "moderator-1".to_owned(),
            reason,
        });
        let rec = RemovalVisibility {
            content_id: content_id.clone(),
            kind,
            concurrent_with_removal,
            membership,
            hide: hide.clone(),
        };

        let expected_hidden = concurrent_with_removal && hide.is_some();
        prop_assert_eq!(rec.visibility() == Visibility::Hidden, expected_hidden);
        prop_assert_eq!(rec.is_visible(), !expected_hidden);

        let kept = RemovalVisibility::kept(content_id, kind, membership);
        prop_assert!(kept.is_visible());
        prop_assert_eq!(kept.visibility(), Visibility::Visible);

        let json = serde_json::to_string(&rec).unwrap();
        let decoded: RemovalVisibility = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, rec);
    }
}

#[test]
fn admission_and_policy_constants_match_contract() {
    assert_eq!(History::default(), History::Full);
    assert_eq!(MAX_ANNOTATIONS_PER_HOOK, 8);
    assert_eq!(MAX_ANNOTATION_BYTES_PER_HOOK, 1024);
    assert_eq!(MAX_ANNOTATIONS_TOTAL, 64);
    assert_eq!(ReadDefaults::none(), ReadDefaults::default());
}
