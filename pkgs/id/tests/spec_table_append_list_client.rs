//! Spec-derived table tests for `id_core::append_list_client`.
//!
//! Covers `SubmissionRequest::sign`, `Landed::from(SubmitOutcome)`,
//! `AppendListClient` submission/resubmit/state lookup, transport retry bounds,
//! and immediate refusal propagation without retrying.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt;

use ed25519_dalek::SigningKey;
use id_core::append_list::{
    AppendListServer, AttributeConfig, ContentHash, Refusal, SubmissionId, SubmissionState,
    SubmitOutcome,
};
use id_core::append_list_client::{
    AppendListClient, AppendListService, ClientError, Landed, SubmissionRequest,
};

const ATTR: &str = "doc.png/comments";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn opened_server() -> AppendListServer {
    let mut server = AppendListServer::new();
    server
        .create_append_list(
            ATTR,
            key(1).verifying_key(),
            &AttributeConfig {
                members: vec![key(2).verifying_key()],
                approvers: vec![key(3).verifying_key()],
                admins: vec![key(4).verifying_key()],
            },
        )
        .expect("create append list");
    server
        .open(ATTR, &key(1).verifying_key())
        .expect("open append list");
    server
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MockTransportError(&'static str);

impl fmt::Display for MockTransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

struct CountingFlakyService {
    server: AppendListServer,
    fail_before: usize,
    calls: usize,
}

impl CountingFlakyService {
    fn new(server: AppendListServer, fail_before: usize) -> Self {
        Self {
            server,
            fail_before,
            calls: 0,
        }
    }
}

impl AppendListService for CountingFlakyService {
    type Error = MockTransportError;

    fn append_submit(
        &mut self,
        request: &SubmissionRequest,
    ) -> Result<Result<SubmitOutcome, Refusal>, Self::Error> {
        self.calls += 1;
        if self.fail_before > 0 {
            self.fail_before -= 1;
            return Err(MockTransportError("transient link drop"));
        }
        Ok(self.server.submit(
            &request.attribute,
            &request.object,
            &request.hash,
            &request.submitter,
            &request.signature,
        ))
    }

    fn submission_state(
        &mut self,
        attribute: &str,
        submitter: &ed25519_dalek::VerifyingKey,
        hash: &ContentHash,
    ) -> Result<Result<Option<SubmissionState>, Refusal>, Self::Error> {
        self.calls += 1;
        if self.fail_before > 0 {
            self.fail_before -= 1;
            return Err(MockTransportError("transient state drop"));
        }
        Ok(self.server.own_state(attribute, submitter, hash))
    }
}

#[test]
fn landed_from_submit_outcome_table() {
    let cases = [
        (SubmitOutcome::Appended(0), Landed::Appended(0)),
        (SubmitOutcome::AlreadyAppended(7), Landed::Appended(7)),
        (
            SubmitOutcome::Pending(SubmissionId(11)),
            Landed::Pending(SubmissionId(11)),
        ),
        (
            SubmitOutcome::AlreadyPending(SubmissionId(42)),
            Landed::Pending(SubmissionId(42)),
        ),
    ];

    for (outcome, expected) in cases {
        assert_eq!(Landed::from(outcome), expected);
    }
}

#[test]
fn submission_request_sign_binds_hash_and_submitter_deterministically() {
    let payloads: &[(&str, &[u8], u8)] = &[
        ("doc.png/comments", b"", 2),
        ("doc.png/comments", b"hello world", 2),
        ("other/notes", b"second payload", 9),
    ];

    for &(attr, payload, seed) in payloads {
        let sk = key(seed);
        let req1 = SubmissionRequest::sign(attr, payload.to_vec(), &sk);
        let req2 = AppendListClient::new(&sk).request(attr, payload.to_vec());

        assert_eq!(req1.attribute, attr);
        assert_eq!(req1.object, payload);
        assert_eq!(req1.hash, ContentHash::of(payload));
        assert_eq!(req1.submitter, sk.verifying_key());
        assert_eq!(req1, req2);
    }
}

#[test]
fn member_and_outsider_submit_and_state_table() {
    let mut server = opened_server();
    let member_key = key(2);
    let outsider_key = key(9);

    let member = AppendListClient::new(&member_key);
    let outsider = AppendListClient::new(&outsider_key);

    let landed_member = member
        .submit(&mut server, ATTR, b"member-note".to_vec())
        .expect("member submit");
    assert_eq!(landed_member, Landed::Appended(0));
    assert_eq!(
        member
            .state(&mut server, ATTR, b"member-note")
            .expect("member state"),
        Some(SubmissionState::Appended(0))
    );

    let landed_outsider = outsider
        .submit(&mut server, ATTR, b"outsider-note".to_vec())
        .expect("outsider submit");
    let pending_id = match landed_outsider {
        Landed::Pending(id) => id,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_eq!(
        outsider
            .state(&mut server, ATTR, b"outsider-note")
            .expect("outsider state"),
        Some(SubmissionState::Pending(pending_id))
    );
    assert_eq!(
        outsider
            .state(&mut server, ATTR, b"never-submitted")
            .expect("missing state"),
        None
    );
}

#[test]
fn retry_budget_recovers_within_attempts_and_fails_when_exhausted() {
    let cases = [
        (3usize, 0usize, true, 1usize),
        (3usize, 2usize, true, 3usize),
        (2usize, 2usize, false, 2usize),
        (1usize, 1usize, false, 1usize),
    ];

    for (attempts, fail_before, expect_ok, expected_calls) in cases {
        let mut service = CountingFlakyService::new(opened_server(), fail_before);
        let sk = key(2);
        let client = AppendListClient::new(&sk).with_attempts(attempts);
        let req = client.request(ATTR, b"retry-payload".to_vec());

        let result = client.resubmit(&mut service, &req);
        assert_eq!(service.calls, expected_calls);
        if expect_ok {
            assert_eq!(result, Ok(Landed::Appended(0)));
        } else {
            assert_eq!(
                result,
                Err(ClientError::Transport(MockTransportError(
                    "transient link drop"
                )))
            );
        }
    }
}

#[test]
fn refusal_returns_immediately_without_consuming_retries() {
    let mut service = CountingFlakyService::new(opened_server(), 0);
    let sk = key(2);
    let client = AppendListClient::new(&sk).with_attempts(5);

    let result = client.submit(&mut service, "missing/attr", b"payload".to_vec());
    assert_eq!(result, Err(ClientError::Refused(Refusal::NoSuchAttribute)));
    assert_eq!(service.calls, 1);
}
