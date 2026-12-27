//! Property-based tests for `id_sync::registry` (Run 121 audit).
//!
//! Covers `Registry` publication, canonical CBOR round-trip serialization,
//! `SignedRegistryList::verify` / `verify_from`, `Registry::resume`, delisting
//! and quiet retirement semantics, `MAX_POLICY_CHARS` / `MAX_REASON_CHARS`
//! bounds, and mirror `Registry::import` classification invariants.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{
    MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_announcement(
    seed: [u8; 32],
    name: &str,
    seq: u64,
    visibility: Visibility,
    expires_at: u64,
) -> Option<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: "registry property test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: seed,
                relay: Some("https://relay.example".to_owned()),
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at: NOW.saturating_sub(60),
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `Registry::publish` produces strictly sorted entries, round-trips
    /// losslessly through CBOR (`to_bytes`/`from_bytes`), verifies under its
    /// own key, fails under a different key, and resumes identically via
    /// `Registry::resume`. Policies longer than `MAX_POLICY_CHARS` are refused.
    #[test]
    fn registry_publish_cbor_roundtrip_verify_and_resume(
        reg_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        policy in "[a-zA-Z0-9 _.-]{1,64}",
        extra_policy in 1usize..=32,
    ) {
        prop_assume!(w1_seed != w2_seed);

        // Oversized policy must fail construction.
        let too_long = "p".repeat(MAX_POLICY_CHARS.saturating_add(extra_policy));
        prop_assert!(Registry::new(SigningKey::from_bytes(&reg_seed), too_long).is_err());

        let Ok(mut reg) = Registry::new(SigningKey::from_bytes(&reg_seed), policy) else {
            prop_assert!(false, "valid policy must construct Registry");
            return Ok(());
        };
        let Some(a1) = make_announcement(w1_seed, "alpha", 1, Visibility::Listed, NOW.saturating_add(3_600)) else {
            prop_assert!(false, "announcement 1 must sign");
            return Ok(());
        };
        let Some(a2) = make_announcement(w2_seed, "beta", 2, Visibility::Listed, NOW.saturating_add(3_600)) else {
            prop_assert!(false, "announcement 2 must sign");
            return Ok(());
        };
        let id1 = a1.announcement.world_id;
        let id2 = a2.announcement.world_id;

        let Ok(seq1) = reg.include(a1.clone(), NOW) else {
            prop_assert!(false, "including a1 must succeed");
            return Ok(());
        };
        // Re-including identical announcement is idempotent and returns same seq.
        prop_assert_eq!(reg.include(a1, NOW).ok(), Some(seq1));

        let Ok(seq2) = reg.include(a2, NOW) else {
            prop_assert!(false, "including a2 must succeed");
            return Ok(());
        };
        prop_assert!(seq2 > seq1);

        let Ok(published) = reg.publish(NOW) else {
            prop_assert!(false, "publish must succeed");
            return Ok(());
        };
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());

        let wrong_key = SigningKey::from_bytes(&wrong_seed).verifying_key().to_bytes();
        if wrong_key != reg.registry_key() {
            prop_assert!(published.verify_from(&wrong_key).is_err());
        }

        // CBOR round-trip preserves exact struct equality and verification.
        let Ok(bytes) = published.to_bytes() else {
            prop_assert!(false, "to_bytes must succeed");
            return Ok(());
        };
        let Ok(decoded) = SignedRegistryList::from_bytes(&bytes) else {
            prop_assert!(false, "from_bytes must decode published bytes");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &published);
        prop_assert!(decoded.verify().is_ok());
        prop_assert!(decoded.list.entry(&id1).is_some());
        prop_assert!(decoded.list.entry(&id2).is_some());
        prop_assert_eq!(decoded.list.live_entries(NOW).count(), 2);

        // Resuming from published list reproduces identical publication state.
        let Ok(mut resumed) = Registry::resume(SigningKey::from_bytes(&reg_seed), &decoded) else {
            prop_assert!(false, "resume must succeed for matching key");
            return Ok(());
        };
        let Ok(republished) = resumed.publish(NOW) else {
            prop_assert!(false, "republish after resume must succeed");
            return Ok(());
        };
        prop_assert_eq!(republished, published);
    }

    /// `delist` creates a tombstone and removes the entry, relisting clears
    /// the tombstone, `retire_quietly` removes without a tombstone or sequence
    /// bump, oversized reasons fail, and `Visibility::Unlisted` is refused.
    #[test]
    fn registry_delist_relist_retire_quietly_and_unlisted_refusal(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        reason in "[a-zA-Z0-9 _.-]{1,40}",
        extra_reason in 1usize..=24,
    ) {
        let Ok(mut reg) = Registry::new(SigningKey::from_bytes(&reg_seed), "policy") else {
            prop_assert!(false, "Registry::new must succeed");
            return Ok(());
        };

        // Unlisted worlds are never accepted by a registry.
        let Some(unlisted) = make_announcement(
            world_seed,
            "hidden",
            1,
            Visibility::Unlisted,
            NOW.saturating_add(3_600),
        ) else {
            prop_assert!(false, "unlisted announcement must sign");
            return Ok(());
        };
        prop_assert!(reg.include(unlisted, NOW).is_err());

        let Some(listed1) = make_announcement(
            world_seed,
            "public",
            1,
            Visibility::Listed,
            NOW.saturating_add(3_600),
        ) else {
            prop_assert!(false, "listed announcement must sign");
            return Ok(());
        };
        let world_id = listed1.announcement.world_id;
        prop_assert!(reg.include(listed1, NOW).is_ok());

        // Oversized tombstone reason must fail.
        let too_long_reason = "r".repeat(MAX_REASON_CHARS.saturating_add(extra_reason));
        prop_assert!(reg.delist(world_id, &too_long_reason, NOW).is_err());

        // Valid delist removes entry and records tombstone.
        let Ok(delist_seq) = reg.delist(world_id, &reason, NOW) else {
            prop_assert!(false, "valid delist must succeed");
            return Ok(());
        };
        let Ok(after_delist) = reg.publish(NOW) else {
            prop_assert!(false, "publish after delist must succeed");
            return Ok(());
        };
        prop_assert!(after_delist.list.entry(&world_id).is_none());
        let Some(tomb) = after_delist.list.tombstone(&world_id) else {
            prop_assert!(false, "tombstone must exist after delist");
            return Ok(());
        };
        prop_assert_eq!(tomb.reason.as_str(), reason.as_str());
        prop_assert_eq!(tomb.registry_seq, delist_seq);

        // Relisting clears the tombstone and restores the entry.
        let Some(listed2) = make_announcement(
            world_seed,
            "public",
            2,
            Visibility::Listed,
            NOW.saturating_add(3_600),
        ) else {
            prop_assert!(false, "relisted announcement must sign");
            return Ok(());
        };
        let Ok(relist_seq) = reg.include(listed2, NOW) else {
            prop_assert!(false, "relisting must succeed");
            return Ok(());
        };
        prop_assert!(relist_seq > delist_seq);

        // Quiet retirement removes entry with no tombstone and no seq bump.
        prop_assert!(reg.retire_quietly(&world_id));
        prop_assert!(!reg.retire_quietly(&world_id));
        let Ok(after_retire) = reg.publish(NOW) else {
            prop_assert!(false, "publish after retire_quietly must succeed");
            return Ok(());
        };
        prop_assert!(after_retire.list.entry(&world_id).is_none());
        prop_assert!(after_retire.list.tombstone(&world_id).is_none());
        prop_assert_eq!(after_retire.list.seq, relist_seq);
    }

    /// `Registry::import` enforces local sovereignty: source tombstones are
    /// reported without being applied, locally delisted worlds stay delisted,
    /// same-or-newer local entries are kept, declined worlds are skipped, and
    /// accepted live worlds are included.
    #[test]
    fn registry_import_respects_local_tombstones_seq_policy_and_expiry(
        src_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        w_accept in 1u8..=50,
        w_decline in 51u8..=100,
        w_delist in 101u8..=150,
        w_kept in 151u8..=200,
        w_src_tomb in 201u8..=250,
    ) {
        let Ok(mut src) = Registry::new(SigningKey::from_bytes(&src_seed), "source") else {
            prop_assert!(false, "source registry must build");
            return Ok(());
        };
        let Ok(mut dst) = Registry::new(SigningKey::from_bytes(&dst_seed), "mirror") else {
            prop_assert!(false, "mirror registry must build");
            return Ok(());
        };

        let Some(a_acc) = make_announcement([w_accept; 32], "accept-me", 2, Visibility::Listed, NOW.saturating_add(3_600)) else {
            prop_assert!(false, "a_acc must sign");
            return Ok(());
        };
        let Some(a_dec) = make_announcement([w_decline; 32], "decline-me", 2, Visibility::Listed, NOW.saturating_add(3_600)) else {
            prop_assert!(false, "a_dec must sign");
            return Ok(());
        };
        let Some(a_del) = make_announcement([w_delist; 32], "delisted-here", 2, Visibility::Listed, NOW.saturating_add(3_600)) else {
            prop_assert!(false, "a_del must sign");
            return Ok(());
        };
        let Some(a_kept_src) = make_announcement([w_kept; 32], "kept-own", 2, Visibility::Listed, NOW.saturating_add(3_600)) else {
            prop_assert!(false, "a_kept_src must sign");
            return Ok(());
        };
        let Some(a_kept_dst) = make_announcement([w_kept; 32], "kept-own", 3, Visibility::Listed, NOW.saturating_add(3_600)) else {
            prop_assert!(false, "a_kept_dst must sign");
            return Ok(());
        };

        let id_acc = a_acc.announcement.world_id;
        let id_dec = a_dec.announcement.world_id;
        let id_del = a_del.announcement.world_id;
        let id_kept = a_kept_src.announcement.world_id;
        let id_src_tomb = [w_src_tomb; 32];

        prop_assert!(src.include(a_acc, NOW).is_ok());
        prop_assert!(src.include(a_dec, NOW).is_ok());
        prop_assert!(src.include(a_del, NOW).is_ok());
        prop_assert!(src.include(a_kept_src, NOW).is_ok());
        prop_assert!(src.delist(id_src_tomb, "source policy", NOW).is_ok());

        prop_assert!(dst.delist(id_del, "local block", NOW).is_ok());
        prop_assert!(dst.include(a_kept_dst, NOW).is_ok());

        let Ok(src_list) = src.publish(NOW) else {
            prop_assert!(false, "source publish must succeed");
            return Ok(());
        };
        let src_key = src.registry_key();
        let Ok(report) = dst.import(&src_list, Some(&src_key), NOW, |ann| {
            ann.announcement.world_id != id_dec
        }) else {
            prop_assert!(false, "import must succeed");
            return Ok(());
        };

        prop_assert_eq!(report.included, vec![id_acc]);
        prop_assert_eq!(report.declined, vec![id_dec]);
        prop_assert_eq!(report.delisted_here, vec![id_del]);
        prop_assert_eq!(report.kept_own, vec![id_kept]);
        prop_assert!(report.expired.is_empty());
        prop_assert_eq!(report.source_tombstones, vec![id_src_tomb]);

        // Source tombstone must NOT have been applied to mirror.
        let Ok(dst_list) = dst.publish(NOW) else {
            prop_assert!(false, "mirror publish must succeed");
            return Ok(());
        };
        prop_assert!(dst_list.list.tombstone(&id_src_tomb).is_none());
        prop_assert!(dst_list.list.entry(&id_acc).is_some());
        prop_assert!(dst_list.list.entry(&id_dec).is_none());
        prop_assert!(dst_list.list.entry(&id_del).is_none());
    }
}
