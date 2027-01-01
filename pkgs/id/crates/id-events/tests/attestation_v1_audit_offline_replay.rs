//! Defensive offline-replay verification tests for `id_events::attestation::v1::audit`.
//!
//! Covers honest-scope validation (`AuditReport::validate`), interval ordering
//! and overlap rejection, duplicate JSON key refusal (`#8794`) and closed-schema
//! `deny_unknown_fields`, `AuditorRole::fits` conflict-of-interest checks,
//! `sign_audit_report` authorization gates, and deterministic `dependencies()`
//! ordering (`Refs #2039`, `Refs #8794`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::attestation::v1::audit::{
    AUDIT_REPORT_KIND, AuditReport, AuditReportError, AuditScope, AuditVerdict, AuditorRole,
    CheckpointInterval, Plausibility, sign_audit_report,
};
use id_events::attestation::v1::receipt::WitnessTerms;
use id_events::attestation::v1::{V1SignError, VERSION};
use id_events::attestation::{GenesisAgreement, PlayerId, player_id};
use p2panda_core::{Hash, SigningKey};

fn h(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pid(seed: u8) -> PlayerId {
    player_id(&key(seed))
}

fn mk_agreement() -> GenesisAgreement {
    GenesisAgreement {
        game_id: "audit-offline-replay".to_owned(),
        logic_hash: h("logic-v1"),
        players: [pid(1), pid(2)],
        witness: Some(pid(3)),
        objection_window_secs: 3600,
        witness_terms: Some(WitnessTerms {
            fallback: Some(pid(4)),
            fallback_delay_secs: 600,
            receipt_issuer: Some(pid(5)),
            objection_cap_secs: 7200,
        }),
    }
}

fn mk_report(
    agreement: &GenesisAgreement,
    scope: AuditScope,
    verdict: AuditVerdict,
) -> AuditReport {
    AuditReport {
        version: VERSION,
        role: AuditorRole::Independent,
        match_id: agreement.game_id.clone(),
        agreement: agreement.agreement_hash().expect("agreement hash"),
        transcript: h("transcript-root"),
        evidence: vec![h("claim-1"), h("claim-2")],
        logic_hash: agreement.logic_hash,
        rules: h("rules-v1"),
        runtime: "x86_64-linux".to_owned(),
        tool_version: "match-audit 1.0".to_owned(),
        scope,
        verdict,
        plausibility: Some(Plausibility::NoFlags { depth: 2 }),
        metadata: vec![h("meta-1")],
    }
}

#[test]
fn validate_enforces_honest_scope_and_version_invariants() {
    let ag = mk_agreement();

    let mut wrong_ver = mk_report(&ag, AuditScope::FullHistory, AuditVerdict::ResultConfirmed);
    wrong_ver.version = VERSION + 1;
    assert_eq!(wrong_ver.validate(), Err(AuditReportError::WrongVersion));

    let sampled_confirm = mk_report(
        &ag,
        AuditScope::Sampled {
            intervals: vec![CheckpointInterval { first: 0, last: 5 }],
        },
        AuditVerdict::ResultConfirmed,
    );
    assert_eq!(
        sampled_confirm.validate(),
        Err(AuditReportError::SampledConfirmation)
    );

    let full_partial = mk_report(
        &ag,
        AuditScope::FullHistory,
        AuditVerdict::PartiallyVerified {
            intervals: vec![CheckpointInterval { first: 0, last: 5 }],
        },
    );
    assert_eq!(
        full_partial.validate(),
        Err(AuditReportError::FullHistoryPartial)
    );

    let mismatched_partial = mk_report(
        &ag,
        AuditScope::Sampled {
            intervals: vec![CheckpointInterval { first: 0, last: 5 }],
        },
        AuditVerdict::PartiallyVerified {
            intervals: vec![CheckpointInterval { first: 0, last: 6 }],
        },
    );
    assert_eq!(
        mismatched_partial.validate(),
        Err(AuditReportError::IntervalsDiffer)
    );

    let uncovered_diverge = mk_report(
        &ag,
        AuditScope::Sampled {
            intervals: vec![CheckpointInterval { first: 0, last: 5 }],
        },
        AuditVerdict::ReplayDiverges {
            interval: CheckpointInterval { first: 4, last: 6 },
        },
    );
    assert_eq!(
        uncovered_diverge.validate(),
        Err(AuditReportError::IntervalsDiffer)
    );

    let covered_diverge = mk_report(
        &ag,
        AuditScope::Sampled {
            intervals: vec![CheckpointInterval { first: 0, last: 5 }],
        },
        AuditVerdict::ReplayDiverges {
            interval: CheckpointInterval { first: 2, last: 4 },
        },
    );
    assert!(covered_diverge.validate().is_ok());
}

#[test]
fn validate_rejects_empty_reversed_touching_and_unsorted_intervals() {
    let ag = mk_agreement();
    let bad_lists = vec![
        vec![],
        vec![CheckpointInterval { first: 5, last: 4 }],
        vec![
            CheckpointInterval { first: 0, last: 5 },
            CheckpointInterval { first: 5, last: 9 },
        ],
        vec![
            CheckpointInterval { first: 0, last: 6 },
            CheckpointInterval { first: 4, last: 8 },
        ],
        vec![
            CheckpointInterval {
                first: 10,
                last: 12,
            },
            CheckpointInterval { first: 0, last: 5 },
        ],
    ];

    for intervals in bad_lists {
        let rep = mk_report(
            &ag,
            AuditScope::Sampled {
                intervals: intervals.clone(),
            },
            AuditVerdict::PartiallyVerified { intervals },
        );
        assert_eq!(rep.validate(), Err(AuditReportError::BadInterval));
    }

    let reversed_full_diverge = mk_report(
        &ag,
        AuditScope::FullHistory,
        AuditVerdict::ReplayDiverges {
            interval: CheckpointInterval { first: 9, last: 8 },
        },
    );
    assert_eq!(
        reversed_full_diverge.validate(),
        Err(AuditReportError::BadInterval)
    );
}

#[test]
fn from_body_rejects_duplicate_json_keys_and_unknown_fields() {
    let ag = mk_agreement();
    let rep = mk_report(&ag, AuditScope::FullHistory, AuditVerdict::ResultConfirmed);
    let raw = String::from_utf8(rep.body().expect("encode report")).expect("utf8");
    let decoded = AuditReport::from_body(raw.as_bytes()).expect("roundtrip decode");
    assert_eq!(decoded, rep);

    let dup_key = raw.replacen("\"version\":1", "\"version\":1,\"version\":1", 1);
    assert!(AuditReport::from_body(dup_key.as_bytes()).is_err());

    let unknown_field = raw.replacen("\"version\":1", "\"version\":1,\"injected\":true", 1);
    assert!(AuditReport::from_body(unknown_field.as_bytes()).is_err());
}

#[test]
fn auditor_role_fits_enforces_seated_player_witness_and_issuer_boundaries() {
    let ag = mk_agreement();

    for seated in [pid(1), pid(2)] {
        assert!(!AuditorRole::Witness.fits(&ag, &seated));
        assert!(!AuditorRole::Independent.fits(&ag, &seated));
        assert!(!AuditorRole::Registry.fits(&ag, &seated));
    }

    for witness_or_fallback in [pid(3), pid(4)] {
        assert!(AuditorRole::Witness.fits(&ag, &witness_or_fallback));
        assert!(!AuditorRole::Independent.fits(&ag, &witness_or_fallback));
        assert!(AuditorRole::Registry.fits(&ag, &witness_or_fallback));
    }

    let issuer = pid(5);
    assert!(!AuditorRole::Witness.fits(&ag, &issuer));
    assert!(!AuditorRole::Independent.fits(&ag, &issuer));
    assert!(AuditorRole::Registry.fits(&ag, &issuer));

    let outsider = pid(9);
    assert!(!AuditorRole::Witness.fits(&ag, &outsider));
    assert!(AuditorRole::Independent.fits(&ag, &outsider));
    assert!(AuditorRole::Registry.fits(&ag, &outsider));
}

#[test]
fn sign_audit_report_rejects_wrong_agreement_logic_role_and_invalid_scope() {
    let ag = mk_agreement();
    let outsider_key = key(9);
    let player_key = key(1);

    let valid = mk_report(&ag, AuditScope::FullHistory, AuditVerdict::ResultConfirmed);
    let event = sign_audit_report(&outsider_key, 0, None, &ag, &valid, Vec::new())
        .expect("sign valid report");
    assert_eq!(event.header.extensions.kind, AUDIT_REPORT_KIND);
    // The signed event carries no body on current main: the header commits
    // to the body's BLAKE3 hash and size (chain::sign). The body itself is
    // the report's canonical encoding, which must round-trip.
    let body = valid.body().expect("encode report");
    let parsed = AuditReport::from_body(&body).expect("decode signed body");
    assert_eq!(parsed, valid);
    assert_eq!(event.header.payload_hash, Some(Hash::digest(&body)));
    assert_eq!(
        event.header.payload_size,
        u32::try_from(body.len()).expect("body fits in u32")
    );

    let mut wrong_match = valid.clone();
    wrong_match.match_id = "other-game".to_owned();
    assert!(matches!(
        sign_audit_report(&outsider_key, 0, None, &ag, &wrong_match, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    let mut wrong_logic = valid.clone();
    wrong_logic.logic_hash = h("logic-v2");
    assert!(matches!(
        sign_audit_report(&outsider_key, 0, None, &ag, &wrong_logic, Vec::new()),
        Err(V1SignError::WrongLogic)
    ));

    assert!(matches!(
        sign_audit_report(&player_key, 0, None, &ag, &valid, Vec::new()),
        Err(V1SignError::WrongRole)
    ));

    let bad_scope = mk_report(
        &ag,
        AuditScope::Sampled {
            intervals: vec![CheckpointInterval { first: 0, last: 1 }],
        },
        AuditVerdict::ResultConfirmed,
    );
    assert!(matches!(
        sign_audit_report(&outsider_key, 0, None, &ag, &bad_scope, Vec::new()),
        Err(V1SignError::InvalidAudit(
            AuditReportError::SampledConfirmation
        ))
    ));
}

#[test]
fn dependencies_returns_transcript_evidence_and_metadata_in_order() {
    let ag = mk_agreement();
    let rep = mk_report(&ag, AuditScope::FullHistory, AuditVerdict::ResultConfirmed);
    assert_eq!(
        rep.dependencies(),
        vec![
            h("transcript-root"),
            h("claim-1"),
            h("claim-2"),
            h("meta-1"),
        ]
    );
}
