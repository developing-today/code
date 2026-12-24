//! Spec-derived test table (#20793, batch 2): deterministic label validation
//! and exhaustive `LifecycleRejection::{stage, class}` mapping for `id::admission`.
//!
//! Contract source: `pkgs/id/crates/id-store/src/admission.rs`
//! - `checked_label` (lines 85-97): 1..=MAX_CONTEXT_BYTES (255) visible ASCII (`is_ascii_graphic`)
//! - `OperationId::new` (lines 114-118)
//! - `AdmissionClaims::bridge` (lines 148-170): validates 3 labels, sorts & deduplicates `author_keys`
//! - `HookId::new` (lines 216-220)
//! - `Annotation::new` (lines 258-272)
//! - `LifecycleRejection::stage` / `LifecycleRejection::class` (lines 702-731)

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::admission::{AdmissionClaims, Annotation, HookId, LifecycleRejection, OperationId};
use id_core::admission_gate::{AdmissionRejection, MAX_CONTEXT_BYTES};
use id_core::signed_envelope::EnvelopeError;

struct LabelCase {
    name: &'static str,
    input: String,
    expect_ok: bool,
}

fn label_cases() -> Vec<LabelCase> {
    vec![
        LabelCase {
            name: "single_ascii_char",
            input: "a".to_owned(),
            expect_ok: true,
        },
        LabelCase {
            name: "typical_slug_with_punct",
            input: "op/20793:slice-1_v2.0~ok".to_owned(),
            expect_ok: true,
        },
        LabelCase {
            name: "exact_max_len_255",
            input: "x".repeat(MAX_CONTEXT_BYTES),
            expect_ok: true,
        },
        LabelCase {
            name: "all_graphic_ascii_extremes",
            input: "!~".to_owned(),
            expect_ok: true,
        },
        LabelCase {
            name: "empty_string",
            input: String::new(),
            expect_ok: false,
        },
        LabelCase {
            name: "over_max_len_256",
            input: "x".repeat(MAX_CONTEXT_BYTES + 1),
            expect_ok: false,
        },
        LabelCase {
            name: "contains_space",
            input: "op 1".to_owned(),
            expect_ok: false,
        },
        LabelCase {
            name: "contains_tab",
            input: "op\t1".to_owned(),
            expect_ok: false,
        },
        LabelCase {
            name: "contains_newline",
            input: "op\n1".to_owned(),
            expect_ok: false,
        },
        LabelCase {
            name: "contains_nul",
            input: "op\01".to_owned(),
            expect_ok: false,
        },
        LabelCase {
            name: "contains_del_0x7f",
            input: "op\x7f1".to_owned(),
            expect_ok: false,
        },
        LabelCase {
            name: "contains_non_ascii_utf8",
            input: "op-\u{00e9}".to_owned(),
            expect_ok: false,
        },
    ]
}

#[test]
fn spec_table_operation_id_and_hook_id_validation() {
    for case in label_cases() {
        let op_res = OperationId::new(case.input.clone());
        let hook_res = HookId::new(case.input.clone());

        if case.expect_ok {
            let op =
                op_res.unwrap_or_else(|e| panic!("OperationId case {} failed: {e}", case.name));
            assert_eq!(op.as_str(), case.input, "case {}", case.name);
            assert_eq!(op.to_string(), case.input, "case {}", case.name);

            let hook = hook_res.unwrap_or_else(|e| panic!("HookId case {} failed: {e}", case.name));
            assert_eq!(hook.as_str(), case.input, "case {}", case.name);
            assert_eq!(hook.to_string(), case.input, "case {}", case.name);
        } else {
            let op_err = op_res.expect_err(&format!("OperationId case {} should fail", case.name));
            assert_eq!(op_err.stage(), "input", "case {}", case.name);
            assert_eq!(op_err.class(), "malformed", "case {}", case.name);
            assert!(
                matches!(
                    op_err,
                    LifecycleRejection::InvalidLabel {
                        field: "operation_id",
                        ..
                    }
                ),
                "case {}: unexpected {op_err:?}",
                case.name
            );

            let hook_err = hook_res.expect_err(&format!("HookId case {} should fail", case.name));
            assert_eq!(hook_err.stage(), "input", "case {}", case.name);
            assert_eq!(hook_err.class(), "malformed", "case {}", case.name);
            assert!(
                matches!(
                    hook_err,
                    LifecycleRejection::InvalidLabel {
                        field: "hook_id",
                        ..
                    }
                ),
                "case {}: unexpected {hook_err:?}",
                case.name
            );
        }
    }
}

#[test]
fn spec_table_annotation_label_validation_and_arbitrary_value_bytes() {
    for case in label_cases() {
        let ns_res = Annotation::new(case.input.clone(), "valid-key", vec![0x00, 0xff, 0x0a]);
        let key_res = Annotation::new("valid-ns", case.input.clone(), Vec::new());

        if case.expect_ok {
            let ann_ns = ns_res.unwrap_or_else(|e| panic!("ns case {} failed: {e}", case.name));
            assert_eq!(ann_ns.namespace(), case.input);
            assert_eq!(ann_ns.key(), "valid-key");
            assert_eq!(ann_ns.value(), &[0x00, 0xff, 0x0a]);

            let ann_key = key_res.unwrap_or_else(|e| panic!("key case {} failed: {e}", case.name));
            assert_eq!(ann_key.namespace(), "valid-ns");
            assert_eq!(ann_key.key(), case.input);
            assert!(ann_key.value().is_empty());
        } else {
            let ns_err = ns_res.expect_err(&format!("ns case {} should fail", case.name));
            assert!(
                matches!(
                    ns_err,
                    LifecycleRejection::InvalidLabel {
                        field: "annotation namespace",
                        ..
                    }
                ),
                "case {}: unexpected {ns_err:?}",
                case.name
            );

            let key_err = key_res.expect_err(&format!("key case {} should fail", case.name));
            assert!(
                matches!(
                    key_err,
                    LifecycleRejection::InvalidLabel {
                        field: "annotation key",
                        ..
                    }
                ),
                "case {}: unexpected {key_err:?}",
                case.name
            );
        }
    }
}

#[test]
fn spec_table_admission_claims_bridge_normalization_and_validation() {
    let default_claims = AdmissionClaims::default();
    assert_eq!(default_claims.peer_id(), "");
    assert_eq!(default_claims.binding_id(), "");
    assert_eq!(default_claims.topic(), "");
    assert_eq!(default_claims.peer_key(), None);
    assert!(default_claims.author_keys().is_empty());

    let k1 = [1u8; 32];
    let k2 = [2u8; 32];
    let k3 = [3u8; 32];
    let peer = [9u8; 32];

    let claims = AdmissionClaims::bridge(
        "peer-alpha",
        "binding-1",
        "events/main",
        Some(peer),
        vec![k3, k1, k2, k1, k3],
    )
    .unwrap();
    assert_eq!(claims.peer_id(), "peer-alpha");
    assert_eq!(claims.binding_id(), "binding-1");
    assert_eq!(claims.topic(), "events/main");
    assert_eq!(claims.peer_key(), Some(&peer));
    assert_eq!(claims.author_keys(), &[k1, k2, k3]);

    let invalid_table = [
        ("", "binding-1", "topic-1", "bridge_peer_id"),
        ("peer-1", "bad space", "topic-1", "bridge_binding_id"),
        ("peer-1", "binding-1", "bad\ntopic", "bridge_topic"),
    ];
    for (peer_id, binding_id, topic, expected_field) in invalid_table {
        let err = AdmissionClaims::bridge(peer_id, binding_id, topic, None, Vec::new())
            .expect_err("invalid bridge claim label must fail");
        assert_eq!(err.stage(), "input");
        assert_eq!(err.class(), "malformed");
        assert!(
            matches!(err, LifecycleRejection::InvalidLabel { field, .. } if field == expected_field),
            "expected field {expected_field}, got {err:?}"
        );
    }
}

#[test]
fn spec_table_lifecycle_rejection_stage_and_class_exhaustive() {
    let op = OperationId::new("op-1").unwrap();
    let hook = HookId::new("hook-1").unwrap();

    let table: Vec<(&'static str, LifecycleRejection, &'static str, &'static str)> = vec![
        (
            "invalid_label",
            LifecycleRejection::InvalidLabel {
                field: "operation_id",
                problem: "bad",
            },
            "input",
            "malformed",
        ),
        (
            "gate_invalid_context",
            LifecycleRejection::Gate(AdmissionRejection::InvalidContext {
                field: "principal",
                problem: "empty",
            }),
            "gate",
            "malformed",
        ),
        (
            "gate_malformed",
            LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
                field: "domain",
                problem: "missing",
            })),
            "gate",
            "malformed",
        ),
        (
            "gate_unsupported",
            LifecycleRejection::Gate(AdmissionRejection::Unsupported(
                EnvelopeError::UnsupportedVersion(99),
            )),
            "gate",
            "unsupported",
        ),
        (
            "gate_payload",
            LifecycleRejection::Gate(AdmissionRejection::Payload(EnvelopeError::PayloadLength {
                declared: 10,
                actual: 4,
            })),
            "gate",
            "payload",
        ),
        (
            "gate_bad_signature",
            LifecycleRejection::Gate(AdmissionRejection::BadSignature),
            "gate",
            "bad_signature",
        ),
        (
            "gate_signer_binding",
            LifecycleRejection::Gate(AdmissionRejection::SignerBinding {
                signer_id: "alice".to_owned(),
                problem: "unknown signer",
            }),
            "gate",
            "signer_binding",
        ),
        (
            "gate_unauthorized",
            LifecycleRejection::Gate(AdmissionRejection::Unauthorized {
                problem: "tenant mismatch".to_owned(),
            }),
            "gate",
            "unauthorized",
        ),
        (
            "gate_policy",
            LifecycleRejection::Gate(AdmissionRejection::Policy {
                problem: "domain denied".to_owned(),
            }),
            "gate",
            "policy",
        ),
        (
            "replay",
            LifecycleRejection::Replay {
                operation_id: op.clone(),
                problem: "rebound".to_owned(),
            },
            "replay",
            "replay",
        ),
        (
            "reentrant",
            LifecycleRejection::ReentrantOperation { operation_id: op },
            "replay",
            "reentrant",
        ),
        (
            "vetoed",
            LifecycleRejection::Vetoed {
                hook: hook.clone(),
                reason: "policy".to_owned(),
            },
            "prepare",
            "vetoed",
        ),
        (
            "hook_contract",
            LifecycleRejection::HookContract {
                hook,
                problem: "over budget".to_owned(),
            },
            "prepare",
            "hook_contract",
        ),
        (
            "reauth_policy",
            LifecycleRejection::Reauthorization(AdmissionRejection::Policy {
                problem: "revoked".to_owned(),
            }),
            "reauthorize",
            "policy",
        ),
        (
            "reauth_unauthorized",
            LifecycleRejection::Reauthorization(AdmissionRejection::Unauthorized {
                problem: "scope narrowed".to_owned(),
            }),
            "reauthorize",
            "unauthorized",
        ),
        (
            "commit_failed",
            LifecycleRejection::CommitFailed {
                problem: "store busy".to_owned(),
            },
            "commit",
            "commit_failed",
        ),
        (
            "outbox_unavailable",
            LifecycleRejection::OutboxUnavailable {
                problem: "corrupt line 1".to_owned(),
            },
            "outbox",
            "outbox_unavailable",
        ),
    ];

    for (name, rejection, expected_stage, expected_class) in table {
        assert_eq!(rejection.stage(), expected_stage, "case {name}");
        assert_eq!(rejection.class(), expected_class, "case {name}");
        assert!(
            !rejection.to_string().is_empty(),
            "display non-empty for {name}"
        );
    }
}
