#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::append_list::{AppendListServer, AttributeConfig, Refusal, SubmissionState};
use id_core::append_list_client::{AppendListClient, ClientError, Landed, SubmissionRequest};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn client_signs_submits_resubmits_and_queries_state() {
    let owner = key(1);
    let member = key(2);
    let mut server = AppendListServer::new();
    let cfg = AttributeConfig {
        members: vec![member.verifying_key()],
        approvers: vec![owner.verifying_key()],
        admins: vec![owner.verifying_key()],
    };
    server
        .create_append_list("notes", owner.verifying_key(), &cfg)
        .unwrap();

    let client = AppendListClient::new(&member).with_attempts(3);
    let req = client.request("notes", b"entry-1".to_vec());
    assert_eq!(req.attribute, "notes");
    assert_eq!(req.submitter, member.verifying_key());

    let landed = client.submit(&mut server, "notes", b"entry-1".to_vec()).unwrap();
    assert_eq!(landed, Landed::Appended(0));

    let again = client.resubmit(&mut server, &req).unwrap();
    assert_eq!(again, Landed::Appended(0));

    let state = client.state(&mut server, "notes", b"entry-1").unwrap();
    assert_eq!(state, Some(SubmissionState::Appended(0)));
}

#[test]
fn client_surfaces_refusal_for_unknown_attribute() {
    let user = key(9);
    let mut server = AppendListServer::new();
    let client = AppendListClient::new(&user);
    let req = SubmissionRequest::sign("nonexistent", b"payload".to_vec(), &user);

    let err = client.resubmit(&mut server, &req).unwrap_err();
    assert!(matches!(err, ClientError::Refused(Refusal::NoSuchAttribute)));
}
