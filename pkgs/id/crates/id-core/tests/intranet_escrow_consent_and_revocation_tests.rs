//! ABI.md drift-audit note (2027-01-01): pure Rust host-side integration test.
//! Verifies `id_core::intranet::{Assertion, ConsentModel, Escrow, EscrowError,
//! EscrowPolicy, PrivacyRule}` and `id_core::boundary::AssuranceLevel` only;
//! defines no `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols, or
//! `roc_init`/`roc_update`/`roc_view` native stdio callbacks.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::boundary::AssuranceLevel;
use id_core::intranet::{Assertion, ConsentModel, Escrow, EscrowError, EscrowPolicy, PrivacyRule};

fn sample_assertion(subject: &str) -> Assertion {
    Assertion {
        subject: subject.to_owned(),
        claim_kind: "residency_attested".to_owned(),
        assurance: AssuranceLevel::OrgAttested,
        issuer: "org-idp".to_owned(),
        recipient: "app-srv".to_owned(),
        opaque_ref: "escrow-ref-001".to_owned(),
    }
}

#[test]
fn escrow_enforces_consent_models_and_revocation() {
    let mut escrow = Escrow::default();
    let assertion = sample_assertion("alice");

    let no_consent = EscrowPolicy {
        consent: None,
        privacy: Vec::new(),
    };
    assert_eq!(
        escrow.proxy_assertion(&no_consent, 1, &assertion, true, 10),
        Err(EscrowError::NoConsentConfigured)
    );
    assert_eq!(escrow.audit(), []);

    let per_use = EscrowPolicy {
        consent: Some(ConsentModel::PerUse),
        privacy: vec![PrivacyRule {
            claim_kind: "residency_attested".to_owned(),
            reader: "auditor".to_owned(),
        }],
    };
    assert!(per_use.value_disclosure_authorized("residency_attested", "auditor"));
    assert!(!per_use.value_disclosure_authorized("residency_attested", "other"));

    assert_eq!(
        escrow.proxy_assertion(&per_use, 1, &assertion, false, 11),
        Err(EscrowError::ConsentRequired)
    );
    let entry = escrow
        .proxy_assertion(&per_use, 1, &assertion, true, 12)
        .expect("approved per-use succeeds");
    assert_eq!(entry.opaque_ref, "escrow-ref-001");
    assert_eq!(escrow.audit_for("alice").len(), 1);
    assert_eq!(escrow.audit_for("bob").len(), 0);

    escrow.revoke("alice");
    assert!(escrow.is_revoked("alice"));
    assert_eq!(
        escrow.proxy_assertion(&per_use, 1, &assertion, true, 13),
        Err(EscrowError::Revoked)
    );
}
