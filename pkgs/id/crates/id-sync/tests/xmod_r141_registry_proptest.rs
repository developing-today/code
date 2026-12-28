//! Property-based tests for `registry`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{
    MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;
const DAY_SECS: u64 = 24 * 60 * 60;

fn make_announcement(
    seed: [u8; 32],
    name: &str,
    seq: u64,
    visibility: Visibility,
    expires_at: u64,
) -> Option<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&seed);
    let mut node_id = seed;
    node_id[0] ^= 0xff;
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility,
        issued_at: BASE_NOW,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement).ok()
}

proptest! {
    #[test]
    fn registry_include_delist_retire_and_cbor_roundtrip(
        reg_seed in any::<[u8; 32]>(),
        other_reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        seq in 1u64..10_000u64,
        extra_policy in 1usize..32usize,
        extra_reason in 1usize..32usize,
    ) {
        let too_long_policy = "p".repeat(MAX_POLICY_CHARS + extra_policy);
        prop_assert!(Registry::new(SigningKey::from_bytes(&reg_seed), too_long_policy).is_err());

        let reg_res = Registry::new(SigningKey::from_bytes(&reg_seed), "open discovery policy");
        prop_assert!(reg_res.is_ok());
        if let Ok(mut reg) = reg_res {
            let world_key = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();

            // Unlisted announcements are always refused.
            if let Some(unlisted) = make_announcement(
                world_seed,
                "hidden-world",
                seq,
                Visibility::Unlisted,
                BASE_NOW + 2 * DAY_SECS,
            ) {
                prop_assert!(reg.include(unlisted, BASE_NOW + 10).is_err());
            }

            // Overlong tombstone reasons are refused.
            let too_long_reason = "r".repeat(MAX_REASON_CHARS + extra_reason);
            prop_assert!(reg.delist(world_key, &too_long_reason, BASE_NOW + 10).is_err());

            // Valid listed announcement is included and idempotent on re-include.
            if let Some(listed) = make_announcement(
                world_seed,
                "public-world",
                seq,
                Visibility::Listed,
                BASE_NOW + 2 * DAY_SECS,
            ) {
                let first_seq = reg.include(listed.clone(), BASE_NOW + 10);
                prop_assert!(first_seq.is_ok());
                let second_seq = reg.include(listed.clone(), BASE_NOW + 20);
                prop_assert_eq!(first_seq.ok(), second_seq.ok());

                // Delist then relist clears the tombstone.
                let delist_res = reg.delist(world_key, "policy violation", BASE_NOW + 30);
                prop_assert!(delist_res.is_ok());
                let relist_res = reg.include(listed, BASE_NOW + 40);
                prop_assert!(relist_res.is_ok());

                let published_res = reg.publish(BASE_NOW + 50);
                prop_assert!(published_res.is_ok());
                if let Ok(published) = published_res {
                    prop_assert!(published.verify().is_ok());
                    prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
                    prop_assert!(published.list.entry(&world_key).is_some());
                    prop_assert!(published.list.tombstone(&world_key).is_none());

                    let other_pub = SigningKey::from_bytes(&other_reg_seed)
                        .verifying_key()
                        .to_bytes();
                    if other_pub != reg.registry_key() {
                        prop_assert!(published.verify_from(&other_pub).is_err());
                    }

                    let bytes_res = published.to_bytes();
                    prop_assert!(bytes_res.is_ok());
                    if let Ok(bytes) = bytes_res {
                        let decoded_res = SignedRegistryList::from_bytes(&bytes);
                        prop_assert!(decoded_res.is_ok());
                        if let Ok(decoded) = decoded_res {
                            prop_assert_eq!(&decoded, &published);
                            prop_assert!(decoded.verify().is_ok());
                        }
                    }

                    let resumed = Registry::resume(SigningKey::from_bytes(&reg_seed), &published);
                    prop_assert!(resumed.is_ok());
                }

                // Quiet retirement removes entry without recording a tombstone.
                prop_assert!(reg.retire_quietly(&world_key));
                prop_assert!(!reg.retire_quietly(&world_key));
                if let Ok(after_retire) = reg.publish(BASE_NOW + 60) {
                    prop_assert!(after_retire.list.entry(&world_key).is_none());
                    prop_assert!(after_retire.list.tombstone(&world_key).is_none());
                    prop_assert!(after_retire.verify().is_ok());
                }
            }
        }
    }

    #[test]
    fn registry_publish_drops_expired_and_maintains_strict_world_key_order(
        reg_seed in any::<[u8; 32]>(),
        world_flags in prop::collection::vec((1u8..=200u8, 0u8..3u8), 1..12),
    ) {
        let reg_res = Registry::new(SigningKey::from_bytes(&reg_seed), "ordered policy");
        prop_assert!(reg_res.is_ok());
        if let Ok(mut reg) = reg_res {
            let mut seen_seeds = BTreeSet::new();
            let mut expected_live = BTreeSet::new();
            let mut expected_delisted = BTreeSet::new();
            let publish_now = BASE_NOW + DAY_SECS;

            for (seed_byte, mode) in world_flags {
                if !seen_seeds.insert(seed_byte) {
                    continue;
                }
                let seed = [seed_byte; 32];
                let world_key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
                match mode {
                    0 => {
                        // Live at publish_now
                        if let Some(ann) = make_announcement(
                            seed,
                            "live",
                            1,
                            Visibility::Listed,
                            publish_now + DAY_SECS,
                        ) {
                            prop_assert!(reg.include(ann, BASE_NOW + 1).is_ok());
                            expected_live.insert(world_key);
                        }
                    }
                    1 => {
                        // Live at include time, expired at publish_now
                        if let Some(ann) = make_announcement(
                            seed,
                            "expiring",
                            1,
                            Visibility::Listed,
                            publish_now,
                        ) {
                            prop_assert!(reg.include(ann, BASE_NOW + 1).is_ok());
                        }
                    }
                    _ => {
                        // Delisted
                        prop_assert!(reg.delist(world_key, "removed", BASE_NOW + 1).is_ok());
                        expected_delisted.insert(world_key);
                    }
                }
            }

            let pub_res = reg.publish(publish_now);
            prop_assert!(pub_res.is_ok());
            if let Ok(published) = pub_res {
                prop_assert!(published.verify().is_ok());
                prop_assert_eq!(published.list.entries.len(), expected_live.len());
                prop_assert_eq!(published.list.tombstones.len(), expected_delisted.len());

                for pair in published.list.entries.windows(2) {
                    prop_assert!(
                        pair[0].announcement.announcement.world_id
                            < pair[1].announcement.announcement.world_id
                    );
                }
                for pair in published.list.tombstones.windows(2) {
                    prop_assert!(pair[0].world_id < pair[1].world_id);
                }
                for id in &expected_live {
                    prop_assert!(published.list.entry(id).is_some());
                    prop_assert!(published.list.tombstone(id).is_none());
                }
                for id in &expected_delisted {
                    prop_assert!(published.list.tombstone(id).is_some());
                    prop_assert!(published.list.entry(id).is_none());
                }
            }
        }
    }

    #[test]
    fn registry_import_applies_mirror_policy_tombstones_and_seq_precedence(
        src_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        accept_all in any::<bool>(),
    ) {
        let src_res = Registry::new(SigningKey::from_bytes(&src_seed), "source");
        let dst_res = Registry::new(SigningKey::from_bytes(&dst_seed), "mirror");
        prop_assert!(src_res.is_ok() && dst_res.is_ok());

        if let (Ok(mut src), Ok(mut dst)) = (src_res, dst_res) {
            let import_now = BASE_NOW + DAY_SECS;

            // World 1: fresh in source, eligible for mirror
            let w1_seed = [11u8; 32];
            let w1_key = SigningKey::from_bytes(&w1_seed).verifying_key().to_bytes();
            // World 2: mirror already has higher seq
            let w2_seed = [22u8; 32];
            let w2_key = SigningKey::from_bytes(&w2_seed).verifying_key().to_bytes();
            // World 3: mirror has delisted it
            let w3_seed = [33u8; 32];
            let w3_key = SigningKey::from_bytes(&w3_seed).verifying_key().to_bytes();
            // World 4: source has delisted it
            let w4_key = SigningKey::from_bytes(&[44u8; 32]).verifying_key().to_bytes();

            if let Some(a1) = make_announcement(w1_seed, "w1", 5, Visibility::Listed, import_now + DAY_SECS) {
                prop_assert!(src.include(a1, BASE_NOW + 1).is_ok());
            }
            if let Some(a2_src) = make_announcement(w2_seed, "w2", 5, Visibility::Listed, import_now + DAY_SECS) {
                prop_assert!(src.include(a2_src, BASE_NOW + 1).is_ok());
            }
            if let Some(a2_dst) = make_announcement(w2_seed, "w2-newer", 9, Visibility::Listed, import_now + DAY_SECS) {
                prop_assert!(dst.include(a2_dst, BASE_NOW + 2).is_ok());
            }
            if let Some(a3) = make_announcement(w3_seed, "w3", 5, Visibility::Listed, import_now + DAY_SECS) {
                prop_assert!(src.include(a3, BASE_NOW + 1).is_ok());
            }
            prop_assert!(dst.delist(w3_key, "local block", BASE_NOW + 2).is_ok());
            prop_assert!(src.delist(w4_key, "source block", BASE_NOW + 2).is_ok());

            let src_list_res = src.publish(BASE_NOW + 10);
            prop_assert!(src_list_res.is_ok());
            if let Ok(src_list) = src_list_res {
                let report_res = dst.import(&src_list, Some(&src.registry_key()), import_now, |_| accept_all);
                prop_assert!(report_res.is_ok());
                if let Ok(report) = report_res {
                    prop_assert_eq!(report.kept_own, vec![w2_key]);
                    prop_assert_eq!(report.delisted_here, vec![w3_key]);
                    prop_assert_eq!(report.source_tombstones, vec![w4_key]);
                    if accept_all {
                        prop_assert_eq!(report.included, vec![w1_key]);
                        prop_assert!(report.declined.is_empty());
                    } else {
                        prop_assert!(report.included.is_empty());
                        prop_assert_eq!(report.declined, vec![w1_key]);
                    }
                }
                if let Ok(dst_list) = dst.publish(import_now + 1) {
                    prop_assert!(dst_list.verify().is_ok());
                    // Source tombstone was reported, not applied to mirror.
                    prop_assert!(dst_list.list.tombstone(&w4_key).is_none());
                }
            }
        }
    }
}
