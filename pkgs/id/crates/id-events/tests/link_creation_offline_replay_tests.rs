//! Offline-replay verification tests for [`id_events::link_creation`]
//! (Refs #21521, Refs #21933).
//!
//! Covers defensive admission and replay invariants for [`LinkCreator`],
//! [`LinkSchemaRegistry`], [`Capability`], [`LinkSubmission`], and
//! [`LinkCreateError`]: strict stage-order precedence, schema-refusal
//! non-consumption of idempotency keys, exact-byte idempotent replay vs
//! conflicting-byte/ID rejection, epoch-fence replay rejection, scoped vs
//! global capability isolation, and closed/revoked/invalid-signature gates.

use std::collections::BTreeSet;
use std::error::Error;

use id_core::graph::append_list::AdmissionOutcome;
use id_core::graph::attribute::{AdmissionRule, AppendMode};
use id_events::graph_admission::{AdmissionError, AdmissionPolicy};
use id_events::link_creation::{
    Capability, Endpoint, LINK_CREATE_SCOPE, LinkCreateError, LinkCreator, LinkSchema,
    LinkSchemaError, LinkSchemaRegistry, LinkSubmission,
};

type TestResult = Result<(), Box<dyn Error>>;

fn sample_registry() -> LinkSchemaRegistry {
    let mut registry = LinkSchemaRegistry::new();
    registry.register(LinkSchema {
        link_type: "cites".to_owned(),
        version: 1,
        source_types: BTreeSet::from(["note".to_owned()]),
        target_types: BTreeSet::from(["paper".to_owned(), "note".to_owned()]),
        required_fields: BTreeSet::from(["reason".to_owned()]),
        allowed_fields: BTreeSet::from(["page".to_owned()]),
    });
    registry.register(LinkSchema {
        link_type: "blocks".to_owned(),
        version: 1,
        source_types: BTreeSet::from(["task".to_owned()]),
        target_types: BTreeSet::from(["task".to_owned()]),
        required_fields: BTreeSet::new(),
        allowed_fields: BTreeSet::from(["note".to_owned()]),
    });
    registry
}

fn open_member_policy(epoch: u64) -> AdmissionPolicy {
    AdmissionPolicy {
        mode: AppendMode::Open,
        rule: AdmissionRule::Members,
        members: BTreeSet::from(["alice".to_owned()]),
        admins: BTreeSet::from(["admin".to_owned()]),
        revoked: BTreeSet::new(),
        epoch,
    }
}

fn global_cap() -> Capability {
    Capability {
        scopes: BTreeSet::from([LINK_CREATE_SCOPE.to_owned()]),
    }
}

fn valid_submission(id: &str, idem: &str, epoch: u64, bytes: &[u8]) -> LinkSubmission {
    LinkSubmission {
        id: id.to_owned(),
        link_type: "cites".to_owned(),
        schema_version: 1,
        source_id: "note-1".to_owned(),
        source_type: "note".to_owned(),
        target_id: "paper-2".to_owned(),
        target_type: "paper".to_owned(),
        fields: BTreeSet::from(["reason".to_owned(), "page".to_owned()]),
        bytes: bytes.to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
        idempotency_key: idem.to_owned(),
        epoch,
    }
}

#[test]
fn offline_replay_enforces_strict_stage_precedence_before_admission() -> TestResult {
    let mut creator = LinkCreator::new(sample_registry());
    let policy = open_member_policy(5);
    let empty_cap = Capability::default();
    let full_cap = global_cap();

    let mut sub = valid_submission("link-1", "idem-stage", 4, b"payload");
    sub.link_type = "unknown_rel".to_owned();
    sub.signature_valid = false;

    // Stage 1: capability runs before epoch, schema, and signature.
    let err1 = creator
        .create_link(sub.clone(), &empty_cap, policy.clone())
        .err()
        .ok_or("expected capability refusal")?;
    assert_eq!(err1.class(), "capability_refused");

    // Stage 2: epoch fence runs before schema and signature.
    let err2 = creator
        .create_link(sub.clone(), &full_cap, policy.clone())
        .err()
        .ok_or("expected stale epoch refusal")?;
    assert_eq!(err2.class(), "stale_epoch");
    assert_eq!(
        err2,
        LinkCreateError::StaleEpoch {
            expected: 5,
            actual: 4,
        }
    );

    // Stage 3: schema validation runs before admission signature check.
    sub.epoch = 5;
    let err3 = creator
        .create_link(sub.clone(), &full_cap, policy.clone())
        .err()
        .ok_or("expected unknown_schema refusal")?;
    assert_eq!(err3.class(), "unknown_schema");

    // Stage 4: admission runs once capability, epoch, and schema pass.
    sub.link_type = "cites".to_owned();
    let err4 = creator
        .create_link(sub, &full_cap, policy)
        .err()
        .ok_or("expected invalid_signature refusal")?;
    assert_eq!(err4.class(), "invalid_signature");
    assert_eq!(
        err4,
        LinkCreateError::Admission(AdmissionError::InvalidSignature)
    );
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);
    Ok(())
}

#[test]
fn offline_replay_schema_refusals_never_consume_idempotency_keys() -> TestResult {
    let mut creator = LinkCreator::new(sample_registry());
    let policy = open_member_policy(1);
    let cap = global_cap();
    let idem = "idem-reusable-after-schema-fail";

    let mut unknown = valid_submission("l1", idem, 1, b"v1");
    unknown.link_type = "ghost".to_owned();
    assert_eq!(
        creator
            .create_link(unknown, &cap, policy.clone())
            .err()
            .map(|e| e.class()),
        Some("unknown_schema")
    );

    let mut bad_ver = valid_submission("l1", idem, 1, b"v1");
    bad_ver.schema_version = 99;
    assert_eq!(
        creator
            .create_link(bad_ver, &cap, policy.clone())
            .err()
            .map(|e| e.class()),
        Some("unsupported_version")
    );

    let mut bad_src = valid_submission("l1", idem, 1, b"v1");
    bad_src.source_type = "task".to_owned();
    let src_err = creator
        .create_link(bad_src, &cap, policy.clone())
        .err()
        .ok_or("expected source_type_mismatch")?;
    assert_eq!(src_err.class(), "source_type_mismatch");
    assert!(matches!(
        src_err,
        LinkCreateError::Schema(LinkSchemaError::EndpointTypeMismatch {
            endpoint: Endpoint::Source,
            ..
        })
    ));

    let mut bad_tgt = valid_submission("l1", idem, 1, b"v1");
    bad_tgt.target_type = "task".to_owned();
    assert_eq!(
        creator
            .create_link(bad_tgt, &cap, policy.clone())
            .err()
            .map(|e| e.class()),
        Some("target_type_mismatch")
    );

    let mut missing = valid_submission("l1", idem, 1, b"v1");
    missing.fields.remove("reason");
    assert_eq!(
        creator
            .create_link(missing, &cap, policy.clone())
            .err()
            .map(|e| e.class()),
        Some("missing_required_field")
    );

    let mut extra = valid_submission("l1", idem, 1, b"v1");
    extra.fields.insert("smuggled_attr".to_owned());
    assert_eq!(
        creator
            .create_link(extra, &cap, policy.clone())
            .err()
            .map(|e| e.class()),
        Some("unexpected_field")
    );

    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);

    // The same idempotency key must still succeed once the submission is schema-valid.
    let outcome = creator.create_link(valid_submission("l1", idem, 1, b"v1"), &cap, policy)?;
    assert_eq!(outcome, AdmissionOutcome::Accepted);
    assert_eq!(creator.accepted(), ["l1"]);
    Ok(())
}

#[test]
fn offline_replay_idempotency_accepts_exact_replay_and_rejects_conflicts() -> TestResult {
    let mut creator = LinkCreator::new(sample_registry());
    let policy = open_member_policy(2);
    let cap = global_cap();

    let first = valid_submission("link-a", "idem-1", 2, b"canonical-bytes");
    assert_eq!(
        creator.create_link(first.clone(), &cap, policy.clone())?,
        AdmissionOutcome::Accepted
    );
    assert_eq!(creator.accepted(), ["link-a"]);

    // Exact replay returns Accepted without duplicating the accepted entry.
    assert_eq!(
        creator.create_link(first, &cap, policy.clone())?,
        AdmissionOutcome::Accepted
    );
    assert_eq!(creator.accepted(), ["link-a"]);

    // Same idempotency key with altered bytes fails with IdempotencyConflict.
    let mutated_bytes = valid_submission("link-a", "idem-1", 2, b"tampered-bytes");
    let err_bytes = creator
        .create_link(mutated_bytes, &cap, policy.clone())
        .err()
        .ok_or("expected idempotency_conflict on mutated bytes")?;
    assert_eq!(err_bytes.class(), "idempotency_conflict");

    // Same idempotency key with different link ID fails with IdempotencyConflict.
    let mutated_id = valid_submission("link-b", "idem-1", 2, b"canonical-bytes");
    let err_id = creator
        .create_link(mutated_id, &cap, policy.clone())
        .err()
        .ok_or("expected idempotency_conflict on mutated id")?;
    assert_eq!(err_id.class(), "idempotency_conflict");

    // Different idempotency key attempting to reuse an already-accepted link ID fails.
    let reused_id = valid_submission("link-a", "idem-2", 2, b"canonical-bytes");
    let err_reused = creator
        .create_link(reused_id, &cap, policy)
        .err()
        .ok_or("expected idempotency_conflict on reused accepted id")?;
    assert_eq!(err_reused.class(), "idempotency_conflict");
    assert_eq!(creator.accepted(), ["link-a"]);
    Ok(())
}

#[test]
fn offline_replay_epoch_fence_rejects_past_and_future_epochs() -> TestResult {
    let mut creator = LinkCreator::new(sample_registry());
    let policy = open_member_policy(10);
    let cap = global_cap();

    for bad_epoch in [0_u64, 9_u64, 11_u64, u64::MAX] {
        let sub = valid_submission("link-e", "idem-e", bad_epoch, b"bytes");
        let err = creator
            .create_link(sub, &cap, policy.clone())
            .err()
            .ok_or("expected StaleEpoch")?;
        assert_eq!(
            err,
            LinkCreateError::StaleEpoch {
                expected: 10,
                actual: bad_epoch,
            }
        );
        assert_eq!(err.class(), "stale_epoch");
    }
    assert!(creator.accepted().is_empty());
    Ok(())
}

#[test]
fn offline_replay_scoped_capability_isolates_link_types() -> TestResult {
    let mut creator = LinkCreator::new(sample_registry());
    let policy = open_member_policy(1);
    let scoped = Capability {
        scopes: BTreeSet::from([format!("{LINK_CREATE_SCOPE}:cites")]),
    };

    assert_eq!(
        creator.create_link(
            valid_submission("cite-1", "idem-cite", 1, b"cite"),
            &scoped,
            policy.clone(),
        )?,
        AdmissionOutcome::Accepted
    );

    let blocked = LinkSubmission {
        id: "blk-1".to_owned(),
        link_type: "blocks".to_owned(),
        schema_version: 1,
        source_id: "task-1".to_owned(),
        source_type: "task".to_owned(),
        target_id: "task-2".to_owned(),
        target_type: "task".to_owned(),
        fields: BTreeSet::new(),
        bytes: b"blk".to_vec(),
        signer: "alice".to_owned(),
        signature_valid: true,
        idempotency_key: "idem-blk".to_owned(),
        epoch: 1,
    };
    let err = creator
        .create_link(blocked.clone(), &scoped, policy.clone())
        .err()
        .ok_or("scoped capability must refuse other link types")?;
    assert_eq!(err.class(), "capability_refused");

    assert_eq!(
        creator.create_link(blocked, &global_cap(), policy)?,
        AdmissionOutcome::Accepted
    );
    assert_eq!(creator.accepted(), ["cite-1", "blk-1"]);
    Ok(())
}

#[test]
fn offline_replay_closed_mode_rejects_and_revoked_signer_never_auto_accepts() -> TestResult {
    let mut creator = LinkCreator::new(sample_registry());
    let cap = global_cap();

    let mut closed = open_member_policy(3);
    closed.mode = AppendMode::Closed;
    let closed_err = creator
        .create_link(
            valid_submission("link-closed", "idem-closed", 3, b"closed"),
            &cap,
            closed,
        )
        .err()
        .ok_or("expected Closed refusal")?;
    assert_eq!(closed_err.class(), "closed");
    assert_eq!(
        closed_err,
        LinkCreateError::Admission(AdmissionError::Closed)
    );
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 0);

    // Revoked signer is ineligible for direct acceptance under Open mode.
    let mut revoked_policy = open_member_policy(3);
    revoked_policy.revoked.insert("alice".to_owned());
    let outcome = creator.create_link(
        valid_submission("link-revoked", "idem-revoked", 3, b"revoked"),
        &cap,
        revoked_policy,
    )?;
    assert!(matches!(outcome, AdmissionOutcome::Pending(_)));
    assert!(creator.accepted().is_empty());
    assert_eq!(creator.pending_count(), 1);
    Ok(())
}
