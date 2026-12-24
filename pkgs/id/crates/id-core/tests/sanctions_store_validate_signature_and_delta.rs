#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_core::sanctions::{ListSource, ListVersion, SanctionsEntry};
use id_core::sanctions_store::{ListVersionState, ListVersionStore, sign_list};

fn signed(key: &SigningKey, version: u64, codes: &[&str]) -> ListVersion {
    let mut list = ListVersion {
        id: String::from("op-list"),
        version,
        source: ListSource::shipped(),
        effective_from: version * 100,
        effective_to: None,
        entries: codes
            .iter()
            .map(|c| SanctionsEntry::Country {
                code: (*c).to_owned(),
            })
            .collect(),
        signature: String::new(),
    };
    list.signature = sign_list(key, &list);
    list
}

#[test]
fn validate_verifies_signature_and_records_deltas() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let vk = key.verifying_key();
    let mut store = ListVersionStore::new();

    store.stage(signed(&key, 1, &["AA", "BB"])).unwrap();
    let rec1 = store.validate("op-list", 1, &vk).unwrap();
    assert_eq!(
        store.state_of("op-list", 1),
        Some(ListVersionState::Validated)
    );
    assert_eq!(rec1.supplier_key, hex_encode(vk.as_bytes()));
    assert_eq!(rec1.entry_count_delta, 2);
    assert_eq!(rec1.previous_version, None);

    store.stage(signed(&key, 2, &["AA"])).unwrap();
    let rec2 = store.validate("op-list", 2, &vk).unwrap();
    assert_eq!(
        store.state_of("op-list", 2),
        Some(ListVersionState::Validated)
    );
    assert_eq!(rec2.entry_count_delta, -1);
    assert_eq!(rec2.previous_version, Some(1));
}
