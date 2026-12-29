#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::grant_authority` (run 035952).
//!
//! Covers canonical lowercase-hex `identity_key` injectivity, unknown-note
//! non-existence denial even under public grants, owner-rooted grant admission,
//! foreign-issuer rejection, expiry/revocation boundaries, and `requester_for`
//! group-subject filtering.

use std::collections::BTreeSet;

use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints};
use id_store::read_authority::ReadDefaults;
use p2panda_core::Hash;
use proptest::prelude::*;

fn make_read_grant(
    id: &str,
    issuer: [u8; 32],
    subject: Subject,
    note: Hash,
    duration: Duration,
) -> Grant {
    Grant {
        id: GrantId(id.to_owned()),
        issuer: identity_key(issuer),
        subject,
        scopes: BTreeSet::from([Scope::Object(note.to_hex())]),
        operations: BTreeSet::from([Operation::Read]),
        duration,
        delegation: Delegation::default(),
        parent: None,
    }
}

fn private_note_store(note: Hash, owner: [u8; 32]) -> NoteCheckpoints {
    let mut notes = NoteCheckpoints::new();
    let doc = DocumentRef::for_bytes("text/markdown", b"audit-payload").unwrap();
    notes
        .create_with_access(note, owner, doc, NoteAccess::Scoped(Vec::new()))
        .unwrap();
    notes
}

proptest! {
    #[test]
    fn identity_key_is_canonical_64_char_lowercase_hex_and_injective(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
    ) {
        let ka = identity_key(a);
        let kb = identity_key(b);
        prop_assert_eq!(ka.len(), 64);
        prop_assert!(ka.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(ka == kb, a == b);
    }

    #[test]
    fn unknown_note_is_always_denied_even_under_public_standing_grant(
        known_bytes in any::<[u8; 32]>(),
        unknown_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        prop_assume!(known_bytes != unknown_bytes);
        let known = Hash::from_bytes(known_bytes);
        let unknown = Hash::from_bytes(unknown_bytes);
        let notes = private_note_store(known, owner);

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-public-unknown",
                owner,
                Subject::Public,
                unknown,
                Duration::Standing,
            ))
            .unwrap();

        prop_assert!(!may_read_with_grants(
            &notes,
            unknown,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }

    #[test]
    fn owner_rooted_grant_admits_target_until_expiry_or_revocation_and_excludes_others(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        target in any::<[u8; 32]>(),
        bystander in any::<[u8; 32]>(),
        expires_at in 1u64..(u64::MAX - 10),
    ) {
        prop_assume!(owner != target && owner != bystander && target != bystander);
        let note = Hash::from_bytes(note_bytes);
        let notes = private_note_store(note, owner);
        let groups = GroupRoles::none();
        let defaults = ReadDefaults::none();

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-target",
                owner,
                Subject::Identity(identity_key(target)),
                note,
                Duration::ExpiresAt(expires_at),
            ))
            .unwrap();

        // Owner always reads regardless of time.
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            owner,
            &groups,
            &defaults,
            &grants,
            expires_at + 1,
        ));
        // Target reads before expiry, denied after expiry.
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            target,
            &groups,
            &defaults,
            &grants,
            expires_at - 1,
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            target,
            &groups,
            &defaults,
            &grants,
            expires_at + 1,
        ));
        // Bystander is never admitted.
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            bystander,
            &groups,
            &defaults,
            &grants,
            expires_at - 1,
        ));

        // Revocation immediately denies target even before expiry.
        grants.revoke(&GrantId("g-target".to_owned()));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            target,
            &groups,
            &defaults,
            &grants,
            expires_at - 1,
        ));
    }

    #[test]
    fn non_owner_grant_never_admits_private_note_reader(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        forger in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        prop_assume!(forger != owner && reader != owner);
        let note = Hash::from_bytes(note_bytes);
        let notes = private_note_store(note, owner);

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-forged-id",
                forger,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::Standing,
            ))
            .unwrap();
        grants
            .insert_root(make_read_grant(
                "g-forged-public",
                forger,
                Subject::Public,
                note,
                Duration::Standing,
            ))
            .unwrap();

        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }

    #[test]
    fn requester_for_ignores_malformed_or_unassigned_group_subjects(
        reader in any::<[u8; 32]>(),
        issuer in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        bad_group in "[A-Z0-9_-]{1,32}",
    ) {
        let note = Hash::from_bytes(note_bytes);
        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-bad-group",
                issuer,
                Subject::Group(bad_group),
                note,
                Duration::Standing,
            ))
            .unwrap();
        let req = requester_for(reader, &GroupRoles::none(), &grants);
        prop_assert_eq!(req.identity, identity_key(reader));
        prop_assert!(req.groups.is_empty());
    }
}
