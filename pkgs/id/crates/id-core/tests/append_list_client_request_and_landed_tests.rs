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
use id_core::append_list::{SubmissionId, SubmissionState, SubmitOutcome};
use id_core::append_list_client::{AppendListClient, Landed, SubmissionRequest};

#[test]
fn client_submits_and_reads_own_state_against_in_process_server() {
    let owner = key(1);
    let guest = key(2);
    let mut srv = AppendListServer::new();
    srv.create_append_list("c/list", owner.verifying_key(), &AttributeConfig::default())
        .unwrap();
    srv.open("c/list", &owner.verifying_key()).unwrap();

    let owner_client = AppendListClient::new(&owner);
    let guest_client = AppendListClient::new(&guest);

    let req = SubmissionRequest::sign("c/list", b"hello".to_vec(), &owner);
    assert_eq!(req.hash, ContentHash::of(b"hello"));
    assert_eq!(req.submitter, owner.verifying_key());

    assert_eq!(
        owner_client.submit(&mut srv, "c/list", b"hello".to_vec()),
        Ok(Landed::Appended(0))
    );
    assert_eq!(
        owner_client.state(&mut srv, "c/list", b"hello"),
        Ok(Some(SubmissionState::Appended(0)))
    );
    assert_eq!(guest_client.state(&mut srv, "c/list", b"other"), Ok(None));

    assert_eq!(
        Landed::from(SubmitOutcome::AlreadyAppended(3)),
        Landed::Appended(3)
    );
    assert_eq!(
        Landed::from(SubmitOutcome::AlreadyPending(SubmissionId(7))),
        Landed::Pending(SubmissionId(7))
    );
}
