//! Cross-module property-based tests for `b19_signed_receipt`, `serving_limits`,
//! and `federation::record_join` (Run 20261224-131907, Refs #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, verify,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, payload_digest, sign_envelope,
};
use id_sync::serving_limits::{
    OwnerAggregateLimits, ShareServingLimits, plan_fetch,
};

proptest! {
    #[test]
    fn b19_signed_receipt_accept_retain_presence_and_wire_roundtrip(
        issuer_bytes in any::<[u8; 32]>(),
        sender_bytes in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        receipt_id_a in any::<[u8; 32]>(),
        receipt_id_b in any::<[u8; 32]>(),
        receipt_id_c in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        now in 1_000_u64..100_000_u64,
    ) {
        prop_assume!(receipt_id_a != receipt_id_b && receipt_id_b != receipt_id_c && receipt_id_a != receipt_id_c);

        let issuer_key = SigningKey::from_bytes(&issuer_bytes);
        let sender_key = SigningKey::from_bytes(&sender_bytes);
        let issuer = Issuer::new("issuer-1", issuer_key, policy_digest, 500);

        let mut registry = BindingRegistry::new();
        registry.bind("issuer-1", issuer.verifying_key()).unwrap();

        let mut scopes = BTreeSet::new();
        scopes.insert("world.sync".to_owned());
        let auth = SignerAuthorization {
            identity: "sender-1".to_owned(),
            verifying_key: sender_key.verifying_key().to_bytes(),
            scopes,
        };
        let mut gate = IngestGate::new(
            vec![auth],
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 10,
            },
        );

        let env = sign_envelope(&sender_key, "sender-1", "world.sync", &content, event_id, now);
        let ctx_a = ReceiptContext {
            receipt_id: receipt_id_a,
            recipient_key,
            issued_at: now,
            epoch: 1,
            valid_from: now,
            valid_until: now + 200,
        };
        let (_, accepted) = issuer.accept(&mut gate, IngressPath::Remote, &env, ctx_a).unwrap();

        let wire = accepted.encode();
        let decoded = SignedReceipt::decode(&wire).unwrap();
        prop_assert_eq!(&decoded, &accepted);

        let verified_acc = verify(&registry, &decoded, now).unwrap();
        prop_assert_eq!(verified_acc.assertion(), Assertion::Accepted);
        prop_assert!(Holding::Receipt(Box::new(verified_acc.clone())).admits_content());

        let obs = Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: now,
            location: "disk".to_owned(),
        });
        prop_assert!(!obs.admits_content());

        // Retain-until exceeding max_retention fails closed.
        let ctx_b = ReceiptContext { receipt_id: receipt_id_b, ..ctx_a };
        prop_assert!(matches!(
            issuer.retain_until(payload_digest(&content), "world.sync", now + 501, ctx_b),
            Err(ReceiptError::UnboundedRetention { cap }) if cap == now + 500
        ), "expected Err");
        let retained = issuer.retain_until(payload_digest(&content), "world.sync", now + 100, ctx_b).unwrap();
        let verified_ret = verify(&registry, &retained, now).unwrap();

        // Presence receipt matches exact content and fails on mutated bytes.
        let ctx_c = ReceiptContext { receipt_id: receipt_id_c, ..ctx_a };
        let present = issuer.verify_present(&content, challenge, "world.sync", ctx_c).unwrap();
        prop_assert!(check_presence(&present.body, &content).is_ok());
        let mut mutated = content.clone();
        mutated[0] ^= 0xFF;
        prop_assert!(check_presence(&present.body, &mutated).is_err());
        let verified_pres = verify(&registry, &present, now).unwrap();

        let mut ledger = ReceiptLedger::new();
        ledger.record(verified_acc).unwrap();
        ledger.record(verified_ret).unwrap();
        ledger.record(verified_pres).unwrap();
        let summary = ledger.summary_at(now);
        prop_assert_eq!(summary.total, 3);
        prop_assert_eq!(summary.accepted, 1);
        prop_assert_eq!(summary.retained_until, 1);
        prop_assert_eq!(summary.verified_present, 1);
        prop_assert_eq!(summary.active_at_now, 3);
    }

    #[test]
    fn serving_limits_effective_never_exceeds_platform_ceilings_and_plan_fetch_advances(
        owner_objs in 1_u64..100_u64,
        owner_bytes in 1_u64..10_000_u64,
        owner_rpm in 1_u32..500_u32,
        plat_objs in 1_u64..50_u64,
        plat_bytes in 1_u64..5_000_u64,
        plat_rpm in 1_u32..200_u32,
        sizes in prop::collection::vec(1_u64..2_000_u64, 0..32),
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let platform = ShareServingLimits {
            max_objects_per_fetch: plat_objs,
            max_bytes_per_fetch: plat_bytes,
            max_requests_per_minute: plat_rpm,
        };
        prop_assert!(owner.validate().is_ok());
        prop_assert!(platform.validate().is_ok());

        let eff = ShareServingLimits::effective(Some(&owner), &platform);
        prop_assert!(eff.max_objects_per_fetch <= platform.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= platform.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= platform.max_requests_per_minute);

        // Iterated plan_fetch partitions sizes completely with exact total bytes.
        let mut cursor = 0_u64;
        let mut total_objs = 0_u64;
        let mut total_bytes = 0_u64;
        for _ in 0..=sizes.len() {
            let page = plan_fetch(&sizes, cursor, &eff);
            total_objs += page.objects;
            total_bytes += page.bytes;
            prop_assert_eq!(page.end(), page.start + page.objects);
            if page.is_complete() {
                break;
            }
            let next = page.resume_from().unwrap();
            prop_assert!(next > cursor);
            cursor = next;
        }
        prop_assert_eq!(total_objs, sizes.len() as u64);
        prop_assert_eq!(total_bytes, sizes.iter().copied().sum::<u64>());

        // Zero window/concurrency in OwnerAggregateLimits fails validation.
        let bad_owner = OwnerAggregateLimits {
            max_objects_per_window: 10,
            max_bytes_per_window: 100,
            window_ms: 0,
            max_concurrent_fetches: 1,
        };
        prop_assert!(bad_owner.validate().is_err());
    }

    #[test]
    fn record_join_rejects_mismatched_event_id_and_non_envelope_body(
        body in prop::collection::vec(any::<u8>(), 0..64),
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        // Flipping a bit in event_id must trigger EventIdMismatch.
        let mut wrong_id = digest;
        wrong_id[0] ^= 0x01;
        prop_assert_eq!(
            check_join(&wrong_id, &verifying_key, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Random bytes with matching BLAKE3 digest still fail decode or record open.
        prop_assert!(check_join(&digest, &verifying_key, &object_id, &body).is_err());
    }
}
