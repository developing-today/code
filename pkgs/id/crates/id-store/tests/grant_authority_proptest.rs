//! Property-based tests for `id_store::grant_authority` (#14790, #5799, #5678, #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints, NoteRole};
use id_store::read_authority::ReadDefaults;
use p2panda_core::Hash;
use proptest::prelude::*;

fn make_read_grant(
    id: &str,
    issuer: AuthorKey,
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

fn private_note_log(note: Hash, owner: AuthorKey) -> NoteCheckpoints {
    let mut log = NoteCheckpoints::new();
    let doc = DocumentRef::for_bytes("text/markdown", b"private note").unwrap();
    log.create_with_access(note, owner, doc, NoteAccess::Scoped(vec![]))
        .unwrap();
    log
}

proptest! {
    #[test]
    fn identity_key_is_lowercase_hex_and_injective(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
    ) {
        let ka = identity_key(a);
        let kb = identity_key(b);
        prop_assert_eq!(ka.len(), 64);
        prop_assert!(ka.bytes().all(|ch| matches!(ch, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(hex::decode(&ka).unwrap(), a.to_vec());
        prop_assert_eq!(ka == kb, a == b);
    }

    #[test]
    fn requester_for_filters_valid_member_groups_and_ignores_malformed(
        reader in any::<[u8; 32]>(),
        issuer in any::<[u8; 32]>(),
        member_bytes in any::<[u8; 32]>(),
        non_member_bytes in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        malformed_group in "[g-z!@#]{1,40}",
    ) {
        prop_assume!(member_bytes != non_member_bytes);
        let member_group = Hash::from_bytes(member_bytes);
        let non_member_group = Hash::from_bytes(non_member_bytes);
        let note = Hash::from_bytes(note_bytes);

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-member",
                issuer,
                Subject::Group(member_group.to_hex()),
                note,
                Duration::Standing,
            ))
            .unwrap();
        grants
            .insert_root(make_read_grant(
                "g-non-member",
                issuer,
                Subject::Group(non_member_group.to_hex()),
                note,
                Duration::Standing,
            ))
            .unwrap();
        grants
            .insert_root(make_read_grant(
                "g-malformed",
                issuer,
                Subject::Group(malformed_group),
                note,
                Duration::Standing,
            ))
            .unwrap();
        grants
            .insert_root(make_read_grant(
                "g-id",
                issuer,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::Standing,
            ))
            .unwrap();
        grants
            .insert_root(make_read_grant(
                "g-pub",
                issuer,
                Subject::Public,
                note,
                Duration::Standing,
            ))
            .unwrap();

        let groups = GroupRoles::new(move |g, who| {
            (g == member_group && who == reader).then_some(NoteRole::Read)
        });

        let req = requester_for(reader, &groups, &grants);
        prop_assert_eq!(req.identity, identity_key(reader));
        prop_assert_eq!(req.groups, BTreeSet::from([member_group.to_hex()]));
    }

    #[test]
    fn unknown_note_stays_denied_even_under_public_grant(
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        known_bytes in any::<[u8; 32]>(),
        unknown_bytes in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        prop_assume!(known_bytes != unknown_bytes);
        let known = Hash::from_bytes(known_bytes);
        let unknown = Hash::from_bytes(unknown_bytes);
        let log = private_note_log(known, owner);

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-pub-unknown",
                owner,
                Subject::Public,
                unknown,
                Duration::Standing,
            ))
            .unwrap();

        prop_assert!(!may_read_with_grants(
            &log,
            unknown,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }

    #[test]
    fn owner_grant_scopes_to_note_and_rejects_non_owner_issuer(
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        other in any::<[u8; 32]>(),
        note_a_bytes in any::<[u8; 32]>(),
        note_b_bytes in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        prop_assume!(owner != reader && owner != other && reader != other);
        prop_assume!(note_a_bytes != note_b_bytes);
        let note_a = Hash::from_bytes(note_a_bytes);
        let note_b = Hash::from_bytes(note_b_bytes);

        let mut log = private_note_log(note_a, owner);
        let doc_b = DocumentRef::for_bytes("text/markdown", b"other private note").unwrap();
        log.create_with_access(note_b, owner, doc_b, NoteAccess::Scoped(vec![]))
            .unwrap();

        // A grant issued by a non-owner admits nobody.
        let mut forged = GrantSet::new();
        forged
            .insert_root(make_read_grant(
                "g-forged",
                other,
                Subject::Identity(identity_key(reader)),
                note_a,
                Duration::Standing,
            ))
            .unwrap();
        prop_assert!(!may_read_with_grants(
            &log,
            note_a,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &forged,
            now,
        ));

        // An owner-issued grant admits only the named reader on note_a, not other or note_b.
        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-owner",
                owner,
                Subject::Identity(identity_key(reader)),
                note_a,
                Duration::Standing,
            ))
            .unwrap();
        prop_assert!(may_read_with_grants(
            &log,
            note_a,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note_a,
            other,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note_b,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
        prop_assert!(may_read_with_grants(
            &log,
            note_a,
            owner,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &GrantSet::new(),
            now,
        ));
    }

    #[test]
    fn expiry_and_revocation_deny_access(
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        expires_at in 1u64..=(u64::MAX - 2),
        before_offset in 1u64..=1000u64,
        after_offset in 1u64..=1000u64,
    ) {
        prop_assume!(owner != reader);
        let note = Hash::from_bytes(note_bytes);
        let log = private_note_log(note, owner);
        let before = expires_at.saturating_sub(before_offset);
        let after = expires_at.saturating_add(after_offset);
        prop_assume!(before < expires_at && after > expires_at);

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-exp",
                owner,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::ExpiresAt(expires_at),
            ))
            .unwrap();

        prop_assert!(may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            before,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            after,
        ));

        grants.revoke(&GrantId("g-exp".to_owned()));
        prop_assert!(!may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            before,
        ));
    }
}
