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

struct ToggleService {
    inner: AppendListServer,
    fail_next_state: usize,
    lose_submit_reply: bool,
}

impl AppendListService for ToggleService {
    type Error = &'static str;

    fn append_submit(
        &mut self,
        request: &SubmissionRequest,
    ) -> Result<Result<SubmitOutcome, Refusal>, Self::Error> {
        let ans = self.inner.append_submit(request).unwrap();
        if self.lose_submit_reply {
            self.lose_submit_reply = false;
            return Err("timeout");
        }
        Ok(ans)
    }

    fn submission_state(
        &mut self,
        attribute: &str,
        submitter: &ed25519_dalek::VerifyingKey,
        hash: &ContentHash,
    ) -> Result<Result<Option<SubmissionState>, Refusal>, Self::Error> {
        if self.fail_next_state > 0 {
            self.fail_next_state -= 1;
            return Err("state timeout");
        }
        Ok(self.inner.own_state(attribute, submitter, hash))
    }
}

#[test]
fn resubmit_recovers_sequence_and_state_retries_transport_errors() {
    let owner = key(1);
    let mut srv = AppendListServer::new();
    srv.create_append_list("r/a", owner.verifying_key(), &AttributeConfig::default())
        .unwrap();
    srv.open("r/a", &owner.verifying_key()).unwrap();

    let mut svc = ToggleService {
        inner: srv,
        fail_next_state: 1,
        lose_submit_reply: true,
    };
    let single = AppendListClient::new(&owner).with_attempts(1);
    let req = single.request("r/a", b"payload".to_vec());

    // First attempt applies on server but loses reply.
    assert_eq!(
        single.resubmit(&mut svc, &req),
        Err(ClientError::Transport("timeout"))
    );
    // Resubmitting the saved request recovers sequence 0 without duplicating.
    assert_eq!(single.resubmit(&mut svc, &req), Ok(Landed::Appended(0)));
    assert_eq!(svc.inner.read("r/a", None, None).unwrap().len(), 1);

    // State query retries transient transport failure.
    let retry_client = AppendListClient::new(&owner).with_attempts(2);
    assert_eq!(
        retry_client.state(&mut svc, "r/a", b"payload"),
        Ok(Some(SubmissionState::Appended(0)))
    );
}
