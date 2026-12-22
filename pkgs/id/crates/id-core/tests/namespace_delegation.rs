#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NamespaceBinding,
};
use id_core::graph::namespace_delegation::{
    NAMESPACE_DELEGATION_DOMAIN, NAMESPACE_DELEGATION_SCHEMA, NamespaceDelegation,
    NamespaceDelegationError, open,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Envelope, LogicalGraphId, PayloadId};

// Oracle: issue #21508 / the dated delegation-lease design record. The
// signed delegation's lease and exact typed component-prefix scope decide
// whether a binding publisher is authorized; string-prefix similarity does not.
fn grant(
    key: &SigningKey,
    delegate: &SigningKey,
    prefix: Vec<&str>,
    profile: BindingComparison,
    expiry: u64,
) -> id_core::graph::namespace_delegation::OpenedNamespaceDelegation {
    NamespaceDelegation::new(
        LogicalGraphId::new([0x31; 32]),
        prefix.into_iter().map(str::to_owned).collect(),
        profile,
        delegate.verifying_key().to_bytes(),
        expiry,
        None,
    )
    .unwrap()
    .sign("namespace-authority", key)
    .unwrap()
}

fn binding(
    key: &SigningKey,
    path: Vec<&str>,
    namespace: LogicalGraphId,
    profile: BindingComparison,
    expiry: u64,
) -> id_core::graph::namespace_binding::OpenedNamespaceBinding {
    NamespaceBinding::new(
        namespace,
        path.into_iter().map(str::to_owned).collect(),
        profile,
        LogicalObjectId::new([0x42; 32]),
        BindingMode::FollowCurrent,
        None,
        expiry,
        None,
    )
    .unwrap()
    .sign("delegated-publisher", key)
    .unwrap()
}

#[test]
fn signed_delegation_roundtrips_renews_and_enforces_exact_lease_boundary() {
    let authority = SigningKey::from_bytes(&[0x11; 32]);
    let delegate = SigningKey::from_bytes(&[0x22; 32]);
    let opened = grant(
        &authority,
        &delegate,
        vec!["Worlds", "Chess"],
        BindingComparison::NfkcCaseFold,
        200,
    );

    assert_eq!(opened.envelope().body.domain, NAMESPACE_DELEGATION_DOMAIN);
    assert_eq!(opened.envelope().body.context, NAMESPACE_DELEGATION_SCHEMA);
    assert_eq!(
        opened.envelope().body.graph,
        Some(LogicalGraphId::new([0x31; 32]))
    );
    assert!(opened.is_live(199));
    assert!(!opened.is_live(200));
    let verified = open(opened.envelope().clone(), &ProfileDispatch::default()).unwrap();
    assert_eq!(verified.id(), opened.id());
    assert_eq!(verified.delegation(), opened.delegation());

    let renewed = opened
        .renew(150, 300, "namespace-authority", &authority)
        .unwrap();
    assert_eq!(
        renewed.delegation().namespace_id,
        opened.delegation().namespace_id
    );
    assert_eq!(
        renewed.delegation().prefix_components,
        opened.delegation().prefix_components
    );
    assert_eq!(
        renewed.delegation().comparison,
        opened.delegation().comparison
    );
    assert_eq!(
        renewed.delegation().delegate_key,
        opened.delegation().delegate_key
    );
    assert_eq!(renewed.delegation().supersedes, Some(opened.id()));
    assert_eq!(renewed.envelope().body.predecessor, Some(opened.id()));
    assert!(renewed.is_live(299));
    assert!(!renewed.is_live(300));
    assert!(matches!(
        opened.renew(200, 300, "namespace-authority", &authority),
        Err(NamespaceDelegationError::Expired { .. })
    ));
    assert!(matches!(
        opened.renew(150, 200, "namespace-authority", &authority),
        Err(NamespaceDelegationError::LeaseNotExtended)
    ));
    assert!(matches!(
        opened.renew(150, 300, "other", &SigningKey::from_bytes(&[0x33; 32])),
        Err(NamespaceDelegationError::WrongSigner)
    ));
}

#[test]
fn delegated_binding_requires_live_leases_matching_graph_profile_key_and_component_prefix() {
    let authority = SigningKey::from_bytes(&[0x11; 32]);
    let delegate = SigningKey::from_bytes(&[0x22; 32]);
    let wrong_publisher = SigningKey::from_bytes(&[0x23; 32]);
    let scope = grant(
        &authority,
        &delegate,
        vec!["Worlds", "Chess"],
        BindingComparison::NfkcCaseFold,
        200,
    );
    let graph = LogicalGraphId::new([0x31; 32]);

    let equal_prefix = binding(
        &delegate,
        vec!["worlds", "chess"],
        graph,
        BindingComparison::NfkcCaseFold,
        300,
    );
    let child = binding(
        &delegate,
        vec!["WORLDS", "CHESS", "puzzles"],
        graph,
        BindingComparison::NfkcCaseFold,
        300,
    );
    let sibling = binding(
        &delegate,
        vec!["worlds", "chessboard"],
        graph,
        BindingComparison::NfkcCaseFold,
        300,
    );
    let ancestor = binding(
        &delegate,
        vec!["worlds"],
        graph,
        BindingComparison::NfkcCaseFold,
        300,
    );
    let wrong_graph = binding(
        &delegate,
        vec!["worlds", "chess", "puzzles"],
        LogicalGraphId::new([0x32; 32]),
        BindingComparison::NfkcCaseFold,
        300,
    );
    let wrong_profile = binding(
        &delegate,
        vec!["Worlds", "Chess", "puzzles"],
        graph,
        BindingComparison::Exact,
        300,
    );
    let wrong_key = binding(
        &wrong_publisher,
        vec!["worlds", "chess", "puzzles"],
        graph,
        BindingComparison::NfkcCaseFold,
        300,
    );
    let expired_binding = binding(
        &delegate,
        vec!["worlds", "chess", "puzzles"],
        graph,
        BindingComparison::NfkcCaseFold,
        100,
    );

    assert!(scope.covers_binding(&equal_prefix, 199));
    assert!(scope.covers_binding(&child, 199));
    assert!(
        !scope.covers_binding(&sibling, 199),
        "component-prefix comparison must not treat chessboard as below chess"
    );
    assert!(!scope.covers_binding(&ancestor, 199));
    assert!(!scope.covers_binding(&wrong_graph, 199));
    assert!(!scope.covers_binding(&wrong_profile, 199));
    assert!(!scope.covers_binding(&wrong_key, 199));
    assert!(!scope.covers_binding(&expired_binding, 199));
    assert!(
        !scope.covers_binding(&child, 200),
        "delegation expires when now equals expiry"
    );
}

#[test]
fn delegation_open_rejects_wrong_graph_and_unknown_payload_fields() {
    let authority = SigningKey::from_bytes(&[0x11; 32]);
    let delegate = SigningKey::from_bytes(&[0x22; 32]);
    let opened = grant(
        &authority,
        &delegate,
        vec!["Worlds"],
        BindingComparison::Exact,
        200,
    );
    let mut body = opened.envelope().body.clone();
    body.graph = Some(LogicalGraphId::new([0x99; 32]));
    let wrong_graph = Envelope::sign(body, opened.envelope().payload.clone(), &authority).unwrap();
    assert!(matches!(
        open(wrong_graph, &ProfileDispatch::default()),
        Err(NamespaceDelegationError::WrongGraph)
    ));

    let mut wrong_predecessor_body = opened.envelope().body.clone();
    wrong_predecessor_body.predecessor = Some(opened.id());
    let wrong_predecessor = Envelope::sign(
        wrong_predecessor_body,
        opened.envelope().payload.clone(),
        &authority,
    )
    .unwrap();
    assert!(matches!(
        open(wrong_predecessor, &ProfileDispatch::default()),
        Err(NamespaceDelegationError::WrongPredecessor)
    ));

    let payload = b"not an id.ns.delegation record".to_vec();
    let mut wrong_profile_body = opened.envelope().body.clone();
    // Match the replacement bytes so open() can check the signed profile.
    wrong_profile_body.payload_length = u64::try_from(payload.len()).unwrap();
    wrong_profile_body.payload_id =
        PayloadId::of(HashProfile::AtlasChunkSha256Utf8, &payload).unwrap();
    let wrong_profile = Envelope::sign(wrong_profile_body, payload, &authority).unwrap();
    assert!(matches!(
        open(wrong_profile, &ProfileDispatch::default()),
        Err(NamespaceDelegationError::WrongPayloadProfile)
    ));

    let mut wrong_domain_body = opened.envelope().body.clone();
    wrong_domain_body.domain = "other/domain".to_owned();
    let wrong_domain = Envelope::sign(
        wrong_domain_body,
        opened.envelope().payload.clone(),
        &authority,
    )
    .unwrap();
    assert!(matches!(
        open(wrong_domain, &ProfileDispatch::default()),
        Err(NamespaceDelegationError::WrongDomain)
    ));

    let mut payload =
        id_core::canonical_cbor::decode_canonical(&opened.envelope().payload).unwrap();
    let id_core::canonical_cbor::Value::Map(fields) = &mut payload else {
        panic!("canonical payload is a map")
    };
    fields.push((
        id_core::canonical_cbor::Value::Text("future".to_owned()),
        id_core::canonical_cbor::Value::UInt(1),
    ));
    let changed = id_core::canonical_cbor::encode_canonical(&payload).unwrap();
    assert!(
        matches!(NamespaceDelegation::from_payload(&changed), Err(NamespaceDelegationError::UnknownField { field }) if field == "future")
    );
}

#[test]
fn delegation_open_rejects_unexpected_envelope_subject() {
    let authority = SigningKey::from_bytes(&[0x11; 32]);
    let delegate = SigningKey::from_bytes(&[0x22; 32]);
    let opened = grant(
        &authority,
        &delegate,
        vec!["Worlds", "Chess"],
        BindingComparison::Exact,
        200,
    );
    let mut subject_body = opened.envelope().body.clone();
    subject_body.subject = Some(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"smuggled-subject").unwrap(),
    );
    let smuggled = Envelope::sign(
        subject_body,
        opened.envelope().payload.clone(),
        &authority,
    )
    .unwrap();
    assert!(matches!(
        open(smuggled, &ProfileDispatch::default()),
        Err(NamespaceDelegationError::Invalid {
            field: "subject",
            ..
        })
    ));
}
