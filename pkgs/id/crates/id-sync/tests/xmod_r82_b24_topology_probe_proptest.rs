//! Integration property-based tests for
//! [`id_sync::federation::slices::b24_topology_probe`].
//!
//! Audited slice: `pkgs/id/crates/id-sync/src/federation/slices/b24_topology_probe.rs`
//! (Run 82, `#34`).
//!
//! ABI boundary note (Refs #20792, #20785): Host-side Rust property tests
//! for `id_sync::federation::slices::b24_topology_probe` (`Prober`,
//! `ProbeConfig`, `respond`). Exposes no `extern "C"` FFI symbols or
//! Wasm32 guest ABI shims; operates strictly above
//! `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, respond,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `Prober::new` rejects self-probing and zero timeout/TTL, and accepts
    /// positive durations with clean initial counters.
    #[test]
    fn prober_new_enforces_config_and_self_probe_rules(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        interval in 0_u64..10_000,
        jitter in 0_u64..1_000,
        timeout in 0_u64..1_000,
        ttl in 0_u64..1_000,
        now in 0_u64..100_000,
        include_self in any::<bool>(),
    ) {
        let me_key = signing_key(me_seed);
        let peer_key = signing_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        if include_self {
            peers.insert("node-a".to_owned(), me_key.verifying_key());
        }
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let res = Prober::new(
            "node-a".to_owned(),
            me_key,
            "scope-main".to_owned(),
            cfg,
            peers,
            now,
        );
        if include_self {
            prop_assert_eq!(res.unwrap_err(), ConfigError::SelfProbe);
        } else if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.unwrap_err(), ConfigError::ZeroDuration);
        } else {
            let prober = res.unwrap();
            prop_assert!(prober.is_enabled());
            prop_assert_eq!(prober.peer_count(), 1);
            prop_assert_eq!(prober.in_flight_count(), 0);
            prop_assert_eq!(prober.fresh_evidence_count(now), 0);
            prop_assert!(prober.observation(now).is_none());
        }
    }

    /// Valid signed probe/response round-trips record `LinkStatus::Reachable`,
    /// populate a scoped `RouteObservation`, and expire strictly at `expires_at`.
    #[test]
    fn signed_probe_roundtrip_records_reachable_and_expires_at_ttl(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 0_u64..1_000_000,
        timeout in 2_u64..10_000,
        ttl in 1_u64..10_000,
        delta_pct in 0_u64..100,
    ) {
        let me_key = signing_key(me_seed);
        let peer_key = signing_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 15,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "node-a".to_owned(),
            me_key.clone(),
            "scope-alpha".to_owned(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, now).unwrap();
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(req.expires_at, now.saturating_add(timeout));

        let delta = (delta_pct % (timeout - 1)).min(timeout - 1);
        let resp_at = now + delta;
        let resp = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), resp_at).unwrap();
        prop_assert!(prober.receive(&resp, resp_at).is_ok());
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(resp_at), 1);

        let ev = prober.evidence("peer-b", resp_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, resp_at);
        prop_assert_eq!(ev.expires_at, resp_at.saturating_add(ttl));
        prop_assert_eq!(ev.remaining_ttl(resp_at), ttl);
        prop_assert!(prober.evidence("peer-b", ev.expires_at).is_none());

        let obs = prober.observation(resp_at).unwrap();
        prop_assert_eq!(obs.observer.as_str(), "node-a");
        prop_assert_eq!(obs.scope.as_str(), "scope-alpha");
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
    }

    /// Tampering with nonce, scope, prober, request digest, or signature is
    /// refused with the exact `ProbeError` and leaves in-flight state intact.
    #[test]
    fn tampered_responses_are_refused_without_mutating_state(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 10_u64..100_000,
    ) {
        let me_key = signing_key(me_seed);
        let peer_key = signing_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 30,
            ttl: 120,
        };
        let mut prober = Prober::new(
            "node-a".to_owned(),
            me_key.clone(),
            "scope-alpha".to_owned(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, now).unwrap();
        let valid = respond(&peer_key, "peer-b", &req, &me_key.verifying_key(), now + 1).unwrap();

        let mut wrong_prober = valid.clone();
        wrong_prober.prober = "node-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, now + 1), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid.clone();
        wrong_scope.scope = "scope-other".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, now + 1), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid.clone();
        wrong_nonce.nonce[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_nonce, now + 1), Err(ProbeError::WrongNonce));

        let mut wrong_digest = valid.clone();
        wrong_digest.request_digest[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&wrong_digest, now + 1), Err(ProbeError::WrongRequest));

        let mut bad_sig = valid;
        bad_sig.signature[0] ^= 0xff;
        prop_assert_eq!(prober.receive(&bad_sig, now + 1), Err(ProbeError::BadSignature));

        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.fresh_evidence_count(now + 1), 0);
    }

    /// Expiring an unanswered probe marks the peer `Unreachable`, and
    /// `disable()` clears all probe-derived state while preserving peer config.
    #[test]
    fn timeout_marks_unreachable_and_disable_clears_derived_state(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 0_u64..100_000,
        timeout in 1_u64..5_000,
        ttl in 1_u64..5_000,
    ) {
        let me_key = signing_key(me_seed);
        let peer_key = signing_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "node-a".to_owned(),
            me_key,
            "scope-alpha".to_owned(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        let req = prober.start("peer-b", nonce, now).unwrap();
        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));

        let ev = prober.evidence("peer-b", req.expires_at).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 0);
        prop_assert_eq!(prober.start("peer-b", nonce, req.expires_at), Err(ProbeError::Disabled));
    }

    /// `Evidence::is_fresh` and `Evidence::remaining_ttl` agree across all
    /// `u64` timestamps without underflow.
    #[test]
    fn evidence_freshness_and_remaining_ttl_agree(
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
        prop_assert_eq!(ev.is_fresh(now), ev.remaining_ttl(now) > 0);
    }
}
