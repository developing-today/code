//! Property-based integration tests for `id_sync::admission` (Refs #10192).
//!
//! Exercises the public `BridgeBatchAdmission` and `SyncAdmission` contracts:
//! binding/topic allowlist invariants and lock-free carrier-gate rejection on
//! malformed domains or payloads. Bridge admit/replay cases that forged a
//! `VerifiedBridgeBatchReceipt` were dropped in fix-forward: that receipt is
//! unforgeable outside the crate by design (`pub(crate)` constructor in
//! `bridge.rs`), so external tests cannot construct one.

#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex};

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection, GatePolicy,
    ScopeBindingAuthorizer, StaticSignerDirectory,
};
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::admission::{LifecycleRejection, OperationId, Reauthorizer};
use id_sync::admission::{
    BRIDGE_ADMISSION_DOMAIN, BridgeBatchAdmission, SYNC_DOMAIN, SyncAdmission,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use p2panda_core::SigningKey;
use proptest::prelude::*;

struct AllowAllReauthorizer;

impl Reauthorizer for AllowAllReauthorizer {
    fn policy_epoch(&self) -> u64 {
        0
    }

    fn reauthorize(
        &self,
        _receipt: &AdmissionReceipt,
        _context: &AdmissionContext,
    ) -> Result<(), AdmissionRejection> {
        Ok(())
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn prop_bridge_allowlist_and_binding_metadata(
        binding_id in "[a-z0-9_-]{1,24}",
        topic in "[a-z0-9/_-]{0,24}",
    ) {
        prop_assert_eq!(SYNC_DOMAIN, "id/sync");
        prop_assert_eq!(BRIDGE_ADMISSION_DOMAIN, "id/bridge-batch");

        let admission = BridgeBatchAdmission::memory(
            binding_id.clone(),
            Arc::new(Mutex::new(RevocationRegistry::new())),
        );
        prop_assert_eq!(admission.binding_id(), binding_id.as_str());
        let expected_allowed = matches!(topic.as_str(), "ws" | "http/pull" | "http/log");
        prop_assert_eq!(admission.allows_topic(&topic), expected_allowed);
        let dbg_text = format!("{admission:?}");
        prop_assert!(dbg_text.contains("BridgeBatchAdmission"));
        prop_assert!(dbg_text.contains(&binding_id));
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, ..ProptestConfig::default() })]

    #[test]
    fn prop_sync_admission_carrier_gate_rejects_lock_free(
        peer_seed in 1u8..=250u8,
        foreign_domain in "id/[a-z]{3,10}",
        bad_payload in prop::collection::vec(any::<u8>(), 1..32),
        use_foreign_domain in any::<bool>(),
        now_ms in 0u64..100_000u64,
    ) {
        prop_assume!(foreign_domain != SYNC_DOMAIN);

        let Ok(store_dir) = tempfile::tempdir() else {
            prop_assert!(false, "store tempdir creation must succeed");
            return Ok(());
        };
        let Ok(ledger_dir) = tempfile::tempdir() else {
            prop_assert!(false, "ledger tempdir creation must succeed");
            return Ok(());
        };
        let Ok(mut store) = EventStore::open(store_dir.path(), WaitingLimits::default(), 0) else {
            prop_assert!(false, "EventStore::open must succeed");
            return Ok(());
        };

        let peer = SigningKey::from_bytes(&[peer_seed; 32]);
        let revocations = Arc::new(Mutex::new(RevocationRegistry::new()));
        let gate = AdmissionGate::new(
            GatePolicy::admitting([SYNC_DOMAIN.to_owned()]),
            StaticSignerDirectory::new(),
            ScopeBindingAuthorizer,
        );
        let admission = SyncAdmission::durable(
            ledger_dir.path(),
            gate,
            Arc::new(AllowAllReauthorizer),
            revocations.clone(),
        );

        let domain = if use_foreign_domain {
            foreign_domain
        } else {
            SYNC_DOMAIN.to_owned()
        };
        let Ok(payload_id) = PayloadId::of(HashProfile::RawBlake3_256, &bad_payload) else {
            prop_assert!(false, "PayloadId computation must succeed");
            return Ok(());
        };
        let envelope = Envelope {
            body: Body {
                domain,
                context: String::from("tenant-lockfree"),
                subject: None,
                graph: None,
                predecessor: None,
                signer_id: String::from("peer-a"),
                key: *peer.verifying_key().as_bytes(),
                suite: SUITE_ED25519.to_owned(),
                payload_id,
                payload_length: u64::try_from(bad_payload.len()).unwrap_or(u64::MAX),
            },
            payload: bad_payload,
            signature: [0u8; 64],
        };
        let Ok(context) = AdmissionContext::new(
            encode_hex(peer.verifying_key().as_bytes()),
            "tenant-lockfree",
            "admission:write",
        ) else {
            prop_assert!(false, "AdmissionContext construction must succeed");
            return Ok(());
        };
        let Ok(op_id) = OperationId::new("op-lockfree-carrier-check") else {
            prop_assert!(false, "OperationId construction must succeed");
            return Ok(());
        };

        // Hold the revocation mutex across admit(): malformed domain or non-event payload
        // must fail in the lock-free carrier gate before touching the mutex.
        let Ok(_held_guard) = revocations.lock() else {
            prop_assert!(false, "revocation mutex must lock");
            return Ok(());
        };
        let res = admission.admit(&mut store, op_id, &envelope, &context, now_ms);
        prop_assert!(matches!(
            res,
            Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(_)))
        ));
    }
}
