#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, NAMESPACE_BINDING_DOMAIN,
    NAMESPACE_BINDING_SCHEMA, NamespaceBinding, NamespaceBindingError, open,
};
use id_core::graph::space_binding::sign_binding;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Envelope, LogicalGraphId, PayloadId};

// Oracle: Track B §7.3/§7.5 and issue #21508. A verified signed binding
// round-trips its exact namespace/path/target/mode, and the caller-clock
// lease boundary and superseding renewal preserve the logical bookmark.
fn pinned_version() -> id_core::signed_envelope::EnvelopeId {
    sign_binding(&SigningKey::from_bytes(&[0x72; 32]), "publisher")
        .unwrap()
        .id(HashProfile::RawBlake3_256)
        .unwrap()
}

fn pinned_binding(
    expires_at: u64,
    supersedes: Option<id_core::signed_envelope::EnvelopeId>,
) -> NamespaceBinding {
    NamespaceBinding::new(
        LogicalGraphId::new([0x11; 32]),
        vec!["worlds".to_owned(), "chess".to_owned()],
        BindingComparison::NfkcCaseFold,
        LogicalObjectId::new([0x22; 32]),
        BindingMode::Pinned,
        Some(pinned_version()),
        expires_at,
        supersedes,
    )
    .unwrap()
}

#[test]
fn signed_binding_roundtrips_and_lease_renewal_preserves_the_pinned_target() {
    let key = SigningKey::from_bytes(&[0x73; 32]);
    let binding = pinned_binding(200, None);
    let opened = binding.sign("upstream-publisher", &key).unwrap();

    assert_eq!(opened.envelope().body.domain, NAMESPACE_BINDING_DOMAIN);
    assert_eq!(opened.envelope().body.context, NAMESPACE_BINDING_SCHEMA);
    assert_eq!(opened.envelope().body.graph, Some(binding.namespace_id));
    assert_eq!(opened.binding(), &binding);
    assert!(opened.is_live(199));
    assert!(!opened.is_live(200));

    let verified = open(opened.envelope().clone(), &ProfileDispatch::default()).unwrap();
    assert_eq!(verified.id(), opened.id());
    assert_eq!(verified.binding(), &binding);
    assert_eq!(
        verified.binding().payload_bytes().unwrap(),
        binding.payload_bytes().unwrap()
    );

    let renewed = opened.renew(150, 300, "upstream-publisher", &key).unwrap();
    assert_eq!(renewed.binding().namespace_id, binding.namespace_id);
    assert_eq!(renewed.binding().path_components, binding.path_components);
    assert_eq!(renewed.binding().comparison, binding.comparison);
    assert_eq!(renewed.binding().target, binding.target);
    assert_eq!(renewed.binding().mode, binding.mode);
    assert_eq!(renewed.binding().pinned_version, binding.pinned_version);
    assert_eq!(renewed.binding().lease_expires_at, 300);
    assert_eq!(renewed.binding().supersedes, Some(opened.id()));
    assert_eq!(renewed.envelope().body.predecessor, Some(opened.id()));
    assert!(renewed.is_live(299));
    assert!(!renewed.is_live(300));
    assert_eq!(
        opened.binding().lease_expires_at,
        200,
        "renewal is append-only"
    );
}

#[test]
fn binding_requires_mode_consistent_pinning_and_renewal_refuses_invalid_lease_states() {
    let missing_pin = NamespaceBinding::new(
        LogicalGraphId::new([0x11; 32]),
        vec!["worlds".to_owned(), "chess".to_owned()],
        BindingComparison::Exact,
        LogicalObjectId::new([0x22; 32]),
        BindingMode::Pinned,
        None,
        200,
        None,
    );
    assert!(matches!(
        missing_pin,
        Err(NamespaceBindingError::Invalid {
            field: "pinned_version",
            ..
        })
    ));

    let key = SigningKey::from_bytes(&[0x73; 32]);
    let opened = pinned_binding(200, None)
        .sign("upstream-publisher", &key)
        .unwrap();
    assert!(matches!(
        opened.renew(200, 300, "upstream-publisher", &key),
        Err(NamespaceBindingError::Expired { .. })
    ));
    assert!(matches!(
        opened.renew(150, 200, "upstream-publisher", &key),
        Err(NamespaceBindingError::LeaseNotExtended)
    ));
    assert!(matches!(
        opened.renew(
            150,
            300,
            "different-publisher",
            &SigningKey::from_bytes(&[0x74; 32])
        ),
        Err(NamespaceBindingError::WrongSigner)
    ));
}

#[test]
fn binding_payload_rejects_unknown_schema_fields_and_tampered_signatures() {
    let key = SigningKey::from_bytes(&[0x73; 32]);
    let binding = pinned_binding(200, None);
    let opened = binding.sign("upstream-publisher", &key).unwrap();
    let mut value = decode_canonical(&binding.payload_bytes().unwrap()).unwrap();
    let Value::Map(fields) = &mut value else {
        panic!("binding payload must be a map");
    };
    fields.push((Value::Text("future".to_owned()), Value::UInt(1)));
    let with_unknown = encode_canonical(&value).unwrap();
    assert!(matches!(
        NamespaceBinding::from_payload(&with_unknown),
        Err(NamespaceBindingError::UnknownField { field }) if field == "future"
    ));

    let mut tampered = opened.envelope().clone();
    tampered.payload[0] ^= 1;
    assert!(matches!(
        open(tampered, &ProfileDispatch::default()),
        Err(NamespaceBindingError::Envelope(_))
    ));
}

#[test]
fn envelope_binds_namespace_graph_predecessor_and_payload_profile() {
    let key = SigningKey::from_bytes(&[0x73; 32]);
    let opened = pinned_binding(200, None)
        .sign("upstream-publisher", &key)
        .unwrap();
    let dispatch = ProfileDispatch::default();

    let mut wrong_graph_body = opened.envelope().body.clone();
    wrong_graph_body.graph = Some(LogicalGraphId::new([0x99; 32]));
    let wrong_graph =
        Envelope::sign(wrong_graph_body, opened.envelope().payload.clone(), &key).unwrap();
    assert!(matches!(
        open(wrong_graph, &dispatch),
        Err(NamespaceBindingError::WrongGraph)
    ));

    let mut wrong_predecessor_body = opened.envelope().body.clone();
    wrong_predecessor_body.predecessor = Some(opened.id());
    let wrong_predecessor = Envelope::sign(
        wrong_predecessor_body,
        opened.envelope().payload.clone(),
        &key,
    )
    .unwrap();
    assert!(matches!(
        open(wrong_predecessor, &dispatch),
        Err(NamespaceBindingError::WrongPredecessor)
    ));

    // Use a valid UTF-8 payload so the alternate profile can be signed;
    // `open` must reject its profile before parsing it as a binding.
    let payload = b"not an id.ns.binding record".to_vec();
    let mut other_profile_body = opened.envelope().body.clone();
    // Match the replacement bytes so open() can check the signed profile.
    other_profile_body.payload_length = u64::try_from(payload.len()).unwrap();
    other_profile_body.payload_id =
        PayloadId::of(HashProfile::AtlasChunkSha256Utf8, &payload).unwrap();
    let other_profile_envelope = Envelope::sign(other_profile_body, payload, &key).unwrap();
    assert!(matches!(
        open(other_profile_envelope, &dispatch),
        Err(NamespaceBindingError::WrongPayloadProfile)
    ));
}

#[test]
fn envelope_rejects_spurious_subject_field() {
    let key = SigningKey::from_bytes(&[0x73; 32]);
    let opened = pinned_binding(200, None)
        .sign("upstream-publisher", &key)
        .unwrap();
    let dispatch = ProfileDispatch::default();

    let mut with_subject_body = opened.envelope().body.clone();
    with_subject_body.subject = Some(*opened.envelope().body.payload_id.content_id());
    let with_subject = Envelope::sign(
        with_subject_body,
        opened.envelope().payload.clone(),
        &key,
    )
    .unwrap();
    assert!(matches!(
        open(with_subject, &dispatch),
        Err(NamespaceBindingError::Invalid {
            field: "subject",
            ..
        })
    ));
}

#[test]
fn follow_current_binding_is_unpinned_and_payload_schema_is_versioned() {
    let binding = NamespaceBinding::new(
        LogicalGraphId::new([0x11; 32]),
        vec!["apps".to_owned(), "notes".to_owned()],
        BindingComparison::Exact,
        LogicalObjectId::new([0x33; 32]),
        BindingMode::FollowCurrent,
        None,
        500,
        None,
    )
    .unwrap();
    let value = decode_canonical(&binding.payload_bytes().unwrap()).unwrap();
    let Value::Map(fields) = &value else {
        panic!("binding payload must be a map");
    };
    assert!(fields.iter().any(|(key, value)| {
        *key == Value::Text("schema".to_owned())
            && *value == Value::Text(NAMESPACE_BINDING_SCHEMA.to_owned())
    }));

    let mut unsupported = value;
    let Value::Map(fields) = &mut unsupported else {
        panic!("binding payload must be a map");
    };
    let schema = fields
        .iter_mut()
        .find(|(key, _)| *key == Value::Text("schema".to_owned()))
        .expect("schema field");
    schema.1 = Value::Text("id.ns.binding/v2".to_owned());
    let unsupported = encode_canonical(&unsupported).unwrap();
    assert!(matches!(
        NamespaceBinding::from_payload(&unsupported),
        Err(NamespaceBindingError::UnsupportedSchema(_))
    ));
}
