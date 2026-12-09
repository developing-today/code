#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteRole};
use id_store::read_authority::{ReadDefaults, ReadLevel, resolve_read, role_for};

#[test]
fn resolve_read_follows_strict_precedence_chain() {
    let scoped = NoteAccess::Scoped(Vec::new());
    let both = ReadDefaults::both(scoped.clone(), NoteAccess::Public);

    let from_obj = resolve_read(Some(&NoteAccess::Public), &both);
    assert_eq!(from_obj.level, ReadLevel::Object);
    assert_eq!(from_obj.access, NoteAccess::Public);

    let from_user = resolve_read(None, &both);
    assert_eq!(from_user.level, ReadLevel::UserDefault);
    assert_eq!(from_user.access, scoped);

    let from_server = resolve_read(None, &ReadDefaults::server(scoped.clone()));
    assert_eq!(from_server.level, ReadLevel::ServerConfig);
    assert_eq!(from_server.access, scoped);

    let from_public = resolve_read(None, &ReadDefaults::none());
    assert_eq!(from_public.level, ReadLevel::Public);
    assert_eq!(from_public.access, NoteAccess::Public);
}

#[test]
fn role_for_grants_owner_admin_and_outsider_read_only_when_public() {
    let owner = [1u8; 32];
    let guest = [2u8; 32];
    let groups = GroupRoles::none();

    assert_eq!(
        role_for(owner, &NoteAccess::Scoped(Vec::new()), owner, &groups),
        Some(NoteRole::Admin)
    );
    assert_eq!(
        role_for(owner, &NoteAccess::Scoped(Vec::new()), guest, &groups),
        None
    );
    assert_eq!(
        role_for(owner, &NoteAccess::Public, guest, &groups),
        Some(NoteRole::Read)
    );
}
