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
    AppendListClient, AppendListService, ClientError, Landed, SubmissionRequest,
};

struct FlakyService {
    inner: AppendListServer,
    drop_before: usize,
    drop_after: usize,
    calls: usize,
}

impl AppendListService for FlakyService {
    type Error = &'static str;

    fn append_submit(
        &mut self,
        request: &SubmissionRequest,
    ) -> Result<Result<SubmitOutcome, Refusal>, Self::Error> {
        self.calls += 1;
        if self.drop_before > 0 {
            self.drop_before -= 1;
            return Err("dropped before server");
        }
        let ans = self.inner.append_submit(request).unwrap();
        if self.drop_after > 0 {
            self.drop_after -= 1;
            return Err("lost reply");
        }
        Ok(ans)
    }

    fn submission_state(
        &mut self,
        attribute: &str,
        submitter: &ed25519_dalek::VerifyingKey,
        hash: &ContentHash,
    ) -> Result<Result<Option<SubmissionState>, Refusal>, Self::Error> {
        Ok(self.inner.own_state(attribute, submitter, hash))
    }
}

#[test]
fn client_retries_transient_transport_failures_without_duplicates() {
    let owner = key(1);
    let mut srv = AppendListServer::new();
    srv.create_append_list("f/list", owner.verifying_key(), &AttributeConfig::default())
        .unwrap();
    srv.open("f/list", &owner.verifying_key()).unwrap();

    let mut flaky = FlakyService {
        inner: srv,
        drop_before: 1,
        drop_after: 1,
        calls: 0,
    };
    let client = AppendListClient::new(&owner).with_attempts(3);
    assert_eq!(
        client.submit(&mut flaky, "f/list", b"once".to_vec()),
        Ok(Landed::Appended(0))
    );
    assert_eq!(flaky.calls, 3);
    assert_eq!(flaky.inner.read("f/list", None, None).unwrap().len(), 1);

    // Exhausting attempts returns ClientError::Transport.
    flaky.drop_before = 5;
    assert_eq!(
        client.submit(&mut flaky, "f/list", b"fail".to_vec()),
        Err(ClientError::Transport("dropped before server"))
    );
}
