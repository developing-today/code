//! Cross-module property-based tests for `admission` and `announcement`
//! (audit batch `20261223-110619`, slice `admission_announcement`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use ed25519_dalek::SigningKey;
use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope as SignedEnvelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{
    AdmissionPipeline, MemoryOperationLedger, MemoryOutboxJournal, OperationId, Reauthorizer,
};
use id_sync::admission::{SYNC_DOMAIN, SyncAdmission};
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

struct AllowReauthorizer;

impl Reauthorizer for AllowReauthorizer {
    fn policy_epoch(&self) -> u64 {
        0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

fn arb_valid_announcement(world_id: [u8; 32]) -> impl Strategy<Value = Announcement> {
    (
        "[a-zA-Z0-9 _-]{1,32}",
        "[a-zA-Z0-9 ._-]{0,64}",
        any::<bool>(),
        any::<[u8; 32]>(),
        prop::option::of("[a-z0-9]{1,12}"),
        arb_occupancy(),
        prop::collection::vec("[a-z0-9-]{1,12}", 0..=4),
        arb_visibility(),
        1_000_000_u64..2_000_000_000_u64,
        1_u64..=MAX_LIFETIME_SECONDS,
        any::<u64>(),
        prop::option::of(any::<[u8; 32]>()),
    )
        .prop_map(
            move |(
                name,
                description,
                is_endpoint,
                subject_bytes,
                relay_sub,
                occupancy,
                tags,
                visibility,
                issued_at,
                lifetime,
                seq,
                facts_hash,
            )| {
                let subject = if is_endpoint {
                    Subject::Endpoint {
                        node_id: subject_bytes,
                        relay: relay_sub.map(|sub| format!("https://{sub}.relay.example")),
                    }
                } else {
                    Subject::Program {
                        content_hash: subject_bytes,
                    }
                };
                Announcement {
                    world_id,
                    name,
                    description,
                    subject,
                    occupancy,
                    tags,
                    visibility,
                    issued_at,
                    expires_at: issued_at + lifetime,
                    seq,
                    facts_hash,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_announcement_sign_verify_cbor_roundtrip(
        key_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,24}",
        description in "[a-zA-Z0-9 ._-]{0,48}",
        is_endpoint in any::<bool>(),
        subject_bytes in any::<[u8; 32]>(),
        relay_sub in prop::option::of("[a-z0-9]{1,10}"),
        occupancy in arb_occupancy(),
        tags in prop::collection::vec("[a-z0-9-]{1,10}", 0..=4),
        visibility in arb_visibility(),
        issued_at in 1_000_000_u64..2_000_000_000_u64,
        lifetime in 1_u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let world_id = key.verifying_key().to_bytes();
        let subject = if is_endpoint {
            Subject::Endpoint {
                node_id: subject_bytes,
                relay: relay_sub.map(|sub| format!("https://{sub}.relay.example")),
            }
        } else {
            Subject::Program {
                content_hash: subject_bytes,
            }
        };
        let announcement = Announcement {
            world_id,
            name,
            description,
            subject,
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at: issued_at + lifetime,
            seq,
            facts_hash,
        };

        let signed = SignedAnnouncement::sign(&key, announcement).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime - 1).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime).is_err());

        let bytes = signed.to_bytes().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(bytes.len() <= MAX_PACKET_BYTES);
        let decoded = SignedAnnouncement::from_bytes(&bytes).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());
    }

    #[test]
    fn prop_announcement_rejects_mismatched_signer_and_tampered_body(
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        seq in 0_u64..u64::MAX - 1,
    ) {
        prop_assume!(key_seed_a != key_seed_b);
        let key_a = SigningKey::from_bytes(&key_seed_a);
        let key_b = SigningKey::from_bytes(&key_seed_b);
        let world_a = key_a.verifying_key().to_bytes();
        prop_assume!(world_a != key_b.verifying_key().to_bytes());

        let ann = Announcement {
            world_id: world_a,
            name: "world-alpha".to_owned(),
            description: "signed discovery record".to_owned(),
            subject: Subject::Program { content_hash: [0xAB; 32] },
            occupancy: Occupancy::HasRoom,
            tags: vec!["coop".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 10_000,
            expires_at: 20_000,
            seq,
            facts_hash: None,
        };

        prop_assert!(SignedAnnouncement::sign(&key_b, ann.clone()).is_err());

        let mut signed = SignedAnnouncement::sign(&key_a, ann).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        signed.announcement.seq = seq + 1;
        prop_assert!(signed.verify().is_err());
    }

    #[test]
    fn prop_announcement_accepts_after_monotonic_per_world(
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        seq_prev in any::<u64>(),
        seq_next in any::<u64>(),
    ) {
        let base = |world_id: [u8; 32], seq: u64| Announcement {
            world_id,
            name: "w".to_owned(),
            description: String::new(),
            subject: Subject::Program { content_hash: [1; 32] },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Unlisted,
            issued_at: 100,
            expires_at: 200,
            seq,
            facts_hash: None,
        };
        let prev = base(world_a, seq_prev);
        let next_same = base(world_a, seq_next);
        prop_assert!(next_same.accepts_after(None).is_ok());
        prop_assert_eq!(next_same.accepts_after(Some(&prev)).is_ok(), seq_next > seq_prev);

        if world_b != world_a {
            let next_other = base(world_b, seq_prev.saturating_add(1));
            prop_assert!(next_other.accepts_after(Some(&prev)).is_err());
        }
    }

    #[test]
    fn prop_announcement_field_caps_and_raw_ip_relay_fail_closed(
        extra in 1_usize..16,
        ip_a in 1_u8..254,
        ip_b in 0_u8..255,
        port in 1024_u16..65000,
    ) {
        let valid_base = Announcement {
            world_id: [7; 32],
            name: "ok".to_owned(),
            description: "ok".to_owned(),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            occupancy: Occupancy::NearFull,
            tags: vec!["lan".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 1_000,
            expires_at: 1_000 + MAX_LIFETIME_SECONDS,
            seq: 1,
            facts_hash: None,
        };
        prop_assert!(valid_base.validate().is_ok());

        let mut bad_name = valid_base.clone();
        bad_name.name = "a".repeat(MAX_NAME_CHARS + extra);
        prop_assert!(bad_name.validate().is_err());

        let mut bad_desc = valid_base.clone();
        bad_desc.description = "b".repeat(MAX_DESCRIPTION_CHARS + extra);
        prop_assert!(bad_desc.validate().is_err());

        let mut bad_tags = valid_base.clone();
        bad_tags.tags = (0..MAX_TAGS + 1).map(|i| format!("t{i}")).collect();
        prop_assert!(bad_tags.validate().is_err());

        let mut bad_life = valid_base.clone();
        bad_life.expires_at = bad_life.issued_at + MAX_LIFETIME_SECONDS + extra as u64;
        prop_assert!(bad_life.validate().is_err());

        let mut bad_ip = valid_base;
        bad_ip.subject = Subject::Endpoint {
            node_id: [8; 32],
            relay: Some(format!("https://{ip_a}.{ip_b}.1.1:{port}")),
        };
        prop_assert!(bad_ip.validate().is_err());
    }

    #[test]
    fn prop_sync_admission_rejects_foreign_domain_and_garbage_payload(
        domain_suffix in "[a-z]{1,12}",
        garbage in prop::collection::vec(any::<u8>(), 1..64),
        now_ms in 0_u64..1_000_000_u64,
    ) {
        let dir = tempfile::tempdir()?;
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), 0)?;
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let pipeline = AdmissionPipeline::new(
            gate,
            Arc::new(AllowReauthorizer),
            Arc::new(MemoryOperationLedger::new()),
            Arc::new(MemoryOutboxJournal::new()),
        );
        let admission = SyncAdmission::new(pipeline, Arc::new(Mutex::new(RevocationRegistry::new())));
        let ctx = AdmissionContext::new("alice", "tenant-a", "admission:write")?;
        let op_id = OperationId::new(format!("op-{domain_suffix}-{now_ms}"))?;

        let foreign_domain = format!("id/not-sync-{domain_suffix}");
        let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &garbage)?;
        let envelope = SignedEnvelope {
            body: Body {
                domain: foreign_domain,
                context: "tenant-a".to_owned(),
                subject: None,
                graph: None,
                predecessor: None,
                signer_id: "alice".to_owned(),
                key: [0x11; 32],
                suite: SUITE_ED25519.to_owned(),
                payload_id,
                payload_length: garbage.len() as u64,
            },
            payload: garbage.clone(),
            signature: [0_u8; 64],
        };
        let err = admission
            .admit(&mut store, op_id.clone(), &envelope, &ctx, now_ms)
            .unwrap_err();
        prop_assert_eq!(err.stage(), "gate");

        let mut bad_payload_env = envelope;
        bad_payload_env.body.domain = SYNC_DOMAIN.to_owned();
        let err2 = admission
            .admit(&mut store, op_id, &bad_payload_env, &ctx, now_ms)
            .unwrap_err();
        prop_assert_eq!(err2.stage(), "gate");
    }
}
