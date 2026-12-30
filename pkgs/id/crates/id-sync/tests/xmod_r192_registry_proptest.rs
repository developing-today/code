//! Property-based tests for [`id_sync::registry`] (`Refs #29141`, `Refs #10707`).
//!
//! Covers CBOR round-trip serialization and signature verification, registry resume
//! and sequence monotonicity, policy/reason length bounds, quiet retirement, expiry
//! pruning on publish, and mirror import partitioning.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_600_000;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_world(
    seed: u8,
    name: &str,
    visibility: Visibility,
    seq: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = make_key(seed);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "registry proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at: NOW - 600,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann)
        .map_err(|err| TestCaseError::fail(format!("signing announcement failed: {err:#}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn cbor_roundtrip_and_verify_from_succeeds_for_entries_and_tombstones(
        reg_seed in 200u8..=240u8,
        other_reg_seed in 241u8..=254u8,
        w1_seed in 1u8..=50u8,
        w2_seed in 51u8..=100u8,
        w3_seed in 101u8..=150u8,
        seq1 in 1u64..=1_000u64,
        seq2 in 1u64..=1_000u64,
        reason in "[a-zA-Z0-9 _-]{1,40}",
        policy in "[a-zA-Z0-9 _-]{1,60}",
    ) {
        let mut reg = Registry::new(make_key(reg_seed), policy)
            .map_err(|err| TestCaseError::fail(format!("registry init failed: {err:#}")))?;
        let reg_key = reg.registry_key();
        let other_key = make_key(other_reg_seed).verifying_key().to_bytes();

        let ann1 = sign_world(w1_seed, "WorldOne", Visibility::Listed, seq1, NOW + 3_600)?;
        let ann2 = sign_world(w2_seed, "WorldTwo", Visibility::Listed, seq2, NOW + 3_600)?;
        let w1_id = ann1.announcement.world_id;
        let w2_id = ann2.announcement.world_id;
        let w3_id = make_key(w3_seed).verifying_key().to_bytes();

        reg.include(ann1.clone(), NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("include w1 failed: {err:#}")))?;
        reg.include(ann2, NOW - 25)
            .map_err(|err| TestCaseError::fail(format!("include w2 failed: {err:#}")))?;
        reg.delist(w3_id, &reason, NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("delist w3 failed: {err:#}")))?;

        let published = reg.publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err:#}")))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg_key).is_ok());
        prop_assert!(published.verify_from(&other_key).is_err());

        let bytes = published.to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err:#}")))?;
        let decoded = SignedRegistryList::from_bytes(&bytes)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err:#}")))?;
        prop_assert_eq!(&decoded, &published);
        prop_assert!(decoded.verify_from(&reg_key).is_ok());

        prop_assert_eq!(decoded.list.entry(&w1_id).map(|e| &e.announcement), Some(&ann1));
        prop_assert!(decoded.list.entry(&w2_id).is_some());
        prop_assert!(decoded.list.entry(&w3_id).is_none());
        prop_assert_eq!(decoded.list.tombstone(&w3_id).map(|t| t.reason.as_str()), Some(reason.as_str()));
        prop_assert!(decoded.list.tombstone(&w1_id).is_none());
    }

    #[test]
    fn resume_preserves_state_and_monotonic_sequence(
        reg_seed in 200u8..=240u8,
        world_seed in 1u8..=100u8,
        seq_initial in 1u64..=1_000u64,
        seq_delta in 1u64..=500u64,
    ) {
        let mut reg = Registry::new(make_key(reg_seed), "resume-policy")
            .map_err(|err| TestCaseError::fail(format!("registry init failed: {err:#}")))?;
        let ann1 = sign_world(world_seed, "Beacon", Visibility::Listed, seq_initial, NOW + 3_600)?;
        let s1 = reg.include(ann1.clone(), NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("include 1 failed: {err:#}")))?;
        let s1_repeat = reg.include(ann1, NOW - 25)
            .map_err(|err| TestCaseError::fail(format!("idempotent include failed: {err:#}")))?;
        prop_assert_eq!(s1, s1_repeat);

        let published = reg.publish(NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err:#}")))?;
        let mut resumed = Registry::resume(make_key(reg_seed), &published)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err:#}")))?;
        prop_assert_eq!(resumed.registry_key(), published.list.registry_key);

        let ann2 = sign_world(
            world_seed,
            "Beacon",
            Visibility::Listed,
            seq_initial + seq_delta,
            NOW + 3_600,
        )?;
        let s2 = resumed.include(ann2, NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("include 2 failed: {err:#}")))?;
        prop_assert!(s2 > s1);

        let republished = resumed.publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("republish failed: {err:#}")))?;
        prop_assert!(republished.verify().is_ok());
        prop_assert_eq!(republished.list.seq, s2);
    }

    #[test]
    fn policy_reason_bounds_and_unlisted_refusal(
        reg_seed in 200u8..=240u8,
        world_seed in 1u8..=100u8,
        extra_policy in 1usize..=64usize,
        extra_reason in 1usize..=64usize,
    ) {
        let ok_policy = "p".repeat(MAX_POLICY_CHARS);
        let bad_policy = "p".repeat(MAX_POLICY_CHARS + extra_policy);
        prop_assert!(Registry::new(make_key(reg_seed), bad_policy).is_err());

        let mut reg = Registry::new(make_key(reg_seed), ok_policy)
            .map_err(|err| TestCaseError::fail(format!("max-len policy failed: {err:#}")))?;

        let unlisted = sign_world(world_seed, "Hidden", Visibility::Unlisted, 1, NOW + 3_600)?;
        prop_assert!(reg.include(unlisted, NOW).is_err());

        let expired = sign_world(world_seed, "Expired", Visibility::Listed, 1, NOW - 1)?;
        prop_assert!(reg.include(expired, NOW).is_err());

        let world_id = make_key(world_seed).verifying_key().to_bytes();
        let bad_reason = "r".repeat(MAX_REASON_CHARS + extra_reason);
        prop_assert!(reg.delist(world_id, &bad_reason, NOW).is_err());

        let ok_reason = "r".repeat(MAX_REASON_CHARS);
        prop_assert!(reg.delist(world_id, &ok_reason, NOW).is_ok());
    }

    #[test]
    fn retire_quietly_removes_entry_without_tombstone_or_seq_advance(
        reg_seed in 200u8..=240u8,
        world_seed in 1u8..=100u8,
        seq in 1u64..=1_000u64,
    ) {
        let mut reg = Registry::new(make_key(reg_seed), "quiet-policy")
            .map_err(|err| TestCaseError::fail(format!("registry init failed: {err:#}")))?;
        let ann = sign_world(world_seed, "Quiet", Visibility::Listed, seq, NOW + 3_600)?;
        let world_id = ann.announcement.world_id;
        let included_seq = reg.include(ann, NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("include failed: {err:#}")))?;

        prop_assert!(reg.retire_quietly(&world_id));
        prop_assert!(!reg.retire_quietly(&world_id));

        let published = reg.publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err:#}")))?;
        prop_assert!(published.verify().is_ok());
        prop_assert_eq!(published.list.seq, included_seq);
        prop_assert!(published.list.entry(&world_id).is_none());
        prop_assert!(published.list.tombstone(&world_id).is_none());
    }

    #[test]
    fn publish_drops_expired_entries_without_creating_tombstones(
        reg_seed in 200u8..=240u8,
        live_seed in 1u8..=50u8,
        exp_seed in 51u8..=100u8,
    ) {
        let mut reg = Registry::new(make_key(reg_seed), "expiry-policy")
            .map_err(|err| TestCaseError::fail(format!("registry init failed: {err:#}")))?;
        let live_ann = sign_world(live_seed, "Live", Visibility::Listed, 1, NOW + 3_600)?;
        let exp_ann = sign_world(exp_seed, "Expiring", Visibility::Listed, 1, NOW + 100)?;
        let live_id = live_ann.announcement.world_id;
        let exp_id = exp_ann.announcement.world_id;

        reg.include(live_ann, NOW)
            .map_err(|err| TestCaseError::fail(format!("include live failed: {err:#}")))?;
        reg.include(exp_ann, NOW)
            .map_err(|err| TestCaseError::fail(format!("include exp failed: {err:#}")))?;

        let later = NOW + 200;
        let published = reg.publish(later)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err:#}")))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.list.entry(&live_id).is_some());
        prop_assert!(published.list.entry(&exp_id).is_none());
        prop_assert!(published.list.tombstone(&exp_id).is_none());
        prop_assert_eq!(published.list.live_entries(later).count(), 1);
    }

    #[test]
    fn import_partitions_source_worlds_and_never_applies_source_tombstones(
        src_seed in 200u8..=220u8,
        dst_seed in 221u8..=240u8,
        seq_base in 1u64..=100u64,
    ) {
        let mut src = Registry::new(make_key(src_seed), "source")
            .map_err(|err| TestCaseError::fail(format!("src init failed: {err:#}")))?;
        let mut dst = Registry::new(make_key(dst_seed), "mirror")
            .map_err(|err| TestCaseError::fail(format!("dst init failed: {err:#}")))?;

        let w_include = sign_world(11, "AcceptMe", Visibility::Listed, seq_base, NOW + 3_600)?;
        let w_decline = sign_world(12, "DeclineMe", Visibility::Listed, seq_base, NOW + 3_600)?;
        let w_kept = sign_world(13, "KeptOwn", Visibility::Listed, seq_base, NOW + 3_600)?;
        let w_kept_newer = sign_world(13, "KeptOwn", Visibility::Listed, seq_base + 5, NOW + 3_600)?;
        let w_delisted = sign_world(14, "DelistedHere", Visibility::Listed, seq_base, NOW + 3_600)?;
        let w_expired = sign_world(15, "WillExpire", Visibility::Listed, seq_base, NOW + 50)?;
        let src_tomb_id = make_key(16).verifying_key().to_bytes();

        let id_inc = w_include.announcement.world_id;
        let id_dec = w_decline.announcement.world_id;
        let id_kept = w_kept.announcement.world_id;
        let id_del = w_delisted.announcement.world_id;
        let id_exp = w_expired.announcement.world_id;

        for w in [w_include, w_decline, w_kept, w_delisted, w_expired] {
            src.include(w, NOW)
                .map_err(|err| TestCaseError::fail(format!("src include failed: {err:#}")))?;
        }
        src.delist(src_tomb_id, "src-only-reason", NOW)
            .map_err(|err| TestCaseError::fail(format!("src delist failed: {err:#}")))?;
        let src_list = src.publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("src publish failed: {err:#}")))?;

        dst.include(w_kept_newer, NOW)
            .map_err(|err| TestCaseError::fail(format!("dst include failed: {err:#}")))?;
        dst.delist(id_del, "local-policy", NOW)
            .map_err(|err| TestCaseError::fail(format!("dst delist failed: {err:#}")))?;

        let import_time = NOW + 100;
        let src_key = src_list.list.registry_key;
        let report = dst
            .import(&src_list, Some(&src_key), import_time, |ann| {
                ann.announcement.world_id != id_dec
            })
            .map_err(|err| TestCaseError::fail(format!("import failed: {err:#}")))?;

        prop_assert_eq!(report.included, vec![id_inc]);
        prop_assert_eq!(report.declined, vec![id_dec]);
        prop_assert_eq!(report.kept_own, vec![id_kept]);
        prop_assert_eq!(report.delisted_here, vec![id_del]);
        prop_assert_eq!(report.expired, vec![id_exp]);
        prop_assert_eq!(report.source_tombstones, vec![src_tomb_id]);

        let dst_list = dst.publish(import_time)
            .map_err(|err| TestCaseError::fail(format!("dst publish failed: {err:#}")))?;
        prop_assert!(dst_list.verify().is_ok());
        prop_assert!(dst_list.list.tombstone(&src_tomb_id).is_none());
        prop_assert!(dst_list.list.entry(&id_inc).is_some());
    }
}
