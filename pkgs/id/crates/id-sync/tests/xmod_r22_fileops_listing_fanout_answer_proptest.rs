#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based contract tests for `fileops`, `listing`, and `fanout_answer`
//! (Run 22, `id-sync`).
//!
//! Refs #1612, Refs #4406, Refs #4574, Refs #6287, Refs #9111, Refs #10249,
//! Refs #10279, Refs #11414, Refs #18855.

use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::fileops::{FileOps, archive_tag_timestamp, is_blob_missing_message};
use id_sync::listing::ListingRefusal;
use proptest::prelude::*;

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `FileOps::validate_name` accepts clean relative names without reserved prefixes/NULs
    /// and rejects empty names or NUL-containing names; `archive_tag_timestamp` parses
    /// `.archive.<ts>` suffixes deterministically.
    #[test]
    fn fileops_validate_name_and_archive_timestamp_invariants(
        stem in "[a-zA-Z0-9_-]{1,24}",
        ts in any::<u64>(),
        bad_prefix in "[a-zA-Z0-9_-]{0,8}",
        bad_suffix in "[a-zA-Z0-9_-]{0,8}",
    ) {
        prop_assert!(FileOps::validate_name(&stem).is_ok());
        prop_assert!(FileOps::validate_name("").is_err());

        let with_nul = format!("{bad_prefix}\0{bad_suffix}");
        prop_assert!(FileOps::validate_name(&with_nul).is_err());

        let archived = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&archived), Some(ts));
        prop_assert_eq!(archive_tag_timestamp(&stem), None);
        prop_assert!(!is_blob_missing_message(&stem));
    }

    /// `HopStatus` partitions every variant cleanly into exactly one of: answer,
    /// policy exclusion, or leaves-partial; serde JSON round-trips losslessly.
    #[test]
    fn hop_status_partition_and_json_roundtrip(status in arb_hop_status()) {
        let a = status.is_answer();
        let p = status.is_policy_exclusion();
        let l = status.leaves_partial();
        prop_assert_eq!(u8::from(a) + u8::from(p) + u8::from(l), 1);

        let encoded = serde_json::to_string(&status).expect("serialize HopStatus");
        let decoded: HopStatus = serde_json::from_str(&encoded).expect("deserialize HopStatus");
        prop_assert_eq!(decoded, status);
    }

    /// `FanoutCollector` enforces duplicate-peer and unknown-peer errors, preserves hop order,
    /// and derives `Completeness::Complete` iff no planned peer leaves the answer partial.
    #[test]
    fn fanout_collector_completeness_and_error_contracts(
        local_items in prop::collection::vec(any::<u32>(), 0..=4),
        statuses in prop::collection::vec(arb_hop_status(), 1..=8),
        local_at in 1u64..1_000_000u64,
        deadline_delta in 1u64..10_000u64,
    ) {
        let deadline = local_at.saturating_add(deadline_delta);
        let mut collector = FanoutCollector::new(
            "local-peer".to_owned(),
            local_items.clone(),
            local_at,
            deadline,
        );

        let peer_names: Vec<String> = (0..statuses.len()).map(|i| format!("peer-{i}")).collect();
        for peer in &peer_names {
            prop_assert_eq!(collector.plan(peer, vec!["local-peer".to_owned(), peer.clone()]), Ok(()));
        }

        // Planning an already-planned peer returns DuplicatePeer.
        prop_assert_eq!(
            collector.plan(&peer_names[0], vec!["local-peer".to_owned()]),
            Err(FanoutError::DuplicatePeer(peer_names[0].clone()))
        );

        // Recording for an unplanned peer returns UnknownPeer.
        prop_assert_eq!(
            collector.record_status("unplanned-peer", HopStatus::Timeout, local_at),
            Err(FanoutError::UnknownPeer("unplanned-peer".to_owned()))
        );

        let mut any_partial = false;
        for (idx, (peer, status)) in peer_names.iter().zip(statuses.iter().copied()).enumerate() {
            if status.leaves_partial() {
                any_partial = true;
            }
            if status == HopStatus::Answered {
                let item = u32::try_from(idx).unwrap_or(0);
                prop_assert_eq!(
                    collector.record_answer(peer, vec![item], "sig".to_owned(), None, local_at + 1),
                    Ok(())
                );
            } else if status == HopStatus::Empty {
                // HopStatus::Empty is answer-class (is_answer): production
                // record_status rejects it with StatusNeedsResponse
                // (fanout_answer.rs:278); an Empty status is recorded as an
                // answer with zero items instead.
                prop_assert_eq!(
                    collector.record_status(peer, status, local_at + 1),
                    Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
                );
                prop_assert_eq!(
                    collector.record_answer(peer, Vec::new(), "sig".to_owned(), None, local_at + 1),
                    Ok(())
                );
            } else {
                prop_assert_eq!(collector.record_status(peer, status, local_at + 1), Ok(()));
            }
            // Recording a second time for the same peer returns AlreadyRecorded.
            prop_assert_eq!(
                collector.record_status(peer, HopStatus::Timeout, local_at + 2),
                Err(FanoutError::AlreadyRecorded(peer.clone()))
            );
        }

        let answer = collector.finish();
        let expected_completeness = if any_partial {
            Completeness::Partial
        } else {
            Completeness::Complete
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));
        prop_assert_eq!(answer.provenance.len(), 1 + statuses.len());
        prop_assert_eq!(answer.unanswered_peers.is_empty(), !any_partial);

        // Confirm `ListingRefusal::code` returns stable non-empty codes.
        let refusal = ListingRefusal::UnlistedInRegistry;
        prop_assert!(!refusal.code().is_empty());
    }
}
