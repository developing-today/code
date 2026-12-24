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
use id_core::append_list::{CreateError, Refusal};

#[test]
fn create_append_list_starts_closed_and_guards_duplicates_and_other_types() {
    let owner = key(1).verifying_key();
    let mut srv = AppendListServer::new();

    srv.create_append_list("img/comments", owner, &AttributeConfig::default())
        .unwrap();
    assert_eq!(srv.is_opened("img/comments"), Ok(false));
    assert_eq!(srv.owner("img/comments"), Ok(owner));

    assert_eq!(
        srv.create_append_list("img/comments", owner, &AttributeConfig::default()),
        Err(CreateError::AlreadyExists)
    );
    assert_eq!(
        srv.declare_other_attribute("img/comments"),
        Err(CreateError::AlreadyExists)
    );

    srv.declare_other_attribute("img/title").unwrap();
    assert_eq!(srv.is_opened("img/title"), Err(Refusal::NotAnAppendList));
    assert_eq!(srv.owner("img/title"), Err(Refusal::NotAnAppendList));
    assert_eq!(srv.is_opened("img/missing"), Err(Refusal::NoSuchAttribute));
    assert!(!format!("{}", CreateError::AlreadyExists).is_empty());
}
