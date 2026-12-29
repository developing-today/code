//! Property-based audit suite for `id-sync` slice B08 (`b08_sync_scope`).
//!
//! Covers exclusion precedence ordering, whitespace-guarded config boundaries,
//! B31 peer-class and gate crossing enforcement, `within_capacity` determinism
//! and tombstone exemption, and `plan_exchange` invariants including
//! permutation invariance, capacity caps, cross-tenant retirement protection,
//! and bidirectional symmetry (Refs #10209).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b08_sync_scope::{
    Crossing, DivergenceKind, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold,
    crossing, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

const SCOPE_OK: &str = "scope-alpha";
const SCOPE_OTHER: &str = "scope-beta";
const DOMAIN_OK: &str = "tenant-one";
const DOMAIN_OTHER: &str = "tenant-two";

fn make_policy(
    class: PeerClass,
    ops: &[Operation],
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
        class,
        operations: ops.iter().copied().collect(),
        relay_granted: false,
        scope: SCOPE_OK.to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn arb_gate() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn arb_record_with_id(id: String) -> impl Strategy<Value = ScopedRecord> {
    (
        prop_oneof![Just(SCOPE_OK), Just(SCOPE_OTHER)],
        prop_oneof![Just(DOMAIN_OK), Just(DOMAIN_OTHER)],
        any::<bool>(),
        0_u64..500,
        prop::option::of(0_u64..700),
        prop::option::of(prop_oneof![Just("dig-a"), Just("dig-b"), Just("dig-c")]),
    )
        .prop_map(
            move |(scope, trust_domain, authorized, admitted_at, expires_at, digest)| {
                ScopedRecord {
                    record_id: id.clone(),
                    scope: scope.to_owned(),
                    trust_domain: trust_domain.to_owned(),
                    authorized,
                    admitted_at,
                    expires_at,
                    digest: digest.map(str::to_owned),
                }
            },
        )
}

fn arb_unique_snapshot(max_len: usize) -> impl Strategy<Value = Vec<ScopedRecord>> {
    prop::collection::btree_set(0_u8..16, 0..=max_len).prop_flat_map(|ids| {
        let strats: Vec<_> = ids
            .into_iter()
            .map(|i| arb_record_with_id(format!("rec-{i:02}")))
            .collect();
        strats
    })
}

proptest! {
    #[test]
    fn prop_exclusion_precedence_and_retention_boundaries(
        same_scope in any::<bool>(),
        same_domain in any::<bool>(),
        authorized in any::<bool>(),
        is_tombstone in any::<bool>(),
        is_content_obj in any::<bool>(),
        admitted_at in 0_u64..1000,
        window in 1_u64..500,
        now in 0_u64..2000,
        explicit_exp in prop::option::of(0_u64..2000),
    ) {
        let config = SyncScopeConfig::new(SCOPE_OK, DOMAIN_OK).with_retention(window);
        let record = ScopedRecord {
            record_id: "r-prec".to_owned(),
            scope: if same_scope { SCOPE_OK } else { SCOPE_OTHER }.to_owned(),
            trust_domain: if same_domain { DOMAIN_OK } else { DOMAIN_OTHER }.to_owned(),
            authorized,
            admitted_at,
            expires_at: explicit_exp,
            digest: if is_tombstone { None } else { Some("d1".to_owned()) },
        };
        let obj = if is_content_obj { ObjectKind::Content } else { ObjectKind::Tombstone };

        let got = exclusion(&record, obj, &config, now);
        let expired = explicit_exp.is_some_and(|at| now >= at)
            || now.saturating_sub(admitted_at) >= window;
        prop_assert_eq!(config.expired(&record, now), expired);

        let expected = if !same_scope {
            Some(Exclusion::OutsideScope)
        } else if !same_domain {
            Some(Exclusion::TenantBoundary)
        } else if !authorized {
            Some(Exclusion::NotAuthorized)
        } else if is_content_obj && is_tombstone {
            Some(Exclusion::DeletedByPolicy)
        } else if expired {
            Some(Exclusion::ExpiredRetention)
        } else {
            None
        };
        prop_assert_eq!(got, expected);

        if let Some(ex) = got {
            prop_assert!(!ex.as_str().is_empty());
            prop_assert!(!ex.to_string().is_empty());
            prop_assert!(!ex.divergence_kind().as_str().is_empty());
        }

        // Blank/whitespace-only scope or trust_domain must always fail closed.
        let blank_scope = SyncScopeConfig::new("   ", DOMAIN_OK);
        prop_assert_eq!(
            exclusion(&record, obj, &blank_scope, now),
            Some(Exclusion::OutsideScope)
        );
        let blank_domain = SyncScopeConfig::new(SCOPE_OK, "\t ");
        let in_scope = ScopedRecord::live("r-ok", SCOPE_OK, DOMAIN_OK, "d", admitted_at);
        prop_assert_eq!(
            exclusion(&in_scope, ObjectKind::Content, &blank_domain, now),
            Some(Exclusion::TenantBoundary)
        );
    }

    #[test]
    fn prop_crossing_enforces_bounds_gate_and_peer_class(
        class in arb_peer_class(),
        direction in arb_direction(),
        gate in arb_gate(),
        has_send in any::<bool>(),
        has_accept in any::<bool>(),
        in_bounds in any::<bool>(),
        now in 100_u64..500,
    ) {
        let config = SyncScopeConfig::new(SCOPE_OK, DOMAIN_OK);
        let record = if in_bounds {
            ScopedRecord::live("r-cross", SCOPE_OK, DOMAIN_OK, "dig", 50)
        } else {
            ScopedRecord::live("r-cross", SCOPE_OTHER, DOMAIN_OK, "dig", 50)
        };

        let mut ops = Vec::new();
        if has_send {
            ops.push(Operation::SendData);
        }
        if has_accept {
            ops.push(Operation::AcceptData);
        }
        let policy = make_policy(class, &ops, Some(0), Some(1000));
        let verdict = crossing(
            &record,
            ObjectKind::Content,
            &config,
            Some(&policy),
            direction,
            &gate,
            now,
        );

        if !in_bounds {
            prop_assert_eq!(
                verdict,
                Crossing::Withhold(Withhold::Excluded(Exclusion::OutsideScope))
            );
            prop_assert!(!verdict.is_cross());
        } else {
            if direction == Direction::Inbound && !gate.passed() {
                prop_assert!(!verdict.is_cross(), "inbound without full gate must never cross");
            }
            if class == PeerClass::Unknown {
                prop_assert!(!verdict.is_cross());
            }
            if class == PeerClass::SendOnly && direction == Direction::Inbound {
                prop_assert!(!verdict.is_cross());
            }
            if class == PeerClass::AcceptSignedFrom && direction == Direction::Outbound {
                prop_assert!(!verdict.is_cross());
            }
            if class == PeerClass::FullyTrusted && direction == Direction::Outbound && has_send {
                prop_assert_eq!(verdict, Crossing::Cross);
            }
            if class == PeerClass::FullyTrusted
                && direction == Direction::Inbound
                && has_accept
                && gate.passed()
            {
                prop_assert_eq!(verdict, Crossing::Cross);
            }
        }

        // Absent policy always denies crossing even for in-bounds records.
        let no_policy = crossing(
            &record,
            ObjectKind::Content,
            &config,
            None,
            direction,
            &gate,
            now,
        );
        prop_assert!(!no_policy.is_cross());
    }

    #[test]
    fn prop_within_capacity_orders_oldest_first_and_exempts_tombstones(
        records in arb_unique_snapshot(12),
        capacity in 0_usize..10,
        now in 0_u64..700,
    ) {
        let config = SyncScopeConfig::new(SCOPE_OK, DOMAIN_OK).with_capacity(capacity);
        let (kept, held_back) = within_capacity(&records, &config, now);

        prop_assert!(kept.len() <= capacity);

        let kept_ids: BTreeSet<&str> = kept.iter().map(|r| r.record_id.as_str()).collect();
        let held_ids: BTreeSet<&str> = held_back.iter().map(String::as_str).collect();
        prop_assert!(kept_ids.is_disjoint(&held_ids));

        // Kept records are sorted by (admitted_at, record_id) and never tombstones.
        for r in &kept {
            prop_assert!(!r.is_tombstone());
            prop_assert!(exclusion(r, ObjectKind::Content, &config, now).is_none());
        }
        for pair in kept.windows(2) {
            let lhs = (pair[0].admitted_at, pair[0].record_id.as_str());
            let rhs = (pair[1].admitted_at, pair[1].record_id.as_str());
            prop_assert!(lhs < rhs);
        }

        // Every eligible live record is in either kept or held_back, and nothing else is.
        let eligible: BTreeMap<&str, &ScopedRecord> = records
            .iter()
            .filter(|r| !r.is_tombstone() && exclusion(r, ObjectKind::Content, &config, now).is_none())
            .map(|r| (r.record_id.as_str(), r))
            .collect();
        prop_assert_eq!(kept.len() + held_back.len(), eligible.len());

        if let Some(last_kept) = kept.last() {
            let last_key = (last_kept.admitted_at, last_kept.record_id.as_str());
            for held_id in &held_back {
                if let Some(held_rec) = eligible.get(held_id.as_str()) {
                    let held_key = (held_rec.admitted_at, held_rec.record_id.as_str());
                    prop_assert!(last_key < held_key);
                } else {
                    prop_assert!(false, "held_back id must be an eligible live record");
                }
            }
        }
    }

    #[test]
    fn prop_plan_exchange_invariants_and_permutation_independence(
        local in arb_unique_snapshot(10),
        remote in arb_unique_snapshot(10),
        capacity in 0_usize..8,
        now in 0_u64..700,
    ) {
        let config = SyncScopeConfig::new(SCOPE_OK, DOMAIN_OK).with_capacity(capacity);
        let policy = make_policy(
            PeerClass::FullyTrusted,
            &[Operation::SendData, Operation::AcceptData],
            None,
            None,
        );
        let gate = GateEvidence::all_pass();

        let plan = plan_exchange(&config, &local, &remote, Some(&policy), &gate, now);

        // Reversing input slices with unique IDs must yield the exact same plan.
        let local_rev: Vec<ScopedRecord> = local.iter().rev().cloned().collect();
        let remote_rev: Vec<ScopedRecord> = remote.iter().rev().cloned().collect();
        let plan_rev = plan_exchange(&config, &local_rev, &remote_rev, Some(&policy), &gate, now);
        prop_assert_eq!(&plan, &plan_rev);

        // All output vectors are sorted.
        prop_assert!(plan.push_content.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(plan.push_tombstones.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(plan.pull_content.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(plan.pull_tombstones.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(plan.retire_local.windows(2).all(|w| w[0] < w[1]));

        // Counter consistency.
        let expected_pending = plan.push_content.len()
            + plan.push_tombstones.len()
            + plan.pull_content.len()
            + plan.pull_tombstones.len()
            + plan.retire_local.len();
        prop_assert_eq!(plan.pending_transfer_count(), expected_pending);
        prop_assert_eq!(plan.is_empty(), expected_pending == 0);
        prop_assert_eq!(plan.has_pending_transfer(), expected_pending > 0);
        prop_assert_eq!(
            plan.tolerated_divergence_count() + plan.actionable_divergence_count(),
            plan.divergence.len()
        );
        prop_assert_eq!(
            plan.converged(),
            plan.is_empty() && plan.actionable_divergence_count() == 0
        );

        // Capacity limits are respected on both sides.
        let local_remaining = capacity.saturating_sub(within_capacity(&local, &config, now).0.len());
        let remote_remaining = capacity.saturating_sub(within_capacity(&remote, &config, now).0.len());
        prop_assert!(plan.pull_content.len() <= local_remaining);
        prop_assert!(plan.push_content.len() <= remote_remaining);

        // No out-of-bounds local record may ever be retired by a remote tombstone.
        let local_map: BTreeMap<&str, &ScopedRecord> = local
            .iter()
            .map(|r| (r.record_id.as_str(), r))
            .collect();
        for id in &plan.retire_local {
            if let Some(lrec) = local_map.get(id.as_str()) {
                prop_assert!(
                    exclusion(lrec, ObjectKind::Content, &config, now).is_none(),
                    "out-of-bounds local record must never be retired"
                );
            } else {
                prop_assert!(false, "retire_local id must exist locally");
            }
        }
    }

    #[test]
    fn prop_plan_exchange_symmetry_under_bidirectional_policy(
        local in arb_unique_snapshot(8),
        remote in arb_unique_snapshot(8),
        capacity in 0_usize..8,
        now in 0_u64..700,
    ) {
        let config = SyncScopeConfig::new(SCOPE_OK, DOMAIN_OK).with_capacity(capacity);
        let policy = make_policy(
            PeerClass::FullyTrusted,
            &[Operation::SendData, Operation::AcceptData],
            None,
            None,
        );
        let gate = GateEvidence::all_pass();

        let fwd = plan_exchange(&config, &local, &remote, Some(&policy), &gate, now);
        let rev = plan_exchange(&config, &remote, &local, Some(&policy), &gate, now);

        prop_assert_eq!(&fwd.push_content, &rev.pull_content);
        prop_assert_eq!(&fwd.pull_content, &rev.push_content);

        // ContentMismatch is symmetric across swapped snapshots.
        let fwd_mismatches: BTreeSet<&str> = fwd
            .divergence
            .iter()
            .filter(|d| d.kind == DivergenceKind::ContentMismatch)
            .map(|d| d.record_id.as_str())
            .collect();
        let rev_mismatches: BTreeSet<&str> = rev
            .divergence
            .iter()
            .filter(|d| d.kind == DivergenceKind::ContentMismatch)
            .map(|d| d.record_id.as_str())
            .collect();
        prop_assert_eq!(fwd_mismatches, rev_mismatches);

        // Self-exchange with identical snapshots never schedules transfers or content mismatches.
        let self_plan = plan_exchange(&config, &local, &local, Some(&policy), &gate, now);
        prop_assert!(self_plan.is_empty());
        prop_assert!(self_plan.converged());
    }
}
