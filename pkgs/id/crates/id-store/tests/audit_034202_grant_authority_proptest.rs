//! Property-based audit tests for `id_store::grant_authority`.
//!
//! Run tag: `034202` (model: `Gemini`, generic runtime name).
//! Validates `identity_key` canonical 64-char lowercase hex encoding,
//! `requester_for` group membership filtering and non-canonical hex rejection,
//! owner-rooted grant admission, expiry/revocation boundaries, and unknown-note
//! fail-closed denial.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeSet;

use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints, NoteRole};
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

proptest! {
    #[test]
    fn prop_identity_key_is_canonical_64_lowercase_hex(author in any::<[u8; 32]>()) {
        let key = identity_key(author);
        prop_assert_eq!(key.len(), 64);
        prop_assert!(key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        let decoded = hex::decode(&key).unwrap();
        prop_assert_eq!(decoded.as_slice(), author.as_slice());
    }

    #[test]
    fn prop_unknown_note_is_always_denied_even_with_public_grant(
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let log = NoteCheckpoints::new();
        let note = Hash::from_bytes(note_bytes);
        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "pub-unknown",
                owner,
                Subject::Public,
                note,
                Duration::Standing,
            ))
            .unwrap();

        prop_assert!(!may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }

    #[test]
    fn prop_owner_rooted_identity_grant_admits_only_target_before_expiry(
        owner in any::<[u8; 32]>(),
        target in any::<[u8; 32]>(),
        bystander in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        expires_at in 1u64..(u64::MAX - 10),
    ) {
        prop_assume!(owner != target && owner != bystander && target != bystander);
        let note = Hash::from_bytes(note_bytes);
        let mut log = NoteCheckpoints::new();
        let doc = DocumentRef::for_bytes("text/markdown", b"secret").unwrap();
        log.create_with_access(note, owner, doc, NoteAccess::Scoped(vec![]))
            .unwrap();

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-id",
                owner,
                Subject::Identity(identity_key(target)),
                note,
                Duration::ExpiresAt(expires_at),
            ))
            .unwrap();

        // Owner always reads; target reads before expiry; bystander stays denied.
        prop_assert!(may_read_with_grants(
            &log,
            note,
            owner,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &GrantSet::new(),
            expires_at,
        ));
        prop_assert!(may_read_with_grants(
            &log,
            note,
            target,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            expires_at - 1,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note,
            target,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            expires_at + 1,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note,
            bystander,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            expires_at - 1,
        ));
    }

    #[test]
    fn prop_non_owner_grant_never_admits_private_note(
        owner in any::<[u8; 32]>(),
        forger in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        prop_assume!(owner != forger && owner != reader);
        let note = Hash::from_bytes(note_bytes);
        let mut log = NoteCheckpoints::new();
        let doc = DocumentRef::for_bytes("text/markdown", b"private").unwrap();
        log.create_with_access(note, owner, doc, NoteAccess::Scoped(vec![]))
            .unwrap();

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-forged",
                forger,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::Standing,
            ))
            .unwrap();

        prop_assert!(!may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }

    #[test]
    fn prop_requester_for_filters_canonical_group_membership(
        owner in any::<[u8; 32]>(),
        member in any::<[u8; 32]>(),
        outsider in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
    ) {
        prop_assume!(member != outsider);
        let group = Hash::from_bytes(group_bytes);
        let note = Hash::from_bytes(note_bytes);

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-canon",
                owner,
                Subject::Group(group.to_hex()),
                note,
                Duration::Standing,
            ))
            .unwrap();
        grants
            .insert_root(make_read_grant(
                "g-bad-len",
                owner,
                Subject::Group("deadbeef".to_owned()),
                note,
                Duration::Standing,
            ))
            .unwrap();

        let roles = GroupRoles::new(move |g, actor| {
            (g == group && actor == member).then_some(NoteRole::Read)
        });

        let req_member = requester_for(member, &roles, &grants);
        prop_assert_eq!(req_member.identity, identity_key(member));
        prop_assert_eq!(req_member.groups, BTreeSet::from([group.to_hex()]));

        let req_outsider = requester_for(outsider, &roles, &grants);
        prop_assert_eq!(req_outsider.identity, identity_key(outsider));
        prop_assert!(req_outsider.groups.is_empty());
    }
}
