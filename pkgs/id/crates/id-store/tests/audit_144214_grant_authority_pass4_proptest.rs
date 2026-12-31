//! Pass 4 property-based audit suite for `id_store::grant_authority` (run `144214`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T14:42:14Z
//! - Local timestamp: 2026-12-30T08:42:14-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T14:42:14Z|2026-12-30T08:42:14-06:00`
//! - Refs: #14790, #22244, #5678, #5799
//!
//! Invariants covered:
//! 1. `identity_key` produces canonical 64-character lowercase hex and is injective.
//! 2. Unknown notes are always denied by `may_read_with_grants`, even under an owner-issued
//!    `Subject::Public` standing grant (design invariant 6: non-existence privacy).
//! 3. Owner-rooted `Subject::Identity` standing grants admit the target reader and exclude
//!    unrelated bystanders; foreign-issued grants over the same note admit nobody.
//! 4. `requester_for` ignores malformed or non-canonical group IDs (uppercase/short hex).

use std::collections::BTreeSet;

use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints};
use id_store::read_authority::ReadDefaults;
use p2panda_core::Hash;
use proptest::prelude::*;

fn err_case(err: impl std::fmt::Debug) -> TestCaseError {
    TestCaseError::fail(format!("unexpected error: {err:?}"))
}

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

fn private_note_store(note: Hash, owner: [u8; 32]) -> Result<NoteCheckpoints, TestCaseError> {
    let mut notes = NoteCheckpoints::new();
    let doc = DocumentRef::for_bytes("text/markdown", b"pass4-audit-144214").map_err(err_case)?;
    notes
        .create_with_access(note, owner, doc, NoteAccess::Scoped(Vec::new()))
        .map_err(err_case)?;
    Ok(notes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_identity_key_is_canonical_lowercase_hex_and_injective(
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
    fn prop_unknown_note_denied_even_with_public_standing_grant(
        known_bytes in any::<[u8; 32]>(),
        unknown_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        prop_assume!(known_bytes != unknown_bytes);
        let known = Hash::from_bytes(known_bytes);
        let unknown = Hash::from_bytes(unknown_bytes);
        let notes = private_note_store(known, owner)?;

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-pub-unknown",
                owner,
                Subject::Public,
                unknown,
                Duration::Standing,
            ))
            .map_err(err_case)?;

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
    fn prop_owner_rooted_grant_admits_target_and_foreign_issuer_is_denied(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        foreign in any::<[u8; 32]>(),
        target in any::<[u8; 32]>(),
        bystander in any::<[u8; 32]>(),
        now in 1u64..1_000_000u64,
    ) {
        prop_assume!(owner != foreign);
        prop_assume!(owner != target);
        prop_assume!(owner != bystander);
        prop_assume!(target != bystander);

        let note = Hash::from_bytes(note_bytes);
        let notes = private_note_store(note, owner)?;

        // Foreign-issued grant over owner's note must never admit target.
        let mut foreign_grants = GrantSet::new();
        foreign_grants
            .insert_root(make_read_grant(
                "g-foreign",
                foreign,
                Subject::Identity(identity_key(target)),
                note,
                Duration::Standing,
            ))
            .map_err(err_case)?;
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            target,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &foreign_grants,
            now,
        ));

        // Owner-issued grant admits target, still denies bystander, and always admits owner.
        let mut owner_grants = GrantSet::new();
        owner_grants
            .insert_root(make_read_grant(
                "g-owner",
                owner,
                Subject::Identity(identity_key(target)),
                note,
                Duration::Standing,
            ))
            .map_err(err_case)?;
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            target,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &owner_grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            bystander,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &owner_grants,
            now,
        ));
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            owner,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &owner_grants,
            now,
        ));
    }

    #[test]
    fn prop_requester_for_ignores_non_canonical_group_ids(
        reader in any::<[u8; 32]>(),
        issuer in any::<[u8; 32]>(),
        note_bytes in any::<[u8; 32]>(),
        bad_group in "[A-F0-9]{4,32}",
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
            .map_err(err_case)?;
        let req = requester_for(reader, &GroupRoles::none(), &grants);
        prop_assert_eq!(req.identity, identity_key(reader));
        prop_assert!(req.groups.is_empty());
    }
}
