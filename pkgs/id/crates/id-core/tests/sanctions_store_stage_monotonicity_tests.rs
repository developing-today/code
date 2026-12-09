#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use std::collections::BTreeSet;
use ed25519_dalek::SigningKey;
use id_core::boundary::EnforcementPoint;
use id_core::sanctions::{ListSource, ListVersion, SanctionsBoundary, SanctionsEntry};
use id_core::sanctions_store::sign_list;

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
fn stage_enforces_monotonic_unique_versions_and_remains_inert() {
    let key = supplier_key(1);
    let mut store = ListVersionStore::new();

    let v2 = signed_version(&key, "list-a", 2, 100, vec![country("CU")]);
    store.stage(v2.clone()).unwrap();
    assert_eq!(store.state_of("list-a", 2), Some(ListVersionState::Staged));
    assert!(store.active_version("list-a", 200).is_none());
    assert_eq!(store.version("list-a", 2).unwrap().version, 2);

    assert_eq!(
        store.stage(v2),
        Err(ListStoreError::DuplicateVersion {
            id: "list-a".into(),
            version: 2,
        })
    );

    let v1 = signed_version(&key, "list-a", 1, 50, vec![]);
    assert_eq!(
        store.stage(v1),
        Err(ListStoreError::NonMonotoneVersion {
            id: "list-a".into(),
            version: 1,
            highest: 2,
        })
    );
}
