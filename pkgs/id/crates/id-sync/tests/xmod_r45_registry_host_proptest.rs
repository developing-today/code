//! Cross-module property-based tests for `registry` and `host`
//! (Run 45, `20261224-031243`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::host::{Availability, EnvelopeReceived};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};
use proptest::prelude::*;

fn make_announcement(
    seed: [u8; 32],
    name: String,
    visibility: Visibility,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name,
            description: "run 45 registry property test".to_owned(),
            subject: Subject::Endpoint {
                node_id: [7_u8; 32],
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
    .unwrap()
}

proptest! {
    #[test]
    fn registry_policy_and_delist_reason_char_bounds_are_enforced(
        reg_seed in prop::array::uniform32(any::<u8>()),
        world_id in prop::array::uniform32(any::<u8>()),
        policy_len in 0_usize..=MAX_POLICY_CHARS,
        reason_len in 0_usize..=MAX_REASON_CHARS,
        now in 1_000_000_u64..1_900_000_000,
    ) {
        let ok_policy = "a".repeat(policy_len);
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), ok_policy).unwrap();

        let over_policy = "a".repeat(MAX_POLICY_CHARS + 1);
        prop_assert!(Registry::new(SigningKey::from_bytes(&reg_seed), over_policy).is_err());

        let ok_reason = "r".repeat(reason_len);
        let seq = reg.delist(world_id, &ok_reason, now).unwrap();
        prop_assert_eq!(seq, 1);

        let over_reason = "r".repeat(MAX_REASON_CHARS + 1);
        prop_assert!(reg.delist(world_id, &over_reason, now + 1).is_err());
    }

    #[test]
    fn registry_include_publish_wire_roundtrip_resume_delist_and_retire_quietly(
        reg_seed in prop::array::uniform32(any::<u8>()),
        other_reg_seed in prop::array::uniform32(any::<u8>()),
        world_seed in prop::array::uniform32(any::<u8>()),
        world_name in "[a-z][a-z0-9]{2,12}",
        now in 1_500_000_000_u64..1_800_000_000,
    ) {
        prop_assume!(reg_seed != other_reg_seed);

        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "open listing").unwrap();
        let ann = make_announcement(
            world_seed,
            world_name,
            Visibility::Listed,
            1,
            now - 60,
            now + 3_600,
        );
        let world_id = ann.announcement.world_id;

        // First include advances sequence; identical re-include is idempotent.
        let seq1 = reg.include(ann.clone(), now).unwrap();
        prop_assert_eq!(seq1, 1);
        let seq1_repeat = reg.include(ann, now).unwrap();
        prop_assert_eq!(seq1_repeat, seq1);

        // Publish, wire round-trip, verify, and resume.
        let signed = reg.publish(now + 10).unwrap();
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_from(&reg.registry_key()).is_ok());
        let other_key = SigningKey::from_bytes(&other_reg_seed).verifying_key().to_bytes();
        prop_assert!(signed.verify_from(&other_key).is_err());

        let bytes = signed.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.list.entry(&world_id).is_some());
        prop_assert!(decoded.list.tombstone(&world_id).is_none());

        // Resume with wrong key fails; resume with owning key preserves state.
        prop_assert!(Registry::resume(SigningKey::from_bytes(&other_reg_seed), &decoded).is_err());
        let mut resumed = Registry::resume(SigningKey::from_bytes(&reg_seed), &decoded).unwrap();

        // retire_quietly removes entry without creating a tombstone or advancing seq.
        prop_assert!(resumed.retire_quietly(&world_id));
        prop_assert!(!resumed.retire_quietly(&world_id));
        let after_retire = resumed.publish(now + 20).unwrap();
        prop_assert_eq!(after_retire.list.seq, seq1);
        prop_assert!(after_retire.list.entry(&world_id).is_none());
        prop_assert!(after_retire.list.tombstone(&world_id).is_none());

        // Delisting creates a tombstone and advances sequence.
        let delist_seq = resumed.delist(world_id, "retired by audit", now + 30).unwrap();
        prop_assert_eq!(delist_seq, seq1 + 1);
        let after_delist = resumed.publish(now + 40).unwrap();
        prop_assert!(after_delist.list.tombstone(&world_id).is_some());
    }

    #[test]
    fn registry_import_partitions_source_entries_and_reports_source_tombstones(
        src_seed in prop::array::uniform32(any::<u8>()),
        dst_seed in prop::array::uniform32(any::<u8>()),
        w_accept in prop::array::uniform32(any::<u8>()),
        w_decline in prop::array::uniform32(any::<u8>()),
        w_delisted in prop::array::uniform32(any::<u8>()),
        w_tomb in prop::array::uniform32(any::<u8>()),
        now in 1_500_000_000_u64..1_800_000_000,
    ) {
        prop_assume!(src_seed != dst_seed);
        prop_assume!(w_accept != w_decline && w_accept != w_delisted && w_decline != w_delisted);

        let mut src = Registry::new(SigningKey::from_bytes(&src_seed), "source").unwrap();
        let a_ok = make_announcement(w_accept, "alpha".to_owned(), Visibility::Listed, 1, now - 60, now + 3_600);
        let a_no = make_announcement(w_decline, "beta".to_owned(), Visibility::Listed, 1, now - 60, now + 3_600);
        let a_del = make_announcement(w_delisted, "gamma".to_owned(), Visibility::Listed, 1, now - 60, now + 3_600);
        let id_ok = a_ok.announcement.world_id;
        let id_no = a_no.announcement.world_id;
        let id_del = a_del.announcement.world_id;

        src.include(a_ok, now).unwrap();
        src.include(a_no, now).unwrap();
        src.include(a_del, now).unwrap();
        src.delist(w_tomb, "upstream removal", now).unwrap();
        let published = src.publish(now + 5).unwrap();

        let mut dst = Registry::new(SigningKey::from_bytes(&dst_seed), "mirror").unwrap();
        dst.delist(id_del, "locally blocked", now).unwrap();

        let report = dst
            .import(&published, Some(&src.registry_key()), now + 10, |ann| {
                ann.announcement.world_id != id_no
            })
            .unwrap();

        prop_assert_eq!(report.included, vec![id_ok]);
        prop_assert_eq!(report.declined, vec![id_no]);
        prop_assert_eq!(report.delisted_here, vec![id_del]);
        prop_assert!(report.expired.is_empty());
        prop_assert!(report.kept_own.is_empty());
        prop_assert_eq!(report.source_tombstones, vec![w_tomb]);

        // Source tombstones are reported, never auto-applied to the mirror.
        let dst_published = dst.publish(now + 15).unwrap();
        prop_assert!(dst_published.list.tombstone(&w_tomb).is_none());
    }

    #[test]
    fn host_availability_and_envelope_received_variants_preserve_semantics(
        mode in 0_u8..4,
    ) {
        let avail: Availability<Option<EnvelopeReceived>> = match mode {
            0 => Availability::Available(Some(EnvelopeReceived::Applied)),
            1 => Availability::Available(Some(EnvelopeReceived::Duplicate)),
            2 => Availability::Available(None),
            _ => Availability::Busy,
        };
        let rendered = format!("{avail:?}");
        prop_assert!(!rendered.is_empty());

        match (mode, avail) {
            (0, Availability::Available(Some(ev))) => prop_assert_eq!(ev, EnvelopeReceived::Applied),
            (1, Availability::Available(Some(ev))) => prop_assert_eq!(ev, EnvelopeReceived::Duplicate),
            (2, Availability::Available(None)) | (3, Availability::Busy) => {}
            _ => prop_assert!(false, "unexpected host availability variant"),
        }
    }
}
