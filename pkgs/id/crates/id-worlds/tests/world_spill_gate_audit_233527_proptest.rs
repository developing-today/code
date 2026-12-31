//! Property-based audit tests for `id_worlds::world::spill_gate`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/spill_gate.rs`.
//! Run: `gemini-id-worlds-audit-20261229-233527` (Refs #20785).

use std::cell::Cell;

use id_core::residency::{
    Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::{
    LeaseTransitionKind, WriteLease, WriteLeaseHistory, WriteLeaseTransition,
};
use proptest::prelude::*;

struct AuditVerifier {
    sig_ok: bool,
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for AuditVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        self.sig_ok
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn make_evidence(resource: &str, plane: Plane, jurisdiction: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: format!("{resource}-serial"),
        signature: vec![7, 8, 9],
    }
}

fn scoped_eu_policy() -> Scope {
    let mut policy = Policy::new(["operator-ca".to_owned()])
        .allow(Plane::Processing, &["eu"], &["spill-eu"])
        .allow(Plane::Storage, &["eu"], &["journal-eu"])
        .trust_evidence_source(Plane::Processing, "provider-control-plane")
        .trust_evidence_source(Plane::Storage, "provider-control-plane");
    policy.required = [Plane::Processing, Plane::Storage].into();
    Scope::Scoped(policy)
}

fn make_transition(
    kind: LeaseTransitionKind,
    holder: &str,
    epoch: u64,
    expires_at_ms: Option<u64>,
    position: u64,
) -> WriteLeaseHistory {
    WriteLeaseHistory::Transition(WriteLeaseTransition {
        kind,
        from: None,
        to: Some(holder.to_owned()),
        epoch,
        expires_at_ms,
        reason: None,
        position,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_replay_boundary_tracks_latest_grant_or_handoff_and_ignores_renewals(
        epoch in 2u64..=500u64,
        boundary_pos in 1u64..=10_000u64,
        renew_delta in 1u64..=5_000u64,
        lag in 1u64..=10_000u64,
        use_handoff in any::<bool>(),
        now_s in 1_000u64..=1_000_000u64,
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let expiry_ms = now_ms.saturating_add(60_000);
        let renew_pos = boundary_pos.saturating_add(renew_delta);
        let prior_epoch_pos = renew_pos.saturating_add(100);
        let kind = if use_handoff {
            LeaseTransitionKind::HandedOff
        } else {
            LeaseTransitionKind::Granted
        };

        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch,
            expires_at_ms: Some(expiry_ms),
            history: vec![
                make_transition(
                    LeaseTransitionKind::Granted,
                    "spill-eu",
                    epoch.saturating_sub(1),
                    Some(expiry_ms),
                    prior_epoch_pos,
                ),
                make_transition(kind, "spill-eu", epoch, Some(expiry_ms), boundary_pos),
                make_transition(
                    LeaseTransitionKind::Renewed,
                    "spill-eu",
                    epoch,
                    Some(expiry_ms),
                    renew_pos,
                ),
            ],
        };
        let verifier = AuditVerifier {
            sig_ok: true,
            revoked_serial: None,
        };

        // Cursor strictly below the current epoch's grant/handoff boundary is denied.
        let behind_pos = boundary_pos.saturating_sub(lag.min(boundary_pos));
        let denied = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-eu",
            epoch,
            behind_pos,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(denied.is_deny());
        prop_assert!(denied.has_replay_pending());
        prop_assert!(!denied.has_residency_denial());
        prop_assert!(!denied.has_lease_denial());
        prop_assert_eq!(
            denied.denial_reasons(),
            &[SpillDeny::ReplayPending {
                replayed_position: behind_pos,
                required_position: boundary_pos,
            }]
        );
        prop_assert_eq!(
            denied.denial_reasons()[0].replay_lag(),
            Some(boundary_pos.saturating_sub(behind_pos))
        );

        // Cursor at exactly boundary_pos (still below renew_pos and prior_epoch_pos) is allowed.
        let allowed = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-eu",
            epoch,
            boundary_pos,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert_eq!(allowed, SpillDecision::Allow);
    }

    #[test]
    fn prop_multi_gate_denial_accumulates_residency_and_admission_without_dispatch(
        epoch in 2u64..=200u64,
        boundary_pos in 2u64..=5_000u64,
        now_s in 1_000u64..=1_000_000u64,
        use_stale_epoch in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let expiry_ms = now_ms.saturating_add(60_000);
        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch,
            expires_at_ms: Some(expiry_ms),
            history: vec![make_transition(
                LeaseTransitionKind::Granted,
                "spill-eu",
                epoch,
                Some(expiry_ms),
                boundary_pos,
            )],
        };

        let proc_ev = make_evidence("spill-eu", Plane::Processing, "eu", now_s.saturating_add(300));
        let stor_ev = make_evidence("journal-eu", Plane::Storage, "eu", now_s.saturating_add(300));
        let hops = [
            Hop {
                plane: Plane::Processing,
                resource: proc_ev.resource.clone(),
                evidence: Some(&proc_ev),
            },
            Hop {
                plane: Plane::Storage,
                resource: stor_ev.resource.clone(),
                evidence: Some(&stor_ev),
            },
        ];
        // Invalid signature triggers a Residency denial.
        let verifier = AuditVerifier {
            sig_ok: false,
            revoked_serial: None,
        };

        let presented_epoch = if use_stale_epoch {
            epoch.saturating_sub(1)
        } else {
            epoch
        };
        let replayed_pos = if use_stale_epoch {
            boundary_pos
        } else {
            boundary_pos.saturating_sub(1)
        };

        let decision = evaluate_spill(
            &scoped_eu_policy(),
            &hops,
            &lease,
            "spill-eu",
            presented_epoch,
            replayed_pos,
            now_s,
            now_ms,
            &verifier,
        );

        prop_assert!(decision.is_deny());
        prop_assert!(decision.has_residency_denial());
        if use_stale_epoch {
            prop_assert!(decision.has_lease_denial());
            prop_assert!(!decision.has_replay_pending());
        } else {
            prop_assert!(decision.has_replay_pending());
            prop_assert!(!decision.has_lease_denial());
        }
        prop_assert_eq!(decision.denial_reasons().len(), 2);

        let calls = Cell::new(0usize);
        let dispatch_res = dispatch_spill(&decision, &payload, |_| {
            calls.set(calls.get().saturating_add(1));
        });
        prop_assert_eq!(calls.get(), 0);
        prop_assert_eq!(dispatch_res, Err(decision.denial_reasons().to_vec()));
    }

    #[test]
    fn prop_scoped_valid_evidence_and_replayed_lease_allows_and_dispatches_once(
        epoch in 1u64..=500u64,
        boundary_pos in 0u64..=5_000u64,
        extra_replayed in 0u64..=5_000u64,
        now_s in 1_000u64..=1_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let expiry_ms = now_ms.saturating_add(60_000);
        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch,
            expires_at_ms: Some(expiry_ms),
            history: vec![make_transition(
                LeaseTransitionKind::HandedOff,
                "spill-eu",
                epoch,
                Some(expiry_ms),
                boundary_pos,
            )],
        };

        let proc_ev = make_evidence("spill-eu", Plane::Processing, "eu", now_s.saturating_add(300));
        let stor_ev = make_evidence("journal-eu", Plane::Storage, "eu", now_s.saturating_add(300));
        let hops = [
            Hop {
                plane: Plane::Processing,
                resource: proc_ev.resource.clone(),
                evidence: Some(&proc_ev),
            },
            Hop {
                plane: Plane::Storage,
                resource: stor_ev.resource.clone(),
                evidence: Some(&stor_ev),
            },
        ];
        let verifier = AuditVerifier {
            sig_ok: true,
            revoked_serial: None,
        };

        let decision = evaluate_spill(
            &scoped_eu_policy(),
            &hops,
            &lease,
            "spill-eu",
            epoch,
            boundary_pos.saturating_add(extra_replayed),
            now_s,
            now_ms,
            &verifier,
        );

        prop_assert!(decision.is_allow());
        prop_assert!(!decision.is_deny());
        prop_assert!(!decision.has_residency_denial());
        prop_assert!(!decision.has_lease_denial());
        prop_assert!(!decision.has_replay_pending());
        prop_assert!(decision.denial_reasons().is_empty());

        let calls = Cell::new(0usize);
        let mut captured = Vec::new();
        let res = dispatch_spill(&decision, &payload, |bytes| {
            calls.set(calls.get().saturating_add(1));
            captured.extend_from_slice(bytes);
        });
        prop_assert_eq!(res, Ok(()));
        prop_assert_eq!(calls.get(), 1);
        prop_assert_eq!(captured, payload);
    }

    #[test]
    fn prop_replay_lag_saturating_sub_and_predicate_exclusivity(
        replayed_position in any::<u64>(),
        required_position in any::<u64>(),
    ) {
        let replay_deny = SpillDeny::ReplayPending {
            replayed_position,
            required_position,
        };
        prop_assert!(replay_deny.is_replay_pending());
        prop_assert!(!replay_deny.is_residency());
        prop_assert!(!replay_deny.is_lease());
        prop_assert_eq!(
            replay_deny.replay_lag(),
            Some(required_position.saturating_sub(replayed_position))
        );

        let residency_deny = SpillDeny::Residency(Vec::new());
        prop_assert!(residency_deny.is_residency());
        prop_assert!(!residency_deny.is_lease());
        prop_assert!(!residency_deny.is_replay_pending());
        prop_assert_eq!(residency_deny.replay_lag(), None);
    }
}

#[test]
fn expired_or_holderless_lease_denies_even_when_unscoped_and_replayed() {
    let verifier = AuditVerifier {
        sig_ok: true,
        revoked_serial: None,
    };
    let now_s = 10_000u64;
    let now_ms = now_s.saturating_mul(1_000);

    let holderless = WriteLease {
        holder: None,
        epoch: 3,
        expires_at_ms: Some(now_ms.saturating_add(30_000)),
        history: Vec::new(),
    };
    let dec_holderless = evaluate_spill(
        &Scope::Unscoped,
        &[],
        &holderless,
        "spill-eu",
        3,
        100,
        now_s,
        now_ms,
        &verifier,
    );
    assert!(dec_holderless.is_deny());
    assert!(dec_holderless.has_lease_denial());
    assert!(!dec_holderless.has_residency_denial());
    assert!(!dec_holderless.has_replay_pending());

    let expired = WriteLease {
        holder: Some("spill-eu".to_owned()),
        epoch: 3,
        expires_at_ms: Some(now_ms),
        history: Vec::new(),
    };
    let dec_expired = evaluate_spill(
        &Scope::Unscoped,
        &[],
        &expired,
        "spill-eu",
        3,
        100,
        now_s,
        now_ms,
        &verifier,
    );
    assert!(dec_expired.is_deny());
    assert!(dec_expired.has_lease_denial());

    let calls = Cell::new(0usize);
    assert!(
        dispatch_spill(&dec_expired, b"journal-bytes", |_| {
            calls.set(calls.get().saturating_add(1));
        })
        .is_err()
    );
    assert_eq!(calls.get(), 0);
}

#[test]
fn unstamped_zero_boundary_allows_zero_replay_position() {
    let verifier = AuditVerifier {
        sig_ok: true,
        revoked_serial: None,
    };
    let now_s = 50_000u64;
    let now_ms = now_s.saturating_mul(1_000);

    let lease = WriteLease {
        holder: Some("spill-eu".to_owned()),
        epoch: 1,
        expires_at_ms: Some(now_ms.saturating_add(30_000)),
        history: vec![make_transition(
            LeaseTransitionKind::Granted,
            "spill-eu",
            1,
            Some(now_ms.saturating_add(30_000)),
            0,
        )],
    };

    let decision = evaluate_spill(
        &Scope::Unscoped,
        &[],
        &lease,
        "spill-eu",
        1,
        0,
        now_s,
        now_ms,
        &verifier,
    );
    assert_eq!(decision, SpillDecision::Allow);
}
