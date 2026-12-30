//! Cross-module property-based tests for `grant_authority`, `grant_store`, and
//! `read_authority` (#4405, #5678, #12751, #14790, #22244).
//!
//! Covers:
//! - #5678 read-authority precedence (`Object > UserDefault > ServerConfig > Public`)
//!   and design invariant 6 (unknown notes stay denied even under public grants),
//! - `role_for` owner-admin invariant and group-role capping / direct-grant maximization,
//! - grant monotonicity, owner-rooted delegation enforcement, expiry, and revocation,
//! - `GrantStore::in_memory` persistence round-trip and `may_read_with_grants` equivalence,
//! - foreign-root rejection and transactional preservation on refused `GrantStore::update`,
//! - `requester_for` canonical 64-char lowercase hex group matching.

use std::collections::{BTreeMap, BTreeSet};

use id_core::waiting::AuthorKey;
use id_grants::{Delegation, Duration, Grant, GrantId, GrantSet, Operation, Scope, Subject};
use id_store::documents::DocumentRef;
use id_store::grant_authority::{identity_key, may_read_with_grants, requester_for};
use id_store::grant_store::{GrantStore, GrantStoreError};
use id_store::note_checkpoints::{
    GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use id_store::read_authority::{
    NoteReader, ReadDefaults, ReadLevel, may_read, resolve_for, resolve_read, role_for,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_of(tag: u8) -> Hash {
    Hash::from_bytes([tag; 32])
}

fn author_of(tag: u8) -> AuthorKey {
    [tag; 32]
}

fn role_from_idx(idx: u8) -> NoteRole {
    match idx % 3 {
        0 => NoteRole::Read,
        1 => NoteRole::Write,
        _ => NoteRole::Admin,
    }
}

fn sample_access(tag: u8, reader: AuthorKey) -> NoteAccess {
    match tag % 3 {
        0 => NoteAccess::Public,
        1 => NoteAccess::Scoped(Vec::new()),
        _ => NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(reader),
            role: NoteRole::Read,
        }]),
    }
}

fn doc_ref(bytes: &[u8]) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", bytes)
        .map_err(|err| TestCaseError::fail(format!("DocumentRef::for_bytes failed: {err}")))
}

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `resolve_read` always picks the first set level (`Object > UserDefault > ServerConfig > Public`),
    /// and unknown notes remain denied across `resolve_for`, `NoteReader`, `may_read`, and
    /// `may_read_with_grants` even when a standing `Subject::Public` grant exists.
    #[test]
    fn prop_read_authority_precedence_and_unknown_note_denial(
        has_object in any::<bool>(),
        has_user in any::<bool>(),
        has_server in any::<bool>(),
        obj_tag in 0u8..9u8,
        user_tag in 0u8..9u8,
        srv_tag in 0u8..9u8,
        owner_tag in 1u8..64u8,
        reader_tag in 65u8..128u8,
        known_note_tag in 1u8..100u8,
        unknown_note_tag in 101u8..200u8,
        now in 1_000_000u64..2_000_000_000u64,
    ) {
        let owner = author_of(owner_tag);
        let reader = author_of(reader_tag);
        let obj_access = has_object.then(|| sample_access(obj_tag, reader));
        let user_access = has_user.then(|| sample_access(user_tag, reader));
        let srv_access = has_server.then(|| sample_access(srv_tag, reader));
        let defaults = ReadDefaults {
            user_default: user_access.clone(),
            server_default: srv_access.clone(),
        };

        let resolved = resolve_read(obj_access.as_ref(), &defaults);
        if let Some(ref expected) = obj_access {
            prop_assert_eq!(resolved.level, ReadLevel::Object);
            prop_assert_eq!(&resolved.access, expected);
        } else if let Some(ref expected) = user_access {
            prop_assert_eq!(resolved.level, ReadLevel::UserDefault);
            prop_assert_eq!(&resolved.access, expected);
        } else if let Some(ref expected) = srv_access {
            prop_assert_eq!(resolved.level, ReadLevel::ServerConfig);
            prop_assert_eq!(&resolved.access, expected);
        } else {
            prop_assert_eq!(resolved.level, ReadLevel::Public);
            prop_assert_eq!(resolved.access, NoteAccess::Public);
        }

        let mut notes = NoteCheckpoints::new();
        let known_note = hash_of(known_note_tag);
        let unknown_note = hash_of(unknown_note_tag);
        let body = doc_ref(b"known")?;
        notes
            .create(known_note, owner, body)
            .map_err(|err| TestCaseError::fail(format!("create failed: {err}")))?;

        let groups = GroupRoles::none();
        let mut owner_defaults = BTreeMap::new();
        if let Some(u) = user_access {
            owner_defaults.insert(owner, u);
        }
        let note_reader = NoteReader::new(&notes, reader, &groups, &owner_defaults, srv_access);

        // Unknown notes are always denied (design invariant 6), even with a standing public grant.
        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "pub-unknown",
                owner,
                Subject::Public,
                unknown_note,
                Duration::Standing,
            ))
            .map_err(|err| TestCaseError::fail(format!("insert_root failed: {err}")))?;

        prop_assert!(resolve_for(&notes, unknown_note, &defaults).is_none());
        prop_assert!(note_reader.defaults_for(unknown_note).is_none());
        prop_assert!(note_reader.resolve(unknown_note).is_none());
        prop_assert!(!may_read(&notes, unknown_note, reader, &groups, &defaults));
        prop_assert!(!note_reader.may_read(&unknown_note));
        prop_assert!(!may_read_with_grants(
            &notes,
            unknown_note,
            reader,
            &groups,
            &defaults,
            &grants,
            now,
        ));
    }

    /// `role_for` always grants `NoteRole::Admin` to the owner, `NoteRole::Write` to any
    /// non-owner on a public note, caps group roles at the grant's role, and picks the
    /// maximum across direct and group grants.
    #[test]
    fn prop_role_for_owner_admin_and_group_cap_monotonicity(
        owner_tag in 1u8..64u8,
        reader_tag in 65u8..128u8,
        group_tag in 129u8..250u8,
        member_role_idx in 0u8..3u8,
        grant_role_idx in 0u8..3u8,
        direct_role_idx in 0u8..3u8,
    ) {
        let owner = author_of(owner_tag);
        let reader = author_of(reader_tag);
        let group = hash_of(group_tag);
        let member_role = role_from_idx(member_role_idx);
        let grant_role = role_from_idx(grant_role_idx);
        let direct_role = role_from_idx(direct_role_idx);

        let groups = GroupRoles::new(move |g, m| {
            if g == group && m == reader {
                Some(member_role)
            } else {
                None
            }
        });

        // Owner is always Admin on both Public and empty Scoped notes.
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Public, owner, &groups),
            Some(NoteRole::Admin)
        );
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Scoped(Vec::new()), owner, &groups),
            Some(NoteRole::Admin)
        );

        // Any non-owner on a Public note receives Write.
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Public, reader, &groups),
            Some(NoteRole::Write)
        );

        // Group grant caps resolved membership role at the grant's role.
        let group_only = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group),
            role: grant_role,
        }]);
        let capped = member_role.min(grant_role);
        prop_assert_eq!(
            role_for(owner, &group_only, reader, &groups),
            Some(capped)
        );

        // Combining group grant + direct user grant takes the maximum role.
        let combined = NoteAccess::Scoped(vec![
            NoteGrant {
                principal: NotePrincipal::Group(group),
                role: grant_role,
            },
            NoteGrant {
                principal: NotePrincipal::User(reader),
                role: direct_role,
            },
        ]);
        prop_assert_eq!(
            role_for(owner, &combined, reader, &groups),
            Some(capped.max(direct_role))
        );
    }

    /// Grants are monotone over #5678 access, honor owner-rooted chains only,
    /// expire strictly after `ExpiresAt`, and take effect immediately on revocation.
    #[test]
    fn prop_grants_monotone_owner_rooted_expiry_and_revocation(
        owner_tag in 1u8..50u8,
        reader_tag in 51u8..100u8,
        bystander_tag in 101u8..150u8,
        note_tag in 151u8..250u8,
        now in 1_000_000u64..2_000_000_000u64,
        ttl in 1u64..86_400u64,
    ) {
        let owner = author_of(owner_tag);
        let reader = author_of(reader_tag);
        let bystander = author_of(bystander_tag);
        let note = hash_of(note_tag);
        let groups = GroupRoles::none();
        let defaults = ReadDefaults::none();

        let mut notes = NoteCheckpoints::new();
        let body = doc_ref(b"scoped-private")?;
        notes
            .create_with_access(note, owner, body, NoteAccess::Scoped(Vec::new()))
            .map_err(|err| TestCaseError::fail(format!("create_with_access failed: {err}")))?;

        // Owner is admitted by base policy and stays admitted with empty grants.
        prop_assert!(may_read(&notes, note, owner, &groups, &defaults));
        prop_assert!(may_read_with_grants(
            &notes,
            note,
            owner,
            &groups,
            &defaults,
            &GrantSet::new(),
            now,
        ));

        // Non-owner root grant admits nobody.
        let mut foreign_grants = GrantSet::new();
        foreign_grants
            .insert_root(make_read_grant(
                "foreign",
                bystander,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::Standing,
            ))
            .map_err(|err| TestCaseError::fail(format!("insert_root foreign failed: {err}")))?;
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &groups,
            &defaults,
            &foreign_grants,
            now,
        ));

        // Owner-rooted expiring grant admits reader at `now`, denies bystander,
        // denies strictly after expiry, and denies immediately after revocation.
        let expiry = now.saturating_add(ttl);
        let after_expiry = expiry.saturating_add(1);
        let mut owner_grants = GrantSet::new();
        owner_grants
            .insert_root(make_read_grant(
                "expiring",
                owner,
                Subject::Identity(identity_key(reader)),
                note,
                Duration::ExpiresAt(expiry),
            ))
            .map_err(|err| TestCaseError::fail(format!("insert_root owner failed: {err}")))?;

        prop_assert!(may_read_with_grants(
            &notes,
            note,
            reader,
            &groups,
            &defaults,
            &owner_grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            bystander,
            &groups,
            &defaults,
            &owner_grants,
            now,
        ));
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &groups,
            &defaults,
            &owner_grants,
            after_expiry,
        ));

        let revoked = owner_grants.revoke(&GrantId("expiring".to_owned()));
        prop_assert!(revoked);
        prop_assert!(!may_read_with_grants(
            &notes,
            note,
            reader,
            &groups,
            &defaults,
            &owner_grants,
            now,
        ));
    }

    /// Persisting an owner's `GrantSet` in `GrantStore::in_memory` and reloading it
    /// preserves equality, owner listing, and `may_read_with_grants` decisions.
    #[test]
    fn prop_grant_store_roundtrip_and_read_equivalence(
        owner_tag in 1u8..60u8,
        reader_tag in 61u8..120u8,
        other_tag in 121u8..180u8,
        note_tag in 181u8..250u8,
        now in 1_000_000u64..2_000_000_000u64,
        revoke_after_save in any::<bool>(),
    ) {
        let owner = author_of(owner_tag);
        let reader = author_of(reader_tag);
        let other = author_of(other_tag);
        let note = hash_of(note_tag);
        let groups = GroupRoles::none();
        let defaults = ReadDefaults::none();

        let store = GrantStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("GrantStore::in_memory failed: {err}")))?;

        // Owner with no stored row loads the empty set.
        let empty = store
            .load(owner)
            .map_err(|err| TestCaseError::fail(format!("initial load failed: {err}")))?;
        prop_assert_eq!(empty, GrantSet::new());

        let mut expected = GrantSet::new();
        let grant = make_read_grant(
            "persisted",
            owner,
            Subject::Identity(identity_key(reader)),
            note,
            Duration::Standing,
        );
        expected
            .insert_root(grant.clone())
            .map_err(|err| TestCaseError::fail(format!("expected insert_root failed: {err}")))?;

        store
            .update(owner, |set| set.insert_root(grant))
            .map_err(|err| TestCaseError::fail(format!("store.update insert failed: {err}")))?;

        if revoke_after_save {
            let id = GrantId("persisted".to_owned());
            expected.revoke(&id);
            store
                .update(owner, |set| {
                    set.revoke(&id);
                    Ok(())
                })
                .map_err(|err| TestCaseError::fail(format!("store.update revoke failed: {err}")))?;
        }

        let loaded = store
            .load(owner)
            .map_err(|err| TestCaseError::fail(format!("reload failed: {err}")))?;
        prop_assert_eq!(&loaded, &expected);

        let owners = store
            .owners()
            .map_err(|err| TestCaseError::fail(format!("owners() failed: {err}")))?;
        prop_assert_eq!(owners, vec![identity_key(owner)]);

        let mut notes = NoteCheckpoints::new();
        let body = doc_ref(b"stored-grant-note")?;
        notes
            .create_with_access(note, owner, body, NoteAccess::Scoped(Vec::new()))
            .map_err(|err| TestCaseError::fail(format!("create_with_access failed: {err}")))?;

        for candidate in [owner, reader, other] {
            prop_assert_eq!(
                may_read_with_grants(&notes, note, candidate, &groups, &defaults, &loaded, now),
                may_read_with_grants(&notes, note, candidate, &groups, &defaults, &expected, now),
            );
        }
    }

    /// `GrantStore` refuses foreign root grants on both `save` and `update`, leaving any
    /// previously committed `GrantSet` for `owner` untouched.
    #[test]
    fn prop_grant_store_rejects_foreign_root_atomically(
        owner_tag in 1u8..80u8,
        foreign_tag in 81u8..160u8,
        reader_tag in 161u8..220u8,
        note_tag in 221u8..250u8,
    ) {
        let owner = author_of(owner_tag);
        let foreign = author_of(foreign_tag);
        let reader = author_of(reader_tag);
        let note = hash_of(note_tag);

        let store = GrantStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("GrantStore::in_memory failed: {err}")))?;

        let valid_grant = make_read_grant(
            "owner-root",
            owner,
            Subject::Identity(identity_key(reader)),
            note,
            Duration::Standing,
        );
        store
            .update(owner, |set| set.insert_root(valid_grant))
            .map_err(|err| TestCaseError::fail(format!("initial update failed: {err}")))?;
        let before = store
            .load(owner)
            .map_err(|err| TestCaseError::fail(format!("load before failed: {err}")))?;

        let foreign_grant = make_read_grant(
            "foreign-root",
            foreign,
            Subject::Identity(identity_key(reader)),
            note,
            Duration::Standing,
        );

        let mut bad_set = GrantSet::new();
        bad_set
            .insert_root(foreign_grant.clone())
            .map_err(|err| TestCaseError::fail(format!("bad_set insert_root failed: {err}")))?;

        let save_res = store.save(owner, &bad_set);
        prop_assert!(matches!(save_res, Err(GrantStoreError::ForeignRoot { .. })), "expected ForeignRoot on save");

        let update_res = store.update(owner, |set| set.insert_root(foreign_grant));
        prop_assert!(matches!(update_res, Err(GrantStoreError::ForeignRoot { .. })), "expected ForeignRoot on update");

        let after = store
            .load(owner)
            .map_err(|err| TestCaseError::fail(format!("load after failed: {err}")))?;
        prop_assert_eq!(after, before);
    }

    /// `requester_for` resolves canonical 64-char lowercase hex group IDs iff the reader
    /// holds a role in `GroupRoles`, and ignores non-canonical (uppercase or short) group IDs.
    #[test]
    fn prop_requester_for_canonical_hex_group_matching(
        owner_tag in 1u8..64u8,
        reader_tag in 65u8..128u8,
        group_tag in 129u8..200u8,
        note_tag in 201u8..250u8,
        is_member in any::<bool>(),
        now in 1_000_000u64..2_000_000_000u64,
    ) {
        let owner = author_of(owner_tag);
        let reader = author_of(reader_tag);
        let group = hash_of(group_tag);
        let note = hash_of(note_tag);
        let canonical = group.to_hex();
        let uppercase = canonical.to_ascii_uppercase();

        let groups = GroupRoles::new(move |g, m| {
            if is_member && g == group && m == reader {
                Some(NoteRole::Read)
            } else {
                None
            }
        });

        let mut grants = GrantSet::new();
        grants
            .insert_root(make_read_grant(
                "grp-canonical",
                owner,
                Subject::Group(canonical.clone()),
                note,
                Duration::Standing,
            ))
            .map_err(|err| TestCaseError::fail(format!("insert canonical failed: {err}")))?;
        grants
            .insert_root(make_read_grant(
                "grp-upper",
                owner,
                Subject::Group(uppercase.clone()),
                note,
                Duration::Standing,
            ))
            .map_err(|err| TestCaseError::fail(format!("insert upper failed: {err}")))?;
        grants
            .insert_root(make_read_grant(
                "grp-short",
                owner,
                Subject::Group("deadbeef".to_owned()),
                note,
                Duration::Standing,
            ))
            .map_err(|err| TestCaseError::fail(format!("insert short failed: {err}")))?;

        let req = requester_for(reader, &groups, &grants);
        prop_assert_eq!(req.identity, identity_key(reader));
        // The uppercase form is a distinct, non-canonical subject only
        // when the hex actually contains a-f letters: for a hash whose
        // hex is digits only (e.g. tag 129 -> "8181..."), uppercasing
        // is the identity and the "uppercase" subject IS the canonical
        // one, so it is legitimately present when the reader is a member.
        prop_assert!(uppercase == canonical || !req.groups.contains(&uppercase));
        prop_assert!(!req.groups.contains("deadbeef"));
        prop_assert_eq!(req.groups.contains(&canonical), is_member);

        let mut notes = NoteCheckpoints::new();
        let body = doc_ref(b"group-granted")?;
        notes
            .create_with_access(note, owner, body, NoteAccess::Scoped(Vec::new()))
            .map_err(|err| TestCaseError::fail(format!("create_with_access failed: {err}")))?;

        prop_assert_eq!(
            may_read_with_grants(
                &notes,
                note,
                reader,
                &groups,
                &ReadDefaults::none(),
                &grants,
                now,
            ),
            is_member,
        );
    }
}
