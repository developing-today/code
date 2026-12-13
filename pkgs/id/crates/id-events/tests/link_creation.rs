//! Acceptance oracle for Slice 2 of #21521 (#21933).
//!
//! The model says: a capability-scoped caller with a schema-valid
//! link submission is admitted through `AppendAdmission`; an
//! unauthorised capability is refused before anything else; a
//! schema-invalid submission (including one whose endpoint entity
//! types the link schema does not allow) is refused at validation
//! with the registry taxonomy class and never reaches admission (no
//! accepted entry, no pending entry, no idempotency record); a
//! replayed submission is idempotent; and a submission fenced at a
//! stale epoch is refused.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AdmissionOutcome;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy};
use id_events::link_creation::{
    Capability, Endpoint, LINK_CREATE_SCOPE, LinkCreateError, LinkCreator, LinkSchema,
    LinkSchemaError, LinkSchemaRegistry, LinkSubmission,
};

fn registry() -> LinkSchemaRegistry {
    let mut registry = LinkSchemaRegistry::new();
    registry.register(LinkSchema {
        link_type: "knows".to_owned(),
        version: 1,
        source_types: ["person".to_owned()].into_iter().collect(),
        target_types: ["person".to_owned()].into_iter().collect(),
        required_fields: ["since".to_owned()].into_iter().collect(),
        allowed_fields: ["since".to_owned(), "context".to_owned()]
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

fn submission(fields: &[&str]) -> LinkSubmission {
    LinkSubmission {
        id: "link-1".to_owned(),
        link_type: "knows".to_owned(),
        schema_version: 1,
        source_id: "entity-1".to_owned(),
        source_type: "person".to_owned(),
        target_id: "entity-2".to_owned(),
        target_type: "person".to_owned(),
        fields: fields.iter().map(|value| (*value).to_owned()).collect(),
        bytes: b"link-1-bytes".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
        idempotency_key: "key-1".to_owned(),
        epoch: 7,
    }
}

#[test]
fn valid_link_is_admitted() {
    let mut creator = LinkCreator::new(registry());
    let outcome = creator
        .create_link(
            submission(&["since"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    assert_eq!(outcome, AdmissionOutcome::Accepted);
    assert_eq!(creator.accepted(), &["link-1".to_owned()]);
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn type_scoped_capability_admits_only_its_type() {
    let mut creator = LinkCreator::new(registry());
    let scoped = capability(&["graph:link:create:knows"]);
    let outcome = creator
        .create_link(submission(&["since"]), &scoped, policy(7))
        .unwrap();
    assert_eq!(outcome, AdmissionOutcome::Accepted);

    let mut other = submission(&["since"]);
    other.link_type = "employs".to_owned();
    other.id = "link-2".to_owned();
    other.idempotency_key = "key-2".to_owned();
    let error = creator.create_link(other, &scoped, policy(7)).unwrap_err();
    assert_eq!(error.class(), "capability_refused");
    assert_eq!(creator.accepted().len(), 1);
}

#[test]
fn unauthorised_capability_is_refused() {
    let mut creator = LinkCreator::new(registry());
    let error = creator
        .create_link(submission(&["since"]), &capability(&[]), policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "capability_refused");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn schema_invalid_link_is_refused_at_validation_with_taxonomy_class() {
    let mut creator = LinkCreator::new(registry());
    // Missing the required `since` field.
    let error = creator
        .create_link(
            submission(&["context"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap_err();
    assert_eq!(
        error,
        LinkCreateError::Schema(LinkSchemaError::MissingRequiredField {
            link_type: "knows".to_owned(),
            field: "since".to_owned(),
        })
    );
    assert_eq!(error.class(), "missing_required_field");
    // Never reached admission: nothing accepted, nothing pending, and
    // the idempotency key was not recorded — the corrected submission
    // with the same key is admitted.
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
    let outcome = creator
        .create_link(
            submission(&["since"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    assert_eq!(outcome, AdmissionOutcome::Accepted);
}

#[test]
fn unknown_schema_and_unsupported_version_use_their_taxonomy_classes() {
    let mut creator = LinkCreator::new(registry());
    let mut unknown = submission(&["since"]);
    unknown.link_type = "employs".to_owned();
    let error = creator
        .create_link(unknown, &capability(&[LINK_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "unknown_schema");

    let mut unsupported = submission(&["since"]);
    unsupported.schema_version = 99;
    unsupported.idempotency_key = "key-99".to_owned();
    let error = creator
        .create_link(unsupported, &capability(&[LINK_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "unsupported_version");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn source_type_mismatch_is_refused_at_validation() {
    let mut creator = LinkCreator::new(registry());
    let mut wrong_source = submission(&["since"]);
    wrong_source.source_type = "place".to_owned();
    let error = creator
        .create_link(wrong_source, &capability(&[LINK_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(
        error,
        LinkCreateError::Schema(LinkSchemaError::EndpointTypeMismatch {
            endpoint: Endpoint::Source,
            link_type: "knows".to_owned(),
            entity_type: "place".to_owned(),
            allowed_types: vec!["person".to_owned()],
        })
    );
    assert_eq!(error.class(), "source_type_mismatch");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn target_type_mismatch_is_refused_at_validation() {
    let mut creator = LinkCreator::new(registry());
    let mut wrong_target = submission(&["since"]);
    wrong_target.target_type = "place".to_owned();
    let error = creator
        .create_link(wrong_target, &capability(&[LINK_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(error.class(), "target_type_mismatch");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn unexpected_field_is_refused_at_validation() {
    let mut creator = LinkCreator::new(registry());
    let error = creator
        .create_link(
            submission(&["since", "secret"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap_err();
    assert_eq!(error.class(), "unexpected_field");
    assert!(creator.accepted().is_empty());
}

#[test]
fn replayed_submission_is_idempotent() {
    let mut creator = LinkCreator::new(registry());
    let first = creator
        .create_link(
            submission(&["since"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    let replay = creator
        .create_link(
            submission(&["since"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    assert_eq!(first, AdmissionOutcome::Accepted);
    assert_eq!(replay, AdmissionOutcome::Accepted);
    // Exactly one admission despite two submissions.
    assert_eq!(creator.accepted(), &["link-1".to_owned()]);
}

#[test]
fn idempotency_key_reuse_with_different_bytes_conflicts() {
    let mut creator = LinkCreator::new(registry());
    creator
        .create_link(
            submission(&["since"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(7),
        )
        .unwrap();
    let mut conflicting = submission(&["since", "context"]);
    conflicting.bytes = b"different-bytes".to_vec();
    let error = creator
        .create_link(conflicting, &capability(&[LINK_CREATE_SCOPE]), policy(7))
        .unwrap_err();
    assert_eq!(
        error,
        LinkCreateError::Admission(AdmissionError::IdempotencyConflict)
    );
    assert_eq!(error.class(), "idempotency_conflict");
    assert_eq!(creator.accepted().len(), 1);
}

#[test]
fn stale_epoch_is_fenced_before_admission() {
    let mut creator = LinkCreator::new(registry());
    // Submission fenced at epoch 7, current policy epoch is 8.
    let error = creator
        .create_link(
            submission(&["since"]),
            &capability(&[LINK_CREATE_SCOPE]),
            policy(8),
        )
        .unwrap_err();
    assert_eq!(error.class(), "stale_epoch");
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
}
