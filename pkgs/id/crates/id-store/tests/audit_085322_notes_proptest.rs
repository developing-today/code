//! Property-based tests for `id_store::notes` (audit run 2026-12-25T08:53:22Z).
//!
//! Covers `NoteAccess::restrictive_merge` commutativity, associativity, and idempotence,
//! `grants_admin_directly`, `mint_policy_event_id` determinism, `check_note_op` kind
//! matching, and `fold_notes` order-independence and concurrent-head preservation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::notes::{
    AppliedNote, CREATE_KIND, NoteAccess, NoteGrant, NoteOp, NotePrincipal, NoteRole, REVISE_KIND,
    SET_ACCESS_KIND, check_note_op, fold_notes, is_note_kind, mint_policy_event_id,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn test_hash(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

fn doc_ref(seed: u8, size: u64) -> DocumentRef {
    DocumentRef {
        media_type: "text/markdown".to_owned(),
        content: test_hash(seed),
        size,
    }
}

fn role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn principal_strategy() -> impl Strategy<Value = NotePrincipal> {
    prop_oneof![
        (1u8..=5u8).prop_map(|b| NotePrincipal::User([b; 32])),
        (1u8..=5u8).prop_map(|b| NotePrincipal::Group(test_hash(b))),
    ]
}

fn access_strategy() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        proptest::collection::vec(
            (principal_strategy(), role_strategy())
                .prop_map(|(principal, role)| NoteGrant { principal, role }),
            0..=6,
        )
        .prop_map(NoteAccess::Scoped),
    ]
}

#[test]
fn note_kind_predicates_and_content_accessor() {
    assert!(is_note_kind(CREATE_KIND));
    assert!(is_note_kind(REVISE_KIND));
    assert!(is_note_kind(SET_ACCESS_KIND));
    assert!(!is_note_kind("other"));

    let create = NoteOp::Create {
        content: doc_ref(1, 10),
    };
    assert!(create.content().is_some());
    assert!(check_note_op(CREATE_KIND, &create).is_ok());
    assert!(check_note_op(REVISE_KIND, &create).is_err());

    let set_access = NoteOp::SetAccess {
        note: test_hash(1),
        access: NoteAccess::Public,
        parents: Vec::new(),
    };
    assert!(set_access.content().is_none());
    assert!(check_note_op(SET_ACCESS_KIND, &set_access).is_ok());
    assert!(check_note_op(CREATE_KIND, &set_access).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_restrictive_merge_is_commutative_associative_and_public_only_when_both_public(
        a in access_strategy(),
        b in access_strategy(),
        c in access_strategy(),
    ) {
        let ab = a.restrictive_merge(&b);
        let ba = b.restrictive_merge(&a);
        // Normalize via self-merge on left/right since Scoped input may contain unsorted/dup grants.
        let a_norm = a.restrictive_merge(&a);
        let b_norm = b.restrictive_merge(&b);
        let c_norm = c.restrictive_merge(&c);

        prop_assert_eq!(a_norm.restrictive_merge(&b_norm), b_norm.restrictive_merge(&a_norm));
        prop_assert_eq!(
            a_norm.restrictive_merge(&b_norm).restrictive_merge(&c_norm),
            a_norm.restrictive_merge(&b_norm.restrictive_merge(&c_norm)),
        );
        prop_assert_eq!(
            matches!(ab, NoteAccess::Public),
            matches!(a, NoteAccess::Public) && matches!(b, NoteAccess::Public),
        );
        prop_assert_eq!(ab.restrictive_merge(&ab), ba.restrictive_merge(&ba));
    }

    #[test]
    fn prop_grants_admin_directly_and_mint_policy_event_id_determinism(
        author_byte in 1u8..=5u8,
        note_byte in 1u8..=200u8,
        access in access_strategy(),
    ) {
        let author: AuthorKey = [author_byte; 32];
        let expected_admin = match &access {
            NoteAccess::Public => false,
            NoteAccess::Scoped(grants) => grants
                .iter()
                .any(|g| g.principal == NotePrincipal::User(author) && g.role == NoteRole::Admin),
        };
        prop_assert_eq!(access.grants_admin_directly(author), expected_admin);

        let id1 = mint_policy_event_id(test_hash(note_byte), author, &[], &access);
        let id2 = mint_policy_event_id(test_hash(note_byte), author, &[], &access);
        prop_assert_eq!(id1, id2);
    }

    #[test]
    fn prop_fold_notes_is_order_independent_and_preserves_concurrent_heads(
        author_a in any::<AuthorKey>(),
        author_b in any::<AuthorKey>(),
        note_seed in 1u8..=50u8,
    ) {
        let note_id = test_hash(note_seed);
        let rev1_id = test_hash(note_seed + 50);
        let rev2_id = test_hash(note_seed + 100);
        let merge_id = test_hash(note_seed + 150);

        let create = AppliedNote {
            id: note_id,
            author: author_a,
            op: NoteOp::Create {
                content: doc_ref(1, 10),
            },
        };
        let rev1 = AppliedNote {
            id: rev1_id,
            author: author_a,
            op: NoteOp::Revise {
                note: note_id,
                content: doc_ref(2, 20),
                parents: vec![note_id],
                proposal: None,
            },
        };
        let rev2 = AppliedNote {
            id: rev2_id,
            author: author_b,
            op: NoteOp::Revise {
                note: note_id,
                content: doc_ref(3, 30),
                parents: vec![note_id],
                proposal: None,
            },
        };

        // Concurrent branch heads: both rev1 and rev2 must appear as heads regardless of arrival order.
        let f_branch = fold_notes(&[create.clone(), rev1.clone(), rev2.clone()]).expect("fold branch");
        let r_branch = fold_notes(&[rev2.clone(), rev1.clone(), create.clone()]).expect("fold rev branch");
        prop_assert_eq!(&f_branch, &r_branch);
        prop_assert_eq!(f_branch.len(), 1);
        prop_assert_eq!(f_branch[0].heads.len(), 2);
        prop_assert!(f_branch[0].heads.contains(&rev1_id));
        prop_assert!(f_branch[0].heads.contains(&rev2_id));

        // Explicit merge joins both heads into a single head.
        let merge = AppliedNote {
            id: merge_id,
            author: author_a,
            op: NoteOp::Revise {
                note: note_id,
                content: doc_ref(4, 40),
                parents: vec![rev1_id, rev2_id],
                proposal: None,
            },
        };
        let merged = fold_notes(&[merge, rev2, create, rev1]).expect("fold merged");
        prop_assert_eq!(merged.len(), 1);
        prop_assert_eq!(&merged[0].heads, &vec![merge_id]);
        prop_assert_eq!(merged[0].revisions.len(), 4);
    }
}
