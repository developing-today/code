#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints, NoteRole};
use id_store::read_authority::{
    NoteReader, ReadDefaults, ReadLevel, may_read, resolve_read, role_for,
};
use p2panda_core::Hash;

#[test]
fn resolve_read_follows_object_user_server_public_precedence() {
    let scoped = NoteAccess::Scoped(vec![]);
    let both = ReadDefaults::both(scoped.clone(), NoteAccess::Public);

    let obj = resolve_read(Some(&NoteAccess::Public), &both);
    assert_eq!(obj.level, ReadLevel::Object);
    assert_eq!(obj.access, NoteAccess::Public);

    let user = resolve_read(None, &both);
    assert_eq!(user.level, ReadLevel::UserDefault);
    assert_eq!(user.access, scoped);

    let server = resolve_read(None, &ReadDefaults::server(scoped));
    assert_eq!(server.level, ReadLevel::ServerConfig);

    let pub_fallback = resolve_read(None, &ReadDefaults::none());
    assert_eq!(pub_fallback.level, ReadLevel::Public);
    assert_eq!(pub_fallback.access, NoteAccess::Public);
}

#[test]
fn role_for_gives_owner_admin_and_denies_unlisted_scoped_reader() {
    let owner = [1u8; 32];
    let other = [2u8; 32];
    let groups = GroupRoles::none();
    let scoped = NoteAccess::Scoped(vec![]);

    assert_eq!(
        role_for(owner, &scoped, owner, &groups),
        Some(NoteRole::Admin)
    );
    assert_eq!(role_for(owner, &scoped, other, &groups), None);
    assert!(role_for(owner, &NoteAccess::Public, other, &groups).is_some());
}

#[test]
fn note_reader_applies_owner_default_when_note_has_no_explicit_policy() {
    let owner = [3u8; 32];
    let reader = [4u8; 32];
    let note_id = Hash::digest(b"note-default");
    let doc = DocumentRef::for_bytes("text/plain", b"hi").unwrap();

    let mut store = NoteCheckpoints::new();
    store.create(note_id, owner, doc).unwrap();
    let groups = GroupRoles::none();

    let private_default = ReadDefaults::user(NoteAccess::Scoped(vec![]));
    assert!(!may_read(
        &store,
        note_id,
        reader,
        &groups,
        &private_default
    ));
    assert!(may_read(&store, note_id, owner, &groups, &private_default));

    let mut owner_defaults = BTreeMap::new();
    owner_defaults.insert(owner, NoteAccess::Scoped(vec![]));
    let nr = NoteReader::new(&store, reader, &groups, &owner_defaults, None);
    assert!(!nr.may_read(&note_id));
    assert_eq!(
        nr.resolve(note_id).map(|r| r.level),
        Some(ReadLevel::UserDefault)
    );
}
