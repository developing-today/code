#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_grants::GrantSet;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteCheckpoints};
use id_store::read_authority::ReadDefaults;
use p2panda_core::Hash;

#[test]
fn identity_key_is_lowercase_hex_and_unknown_note_fails_closed() {
    let reader = [0xABu8; 32];
    let key = identity_key(reader);
    assert_eq!(key.len(), 64);
    assert_eq!(key, "ab".repeat(32));

    let groups = GroupRoles::none();
    let grants = GrantSet::default();
    let _requester = requester_for(reader, &groups, &grants);

    let notes = NoteCheckpoints::default();
    let defaults = ReadDefaults::default();
    assert!(!may_read_with_grants(
        &notes,
        Hash::digest(b"missing-note"),
        reader,
        &groups,
        &defaults,
        &grants,
        1_700_000_000,
    ));
}
