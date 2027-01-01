//! Acceptance oracle for Slice 1 of #21521 (#21923).
//!
//! The model says: a capability-scoped caller with a schema-valid
//! entity submission is admitted through `AppendAdmission`; an
//! unauthorised capability is refused before anything else; a
//! schema-invalid submission is refused at validation with the
//! registry taxonomy class and never reaches admission (no accepted
//! entry, no pending entry, no idempotency record); a replayed
//! submission is idempotent; and a submission fenced at a stale epoch
//! is refused.
//!
//! ABI drift-audit scope (Run 222, 2026-12-31T11:30:08Z):
//! Pure Rust acceptance test suite exercising `id_events::entity_creation`
//! capability gating, schema validation, and replay idempotency; defines no
//! `extern "C"` FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`: zero ABI drift observed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AdmissionOutcome;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::entity_creation::{
    Capability, ENTITY_CREATE_SCOPE, EntityCreator, EntitySchema, EntitySubmission, SchemaError,
    SchemaRegistry,
};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy};

fn registry() -> SchemaRegistry {
    let mut registry = SchemaRegistry::new();
    registry.register(EntitySchema {
        entity_type: "person".to_owned(),
        version: 1,
        required_fields: ["name".to_owned()].into_iter().collect(),
        allowed_fields: ["name".to_owned(), "knows".to_owned()]
            .into_iter()
            .collect(),
    });
    registry
}

fn capability(scopes: &[&str]) -> Capability {
    Capability {
        scopes: scopes.iter().map(|value| (*value).to_owned()).collect(),
    }
}

fn policy(epoch: u64) -> AdmissionPolicy {
    AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Members,
        members: ["alice".to_owned()].into_iter().collect(),
        admins: BTreeSet::new(),
        revoked: BTreeSet::new(),
        epoch,
    }
}

fn submission(fields: &[&str]) -> EntitySubmission {
    EntitySubmission {
        id: "entity-1".to_owned(),
        entity_type: "person".to_owned(),
        schema_version: 1,
        fields: fields.iter().map(|value| (*value).to_owned()).collect(),
        bytes: b"entity-1-bytes".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
        idempotency_key: "key-1".to_owned(),
        epoch: 7,
    }
}

#[test]
fn valid_entity_is_admitted() {
    let mut creator = EntityCreator::new(registry());
    let outcome = creator
        .create_entity(
            submission(&["name"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    assert_eq!(outcome, AdmissionOutcome::Accepted);
    assert_eq!(creator.accepted(), &["entity-1".to_owned()]);
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn type_scoped_capability_admits_only_its_type() {
    let mut creator = EntityCreator::new(registry());
    let scoped = capability(&["graph:entity:create:person"]);
    let outcome = creator
        .create_entity(submission(&["name"]), &scoped, policy(7))
        .unwrap();
    assert_eq!(outcome, AdmissionOutcome::Accepted);

    let mut other = submission(&["name"]);
    other.entity_type = "place".to_owned();
    other.id = "entity-2".to_owned();
    other.idempotency_key = "key-2".to_owned();
    let error = creator
        .create_entity(other, &scoped, policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "capability_refused");
    assert_eq!(creator.accepted().len(), 1);
}

#[test]
fn unauthorised_capability_is_refused() {
    let mut creator = EntityCreator::new(registry());
    let error = creator
        .create_entity(submission(&["name"]), &capability(&[]), policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "capability_refused");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn schema_invalid_entity_is_refused_at_validation_with_taxonomy_class() {
    let mut creator = EntityCreator::new(registry());
    // Missing the required `name` field.
    let error = creator
        .create_entity(
            submission(&["knows"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap_err();
    assert_eq!(
        error,
        id_events::entity_creation::EntityCreateError::Schema(SchemaError::MissingRequiredField {
            entity_type: "person".to_owned(),
            field: "name".to_owned(),
        })
    );
    assert_eq!(error.class(), "missing_required_field");
    // Never reached admission: nothing accepted, nothing pending, and
    // the idempotency key was not recorded — the corrected submission
    // with the same key is admitted.
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
    let outcome = creator
        .create_entity(
            submission(&["name"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    assert_eq!(outcome, AdmissionOutcome::Accepted);
}

#[test]
fn unknown_schema_and_unsupported_version_use_their_taxonomy_classes() {
    let mut creator = EntityCreator::new(registry());
    let mut unknown = submission(&["name"]);
    unknown.entity_type = "place".to_owned();
    let error = creator
        .create_entity(unknown, &capability(&[ENTITY_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "unknown_schema");

    let mut unsupported = submission(&["name"]);
    unsupported.schema_version = 99;
    unsupported.idempotency_key = "key-99".to_owned();
    let error = creator
        .create_entity(unsupported, &capability(&[ENTITY_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "unsupported_version");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn unexpected_field_is_refused_at_validation() {
    let mut creator = EntityCreator::new(registry());
    let error = creator
        .create_entity(
            submission(&["name", "secret"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap_err();
    assert_eq!(error.class(), "unexpected_field");
    assert!(creator.accepted().is_empty());
}

#[test]
fn replayed_submission_is_idempotent() {
    let mut creator = EntityCreator::new(registry());
    let first = creator
        .create_entity(
            submission(&["name"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    let replay = creator
        .create_entity(
            submission(&["name"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    assert_eq!(first, AdmissionOutcome::Accepted);
    assert_eq!(replay, AdmissionOutcome::Accepted);
    // Exactly one admission despite two submissions.
    assert_eq!(creator.accepted(), &["entity-1".to_owned()]);
}

#[test]
fn idempotency_key_reuse_with_different_bytes_conflicts() {
    let mut creator = EntityCreator::new(registry());
    creator
        .create_entity(
            submission(&["name"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    let mut conflicting = submission(&["name", "knows"]);
    conflicting.bytes = b"different-bytes".to_vec();
    let error = creator
        .create_entity(conflicting, &capability(&[ENTITY_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(
        error,
        id_events::entity_creation::EntityCreateError::Admission(
            AdmissionError::IdempotencyConflict
        )
    );
    assert_eq!(error.class(), "idempotency_conflict");
    assert_eq!(creator.accepted().len(), 1);
}

#[test]
fn stale_epoch_is_fenced_before_admission() {
    let mut creator = EntityCreator::new(registry());
    // Submission fenced at epoch 7, current policy epoch is 8.
    let error = creator
        .create_entity(
            submission(&["name"]),
            &capability(&[ENTITY_CREATE_SCOPE]),
            policy(8),
        )
        .unwrap_err();
    assert_eq!(error.class(), "stale_epoch");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}
