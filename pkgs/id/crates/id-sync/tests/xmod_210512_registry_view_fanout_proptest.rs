#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `id_sync::registry`,
//! `id_sync::registry_view`, and `id_sync::fanout_answer` (run 20261223-210512).
//!
//! Covers:
//! - End-to-end signed `Registry` publication, CBOR round-trip, `registry_view::query`
//!   projection, and `FanoutCollector<RowView>` completeness and hop ordering.
//! - `Registry::delist` tombstones vs. `retire_quietly`, plus lookalike detection
//!   and `normalized_name` idempotence in `registry_view`.
//! - `FanoutCollector` deadline timeout enforcement, policy-exclusion preservation
//!   of `Completeness::Complete`, and `finish_at_limit()` truncation semantics.
//! - `registry_view::detail` error classification (`NotHex`, `NotFound`) paired with
//!   `FanoutCollector` error guards (`DuplicatePeer`, `UnknownPeer`, `AlreadyRecorded`,
//!   `StatusNeedsResponse`).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::registry::{MAX_REASON_CHARS, Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, RowView, detail, normalized_name, query,
};
use proptest::prelude::*;

fn make_signed_announcement(
    seed: [u8; 32],
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    seq: u64,
    now: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Program {
            content_hash: [0x5A; 32],
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at: now.saturating_sub(30),
        expires_at: now.saturating_add(3_600),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registry_publish_to_registry_view_query_and_fanout_completeness(
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        world_a_seed in any::<[u8; 32]>(),
        world_b_seed in any::<[u8; 32]>(),
        now in 10_000_u64..100_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        prop_assume!(world_a_seed != world_b_seed);

        let key_a = SigningKey::from_bytes(&reg_a_seed);
        let key_b = SigningKey::from_bytes(&reg_b_seed);
        let pub_a = key_a.verifying_key().to_bytes();
        let pub_b = key_b.verifying_key().to_bytes();

        let mut reg_a = Registry::new(key_a, "registry alpha policy").unwrap();
        let mut reg_b = Registry::new(key_b, "registry beta policy").unwrap();

        let ann_a = make_signed_announcement(
            world_a_seed,
            "Alpha World",
            "alpha description",
            vec!["coop".to_owned()],
            Occupancy::HasRoom,
            1,
            now,
        );
        let ann_b = make_signed_announcement(
            world_b_seed,
            "Beta World",
            "beta description",
            vec!["coop".to_owned()],
            Occupancy::NearFull,
            1,
            now,
        );
        reg_a.include(ann_a, now).unwrap();
        reg_b.include(ann_b, now).unwrap();

        let signed_a = reg_a.publish(now).unwrap();
        let signed_b = reg_b.publish(now).unwrap();

        // CBOR round-trip and key-bound verification.
        let bytes_a = signed_a.to_bytes().unwrap();
        let decoded_a = SignedRegistryList::from_bytes(&bytes_a).unwrap();
        prop_assert!(decoded_a.verify_from(&pub_a).is_ok());
        prop_assert!(decoded_a.verify_from(&pub_b).is_err());

        let view_a = query(&[decoded_a], &RegistryFilter::default(), now);
        let view_b = query(&[signed_b], &RegistryFilter::default(), now);
        prop_assert_eq!(view_a.rows.len(), 1);
        prop_assert_eq!(view_b.rows.len(), 1);

        let mut collector: FanoutCollector<RowView> =
            FanoutCollector::new("local-node".to_owned(), view_a.rows.clone(), 100, 500);
        collector
            .plan("remote-b", vec!["local-node".to_owned(), "remote-b".to_owned()])
            .unwrap();
        collector
            .record_answer(
                "remote-b",
                view_b.rows.clone(),
                "sig-remote-b".to_owned(),
                None,
                250,
            )
            .unwrap();

        let answer = collector.finish();
        prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.results.len(), 2);
        prop_assert_eq!(&answer.results[0], &view_a.rows[0]);
        prop_assert_eq!(&answer.results[1], &view_b.rows[0]);
        prop_assert_eq!(answer.provenance.len(), 2);
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
        prop_assert_eq!(answer.provenance[1].hop_index, 1);
        prop_assert_eq!(answer.provenance[1].status, HopStatus::Answered);
    }

    #[test]
    fn registry_delist_vs_retire_and_lookalike_detection_in_view(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        w3_seed in any::<[u8; 32]>(),
        base_name in "[A-Za-z]{3,10}",
        reason_len in 1_usize..=(MAX_REASON_CHARS + 16),
        now in 10_000_u64..100_000,
    ) {
        prop_assume!(w1_seed != w2_seed && w1_seed != w3_seed && w2_seed != w3_seed);

        let key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(key, "lookalike audit policy").unwrap();

        let ann1 = make_signed_announcement(
            w1_seed,
            &format!("  {}  ", base_name.to_ascii_lowercase()),
            "first world",
            vec!["shared".to_owned()],
            Occupancy::HasRoom,
            1,
            now,
        );
        let ann2 = make_signed_announcement(
            w2_seed,
            &base_name.to_ascii_uppercase(),
            "second world",
            vec!["shared".to_owned()],
            Occupancy::HasRoom,
            1,
            now,
        );
        let ann3 = make_signed_announcement(
            w3_seed,
            "Distinct World",
            "third world",
            vec!["other".to_owned()],
            Occupancy::Full,
            1,
            now,
        );
        let w3_id = ann3.announcement.world_id;

        reg.include(ann1, now).unwrap();
        reg.include(ann2, now).unwrap();
        reg.include(ann3, now).unwrap();

        let reason = "r".repeat(reason_len);
        let delist_res = reg.delist(w3_id, &reason, now.saturating_add(1));
        if reason_len <= MAX_REASON_CHARS {
            prop_assert!(delist_res.is_ok());
        } else {
            prop_assert!(delist_res.is_err());
            prop_assert!(reg.retire_quietly(&w3_id));
        }

        let published = reg.publish(now.saturating_add(2)).unwrap();
        if reason_len <= MAX_REASON_CHARS {
            prop_assert!(published.list.tombstone(&w3_id).is_some());
        } else {
            prop_assert!(published.list.tombstone(&w3_id).is_none());
        }
        prop_assert!(published.list.entry(&w3_id).is_none());

        let view = query(&[published], &RegistryFilter::default(), now.saturating_add(2));
        prop_assert_eq!(view.rows.len(), 2);
        // Both remaining worlds share the same normalized name and must list each other as lookalikes.
        prop_assert_eq!(
            normalized_name(&view.rows[0].name),
            normalized_name(&view.rows[1].name)
        );
        prop_assert_eq!(view.rows[0].lookalikes.len(), 1);
        prop_assert_eq!(view.rows[1].lookalikes.len(), 1);
        prop_assert_eq!(&view.rows[0].lookalikes[0], &view.rows[1].world_id);
        prop_assert_eq!(&view.rows[1].lookalikes[0], &view.rows[0].world_id);
    }

    #[test]
    fn fanout_collector_deadline_timeout_policy_exclusion_and_stop_at_limit(
        deadline in 200_u64..2_000,
        late_offset in 0_u64..500,
        use_ineligible in any::<bool>(),
    ) {
        // 1. Late answer (>= deadline) becomes Timeout -> Partial.
        let mut c_late: FanoutCollector<u32> =
            FanoutCollector::new("origin".to_owned(), vec![1], 50, deadline);
        c_late
            .plan("p-late", vec!["origin".to_owned(), "p-late".to_owned()])
            .unwrap();
        c_late
            .record_answer(
                "p-late",
                vec![99],
                "late-sig".to_owned(),
                None,
                deadline.saturating_add(late_offset),
            )
            .unwrap();
        let ans_late = c_late.finish();
        prop_assert_eq!(ans_late.completeness, Some(Completeness::Partial));
        prop_assert_eq!(ans_late.results, vec![1]);
        prop_assert_eq!(ans_late.unanswered_peers, vec!["p-late".to_owned()]);
        prop_assert_eq!(ans_late.provenance[1].status, HopStatus::Timeout);
        prop_assert_eq!(&ans_late.provenance[1].responder_signature, None);

        // 2. Policy exclusion preserves Completeness::Complete.
        let policy_status = if use_ineligible {
            HopStatus::Ineligible
        } else {
            HopStatus::NotPermitted
        };
        prop_assert!(policy_status.is_policy_exclusion());
        prop_assert!(!policy_status.leaves_partial());

        let mut c_pol: FanoutCollector<u32> =
            FanoutCollector::new("origin".to_owned(), vec![1], 50, deadline);
        c_pol
            .plan("p-pol", vec!["origin".to_owned(), "p-pol".to_owned()])
            .unwrap();
        c_pol.record_status("p-pol", policy_status, 100).unwrap();
        let ans_pol = c_pol.finish();
        prop_assert_eq!(ans_pol.completeness, Some(Completeness::Complete));
        prop_assert!(ans_pol.unanswered_peers.is_empty());

        // 3. finish_at_limit drops unasked planned remotes without marking Partial.
        let mut c_lim: FanoutCollector<u32> =
            FanoutCollector::new("origin".to_owned(), vec![1], 50, deadline);
        c_lim
            .plan("p-asked", vec!["origin".to_owned(), "p-asked".to_owned()])
            .unwrap();
        c_lim
            .plan("p-unasked", vec!["origin".to_owned(), "p-unasked".to_owned()])
            .unwrap();
        c_lim
            .record_answer("p-asked", vec![2], "sig-asked".to_owned(), None, 100)
            .unwrap();
        let ans_lim = c_lim.finish_at_limit();
        prop_assert_eq!(ans_lim.completeness, Some(Completeness::Complete));
        prop_assert!(ans_lim.unanswered_peers.is_empty());
        prop_assert_eq!(ans_lim.results, vec![1, 2]);
        prop_assert_eq!(ans_lim.provenance.len(), 2);
    }

    #[test]
    fn registry_view_detail_lookup_and_fanout_error_guards(
        bad_hex in "[g-zG-Z!@#]{2,12}",
        hex_prefix in "[0-9a-f]{4,12}",
    ) {
        prop_assert_eq!(
            detail(&[], &bad_hex, 1_000),
            Err(DetailError::NotHex(bad_hex.clone()))
        );
        prop_assert_eq!(
            detail(&[], &hex_prefix, 1_000),
            Err(DetailError::NotFound(hex_prefix.clone()))
        );

        let mut collector: FanoutCollector<u8> =
            FanoutCollector::new("local".to_owned(), Vec::new(), 10, 500);
        collector
            .plan("peer-1", vec!["local".to_owned(), "peer-1".to_owned()])
            .unwrap();
        prop_assert_eq!(
            collector.plan("peer-1", vec!["local".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-1".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Unavailable, 20),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Empty, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );
        collector
            .record_status("peer-1", HopStatus::Refused, 20)
            .unwrap();
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Timeout, 25),
            Err(FanoutError::AlreadyRecorded("peer-1".to_owned()))
        );
    }
}
