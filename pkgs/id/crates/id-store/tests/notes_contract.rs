#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::documents::DocumentRef;
use id_store::notes::{
    CREATE_KIND, MAX_PARENTS, NoteAccess, NoteError, NoteGrant, NoteOp, NotePrincipal, NoteRole,
    REVISE_KIND, SET_ACCESS_KIND, check_note_op, is_note_kind,
};
use p2panda_core::Hash;

#[test]
fn note_kinds_and_role_ordering() {
    assert_eq!(CREATE_KIND, "note.create");
    assert_eq!(REVISE_KIND, "note.revise");
    assert_eq!(SET_ACCESS_KIND, "note.set_access");
    assert_eq!(MAX_PARENTS, 32);
    assert!(is_note_kind(CREATE_KIND));
    assert!(is_note_kind(REVISE_KIND));
    assert!(is_note_kind(SET_ACCESS_KIND));
    assert!(!is_note_kind("note.unknown"));
    assert!(NoteRole::Read < NoteRole::Write);
    assert!(NoteRole::Write < NoteRole::Admin);
}

#[test]
fn note_access_restrictive_merge_picks_minimum_role() {
    let alice = [1u8; 32];
    let left = NoteAccess::Scoped(vec![NoteGrant {
        principal: NotePrincipal::User(alice),
        role: NoteRole::Admin,
    }]);
    let right = NoteAccess::Scoped(vec![NoteGrant {
        principal: NotePrincipal::User(alice),
        role: NoteRole::Read,
    }]);
    assert!(left.grants_admin_directly(alice));
    assert!(!NoteAccess::Public.grants_admin_directly(alice));

    let merged = left.restrictive_merge(&right);
    assert_eq!(merged, right);
    assert_eq!(NoteAccess::Public.restrictive_merge(&left), left);
}

#[test]
fn check_note_op_enforces_kind_and_parent_rules() {
    let doc = DocumentRef::for_bytes("text/plain", b"v1").unwrap();
    let create = NoteOp::Create {
        content: doc.clone(),
    };
    assert!(create.content().is_some());
    assert!(check_note_op(CREATE_KIND, &create).is_ok());
    assert!(matches!(
        check_note_op(REVISE_KIND, &create),
        Err(NoteError::KindMismatch { .. })
    ));

    let revise_no_parents = NoteOp::Revise {
        note: Hash::digest(b"n1"),
        content: doc,
        parents: Vec::new(),
        proposal: None,
    };
    assert!(matches!(
        check_note_op(REVISE_KIND, &revise_no_parents),
        Err(NoteError::Field(_))
    ));

    let set_access = NoteOp::SetAccess {
        note: Hash::digest(b"n1"),
        access: NoteAccess::Public,
        parents: Vec::new(),
    };
    assert!(set_access.content().is_none());
    assert!(check_note_op(SET_ACCESS_KIND, &set_access).is_ok());
}
