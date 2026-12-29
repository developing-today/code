#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Complementary property-based audit suite for `id_store::read_authority`
//! (run `055509`, Refs #4405, #20785).
//!
//! Covers:
//! - Multi-owner `NoteReader` isolation: owner A's default never leaks onto owner B's notes,
//!   and `NoteReader::{defaults_for, resolve, may_read}` agree with standalone
//!   `resolve_for` and `may_read`.
//! - Restart rebuild invariance: `NoteCheckpoints::from_events_with_policies` preserves exact
//!   `ReadLevel` fall-through and `may_read` decisions for both unpolicied and policied notes.
//! - Group role cap monotonicity and multi-group supremum under `role_for`.
//! - `ReadDefaults` helper constructor equivalence (`none`, `user`, `server`, `both`).

use std::collections::BTreeMap;

use id_core::waiting::AuthorKey;
use id_store::documents::DocumentRef;
use id_store::note_checkpoints::{
    GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use id_store::read_authority::{
    NoteReader, ReadDefaults, ReadLevel, may_read, resolve_for, resolve_read, role_for,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_u8(b: u8) -> Hash {
    Hash::from_bytes([b; 32])
}

fn author_u8(b: u8) -> AuthorKey {
    [b; 32]
}

fn doc_ref(tag: u8) -> DocumentRef {
    let body = format!("note-body-{tag}");
    DocumentRef::for_bytes("text/markdown", body.as_bytes()).unwrap()
}

fn arb_role() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn arb_grant() -> impl Strategy<Value = NoteGrant> {
    let principal = prop_oneof![
        (1u8..=6u8).prop_map(|b| NotePrincipal::User(author_u8(b))),
        (1u8..=4u8).prop_map(|b| NotePrincipal::Group(hash_u8(b))),
    ];
    (principal, arb_role()).prop_map(|(principal, role)| NoteGrant { principal, role })
}

fn arb_access() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec(arb_grant(), 0..6).prop_map(NoteAccess::Scoped),
    ]
}

proptest! {
    #[test]
    fn prop_note_reader_owner_default_isolation_and_server_fallback(
        owner_a_default in prop::option::of(arb_access()),
        owner_b_default in prop::option::of(arb_access()),
        server_default in prop::option::of(arb_access()),
        obj_policy_a in prop::option::of(arb_access()),
        reader_id in 1u8..=6u8,
        g1_role in prop::option::of(arb_role()),
        g2_role in prop::option::of(arb_role()),
    ) {
        let owner_a = author_u8(1);
        let owner_b = author_u8(2);
        let reader = author_u8(reader_id);

        let note_a = hash_u8(10);
        let note_b = hash_u8(11);
        let unknown_note = hash_u8(99);

        let mut log = NoteCheckpoints::new();
        match &obj_policy_a {
            Some(access) => {
                log.create_with_access(note_a, owner_a, doc_ref(10), access.clone()).unwrap();
            }
            None => {
                log.create(note_a, owner_a, doc_ref(10)).unwrap();
            }
        }
        log.create(note_b, owner_b, doc_ref(11)).unwrap();

        let mut owner_defaults: BTreeMap<AuthorKey, NoteAccess> = BTreeMap::new();
        if let Some(acc) = owner_a_default.clone() {
            owner_defaults.insert(owner_a, acc);
        }
        if let Some(acc) = owner_b_default.clone() {
            owner_defaults.insert(owner_b, acc);
        }

        let groups = GroupRoles::new(move |group, member| {
            if member != reader {
                return None;
            }
            if group == hash_u8(1) {
                g1_role
            } else if group == hash_u8(2) {
                g2_role
            } else {
                None
            }
        });

        let nr = NoteReader::new(&log, reader, &groups, &owner_defaults, server_default.clone());

        // Unknown note is always denied and resolves to None.
        prop_assert_eq!(nr.defaults_for(unknown_note), None);
        prop_assert_eq!(nr.resolve(unknown_note), None);
        prop_assert!(!nr.may_read(&unknown_note));

        // Owner B's note must use owner B's default (never owner A's default).
        let expected_defaults_b = ReadDefaults {
            user_default: owner_b_default.clone(),
            server_default: server_default.clone(),
        };
        prop_assert_eq!(nr.defaults_for(note_b), Some(expected_defaults_b.clone()));
        prop_assert_eq!(
            nr.resolve(note_b),
            resolve_for(&log, note_b, &expected_defaults_b)
        );
        prop_assert_eq!(
            nr.may_read(&note_b),
            may_read(&log, note_b, reader, &groups, &expected_defaults_b)
        );

        // Owner A's note agrees with standalone resolve_for / may_read.
        let expected_defaults_a = ReadDefaults {
            user_default: owner_a_default,
            server_default,
        };
        prop_assert_eq!(nr.defaults_for(note_a), Some(expected_defaults_a.clone()));
        prop_assert_eq!(
            nr.resolve(note_a),
            resolve_for(&log, note_a, &expected_defaults_a)
        );
        prop_assert_eq!(
            nr.may_read(&note_a),
            may_read(&log, note_a, reader, &groups, &expected_defaults_a)
        );
    }

    #[test]
    fn prop_rebuild_from_events_with_policies_preserves_fallthrough_and_read_decisions(
        policied_access in arb_access(),
        user_default in prop::option::of(arb_access()),
        server_default in prop::option::of(arb_access()),
        reader_id in 1u8..=6u8,
    ) {
        let owner = author_u8(1);
        let reader = author_u8(reader_id);
        let plain_note = hash_u8(20);
        let policied_note = hash_u8(21);

        let mut log = NoteCheckpoints::new();
        log.create(plain_note, owner, doc_ref(20)).unwrap();
        log.create_with_access(policied_note, owner, doc_ref(21), policied_access)
            .unwrap();

        let rebuilt = NoteCheckpoints::from_events_with_policies(
            log.events().to_vec(),
            log.policies().unwrap(),
        )
        .unwrap();

        let defaults = ReadDefaults {
            user_default,
            server_default,
        };
        let groups = GroupRoles::none();

        for note in [plain_note, policied_note, hash_u8(88)] {
            prop_assert_eq!(
                resolve_for(&log, note, &defaults),
                resolve_for(&rebuilt, note, &defaults)
            );
            prop_assert_eq!(
                may_read(&log, note, reader, &groups, &defaults),
                may_read(&rebuilt, note, reader, &groups, &defaults)
            );
        }
    }

    #[test]
    fn prop_group_role_cap_monotonicity_and_multi_group_supremum(
        grants in prop::collection::vec(arb_grant(), 0..8),
        g1_member in prop::option::of(arb_role()),
        g2_member in prop::option::of(arb_role()),
        g3_member in prop::option::of(arb_role()),
    ) {
        let owner = author_u8(1);
        let reader = author_u8(5);
        let access = NoteAccess::Scoped(grants.clone());

        let groups_full = GroupRoles::new(move |group, member| {
            if member != reader {
                return None;
            }
            if group == hash_u8(1) {
                g1_member
            } else if group == hash_u8(2) {
                g2_member
            } else if group == hash_u8(3) {
                g3_member
            } else {
                None
            }
        });

        let groups_without_g3 = GroupRoles::new(move |group, member| {
            if member != reader {
                return None;
            }
            if group == hash_u8(1) {
                g1_member
            } else if group == hash_u8(2) {
                g2_member
            } else {
                None
            }
        });

        let full_role = role_for(owner, &access, reader, &groups_full);
        let reduced_role = role_for(owner, &access, reader, &groups_without_g3);

        // Removing a group membership can never increase the effective role.
        prop_assert!(reduced_role <= full_role);

        // Compute expected supremum directly.
        let mut expected: Option<NoteRole> = None;
        for grant in &grants {
            let candidate = match grant.principal {
                NotePrincipal::User(u) if u == reader => Some(grant.role),
                NotePrincipal::Group(g) => {
                    let member_role = if g == hash_u8(1) {
                        g1_member
                    } else if g == hash_u8(2) {
                        g2_member
                    } else if g == hash_u8(3) {
                        g3_member
                    } else {
                        None
                    };
                    member_role.map(|mr| mr.min(grant.role))
                }
                _ => None,
            };
            if let Some(r) = candidate {
                expected = Some(expected.map_or(r, |b| b.max(r)));
            }
        }
        prop_assert_eq!(full_role, expected);
    }

    #[test]
    fn prop_read_defaults_constructors_match_resolve_read_levels(
        user_acc in arb_access(),
        server_acc in arb_access(),
    ) {
        let none_res = resolve_read(None, &ReadDefaults::none());
        prop_assert_eq!(none_res.level, ReadLevel::Public);
        prop_assert_eq!(none_res.access, NoteAccess::Public);

        let user_res = resolve_read(None, &ReadDefaults::user(user_acc.clone()));
        prop_assert_eq!(user_res.level, ReadLevel::UserDefault);
        prop_assert_eq!(user_res.access, user_acc.clone());

        let server_res = resolve_read(None, &ReadDefaults::server(server_acc.clone()));
        prop_assert_eq!(server_res.level, ReadLevel::ServerConfig);
        prop_assert_eq!(server_res.access, server_acc.clone());

        let both_res = resolve_read(None, &ReadDefaults::both(user_acc.clone(), server_acc));
        prop_assert_eq!(both_res.level, ReadLevel::UserDefault);
        prop_assert_eq!(both_res.access, user_acc);
    }
}
