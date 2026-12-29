#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::namespace_binding`.
//!
//! Covers namespace-binding constants, `LogicalObjectId` validation,
//! `NamespaceBinding::new` validation matrix, canonical CBOR
//! `payload_bytes` / `from_payload` round-trips for `FollowCurrent` and
//! `Pinned` modes, and `NamespaceBindingError::class` mapping.

use id_core::content_id::raw_content_id;
use id_core::graph::namespace_binding::{
    BindingComparison, BindingMode, LogicalObjectId, MAX_COMPONENT_BYTES, MAX_PATH_BYTES,
    MAX_PATH_COMPONENTS, NAMESPACE_BINDING_DOMAIN, NAMESPACE_BINDING_ID_PROFILE,
    NAMESPACE_BINDING_SCHEMA, NamespaceBinding, NamespaceBindingError,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn graph_id() -> LogicalGraphId {
    LogicalGraphId::new([0x44; 32])
}

fn env_id(seed: &[u8]) -> EnvelopeId {
    EnvelopeId::from_content_id(raw_content_id(seed))
}

#[test]
fn spec_table_constants_logical_id_and_error_classes() {
    assert_eq!(NAMESPACE_BINDING_DOMAIN, "id/ns-binding");
    assert_eq!(NAMESPACE_BINDING_SCHEMA, "id.ns.binding/v1");
    assert_eq!(NAMESPACE_BINDING_ID_PROFILE, HashProfile::RawBlake3_256);
    assert_eq!(MAX_PATH_COMPONENTS, 64);
    assert_eq!(MAX_COMPONENT_BYTES, 255);
    assert_eq!(MAX_PATH_BYTES, 4096);

    let id = LogicalObjectId::from_bytes(&[0x55; 32]).unwrap();
    assert_eq!(id.as_bytes(), &[0x55; 32]);
    assert!(matches!(
        LogicalObjectId::from_bytes(&[0x55; 31]),
        Err(NamespaceBindingError::Invalid {
            field: "target",
            ..
        })
    ));

    let classes = [
        (NamespaceBindingError::WrongDomain, "malformed"),
        (NamespaceBindingError::WrongGraph, "malformed"),
        (NamespaceBindingError::WrongPredecessor, "malformed"),
        (NamespaceBindingError::LeaseNotExtended, "malformed"),
        (
            NamespaceBindingError::UnsupportedSchema("v2".to_owned()),
            "unsupported",
        ),
        (
            NamespaceBindingError::Expired {
                expires_at: 10,
                now: 20,
            },
            "expired",
        ),
        (NamespaceBindingError::WrongSigner, "wrong_signer"),
    ];
    for (err, expected) in classes {
        assert_eq!(err.class(), expected);
        assert!(!err.to_string().is_empty());
    }
}

#[test]
fn spec_table_namespace_binding_validation_and_payload_roundtrip() {
    let target = LogicalObjectId::new([0x77; 32]);
    let pinned_ver = env_id(b"ver-1");
    let prev = env_id(b"prev-binding");

    let follow = NamespaceBinding::new(
        graph_id(),
        vec!["docs".to_owned(), "readme".to_owned()],
        BindingComparison::Exact,
        target,
        BindingMode::FollowCurrent,
        None,
        1_800_000_000,
        None,
    )
    .unwrap();
    let follow_bytes = follow.payload_bytes().unwrap();
    assert_eq!(
        NamespaceBinding::from_payload(&follow_bytes).unwrap(),
        follow
    );

    let pinned = NamespaceBinding::new(
        graph_id(),
        vec!["docs".to_owned(), "v1".to_owned()],
        BindingComparison::NfkcCaseFold,
        target,
        BindingMode::Pinned,
        Some(pinned_ver),
        1_800_000_100,
        Some(prev),
    )
    .unwrap();
    let pinned_bytes = pinned.payload_bytes().unwrap();
    assert_eq!(
        NamespaceBinding::from_payload(&pinned_bytes).unwrap(),
        pinned
    );

    let invalid_cases = [
        (
            "empty_path",
            NamespaceBinding::new(
                graph_id(),
                Vec::new(),
                BindingComparison::Exact,
                target,
                BindingMode::FollowCurrent,
                None,
                100,
                None,
            ),
            "path_components",
        ),
        (
            "control_char_in_component",
            NamespaceBinding::new(
                graph_id(),
                vec!["bad\nname".to_owned()],
                BindingComparison::Exact,
                target,
                BindingMode::FollowCurrent,
                None,
                100,
                None,
            ),
            "path_components",
        ),
        (
            "zero_lease",
            NamespaceBinding::new(
                graph_id(),
                vec!["docs".to_owned()],
                BindingComparison::Exact,
                target,
                BindingMode::FollowCurrent,
                None,
                0,
                None,
            ),
            "lease_expires_at",
        ),
        (
            "follow_current_with_pinned_version",
            NamespaceBinding::new(
                graph_id(),
                vec!["docs".to_owned()],
                BindingComparison::Exact,
                target,
                BindingMode::FollowCurrent,
                Some(pinned_ver),
                100,
                None,
            ),
            "pinned_version",
        ),
        (
            "pinned_without_version",
            NamespaceBinding::new(
                graph_id(),
                vec!["docs".to_owned()],
                BindingComparison::Exact,
                target,
                BindingMode::Pinned,
                None,
                100,
                None,
            ),
            "pinned_version",
        ),
    ];

    for (name, result, expected_field) in invalid_cases {
        assert!(
            matches!(
                result,
                Err(NamespaceBindingError::Invalid { field, .. }) if field == expected_field
            ),
            "case {name}: got {result:?}"
        );
    }
}
