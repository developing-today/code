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
use id_core::append_list::SubmitOutcome;

#[test]
fn members_append_with_monotonic_sequences_and_per_submitter_entries() {
    let owner = key(1);
    let member = key(2);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "feed/posts",
        owner.verifying_key(),
        &AttributeConfig {
            members: vec![member.verifying_key()],
            ..AttributeConfig::default()
        },
    )
    .unwrap();
    srv.open("feed/posts", &owner.verifying_key()).unwrap();

    let payload = b"same-content";
    let (h1, s1) = sign_obj(&owner, payload);
    let (h2, s2) = sign_obj(&member, payload);

    assert_eq!(
        srv.submit("feed/posts", payload, &h1, &owner.verifying_key(), &s1),
        Ok(SubmitOutcome::Appended(0))
    );
    assert_eq!(
        srv.submit("feed/posts", payload, &h2, &member.verifying_key(), &s2),
        Ok(SubmitOutcome::Appended(1))
    );

    let entries = srv.read("feed/posts", None, None).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].seq, 0);
    assert_eq!(entries[0].submitter, owner.verifying_key());
    assert_eq!(entries[1].seq, 1);
    assert_eq!(entries[1].submitter, member.verifying_key());
}
