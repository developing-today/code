//! Property-based tests for [`id_sync::federation::slices::b24_topology_probe`]
//! (slice B24, refs #10265).
//!
//! Covers configuration validation, nonce-bound signed probe/response round-trips,
//! responder and receiver rejection paths without state mutation, timeout expiry
//! into `Unreachable` evidence, disable/enable rollback behavior, and saturating
//! timing/jitter arithmetic near `u64::MAX`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn arb_key_bytes() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn arb_valid_config() -> impl Strategy<Value = ProbeConfig> {
    (0_u64..=1_000, 0_u64..=1_000, 1_u64..=1_000, 1_u64..=5_000).prop_map(
        |(interval, jitter, timeout, ttl)| ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        },
    )
}

fn make_single_peer_prober(
    prober_seed: [u8; 32],
    peer_seed: [u8; 32],
    scope: &str,
    config: ProbeConfig,
    now: u64,
) -> Result<(Prober, SigningKey, SigningKey), ConfigError> {
    let prober_key = SigningKey::from_bytes(&prober_seed);
    let peer_key = SigningKey::from_bytes(&peer_seed);
    let mut peers = BTreeMap::new();
    peers.insert(String::from("peer-b"), peer_key.verifying_key());
    let prober = Prober::new(
        String::from("peer-a"),
        prober_key.clone(),
        scope.to_owned(),
        config,
        peers,
        now,
    )?;
    Ok((prober, prober_key, peer_key))
}

proptest! {
    #[test]
    fn config_validation_rejects_self_probe_and_zero_durations(
        prober_seed in arb_key_bytes(),
        interval in 0_u64..=100,
        jitter in 0_u64..=100,
        timeout in 0_u64..=100,
        ttl in 0_u64..=100,
        self_probe in prop::bool::ANY,
        now in 0_u64..=10_000,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let mut peers = BTreeMap::new();
        if self_probe {
            peers.insert(String::from("peer-a"), prober_key.verifying_key());
        } else {
            peers.insert(String::from("peer-b"), prober_key.verifying_key());
        }
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let res = Prober::new(
            String::from("peer-a"),
            prober_key,
            String::from("scope-1"),
            config,
            peers,
            now,
        );
        if self_probe {
            prop_assert_eq!(res.unwrap_err(), ConfigError::SelfProbe);
        } else if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.unwrap_err(), ConfigError::ZeroDuration);
        } else {
            let prober = res.map_err(|e| TestCaseError::fail(e.as_str()))?;
            prop_assert!(prober.is_enabled());
            prop_assert_eq!(prober.peer_count(), 1);
            prop_assert_eq!(prober.in_flight_count(), 0);
        }
    }

    #[test]
    fn roundtrip_probe_and_respond_marks_reachable_and_builds_observation(
        prober_seed in arb_key_bytes(),
        peer_seed in arb_key_bytes(),
        nonce in any::<[u8; 32]>(),
        config in arb_valid_config(),
        sent_at in 0_u64..=50_000,
        resp_offset in 0_u64..=1_000,
        recv_offset in 0_u64..=1_000,
    ) {
        let (mut prober, prober_key, peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, "scope-a", config, sent_at)
                .map_err(|e| TestCaseError::fail(e.as_str()))?;
        let req = prober
            .start("peer-b", nonce, sent_at)
            .map_err(|e| TestCaseError::fail(e.as_str()))?;
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.in_flight("peer-b"));

        let responded_at = sent_at.saturating_add(resp_offset % config.timeout);
        let received_at =
            responded_at.saturating_add(recv_offset % (req.expires_at - responded_at));
        let resp = respond(
            &peer_key,
            "peer-b",
            &req,
            &prober_key.verifying_key(),
            responded_at,
        )
        .map_err(|e| TestCaseError::fail(e.as_str()))?;

        prober
            .receive(&resp, received_at)
            .map_err(|e| TestCaseError::fail(e.as_str()))?;
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(received_at), 1);

        let ev = prober
            .evidence("peer-b", received_at)
            .ok_or_else(|| TestCaseError::fail("missing reachable evidence"))?;
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.expires_at, received_at.saturating_add(config.ttl));

        let obs = prober
            .observation(received_at)
            .ok_or_else(|| TestCaseError::fail("missing observation"))?;
        prop_assert_eq!(obs.observer.as_str(), "peer-a");
        prop_assert_eq!(obs.scope.as_str(), "scope-a");
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert!(prober.evidence("peer-b", ev.expires_at).is_none());
    }

    #[test]
    fn respond_rejects_wrong_target_bad_signature_and_expired_requests(
        prober_seed in arb_key_bytes(),
        peer_seed in arb_key_bytes(),
        nonce in any::<[u8; 32]>(),
        config in arb_valid_config(),
        sent_at in 0_u64..=50_000,
    ) {
        let (mut prober, prober_key, peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, "scope-a", config, sent_at)
                .map_err(|e| TestCaseError::fail(e.as_str()))?;
        let req = prober
            .start("peer-b", nonce, sent_at)
            .map_err(|e| TestCaseError::fail(e.as_str()))?;

        prop_assert_eq!(
            respond(&peer_key, "peer-c", &req, &prober_key.verifying_key(), sent_at),
            Err(RespondError::NotForMe)
        );

        let mut tampered = req.clone();
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(
            respond(&peer_key, "peer-b", &tampered, &prober_key.verifying_key(), sent_at),
            Err(RespondError::BadSignature)
        );

        prop_assert_eq!(
            respond(
                &peer_key,
                "peer-b",
                &req,
                &prober_key.verifying_key(),
                req.expires_at,
            ),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn receive_rejects_mismatches_without_mutation(
        prober_seed in arb_key_bytes(),
        peer_seed in arb_key_bytes(),
        nonce in any::<[u8; 32]>(),
        config in arb_valid_config(),
        sent_at in 0_u64..=50_000,
        mutation in 0_u8..=6,
    ) {
        let (mut prober, prober_key, peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, "scope-a", config, sent_at)
                .map_err(|e| TestCaseError::fail(e.as_str()))?;
        let req = prober
            .start("peer-b", nonce, sent_at)
            .map_err(|e| TestCaseError::fail(e.as_str()))?;
        let mut resp = respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), sent_at)
            .map_err(|e| TestCaseError::fail(e.as_str()))?;

        let (expected, recv_at) = match mutation {
            0 => {
                resp.prober = String::from("other-prober");
                (ProbeError::WrongProber, sent_at)
            }
            1 => {
                resp.scope = String::from("other-scope");
                (ProbeError::WrongScope, sent_at)
            }
            2 => {
                resp.nonce[0] ^= 0xff;
                (ProbeError::WrongNonce, sent_at)
            }
            3 => {
                resp.request_digest[0] ^= 0xff;
                (ProbeError::WrongRequest, sent_at)
            }
            4 => (ProbeError::Late, req.expires_at),
            5 => {
                resp.responded_at = sent_at.saturating_add(1);
                (ProbeError::BadTime, sent_at)
            }
            _ => {
                resp.signature[0] ^= 0x01;
                (ProbeError::BadSignature, sent_at)
            }
        };

        let result = prober.receive(&resp, recv_at);
        prop_assert_eq!(result, Err(expected));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.fresh_evidence_count(sent_at), 0);
    }

    #[test]
    fn expire_marks_timed_out_probes_unreachable_and_disable_clears_state(
        prober_seed in arb_key_bytes(),
        peer_seed in arb_key_bytes(),
        nonce in any::<[u8; 32]>(),
        config in arb_valid_config(),
        sent_at in 0_u64..=50_000,
    ) {
        let (mut prober, _prober_key, _peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, "scope-a", config, sent_at)
                .map_err(|e| TestCaseError::fail(e.as_str()))?;
        let req = prober
            .start("peer-b", nonce, sent_at)
            .map_err(|e| TestCaseError::fail(e.as_str()))?;

        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec![String::from("peer-b")]);
        prop_assert_eq!(prober.in_flight_count(), 0);

        let ev = prober
            .evidence("peer-b", req.expires_at)
            .ok_or_else(|| TestCaseError::fail("missing unreachable evidence"))?;
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 0);
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.due(req.expires_at).is_empty());

        prober.enable(req.expires_at.saturating_add(10));
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(
            prober.due(req.expires_at.saturating_add(10)),
            vec![String::from("peer-b")]
        );
    }

    #[test]
    fn evidence_freshness_and_start_saturating_math_near_u64_max(
        prober_seed in arb_key_bytes(),
        peer_seed in arb_key_bytes(),
        nonce in any::<[u8; 32]>(),
        offset in 0_u64..=100,
        now in any::<u64>(),
    ) {
        let config = ProbeConfig {
            interval: u64::MAX,
            jitter: u64::MAX,
            timeout: u64::MAX,
            ttl: u64::MAX,
        };
        let sent_at = u64::MAX.saturating_sub(offset);
        let (mut prober, _prober_key, _peer_key) =
            make_single_peer_prober(prober_seed, peer_seed, "scope-max", config, sent_at)
                .map_err(|e| TestCaseError::fail(e.as_str()))?;
        let req = prober
            .start("peer-b", nonce, sent_at)
            .map_err(|e| TestCaseError::fail(e.as_str()))?;
        prop_assert_eq!(req.expires_at, u64::MAX);

        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at: sent_at,
            expires_at: u64::MAX,
        };
        prop_assert_eq!(ev.is_fresh(now), now < u64::MAX);
        prop_assert_eq!(ev.remaining_ttl(now), u64::MAX.saturating_sub(now));
    }
}
