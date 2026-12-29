//! Property-based tests for `id_store::read_authority` (audit run 213036).

use std::collections::BTreeMap;

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{
    GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use id_store::read_authority::{
    NoteReader, ReadDefaults, ReadLevel, ResolvedRead, may_read, resolve_for, resolve_read,
    role_for,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn grant_strategy() -> impl Strategy<Value = NoteGrant> {
    prop_oneof![
        (1u8..=6u8, role_strategy()).prop_map(|(u, role)| NoteGrant {
            principal: NotePrincipal::User(author(u)),
            role,
        }),
        (1u8..=4u8, role_strategy()).prop_map(|(g, role)| NoteGrant {
            principal: NotePrincipal::Group(hash(g)),
            role,
        }),
    ]
}

fn access_strategy() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec(grant_strategy(), 0..6).prop_map(NoteAccess::Scoped),
    ]
}

proptest! {
    #[test]
    fn prop_resolve_read_precedence_and_determinism(
        object in proptest::option::of(access_strategy()),
        user in proptest::option::of(access_strategy()),
        server in proptest::option::of(access_strategy()),
    ) {
        let defaults = ReadDefaults {
            user_default: user.clone(),
            server_default: server.clone(),
        };
        let resolved = resolve_read(object.as_ref(), &defaults);
        let expected = if let Some(access) = object {
            ResolvedRead {
                level: ReadLevel::Object,
                access,
            }
        } else if let Some(access) = user {
            ResolvedRead {
                level: ReadLevel::UserDefault,
                access,
            }
        } else if let Some(access) = server {
            ResolvedRead {
                level: ReadLevel::ServerConfig,
                access,
            }
        } else {
            ResolvedRead {
                level: ReadLevel::Public,
                access: NoteAccess::Public,
            }
        };
        prop_assert_eq!(resolved, expected);
    }

    #[test]
    fn prop_role_for_owner_admin_public_read_and_group_role_cap(
        owner_id in 1u8..=6u8,
        reader_id in 1u8..=6u8,
        access in access_strategy(),
        memberships in prop::collection::vec((1u8..=4u8, role_strategy()), 0..4),
    ) {
        let owner = author(owner_id);
        let reader = author(reader_id);
        let mut group_map: BTreeMap<Hash, NoteRole> = BTreeMap::new();
        for (g, r) in memberships {
            group_map.insert(hash(g), r);
        }
        // The closure takes its own clone: the expected-value computation
        // below still reads the original map (E0382 otherwise). The map is
        // not mutated after this point, so the snapshot is equivalent.
        let group_map_live = group_map.clone();
        let groups = GroupRoles::new(move |group, member| {
            if member == reader {
                group_map_live.get(&group).copied()
            } else {
                None
            }
        });

        let actual = role_for(owner, &access, reader, &groups);
        let expected = if reader == owner {
            Some(NoteRole::Admin)
        } else {
            match &access {
                NoteAccess::Public => Some(NoteRole::Write),
                NoteAccess::Scoped(grants) => {
                    let mut best: Option<NoteRole> = None;
                    for g in grants {
                        let candidate = match g.principal {
                            NotePrincipal::User(u) if u == reader => Some(g.role),
                            NotePrincipal::Group(grp) => {
                                group_map.get(&grp).map(|m_role| (*m_role).min(g.role))
                            }
                            NotePrincipal::User(_) => None,
                        };
                        if let Some(role) = candidate {
                            best = Some(best.map_or(role, |prev| prev.max(role)));
                        }
                    }
                    best
                }
            }
        };
        prop_assert_eq!(actual, expected);
    }

    #[test]
    fn prop_unknown_note_denies_without_existence_leak(
        unknown_note in 50u8..=250u8,
        reader_id in 1u8..=6u8,
        user in proptest::option::of(access_strategy()),
        server in proptest::option::of(access_strategy()),
    ) {
        let log = NoteCheckpoints::new();
        let defaults = ReadDefaults {
            user_default: user,
            server_default: server,
        };
        prop_assert_eq!(resolve_for(&log, hash(unknown_note), &defaults), None);
        prop_assert!(!may_read(
            &log,
            hash(unknown_note),
            author(reader_id),
            &GroupRoles::none(),
            &defaults,
        ));
    }

    #[test]
    fn prop_note_reader_uses_owner_default_and_matches_may_read(
        owner_a_default in proptest::option::of(access_strategy()),
        owner_b_default in proptest::option::of(access_strategy()),
        server_default in proptest::option::of(access_strategy()),
        explicit_policy in proptest::option::of(access_strategy()),
        reader_id in 1u8..=6u8,
    ) {
        let Ok(doc) = DocumentRef::for_bytes("text/markdown", b"note-body") else {
            return Err(TestCaseError::fail("DocumentRef::for_bytes failed"));
        };
        let mut log = NoteCheckpoints::new();
        let note_a = hash(10);
        let note_b = hash(11);
        let owner_a = author(1);
        let owner_b = author(2);

        if let Some(policy) = explicit_policy {
            if log
                .create_with_access(note_a, owner_a, doc.clone(), policy)
                .is_err()
            {
                return Err(TestCaseError::fail("create_with_access failed"));
            }
        } else if log.create(note_a, owner_a, doc.clone()).is_err() {
            return Err(TestCaseError::fail("create note_a failed"));
        }
        if log.create(note_b, owner_b, doc).is_err() {
            return Err(TestCaseError::fail("create note_b failed"));
        }

        let mut user_defaults: BTreeMap<AuthorKey, NoteAccess> = BTreeMap::new();
        if let Some(a_def) = owner_a_default.clone() {
            user_defaults.insert(owner_a, a_def);
        }
        if let Some(b_def) = owner_b_default.clone() {
            user_defaults.insert(owner_b, b_def);
        }

        let reader = author(reader_id);
        let groups = GroupRoles::none();
        let reader_ctx = NoteReader::new(&log, reader, &groups, &user_defaults, server_default.clone());

        let defaults_a = ReadDefaults {
            user_default: owner_a_default,
            server_default: server_default.clone(),
        };
        let defaults_b = ReadDefaults {
            user_default: owner_b_default,
            server_default: server_default,
        };

        prop_assert_eq!(reader_ctx.resolve(note_a), resolve_for(&log, note_a, &defaults_a));
        prop_assert_eq!(reader_ctx.resolve(note_b), resolve_for(&log, note_b, &defaults_b));
        prop_assert_eq!(
            reader_ctx.may_read(&note_a),
            may_read(&log, note_a, reader, &groups, &defaults_a),
        );
        prop_assert_eq!(
            reader_ctx.may_read(&note_b),
            may_read(&log, note_b, reader, &groups, &defaults_b),
        );
        prop_assert_eq!(reader_ctx.resolve(hash(99)), None);
        prop_assert!(!reader_ctx.may_read(&hash(99)));
    }
}
