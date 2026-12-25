//! Property-based tests for `id_sync::fanout_answer` and `id_sync::announcement_relay`.
//!
//! Covers `HopStatus` partition laws, `FanoutCollector` deadline cutoffs,
//! policy-exclusion vs partial completeness, `finish` vs `finish_at_limit`,
//! v1 local-only JSON omission, `RelaySinks` URL normalization/validation,
//! and `PublishReport` aggregation semantics.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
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

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn arb_sink_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..600u16, "[a-z0-9 ]{0,16}")
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z0-9 ]{0,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

proptest! {
    #[test]
    fn hop_status_forms_exact_three_way_partition_and_serde_roundtrips(status in arb_hop_status()) {
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1);

        let json = serde_json::to_string(&status).unwrap();
        let rt: HopStatus = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(rt, status);
    }

    #[test]
    fn local_only_fanout_omits_v2_fields_in_json(
        local_peer in "[a-z0-9]{1,16}",
        local_results in prop::collection::vec(any::<u32>(), 0..8),
        local_at in any::<u64>(),
        deadline in any::<u64>()
    ) {
        let collector = FanoutCollector::new(local_peer, local_results.clone(), local_at, deadline);
        prop_assert_eq!(collector.deadline(), deadline);
        prop_assert_eq!(collector.planned_count(), 0);
        prop_assert_eq!(collector.recorded_count(), 0);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert!(answer.is_local_only());
        prop_assert!(!answer.is_complete());
        prop_assert!(!answer.is_partial());
        prop_assert_eq!(answer.unanswered_count(), 0);
        prop_assert_eq!(&answer.results, &local_results);

        let json = serde_json::to_string(&answer).unwrap();
        prop_assert!(!json.contains("completeness"));
        prop_assert!(!json.contains("provenance"));
        prop_assert!(!json.contains("unanswered_peers"));

        let rt: FanoutAnswer<u32> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&rt, &answer);
    }

    #[test]
    fn deadline_cutoff_and_error_guards_hold(
        deadline in 1u64..10_000u64,
        at in 0u64..20_000u64,
        remote_results in prop::collection::vec(any::<u32>(), 0..6),
        sig in "[a-f0-9]{8,16}"
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), vec![1u32], 0, deadline);
        collector.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()]).unwrap();
        prop_assert_eq!(
            collector.plan("peer-a", vec![]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Timeout, 0),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Answered, 0),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Empty, 0),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        collector
            .record_answer("peer-a", remote_results.clone(), sig.clone(), None, at)
            .unwrap();
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Unavailable, at),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );
        prop_assert_eq!(collector.planned_count(), 1);
        prop_assert_eq!(collector.recorded_count(), 1);
        prop_assert_eq!(collector.pending_count(), 0);

        let answer = collector.finish();
        prop_assert_eq!(answer.provenance.len(), 2);
        let remote_entry = &answer.provenance[1];
        if at >= deadline {
            prop_assert!(answer.is_partial());
            prop_assert_eq!(remote_entry.status, HopStatus::Timeout);
            prop_assert_eq!(remote_entry.generated_at, deadline);
            prop_assert!(remote_entry.responder_signature.is_none());
            prop_assert_eq!(&answer.results, &vec![1u32]);
            prop_assert_eq!(&answer.unanswered_peers, &vec!["peer-a".to_owned()]);
        } else {
            prop_assert!(answer.is_complete());
            prop_assert_eq!(remote_entry.responder_signature.as_deref(), Some(sig.as_str()));
            prop_assert_eq!(remote_entry.generated_at, at);
            let expected_status = if remote_results.is_empty() {
                HopStatus::Empty
            } else {
                HopStatus::Answered
            };
            prop_assert_eq!(remote_entry.status, expected_status);
            prop_assert_eq!(answer.results.len(), 1 + remote_results.len());
            prop_assert!(answer.unanswered_peers.is_empty());
        }

        let rt: FanoutAnswer<u32> =
            serde_json::from_str(&serde_json::to_string(&answer).unwrap()).unwrap();
        prop_assert_eq!(&rt, &answer);
    }

    #[test]
    fn finish_vs_finish_at_limit_and_policy_exclusions(
        status in arb_non_answer_status(),
        use_limit in any::<bool>()
    ) {
        let mut collector = FanoutCollector::<u32>::new("local".to_owned(), Vec::new(), 10, 100);
        collector.plan("peer-1", vec!["peer-1".to_owned()]).unwrap();
        collector.plan("peer-2", vec!["peer-2".to_owned()]).unwrap();
        collector.record_status("peer-1", status, 50).unwrap();

        let answer = if use_limit {
            collector.finish_at_limit()
        } else {
            collector.finish()
        };

        if use_limit {
            prop_assert_eq!(answer.provenance.len(), 2);
            if status.is_policy_exclusion() {
                prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
                prop_assert!(answer.unanswered_peers.is_empty());
            } else {
                prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
                prop_assert_eq!(answer.unanswered_peers, vec!["peer-1".to_owned()]);
            }
        } else {
            prop_assert_eq!(answer.provenance.len(), 3);
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert!(answer.unanswered_peers.contains(&"peer-2".to_owned()));
            prop_assert_eq!(answer.provenance[2].status, HopStatus::Timeout);
        }
    }

    #[test]
    fn relay_sinks_accepts_clean_http_urls_and_strips_trailing_slashes(
        scheme in prop_oneof![Just("https://"), Just("http://")],
        host in "[a-z0-9]{1,12}\\.[a-z]{2,5}",
        path in prop_oneof![Just(""), Just("/pkarr"), Just("/v1/relay")],
        slashes in 0usize..4
    ) {
        let canonical = format!("{scheme}{host}{path}");
        let raw = format!("{canonical}{}", "/".repeat(slashes));
        let sinks = RelaySinks::new([raw.clone()]).expect("valid relay URL");
        prop_assert_eq!(sinks.bases(), &[canonical]);

        // Duplicate after normalization must be rejected.
        { let __prop_ok = (RelaySinks::new([raw.clone(), format!("{raw}/")]).is_err()); prop_assert!(__prop_ok); };
    }

    #[test]
    fn relay_sinks_rejects_bad_schemes_queries_fragments_and_spaces(
        host in "[a-z0-9]{1,10}\\.[a-z]{2,4}",
        bad_suffix in prop_oneof![Just("?a=1"), Just("#frag"), Just(" extra"), Just("\tpath")]
    ) {
        { let __prop_ok = (RelaySinks::new([format!("ftp://{host}")]).is_err()); prop_assert!(__prop_ok); };
        { let __prop_ok = (RelaySinks::new([format!("https://{host}{bad_suffix}")]).is_err()); prop_assert!(__prop_ok); };
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["https:///no-host"]).is_err());
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_outcomes(
        outcomes in prop::collection::vec(("[a-z]{1,8}", arb_sink_outcome()), 0..10)
    ) {
        let expect_succeeded = outcomes.iter().any(|(_, o)| *o == SinkOutcome::Accepted);
        let expect_contested = outcomes.iter().any(|(_, o)| *o == SinkOutcome::Stale);
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expect_succeeded);
        prop_assert_eq!(report.contested(), expect_contested);
    }
}
