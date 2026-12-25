#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::cap_area::{Area, TimeRange};
use id_core::graph::delegation::{
    DelegationError, DelegationSet, Grant, GrantV2, MAX_NONCE_BYTES, NamespaceKind, Permission,
    Permissions, Scope,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::graph::term::Term;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Envelope, LogicalGraphId, PayloadId};

fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_grant(grantor: &SigningKey, grantee: &SigningKey) -> Grant {
    Grant {
        space: SpaceAddress::for_key(grantor.verifying_key().to_bytes()).unwrap(),
        grantor_key: grantor.verifying_key().to_bytes(),
        grantee_key: grantee.verifying_key().to_bytes(),
        scope: Scope::new(vec![vec![Term::Typed {
            type_tag: 1,
            bytes: b"docs".to_vec(),
        }]])
        .unwrap(),
        permissions: Permissions::of(&[Permission::Read, Permission::Append]),
        not_before: 1_000,
        expires: 2_000,
        nonce: vec![1, 2, 3, 4],
        predecessor: None,
    }
}

#[test]
fn grant_payload_round_trips_and_rejects_inverted_window_or_bad_nonce() {
    let owner = sk(1);
    let bob = sk(2);
    let mut g = sample_grant(&owner, &bob);
    let bytes = g.payload_bytes().unwrap();
    assert_eq!(Grant::from_payload(&bytes).unwrap(), g);

    // Nonce at exact max length round-trips; empty and max+1 fail on decode.
    g.nonce = vec![0xAA; MAX_NONCE_BYTES];
    assert_eq!(Grant::from_payload(&g.payload_bytes().unwrap()).unwrap(), g);

    g.nonce = Vec::new();
    assert!(matches!(
        Grant::from_payload(&g.payload_bytes().unwrap()),
        Err(DelegationError::Malformed(_))
    ));

    g.nonce = vec![0xAA; MAX_NONCE_BYTES + 1];
    assert!(matches!(
        Grant::from_payload(&g.payload_bytes().unwrap()),
        Err(DelegationError::Malformed(_))
    ));

    g.nonce = vec![1];
    g.not_before = 3_000;
    g.expires = 2_000;
    assert!(matches!(
        Grant::from_payload(&g.payload_bytes().unwrap()),
        Err(DelegationError::Malformed(_))
    ));

    let short = encode_canonical(&Value::Array(vec![Value::UInt(1)])).unwrap();
    assert!(matches!(
        Grant::from_payload(&short),
        Err(DelegationError::Malformed(_))
    ));
}

#[test]
fn grant_sign_rejects_non_grantor_signing_key() {
    let owner = sk(10);
    let bob = sk(11);
    let g = sample_grant(&owner, &bob);
    assert!(g.sign("owner", &owner).is_ok());
    assert_eq!(g.sign("bob", &bob), Err(DelegationError::WrongSigner));
}

fn sample_grant_v2(
    grantor: &SigningKey,
    grantee: &SigningKey,
    namespace_kind: NamespaceKind,
    path_prefix: &[&str],
    time: TimeRange,
) -> GrantV2 {
    GrantV2 {
        grant: sample_grant(grantor, grantee),
        namespace_kind,
        area: Area {
            namespace: "notes".to_owned(),
            path_prefix: path_prefix.iter().map(|part| (*part).to_owned()).collect(),
            time,
        },
    }
}

#[test]
fn v2_grant_round_trips_canonical_area_and_signs_for_its_grantor() {
    let owner = sk(20);
    let bob = sk(21);
    let grant = sample_grant_v2(
        &owner,
        &bob,
        NamespaceKind::Communal,
        &["docs", "private"],
        TimeRange {
            start: Some(1_100),
            end: Some(1_900),
        },
    );

    let payload = grant.payload_bytes().unwrap();
    assert_eq!(GrantV2::from_payload(&payload).unwrap(), grant);
    let signed = grant.sign("owner", &owner).unwrap();
    assert_eq!(signed.payload, payload);
    assert!(signed.id(HashProfile::RawBlake3_256).is_ok());
    assert_eq!(
        GrantV2::open(&signed, &ProfileDispatch::default()).unwrap(),
        grant
    );
    assert_eq!(
        grant.sign("wrong-key", &bob),
        Err(DelegationError::WrongSigner)
    );
}

#[test]
fn v2_child_must_attenuate_namespace_area_time_permissions_and_scope() {
    let owner = sk(30);
    let bob = sk(31);
    let carol = sk(32);
    let mut parent = sample_grant_v2(
        &owner,
        &bob,
        NamespaceKind::Owned,
        &["docs"],
        TimeRange {
            start: Some(1_000),
            end: Some(2_000),
        },
    );
    parent.grant.permissions =
        Permissions::of(&[Permission::Read, Permission::Append, Permission::Delegate]);
    let parent_id = parent
        .sign("owner", &owner)
        .unwrap()
        .id(HashProfile::RawBlake3_256)
        .unwrap();
    let mut child = sample_grant_v2(
        &bob,
        &carol,
        NamespaceKind::Owned,
        &["docs", "private"],
        TimeRange {
            start: Some(1_100),
            end: Some(1_900),
        },
    );
    child.grant.permissions = Permissions::of(&[Permission::Read]);
    child.grant.predecessor = Some(parent_id);
    // A sub-grant stays in the parent's space; sample_grant derives the
    // space from its own grantor, so copy the parent's here.
    child.grant.space = parent.grant.space.clone();
    assert_eq!(child.validate_child(&parent, parent_id), Ok(()));

    child.area.path_prefix = vec!["secrets".to_owned()];
    assert_eq!(
        child.validate_child(&parent, parent_id),
        Err(DelegationError::ScopeExceeded)
    );

    child.area.path_prefix = vec!["docs".to_owned(), "private".to_owned()];
    child.area.time = TimeRange {
        start: Some(900),
        end: Some(1_900),
    };
    assert_eq!(
        child.validate_child(&parent, parent_id),
        Err(DelegationError::ScopeExceeded)
    );

    child.area.time = TimeRange {
        start: Some(1_100),
        end: Some(1_900),
    };
    child.namespace_kind = NamespaceKind::Communal;
    assert_eq!(
        child.validate_child(&parent, parent_id),
        Err(DelegationError::WrongSpace)
    );
}

proptest::proptest! {
    #[test]
    fn v2_area_attenuation_accepts_generated_contained_children(
        start in 1_000i64..=1_500,
        end in 1_501i64..=2_000,
        suffix in "[a-z]{1,8}",
    ) {
        let owner = sk(40);
        let bob = sk(41);
        let carol = sk(42);
        let mut parent = sample_grant_v2(
            &owner,
            &bob,
            NamespaceKind::Owned,
            &["docs"],
            TimeRange { start: Some(1_000), end: Some(2_000) },
        );
        parent.grant.permissions =
            Permissions::of(&[Permission::Read, Permission::Delegate]);
        let parent_id = parent
            .sign("owner", &owner)
            .unwrap()
            .id(HashProfile::RawBlake3_256)
            .unwrap();
        let mut child = sample_grant_v2(
            &bob,
            &carol,
            NamespaceKind::Owned,
            &["docs", suffix.as_str()],
            TimeRange { start: Some(start), end: Some(end) },
        );
        child.grant.permissions = Permissions::of(&[Permission::Read]);
        child.grant.predecessor = Some(parent_id);
        child.grant.space = parent.grant.space.clone();

        // Oracle: component-wise Meadowcap containment plus a subset of
        // signed permissions, scope, and grant lifetime.
        proptest::prop_assert!(parent.area.contains(&child.area));
        proptest::prop_assert!(parent.grant.permissions.covers(child.grant.permissions));
        proptest::prop_assert_eq!(child.validate_child(&parent, parent_id), Ok(()));
    }
}

#[test]
fn delegation_open_and_admit_reject_unexpected_envelope_headers_and_wrong_profile() {
    let owner = sk(50);
    let bob = sk(51);
    let grant = sample_grant(&owner, &bob);
    let signed = grant.sign("owner", &owner).unwrap();
    let dispatch = ProfileDispatch::default();

    let mut with_subject = signed.body.clone();
    with_subject.subject =
        Some(ContentId::of_bytes(HashProfile::RawBlake3_256, b"subject").unwrap());
    let env_subject = Envelope::sign(with_subject, signed.payload.clone(), &owner).unwrap();
    let mut set = DelegationSet::new();
    assert!(matches!(
        set.admit_grant(&env_subject, &dispatch),
        Err(DelegationError::Malformed(_))
    ));

    let mut with_graph = signed.body.clone();
    with_graph.graph = Some(LogicalGraphId::new([0x44; 32]));
    let env_graph = Envelope::sign(with_graph, signed.payload.clone(), &owner).unwrap();
    assert!(matches!(
        set.admit_grant(&env_graph, &dispatch),
        Err(DelegationError::Malformed(_))
    ));

    let mut with_pred = signed.body.clone();
    with_pred.predecessor = Some(signed.id(HashProfile::RawBlake3_256).unwrap());
    let env_pred = Envelope::sign(with_pred, signed.payload.clone(), &owner).unwrap();
    assert!(matches!(
        set.admit_grant(&env_pred, &dispatch),
        Err(DelegationError::Malformed(_))
    ));

    let utf8_payload = b"not-blake3".to_vec();
    let mut wrong_profile = signed.body.clone();
    wrong_profile.payload_length = u64::try_from(utf8_payload.len()).unwrap();
    wrong_profile.payload_id =
        PayloadId::of(HashProfile::AtlasChunkSha256Utf8, &utf8_payload).unwrap();
    let env_profile = Envelope::sign(wrong_profile, utf8_payload, &owner).unwrap();
    assert!(matches!(
        GrantV2::open(&env_profile, &dispatch),
        Err(DelegationError::Malformed(_))
    ));
}

#[test]
fn v2_validate_child_rejects_self_delegation_cycle() {
    let owner = sk(60);
    let bob = sk(61);
    let mut parent = sample_grant_v2(
        &owner,
        &bob,
        NamespaceKind::Owned,
        &["docs"],
        TimeRange {
            start: Some(1_000),
            end: Some(2_000),
        },
    );
    parent.grant.permissions = Permissions::of(&[Permission::Read, Permission::Delegate]);
    let parent_id = parent
        .sign("owner", &owner)
        .unwrap()
        .id(HashProfile::RawBlake3_256)
        .unwrap();

    let mut self_child = sample_grant_v2(
        &bob,
        &bob,
        NamespaceKind::Owned,
        &["docs", "sub"],
        TimeRange {
            start: Some(1_100),
            end: Some(1_900),
        },
    );
    self_child.grant.permissions = Permissions::of(&[Permission::Read]);
    self_child.grant.predecessor = Some(parent_id);

    assert_eq!(
        self_child.validate_child(&parent, parent_id),
        Err(DelegationError::DelegationCycle)
    );
}
