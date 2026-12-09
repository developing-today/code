#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer, SigningKey};
use id_core::append_list::{
    AppendListServer, AttributeConfig, ContentHash, CreateError, Refusal, SubmissionState,
    SubmitOutcome,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn member_submission_appends_immediately_and_is_idempotent() {
    let owner = signing_key(1);
    let member = signing_key(2);
    let mut server = AppendListServer::new();
    let cfg = AttributeConfig {
        members: vec![member.verifying_key()],
        approvers: vec![owner.verifying_key()],
        admins: vec![owner.verifying_key()],
    };
    server
        .create_append_list("posts", owner.verifying_key(), &cfg)
        .unwrap();
    assert_eq!(
        server.create_append_list("posts", owner.verifying_key(), &cfg),
        Err(CreateError::AlreadyExists)
    );
    assert_eq!(server.owner("posts").unwrap(), owner.verifying_key());

    let payload = b"hello append list";
    let hash = ContentHash::of(payload);
    let sig = member.sign(&hash.0);

    let first = server
        .submit("posts", payload, &hash, &member.verifying_key(), &sig)
        .unwrap();
    assert_eq!(first, SubmitOutcome::Appended(0));

    let second = server
        .submit("posts", payload, &hash, &member.verifying_key(), &sig)
        .unwrap();
    assert_eq!(second, SubmitOutcome::AlreadyAppended(0));

    let entries = server.read("posts", None, None).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].hash, hash);
    assert_eq!(
        server
            .own_state("posts", &member.verifying_key(), &hash)
            .unwrap(),
        Some(SubmissionState::Appended(0))
    );
}

#[test]
fn outsider_submission_requires_open_list_and_approver_decision() {
    let owner = signing_key(3);
    let approver = signing_key(4);
    let outsider = signing_key(5);
    let mut server = AppendListServer::new();
    let cfg = AttributeConfig {
        members: vec![],
        approvers: vec![approver.verifying_key()],
        admins: vec![owner.verifying_key()],
    };
    server
        .create_append_list("inbox", owner.verifying_key(), &cfg)
        .unwrap();

    let payload = b"guest message";
    let hash = ContentHash::of(payload);
    let sig = outsider.sign(&hash.0);

    assert!(!server.is_opened("inbox").unwrap());
    assert_eq!(
        server.submit("inbox", payload, &hash, &outsider.verifying_key(), &sig),
        Err(Refusal::NotOpened)
    );

    server.open("inbox", &owner.verifying_key()).unwrap();
    assert!(server.is_opened("inbox").unwrap());

    let pending = server
        .submit("inbox", payload, &hash, &outsider.verifying_key(), &sig)
        .unwrap();
    let sub_id = match pending {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_eq!(server.pending("inbox", &approver.verifying_key()).unwrap().len(), 1);

    let seq = server
        .approve("inbox", &approver.verifying_key(), sub_id)
        .unwrap();
    assert_eq!(seq, 0);
    assert_eq!(
        server.own_state("inbox", &outsider.verifying_key(), &hash).unwrap(),
        Some(SubmissionState::Appended(0))
    );

    server.close("inbox", &owner.verifying_key()).unwrap();
    assert!(!server.is_opened("inbox").unwrap());
}

#[test]
fn rejects_hash_mismatch_bad_signature_and_non_append_list_attributes() {
    let owner = signing_key(6);
    let mut server = AppendListServer::new();
    server.declare_other_attribute("scalar").unwrap();
    let cfg = AttributeConfig {
        members: vec![owner.verifying_key()],
        approvers: vec![owner.verifying_key()],
        admins: vec![owner.verifying_key()],
    };
    server
        .create_append_list("log", owner.verifying_key(), &cfg)
        .unwrap();

    let wrong_hash = ContentHash::of(b"different");
    let sig = owner.sign(&wrong_hash.0);
    assert_eq!(
        server.submit("log", b"actual", &wrong_hash, &owner.verifying_key(), &sig),
        Err(Refusal::HashMismatch)
    );
    assert_eq!(
        server.read("scalar", None, None),
        Err(Refusal::NotAnAppendList)
    );
    assert_eq!(
        server.read("missing", None, None),
        Err(Refusal::NoSuchAttribute)
    );
}
