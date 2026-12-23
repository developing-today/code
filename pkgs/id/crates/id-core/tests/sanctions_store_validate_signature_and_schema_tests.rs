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
fn validate_checks_schema_signature_and_records_entry_delta() {
    let key = supplier_key(2);
    let other = supplier_key(3);
    let mut store = ListVersionStore::new();

    // Duplicate entry key fails Schema and remains Staged.
    let dup = signed_version(&key, "bad-dup", 1, 100, vec![country("CU"), country("CU")]);
    store.stage(dup).unwrap();
    assert!(matches!(
        store.validate("bad-dup", 1, &key.verifying_key()),
        Err(ListStoreError::Schema { .. })
    ));
    assert_eq!(store.state_of("bad-dup", 1), Some(ListVersionState::Staged));

    // Malformed signature fails MalformedSignature.
    let mut mal = signed_version(&key, "bad-sig", 1, 100, vec![country("CU")]);
    mal.signature = "not-128-hex".into();
    store.stage(mal).unwrap();
    assert_eq!(
        store.validate("bad-sig", 1, &key.verifying_key()),
        Err(ListStoreError::MalformedSignature {
            id: "bad-sig".into(),
            version: 1,
        })
    );

    // Wrong supplier key fails BadSignature.
    let v1 = signed_version(&key, "good", 1, 100, vec![country("CU")]);
    store.stage(v1).unwrap();
    assert_eq!(
        store.validate("good", 1, &other.verifying_key()),
        Err(ListStoreError::BadSignature {
            id: "good".into(),
            version: 1,
        })
    );

    // Correct supplier key validates and records delta.
    let r1 = store.validate("good", 1, &key.verifying_key()).unwrap();
    assert_eq!(r1.previous_version, None);
    assert_eq!(r1.entry_count_delta, 1);

    let v2 = signed_version(
        &key,
        "good",
        2,
        200,
        vec![country("CU"), country("IR"), country("KP")],
    );
    store.stage(v2).unwrap();
    let r2 = store.validate("good", 2, &key.verifying_key()).unwrap();
    assert_eq!(r2.previous_version, Some(1));
    assert_eq!(r2.entry_count_delta, 2);
}
