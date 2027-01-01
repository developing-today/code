//! Property-based tests for `id_store::read_authority`:
//! four-level resolution precedence (`Object > UserDefault > ServerConfig > Public`),
//! `role_for` owner/public/user/group-cap semantics, unknown-note non-existence
//! denial (design invariant 6), unrecorded vs recorded policy fallthrough in
//! `NoteCheckpoints`, and `NoteReader` per-owner default lookup (Refs #3819,
//! #5678, #5839, #12751).

use std::collections::BTreeMap;
use std::fmt;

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

fn err_case(err: impl fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn author(tag: u8) -> AuthorKey {
    [tag; 32]
}

fn note_hash(tag: u8) -> Hash {
    Hash::from_bytes([tag; 32])
}

fn group_hash(tag: u8) -> Hash {
    Hash::from_bytes([tag.wrapping_add(128); 32])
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
        (1u8..=5u8, role_strategy()).prop_map(|(u, role)| NoteGrant {
            principal: NotePrincipal::User(author(u)),
            role,
        }),
        (1u8..=3u8, role_strategy()).prop_map(|(g, role)| NoteGrant {
            principal: NotePrincipal::Group(group_hash(g)),
            role,
        }),
    ]
}

fn access_strategy() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        proptest::collection::vec(grant_strategy(), 0..=6).prop_map(NoteAccess::Scoped),
    ]
}

fn group_roles_strategy() -> impl Strategy<Value = BTreeMap<(u8, u8), NoteRole>> {
    proptest::collection::btree_map((1u8..=3u8, 1u8..=5u8), role_strategy(), 0..=8)
}

fn build_group_roles(map: &BTreeMap<(u8, u8), NoteRole>) -> GroupRoles {
    let entries: BTreeMap<(Hash, AuthorKey), NoteRole> = map
        .iter()
        .map(|(&(g, u), &role)| ((group_hash(g), author(u)), role))
        .collect();
    GroupRoles::new(move |g, member| entries.get(&(g, member)).copied())
}

fn doc_ref(bytes: &[u8]) -> Result<DocumentRef, TestCaseError> {
    DocumentRef::for_bytes("text/markdown", bytes).map_err(err_case)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_resolve_read_strict_four_level_precedence(
        object in proptest::option::of(access_strategy()),
        user_default in proptest::option::of(access_strategy()),
        server_default in proptest::option::of(access_strategy()),
    ) {
        let defaults = match (&user_default, &server_default) {
            (None, None) => ReadDefaults::none(),
            (Some(u), None) => ReadDefaults::user(u.clone()),
            (None, Some(s)) => ReadDefaults::server(s.clone()),
            (Some(u), Some(s)) => ReadDefaults::both(u.clone(), s.clone()),
        };

        let resolved = resolve_read(object.as_ref(), &defaults);
        if let Some(obj) = object {
            prop_assert_eq!(resolved.level, ReadLevel::Object);
            prop_assert_eq!(resolved.access, obj);
        } else if let Some(user) = user_default {
            prop_assert_eq!(resolved.level, ReadLevel::UserDefault);
            prop_assert_eq!(resolved.access, user);
        } else if let Some(server) = server_default {
            prop_assert_eq!(resolved.level, ReadLevel::ServerConfig);
            prop_assert_eq!(resolved.access, server);
        } else {
            prop_assert_eq!(resolved.level, ReadLevel::Public);
            prop_assert_eq!(resolved.access, NoteAccess::Public);
        }
    }

    #[test]
    fn prop_role_for_owner_public_user_and_group_cap(
        owner_tag in 1u8..=5u8,
        reader_tag in 1u8..=5u8,
        access in access_strategy(),
        membership in group_roles_strategy(),
    ) {
        let owner_key = author(owner_tag);
        let reader_key = author(reader_tag);
        let groups = build_group_roles(&membership);
        let actual = role_for(owner_key, &access, reader_key, &groups);

        if reader_key == owner_key {
            prop_assert_eq!(actual, Some(NoteRole::Admin));
        } else {
            match &access {
                NoteAccess::Public => {
                    prop_assert_eq!(actual, Some(NoteRole::Write));
                }
                NoteAccess::Scoped(grants) => {
                    let expected = grants
                        .iter()
                        .filter_map(|grant| match grant.principal {
                            NotePrincipal::User(u) if u == reader_key => Some(grant.role),
                            NotePrincipal::Group(g) => groups
                                .role(g, reader_key)
                                .map(|member_role| member_role.min(grant.role)),
                            _ => None,
                        })
                        .max();
                    prop_assert_eq!(actual, expected);
                }
            }
        }
    }

    #[test]
    fn prop_unknown_note_always_denied_non_existence_invariant(
        known_tag in 1u8..=100u8,
        unknown_tag in 101u8..=250u8,
        owner_tag in 1u8..=5u8,
        reader_tag in 1u8..=5u8,
        user_default in proptest::option::of(access_strategy()),
        server_default in proptest::option::of(access_strategy()),
        membership in group_roles_strategy(),
    ) {
        let mut checkpoints = NoteCheckpoints::new();
        checkpoints
            .create(note_hash(known_tag), author(owner_tag), doc_ref(b"known")?)
            .map_err(err_case)?;

        let groups = build_group_roles(&membership);
        let defaults = ReadDefaults {
            user_default: user_default.clone(),
            server_default: server_default.clone(),
        };
        let missing = note_hash(unknown_tag);

        prop_assert_eq!(resolve_for(&checkpoints, missing, &defaults), None);
        prop_assert!(!may_read(&checkpoints, missing, author(reader_tag), &groups, &defaults));

        let mut owner_defaults = BTreeMap::new();
        if let Some(u) = user_default {
            owner_defaults.insert(author(owner_tag), u);
        }
        let reader = NoteReader::new(
            &checkpoints,
            author(reader_tag),
            &groups,
            &owner_defaults,
            server_default,
        );
        prop_assert_eq!(reader.defaults_for(missing), None);
        prop_assert_eq!(reader.resolve(missing), None);
        prop_assert!(!reader.may_read(&missing));
    }

    #[test]
    fn prop_unrecorded_vs_recorded_policy_fallthrough(
        owner_tag in 1u8..=5u8,
        reader_tag in 1u8..=5u8,
        recorded in proptest::option::of(access_strategy()),
        user_default in proptest::option::of(access_strategy()),
        server_default in proptest::option::of(access_strategy()),
        membership in group_roles_strategy(),
    ) {
        let mut checkpoints = NoteCheckpoints::new();
        let nid = note_hash(42);
        let owner_key = author(owner_tag);
        let reader_key = author(reader_tag);
        let content = doc_ref(b"hello note")?;

        if let Some(ref policy) = recorded {
            checkpoints
                .create_with_access(nid, owner_key, content, policy.clone())
                .map_err(err_case)?;
        } else {
            checkpoints.create(nid, owner_key, content).map_err(err_case)?;
        }

        let groups = build_group_roles(&membership);
        let defaults = ReadDefaults {
            user_default,
            server_default,
        };

        let expected = resolve_read(recorded.as_ref(), &defaults);
        let actual_resolved = resolve_for(&checkpoints, nid, &defaults);
        prop_assert_eq!(actual_resolved.as_ref(), Some(&expected));

        let expected_allowed = role_for(owner_key, &expected.access, reader_key, &groups).is_some();
        prop_assert_eq!(
            may_read(&checkpoints, nid, reader_key, &groups, &defaults),
            expected_allowed
        );
    }

    #[test]
    fn prop_note_reader_uses_note_owner_default_not_reader_default(
        owner_a_default in access_strategy(),
        owner_b_default in access_strategy(),
        reader_default in access_strategy(),
        server_default in proptest::option::of(access_strategy()),
        membership in group_roles_strategy(),
    ) {
        let owner_a = author(1);
        let owner_b = author(2);
        let reader_c = author(3);
        let note_a = note_hash(10);
        let note_b = note_hash(20);

        let mut checkpoints = NoteCheckpoints::new();
        checkpoints
            .create(note_a, owner_a, doc_ref(b"a")?)
            .map_err(err_case)?;
        checkpoints
            .create(note_b, owner_b, doc_ref(b"b")?)
            .map_err(err_case)?;

        let groups = build_group_roles(&membership);
        let mut owner_defaults = BTreeMap::new();
        owner_defaults.insert(owner_a, owner_a_default.clone());
        owner_defaults.insert(owner_b, owner_b_default.clone());
        owner_defaults.insert(reader_c, reader_default);

        let reader = NoteReader::new(
            &checkpoints,
            reader_c,
            &groups,
            &owner_defaults,
            server_default.clone(),
        );

        let resolved_a = reader.resolve(note_a).ok_or_else(|| err_case("missing note_a"))?;
        let resolved_b = reader.resolve(note_b).ok_or_else(|| err_case("missing note_b"))?;
        prop_assert_eq!(resolved_a.level, ReadLevel::UserDefault);
        prop_assert_eq!(resolved_a.access, owner_a_default.clone());
        prop_assert_eq!(resolved_b.level, ReadLevel::UserDefault);
        prop_assert_eq!(resolved_b.access, owner_b_default.clone());

        let expected_a = role_for(owner_a, &owner_a_default, reader_c, &groups).is_some();
        let expected_b = role_for(owner_b, &owner_b_default, reader_c, &groups).is_some();
        prop_assert_eq!(reader.may_read(&note_a), expected_a);
        prop_assert_eq!(reader.may_read(&note_b), expected_b);

        // Cross-check exact equivalence with free-standing may_read + defaults_for.
        let d_a = reader
            .defaults_for(note_a)
            .ok_or_else(|| err_case("missing defaults_a"))?;
        prop_assert_eq!(
            reader.may_read(&note_a),
            may_read(&checkpoints, note_a, reader_c, &groups, &d_a)
        );
    }
}
