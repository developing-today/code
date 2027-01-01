//! Defensive offline-replay verification tests for `id_config::rollout` (Refs #10217).
//!
//! Exercises canonical digest determinism and `#[serde(deny_unknown_fields)]`
//! fail-closed deserialization across rollout wire records, deterministic
//! `AdapterSet` ordering and all five built-in capability gates, phase-one
//! staging atomicity under config/identity/monotonicity/capability failures,
//! high-water-mark monotonicity across rollbacks and aborts, per-revision
//! external effect isolation, honest rollback effect partitioning and
//! compensation ordering, rollback interaction with an in-flight staged slot,
//! and bit-identical offline replay trace determinism.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    AdapterCapabilities, AdapterSet, CapabilityFailure, ConfigDocument, ExternalEffect,
    RevisionRecord, RollbackOutcome, Rollout, RolloutError, SyncScope, Tier, resolved_digest,
};

fn build_doc(
    config_id: &str,
    revision: u64,
    max_bytes: u64,
    sync_scope: &str,
    tier: &str,
    protocols: &str,
) -> ConfigDocument {
    ConfigDocument::parse(&format!(
        r#"{{
            "schema_version": 1,
            "config_id": "{config_id}",
            "revision": {revision},
            "mode": "single-node",
            "protocol_versions": {protocols},
            "ceilings": {{
                "max_hops": 4,
                "max_bytes": {max_bytes},
                "max_time_ms": 5000,
                "max_fan_out": 4
            }},
            "behavior": {{
                "sync_scope": "{sync_scope}",
                "tier": "{tier}"
            }}
        }}"#
    ))
    .expect("valid test ConfigDocument")
}

fn standard_doc(config_id: &str, revision: u64) -> ConfigDocument {
    build_doc(config_id, revision, 1024, "full", "warm", r#"["id/2"]"#)
}

fn permissive_adapter(adapter_id: &str, max_payload_bytes: u64) -> AdapterCapabilities {
    AdapterCapabilities {
        adapter_id: adapter_id.to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata, SyncScope::Full],
        tiers: vec![Tier::Cold, Tier::Warm, Tier::Hot],
        max_payload_bytes,
    }
}

fn permissive_set() -> AdapterSet {
    AdapterSet::new(vec![permissive_adapter("iroh-primary", 8192)])
}

fn sample_effect(
    effect_id: &str,
    reversible: bool,
    compensating_operation: Option<&str>,
) -> ExternalEffect {
    ExternalEffect {
        effect_id: effect_id.to_owned(),
        description: format!("effect {effect_id}"),
        reversible,
        compensating_operation: compensating_operation.map(str::to_owned),
    }
}

#[test]
fn offline_replay_digest_determinism_and_serde_deny_unknown_fields() {
    // Equivalent documents with reordered JSON keys and protocol lists must
    // yield the exact same 64-char lowercase hex SHA-256 resolved_digest.
    let doc_a = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-digest",
            "revision": 7,
            "mode": "single-node",
            "protocol_versions": ["id/3", "id/2"],
            "ceilings": {"max_hops": 4, "max_bytes": 2048, "max_time_ms": 5000, "max_fan_out": 4},
            "behavior": {"sync_scope": "metadata", "tier": "hot"}
        }"#,
    )
    .expect("parse doc_a");
    let doc_b = ConfigDocument::parse(
        r#"{
            "behavior": {"tier": "hot", "sync_scope": "metadata"},
            "ceilings": {"max_fan_out": 4, "max_time_ms": 5000, "max_bytes": 2048, "max_hops": 4},
            "protocol_versions": ["id/2", "id/3"],
            "mode": "single-node",
            "revision": 7,
            "config_id": "cfg-digest",
            "schema_version": 1
        }"#,
    )
    .expect("parse doc_b");

    let resolved_a = doc_a.resolve().expect("resolve doc_a");
    let resolved_b = doc_b.resolve().expect("resolve doc_b");
    let digest_a = resolved_digest(&resolved_a).expect("digest_a");
    let digest_b = resolved_digest(&resolved_b).expect("digest_b");

    assert_eq!(digest_a, digest_b);
    assert_eq!(digest_a.len(), 64);
    assert!(
        digest_a
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );

    // Mutating any resolved field must change the digest.
    let doc_c = build_doc(
        "cfg-digest",
        8,
        2048,
        "metadata",
        "hot",
        r#"["id/2", "id/3"]"#,
    );
    let digest_c = resolved_digest(&doc_c.resolve().expect("resolve doc_c")).expect("digest_c");
    assert_ne!(digest_a, digest_c);

    // AdapterCapabilities rejects unknown fields on offline replay.
    let adapter_with_extra = r#"{
        "adapter_id": "iroh",
        "protocol_versions": ["id/2"],
        "sync_scopes": ["full"],
        "tiers": ["warm"],
        "max_payload_bytes": 4096,
        "unexpected_flag": true
    }"#;
    assert!(serde_json::from_str::<AdapterCapabilities>(adapter_with_extra).is_err());

    // ExternalEffect omits None compensating_operation and rejects unknown fields.
    let no_comp = sample_effect("eff-1", false, None);
    let no_comp_json = serde_json::to_string(&no_comp).expect("serialize no_comp");
    assert!(!no_comp_json.contains("compensating_operation"));
    assert_eq!(
        serde_json::from_str::<ExternalEffect>(&no_comp_json).expect("round-trip no_comp"),
        no_comp
    );

    let effect_with_extra = r#"{
        "effect_id": "eff-2",
        "description": "audit",
        "reversible": true,
        "extra_field": 1
    }"#;
    assert!(serde_json::from_str::<ExternalEffect>(effect_with_extra).is_err());

    // RevisionRecord and RollbackOutcome reject injected unknown fields.
    let set = permissive_set();
    let mut rollout = Rollout::new();
    let r1 = rollout
        .stage(&standard_doc("cfg-wire", 1), &set)
        .expect("stage r1");
    rollout.commit().expect("commit r1");
    rollout
        .stage(&standard_doc("cfg-wire", 2), &set)
        .expect("stage r2");
    rollout.commit().expect("commit r2");
    let outcome = rollout.rollback().expect("rollback r2->r1");

    let mut rec_val = serde_json::to_value(&r1).expect("record to value");
    rec_val
        .as_object_mut()
        .expect("record object")
        .insert("injected".to_owned(), serde_json::Value::Bool(true));
    assert!(serde_json::from_value::<RevisionRecord>(rec_val).is_err());

    let mut out_val = serde_json::to_value(&outcome).expect("outcome to value");
    out_val
        .as_object_mut()
        .expect("outcome object")
        .insert("injected".to_owned(), serde_json::Value::Bool(true));
    assert!(serde_json::from_value::<RollbackOutcome>(out_val).is_err());
}

#[test]
fn offline_replay_adapter_set_deterministic_ordering_and_five_capability_gates() {
    let resolved = build_doc("cfg-caps", 1, 2048, "full", "hot", r#"["id/2"]"#)
        .resolve()
        .expect("resolve cfg-caps");

    // 1. AdapterSet sorts by adapter_id so reversed input order yields the exact
    // same first failure (adapter "alpha" before "zeta").
    let bad_zeta = AdapterCapabilities {
        adapter_id: "zeta".to_owned(),
        protocol_versions: vec!["id/99".to_owned()],
        sync_scopes: vec![SyncScope::Full],
        tiers: vec![Tier::Hot],
        max_payload_bytes: 4096,
    };
    let bad_alpha = AdapterCapabilities {
        adapter_id: "alpha".to_owned(),
        protocol_versions: vec!["id/2".to_owned()],
        sync_scopes: vec![SyncScope::Metadata],
        tiers: vec![Tier::Hot],
        max_payload_bytes: 4096,
    };

    let set_forward = AdapterSet::new(vec![bad_alpha.clone(), bad_zeta.clone()]);
    let set_reversed = AdapterSet::new(vec![bad_zeta, bad_alpha]);
    assert_eq!(set_forward.adapters()[0].adapter_id, "alpha");
    assert_eq!(set_reversed.adapters()[0].adapter_id, "alpha");

    let err_fwd = id_config::CapabilityValidator::validate(&set_forward, &resolved)
        .expect_err("forward set must fail");
    let err_rev = id_config::CapabilityValidator::validate(&set_reversed, &resolved)
        .expect_err("reversed set must fail");
    assert_eq!(err_fwd, err_rev);
    assert_eq!(err_fwd.adapter, "alpha");
    assert_eq!(err_fwd.requirement, "sync-scope");

    // 2. Empty / whitespace adapter_id fails closed with "adapter-identity".
    let ws_adapter = AdapterSet::new(vec![permissive_adapter("   \t ", 4096)]);
    let err_id = id_config::CapabilityValidator::validate(&ws_adapter, &resolved)
        .expect_err("whitespace adapter_id must fail");
    assert_eq!(err_id.requirement, "adapter-identity");

    // 3. Disjoint protocol allowlist fails closed with "protocol-version".
    let bad_proto = AdapterSet::new(vec![AdapterCapabilities {
        protocol_versions: vec!["id/1".to_owned()],
        ..permissive_adapter("p1", 4096)
    }]);
    let err_proto = id_config::CapabilityValidator::validate(&bad_proto, &resolved)
        .expect_err("disjoint protocol must fail");
    assert_eq!(err_proto.requirement, "protocol-version");

    // 4. Missing tier fails closed with "tier".
    let bad_tier = AdapterSet::new(vec![AdapterCapabilities {
        tiers: vec![Tier::Cold, Tier::Warm],
        ..permissive_adapter("t1", 4096)
    }]);
    let err_tier = id_config::CapabilityValidator::validate(&bad_tier, &resolved)
        .expect_err("missing tier must fail");
    assert_eq!(err_tier.requirement, "tier");

    // 5. Payload ceiling: 2047 fails closed, exact boundary 2048 succeeds.
    let too_small = AdapterSet::new(vec![permissive_adapter("cap-small", 2047)]);
    let err_cap = id_config::CapabilityValidator::validate(&too_small, &resolved)
        .expect_err("2047 < 2048 must fail");
    assert_eq!(err_cap.requirement, "payload-ceiling");

    let exact_fit = AdapterSet::new(vec![permissive_adapter("cap-exact", 2048)]);
    assert!(id_config::CapabilityValidator::validate(&exact_fit, &resolved).is_ok());
}

#[test]
fn offline_replay_stage_atomicity_preserves_state_across_all_rejection_paths() {
    let set = permissive_set();
    let mut rollout = Rollout::new();

    let d1 = standard_doc("cfg-atom", 1);
    let r1 = rollout.stage(&d1, &set).expect("stage rev 1");
    rollout.commit().expect("commit rev 1");
    rollout
        .record_effect(sample_effect("e1", false, Some("undo-e1")))
        .expect("record e1");

    // 1. Invalid document (zero ceiling fails resolution) leaves state untouched.
    let invalid_doc = ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-atom",
            "revision": 2,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {"max_hops": 0, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 4}
        }"#,
    )
    .expect("parse invalid_doc");
    assert!(matches!(
        rollout.stage(&invalid_doc, &set),
        Err(RolloutError::Config(_))
    ));

    // 2. Wrong config_id leaves state untouched.
    let wrong_id = standard_doc("cfg-other", 2);
    assert!(matches!(
        rollout.stage(&wrong_id, &set),
        Err(RolloutError::ConfigIdMismatch { ref active, ref candidate })
            if active == "cfg-atom" && candidate == "cfg-other"
    ));

    // 3. Non-advancing revision leaves state untouched.
    assert!(matches!(
        rollout.stage(&standard_doc("cfg-atom", 1), &set),
        Err(RolloutError::RevisionNotAdvanced {
            active: 1,
            highest_committed: 1,
            candidate: 1,
        })
    ));

    // 4. Injected closure CapabilityValidator failure leaves state untouched.
    let injected_fail = |_cfg: &id_config::ResolvedConfig| {
        Err(CapabilityFailure {
            adapter: "peer-gate".to_owned(),
            requirement: "peer-protocol-pin",
            detail: "injected fault".to_owned(),
        })
    };
    assert!(matches!(
        rollout.stage(&standard_doc("cfg-atom", 2), &injected_fail),
        Err(RolloutError::Capability(ref fail))
            if fail.adapter == "peer-gate" && fail.requirement == "peer-protocol-pin"
    ));

    // Machine state must be completely unchanged after all four failures.
    assert_eq!(rollout.active(), Some(&r1));
    assert_eq!(rollout.previous(), None);
    assert_eq!(rollout.staged(), None);
    assert!(!rollout.has_staged());
    assert!(!rollout.can_rollback());
    assert_eq!(rollout.highest_committed(), Some(1));
    assert_eq!(rollout.active_effect_count(), 1);

    // 5. Single-slot guard triggers before resolution/config_id checks when occupied.
    let r2 = rollout
        .stage(&standard_doc("cfg-atom", 2), &set)
        .expect("stage rev 2");
    assert!(rollout.has_staged());
    assert!(matches!(
        rollout.stage(&wrong_id, &set),
        Err(RolloutError::AlreadyStaged { revision: 2 })
    ));
    assert_eq!(rollout.staged(), Some(&r2));
}

#[test]
fn offline_replay_high_water_mark_monotonicity_across_rollback_ping_pong_and_abort() {
    let set = permissive_set();
    let mut rollout = Rollout::new();

    for rev in 1..=3 {
        rollout
            .stage(&standard_doc("cfg-hwm", rev), &set)
            .expect("stage");
        rollout.commit().expect("commit");
    }
    assert_eq!(rollout.active().expect("active").revision(), 3);
    assert_eq!(rollout.previous().expect("previous").revision(), 2);
    assert_eq!(rollout.highest_committed(), Some(3));

    // Roll back from 3 -> 2: high-water mark stays 3.
    let rb1 = rollout.rollback().expect("rollback 3->2");
    assert_eq!(rb1.restored.revision(), 2);
    assert_eq!(rb1.superseded.revision(), 3);
    assert_eq!(rollout.highest_committed(), Some(3));

    // Any candidate <= 3 must fail even though active is 2.
    for stale in [1, 2, 3] {
        assert!(matches!(
            rollout.stage(&standard_doc("cfg-hwm", stale), &set),
            Err(RolloutError::RevisionNotAdvanced {
                active: 2,
                highest_committed: 3,
                candidate,
            }) if candidate == stale
        ));
    }

    // Symmetric second rollback (2 -> 3) still blocks rev 3.
    let rb2 = rollout.rollback().expect("rollback 2->3");
    assert_eq!(rb2.restored.revision(), 3);
    assert_eq!(rb2.superseded.revision(), 2);
    assert!(matches!(
        rollout.stage(&standard_doc("cfg-hwm", 3), &set),
        Err(RolloutError::RevisionNotAdvanced {
            active: 3,
            highest_committed: 3,
            candidate: 3,
        })
    ));

    // Staging rev 4 then aborting must NOT advance highest_committed, so rev 4
    // can be cleanly re-staged and committed later.
    let staged4 = rollout
        .stage(&standard_doc("cfg-hwm", 4), &set)
        .expect("stage rev 4");
    assert_eq!(rollout.highest_committed(), Some(3));
    assert_eq!(rollout.abort_staged(), Some(staged4));
    assert_eq!(rollout.abort_staged(), None);
    assert_eq!(rollout.highest_committed(), Some(3));

    rollout
        .stage(&standard_doc("cfg-hwm", 4), &set)
        .expect("re-stage rev 4 after abort");
    let committed4 = rollout.commit().expect("commit rev 4");
    assert_eq!(committed4.revision(), 4);
    assert_eq!(rollout.highest_committed(), Some(4));
}

#[test]
fn offline_replay_external_effect_validation_and_per_revision_uniqueness() {
    let set = permissive_set();
    let mut rollout = Rollout::new();

    // No active revision rejects effect recording.
    assert!(matches!(
        rollout.record_effect(sample_effect("eff-0", true, None)),
        Err(RolloutError::NoActiveRevision)
    ));
    assert_eq!(rollout.active_effect_count(), 0);

    rollout
        .stage(&standard_doc("cfg-eff", 1), &set)
        .expect("stage rev 1");
    rollout.commit().expect("commit rev 1");

    // Empty and whitespace-only effect IDs fail closed.
    assert!(matches!(
        rollout.record_effect(sample_effect("", false, None)),
        Err(RolloutError::EmptyEffectId)
    ));
    assert!(matches!(
        rollout.record_effect(sample_effect("  \n\t ", true, None)),
        Err(RolloutError::EmptyEffectId)
    ));
    assert_eq!(rollout.active_effect_count(), 0);

    // First recording succeeds; duplicate under same active revision fails.
    rollout
        .record_effect(sample_effect("shared-id", false, Some("compensate-v1")))
        .expect("record shared-id on rev 1");
    assert_eq!(rollout.active_effect_count(), 1);
    assert!(matches!(
        rollout.record_effect(sample_effect("shared-id", true, None)),
        Err(RolloutError::DuplicateEffect(ref id)) if id == "shared-id"
    ));
    assert_eq!(rollout.active_effect_count(), 1);

    // Advancing to rev 2 scopes uniqueness to rev 2 and resets active_effect_count.
    rollout
        .stage(&standard_doc("cfg-eff", 2), &set)
        .expect("stage rev 2");
    rollout.commit().expect("commit rev 2");
    assert_eq!(rollout.active_effect_count(), 0);

    rollout
        .record_effect(sample_effect("shared-id", false, Some("compensate-v2")))
        .expect("same effect_id allowed on rev 2");
    assert_eq!(rollout.active_effect_count(), 1);
}

#[test]
fn offline_replay_rollback_partitions_effects_and_preserves_compensation_order() {
    let set = permissive_set();
    let mut rollout = Rollout::new();

    // Fresh machine and single-revision machine cannot roll back.
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoPreviousRevision)
    ));

    let r1 = rollout
        .stage(&standard_doc("cfg-rb", 1), &set)
        .expect("stage rev 1");
    rollout.commit().expect("commit rev 1");
    assert!(!rollout.can_rollback());
    assert!(matches!(
        rollout.rollback(),
        Err(RolloutError::NoPreviousRevision)
    ));
    assert_eq!(rollout.active(), Some(&r1));

    // Record rev 1 effects to verify they do not leak into rev 2's rollback report.
    rollout
        .record_effect(sample_effect("r1-irrev", false, Some("comp-r1")))
        .expect("record r1-irrev");

    let r2 = rollout
        .stage(&standard_doc("cfg-rb", 2), &set)
        .expect("stage rev 2");
    rollout.commit().expect("commit rev 2");
    assert!(rollout.can_rollback());

    // Record mixed effects on rev 2 in specific order.
    let e_rev_a = sample_effect("r2-rev-a", true, None);
    let e_irrev_1 = sample_effect("r2-irrev-1", false, Some("revoke-token-1"));
    let e_irrev_none = sample_effect("r2-irrev-none", false, None);
    let e_rev_b = sample_effect("r2-rev-b", true, None);
    let e_irrev_2 = sample_effect("r2-irrev-2", false, Some("drain-queue-2"));

    for eff in [&e_rev_a, &e_irrev_1, &e_irrev_none, &e_rev_b, &e_irrev_2] {
        rollout
            .record_effect(eff.clone())
            .expect("record rev 2 effect");
    }
    assert_eq!(rollout.active_effect_count(), 5);

    let outcome = rollout.rollback().expect("rollback rev 2 -> rev 1");
    assert_eq!(outcome.restored, r1);
    assert_eq!(outcome.superseded, r2);
    assert!(outcome.has_irreversible_effects());
    assert!(outcome.requires_compensation());
    assert_eq!(outcome.reversible_effects, vec![e_rev_a, e_rev_b]);
    assert_eq!(
        outcome.irreversible_effects,
        vec![e_irrev_1, e_irrev_none, e_irrev_2]
    );
    assert_eq!(
        outcome.compensations_required,
        vec!["revoke-token-1".to_owned(), "drain-queue-2".to_owned()]
    );
    // Active is now rev 1, so active_effect_count reflects rev 1's single effect.
    assert_eq!(rollout.active_effect_count(), 1);

    // Symmetric rollback back to rev 2 reports only rev 1's effect.
    let back = rollout.rollback().expect("rollback rev 1 -> rev 2");
    assert_eq!(back.restored, r2);
    assert_eq!(back.superseded, r1);
    assert_eq!(back.irreversible_effects.len(), 1);
    assert_eq!(back.irreversible_effects[0].effect_id, "r1-irrev");
    assert_eq!(back.compensations_required, vec!["comp-r1".to_owned()]);
    assert!(back.reversible_effects.is_empty());
}

#[test]
fn offline_replay_rollback_with_staged_slot_preserves_staged_and_single_depth_retention() {
    let set = permissive_set();
    let mut rollout = Rollout::new();

    let r1 = rollout
        .stage(&standard_doc("cfg-slot", 1), &set)
        .expect("stage 1");
    rollout.commit().expect("commit 1");
    let r2 = rollout
        .stage(&standard_doc("cfg-slot", 2), &set)
        .expect("stage 2");
    rollout.commit().expect("commit 2");

    // Stage rev 3 without committing, then invoke rollback (rev 2 -> rev 1).
    let r3 = rollout
        .stage(&standard_doc("cfg-slot", 3), &set)
        .expect("stage 3");
    assert!(rollout.has_staged());

    let rb = rollout.rollback().expect("rollback while rev 3 staged");
    assert_eq!(rb.restored, r1);
    assert_eq!(rb.superseded, r2);
    // Current contract: rollback swaps active/previous without clearing staged.
    assert_eq!(rollout.staged(), Some(&r3));

    // Committing the still-staged rev 3 activates rev 3 with previous = rev 1
    // (single-depth retention replaces rev 2) and advances highest_committed to 3.
    let active3 = rollout.commit().expect("commit staged rev 3");
    assert_eq!(active3, r3);
    assert_eq!(rollout.previous(), Some(&r1));
    assert_eq!(rollout.staged(), None);
    assert_eq!(rollout.highest_committed(), Some(3));
}

#[test]
fn offline_replay_identical_operation_traces_produce_bit_identical_outcomes() {
    fn run_trace() -> (
        RevisionRecord,
        RevisionRecord,
        RollbackOutcome,
        Option<u64>,
        usize,
    ) {
        let set = permissive_set();
        let mut machine = Rollout::new();

        machine
            .stage(
                &build_doc("cfg-trace", 1, 1024, "metadata", "cold", r#"["id/2"]"#),
                &set,
            )
            .expect("stage 1");
        machine.commit().expect("commit 1");
        machine
            .record_effect(sample_effect("t1-a", true, None))
            .expect("t1-a");

        machine
            .stage(
                &build_doc("cfg-trace", 2, 2048, "full", "warm", r#"["id/2"]"#),
                &set,
            )
            .expect("stage 2");
        machine.commit().expect("commit 2");
        machine
            .record_effect(sample_effect("t2-a", false, Some("undo-t2-a")))
            .expect("t2-a");

        // Stage rev 3, abort, then commit rev 3.
        machine
            .stage(
                &build_doc("cfg-trace", 3, 4096, "full", "hot", r#"["id/2"]"#),
                &set,
            )
            .expect("stage 3a");
        let _aborted = machine.abort_staged();
        machine
            .stage(
                &build_doc("cfg-trace", 3, 4096, "full", "hot", r#"["id/2"]"#),
                &set,
            )
            .expect("stage 3b");
        machine.commit().expect("commit 3");
        machine
            .record_effect(sample_effect("t3-irrev", false, None))
            .expect("t3-irrev");

        let outcome = machine.rollback().expect("rollback 3->2");
        let active = machine.active().expect("active").clone();
        let previous = machine.previous().expect("previous").clone();
        let hwm = machine.highest_committed();
        let count = machine.active_effect_count();
        (active, previous, outcome, hwm, count)
    }

    let first = run_trace();
    let second = run_trace();
    assert_eq!(first, second);

    // Also verify single-depth eviction: rev 3 -> rev 2 rollback does not expose rev 1.
    let (active, previous, outcome, hwm, count) = first;
    assert_eq!(active.revision(), 2);
    assert_eq!(previous.revision(), 3);
    assert_eq!(hwm, Some(3));
    assert_eq!(count, 1);
    assert!(outcome.has_irreversible_effects());
    assert!(!outcome.requires_compensation());
    assert_eq!(outcome.irreversible_effects.len(), 1);
    assert_eq!(outcome.irreversible_effects[0].effect_id, "t3-irrev");
}
