//! Cross-module property-based tests for `discovery_resolver`,
//! `envelope_outbox`, and `fanout_answer` (Run 20261224-161802).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome as ResolveOutcome, arbitrate};
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::envelope_outbox::{Finish, MAX_ATTEMPTS, Outbox, Outcome as OutboxOutcome};
use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn signed_announcement(
    sk: &SigningKey,
    node_id: [u8; 32],
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: format!("world-{seq}"),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(sk, ann).expect("valid announcement")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn discovery_resolver_arbitrate_selects_highest_valid_seq(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        registry_id in any::<[u8; 32]>(),
        base_seq in 1u64..10_000,
        step1 in 1u64..500,
        step2 in 1u64..500,
        now in 10_000u64..1_000_000,
    ) {
        let sk = SigningKey::from_bytes(&world_seed);
        let world_id = sk.verifying_key().to_bytes();
        let issued_at = now - 60;
        let expires_at = now + 3_600;

        let seq_low = base_seq;
        let seq_mid = base_seq + step1;
        let seq_high = seq_mid + step2;

        let a_low = signed_announcement(&sk, node_id, seq_low, issued_at, expires_at);
        let a_mid = signed_announcement(&sk, node_id, seq_mid, issued_at, expires_at);
        let a_high = signed_announcement(&sk, node_id, seq_high, issued_at, expires_at);

        let mut tampered = a_high.clone();
        tampered.signature[0] ^= 0xFF;

        let offers = vec![
            (Layer::Invite, Offer::Announcement(a_low)),
            (Layer::Pkarr, Offer::Announcement(a_high)),
            (Layer::Registry(registry_id), Offer::Announcement(a_mid)),
            (Layer::Registry([0xAA; 32]), Offer::Announcement(tampered)),
            (Layer::Registry([0xBB; 32]), Offer::Absent),
        ];

        let res = arbitrate(&world_id, offers, now).expect("arbitration should succeed");
        prop_assert_eq!(res.announcement.announcement.seq, seq_high);
        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert_eq!(res.considered.len(), 5);

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, o)| matches!(o, ResolveOutcome::Chosen))
            .count();
        let superseded_count = res
            .considered
            .iter()
            .filter(|(_, o)| matches!(o, ResolveOutcome::Superseded { .. }))
            .count();
        let refused_count = res
            .considered
            .iter()
            .filter(|(_, o)| matches!(o, ResolveOutcome::Refused(_)))
            .count();
        prop_assert_eq!(chosen_count, 1);
        prop_assert_eq!(superseded_count, 2);
        prop_assert_eq!(refused_count, 1);
    }

    #[test]
    fn envelope_outbox_tracks_counts_retries_and_reopen_durability(
        sender_seed in any::<[u8; 32]>(),
        recipient_seed in any::<[u8; 32]>(),
        audience_seed in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000,
        deliver_first in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("outbox.jsonl");

        let sender_sk = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&sender_sk.verifying_key().to_bytes());
        let to_hex = hex_lower(&SigningKey::from_bytes(&recipient_seed).verifying_key().to_bytes());
        let aud_hex = hex_lower(&SigningKey::from_bytes(&audience_seed).verifying_key().to_bytes());

        let env1 = Envelope::signed(
            &sender_sk,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            &aud_hex,
            None,
            now,
        )
        .expect("signed envelope 1");
        let env2 = Envelope::signed(
            &sender_sk,
            EnvelopeKind::FriendRequest,
            &from_hex,
            &to_hex,
            &aud_hex,
            None,
            now + 1,
        )
        .expect("signed envelope 2");
        let id1 = env1.id.clone();
        let id2 = env2.id.clone();
        prop_assume!(id1 != id2);

        let mut outbox = Outbox::open(&path).expect("open empty outbox");
        prop_assert!(outbox.is_empty());

        let target1 = iroh::SecretKey::from_bytes(&recipient_seed).public().to_string();
        let target2 = iroh::SecretKey::from_bytes(&audience_seed).public().to_string();
        outbox.enqueue(&target1, env1).expect("enqueue 1");
        outbox.enqueue(&target2, env2).expect("enqueue 2");
        prop_assert_eq!(outbox.len(), 2);
        prop_assert_eq!(outbox.pending_count(), 2);
        prop_assert_eq!(outbox.finished_count(), 0);
        prop_assert_eq!(outbox.due_count(now), 2);

        if deliver_first {
            outbox
                .record(&id1, now + 10, OutboxOutcome::Delivered)
                .expect("record delivered");
            prop_assert_eq!(outbox.entry(&id1).and_then(|e| e.finish), Some(Finish::Delivered));
        } else {
            outbox
                .record(&id1, now + 10, OutboxOutcome::Refused("policy".to_owned()))
                .expect("record refused");
            prop_assert_eq!(outbox.entry(&id1).and_then(|e| e.finish), Some(Finish::Refused));
        }

        // Exhaust retries on env2 until MAX_ATTEMPTS triggers Finish::GaveUp.
        for attempt in 0..MAX_ATTEMPTS {
            let t = now + 100 + u64::from(attempt) * 1_000_000;
            outbox
                .record(&id2, t, OutboxOutcome::Retry("transient".to_owned()))
                .expect("record retry");
        }
        prop_assert_eq!(outbox.entry(&id2).and_then(|e| e.finish), Some(Finish::GaveUp));
        prop_assert_eq!(outbox.pending_count(), 0);
        prop_assert_eq!(outbox.finished_count(), 2);
        prop_assert_eq!(outbox.due_count(now + 10_000_000), 0);

        // Reopen journal and confirm exact state survives replay.
        let reopened = Outbox::open(&path).expect("reopen outbox");
        prop_assert_eq!(reopened.len(), 2);
        prop_assert_eq!(reopened.pending_count(), 0);
        prop_assert_eq!(reopened.finished_count(), 2);
        prop_assert_eq!(reopened.entry(&id2).and_then(|e| e.finish), Some(Finish::GaveUp));
    }

    #[test]
    fn fanout_collector_deadline_completeness_and_limit_invariants(
        local_vals in prop::collection::vec(any::<u32>(), 0..4),
        remote_vals in prop::collection::vec(any::<u32>(), 0..4),
        deadline in 100u64..10_000,
        arrival_delta in -50i64..50i64,
        stop_at_limit in any::<bool>(),
    ) {
        let mut collector = FanoutCollector::new(
            "local-node".to_owned(),
            local_vals.clone(),
            10,
            deadline,
        );
        collector
            .plan("peer-1", vec!["local-node".to_owned(), "peer-1".to_owned()])
            .expect("plan peer-1");
        collector
            .plan("peer-2", vec!["local-node".to_owned(), "peer-2".to_owned()])
            .expect("plan peer-2");

        // Duplicate plan fails.
        prop_assert_eq!(
            collector.plan("peer-1", vec!["local-node".to_owned(), "peer-1".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-1".to_owned()))
        );
        prop_assert_eq!(collector.planned_count(), 2);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 2);

        // StatusNeedsResponse rejects Answered/Empty via record_status.
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );

        let arrival_at = if arrival_delta >= 0 {
            deadline.saturating_add(arrival_delta as u64)
        } else {
            deadline.saturating_sub(arrival_delta.unsigned_abs())
        };
        collector
            .record_answer(
                "peer-1",
                remote_vals.clone(),
                "sig-peer-1".to_owned(),
                None,
                arrival_at,
            )
            .expect("record answer");

        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 1);

        let late = arrival_at >= deadline;
        if stop_at_limit {
            let ans = collector.finish_at_limit();
            if late {
                prop_assert!(ans.is_partial());
                prop_assert_eq!(ans.results.len(), local_vals.len());
            } else {
                prop_assert!(ans.is_complete());
                prop_assert_eq!(ans.completeness, Some(Completeness::Complete));
                prop_assert_eq!(ans.results.len(), local_vals.len() + remote_vals.len());
            }
        } else {
            let ans = collector.finish();
            // peer-2 was never recorded -> Timeout -> Partial.
            prop_assert!(ans.is_partial());
            prop_assert_eq!(ans.completeness, Some(Completeness::Partial));
            prop_assert!(ans.unanswered_count() >= 1);
        }
    }
}
