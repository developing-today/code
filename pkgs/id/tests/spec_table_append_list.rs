#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::append_list`.
//!
//! Covers `AppendListServer` creation/open/close lifecycle, submission check
//! ordering (hash -> signature -> attribute -> opened), member direct-append
//! vs outsider pending queue, idempotency, pagination (`read`), and approver
//! `approve`/`reject` transitions.

use ed25519_dalek::{Signature, Signer as _, SigningKey};
use id_core::append_list::{
    AppendListServer, AttributeConfig, ContentHash, CreateError, Refusal, SubmissionId,
    SubmissionState, SubmitOutcome,
};

const ATTR: &str = "photo.png/comments";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_object(signer: &SigningKey, object: &[u8]) -> (ContentHash, Signature) {
    let hash = ContentHash::of(object);
    let sig = signer.sign(&hash.0);
    (hash, sig)
}

#[test]
fn create_open_close_and_authorization_matrix() {
    let owner = key(1);
    let admin = key(2);
    let outsider = key(3);

    let mut server = AppendListServer::new();
    server
        .create_append_list(
            ATTR,
            owner.verifying_key(),
            &AttributeConfig {
                admins: vec![admin.verifying_key()],
                ..AttributeConfig::default()
            },
        )
        .unwrap();

    // Duplicate path creation fails with AlreadyExists.
    assert_eq!(
        server.create_append_list(ATTR, owner.verifying_key(), &AttributeConfig::default()),
        Err(CreateError::AlreadyExists)
    );
    assert_eq!(
        server.declare_other_attribute(ATTR),
        Err(CreateError::AlreadyExists)
    );

    // Starts closed and reports owner.
    assert_eq!(server.is_opened(ATTR), Ok(false));
    assert_eq!(server.owner(ATTR), Ok(owner.verifying_key()));

    // Non-admin cannot open or close; admin and owner can.
    assert_eq!(
        server.open(ATTR, &outsider.verifying_key()),
        Err(Refusal::NotAuthorized)
    );
    assert_eq!(server.open(ATTR, &admin.verifying_key()), Ok(()));
    assert_eq!(server.is_opened(ATTR), Ok(true));
    assert_eq!(server.close(ATTR, &owner.verifying_key()), Ok(()));
    assert_eq!(server.is_opened(ATTR), Ok(false));

    // Unknown or non-append-list attribute refusals.
    server.declare_other_attribute("other/attr").unwrap();
    assert_eq!(
        server.is_opened("missing/attr"),
        Err(Refusal::NoSuchAttribute)
    );
    assert_eq!(
        server.is_opened("other/attr"),
        Err(Refusal::NotAnAppendList)
    );
}

#[test]
fn submit_validation_order_and_idempotency_table() {
    let owner = key(10);
    let member = key(11);
    let other_signer = key(12);
    let mut server = AppendListServer::new();

    server
        .create_append_list(
            ATTR,
            owner.verifying_key(),
            &AttributeConfig {
                members: vec![member.verifying_key()],
                ..AttributeConfig::default()
            },
        )
        .unwrap();
    server.declare_other_attribute("plain/attr").unwrap();

    let payload = b"hello world";
    let (hash, sig) = sign_object(&member, payload);
    let wrong_hash = ContentHash::of(b"different");
    let (_, wrong_sig) = sign_object(&other_signer, payload);

    // 1. HashMismatch checked before signature/attribute/opened.
    assert_eq!(
        server.submit(
            "missing",
            payload,
            &wrong_hash,
            &member.verifying_key(),
            &wrong_sig
        ),
        Err(Refusal::HashMismatch)
    );
    // 2. BadSignature checked before attribute/opened.
    assert_eq!(
        server.submit(
            "missing",
            payload,
            &hash,
            &member.verifying_key(),
            &wrong_sig
        ),
        Err(Refusal::BadSignature)
    );
    // 3. NoSuchAttribute and NotAnAppendList checked before opened.
    assert_eq!(
        server.submit("missing", payload, &hash, &member.verifying_key(), &sig),
        Err(Refusal::NoSuchAttribute)
    );
    assert_eq!(
        server.submit("plain/attr", payload, &hash, &member.verifying_key(), &sig),
        Err(Refusal::NotAnAppendList)
    );
    // 4. NotOpened refuses when closed.
    assert_eq!(
        server.submit(ATTR, payload, &hash, &member.verifying_key(), &sig),
        Err(Refusal::NotOpened)
    );

    // Open and submit as member -> Appended(0), retry -> AlreadyAppended(0) even after close.
    server.open(ATTR, &owner.verifying_key()).unwrap();
    assert_eq!(
        server.submit(ATTR, payload, &hash, &member.verifying_key(), &sig),
        Ok(SubmitOutcome::Appended(0))
    );
    server.close(ATTR, &owner.verifying_key()).unwrap();
    assert_eq!(
        server.submit(ATTR, payload, &hash, &member.verifying_key(), &sig),
        Ok(SubmitOutcome::AlreadyAppended(0))
    );
    assert_eq!(
        server.own_state(ATTR, &member.verifying_key(), &hash),
        Ok(Some(SubmissionState::Appended(0)))
    );
}

#[test]
fn pending_queue_approval_rejection_and_read_pagination() {
    let owner = key(20);
    let approver = key(21);
    let outsider_a = key(22);
    let outsider_b = key(23);

    let mut server = AppendListServer::new();
    server
        .create_append_list(
            ATTR,
            owner.verifying_key(),
            &AttributeConfig {
                approvers: vec![approver.verifying_key()],
                ..AttributeConfig::default()
            },
        )
        .unwrap();
    server.open(ATTR, &owner.verifying_key()).unwrap();

    // Owner submits directly -> seq 0.
    let (h0, s0) = sign_object(&owner, b"item-0");
    assert_eq!(
        server.submit(ATTR, b"item-0", &h0, &owner.verifying_key(), &s0),
        Ok(SubmitOutcome::Appended(0))
    );

    // Outsider A submits -> Pending(0); retry -> AlreadyPending(0).
    let (ha, sa) = sign_object(&outsider_a, b"item-a");
    let pending_a = match server
        .submit(ATTR, b"item-a", &ha, &outsider_a.verifying_key(), &sa)
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_eq!(
        server.submit(ATTR, b"item-a", &ha, &outsider_a.verifying_key(), &sa),
        Ok(SubmitOutcome::AlreadyPending(pending_a))
    );

    // Outsider B submits same bytes -> separate pending entry.
    let (hb, sb) = sign_object(&outsider_b, b"item-a");
    let pending_b = match server
        .submit(ATTR, b"item-a", &hb, &outsider_b.verifying_key(), &sb)
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_ne!(pending_a, pending_b);

    // Non-approver cannot inspect pending queue; approver sees both in order.
    assert_eq!(
        server.pending(ATTR, &outsider_a.verifying_key()),
        Err(Refusal::NotAuthorized)
    );
    let queue_ids: Vec<SubmissionId> = server
        .pending(ATTR, &approver.verifying_key())
        .unwrap()
        .iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(queue_ids, vec![pending_a, pending_b]);

    // Pending items are not returned by read().
    assert_eq!(server.read(ATTR, None, None).unwrap().len(), 1);

    // Approve pending_a -> seq 1.
    assert_eq!(
        server.approve(ATTR, &approver.verifying_key(), pending_a),
        Ok(1)
    );
    assert_eq!(
        server.own_state(ATTR, &outsider_a.verifying_key(), &ha),
        Ok(Some(SubmissionState::Appended(1)))
    );

    // Close attribute: approve fails with NotOpened, reject still succeeds.
    server.close(ATTR, &owner.verifying_key()).unwrap();
    assert_eq!(
        server.approve(ATTR, &approver.verifying_key(), pending_b),
        Err(Refusal::NotOpened)
    );
    assert_eq!(
        server.reject(ATTR, &approver.verifying_key(), pending_b),
        Ok(())
    );
    assert_eq!(
        server.own_state(ATTR, &outsider_b.verifying_key(), &hb),
        Ok(Some(SubmissionState::Refused(pending_b)))
    );
    assert_eq!(
        server.reject(ATTR, &approver.verifying_key(), pending_b),
        Err(Refusal::NoSuchSubmission)
    );

    // Pagination on read(): after=None/limit=1 -> [0], after=Some(0)/limit=10 -> [1], after=Some(1) -> [].
    let page1 = server.read(ATTR, None, Some(1)).unwrap();
    assert_eq!(page1.len(), 1);
    assert_eq!(page1[0].seq, 0);

    let page2 = server.read(ATTR, Some(0), Some(10)).unwrap();
    assert_eq!(page2.len(), 1);
    assert_eq!(page2[0].seq, 1);

    assert!(server.read(ATTR, Some(1), None).unwrap().is_empty());
}
