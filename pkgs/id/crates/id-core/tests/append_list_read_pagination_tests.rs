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
#[test]
fn read_paginates_by_after_and_limit_and_hides_pending() {
    let owner = key(1);
    let guest = key(5);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "log/items",
        owner.verifying_key(),
        &AttributeConfig::default(),
    )
    .unwrap();
    srv.open("log/items", &owner.verifying_key()).unwrap();

    for i in 0u8..5 {
        let data = [i];
        let (h, s) = sign_obj(&owner, &data);
        srv.submit("log/items", &data, &h, &owner.verifying_key(), &s)
            .unwrap();
    }
    let (hg, sg) = sign_obj(&guest, b"pending-item");
    srv.submit(
        "log/items",
        b"pending-item",
        &hg,
        &guest.verifying_key(),
        &sg,
    )
    .unwrap();

    let page = srv.read("log/items", Some(1), Some(2)).unwrap();
    let seqs: Vec<u64> = page.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, vec![2, 3]);

    assert!(srv.read("log/items", Some(4), None).unwrap().is_empty());
    assert!(srv.read("log/items", Some(999), None).unwrap().is_empty());
    assert!(srv.read("log/items", None, Some(0)).unwrap().is_empty());
    assert_eq!(srv.read("log/items", None, None).unwrap().len(), 5);
}
