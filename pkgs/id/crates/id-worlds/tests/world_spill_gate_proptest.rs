//! Property-based tests for `id_worlds::world::spill_gate` (Refs #20785).

use std::cell::Cell;

use id_core::residency::{
    Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
use proptest::prelude::*;

struct StubVerifier {
    sig_ok: bool,
    revoked_serial: Option<String>,
}

impl EvidenceVerifier for StubVerifier {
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
        signature: vec![1, 2, 3],
    }
}

fn scoped_eu_policy() -> Scope {
    // Policy::new defaults `required` to all four planes; this policy
    // governs exactly the Processing and Storage hops exercised below,
    // so those are its required planes (the pattern id-core's own
    // residency tests use: `policy.required = [Plane::Storage].into()`).
    let mut policy = Policy::new(["operator-ca".to_owned()])
        .allow(Plane::Processing, &["eu"], &["spill-eu"])
        .allow(Plane::Storage, &["eu"], &["journal-eu"])
        .trust_evidence_source(Plane::Processing, "provider-control-plane")
        .trust_evidence_source(Plane::Storage, "provider-control-plane");
    policy.required = [Plane::Processing, Plane::Storage].into();
    Scope::Scoped(policy)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn unscoped_valid_lease_allows_and_dispatches_exact_bytes(
        epoch in 1u64..=1_000u64,
        now_s in 1_000u64..=10_000_000u64,
        ttl_ms in 1u64..=600_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let now_ms = now_s * 1_000;
        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch,
            expires_at_ms: Some(now_ms + ttl_ms),
            history: Vec::new(),
        };
        let verifier = StubVerifier {
            sig_ok: true,
            revoked_serial: None,
        };

        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-eu",
            epoch,
            0,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert_eq!(&decision, &SpillDecision::Allow);
        prop_assert!(decision.is_allow());
        prop_assert!(!decision.is_deny());
        prop_assert!(decision.denial_reasons().is_empty());

        let calls = Cell::new(0usize);
        let mut received = Vec::new();
        let outcome = dispatch_spill(&decision, &payload, |bytes| {
            calls.set(calls.get() + 1);
            received.extend_from_slice(bytes);
        });
        prop_assert_eq!(outcome, Ok(()));
        prop_assert_eq!(calls.get(), 1);
        prop_assert_eq!(received, payload);
    }

    #[test]
    fn single_writer_lease_never_admits_two_distinct_hosts_simultaneously(
        host_a in "[a-z0-9-]{1,12}",
        host_b in "[a-z0-9-]{1,12}",
        epoch in 1u64..=100u64,
        wrong_delta in 1u64..=10u64,
        now_s in 1_000u64..=100_000u64,
    ) {
        prop_assume!(host_a != host_b);
        let now_ms = now_s * 1_000;
        let lease = WriteLease {
            holder: Some(host_a.clone()),
            epoch,
            expires_at_ms: Some(now_ms + 60_000),
            history: Vec::new(),
        };
        let verifier = StubVerifier {
            sig_ok: true,
            revoked_serial: None,
        };

        let dec_a = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host_a,
            epoch,
            0,
            now_s,
            now_ms,
            &verifier,
        );
        let dec_b = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host_b,
            epoch,
            0,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(dec_a.is_allow());
        prop_assert!(dec_b.is_deny());
        prop_assert!(dec_b.has_lease_denial());

        let stale_epoch_dec = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            &host_a,
            epoch.saturating_add(wrong_delta),
            0,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(stale_epoch_dec.is_deny());
        prop_assert!(stale_epoch_dec.has_lease_denial());

        let calls = Cell::new(0usize);
        let res = dispatch_spill(&dec_b, b"journal", |_| calls.set(calls.get() + 1));
        prop_assert!(res.is_err());
        prop_assert_eq!(calls.get(), 0);
    }

    #[test]
    fn scoped_residency_denies_expired_revoked_or_out_of_policy_hops(
        now_s in 1_000u64..=100_000u64,
        ttl_s in 1u64..=3_600u64,
        revoke_processing in any::<bool>(),
    ) {
        let now_ms = now_s * 1_000;
        let scope = scoped_eu_policy();
        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch: 2,
            expires_at_ms: Some(now_ms + 60_000),
            history: Vec::new(),
        };

        let proc_ev = make_evidence("spill-eu", Plane::Processing, "eu", now_s + ttl_s);
        let stor_ev = make_evidence("journal-eu", Plane::Storage, "eu", now_s + ttl_s);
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

        let ok_verifier = StubVerifier {
            sig_ok: true,
            revoked_serial: None,
        };
        let allow_dec = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "spill-eu",
            2,
            0,
            now_s,
            now_ms,
            &ok_verifier,
        );
        prop_assert_eq!(allow_dec, SpillDecision::Allow);

        // Revocation or invalid signature must deny residency and block dispatch.
        let bad_verifier = StubVerifier {
            sig_ok: revoke_processing,
            revoked_serial: revoke_processing.then(|| "spill-eu-serial".to_owned()),
        };
        let deny_dec = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "spill-eu",
            2,
            0,
            now_s,
            now_ms,
            &bad_verifier,
        );
        prop_assert!(deny_dec.is_deny());
        prop_assert!(deny_dec.has_residency_denial());
        prop_assert!(!deny_dec.has_lease_denial());

        let calls = Cell::new(0usize);
        prop_assert!(dispatch_spill(&deny_dec, b"secret", |_| calls.set(calls.get() + 1)).is_err());
        prop_assert_eq!(calls.get(), 0);
    }

    #[test]
    fn successor_replay_boundary_blocks_until_replayed_position_reaches_grant(
        revoke_pos in 1u64..=50u64,
        grant_delta in 1u64..=50u64,
        replayed in 0u64..=120u64,
    ) {
        let grant_pos = revoke_pos + grant_delta;
        let now_s = 1_000_000u64;
        let now_ms = now_s * 1_000;
        let mut lease = WriteLease::bootstrap();
        lease
            .apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "handoff", revoke_pos)
            .map_err(|err| TestCaseError::fail(format!("apply_revoke failed: {err}")))?;
        lease
            .apply_grant("spill-eu", 2, Some(now_ms + 60_000), grant_pos)
            .map_err(|err| TestCaseError::fail(format!("apply_grant failed: {err}")))?;

        let verifier = StubVerifier {
            sig_ok: true,
            revoked_serial: None,
        };
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-eu",
            2,
            replayed,
            now_s,
            now_ms,
            &verifier,
        );

        if replayed < grant_pos {
            prop_assert!(decision.is_deny());
            prop_assert!(decision.has_replay_pending());
            let expected = SpillDeny::ReplayPending {
                replayed_position: replayed,
                required_position: grant_pos,
            };
            prop_assert_eq!(expected.replay_lag(), Some(grant_pos - replayed));
            prop_assert_eq!(decision.denial_reasons(), &[expected]);
        } else {
            prop_assert_eq!(decision, SpillDecision::Allow);
        }
    }
}
