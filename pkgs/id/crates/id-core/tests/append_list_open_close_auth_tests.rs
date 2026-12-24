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
fn open_and_close_require_owner_or_admin() {
    let owner = key(1).verifying_key();
    let admin = key(2).verifying_key();
    let member = key(3).verifying_key();
    let approver = key(4).verifying_key();
    let mut srv = AppendListServer::new();

    srv.create_append_list(
        "a/list",
        owner,
        &AttributeConfig {
            members: vec![member],
            approvers: vec![approver],
            admins: vec![admin],
        },
    )
    .unwrap();

    assert_eq!(srv.open("a/list", &member), Err(Refusal::NotAuthorized));
    assert_eq!(srv.open("a/list", &approver), Err(Refusal::NotAuthorized));

    srv.open("a/list", &admin).unwrap();
    assert_eq!(srv.is_opened("a/list"), Ok(true));

    assert_eq!(srv.close("a/list", &member), Err(Refusal::NotAuthorized));
    srv.close("a/list", &owner).unwrap();
    assert_eq!(srv.is_opened("a/list"), Ok(false));
}
