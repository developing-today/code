#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use ed25519_dalek::{Signature, Signer as _, SigningKey};
use id_core::append_list::{AppendListServer, AttributeConfig, ContentHash};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_obj(sk: &SigningKey, data: &[u8]) -> (ContentHash, Signature) {
    let hash = ContentHash::of(data);
    let sig = sk.sign(&hash.0);
    (hash, sig)
}
use id_core::append_list::Refusal;

#[test]
fn submit_checks_hash_signature_attribute_then_opened_in_order() {
    let owner = key(1);
    let other = key(2);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "closed/list",
        owner.verifying_key(),
        &AttributeConfig::default(),
    )
    .unwrap();
    srv.declare_other_attribute("other/attr").unwrap();

    let data = b"hello";
    let (hash, sig) = sign_obj(&owner, data);
    let wrong_hash = ContentHash::of(b"different");

    // 1. HashMismatch wins even on missing attribute with wrong signer.
    assert_eq!(
        srv.submit("missing", data, &wrong_hash, &other.verifying_key(), &sig),
        Err(Refusal::HashMismatch)
    );
    // 2. BadSignature wins even on missing attribute.
    assert_eq!(
        srv.submit("missing", data, &hash, &other.verifying_key(), &sig),
        Err(Refusal::BadSignature)
    );
    // 3. NoSuchAttribute and NotAnAppendList.
    assert_eq!(
        srv.submit("missing", data, &hash, &owner.verifying_key(), &sig),
        Err(Refusal::NoSuchAttribute)
    );
    assert_eq!(
        srv.submit("other/attr", data, &hash, &owner.verifying_key(), &sig),
        Err(Refusal::NotAnAppendList)
    );
    // 4. NotOpened.
    assert_eq!(
        srv.submit("closed/list", data, &hash, &owner.verifying_key(), &sig),
        Err(Refusal::NotOpened)
    );
    assert!(!format!("{}", Refusal::NotOpened).is_empty());
}
