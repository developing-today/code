//! Cross-module property-based tests for federation slices `b18_query_privacy`,
//! `b32_ingest_gate`, and `b09_anti_entropy` (Run 20261224-122313, Refs #4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, divergence, diverged_objects, object_digest,
};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

proptest! {
    #[test]
    fn b18_privacy_policy_release_and_gate_fail_closed(
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        allowed_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        terms in prop::collection::vec(any::<u8>(), 1..24),
        retention_secs in 1_u64..=MAX_RETENTION_SECS,
        now in 1_000_u64..1_000_000_u64,
        ttl in 1_u64..100_000_u64,
    ) {
        prop_assume!(allowed_peer != other_peer);

        let mut fields = BTreeSet::new();
        fields.insert(Field::Terms);
        fields.insert(Field::Scope);
        fields.insert(Field::Limit);

        let mut recipients = BTreeSet::new();
        recipients.insert(allowed_peer);

        let disclose = Disclose {
            recipients,
            fields: fields.clone(),
            retention_secs,
            relay: false,
            decision: Decision::Mitigated,
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(disclose));
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId(req_bytes),
            origin,
            scope: scope.clone(),
            terms,
            limit: Some(10),
            expires_at,
        };

        // At or after expiry, release must fail closed.
        prop_assert_eq!(
            release(&policy, &query, &[allowed_peer], expires_at),
            Err(ReleaseError::Expired)
        );

        let rel = release(&policy, &query, &[allowed_peer, other_peer, allowed_peer], now).unwrap();
        prop_assert_eq!(rel.decision, Some(Decision::Mitigated));
        prop_assert!(rel.sends.contains_key(&allowed_peer));
        prop_assert_eq!(rel.withheld.get(&other_peer), Some(&Withheld::NotAuthorized));

        let disc = rel.sends.get(&allowed_peer).unwrap();
        prop_assert!(disc.retain_until <= expires_at);
        prop_assert_eq!(disc.origin, None);
        prop_assert_eq!(disc.deadline, None);
        prop_assert_eq!(disc.fields(), fields);

        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(
            gate.send(other_peer, disc, now),
            Err(GateError::NotReleased)
        );
        prop_assert_eq!(
            gate.send(allowed_peer, disc, expires_at),
            Err(GateError::Expired)
        );
        prop_assert!(gate.send(allowed_peer, disc, now).is_ok());
        prop_assert_eq!(gate.sent().len(), 1);
    }

    #[test]
    fn b18_policy_rejects_zero_and_above_ceiling_retention(
        peer in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..12),
        over in 1_u64..10_000_u64,
    ) {
        let all_fields: BTreeSet<Field> = Field::ALL.into_iter().collect();
        let mut recipients = BTreeSet::new();
        recipients.insert(peer);

        let zero_ret = Disclose {
            recipients: recipients.clone(),
            fields: all_fields.clone(),
            retention_secs: 0,
            relay: false,
            decision: Decision::Accepted,
        };
        let mut m1 = BTreeMap::new();
        m1.insert(scope.clone(), ScopePolicy::Disclose(zero_ret));
        prop_assert!(matches!(
            PrivacyPolicy::new(m1),
            Err(PolicyError::ZeroRetention { .. })
        ), "expected Err");

        let high_ret = Disclose {
            recipients,
            fields: all_fields,
            retention_secs: MAX_RETENTION_SECS.saturating_add(over),
            relay: false,
            decision: Decision::Accepted,
        };
        let mut m2 = BTreeMap::new();
        m2.insert(scope, ScopePolicy::Disclose(high_ret));
        prop_assert!(matches!(
            PrivacyPolicy::new(m2),
            Err(PolicyError::RetentionAboveCeiling { .. })
        ), "expected Err");
    }

    #[test]
    fn b32_ingest_gate_enforces_signature_freshness_and_replay_across_all_paths(
        key_bytes in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        path in arb_ingress_path(),
        now in 10_000_u64..1_000_000_u64,
        max_age in 10_u64..5_000_u64,
        max_future_skew in 0_u64..500_u64,
    ) {
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let mut scopes = BTreeSet::new();
        scopes.insert("world.sync".to_owned());

        let auth = SignerAuthorization {
            identity: "peer-alpha".to_owned(),
            verifying_key: signing_key.verifying_key().to_bytes(),
            scopes,
        };
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![auth], freshness);

        // Unsigned envelope is always refused on every ingress path, including Local.
        let mut unsigned = sign_envelope(&signing_key, "peer-alpha", "world.sync", &payload, event_id, now);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // Stale envelope is refused.
        let stale_ts = now - max_age - 1;
        let stale = sign_envelope(&signing_key, "peer-alpha", "world.sync", &payload, event_id, stale_ts);
        let stale_res = gate.admit(path, &stale, now);
        prop_assert_eq!(stale_res.clone(), Err(RejectReason::Stale));
        prop_assert!(stale_res.unwrap_err().is_freshness_error());

        // Valid signed envelope is admitted once, then rejected as Replay.
        let valid = sign_envelope(&signing_key, "peer-alpha", "world.sync", &payload, event_id, now);
        let admitted = gate.admit(path, &valid, now).unwrap();
        prop_assert_eq!(admitted.path, path);
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        let replay = gate.admit(path, &valid, now);
        prop_assert_eq!(replay.clone(), Err(RejectReason::Replay));
        prop_assert!(replay.unwrap_err().is_replay());
    }

    #[test]
    fn b09_inventory_divergence_is_exact_and_anti_symmetric(
        obj_a in any::<[u8; 32]>(),
        obj_b in any::<[u8; 32]>(),
        local_events in prop::collection::btree_set(any::<[u8; 32]>(), 1..8),
        remote_events in prop::collection::btree_set(any::<[u8; 32]>(), 1..8),
    ) {
        prop_assume!(obj_a != obj_b);

        let mut local_map = BTreeMap::new();
        local_map.insert(obj_a, local_events.clone());
        local_map.insert(obj_b, local_events.clone());

        let mut remote_map = BTreeMap::new();
        remote_map.insert(obj_a, remote_events.clone());
        remote_map.insert(obj_b, local_events.clone());

        let local = Inventory::from_object_versions(local_map);
        let remote = Inventory::from_object_versions(remote_map);

        // Identical inventory has zero divergence.
        prop_assert!(divergence(&local, &local).is_empty());
        prop_assert!(diverged_objects(&local.summary(), &local.summary()).is_empty());

        // Digest determinism.
        prop_assert_eq!(
            object_digest(&obj_a, &local_events),
            object_digest(&obj_a, &local_events)
        );

        let fwd = divergence(&local, &remote);
        let rev = divergence(&remote, &local);
        prop_assert_eq!(fwd.len(), rev.len());

        if local_events == remote_events {
            prop_assert!(fwd.is_empty());
        } else {
            prop_assert_eq!(fwd.len(), 1);
            prop_assert_eq!(fwd[0].object_id, obj_a);
            prop_assert_eq!(&fwd[0].missing_local, &rev[0].missing_remote);
            prop_assert_eq!(&fwd[0].missing_remote, &rev[0].missing_local);
            prop_assert_eq!(
                fwd[0].missing_count(),
                fwd[0].missing_local.len() + fwd[0].missing_remote.len()
            );
        }
    }
}
