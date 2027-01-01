//! Property-based tests for `id_worlds::world::spill_gate` residency,
//! single-writer lease, replay-lag, and dispatch invariants (Refs #20785).

use id_core::residency::{
    Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_worlds::world::WriteLease;
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use proptest::prelude::*;

struct StaticVerifier {
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for StaticVerifier {
    fn signature_valid(&self, _evidence: &Evidence) -> bool {
        true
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
        signature: vec![1, 2, 3],
    }
}

fn eu_scope() -> Scope {
    let policy = Policy::new(["operator-ca".to_owned()])
        .allow(Plane::Processing, &["eu"], &["spill-eu"])
        .allow(Plane::Storage, &["eu"], &["journal-eu"])
        .allow(Plane::Transport, &["eu"], &["relay-eu"])
        .allow(Plane::Metadata, &["eu"], &["telemetry-eu"])
        .trust_evidence_source(Plane::Processing, "provider-control-plane")
        .trust_evidence_source(Plane::Storage, "provider-control-plane")
        .trust_evidence_source(Plane::Transport, "provider-control-plane")
        .trust_evidence_source(Plane::Metadata, "provider-control-plane");
    Scope::Scoped(policy)
}

fn eu_evidence(expires_at: u64) -> Vec<(Evidence, Plane, &'static str)> {
    vec![
        (
            make_evidence("spill-eu", Plane::Processing, "eu", expires_at),
            Plane::Processing,
            "spill-eu",
        ),
        (
            make_evidence("journal-eu", Plane::Storage, "eu", expires_at),
            Plane::Storage,
            "journal-eu",
        ),
        (
            make_evidence("relay-eu", Plane::Transport, "eu", expires_at),
            Plane::Transport,
            "relay-eu",
        ),
        (
            make_evidence("telemetry-eu", Plane::Metadata, "eu", expires_at),
            Plane::Metadata,
            "telemetry-eu",
        ),
    ]
}

fn to_hops<'a>(items: &'a [(Evidence, Plane, &'static str)]) -> Vec<Hop<'a>> {
    items
        .iter()
        .map(|(ev, plane, resource)| Hop {
            plane: *plane,
            resource: ResourceId((*resource).to_owned()),
            evidence: Some(ev),
        })
        .collect()
}

proptest! {
    #[test]
    fn spill_deny_replay_lag_and_decision_predicates_are_exact(
        replayed_position in any::<u64>(),
        required_position in any::<u64>(),
    ) {
        let deny = SpillDeny::ReplayPending {
            replayed_position,
            required_position,
        };
        prop_assert!(deny.is_replay_pending());
        prop_assert!(!deny.is_residency());
        prop_assert!(!deny.is_lease());
        prop_assert_eq!(
            deny.replay_lag(),
            Some(required_position.saturating_sub(replayed_position))
        );

        let allow = SpillDecision::Allow;
        prop_assert!(allow.is_allow());
        prop_assert!(!allow.is_deny());
        prop_assert!(allow.denial_reasons().is_empty());
        prop_assert!(!allow.has_residency_denial());
        prop_assert!(!allow.has_lease_denial());
        prop_assert!(!allow.has_replay_pending());

        let denied = SpillDecision::Deny(vec![deny.clone()]);
        prop_assert!(denied.is_deny());
        prop_assert!(!denied.is_allow());
        prop_assert_eq!(denied.denial_reasons(), &[deny]);
        prop_assert!(!denied.has_residency_denial());
        prop_assert!(!denied.has_lease_denial());
        prop_assert!(denied.has_replay_pending());
    }

    #[test]
    fn evaluate_and_dispatch_spill_enforce_residency_and_single_writer_lease(
        now_s in 1_000u64..=1_000_000,
        ttl_s in 1u64..=3600,
        epoch in 1u64..=1000,
        replayed_position in 0u64..=10_000,
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let scope = eu_scope();
        let now_ms = now_s.saturating_mul(1000);
        let expires_s = now_s.saturating_add(ttl_s);
        let expires_ms = expires_s.saturating_mul(1000);
        let evs = eu_evidence(expires_s);
        let hops = to_hops(&evs);
        let verifier = StaticVerifier {
            revoked_serial: None,
        };
        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch,
            expires_at_ms: Some(expires_ms),
            history: Vec::new(),
        };

        // Valid residency + valid lease -> Allow and send called exactly once.
        let ok_decision = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "spill-eu",
            epoch,
            replayed_position,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert_eq!(&ok_decision, &SpillDecision::Allow);

        let mut sent_payload: Option<Vec<u8>> = None;
        let dispatch_ok = dispatch_spill(&ok_decision, &payload, |bytes| {
            sent_payload = Some(bytes.to_vec());
        });
        prop_assert!(dispatch_ok.is_ok());
        prop_assert_eq!(sent_payload, Some(payload.clone()));

        // Wrong holder -> Lease denial and send is never called.
        let wrong_holder = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "other-host",
            epoch,
            replayed_position,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(wrong_holder.is_deny());
        prop_assert!(wrong_holder.has_lease_denial());
        prop_assert!(!wrong_holder.has_residency_denial());
        let mut called_on_deny = false;
        let dispatch_err = dispatch_spill(&wrong_holder, &payload, |_| {
            called_on_deny = true;
        });
        prop_assert!(dispatch_err.is_err());
        prop_assert!(!called_on_deny);

        // Stale epoch -> Lease denial.
        let stale_epoch = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "spill-eu",
            epoch.saturating_add(1),
            replayed_position,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(stale_epoch.has_lease_denial());

        // Revoked evidence -> Residency denial.
        let revoking = StaticVerifier {
            revoked_serial: Some("spill-eu-serial".to_owned()),
        };
        let revoked_decision = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "spill-eu",
            epoch,
            replayed_position,
            now_s,
            now_ms,
            &revoking,
        );
        prop_assert!(revoked_decision.is_deny());
        prop_assert!(revoked_decision.has_residency_denial());
        prop_assert!(!revoked_decision.has_lease_denial());
    }

    #[test]
    fn unscoped_spill_still_enforces_single_writer_lease(
        now_s in 1_000u64..=1_000_000,
        ttl_s in 1u64..=3600,
        epoch in 1u64..=500,
        replayed_position in 0u64..=10_000,
    ) {
        let now_ms = now_s.saturating_mul(1000);
        let expires_ms = now_s.saturating_add(ttl_s).saturating_mul(1000);
        let verifier = StaticVerifier {
            revoked_serial: None,
        };
        let lease = WriteLease {
            holder: Some("spill-node".to_owned()),
            epoch,
            expires_at_ms: Some(expires_ms),
            history: Vec::new(),
        };

        let allowed = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-node",
            epoch,
            replayed_position,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert_eq!(allowed, SpillDecision::Allow);

        let expired = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-node",
            epoch,
            replayed_position,
            now_s,
            expires_ms.saturating_add(1),
            &verifier,
        );
        prop_assert!(expired.is_deny());
        prop_assert!(expired.has_lease_denial());
        prop_assert!(!expired.has_residency_denial());
    }
}
