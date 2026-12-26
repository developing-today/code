//! Property-based tests spanning `b06_rejection_events`, `b20_request_identity`,
//! and `b27_claim_log` (`id-sync`, Wave 2).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b06_rejection_events::{GENESIS, ObservedGate, policy_digest};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestIdentity,
};
use id_sync::federation::slices::b27_claim_log::{
    ClaimLog, EventBody, EventKind, SignedEvent, sign_event,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b06_observed_gate_chain_integrity_on_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        issued_at in 100_u64..10_000,
        max_age in 1_u64..500,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-a".to_owned());
        let signers = vec![SignerAuthorization {
            identity: "signer-a".to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes,
        }];
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew: 10,
        };

        prop_assert_eq!(
            policy_digest(&signers, freshness),
            policy_digest(&signers, freshness)
        );

        let mut gate = ObservedGate::new(signers, freshness);
        prop_assert_eq!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().is_empty());

        let env = sign_envelope(&key, "signer-a", "scope-a", &payload, event_id, issued_at);
        let expired_now = issued_at.saturating_add(max_age).saturating_add(1);
        prop_assert!(gate.admit(IngressPath::Remote, &env, expired_now).is_err());
        prop_assert_eq!(gate.log().len(), 1);
        prop_assert_ne!(gate.log().head(), GENESIS);
        prop_assert!(gate.log().verify_chain().is_ok());
    }

    #[test]
    fn b20_dedup_ledger_lifecycle_and_expiry(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 10_u64..10_000,
        ttl in 10_u64..5_000,
    ) {
        let expires_at = issued_at.saturating_add(ttl);
        let binding = QueryBinding {
            query_digest,
            scope: b"scope-a".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: 2,
        };
        let identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(identity.binding_is_valid());

        let mut ledger = DedupLedger::new(16, 60);
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);
        prop_assert_eq!(
            ledger.observe(&identity, issued_at),
            Classification::DuplicateInFlight
        );
        ledger.complete(&identity, outcome).map_err(failed("complete succeeds"))?;
        prop_assert_eq!(
            ledger.observe(&identity, issued_at),
            Classification::DuplicateCompleted
        );
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&identity, expires_at), Classification::Expired);
    }

    #[test]
    fn b27_claim_log_roundtrip_and_zero_reputation_mutation(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        policy in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 1_u64..100_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let body = EventBody {
            event_id,
            kind: EventKind::Claim,
            author: "author-1".to_owned(),
            author_key: key.verifying_key().to_bytes(),
            subject: "server-x".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest: policy,
            expires_at: issued_at.saturating_add(1_000),
        };
        let signed = sign_event(&body, &key);
        let wire = signed.encode();
        let decoded = SignedEvent::decode(&wire).map_err(failed("signed event decodes"))?;
        prop_assert_eq!(&decoded, &signed);

        let mut log = ClaimLog::new();
        let mut registry = BindingRegistry::new();
        registry
            .bind("author-1", key.verifying_key().to_bytes())
            .map_err(failed("bind author"))?;
        log.append(&registry, &wire).map_err(failed("claim appends"))?;
        prop_assert_eq!(log.len(), 1);
        prop_assert!(log.contains(&event_id));
        prop_assert_eq!(log.count_for_subject("server-x"), 1);
        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }
}
