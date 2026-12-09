#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{
    CheckpointError, GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use p2panda_core::Hash;

#[test]
fn note_checkpoints_create_and_heads_contract() {
    let mut cp = NoteCheckpoints::new();
    let note_id = Hash::digest(b"note-1");
    let author = [1u8; 32];
    let doc = DocumentRef::for_bytes("text/markdown", b"# hello").unwrap();

    let rec = cp.create(note_id, author, doc).unwrap();
    assert_eq!(rec.id, note_id);
    assert_eq!(cp.heads(note_id).unwrap(), vec![note_id]);
    assert!(cp.record(note_id).unwrap().is_some());

    let missing = Hash::digest(b"missing");
    assert_eq!(cp.heads(missing), Err(CheckpointError::UnknownNote(missing)));
}

#[test]
fn note_checkpoints_scoped_access_and_group_roles() {
    let mut cp = NoteCheckpoints::new();
    let note_id = Hash::digest(b"note-scoped");
    let owner = [1u8; 32];
    let reader = [2u8; 32];
    let outsider = [3u8; 32];
    let group_id = Hash::digest(b"grp-1");

    let access = NoteAccess::Scoped(vec![NoteGrant {
        principal: NotePrincipal::Group(group_id),
        role: NoteRole::Read,
    }]);
    let doc = DocumentRef::for_bytes("text/plain", b"secret").unwrap();
    cp.create_with_access(note_id, owner, doc, access).unwrap();

    let groups = GroupRoles::new(move |g, m| {
        if g == group_id && m == reader {
            Some(NoteRole::Read)
        } else {
            None
        }
    });
    assert!(cp.may_read(note_id, owner, &groups));
    assert!(cp.may_append(note_id, owner, &groups));
    assert!(cp.may_read(note_id, reader, &groups));
    assert!(!cp.may_append(note_id, reader, &groups));
    assert!(!cp.may_read(note_id, outsider, &groups));
}
