//! Property-based tests for `world_cache_pins` (`PinLedger`) and
//! `world::spill_gate` (`evaluate_spill`, `dispatch_spill`).
//!
//! Refs #20785.

use std::collections::BTreeSet;

use id_core::residency::{
    Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::{DO_WRITE_LEASE_HOLDER, WriteLease};
use id_worlds::world_cache_pins::{DEFAULT_PIN_GRACE_SECS, PinLedger, PinRefusal};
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
        issuer: "operator-ca".to_string(),
        resource: ResourceId(resource.to_string()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_string()),
        source: "provider-control-plane".to_string(),
        expires_at,
        serial: format!("{resource}-serial-1"),
        signature: vec![1, 2, 3],
    }
}

fn eu_scoped_policy() -> Scope {
    let policy = Policy::new(["operator-ca".to_string()])
        .allow(Plane::Processing, &["eu"], &["spill-eu"])
        .allow(Plane::Storage, &["eu"], &["journal-eu"])
        .trust_evidence_source(Plane::Processing, "provider-control-plane")
        .trust_evidence_source(Plane::Storage, "provider-control-plane");
    Scope::Scoped(policy)
}

proptest! {
    #[test]
    fn pin_ledger_enforces_quota_term_and_exclusive_ownership(
        quota in 1_u64..10_000,
        first_bytes in 1_u64..10_000,
        second_bytes in 1_u64..10_000,
        now in 1_000_u64..1_000_000,
        term_delta in 0_u64..50_000,
        grace in 0_u64..100_000,
    ) {
        let mut ledger = PinLedger::new(grace);
        // Unconfigured pinner has no quota.
        prop_assert_eq!(
            ledger.pin("alice", "k1", 1, now.saturating_add(10), now),
            Err(PinRefusal::NoQuota)
        );
        // Term in the past is rejected before quota lookup.
        prop_assert_eq!(
            ledger.pin("alice", "k1", 1, now.saturating_sub(1), now),
            Err(PinRefusal::TermInPast)
        );

        let demoted = ledger.set_quota("alice", quota);
        prop_assert!(demoted.is_empty());
        ledger.set_quota("bob", quota.saturating_add(second_bytes));

        let until = now.saturating_add(term_delta);
        let res1 = ledger.pin("alice", "k1", first_bytes, until, now);
        if first_bytes > quota {
            prop_assert_eq!(
                res1,
                Err(PinRefusal::OverQuota {
                    would_hold: first_bytes,
                    quota,
                })
            );
            prop_assert_eq!(ledger.usage("alice"), 0);
            prop_assert!(ledger.pin_of("k1").is_none());
        } else {
            prop_assert_eq!(res1, Ok(()));
            prop_assert_eq!(ledger.usage("alice"), first_bytes);
            // Another pinner cannot hijack an active key.
            prop_assert_eq!(
                ledger.pin("bob", "k1", 1, until, now),
                Err(PinRefusal::HeldByAnother("alice".to_string()))
            );
            // Exemption holds through until + grace_secs.
            let grace_end = until.saturating_add(grace);
            prop_assert!(ledger.is_exempt("k1", grace_end));
            if grace_end < u64::MAX {
                prop_assert!(!ledger.is_exempt("k1", grace_end + 1));
            }
            // Second distinct key checks remaining headroom.
            let res2 = ledger.pin("alice", "k2", second_bytes, until, now);
            let combined = first_bytes.saturating_add(second_bytes);
            if combined > quota {
                prop_assert_eq!(
                    res2,
                    Err(PinRefusal::OverQuota {
                        would_hold: combined,
                        quota,
                    })
                );
            } else {
                prop_assert_eq!(res2, Ok(()));
                prop_assert_eq!(ledger.usage("alice"), combined);
            }
        }
    }

    #[test]
    fn pin_ledger_renewal_keeps_max_term_and_preserves_last_hit(
        initial_hit in 100_u64..10_000,
        bump_delta in 0_u64..5_000,
        term_a in 20_000_u64..40_000,
        term_b in 20_000_u64..40_000,
        bytes_a in 1_u64..2_000,
        bytes_b in 1_u64..2_000,
    ) {
        let mut ledger = PinLedger::default();
        ledger.set_quota("alice", 5_000);
        prop_assert_eq!(ledger.pin("alice", "w1", bytes_a, term_a, initial_hit), Ok(()));
        let hit_at = initial_hit.saturating_add(bump_delta);
        ledger.note_hit("w1", hit_at);
        // Renewing at a later time keeps max(term_a, term_b) and preserves last_hit.
        let renew_now = hit_at.saturating_add(100);
        prop_assert_eq!(ledger.pin("alice", "w1", bytes_b, term_b, renew_now), Ok(()));
        let Some(pin) = ledger.pin_of("w1") else {
            return Err(TestCaseError::fail("renewed pin must exist"));
        };
        prop_assert_eq!(pin.bytes, bytes_b);
        prop_assert_eq!(pin.until, term_a.max(term_b));
        prop_assert_eq!(pin.last_hit, hit_at);
        prop_assert_eq!(ledger.usage("alice"), bytes_b);
        prop_assert!(ledger.is_exempt("w1", term_a.max(term_b).saturating_add(DEFAULT_PIN_GRACE_SECS)));
    }

    #[test]
    fn pin_ledger_quota_cut_demotes_coldest_first_and_fits_new_quota(
        hits in prop::collection::vec((1_u64..500, 10_u64..1_000), 1..12),
        new_quota in 0_u64..4_000,
    ) {
        let mut ledger = PinLedger::new(60);
        ledger.set_quota("ops", u64::MAX);
        for (idx, (bytes, hit_ts)) in hits.iter().enumerate() {
            let key = format!("k{idx:02}");
            prop_assert_eq!(ledger.pin("ops", key.clone(), *bytes, 10_000, 1), Ok(()));
            ledger.note_hit(&key, *hit_ts);
        }
        let before_usage = ledger.usage("ops");
        let demoted = ledger.set_quota("ops", new_quota);
        let after_usage = ledger.usage("ops");
        prop_assert!(after_usage <= new_quota);
        if before_usage <= new_quota {
            prop_assert!(demoted.is_empty());
        } else {
            prop_assert!(!demoted.is_empty());
            for key in &demoted {
                prop_assert!(ledger.pin_of(key).is_none());
            }
        }
        if new_quota == 0 {
            prop_assert_eq!(after_usage, 0);
            prop_assert_eq!(
                ledger.pin("ops", "fresh", 1, 20_000, 10),
                Err(PinRefusal::NoQuota)
            );
        }
    }

    #[test]
    fn pin_ledger_sweep_and_lru_exempt_partition_pins_cleanly(
        terms in prop::collection::vec(100_u64..5_000, 1..10),
        grace in 0_u64..1_000,
        sweep_now in 0_u64..7_000,
    ) {
        let mut ledger = PinLedger::new(grace);
        ledger.set_quota("alice", 1_000_000);
        let mut all_keys = BTreeSet::new();
        for (idx, term) in terms.iter().enumerate() {
            let key = format!("entry-{idx}");
            prop_assert_eq!(ledger.pin("alice", key.clone(), 100, *term, 0), Ok(()));
            all_keys.insert(key);
        }
        let exempt_before = ledger.lru_exempt(sweep_now);
        let swept: BTreeSet<String> = ledger.sweep(sweep_now).into_iter().collect();
        // Every key is either exempt at sweep_now or swept by sweep(sweep_now).
        prop_assert!(exempt_before.is_disjoint(&swept));
        let union: BTreeSet<String> = exempt_before.union(&swept).cloned().collect();
        prop_assert_eq!(union, all_keys);
        // Sweeping again at the same timestamp is idempotent.
        prop_assert!(ledger.sweep(sweep_now).is_empty());
        // Invalidate beats all remaining terms.
        let remaining_keys: Vec<String> = exempt_before.iter().cloned().collect();
        let removed = ledger.invalidate(remaining_keys.iter().map(String::as_str));
        prop_assert_eq!(removed, remaining_keys.len());
        prop_assert_eq!(ledger.usage("alice"), 0);
    }

    #[test]
    fn spill_gate_enforces_replay_boundary_and_single_writer_exclusivity(
        grant_pos in 2_u64..500,
        replayed_pos in 0_u64..700,
        now_s in 10_000_u64..50_000,
        ttl_ms in 1_000_u64..600_000,
        payload in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let mut lease = WriteLease::bootstrap();
        if lease.apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "handoff", grant_pos.saturating_sub(1)).is_err() {
            return Err(TestCaseError::fail("revoke failed"));
        }
        if lease
            .apply_grant("spill-eu", 2, Some(now_ms.saturating_add(ttl_ms)), grant_pos)
            .is_err()
        {
            return Err(TestCaseError::fail("grant failed"));
        }

        let verifier = StaticVerifier { revoked_serial: None };
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            "spill-eu",
            2,
            replayed_pos,
            now_s,
            now_ms,
            &verifier,
        );

        // Original host must never pass at the same epoch.
        let foreign = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            DO_WRITE_LEASE_HOLDER,
            2,
            grant_pos,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(foreign.is_deny());
        prop_assert!(foreign.has_lease_denial());

        let mut sent: Option<Vec<u8>> = None;
        let dispatch = dispatch_spill(&decision, &payload, |bytes| {
            sent = Some(bytes.to_vec());
        });

        if replayed_pos < grant_pos {
            prop_assert!(decision.is_deny());
            prop_assert!(decision.has_replay_pending());
            prop_assert!(!decision.has_lease_denial());
            prop_assert!(!decision.has_residency_denial());
            let expected_lag = grant_pos - replayed_pos;
            let lag_matches = decision
                .denial_reasons()
                .iter()
                .any(|reason| reason.replay_lag() == Some(expected_lag));
            prop_assert!(lag_matches);
            prop_assert!(dispatch.is_err());
            prop_assert!(sent.is_none());
        } else {
            prop_assert!(decision.is_allow());
            prop_assert!(decision.denial_reasons().is_empty());
            prop_assert_eq!(dispatch, Ok(()));
            prop_assert_eq!(sent, Some(payload));
        }
    }

    #[test]
    fn spill_gate_aggregates_residency_and_lease_denials_simultaneously(
        now_s in 10_000_u64..50_000,
        bad_epoch in 1_u64..20,
    ) {
        let now_ms = now_s.saturating_mul(1_000);
        let mut lease = WriteLease::bootstrap();
        if lease.apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "handoff", 1).is_err() {
            return Err(TestCaseError::fail("revoke failed"));
        }
        if lease
            .apply_grant("spill-eu", 2, Some(now_ms.saturating_add(60_000)), 2)
            .is_err()
        {
            return Err(TestCaseError::fail("grant failed"));
        }

        // Wrong jurisdiction ("us" against "eu"-only policy) forces residency denial.
        let ev_proc = make_evidence("spill-eu", Plane::Processing, "us", now_s + 600);
        let ev_store = make_evidence("journal-eu", Plane::Storage, "eu", now_s + 600);
        let hops = [
            Hop {
                plane: Plane::Processing,
                resource: ResourceId("spill-eu".to_string()),
                evidence: Some(&ev_proc),
            },
            Hop {
                plane: Plane::Storage,
                resource: ResourceId("journal-eu".to_string()),
                evidence: Some(&ev_store),
            },
        ];
        let verifier = StaticVerifier { revoked_serial: None };
        let scope = eu_scoped_policy();
        let presented_epoch = if bad_epoch == 2 { 3 } else { bad_epoch };

        let decision = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "spill-eu",
            presented_epoch,
            2,
            now_s,
            now_ms,
            &verifier,
        );
        prop_assert!(decision.is_deny());
        prop_assert!(decision.has_residency_denial());
        prop_assert!(decision.has_lease_denial());
        prop_assert_eq!(decision.denial_reasons().len(), 2);
        prop_assert!(matches!(decision.denial_reasons()[0], SpillDeny::Residency(_)));
        prop_assert!(matches!(decision.denial_reasons()[1], SpillDeny::Lease(_)));
    }
}
