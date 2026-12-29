//! Property-based tests for `id_store::notes` (run `005326`, Refs #16717, Refs #2048, Refs #3814).
//!
//! Covers `NoteAccess::restrictive_merge` algebraic laws on canonical grant sets,
//! `mint_policy_event_id` parent-order independence, `check_note_op` validation,
//! `fold_notes` permutation invariance over revision DAGs, and error enforcement
//! (duplicates, unknown parents, cycles, and unauthorized policy transitions).

use std::collections::BTreeMap;

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::notes::{
    AppliedNote, CREATE_KIND, MAX_PARENTS, NoteAccess, NoteError, NoteFoldError, NoteGrant,
    NoteOp, NotePrincipal, NoteRole, REVISE_KIND, SET_ACCESS_KIND, check_note_op, fold_notes,
    mint_policy_event_id,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn principal_strategy() -> impl Strategy<Value = NotePrincipal> {
    prop_oneof![
        (0u8..8u8).prop_map(|k| NotePrincipal::User([k; 32])),
        (0u8..8u8).prop_map(|g| NotePrincipal::Group(Hash::digest([g]))),
    ]
}

fn principal_order_key(principal: &NotePrincipal) -> (u8, [u8; 32]) {
    match principal {
        NotePrincipal::User(key) => (0, *key),
        NotePrincipal::Group(id) => (1, *id.as_bytes()),
    }
}

/// Generates a canonical `NoteAccess`: either `Public` or `Scoped` with
/// distinct principals sorted in `principal_order_key` order.
fn canonical_access_strategy() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        1 => Just(NoteAccess::Public),
        3 => prop::collection::vec((principal_strategy(), role_strategy()), 0..8).prop_map(|pairs| {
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

fn make_doc(tag: u8) -> Result<DocumentRef, String> {
    DocumentRef::for_bytes("text/plain", &[b'n', tag]).map_err(|err| err.to_string())
}

proptest! {
    #[test]
    fn note_access_restrictive_merge_algebraic_laws_on_canonical_grants(
        a in canonical_access_strategy(),
        b in canonical_access_strategy(),
        c in canonical_access_strategy(),
    ) {
        // Commutativity.
        prop_assert_eq!(a.restrictive_merge(&b), b.restrictive_merge(&a));
        // Associativity.
        prop_assert_eq!(
            a.restrictive_merge(&b).restrictive_merge(&c),
            a.restrictive_merge(&b.restrictive_merge(&c))
        );
        // Idempotence.
        prop_assert_eq!(a.restrictive_merge(&a), a.clone());
        // Public is the identity element.
        prop_assert_eq!(NoteAccess::Public.restrictive_merge(&a), a.clone());
        prop_assert_eq!(a.restrictive_merge(&NoteAccess::Public), a);
    }

    #[test]
    fn mint_policy_event_id_is_parent_order_independent_and_deterministic(
        note_seed in any::<[u8; 8]>(),
        author in any::<AuthorKey>(),
        parent_seeds in prop::collection::vec(any::<[u8; 8]>(), 0..8),
        access in canonical_access_strategy(),
    ) {
        let note = Hash::digest(note_seed);
        let parents: Vec<Hash> = parent_seeds.iter().map(Hash::digest).collect();
        let mut reversed = parents.clone();
        reversed.reverse();

        let id1 = mint_policy_event_id(note, author, &parents, &access);
        let id2 = mint_policy_event_id(note, author, &reversed, &access);
        prop_assert_eq!(id1, id2);

        // Changing the note ID changes the minted policy event ID.
        let mut alt_seed = note_seed;
        alt_seed[0] ^= 0xff;
        let id_other_note = mint_policy_event_id(Hash::digest(alt_seed), author, &parents, &access);
        prop_assert_ne!(id1, id_other_note);
    }

    #[test]
    fn check_note_op_enforces_kind_parent_bounds_and_uniqueness(
        note_seed in any::<[u8; 8]>(),
        parent_count in 1usize..=MAX_PARENTS,
        overflow in 1usize..8usize,
        access in canonical_access_strategy(),
    ) {
        let Ok(doc) = make_doc(1) else {
            return Err(TestCaseError::fail("failed to construct DocumentRef"));
        };
        let note = Hash::digest(note_seed);

        let create = NoteOp::Create { content: doc.clone() };
        prop_assert!(check_note_op(CREATE_KIND, &create).is_ok());
        prop_assert!(matches!(
            check_note_op(REVISE_KIND, &create),
            Err(NoteError::KindMismatch { .. })
        ), "expected the asserted condition to hold");

        // Valid revise with 1..=MAX_PARENTS distinct parents.
        let parents: Vec<Hash> = (0..parent_count)
            .map(|i| Hash::digest((i as u64).to_le_bytes()))
            .collect();
        let valid_revise = NoteOp::Revise {
            note,
            content: doc.clone(),
            parents: parents.clone(),
            proposal: None,
        };
        prop_assert!(check_note_op(REVISE_KIND, &valid_revise).is_ok());

        // Empty parents on revise rejected.
        let empty_revise = NoteOp::Revise {
            note,
            content: doc.clone(),
            parents: Vec::new(),
            proposal: None,
        };
        prop_assert!(matches!(
            check_note_op(REVISE_KIND, &empty_revise),
            Err(NoteError::Field(_))
        ));

        // Duplicate parent on revise rejected.
        let dup_hash = Hash::digest(b"dup-parent");
        let dup_revise = NoteOp::Revise {
            note,
            content: doc.clone(),
            parents: vec![dup_hash, dup_hash],
            proposal: None,
        };
        prop_assert!(matches!(
            check_note_op(REVISE_KIND, &dup_revise),
            Err(NoteError::Field(_))
        ));

        // Over-cap parents on revise rejected.
        let too_many: Vec<Hash> = (0..(MAX_PARENTS + overflow))
            .map(|i| Hash::digest((i as u64).to_le_bytes()))
            .collect();
        let cap_revise = NoteOp::Revise {
            note,
            content: doc,
            parents: too_many.clone(),
            proposal: None,
        };
        prop_assert!(matches!(
            check_note_op(REVISE_KIND, &cap_revise),
            Err(NoteError::Field(_))
        ));

        // SetAccess accepts 0 parents, rejects > MAX_PARENTS.
        let valid_policy = NoteOp::SetAccess {
            note,
            access: access.clone(),
            parents: Vec::new(),
        };
        prop_assert!(check_note_op(SET_ACCESS_KIND, &valid_policy).is_ok());

        let cap_policy = NoteOp::SetAccess {
            note,
            access,
            parents: too_many,
        };
        prop_assert!(matches!(
            check_note_op(SET_ACCESS_KIND, &cap_policy),
            Err(NoteError::Field(_))
        ));
    }

    #[test]
    fn fold_notes_is_permutation_invariant_for_revision_dags(
        owner in any::<AuthorKey>(),
        rev_count in 1usize..10usize,
        seed in any::<u64>(),
        rotate_by in 0usize..16usize,
    ) {
        let Ok(doc0) = make_doc(0) else {
            return Err(TestCaseError::fail("failed to construct root DocumentRef"));
        };
        let note_id = Hash::digest(seed.to_le_bytes());
        let mut events = vec![AppliedNote {
            id: note_id,
            author: owner,
            op: NoteOp::Create { content: doc0 },
        }];
        let mut known_ids = vec![note_id];

        for step in 0..rev_count {
            let Ok(doc) = make_doc((step as u8).wrapping_add(1)) else {
                return Err(TestCaseError::fail("failed to construct revision DocumentRef"));
            };
            let mut id_bytes = [0u8; 16];
            id_bytes[..8].copy_from_slice(&seed.to_le_bytes());
            id_bytes[8..].copy_from_slice(&((step + 1) as u64).to_le_bytes());
            let rev_id = Hash::digest(id_bytes);

            // Build a mix of linear extensions, forks, and merges referencing earlier revisions.
            let parent_a = known_ids[step % known_ids.len()];
            let parent_b = known_ids[known_ids.len() - 1];
            let parents = if parent_a == parent_b {
                vec![parent_a]
            } else {
                vec![parent_a, parent_b]
            };

            events.push(AppliedNote {
                id: rev_id,
                author: owner,
                op: NoteOp::Revise {
                    note: note_id,
                    content: doc,
                    parents,
                    proposal: None,
                },
            });
            known_ids.push(rev_id);
        }

        let Ok(base_fold) = fold_notes(&events) else {
            return Err(TestCaseError::fail("expected fold_notes to succeed on acyclic DAG"));
        };
        prop_assert_eq!(base_fold.len(), 1);
        prop_assert_eq!(base_fold[0].id, note_id);
        prop_assert_eq!(base_fold[0].revisions.len(), rev_count + 1);
        prop_assert!(!base_fold[0].heads.is_empty());

        // Reverse order must produce identical NoteRecord.
        let mut rev_events = events.clone();
        rev_events.reverse();
        let Ok(rev_fold) = fold_notes(&rev_events) else {
            return Err(TestCaseError::fail("expected reversed fold_notes to succeed"));
        };
        prop_assert_eq!(&rev_fold, &base_fold);

        // Rotated order must produce identical NoteRecord.
        let mut rot_events = events;
        let len = rot_events.len();
        rot_events.rotate_left(rotate_by % len);
        let Ok(rot_fold) = fold_notes(&rot_events) else {
            return Err(TestCaseError::fail("expected rotated fold_notes to succeed"));
        };
        prop_assert_eq!(&rot_fold, &base_fold);
    }

    #[test]
    fn fold_notes_enforces_duplicate_unknown_cycle_and_unauthorized_policy(
        owner in any::<AuthorKey>(),
        intruder in any::<AuthorKey>(),
        seed in any::<u64>(),
    ) {
        prop_assume!(owner != intruder);
        let Ok(doc) = make_doc(7) else {
            return Err(TestCaseError::fail("failed to construct DocumentRef"));
        };
        let note_id = Hash::digest(seed.to_le_bytes());
        let create = AppliedNote {
            id: note_id,
            author: owner,
            op: NoteOp::Create { content: doc.clone() },
        };

        // Duplicate event ID.
        let dup_res = fold_notes(&[create.clone(), create.clone()]);
        prop_assert!(matches!(dup_res, Err(NoteFoldError::DuplicateEvent(id)) if id == note_id));

        // Unknown parent.
        let missing_parent = Hash::digest(b"missing-parent");
        let rev_id = Hash::digest(b"rev-unknown-parent");
        let unk_res = fold_notes(&[
            create.clone(),
            AppliedNote {
                id: rev_id,
                author: owner,
                op: NoteOp::Revise {
                    note: note_id,
                    content: doc.clone(),
                    parents: vec![missing_parent],
                    proposal: None,
                },
            },
        ]);
        prop_assert!(matches!(
            unk_res,
            Err(NoteFoldError::UnknownParent { revision, parent })
                if revision == rev_id && parent == missing_parent
        ), "expected Err");

        // Self-cycle on revision.
        let cyc_id = Hash::digest(b"rev-self-cycle");
        let cyc_res = fold_notes(&[
            create.clone(),
            AppliedNote {
                id: cyc_id,
                author: owner,
                op: NoteOp::Revise {
                    note: note_id,
                    content: doc,
                    parents: vec![cyc_id],
                    proposal: None,
                },
            },
        ]);
        prop_assert!(matches!(
            cyc_res,
            Err(NoteFoldError::CyclicParent { revision, parent })
                if revision == cyc_id && parent == cyc_id
        ), "expected Err");

        // Unauthorized first policy event signed by non-owner.
        let forged_policy_id = mint_policy_event_id(note_id, intruder, &[], &NoteAccess::Public);
        let unauth_res = fold_notes(&[
            create,
            AppliedNote {
                id: forged_policy_id,
                author: intruder,
                op: NoteOp::SetAccess {
                    note: note_id,
                    access: NoteAccess::Public,
                    parents: Vec::new(),
                },
            },
        ]);
        prop_assert!(matches!(
            unauth_res,
            Err(NoteFoldError::UnauthorizedPolicy { event, note, author })
                if event == forged_policy_id && note == note_id && author == intruder
        ), "expected Err");
    }
}
