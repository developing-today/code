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
use id_core::append_list::{Refusal, SubmissionId, SubmissionState, SubmitOutcome};

#[test]
fn approve_assigns_sequence_at_approval_time_and_refuses_when_closed() {
    let owner = key(1);
    let approver = key(2);
    let guest = key(3);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "a/items",
        owner.verifying_key(),
        &AttributeConfig {
            approvers: vec![approver.verifying_key()],
            ..AttributeConfig::default()
        },
    )
    .unwrap();
    srv.open("a/items", &owner.verifying_key()).unwrap();

    // Guest submits first (pending).
    let (hg, sg) = sign_obj(&guest, b"guest");
    let pid = match srv
        .submit("a/items", b"guest", &hg, &guest.verifying_key(), &sg)
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    // Owner appends directly -> takes seq 0.
    let (ho, so) = sign_obj(&owner, b"owner");
    assert_eq!(
        srv.submit("a/items", b"owner", &ho, &owner.verifying_key(), &so),
        Ok(SubmitOutcome::Appended(0))
    );

    // Closed attribute refuses approval.
    srv.close("a/items", &owner.verifying_key()).unwrap();
    assert_eq!(
        srv.approve("a/items", &approver.verifying_key(), pid),
        Err(Refusal::NotOpened)
    );

    // Reopen and approve -> takes seq 1.
    srv.open("a/items", &owner.verifying_key()).unwrap();
    assert_eq!(
        srv.approve("a/items", &guest.verifying_key(), pid),
        Err(Refusal::NotAuthorized)
    );
    assert_eq!(
        srv.approve("a/items", &approver.verifying_key(), pid),
        Ok(1)
    );
    assert_eq!(
        srv.own_state("a/items", &guest.verifying_key(), &hg),
        Ok(Some(SubmissionState::Appended(1)))
    );
    // Already approved -> NoSuchSubmission.
    assert_eq!(
        srv.approve("a/items", &approver.verifying_key(), pid),
        Err(Refusal::NoSuchSubmission)
    );
    assert_eq!(
        srv.approve("a/items", &approver.verifying_key(), SubmissionId(999)),
        Err(Refusal::NoSuchSubmission)
    );
}
