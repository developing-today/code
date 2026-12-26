//! Property-based audit suite for `id_sync::federation::slices::b08_sync_scope`
//! (#4406, #25105).
//!
//! Covers:
//! - Strict `exclusion()` precedence order (scope > trust_domain > authorized >
//!   deletion > retention) and tombstone vs content asymmetry.
//! - `SyncScopeConfig::expired()` exact retention and `expires_at` boundaries.
//! - `within_capacity()` deterministic oldest-first + `record_id` tie-breaking,
//!   tombstone exclusion, and first-occurrence deduplication.
//! - `ExchangePlan` accounting (`pending_transfer_count`, `converged`,
//!   tolerated vs actionable divergence partition).
//! - `ObjectKind`, `Exclusion`, and `DivergenceKind` label and `Display`
//!   contracts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_sync::federation::slices::b08_sync_scope::{
    DEFAULT_CAPACITY, Divergence, DivergenceKind, ExchangePlan, Exclusion, ObjectKind,
    ScopedRecord, SyncScopeConfig, exclusion, within_capacity,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn exclusion_enforces_strict_precedence_and_tombstone_rule(
        scope in arb_ident(),
        domain in arb_ident(),
        rec_id in arb_ident(),
        admitted_at in 0_u64..=10_000_u64,
        retention in 1_u64..=5_000_u64,
    ) {
        let cfg = SyncScopeConfig::new(&scope, &domain).with_retention(retention);
        prop_assert_eq!(cfg.capacity, DEFAULT_CAPACITY);

        let now_expired = admitted_at + retention;
        let now_live = now_expired - 1;

        // Record violating EVERY condition at once: scope wins first.
        let mut bad = ScopedRecord::tombstone(&rec_id, format!("other-{scope}"), format!("other-{domain}"), admitted_at);
        bad.authorized = false;
        prop_assert_eq!(
            exclusion(&bad, ObjectKind::Content, &cfg, now_expired),
            Some(Exclusion::OutsideScope)
        );

        // Fix scope -> TenantBoundary wins next.
        bad.scope.clone_from(&scope);
        prop_assert_eq!(
            exclusion(&bad, ObjectKind::Content, &cfg, now_expired),
            Some(Exclusion::TenantBoundary)
        );

        // Fix trust_domain -> NotAuthorized wins next.
        bad.trust_domain.clone_from(&domain);
        prop_assert_eq!(
            exclusion(&bad, ObjectKind::Content, &cfg, now_expired),
            Some(Exclusion::NotAuthorized)
        );

        // Fix authorized -> Content on tombstone yields DeletedByPolicy,
        // while Tombstone bypasses DeletedByPolicy and hits ExpiredRetention.
        bad.authorized = true;
        prop_assert_eq!(
            exclusion(&bad, ObjectKind::Content, &cfg, now_expired),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(
            exclusion(&bad, ObjectKind::Tombstone, &cfg, now_expired),
            Some(Exclusion::ExpiredRetention)
        );

        // Inside retention window, Tombstone is admissible while Content is still DeletedByPolicy.
        prop_assert_eq!(exclusion(&bad, ObjectKind::Tombstone, &cfg, now_live), None);
        prop_assert_eq!(
            exclusion(&bad, ObjectKind::Content, &cfg, now_live),
            Some(Exclusion::DeletedByPolicy)
        );

        // Live record inside retention window is admissible; at exact boundary it expires.
        let live = ScopedRecord::live(&rec_id, &scope, &domain, "sha256:abc", admitted_at);
        prop_assert!(!live.is_tombstone());
        prop_assert!(!cfg.expired(&live, now_live));
        prop_assert!(cfg.expired(&live, now_expired));
        prop_assert_eq!(exclusion(&live, ObjectKind::Content, &cfg, now_live), None);
        prop_assert_eq!(
            exclusion(&live, ObjectKind::Content, &cfg, now_expired),
            Some(Exclusion::ExpiredRetention)
        );

        // Per-record `expires_at` enforces expiry even when retention window is None.
        let cfg_no_ret = SyncScopeConfig::new(&scope, &domain);
        let mut with_exp = live;
        with_exp.expires_at = Some(admitted_at + 10);
        prop_assert!(!cfg_no_ret.expired(&with_exp, admitted_at + 9));
        prop_assert!(cfg_no_ret.expired(&with_exp, admitted_at + 10));
    }

    #[test]
    fn within_capacity_orders_oldest_first_and_excludes_tombstones(
        entries in prop::collection::vec((0_u8..16_u8, 0_u64..=100_u64, any::<bool>()), 0..=24),
        cap in 0_usize..=10_usize,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-a").with_capacity(cap);
        let records: Vec<ScopedRecord> = entries
            .iter()
            .map(|(id_num, admitted_at, is_tomb)| {
                let id = format!("rec-{id_num:02}");
                if *is_tomb {
                    ScopedRecord::tombstone(id, "scope-a", "tenant-a", *admitted_at)
                } else {
                    ScopedRecord::live(id, "scope-a", "tenant-a", "digest", *admitted_at)
                }
            })
            .collect();

        let (kept, held_back) = within_capacity(&records, &cfg, 500);
        prop_assert!(kept.len() <= cap);

        // Kept records must be strictly sorted by (admitted_at, record_id) and never tombstones.
        for rec in &kept {
            prop_assert!(!rec.is_tombstone());
        }
        for pair in kept.windows(2) {
            let lhs = (pair[0].admitted_at, pair[0].record_id.as_str());
            let rhs = (pair[1].admitted_at, pair[1].record_id.as_str());
            prop_assert!(lhs < rhs);
        }

        // Kept and held_back IDs must be disjoint.
        let kept_ids: HashSet<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        let held_ids: HashSet<&str> = held_back.iter().map(String::as_str).collect();
        prop_assert!(kept_ids.is_disjoint(&held_ids));
        prop_assert_eq!(held_ids.len(), held_back.len());

        // Total eligible unique live records equals kept.len() + held_back.len().
        let mut seen = HashSet::new();
        let mut eligible_live = 0_usize;
        for rec in &records {
            if seen.insert(rec.record_id.as_str()) && !rec.is_tombstone() {
                eligible_live += 1;
            }
        }
        prop_assert_eq!(kept.len() + held_back.len(), eligible_live);
        if eligible_live <= cap {
            prop_assert!(held_back.is_empty());
        } else {
            prop_assert_eq!(kept.len(), cap);
        }
    }

    #[test]
    fn exchange_plan_accounting_and_convergence_invariants(
        push_c in prop::collection::vec(arb_ident(), 0..=4),
        push_t in prop::collection::vec(arb_ident(), 0..=4),
        pull_c in prop::collection::vec(arb_ident(), 0..=4),
        pull_t in prop::collection::vec(arb_ident(), 0..=4),
        retire in prop::collection::vec(arb_ident(), 0..=4),
        div_flags in prop::collection::vec((arb_ident(), 0_u8..10_u8), 0..=8),
    ) {
        let all_kinds = [
            DivergenceKind::MissingRemote,
            DivergenceKind::MissingLocal,
            DivergenceKind::ContentMismatch,
            DivergenceKind::DeletedByPolicy,
            DivergenceKind::OutsideScope,
            DivergenceKind::TenantBoundary,
            DivergenceKind::NotAuthorized,
            DivergenceKind::ExpiredRetention,
            DivergenceKind::HeldAtCapacity,
            DivergenceKind::LinkDenied,
        ];
        let divergence: Vec<Divergence> = div_flags
            .into_iter()
            .map(|(record_id, idx)| Divergence {
                record_id,
                kind: all_kinds[usize::from(idx)],
            })
            .collect();

        let expected_pending = push_c.len() + push_t.len() + pull_c.len() + pull_t.len() + retire.len();
        let plan = ExchangePlan {
            push_content: push_c,
            push_tombstones: push_t,
            pull_content: pull_c,
            pull_tombstones: pull_t,
            retire_local: retire,
            divergence,
        };

        prop_assert_eq!(plan.pending_transfer_count(), expected_pending);
        prop_assert_eq!(plan.is_empty(), expected_pending == 0);
        prop_assert_eq!(plan.has_pending_transfer(), expected_pending > 0);
        prop_assert_eq!(
            plan.tolerated_divergence_count() + plan.actionable_divergence_count(),
            plan.divergence.len()
        );
        prop_assert_eq!(
            plan.converged(),
            expected_pending == 0 && plan.actionable_divergence_count() == 0
        );
    }
}

#[test]
fn enum_labels_and_display_contracts() {
    assert_eq!(ObjectKind::Content.as_str(), "content");
    assert_eq!(ObjectKind::Tombstone.as_str(), "tombstone");

    let exclusions = [
        Exclusion::OutsideScope,
        Exclusion::TenantBoundary,
        Exclusion::NotAuthorized,
        Exclusion::DeletedByPolicy,
        Exclusion::ExpiredRetention,
    ];
    let mut excl_labels = HashSet::new();
    for ex in exclusions {
        assert!(excl_labels.insert(ex.as_str()));
        assert!(!format!("{ex}").is_empty());
        assert_eq!(ex.as_str(), ex.divergence_kind().as_str());
    }
    assert_eq!(excl_labels.len(), 5);

    let kinds = [
        DivergenceKind::MissingRemote,
        DivergenceKind::MissingLocal,
        DivergenceKind::ContentMismatch,
        DivergenceKind::DeletedByPolicy,
        DivergenceKind::OutsideScope,
        DivergenceKind::TenantBoundary,
        DivergenceKind::NotAuthorized,
        DivergenceKind::ExpiredRetention,
        DivergenceKind::HeldAtCapacity,
        DivergenceKind::LinkDenied,
    ];
    let mut kind_labels = HashSet::new();
    for kind in kinds {
        assert!(kind_labels.insert(kind.as_str()));
        assert!(!format!("{kind}").is_empty());
    }
    assert_eq!(kind_labels.len(), 10);
}
