#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_store::read_authority`.
//!
//! Covers:
//! - Strict 4-level #5678 resolution order (`Object > UserDefault > ServerConfig > Public`)
//!   for `resolve_read` across all combinations of `Option<NoteAccess>`.
//! - `role_for` invariants: owner always holds `NoteRole::Admin`; public notes grant
//!   `NoteRole::Write` to non-owners; scoped notes take the maximum matching direct or
//!   group-capped grant, invariant under grant list permutation.
//! - Fail-closed unknown-note denial (Design Invariant 6) across `resolve_for`, `may_read`,
//!   and `NoteReader`.

use std::collections::BTreeMap;

use id_core::waiting::AuthorKey;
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

proptest! {
    #[test]
    fn resolve_read_enforces_strict_four_level_precedence(
        object in prop::option::of(arb_access()),
        user_default in prop::option::of(arb_access()),
        server_default in prop::option::of(arb_access()),
    ) {
        let defaults = ReadDefaults {
            user_default: user_default.clone(),
            server_default: server_default.clone(),
        };
        let resolved = resolve_read(object.as_ref(), &defaults);
        match (&object, &user_default, &server_default) {
            (Some(obj), _, _) => {
                prop_assert_eq!(resolved.level, ReadLevel::Object);
                prop_assert_eq!(resolved.access, obj.clone());
            }
            (None, Some(usr), _) => {
                prop_assert_eq!(resolved.level, ReadLevel::UserDefault);
                prop_assert_eq!(resolved.access, usr.clone());
            }
            (None, None, Some(srv)) => {
                prop_assert_eq!(resolved.level, ReadLevel::ServerConfig);
                prop_assert_eq!(resolved.access, srv.clone());
            }
            (None, None, None) => {
                prop_assert_eq!(resolved.level, ReadLevel::Public);
                prop_assert_eq!(resolved.access, NoteAccess::Public);
            }
        }
    }

    #[test]
    fn owner_always_has_admin_role_regardless_of_access_policy(
        owner in arb_author(),
        access in arb_access(),
    ) {
        let groups = GroupRoles::none();
        prop_assert_eq!(role_for(owner, &access, owner, &groups), Some(NoteRole::Admin));
    }

    #[test]
    fn non_owner_public_gets_write_and_empty_scoped_is_denied(
        owner in arb_author(),
        reader in arb_author(),
    ) {
        prop_assume!(owner != reader);
        let groups = GroupRoles::none();
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Public, reader, &groups),
            Some(NoteRole::Write)
        );
        prop_assert_eq!(
            role_for(owner, &NoteAccess::Scoped(Vec::new()), reader, &groups),
            None
        );
    }

    #[test]
    fn scoped_role_takes_max_of_direct_and_capped_group_grants_order_independently(
        owner in arb_author(),
        reader in arb_author(),
        group_id in arb_hash(),
        member_role in prop::option::of(arb_role()),
        direct_role in prop::option::of(arb_role()),
        group_grant_role in prop::option::of(arb_role()),
        extra_grants in prop::collection::vec(arb_grant(), 0..5),
    ) {
        prop_assume!(owner != reader);
        let mut grants: Vec<NoteGrant> = extra_grants
            .into_iter()
            .filter(|g| {
                !matches!(g.principal, NotePrincipal::User(u) if u == reader)
                    && !matches!(g.principal, NotePrincipal::Group(gid) if gid == group_id)
            })
            .collect();
        if let Some(r) = direct_role {
            grants.push(NoteGrant {
                principal: NotePrincipal::User(reader),
                role: r,
            });
        }
        if let Some(gr) = group_grant_role {
            grants.push(NoteGrant {
                principal: NotePrincipal::Group(group_id),
                role: gr,
            });
        }

        let groups = GroupRoles::new(move |gid, member| {
            if gid == group_id && member == reader {
                member_role
            } else {
                None
            }
        });

        let capped_group = match (member_role, group_grant_role) {
            (Some(m), Some(g)) => Some(m.min(g)),
            _ => None,
        };
        let expected = match (direct_role, capped_group) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let access_fwd = NoteAccess::Scoped(grants.clone());
        let mut rev_grants = grants;
        rev_grants.reverse();
        let access_rev = NoteAccess::Scoped(rev_grants);

        prop_assert_eq!(role_for(owner, &access_fwd, reader, &groups), expected);
        prop_assert_eq!(role_for(owner, &access_rev, reader, &groups), expected);
    }

    #[test]
    fn unknown_notes_are_always_denied_even_with_public_defaults(
        note in arb_hash(),
        reader in arb_author(),
        owner in arb_author(),
    ) {
        let notes = NoteCheckpoints::new();
        let groups = GroupRoles::none();
        let defaults = ReadDefaults::both(NoteAccess::Public, NoteAccess::Public);

        prop_assert_eq!(resolve_for(&notes, note, &defaults), None);
        prop_assert!(!may_read(&notes, note, reader, &groups, &defaults));

        let mut owner_defaults = BTreeMap::new();
        owner_defaults.insert(owner, NoteAccess::Public);
        let note_reader = NoteReader::new(
            &notes,
            reader,
            &groups,
            &owner_defaults,
            Some(NoteAccess::Public),
        );
        prop_assert_eq!(note_reader.defaults_for(note), None);
        prop_assert_eq!(note_reader.resolve(note), None);
        prop_assert!(!note_reader.may_read(&note));
    }
}
