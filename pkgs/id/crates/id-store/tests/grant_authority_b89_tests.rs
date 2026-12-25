#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_grants::GrantSet;
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints};
use id_store::read_authority::ReadDefaults;
use p2panda_core::Hash;

#[test]
fn identity_key_encodes_author_as_64_char_lowercase_hex() {
    let author = [0x0A; 32];
    let key = identity_key(author);
    assert_eq!(key.len(), 64);
    assert_eq!(key, "0a".repeat(32));
}

#[test]
fn requester_for_with_empty_grants_carries_identity_and_no_groups() {
    let reader = [0x11; 32];
    let req = requester_for(reader, &GroupRoles::none(), &GrantSet::new());
    assert_eq!(req.identity, identity_key(reader));
    assert!(req.groups.is_empty());
}

#[test]
fn may_read_with_grants_denies_unknown_and_enforces_scoped_vs_public() {
    let owner = [0x21; 32];
    let stranger = [0x22; 32];
    let mut notes = NoteCheckpoints::new();
    let doc = DocumentRef::for_bytes("text/plain", b"secret note").unwrap();
    let scoped_id = Hash::digest(b"note-scoped");
    let public_id = Hash::digest(b"note-public");
    let unknown_id = Hash::digest(b"note-unknown");

    notes
        .create_with_access(scoped_id, owner, doc.clone(), NoteAccess::Scoped(vec![]))
        .unwrap();
    notes
        .create_with_access(public_id, owner, doc, NoteAccess::Public)
        .unwrap();

    let groups = GroupRoles::none();
    let defaults = ReadDefaults::none();
    let grants = GrantSet::new();

    assert!(!may_read_with_grants(
        &notes, unknown_id, owner, &groups, &defaults, &grants, 1_000
    ));
    assert!(may_read_with_grants(
        &notes, scoped_id, owner, &groups, &defaults, &grants, 1_000
    ));
    assert!(!may_read_with_grants(
        &notes, scoped_id, stranger, &groups, &defaults, &grants, 1_000
    ));
    assert!(may_read_with_grants(
        &notes, public_id, stranger, &groups, &defaults, &grants, 1_000
    ));
}
