//! Property-based tests for `id_sync::registry`.
//!
//! Covers `Registry`, `RegistryList`, `SignedRegistryList`, and `ImportReport`
//! invariants: CBOR round-trip and signature verification, `resume` state
//! preservation, binary-search `entry`/`tombstone` lookup consistency,
//! idempotent inclusion, relist tombstone removal, quiet retirement without
//! tombstones or sequence bumps, exact `MAX_POLICY_CHARS` / `MAX_REASON_CHARS`
//! boundaries, unlisted/expired refusal, mirror `import` classification, and
//! tamper detection.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;
const DAY: u64 = 24 * 60 * 60;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signed_world(
    seed: u8,
    seq: u64,
    visibility: Visibility,
    expires_at: u64,
) -> Option<SignedAnnouncement> {
    let key = signing_key(seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: format!("world-{seed}"),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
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
    fn publish_cbor_roundtrip_verify_and_resume_preserve_state(
        reg_seed in 1_u8..=50,
        other_seed in 51_u8..=100,
        live_seeds in prop::collection::btree_set(101_u8..=140, 1..=6),
        delisted_seeds in prop::collection::btree_set(141_u8..=180, 0..=4),
        policy in "[a-zA-Z0-9 _.-]{0,80}",
    ) {
        let Ok(mut reg) = Registry::new(signing_key(reg_seed), policy.clone()) else {
            prop_assert!(false, "valid policy should construct Registry");
            return Ok(());
        };

        let mut expected_entries = Vec::new();
        for &seed in &live_seeds {
            let Some(ann) = signed_world(seed, 1, Visibility::Listed, BASE_NOW + 3 * DAY) else {
                prop_assert!(false, "valid announcement should sign");
                return Ok(());
            };
            expected_entries.push(ann.announcement.world_id);
            prop_assert!(reg.include(ann, BASE_NOW).is_ok());
        }

        let mut expected_tombstones = Vec::new();
        for &seed in &delisted_seeds {
            let world_id = signing_key(seed).verifying_key().to_bytes();
            expected_tombstones.push(world_id);
            prop_assert!(reg.delist(world_id, "policy-delist", BASE_NOW).is_ok());
        }

        let Ok(published) = reg.publish(BASE_NOW) else {
            prop_assert!(false, "publish should succeed");
            return Ok(());
        };
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
        let other_key = signing_key(other_seed).verifying_key().to_bytes();
        prop_assert!(published.verify_from(&other_key).is_err());

        for world_id in &expected_entries {
            prop_assert!(published.list.entry(world_id).is_some());
            prop_assert!(published.list.tombstone(world_id).is_none());
        }
        for world_id in &expected_tombstones {
            prop_assert!(published.list.tombstone(world_id).is_some());
            prop_assert!(published.list.entry(world_id).is_none());
        }

        let Ok(bytes) = published.to_bytes() else {
            prop_assert!(false, "to_bytes should succeed");
            return Ok(());
        };
        let Ok(decoded) = SignedRegistryList::from_bytes(&bytes) else {
            prop_assert!(false, "from_bytes should succeed");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &published);
        prop_assert!(decoded.verify().is_ok());

        let Ok(mut resumed) = Registry::resume(signing_key(reg_seed), &decoded) else {
            prop_assert!(false, "resume with matching key should succeed");
            return Ok(());
        };
        let Ok(republished) = resumed.publish(BASE_NOW) else {
            prop_assert!(false, "re-publish after resume should succeed");
            return Ok(());
        };
        prop_assert_eq!(&republished.list, &published.list);
        prop_assert!(republished.verify().is_ok());
    }

    #[test]
    fn include_idempotence_relist_and_retire_quietly_invariants(
        reg_seed in 1_u8..=40,
        world_seed in 41_u8..=200,
    ) {
        let Ok(mut reg) = Registry::new(signing_key(reg_seed), "open") else {
            prop_assert!(false);
            return Ok(());
        };
        let Some(ann) = signed_world(world_seed, 1, Visibility::Listed, BASE_NOW + 3 * DAY) else {
            prop_assert!(false);
            return Ok(());
        };
        let world_id = ann.announcement.world_id;

        let Ok(seq1) = reg.include(ann.clone(), BASE_NOW) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(seq2) = reg.include(ann.clone(), BASE_NOW + 10) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert_eq!(seq1, seq2);

        let Ok(delist_seq) = reg.delist(world_id, "temporary", BASE_NOW + 20) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert!(delist_seq > seq1);

        // Relisting removes the tombstone and advances seq.
        let Ok(relist_seq) = reg.include(ann, BASE_NOW + 30) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert!(relist_seq > delist_seq);

        let Ok(after_relist) = reg.publish(BASE_NOW + 30) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert!(after_relist.list.entry(&world_id).is_some());
        prop_assert!(after_relist.list.tombstone(&world_id).is_none());

        // Quiet retirement removes entry without adding a tombstone or bumping seq.
        prop_assert!(reg.retire_quietly(&world_id));
        prop_assert!(!reg.retire_quietly(&world_id));

        let Ok(after_retire) = reg.publish(BASE_NOW + 40) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert_eq!(after_retire.list.seq, relist_seq);
        prop_assert!(after_retire.list.entry(&world_id).is_none());
        prop_assert!(after_retire.list.tombstone(&world_id).is_none());
        prop_assert!(after_retire.verify().is_ok());
    }

    #[test]
    fn policy_and_reason_char_limits_enforced_at_exact_boundaries(
        extra_policy in 1_usize..=32,
        extra_reason in 1_usize..=32,
        reg_seed in 1_u8..=40,
        world_seed in 41_u8..=120,
    ) {
        let exact_policy = "p".repeat(MAX_POLICY_CHARS);
        let over_policy = "p".repeat(MAX_POLICY_CHARS + extra_policy);
        prop_assert!(Registry::new(signing_key(reg_seed), exact_policy).is_ok());
        prop_assert!(Registry::new(signing_key(reg_seed), over_policy).is_err());

        let Ok(mut reg) = Registry::new(signing_key(reg_seed), "ok") else {
            prop_assert!(false);
            return Ok(());
        };
        let world_id = signing_key(world_seed).verifying_key().to_bytes();
        let exact_reason = "r".repeat(MAX_REASON_CHARS);
        let over_reason = "r".repeat(MAX_REASON_CHARS + extra_reason);

        prop_assert!(reg.delist(world_id, &over_reason, BASE_NOW).is_err());
        prop_assert!(reg.delist(world_id, &exact_reason, BASE_NOW).is_ok());
    }

    #[test]
    fn unlisted_and_expired_announcements_refused_on_include(
        reg_seed in 1_u8..=40,
        world_seed in 41_u8..=120,
        after_expiry in 0_u64..=10_000,
    ) {
        let Ok(mut reg) = Registry::new(signing_key(reg_seed), "strict") else {
            prop_assert!(false);
            return Ok(());
        };

        let Some(unlisted) = signed_world(world_seed, 1, Visibility::Unlisted, BASE_NOW + 3 * DAY) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert!(reg.include(unlisted, BASE_NOW).is_err());

        let expiry = BASE_NOW + DAY;
        let Some(listed) = signed_world(world_seed, 1, Visibility::Listed, expiry) else {
            prop_assert!(false);
            return Ok(());
        };
        prop_assert!(reg.include(listed, expiry.saturating_add(after_expiry)).is_err());
    }

    #[test]
    fn import_classifies_worlds_and_never_applies_source_tombstones(
        src_seed in 1_u8..=20,
        dst_seed in 21_u8..=40,
        accept_all in any::<bool>(),
    ) {
        let Ok(mut src) = Registry::new(signing_key(src_seed), "source") else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(mut dst) = Registry::new(signing_key(dst_seed), "mirror") else {
            prop_assert!(false);
            return Ok(());
        };

        let Some(w_fresh) = signed_world(101, 1, Visibility::Listed, BASE_NOW + 3 * DAY) else {
            prop_assert!(false);
            return Ok(());
        };
        let Some(w_delisted_local) = signed_world(102, 1, Visibility::Listed, BASE_NOW + 3 * DAY) else {
            prop_assert!(false);
            return Ok(());
        };
        let Some(w_older) = signed_world(103, 1, Visibility::Listed, BASE_NOW + 3 * DAY) else {
            prop_assert!(false);
            return Ok(());
        };
        let Some(w_newer) = signed_world(103, 2, Visibility::Listed, BASE_NOW + 3 * DAY) else {
            prop_assert!(false);
            return Ok(());
        };
        let src_tomb_id = signing_key(104).verifying_key().to_bytes();

        let fresh_id = w_fresh.announcement.world_id;
        let delisted_id = w_delisted_local.announcement.world_id;
        let newer_id = w_newer.announcement.world_id;

        prop_assert!(src.include(w_fresh, BASE_NOW).is_ok());
        prop_assert!(src.include(w_delisted_local, BASE_NOW).is_ok());
        prop_assert!(src.include(w_older, BASE_NOW).is_ok());
        prop_assert!(src.delist(src_tomb_id, "src-only", BASE_NOW).is_ok());

        prop_assert!(dst.delist(delisted_id, "local-policy", BASE_NOW).is_ok());
        prop_assert!(dst.include(w_newer, BASE_NOW).is_ok());

        let Ok(src_list) = src.publish(BASE_NOW) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(report) = dst.import(&src_list, Some(&src.registry_key()), BASE_NOW, |_| accept_all) else {
            prop_assert!(false);
            return Ok(());
        };

        prop_assert_eq!(report.delisted_here, vec![delisted_id]);
        prop_assert_eq!(report.kept_own, vec![newer_id]);
        prop_assert_eq!(report.source_tombstones, vec![src_tomb_id]);
        if accept_all {
            prop_assert_eq!(report.included, vec![fresh_id]);
            prop_assert!(report.declined.is_empty());
        } else {
            prop_assert!(report.included.is_empty());
            prop_assert_eq!(report.declined, vec![fresh_id]);
        }

        let Ok(dst_list) = dst.publish(BASE_NOW) else {
            prop_assert!(false);
            return Ok(());
        };
        // Source tombstone is reported, never applied to mirror.
        prop_assert!(dst_list.list.tombstone(&src_tomb_id).is_none());
        prop_assert!(dst_list.list.tombstone(&delisted_id).is_some());
        prop_assert!(dst_list.verify().is_ok());
    }

    #[test]
    fn tampered_signature_or_body_fails_verify(
        reg_seed in 1_u8..=40,
        sig_byte_idx in 0_usize..64,
        bit_mask in 1_u8..=255,
    ) {
        let Ok(mut reg) = Registry::new(signing_key(reg_seed), "baseline") else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(published) = reg.publish(BASE_NOW) else {
            prop_assert!(false);
            return Ok(());
        };

        let mut bad_sig = published.clone();
        bad_sig.signature[sig_byte_idx] ^= bit_mask;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_body = published;
        bad_body.list.policy.push('!');
        prop_assert!(bad_body.verify().is_err());
    }
}

#[test]
fn empty_registry_publish_and_wrong_key_resume_fail() {
    let Ok(mut reg) = Registry::new(signing_key(7), "") else {
        assert!(false, "empty policy should be accepted");
        return;
    };
    let Ok(published) = reg.publish(BASE_NOW) else {
        assert!(false, "empty publish should succeed");
        return;
    };
    assert_eq!(published.list.seq, 0);
    assert!(published.list.entries.is_empty());
    assert!(published.list.tombstones.is_empty());
    assert_eq!(published.list.live_entries(BASE_NOW).count(), 0);
    assert!(published.verify().is_ok());
    assert!(Registry::resume(signing_key(8), &published).is_err());
}
