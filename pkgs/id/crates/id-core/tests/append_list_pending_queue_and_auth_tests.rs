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
use id_core::append_list::{Refusal, SubmissionState, SubmitOutcome};

#[test]
fn pending_queue_is_approver_only_and_preserves_submission_order() {
    let owner = key(1);
    let approver = key(2);
    let member = key(3);
    let guest = key(4);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "q/list",
        owner.verifying_key(),
        &AttributeConfig {
            members: vec![member.verifying_key()],
            approvers: vec![approver.verifying_key()],
            admins: vec![],
        },
    )
    .unwrap();
    srv.open("q/list", &owner.verifying_key()).unwrap();

    let (h1, s1) = sign_obj(&guest, b"first");
    let (h2, s2) = sign_obj(&guest, b"second");
    assert_eq!(
        srv.own_state("q/list", &guest.verifying_key(), &h1),
        Ok(None)
    );

    let id1 = match srv
        .submit("q/list", b"first", &h1, &guest.verifying_key(), &s1)
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    let id2 = match srv
        .submit("q/list", b"second", &h2, &guest.verifying_key(), &s2)
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert!(id1 < id2);
    assert_eq!(
        srv.own_state("q/list", &guest.verifying_key(), &h1),
        Ok(Some(SubmissionState::Pending(id1)))
    );

    assert_eq!(
        srv.pending("q/list", &member.verifying_key()),
        Err(Refusal::NotAuthorized)
    );
    assert_eq!(
        srv.pending("q/list", &guest.verifying_key()),
        Err(Refusal::NotAuthorized)
    );

    let q = srv.pending("q/list", &approver.verifying_key()).unwrap();
    assert_eq!(q.len(), 2);
    assert_eq!(q[0].id, id1);
    assert_eq!(q[1].id, id2);
}
