//! Property-based invariant tests for `id_sync::registry`.
//!
//! Strictly additive suite exercising:
//! - Canonical CBOR round-trip (`to_bytes` / `from_bytes`), deterministic
//!   re-publication, strict world-key ordering, and binary-search lookups.
//! - `Registry::include` idempotence, `Visibility::Unlisted` refusal,
//!   `delist` -> relist tombstone clearing, and `retire_quietly` privacy exit.
//! - Character-count bounds (`MAX_POLICY_CHARS`, `MAX_REASON_CHARS`) including
//!   multi-byte UTF-8 characters.
//! - Tamper detection across list signature, list policy, and nested world
//!   announcement fields.
//! - `Registry::resume` key-binding and state fidelity, plus expiry pruning in
//!   `Registry::publish` and `RegistryList::live_entries`.
//! - `Registry::import` disjoint partitioning across `included`, `kept_own`,
//!   `declined`, `delisted_here`, and `expired`, and non-application of
//!   `source_tombstones`.
//!
//! Refs #10707, #18855, #6287.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;
const DAY: u64 = 24 * 60 * 60;

fn key_from_tag(tag: u8) -> SigningKey {
    let mut bytes = [0_u8; 32];
    bytes[0] = tag;
    bytes[15] = tag.wrapping_mul(37).wrapping_add(11);
    bytes[31] = tag.wrapping_mul(73).wrapping_add(5);
    SigningKey::from_bytes(&bytes)
}

fn make_announcement(
    seed: u8,
    name: &str,
    tags: Vec<String>,
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = key_from_tag(seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags,
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement)
        .map_err(|err| TestCaseError::fail(format!("sign announcement failed: {err}")))
}

fn make_registry(seed: u8, policy: &str) -> Result<Registry, TestCaseError> {
    Registry::new(key_from_tag(seed), policy)
        .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn publish_round_trips_cbor_verifies_and_lookup_matches(
        reg_seed in 200_u8..250_u8,
        world_seeds in prop::collection::btree_set(1_u8..40_u8, 1..=5),
        delist_seed in 41_u8..80_u8,
        policy in "[a-z0-9 ]{0,40}",
        reason in "[a-z0-9 ]{0,40}",
    ) {
        let mut reg = make_registry(reg_seed, &policy)?;
        let mut included_ids = BTreeSet::new();

        for seed in &world_seeds {
            let ann = make_announcement(
                *seed,
                &format!("world-{seed}"),
                vec!["open".to_owned()],
                1,
                Visibility::Listed,
                BASE_NOW,
                BASE_NOW + 3 * DAY,
            )?;
            included_ids.insert(ann.announcement.world_id);
            let seq = reg
                .include(ann, BASE_NOW)
                .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
            prop_assert!(seq >= 1);
        }

        let delist_world = key_from_tag(delist_seed).verifying_key().to_bytes();
        let delist_seq = reg
            .delist(delist_world, &reason, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;
        prop_assert_eq!(delist_seq, (world_seeds.len() as u64) + 1);

        let published = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(published.verify_from(&[0_u8; 32]).is_err());

        // Strict world-key ordering for entries and tombstones.
        for pair in published.list.entries.windows(2) {
            prop_assert!(
                pair[0].announcement.announcement.world_id
                    < pair[1].announcement.announcement.world_id
            );
        }
        for pair in published.list.tombstones.windows(2) {
            prop_assert!(pair[0].world_id < pair[1].world_id);
        }

        // Binary-search lookups match included entries and tombstone.
        for wid in &included_ids {
            prop_assert!(published.list.entry(wid).is_some());
            prop_assert!(published.list.tombstone(wid).is_none());
        }
        prop_assert!(published.list.entry(&delist_world).is_none());
        let Some(tomb) = published.list.tombstone(&delist_world) else {
            return Err(TestCaseError::fail("expected tombstone for delisted world"));
        };
        prop_assert_eq!(&tomb.reason, &reason);

        // CBOR round-trip and deterministic re-publication.
        let bytes = published
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let decoded = SignedRegistryList::from_bytes(&bytes)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(&decoded, &published);
        prop_assert!(decoded.verify().is_ok());

        let republished_bytes = reg
            .publish(BASE_NOW)
            .and_then(|l| l.to_bytes())
            .map_err(|err| TestCaseError::fail(format!("republish failed: {err}")))?;
        prop_assert_eq!(republished_bytes, bytes);
    }

    #[test]
    fn include_idempotence_delist_relist_and_retire_quietly(
        reg_seed in 200_u8..240_u8,
        world_seed in 1_u8..50_u8,
        reason in "[a-z ]{1,30}",
    ) {
        let mut reg = make_registry(reg_seed, "curated")?;

        // Unlisted announcements are always refused.
        let unlisted = make_announcement(
            world_seed,
            "private",
            Vec::new(),
            1,
            Visibility::Unlisted,
            BASE_NOW,
            BASE_NOW + DAY,
        )?;
        prop_assert!(reg.include(unlisted, BASE_NOW).is_err());

        // Listed announcement succeeds; identical re-include is a no-op.
        let listed = make_announcement(
            world_seed,
            "public",
            vec!["calm".to_owned()],
            1,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + 2 * DAY,
        )?;
        let wid = listed.announcement.world_id;
        let seq1 = reg
            .include(listed.clone(), BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("first include failed: {err}")))?;
        let seq1_repeat = reg
            .include(listed.clone(), BASE_NOW + 10)
            .map_err(|err| TestCaseError::fail(format!("repeat include failed: {err}")))?;
        prop_assert_eq!(seq1_repeat, seq1);

        // Delist removes entry and records tombstone; relist clears tombstone.
        let seq2 = reg
            .delist(wid, &reason, BASE_NOW + 20)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;
        prop_assert_eq!(seq2, seq1 + 1);
        let after_delist = reg
            .publish(BASE_NOW + 20)
            .map_err(|err| TestCaseError::fail(format!("publish after delist failed: {err}")))?;
        prop_assert!(after_delist.list.entry(&wid).is_none());
        prop_assert!(after_delist.list.tombstone(&wid).is_some());

        let seq3 = reg
            .include(listed, BASE_NOW + 30)
            .map_err(|err| TestCaseError::fail(format!("relist failed: {err}")))?;
        prop_assert_eq!(seq3, seq2 + 1);
        let after_relist = reg
            .publish(BASE_NOW + 30)
            .map_err(|err| TestCaseError::fail(format!("publish after relist failed: {err}")))?;
        prop_assert!(after_relist.list.entry(&wid).is_some());
        prop_assert!(after_relist.list.tombstone(&wid).is_none());

        // retire_quietly removes entry without tombstone or seq bump.
        prop_assert!(reg.retire_quietly(&wid));
        prop_assert!(!reg.retire_quietly(&wid));
        let after_retire = reg
            .publish(BASE_NOW + 40)
            .map_err(|err| TestCaseError::fail(format!("publish after retire failed: {err}")))?;
        prop_assert!(after_retire.verify().is_ok());
        prop_assert_eq!(after_retire.list.seq, seq3);
        prop_assert!(after_retire.list.entry(&wid).is_none());
        prop_assert!(after_retire.list.tombstone(&wid).is_none());
    }

    #[test]
    fn policy_and_reason_char_limits_enforced_including_multibyte_unicode(
        reg_seed in 200_u8..240_u8,
        extra_chars in 1_usize..=8_usize,
        use_multibyte in any::<bool>(),
    ) {
        let ch = if use_multibyte { 'é' } else { 'a' };

        let ok_policy: String = std::iter::repeat_n(ch, MAX_POLICY_CHARS).collect();
        let bad_policy: String = std::iter::repeat_n(ch, MAX_POLICY_CHARS + extra_chars).collect();
        prop_assert!(Registry::new(key_from_tag(reg_seed), ok_policy).is_ok());
        prop_assert!(Registry::new(key_from_tag(reg_seed), bad_policy).is_err());

        let mut reg = make_registry(reg_seed, "ok")?;
        let ok_reason: String = std::iter::repeat_n(ch, MAX_REASON_CHARS).collect();
        let bad_reason: String = std::iter::repeat_n(ch, MAX_REASON_CHARS + extra_chars).collect();
        let wid = key_from_tag(7).verifying_key().to_bytes();
        prop_assert!(reg.delist(wid, &bad_reason, BASE_NOW).is_err());
        prop_assert!(reg.delist(wid, &ok_reason, BASE_NOW).is_ok());
    }

    #[test]
    fn tampering_list_or_nested_announcement_or_signature_fails_verify(
        reg_seed in 200_u8..240_u8,
        world_seed in 1_u8..50_u8,
        sig_idx in 0_usize..64_usize,
        bit_shift in 0_u8..8_u8,
    ) {
        let mut reg = make_registry(reg_seed, "integrity")?;
        let ann = make_announcement(
            world_seed,
            "harbor",
            Vec::new(),
            1,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + DAY,
        )?;
        reg.include(ann, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include failed: {err}")))?;
        let published = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        prop_assert!(published.verify().is_ok());

        // 1. Flip 1 bit in registry list signature.
        let mut bad_sig = published.clone();
        bad_sig.signature[sig_idx] ^= 1_u8 << bit_shift;
        prop_assert!(bad_sig.verify().is_err());

        // 2. Mutate list policy without re-signing.
        let mut bad_policy = published.clone();
        bad_policy.list.policy.push('!');
        prop_assert!(bad_policy.verify().is_err());

        // 3. Mutate nested announcement name (even if list signature were unchecked,
        //    both list signature and world signature reject it).
        let mut bad_entry = published;
        if let Some(first) = bad_entry.list.entries.first_mut() {
            first.announcement.announcement.name.push('x');
        }
        prop_assert!(bad_entry.verify().is_err());
    }

    #[test]
    fn resume_preserves_state_and_publish_drops_expired_entries(
        reg_seed in 200_u8..230_u8,
        wrong_seed in 231_u8..250_u8,
        ttl_short in 10_u64..1_000_u64,
        ttl_extra in 10_u64..1_000_u64,
    ) {
        let mut reg = make_registry(reg_seed, "resume-test")?;
        let short_exp = BASE_NOW + ttl_short;
        let long_exp = short_exp + ttl_extra;

        let ann_short = make_announcement(
            1,
            "ephemeral",
            Vec::new(),
            1,
            Visibility::Listed,
            BASE_NOW,
            short_exp,
        )?;
        let ann_long = make_announcement(
            2,
            "durable",
            Vec::new(),
            1,
            Visibility::Listed,
            BASE_NOW,
            long_exp,
        )?;
        let id_short = ann_short.announcement.world_id;
        let id_long = ann_long.announcement.world_id;

        reg.include(ann_short, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include short failed: {err}")))?;
        reg.include(ann_long, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("include long failed: {err}")))?;

        let snap = reg
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("publish snap failed: {err}")))?;
        prop_assert_eq!(snap.list.live_entries(BASE_NOW).count(), 2);
        prop_assert_eq!(snap.list.live_entries(short_exp).count(), 1);
        prop_assert_eq!(snap.list.live_entries(long_exp).count(), 0);

        // Wrong key cannot resume.
        prop_assert!(Registry::resume(key_from_tag(wrong_seed), &snap).is_err());

        // Matching key resumes identically and drops expired entry at short_exp without tombstoning it.
        let mut resumed = Registry::resume(key_from_tag(reg_seed), &snap)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        let after_expiry = resumed
            .publish(short_exp)
            .map_err(|err| TestCaseError::fail(format!("publish after expiry failed: {err}")))?;
        prop_assert!(after_expiry.verify().is_ok());
        prop_assert!(after_expiry.list.entry(&id_short).is_none());
        prop_assert!(after_expiry.list.tombstone(&id_short).is_none());
        prop_assert!(after_expiry.list.entry(&id_long).is_some());
    }

    #[test]
    fn import_partitions_source_entries_and_reports_source_tombstones(
        src_seed in 200_u8..220_u8,
        mirror_seed in 221_u8..240_u8,
        wrong_seed in 241_u8..250_u8,
    ) {
        let mut source = make_registry(src_seed, "source")?;
        let w_include = make_announcement(
            1,
            "accept-me",
            vec!["ok".to_owned()],
            2,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + 2 * DAY,
        )?;
        let w_decline = make_announcement(
            2,
            "decline-me",
            vec!["nope".to_owned()],
            1,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + 2 * DAY,
        )?;
        let w_delisted = make_announcement(
            3,
            "delisted-here",
            vec!["ok".to_owned()],
            1,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + 2 * DAY,
        )?;
        let w_kept_src = make_announcement(
            4,
            "older-seq",
            vec!["ok".to_owned()],
            1,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + 2 * DAY,
        )?;
        let w_kept_own = make_announcement(
            4,
            "newer-seq",
            vec!["ok".to_owned()],
            2,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + 2 * DAY,
        )?;
        let w_expired = make_announcement(
            5,
            "will-expire",
            vec!["ok".to_owned()],
            1,
            Visibility::Listed,
            BASE_NOW,
            BASE_NOW + 50,
        )?;
        let src_tomb_id = key_from_tag(6).verifying_key().to_bytes();

        for ann in [&w_include, &w_decline, &w_delisted, &w_kept_src, &w_expired] {
            source
                .include(ann.clone(), BASE_NOW)
                .map_err(|err| TestCaseError::fail(format!("source include failed: {err}")))?;
        }
        source
            .delist(src_tomb_id, "source-only reason", BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("source delist failed: {err}")))?;
        let source_list = source
            .publish(BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("source publish failed: {err}")))?;

        let mut mirror = make_registry(mirror_seed, "mirror")?;
        mirror
            .delist(w_delisted.announcement.world_id, "local ban", BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("mirror delist failed: {err}")))?;
        mirror
            .include(w_kept_own, BASE_NOW)
            .map_err(|err| TestCaseError::fail(format!("mirror include own failed: {err}")))?;

        // Mismatched expected source key fails closed.
        let wrong_key = key_from_tag(wrong_seed).verifying_key().to_bytes();
        prop_assert!(
            mirror
                .import(&source_list, Some(&wrong_key), BASE_NOW + 100, |_| true)
                .is_err()
        );

        let report = mirror
            .import(
                &source_list,
                Some(&source.registry_key()),
                BASE_NOW + 100,
                |a| a.announcement.tags.iter().any(|t| t == "ok"),
            )
            .map_err(|err| TestCaseError::fail(format!("mirror import failed: {err}")))?;

        prop_assert_eq!(report.included, vec![w_include.announcement.world_id]);
        prop_assert_eq!(report.declined, vec![w_decline.announcement.world_id]);
        prop_assert_eq!(report.delisted_here, vec![w_delisted.announcement.world_id]);
        prop_assert_eq!(report.kept_own, vec![w_kept_src.announcement.world_id]);
        prop_assert_eq!(report.expired, vec![w_expired.announcement.world_id]);
        prop_assert_eq!(report.source_tombstones, vec![src_tomb_id]);

        let mirror_pub = mirror
            .publish(BASE_NOW + 100)
            .map_err(|err| TestCaseError::fail(format!("mirror publish failed: {err}")))?;
        prop_assert!(mirror_pub.verify().is_ok());
        // Source tombstone was reported, not applied to mirror.
        prop_assert!(mirror_pub.list.tombstone(&src_tomb_id).is_none());
        prop_assert!(mirror_pub.list.entry(&w_include.announcement.world_id).is_some());
        prop_assert!(mirror_pub.list.entry(&w_decline.announcement.world_id).is_none());
    }
}
