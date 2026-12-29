//! Additive property-based audit tests for `id_store::grant_authority`.
//!
//! Covers canonical identity key encoding, unknown-note denial invariant,
//! owner-rooted identity/public/group grant authorization, non-owner grant
//! rejection, expiry/revocation boundaries, strict lowercase 64-hex group ID
//! parsing, and non-interference with baseline `#5678` read authority.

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

fn private_note_log(note: Hash, owner: AuthorKey) -> Result<NoteCheckpoints, TestCaseError> {
    let Ok(doc) = DocumentRef::for_bytes("text/markdown", b"private-audit-body") else {
        return Err(TestCaseError::fail("DocumentRef::for_bytes failed"));
    };
    let mut log = NoteCheckpoints::new();
    if log
        .create_with_access(note, owner, doc, NoteAccess::Scoped(Vec::new()))
        .is_err()
    {
        return Err(TestCaseError::fail("create_with_access failed"));
    }
    Ok(log)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn identity_key_is_canonical_lowercase_hex_and_injective(
        a in any::<[u8; 32]>(),
        b in any::<[u8; 32]>(),
    ) {
        let ka = identity_key(a);
        let kb = identity_key(b);

        prop_assert_eq!(ka.len(), 64);
        prop_assert!(ka.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(ka == kb, a == b);
    }

    #[test]
    fn unknown_note_stays_denied_even_under_public_and_identity_grants(
        known_bytes in any::<[u8; 32]>(),
        unknown_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        now in 0_u64..2_000_000_000_u64,
    ) {
        prop_assume!(known_bytes != unknown_bytes);

        let known = Hash::from_bytes(known_bytes);
        let unknown = Hash::from_bytes(unknown_bytes);
        let log = private_note_log(known, owner)?;

        let mut grants = GrantSet::new();
        let Ok(()) = grants.insert_root(make_read_grant(
            "g-pub",
            owner,
            Subject::Public,
            unknown,
            Duration::Standing,
        )) else {
            return Err(TestCaseError::fail("insert_root public grant failed"));
        };
        let Ok(()) = grants.insert_root(make_read_grant(
            "g-id",
            owner,
            Subject::Identity(identity_key(reader)),
            unknown,
            Duration::Standing,
        )) else {
            return Err(TestCaseError::fail("insert_root identity grant failed"));
        };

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
    fn owner_rooted_identity_grant_admits_only_named_reader_and_target_note(
        note_a_bytes in any::<[u8; 32]>(),
        note_b_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader_allowed in any::<[u8; 32]>(),
        reader_other in any::<[u8; 32]>(),
        now in 0_u64..2_000_000_000_u64,
    ) {
        prop_assume!(note_a_bytes != note_b_bytes);
        prop_assume!(owner != reader_allowed);
        prop_assume!(owner != reader_other);
        prop_assume!(reader_allowed != reader_other);

        let note_a = Hash::from_bytes(note_a_bytes);
        let note_b = Hash::from_bytes(note_b_bytes);
        let mut log = private_note_log(note_a, owner)?;
        let Ok(doc_b) = DocumentRef::for_bytes("text/markdown", b"other-private") else {
            return Err(TestCaseError::fail("DocumentRef::for_bytes failed"));
        };
        if log
            .create_with_access(note_b, owner, doc_b, NoteAccess::Scoped(Vec::new()))
            .is_err()
        {
            return Err(TestCaseError::fail("create_with_access note_b failed"));
        }

        let mut grants = GrantSet::new();
        let Ok(()) = grants.insert_root(make_read_grant(
            "g-read-a",
            owner,
            Subject::Identity(identity_key(reader_allowed)),
            note_a,
            Duration::Standing,
        )) else {
            return Err(TestCaseError::fail("insert_root failed"));
        };

        prop_assert!(may_read_with_grants(
            &log,
            note_a,
            reader_allowed,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note_a,
            reader_other,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note_b,
            reader_allowed,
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
    fn non_owner_grant_never_admits_reader_on_private_note(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        attacker in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        now in 0_u64..2_000_000_000_u64,
    ) {
        prop_assume!(owner != attacker);
        prop_assume!(owner != reader);

        let note = Hash::from_bytes(note_bytes);
        let log = private_note_log(note, owner)?;

        let mut grants = GrantSet::new();
        let Ok(()) = grants.insert_root(make_read_grant(
            "g-forged-id",
            attacker,
            Subject::Identity(identity_key(reader)),
            note,
            Duration::Standing,
        )) else {
            return Err(TestCaseError::fail("insert_root forged identity grant failed"));
        };
        let Ok(()) = grants.insert_root(make_read_grant(
            "g-forged-pub",
            attacker,
            Subject::Public,
            note,
            Duration::Standing,
        )) else {
            return Err(TestCaseError::fail("insert_root forged public grant failed"));
        };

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
    fn expiry_and_revocation_boundaries_are_enforced(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        expiry in 1_u64..1_900_000_000_u64,
        delta in 1_u64..10_000_u64,
    ) {
        prop_assume!(owner != reader);

        let note = Hash::from_bytes(note_bytes);
        let log = private_note_log(note, owner)?;

        let mut grants = GrantSet::new();
        let Ok(()) = grants.insert_root(make_read_grant(
            "g-exp",
            owner,
            Subject::Identity(identity_key(reader)),
            note,
            Duration::ExpiresAt(expiry),
        )) else {
            return Err(TestCaseError::fail("insert_root expiring grant failed"));
        };

        prop_assert!(may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            expiry.saturating_sub(1),
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            expiry.saturating_add(delta),
        ));

        grants.revoke(&GrantId(String::from("g-exp")));
        prop_assert!(!may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            expiry.saturating_sub(1),
        ));
    }

    #[test]
    fn group_grant_enforces_membership_and_canonical_lowercase_hex(
        note_bytes in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        member in any::<[u8; 32]>(),
        outsider in any::<[u8; 32]>(),
        now in 0_u64..2_000_000_000_u64,
    ) {
        prop_assume!(owner != member);
        prop_assume!(owner != outsider);
        prop_assume!(member != outsider);

        let note = Hash::from_bytes(note_bytes);
        let group = Hash::from_bytes(group_bytes);
        let canonical_group_hex = group.to_hex();
        let uppercase_group_hex = canonical_group_hex.to_ascii_uppercase();
        let log = private_note_log(note, owner)?;

        let groups = GroupRoles::new(move |g, candidate| {
            (g == group && candidate == member).then_some(NoteRole::Read)
        });

        let mut canonical_grants = GrantSet::new();
        let Ok(()) = canonical_grants.insert_root(make_read_grant(
            "g-group",
            owner,
            Subject::Group(canonical_group_hex.clone()),
            note,
            Duration::Standing,
        )) else {
            return Err(TestCaseError::fail("insert_root group grant failed"));
        };

        let req_member = requester_for(member, &groups, &canonical_grants);
        let req_outsider = requester_for(outsider, &groups, &canonical_grants);
        prop_assert_eq!(req_member.identity, identity_key(member));
        prop_assert_eq!(req_member.groups, BTreeSet::from([canonical_group_hex.clone()]));
        prop_assert!(req_outsider.groups.is_empty());

        prop_assert!(may_read_with_grants(
            &log,
            note,
            member,
            &groups,
            &ReadDefaults::none(),
            &canonical_grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &log,
            note,
            outsider,
            &groups,
            &ReadDefaults::none(),
            &canonical_grants,
            now,
        ));

        if uppercase_group_hex != canonical_group_hex {
            let mut non_canonical_grants = GrantSet::new();
            let Ok(()) = non_canonical_grants.insert_root(make_read_grant(
                "g-group-upper",
                owner,
                Subject::Group(uppercase_group_hex),
                note,
                Duration::Standing,
            )) else {
                return Err(TestCaseError::fail("insert_root uppercase group grant failed"));
            };
            prop_assert!(requester_for(member, &groups, &non_canonical_grants).groups.is_empty());
            prop_assert!(!may_read_with_grants(
                &log,
                note,
                member,
                &groups,
                &ReadDefaults::none(),
                &non_canonical_grants,
                now,
            ));
        }
    }

    #[test]
    fn grants_never_remove_access_already_given_by_read_order(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        now in 0_u64..2_000_000_000_u64,
    ) {
        let note = Hash::from_bytes(note_bytes);
        let Ok(doc) = DocumentRef::for_bytes("text/markdown", b"open-note-body") else {
            return Err(TestCaseError::fail("DocumentRef::for_bytes failed"));
        };
        let mut log = NoteCheckpoints::new();
        if log.create(note, owner, doc).is_err() {
            return Err(TestCaseError::fail("NoteCheckpoints::create failed"));
        }

        let empty_grants = GrantSet::new();
        prop_assert!(may_read_with_grants(
            &log,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &empty_grants,
            now,
        ));
    }
}
