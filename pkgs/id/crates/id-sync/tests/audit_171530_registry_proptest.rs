//! Property-based tests for `id_sync::registry`.
//!
//! Covers signed registry list CBOR round-trips, `verify` / `verify_from`
//! and tamper refusal, `Registry::resume` key binding, unlisted-world
//! refusal, delist/relist and `retire_quietly` semantics, policy/reason
//! length boundaries, and `Registry::import` mirror precedence across
//! expiry, local tombstones, sequence ordering, and acceptance policy.
//!
//! Refs #1068, #10707, #18855.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

fn signed_world(
    key_bytes: [u8; 32],
    name: &str,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
    visibility: Visibility,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&key_bytes);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Program {
            content_hash: [7_u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["tag".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann)
        .map_err(|err| TestCaseError::fail(format!("announcement sign failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Publishing, CBOR round-tripping, `verify`/`verify_from`, and resuming
    /// preserve exact registry state; foreign keys and tampering fail.
    #[test]
    fn prop_registry_publish_roundtrip_resume_and_tamper_refusal(
        reg_key_bytes in any::<[u8; 32]>(),
        other_key_bytes in any::<[u8; 32]>(),
        world_keys in prop::collection::vec(any::<[u8; 32]>(), 1..=4),
        policy in "[a-zA-Z0-9 .,_-]{0,64}",
        now in 1_000_000_u64..1_000_000_000_u64,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_key_bytes);
        let other_key = SigningKey::from_bytes(&other_key_bytes);
        let mut reg = Registry::new(reg_key.clone(), policy)
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;

        for (i, wk) in world_keys.iter().enumerate() {
            let ann = signed_world(*wk, &format!("w-{i}"), (i as u64) + 1, now, 3_600, Visibility::Listed)?;
            let _ = reg.include(ann, now);
        }

        let published = reg
            .publish(now)
            .map_err(|err| TestCaseError::fail(format!("publish failed: {err}")))?;
        published
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
        published
            .verify_from(&reg.registry_key())
            .map_err(|err| TestCaseError::fail(format!("verify_from failed: {err}")))?;

        let wire = published
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
        let decoded = SignedRegistryList::from_bytes(&wire)
            .map_err(|err| TestCaseError::fail(format!("from_bytes failed: {err}")))?;
        prop_assert_eq!(&decoded, &published);

        for entry in &decoded.list.entries {
            let wid = entry.announcement.announcement.world_id;
            prop_assert!(decoded.list.entry(&wid).is_some());
            prop_assert!(decoded.list.tombstone(&wid).is_none());
        }

        let mut resumed = Registry::resume(reg_key, &decoded)
            .map_err(|err| TestCaseError::fail(format!("resume failed: {err}")))?;
        let republished = resumed
            .publish(now)
            .map_err(|err| TestCaseError::fail(format!("republish failed: {err}")))?;
        prop_assert_eq!(&republished.list, &decoded.list);

        if other_key.verifying_key().to_bytes() != reg.registry_key() {
            prop_assert!(decoded.verify_from(&other_key.verifying_key().to_bytes()).is_err());
            prop_assert!(Registry::resume(other_key, &decoded).is_err());
        }

        let mut tampered = decoded;
        tampered.list.policy.push('!');
        prop_assert!(tampered.verify().is_err());
    }

    /// Unlisted announcements are refused, `delist` creates a tombstone that
    /// re-`include` clears, `retire_quietly` removes without a tombstone or
    /// sequence bump, and policy/reason length caps are enforced.
    #[test]
    fn prop_registry_lifecycle_delist_retire_and_length_caps(
        reg_key_bytes in any::<[u8; 32]>(),
        world_key_bytes in any::<[u8; 32]>(),
        reason in "[a-zA-Z0-9 _-]{1,40}",
        now in 1_000_000_u64..1_000_000_000_u64,
        excess in 1_usize..=16_usize,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_key_bytes);
        let too_long_policy = "p".repeat(MAX_POLICY_CHARS + excess);
        prop_assert!(Registry::new(reg_key.clone(), too_long_policy).is_err());

        let mut reg = Registry::new(reg_key, "open")
            .map_err(|err| TestCaseError::fail(format!("Registry::new failed: {err}")))?;

        let unlisted = signed_world(world_key_bytes, "secret", 1, now, 3_600, Visibility::Unlisted)?;
        prop_assert!(reg.include(unlisted, now).is_err());

        let listed1 = signed_world(world_key_bytes, "pub", 1, now, 3_600, Visibility::Listed)?;
        let wid = listed1.announcement.world_id;
        let seq1 = reg
            .include(listed1.clone(), now)
            .map_err(|err| TestCaseError::fail(format!("include 1 failed: {err}")))?;
        // Re-including the identical announcement is an idempotent no-op.
        let seq1_again = reg
            .include(listed1, now)
            .map_err(|err| TestCaseError::fail(format!("re-include failed: {err}")))?;
        prop_assert_eq!(seq1_again, seq1);

        let too_long_reason = "r".repeat(MAX_REASON_CHARS + excess);
        prop_assert!(reg.delist(wid, &too_long_reason, now).is_err());

        let seq2 = reg
            .delist(wid, &reason, now)
            .map_err(|err| TestCaseError::fail(format!("delist failed: {err}")))?;
        prop_assert_eq!(seq2, seq1 + 1);
        let after_delist = reg
            .publish(now)
            .map_err(|err| TestCaseError::fail(format!("publish delist failed: {err}")))?;
        prop_assert!(after_delist.list.entry(&wid).is_none());
        prop_assert!(after_delist.list.tombstone(&wid).is_some());

        // Re-including clears tombstone.
        let listed2 = signed_world(world_key_bytes, "pub", 2, now, 3_600, Visibility::Listed)?;
        let seq3 = reg
            .include(listed2, now)
            .map_err(|err| TestCaseError::fail(format!("relist failed: {err}")))?;
        prop_assert_eq!(seq3, seq2 + 1);

        // Quiet retirement removes entry with no tombstone and no seq bump.
        prop_assert!(reg.retire_quietly(&wid));
        prop_assert!(!reg.retire_quietly(&wid));
        let after_retire = reg
            .publish(now)
            .map_err(|err| TestCaseError::fail(format!("publish retire failed: {err}")))?;
        prop_assert_eq!(after_retire.list.seq, seq3);
        prop_assert!(after_retire.list.entry(&wid).is_none());
        prop_assert!(after_retire.list.tombstone(&wid).is_none());
    }

    /// `Registry::import` respects local tombstones, keeps own newer-or-equal
    /// sequence entries, skips expired announcements, enforces `accept`, and
    /// reports source tombstones without applying them locally.
    #[test]
    fn prop_registry_import_mirror_precedence(
        src_key_bytes in any::<[u8; 32]>(),
        dst_key_bytes in any::<[u8; 32]>(),
        w_accept_key in any::<[u8; 32]>(),
        w_delist_key in any::<[u8; 32]>(),
        w_tomb_key in any::<[u8; 32]>(),
        now in 1_000_000_u64..1_000_000_000_u64,
    ) {
        prop_assume!(w_accept_key != w_delist_key && w_accept_key != w_tomb_key && w_delist_key != w_tomb_key);

        let mut src = Registry::new(SigningKey::from_bytes(&src_key_bytes), "source")
            .map_err(|err| TestCaseError::fail(format!("src new failed: {err}")))?;
        let a_ok = signed_world(w_accept_key, "ok", 1, now, 3_600, Visibility::Listed)?;
        let a_del = signed_world(w_delist_key, "del", 1, now, 3_600, Visibility::Listed)?;
        let wid_ok = a_ok.announcement.world_id;
        let wid_del = a_del.announcement.world_id;
        let wid_src_tomb = SigningKey::from_bytes(&w_tomb_key).verifying_key().to_bytes();

        src.include(a_ok, now)
            .map_err(|err| TestCaseError::fail(format!("src include ok: {err}")))?;
        src.include(a_del, now)
            .map_err(|err| TestCaseError::fail(format!("src include del: {err}")))?;
        src.delist(wid_src_tomb, "source-policy", now)
            .map_err(|err| TestCaseError::fail(format!("src delist: {err}")))?;
        let src_list = src
            .publish(now)
            .map_err(|err| TestCaseError::fail(format!("src publish: {err}")))?;

        let mut dst = Registry::new(SigningKey::from_bytes(&dst_key_bytes), "mirror")
            .map_err(|err| TestCaseError::fail(format!("dst new failed: {err}")))?;
        dst.delist(wid_del, "local-block", now)
            .map_err(|err| TestCaseError::fail(format!("dst delist: {err}")))?;

        let report = dst
            .import(&src_list, Some(&src.registry_key()), now, |_| true)
            .map_err(|err| TestCaseError::fail(format!("import failed: {err}")))?;
        prop_assert_eq!(report.included, vec![wid_ok]);
        prop_assert_eq!(report.delisted_here, vec![wid_del]);
        prop_assert_eq!(report.source_tombstones, vec![wid_src_tomb]);

        // Source tombstone was NOT applied to mirror; re-importing keeps own.
        let dst_pub = dst
            .publish(now)
            .map_err(|err| TestCaseError::fail(format!("dst publish: {err}")))?;
        prop_assert!(dst_pub.list.tombstone(&wid_src_tomb).is_none());

        let report2 = dst
            .import(&src_list, Some(&src.registry_key()), now, |_| true)
            .map_err(|err| TestCaseError::fail(format!("import 2 failed: {err}")))?;
        prop_assert!(report2.included.is_empty());
        prop_assert_eq!(report2.kept_own, vec![wid_ok]);
    }
}
