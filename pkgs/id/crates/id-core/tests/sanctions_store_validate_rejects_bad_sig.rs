#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::sanctions::{ListSource, ListVersion, SanctionsEntry};
use id_core::sanctions_store::{ListStoreError, ListVersionState, ListVersionStore, sign_list};

#[test]
fn validate_rejects_malformed_and_wrong_key_signatures() {
    let signing_key = SigningKey::from_bytes(&[1u8; 32]);
    let wrong_key = SigningKey::from_bytes(&[2u8; 32]);
    let mut store = ListVersionStore::new();

    let malformed = ListVersion {
        id: String::from("op-list"),
        version: 1,
        source: ListSource::shipped(),
        effective_from: 10,
        effective_to: None,
        entries: vec![],
        signature: String::from("not-hex"),
    };
    store.stage(malformed).unwrap();
    assert_eq!(
        store.validate("op-list", 1, &signing_key.verifying_key()),
        Err(ListStoreError::MalformedSignature {
            id: String::from("op-list"),
            version: 1,
        })
    );
    assert_eq!(store.state_of("op-list", 1), Some(ListVersionState::Staged));

    let mut valid_sig_other_key = ListVersion {
        id: String::from("op-list"),
        version: 2,
        source: ListSource::shipped(),
        effective_from: 20,
        effective_to: None,
        entries: vec![SanctionsEntry::Country {
            code: String::from("ZZ"),
        }],
        signature: String::new(),
    };
    valid_sig_other_key.signature = sign_list(&wrong_key, &valid_sig_other_key);
    store.stage(valid_sig_other_key).unwrap();

    assert_eq!(
        store.validate("op-list", 2, &signing_key.verifying_key()),
        Err(ListStoreError::BadSignature {
            id: String::from("op-list"),
            version: 2,
        })
    );
    assert_eq!(store.state_of("op-list", 2), Some(ListVersionState::Staged));
}
