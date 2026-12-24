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
fn reject_succeeds_while_closed_and_records_refused_state() {
    let owner = key(1);
    let guest = key(2);
    let mut srv = AppendListServer::new();
    srv.create_append_list("r/list", owner.verifying_key(), &AttributeConfig::default())
        .unwrap();
    srv.open("r/list", &owner.verifying_key()).unwrap();

    let (h, s) = sign_obj(&guest, b"draft");
    let pid = match srv
        .submit("r/list", b"draft", &h, &guest.verifying_key(), &s)
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };

    srv.close("r/list", &owner.verifying_key()).unwrap();
    assert_eq!(
        srv.reject("r/list", &guest.verifying_key(), pid),
        Err(Refusal::NotAuthorized)
    );
    srv.reject("r/list", &owner.verifying_key(), pid).unwrap();
    assert_eq!(
        srv.own_state("r/list", &guest.verifying_key(), &h),
        Ok(Some(SubmissionState::Refused(pid)))
    );
    assert_eq!(
        srv.pending("r/list", &owner.verifying_key())
            .unwrap(), [] as [&id_core::append_list::PendingSubmission; 0]
    );

    // After reopening, the previously refused object may be submitted again with a new id.
    srv.open("r/list", &owner.verifying_key()).unwrap();
    let pid2 = match srv
        .submit("r/list", b"draft", &h, &guest.verifying_key(), &s)
        .unwrap()
    {
        SubmitOutcome::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_ne!(pid, pid2);
}
