//! Pass-5 property-based audit suite for `id_store::grant_authority` (run `053748`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-31T05:37:48Z
//! - Local timestamp: 2026-12-30T23:37:48-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-31T05:37:48Z|2026-12-30T23:37:48-06:00`
//! - Refs: #14790, #22244, #5678, #5799
//!
//! Invariants covered:
//! 1. Owner-issued `Subject::Group` standing grants admit members resolved by `GroupRoles`
//!    and exclude non-members, matching `requester_for(...).groups`.
//! 2. `Duration::ExpiresAt` grants admit strictly before expiry, deny strictly after expiry,
//!    and revocation immediately denies access even prior to expiry.
//! 3. Grants are strictly monotonic over baseline `#5678` read authority: revoked, expired,
//!    or foreign grants never diminish access already granted by `read_authority::may_read`.
//! 4. Object-scoped grants on `note_a` never leak read access to a distinct private `note_b`.

use std::collections::BTreeSet;

use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints, NoteRole};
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
    let doc = DocumentRef::for_bytes("text/markdown", b"pass5-audit-053748").map_err(err_case)?;
    notes
        .create_with_access(note, owner, doc, NoteAccess::Scoped(Vec::new()))
        .map_err(err_case)?;
    Ok(notes)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Owner-issued `Subject::Group` grants admit resolved group members and
    /// exclude non-members, with `requester_for` reflecting exact membership.
    #[test]
    fn prop_group_grant_admits_resolved_members_and_excludes_non_members(
        note_bytes in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        member in any::<[u8; 32]>(),
        outsider in any::<[u8; 32]>(),
        now in 1u64..10_000_000u64,
    ) {
        prop_assume!(owner != member);
        prop_assume!(owner != outsider);
        prop_assume!(member != outsider);

        let note = Hash::from_bytes(note_bytes);
        let group = Hash::from_bytes(group_bytes);
        let notes = private_note_store(note, owner)?;

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-group",
                owner,
                Subject::Group(group.to_hex()),
                note,
                Duration::Standing,
            ))
            .map_err(err_case)?;

        let groups = GroupRoles::new(move |g, reader| {
            (g == group && reader == member).then_some(NoteRole::Read)
        });

        prop_assert_eq!(
            requester_for(member, &groups, &grants).groups,
            BTreeSet::from([group.to_hex()])
        );
        prop_assert!(requester_for(outsider, &groups, &grants).groups.is_empty());

        prop_assert!(may_read_with_grants(
            &notes,
            note,
            member,
            &groups,
            &ReadDefaults::none(),
            &grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            outsider,
            &groups,
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }

    /// Expiring grants admit strictly before expiry, deny strictly after expiry,
    /// and revocation denies immediately even before the expiry timestamp.
    #[test]
    fn prop_expiry_boundary_and_revocation_monotonicity(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        expiry in 100u64..10_000_000u64,
        before_delta in 1u64..99u64,
        after_delta in 1u64..1_000u64,
    ) {
        prop_assume!(owner != reader);
        let note = Hash::from_bytes(note_bytes);
        let notes = private_note_store(note, owner)?;

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-exp",
                owner,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::ExpiresAt(expiry),
            ))
            .map_err(err_case)?;

        let t_before = expiry.saturating_sub(before_delta);
        let t_after = expiry.saturating_add(after_delta);

        prop_assert!(may_read_with_grants(
            &notes,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            t_before,
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            t_after,
        ));

        grants.revoke(&GrantId("g-exp".to_owned()));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            t_before,
        ));
    }

    /// Grants are strictly additive over `#5678` read authority: revoked, expired,
    /// or foreign grants never remove read access on an open note.
    #[test]
    fn prop_grant_never_diminishes_baseline_read_authority(
        note_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        foreign in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        now in 1_000u64..10_000_000u64,
    ) {
        prop_assume!(owner != foreign);
        let note = Hash::from_bytes(note_bytes);
        let mut notes = NoteCheckpoints::new();
        let doc = DocumentRef::for_bytes("text/markdown", b"open-note").map_err(err_case)?;
        notes.create(note, owner, doc).map_err(err_case)?;

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-revoked",
                owner,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::ExpiresAt(now.saturating_sub(50)),
            ))
            .map_err(err_case)?;
        grants.revoke(&GrantId("g-revoked".to_owned()));
        grants
            .insert_root(make_read_grant(
                "g-foreign",
                foreign,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::Standing,
            ))
            .map_err(err_case)?;

        prop_assert!(may_read_with_grants(
            &notes,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &GrantSet::new(),
            now,
        ));
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }

    /// An object-scoped grant on `note_a` admits access to `note_a` only and
    /// never leaks read access to a distinct private `note_b` of the same owner.
    #[test]
    fn prop_object_scope_isolation_across_notes(
        note_a_bytes in any::<[u8; 32]>(),
        note_b_bytes in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        reader in any::<[u8; 32]>(),
        public_grant in any::<bool>(),
        now in 1u64..10_000_000u64,
    ) {
        prop_assume!(note_a_bytes != note_b_bytes);
        prop_assume!(owner != reader);

        let note_a = Hash::from_bytes(note_a_bytes);
        let note_b = Hash::from_bytes(note_b_bytes);
        let mut notes = private_note_store(note_a, owner)?;
        let doc_b = DocumentRef::for_bytes("text/markdown", b"private-b").map_err(err_case)?;
        notes
            .create_with_access(note_b, owner, doc_b, NoteAccess::Scoped(Vec::new()))
            .map_err(err_case)?;

        let subject = if public_grant {
            Subject::Public
        } else {
            Subject::Identity(identity_key(reader))
        };
        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "g-note-a",
                owner,
                subject,
                note_a,
                Duration::Standing,
            ))
            .map_err(err_case)?;

        prop_assert!(may_read_with_grants(
            &notes,
            note_a,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note_b,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &grants,
            now,
        ));
    }
}
