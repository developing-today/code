//! Property-based invariants for federation slices B19 (`b19_signed_receipt`)
//! and B28 (`b28_takeover_response`) (`#10250`, `#10232`, `#9106`, `#4406`, `#20785`).
//!
//! Slice modules are included by path following the federation registry
//! convention (`9110-02`) used by `tests/federation_b19.rs` and
//! `tests/federation_b28.rs`.
//!
//! ABI drift audit boundary (Refs #20792, Refs #20785): pure-Rust property
//! test suite with zero FFI exports, host shims, or Roc platform bindings;
//! audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` with no ABI drift.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b01_key_lifecycle.rs"]
#[allow(dead_code)]
mod b01_key_lifecycle;

#[path = "../src/federation/slices/b02_key_revocation.rs"]
#[allow(dead_code)]
mod b02_key_revocation;

#[path = "../src/federation/slices/b05_signer_binding.rs"]
#[allow(dead_code)]
mod b05_signer_binding;

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

#[path = "../src/federation/slices/b19_signed_receipt.rs"]
#[allow(dead_code)]
mod b19_signed_receipt;

#[path = "../src/federation/slices/b28_takeover_response.rs"]
#[allow(dead_code)]
mod b28_takeover_response;

use std::collections::BTreeSet;

use b02_key_revocation::{HistoricalValidity, RevalidationEvidence, RevalidationMethod};
use b05_signer_binding::BindingRegistry;
use b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, verify,
};
use b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // -----------------------------------------------------------------------
    // B19: Signed receipts, presence challenges, and non-receipt observations
    // -----------------------------------------------------------------------

    #[test]
    fn b19_receipt_roundtrip_presence_and_bounds_invariants(
        issuer_seed in 1u8..=100u8,
        receipt_id in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..=128),
        issued_at in 1_000u64..100_000u64,
        max_retention in 10u64..5_000u64,
        ret_offset in 1u64..=5_000u64,
        validity_span in 1u64..5_000u64,
    ) {
        let key = signing_key(issuer_seed);
        let issuer = Issuer::new("node-issuer", key, [0x55; 32], max_retention);
        let mut registry = BindingRegistry::new();
        registry.bind("node-issuer", issuer.verifying_key()).unwrap();

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key: [0x99; 32],
            issued_at,
            epoch: 1,
            valid_from: issued_at,
            valid_until: issued_at.saturating_add(validity_span),
        };

        // verify_present signs a challenge-bound receipt that round-trips cleanly.
        let present = issuer
            .verify_present(&content, challenge, "scope/v2", ctx.clone())
            .unwrap();
        let wire = present.encode();
        prop_assert_eq!(SignedReceipt::decode(&wire).unwrap(), present.clone());

        prop_assert!(check_presence(&present.body, &content).is_ok());
        let mut wrong_content = content.clone();
        wrong_content[0] ^= 0xFF;
        prop_assert_eq!(
            check_presence(&present.body, &wrong_content),
            Err(ReceiptError::PresenceMismatch)
        );

        // Verification checks time window and signature.
        prop_assert_eq!(
            verify(&registry, &present, issued_at.saturating_sub(1)),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&registry, &present, ctx.valid_until.saturating_add(1)),
            Err(ReceiptError::Expired)
        );
        let verified = verify(&registry, &present, issued_at).unwrap();
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);

        // Only Accepted receipts admit content; VerifiedPresent and StoredUnverified do not.
        prop_assert!(!Holding::Receipt(Box::new(verified.clone())).admits_content());
        let obs = Holding::StoredUnverified(InventoryObservation {
            payload_digest: present.body.payload_digest,
            observed_at: issued_at,
            location: "disk-0".to_owned(),
        });
        prop_assert!(!obs.admits_content());

        // Ledger records receipts; identical re-record is idempotent.
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert!(ledger.record(verified.clone()).is_ok());
        prop_assert_eq!(ledger.len(), 1);
        // Idempotent re-record of the identical receipt is Ok (b19
        // record()); DuplicateId is only for same id, different receipt.
        prop_assert_eq!(ledger.record(verified), Ok(()));

        // retain_until enforces both lower bound (> issued_at) and policy cap.
        prop_assert_eq!(
            issuer.retain_until([0x11; 32], "scope/v2", issued_at, ctx.clone()),
            Err(ReceiptError::InvalidInterval)
        );
        let cap = issued_at.saturating_add(max_retention);
        let clamped_until = issued_at.saturating_add(ret_offset.min(max_retention));
        let retained = issuer
            .retain_until([0x11; 32], "scope/v2", clamped_until, ctx.clone())
            .unwrap();
        prop_assert_eq!(SignedReceipt::decode(&retained.encode()).unwrap(), retained);
        prop_assert_eq!(
            issuer.retain_until([0x11; 32], "scope/v2", cap.saturating_add(1), ctx),
            Err(ReceiptError::UnboundedRetention { cap })
        );
    }

    // -----------------------------------------------------------------------
    // B28: Key compromise vs server takeover blast radius and revalidation
    // -----------------------------------------------------------------------

    #[test]
    fn b28_key_compromise_vs_takeover_invariants(
        k1_seed in 1u8..=50u8,
        k2_seed in 51u8..=100u8,
        ext_seed in 101u8..=150u8,
        t0 in 1_000u64..50_000u64,
        prior_delta in 1u64..100u64,
        suspect_delta in 0u64..100u64,
        is_undetermined in any::<bool>(),
    ) {
        let k1 = signing_key(k1_seed);
        let k2 = signing_key(k2_seed);
        let ext = signing_key(ext_seed);
        let k1_bytes = k1.verifying_key().to_bytes();
        let k2_bytes = k2.verifying_key().to_bytes();
        let ext_bytes = ext.verifying_key().to_bytes();

        let suspected_from = t0.saturating_add(prior_delta).saturating_add(10);
        let prior_at = t0.saturating_add(prior_delta);
        let suspect_at = suspected_from.saturating_add(suspect_delta);
        let detected_at = suspect_at.saturating_add(5);
        let obj1 = [0xA1; 32];
        let obj2 = [0xA2; 32];
        let payload = b"signed-record-bytes".to_vec();

        // 1. KeyCompromise: revokes leaked key only; server stays enabled and rotated k2 may re-attest.
        let mut kc = TakeoverResponder::new();
        kc.enroll_server("srv-1", k1_bytes, t0).unwrap();
        kc.rotate("srv-1", k2_bytes, t0.saturating_add(1), 100).unwrap();
        kc.admit("rec-prior", obj1, k1_bytes, "srv-1", prior_at, Some(1), payload.clone())
            .unwrap();
        kc.admit("rec-suspect", obj2, k1_bytes, "srv-1", suspect_at, Some(1), payload.clone())
            .unwrap();

        let br = kc
            .declare(
                Declaration {
                    incident_id: "inc-kc".to_owned(),
                    server: "srv-1".to_owned(),
                    kind: IncidentKind::KeyCompromise {
                        keys: BTreeSet::from([k1_bytes]),
                    },
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();
        prop_assert_eq!(br.cause, Cause::KeyCompromise);
        prop_assert!(!br.cause.server_hostile());
        prop_assert_eq!(br.in_window(Window::Prior), BTreeSet::from(["rec-prior".to_owned()]));
        prop_assert_eq!(br.in_window(Window::Suspect), BTreeSet::from(["rec-suspect".to_owned()]));
        prop_assert_eq!(
            kc.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Indeterminate)
        );
        prop_assert_eq!(
            kc.decision(&k1_bytes, "srv-1", detected_at),
            Err(Refusal::RevokedKey)
        );
        prop_assert!(kc.decision(&k2_bytes, "srv-1", detected_at).is_ok());

        let k2_sig = k2.sign(&payload).to_bytes();
        let method = kc
            .revalidate(
                "rec-suspect",
                &RevalidationEvidence::Reattested {
                    key: k2_bytes,
                    signature: k2_sig,
                },
                detected_at.saturating_add(1),
            )
            .unwrap();
        prop_assert_eq!(method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            kc.historical_validity("rec-suspect"),
            Some(HistoricalValidity::Valid)
        );

        // 2. ServerTakeover / Undetermined: server is hostile; its lineage keys cannot attest.
        let mut to = TakeoverResponder::new();
        to.enroll_server("srv-2", k1_bytes, t0).unwrap();
        to.rotate("srv-2", k2_bytes, t0.saturating_add(1), 100).unwrap();
        to.admit("rec-t", obj1, k1_bytes, "srv-2", suspect_at, Some(1), payload.clone())
            .unwrap();

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let br_to = to
            .declare(
                Declaration {
                    incident_id: "inc-to".to_owned(),
                    server: "srv-2".to_owned(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .unwrap();
        prop_assert!(br_to.cause.server_hostile());
        prop_assert!(to.decision(&k2_bytes, "srv-2", detected_at).is_err());

        // Hostile server's own rotated key is refused for re-attestation.
        prop_assert_eq!(
            to.revalidate(
                "rec-t",
                &RevalidationEvidence::Reattested {
                    key: k2_bytes,
                    signature: k2_sig,
                },
                detected_at.saturating_add(1),
            ),
            Err(TakeoverError::AttestingKeyInHostileLineage)
        );

        // Independent external key can re-attest cleanly.
        let ext_sig = ext.sign(&payload).to_bytes();
        let ext_method = to
            .revalidate(
                "rec-t",
                &RevalidationEvidence::Reattested {
                    key: ext_bytes,
                    signature: ext_sig,
                },
                detected_at.saturating_add(1),
            )
            .unwrap();
        prop_assert_eq!(ext_method, RevalidationMethod::Reattestation);
        prop_assert_eq!(
            to.historical_validity("rec-t"),
            Some(HistoricalValidity::Valid)
        );
    }
}
