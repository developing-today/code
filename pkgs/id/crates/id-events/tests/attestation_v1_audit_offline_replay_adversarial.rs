//! Defensive offline-replay verification and tamper-rejection tests for
//! `id_events::attestation::v1::audit` (Refs #2039, #4405, #8794).
//!
//! Covers:
//! - Role binding (`AuditorRole::fits`) excluding seated players, non-witnesses
//!   claiming `Witness`, and witnesses or receipt issuers claiming `Independent`.
//! - Honest-scope interval validation (`AuditReport::validate`) across boundary,
//!   reversed, touching, overlapping, and out-of-range sampled divergences.
//! - Signing preconditions (`sign_audit_report`) refusing wrong schema version,
//!   agreement hash mismatch, `match_id` spoofing, `logic_hash` drift, and role
//!   escalation before emitting an `attestation.audit_report` event.
//! - Canonical body decoding (`AuditReport::from_body`) rejecting duplicate JSON
//!   object keys and unknown serde fields across nested enums.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::attestation::v1::audit::{
    AUDIT_REPORT_KIND, AuditReport, AuditReportError, AuditScope, AuditVerdict, AuditorRole,
    CheckpointInterval, Plausibility, sign_audit_report,
};
use id_events::attestation::v1::receipt::WitnessTerms;
use id_events::attestation::v1::{V1SignError, VERSION};
use id_events::attestation::{GenesisAgreement, player_id};
use p2panda_core::{Hash, SigningKey};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

const fn iv(first: u64, last: u64) -> CheckpointInterval {
    CheckpointInterval { first, last }
}

fn fixture_agreement(
    p1: &SigningKey,
    p2: &SigningKey,
    witness: &SigningKey,
    fallback: &SigningKey,
    issuer: &SigningKey,
) -> GenesisAgreement {
    GenesisAgreement {
        game_id: "tic-tac-toe-r122".to_owned(),
        logic_hash: Hash::digest(b"logic-v1-r122"),
        players: [player_id(p1), player_id(p2)],
        witness: Some(player_id(witness)),
        objection_window_secs: 60,
        witness_terms: Some(WitnessTerms {
            fallback: Some(player_id(fallback)),
            fallback_delay_secs: 30,
            receipt_issuer: Some(player_id(issuer)),
            objection_cap_secs: 120,
        }),
    }
}

fn valid_report(
    agreement: &GenesisAgreement,
    role: AuditorRole,
    scope: AuditScope,
    verdict: AuditVerdict,
) -> AuditReport {
    AuditReport {
        version: VERSION,
        role,
        match_id: agreement.game_id.clone(),
        agreement: agreement.agreement_hash().unwrap(),
        transcript: Hash::digest(b"transcript-r122"),
        evidence: vec![Hash::digest(b"claim-p1"), Hash::digest(b"claim-p2")],
        logic_hash: agreement.logic_hash,
        rules: Hash::digest(b"rules-v1-r122"),
        runtime: "x86_64-linux/id-0.1.0".to_owned(),
        tool_version: "match-audit 1.0.0".to_owned(),
        scope,
        verdict,
        plausibility: Some(Plausibility::NoFlags { depth: 4 }),
        metadata: vec![Hash::digest(b"enc-meta-1")],
    }
}

#[test]
fn auditor_role_fits_enforces_seat_witness_and_issuer_separation() {
    let p1 = key(1);
    let p2 = key(2);
    let witness = key(3);
    let fallback = key(4);
    let issuer = key(5);
    let independent = key(6);
    let agreement = fixture_agreement(&p1, &p2, &witness, &fallback, &issuer);

    // Seated players are forbidden from auditing their own match in any role.
    for seated in [&p1, &p2] {
        let id = player_id(seated);
        assert!(!AuditorRole::Witness.fits(&agreement, &id));
        assert!(!AuditorRole::Independent.fits(&agreement, &id));
        assert!(!AuditorRole::Registry.fits(&agreement, &id));
    }

    // Primary and pinned fallback witnesses fit Witness and Registry, never Independent.
    for w in [&witness, &fallback] {
        let id = player_id(w);
        assert!(AuditorRole::Witness.fits(&agreement, &id));
        assert!(!AuditorRole::Independent.fits(&agreement, &id));
        assert!(AuditorRole::Registry.fits(&agreement, &id));
    }

    // Receipt issuer cannot impersonate Witness or Independent.
    let issuer_id = player_id(&issuer);
    assert!(!AuditorRole::Witness.fits(&agreement, &issuer_id));
    assert!(!AuditorRole::Independent.fits(&agreement, &issuer_id));
    assert!(AuditorRole::Registry.fits(&agreement, &issuer_id));

    // Unseated third-party auditor fits Independent and Registry, never Witness.
    let ind_id = player_id(&independent);
    assert!(!AuditorRole::Witness.fits(&agreement, &ind_id));
    assert!(AuditorRole::Independent.fits(&agreement, &ind_id));
    assert!(AuditorRole::Registry.fits(&agreement, &ind_id));
}

#[test]
fn validate_refuses_touching_unsorted_zero_length_and_unbounded_divergences() {
    let p1 = key(11);
    let p2 = key(12);
    let witness = key(13);
    let fallback = key(14);
    let issuer = key(15);
    let agreement = fixture_agreement(&p1, &p2, &witness, &fallback, &issuer);

    // Touching endpoints [0, 5] and [5, 10] share checkpoint 5 and must be rejected.
    let touching = valid_report(
        &agreement,
        AuditorRole::Independent,
        AuditScope::Sampled {
            intervals: vec![iv(0, 5), iv(5, 10)],
        },
        AuditVerdict::Inconclusive {
            reason: "missing witness log".to_owned(),
        },
    );
    assert_eq!(touching.validate(), Err(AuditReportError::BadInterval));

    // Out-of-order disjoint intervals [20, 25], [0, 5] must be rejected.
    let unsorted = valid_report(
        &agreement,
        AuditorRole::Independent,
        AuditScope::Sampled {
            intervals: vec![iv(20, 25), iv(0, 5)],
        },
        AuditVerdict::PartiallyVerified {
            intervals: vec![iv(20, 25), iv(0, 5)],
        },
    );
    assert_eq!(unsorted.validate(), Err(AuditReportError::BadInterval));

    // Single-point interval [7, 7] is well-formed (first == last).
    let singleton = valid_report(
        &agreement,
        AuditorRole::Independent,
        AuditScope::Sampled {
            intervals: vec![iv(7, 7)],
        },
        AuditVerdict::PartiallyVerified {
            intervals: vec![iv(7, 7)],
        },
    );
    assert_eq!(singleton.validate(), Ok(()));

    // Sampled ReplayDiverges with reversed interval fails BadInterval before coverage check.
    let reversed_div = valid_report(
        &agreement,
        AuditorRole::Independent,
        AuditScope::Sampled {
            intervals: vec![iv(0, 20)],
        },
        AuditVerdict::ReplayDiverges {
            interval: iv(12, 8),
        },
    );
    assert_eq!(reversed_div.validate(), Err(AuditReportError::BadInterval));

    // Sampled ReplayDiverges straddling the gap between [0, 9] and [20, 29] is refused.
    let gap_div = valid_report(
        &agreement,
        AuditorRole::Independent,
        AuditScope::Sampled {
            intervals: vec![iv(0, 9), iv(20, 29)],
        },
        AuditVerdict::ReplayDiverges {
            interval: iv(10, 19),
        },
    );
    assert_eq!(gap_div.validate(), Err(AuditReportError::IntervalsDiffer));

    // Version 0 downgrade must be rejected.
    let mut downgrade = valid_report(
        &agreement,
        AuditorRole::Independent,
        AuditScope::FullHistory,
        AuditVerdict::ResultConfirmed,
    );
    downgrade.version = 0;
    assert_eq!(downgrade.validate(), Err(AuditReportError::WrongVersion));
}

#[test]
fn sign_audit_report_rejects_spoofed_agreement_match_id_logic_and_roles() {
    let p1 = key(21);
    let p2 = key(22);
    let witness = key(23);
    let fallback = key(24);
    let issuer = key(25);
    let independent = key(26);
    let agreement = fixture_agreement(&p1, &p2, &witness, &fallback, &issuer);

    let base = valid_report(
        &agreement,
        AuditorRole::Independent,
        AuditScope::FullHistory,
        AuditVerdict::ResultConfirmed,
    );

    // 1. Valid independent signing succeeds and preserves canonical body + dependencies.
    let event = sign_audit_report(&independent, 0, None, &agreement, &base, Vec::new()).unwrap();
    assert_eq!(event.header.extensions.kind, AUDIT_REPORT_KIND);
    // The signed event carries no body on current main: the header commits
    // to the body's BLAKE3 hash and size (chain::sign).
    let raw_body = base.body().unwrap();
    assert_eq!(event.header.payload_hash, Some(Hash::digest(&raw_body)));
    assert_eq!(event.header.payload_size, raw_body.len() as u32);
    let decoded = AuditReport::from_body(&raw_body).unwrap();
    assert_eq!(decoded, base);
    assert_eq!(decoded.dependencies().len(), 4);
    assert_eq!(decoded.dependencies()[0], base.transcript);

    // 2. Agreement hash mismatch -> WrongAgreement.
    let mut wrong_ag = base.clone();
    wrong_ag.agreement = Hash::digest(b"different-agreement");
    assert!(matches!(
        sign_audit_report(&independent, 0, None, &agreement, &wrong_ag, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    // 3. Match ID spoofing with matching agreement hash -> WrongAgreement.
    let mut wrong_match = base.clone();
    wrong_match.match_id = "spoofed-game-id".to_owned();
    assert!(matches!(
        sign_audit_report(&independent, 0, None, &agreement, &wrong_match, Vec::new()),
        Err(V1SignError::WrongAgreement)
    ));

    // 4. Logic hash mismatch -> WrongLogic.
    let mut wrong_logic = base.clone();
    wrong_logic.logic_hash = Hash::digest(b"tampered-logic");
    assert!(matches!(
        sign_audit_report(&independent, 0, None, &agreement, &wrong_logic, Vec::new()),
        Err(V1SignError::WrongLogic)
    ));

    // 5. Seated player attempting to sign -> WrongRole.
    assert!(matches!(
        sign_audit_report(&p1, 0, None, &agreement, &base, Vec::new()),
        Err(V1SignError::WrongRole)
    ));

    // 6. Witness attempting to sign as Independent -> WrongRole.
    assert!(matches!(
        sign_audit_report(&witness, 0, None, &agreement, &base, Vec::new()),
        Err(V1SignError::WrongRole)
    ));

    // 7. Receipt issuer attempting to sign as Independent -> WrongRole.
    assert!(matches!(
        sign_audit_report(&issuer, 0, None, &agreement, &base, Vec::new()),
        Err(V1SignError::WrongRole)
    ));

    // 8. Independent attempting to sign as Witness -> WrongRole.
    let mut as_witness = base.clone();
    as_witness.role = AuditorRole::Witness;
    assert!(matches!(
        sign_audit_report(&independent, 0, None, &agreement, &as_witness, Vec::new()),
        Err(V1SignError::WrongRole)
    ));

    // 9. Pinned fallback witness signing as Witness -> Ok.
    assert!(sign_audit_report(&fallback, 0, None, &agreement, &as_witness, Vec::new()).is_ok());

    // 10. Honest-scope violation fails with InvalidAudit before signing.
    let mut bad_scope = base;
    bad_scope.scope = AuditScope::Sampled {
        intervals: vec![iv(0, 9)],
    };
    assert!(matches!(
        sign_audit_report(&independent, 0, None, &agreement, &bad_scope, Vec::new()),
        Err(V1SignError::InvalidAudit(
            AuditReportError::SampledConfirmation
        ))
    ));
}

#[test]
fn from_body_rejects_duplicate_keys_and_smuggled_fields_in_nested_variants() {
    let p1 = key(31);
    let p2 = key(32);
    let witness = key(33);
    let fallback = key(34);
    let issuer = key(35);
    let agreement = fixture_agreement(&p1, &p2, &witness, &fallback, &issuer);

    let rep = valid_report(
        &agreement,
        AuditorRole::Registry,
        AuditScope::Sampled {
            intervals: vec![iv(0, 4)],
        },
        AuditVerdict::ReplayDiverges { interval: iv(1, 3) },
    );
    let canonical = rep.body().unwrap();
    assert_eq!(AuditReport::from_body(&canonical).unwrap(), rep);

    // Top-level duplicate key smuggling (`role`).
    let mut dup_role = br#"{"role":"witness","#.to_vec();
    dup_role.extend_from_slice(&canonical[1..]);
    let err = AuditReport::from_body(&dup_role).unwrap_err();
    assert!(err.to_string().contains("role"), "{err}");

    // Unknown field smuggled inside nested `verdict` object.
    let mut val = serde_json::to_value(&rep).unwrap();
    val["verdict"]
        .as_object_mut()
        .unwrap()
        .insert("bypass".to_owned(), serde_json::json!(true));
    let tampered = serde_json::to_vec(&val).unwrap();
    assert!(AuditReport::from_body(&tampered).is_err());

    // Unknown field smuggled inside nested `plausibility` object.
    let mut val2 = serde_json::to_value(&rep).unwrap();
    val2["plausibility"]
        .as_object_mut()
        .unwrap()
        .insert("override_flags".to_owned(), serde_json::json!([]));
    let tampered2 = serde_json::to_vec(&val2).unwrap();
    assert!(AuditReport::from_body(&tampered2).is_err());
}
