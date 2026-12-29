//! Property-based tests for [`id_worlds::world::spill_gate`] and
//! [`id_worlds::world_session`] angular-rate tilt samples (`src/world_session/tilt.rs`)
//! (Wave 61 audit, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::residency::{
    Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
use id_worlds::world_session::{AngularRateSample, AngularRateSampleError};
use proptest::prelude::*;

struct TestVerifier {
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for TestVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
    }

    fn revoked(&self, evidence: &Evidence) -> bool {
        self.revoked_serial.as_deref() == Some(evidence.serial.as_str())
    }
}

fn mk_evidence(resource: &str, plane: Plane, jurisdiction: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: format!("{resource}-1"),
        signature: vec![1],
    }
}

fn eu_scope() -> Scope {
    let mut policy = Policy::new(["operator-ca".to_owned()])
        .allow(Plane::Processing, &["eu"], &["spill-eu"])
        .allow(Plane::Storage, &["eu"], &["journal-eu"])
        .trust_evidence_source(Plane::Processing, "provider-control-plane")
        .trust_evidence_source(Plane::Storage, "provider-control-plane");
    // The spill path presents Processing + Storage hops only; the
    // fail-closed default policy requires all four planes, so scope the
    // required set to the planes under test (production's own residency
    // tests set `required` the same way).
    policy.required = [Plane::Processing, Plane::Storage].into_iter().collect();
    Scope::Scoped(policy)
}

fn granted_lease(holder: &str, expires_at_ms: u64, grant_pos: u64) -> WriteLease {
    let mut lease = WriteLease::bootstrap();
    lease
        .apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "handoff", 1)
        .unwrap();
    lease
        .apply_grant(holder, 2, Some(expires_at_ms), grant_pos)
        .unwrap();
    lease
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn angular_rate_sample_accepts_finite_axes_and_preserves_exact_values(
        x in -1.0e6_f64..=1.0e6_f64,
        y in -1.0e6_f64..=1.0e6_f64,
        z in -1.0e6_f64..=1.0e6_f64,
        elapsed_us in any::<u64>(),
    ) {
        let sample = AngularRateSample::new(x, y, z, elapsed_us).expect("finite axes must succeed");
        prop_assert_eq!(sample.x_rad_s().to_bits(), x.to_bits());
        prop_assert_eq!(sample.y_rad_s().to_bits(), y.to_bits());
        prop_assert_eq!(sample.z_rad_s().to_bits(), z.to_bits());
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);
    }

    #[test]
    fn angular_rate_sample_rejects_any_non_finite_axis(
        x in -100.0_f64..=100.0_f64,
        y in -100.0_f64..=100.0_f64,
        z in -100.0_f64..=100.0_f64,
        elapsed_us in any::<u64>(),
        bad_kind in 0u8..3,
        axis_mask in 1u8..=7,
    ) {
        let bad = match bad_kind {
            0 => f64::NAN,
            1 => f64::INFINITY,
            _ => f64::NEG_INFINITY,
        };
        let rx = if (axis_mask & 1) != 0 { bad } else { x };
        let ry = if (axis_mask & 2) != 0 { bad } else { y };
        let rz = if (axis_mask & 4) != 0 { bad } else { z };
        let err = AngularRateSample::new(rx, ry, rz, elapsed_us).unwrap_err();
        prop_assert_eq!(err, AngularRateSampleError::NonFiniteRate);
        prop_assert!(!err.to_string().is_empty());
    }

    #[test]
    fn spill_gate_unscoped_enforces_single_writer_lease_and_replay_barrier(
        now_s in 1_000u64..=10_000_000,
        grant_pos in 2u64..=500,
        replayed_pos in 0u64..=600,
        wrong_holder in any::<bool>(),
        stale_epoch in any::<bool>(),
        expired in any::<bool>(),
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let expires_at_ms = if expired {
            now_ms.saturating_sub(1)
        } else {
            now_ms.saturating_add(60_000)
        };
        let lease = granted_lease("spill-eu", expires_at_ms, grant_pos);
        let caller = if wrong_holder { "other-host" } else { "spill-eu" };
        let epoch = if stale_epoch { 1 } else { 2 };
        let verifier = TestVerifier {
            revoked_serial: None,
        };

        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            caller,
            epoch,
            replayed_pos,
            now_s,
            now_ms,
            &verifier,
        );

        prop_assert_eq!(decision.is_allow(), !decision.is_deny());
        prop_assert!(!decision.has_residency_denial());

        let lease_ok = !wrong_holder && !stale_epoch && !expired;
        if !lease_ok {
            prop_assert!(decision.is_deny());
            prop_assert!(decision.has_lease_denial());
            prop_assert!(!decision.has_replay_pending());
        } else if replayed_pos < grant_pos {
            prop_assert!(decision.is_deny());
            prop_assert!(decision.has_replay_pending());
            prop_assert!(!decision.has_lease_denial());
            prop_assert_eq!(
                decision.denial_reasons(),
                &[SpillDeny::ReplayPending {
                    replayed_position: replayed_pos,
                    required_position: grant_pos,
                }]
            );
            prop_assert_eq!(
                decision.denial_reasons()[0].replay_lag(),
                Some(grant_pos - replayed_pos)
            );
        } else {
            prop_assert_eq!(decision.clone(), SpillDecision::Allow);
            prop_assert!(decision.denial_reasons().is_empty());
        }
    }

    #[test]
    fn spill_gate_scoped_aggregates_residency_and_lease_denials(
        now_s in 1_000u64..=10_000_000,
        revoke_processing in any::<bool>(),
        wrong_holder in any::<bool>(),
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let scope = eu_scope();
        let proc_ev = mk_evidence("spill-eu", Plane::Processing, "eu", now_s + 3_600);
        let stor_ev = mk_evidence("journal-eu", Plane::Storage, "eu", now_s + 3_600);
        let hops = [
            Hop {
                plane: Plane::Processing,
                resource: ResourceId("spill-eu".to_owned()),
                evidence: Some(&proc_ev),
            },
            Hop {
                plane: Plane::Storage,
                resource: ResourceId("journal-eu".to_owned()),
                evidence: Some(&stor_ev),
            },
        ];
        let verifier = TestVerifier {
            revoked_serial: revoke_processing.then(|| proc_ev.serial.clone()),
        };
        let lease = granted_lease("spill-eu", now_ms + 60_000, 10);
        let caller = if wrong_holder { "intruder" } else { "spill-eu" };

        let decision = evaluate_spill(
            &scope,
            &hops,
            &lease,
            caller,
            2,
            10,
            now_s,
            now_ms,
            &verifier,
        );

        prop_assert_eq!(decision.has_residency_denial(), revoke_processing);
        prop_assert_eq!(decision.has_lease_denial(), wrong_holder);
        prop_assert_eq!(decision.is_allow(), !revoke_processing && !wrong_holder);
        if revoke_processing && wrong_holder {
            prop_assert_eq!(decision.denial_reasons().len(), 2);
        }
    }

    #[test]
    fn dispatch_spill_invokes_sender_iff_allowed(
        payload in prop::collection::vec(any::<u8>(), 0..256),
        allow in any::<bool>(),
    ) {
        let decision = if allow {
            SpillDecision::Allow
        } else {
            SpillDecision::Deny(vec![SpillDeny::ReplayPending {
                replayed_position: 3,
                required_position: 9,
            }])
        };
        let mut delivered: Option<Vec<u8>> = None;
        let result = dispatch_spill(&decision, &payload, |bytes| {
            delivered = Some(bytes.to_vec());
        });

        if allow {
            prop_assert_eq!(result, Ok(()));
            prop_assert_eq!(delivered, Some(payload));
        } else {
            prop_assert_eq!(delivered, None);
            prop_assert_eq!(
                result,
                Err(vec![SpillDeny::ReplayPending {
                    replayed_position: 3,
                    required_position: 9,
                }])
            );
        }
    }
}
