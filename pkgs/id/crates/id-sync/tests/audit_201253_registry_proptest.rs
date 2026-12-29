//! Property-based tests for `id_sync::registry` (Crate Audit 1A).
//!
//! Verifies policy and delist-reason length caps, inclusion refusal for
//! unlisted/expired announcements, `SignedRegistryList` CBOR round-trips and
//! tamper rejection, `Registry::resume` sequence continuity, `delist` /
//! `retire_quietly` transitions, and `Registry::import` classification.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{
    MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_signed_world(
    seed: [u8; 32],
    name: &str,
    seq: u64,
    visibility: Visibility,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: "registry audit world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [5_u8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility,
            issued_at: BASE_NOW.saturating_sub(60),
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("sign world failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn registry_policy_reason_and_inclusion_bounds(
        reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed in prop::array::uniform32(any::<u8>()),
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let too_long_policy = "p".repeat(MAX_POLICY_CHARS.saturating_add(1));
        prop_assert!(Registry::new(reg_key.clone(), too_long_policy).is_err());

        let mut registry = Registry::new(reg_key, "ok policy")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;

        let unlisted = make_signed_world(
            world_seed,
            "Hidden",
            1,
            Visibility::Unlisted,
            BASE_NOW.saturating_add(3_600),
        )?;
        prop_assert!(registry.include(unlisted, BASE_NOW).is_err());

        let expired = make_signed_world(world_seed, "Old", 1, Visibility::Listed, BASE_NOW)?;
        prop_assert!(registry.include(expired, BASE_NOW).is_err());

        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let too_long_reason = "r".repeat(MAX_REASON_CHARS.saturating_add(1));
        prop_assert!(registry.delist(world_id, &too_long_reason, BASE_NOW).is_err());
    }

    #[test]
    fn registry_publish_resume_cbor_roundtrip_and_tamper_rejection(
        reg_seed in prop::array::uniform32(any::<u8>()),
        other_reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed_a in prop::array::uniform32(any::<u8>()),
        world_seed_b in prop::array::uniform32(any::<u8>()),
        reason in "[a-z ]{1,24}",
        sig_flip in 0_usize..64_usize,
    ) {
        prop_assume!(reg_seed != other_reg_seed);
        prop_assume!(world_seed_a != world_seed_b);

        let reg_key = SigningKey::from_bytes(&reg_seed);
        let reg_id = reg_key.verifying_key().to_bytes();
        let other_reg_id = SigningKey::from_bytes(&other_reg_seed)
            .verifying_key()
            .to_bytes();

        let mut registry = Registry::new(reg_key.clone(), "curated worlds")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;
        prop_assert_eq!(registry.registry_key(), reg_id);

        let world_a = make_signed_world(
            world_seed_a,
            "Alpha",
            1,
            Visibility::Listed,
            BASE_NOW.saturating_add(3_600),
        )?;
        let id_a = world_a.announcement.world_id;
        let seq_a = registry
            .include(world_a, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include a failed: {err}")))?;
        prop_assert!(seq_a >= 1);

        let published = registry
            .publish(BASE_NOW.saturating_add(10))
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg_id).is_ok());
        prop_assert!(published.verify_from(&other_reg_id).is_err());
        prop_assert!(published.list.entry(&id_a).is_some());
        prop_assert_eq!(published.list.live_entries(BASE_NOW.saturating_add(10)).count(), 1);

        let cbor = published
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let decoded = SignedRegistryList::from_bytes(&cbor)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(&decoded, &published);

        let mut tampered = published.clone();
        tampered.signature[sig_flip] ^= 0x01;
        prop_assert!(tampered.verify().is_err());

        let mut resumed = Registry::resume(reg_key, &published)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        let world_b = make_signed_world(
            world_seed_b,
            "Beta",
            1,
            Visibility::Listed,
            BASE_NOW.saturating_add(3_600),
        )?;
        let id_b = world_b.announcement.world_id;
        resumed
            .include(world_b, BASE_NOW.saturating_add(20))
            .map_err(|err| TestCaseError::fail(format!("include b failed: {err}")))?;
        resumed
            .delist(id_a, &reason, BASE_NOW.saturating_add(30))
            .map_err(|err| TestCaseError::fail(format!("delist a failed: {err}")))?;
        prop_assert!(resumed.retire_quietly(&id_b));
        prop_assert!(!resumed.retire_quietly(&id_b));

        let published2 = resumed
            .publish(BASE_NOW.saturating_add(40))
            .map_err(|err| TestCaseError::fail(format!("publish2 failed: {err}")))?;
        prop_assert!(published2.list.seq > published.list.seq);
        prop_assert!(published2.list.entry(&id_a).is_none());
        prop_assert!(published2.list.tombstone(&id_a).is_some());
        prop_assert!(published2.list.entry(&id_b).is_none());
        prop_assert!(published2.list.tombstone(&id_b).is_none());
    }

    #[test]
    fn registry_import_classifies_included_delisted_and_declined(
        src_seed in prop::array::uniform32(any::<u8>()),
        dst_seed in prop::array::uniform32(any::<u8>()),
        world_seed_a in prop::array::uniform32(any::<u8>()),
        world_seed_b in prop::array::uniform32(any::<u8>()),
        world_seed_c in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(src_seed != dst_seed);
        prop_assume!(world_seed_a != world_seed_b);
        prop_assume!(world_seed_a != world_seed_c);
        prop_assume!(world_seed_b != world_seed_c);

        let src_key = SigningKey::from_bytes(&src_seed);
        let src_id = src_key.verifying_key().to_bytes();
        let dst_key = SigningKey::from_bytes(&dst_seed);

        let mut src = Registry::new(src_key, "source policy")
            .map_err(|err| TestCaseError::fail(format!("src Registry::new failed: {err}")))?;
        let wa = make_signed_world(world_seed_a, "KeepMe", 1, Visibility::Listed, BASE_NOW + 3_600)?;
        let wb = make_signed_world(world_seed_b, "DelistMe", 1, Visibility::Listed, BASE_NOW + 3_600)?;
        let wc = make_signed_world(world_seed_c, "DeclineMe", 1, Visibility::Listed, BASE_NOW + 3_600)?;
        let id_a = wa.announcement.world_id;
        let id_b = wb.announcement.world_id;
        let id_c = wc.announcement.world_id;

        src.include(wa, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("src include a failed: {err}")))?;
        src.include(wb, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("src include b failed: {err}")))?;
        src.include(wc, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("src include c failed: {err}")))?;
        let src_list = src
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("src publish failed: {err}")))?;

        let mut dst = Registry::new(dst_key, "dest policy")
            .map_err(|err| TestCaseError::fail(format!("dst Registry::new failed: {err}")))?;
        dst.delist(id_b, "blocked locally", BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("dst delist failed: {err}")))?;

        let report = dst
            .import(&src_list, Some(&src_id), BASE_NOW + 10, |ann| {
                ann.announcement.world_id != id_c
            })
            .map_err(|err| TestCaseError::fail(format!("import failed: {err}")))?;

        prop_assert_eq!(report.included, vec![id_a]);
        prop_assert_eq!(report.delisted_here, vec![id_b]);
        prop_assert_eq!(report.declined, vec![id_c]);
        prop_assert!(report.expired.is_empty());
        prop_assert!(report.kept_own.is_empty());
    }
}
