//! Offline-replay verification tests for [`id_core::append_list_client`]
//! and its protocol boundary with [`id_core::append_list`] (Refs #10983,
//! Refs #10982, Refs #9127).
//!
//! These tests exercise refusal precedence, tamper rejection prior to
//! idempotency lookup, retry clamping, multi-submitter isolation,
//! close/reopen/approval lifecycle transitions, and state-polling retry
//! behavior across fault-injecting transports.

use std::fmt;

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_core::append_list::{
    AppendListServer, AttributeConfig, ContentHash, Refusal, SubmissionId, SubmissionState,
    SubmitOutcome,
};
use id_core::append_list_client::{
    AppendListClient, AppendListService, ClientError, Landed, SubmissionRequest,
};

const ATTR: &str = "geordi.png/comments";
const OTHER_ATTR: &str = "geordi.png/title";

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn open_server(owner: &SigningKey, members: &[VerifyingKey]) -> AppendListServer {
    let mut server = AppendListServer::new();
    let created = server.create_append_list(
        ATTR,
        owner.verifying_key(),
        &AttributeConfig {
            members: members.to_vec(),
            ..AttributeConfig::default()
        },
    );
    assert!(created.is_ok());
    let opened = server.open(ATTR, &owner.verifying_key());
    assert!(opened.is_ok());
    server
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransportFault {
    RequestLost,
    ReplyLost,
}

impl fmt::Display for TransportFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::RequestLost => "request lost",
            Self::ReplyLost => "reply lost",
        })
    }
}

#[derive(Debug)]
struct FaultInjectingTransport {
    server: AppendListServer,
    drop_before: usize,
    drop_after: usize,
    calls: usize,
    delivered: usize,
}

impl FaultInjectingTransport {
    const fn new(server: AppendListServer, drop_before: usize, drop_after: usize) -> Self {
        Self {
            server,
            drop_before,
            drop_after,
            calls: 0,
            delivered: 0,
        }
    }

    fn execute<T>(
        &mut self,
        op: impl FnOnce(&mut AppendListServer) -> Result<T, Refusal>,
    ) -> Result<Result<T, Refusal>, TransportFault> {
        self.calls += 1;
        if self.drop_before > 0 {
            self.drop_before -= 1;
            return Err(TransportFault::RequestLost);
        }
        let outcome = op(&mut self.server);
        self.delivered += 1;
        if self.drop_after > 0 {
            self.drop_after -= 1;
            return Err(TransportFault::ReplyLost);
        }
        Ok(outcome)
    }
}

impl AppendListService for FaultInjectingTransport {
    type Error = TransportFault;

    fn append_submit(
        &mut self,
        request: &SubmissionRequest,
    ) -> Result<Result<SubmitOutcome, Refusal>, TransportFault> {
        self.execute(|server| {
            server.submit(
                &request.attribute,
                &request.object,
                &request.hash,
                &request.submitter,
                &request.signature,
            )
        })
    }

    fn submission_state(
        &mut self,
        attribute: &str,
        submitter: &VerifyingKey,
        hash: &ContentHash,
    ) -> Result<Result<Option<SubmissionState>, Refusal>, TransportFault> {
        self.execute(|server| server.own_state(attribute, submitter, hash))
    }
}

#[test]
fn offline_replay_enforces_refusal_precedence_and_stops_retrying_immediately() {
    let owner = signing_key(1);
    let member = signing_key(2);
    let stranger = signing_key(3);

    let mut server = AppendListServer::new();
    assert!(
        server
            .create_append_list(
                ATTR,
                owner.verifying_key(),
                &AttributeConfig {
                    members: vec![member.verifying_key()],
                    ..AttributeConfig::default()
                },
            )
            .is_ok()
    );
    assert!(server.declare_other_attribute(OTHER_ATTR).is_ok());

    let mut transport = FaultInjectingTransport::new(server, 0, 0);
    let client = AppendListClient::new(&member).with_attempts(5);

    // 1. HashMismatch takes precedence over BadSignature and NoSuchAttribute.
    let mut bad_hash_req = SubmissionRequest::sign("missing/attr", b"original".to_vec(), &member);
    bad_hash_req.object = b"tampered".to_vec();
    bad_hash_req.signature =
        SubmissionRequest::sign("missing/attr", b"other".to_vec(), &stranger).signature;
    assert_eq!(
        client.resubmit(&mut transport, &bad_hash_req),
        Err(ClientError::Refused(Refusal::HashMismatch))
    );
    assert_eq!(transport.calls, 1);

    // 2. BadSignature takes precedence over NoSuchAttribute and NotOpened.
    let mut bad_sig_req = SubmissionRequest::sign("missing/attr", b"original".to_vec(), &member);
    bad_sig_req.signature =
        SubmissionRequest::sign("missing/attr", b"original".to_vec(), &stranger).signature;
    assert_eq!(
        client.resubmit(&mut transport, &bad_sig_req),
        Err(ClientError::Refused(Refusal::BadSignature))
    );
    assert_eq!(transport.calls, 2);

    // 3. NoSuchAttribute is returned without retrying.
    assert_eq!(
        client.submit(&mut transport, "missing/attr", b"original".to_vec()),
        Err(ClientError::Refused(Refusal::NoSuchAttribute))
    );
    assert_eq!(transport.calls, 3);

    // 4. NotAnAppendList is returned without retrying.
    assert_eq!(
        client.submit(&mut transport, OTHER_ATTR, b"original".to_vec()),
        Err(ClientError::Refused(Refusal::NotAnAppendList))
    );
    assert_eq!(transport.calls, 4);

    // 5. NotOpened is returned without retrying and leaves no state behind.
    assert_eq!(
        client.submit(&mut transport, ATTR, b"original".to_vec()),
        Err(ClientError::Refused(Refusal::NotOpened))
    );
    assert_eq!(transport.calls, 5);
    assert_eq!(transport.server.read(ATTR, None, None), Ok(&[][..]));
    assert_eq!(
        transport.server.pending(ATTR, &owner.verifying_key()),
        Ok(Vec::new())
    );
}

#[test]
fn offline_replay_tampered_payload_never_collides_with_valid_idempotent_replay() {
    let owner = signing_key(10);
    let member = signing_key(11);
    let attacker = signing_key(12);
    let mut server = open_server(&owner, &[member.verifying_key()]);
    let client = AppendListClient::new(&member);

    let authentic = client.request(ATTR, b"verified-entry".to_vec());
    assert_eq!(
        client.resubmit(&mut server, &authentic),
        Ok(Landed::Appended(0))
    );

    // Mutating object bytes while keeping the recorded hash and signature must
    // be refused before idempotency lookup can return AlreadyAppended(0).
    let mut tampered_body = authentic.clone();
    tampered_body.object = b"substituted-entry".to_vec();
    assert_eq!(
        client.resubmit(&mut server, &tampered_body),
        Err(ClientError::Refused(Refusal::HashMismatch))
    );

    // Swapping the signature while keeping object and hash must also be
    // refused before idempotency lookup.
    let mut tampered_sig = authentic.clone();
    tampered_sig.signature =
        SubmissionRequest::sign(ATTR, b"verified-entry".to_vec(), &attacker).signature;
    assert_eq!(
        client.resubmit(&mut server, &tampered_sig),
        Err(ClientError::Refused(Refusal::BadSignature))
    );

    // Replaying the unmodified authentic request still returns Appended(0) with
    // exactly one entry in the list.
    assert_eq!(
        client.resubmit(&mut server, &authentic),
        Ok(Landed::Appended(0))
    );
    let entries = server.read(ATTR, None, None);
    assert!(entries.is_ok());
    if let Ok(list) = entries {
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].seq, 0);
        assert_eq!(list[0].hash, authentic.hash);
    }
}

#[test]
fn offline_replay_with_attempts_zero_clamps_to_single_attempt_and_preserves_idempotency() {
    let owner = signing_key(20);
    let member = signing_key(21);
    let server = open_server(&owner, &[member.verifying_key()]);
    let mut transport = FaultInjectingTransport::new(server, 0, 1);

    let client = AppendListClient::new(&member).with_attempts(0);
    let req = client.request(ATTR, b"clamped-once".to_vec());

    // First call runs exactly once, delivers to server, then loses the reply.
    assert_eq!(
        client.resubmit(&mut transport, &req),
        Err(ClientError::Transport(TransportFault::ReplyLost))
    );
    assert_eq!(transport.calls, 1);
    assert_eq!(transport.delivered, 1);

    // Replaying the same request recovers the original sequence without
    // creating a duplicate entry.
    assert_eq!(
        client.resubmit(&mut transport, &req),
        Ok(Landed::Appended(0))
    );
    assert_eq!(transport.calls, 2);
    assert_eq!(transport.delivered, 2);
    assert_eq!(
        client.state(&mut transport, ATTR, b"clamped-once"),
        Ok(Some(SubmissionState::Appended(0)))
    );
    if let Ok(entries) = transport.server.read(ATTR, None, None) {
        assert_eq!(entries.len(), 1);
    }
}

#[test]
fn offline_replay_distinct_submitters_of_same_object_remain_independent_entries() {
    let owner = signing_key(30);
    let member_a = signing_key(31);
    let member_b = signing_key(32);
    let outsider = signing_key(33);
    let mut server = open_server(
        &owner,
        &[member_a.verifying_key(), member_b.verifying_key()],
    );

    let client_a = AppendListClient::new(&member_a);
    let client_b = AppendListClient::new(&member_b);
    let client_out = AppendListClient::new(&outsider);

    let payload = b"shared-content-object".to_vec();
    let req_a = client_a.request(ATTR, payload.clone());
    let req_b = client_b.request(ATTR, payload.clone());
    let req_out = client_out.request(ATTR, payload.clone());

    assert_eq!(
        client_a.resubmit(&mut server, &req_a),
        Ok(Landed::Appended(0))
    );
    assert_eq!(
        client_b.resubmit(&mut server, &req_b),
        Ok(Landed::Appended(1))
    );
    assert_eq!(
        client_out.resubmit(&mut server, &req_out),
        Ok(Landed::Pending(SubmissionId(0)))
    );

    // Offline replays preserve each submitter's own sequence or pending id.
    assert_eq!(
        client_a.resubmit(&mut server, &req_a),
        Ok(Landed::Appended(0))
    );
    assert_eq!(
        client_b.resubmit(&mut server, &req_b),
        Ok(Landed::Appended(1))
    );
    assert_eq!(
        client_out.resubmit(&mut server, &req_out),
        Ok(Landed::Pending(SubmissionId(0)))
    );

    if let Ok(entries) = server.read(ATTR, None, None) {
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].submitter, member_a.verifying_key());
        assert_eq!(entries[1].submitter, member_b.verifying_key());
    }
    if let Ok(pending) = server.pending(ATTR, &owner.verifying_key()) {
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].submitter, outsider.verifying_key());
    }
}

#[test]
fn offline_replay_survives_close_reopen_and_approval_lifecycle_transitions() {
    let owner = signing_key(40);
    let outsider = signing_key(41);
    let mut server = open_server(&owner, &[]);
    let client = AppendListClient::new(&outsider);

    let req = client.request(ATTR, b"queued-comment".to_vec());
    assert_eq!(
        client.resubmit(&mut server, &req),
        Ok(Landed::Pending(SubmissionId(0)))
    );

    // Closing the list does not break idempotent replay of an already-pending submission.
    assert!(server.close(ATTR, &owner.verifying_key()).is_ok());
    assert_eq!(
        client.resubmit(&mut server, &req),
        Ok(Landed::Pending(SubmissionId(0)))
    );
    assert_eq!(
        server.approve(ATTR, &owner.verifying_key(), SubmissionId(0)),
        Err(Refusal::NotOpened)
    );

    // Reopening and approving transitions the submission to Appended(0).
    assert!(server.open(ATTR, &owner.verifying_key()).is_ok());
    assert_eq!(
        server.approve(ATTR, &owner.verifying_key(), SubmissionId(0)),
        Ok(0)
    );

    // Closing again still permits idempotent replay to observe Appended(0).
    assert!(server.close(ATTR, &owner.verifying_key()).is_ok());
    assert_eq!(client.resubmit(&mut server, &req), Ok(Landed::Appended(0)));
    assert_eq!(
        client.state(&mut server, ATTR, b"queued-comment"),
        Ok(Some(SubmissionState::Appended(0)))
    );
    if let Ok(pending) = server.pending(ATTR, &owner.verifying_key()) {
        assert!(pending.is_empty());
    }
}

#[test]
fn offline_replay_state_polling_retries_transport_faults_but_stops_on_refusal() {
    let owner = signing_key(50);
    let member = signing_key(51);
    let mut server = open_server(&owner, &[member.verifying_key()]);
    assert!(server.declare_other_attribute(OTHER_ATTR).is_ok());

    let client = AppendListClient::new(&member).with_attempts(4);
    assert_eq!(
        client.submit(&mut server, ATTR, b"polled-entry".to_vec()),
        Ok(Landed::Appended(0))
    );

    // Transient RequestLost + ReplyLost faults are retried until the answer arrives.
    let mut flaky = FaultInjectingTransport::new(server, 1, 2);
    assert_eq!(
        client.state(&mut flaky, ATTR, b"polled-entry"),
        Ok(Some(SubmissionState::Appended(0)))
    );
    assert_eq!(flaky.calls, 4);
    assert_eq!(flaky.delivered, 3);

    // Protocol refusals on state polling are never retried.
    assert_eq!(
        client.state(&mut flaky, "missing/attr", b"polled-entry"),
        Err(ClientError::Refused(Refusal::NoSuchAttribute))
    );
    assert_eq!(flaky.calls, 5);
    assert_eq!(
        client.state(&mut flaky, OTHER_ATTR, b"polled-entry"),
        Err(ClientError::Refused(Refusal::NotAnAppendList))
    );
    assert_eq!(flaky.calls, 6);
}
