//! Property-based tests for `id_sync::registry` (`Registry` publish/verify/resume,
//! CBOR round-trips, binary-search lookups, sequence monotonicity, quiet retirement,
//! mirror import partitioning, and policy/reason length bounds).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

fn make_signed_world(
    seed: [u8; 32],
    name: &str,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "registry proptest world".to_owned(),
        subject: Subject::Program { content_hash: seed },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap()
}

proptest! {
    #[test]
    fn publish_verify_cbor_roundtrip_and_resume(
        reg_seed in any::<[u8; 32]>(),
        other_reg_seed in any::<[u8; 32]>(),
        policy in "[a-zA-Z0-9 ._-]{0,64}",
        world_seeds in prop::collection::vec(any::<[u8; 32]>(), 1..=6),
        delist_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..=3),
        reason in "[a-zA-Z0-9 _-]{0,40}",
        query_offset in 0_u64..=10_000,
    ) {
        let now = 1_700_000_000_u64;
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let other_key = SigningKey::from_bytes(&other_reg_seed);
        prop_assume!(reg_key.verifying_key().to_bytes() != other_key.verifying_key().to_bytes());

        let mut registry = Registry::new(reg_key.clone(), policy.clone()).unwrap();
        let mut included_ids = Vec::new();
        for (idx, seed) in world_seeds.iter().enumerate() {
            let expires_at = now + 1_000 + (idx as u64) * 500;
            let signed = make_signed_world(
                *seed,
                &format!("world-{idx}"),
                Visibility::Listed,
                now,
                expires_at,
                1,
            );
            let wid = signed.announcement.world_id;
            if !included_ids.contains(&wid) {
                registry.include(signed, now).unwrap();
                included_ids.push(wid);
            }
        }

        let mut delisted_ids = Vec::new();
        for seed in &delist_seeds {
            let wid = SigningKey::from_bytes(seed).verifying_key().to_bytes();
            if !included_ids.contains(&wid) && !delisted_ids.contains(&wid) {
                registry.delist(wid, &reason, now).unwrap();
                delisted_ids.push(wid);
            }
        }

        let published = registry.publish(now).unwrap();
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&registry.registry_key()).is_ok());
        prop_assert!(published.verify_from(&other_key.verifying_key().to_bytes()).is_err());

        // Strict world-key ordering and binary-search lookup consistency
        for pair in published.list.entries.windows(2) {
            prop_assert!(
                pair[0].announcement.announcement.world_id
                    < pair[1].announcement.announcement.world_id
            );
        }
        for pair in published.list.tombstones.windows(2) {
            prop_assert!(pair[0].world_id < pair[1].world_id);
        }
        for wid in &included_ids {
            prop_assert!(published.list.entry(wid).is_some());
            prop_assert!(published.list.tombstone(wid).is_none());
        }
        for wid in &delisted_ids {
            prop_assert!(published.list.tombstone(wid).is_some());
            prop_assert!(published.list.entry(wid).is_none());
        }

        // Live-entries filtering matches strict `query_time < expires_at`
        let query_time = now + query_offset;
        let expected_live = published
            .list
            .entries
            .iter()
            .filter(|e| query_time < e.announcement.announcement.expires_at)
            .count();
        prop_assert_eq!(published.list.live_entries(query_time).count(), expected_live);

        // CBOR round-trip
        let bytes = published.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &published);
        prop_assert!(decoded.verify().is_ok());

        // Resume reproduces identical state and rejects wrong key
        prop_assert!(Registry::resume(other_key, &published).is_err());
        let mut resumed = Registry::resume(reg_key, &published).unwrap();
        let republished = resumed.publish(now).unwrap();
        prop_assert_eq!(&republished, &published);
    }

    #[test]
    fn include_idempotence_seq_monotonicity_delist_and_quiet_retire(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        seq1 in 1_u64..=10_000,
        delta in 1_u64..=1_000,
    ) {
        let now = 1_700_000_000_u64;
        let mut registry = Registry::new(SigningKey::from_bytes(&reg_seed), "open").unwrap();

        let ann1 = make_signed_world(world_seed, "v1", Visibility::Listed, now, now + 3_600, seq1);
        let wid = ann1.announcement.world_id;
        let rseq1 = registry.include(ann1.clone(), now).unwrap();

        // Identical re-include is a no-op returning the same registry_seq
        let rseq_dup = registry.include(ann1, now).unwrap();
        prop_assert_eq!(rseq_dup, rseq1);

        // Different payload at same or lower seq is rejected
        let ann_same_seq =
            make_signed_world(world_seed, "v1-alt", Visibility::Listed, now, now + 3_600, seq1);
        prop_assert!(registry.include(ann_same_seq, now).is_err());

        // Strictly higher seq succeeds and advances registry_seq
        let ann2 = make_signed_world(
            world_seed,
            "v2",
            Visibility::Listed,
            now,
            now + 7_200,
            seq1 + delta,
        );
        let rseq2 = registry.include(ann2, now).unwrap();
        prop_assert!(rseq2 > rseq1);

        // Delist removes entry and creates tombstone; relisting removes tombstone
        let rseq_del = registry.delist(wid, "spam", now).unwrap();
        prop_assert!(rseq_del > rseq2);
        let after_del = registry.publish(now).unwrap();
        prop_assert!(after_del.list.entry(&wid).is_none());
        prop_assert!(after_del.list.tombstone(&wid).is_some());

        let ann3 = make_signed_world(
            world_seed,
            "v3",
            Visibility::Listed,
            now,
            now + 7_200,
            seq1 + delta + 1,
        );
        let rseq_relist = registry.include(ann3, now).unwrap();
        prop_assert!(rseq_relist > rseq_del);
        let after_relist = registry.publish(now).unwrap();
        prop_assert!(after_relist.list.entry(&wid).is_some());
        prop_assert!(after_relist.list.tombstone(&wid).is_none());

        // Quiet retirement removes entry without creating a tombstone or advancing seq
        prop_assert!(registry.retire_quietly(&wid));
        prop_assert!(!registry.retire_quietly(&wid));
        let after_retire = registry.publish(now).unwrap();
        prop_assert!(after_retire.list.entry(&wid).is_none());
        prop_assert!(after_retire.list.tombstone(&wid).is_none());
        prop_assert_eq!(after_retire.list.seq, rseq_relist);
    }

    #[test]
    fn tampering_list_or_signature_breaks_verify(
        reg_seed in any::<[u8; 32]>(),
        sig_index in 0_usize..64,
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let now = 1_700_000_000_u64;
        let mut registry = Registry::new(SigningKey::from_bytes(&reg_seed), "policy").unwrap();
        let published = registry.publish(now).unwrap();

        let mut bad_sig = published.clone();
        bad_sig.signature[sig_index] ^= flip_mask;
        prop_assert!(bad_sig.verify().is_err());

        let mut bad_policy = published.clone();
        bad_policy.list.policy.push('!');
        prop_assert!(bad_policy.verify().is_err());

        let mut bad_seq = published;
        bad_seq.list.seq = bad_seq.list.seq.wrapping_add(1);
        prop_assert!(bad_seq.verify().is_err());
    }
}

#[test]
fn import_partitions_every_category_and_never_applies_source_tombstones() {
    let now = 1_700_000_000_u64;
    let mut source = Registry::new(SigningKey::from_bytes(&[1_u8; 32]), "source").unwrap();
    let mut mirror = Registry::new(SigningKey::from_bytes(&[2_u8; 32]), "mirror").unwrap();

    let w_accept = make_signed_world(
        [10_u8; 32],
        "accept-me",
        Visibility::Listed,
        now,
        now + 3_600,
        1,
    );
    let w_decline = make_signed_world(
        [11_u8; 32],
        "decline-me",
        Visibility::Listed,
        now,
        now + 3_600,
        1,
    );
    let w_delisted = make_signed_world(
        [12_u8; 32],
        "delisted-here",
        Visibility::Listed,
        now,
        now + 3_600,
        1,
    );
    let w_kept_src = make_signed_world(
        [13_u8; 32],
        "older",
        Visibility::Listed,
        now,
        now + 3_600,
        2,
    );
    let w_kept_own = make_signed_world(
        [13_u8; 32],
        "newer",
        Visibility::Listed,
        now,
        now + 3_600,
        5,
    );
    let w_expired = make_signed_world(
        [14_u8; 32],
        "soon-expired",
        Visibility::Listed,
        now,
        now + 100,
        1,
    );
    let src_tombstone_id = SigningKey::from_bytes(&[15_u8; 32])
        .verifying_key()
        .to_bytes();

    source.include(w_accept.clone(), now).unwrap();
    source.include(w_decline.clone(), now).unwrap();
    source.include(w_delisted.clone(), now).unwrap();
    source.include(w_kept_src, now).unwrap();
    source.include(w_expired.clone(), now).unwrap();
    source
        .delist(src_tombstone_id, "source opinion", now)
        .unwrap();
    let src_list = source.publish(now).unwrap();

    mirror
        .delist(w_delisted.announcement.world_id, "local block", now)
        .unwrap();
    mirror.include(w_kept_own, now).unwrap();

    let import_time = now + 200; // w_expired is now expired
    let report = mirror
        .import(
            &src_list,
            Some(&source.registry_key()),
            import_time,
            |ann| ann.announcement.name != "decline-me",
        )
        .unwrap();

    assert_eq!(report.included, vec![w_accept.announcement.world_id]);
    assert_eq!(report.declined, vec![w_decline.announcement.world_id]);
    assert_eq!(report.delisted_here, vec![w_delisted.announcement.world_id]);
    assert_eq!(
        report.kept_own,
        vec![
            SigningKey::from_bytes(&[13_u8; 32])
                .verifying_key()
                .to_bytes()
        ]
    );
    assert_eq!(report.expired, vec![w_expired.announcement.world_id]);
    assert_eq!(report.source_tombstones, vec![src_tombstone_id]);

    // Mirror must NOT adopt the source's tombstone
    let mirror_list = mirror.publish(import_time).unwrap();
    assert!(mirror_list.list.tombstone(&src_tombstone_id).is_none());
    assert!(
        mirror_list
            .list
            .entry(&w_accept.announcement.world_id)
            .is_some()
    );
}

#[test]
fn policy_reason_caps_and_unlisted_rejection() {
    let key = SigningKey::from_bytes(&[3_u8; 32]);
    assert!(Registry::new(key.clone(), "p".repeat(MAX_POLICY_CHARS)).is_ok());
    assert!(Registry::new(key.clone(), "p".repeat(MAX_POLICY_CHARS + 1)).is_err());

    let mut reg = Registry::new(key, "ok").unwrap();
    let wid = [4_u8; 32];
    assert!(
        reg.delist(wid, &"r".repeat(MAX_REASON_CHARS), 1_000)
            .is_ok()
    );
    assert!(
        reg.delist(wid, &"r".repeat(MAX_REASON_CHARS + 1), 1_000)
            .is_err()
    );

    let unlisted = make_signed_world([5_u8; 32], "hidden", Visibility::Unlisted, 1_000, 2_000, 1);
    assert!(reg.include(unlisted, 1_000).is_err());
}
