#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::SigningKey;
use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{ListSource, ListVersion, SanctionsBoundary, SanctionsEntry};
use id_core::sanctions_store::sign_list;
use std::collections::BTreeSet;

fn supplier_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_version(
    key: &SigningKey,
    id: &str,
    version: u64,
    effective_from: u64,
    entries: Vec<SanctionsEntry>,
) -> ListVersion {
    let mut lv = ListVersion {
        id: id.to_string(),
        version,
        source: ListSource::OperatorSupplied {
            derivation: "operator fixture".to_string(),
        },
        effective_from,
        effective_to: None,
        entries,
        signature: String::new(),
    };
    lv.signature = sign_list(key, &lv);
    lv
}

fn country(code: &str) -> SanctionsEntry {
    SanctionsEntry::Country {
        code: code.to_string(),
    }
}

fn store_boundary(id: &str) -> SanctionsBoundary {
    SanctionsBoundary::new(
        id.to_string(),
        BTreeSet::from([EnforcementPoint::AccountCreation, EnforcementPoint::Login]),
        "appeal@example.org".to_string(),
    )
    .unwrap()
}
use id_core::sanctions::DecisionOutcome;
use id_core::sanctions_store::{ListStoreError, ListVersionStore};

#[test]
fn evaluate_active_requires_active_version_and_stamps_version_ref() {
    let key = supplier_key(5);
    let mut store = ListVersionStore::new();
    let boundary = store_boundary("live-list");

    assert_eq!(
        store.evaluate_active(
            &boundary,
            EnforcementPoint::Login,
            Some("CU"),
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
            150
        ),
        Err(ListStoreError::NoActiveVersion {
            id: "live-list".into(),
        })
    );

    store
        .stage(signed_version(
            &key,
            "live-list",
            1,
            100,
            vec![country("CU")],
        ))
        .unwrap();
    store
        .validate("live-list", 1, &key.verifying_key())
        .unwrap();
    store.activate("live-list", 1, 100).unwrap();

    let decision = store
        .evaluate_active(
            &boundary,
            EnforcementPoint::AccountCreation,
            Some("CU"),
            &BTreeSet::new(),
            &BTreeSet::new(),
            false,
            150,
        )
        .unwrap();
    assert_eq!(decision.outcome, DecisionOutcome::Deny);
    assert_eq!(decision.list.id, "live-list");
    assert_eq!(decision.list.version, 1);
}
