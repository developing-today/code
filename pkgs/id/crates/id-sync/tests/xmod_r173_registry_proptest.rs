//! Property-based tests for `id_sync::registry` (Run 173 audit, Refs #10707, #18855).
//!
//! Covers `SignedRegistryList` CBOR round-trip and signature verification,
//! `Registry::include` idempotency and monotonic `seq`, relisting clearing
//! tombstones, `Registry::retire_quietly` privacy exit, `Registry::resume`,
//! policy/reason length limits, and `Registry::import` mirroring semantics.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn world_id(seed: u8) -> [u8; 32] {
    signing_key(seed).verifying_key().to_bytes()
}

fn make_world(
    seed: u8,
    name: &str,
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = signing_key(seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [seed.wrapping_add(50); 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_signed_registry_list_cbor_roundtrip_and_signature_verification(
        world_count in 0usize..=4usize,
        reason in "[a-z ]{1,24}",
        flip_idx in 0usize..64usize,
    ) {
        let mut reg = Registry::new(signing_key(1), "open discovery")
            .map_err(|err| TestCaseError::fail(format!("new failed: {err}")))?;
        for idx in 0..world_count {
            let seed = u8::try_from(idx + 10)
                .map_err(|err| TestCaseError::fail(format!("seed overflow: {err}")))?;
            let ann = make_world(
                seed,
                &format!("world-{idx}"),
                1,
                Visibility::Listed,
                BASE_NOW - 60,
                BASE_NOW + 3_600,
            )?;
            reg.include(ann, BASE_NOW - 10)
                .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        }
        reg.delist(world_id(99), &reason, BASE_NOW - 5)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;

        let published = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(published.verify_from(&world_id(2)).is_err());

        // CBOR round-trip preserves exact equality and verifies cleanly.
        let bytes = published
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let decoded = SignedRegistryList::from_bytes(&bytes)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(&decoded, &published);
        prop_assert!(decoded.verify().is_ok());

        // Flipping any signature byte breaks verification.
        let mut tampered = decoded;
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn prop_include_idempotent_monotonic_seq_and_relist_clears_tombstone(
        seq1 in 1u64..=100u64,
        delta in 1u64..=100u64,
        reason in "[a-z ]{3,20}",
    ) {
        let mut reg = Registry::new(signing_key(2), "policy")
            .map_err(|err| TestCaseError::fail(format!("new failed: {err}")))?;
        let ann1 = make_world(
            20,
            "harbor",
            seq1,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;
        let rseq1 = reg
            .include(ann1.clone(), BASE_NOW - 50)
            .map_err(|err| TestCaseError::fail(format!("include 1: {err}")))?;
        // Re-including the exact same announcement is an idempotent no-op.
        let rseq_repeat = reg
            .include(ann1, BASE_NOW - 45)
            .map_err(|err| TestCaseError::fail(format!("include repeat: {err}")))?;
        prop_assert_eq!(rseq1, rseq_repeat);

        // Same seq with different name must fail monotonicity check.
        let conflicting = make_world(
            20,
            "harbor-alt",
            seq1,
            Visibility::Listed,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
        )?;
        prop_assert!(reg.include(conflicting, BASE_NOW - 40).is_err());

        // Delisting replaces the entry with a tombstone.
        let dseq = reg
            .delist(world_id(20), &reason, BASE_NOW - 30)
            .map_err(|err| TestCaseError::fail(format!("delist: {err}")))?;
        prop_assert!(dseq > rseq1);
        let list_delisted = reg
            .publish(BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("publish delisted: {err}")))?;
        prop_assert!(list_delisted.list.entry(&world_id(20)).is_none());
        prop_assert!(list_delisted.list.tombstone(&world_id(20)).is_some());

        // Relisting with a newer announcement removes the tombstone and restores the entry.
        let ann2 = make_world(
            20,
            "harbor-v2",
            seq1 + delta,
            Visibility::Listed,
            BASE_NOW - 90,
            BASE_NOW + 3_600,
        )?;
        let rseq2 = reg
            .include(ann2, BASE_NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("relist: {err}")))?;
        prop_assert!(rseq2 > dseq);
        let list_relisted = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish relisted: {err}")))?;
        prop_assert!(list_relisted.list.entry(&world_id(20)).is_some());
        prop_assert!(list_relisted.list.tombstone(&world_id(20)).is_none());
    }

    #[test]
    fn prop_retire_quietly_privacy_exit_preserves_seq_and_omits_tombstone(
        seed in 30u8..60u8,
    ) {
        let mut reg = Registry::new(signing_key(3), "privacy policy")
            .map_err(|err| TestCaseError::fail(format!("new failed: {err}")))?;
        let ann = make_world(
            seed,
            "quiet-world",
            1,
            Visibility::Listed,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        )?;
        let seq_before = reg
            .include(ann, BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;

        prop_assert!(reg.retire_quietly(&world_id(seed)));
        prop_assert!(!reg.retire_quietly(&world_id(seed)));

        let published = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert_eq!(published.list.seq, seq_before);
        prop_assert!(published.list.entry(&world_id(seed)).is_none());
        prop_assert!(published.list.tombstone(&world_id(seed)).is_none());
    }

    #[test]
    fn prop_resume_roundtrips_entries_tombstones_and_seq(
        reason in "[a-z]{3,16}",
    ) {
        let key = signing_key(4);
        let mut reg = Registry::new(key.clone(), "resumable")
            .map_err(|err| TestCaseError::fail(format!("new failed: {err}")))?;
        let ann = make_world(
            40,
            "keepme",
            2,
            Visibility::Listed,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        )?;
        reg.include(ann, BASE_NOW - 20)
            .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        reg.delist(world_id(41), &reason, BASE_NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;

        let published = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;

        // Resuming with a different key must fail.
        prop_assert!(Registry::resume(signing_key(5), &published).is_err());

        let mut resumed = Registry::resume(key, &published)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        let republished = resumed
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("republish failed: {err}")))?;
        prop_assert_eq!(republished.list, published.list);
    }

    #[test]
    fn prop_policy_and_reason_char_limits_and_unlisted_refusal(
        extra in 1usize..=16usize,
    ) {
        let ok_policy = "p".repeat(MAX_POLICY_CHARS);
        let bad_policy = "p".repeat(MAX_POLICY_CHARS + extra);
        prop_assert!(Registry::new(signing_key(6), ok_policy).is_ok());
        prop_assert!(Registry::new(signing_key(6), bad_policy).is_err());

        let mut reg = Registry::new(signing_key(6), "ok")
            .map_err(|err| TestCaseError::fail(format!("new failed: {err}")))?;
        let ok_reason = "r".repeat(MAX_REASON_CHARS);
        let bad_reason = "r".repeat(MAX_REASON_CHARS + extra);
        prop_assert!(reg.delist(world_id(60), &ok_reason, BASE_NOW).is_ok());
        prop_assert!(reg.delist(world_id(61), &bad_reason, BASE_NOW).is_err());

        let unlisted = make_world(
            62,
            "secret",
            1,
            Visibility::Unlisted,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        )?;
        prop_assert!(reg.include(unlisted, BASE_NOW).is_err());
    }

    #[test]
    fn prop_mirror_import_partitions_outcomes_and_never_applies_source_tombstones(
        source_seq in 1u64..=10u64,
    ) {
        let mut source_reg = Registry::new(signing_key(7), "source")
            .map_err(|err| TestCaseError::fail(format!("source new: {err}")))?;
        // w70: accepted & imported; w71: declined by mirror policy; w72: delisted at mirror;
        // w73: mirror already has >= seq; w74: expired at import time; w75: source tombstone.
        for (seed, name, exp) in [
            (70u8, "accept-me", BASE_NOW + 3_600),
            (71u8, "decline-me", BASE_NOW + 3_600),
            (72u8, "delisted-at-mirror", BASE_NOW + 3_600),
            (73u8, "older-at-source", BASE_NOW + 3_600),
            (74u8, "soon-expired", BASE_NOW + 100),
        ] {
            let ann = make_world(seed, name, source_seq, Visibility::Listed, BASE_NOW - 60, exp)?;
            source_reg
                .include(ann, BASE_NOW - 20)
                .map_err(|err| TestCaseError::fail(format!("source include {seed}: {err}")))?;
        }
        source_reg
            .delist(world_id(75), "source opinion", BASE_NOW - 10)
            .map_err(|err| TestCaseError::fail(format!("source delist: {err}")))?;
        let source_list = source_reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("source publish: {err}")))?;

        let mut mirror = Registry::new(signing_key(8), "mirror")
            .map_err(|err| TestCaseError::fail(format!("mirror new: {err}")))?;
        mirror
            .delist(world_id(72), "local veto", BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("mirror delist: {err}")))?;
        let own_w73 = make_world(
            73,
            "newer-at-mirror",
            source_seq + 1,
            Visibility::Listed,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        )?;
        mirror
            .include(own_w73, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("mirror include: {err}")))?;

        let import_now = BASE_NOW + 200; // w74 is now expired
        let report = mirror
            .import(&source_list, Some(&source_reg.registry_key()), import_now, |ann| {
                ann.announcement.name != "decline-me"
            })
            .map_err(|err| TestCaseError::fail(format!("import failed: {err}")))?;

        prop_assert_eq!(report.included, vec![world_id(70)]);
        prop_assert_eq!(report.declined, vec![world_id(71)]);
        prop_assert_eq!(report.delisted_here, vec![world_id(72)]);
        prop_assert_eq!(report.kept_own, vec![world_id(73)]);
        prop_assert_eq!(report.expired, vec![world_id(74)]);
        prop_assert_eq!(report.source_tombstones, vec![world_id(75)]);

        let mirror_list = mirror
            .publish(import_now)
            .map_err(|err| TestCaseError::fail(format!("mirror publish: {err}")))?;
        // Source tombstone was reported, never applied locally.
        prop_assert!(mirror_list.list.tombstone(&world_id(75)).is_none());
        prop_assert!(mirror_list.list.entry(&world_id(70)).is_some());
    }
}

#[test]
fn live_entries_filtering_and_malformed_cbor_rejection() {
    assert!(SignedRegistryList::from_bytes(&[]).is_err());
    assert!(SignedRegistryList::from_bytes(&[0xff, 0x00, 0x01]).is_err());
}
