//! Cross-module property-based integration tests for `world::spill_controller`
//! and `world::spill_gate` (`WriteLease` + `SignedCursorAuthenticator` +
//! `AuthenticatedReplayCursor` + `evaluate_spill` + `dispatch_spill`).
//!
//! Refs #20785

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;

use ed25519_dalek::SigningKey;
use id_core::residency::{
    DenyReason, Evidence, EvidenceVerifier, Hop, Jurisdiction, Plane, Policy, ResourceId, Scope,
};
use id_worlds::world::spill_controller::{
    AuthenticatedReplayCursor, SPILL_CURSOR_DOMAIN, SignedCursorAuthenticator, SpillController,
    SpillDispatchRefusal, sign_cursor_proof,
};
use id_worlds::world::spill_gate::{SpillDecision, SpillDeny, dispatch_spill, evaluate_spill};
use id_worlds::world::{
    DO_WRITE_LEASE_HOLDER, LeaseRejectionReason, LeaseWriteRejection, WriteLease,
};
use proptest::prelude::*;

const NOW_S: u64 = 1_700_000_000;
const NOW_MS: u64 = NOW_S * 1_000;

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

fn make_evidence(resource: &str, plane: Plane, jurisdiction: &str, expires_at: u64) -> Evidence {
    Evidence {
        issuer: "operator-ca".to_owned(),
        resource: ResourceId(resource.to_owned()),
        plane,
        jurisdiction: Jurisdiction(jurisdiction.to_owned()),
        source: "provider-control-plane".to_owned(),
        expires_at,
        serial: format!("{resource}-serial-1"),
        signature: vec![1_u8],
    }
}

fn scoped_eu_policy() -> Scope {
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

fn attested_eu_hops(proc_expires_at: u64) -> Vec<(Evidence, Plane, &'static str)> {
    vec![
        (
            make_evidence("spill-eu", Plane::Processing, "eu", proc_expires_at),
            Plane::Processing,
            "spill-eu",
        ),
        (
            make_evidence("journal-eu", Plane::Storage, "eu", NOW_S + 600),
            Plane::Storage,
            "journal-eu",
        ),
        (
            make_evidence("relay-eu", Plane::Transport, "eu", NOW_S + 600),
            Plane::Transport,
            "relay-eu",
        ),
        (
            make_evidence("telemetry-eu", Plane::Metadata, "eu", NOW_S + 600),
            Plane::Metadata,
            "telemetry-eu",
        ),
    ]
}

fn as_hops<'a>(items: &'a [(Evidence, Plane, &'static str)]) -> Vec<Hop<'a>> {
    items
        .iter()
        .map(|(ev, plane, resource)| Hop {
            plane: *plane,
            resource: ResourceId((*resource).to_owned()),
            evidence: Some(ev),
        })
        .collect()
}

fn host_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}".prop_filter("distinct from bootstrap DO holder", |s| {
        s != DO_WRITE_LEASE_HOLDER
    })
}

proptest! {
    /// An authenticated replay cursor minted by `sign_cursor_proof` and verified
    /// by `SpillController` admits `evaluate_spill` + `dispatch_spill` if and
    /// only if the cursor meets or exceeds the current grant/handoff ownership
    /// boundary (surviving subsequent renewals and rejection audits).
    #[test]
    fn authenticated_cursor_feeds_spill_gate_exactly_at_ownership_boundary(
        key_bytes in any::<[u8; 32]>(),
        spill_host in host_id_strategy(),
        boundary in 1_u64..100_000,
        cursor_delta in 0_u64..12,
        below_boundary in any::<bool>(),
        use_handoff in any::<bool>(),
        term_ms in 1_000_u64..600_000,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let auth = SignedCursorAuthenticator::new()
            .with_pinned(spill_host.clone(), signing_key.verifying_key());
        let controller = SpillController::new(&auth);

        let mut lease = WriteLease::bootstrap();
        let (epoch, required_position) = if use_handoff {
            lease
                .apply_handoff(
                    DO_WRITE_LEASE_HOLDER,
                    &spill_host,
                    1,
                    Some(NOW_MS + term_ms),
                    boundary,
                )
                .unwrap();
            (1_u64, boundary)
        } else {
            lease
                .apply_revoke(DO_WRITE_LEASE_HOLDER, 1, "spill-handoff", boundary)
                .unwrap();
            lease
                .apply_grant(&spill_host, 2, Some(NOW_MS + term_ms), boundary + 1)
                .unwrap();
            (2_u64, boundary + 1)
        };

        // Renewals and audited stale rejections advance history position but must
        // not shift the ownership replay boundary required for spill admission.
        lease
            .apply_renew(&spill_host, epoch, NOW_MS + term_ms + 500, required_position + 1)
            .unwrap();
        lease
            .apply_rejection(LeaseWriteRejection {
                writer: spill_host.clone(),
                presented_epoch: epoch - 1,
                operation_id: "stale-op".to_owned(),
                observed_epoch: epoch,
                reason: LeaseRejectionReason::StaleEpoch,
                received_at_ms: NOW_MS,
                position: required_position + 2,
            })
            .unwrap();

        let replayed_position = if below_boundary {
            required_position.saturating_sub(cursor_delta.max(1))
        } else {
            required_position.saturating_add(cursor_delta)
        };

        let proof = sign_cursor_proof(&signing_key, &spill_host, epoch, replayed_position);
        let verified = controller
            .authenticate(spill_host.clone(), epoch, replayed_position, &proof)
            .unwrap();
        prop_assert_eq!(verified.holder(), spill_host.as_str());
        prop_assert_eq!(verified.epoch(), epoch);
        prop_assert_eq!(verified.replayed_position(), replayed_position);

        let verifier = TestVerifier {
            revoked_serial: None,
        };
        let decision = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            verified.holder(),
            verified.epoch(),
            verified.replayed_position(),
            NOW_S,
            NOW_MS,
            &verifier,
        );

        let sent = Cell::new(0_usize);
        let dispatch_res = dispatch_spill(&decision, b"journal-bytes", |bytes| {
            assert_eq!(bytes, b"journal-bytes");
            sent.set(sent.get() + 1);
        });

        let expected_allow = replayed_position >= required_position;
        prop_assert_eq!(decision.is_allow(), expected_allow);
        prop_assert_eq!(dispatch_res.is_ok(), expected_allow);
        prop_assert_eq!(sent.get(), usize::from(expected_allow));
        if !expected_allow {
            prop_assert_eq!(
                decision,
                SpillDecision::Deny(vec![SpillDeny::ReplayPending {
                    replayed_position,
                    required_position,
                }])
            );
        }
    }

    /// A signed cursor proof is strictly bound to `(holder, epoch, replayed_position)`
    /// and its pinned key under `SPILL_CURSOR_DOMAIN`: altering any field, swapping
    /// keys, or flipping any signature bit must refuse authentication.
    #[test]
    fn cursor_proof_does_not_transfer_across_holder_epoch_or_position(
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        holder_a in host_id_strategy(),
        holder_b in host_id_strategy(),
        epoch in 0_u64..1_000_000,
        position in 0_u64..1_000_000,
        bit_index in 0_usize..512,
    ) {
        prop_assume!(holder_a != holder_b);
        prop_assume!(key_a_bytes != key_b_bytes);
        prop_assert!(!SPILL_CURSOR_DOMAIN.is_empty());

        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);
        let auth = SignedCursorAuthenticator::new()
            .with_pinned(holder_a.clone(), key_a.verifying_key())
            .with_pinned(holder_b.clone(), key_b.verifying_key());

        let proof = sign_cursor_proof(&key_a, &holder_a, epoch, position);
        prop_assert_eq!(proof.len(), 64);
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder_a, epoch, position, &proof)
                .is_ok()
        );

        // Wrong holder with same proof refuses.
        prop_assert_eq!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder_b, epoch, position, &proof),
            Err(SpillDispatchRefusal::UnauthenticatedCursor {
                holder: holder_b.clone(),
                epoch,
                replayed_position: position,
            })
        );

        // Wrong epoch refuses.
        let other_epoch = epoch ^ 1;
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder_a, other_epoch, position, &proof)
                .is_err()
        );

        // Wrong position refuses.
        let other_pos = position.wrapping_add(1);
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder_a, epoch, other_pos, &proof)
                .is_err()
        );

        // Single-bit signature tamper refuses.
        let mut tampered = proof.clone();
        tampered[bit_index / 8] ^= 1_u8 << (bit_index % 8);
        prop_assert!(
            AuthenticatedReplayCursor::authenticate(&auth, &holder_a, epoch, position, &tampered)
                .is_err()
        );
    }

    /// When both scoped residency evidence and the write lease fail, `evaluate_spill`
    /// surfaces both `SpillDeny::Residency` and `SpillDeny::Lease`, and
    /// `dispatch_spill` never transmits bytes.
    #[test]
    fn scoped_residency_and_lease_refusals_accumulate_and_block_dispatch(
        expired_by_s in 1_u64..10_000,
        revoke_instead_of_expire in any::<bool>(),
        stale_epoch in 0_u64..3,
    ) {
        let scope = scoped_eu_policy();
        let (proc_exp, revoked_serial) = if revoke_instead_of_expire {
            (NOW_S + 600, Some("spill-eu-serial-1".to_owned()))
        } else {
            (NOW_S.saturating_sub(expired_by_s), None)
        };
        let hop_data = attested_eu_hops(proc_exp);
        let hops = as_hops(&hop_data);
        let verifier = TestVerifier { revoked_serial };

        let lease = WriteLease {
            holder: Some("spill-eu".to_owned()),
            epoch: 3,
            expires_at_ms: Some(NOW_MS + 60_000),
            history: Vec::new(),
        };
        let decision = evaluate_spill(
            &scope,
            &hops,
            &lease,
            "spill-eu",
            stale_epoch,
            0,
            NOW_S,
            NOW_MS,
            &verifier,
        );

        let SpillDecision::Deny(reasons) = &decision else {
            return Err(TestCaseError::fail(format!("expected Deny, got {decision:?}")));
        };
        let expected_residency = if revoke_instead_of_expire {
            DenyReason::Revoked(Plane::Processing)
        } else {
            DenyReason::Expired(Plane::Processing)
        };
        prop_assert!(reasons.iter().any(|r| matches!(
            r,
            SpillDeny::Residency(v) if v.contains(&expected_residency)
        )));
        prop_assert!(reasons.contains(&SpillDeny::Lease(LeaseRejectionReason::StaleEpoch)));

        let sent = Cell::new(false);
        let res = dispatch_spill(&decision, b"never-send", |_| sent.set(true));
        prop_assert!(res.is_err());
        prop_assert!(!sent.get());
    }

    /// Dual-writer exclusion: once a lease is handed off or granted to a spill
    /// host, the bootstrap DO holder and the spill host can never both pass
    /// `evaluate_spill` at the same instant, even when both present freshly
    /// authenticated cursors.
    #[test]
    fn single_writer_exclusivity_between_incumbent_and_spill_host(
        key_do_bytes in any::<[u8; 32]>(),
        key_spill_bytes in any::<[u8; 32]>(),
        spill_host in host_id_strategy(),
        boundary in 1_u64..10_000,
    ) {
        let key_do = SigningKey::from_bytes(&key_do_bytes);
        let key_spill = SigningKey::from_bytes(&key_spill_bytes);
        let auth = SignedCursorAuthenticator::new()
            .with_pinned(DO_WRITE_LEASE_HOLDER, key_do.verifying_key())
            .with_pinned(spill_host.clone(), key_spill.verifying_key());

        let mut lease = WriteLease::bootstrap();
        lease
            .apply_handoff(
                DO_WRITE_LEASE_HOLDER,
                &spill_host,
                1,
                Some(NOW_MS + 60_000),
                boundary,
            )
            .unwrap();

        let proof_do = sign_cursor_proof(&key_do, DO_WRITE_LEASE_HOLDER, 1, boundary);
        let proof_spill = sign_cursor_proof(&key_spill, &spill_host, 1, boundary);
        let cur_do = AuthenticatedReplayCursor::authenticate(
            &auth,
            DO_WRITE_LEASE_HOLDER,
            1,
            boundary,
            &proof_do,
        )
        .unwrap();
        let cur_spill = AuthenticatedReplayCursor::authenticate(
            &auth,
            &spill_host,
            1,
            boundary,
            &proof_spill,
        )
        .unwrap();

        let verifier = TestVerifier {
            revoked_serial: None,
        };
        let dec_do = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            cur_do.holder(),
            cur_do.epoch(),
            cur_do.replayed_position(),
            NOW_S,
            NOW_MS,
            &verifier,
        );
        let dec_spill = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            cur_spill.holder(),
            cur_spill.epoch(),
            cur_spill.replayed_position(),
            NOW_S,
            NOW_MS,
            &verifier,
        );

        prop_assert!(!(dec_do.is_allow() && dec_spill.is_allow()));
        prop_assert!(dec_spill.is_allow());
        prop_assert_eq!(
            dec_do,
            SpillDecision::Deny(vec![SpillDeny::Lease(LeaseRejectionReason::NotHolder)])
        );
    }

    /// Expiry and revocation fence the spill host even when it holds a valid
    /// authenticated replay cursor at or past the ownership boundary.
    #[test]
    fn lease_expiry_and_revocation_fence_even_with_fresh_authenticated_cursor(
        key_bytes in any::<[u8; 32]>(),
        spill_host in host_id_strategy(),
        boundary in 1_u64..10_000,
        term_ms in 1_u64..60_000,
        over_ms in 0_u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&key_bytes);
        let auth = SignedCursorAuthenticator::new()
            .with_pinned(spill_host.clone(), key.verifying_key());

        let mut lease = WriteLease::bootstrap();
        let expires_at = NOW_MS + term_ms;
        lease
            .apply_handoff(
                DO_WRITE_LEASE_HOLDER,
                &spill_host,
                1,
                Some(expires_at),
                boundary,
            )
            .unwrap();

        let proof = sign_cursor_proof(&key, &spill_host, 1, boundary);
        let cursor =
            AuthenticatedReplayCursor::authenticate(&auth, &spill_host, 1, boundary, &proof)
                .unwrap();
        let verifier = TestVerifier {
            revoked_serial: None,
        };

        // At or past expiry: fenced with Expired.
        let expired_dec = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            cursor.holder(),
            cursor.epoch(),
            cursor.replayed_position(),
            NOW_S,
            expires_at.saturating_add(over_ms),
            &verifier,
        );
        prop_assert_eq!(
            expired_dec,
            SpillDecision::Deny(vec![SpillDeny::Lease(LeaseRejectionReason::Expired)])
        );

        // After revocation: fenced with HolderLost.
        lease
            .apply_revoke(&spill_host, 2, "term-expired", boundary + 1)
            .unwrap();
        let revoked_dec = evaluate_spill(
            &Scope::Unscoped,
            &[],
            &lease,
            cursor.holder(),
            cursor.epoch(),
            cursor.replayed_position(),
            NOW_S,
            NOW_MS,
            &verifier,
        );
        prop_assert_eq!(
            revoked_dec,
            SpillDecision::Deny(vec![SpillDeny::Lease(LeaseRejectionReason::HolderLost)])
        );
    }
}
