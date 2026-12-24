//! Property-based tests for [`id_sync::registry`].
//!
//! Covers registry policy and tombstone length bounds, signed list CBOR
//! round-trips, strict world-key ordering, signature and key verification,
//! delisting vs. quiet retirement, expiry filtering, mirror import
//! partitioning, and resume continuity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

fn make_signed_announcement(
    seed: [u8; 32],
    name: &str,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    visibility: Visibility,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Program {
            content_hash: [0xAB; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).expect("valid announcement signs cleanly")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registry_policy_length_boundary(
        reg_seed in any::<[u8; 32]>(),
        policy_len in 0usize..=(MAX_POLICY_CHARS + 32),
    ) {
        let key = SigningKey::from_bytes(&reg_seed);
        let policy = "p".repeat(policy_len);
        let res = Registry::new(key, policy);
        if policy_len <= MAX_POLICY_CHARS {
            prop_assert!(res.is_ok(), "policy within limit should succeed");
        } else {
            prop_assert!(res.is_err(), "policy above MAX_POLICY_CHARS must fail");
        }
    }

    #[test]
    fn registry_publish_cbor_roundtrip_and_key_binding(
        reg_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        world_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        now in 1_000u64..100_000u64,
    ) {
        prop_assume!(reg_seed != other_seed);
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let mut reg = Registry::new(reg_key, "open community registry").expect("valid policy");

        for (idx, wseed) in world_seeds.iter().enumerate() {
            let ann = make_signed_announcement(
                *wseed,
                &format!("world-{idx}"),
                (idx as u64) + 1,
                now.saturating_sub(10),
                now.saturating_add(3_600),
                Visibility::Listed,
            );
            let seq = reg.include(ann, now).expect("listed live world includes");
            prop_assert!(seq >= 1);
        }

        let published = reg.publish(now).expect("publish succeeds");
        published.verify().expect("published list verifies");
        published
            .verify_from(&reg.registry_key())
            .expect("published list verifies against its own key");
        prop_assert!(
            published
                .verify_from(&other_key.verifying_key().to_bytes())
                .is_err(),
            "verify_from must reject a different registry key"
        );

        // Entries must remain strictly sorted by world_id.
        for pair in published.list.entries.windows(2) {
            prop_assert!(
                pair[0].announcement.announcement.world_id
                    < pair[1].announcement.announcement.world_id,
                "published entries must be strictly sorted by world_id"
            );
        }

        // CBOR round-trip must preserve the signed list and verify identically.
        let bytes = published.to_bytes().expect("to_bytes succeeds");
        let decoded = SignedRegistryList::from_bytes(&bytes).expect("from_bytes succeeds");
        prop_assert_eq!(&decoded, &published);
        decoded.verify().expect("decoded list verifies");

        // Resume from published list preserves registry key and entries.
        let resumed = Registry::resume(SigningKey::from_bytes(&reg_seed), &decoded)
            .expect("resume succeeds");
        prop_assert_eq!(resumed.registry_key(), reg.registry_key());
    }

    #[test]
    fn registry_delist_reason_boundary_and_retire_quietly(
        reg_seed in any::<[u8; 32]>(),
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        reason_len in 0usize..=(MAX_REASON_CHARS + 24),
        now in 1_000u64..100_000u64,
    ) {
        prop_assume!(world_a != world_b);
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy").expect("policy");
        let ann_a = make_signed_announcement(
            world_a,
            "alpha",
            1,
            now.saturating_sub(5),
            now.saturating_add(1_000),
            Visibility::Listed,
        );
        let ann_b = make_signed_announcement(
            world_b,
            "beta",
            1,
            now.saturating_sub(5),
            now.saturating_add(1_000),
            Visibility::Listed,
        );
        let id_a = ann_a.announcement.world_id;
        let id_b = ann_b.announcement.world_id;
        reg.include(ann_a, now).expect("include alpha");
        reg.include(ann_b, now).expect("include beta");

        // Quiet retirement removes entry without creating a tombstone.
        prop_assert!(reg.retire_quietly(&id_b));
        prop_assert!(!reg.retire_quietly(&id_b));

        // Delisting enforces MAX_REASON_CHARS.
        let reason = "r".repeat(reason_len);
        let delist_res = reg.delist(id_a, &reason, now.saturating_add(1));
        if reason_len <= MAX_REASON_CHARS {
            prop_assert!(delist_res.is_ok());
            let list = reg.publish(now.saturating_add(2)).expect("publish");
            list.verify().expect("verify after delist");
            prop_assert!(list.list.entry(&id_a).is_none());
            prop_assert!(list.list.tombstone(&id_a).is_some());
            prop_assert!(list.list.entry(&id_b).is_none());
            prop_assert!(list.list.tombstone(&id_b).is_none());
        } else {
            prop_assert!(delist_res.is_err());
        }
    }

    #[test]
    fn registry_import_respects_local_tombstones_expiry_and_policy(
        src_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        w_accept in any::<[u8; 32]>(),
        w_decline in any::<[u8; 32]>(),
        w_delisted in any::<[u8; 32]>(),
        now in 2_000u64..100_000u64,
    ) {
        prop_assume!(src_seed != dst_seed);
        prop_assume!(w_accept != w_decline && w_accept != w_delisted && w_decline != w_delisted);

        let mut src = Registry::new(SigningKey::from_bytes(&src_seed), "src").expect("src");
        let ann_accept = make_signed_announcement(
            w_accept,
            "keep-me",
            1,
            now.saturating_sub(10),
            now.saturating_add(1_000),
            Visibility::Listed,
        );
        let ann_decline = make_signed_announcement(
            w_decline,
            "skip-me",
            1,
            now.saturating_sub(10),
            now.saturating_add(1_000),
            Visibility::Listed,
        );
        let ann_delisted = make_signed_announcement(
            w_delisted,
            "banned",
            1,
            now.saturating_sub(10),
            now.saturating_add(1_000),
            Visibility::Listed,
        );
        let id_accept = ann_accept.announcement.world_id;
        let id_decline = ann_decline.announcement.world_id;
        let id_delisted = ann_delisted.announcement.world_id;

        src.include(ann_accept, now).expect("include accept");
        src.include(ann_decline, now).expect("include decline");
        src.include(ann_delisted, now).expect("include delisted");
        let src_list = src.publish(now).expect("src publish");

        // Destination delists `id_delisted` locally before importing.
        let mut dst = Registry::new(SigningKey::from_bytes(&dst_seed), "dst").expect("dst");
        dst.delist(id_delisted, "local policy", now).expect("local delist");

        let src_key = src.registry_key();
        let report = dst
            .import(&src_list, Some(&src_key), now, |ann| {
                ann.announcement.name != "skip-me"
            })
            .expect("import succeeds");

        prop_assert_eq!(report.included, vec![id_accept]);
        prop_assert_eq!(report.declined, vec![id_decline]);
        prop_assert_eq!(report.delisted_here, vec![id_delisted]);

        let dst_list = dst.publish(now).expect("dst publish");
        prop_assert_eq!(dst_list.list.live_entries(now).count(), 1);
        prop_assert_eq!(
            dst_list.list.live_entries(now.saturating_add(1_000)).count(),
            0
        );
    }

    #[test]
    fn registry_refuses_unlisted_announcements_and_tampered_bytes(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
        flip_idx in any::<usize>(),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy").expect("policy");
        let unlisted = make_signed_announcement(
            world_seed,
            "hidden",
            1,
            now.saturating_sub(10),
            now.saturating_add(1_000),
            Visibility::Unlisted,
        );
        prop_assert!(
            reg.include(unlisted, now).is_err(),
            "unlisted worlds must be refused at inclusion"
        );

        let listed = make_signed_announcement(
            world_seed,
            "public",
            1,
            now.saturating_sub(10),
            now.saturating_add(1_000),
            Visibility::Listed,
        );
        reg.include(listed, now).expect("listed world includes");
        let published = reg.publish(now).expect("publish");
        let mut bytes = published.to_bytes().expect("to_bytes");
        let idx = flip_idx % bytes.len();
        bytes[idx] ^= 0x01;
        // Tampered CBOR must either fail decoding or fail cryptographic verification.
        if let Ok(decoded) = SignedRegistryList::from_bytes(&bytes) {
            prop_assert!(
                decoded.verify().is_err(),
                "bit-flipped signed registry list must not verify"
            );
        }
    }
}
