#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{
    CheckpointError, GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use p2panda_core::Hash;

fn doc(body: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", body).unwrap()
}

#[test]
fn create_checkpoint_and_read_heads() {
    let owner = [1u8; 32];
    let note_id = Hash::digest(b"note-create");
    let rev1 = Hash::digest(b"rev-1");
    let mut store = NoteCheckpoints::new();

    let rec = store.create(note_id, owner, doc(b"v0")).unwrap();
    assert_eq!(rec.id, note_id);
    assert_eq!(store.heads(note_id).unwrap(), vec![note_id]);

    store
        .checkpoint(note_id, rev1, owner, doc(b"v1"), vec![note_id])
        .unwrap();
    assert_eq!(store.heads(note_id).unwrap(), vec![rev1]);
    assert_eq!(store.notes().unwrap().len(), 1);
}

#[test]
fn scoped_access_enforces_writer_and_admin_roles() {
    let owner = [2u8; 32];
    let writer = [3u8; 32];
    let reader = [4u8; 32];
    let note_id = Hash::digest(b"note-scoped");
    let access = NoteAccess::Scoped(vec![
        NoteGrant {
            principal: NotePrincipal::User(writer),
            role: NoteRole::Write,
        },
        NoteGrant {
            principal: NotePrincipal::User(reader),
            role: NoteRole::Read,
        },
    ]);

    let mut store = NoteCheckpoints::new();
    store
        .create_with_access(note_id, owner, doc(b"init"), access)
        .unwrap();
    let groups = GroupRoles::none();

    assert!(store.may_read(note_id, reader, &groups));
    assert!(!store.may_append(note_id, reader, &groups));
    assert!(store.may_append(note_id, writer, &groups));

    assert!(matches!(
        store.checkpoint_checked(
            note_id,
            Hash::digest(b"r-fail"),
            reader,
            doc(b"no"),
            vec![note_id],
            &groups
        ),
        Err(CheckpointError::NotAuthorized { .. })
    ));
    store
        .checkpoint_checked(
            note_id,
            Hash::digest(b"w-ok"),
            writer,
            doc(b"yes"),
            vec![note_id],
            &groups,
        )
        .unwrap();
}

#[test]
fn concurrent_heads_require_explicit_merge() {
    let owner = [5u8; 32];
    let note_id = Hash::digest(b"note-fork");
    let branch_a = Hash::digest(b"branch-a");
    let branch_b = Hash::digest(b"branch-b");
    let merged = Hash::digest(b"merged");

    let mut store = NoteCheckpoints::new();
    store.create(note_id, owner, doc(b"base")).unwrap();
    store
        .checkpoint(note_id, branch_a, owner, doc(b"a"), vec![note_id])
        .unwrap();
    store
        .checkpoint(note_id, branch_b, owner, doc(b"b"), vec![note_id])
        .unwrap();

    assert_eq!(store.heads(note_id).unwrap().len(), 2);
    assert!(matches!(
        store.checkpoint_on_heads(note_id, Hash::digest(b"ambig"), owner, doc(b"c")),
        Err(CheckpointError::ExplicitMergeRequired { .. })
    ));

    store.merge(note_id, merged, owner, doc(b"a+b")).unwrap();
    assert_eq!(store.heads(note_id).unwrap(), vec![merged]);
}
