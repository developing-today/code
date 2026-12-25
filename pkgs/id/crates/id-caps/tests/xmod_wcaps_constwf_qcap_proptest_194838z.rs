//! Cross-module property-based tests for `world_caps`, `constitution_workflow`,
//! and `query_cap` (audit batch 2026-12-24T19:48:38Z).
//!
//! Covers capability ledger ceiling/wildcard/sensor isolation, location reading
//! validation and ceiling boundaries, appeal authority/window/escalation state
//! machines, pre-approval queue distinct-reviewer deduplication, and `QueryCap` /
//! `QueryPathCap` attenuation monotonicity and per-graph frontier isolation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::constitution::{Authority, Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::query_cap::{
    AttenuateError, PathAttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve,
    serve_path,
};
use id_caps::world_caps::{
    CapError, CapLedger, Decision, LocationReading, LocationSource, UNKNOWN_CAP_USAGE_KEY,
    catalog_names, default_ceiling_names, is_known, is_sensor_cap,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn arb_power() -> impl Strategy<Value = Power> {
    (0..Power::ALL.len()).prop_map(|idx| Power::ALL[idx])
}

fn arb_community_power() -> impl Strategy<Value = Power> {
    prop_oneof![
        Just(Power::ContentRules),
        Just(Power::ModeratorSets),
        Just(Power::Appeals),
        Just(Power::PreApproval),
        Just(Power::ModerationLibraries),
        Just(Power::QuotaPolicy),
        Just(Power::AmendCharter),
    ]
}

fn arb_location_source() -> impl Strategy<Value = LocationSource> {
    prop_oneof![
        Just(LocationSource::Gnss),
        Just(LocationSource::Network),
        Just(LocationSource::Ip),
        Just(LocationSource::CallerSupplied),
    ]
}

fn graph(id: u8) -> LogicalGraphId {
    LogicalGraphId::new([id; 32])
}

fn assertion(graph_id: u8, record_id: u8, val: u8) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [record_id; 32],
        )),
        index: 0,
        graph: graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![val]),
            Term::typed(2, vec![val.wrapping_add(1)]),
            Term::typed(3, vec![val.wrapping_add(2)]),
        ),
        source_record: None,
    }
}

fn query_for(graph_id: u8, var_name: &str) -> Query {
    let var = Variable::new(var_name).unwrap();
    Query {
        patterns: vec![TriplePattern {
            graph: Some(graph(graph_id)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cap_ledger_ceiling_sensor_and_wildcard_invariants(
        grant_on_use in any::<bool>(),
        actor_permits in any::<bool>(),
        use_wildcard in any::<bool>(),
        unknown_names in prop::collection::vec("bogus\\.[a-z]{1,8}", 1..=6),
    ) {
        let catalog: Vec<String> = catalog_names().into_iter().collect();
        let default_allowed = default_ceiling_names();
        let mut granted = BTreeSet::new();
        if use_wildcard {
            granted.insert("*".to_owned());
        }
        let mut ledger = CapLedger::new(granted, grant_on_use);

        // Unknown names always aggregate into the single UNKNOWN_CAP_USAGE_KEY bucket.
        for unk in &unknown_names {
            prop_assert!(!is_known(unk));
            prop_assert_eq!(ledger.decide_for(unk, actor_permits), Decision::Deny(CapError::unknown()));
            prop_assert!(!ledger.usage().contains_key(unk));
        }
        let unk_usage = ledger.usage().get(UNKNOWN_CAP_USAGE_KEY).copied().unwrap_or_default();
        prop_assert_eq!(unk_usage.denied, unknown_names.len() as u64);
        prop_assert_eq!(unk_usage.allowed, 0);

        // set_allowed drops unknown names cleanly.
        let mut mixed_allowed = default_allowed.clone();
        for unk in &unknown_names {
            mixed_allowed.insert(unk.clone());
        }
        ledger.set_allowed(mixed_allowed);
        prop_assert_eq!(ledger.allowed(), &default_allowed);

        // effective() and is_granted() agree for every catalog name, and '*' never grants sensors.
        let eff = ledger.effective();
        for name in &catalog {
            prop_assert_eq!(eff.contains(name), ledger.is_granted(name));
            if is_sensor_cap(name) {
                prop_assert!(!eff.contains(name));
            }
        }

        // Sensor caps never auto-grant via wildcard or grant_on_use.
        for name in &catalog {
            if is_sensor_cap(name) && ledger.allowed().contains(name) {
                let d = ledger.decide_for(name, true);
                prop_assert_eq!(d, Decision::Deny(CapError::consent_required()));
                prop_assert!(!ledger.granted().contains(name));
            }
        }
    }

    #[test]
    fn prop_location_reading_validation_wire_and_ceiling_boundaries(
        lat in -90.0f64..=90.0f64,
        lon in -180.0f64..=180.0f64,
        accuracy_m in 0.0f64..=50_000.0f64,
        ceiling_m in 0.0f64..=50_000.0f64,
        fix_age_ms in any::<u64>(),
        source in arb_location_source(),
    ) {
        prop_assert_eq!(LocationSource::parse(source.as_str()), Some(source));
        let reading = LocationReading {
            lat,
            lon,
            accuracy_m,
            fix_age_ms,
            source,
        };
        prop_assert!(reading.validate().is_ok());

        let wire = reading.to_json();
        prop_assert_eq!(wire["source"].as_str(), Some(source.as_str()));
        prop_assert_eq!(wire["fix_age_ms"].as_u64(), Some(fix_age_ms));

        let ceil_res = reading.refuse_beyond_ceiling(ceiling_m);
        if accuracy_m > ceiling_m {
            prop_assert_eq!(ceil_res, Err(CapError::precision_ceiling()));
        } else {
            prop_assert!(ceil_res.is_ok());
        }
    }

    #[test]
    fn prop_constitution_workflow_appeal_escalation_and_authority_split(
        power in arb_power(),
        decided_at_ms in any::<u64>(),
        offset_ms in 0u64..=1_000_000u64,
        appeal_levels in 1u8..=5u8,
        appeal_window_ms in 0u64..=500_000u64,
        reverse_at_level in prop::option::of(1u8..=5u8),
    ) {
        let mut charter = Charter::default();
        charter.appeal_levels = appeal_levels;
        charter.appeal_window_ms = appeal_window_ms;
        prop_assert!(charter.validate().is_ok());

        let decision = AppealedDecision {
            power,
            decided_at_ms,
        };
        let filed_at = decided_at_ms.saturating_add(offset_ms);
        let filed = Appeal::file(&charter, decision, filed_at);

        match power.authority() {
            Authority::HostOperator => {
                prop_assert_eq!(filed, Err(AppealError::HostDecision));
            }
            Authority::WorldAdmin => {
                prop_assert_eq!(filed, Err(AppealError::AdminDecision));
            }
            Authority::Invariant => {
                prop_assert_eq!(filed, Err(AppealError::InvariantDecision));
            }
            Authority::Community => {
                let deadline = decided_at_ms.saturating_add(appeal_window_ms);
                if filed_at > deadline {
                    prop_assert_eq!(filed, Err(AppealError::OutsideWindow));
                } else {
                    let mut appeal = filed.unwrap();
                    prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
                    prop_assert_eq!(appeal.decision(), decision);
                    prop_assert_eq!(appeal.filed_at_ms(), filed_at);

                    for lvl in 1..=appeal_levels {
                        let should_reverse = reverse_at_level == Some(lvl);
                        let st = appeal.decide(&charter, should_reverse).unwrap();
                        if should_reverse {
                            prop_assert_eq!(st, AppealStatus::Reversed);
                            prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
                            break;
                        } else if lvl == appeal_levels {
                            prop_assert_eq!(st, AppealStatus::Upheld);
                            prop_assert_eq!(appeal.decide(&charter, true), Err(AppealError::AlreadyClosed));
                        } else {
                            prop_assert_eq!(st, AppealStatus::Open { level: lvl + 1 });
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_pre_approval_queue_distinct_reviewers_and_bypass_honesty(
        pre_approval in any::<bool>(),
        reviewers_needed in 1u8..=8u8,
        submission_id in any::<u64>(),
        reviewer_names in prop::collection::vec("[a-z]{1,8}", 1..=12),
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = pre_approval;
        charter.pre_approval_reviewers = reviewers_needed;
        prop_assert!(charter.validate().is_ok());

        let mut queue = PreApprovalQueue::new();
        let initial = queue.submit(&charter, submission_id).unwrap();
        // Duplicate submission is always rejected.
        prop_assert_eq!(
            queue.submit(&charter, submission_id),
            Err(QueueError::DuplicateSubmission)
        );

        if !pre_approval {
            prop_assert_eq!(initial, QueueState::PublishedDirectly);
            prop_assert!(queue.is_published(submission_id));
            prop_assert_eq!(
                queue.approve(&charter, submission_id, "rev1"),
                Err(QueueError::NotQueued)
            );
            prop_assert_eq!(queue.reject(submission_id, "rev1"), Err(QueueError::NotQueued));
        } else {
            prop_assert_eq!(
                initial,
                QueueState::Queued {
                    approvals: 0,
                    required: reviewers_needed,
                }
            );
            prop_assert!(!queue.is_published(submission_id));
            // Empty reviewer name is refused before mutating state.
            prop_assert_eq!(
                queue.approve(&charter, submission_id, ""),
                Err(QueueError::EmptyReviewer)
            );
            let mut distinct = BTreeSet::new();
            for name in &reviewer_names {
                if queue.is_published(submission_id) {
                    prop_assert_eq!(
                        queue.approve(&charter, submission_id, name),
                        Err(QueueError::NotQueued)
                    );
                    continue;
                }
                distinct.insert(name.clone());
                let st = queue.approve(&charter, submission_id, name).unwrap();
                if distinct.len() >= usize::from(reviewers_needed) {
                    prop_assert_eq!(st, QueueState::Published);
                    prop_assert!(queue.is_published(submission_id));
                } else {
                    prop_assert_eq!(
                        st,
                        QueueState::Queued {
                            approvals: distinct.len() as u8,
                            required: reviewers_needed,
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn prop_query_cap_and_path_cap_attenuation_and_non_interference(
        g1 in 1u8..=120u8,
        g2_delta in 1u8..=100u8,
        expires_at in 1u64..=10_000_000u64,
        narrow_expiry in 0u64..=10_000_000u64,
        now in 0u64..=10_000_000u64,
        power in arb_community_power(),
    ) {
        let g2 = g1.wrapping_add(g2_delta).max(1);
        prop_assume!(g1 != g2);

        let snap1 = Snapshot::new(vec![assertion(g1, 1, 7)]);
        let q1 = query_for(g1, "x");
        let q2 = query_for(g1, "y");

        let cap = QueryCap::issue_for_snapshot(graph(g1), &q1, &snap1, expires_at);
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        // Attenuation rejects later expiries, preserves graph/digest/frontier otherwise.
        match cap.attenuate(narrow_expiry) {
            Ok(att) => {
                prop_assert!(narrow_expiry <= expires_at);
                prop_assert_eq!(att.graph, cap.graph);
                prop_assert_eq!(att.query_digest, cap.query_digest);
                prop_assert_eq!(att.frontier_pin, cap.frontier_pin);
                prop_assert_eq!(att.expires_at, narrow_expiry);
            }
            Err(AttenuateError::LaterExpiry { cap_expires_at, requested }) => {
                prop_assert!(narrow_expiry > expires_at);
                prop_assert_eq!(cap_expires_at, expires_at);
                prop_assert_eq!(requested, narrow_expiry);
            }
        }

        // Empty path set is refused at issuance.
        prop_assert_eq!(
            QueryPathCap::issue_for_snapshot(graph(g1), &[], &snap1, expires_at),
            Err(PathIssueError::EmptyPathSet)
        );

        // Path cap attenuation refuses empty keep-set and foreign digests.
        let pcap = QueryPathCap::issue_for_snapshot(graph(g1), &[q1.clone(), q2.clone()], &snap1, expires_at).unwrap();
        prop_assert!(pcap.names(&q1));
        prop_assert!(pcap.names(&q2));
        prop_assert_eq!(pcap.attenuate(&[], expires_at), Err(PathAttenuateError::EmptySubset));
        let foreign_digest = [0xFFu8; 32];
        if !pcap.query_digests.contains(&foreign_digest) {
            prop_assert_eq!(
                pcap.attenuate(&[foreign_digest], expires_at),
                Err(PathAttenuateError::NotInSet { digest: foreign_digest })
            );
        }

        // Per-graph frontier pin: adding an assertion to unrelated graph g2 does not invalidate g1's cap.
        let snap2 = Snapshot::new(vec![assertion(g1, 1, 7), assertion(g2, 2, 9)]);
        let served = serve(&cap, &snap2, &q1, Profile::default(), now);
        let served_p = serve_path(&pcap, &snap2, &q1, Profile::default(), now);
        if now >= expires_at {
            prop_assert!(matches!(served, Err(ServeError::Expired { .. })), "expected Err(ServeError::Expired)");
            prop_assert!(matches!(served_p, Err(ServeError::Expired { .. })), "expected Err(ServeError::Expired)");
        } else {
            prop_assert!(served.is_ok());
            prop_assert!(served_p.is_ok());
        }
        // Keep community power exercise coherent with authority split.
        prop_assert_eq!(power.authority(), Authority::Community);
    }
}
