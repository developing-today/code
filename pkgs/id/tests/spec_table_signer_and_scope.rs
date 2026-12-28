//! Spec-derived test table: `StaticSignerDirectory`, `ScopeBindingAuthorizer`,
//! and exhaustive `AdmissionRejection::class()` taxonomy mapping.
//!
//! Workstream: #20793 (Epic #20785; Refs #10192).
//! Source contract: `pkgs/id/crates/id-core/src/admission_gate.rs:187-320`.
//!
//! Coverage statement:
//! - Covered: `StaticSignerDirectory` registration/lookup/rotation-overwrite table,
//!   `ScopeBindingAuthorizer` exact tenant-scope equality table, and exhaustive
//!   8-variant `AdmissionRejection::class()` mapping.
//! - Not covered: custom external `SignerDirectory` / `AdmissionAuthorizer` implementations.
//! ABI.md drift audit (2026-12-28, base 2f2f8f70af26):
//! Audited against pkgs/id/examples/roc-world/ABI.md and
//! pkgs/id/examples/roc-web-wasm/ABI.md.
//! Pure safe Rust spec-table tests for id_core::admission_gate;
//! zero unsafe, FFI exports, or Roc host ABI shims.
//! Status: zero ABI drift (Refs #20792, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::admission_gate::{
    AdmissionAuthorizer, AdmissionContext, AdmissionRejection, ScopeBindingAuthorizer,
    SignerDirectory, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, EnvelopeError, PayloadId, SUITE_ED25519};

const RAW: HashProfile = HashProfile::RawBlake3_256;

fn body_with_context(context: &str) -> Body {
    Body {
        domain: "id/atlas".to_string(),
        context: context.to_string(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "alice".to_string(),
        key: [0x11; 32],
        suite: SUITE_ED25519.to_string(),
        payload_id: PayloadId::of(RAW, b"").unwrap(),
        payload_length: 0,
    }
}

#[test]
fn spec_table_static_signer_directory_lookup_and_rotation() {
    let mut dir = StaticSignerDirectory::new();
    let k1 = [0x11; 32];
    let k2 = [0x22; 32];

    assert!(!dir.contains("alice"));
    assert_eq!(dir.key_for("alice"), None);

    dir.register("alice", k1);
    assert!(dir.contains("alice"));
    assert_eq!(dir.key_for("alice"), Some(k1));
    // Exact string matching: case and whitespace variants do not match.
    assert_eq!(dir.key_for("Alice"), None);
    assert_eq!(dir.key_for("alice "), None);

    // Re-registering the same signer_id replaces the key deterministically.
    dir.register("alice", k2);
    assert_eq!(dir.key_for("alice"), Some(k2));
}

#[test]
fn spec_table_scope_binding_authorizer_exact_equality() {
    let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write").unwrap();
    let auth = ScopeBindingAuthorizer;

    let rows: [(&str, &str, bool); 6] = [
        ("exact_match_admits", "tenant-a", true),
        ("different_tenant_refuses", "tenant-b", false),
        ("uppercase_variant_refuses", "TENANT-A", false),
        ("subscope_suffix_refuses", "tenant-a/sub", false),
        ("prefix_truncation_refuses", "tenant-", false),
        ("whitespace_padded_refuses", "tenant-a ", false),
    ];

    for (row_id, body_ctx, expected_ok) in rows {
        let res = auth.authorize(&ctx, &body_with_context(body_ctx));
        if expected_ok {
            assert_eq!(res, Ok(()), "{row_id} (admission_gate.rs:246-259)");
        } else {
            let err = res.expect_err(row_id);
            assert_eq!(err.class(), "unauthorized", "{row_id}");
            assert!(
                matches!(err, AdmissionRejection::Unauthorized { .. }),
                "{row_id}"
            );
        }
    }
}

#[test]
fn spec_table_admission_rejection_exhaustive_class_mapping() {
    // Contract (admission_gate.rs:304-320): 8 enum variants -> 7 stable failure class tokens.
    let rows: [(&str, AdmissionRejection, &str); 8] = [
        (
            "invalid_context",
            AdmissionRejection::InvalidContext {
                field: "principal",
                problem: "empty",
            },
            "malformed",
        ),
        (
            "malformed_envelope",
            AdmissionRejection::Malformed(EnvelopeError::Field {
                field: "domain",
                problem: "must not be empty",
            }),
            "malformed",
        ),
        (
            "unsupported_envelope",
            AdmissionRejection::Unsupported(EnvelopeError::UnsupportedSuite("rsa".into())),
            "unsupported",
        ),
        (
            "payload_rejection",
            AdmissionRejection::Payload(EnvelopeError::PayloadLength {
                declared: 10,
                actual: 5,
            }),
            "payload",
        ),
        (
            "bad_signature",
            AdmissionRejection::BadSignature,
            "bad_signature",
        ),
        (
            "signer_binding",
            AdmissionRejection::SignerBinding {
                signer_id: "alice".into(),
                problem: "unknown",
            },
            "signer_binding",
        ),
        (
            "unauthorized",
            AdmissionRejection::Unauthorized {
                problem: "scope mismatch".into(),
            },
            "unauthorized",
        ),
        (
            "policy",
            AdmissionRejection::Policy {
                problem: "domain denied".into(),
            },
            "policy",
        ),
    ];

    for (row_id, rejection, expected_class) in rows {
        assert_eq!(
            rejection.class(),
            expected_class,
            "{row_id} (admission_gate.rs:309-319)"
        );
    }
}
