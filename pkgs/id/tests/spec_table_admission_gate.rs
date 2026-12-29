#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::admission_gate`.
//!
//! Covers `AdmissionContext` field validation, `GatePolicy` domain and payload
//! budget clamping, `StaticSignerDirectory` key resolution, `AdmissionRejection`
//! failure class mapping, and `AdmissionGate::admit_canonical` malformed wire
//! rejection.

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionRejection, GatePolicy, MAX_CONTEXT_BYTES,
    ScopeBindingAuthorizer, SignerDirectory, StaticSignerDirectory,
};
use id_core::hash_profile::DEFAULT_MAX_CONTENT_BYTES;
use id_core::signed_envelope::EnvelopeError;

#[test]
fn admission_context_validation_table() {
    assert_eq!(MAX_CONTEXT_BYTES, 255);
    let max_ok = "a".repeat(MAX_CONTEXT_BYTES);
    let too_long = "a".repeat(MAX_CONTEXT_BYTES + 1);

    let ok = AdmissionContext::new(&max_ok, "tenant:alpha", "admission:write").unwrap();
    assert_eq!(ok.principal(), max_ok);
    assert_eq!(ok.tenant_scope(), "tenant:alpha");
    assert_eq!(ok.authorization_scope(), "admission:write");

    let bad_cases: [(&str, &str, &str, &str, &str); 6] = [
        ("empty principal", "", "tenant", "write", "principal"),
        (
            "space in principal",
            "alice bob",
            "tenant",
            "write",
            "principal",
        ),
        (
            "overlength principal",
            &too_long,
            "tenant",
            "write",
            "principal",
        ),
        ("empty tenant_scope", "alice", "", "write", "tenant_scope"),
        (
            "control char in tenant_scope",
            "alice",
            "ten\nant",
            "write",
            "tenant_scope",
        ),
        (
            "non-ascii in authorization_scope",
            "alice",
            "tenant",
            "wr\u{00e9}te",
            "authorization_scope",
        ),
    ];

    for (label, principal, tenant, authz, expected_field) in bad_cases {
        let err = AdmissionContext::new(principal, tenant, authz).unwrap_err();
        assert_eq!(err.class(), "malformed", "{label}");
        match err {
            AdmissionRejection::InvalidContext { field, .. } => {
                assert_eq!(field, expected_field, "{label}");
            }
            other => panic!("{label}: expected InvalidContext, got {other:?}"),
        }
    }
}

#[test]
fn gate_policy_domain_and_payload_clamping_matrix() {
    let default_policy = GatePolicy::default();
    assert_eq!(
        default_policy.max_payload_bytes(),
        DEFAULT_MAX_CONTENT_BYTES
    );
    assert!(default_policy.admits_domain("app.events"));
    assert!(!default_policy.admits_domain(""));
    assert!(!default_policy.admits_domain("has space"));
    assert!(!default_policy.admits_domain("tab\there"));

    let narrowed = GatePolicy::admitting(["app.events".to_owned(), "bad domain".to_owned()])
        .with_max_payload_bytes(4_096);
    assert_eq!(narrowed.max_payload_bytes(), 4_096);
    assert!(narrowed.admits_domain("app.events"));
    assert!(!narrowed.admits_domain("other.events"));
    assert!(!narrowed.admits_domain("bad domain"));

    let clamped = GatePolicy::default().with_max_payload_bytes(u64::MAX);
    assert_eq!(clamped.max_payload_bytes(), DEFAULT_MAX_CONTENT_BYTES);
}

#[test]
fn static_signer_directory_lookup_and_overwrite() {
    let mut dir = StaticSignerDirectory::new();
    let k1 = [0x11; 32];
    let k2 = [0x22; 32];

    assert!(!dir.contains("alice"));
    assert_eq!(dir.key_for("alice"), None);

    dir.register("alice", k1);
    assert!(dir.contains("alice"));
    assert_eq!(dir.key_for("alice"), Some(k1));
    assert_eq!(dir.key_for("bob"), None);

    dir.register("alice", k2);
    assert_eq!(dir.key_for("alice"), Some(k2));
}

#[test]
fn admission_rejection_classes_and_malformed_wire_rejection() {
    let class_cases = [
        (
            AdmissionRejection::InvalidContext {
                field: "principal",
                problem: "bad",
            },
            "malformed",
        ),
        (
            AdmissionRejection::Malformed(EnvelopeError::BadKey),
            "malformed",
        ),
        (
            AdmissionRejection::Unsupported(EnvelopeError::UnsupportedVersion(99)),
            "unsupported",
        ),
        (
            AdmissionRejection::Payload(EnvelopeError::PayloadLength {
                declared: 10,
                actual: 2,
            }),
            "payload",
        ),
        (AdmissionRejection::BadSignature, "bad_signature"),
        (
            AdmissionRejection::SignerBinding {
                signer_id: "alice".to_owned(),
                problem: "unknown",
            },
            "signer_binding",
        ),
        (
            AdmissionRejection::Unauthorized {
                problem: "scope mismatch".to_owned(),
            },
            "unauthorized",
        ),
        (
            AdmissionRejection::Policy {
                problem: "domain refused".to_owned(),
            },
            "policy",
        ),
    ];

    for (rejection, expected_class) in class_cases {
        assert_eq!(rejection.class(), expected_class);
        assert!(!rejection.to_string().is_empty());
    }

    let gate = AdmissionGate::new(
        GatePolicy::default(),
        StaticSignerDirectory::new(),
        ScopeBindingAuthorizer,
    );
    let ctx = AdmissionContext::new("alice", "tenant:1", "admission:write").unwrap();
    let err = gate.admit_canonical(&[0xff, 0x00, 0x01], &ctx).unwrap_err();
    assert_eq!(err.class(), "malformed");
    assert!(matches!(err, AdmissionRejection::Malformed(_)));
}
