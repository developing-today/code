//! Run 50 cross-module property-based tests for `federation::slices::b19_signed_receipt`
//! and `federation::slices::b18_query_privacy` (`Refs #4406`).
//!
//! ABI drift audit (2026-12-26): pure Rust property-based tests for
//! `id_sync::federation::slices::{b19_signed_receipt, b18_query_privacy}`;
//! no FFI exports or Roc platform ABI surface (verified against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, release,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    verify,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_ctx(
    receipt_id: [u8; 32],
    recipient_key: [u8; 32],
    issued_at: u64,
    span: u64,
) -> ReceiptContext {
    ReceiptContext {
        receipt_id,
        recipient_key,
        issued_at,
        epoch: 1,
        valid_from: issued_at,
        valid_until: issued_at.saturating_add(span),
    }
}

proptest! {
    #[test]
    fn b19_verify_present_and_retain_until_roundtrip_and_interval_checks(
        issuer_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        receipt_id_2 in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        content in proptest::collection::vec(any::<u8>(), 1..128),
        issued_at in 10u64..10_000u64,
        span in 10u64..5_000u64,
        extra in any::<u8>(),
    ) {
        prop_assume!(receipt_id != receipt_id_2);

        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = Issuer::new("issuer-r50", key, policy_digest, 20_000);
        let mut registry = BindingRegistry::new();
        registry.bind("issuer-r50", issuer.verifying_key()).unwrap();

        let ctx = make_ctx(receipt_id, recipient_key, issued_at, span);
        let present = issuer
            .verify_present(&content, challenge, "scope-r50", ctx)
            .map_err(|e| TestCaseError::fail(format!("verify_present failed: {e:?}")))?;
        let wire = present.encode();
        let decoded = SignedReceipt::decode(&wire)
            .map_err(|e| TestCaseError::fail(format!("decode failed: {e:?}")))?;
        prop_assert_eq!(&decoded, &present);

        let mut trailing = wire;
        trailing.push(extra);
        prop_assert_eq!(SignedReceipt::decode(&trailing), Err(ReceiptError::Malformed));

        let verified = verify(&registry, &decoded, issued_at)
            .map_err(|e| TestCaseError::fail(format!("verify failed: {e:?}")))?;
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        prop_assert_eq!(check_presence(&verified.receipt.body, &content), Ok(()));

        // Flip one byte of content and confirm check_presence rejects it.
        let mut mutated = content.clone();
        mutated[0] ^= 0xFF;
        prop_assert!(check_presence(&verified.receipt.body, &mutated).is_err());

        // Outside validity interval fails closed.
        prop_assert_eq!(verify(&registry, &decoded, issued_at - 1), Err(ReceiptError::NotYetValid));
        prop_assert!(verify(&registry, &decoded, issued_at + span + 1).is_err());

        // RetainUntil within cap verifies and records cleanly in ReceiptLedger.
        let ctx2 = make_ctx(receipt_id_2, recipient_key, issued_at, span);
        let retained = issuer.retain_until(
            present.body.payload_digest,
            "scope-r50",
            issued_at + 100,
            ctx2,
        )
        .map_err(|e| TestCaseError::fail(format!("retain_until failed: {e:?}")))?;
        let verified_ret = verify(&registry, &retained, issued_at)
            .map_err(|e| TestCaseError::fail(format!("verify retained failed: {e:?}")))?;
        prop_assert_eq!(verified_ret.assertion(), Assertion::RetainedUntil);

        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        ledger
            .record(verified)
            .map_err(|e| TestCaseError::fail(format!("record failed: {e:?}")))?;
        ledger
            .record(verified_ret.clone())
            .map_err(|e| TestCaseError::fail(format!("record retained failed: {e:?}")))?;
        prop_assert_eq!(ledger.len(), 2);
        prop_assert!(ledger.record(verified_ret).is_ok());
        prop_assert_eq!(ledger.len(), 2);
    }

    #[test]
    fn b19_unbounded_retention_and_inverted_intervals_rejected(
        issuer_seed in any::<[u8; 32]>(),
        max_ret in 1u64..1_000u64,
        over in 1u64..1_000u64,
        issued_at in 10u64..10_000u64,
    ) {
        let issuer = Issuer::new("issuer-cap", SigningKey::from_bytes(&issuer_seed), [3u8; 32], max_ret);
        let ctx = make_ctx([1u8; 32], [2u8; 32], issued_at, 100);
        prop_assert_eq!(
            issuer.retain_until([4u8; 32], "scope-r50", issued_at, ctx),
            Err(ReceiptError::InvalidInterval)
        );
        prop_assert_eq!(
            issuer.retain_until([4u8; 32], "scope-r50", issued_at + max_ret + over, ctx),
            Err(ReceiptError::UnboundedRetention { cap: issued_at + max_ret })
        );

        let inverted = ReceiptContext {
            valid_from: issued_at + 10,
            valid_until: issued_at + 5,
            ..ctx
        };
        prop_assert_eq!(
            issuer.verify_present(b"abc", [5u8; 32], "scope-r50", inverted),
            Err(ReceiptError::InvalidInterval)
        );
    }

    #[test]
    fn b18_policy_validation_enforces_recipients_retention_and_relay_origin(
        peer in any::<[u8; 32]>(),
        excess in 1u64..10_000u64,
    ) {
        let scope = b"scope-priv".to_vec();
        let req_fields: BTreeSet<Field> = Field::REQUIRED.into_iter().collect();
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();

        // Empty recipients rejected.
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::new(),
                fields: all_fields.clone(),
                retention_secs: 60,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(PrivacyPolicy::new(m), Err(PolicyError::NoRecipients { scope: scope.clone() }));

        // Zero retention rejected.
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: [peer].into_iter().collect(),
                fields: all_fields.clone(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(PrivacyPolicy::new(m), Err(PolicyError::ZeroRetention { scope: scope.clone() }));

        // Above ceiling retention rejected.
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: [peer].into_iter().collect(),
                fields: all_fields,
                retention_secs: MAX_RETENTION_SECS.saturating_add(excess),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Relay without Origin rejected.
        let mut m = BTreeMap::new();
        m.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: [peer].into_iter().collect(),
                fields: req_fields,
                retention_secs: 60,
                relay: true,
                decision: Decision::Mitigated,
            }),
        );
        prop_assert_eq!(
            PrivacyPolicy::new(m),
            Err(PolicyError::RelayNeedsOrigin { scope })
        );
    }

    #[test]
    fn b18_release_and_gate_enforce_mitigated_fields_and_exact_match(
        allowed_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
        req_id_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        terms in proptest::collection::vec(any::<u8>(), 1..32),
        now in 10u64..10_000u64,
        ttl in 10u64..1_000u64,
    ) {
        prop_assume!(allowed_peer != other_peer);
        let scope = b"scope-mit".to_vec();
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: [allowed_peer].into_iter().collect(),
                fields: [Field::Terms, Field::Scope].into_iter().collect(),
                retention_secs: 120,
                relay: false,
                decision: Decision::Mitigated,
            }),
        );
        let policy = PrivacyPolicy::new(scopes).unwrap();
        let query = Query {
            request_id: RequestId(req_id_bytes),
            origin,
            scope,
            terms,
            limit: Some(50),
            expires_at: now + ttl,
        };

        // At/after expiry fails closed.
        prop_assert_eq!(
            release(&policy, &query, &[allowed_peer], now + ttl),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &[allowed_peer, other_peer], now).unwrap();
        prop_assert_eq!(rel.recipients(), [allowed_peer].into_iter().collect());
        let disc = rel.sends.get(&allowed_peer).unwrap();
        prop_assert_eq!(disc.limit, None);
        prop_assert_eq!(disc.deadline, None);
        prop_assert_eq!(disc.origin, None);

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.send(other_peer, disc, now), Err(GateError::NotReleased));
        prop_assert_eq!(gate.send(allowed_peer, disc, now + ttl), Err(GateError::Expired));

        let mut tampered = disc.clone();
        tampered.origin = Some(origin);
        prop_assert_eq!(gate.send(allowed_peer, &tampered, now), Err(GateError::Mismatch));

        prop_assert_eq!(gate.send(allowed_peer, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
