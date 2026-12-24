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
fn duplicate_submit_returns_existing_state_even_after_close() {
    let owner = key(1);
    let outsider = key(9);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "doc/comments",
        owner.verifying_key(),
        &AttributeConfig::default(),
    )
    .unwrap();
    srv.open("doc/comments", &owner.verifying_key()).unwrap();

    let (ho, so) = sign_obj(&owner, b"owner-msg");
    assert_eq!(
        srv.submit(
            "doc/comments",
            b"owner-msg",
            &ho,
            &owner.verifying_key(),
            &so
        ),
        Ok(SubmitOutcome::Appended(0))
    );

    let (hx, sx) = sign_obj(&outsider, b"guest-msg");
    let pid = match srv
        .submit(
            "doc/comments",
            b"guest-msg",
            &hx,
            &outsider.verifying_key(),
            &sx,
        )
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };

    // Close attribute; retries of already-landed submissions still return idempotent outcomes.
    srv.close("doc/comments", &owner.verifying_key()).unwrap();
    assert_eq!(
        srv.submit(
            "doc/comments",
            b"owner-msg",
            &ho,
            &owner.verifying_key(),
            &so
        ),
        Ok(SubmitOutcome::AlreadyAppended(0))
    );
    assert_eq!(
        srv.submit(
            "doc/comments",
            b"guest-msg",
            &hx,
            &outsider.verifying_key(),
            &sx
        ),
        Ok(SubmitOutcome::AlreadyPending(pid))
    );
    assert_eq!(srv.read("doc/comments", None, None).unwrap().len(), 1);
}
