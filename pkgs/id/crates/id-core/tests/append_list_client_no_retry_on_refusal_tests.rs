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
use id_core::append_list_client::{
    AppendListClient, AppendListService, ClientError, SubmissionRequest,
};

struct CountingService {
    inner: AppendListServer,
    calls: usize,
}

impl AppendListService for CountingService {
    type Error = &'static str;

    fn append_submit(
        &mut self,
        request: &SubmissionRequest,
    ) -> Result<Result<SubmitOutcome, Refusal>, Self::Error> {
        self.calls += 1;
        Ok(self.inner.append_submit(request).unwrap())
    }

    fn submission_state(
        &mut self,
        attribute: &str,
        submitter: &ed25519_dalek::VerifyingKey,
        hash: &ContentHash,
    ) -> Result<Result<Option<SubmissionState>, Refusal>, Self::Error> {
        self.calls += 1;
        Ok(self.inner.own_state(attribute, submitter, hash))
    }
}

#[test]
fn client_does_not_retry_server_refusals_and_clamps_zero_attempts() {
    let owner = key(1);
    let mut srv = AppendListServer::new();
    srv.create_append_list(
        "closed/a",
        owner.verifying_key(),
        &AttributeConfig::default(),
    )
    .unwrap();

    let mut counting = CountingService {
        inner: srv,
        calls: 0,
    };
    let client = AppendListClient::new(&owner).with_attempts(5);
    let err = client
        .submit(&mut counting, "closed/a", b"x".to_vec())
        .unwrap_err();
    assert_eq!(err, ClientError::Refused(Refusal::NotOpened));
    assert_eq!(counting.calls, 1);
    assert!(format!("{err}").contains("refused:"));

    let zero_attempts = AppendListClient::new(&owner).with_attempts(0);
    let err2 = zero_attempts
        .state(&mut counting, "missing", b"x")
        .unwrap_err();
    assert_eq!(err2, ClientError::Refused(Refusal::NoSuchAttribute));
    assert_eq!(counting.calls, 2);
}
