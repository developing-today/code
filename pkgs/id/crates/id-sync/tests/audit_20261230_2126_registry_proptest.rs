//! Property-based tests for `id_sync::registry` signed list invariants,
//! canonical CBOR round-trips, policy/reason length bounds, monotonic inclusion,
//! quiet retirement, and mirror import semantics.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;
const DAY: u64 = 24 * 60 * 60;

fn signed_world(
    seed: u8,
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let world_id = key.verifying_key().to_bytes();
    let announcement = Announcement {
        world_id,
        name: format!("world-{seed}"),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement)
        .map_err(|err| TestCaseError::fail(format!("announcement signing failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn policy_length_boundary(
        reg_seed in any::<u8>(),
        valid_len in 0usize..=MAX_POLICY_CHARS,
        extra in 1usize..=64,
    ) {
        let key_ok = SigningKey::from_bytes(&[reg_seed; 32]);
        let ok_policy = "p".repeat(valid_len);
        prop_assert!(Registry::new(key_ok, ok_policy).is_ok());

        let key_bad = SigningKey::from_bytes(&[reg_seed; 32]);
        let bad_policy = "p".repeat(MAX_POLICY_CHARS + extra);
        prop_assert!(Registry::new(key_bad, bad_policy).is_err());
    }

    #[test]
    fn delist_reason_length_boundary(
        reg_seed in any::<u8>(),
        world_id in any::<[u8; 32]>(),
        valid_len in 0usize..=MAX_REASON_CHARS,
        extra in 1usize..=64,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "open")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;
        let ok_reason = "r".repeat(valid_len);
        let seq = reg
            .delist(world_id, &ok_reason, NOW)
            .map_err(|err| TestCaseError::fail(format!("valid delist failed: {err}")))?;
        prop_assert_eq!(seq, 1);

        let published = reg
            .publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        let tomb = published.list.tombstone(&world_id);
        prop_assert!(tomb.is_some());
        if let Some(t) = tomb {
            prop_assert_eq!(&t.reason, &ok_reason);
            prop_assert_eq!(t.removed_at, NOW);
            prop_assert_eq!(t.registry_seq, 1);
        }

        let bad_reason = "r".repeat(MAX_REASON_CHARS + extra);
        prop_assert!(reg.delist(world_id, &bad_reason, NOW + 1).is_err());
    }

    #[test]
    fn publish_cbor_roundtrip_verify_and_resume(
        reg_seed in 1u8..=250,
        raw_seeds in prop::collection::vec(1u8..=250, 2..=7),
        tamper_idx in 0usize..64,
        tamper_mask in 1u8..=255,
    ) {
        let unique: Vec<u8> = raw_seeds
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assume!(unique.len() >= 2);

        let delist_seed = unique[0];
        let listed_seeds = &unique[1..];

        let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "audit policy")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;

        let mut expected_listed = Vec::new();
        for &seed in listed_seeds {
            let ann = signed_world(seed, 1, Visibility::Listed, NOW, NOW + 3 * DAY)?;
            expected_listed.push(ann.announcement.world_id);
            reg.include(ann, NOW)
                .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        }

        let delisted_world = SigningKey::from_bytes(&[delist_seed; 32])
            .verifying_key()
            .to_bytes();
        reg.delist(delisted_world, "policy violation", NOW)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;

        let published = reg
            .publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());

        let other_key = SigningKey::from_bytes(&[reg_seed.wrapping_add(1); 32])
            .verifying_key()
            .to_bytes();
        prop_assert!(published.verify_from(&other_key).is_err());

        // Canonical CBOR round-trip.
        let bytes = published
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let decoded = SignedRegistryList::from_bytes(&bytes)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(&decoded, &published);

        // Strict world-key ordering and binary-search lookup.
        for pair in published.list.entries.windows(2) {
            prop_assert!(
                pair[0].announcement.announcement.world_id
                    < pair[1].announcement.announcement.world_id
            );
        }
        for world_id in &expected_listed {
            prop_assert!(published.list.entry(world_id).is_some());
            prop_assert!(published.list.tombstone(world_id).is_none());
        }
        prop_assert!(published.list.entry(&delisted_world).is_none());
        prop_assert!(published.list.tombstone(&delisted_world).is_some());
        prop_assert_eq!(published.list.live_entries(NOW).count(), expected_listed.len());
        prop_assert_eq!(published.list.live_entries(NOW + 3 * DAY).count(), 0);

        // Resume produces an identical signed list at the same timestamp.
        let mut resumed = Registry::resume(SigningKey::from_bytes(&[reg_seed; 32]), &published)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        let republished = resumed
            .publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("republish failed: {err}")))?;
        prop_assert_eq!(&republished, &published);

        // Signature tampering invalidates verification.
        let mut tampered = published.clone();
        tampered.signature[tamper_idx] ^= tamper_mask;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn unlisted_rejected_and_include_idempotent_and_monotonic(
        reg_seed in any::<u8>(),
        world_seed in any::<u8>(),
        seq1 in 2u64..1_000,
        delta in 1u64..1_000,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "listed only")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;

        let unlisted = signed_world(world_seed, seq1, Visibility::Unlisted, NOW, NOW + DAY)?;
        prop_assert!(reg.include(unlisted, NOW).is_err());

        let ann1 = signed_world(world_seed, seq1, Visibility::Listed, NOW, NOW + DAY)?;
        let rseq1 = reg
            .include(ann1.clone(), NOW)
            .map_err(|err| TestCaseError::fail(format!("first include failed: {err}")))?;
        let rseq1_repeat = reg
            .include(ann1, NOW)
            .map_err(|err| TestCaseError::fail(format!("idempotent include failed: {err}")))?;
        prop_assert_eq!(rseq1, rseq1_repeat);

        // Lower seq is rejected.
        let stale = signed_world(world_seed, seq1 - 1, Visibility::Listed, NOW, NOW + DAY)?;
        prop_assert!(reg.include(stale, NOW).is_err());

        // Higher seq advances registry_seq.
        let newer = signed_world(world_seed, seq1 + delta, Visibility::Listed, NOW, NOW + 2 * DAY)?;
        let rseq2 = reg
            .include(newer, NOW)
            .map_err(|err| TestCaseError::fail(format!("newer include failed: {err}")))?;
        prop_assert!(rseq2 > rseq1);
    }

    #[test]
    fn retire_quietly_leaves_no_tombstone_and_is_idempotent(
        reg_seed in any::<u8>(),
        world_seed in any::<u8>(),
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "privacy exit")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;
        let ann = signed_world(world_seed, 1, Visibility::Listed, NOW, NOW + DAY)?;
        let world_id = ann.announcement.world_id;
        reg.include(ann, NOW)
            .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;

        prop_assert!(reg.retire_quietly(&world_id));
        prop_assert!(!reg.retire_quietly(&world_id));

        let published = reg
            .publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(published.list.entry(&world_id).is_none());
        prop_assert!(published.list.tombstone(&world_id).is_none());
    }

    #[test]
    fn import_respects_local_tombstones_policy_and_isolates_source_tombstones(
        src_seed in 1u8..=100,
        dst_seed in 101u8..=200,
        accept_b in any::<bool>(),
    ) {
        let mut src = Registry::new(SigningKey::from_bytes(&[src_seed; 32]), "source")
            .map_err(|err| TestCaseError::fail(format!("src Registry::new failed: {err}")))?;
        let mut dst = Registry::new(SigningKey::from_bytes(&[dst_seed; 32]), "mirror")
            .map_err(|err| TestCaseError::fail(format!("dst Registry::new failed: {err}")))?;

        let ann_a = signed_world(201, 1, Visibility::Listed, NOW, NOW + 2 * DAY)?;
        let ann_b = signed_world(202, 1, Visibility::Listed, NOW, NOW + 2 * DAY)?;
        let world_a = ann_a.announcement.world_id;
        let world_b = ann_b.announcement.world_id;
        let world_c = SigningKey::from_bytes(&[203; 32]).verifying_key().to_bytes();

        src.include(ann_a, NOW)
            .map_err(|err| TestCaseError::fail(format!("src include A failed: {err}")))?;
        src.include(ann_b, NOW)
            .map_err(|err| TestCaseError::fail(format!("src include B failed: {err}")))?;
        src.delist(world_c, "source opinion", NOW)
            .map_err(|err| TestCaseError::fail(format!("src delist C failed: {err}")))?;
        let src_list = src
            .publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("src publish failed: {err}")))?;

        // Mirror locally delisted world A.
        dst.delist(world_a, "local delist", NOW)
            .map_err(|err| TestCaseError::fail(format!("dst delist A failed: {err}")))?;

        let report = dst
            .import(&src_list, Some(&src.registry_key()), NOW, |_| accept_b)
            .map_err(|err| TestCaseError::fail(format!("import failed: {err}")))?;

        prop_assert_eq!(report.delisted_here, vec![world_a]);
        prop_assert_eq!(report.source_tombstones, vec![world_c]);
        if accept_b {
            prop_assert_eq!(report.included, vec![world_b]);
            prop_assert!(report.declined.is_empty());
        } else {
            prop_assert!(report.included.is_empty());
            prop_assert_eq!(report.declined, vec![world_b]);
        }

        let dst_list = dst
            .publish(NOW)
            .map_err(|err| TestCaseError::fail(format!("dst publish failed: {err}")))?;
        prop_assert!(dst_list.list.tombstone(&world_a).is_some());
        prop_assert!(dst_list.list.tombstone(&world_c).is_none());
        prop_assert_eq!(dst_list.list.entry(&world_b).is_some(), accept_b);
    }
}
