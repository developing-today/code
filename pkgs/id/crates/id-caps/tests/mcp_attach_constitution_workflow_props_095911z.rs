//! Property-based tests for `mcp_attach` and `constitution_workflow` invariants.
//!
//! Covers:
//! - `RemovabilityPolicy` defaults and per-origin overrides
//! - `McpAttachRegistry` staging, deduplication, `begin_tick` publication & `list_changed` edge detection, and `detach` refusal rules
//! - `Appeal::file` window bounds and authority separation (only `Authority::Community` appealable)
//! - `Appeal::decide` level escalation, terminal reversal, and post-closure `AlreadyClosed` rejection
//! - `PreApprovalQueue` bypass when `pre_approval == false`, distinct-reviewer counting, idempotent duplicate approvals, and terminal rejection
//! - Cross-module invariant: publishing an MCP attachment only once its `PreApprovalQueue` submission is published

use std::collections::{BTreeMap, BTreeSet};

use id_caps::constitution::{Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use proptest::prelude::*;

#[derive(Debug)]
struct MapResolver {
    entries: BTreeMap<String, McpResolution>,
}

impl McpPublicationResolver for MapResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        self.entries
            .get(target)
            .cloned()
            .unwrap_or(McpResolution::NotMcp)
    }
}

fn arb_origin() -> impl Strategy<Value = AttachOrigin> {
    prop_oneof![
        Just(AttachOrigin::Config),
        Just(AttachOrigin::Flag),
        Just(AttachOrigin::AdminRuntime),
        Just(AttachOrigin::FleetBoot),
    ]
}

fn arb_non_community_power() -> impl Strategy<Value = Power> {
    prop_oneof![
        Just(Power::RunWorld),
        Just(Power::ServingPolicy),
        Just(Power::RevokeParticipant),
        Just(Power::Attribution),
        Just(Power::RewriteLog),
    ]
}

proptest! {
    #[test]
    fn mcp_attach_registry_staging_tick_commit_and_removability_policy(
        origin in arb_origin(),
        removable in any::<bool>(),
        targets in prop::collection::vec("[a-z]{3,10}", 1..8),
    ) {
        let policy = RemovabilityPolicy::default().with(origin, removable);
        prop_assert_eq!(policy.removable(origin), removable);

        let mut map = BTreeMap::new();
        for t in &targets {
            map.insert(t.clone(), McpResolution::Mcp { endpoint: format!("mcp://{t}") });
        }
        let resolver = MapResolver { entries: map };
        let mut reg = McpAttachRegistry::new(policy);

        let report = reg.attach(&targets, origin, &resolver);
        let unique: BTreeSet<String> = targets.iter().cloned().collect();
        prop_assert_eq!(report.staged.len(), unique.len());
        prop_assert!(report.invalid.is_empty());
        prop_assert!(reg.has_staged());

        // First tick commits staged attachments and sets list_changed = true.
        let snap1 = reg.begin_tick();
        prop_assert!(snap1.list_changed);
        prop_assert_eq!(snap1.entries.len(), unique.len());
        prop_assert!(!reg.has_staged());

        // Second tick with no changes has list_changed = false.
        let snap2 = reg.begin_tick();
        prop_assert!(!snap2.list_changed);
        prop_assert_eq!(snap2.entries, snap1.entries);

        // Detach behavior obeys policy.removable(origin).
        if let Some(first) = unique.iter().next() {
            let res = reg.detach(first);
            if removable {
                prop_assert!(res.is_ok());
                let snap3 = reg.begin_tick();
                prop_assert!(snap3.list_changed);
                prop_assert!(snap3.get(first).is_none());
            } else {
                prop_assert!(matches!(res, Err(McpDetachRefusal::NonRemovable { .. })));
            }
        }
    }

    #[test]
    fn appeal_window_and_authority_boundaries(
        decided_at_ms in 0u64..10_000_000u64,
        offset_ms in 0u64..20_000_000u64,
        before in any::<bool>(),
        non_comm in arb_non_community_power(),
    ) {
        let charter = Charter::default();

        // Non-community powers are never appealable.
        let blocked = AppealedDecision {
            power: non_comm,
            decided_at_ms,
        };
        prop_assert!(Appeal::file(&charter, blocked, decided_at_ms).is_err());

        // Community decision is appealable iff now_ms in [decided_at_ms, decided_at_ms + appeal_window_ms].
        let comm = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms,
        };
        let now_ms = if before && decided_at_ms > 0 {
            decided_at_ms - 1
        } else {
            decided_at_ms.saturating_add(offset_ms)
        };
        let deadline = decided_at_ms.saturating_add(charter.appeal_window_ms);
        let res = Appeal::file(&charter, comm, now_ms);
        if now_ms < decided_at_ms || now_ms > deadline {
            prop_assert_eq!(res, Err(AppealError::OutsideWindow));
        } else {
            let appeal = match res {
                Ok(a) => a,
                Err(e) => return Err(TestCaseError::fail(format!("unexpected error: {e}"))),
            };
            prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
            prop_assert_eq!(appeal.filed_at_ms(), now_ms);
            prop_assert_eq!(appeal.decision(), comm);
        }
    }

    #[test]
    fn appeal_decide_escalates_exact_levels_and_closes_terminally(
        levels in 1u8..5u8,
        reverse_at in prop::option::of(1u8..5u8),
    ) {
        let mut charter = Charter::default();
        charter.appeal_levels = levels;
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: 1_000,
        };
        let mut appeal = match Appeal::file(&charter, decision, 1_000) {
            Ok(a) => a,
            Err(e) => return Err(TestCaseError::fail(format!("file failed: {e}"))),
        };

        for cur in 1..=levels {
            let do_rev = reverse_at == Some(cur);
            let st = match appeal.decide(&charter, do_rev) {
                Ok(s) => s,
                Err(e) => return Err(TestCaseError::fail(format!("decide failed: {e}"))),
            };
            if do_rev {
                prop_assert_eq!(st, AppealStatus::Reversed);
                prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
                return Ok(());
            } else if cur >= levels {
                prop_assert_eq!(st, AppealStatus::Upheld);
                prop_assert_eq!(appeal.decide(&charter, true), Err(AppealError::AlreadyClosed));
                return Ok(());
            } else {
                prop_assert_eq!(st, AppealStatus::Open { level: cur + 1 });
            }
        }
    }

    #[test]
    fn pre_approval_queue_counts_distinct_reviewers_and_rejects_terminally(
        reviewers in prop::collection::vec("[a-z]{3,8}", 1..8),
        do_reject in any::<bool>(),
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = true;
        charter.pre_approval_reviewers = 2;

        let mut q = PreApprovalQueue::new();
        let st0 = match q.submit(&charter, 42) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("submit failed: {e}"))),
        };
        prop_assert_eq!(st0, QueueState::Queued { approvals: 0, required: 2 });
        prop_assert!(!q.is_published(42));
        prop_assert_eq!(q.approve(&charter, 42, ""), Err(QueueError::EmptyReviewer));

        if do_reject {
            let st_rej = match q.reject(42, "mod-reject") {
                Ok(s) => s,
                Err(e) => return Err(TestCaseError::fail(format!("reject failed: {e}"))),
            };
            prop_assert_eq!(st_rej, QueueState::Rejected);
            prop_assert!(!q.is_published(42));
            prop_assert_eq!(q.approve(&charter, 42, "mod-late"), Err(QueueError::NotQueued));
            return Ok(());
        }

        let mut seen = BTreeSet::new();
        for r in reviewers {
            if q.is_published(42) {
                prop_assert_eq!(q.approve(&charter, 42, &r), Err(QueueError::NotQueued));
            } else {
                seen.insert(r.clone());
                let st = match q.approve(&charter, 42, &r) {
                    Ok(s) => s,
                    Err(e) => return Err(TestCaseError::fail(format!("approve failed: {e}"))),
                };
                if seen.len() >= 2 {
                    prop_assert_eq!(st, QueueState::Published);
                    prop_assert!(q.is_published(42));
                } else {
                    prop_assert_eq!(
                        st,
                        QueueState::Queued {
                            approvals: u8::try_from(seen.len()).unwrap_or(u8::MAX),
                            required: 2,
                        }
                    );
                }
            }
        }
    }

    #[test]
    fn constitution_queue_gates_mcp_attach_publication(
        pre_approval in any::<bool>(),
        target in "[a-z]{4,10}",
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = pre_approval;
        charter.pre_approval_reviewers = 1;

        let mut q = PreApprovalQueue::new();
        let _ = q.submit(&charter, 1);
        if pre_approval {
            prop_assert!(!q.is_published(1));
            let _ = q.approve(&charter, 1, "reviewer-1");
        }
        prop_assert!(q.is_published(1));

        let mut map = BTreeMap::new();
        map.insert(target.clone(), McpResolution::Mcp { endpoint: format!("mcp://{target}") });
        let resolver = MapResolver { entries: map };
        let mut reg = McpAttachRegistry::new(RemovabilityPolicy::default());
        if q.is_published(1) {
            let _ = reg.attach([target.as_str()], AttachOrigin::AdminRuntime, &resolver);
        }
        let snap = reg.begin_tick();
        prop_assert!(snap.get(&target).is_some());
    }
}
