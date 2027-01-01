//! Defensive offline-replay verification tests for `id_cli::protocol`.
//!
//! Exercises the `id_cli::protocol` facade (which re-exports `id_sync::protocol::*`)
//! across exact postcard frame decoding, signed-envelope domain separation,
//! operation-ID replay idempotency and conflict rejection, reserved archive-reference
//! tag refusal, cryptographic payload/signature tamper rejection, commit-time
//! reauthorization enforcement, durable restart idempotency, and wire-classification
//! invariants.

use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize, Ordering},
};

use ed25519_dalek::SigningKey;
use id_cli::protocol::{
    MAX_META_STREAMS_PER_CONNECTION, MAX_REQUEST_BYTES, META_ALPN, META_PROTOCOL_DOMAIN, MatchKind,
    MetaProtocolAdmission, MetaProtocolAdmissionOutcome, MetaRequest, WirePlacement,
    WirePublication, decode_meta_exact, match_kind,
};
use id_core::{
    admission_gate::{
        AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
        ScopeBindingAuthorizer, StaticSignerDirectory,
    },
    id_shape::HashProfile,
    signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519},
};
use id_store::admission::{
    AdmissionPipeline, LifecycleRejection, MemoryOperationLedger, MemoryOutboxJournal, OperationId,
    Reauthorizer,
};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Reauthorizer backed by an atomic policy epoch and toggleable revocation flag.
struct ToggleReauthorizer {
    epoch: AtomicU64,
    revoked: std::sync::atomic::AtomicBool,
}

impl ToggleReauthorizer {
    fn allowing(epoch: u64) -> Self {
        Self {
            epoch: AtomicU64::new(epoch),
            revoked: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn revoke(&self, next_epoch: u64) {
        self.epoch.store(next_epoch, Ordering::SeqCst);
        self.revoked.store(true, Ordering::SeqCst);
    }
}

impl Reauthorizer for ToggleReauthorizer {
    fn policy_epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    fn reauthorize(
        &self,
        receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        if self.revoked.load(Ordering::SeqCst) {
            return Err(AdmissionRejection::Unauthorized {
                problem: format!("signer {} revoked at commit time", receipt.signer_id()),
            });
        }
        Ok(())
    }
}

fn build_gate(signer_id: &str, key: &SigningKey) -> AdmissionGate {
    let mut directory = StaticSignerDirectory::new();
    directory.register(signer_id, key.verifying_key().to_bytes());
    let policy = GatePolicy::admitting([META_PROTOCOL_DOMAIN.to_owned()]);
    AdmissionGate::new(policy, directory, ScopeBindingAuthorizer)
}

fn build_memory_admission(
    signer_id: &str,
    key: &SigningKey,
    reauthorizer: Arc<dyn Reauthorizer>,
) -> MetaProtocolAdmission {
    let gate = build_gate(signer_id, key);
    let pipeline = AdmissionPipeline::new(
        gate,
        reauthorizer,
        Arc::new(MemoryOperationLedger::new()),
        Arc::new(MemoryOutboxJournal::new()),
    );
    MetaProtocolAdmission::new(pipeline)
}

fn sign_meta_carrier(
    domain: &str,
    context: &str,
    signer_id: &str,
    key: &SigningKey,
    payload: Vec<u8>,
) -> Result<Envelope, Box<dyn std::error::Error>> {
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload)?;
    let payload_length = u64::try_from(payload.len())?;
    let body = Body {
        domain: domain.to_owned(),
        context: context.to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length,
    };
    Ok(Envelope::sign(body, payload, key)?)
}

#[test]
fn decode_meta_exact_rejects_trailing_bytes_and_truncated_frames() -> TestResult {
    let put_req = MetaRequest::Put {
        filename: "docs/replay.txt".to_owned(),
        hash: Hash::from_bytes([0xAB; 32]),
    };
    let encoded = postcard::to_allocvec(&put_req)?;
    let decoded: MetaRequest = decode_meta_exact(&encoded)?;
    assert!(matches!(
        decoded,
        MetaRequest::Put { ref filename, hash }
            if filename == "docs/replay.txt" && hash == Hash::from_bytes([0xAB; 32])
    ));

    // Appending a single padding byte must fail closed.
    let mut padded = encoded.clone();
    padded.push(0x00);
    let err = match decode_meta_exact::<MetaRequest>(&padded) {
        Ok(val) => return Err(format!("expected trailing-byte rejection, got {val:?}").into()),
        Err(err) => err,
    };
    assert!(
        err.to_string().contains("trailing bytes"),
        "unexpected error: {err}"
    );

    // Concatenating a second complete request must also fail closed.
    let mut concatenated = postcard::to_allocvec(&MetaRequest::Whoami)?;
    concatenated.extend_from_slice(&postcard::to_allocvec(&MetaRequest::List)?);
    let concat_err = match decode_meta_exact::<MetaRequest>(&concatenated) {
        Ok(val) => {
            return Err(format!("expected concatenated-frame rejection, got {val:?}").into());
        }
        Err(err) => err,
    };
    assert!(
        concat_err.to_string().contains("trailing bytes"),
        "unexpected error: {concat_err}"
    );

    // Empty and truncated frames must fail closed.
    assert!(decode_meta_exact::<MetaRequest>(&[]).is_err());
    let truncated = &encoded[..encoded.len() - 1];
    assert!(decode_meta_exact::<MetaRequest>(truncated).is_err());
    Ok(())
}

#[test]
fn meta_protocol_admission_commits_and_replays_idempotently_without_reexecuting_commit()
-> TestResult {
    let key = SigningKey::from_bytes(&[0x11; 32]);
    let reauth = Arc::new(ToggleReauthorizer::allowing(7));
    let admission = build_memory_admission("peer-alpha", &key, reauth);
    let ctx = AdmissionContext::new("peer-alpha", "tenant-a", "tenant-a")?;

    let req = MetaRequest::SetTag {
        subject: b"notes/plan.md".to_vec(),
        key: b"status".to_vec(),
        value: Some(b"active".to_vec()),
    };
    let carrier = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-a",
        "peer-alpha",
        &key,
        postcard::to_allocvec(&req)?,
    )?;
    let op_id = OperationId::new("meta-op-001")?;
    let commits = AtomicUsize::new(0);

    let first = admission.admit_request(op_id.clone(), &carrier, &ctx, |decoded| {
        commits.fetch_add(1, Ordering::SeqCst);
        assert!(matches!(decoded, MetaRequest::SetTag { .. }));
        Ok("committed-v1")
    })?;

    let first_receipt = match first {
        MetaProtocolAdmissionOutcome::Committed {
            receipt,
            policy_epoch,
            result,
            ..
        } => {
            assert_eq!(policy_epoch, 7);
            assert_eq!(result, "committed-v1");
            receipt
        }
        MetaProtocolAdmissionOutcome::AlreadyCommitted { .. } => {
            return Err("first admission unexpectedly reported AlreadyCommitted".into());
        }
    };
    assert_eq!(commits.load(Ordering::SeqCst), 1);

    // Replaying the exact same operation ID and signed carrier must be idempotent.
    let second = admission.admit_request(op_id, &carrier, &ctx, |_decoded| {
        commits.fetch_add(1, Ordering::SeqCst);
        Ok("must-not-run")
    })?;
    match second {
        MetaProtocolAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt, first_receipt);
        }
        MetaProtocolAdmissionOutcome::Committed { .. } => {
            return Err("exact replay unexpectedly re-committed".into());
        }
    }
    assert_eq!(
        commits.load(Ordering::SeqCst),
        1,
        "commit closure must never re-execute on idempotent replay"
    );
    Ok(())
}

#[test]
fn meta_protocol_admission_rejects_conflicting_payload_reuse_of_committed_operation_id()
-> TestResult {
    let key = SigningKey::from_bytes(&[0x22; 32]);
    let reauth = Arc::new(ToggleReauthorizer::allowing(3));
    let admission = build_memory_admission("peer-beta", &key, reauth);
    let ctx = AdmissionContext::new("peer-beta", "tenant-b", "tenant-b")?;

    let req_v1 = MetaRequest::SetTag {
        subject: b"doc.txt".to_vec(),
        key: b"rev".to_vec(),
        value: Some(b"1".to_vec()),
    };
    let req_v2 = MetaRequest::SetTag {
        subject: b"doc.txt".to_vec(),
        key: b"rev".to_vec(),
        value: Some(b"2".to_vec()),
    };
    let carrier_v1 = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-b",
        "peer-beta",
        &key,
        postcard::to_allocvec(&req_v1)?,
    )?;
    let carrier_v2 = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-b",
        "peer-beta",
        &key,
        postcard::to_allocvec(&req_v2)?,
    )?;
    let op_id = OperationId::new("meta-op-conflict")?;
    let commits = AtomicUsize::new(0);

    let first = admission.admit_request(op_id.clone(), &carrier_v1, &ctx, |_| {
        commits.fetch_add(1, Ordering::SeqCst);
        Ok(())
    })?;
    assert!(matches!(
        first,
        MetaProtocolAdmissionOutcome::Committed { .. }
    ));

    let conflict = admission.admit_request(op_id.clone(), &carrier_v2, &ctx, |_| {
        commits.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    assert!(
        matches!(
            conflict,
            Err(LifecycleRejection::Replay { ref operation_id, .. }) if *operation_id == op_id
        ),
        "expected Replay rejection on conflicting payload reuse, got {conflict:?}"
    );
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn meta_protocol_admission_rejects_wrong_domain_and_corrupt_postcard_before_commit() -> TestResult {
    let key = SigningKey::from_bytes(&[0x33; 32]);
    let reauth = Arc::new(ToggleReauthorizer::allowing(1));
    let admission = build_memory_admission("peer-gamma", &key, reauth);
    let ctx = AdmissionContext::new("peer-gamma", "tenant-c", "tenant-c")?;
    let commits = AtomicUsize::new(0);

    let wrong_domain = sign_meta_carrier(
        "id/sync/other",
        "tenant-c",
        "peer-gamma",
        &key,
        postcard::to_allocvec(&MetaRequest::List)?,
    )?;
    let domain_res = admission.admit_request(
        OperationId::new("meta-op-wrong-domain")?,
        &wrong_domain,
        &ctx,
        |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
    );
    assert!(
        matches!(
            domain_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field {
                    field: "domain",
                    ..
                }
            )))
        ),
        "expected domain rejection, got {domain_res:?}"
    );

    let corrupt_payload = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-c",
        "peer-gamma",
        &key,
        vec![0xFF, 0xFF, 0xFF, 0xFF],
    )?;
    let payload_res = admission.admit_request(
        OperationId::new("meta-op-corrupt-postcard")?,
        &corrupt_payload,
        &ctx,
        |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
    );
    assert!(
        matches!(
            payload_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field {
                    field: "payload",
                    ..
                }
            )))
        ),
        "expected payload decode rejection, got {payload_res:?}"
    );
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn meta_protocol_admission_refuses_reserved_archive_reference_tags_on_set_and_del() -> TestResult {
    let key = SigningKey::from_bytes(&[0x44; 32]);
    let reauth = Arc::new(ToggleReauthorizer::allowing(2));
    let admission = build_memory_admission("peer-delta", &key, reauth);
    let ctx = AdmissionContext::new("peer-delta", "tenant-d", "tenant-d")?;
    let commits = AtomicUsize::new(0);

    let reserved_keys: [&[u8]; 3] = [b"archive.rename", b"archive.replace", b"archive.owner"];
    for (idx, reserved) in reserved_keys.iter().enumerate() {
        let set_req = MetaRequest::SetTag {
            subject: b"target.txt".to_vec(),
            key: (*reserved).to_vec(),
            value: Some(b"foreign.archive.1".to_vec()),
        };
        let set_carrier = sign_meta_carrier(
            META_PROTOCOL_DOMAIN,
            "tenant-d",
            "peer-delta",
            &key,
            postcard::to_allocvec(&set_req)?,
        )?;
        let set_res = admission.admit_request(
            OperationId::new(format!("meta-op-set-reserved-{idx}"))?,
            &set_carrier,
            &ctx,
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        );
        assert!(
            matches!(
                set_res,
                Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
            ),
            "SetTag for reserved key {:?} was not rejected by Policy: {set_res:?}",
            String::from_utf8_lossy(reserved)
        );

        let del_req = MetaRequest::DelTag {
            subject: b"target.txt".to_vec(),
            key: (*reserved).to_vec(),
            value: None,
        };
        let del_carrier = sign_meta_carrier(
            META_PROTOCOL_DOMAIN,
            "tenant-d",
            "peer-delta",
            &key,
            postcard::to_allocvec(&del_req)?,
        )?;
        let del_res = admission.admit_request(
            OperationId::new(format!("meta-op-del-reserved-{idx}"))?,
            &del_carrier,
            &ctx,
            |_| {
                commits.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        );
        assert!(
            matches!(
                del_res,
                Err(LifecycleRejection::Gate(AdmissionRejection::Policy { .. }))
            ),
            "DelTag for reserved key {:?} was not rejected by Policy: {del_res:?}",
            String::from_utf8_lossy(reserved)
        );
    }
    assert_eq!(commits.load(Ordering::SeqCst), 0);

    // Non-reserved key sharing the `archive.` prefix must still be admitted.
    let benign_req = MetaRequest::SetTag {
        subject: b"target.txt".to_vec(),
        key: b"archive.notes".to_vec(),
        value: Some(b"ok".to_vec()),
    };
    let benign_carrier = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-d",
        "peer-delta",
        &key,
        postcard::to_allocvec(&benign_req)?,
    )?;
    let benign_res = admission.admit_request(
        OperationId::new("meta-op-benign-archive-notes")?,
        &benign_carrier,
        &ctx,
        |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
    )?;
    assert!(matches!(
        benign_res,
        MetaProtocolAdmissionOutcome::Committed { .. }
    ));
    assert_eq!(commits.load(Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn meta_protocol_admission_rejects_tampered_payload_and_forged_signature() -> TestResult {
    let key = SigningKey::from_bytes(&[0x55; 32]);
    let reauth = Arc::new(ToggleReauthorizer::allowing(5));
    let admission = build_memory_admission("peer-eps", &key, reauth);
    let ctx = AdmissionContext::new("peer-eps", "tenant-e", "tenant-e")?;
    let commits = AtomicUsize::new(0);

    let req = MetaRequest::SetTag {
        subject: b"file.txt".to_vec(),
        key: b"tag".to_vec(),
        value: Some(b"hello".to_vec()),
    };

    // 1. Flip one bit in the Ed25519 signature.
    let mut bad_sig = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-e",
        "peer-eps",
        &key,
        postcard::to_allocvec(&req)?,
    )?;
    bad_sig.signature[0] ^= 0x01;
    let sig_res =
        admission.admit_request(OperationId::new("meta-op-bad-sig")?, &bad_sig, &ctx, |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
    assert!(
        matches!(
            sig_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::BadSignature))
        ),
        "expected BadSignature, got {sig_res:?}"
    );

    // 2. Mutate the last byte of the payload value (keeping length and postcard
    //    validity intact) so check_meta_carrier decodes it and AdmissionGate
    //    catches the BLAKE3 PayloadId digest mismatch.
    let mut bad_payload = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-e",
        "peer-eps",
        &key,
        postcard::to_allocvec(&req)?,
    )?;
    if let Some(last) = bad_payload.payload.last_mut() {
        *last = b'p';
    }
    let payload_res = admission.admit_request(
        OperationId::new("meta-op-bad-payload-digest")?,
        &bad_payload,
        &ctx,
        |_| {
            commits.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
    );
    assert!(
        matches!(
            payload_res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Payload(_)))
        ),
        "expected Payload digest rejection, got {payload_res:?}"
    );
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn meta_protocol_admission_enforces_commit_time_reauthorization_on_revoked_signer() -> TestResult {
    let key = SigningKey::from_bytes(&[0x66; 32]);
    let reauth = Arc::new(ToggleReauthorizer::allowing(10));
    let admission = build_memory_admission(
        "peer-zeta",
        &key,
        Arc::clone(&reauth) as Arc<dyn Reauthorizer>,
    );
    let ctx = AdmissionContext::new("peer-zeta", "tenant-z", "tenant-z")?;
    let commits = AtomicUsize::new(0);

    reauth.revoke(11);

    let carrier = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-z",
        "peer-zeta",
        &key,
        postcard::to_allocvec(&MetaRequest::MigrateTags)?,
    )?;
    let res = admission.admit_request(OperationId::new("meta-op-revoked")?, &carrier, &ctx, |_| {
        commits.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    assert!(
        matches!(
            res,
            Err(LifecycleRejection::Reauthorization(
                AdmissionRejection::Unauthorized { .. }
            ))
        ),
        "expected Reauthorization(Unauthorized), got {res:?}"
    );
    assert_eq!(commits.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn meta_protocol_admission_durable_survives_restart_idempotency_across_instances() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = SigningKey::from_bytes(&[0x77; 32]);
    let ctx = AdmissionContext::new("peer-durable", "tenant-dur", "tenant-dur")?;
    let op_id = OperationId::new("meta-op-durable-001")?;

    let req1 = MetaRequest::Put {
        filename: "durable/file.bin".to_owned(),
        hash: Hash::from_bytes([0x12; 32]),
    };
    let carrier1 = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-dur",
        "peer-durable",
        &key,
        postcard::to_allocvec(&req1)?,
    )?;

    let first_receipt = {
        let admission = MetaProtocolAdmission::durable(
            dir.path(),
            build_gate("peer-durable", &key),
            Arc::new(ToggleReauthorizer::allowing(1)),
        );
        match admission.admit_request(op_id.clone(), &carrier1, &ctx, |_| Ok(42_u32))? {
            MetaProtocolAdmissionOutcome::Committed {
                receipt, result, ..
            } => {
                assert_eq!(result, 42);
                receipt
            }
            MetaProtocolAdmissionOutcome::AlreadyCommitted { .. } => {
                return Err("fresh durable ledger unexpectedly reported AlreadyCommitted".into());
            }
        }
    };

    // Simulate process restart with a fresh MetaProtocolAdmission over the same directory.
    let restarted = MetaProtocolAdmission::durable(
        dir.path(),
        build_gate("peer-durable", &key),
        Arc::new(ToggleReauthorizer::allowing(2)),
    );
    let replay_commits = AtomicUsize::new(0);
    match restarted.admit_request(op_id.clone(), &carrier1, &ctx, |_| {
        replay_commits.fetch_add(1, Ordering::SeqCst);
        Ok(99_u32)
    })? {
        MetaProtocolAdmissionOutcome::AlreadyCommitted { receipt } => {
            assert_eq!(receipt, first_receipt);
        }
        MetaProtocolAdmissionOutcome::Committed { .. } => {
            return Err("restarted durable ledger failed to recognize committed op".into());
        }
    }
    assert_eq!(replay_commits.load(Ordering::SeqCst), 0);

    // Reusing the persisted operation ID with a different payload must fail closed.
    let req2 = MetaRequest::Put {
        filename: "durable/other.bin".to_owned(),
        hash: Hash::from_bytes([0x34; 32]),
    };
    let carrier2 = sign_meta_carrier(
        META_PROTOCOL_DOMAIN,
        "tenant-dur",
        "peer-durable",
        &key,
        postcard::to_allocvec(&req2)?,
    )?;
    let conflict = restarted.admit_request(op_id, &carrier2, &ctx, |_| {
        replay_commits.fetch_add(1, Ordering::SeqCst);
        Ok(0_u32)
    });
    assert!(
        matches!(conflict, Err(LifecycleRejection::Replay { .. })),
        "restarted durable ledger must reject conflicting replay: {conflict:?}"
    );
    assert_eq!(replay_commits.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn meta_request_is_write_classifies_all_variants_and_wire_constants_pinned() {
    assert_eq!(META_ALPN, b"/iroh-meta/3");
    assert_eq!(META_PROTOCOL_DOMAIN, "id/sync/meta");
    assert_eq!(MAX_REQUEST_BYTES, 1024 * 1024);
    assert_eq!(MAX_META_STREAMS_PER_CONNECTION, 16);

    let hash = Hash::from_bytes([0x5A; 32]);
    let dest = SecretKey::from_bytes(&[0x99; 32]).public();
    let placement = WirePlacement::PathMount {
        path: "/world".to_owned(),
    };
    let publication = WirePublication {
        world: "demo".to_owned(),
        placement: placement.clone(),
        acknowledge_shadow: false,
    };

    let writes = [
        MetaRequest::Put {
            filename: "a".to_owned(),
            hash,
        },
        MetaRequest::PutReplacing {
            filename: "a".to_owned(),
            hash,
        },
        MetaRequest::Delete {
            filename: "a".to_owned(),
        },
        MetaRequest::Rename {
            from: "a".to_owned(),
            to: "b".to_owned(),
        },
        MetaRequest::Copy {
            from: "a".to_owned(),
            to: "b".to_owned(),
        },
        MetaRequest::SetTag {
            subject: b"a".to_vec(),
            key: b"k".to_vec(),
            value: None,
        },
        MetaRequest::DelTag {
            subject: b"a".to_vec(),
            key: b"k".to_vec(),
            value: None,
        },
        MetaRequest::MigrateTags,
        MetaRequest::Send {
            name: "a".to_owned(),
            dest,
            dest_name: None,
            replace: false,
        },
        MetaRequest::Publish { publication },
        MetaRequest::Unpublish { placement },
    ];
    for req in &writes {
        assert!(req.is_write(), "expected write classification for {req:?}");
    }

    let reads = [
        MetaRequest::Get {
            filename: "a".to_owned(),
        },
        MetaRequest::List,
        MetaRequest::Find {
            query: "a".to_owned(),
            prefer_name: true,
        },
        MetaRequest::GetTags { subject: None },
        MetaRequest::SearchTags {
            query: "k:v".to_owned(),
        },
        MetaRequest::ListPeers,
        MetaRequest::Whoami,
        MetaRequest::AbuseCounters,
        MetaRequest::ListPublications,
    ];
    for req in &reads {
        assert!(!req.is_write(), "expected read classification for {req:?}");
    }

    assert!(MatchKind::Exact < MatchKind::Prefix);
    assert!(MatchKind::Prefix < MatchKind::Contains);
    assert_eq!(match_kind("alpha.txt", "alpha.txt"), Some(MatchKind::Exact));
    assert_eq!(match_kind("alpha.txt", "alpha"), Some(MatchKind::Prefix));
    assert_eq!(
        match_kind("my-alpha.txt", "alpha"),
        Some(MatchKind::Contains)
    );
    assert_eq!(match_kind("beta.txt", "alpha"), None);
}
