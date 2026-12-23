//! Property-based tests for `id_sync::registry`.
//!
//! Covers policy/reason length bounds, include/publish/resume round-trips,
//! signature and key-binding verification, delist vs retire_quietly semantics,
//! and cross-registry import filtering.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_announcement(seed: u8, seq: u64) -> SignedAnnouncement {
    let sk = key(seed);
    let world_id = sk.verifying_key().to_bytes();
    SignedAnnouncement::sign(
        &sk,
        Announcement {
            world_id,
            name: format!("World-{seed}"),
            description: "a test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: Some("https://relay.example".to_owned()),
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Public,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

proptest! {
    #[test]
    fn prop_policy_and_reason_length_bounds_enforced(
        reg_seed in 1u8..=100,
        world_seed in 101u8..=200,
        extra in 1usize..=64,
    ) {
        let ok_policy = "a".repeat(MAX_POLICY_CHARS);
        let too_long_policy = "a".repeat(MAX_POLICY_CHARS + extra);
        prop_assert!(Registry::new(key(reg_seed), ok_policy).is_ok());
        prop_assert!(Registry::new(key(reg_seed), too_long_policy).is_err());

        let mut reg = Registry::new(key(reg_seed), "clean policy").unwrap();
        let ann = make_announcement(world_seed, 1);
        let wid = ann.announcement.world_id;
        reg.include(ann, NOW).unwrap();

        let too_long_reason = "r".repeat(MAX_REASON_CHARS + extra);
        prop_assert!(reg.delist(wid, &too_long_reason, NOW + 1).is_err());

        let ok_reason = "r".repeat(MAX_REASON_CHARS);
        prop_assert!(reg.delist(wid, &ok_reason, NOW + 2).is_ok());
    }

    #[test]
    fn prop_include_publish_wire_roundtrip_verify_and_resume(
        reg_seed in 1u8..=80,
        other_seed in 81u8..=160,
        world_seed in 161u8..=240,
        flip in 1u8..=255,
    ) {
        let mut reg = Registry::new(key(reg_seed), "open directory").unwrap();
        let reg_pk = reg.registry_key();
        let other_pk = key(other_seed).verifying_key().to_bytes();

        let ann = make_announcement(world_seed, 1);
        let wid = ann.announcement.world_id;
        reg.include(ann, NOW).unwrap();

        let signed = reg.publish(NOW + 10).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_from(&reg_pk).is_ok());
        prop_assert!(signed.verify_from(&other_pk).is_err());
        prop_assert!(signed.list.entry(&wid).is_some());
        prop_assert_eq!(signed.list.live_entries(NOW + 10).count(), 1);

        // Wire round-trip preserves content and signature.
        let bytes = signed.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify_from(&reg_pk).is_ok());

        // Flipping a signature byte fails verification.
        let mut tampered = decoded;
        tampered.signature[0] ^= flip;
        prop_assert!(tampered.verify().is_err());

        // Resume restores registry state and advances seq on next publish.
        let mut resumed = Registry::resume(key(reg_seed), &signed).unwrap();
        let next = resumed.publish(NOW + 20).unwrap();
        prop_assert!(next.list.seq > signed.list.seq);
        prop_assert!(next.list.entry(&wid).is_some());
    }

    #[test]
    fn prop_delist_tombstones_while_retire_quietly_leaves_no_tombstone(
        reg_seed in 1u8..=80,
        w1_seed in 81u8..=160,
        w2_seed in 161u8..=240,
    ) {
        let mut reg = Registry::new(key(reg_seed), "curated").unwrap();
        let a1 = make_announcement(w1_seed, 1);
        let a2 = make_announcement(w2_seed, 1);
        let w1 = a1.announcement.world_id;
        let w2 = a2.announcement.world_id;
        reg.include(a1, NOW).unwrap();
        reg.include(a2, NOW).unwrap();

        reg.delist(w1, "policy violation", NOW + 5).unwrap();
        prop_assert!(reg.retire_quietly(&w2));
        prop_assert!(!reg.retire_quietly(&w2));

        let published = reg.publish(NOW + 10).unwrap();
        prop_assert!(published.list.entry(&w1).is_none());
        prop_assert!(published.list.tombstone(&w1).is_some());
        prop_assert!(published.list.entry(&w2).is_none());
        prop_assert!(published.list.tombstone(&w2).is_none());
    }

    #[test]
    fn prop_import_respects_accept_predicate_and_local_delist(
        src_seed in 1u8..=60,
        dst_seed in 61u8..=120,
        w_accept_seed in 121u8..=160,
        w_decline_seed in 161u8..=200,
        w_delist_seed in 201u8..=240,
    ) {
        let mut src = Registry::new(key(src_seed), "source").unwrap();
        let a_acc = make_announcement(w_accept_seed, 1);
        let a_dec = make_announcement(w_decline_seed, 1);
        let a_del = make_announcement(w_delist_seed, 1);
        let w_acc = a_acc.announcement.world_id;
        let w_dec = a_dec.announcement.world_id;
        let w_del = a_del.announcement.world_id;

        src.include(a_acc, NOW).unwrap();
        src.include(a_dec, NOW).unwrap();
        src.include(a_del, NOW).unwrap();
        let src_pub = src.publish(NOW + 5).unwrap();

        let mut dst = Registry::new(key(dst_seed), "dest").unwrap();
        dst.delist(w_del, "banned locally", NOW + 6).unwrap();

        let report = dst
            .import(&src_pub, Some(&src.registry_key()), NOW + 10, |ann| {
                ann.announcement.world_id != w_dec
            })
            .unwrap();

        prop_assert_eq!(report.included, vec![w_acc]);
        prop_assert_eq!(report.declined, vec![w_dec]);
        prop_assert_eq!(report.delisted_here, vec![w_del]);
    }
}
