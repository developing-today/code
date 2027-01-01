//! Pass-5 property-based audit tests for `id_store::notes`
//! (Refs #16717, Refs #2048, Refs #3814).
//!
//! Covers:
//! - `is_note_kind` exact token matching and `check_note_op` enforcement of
//!   kind/op pairing, non-empty revise parents, and `MAX_PARENTS` upper bound.
//! - `NoteAccess::restrictive_merge` semilattice laws (commutativity,
//!   associativity, idempotence, and `Public` identity).
//! - `fold_notes` linear revision-chain folding and `mint_policy_event_id`
//!   invariance to parent ordering and duplicates.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_store::documents::DocumentRef;
use id_store::notes::{
    AppliedNote, CREATE_KIND, MAX_PARENTS, NoteAccess, NoteGrant, NoteOp, NotePrincipal, NoteRole,
    REVISE_KIND, SET_ACCESS_KIND, check_note_op, fold_notes, is_note_kind, mint_policy_event_id,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_role() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn arb_principal() -> impl Strategy<Value = NotePrincipal> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(NotePrincipal::User),
        any::<[u8; 32]>().prop_map(|b| NotePrincipal::Group(Hash::from_bytes(b))),
    ]
}

fn principal_order_key(principal: &NotePrincipal) -> (u8, [u8; 32]) {
    match principal {
        NotePrincipal::User(key) => (0, *key),
        NotePrincipal::Group(id) => (1, *id.as_bytes()),
    }
}

fn arb_normalized_access() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec((arb_principal(), arb_role()), 0..=6).prop_map(|pairs| {
            let mut by_principal: BTreeMap<(u8, [u8; 32]), NoteGrant> = BTreeMap::new();
            for (principal, role) in pairs {
                let key = principal_order_key(&principal);
                by_principal
                    .entry(key)
                    .and_modify(|existing| existing.role = existing.role.min(role))
                    .or_insert(NoteGrant { principal, role });
            }
            NoteAccess::Scoped(by_principal.into_values().collect())
        }),
    ]
}

fn make_doc(bytes: &[u8]) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", bytes)
        .map_err(|err| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {err:?}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `is_note_kind` accepts only the 3 canonical note kinds, and
    /// `check_note_op` rejects mismatched kinds, empty revise parent lists,
    /// and parent lists exceeding `MAX_PARENTS`.
    #[test]
    fn prop_note_kind_and_check_note_op_parent_bounds(
        kind_str in "[a-z.]{0,20}",
        note_byte in 1u8..=200u8,
        extra_parents in 1usize..=4usize,
    ) {
        let expected_kind =
            kind_str == CREATE_KIND || kind_str == REVISE_KIND || kind_str == SET_ACCESS_KIND;
        prop_assert_eq!(is_note_kind(&kind_str), expected_kind);

        let content = make_doc(b"note-body")?;
        let create_op = NoteOp::Create {
            content: content.clone(),
        };
        prop_assert!(check_note_op(CREATE_KIND, &create_op).is_ok());
        prop_assert!(check_note_op(REVISE_KIND, &create_op).is_err());

        // Empty parents on Revise fails closed.
        let empty_revise = NoteOp::Revise {
            note: Hash::from_bytes([note_byte; 32]),
            content: content.clone(),
            parents: Vec::new(),
            proposal: None,
        };
        prop_assert!(check_note_op(REVISE_KIND, &empty_revise).is_err());

        // Exceeding MAX_PARENTS fails closed.
        let over_cap: Vec<Hash> = (0..(MAX_PARENTS + extra_parents))
            .map(|i| {
                let b = u8::try_from(i % 251).unwrap_or(0);
                let mut arr = [b; 32];
                arr[0] = u8::try_from(i / 251).unwrap_or(0);
                Hash::from_bytes(arr)
            })
            .collect();
        let too_many_revise = NoteOp::Revise {
            note: Hash::from_bytes([note_byte; 32]),
            content,
            parents: over_cap,
            proposal: None,
        };
        prop_assert!(check_note_op(REVISE_KIND, &too_many_revise).is_err());
    }

    /// `NoteAccess::restrictive_merge` forms a bounded semilattice with
    /// `NoteAccess::Public` as identity.
    #[test]
    fn prop_restrictive_merge_semilattice_and_public_identity(
        a in arb_normalized_access(),
        b in arb_normalized_access(),
        c in arb_normalized_access(),
    ) {
        prop_assert_eq!(a.restrictive_merge(&b), b.restrictive_merge(&a));
        prop_assert_eq!(
            a.restrictive_merge(&b).restrictive_merge(&c),
            a.restrictive_merge(&b.restrictive_merge(&c))
        );
        prop_assert_eq!(a.restrictive_merge(&a), a.clone());
        prop_assert_eq!(NoteAccess::Public.restrictive_merge(&a), a.clone());
        prop_assert_eq!(a.restrictive_merge(&NoteAccess::Public), a);
    }

    /// `fold_notes` preserves every linear revision in order, and
    /// `mint_policy_event_id` is invariant to parent ordering and duplicates.
    #[test]
    fn prop_fold_notes_linear_chain_and_policy_event_id_invariance(
        rev_count in 1usize..=5usize,
        author in any::<[u8; 32]>(),
        parent_bytes in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        access in arb_normalized_access(),
    ) {
        let root_id = Hash::from_bytes([1u8; 32]);
        let mut ops = vec![AppliedNote {
            id: root_id,
            author,
            op: NoteOp::Create {
                content: make_doc(b"v0")?,
            },
        }];
        let mut prev = root_id;
        for step in 1..=rev_count {
            let b = u8::try_from(step + 1).unwrap_or(250);
            let rev_id = Hash::from_bytes([b; 32]);
            ops.push(AppliedNote {
                id: rev_id,
                author,
                op: NoteOp::Revise {
                    note: root_id,
                    content: make_doc(b"v-next")?,
                    parents: vec![prev],
                    proposal: None,
                },
            });
            prev = rev_id;
        }

        let folded = fold_notes(&ops)
            .map_err(|err| TestCaseError::fail(format!("fold_notes failed: {err:?}")))?;
        prop_assert_eq!(folded.len(), 1);
        prop_assert_eq!(folded[0].id, root_id);
        prop_assert_eq!(folded[0].revisions.len(), rev_count + 1);

        let parents: Vec<Hash> = parent_bytes.into_iter().map(Hash::from_bytes).collect();
        let mut reversed = parents.clone();
        reversed.reverse();
        let mut duplicated = parents.clone();
        duplicated.extend(parents.iter().copied());

        let id_orig = mint_policy_event_id(root_id, author, &parents, &access);
        let id_rev = mint_policy_event_id(root_id, author, &reversed, &access);
        let id_dup = mint_policy_event_id(root_id, author, &duplicated, &access);
        prop_assert_eq!(id_orig, id_rev);
        prop_assert_eq!(id_orig, id_dup);
    }
}
