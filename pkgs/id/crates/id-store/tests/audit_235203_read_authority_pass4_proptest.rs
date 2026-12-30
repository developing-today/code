//! Pass-4 property-based audit tests for `id_store::read_authority`.
//!
//! Focuses on deeper multi-owner and persistence invariants beyond single-note
//! precedence:
//! - `NoteReader` per-owner default isolation (FDR-0013): owner A's default
//!   never leaks onto owner B's notes, and a reader's own `owner_defaults`
//!   entry never grants or revokes access to another owner's note.
//! - `ReadDefaults` constructor equivalence (`none`, `user`, `server`, `both`)
//!   against manual struct construction across all `resolve_read` branches.
//! - Multi-group cap monotonicity and unrelated-grant irrelevance in `role_for`.
//! - Restart-rebuild fall-through preservation (`NoteCheckpoints::from_events_with_policies`)
//!   verified through `NoteReader::resolve` and `NoteReader::may_read`.
//!
//! Refs #12751, #5678, #5839.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

fn arb_author() -> impl Strategy<Value = AuthorKey> {
    any::<[u8; 32]>()
}

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(Hash::from_bytes)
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
        arb_author().prop_map(NotePrincipal::User),
        arb_hash().prop_map(NotePrincipal::Group),
    ];
    (principal, arb_role()).prop_map(|(principal, role)| NoteGrant { principal, role })
}

fn arb_access() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec(arb_grant(), 0..6).prop_map(NoteAccess::Scoped),
    ]
}

fn doc(bytes: &[u8]) -> DocumentRef {
    DocumentRef::for_bytes("text/markdown", bytes).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn read_defaults_constructors_match_manual_struct_across_resolve_read(
        object in prop::option::of(arb_access()),
        user_acc in arb_access(),
        server_acc in arb_access(),
    ) {
        prop_assert_eq!(
            resolve_read(object.as_ref(), &ReadDefaults::none()),
            resolve_read(
                object.as_ref(),
                &ReadDefaults {
                    user_default: None,
                    server_default: None,
                },
            )
        );
        prop_assert_eq!(
            resolve_read(object.as_ref(), &ReadDefaults::user(user_acc.clone())),
            resolve_read(
                object.as_ref(),
                &ReadDefaults {
                    user_default: Some(user_acc.clone()),
                    server_default: None,
                },
            )
        );
        prop_assert_eq!(
            resolve_read(object.as_ref(), &ReadDefaults::server(server_acc.clone())),
            resolve_read(
                object.as_ref(),
                &ReadDefaults {
                    user_default: None,
                    server_default: Some(server_acc.clone()),
                },
            )
        );
        prop_assert_eq!(
            resolve_read(
                object.as_ref(),
                &ReadDefaults::both(user_acc.clone(), server_acc.clone()),
            ),
            resolve_read(
                object.as_ref(),
                &ReadDefaults {
                    user_default: Some(user_acc),
                    server_default: Some(server_acc),
                },
            )
        );
    }

    #[test]
    fn note_reader_isolates_owner_defaults_from_other_owners_and_reader_defaults(
        owner_a in arb_author(),
        owner_b in arb_author(),
        reader in arb_author(),
        note_a in arb_hash(),
        note_b in arb_hash(),
        default_a in arb_access(),
        reader_default in arb_access(),
        server_default in prop::option::of(arb_access()),
    ) {
        prop_assume!(owner_a != owner_b);
        prop_assume!(owner_a != reader && owner_b != reader);
        prop_assume!(note_a != note_b);

        let mut notes = NoteCheckpoints::new();
        notes.create(note_a, owner_a, doc(b"note-a")).unwrap();
        notes.create(note_b, owner_b, doc(b"note-b")).unwrap();

        let mut owner_defaults = BTreeMap::new();
        owner_defaults.insert(owner_a, default_a.clone());
        // Reader's own default must never affect owner_a's or owner_b's notes (FDR-0013).
        owner_defaults.insert(reader, reader_default);

        let groups = GroupRoles::none();
        let nr = NoteReader::new(&notes, reader, &groups, &owner_defaults, server_default.clone());

        let res_a = nr.resolve(note_a).unwrap();
        prop_assert_eq!(res_a.level, ReadLevel::UserDefault);
        prop_assert_eq!(res_a.access, default_a.clone());
        prop_assert_eq!(
            nr.may_read(&note_a),
            role_for(owner_a, &default_a, reader, &groups).is_some()
        );

        let res_b = nr.resolve(note_b).unwrap();
        match &server_default {
            Some(srv) => {
                prop_assert_eq!(res_b.level, ReadLevel::ServerConfig);
                prop_assert_eq!(res_b.access, srv.clone());
                prop_assert_eq!(
                    nr.may_read(&note_b),
                    role_for(owner_b, srv, reader, &groups).is_some()
                );
            }
            None => {
                prop_assert_eq!(res_b.level, ReadLevel::Public);
                prop_assert_eq!(res_b.access, NoteAccess::Public);
                prop_assert!(nr.may_read(&note_b));
            }
        }
    }

    #[test]
    fn role_for_is_invariant_to_unrelated_grants_and_monotone_under_extra_group_grant(
        owner in arb_author(),
        reader in arb_author(),
        stranger in arb_author(),
        group_member in arb_hash(),
        group_other in arb_hash(),
        base_grants in prop::collection::vec(arb_grant(), 0..5),
        member_role in arb_role(),
        grant_cap in arb_role(),
        stranger_role in arb_role(),
    ) {
        prop_assume!(owner != reader && stranger != reader);
        prop_assume!(group_member != group_other);

        let groups = GroupRoles::new(move |group, who| {
            if group == group_member && who == reader {
                Some(member_role)
            } else {
                None
            }
        });

        let base_access = NoteAccess::Scoped(base_grants.clone());
        let base_role = role_for(owner, &base_access, reader, &groups);

        // Adding grants for an unrelated user or a non-member group must not change role_for.
        let mut with_unrelated = base_grants.clone();
        with_unrelated.push(NoteGrant {
            principal: NotePrincipal::User(stranger),
            role: stranger_role,
        });
        with_unrelated.push(NoteGrant {
            principal: NotePrincipal::Group(group_other),
            role: NoteRole::Admin,
        });
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Scoped(with_unrelated), reader, &groups),
            base_role
        );

        // Adding a matching group grant must yield max(base_role, min(member_role, grant_cap)).
        let mut with_group = base_grants;
        with_group.push(NoteGrant {
            principal: NotePrincipal::Group(group_member),
            role: grant_cap,
        });
        let capped = member_role.min(grant_cap);
        let expected = Some(base_role.map_or(capped, |b| b.max(capped)));
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Scoped(with_group), reader, &groups),
            expected
        );
    }

    #[test]
    fn rebuild_preserves_unrecorded_policy_fallthrough_for_note_reader(
        owner in arb_author(),
        reader in arb_author(),
        note in arb_hash(),
        missing_note in arb_hash(),
        owner_default in prop::option::of(arb_access()),
        server_default in prop::option::of(arb_access()),
    ) {
        prop_assume!(note != missing_note);

        let mut log = NoteCheckpoints::new();
        log.create(note, owner, doc(b"rebuilt-check")).unwrap();
        let rebuilt = NoteCheckpoints::from_events_with_policies(
            log.events().to_vec(),
            log.policies().unwrap(),
        )
        .unwrap();

        let mut owner_defaults = BTreeMap::new();
        if let Some(acc) = owner_default {
            owner_defaults.insert(owner, acc);
        }
        let groups = GroupRoles::none();

        let live_reader = NoteReader::new(&log, reader, &groups, &owner_defaults, server_default.clone());
        let rebuilt_reader = NoteReader::new(&rebuilt, reader, &groups, &owner_defaults, server_default);

        prop_assert_eq!(live_reader.resolve(note), rebuilt_reader.resolve(note));
        prop_assert_eq!(live_reader.may_read(&note), rebuilt_reader.may_read(&note));
        // Unknown note stays denied across live and rebuilt logs (Design Invariant 6).
        prop_assert_eq!(rebuilt_reader.resolve(missing_note), None);
        prop_assert!(!rebuilt_reader.may_read(&missing_note));
        prop_assert_eq!(
            resolve_for(&rebuilt, missing_note, &ReadDefaults::none()),
            None
        );
        prop_assert!(!may_read(
            &rebuilt,
            missing_note,
            reader,
            &groups,
            &ReadDefaults::both(NoteAccess::Public, NoteAccess::Public)
        ));
    }
}
