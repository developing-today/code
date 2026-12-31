//! Integration tests for `id_caps::cap_agreement` BLAKE3 session agreement
//! integrity, peer confirmation, tamper detection, and live inspection (Refs #12921).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::{
    AgreementVerificationError, InspectionError, SESSION_AGREEMENT_SCHEMA_VERSION,
    SessionAgreementError, SessionCapInspection, SessionCapabilityAgreement,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    OptionalClause, evaluate_requirements,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn pure_satisfied_outcome(release_digest: &str) -> EvalOutcome {
    let empty_offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &denied,
        release_digest,
    };
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: vec![OptionalClause {
            id: String::from("optional-probe"),
            expr: CapExpr::atom("RegistryProbe"),
            degrade_note: Some(String::from("offline fallback")),
        }],
    };
    evaluate_requirements(&doc, &ctx)
}

#[test]
fn from_outcome_rejects_empty_identifiers_and_unsatisfied_outcomes() {
    let ok = pure_satisfied_outcome("sha256:rel-1");
    assert_eq!(
        SessionCapabilityAgreement::from_outcome(
            "   ",
            "sha256:rel-1",
            "android",
            &ok,
            vec![],
            None,
            1
        ),
        Err(SessionAgreementError::EmptyField { field: "world_id" })
    );
    assert_eq!(
        SessionCapabilityAgreement::from_outcome("world-1", "", "android", &ok, vec![], None, 1),
        Err(SessionAgreementError::EmptyField {
            field: "release_digest",
        })
    );
    assert_eq!(
        SessionCapabilityAgreement::from_outcome(
            "world-1",
            "sha256:rel-1",
            " ",
            &ok,
            vec![],
            None,
            1
        ),
        Err(SessionAgreementError::EmptyField {
            field: "client_platform",
        })
    );

    let empty_offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &denied,
        release_digest: "sha256:rel-1",
    };
    let bad_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AnyOf(Vec::new()),
        optional: Vec::new(),
    };
    let unsatisfied = evaluate_requirements(&bad_doc, &ctx);
    assert!(matches!(
        SessionCapabilityAgreement::from_outcome(
            "world-1",
            "sha256:rel-1",
            "linux",
            &unsatisfied,
            vec![],
            None,
            1
        ),
        Err(SessionAgreementError::Unsatisfied(_))
    ));
}

#[test]
fn agreement_canonicalizes_specializations_verifies_integrity_and_detects_tampering()
-> Result<(), SessionAgreementError> {
    let ok = pure_satisfied_outcome("sha256:rel-2");
    let local = SessionCapabilityAgreement::from_outcome(
        "world-core",
        "sha256:rel-2",
        "roc-desktop",
        &ok,
        vec![
            String::from("spec-b"),
            String::from("spec-a"),
            String::from("spec-a"),
        ],
        Some([7u8; 32]),
        42,
    )?;

    assert_eq!(local.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
    assert_eq!(
        local.active_specializations,
        vec![String::from("spec-a"), String::from("spec-b")]
    );
    assert_eq!(local.agreement_hash, local.compute_hash());
    assert_eq!(local.agreement_hash_hex().len(), 64);
    assert_eq!(local.absent_optionals().len(), 1);
    assert!(local.granted_optionals().is_empty());
    assert_eq!(local.verify_integrity(), Ok(()));

    let peer_same = SessionCapabilityAgreement::from_outcome(
        "world-core",
        "sha256:rel-2",
        "roc-desktop",
        &ok,
        vec![String::from("spec-a"), String::from("spec-b")],
        Some([7u8; 32]),
        42,
    )?;
    assert_eq!(local.matches_peer(&peer_same), Ok(()));

    let peer_diff_seq = SessionCapabilityAgreement::from_outcome(
        "world-core",
        "sha256:rel-2",
        "roc-desktop",
        &ok,
        vec![String::from("spec-a"), String::from("spec-b")],
        Some([7u8; 32]),
        43,
    )?;
    assert!(matches!(
        local.matches_peer(&peer_diff_seq),
        Err(AgreementVerificationError::PeerMismatch { .. })
    ));

    let mut bad_schema = local.clone();
    bad_schema.schema_version = SESSION_AGREEMENT_SCHEMA_VERSION + 1;
    assert_eq!(
        bad_schema.verify_integrity(),
        Err(AgreementVerificationError::UnsupportedSchemaVersion {
            found: SESSION_AGREEMENT_SCHEMA_VERSION + 1,
        })
    );

    let mut tampered = local.clone();
    tampered.agreed_at_seq = 999;
    assert!(matches!(
        tampered.verify_integrity(),
        Err(AgreementVerificationError::DigestMismatch { .. })
    ));

    let mut uncanonical = local;
    uncanonical.active_specializations = vec![String::from("spec-b"), String::from("spec-a")];
    assert_eq!(
        uncanonical.verify_integrity(),
        Err(AgreementVerificationError::UncanonicalSpecializations)
    );
    Ok(())
}

#[test]
fn session_cap_inspection_rejects_ungranted_capability_invocations()
-> Result<(), SessionAgreementError> {
    let ok = pure_satisfied_outcome("sha256:rel-3");
    let agreement = SessionCapabilityAgreement::from_outcome(
        "world-inspect",
        "sha256:rel-3",
        "android",
        &ok,
        vec![],
        None,
        10,
    )?;

    let clean = SessionCapInspection {
        agreement: agreement.clone(),
        invocation_counts: BTreeMap::new(),
    };
    assert_eq!(clean.verify(), Ok(()));

    let mut counts = BTreeMap::new();
    counts.insert(String::from("UnregisteredCap"), 3);
    let violated = SessionCapInspection {
        agreement,
        invocation_counts: counts,
    };
    assert_eq!(
        violated.verify(),
        Err(InspectionError::UngrantedCapabilityInvoked {
            cap: String::from("UnregisteredCap"),
        })
    );
    Ok(())
}
