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
use id_core::sanctions_store::{ListStoreError, ListVersionStore};

#[test]
fn store_save_load_roundtrips_and_reports_io_and_codec_errors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sanctions_store.json");
    let key = supplier_key(6);

    let mut store = ListVersionStore::new();
    store
        .stage(signed_version(&key, "persist", 1, 100, vec![country("CU")]))
        .unwrap();
    store.validate("persist", 1, &key.verifying_key()).unwrap();
    store.activate("persist", 1, 100).unwrap();
    store
        .stage(signed_version(&key, "persist", 2, 200, vec![country("IR")]))
        .unwrap();

    store.save(&path).unwrap();
    let loaded = ListVersionStore::load(&path).unwrap();
    assert_eq!(loaded, store);

    let missing = dir.path().join("does_not_exist.json");
    assert!(matches!(
        ListVersionStore::load(&missing),
        Err(ListStoreError::Io(_))
    ));

    let corrupt = dir.path().join("corrupt.json");
    std::fs::write(&corrupt, b"{not valid json").unwrap();
    assert!(matches!(
        ListVersionStore::load(&corrupt),
        Err(ListStoreError::Codec(_))
    ));
}
