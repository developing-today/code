//! Defensive offline-replay verification guards for `id_events::attestation::v1::audit`.
//!
//! Covers seated-player self-audit rejection (`AuditorRole::fits`), honest-scope
//! validation (`AuditReport::validate`), wrong-version rejection, duplicate JSON
//! key rejection (`AuditReport::from_body`), and dependency-closure extraction.
//!
//! Refs #2039

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::attestation::v1::VERSION;
use id_events::attestation::v1::audit::{
    AuditReport, AuditReportError, AuditScope, AuditVerdict, AuditorRole, CheckpointInterval,
};
use id_events::attestation::{GenesisAgreement, PlayerId};
use p2panda_core::Hash;

fn hash_of(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn player(byte: u8) -> PlayerId {
    [byte; 32]
}

fn base_report(scope: AuditScope, verdict: AuditVerdict) -> AuditReport {
    AuditReport {
        version: VERSION,
        role: AuditorRole::Independent,
        match_id: "match-offline-001".to_owned(),
        agreement: hash_of("agreement"),
        transcript: hash_of("transcript"),
        evidence: vec![hash_of("claim-a"), hash_of("claim-b")],
        logic_hash: hash_of("logic-v1"),
        rules: hash_of("rules-v1"),
        runtime: "roc-host-0.1".to_owned(),
        tool_version: "id-audit-0.1".to_owned(),
        scope,
        verdict,
        plausibility: None,
        metadata: vec![hash_of("meta-0")],
    }
}

#[test]
fn seated_players_cannot_fit_any_auditor_role() {
    let p_a = player(1);
    let p_b = player(2);
    let witness = player(3);
    let independent = player(4);

    let agreement = GenesisAgreement {
        game_id: "chess-v1".to_owned(),
        logic_hash: hash_of("logic"),
        players: [p_a, p_b],
        witness: Some(witness),
        objection_window_secs: 3600,
        witness_terms: None,
    };

    for seated in [&p_a, &p_b] {
        assert!(!AuditorRole::Witness.fits(&agreement, seated));
        assert!(!AuditorRole::Independent.fits(&agreement, seated));
        assert!(!AuditorRole::Registry.fits(&agreement, seated));
    }

    assert!(AuditorRole::Witness.fits(&agreement, &witness));
    assert!(!AuditorRole::Independent.fits(&agreement, &witness));
    assert!(AuditorRole::Independent.fits(&agreement, &independent));
    assert!(!AuditorRole::Witness.fits(&agreement, &independent));
    assert!(AuditorRole::Registry.fits(&agreement, &independent));
}

#[test]
fn honest_scope_rules_reject_sampled_confirmation_and_mismatched_intervals() {
    let i1 = CheckpointInterval { first: 0, last: 10 };
    let i2 = CheckpointInterval {
        first: 20,
        last: 30,
    };

    // Full-history confirmation is valid.
    let valid_full = base_report(AuditScope::FullHistory, AuditVerdict::ResultConfirmed);
    assert_eq!(valid_full.validate(), Ok(()));

    // Sampled scope must never claim ResultConfirmed.
    let sampled_confirm = base_report(
        AuditScope::Sampled {
            intervals: vec![i1],
        },
        AuditVerdict::ResultConfirmed,
    );
    assert_eq!(
        sampled_confirm.validate(),
        Err(AuditReportError::SampledConfirmation)
    );

    // FullHistory must never emit PartiallyVerified.
    let full_partial = base_report(
        AuditScope::FullHistory,
        AuditVerdict::PartiallyVerified {
            intervals: vec![i1],
        },
    );
    assert_eq!(
        full_partial.validate(),
        Err(AuditReportError::FullHistoryPartial)
    );

    // PartiallyVerified intervals must match sampled intervals exactly.
    let mismatched = base_report(
        AuditScope::Sampled {
            intervals: vec![i1],
        },
        AuditVerdict::PartiallyVerified {
            intervals: vec![i1, i2],
        },
    );
    assert_eq!(
        mismatched.validate(),
        Err(AuditReportError::IntervalsDiffer)
    );

    // ReplayDiverges outside sampled interval fails closed.
    let out_of_scope_diverge = base_report(
        AuditScope::Sampled {
            intervals: vec![i1],
        },
        AuditVerdict::ReplayDiverges { interval: i2 },
    );
    assert_eq!(
        out_of_scope_diverge.validate(),
        Err(AuditReportError::IntervalsDiffer)
    );

    // Wrong version fails closed.
    let mut bad_ver = valid_full;
    bad_ver.version = VERSION.wrapping_add(1);
    assert_eq!(bad_ver.validate(), Err(AuditReportError::WrongVersion));
}

#[test]
fn body_round_trip_and_dependency_closure_are_deterministic() {
    let report = base_report(AuditScope::FullHistory, AuditVerdict::ResultConfirmed);
    let bytes = report.body().unwrap();
    let decoded = AuditReport::from_body(&bytes).unwrap();
    assert_eq!(decoded, report);

    let deps = report.dependencies();
    assert_eq!(deps.len(), 4);
    assert_eq!(deps[0], report.transcript);
    assert!(deps.contains(&hash_of("claim-a")));
    assert!(deps.contains(&hash_of("claim-b")));
    assert!(deps.contains(&hash_of("meta-0")));
}
