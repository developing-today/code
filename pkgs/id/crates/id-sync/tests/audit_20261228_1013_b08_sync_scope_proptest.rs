//! Property-based audit suite for `id_sync::federation::slices::b08_sync_scope`
//! (`Refs #4406`, `Refs #25105`, `Refs #10209`).
//!
//! Covers:
//! - Strict 5-stage `exclusion()` precedence (`OutsideScope` > `TenantBoundary` >
//!   `NotAuthorized` > `DeletedByPolicy` [content only] > `ExpiredRetention`) and
//!   label / `DivergenceKind` contracts.
//! - `SyncScopeConfig::expired()` exact boundary behavior, saturating underflow
//!   when `now < admitted_at`, `u64::MAX` saturation, and per-record `expires_at`.
//! - `within_capacity()` permutation invariance, oldest-first `admitted_at` with
//!   `record_id` tie-breaking, and tombstone exemption from capacity consumption.
//! - `crossing()` fail-closed enforcement with B31 `PeerPolicy` and `GateEvidence`.
//! - End-to-end `plan_exchange()` convergence, cross-scope/cross-tenant tombstone
//!   isolation, `ContentMismatch` detection without auto-resolution, and exact
//!   `ExchangePlan` accounting identities.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DEFAULT_CAPACITY, DivergenceKind, ExchangePlan, Exclusion, ObjectKind, ScopedRecord,
    SyncScopeConfig, Withhold, crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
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

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

fn apply_exchange(
    local: &[ScopedRecord],
    remote: &[ScopedRecord],
    plan: &ExchangePlan,
) -> (Vec<ScopedRecord>, Vec<ScopedRecord>) {
    let mut local_map: BTreeMap<String, ScopedRecord> = local
        .iter()
        .cloned()
        .map(|r| (r.record_id.clone(), r))
        .collect();
    let mut remote_map: BTreeMap<String, ScopedRecord> = remote
        .iter()
        .cloned()
        .map(|r| (r.record_id.clone(), r))
        .collect();

    for id in &plan.push_content {
        if let Some(rec) = local_map.get(id).cloned() {
            remote_map.insert(id.clone(), rec);
        }
    }
    for id in &plan.push_tombstones {
        if let Some(rec) = local_map.get(id).cloned() {
            remote_map.insert(id.clone(), rec);
        }
    }
    for id in &plan.pull_content {
        if let Some(rec) = remote_map.get(id).cloned() {
            local_map.insert(id.clone(), rec);
        }
    }
    for id in &plan.pull_tombstones {
        if let Some(rec) = remote_map.get(id).cloned() {
            local_map.insert(id.clone(), rec);
        }
    }
    for id in &plan.retire_local {
        if let Some(rec) = remote_map.get(id).cloned() {
            local_map.insert(id.clone(), rec);
        }
    }

    (
        local_map.into_values().collect(),
        remote_map.into_values().collect(),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn exclusion_strict_precedence_and_tombstone_asymmetry(
        scope in arb_ident(),
        domain in arb_ident(),
        wrong_scope in any::<bool>(),
        wrong_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        expired in any::<bool>(),
        obj_is_content in any::<bool>(),
        admitted_at in 10_u64..=10_000_u64,
        retention in 1_u64..=2_000_u64,
    ) {
        let cfg = SyncScopeConfig::new(&scope, &domain).with_retention(retention);
        prop_assert_eq!(cfg.capacity, DEFAULT_CAPACITY);

        let rec_scope = if wrong_scope {
            format!("other-{scope}")
        } else {
            scope.clone()
        };
        let rec_domain = if wrong_domain {
            format!("other-{domain}")
        } else {
            domain.clone()
        };
        let now = if expired {
            admitted_at.saturating_add(retention)
        } else {
            admitted_at.saturating_add(retention - 1)
        };

        let mut rec = if is_tombstone {
            ScopedRecord::tombstone("rec-1", rec_scope, rec_domain, admitted_at)
        } else {
            ScopedRecord::live("rec-1", rec_scope, rec_domain, "dig-1", admitted_at)
        };
        rec.authorized = authorized;
        prop_assert_eq!(rec.is_tombstone(), is_tombstone);

        let kind = if obj_is_content {
            ObjectKind::Content
        } else {
            ObjectKind::Tombstone
        };
        prop_assert!(!kind.as_str().is_empty());

        let expected = if wrong_scope {
            Some(Exclusion::OutsideScope)
        } else if wrong_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if obj_is_content && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };

        let actual = exclusion(&rec, kind, &cfg, now);
        prop_assert_eq!(actual, expected);

        if let Some(ex) = actual {
            prop_assert!(!ex.as_str().is_empty());
            // DeletedByPolicy is the one exclusion reported as actionable
            // divergence; every other exclusion kind is tolerated.
            prop_assert_eq!(ex.divergence_kind().is_tolerated(), ex != Exclusion::DeletedByPolicy);
            prop_assert!(!ex.divergence_kind().as_str().is_empty());
        }
    }

    #[test]
    fn expired_handles_u64_boundaries_and_record_expiry_override(
        admitted_at in 0_u64..=50_000_u64,
        window in 1_u64..=10_000_u64,
        explicit_delta in 1_u64..=10_000_u64,
    ) {
        let cfg = SyncScopeConfig::new("s-main", "d-main").with_retention(window);
        let mut rec = ScopedRecord::live("r-edge", "s-main", "d-main", "d-0", admitted_at);

        // Underflow when now < admitted_at saturates to 0 elapsed -> not expired.
        prop_assert!(!cfg.expired(&rec, admitted_at.saturating_sub(1)));
        prop_assert!(!cfg.expired(&rec, admitted_at));
        prop_assert!(!cfg.expired(&rec, admitted_at + window - 1));
        prop_assert!(cfg.expired(&rec, admitted_at + window));

        // Explicit record expires_at triggers expiry even inside retention window.
        let exp = admitted_at.saturating_add(explicit_delta);
        rec.expires_at = Some(exp);
        if explicit_delta < window {
            prop_assert!(!cfg.expired(&rec, exp - 1));
            prop_assert!(cfg.expired(&rec, exp));
        }

        // u64::MAX saturation does not panic.
        let max_cfg = SyncScopeConfig::new("s-main", "d-main").with_retention(u64::MAX);
        let max_rec = ScopedRecord::live("r-max", "s-main", "d-main", "d-max", u64::MAX - 5);
        prop_assert!(!max_cfg.expired(&max_rec, u64::MAX));
    }

    #[test]
    fn within_capacity_is_deterministic_oldest_first_and_exempts_tombstones(
        specs in prop::collection::vec((0_u8..12_u8, 0_u64..500_u64, any::<bool>()), 1..14),
        cap in 0_usize..=6_usize,
    ) {
        let now = 1_000_u64;
        let cfg = SyncScopeConfig::new("scope-a", "domain-a").with_capacity(cap);

        let mut seen = BTreeSet::new();
        let mut records = Vec::new();
        for (idx, admitted_at, is_tombstone) in specs {
            let id = format!("rec-{idx:02}");
            if !seen.insert(id.clone()) {
                continue;
            }
            let rec = if is_tombstone {
                ScopedRecord::tombstone(id, "scope-a", "domain-a", admitted_at)
            } else {
                ScopedRecord::live(id, "scope-a", "domain-a", "dig", admitted_at)
            };
            records.push(rec);
        }

        let (kept_fwd, held_fwd) = within_capacity(&records, &cfg, now);
        let mut rev = records.clone();
        rev.reverse();
        let (kept_rev, held_rev) = within_capacity(&rev, &cfg, now);

        let kept_ids_fwd: Vec<String> = kept_fwd.iter().map(|r| r.record_id.clone()).collect();
        let kept_ids_rev: Vec<String> = kept_rev.iter().map(|r| r.record_id.clone()).collect();
        prop_assert_eq!(&kept_ids_fwd, &kept_ids_rev);
        prop_assert_eq!(&held_fwd, &held_rev);
        prop_assert!(kept_fwd.len() <= cap);

        // Kept records are strictly live and sorted by (admitted_at, record_id).
        for r in &kept_fwd {
            prop_assert!(!r.is_tombstone());
        }
        for pair in kept_fwd.windows(2) {
            let lhs = (pair[0].admitted_at, pair[0].record_id.as_str());
            let rhs = (pair[1].admitted_at, pair[1].record_id.as_str());
            prop_assert!(lhs <= rhs);
        }

        // Total live records equals kept + held; tombstones are neither kept nor held.
        let live_count = records.iter().filter(|r| !r.is_tombstone()).count();
        prop_assert_eq!(kept_fwd.len() + held_fwd.len(), live_count);
    }

    #[test]
    fn crossing_enforces_b31_peer_policy_and_gate_evidence(
        scope in arb_ident(),
        domain in arb_ident(),
        sig_ok in any::<bool>(),
        auth_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
    ) {
        let cfg = SyncScopeConfig::new(&scope, &domain);
        let rec = ScopedRecord::live("r1", &scope, &domain, "dig-1", 100);
        let evidence = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: auth_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };

        // Missing policy always fails closed with PeerDenied.
        let no_policy = crossing(
            &rec,
            ObjectKind::Content,
            &cfg,
            None,
            Direction::Outbound,
            &GateEvidence::all_pass(),
            200,
        );
        prop_assert!(!no_policy.is_cross());
        prop_assert!(matches!(
            no_policy.withhold_reason(),
            Some(Withhold::PeerDenied(_))
        ));

        // Inbound under FullyTrusted crosses iff all gate checks pass.
        let policy = fully_trusted_policy(&scope);
        let inbound = crossing(
            &rec,
            ObjectKind::Content,
            &cfg,
            Some(&policy),
            Direction::Inbound,
            &evidence,
            200,
        );
        if evidence.passed() {
            prop_assert_eq!(inbound, Crossing::Cross);
            prop_assert!(inbound.is_cross());
            prop_assert!(inbound.withhold_reason().is_none());
        } else {
            prop_assert!(!inbound.is_cross());
            prop_assert!(matches!(
                inbound.withhold_reason(),
                Some(Withhold::PeerDenied(_))
            ));
        }
    }

    #[test]
    fn plan_exchange_convergence_isolation_and_content_mismatch(
        local_only_ids in prop::collection::btree_set(0_u8..6_u8, 0..4),
        remote_only_ids in prop::collection::btree_set(6_u8..12_u8, 0..4),
        mismatch_present in any::<bool>(),
    ) {
        let scope = "scope-sync";
        let domain = "domain-sync";
        let now = 500_u64;
        let cfg = SyncScopeConfig::new(scope, domain).with_capacity(64);
        let policy = fully_trusted_policy(scope);
        let gate = GateEvidence::all_pass();

        let mut local = Vec::new();
        let mut remote = Vec::new();

        for id in &local_only_ids {
            local.push(ScopedRecord::live(
                format!("loc-{id:02}"),
                scope,
                domain,
                format!("dig-loc-{id:02}"),
                100 + u64::from(*id),
            ));
        }
        for id in &remote_only_ids {
            remote.push(ScopedRecord::live(
                format!("rem-{id:02}"),
                scope,
                domain,
                format!("dig-rem-{id:02}"),
                200 + u64::from(*id),
            ));
        }

        // Cross-scope remote tombstone must never retire an in-scope local record.
        local.push(ScopedRecord::live("iso-rec", scope, domain, "dig-keep", 150));
        remote.push(ScopedRecord::tombstone("iso-rec", "other-scope", domain, 160));

        if mismatch_present {
            local.push(ScopedRecord::live("shared-m", scope, domain, "dig-a", 120));
            remote.push(ScopedRecord::live("shared-m", scope, domain, "dig-b", 120));
        }

        let plan = plan_exchange(&cfg, &local, &remote, Some(&policy), &gate, now);

        // Accounting identities hold exactly.
        let expected_pending = plan.push_content.len()
            + plan.push_tombstones.len()
            + plan.pull_content.len()
            + plan.pull_tombstones.len()
            + plan.retire_local.len();
        prop_assert_eq!(plan.pending_transfer_count(), expected_pending);
        prop_assert_eq!(plan.has_pending_transfer(), expected_pending > 0);
        prop_assert_eq!(
            plan.tolerated_divergence_count() + plan.actionable_divergence_count(),
            plan.divergence.len()
        );

        // Cross-scope tombstone never appears in retire_local.
        prop_assert!(!plan.retire_local.contains(&"iso-rec".to_owned()));

        if mismatch_present {
            prop_assert!(plan
                .divergence
                .iter()
                .any(|d| d.record_id == "shared-m" && d.kind == DivergenceKind::ContentMismatch));
            prop_assert!(!plan.converged());
        }

        // Applying planned transfers eliminates all pending transfers on the next pass.
        let (local_after, remote_after) = apply_exchange(&local, &remote, &plan);
        let second = plan_exchange(&cfg, &local_after, &remote_after, Some(&policy), &gate, now);
        prop_assert_eq!(second.pending_transfer_count(), 0);
        prop_assert!(!second.has_pending_transfer());
        if !mismatch_present {
            prop_assert!(second.converged());
        } else {
            prop_assert!(!second.converged());
        }
    }
}
