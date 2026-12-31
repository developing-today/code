//! Property-based tests for `id_store::notes` (Pass 4 audit, run 154217).
//!
//! Refs #16717, Refs #2048, Refs #3814.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_store::documents::DocumentRef;
use id_store::notes::{
    AppliedNote, CREATE_KIND, MAX_PARENTS, NoteAccess, NoteError, NoteFoldError, NoteGrant, NoteOp,
    NotePrincipal, NoteRole, REVISE_KIND, SET_ACCESS_KIND, accepting_edits, check_note_op,
    fold_notes, is_note_kind, mint_policy_event_id,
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
        prop::collection::vec((arb_principal(), arb_role()), 0..8).prop_map(|pairs| {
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

fn sample_doc(bytes: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", bytes).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_restrictive_merge_algebra(
        a in arb_normalized_access(),
        b in arb_normalized_access(),
        c in arb_normalized_access(),
    ) {
        // Commutativity
        prop_assert_eq!(a.restrictive_merge(&b), b.restrictive_merge(&a));
        // Associativity
        prop_assert_eq!(
            a.restrictive_merge(&b).restrictive_merge(&c),
            a.restrictive_merge(&b.restrictive_merge(&c))
        );
        // Idempotence
        prop_assert_eq!(a.restrictive_merge(&a), a.clone());
        // Public is the identity element for normalized access policies
        prop_assert_eq!(NoteAccess::Public.restrictive_merge(&a), a.clone());
        prop_assert_eq!(a.restrictive_merge(&NoteAccess::Public), a);
    }

    #[test]
    fn prop_mint_policy_event_id_parent_order_and_dedup_invariant(
        note_bytes in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        access in arb_normalized_access(),
    ) {
        let note = Hash::from_bytes(note_bytes);
        let parent_hashes: Vec<Hash> = parents.into_iter().map(Hash::from_bytes).collect();
        let mut reversed = parent_hashes.clone();
        reversed.reverse();
        let mut duplicated = parent_hashes.clone();
        duplicated.extend(parent_hashes.iter().copied());

        let id_orig = mint_policy_event_id(note, author, &parent_hashes, &access);
        let id_rev = mint_policy_event_id(note, author, &reversed, &access);
        let id_dup = mint_policy_event_id(note, author, &duplicated, &access);

        prop_assert_eq!(id_orig, id_rev);
        prop_assert_eq!(id_orig, id_dup);
    }

    #[test]
    fn prop_check_note_op_kind_and_parent_bounds(
        other_kind in "[a-z.]{1,24}".prop_filter("not a note kind", |k| !is_note_kind(k)),
        body in prop::collection::vec(any::<u8>(), 0..64),
        note_bytes in any::<[u8; 32]>(),
        parent_count in 1usize..=MAX_PARENTS,
    ) {
        prop_assert!(is_note_kind(CREATE_KIND));
        prop_assert!(is_note_kind(REVISE_KIND));
        prop_assert!(is_note_kind(SET_ACCESS_KIND));
        prop_assert!(!is_note_kind(&other_kind));

        let doc = sample_doc(&body);
        let note = Hash::from_bytes(note_bytes);

        let create_op = NoteOp::Create { content: doc.clone() };
        prop_assert!(check_note_op(CREATE_KIND, &create_op).is_ok());
        prop_assert_eq!(create_op.content(), Some(&doc));
        // Hoisted out of prop_assert!: the { .. } pattern is read as a format capture.
        let kind_mismatch = matches!(
            check_note_op(&other_kind, &create_op),
            Err(NoteError::KindMismatch { .. })
        );
        prop_assert!(kind_mismatch);

        let unique_parents: Vec<Hash> = (0..parent_count)
            .map(|i| Hash::digest(&(i as u64).to_le_bytes()))
            .collect();
        let revise_op = NoteOp::Revise {
            note,
            content: doc.clone(),
            parents: unique_parents.clone(),
            proposal: None,
        };
        prop_assert!(check_note_op(REVISE_KIND, &revise_op).is_ok());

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

        let mut dup_parents = unique_parents.clone();
        dup_parents.push(unique_parents[0]);
        let dup_revise = NoteOp::Revise {
            note,
            content: doc,
            parents: dup_parents,
            proposal: None,
        };
        prop_assert!(matches!(
            check_note_op(REVISE_KIND, &dup_revise),
            Err(NoteError::Field(_))
        ));

        let set_access_empty = NoteOp::SetAccess {
            note,
            access: NoteAccess::Public,
            parents: Vec::new(),
        };
        prop_assert!(check_note_op(SET_ACCESS_KIND, &set_access_empty).is_ok());
        prop_assert_eq!(set_access_empty.content(), None);

        let too_many_parents: Vec<Hash> = (0..=MAX_PARENTS)
            .map(|i| Hash::digest(&(i as u64).to_le_bytes()))
            .collect();
        let over_cap = NoteOp::SetAccess {
            note,
            access: NoteAccess::Public,
            parents: too_many_parents,
        };
        prop_assert!(matches!(
            check_note_op(SET_ACCESS_KIND, &over_cap),
            Err(NoteError::Field(_))
        ));
    }

    #[test]
    fn prop_fold_notes_permutation_invariance_and_auth(
        owner in any::<[u8; 32]>(),
        intruder in any::<[u8; 32]>(),
        create_body in prop::collection::vec(any::<u8>(), 0..32),
        rev1_body in prop::collection::vec(any::<u8>(), 0..32),
        rev2_body in prop::collection::vec(any::<u8>(), 0..32),
        proposal_bytes in any::<[u8; 32]>(),
        access in arb_normalized_access(),
    ) {
        prop_assume!(owner != intruder);
        let note_id = Hash::digest(&[&b"create:"[..], &owner[..], &create_body[..]].concat());
        let rev1_id = Hash::digest(&[&b"rev1:"[..], note_id.as_bytes(), &rev1_body[..]].concat());
        let rev2_id = Hash::digest(&[&b"rev2:"[..], note_id.as_bytes(), &rev2_body[..]].concat());
        let proposal = Hash::from_bytes(proposal_bytes);
        let pol_id = mint_policy_event_id(note_id, owner, &[], &access);
        prop_assume!(note_id != rev1_id && note_id != rev2_id && rev1_id != rev2_id);
        prop_assume!(pol_id != note_id && pol_id != rev1_id && pol_id != rev2_id);

        let e_create = AppliedNote {
            id: note_id,
            author: owner,
            op: NoteOp::Create {
                content: sample_doc(&create_body),
            },
        };
        let e_rev1 = AppliedNote {
            id: rev1_id,
            author: owner,
            op: NoteOp::Revise {
                note: note_id,
                content: sample_doc(&rev1_body),
                parents: vec![note_id],
                proposal: Some(proposal),
            },
        };
        let e_rev2 = AppliedNote {
            id: rev2_id,
            author: owner,
            op: NoteOp::Revise {
                note: note_id,
                content: sample_doc(&rev2_body),
                parents: vec![note_id],
                proposal: None,
            },
        };
        let e_pol = AppliedNote {
            id: pol_id,
            author: owner,
            op: NoteOp::SetAccess {
                note: note_id,
                access: access.clone(),
                parents: Vec::new(),
            },
        };

        let forward = vec![e_create.clone(), e_rev1.clone(), e_rev2.clone(), e_pol.clone()];
        let reversed = vec![e_pol, e_rev2, e_rev1, e_create.clone()];

        let folded_fwd = fold_notes(&forward).unwrap();
        let folded_rev = fold_notes(&reversed).unwrap();
        prop_assert_eq!(&folded_fwd, &folded_rev);
        prop_assert_eq!(folded_fwd.len(), 1);

        let record = &folded_fwd[0];
        prop_assert_eq!(record.id, note_id);
        prop_assert_eq!(record.revisions.len(), 3);
        prop_assert_eq!(record.heads.len(), 2);
        prop_assert_eq!(record.policy.as_ref(), Some(&access));
        // policy_heads: Vec<Hash> behind &record is non-Copy; compare by reference.
        prop_assert_eq!(&record.policy_heads, &vec![pol_id]);
        prop_assert_eq!(accepting_edits(&folded_fwd).len(), 1);

        // Duplicate event ID is rejected
        let dup_batch = vec![e_create.clone(), e_create.clone()];
        prop_assert_eq!(fold_notes(&dup_batch), Err(NoteFoldError::DuplicateEvent(note_id)));

        // Non-owner policy event without Admin grant is rejected
        let forged_pol_id = mint_policy_event_id(note_id, intruder, &[], &NoteAccess::Public);
        prop_assume!(forged_pol_id != note_id);
        let forged_batch = vec![
            e_create,
            AppliedNote {
                id: forged_pol_id,
                author: intruder,
                op: NoteOp::SetAccess {
                    note: note_id,
                    access: NoteAccess::Public,
                    parents: Vec::new(),
                },
            },
        ];
        let unauthorized = matches!(
            fold_notes(&forged_batch),
            Err(NoteFoldError::UnauthorizedPolicy { .. })
        );
        prop_assert!(unauthorized);
    }

    #[test]
    fn prop_applied_note_serde_roundtrip(
        id_bytes in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
        body in prop::collection::vec(any::<u8>(), 0..32),
        access in arb_normalized_access(),
    ) {
        let id = Hash::from_bytes(id_bytes);
        let create = AppliedNote {
            id,
            author,
            op: NoteOp::Create {
                content: sample_doc(&body),
            },
        };
        let encoded_create = serde_json::to_string(&create).unwrap();
        let decoded_create: AppliedNote = serde_json::from_str(&encoded_create).unwrap();
        prop_assert_eq!(decoded_create, create);

        let set_access = AppliedNote {
            id,
            author,
            op: NoteOp::SetAccess {
                note: id,
                access,
                parents: Vec::new(),
            },
        };
        let encoded_pol = serde_json::to_string(&set_access).unwrap();
        let decoded_pol: AppliedNote = serde_json::from_str(&encoded_pol).unwrap();
        prop_assert_eq!(decoded_pol, set_access);
    }
}
