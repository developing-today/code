//! Defensive offline-replay integration tests for `id_events::entity_creation`.
//!
//! Covers idempotent replay without duplication, idempotency conflict detection on
//! mutated bytes/IDs, strict 4-stage refusal ordering (capability -> epoch -> schema
//! -> admission) without poisoning idempotency keys, schema refusal taxonomy,
//! moderated/closed mode replay semantics, scoped vs global capability isolation,
//! epoch-bump replay fencing, and cross-type idempotency binding characterization.
//!
//! Refs #21521, #21923, #10237

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::graph::append_list::AdmissionOutcome;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::entity_creation::{
    Capability, ENTITY_CREATE_SCOPE, EntityCreateError, EntityCreator, EntitySchema,
    EntitySubmission, SchemaError, SchemaRegistry,
};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy};

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn sample_registry() -> SchemaRegistry {
    let mut reg = SchemaRegistry::new();
    reg.register(EntitySchema {
        entity_type: "note".to_owned(),
        version: 1,
        required_fields: set(&["title"]),
        allowed_fields: set(&["body", "tags"]),
    });
    reg.register(EntitySchema {
        entity_type: "task".to_owned(),
        version: 1,
        required_fields: set(&["title"]),
        allowed_fields: set(&["status"]),
    });
    reg
}

fn policy(mode: AppendMode, epoch: u64) -> AdmissionPolicy {
    AdmissionPolicy {
        mode,
        rule: AdmissionRule::Members,
        members: set(&["alice"]),
        admins: set(&["admin"]),
        revoked: BTreeSet::new(),
        epoch,
    }
}

fn global_cap() -> Capability {
    Capability {
        scopes: set(&[ENTITY_CREATE_SCOPE]),
    }
}

fn submission(
    id: &str,
    entity_type: &str,
    schema_version: u64,
    fields: &[&str],
    bytes: &[u8],
    idempotency_key: &str,
    epoch: u64,
    signature_valid: bool,
) -> EntitySubmission {
    EntitySubmission {
        id: id.to_owned(),
        entity_type: entity_type.to_owned(),
        schema_version,
        fields: set(fields),
        bytes: bytes.to_vec(),
        signer: "alice".to_owned(),
        signature_valid,
        idempotency_key: idempotency_key.to_owned(),
        epoch,
    }
}

#[test]
fn offline_replay_same_idempotency_key_and_bytes_is_idempotent_without_duplication() {
    let mut creator = EntityCreator::new(sample_registry());
    let cap = global_cap();
    let pol = policy(AppendMode::Open, 1);
    let sub = submission(
        "ent-1",
        "note",
        1,
        &["title", "body"],
        b"signed-v1",
        "idem-1",
        1,
        true,
    );

    assert_eq!(
        creator.create_entity(sub.clone(), &cap, pol.clone()),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(
        creator.create_entity(sub, &cap, pol),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(creator.accepted(), &["ent-1".to_owned()]);
    assert_eq!(creator.pending_count(), 0);
}

#[test]
fn offline_replay_idempotency_key_reuse_with_different_bytes_or_id_conflicts() {
    let mut creator = EntityCreator::new(sample_registry());
    let cap = global_cap();
    let pol = policy(AppendMode::Open, 1);

    let orig = submission(
        "ent-1",
        "note",
        1,
        &["title"],
        b"bytes-a",
        "idem-1",
        1,
        true,
    );
    assert_eq!(
        creator.create_entity(orig, &cap, pol.clone()),
        Ok(AdmissionOutcome::Accepted)
    );

    // Same idempotency key, different signed bytes -> IdempotencyConflict.
    let diff_bytes = submission(
        "ent-1",
        "note",
        1,
        &["title"],
        b"bytes-b",
        "idem-1",
        1,
        true,
    );
    let err_bytes = creator
        .create_entity(diff_bytes, &cap, pol.clone())
        .unwrap_err();
    assert_eq!(
        err_bytes,
        EntityCreateError::Admission(AdmissionError::IdempotencyConflict)
    );
    assert_eq!(err_bytes.class(), "idempotency_conflict");

    // Same idempotency key, different entity ID -> IdempotencyConflict.
    let diff_id = submission(
        "ent-2",
        "note",
        1,
        &["title"],
        b"bytes-a",
        "idem-1",
        1,
        true,
    );
    assert_eq!(
        creator.create_entity(diff_id, &cap, pol.clone()),
        Err(EntityCreateError::Admission(
            AdmissionError::IdempotencyConflict
        ))
    );

    // Same entity ID with a brand-new idempotency key -> IdempotencyConflict.
    let dup_id = submission(
        "ent-1",
        "note",
        1,
        &["title"],
        b"bytes-a",
        "idem-2",
        1,
        true,
    );
    assert_eq!(
        creator.create_entity(dup_id, &cap, pol),
        Err(EntityCreateError::Admission(
            AdmissionError::IdempotencyConflict
        ))
    );
    assert_eq!(creator.accepted().len(), 1);
}

#[test]
fn offline_replay_stage_precedence_runs_capability_epoch_schema_before_admission() {
    let mut creator = EntityCreator::new(sample_registry());
    let empty_cap = Capability::default();
    let pol = policy(AppendMode::Open, 5);

    // Violates all 4 stages: no cap, stale epoch 3, unknown schema, invalid signature.
    let bad_all = submission(
        "ent-stage",
        "unknown_type",
        1,
        &[],
        b"raw",
        "idem-stage",
        3,
        false,
    );
    let e1 = creator
        .create_entity(bad_all, &empty_cap, pol.clone())
        .unwrap_err();
    assert_eq!(e1.class(), "capability_refused");

    // Fix capability -> epoch fence must fail next.
    let bad_epoch = submission(
        "ent-stage",
        "unknown_type",
        1,
        &[],
        b"raw",
        "idem-stage",
        3,
        false,
    );
    let e2 = creator
        .create_entity(bad_epoch, &global_cap(), pol.clone())
        .unwrap_err();
    assert_eq!(
        e2,
        EntityCreateError::StaleEpoch {
            expected: 5,
            actual: 3,
        }
    );
    assert_eq!(e2.class(), "stale_epoch");

    // Fix epoch -> schema check must fail next.
    let bad_schema = submission(
        "ent-stage",
        "unknown_type",
        1,
        &[],
        b"raw",
        "idem-stage",
        5,
        false,
    );
    let e3 = creator
        .create_entity(bad_schema, &global_cap(), pol.clone())
        .unwrap_err();
    assert_eq!(e3.class(), "unknown_schema");

    // Fix schema -> admission invalid signature fails last.
    let bad_sig = submission(
        "ent-stage",
        "note",
        1,
        &["title"],
        b"raw",
        "idem-stage",
        5,
        false,
    );
    let e4 = creator
        .create_entity(bad_sig, &global_cap(), pol.clone())
        .unwrap_err();
    assert_eq!(
        e4,
        EntityCreateError::Admission(AdmissionError::InvalidSignature)
    );
    assert_eq!(e4.class(), "invalid_signature");

    // None of the 4 rejected stages may poison the idempotency key or mutate state.
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
    let valid = submission(
        "ent-stage",
        "note",
        1,
        &["title"],
        b"raw",
        "idem-stage",
        5,
        true,
    );
    assert_eq!(
        creator.create_entity(valid, &global_cap(), pol),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(creator.accepted(), &["ent-stage".to_owned()]);
}

#[test]
fn offline_replay_schema_taxonomy_refusals_never_poison_idempotency_keys() {
    let mut creator = EntityCreator::new(sample_registry());
    let cap = global_cap();
    let pol = policy(AppendMode::Open, 1);

    let bad_ver = submission("ent-s", "note", 99, &["title"], b"b", "idem-s", 1, true);
    let err_ver = creator
        .create_entity(bad_ver, &cap, pol.clone())
        .unwrap_err();
    assert_eq!(
        err_ver,
        EntityCreateError::Schema(SchemaError::UnsupportedVersion {
            entity_type: "note".to_owned(),
            version: 99,
            known_versions: vec![1],
        })
    );
    assert_eq!(err_ver.class(), "unsupported_version");

    let missing_req = submission("ent-s", "note", 1, &["body"], b"b", "idem-s", 1, true);
    let err_req = creator
        .create_entity(missing_req, &cap, pol.clone())
        .unwrap_err();
    assert_eq!(
        err_req,
        EntityCreateError::Schema(SchemaError::MissingRequiredField {
            entity_type: "note".to_owned(),
            field: "title".to_owned(),
        })
    );
    assert_eq!(err_req.class(), "missing_required_field");

    let unexpected = submission(
        "ent-s",
        "note",
        1,
        &["title", "evil"],
        b"b",
        "idem-s",
        1,
        true,
    );
    let err_unexp = creator
        .create_entity(unexpected, &cap, pol.clone())
        .unwrap_err();
    assert_eq!(
        err_unexp,
        EntityCreateError::Schema(SchemaError::UnexpectedField {
            entity_type: "note".to_owned(),
            field: "evil".to_owned(),
        })
    );
    assert_eq!(err_unexp.class(), "unexpected_field");

    // Idempotency key remains usable after schema refusals.
    let fixed = submission("ent-s", "note", 1, &["title"], b"b", "idem-s", 1, true);
    assert_eq!(
        creator.create_entity(fixed, &cap, pol),
        Ok(AdmissionOutcome::Accepted)
    );
}

#[test]
fn offline_replay_moderated_and_closed_modes_preserve_pending_replay_idempotency() {
    let mut creator = EntityCreator::new(sample_registry());
    let cap = global_cap();
    let moderated = policy(AppendMode::Moderated, 1);

    let sub = submission(
        "ent-mod",
        "note",
        1,
        &["title"],
        b"mod-bytes",
        "idem-mod",
        1,
        true,
    );
    let first = creator
        .create_entity(sub.clone(), &cap, moderated.clone())
        .unwrap();
    assert!(matches!(first, AdmissionOutcome::Pending(_)));
    assert_eq!(creator.pending_count(), 1);
    assert!(creator.accepted().is_empty());

    // Replaying the same pending submission is idempotent and does not duplicate pending items.
    let replay = creator.create_entity(sub, &cap, moderated).unwrap();
    assert_eq!(replay, first);
    assert_eq!(creator.pending_count(), 1);

    // Closed mode rejects new submissions cleanly.
    let closed = policy(AppendMode::Closed, 1);
    let new_sub = submission(
        "ent-closed",
        "note",
        1,
        &["title"],
        b"c",
        "idem-closed",
        1,
        true,
    );
    let err = creator.create_entity(new_sub, &cap, closed).unwrap_err();
    assert_eq!(err, EntityCreateError::Admission(AdmissionError::Closed));
    assert_eq!(err.class(), "closed");
}

#[test]
fn offline_replay_scoped_vs_global_capability_isolation() {
    let mut creator = EntityCreator::new(sample_registry());
    let pol = policy(AppendMode::Open, 1);
    let note_only = Capability {
        scopes: set(&["graph:entity:create:note"]),
    };

    let note_sub = submission("ent-n", "note", 1, &["title"], b"n", "idem-n", 1, true);
    assert_eq!(
        creator.create_entity(note_sub, &note_only, pol.clone()),
        Ok(AdmissionOutcome::Accepted)
    );

    let task_sub = submission("ent-t", "task", 1, &["title"], b"t", "idem-t", 1, true);
    assert_eq!(
        creator.create_entity(task_sub, &note_only, pol),
        Err(EntityCreateError::CapabilityRefused {
            entity_type: "task".to_owned(),
        })
    );
}

#[test]
fn offline_replay_epoch_advance_fences_prior_epoch_replay() {
    let mut creator = EntityCreator::new(sample_registry());
    let cap = global_cap();
    let sub = submission("ent-ep", "note", 1, &["title"], b"ep", "idem-ep", 1, true);

    assert_eq!(
        creator.create_entity(sub.clone(), &cap, policy(AppendMode::Open, 1)),
        Ok(AdmissionOutcome::Accepted)
    );
    // Characterizes current behavior: epoch fencing runs before idempotency lookup,
    // so replaying an already-accepted epoch-1 submission at epoch 2 returns StaleEpoch.
    assert_eq!(
        creator.create_entity(sub, &cap, policy(AppendMode::Open, 2)),
        Err(EntityCreateError::StaleEpoch {
            expected: 2,
            actual: 1,
        })
    );
}

#[test]
fn offline_replay_cross_type_idempotency_key_and_bytes_reuse_characterization() {
    let mut creator = EntityCreator::new(sample_registry());
    let cap = global_cap();
    let pol = policy(AppendMode::Open, 1);

    let note_sub = submission(
        "ent-x",
        "note",
        1,
        &["title"],
        b"shared-bytes",
        "idem-x",
        1,
        true,
    );
    assert_eq!(
        creator.create_entity(note_sub, &cap, pol.clone()),
        Ok(AdmissionOutcome::Accepted)
    );

    // Characterizes current behavior: entity_type is not bound into AppendAdmission's
    // idempotency record, so reusing (id, idempotency_key, bytes) under a different
    // valid entity_type returns Accepted rather than IdempotencyConflict.
    let task_sub = submission(
        "ent-x",
        "task",
        1,
        &["title"],
        b"shared-bytes",
        "idem-x",
        1,
        true,
    );
    assert_eq!(
        creator.create_entity(task_sub, &cap, pol),
        Ok(AdmissionOutcome::Accepted)
    );
    assert_eq!(creator.accepted().len(), 1);
}
