//! Property-based audit test suite for `id_store::read_authority`.
//!
//! Strictly additive integration test verifying:
//! - #5678 4-level read precedence (`Object` > `UserDefault` > `ServerConfig` > `Public`)
//! - `ReadDefaults` helper constructors
//! - `role_for` owner supremacy, public role, scoped direct/group grant lattice,
//!   group-role capping, and grant-order permutation invariance
//! - Unknown-note denial (no existence leakage)
//! - Live vs. `from_events_with_policies` rebuild preservation of fall-through
//! - `NoteReader` per-owner default isolation and equivalence with `resolve_for`/`may_read`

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

fn make_hash(byte: u8) -> Hash {
    Hash::from_bytes([byte; 32])
}

fn make_author(byte: u8) -> AuthorKey {
    [byte; 32]
}

fn role_from_u8(v: u8) -> NoteRole {
    match v % 3 {
        0 => NoteRole::Read,
        1 => NoteRole::Write,
        _ => NoteRole::Admin,
    }
}

fn access_from_spec(is_public: bool, user_byte: u8, role_tag: u8, has_grant: bool) -> NoteAccess {
    if is_public {
        NoteAccess::Public
    } else if has_grant {
        NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::User(make_author(user_byte)),
            role: role_from_u8(role_tag),
        }])
    } else {
        NoteAccess::Scoped(Vec::new())
    }
}

proptest! {
    #[test]
    fn prop_resolve_read_strict_precedence(
        obj_spec in prop::option::of((any::<bool>(), any::<u8>(), any::<u8>(), any::<bool>())),
        usr_spec in prop::option::of((any::<bool>(), any::<u8>(), any::<u8>(), any::<bool>())),
        srv_spec in prop::option::of((any::<bool>(), any::<u8>(), any::<u8>(), any::<bool>())),
    ) {
        let obj = obj_spec.map(|(p, u, r, g)| access_from_spec(p, u, r, g));
        let usr = usr_spec.map(|(p, u, r, g)| access_from_spec(p, u, r, g));
        let srv = srv_spec.map(|(p, u, r, g)| access_from_spec(p, u, r, g));

        let defaults = match (&usr, &srv) {
            (None, None) => ReadDefaults::none(),
            (Some(u), None) => ReadDefaults::user(u.clone()),
            (None, Some(s)) => ReadDefaults::server(s.clone()),
            (Some(u), Some(s)) => ReadDefaults::both(u.clone(), s.clone()),
        };

        let resolved = resolve_read(obj.as_ref(), &defaults);

        if let Some(expected) = obj {
            prop_assert_eq!(resolved, ResolvedRead { level: ReadLevel::Object, access: expected });
        } else if let Some(expected) = usr {
            prop_assert_eq!(resolved, ResolvedRead { level: ReadLevel::UserDefault, access: expected });
        } else if let Some(expected) = srv {
            prop_assert_eq!(resolved, ResolvedRead { level: ReadLevel::ServerConfig, access: expected });
        } else {
            prop_assert_eq!(
                resolved,
                ResolvedRead {
                    level: ReadLevel::Public,
                    access: NoteAccess::Public,
                }
            );
        }
    }

    #[test]
    fn prop_role_for_lattice_and_permutation_invariance(
        owner_byte in 1u8..=4u8,
        reader_byte in 1u8..=4u8,
        is_public in any::<bool>(),
        grant_specs in prop::collection::vec((any::<bool>(), 1u8..=4u8, 0u8..=2u8), 0..=8),
        member_group_byte in 1u8..=4u8,
        member_group_role_tag in prop::option::of(0u8..=2u8),
    ) {
        let owner = make_author(owner_byte);
        let reader = make_author(reader_byte);
        let member_group = make_hash(member_group_byte);
        let member_group_role = member_group_role_tag.map(role_from_u8);

        let groups = GroupRoles::new(move |group, who| {
            if group == member_group && who == reader {
                member_group_role
            } else {
                None
            }
        });

        let grants: Vec<NoteGrant> = grant_specs
            .iter()
            .map(|&(is_group, target, rtag)| NoteGrant {
                principal: if is_group {
                    NotePrincipal::Group(make_hash(target))
                } else {
                    NotePrincipal::User(make_author(target))
                },
                role: role_from_u8(rtag),
            })
            .collect();

        let access = if is_public {
            NoteAccess::Public
        } else {
            NoteAccess::Scoped(grants.clone())
        };

        let got = role_for(owner, &access, reader, &groups);

        if reader == owner {
            prop_assert_eq!(got, Some(NoteRole::Admin));
        } else if is_public {
            prop_assert_eq!(got, Some(NoteRole::Write));
        } else {
            let mut expected: Option<NoteRole> = None;
            for g in &grants {
                let candidate = match g.principal {
                    NotePrincipal::User(u) if u == reader => Some(g.role),
                    NotePrincipal::Group(grp) if grp == member_group => {
                        member_group_role.map(|mr| mr.min(g.role))
                    }
                    _ => None,
                };
                if let Some(c) = candidate {
                    expected = Some(expected.map_or(c, |b| b.max(c)));
                }
            }
            prop_assert_eq!(got, expected);

            let mut reversed = grants;
            reversed.reverse();
            let got_rev = role_for(owner, &NoteAccess::Scoped(reversed), reader, &groups);
            prop_assert_eq!(got_rev, got);
        }
    }

    #[test]
    fn prop_group_grant_cap_never_escalates(
        grant_role_tag in 0u8..=2u8,
        member_role_tag in 0u8..=2u8,
        group_byte in any::<u8>(),
    ) {
        let owner = make_author(1);
        let reader = make_author(2);
        let group_id = make_hash(group_byte);
        let g_role = role_from_u8(grant_role_tag);
        let m_role = role_from_u8(member_role_tag);

        let groups = GroupRoles::new(move |g, m| {
            if g == group_id && m == reader {
                Some(m_role)
            } else {
                None
            }
        });
        let access = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group_id),
            role: g_role,
        }]);

        let effective = role_for(owner, &access, reader, &groups);
        prop_assert_eq!(effective, Some(g_role.min(m_role)));
        if let Some(eff) = effective {
            prop_assert!(eff <= g_role);
            prop_assert!(eff <= m_role);
        }
    }

    #[test]
    fn prop_unknown_note_denied_even_with_public_defaults(
        known_byte in 1u8..=100u8,
        unknown_byte in 101u8..=255u8,
        reader_byte in any::<u8>(),
    ) {
        let mut log = NoteCheckpoints::new();
        let doc = DocumentRef::for_bytes("text/markdown", b"known");
        prop_assert!(doc.is_ok());
        if let Ok(doc_ref) = doc {
            prop_assert!(log.create(make_hash(known_byte), make_author(1), doc_ref).is_ok());
        }

        let defaults = ReadDefaults::both(NoteAccess::Public, NoteAccess::Public);
        let unknown = make_hash(unknown_byte);

        prop_assert_eq!(resolve_for(&log, unknown, &defaults), None);
        prop_assert!(!may_read(
            &log,
            unknown,
            make_author(reader_byte),
            &GroupRoles::none(),
            &defaults,
        ));
    }

    #[test]
    fn prop_rebuild_preserves_resolution_and_may_read(
        note_byte in 1u8..=50u8,
        has_object_policy in any::<bool>(),
        object_public in any::<bool>(),
        user_default_public in prop::option::of(any::<bool>()),
        server_default_public in prop::option::of(any::<bool>()),
        reader_byte in 1u8..=3u8,
    ) {
        let owner = make_author(1);
        let reader = make_author(reader_byte);
        let note_id = make_hash(note_byte);
        let mut log = NoteCheckpoints::new();
        let doc = DocumentRef::for_bytes("text/markdown", b"body");
        prop_assert!(doc.is_ok());
        if let Ok(doc_ref) = doc {
            if has_object_policy {
                let acc = if object_public {
                    NoteAccess::Public
                } else {
                    NoteAccess::Scoped(Vec::new())
                };
                prop_assert!(log.create_with_access(note_id, owner, doc_ref, acc).is_ok());
            } else {
                prop_assert!(log.create(note_id, owner, doc_ref).is_ok());
            }
        }

        let defaults = ReadDefaults {
            user_default: user_default_public.map(|p| {
                if p {
                    NoteAccess::Public
                } else {
                    NoteAccess::Scoped(Vec::new())
                }
            }),
            server_default: server_default_public.map(|p| {
                if p {
                    NoteAccess::Public
                } else {
                    NoteAccess::Scoped(Vec::new())
                }
            }),
        };

        let policies_res = log.policies();
        prop_assert!(policies_res.is_ok());
        if let Ok(policies) = policies_res {
            let rebuilt_res =
                NoteCheckpoints::from_events_with_policies(log.events().to_vec(), policies);
            prop_assert!(rebuilt_res.is_ok());
            if let Ok(rebuilt) = rebuilt_res {
                let live_resolved = resolve_for(&log, note_id, &defaults);
                let rebuilt_resolved = resolve_for(&rebuilt, note_id, &defaults);
                prop_assert_eq!(rebuilt_resolved, live_resolved);

                let live_can = may_read(&log, note_id, reader, &GroupRoles::none(), &defaults);
                let rebuilt_can =
                    may_read(&rebuilt, note_id, reader, &GroupRoles::none(), &defaults);
                prop_assert_eq!(rebuilt_can, live_can);
            }
        }
    }

    #[test]
    fn prop_note_reader_owner_default_isolation(
        owner_a_default in prop::option::of(any::<bool>()),
        owner_b_default in prop::option::of(any::<bool>()),
        server_default in prop::option::of(any::<bool>()),
        reader_is_b in any::<bool>(),
    ) {
        let owner_a = make_author(1);
        let owner_b = make_author(2);
        let viewer = if reader_is_b { owner_b } else { make_author(3) };

        let note_a = make_hash(10);
        let note_b = make_hash(20);

        let mut log = NoteCheckpoints::new();
        if let Ok(d1) = DocumentRef::for_bytes("text/markdown", b"a") {
            prop_assert!(log.create(note_a, owner_a, d1).is_ok());
        }
        if let Ok(d2) = DocumentRef::for_bytes("text/markdown", b"b") {
            prop_assert!(log.create(note_b, owner_b, d2).is_ok());
        }

        let to_acc = |p: bool| {
            if p {
                NoteAccess::Public
            } else {
                NoteAccess::Scoped(Vec::new())
            }
        };

        let mut owner_defaults = BTreeMap::new();
        if let Some(p) = owner_a_default {
            owner_defaults.insert(owner_a, to_acc(p));
        }
        if let Some(p) = owner_b_default {
            owner_defaults.insert(owner_b, to_acc(p));
        }
        let srv = server_default.map(to_acc);
        let groups = GroupRoles::none();
        let reader = NoteReader::new(&log, viewer, &groups, &owner_defaults, srv.clone());

        // B's default must never alter the resolved level or readability of A's note.
        let expected_a_defaults = ReadDefaults {
            user_default: owner_a_default.map(to_acc),
            server_default: srv.clone(),
        };
        prop_assert_eq!(reader.defaults_for(note_a), Some(expected_a_defaults.clone()));
        prop_assert_eq!(
            reader.resolve(note_a),
            resolve_for(&log, note_a, &expected_a_defaults)
        );
        prop_assert_eq!(
            reader.may_read(&note_a),
            may_read(&log, note_a, viewer, &groups, &expected_a_defaults)
        );

        // Unknown note always yields None / false.
        let missing = make_hash(99);
        prop_assert_eq!(reader.defaults_for(missing), None);
        prop_assert_eq!(reader.resolve(missing), None);
        prop_assert!(!reader.may_read(&missing));
    }

    #[test]
    fn prop_note_reader_matches_standalone_functions(
        has_obj_1 in any::<bool>(),
        obj_1_public in any::<bool>(),
        owner_default_public in prop::option::of(any::<bool>()),
        server_default_public in prop::option::of(any::<bool>()),
        reader_byte in 1u8..=4u8,
    ) {
        let owner = make_author(1);
        let viewer = make_author(reader_byte);
        let note_id = make_hash(42);
        let mut log = NoteCheckpoints::new();
        let to_acc = |p: bool| {
            if p {
                NoteAccess::Public
            } else {
                NoteAccess::Scoped(vec![NoteGrant {
                    principal: NotePrincipal::User(make_author(2)),
                    role: NoteRole::Read,
                }])
            }
        };

        if let Ok(doc_ref) = DocumentRef::for_bytes("text/markdown", b"check") {
            if has_obj_1 {
                prop_assert!(
                    log.create_with_access(note_id, owner, doc_ref, to_acc(obj_1_public))
                        .is_ok()
                );
            } else {
                prop_assert!(log.create(note_id, owner, doc_ref).is_ok());
            }
        }

        let mut owner_defaults = BTreeMap::new();
        if let Some(p) = owner_default_public {
            owner_defaults.insert(owner, to_acc(p));
        }
        let srv = server_default_public.map(to_acc);
        let groups = GroupRoles::none();
        let reader = NoteReader::new(&log, viewer, &groups, &owner_defaults, srv.clone());

        let expected_defaults = ReadDefaults {
            user_default: owner_default_public.map(to_acc),
            server_default: srv,
        };
        prop_assert_eq!(
            reader.resolve(note_id),
            resolve_for(&log, note_id, &expected_defaults)
        );
        prop_assert_eq!(
            reader.may_read(&note_id),
            may_read(&log, note_id, viewer, &groups, &expected_defaults)
        );
    }
}
