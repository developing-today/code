#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DEFAULT_CAPACITY, DivergenceKind, Exclusion, ObjectKind, ScopedRecord,
    SyncScopeConfig, Withhold, crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn fully_trusted_policy(scope: &str) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-internal".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_exclusion_precedence_and_retention_bounds(
        scope_ok in any::<bool>(),
        domain_ok in any::<bool>(),
        authorized in any::<bool>(),
        is_tomb in any::<bool>(),
        admitted_at in 0u64..10_000,
        window in 1u64..2_000,
        now in 0u64..12_000,
        obj_is_content in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_retention(window);
        prop_assert_eq!(cfg.capacity, DEFAULT_CAPACITY);

        let mut rec = if is_tomb {
            ScopedRecord::tombstone(
                "r1",
                if scope_ok { "scope-a" } else { "scope-other" },
                if domain_ok { "domain-a" } else { "domain-other" },
                admitted_at,
            )
        } else {
            ScopedRecord::live(
                "r1",
                if scope_ok { "scope-a" } else { "scope-other" },
                if domain_ok { "domain-a" } else { "domain-other" },
                "digest-1",
                admitted_at,
            )
        };
        rec.authorized = authorized;

        let obj = if obj_is_content {
            ObjectKind::Content
        } else {
            ObjectKind::Tombstone
        };

        let expired = now.saturating_sub(admitted_at) >= window;
        prop_assert_eq!(cfg.expired(&rec, now), expired);

        let expected = if !scope_ok {
            Some(Exclusion::OutsideScope)
        } else if !domain_ok {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if obj == ObjectKind::Content && is_tomb {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };

        let actual = exclusion(&rec, obj, &cfg, now);
        prop_assert_eq!(actual, expected);

        if let Some(ex) = actual {
            prop_assert!(!ex.to_string().is_empty());
            prop_assert!(!ex.as_str().is_empty());
            prop_assert!(!ex.divergence_kind().as_str().is_empty());
        }

        // Crossing checks bounds before peer policy.
        let policy = fully_trusted_policy("scope-a");
        let c_allow = crossing(
            &rec,
            obj,
            &cfg,
            Some(&policy),
            Direction::Inbound,
            &GateEvidence::all_pass(),
            now,
        );
        match expected {
            Some(ex) => {
                prop_assert!(!c_allow.is_cross());
                prop_assert_eq!(c_allow.withhold_reason(), Some(Withhold::Excluded(ex)));
            }
            None => {
                prop_assert!(c_allow.is_cross());
                prop_assert_eq!(c_allow.withhold_reason(), None);
                // Unknown peer denies even when record is within bounds.
                let c_unknown = crossing(
                    &rec,
                    obj,
                    &cfg,
                    None,
                    Direction::Inbound,
                    &GateEvidence::all_pass(),
                    now,
                );
                prop_assert_eq!(
                    c_unknown,
                    Crossing::Withhold(Withhold::PeerDenied(DenyReason::UnknownPeer))
                );
            }
        }
    }

    #[test]
    fn prop_within_capacity_orders_oldest_first_and_ignores_tombstones(
        cap in 0usize..8,
        times in prop::collection::vec(0u64..1_000, 1..14),
        tomb_flags in prop::collection::vec(any::<bool>(), 1..14),
    ) {
        let cfg = SyncScopeConfig::new("s", "d").with_capacity(cap);
        let count = times.len().min(tomb_flags.len());
        let mut records = Vec::with_capacity(count);
        let mut expected_live = 0usize;
        for idx in 0..count {
            let id = format!("rec-{idx:02}");
            if tomb_flags[idx] {
                records.push(ScopedRecord::tombstone(id, "s", "d", times[idx]));
            } else {
                expected_live += 1;
                records.push(ScopedRecord::live(id, "s", "d", format!("dig-{idx}"), times[idx]));
            }
        }

        let (kept, held_back) = within_capacity(&records, &cfg, 5_000);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(kept.len() + held_back.len(), expected_live);
        prop_assert!(kept.iter().all(|r| !r.is_tombstone()));

        // Kept records are sorted by (admitted_at, record_id).
        for pair in kept.windows(2) {
            let ord = pair[0]
                .admitted_at
                .cmp(&pair[1].admitted_at)
                .then_with(|| pair[0].record_id.cmp(&pair[1].record_id));
            prop_assert!(ord != std::cmp::Ordering::Greater);
        }
    }

    #[test]
    fn prop_plan_exchange_convergence_capacity_and_tombstone_propagation(
        cap in 1usize..6,
        local_live_n in 0usize..5,
        remote_live_n in 0usize..5,
        now in 100u64..500,
    ) {
        let cfg = SyncScopeConfig::new("s", "d").with_capacity(cap);
        let policy = fully_trusted_policy("s");
        let gate = GateEvidence::all_pass();

        let mut local = Vec::new();
        let mut remote = Vec::new();

        // Shared converged record.
        local.push(ScopedRecord::live("shared-ok", "s", "d", "same-dig", 10));
        remote.push(ScopedRecord::live("shared-ok", "s", "d", "same-dig", 10));

        // Content mismatch record.
        local.push(ScopedRecord::live("conflict", "s", "d", "dig-l", 11));
        remote.push(ScopedRecord::live("conflict", "s", "d", "dig-r", 11));

        // Remote tombstone vs local live -> retire_local + DeletedByPolicy.
        local.push(ScopedRecord::live("retire-me", "s", "d", "old-dig", 12));
        remote.push(ScopedRecord::tombstone("retire-me", "s", "d", 13));

        // Local tombstone vs remote live -> push_tombstones + DeletedByPolicy.
        local.push(ScopedRecord::tombstone("del-remote", "s", "d", 14));
        remote.push(ScopedRecord::live("del-remote", "s", "d", "live-r", 15));

        // Outside-scope record on local -> tolerated OutsideScope, never pushed.
        local.push(ScopedRecord::live("foreign", "other-scope", "d", "dig-f", 16));

        // Extra local-only and remote-only live records to exercise capacity bounds.
        for i in 0..local_live_n {
            local.push(ScopedRecord::live(
                format!("l-only-{i}"),
                "s",
                "d",
                format!("ld-{i}"),
                20 + u64::try_from(i).unwrap_or(0),
            ));
        }
        for i in 0..remote_live_n {
            remote.push(ScopedRecord::live(
                format!("r-only-{i}"),
                "s",
                "d",
                format!("rd-{i}"),
                20 + u64::try_from(i).unwrap_or(0),
            ));
        }

        let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, now);

        // Identical snapshots with only shared-ok would converge, here conflict/tombstones prevent it.
        prop_assert!(!plan.converged());
        prop_assert!(plan.retire_local.contains(&"retire-me".to_owned()));
        prop_assert!(plan.push_tombstones.contains(&"del-remote".to_owned()));
        prop_assert!(!plan.push_content.contains(&"foreign".to_owned()));
        prop_assert!(plan.divergence.iter().any(|d| d.record_id == "conflict" && d.kind == DivergenceKind::ContentMismatch));
        prop_assert!(plan.divergence.iter().any(|d| d.record_id == "foreign" && d.kind == DivergenceKind::OutsideScope));

        // Pending transfer count & divergence accounting invariants.
        let expected_pending = plan.push_content.len()
            + plan.push_tombstones.len()
            + plan.pull_content.len()
            + plan.pull_tombstones.len()
            + plan.retire_local.len();
        prop_assert_eq!(plan.pending_transfer_count(), expected_pending);
        prop_assert_eq!(plan.has_pending_transfer(), !plan.is_empty());
        prop_assert_eq!(
            plan.tolerated_divergence_count() + plan.actionable_divergence_count(),
            plan.divergence.len()
        );

        // Receiving-side capacity is never exceeded by scheduled pushes or pulls.
        let local_existing = within_capacity(&local, &cfg, now).0.len();
        let remote_existing = within_capacity(&remote, &cfg, now).0.len();
        prop_assert!(plan.pull_content.len() <= cap.saturating_sub(local_existing));
        prop_assert!(plan.push_content.len() <= cap.saturating_sub(remote_existing));

        // All output vectors are sorted.
        prop_assert!(plan.push_content.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.pull_content.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.push_tombstones.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.pull_tombstones.windows(2).all(|w| w[0] <= w[1]));
        prop_assert!(plan.retire_local.windows(2).all(|w| w[0] <= w[1]));

        // Identical clean snapshots always converge with zero pending transfers.
        let clean = vec![ScopedRecord::live("ok", "s", "d", "dig", 10)];
        let clean_plan = plan_exchange(&cfg, &clean, &clean, Some(&policy), &gate, now);
        prop_assert!(clean_plan.is_empty());
        prop_assert!(clean_plan.converged());
    }
}
