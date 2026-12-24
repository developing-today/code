#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `documents`, `notes`,
//! `note_checkpoints`, and `note_navigation`.

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};
use id_store::note_checkpoints::{GroupRoles, NoteCheckpoints};
use id_store::notes::{
    CREATE_KIND, MAX_PARENTS, NoteAccess, NoteGrant, NoteOp, NotePrincipal, NoteRole, REVISE_KIND,
    SET_ACCESS_KIND, check_note_op, is_note_kind,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(|bytes| Hash::digest(&bytes))
}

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
        arb_hash().prop_map(NotePrincipal::Group),
    ]
}

fn arb_access() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec((arb_principal(), arb_role()), 0..=4).prop_map(|pairs| {
            let grants = pairs
                .into_iter()
                .map(|(principal, role)| NoteGrant { principal, role })
                .collect();
            NoteAccess::Scoped(grants)
        }),
    ]
}

proptest! {
    #[test]
    fn document_ref_roundtrip_and_tamper_detection(
        media_type in "[a-z]{1,16}/[a-z0-9.+-]{1,24}",
        body in prop::collection::vec(any::<u8>(), 1..=256),
        flip_idx in any::<usize>(),
    ) {
        let doc = DocumentRef::for_bytes(&media_type, &body).unwrap();
        prop_assert_eq!(doc.size, u64::try_from(body.len()).unwrap());
        prop_assert!(doc.check().is_ok(), "assertion failed");
        prop_assert!(doc.verify_content(&body).is_ok(), "assertion failed");
        let blob_hash = doc.blob_hash();
        prop_assert_eq!(blob_hash.as_bytes(), doc.content.as_bytes());

        let mut tampered = body.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0xFF;
        prop_assert!(doc.verify_content(&tampered).is_err(), "assertion failed");
    }

    #[test]
    fn document_ref_oversize_media_type_rejected(
        extra in 1usize..=64,
        body in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let media_type = "a".repeat(MAX_MEDIA_TYPE_BYTES + extra);
        let res = DocumentRef::for_bytes(&media_type, &body);
        prop_assert!(matches!(res, Err(DocumentError::MediaType { .. })), "assertion failed");
    }

    #[test]
    fn note_access_restrictive_merge_commutes_and_scoped_dominates(
        a in arb_access(),
        b in arb_access(),
    ) {
        let ab = a.restrictive_merge(&b);
        let ba = b.restrictive_merge(&a);
        if matches!((&a, &b), (NoteAccess::Scoped(_), NoteAccess::Scoped(_))) {
            prop_assert_eq!(ab.clone(), ba);
        }
        match (&a, &b) {
            (NoteAccess::Public, NoteAccess::Public) => {
                prop_assert_eq!(ab, NoteAccess::Public);
            }
            (NoteAccess::Scoped(_), _) | (_, NoteAccess::Scoped(_)) => {
                prop_assert!(matches!(ab, NoteAccess::Scoped(_)), "assertion failed");
            }
        }
    }

    #[test]
    fn note_op_kind_alignment_and_parent_bounds(
        body in prop::collection::vec(any::<u8>(), 1..=64),
        note in arb_hash(),
        parent_seeds in prop::collection::hash_set(any::<[u8; 32]>(), 1..=8),
    ) {
        let content = DocumentRef::for_bytes("text/markdown", &body).unwrap();
        let create = NoteOp::Create { content: content.clone() };
        prop_assert!(create.content().is_some(), "assertion failed");
        prop_assert!(check_note_op(CREATE_KIND, &create).is_ok(), "assertion failed");
        prop_assert!(check_note_op(REVISE_KIND, &create).is_err(), "assertion failed");
        prop_assert!(check_note_op(SET_ACCESS_KIND, &create).is_err(), "assertion failed");

        let parents: Vec<Hash> = parent_seeds.into_iter().map(|b| Hash::digest(&b)).collect();
        let revise = NoteOp::Revise {
            note,
            content: content.clone(),
            parents,
            proposal: None,
        };
        prop_assert!(revise.content().is_some(), "assertion failed");
        prop_assert!(check_note_op(REVISE_KIND, &revise).is_ok(), "assertion failed");
        prop_assert!(check_note_op(CREATE_KIND, &revise).is_err(), "assertion failed");

        let empty_revise = NoteOp::Revise {
            note,
            content: content.clone(),
            parents: Vec::new(),
            proposal: None,
        };
        prop_assert!(check_note_op(REVISE_KIND, &empty_revise).is_err(), "assertion failed");

        let oversize_parents: Vec<Hash> = (0..=MAX_PARENTS)
            .map(|i| Hash::digest(&i.to_le_bytes()))
            .collect();
        let too_many_revise = NoteOp::Revise {
            note,
            content,
            parents: oversize_parents,
            proposal: None,
        };
        prop_assert!(check_note_op(REVISE_KIND, &too_many_revise).is_err(), "assertion failed");

        let set_access = NoteOp::SetAccess {
            note,
            access: NoteAccess::Public,
            parents: Vec::new(),
        };
        prop_assert!(set_access.content().is_none(), "assertion failed");
        prop_assert!(check_note_op(SET_ACCESS_KIND, &set_access).is_ok(), "assertion failed");
        prop_assert!(check_note_op(REVISE_KIND, &set_access).is_err(), "assertion failed");
    }

    #[test]
    fn note_checkpoints_empty_store_invariants(
        note in arb_hash(),
        group in arb_hash(),
        author in any::<[u8; 32]>(),
    ) {
        let store = NoteCheckpoints::new();
        prop_assert!(store.events().is_empty(), "assertion failed");
        prop_assert!(store.notes().unwrap().is_empty(), "assertion failed");
        prop_assert!(store.record(note).unwrap().is_none(), "assertion failed");
        prop_assert!(store.access(note).is_none(), "assertion failed");
        prop_assert!(store.recorded_access(note).is_none(), "assertion failed");
        prop_assert!(GroupRoles::none().role(group, author).is_none(), "assertion failed");
    }
}

#[test]
fn document_and_note_kind_predicates_are_disjoint() {
    assert!(is_document_kind(DOCUMENT_KIND));
    assert!(!is_removal_kind(DOCUMENT_KIND));
    assert!(!is_note_kind(DOCUMENT_KIND));

    assert!(is_removal_kind(REMOVAL_KIND));
    assert!(!is_document_kind(REMOVAL_KIND));
    assert!(!is_note_kind(REMOVAL_KIND));

    for kind in [CREATE_KIND, REVISE_KIND, SET_ACCESS_KIND] {
        assert!(is_note_kind(kind));
        assert!(!is_document_kind(kind));
        assert!(!is_removal_kind(kind));
    }
}
