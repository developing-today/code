//! Cross-module property-based integration tests spanning `device_delegations`,
//! `grant_authority`, and `grant_store` (#4405).
//!
//! Invariants verified:
//! 1. `DeviceSet::apply` over randomized add/revoke/foreign-signer/self-as-device
//!    delegation streams matches a reference `BTreeSet` oracle, enforces idempotence
//!    and fail-closed rejections, and `remove_account` clears all authorised devices.
//! 2. Persisting randomized `GrantSet`s across `GrantStore::open` drop/reopen
//!    round-trips preserves `GrantSet` equality, sorted `owners()`, and exact
//!    `may_read_with_grants` decisions (including denying unknown notes).
//! 3. Combining `DeviceSet` device delegation with `GrantStore` root/delegated grants
//!    and `may_read_with_grants` preserves owner-rooted delegation across reopen,
//!    revokes downstream access when the root is revoked, and rejects foreign roots
//!    with `GrantStoreError::ForeignRoot` without mutating stored state.
//! 4. `GrantStore::update` is atomic: a refused change (`GrantStoreError::Refused`)
//!    rolls back all in-transaction mutations and preserves prior `may_read_with_grants`
//!    decisions.
//! 5. `Duration::ExpiresAt` boundaries and `Duration::SnapshotOnce` consumption
//!    survive `GrantStore` persistence and match `GrantSet::is_live` and
//!    `may_read_with_grants`.
//! 6. Group-subject grants persisted in `GrantStore` resolve cleanly through
//!    `requester_for` and `may_read_with_grants`, never admitting non-members and
//!    safely ignoring non-hex group identifiers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use p2panda_core::Hash;
use proptest::prelude::*;
use tempfile::tempdir;

use id_core::waiting::AuthorKey;
use id_grants::{
    Delegation, Duration, Grant, GrantId, GrantSet, Operation, Requester, Scope, Subject,
};

use id_store::device_delegations::{
    DelegationOutcome, DeviceDelegation, DeviceDelegationKind, DeviceSet,
};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::grant_store::{GRANT_STORE_FILE_NAME, GrantStore, GrantStoreError};
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteCheckpoints, NoteRole};
use id_store::read_authority::ReadDefaults;

const BASE_NOW: u64 = 1_800_000_000;

fn author(tag: u8) -> AuthorKey {
    [tag; 32]
}

fn note_hash(tag: u8) -> Hash {
    Hash::from_bytes([tag; 32])
}

fn doc_ref(bytes: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", bytes).unwrap()
}

fn make_private_notes(owner: AuthorKey, tags: &[u8]) -> NoteCheckpoints {
    let mut log = NoteCheckpoints::new();
    for &tag in tags {
        log.create_with_access(
            note_hash(tag),
            owner,
            doc_ref(&[tag]),
            NoteAccess::Scoped(vec![]),
        )
        .unwrap();
    }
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

#[derive(Debug, Clone)]
enum DelStep {
    ValidAdd(u8),
    ValidRevoke(u8),
    ForeignSignerAdd(u8, u8),
    ForeignSignerRevoke(u8, u8),
    WrongAccountAdd(u8),
    SelfAsDeviceAdd,
    SelfAsDeviceRevoke,
}

fn arb_del_step() -> impl Strategy<Value = DelStep> {
    prop_oneof![
        (10u8..20).prop_map(DelStep::ValidAdd),
        (10u8..20).prop_map(DelStep::ValidRevoke),
        (10u8..20, 20u8..25).prop_map(|(d, s)| DelStep::ForeignSignerAdd(d, s)),
        (10u8..20, 20u8..25).prop_map(|(d, s)| DelStep::ForeignSignerRevoke(d, s)),
        (10u8..20).prop_map(DelStep::WrongAccountAdd),
        Just(DelStep::SelfAsDeviceAdd),
        Just(DelStep::SelfAsDeviceRevoke),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_device_set_fold_invariants_and_account_removal(
        owner_tag in 1u8..9,
        steps in prop::collection::vec(arb_del_step(), 1..=32),
    ) {
        let acct = identity_key(author(owner_tag));
        let other_acct = identity_key(author(owner_tag + 100));
        let mut set = DeviceSet::new(acct.clone());
        let mut oracle = BTreeSet::new();

        for (idx, step) in steps.iter().enumerate() {
            let ev_id = format!("ev-{idx}");
            match *step {
                DelStep::ValidAdd(d) => {
                    let dev = identity_key(author(d));
                    let del = DeviceDelegation::add(ev_id, acct.clone(), dev.clone(), acct.clone());
                    prop_assert!(del.is_account_signed());
                    prop_assert_eq!(del.kind, DeviceDelegationKind::Add);
                    let expected = if oracle.insert(dev) {
                        DelegationOutcome::Added
                    } else {
                        DelegationOutcome::AlreadyAuthorised
                    };
                    prop_assert_eq!(set.apply(&del), expected);
                }
                DelStep::ValidRevoke(d) => {
                    let dev = identity_key(author(d));
                    let del = DeviceDelegation::revoke(ev_id, acct.clone(), dev.clone(), acct.clone());
                    prop_assert!(del.is_account_signed());
                    prop_assert_eq!(del.kind, DeviceDelegationKind::Revoke);
                    let expected = if oracle.remove(&dev) {
                        DelegationOutcome::Revoked
                    } else {
                        DelegationOutcome::NotAuthorised
                    };
                    prop_assert_eq!(set.apply(&del), expected);
                }
                DelStep::ForeignSignerAdd(d, s) => {
                    let dev = identity_key(author(d));
                    let signer = identity_key(author(s));
                    let del = DeviceDelegation::add(ev_id, acct.clone(), dev, signer);
                    prop_assert!(!del.is_account_signed());
                    prop_assert_eq!(set.apply(&del), DelegationOutcome::RejectedForeignSigner);
                }
                DelStep::ForeignSignerRevoke(d, s) => {
                    let dev = identity_key(author(d));
                    let signer = identity_key(author(s));
                    let del = DeviceDelegation::revoke(ev_id, acct.clone(), dev, signer);
                    prop_assert!(!del.is_account_signed());
                    prop_assert_eq!(set.apply(&del), DelegationOutcome::RejectedForeignSigner);
                }
                DelStep::WrongAccountAdd(d) => {
                    let dev = identity_key(author(d));
                    let del = DeviceDelegation::add(ev_id, other_acct.clone(), dev, other_acct.clone());
                    prop_assert_eq!(set.apply(&del), DelegationOutcome::RejectedForeignSigner);
                }
                DelStep::SelfAsDeviceAdd => {
                    let del = DeviceDelegation::add(ev_id, acct.clone(), acct.clone(), acct.clone());
                    prop_assert_eq!(set.apply(&del), DelegationOutcome::RejectedSelfAsDevice);
                }
                DelStep::SelfAsDeviceRevoke => {
                    let del = DeviceDelegation::revoke(ev_id, acct.clone(), acct.clone(), acct.clone());
                    prop_assert_eq!(set.apply(&del), DelegationOutcome::RejectedSelfAsDevice);
                }
            }
            prop_assert_eq!(set.device_count(), oracle.len());
            prop_assert!(!set.is_authorised(&acct));
        }

        for d in 10u8..20 {
            let dev = identity_key(author(d));
            prop_assert_eq!(set.is_authorised(&dev), oracle.contains(&dev));
        }

        // JSON round-trip of DeviceSet preserves exact state.
        let encoded = serde_json::to_vec(&set).unwrap();
        let decoded: DeviceSet = serde_json::from_slice(&encoded).unwrap();
        prop_assert_eq!(&decoded, &set);

        // Removing the account removes all authorised devices.
        set.remove_account();
        prop_assert_eq!(set.device_count(), 0);
        for d in 10u8..20 {
            let dev = identity_key(author(d));
            prop_assert!(!set.is_authorised(&dev));
        }
    }

    #[test]
    fn prop_grant_store_persistence_roundtrip_drives_may_read_with_grants(
        granted_readers in prop::collection::btree_set(10u8..20, 0..=6),
        revoked_readers in prop::collection::btree_set(10u8..20, 0..=4),
        grant_unknown_note in any::<bool>(),
    ) {
        let owner = author(1);
        let note = note_hash(40);
        let unknown_note = note_hash(99);
        let notes = make_private_notes(owner, &[40]);

        let dir = tempdir().unwrap();
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        let saved = {
            let store = GrantStore::open(&path).unwrap();
            store
                .update(owner, |set| {
                    for &r in &granted_readers {
                        let gid = format!("grant-r{r}");
                        set.insert_root(read_grant(
                            &gid,
                            owner,
                            Subject::Identity(identity_key(author(r))),
                            note,
                        ))?;
                        if revoked_readers.contains(&r) {
                            let _ = set.revoke(&GrantId(gid));
                        }
                    }
                    if grant_unknown_note {
                        set.insert_root(read_grant(
                            "grant-unknown",
                            owner,
                            Subject::Public,
                            unknown_note,
                        ))?;
                    }
                    Ok(())
                })
                .unwrap();
            let owners = store.owners().unwrap();
            prop_assert_eq!(owners, vec![identity_key(owner)]);
            store.load(owner).unwrap()
        };

        let reopened = GrantStore::open(&path).unwrap();
        let loaded = reopened.load(owner).unwrap();
        prop_assert_eq!(&loaded, &saved);

        let groups = GroupRoles::none();
        let defaults = ReadDefaults::none();

        // Owner always reads their own note.
        prop_assert!(may_read_with_grants(
            &notes, note, owner, &groups, &defaults, &loaded, BASE_NOW
        ));

        // Unknown note is always denied even with a Public grant.
        for r in 10u8..20 {
            prop_assert!(!may_read_with_grants(
                &notes,
                unknown_note,
                author(r),
                &groups,
                &defaults,
                &loaded,
                BASE_NOW
            ));
        }

        // Every reader in 10..20 matches (granted && !revoked).
        for r in 10u8..20 {
            let expected = granted_readers.contains(&r) && !revoked_readers.contains(&r);
            let actual = may_read_with_grants(
                &notes,
                note,
                author(r),
                &groups,
                &defaults,
                &loaded,
                BASE_NOW,
            );
            prop_assert_eq!(actual, expected);
        }
    }

    #[test]
    fn prop_delegated_device_grants_survive_store_reopen_and_respect_owner_root(
        device_tag in 20u8..30,
        reader_tag in 30u8..40,
        foreign_tag in 40u8..50,
    ) {
        let owner = author(2);
        let device = author(device_tag);
        let reader = author(reader_tag);
        let foreign = author(foreign_tag);
        let note = note_hash(41);
        let notes = make_private_notes(owner, &[41]);

        // Authorise device under owner's DeviceSet.
        let mut devices = DeviceSet::new(identity_key(owner));
        let add_dev = DeviceDelegation::add(
            "ev-dev",
            identity_key(owner),
            identity_key(device),
            identity_key(owner),
        );
        prop_assert_eq!(devices.apply(&add_dev), DelegationOutcome::Added);
        prop_assert!(devices.is_authorised(&identity_key(device)));

        let dir = tempdir().unwrap();
        let path = dir.path().join(GRANT_STORE_FILE_NAME);

        // Owner issues delegable root grant to authorised device, which delegates to reader.
        {
            let store = GrantStore::open(&path).unwrap();
            store
                .update(owner, |set| {
                    let mut root = read_grant(
                        "root-dev",
                        owner,
                        Subject::Identity(identity_key(device)),
                        note,
                    );
                    root.delegation = Delegation {
                        may_delegate: true,
                        may_redelegate: false,
                    };
                    set.insert_root(root)?;
                    let mut child = read_grant(
                        "child-reader",
                        device,
                        Subject::Identity(identity_key(reader)),
                        note,
                    );
                    child.parent = Some(GrantId("root-dev".to_owned()));
                    let delegator = Requester {
                        identity: identity_key(device),
                        groups: BTreeSet::new(),
                    };
                    set.insert_delegated(child, &delegator, BASE_NOW)?;
                    Ok(())
                })
                .unwrap();

            // Attempting to persist a foreign-rooted grant under owner must fail closed.
            let mut foreign_set = store.load(owner).unwrap();
            foreign_set
                .insert_root(read_grant(
                    "rogue-root",
                    foreign,
                    Subject::Identity(identity_key(foreign)),
                    note,
                ))
                .unwrap();
            let err = store.save(owner, &foreign_set).unwrap_err();
            let is_foreign = matches!(
                err,
                GrantStoreError::ForeignRoot { ref grant, .. } if grant.0 == "rogue-root"
            );
            prop_assert!(is_foreign);
        }

        // Reopen: reader is admitted, foreign is denied.
        {
            let reopened = GrantStore::open(&path).unwrap();
            let loaded = reopened.load(owner).unwrap();
            prop_assert!(may_read_with_grants(
                &notes,
                note,
                reader,
                &GroupRoles::none(),
                &ReadDefaults::none(),
                &loaded,
                BASE_NOW
            ));
            prop_assert!(!may_read_with_grants(
                &notes,
                note,
                foreign,
                &GroupRoles::none(),
                &ReadDefaults::none(),
                &loaded,
                BASE_NOW
            ));

            // Revoking the root grant must deny the delegated reader.
            let revoked = reopened
                .update(owner, |set| Ok(set.revoke(&GrantId("root-dev".to_owned()))))
                .unwrap();
            prop_assert!(revoked);
        }

        let after_revoke = GrantStore::open(&path).unwrap().load(owner).unwrap();
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &after_revoke,
            BASE_NOW
        ));
    }

    #[test]
    fn prop_grant_store_update_atomicity_on_refused_change(
        initial_reader in 10u8..15,
        extra_reader in 15u8..20,
    ) {
        let owner = author(3);
        let note = note_hash(42);
        let notes = make_private_notes(owner, &[42]);

        let store = GrantStore::in_memory().unwrap();
        store
            .update(owner, |set| {
                set.insert_root(read_grant(
                    "init",
                    owner,
                    Subject::Identity(identity_key(author(initial_reader))),
                    note,
                ))?;
                Ok(())
            })
            .unwrap();
        let before = store.load(owner).unwrap();

        // Insert a valid extra grant, then fail with a duplicate GrantId("init").
        let err = store
            .update(owner, |set| {
                set.insert_root(read_grant(
                    "extra",
                    owner,
                    Subject::Identity(identity_key(author(extra_reader))),
                    note,
                ))?;
                set.insert_root(read_grant(
                    "init",
                    owner,
                    Subject::Identity(identity_key(author(extra_reader))),
                    note,
                ))?;
                Ok(())
            })
            .unwrap_err();
        prop_assert!(matches!(err, GrantStoreError::Refused(_)));

        // Stored set and read decisions must be completely unchanged.
        let after = store.load(owner).unwrap();
        prop_assert_eq!(&after, &before);
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            author(initial_reader),
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &after,
            BASE_NOW
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            author(extra_reader),
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &after,
            BASE_NOW
        ));
    }

    #[test]
    fn prop_expiry_boundary_and_snapshot_once_consumption_persist_in_grant_store(
        ttl_secs in 1u64..10_000,
        probe_offset in 0u64..20_000,
    ) {
        let owner = author(4);
        let exp_reader = author(50);
        let snap_reader = author(51);
        let note = note_hash(43);
        let notes = make_private_notes(owner, &[43]);
        let expires_at = BASE_NOW + ttl_secs;

        let dir = tempdir().unwrap();
        let path = dir.path().join(GRANT_STORE_FILE_NAME);
        {
            let store = GrantStore::open(&path).unwrap();
            store
                .update(owner, |set| {
                    let mut exp = read_grant(
                        "expiring",
                        owner,
                        Subject::Identity(identity_key(exp_reader)),
                        note,
                    );
                    exp.duration = Duration::ExpiresAt(expires_at);
                    set.insert_root(exp)?;

                    let mut snap = read_grant(
                        "snap-once",
                        owner,
                        Subject::Identity(identity_key(snap_reader)),
                        note,
                    );
                    snap.duration = Duration::SnapshotOnce;
                    set.insert_root(snap)?;
                    Ok(())
                })
                .unwrap();
        }

        let reopened = GrantStore::open(&path).unwrap();
        let loaded = reopened.load(owner).unwrap();
        let probe_now = BASE_NOW + probe_offset;
        let expected_live = loaded.is_live(&GrantId("expiring".to_owned()), probe_now);
        prop_assert_eq!(
            may_read_with_grants(
                &notes,
                note,
                exp_reader,
                &GroupRoles::none(),
                &ReadDefaults::none(),
                &loaded,
                probe_now
            ),
            expected_live
        );

        // SnapshotOnce admits before consumption, denies after durable consumption.
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            snap_reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &loaded,
            BASE_NOW
        ));
        let consumed = reopened
            .update(owner, |set| {
                Ok(set.consume_snapshot(&GrantId("snap-once".to_owned())))
            })
            .unwrap();
        prop_assert!(consumed);
        drop(reopened);

        let after_consume = GrantStore::open(&path).unwrap().load(owner).unwrap();
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            snap_reader,
            &GroupRoles::none(),
            &ReadDefaults::none(),
            &after_consume,
            BASE_NOW
        ));
    }

    #[test]
    fn prop_group_grants_and_requester_for_resolve_memberships_without_leaking_non_members(
        group_tag in 60u8..70,
        member_tag in 70u8..80,
        outsider_tag in 80u8..90,
    ) {
        let owner = author(5);
        let group = note_hash(group_tag);
        let member = author(member_tag);
        let outsider = author(outsider_tag);
        let note = note_hash(44);
        let notes = make_private_notes(owner, &[44]);

        let store = GrantStore::in_memory().unwrap();
        store
            .update(owner, |set| {
                set.insert_root(read_grant(
                    "grp-valid",
                    owner,
                    Subject::Group(group.to_hex()),
                    note,
                ))?;
                set.insert_root(read_grant(
                    "grp-non-hex",
                    owner,
                    Subject::Group("not-a-valid-32-byte-hex-hash".to_owned()),
                    note,
                ))?;
                Ok(())
            })
            .unwrap();
        let loaded = store.load(owner).unwrap();

        let groups = GroupRoles::new(move |g, who| {
            (g == group && who == member).then_some(NoteRole::Read)
        });

        let req_member = requester_for(member, &groups, &loaded);
        prop_assert_eq!(req_member.identity, identity_key(member));
        prop_assert_eq!(req_member.groups, BTreeSet::from([group.to_hex()]));

        let req_outsider = requester_for(outsider, &groups, &loaded);
        prop_assert_eq!(req_outsider.identity, identity_key(outsider));
        prop_assert!(req_outsider.groups.is_empty());

        prop_assert!(may_read_with_grants(
            &notes,
            note,
            member,
            &groups,
            &ReadDefaults::none(),
            &loaded,
            BASE_NOW
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            outsider,
            &groups,
            &ReadDefaults::none(),
            &loaded,
            BASE_NOW
        ));
    }
}
