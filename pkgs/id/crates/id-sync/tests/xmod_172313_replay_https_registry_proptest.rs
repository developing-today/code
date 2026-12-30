//! Cross-module property-based tests for `replay`, `replay::https`,
//! and `registry` (Run 20261224-172313).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_REASON_CHARS, Registry, RegistryList, SignedRegistryList};
use id_sync::replay::{ALPN, DEFAULT_MAX_CONCURRENT_SLOTS, Progress, Replica};
use proptest::prelude::*;

fn signed_listed_announcement(
    sk: &SigningKey,
    node_id: [u8; 32],
    seq: u64,
    now: u64,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: format!("world-{seq}"),
        description: "registry proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["public".to_owned()],
        visibility: Visibility::Listed,
        issued_at: now - 30,
        expires_at: now + 3_600,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(sk, ann).expect("valid listed announcement")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registry_lifecycle_bytes_roundtrip_and_u64_max_seq_overflow_guard(
        reg_seed in any::<[u8; 32]>(),
        world1_seed in any::<[u8; 32]>(),
        world2_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000,
        reason in "[a-zA-Z0-9 _-]{1,40}",
    ) {
        let reg_sk = SigningKey::from_bytes(&reg_seed);
        let w1_sk = SigningKey::from_bytes(&world1_seed);
        let w2_sk = SigningKey::from_bytes(&world2_seed);
        let w1_id = w1_sk.verifying_key().to_bytes();
        let w2_id = w2_sk.verifying_key().to_bytes();
        prop_assume!(w1_id != w2_id);

        let mut reg = Registry::new(reg_sk.clone(), "open directory").expect("new registry");
        let a1 = signed_listed_announcement(&w1_sk, node_id, 1, now);
        let a2 = signed_listed_announcement(&w2_sk, node_id, 1, now);

        let seq1 = reg.include(a1.clone(), now).expect("include w1");
        prop_assert_eq!(seq1, 1);
        // Re-including identical announcement is idempotent.
        prop_assert_eq!(reg.include(a1, now).expect("idempotent include"), 1);

        let seq2 = reg.include(a2, now).expect("include w2");
        prop_assert_eq!(seq2, 2);

        // Overlong delist reason is rejected cleanly.
        let too_long = "x".repeat(MAX_REASON_CHARS + 1);
        prop_assert!(reg.delist(w2_id, &too_long, now).is_err());

        // Delisting w2 leaves a tombstone; retiring w1 quietly leaves neither.
        let seq3 = reg.delist(w2_id, &reason, now).expect("delist w2");
        prop_assert_eq!(seq3, 3);
        prop_assert!(reg.retire_quietly(&w1_id));
        prop_assert!(!reg.retire_quietly(&w1_id));

        let published = reg.publish(now).expect("publish list");
        let bytes = published.to_bytes().expect("to_bytes");
        let decoded = SignedRegistryList::from_bytes(&bytes).expect("from_bytes");
        decoded.verify_from(&reg.registry_key()).expect("verify_from");
        prop_assert!(decoded.list.entry(&w1_id).is_none());
        prop_assert!(decoded.list.tombstone(&w1_id).is_none());
        prop_assert_eq!(decoded.list.tombstone(&w2_id).map(|t| t.reason.as_str()), Some(reason.as_str()));

        // Overflow guard: resuming a registry at seq == u64::MAX must return Err, not panic or wrap.
        let max_list = RegistryList {
            registry_key: reg_sk.verifying_key().to_bytes(),
            policy: "max-seq".to_owned(),
            seq: u64::MAX,
            published_at: now,
            entries: Vec::new(),
            tombstones: Vec::new(),
        };
        let body = max_list.encode_body().expect("encode max_list");
        let sig = reg_sk.sign(&body).to_bytes();
        let max_signed = SignedRegistryList { list: max_list, signature: sig };
        let mut maxed = Registry::resume(reg_sk, &max_signed).expect("resume at u64::MAX");
        let fresh = signed_listed_announcement(&w1_sk, node_id, 2, now);
        prop_assert!(maxed.include(fresh, now).is_err());
        prop_assert!(maxed.delist(w1_id, "overflow-check", now).is_err());
    }

    #[test]
    fn replay_progress_and_replica_slot_invariants(
        copied in any::<usize>(),
        quarantined in any::<usize>(),
        has_next in any::<bool>(),
        slots in 1usize..=16,
    ) {
        prop_assert!(!ALPN.is_empty());
        prop_assert!(DEFAULT_MAX_CONCURRENT_SLOTS >= 1);

        let progress = Progress {
            next: if has_next { Some("cursor-1".to_owned()) } else { None },
            copied,
            quarantined,
        };
        prop_assert_eq!(progress.is_complete(), !has_next);
        prop_assert_eq!(progress.pinned(), copied.saturating_sub(quarantined));

        let dir = tempfile::tempdir().expect("tempdir");
        let replica = Replica::open_with_slots(dir.path(), &[], &[], slots).expect("open replica");
        prop_assert_eq!(replica.available_slots(), slots);
        prop_assert_eq!(replica.writer_count(), 0);
    }
}
