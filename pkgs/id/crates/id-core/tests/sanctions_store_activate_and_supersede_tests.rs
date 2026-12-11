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
use id_core::sanctions_store::{ListStoreError, ListVersionState, ListVersionStore};

#[test]
fn activate_requires_validated_and_supersedes_prior_version() {
    let key = supplier_key(4);
    let mut store = ListVersionStore::new();

    store
        .stage(signed_version(&key, "l1", 1, 100, vec![country("CU")]))
        .unwrap();
    assert_eq!(
        store.activate("l1", 1, 100),
        Err(ListStoreError::WrongState {
            id: "l1".into(),
            version: 1,
            expected: ListVersionState::Validated,
            actual: ListVersionState::Staged,
        })
    );

    store.validate("l1", 1, &key.verifying_key()).unwrap();
    store.activate("l1", 1, 105).unwrap();
    assert_eq!(store.state_of("l1", 1), Some(ListVersionState::Activated));
    assert_eq!(store.active_version("l1", 150).unwrap().version, 1);

    // Stage, validate, and activate v2 with effective_from = 300.
    store
        .stage(signed_version(&key, "l1", 2, 300, vec![country("IR")]))
        .unwrap();
    store.validate("l1", 2, &key.verifying_key()).unwrap();
    store.activate("l1", 2, 250).unwrap();

    assert_eq!(store.state_of("l1", 1), Some(ListVersionState::Superseded));
    assert_eq!(store.state_of("l1", 2), Some(ListVersionState::Activated));
    assert_eq!(store.version("l1", 1).unwrap().effective_to, Some(300));

    // At t=299, v1 is still active; at t=300, v2 takes over.
    assert_eq!(store.active_version("l1", 299).unwrap().version, 1);
    assert_eq!(store.active_version("l1", 300).unwrap().version, 2);
}
