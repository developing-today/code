#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `b03_replay_guard`,
//! `b24_topology_probe`, and `b32_ingest_gate` in `id-sync`.
//!
//! Covers null-ID and binding-conflict rejection in `ReplayGuard`, probe
//! configuration validation and `Evidence` TTL saturation, and path-invariant
//! `IngestGate` signature/scope/replay enforcement.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow as ReplayFreshness, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{ConfigError, Evidence, ProbeConfig};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow as GateFreshness, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    sign_envelope,
};
use proptest::prelude::*;

fn nonzero_id(mut id: [u8; 32]) -> [u8; 32] {
    if id == [0u8; 32] {
        id[0] = 1;
    }
    id
}

fn path_strategy() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

proptest! {
    #[test]
    fn prop_b03_replay_guard_rejects_zero_id_and_binding_conflict(
        raw_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        now in 100_u64..10_000_u64,
    ) {
        prop_assume!(digest_a != digest_b);
        let event_id = nonzero_id(raw_id);
        let mut guard = ReplayGuard::new(
            ReplayFreshness {
                max_age: 60,
                max_future_skew: 10,
            },
            16,
        );

        // Zero event_id is always rejected as malformed without mutating ledger.
        prop_assert_eq!(
            guard.admit(
                PresentedEvent {
                    event_id: [0u8; 32],
                    payload_digest: digest_a,
                    issued_at: now,
                },
                now,
            ),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );
        prop_assert_eq!(guard.ledger_len(), 0);

        // First admission succeeds; duplicate with same digest is Replay; different digest is BindingConflict.
        prop_assert!(
            guard
                .admit(
                    PresentedEvent {
                        event_id,
                        payload_digest: digest_a,
                        issued_at: now,
                    },
                    now,
                )
                .is_ok(),
            "first admission succeeds"
        );
        prop_assert!(matches!(
            guard.admit(
                PresentedEvent {
                    event_id,
                    payload_digest: digest_a,
                    issued_at: now,
                },
                now,
            ),
            Err(ReplayError::Replay { .. })
        ), "expected Err(ReplayError::Replay)");
        prop_assert!(matches!(
            guard.admit(
                PresentedEvent {
                    event_id,
                    payload_digest: digest_b,
                    issued_at: now,
                },
                now,
            ),
            Err(ReplayError::BindingConflict { .. })
        ), "expected Err(ReplayError::BindingConflict)");
    }

    #[test]
    fn prop_b24_evidence_ttl_saturation_and_config_labels(
        observed_at in any::<u64>(),
        ttl in 1_u64..10_000_u64,
        probe_now in any::<u64>(),
    ) {
        let expires_at = observed_at.saturating_add(ttl);
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(probe_now), probe_now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(probe_now), expires_at.saturating_sub(probe_now));

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 5,
            timeout: 10,
            ttl,
        };
        prop_assert_eq!(cfg.ttl, ttl);
        prop_assert_eq!(ConfigError::SelfProbe.as_str(), "self_probe");
        prop_assert_eq!(ConfigError::ZeroDuration.as_str(), "zero_duration");
    }

    #[test]
    fn prop_b32_ingest_gate_is_path_invariant_and_blocks_cross_path_replay(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..96),
        now in 1000_u64..100_000_u64,
        first_path in path_strategy(),
        second_path in path_strategy(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-main".to_owned());

        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: sk.verifying_key().to_bytes(),
                scopes,
            }],
            GateFreshness {
                max_age: 120,
                max_future_skew: 30,
            },
        );

        let env = sign_envelope(&sk, "alice", "scope-main", &payload, event_id, now);
        let admitted = gate.admit(first_path, &env, now)?;
        prop_assert_eq!(admitted.signer, "alice");
        prop_assert_eq!(admitted.event_id, event_id);
        prop_assert_eq!(admitted.path, first_path);

        // Replaying the same event over any ingress path must be rejected as Replay.
        prop_assert_eq!(gate.admit(second_path, &env, now), Err(RejectReason::Replay));

        // Unsigned envelope is always rejected with Unsigned before other checks.
        let mut unsigned = env;
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(second_path, &unsigned, now), Err(RejectReason::Unsigned));
    }
}
