//! Property-based and contract tests for federation slice `b08_sync_scope`
//! (Refs #10209, #9106, #4406).
//!
//! Covers:
//! - Exact exclusion precedence (`OutsideScope` -> `TenantBoundary` ->
//!   `NotAuthorized` -> `DeletedByPolicy` -> `ExpiredRetention`) and fail-closed
//!   handling of blank/whitespace scope or trust-domain configurations.
//! - Interaction between `exclusion` and the B31 peer-class matrix in
//!   `crossing` (bounds precede peer policy; `FullyTrusted` never waives the
//!   inbound gate; directional classes enforce directionality).
//! - Deterministic ordering, first-occurrence deduplication, tombstone
//!   non-consumption, and capacity clamping in `within_capacity`.
//! - `plan_exchange` determinism, sortedness, capacity bounds, accounting
//!   identities, and tenant/scope isolation against remote tombstones.
//! - Fixpoint convergence after applying in-scope `ExchangePlan` transfers.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DEFAULT_CAPACITY, DivergenceKind, ExchangePlan, Exclusion, ObjectKind, ScopedRecord,
    SyncScopeConfig, Withhold, crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn peer_policy(class: PeerClass, ops: &[Operation], scope: &str) -> PeerPolicy {
    PeerPolicy {
        peer_id: String::from("peer-internal-1"),
        class,
        operations: ops.iter().copied().collect(),
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

fn gate_from_bits(bits: u8) -> GateEvidence {
    GateEvidence {
        signature_valid: (bits & 1) != 0,
        signer_authorized: (bits & 2) != 0,
        semantically_valid: (bits & 4) != 0,
        scope_authorized: (bits & 8) != 0,
    }
}

fn apply_in_scope_plan(
    local: &mut BTreeMap<String, ScopedRecord>,
    remote: &mut BTreeMap<String, ScopedRecord>,
    plan: &ExchangePlan,
) {
    for id in &plan.push_content {
        if let Some(rec) = local.get(id).cloned() {
            remote.insert(id.clone(), rec);
        }
    }
    for id in &plan.push_tombstones {
        if let Some(rec) = local.get(id).cloned() {
            remote.insert(id.clone(), rec);
        }
    }
    for id in &plan.pull_content {
        if let Some(rec) = remote.get(id).cloned() {
            local.insert(id.clone(), rec);
        }
    }
    for id in &plan.pull_tombstones {
        if let Some(rec) = remote.get(id).cloned() {
            local.insert(id.clone(), rec);
        }
    }
    for id in &plan.retire_local {
        if let Some(rec) = remote.get(id).cloned() {
            local.insert(id.clone(), rec);
        }
    }
}

proptest! {
    #[test]
    fn exclusion_precedence_and_whitespace_scope_fail_closed(
        blank_scope in any::<bool>(),
        blank_domain in any::<bool>(),
        same_scope in any::<bool>(),
        same_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        want_tombstone in any::<bool>(),
        admitted_at in 0_u64..10_000,
        retention in prop::option::of(0_u64..10_000),
        expires_at in prop::option::of(0_u64..10_000),
        now in 0_u64..10_000,
    ) {
        let cfg_scope = if blank_scope { "   " } else { "scope-a" };
        let cfg_domain = if blank_domain { "\t\n" } else { "tenant-a" };
        let mut cfg = SyncScopeConfig::new(cfg_scope, cfg_domain);
        if let Some(window) = retention {
            cfg = cfg.with_retention(window);
        }

        let rec_scope = if same_scope { cfg_scope } else { "scope-b" };
        let rec_domain = if same_domain { cfg_domain } else { "tenant-b" };
        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("rec-1", rec_scope, rec_domain, admitted_at)
        } else {
            ScopedRecord::live("rec-1", rec_scope, rec_domain, "digest-1", admitted_at)
        };
        rec.authorized = authorized;
        rec.expires_at = expires_at;

        let object = if want_tombstone {
            ObjectKind::Tombstone
        } else {
            ObjectKind::Content
        };

        let expected = if blank_scope || !same_scope {
            Some(Exclusion::OutsideScope)
        } else if blank_domain || !same_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if object == ObjectKind::Content && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expires_at.is_some_and(|at| now >= at)
            || retention.is_some_and(|w| now.saturating_sub(admitted_at) >= w)
        {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };

        let actual = exclusion(&rec, object, &cfg, now);
        prop_assert_eq!(actual, expected);

        if let Some(ex) = actual {
            prop_assert_eq!(ex.as_str(), ex.divergence_kind().as_str());
            // Hoisted out of prop_assert!: the macro stringifies its
            // condition into a format string, so a `{}` placeholder inside
            // it becomes a placeholder of that outer format string.
            let rendered = ex.to_string();
            prop_assert!(!rendered.is_empty());
        }
    }

    #[test]
    fn crossing_enforces_bounds_before_b31_gate_and_direction(
        in_bounds in any::<bool>(),
        want_tombstone in any::<bool>(),
        outbound in any::<bool>(),
        class_idx in 0_u8..4,
        gate_bits in 0_u8..16,
        now in 0_u64..10_000,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a");
        let rec = if in_bounds {
            if want_tombstone {
                ScopedRecord::tombstone("rec-1", "scope-a", "tenant-a", 10)
            } else {
                ScopedRecord::live("rec-1", "scope-a", "tenant-a", "d1", 10)
            }
        } else {
            ScopedRecord::live("rec-1", "scope-other", "tenant-a", "d1", 10)
        };
        let object = if want_tombstone {
            ObjectKind::Tombstone
        } else {
            ObjectKind::Content
        };
        let direction = if outbound {
            Direction::Outbound
        } else {
            Direction::Inbound
        };
        let gate = gate_from_bits(gate_bits);

        let class = match class_idx {
            0 => PeerClass::FullyTrusted,
            1 => PeerClass::SendOnly,
            2 => PeerClass::AcceptSignedFrom,
            _ => PeerClass::Unknown,
        };
        let policy = peer_policy(
            class,
            &[Operation::SendData, Operation::AcceptData],
            "scope-a",
        );

        let verdict = crossing(&rec, object, &cfg, Some(&policy), direction, &gate, now);
        if !in_bounds {
            prop_assert_eq!(
                verdict,
                Crossing::Withhold(Withhold::Excluded(Exclusion::OutsideScope))
            );
            prop_assert!(!verdict.is_cross());
            prop_assert_eq!(
                verdict.withhold_reason(),
                Some(Withhold::Excluded(Exclusion::OutsideScope))
            );
        } else {
            // None policy always denies as UnknownPeer for in-bounds records.
            let none_verdict = crossing(&rec, object, &cfg, None, direction, &gate, now);
            prop_assert_eq!(
                none_verdict,
                Crossing::Withhold(Withhold::PeerDenied(DenyReason::UnknownPeer))
            );

            match (class, direction) {
                (PeerClass::Unknown, _) => {
                    prop_assert_eq!(
                        verdict,
                        Crossing::Withhold(Withhold::PeerDenied(DenyReason::UnknownPeer))
                    );
                }
                (PeerClass::FullyTrusted | PeerClass::SendOnly, Direction::Outbound) => {
                    prop_assert_eq!(verdict, Crossing::Cross);
                    prop_assert!(verdict.is_cross());
                    prop_assert_eq!(verdict.withhold_reason(), None);
                }
                (PeerClass::AcceptSignedFrom, Direction::Outbound)
                | (PeerClass::SendOnly, Direction::Inbound) => {
                    prop_assert_eq!(
                        verdict,
                        Crossing::Withhold(Withhold::PeerDenied(DenyReason::ClassForbids))
                    );
                }
                (PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom, Direction::Inbound) => {
                    if gate.passed() {
                        prop_assert_eq!(verdict, Crossing::Cross);
                    } else {
                        prop_assert_eq!(
                            verdict,
                            Crossing::Withhold(Withhold::PeerDenied(DenyReason::GateNotPassed))
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn within_capacity_is_deterministic_deduped_and_bounded(
        entries in prop::collection::vec(
            (0_u8..12, 0_u64..500, any::<bool>(), any::<bool>(), any::<bool>()),
            0..24,
        ),
        capacity in 0_usize..16,
        retention in prop::option::of(1_u64..400),
        now in 0_u64..600,
    ) {
        let mut cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(capacity);
        if let Some(window) = retention {
            cfg = cfg.with_retention(window);
        }

        let records: Vec<ScopedRecord> = entries
            .iter()
            .enumerate()
            .map(|(idx, &(id_num, admitted_at, is_tombstone, in_scope, authorized))| {
                let id = format!("rec-{id_num:02}");
                let scope = if in_scope { "scope-a" } else { "scope-other" };
                let mut rec = if is_tombstone {
                    ScopedRecord::tombstone(id, scope, "tenant-a", admitted_at)
                } else {
                    ScopedRecord::live(id, scope, "tenant-a", format!("d-{idx}"), admitted_at)
                };
                rec.authorized = authorized;
                rec
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &cfg, now);
        prop_assert!(kept.len() <= capacity);

        // Compute independent first-occurrence eligible set.
        let mut seen = BTreeSet::new();
        let mut eligible = Vec::new();
        for rec in &records {
            if seen.insert(rec.record_id.as_str())
                && !rec.is_tombstone()
                && exclusion(rec, ObjectKind::Content, &cfg, now).is_none()
            {
                eligible.push(rec);
            }
        }
        prop_assert_eq!(kept.len() + held_back.len(), eligible.len());

        // Kept records are strictly ordered by (admitted_at, record_id).
        for pair in kept.windows(2) {
            if let [first, second] = pair {
                let lhs = (first.admitted_at, first.record_id.as_str());
                let rhs = (second.admitted_at, second.record_id.as_str());
                prop_assert!(lhs < rhs);
            }
        }

        // Kept and held_back ids are disjoint.
        let kept_ids: BTreeSet<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        let held_ids: BTreeSet<&str> = held_back.iter().map(String::as_str).collect();
        prop_assert_eq!(kept_ids.len(), kept.len());
        prop_assert_eq!(held_ids.len(), held_back.len());
        prop_assert!(kept_ids.is_disjoint(&held_ids));

        // Appending fresh tombstones with distinct ids never alters capacity selection.
        let mut with_extra_tombstones = records.clone();
        with_extra_tombstones.push(ScopedRecord::tombstone(
            "z-tomb-extra-1",
            "scope-a",
            "tenant-a",
            0,
        ));
        with_extra_tombstones.push(ScopedRecord::tombstone(
            "z-tomb-extra-2",
            "scope-a",
            "tenant-a",
            1,
        ));
        let (kept2, held2) = within_capacity(&with_extra_tombstones, &cfg, now);
        let kept2_ids: Vec<&str> = kept2.iter().map(|r| r.record_id.as_str()).collect();
        let kept1_ids: Vec<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        prop_assert_eq!(kept2_ids, kept1_ids);
        prop_assert_eq!(held2, held_back);
    }

    #[test]
    fn plan_exchange_respects_capacity_tombstone_isolation_and_accounting(
        local_specs in prop::collection::vec(
            (0_u8..12, 0_u64..200, any::<bool>(), 0_u8..4, 0_u8..3),
            0..14,
        ),
        remote_specs in prop::collection::vec(
            (0_u8..12, 0_u64..200, any::<bool>(), 0_u8..4, 0_u8..3),
            0..14,
        ),
        capacity in 0_usize..10,
        now in 200_u64..250,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(capacity);
        let policy = peer_policy(
            PeerClass::FullyTrusted,
            &[Operation::SendData, Operation::AcceptData],
            "scope-a",
        );
        let gate = GateEvidence::all_pass();

        let build = |specs: &[(u8, u64, bool, u8, u8)]| -> Vec<ScopedRecord> {
            specs
                .iter()
                .map(|&(id_num, admitted_at, is_tombstone, boundary, digest_tag)| {
                    let id = format!("id-{id_num:02}");
                    let (scope, domain, authorized) = match boundary {
                        0 => ("scope-a", "tenant-a", true),
                        1 => ("scope-other", "tenant-a", true),
                        2 => ("scope-a", "tenant-other", true),
                        _ => ("scope-a", "tenant-a", false),
                    };
                    let mut rec = if is_tombstone {
                        ScopedRecord::tombstone(id, scope, domain, admitted_at)
                    } else {
                        ScopedRecord::live(
                            id,
                            scope,
                            domain,
                            format!("dg-{digest_tag}"),
                            admitted_at,
                        )
                    };
                    rec.authorized = authorized;
                    rec
                })
                .collect()
        };

        let local = build(&local_specs);
        let remote = build(&remote_specs);

        let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, now);
        // Deterministic replay yields identical plan.
        let plan_again = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, now);
        prop_assert_eq!(&plan, &plan_again);

        // Output vectors are strictly sorted (sorted and duplicate-free).
        for vec in [
            &plan.push_content,
            &plan.push_tombstones,
            &plan.pull_content,
            &plan.pull_tombstones,
            &plan.retire_local,
        ] {
            for pair in vec.windows(2) {
                if let [first, second] = pair {
                    prop_assert!(first < second);
                }
            }
        }
        for pair in plan.divergence.windows(2) {
            if let [first, second] = pair {
                let lhs = (first.record_id.as_str(), first.kind);
                let rhs = (second.record_id.as_str(), second.kind);
                prop_assert!(lhs <= rhs);
            }
        }

        // Capacity bounds for both directions.
        let local_remaining = capacity.saturating_sub(within_capacity(&local, &cfg, now).0.len());
        let remote_remaining = capacity.saturating_sub(within_capacity(&remote, &cfg, now).0.len());
        prop_assert!(plan.push_content.len() <= remote_remaining);
        prop_assert!(plan.pull_content.len() <= local_remaining);

        // Accounting identities.
        prop_assert_eq!(
            plan.pending_transfer_count(),
            plan.push_content.len()
                + plan.push_tombstones.len()
                + plan.pull_content.len()
                + plan.pull_tombstones.len()
                + plan.retire_local.len()
        );
        prop_assert_eq!(
            plan.tolerated_divergence_count() + plan.actionable_divergence_count(),
            plan.divergence.len()
        );
        prop_assert_eq!(plan.has_pending_transfer(), !plan.is_empty());
        prop_assert_eq!(
            plan.converged(),
            !plan.has_pending_transfer() && plan.actionable_divergence_count() == 0
        );

        // Remote tombstones never retire an out-of-scope, cross-tenant, or unauthorized local record.
        let mut local_first: BTreeMap<&str, &ScopedRecord> = BTreeMap::new();
        for rec in &local {
            local_first.entry(rec.record_id.as_str()).or_insert(rec);
        }
        for retired_id in &plan.retire_local {
            if let Some(local_rec) = local_first.get(retired_id.as_str()) {
                prop_assert_eq!(exclusion(local_rec, ObjectKind::Content, &cfg, now), None);
            }
        }
    }

    #[test]
    fn plan_exchange_applying_in_scope_transfers_reaches_converged_fixpoint(
        local_items in prop::collection::btree_map(0_u8..12, (0_u64..100, any::<bool>()), 0..10),
        remote_items in prop::collection::btree_map(0_u8..12, (0_u64..100, any::<bool>()), 0..10),
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(64);
        let policy = peer_policy(
            PeerClass::FullyTrusted,
            &[Operation::SendData, Operation::AcceptData],
            "scope-a",
        );
        let gate = GateEvidence::all_pass();
        let now = 500_u64;

        // Use a deterministic digest per id so shared live ids agree and the
        // exchange exercises pure convergence without synthetic ContentMismatch.
        let mut local: BTreeMap<String, ScopedRecord> = local_items
            .into_iter()
            .map(|(id_num, (admitted_at, is_tombstone))| {
                let id = format!("rec-{id_num:02}");
                let rec = if is_tombstone {
                    ScopedRecord::tombstone(id.clone(), "scope-a", "tenant-a", admitted_at)
                } else {
                    ScopedRecord::live(
                        id.clone(),
                        "scope-a",
                        "tenant-a",
                        format!("digest-{id_num:02}"),
                        admitted_at,
                    )
                };
                (id, rec)
            })
            .collect();

        let mut remote: BTreeMap<String, ScopedRecord> = remote_items
            .into_iter()
            .map(|(id_num, (admitted_at, is_tombstone))| {
                let id = format!("rec-{id_num:02}");
                let rec = if is_tombstone {
                    ScopedRecord::tombstone(id.clone(), "scope-a", "tenant-a", admitted_at)
                } else {
                    ScopedRecord::live(
                        id.clone(),
                        "scope-a",
                        "tenant-a",
                        format!("digest-{id_num:02}"),
                        admitted_at,
                    )
                };
                (id, rec)
            })
            .collect();

        let local_vec: Vec<ScopedRecord> = local.values().cloned().collect();
        let remote_vec: Vec<ScopedRecord> = remote.values().cloned().collect();
        let plan = plan_exchange(&cfg, &local_vec, &remote_vec, Some(&policy), &gate, now);

        apply_in_scope_plan(&mut local, &mut remote, &plan);

        let local_after: Vec<ScopedRecord> = local.values().cloned().collect();
        let remote_after: Vec<ScopedRecord> = remote.values().cloned().collect();
        let next_plan = plan_exchange(&cfg, &local_after, &remote_after, Some(&policy), &gate, now);

        prop_assert!(next_plan.is_empty());
        prop_assert!(next_plan.converged());
        prop_assert_eq!(next_plan.pending_transfer_count(), 0);
        prop_assert_eq!(next_plan.actionable_divergence_count(), 0);
    }
}

#[test]
fn b08_divergence_kind_tolerated_partition_and_display_contract() {
    assert_eq!(DEFAULT_CAPACITY, 1024);

    let actionable = [
        DivergenceKind::MissingRemote,
        DivergenceKind::MissingLocal,
        DivergenceKind::ContentMismatch,
        DivergenceKind::DeletedByPolicy,
    ];
    let tolerated = [
        DivergenceKind::OutsideScope,
        DivergenceKind::TenantBoundary,
        DivergenceKind::NotAuthorized,
        DivergenceKind::ExpiredRetention,
        DivergenceKind::HeldAtCapacity,
        DivergenceKind::LinkDenied,
    ];

    let mut labels = BTreeSet::new();
    for kind in actionable {
        assert!(!kind.is_tolerated());
        assert!(labels.insert(kind.as_str()));
        assert!(!format!("{kind}").is_empty());
    }
    for kind in tolerated {
        assert!(kind.is_tolerated());
        assert!(labels.insert(kind.as_str()));
        assert!(!format!("{kind}").is_empty());
    }
    assert_eq!(labels.len(), 10);
}
