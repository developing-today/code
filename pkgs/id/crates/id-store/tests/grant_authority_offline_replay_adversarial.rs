//! Defensive offline-replay adversarial tests for `id_store::grant_authority` (#14790).
//!
//! Covers delegated-chain root verification and parent revocation cascades,
//! `Duration::SnapshotOnce` replay prevention after consumption, exact inclusive
//! `Duration::ExpiresAt` boundary semantics, operation/scope isolation
//! (`Write`-only and `Collection`-only grants must not admit note reads), and
//! strict canonical 64-character lowercase hex filtering in `requester_for`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::waiting::AuthorKey;
use id_grants::{
    Delegation, Duration, Grant, GrantId, GrantSet, Operation, Requester, Scope, Subject,
};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints, NoteRole};
use id_store::read_authority::ReadDefaults;
use p2panda_core::Hash;

const NOW: u64 = 1_800_000_000;

fn hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn private_note(owner: AuthorKey, note: Hash) -> NoteCheckpoints {
    let mut log = NoteCheckpoints::new();
    let doc = DocumentRef::for_bytes("text/markdown", b"confidential").unwrap();
    log.create_with_access(note, owner, doc, NoteAccess::Scoped(Vec::new()))
        .unwrap();
    log
}

fn read_grant(name: &str, issuer: AuthorKey, subject: Subject, note: Hash) -> Grant {
    Grant {
        id: GrantId(name.to_owned()),
        issuer: identity_key(issuer),
        subject,
        scopes: BTreeSet::from([Scope::Object(note.to_hex())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    }
}

#[test]
fn offline_replay_delegated_chain_requires_owner_root_and_cascades_parent_revocation() {
    let owner = author(1);
    let delegatee = author(2);
    let final_reader = author(3);
    let imposter = author(9);
    let note = hash(10);
    let log = private_note(owner, note);

    // Owner issues a delegable root grant to delegatee; delegatee delegates to final_reader.
    let mut grants = GrantSet::new();
    let mut root = read_grant(
        "root-owner",
        owner,
        Subject::Identity(identity_key(delegatee)),
        note,
    );
    root.delegation = Delegation {
        may_delegate: true,
        may_redelegate: false,
    };
    grants.insert_root(root).unwrap();

    let mut child = read_grant(
        "child-from-delegatee",
        delegatee,
        Subject::Identity(identity_key(final_reader)),
        note,
    );
    child.parent = Some(GrantId("root-owner".to_owned()));
    let delegator = Requester {
        identity: identity_key(delegatee),
        groups: BTreeSet::new(),
    };
    grants.insert_delegated(child, &delegator, NOW).unwrap();

    assert!(may_read_with_grants(
        &log,
        note,
        final_reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        NOW,
    ));

    // Revoking the parent root grant must immediately invalidate the delegated child.
    assert!(grants.revoke(&GrantId("root-owner".to_owned())));
    assert!(!may_read_with_grants(
        &log,
        note,
        final_reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        NOW,
    ));

    // A valid delegation chain rooted in a non-owner imposter must admit nobody.
    let mut imposter_grants = GrantSet::new();
    let mut fake_root = read_grant(
        "fake-root",
        imposter,
        Subject::Identity(identity_key(delegatee)),
        note,
    );
    fake_root.delegation = Delegation {
        may_delegate: true,
        may_redelegate: false,
    };
    imposter_grants.insert_root(fake_root).unwrap();
    let mut fake_child = read_grant(
        "fake-child",
        delegatee,
        Subject::Identity(identity_key(final_reader)),
        note,
    );
    fake_child.parent = Some(GrantId("fake-root".to_owned()));
    imposter_grants
        .insert_delegated(fake_child, &delegator, NOW)
        .unwrap();

    assert!(!may_read_with_grants(
        &log,
        note,
        final_reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &imposter_grants,
        NOW,
    ));
}

#[test]
fn offline_replay_snapshot_once_grant_fails_closed_after_consumption() {
    let owner = author(1);
    let reader = author(2);
    let note = hash(20);
    let log = private_note(owner, note);

    let mut grants = GrantSet::new();
    let mut snap = read_grant(
        "snap-1",
        owner,
        Subject::Identity(identity_key(reader)),
        note,
    );
    snap.duration = Duration::SnapshotOnce;
    grants.insert_root(snap).unwrap();

    assert!(may_read_with_grants(
        &log,
        note,
        reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        NOW,
    ));

    // Consuming the snapshot once prevents any subsequent replay of the same grant.
    // On current main consume_snapshot() returns whether the grant is a
    // known snapshot_once grant (id-grants lib.rs docs), not whether this
    // call was the consuming one; single use is enforced by authorize()
    // denying the consumed grant, and the consumed set still holds it once
    // (cf. id-grants' own grants_boundary_0924z test).
    assert!(grants.consume_snapshot(&GrantId("snap-1".to_owned())));
    assert!(grants.consume_snapshot(&GrantId("snap-1".to_owned())));
    assert_eq!(grants.consumed_count(), 1);
    assert!(!may_read_with_grants(
        &log,
        note,
        reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        NOW,
    ));
}

#[test]
fn offline_replay_expires_at_exact_inclusive_boundary_and_u64_max() {
    let owner = author(1);
    let reader = author(2);
    let note = hash(30);
    let log = private_note(owner, note);

    let mut grants = GrantSet::new();
    let mut expiring = read_grant(
        "exp-1",
        owner,
        Subject::Identity(identity_key(reader)),
        note,
    );
    expiring.duration = Duration::ExpiresAt(NOW);
    grants.insert_root(expiring).unwrap();

    // ExpiresAt is inclusive: exact expiry instant is allowed; NOW + 1 and u64::MAX fail closed.
    assert!(may_read_with_grants(
        &log,
        note,
        reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        NOW,
    ));
    assert!(!may_read_with_grants(
        &log,
        note,
        reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        NOW + 1,
    ));
    assert!(!may_read_with_grants(
        &log,
        note,
        reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        u64::MAX,
    ));
}

#[test]
fn offline_replay_non_read_operations_and_collection_scopes_do_not_admit_note_reads() {
    let owner = author(1);
    let reader = author(2);
    let note = hash(40);
    let log = private_note(owner, note);

    // Write-only and Append-only grants must not admit Operation::Read.
    let mut grants = GrantSet::new();
    let write_only = Grant {
        id: GrantId("write-only".to_owned()),
        issuer: identity_key(owner),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Object(note.to_hex())]),
        operations: BTreeSet::from([Operation::Write, Operation::Append]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    grants.insert_root(write_only).unwrap();

    // Collection-scoped read grant must not match a note (collection: None).
    let collection_only = Grant {
        id: GrantId("col-only".to_owned()),
        issuer: identity_key(owner),
        subject: Subject::Identity(identity_key(reader)),
        scopes: BTreeSet::from([Scope::Collection(note.to_hex())]),
        operations: BTreeSet::from([Operation::Read]),
        duration: Duration::Standing,
        delegation: Delegation::default(),
        parent: None,
    };
    grants.insert_root(collection_only).unwrap();

    assert!(!may_read_with_grants(
        &log,
        note,
        reader,
        &GroupRoles::none(),
        &ReadDefaults::none(),
        &grants,
        NOW,
    ));
}

#[test]
fn offline_replay_requester_for_rejects_malformed_and_non_canonical_group_hex() {
    let owner = author(1);
    let reader = author(4);
    let note = hash(50);
    let group = hash(0xcd);
    let canonical_hex = group.to_hex();

    let malformed_subjects = [
        canonical_hex[..63].to_owned(),
        format!("{canonical_hex}0"),
        format!("0x{canonical_hex}"),
        format!(" {canonical_hex}"),
        format!("{canonical_hex}\n"),
        "g".repeat(64),
        canonical_hex.to_ascii_uppercase(),
    ];

    let mut grants = GrantSet::new();
    for (idx, bad_group) in malformed_subjects.iter().enumerate() {
        grants
            .insert_root(read_grant(
                &format!("bad-{idx}"),
                owner,
                Subject::Group(bad_group.clone()),
                note,
            ))
            .unwrap();
    }

    let groups = GroupRoles::new(move |g, member| {
        (g == group && member == reader).then_some(NoteRole::Read)
    });

    let req = requester_for(reader, &groups, &grants);
    assert_eq!(req.identity, identity_key(reader));
    assert!(req.groups.is_empty());

    // Adding the single canonical lowercase hex group grant admits only that group.
    grants
        .insert_root(read_grant(
            "good-canonical",
            owner,
            Subject::Group(canonical_hex.clone()),
            note,
        ))
        .unwrap();
    let req_after = requester_for(reader, &groups, &grants);
    assert_eq!(req_after.groups, BTreeSet::from([canonical_hex]));
}
