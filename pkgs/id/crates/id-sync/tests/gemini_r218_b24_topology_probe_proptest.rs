//! Property-based integration tests for `id_sync::federation::slices::b24_topology_probe`
//! (Refs #10265).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Nonce, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn key_for(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn config_strategy() -> impl Strategy<Value = ProbeConfig> {
    (
        1_u64..=600,
        0_u64..=120,
        1_u64..=300,
        1_u64..=1_800,
    )
        .prop_map(|(interval, jitter, timeout, ttl)| ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        })
}

fn make_prober(
    me: &str,
    my_seed: u8,
    peer: &str,
    peer_seed: u8,
    config: ProbeConfig,
    now: u64,
) -> Result<Prober, TestCaseError> {
    let mut peers = BTreeMap::new();
    peers.insert(peer.to_owned(), key_for(peer_seed).verifying_key());
    Prober::new(
        me.to_owned(),
        key_for(my_seed),
        "scope-mesh".to_owned(),
        config,
        peers,
        now,
    )
    .map_err(|err| TestCaseError::fail(format!("Prober::new failed: {err:?}")))
}

proptest! {
    #[test]
    fn config_rejects_self_probe_and_zero_durations(
        interval in 0_u64..=100,
        jitter in 0_u64..=50,
        timeout in 0_u64..=10,
        ttl in 0_u64..=10,
        now in 0_u64..10_000,
    ) {
        let mut self_peers = BTreeMap::new();
        self_peers.insert("node-a".to_owned(), key_for(1).verifying_key());
        let valid_cfg = ProbeConfig {
            interval: 30,
            jitter: 5,
            timeout: 10,
            ttl: 60,
        };
        let self_res = Prober::new(
            "node-a".to_owned(),
            key_for(1),
            "scope".to_owned(),
            valid_cfg,
            self_peers,
            now,
        );
        prop_assert_eq!(self_res.err(), Some(ConfigError::SelfProbe));

        if timeout == 0 || ttl == 0 {
            let mut peers = BTreeMap::new();
            peers.insert("node-b".to_owned(), key_for(2).verifying_key());
            let zero_cfg = ProbeConfig {
                interval,
                jitter,
                timeout,
                ttl,
            };
            let zero_res = Prober::new(
                "node-a".to_owned(),
                key_for(1),
                "scope".to_owned(),
                zero_cfg,
                peers,
                now,
            );
            prop_assert_eq!(zero_res.err(), Some(ConfigError::ZeroDuration));
        }
    }

    #[test]
    fn valid_probe_round_trip_records_reachable_evidence_and_observation(
        config in config_strategy(),
        nonce in any::<Nonce>(),
        start_now in 1_000_u64..50_000,
        resp_offset_frac in 0_u64..100,
    ) {
        let my_key = key_for(10);
        let peer_key = key_for(20);
        let mut prober = make_prober("node-a", 10, "node-b", 20, config, start_now)?;

        prop_assert_eq!(prober.due(start_now), vec!["node-b".to_owned()]);
        let req = prober
            .start("node-b", nonce, start_now)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("node-b", nonce, start_now), Err(ProbeError::InFlight));

        let offset = resp_offset_frac % config.timeout;
        let resp_now = start_now.saturating_add(offset);
        let resp = respond(&peer_key, "node-b", &req, &my_key.verifying_key(), resp_now)
            .map_err(|err| TestCaseError::fail(format!("respond failed: {err:?}")))?;

        let recv_res = prober.receive(&resp, resp_now);
        prop_assert_eq!(recv_res, Ok(()));
        prop_assert!(!prober.in_flight("node-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let Some(ev) = prober.evidence("node-b", resp_now) else {
            return Err(TestCaseError::fail("expected fresh evidence after receive"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, resp_now);
        prop_assert_eq!(ev.expires_at, resp_now.saturating_add(config.ttl));
        prop_assert!(ev.is_fresh(resp_now));
        prop_assert_eq!(ev.remaining_ttl(resp_now), config.ttl);

        let Some(obs) = prober.observation(resp_now) else {
            return Err(TestCaseError::fail("expected RouteObservation after receive"));
        };
        prop_assert_eq!(obs.observer, "node-a");
        prop_assert_eq!(obs.scope, "scope-mesh");
        prop_assert_eq!(obs.links.get("node-b"), Some(&LinkStatus::Reachable));
    }

    #[test]
    fn tampered_responses_are_refused_without_mutating_in_flight(
        config in config_strategy(),
        nonce in any::<Nonce>(),
        start_now in 1_000_u64..50_000,
    ) {
        let my_key = key_for(11);
        let peer_key = key_for(21);
        let mut prober = make_prober("node-a", 11, "node-b", 21, config, start_now)?;
        let req = prober
            .start("node-b", nonce, start_now)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;
        let base_resp = respond(&peer_key, "node-b", &req, &my_key.verifying_key(), start_now)
            .map_err(|err| TestCaseError::fail(format!("respond failed: {err:?}")))?;

        let mut bad_prober = base_resp.clone();
        bad_prober.prober = "node-x".to_owned();
        prop_assert_eq!(prober.receive(&bad_prober, start_now), Err(ProbeError::WrongProber));

        let mut bad_scope = base_resp.clone();
        bad_scope.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&bad_scope, start_now), Err(ProbeError::WrongScope));

        let mut bad_nonce = base_resp.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_nonce, start_now), Err(ProbeError::WrongNonce));

        let mut bad_digest = base_resp.clone();
        bad_digest.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_digest, start_now), Err(ProbeError::WrongRequest));

        let mut bad_sig = base_resp.clone();
        bad_sig.signature[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_sig, start_now), Err(ProbeError::BadSignature));

        prop_assert_eq!(
            prober.receive(&base_resp, start_now.saturating_add(config.timeout)),
            Err(ProbeError::Late)
        );

        // None of the refusals cleared the in-flight probe or wrote evidence.
        prop_assert!(prober.in_flight("node-b"));
        prop_assert_eq!(prober.evidence("node-b", start_now), None);
    }

    #[test]
    fn respond_enforces_target_signature_and_expiry(
        config in config_strategy(),
        nonce in any::<Nonce>(),
        start_now in 1_000_u64..50_000,
    ) {
        let my_key = key_for(12);
        let peer_key = key_for(22);
        let wrong_key = key_for(99);
        let mut prober = make_prober("node-a", 12, "node-b", 22, config, start_now)?;
        let req = prober
            .start("node-b", nonce, start_now)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;

        prop_assert_eq!(
            respond(&peer_key, "node-c", &req, &my_key.verifying_key(), start_now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&peer_key, "node-b", &req, &wrong_key.verifying_key(), start_now),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(
                &peer_key,
                "node-b",
                &req,
                &my_key.verifying_key(),
                start_now.saturating_add(config.timeout)
            ),
            Err(RespondError::Expired)
        );
    }

    #[test]
    fn expire_marks_timed_out_peer_unreachable_until_ttl_elapses(
        config in config_strategy(),
        nonce in any::<Nonce>(),
        start_now in 1_000_u64..50_000,
    ) {
        let mut prober = make_prober("node-a", 13, "node-b", 23, config, start_now)?;
        let req = prober
            .start("node-b", nonce, start_now)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;

        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["node-b".to_owned()]);
        prop_assert!(!prober.in_flight("node-b"));

        let Some(ev) = prober.evidence("node-b", req.expires_at) else {
            return Err(TestCaseError::fail("expected Unreachable evidence at timeout"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);
        prop_assert_eq!(ev.observed_at, req.expires_at);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 1);

        // Once evidence TTL expires, both evidence and observation disappear.
        prop_assert_eq!(prober.evidence("node-b", ev.expires_at), None);
        prop_assert_eq!(prober.fresh_evidence_count(ev.expires_at), 0);
        prop_assert_eq!(prober.observation(ev.expires_at), None);
    }

    #[test]
    fn disable_drops_state_and_enable_restores_due_peers(
        config in config_strategy(),
        nonce in any::<Nonce>(),
        start_now in 1_000_u64..50_000,
        resume_delta in 1_u64..=1_000,
    ) {
        let mut prober = make_prober("node-a", 14, "node-b", 24, config, start_now)?;
        let _req = prober
            .start("node-b", nonce, start_now)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(start_now), 0);
        prop_assert!(prober.due(start_now).is_empty());
        prop_assert_eq!(prober.start("node-b", nonce, start_now), Err(ProbeError::Disabled));

        let resume_now = start_now.saturating_add(resume_delta);
        prober.enable(resume_now);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_now), vec!["node-b".to_owned()]);
    }
}
