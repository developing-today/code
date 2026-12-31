#![forbid(unsafe_code)]

//! Cross-module integration property tests for
//! [`id_sync::federation::slices::b24_topology_probe`].
//!
//! Verifies `Prober::new` configuration validation (`SelfProbe`, `ZeroDuration`),
//! signed `start -> respond -> receive` lifecycle and `RouteObservation` expiry
//! bounds, refusal of tampered/replayed/late responses without mutating state,
//! `respond()` precedence (`NotForMe`, `BadSignature`, `Expired`), `expire()`
//! unreachable marking, `disable()`/`enable()` rollback, and saturating
//! `Evidence::is_fresh`/`remaining_ttl` arithmetic (Refs #10265).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn timestamp_strategy() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn bounded_time_strategy() -> impl Strategy<Value = u64> {
    0_u64..1_000_000_000_u64
}

fn positive_duration_strategy() -> impl Strategy<Value = u64> {
    1_u64..10_000_u64
}

fn make_prober(
    prober_seed: [u8; 32],
    peer_seed: [u8; 32],
    config: ProbeConfig,
    now: u64,
) -> Result<(Prober, SigningKey, SigningKey), ConfigError> {
    let prober_key = SigningKey::from_bytes(&prober_seed);
    let peer_key = SigningKey::from_bytes(&peer_seed);
    let mut peers = BTreeMap::new();
    peers.insert("peer-b".to_owned(), peer_key.verifying_key());
    let prober = Prober::new(
        "peer-a".to_owned(),
        prober_key.clone(),
        "scope-prop".to_owned(),
        config,
        peers,
        now,
    )?;
    Ok((prober, prober_key, peer_key))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `Prober::new` rejects self-probing first and zero `timeout` or `ttl`
    /// second, and accepts all positive durations when `me` is not in `peers`.
    #[test]
    fn prober_new_rejects_self_probe_and_zero_durations(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        include_self in any::<bool>(),
        interval in 0_u64..10_000_u64,
        jitter in 0_u64..10_000_u64,
        timeout in prop_oneof![Just(0_u64), 1_u64..10_000_u64],
        ttl in prop_oneof![Just(0_u64), 1_u64..10_000_u64],
        now in bounded_time_strategy(),
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_key.verifying_key());
        if include_self {
            peers.insert("peer-a".to_owned(), prober_key.verifying_key());
        }

        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let res = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "scope-prop".to_owned(),
            config,
            peers,
            now,
        );

        if include_self {
            prop_assert_eq!(res.err(), Some(ConfigError::SelfProbe));
        } else if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.err(), Some(ConfigError::ZeroDuration));
        } else {
            prop_assert!(res.is_ok());
            if let Ok(prober) = res {
                prop_assert!(prober.is_enabled());
                prop_assert_eq!(prober.peer_count(), 1);
                prop_assert_eq!(prober.in_flight_count(), 0);
                prop_assert_eq!(prober.due(now), vec!["peer-b".to_owned()]);
            }
        }
    }

    /// A valid signed `start -> respond -> receive` exchange clears in-flight
    /// state, records `Reachable` evidence with exact TTL expiry, and emits a
    /// matching `RouteObservation` until expiry.
    #[test]
    fn signed_probe_roundtrip_updates_evidence_and_observation(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        interval in 0_u64..10_000_u64,
        jitter in 0_u64..10_000_u64,
        timeout in 2_u64..10_000_u64,
        ttl in positive_duration_strategy(),
        start_now in bounded_time_strategy(),
        respond_frac in 0_u64..100_u64,
        receive_frac in 0_u64..100_u64,
    ) {
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let Ok((mut prober, prober_key, peer_key)) =
            make_prober(prober_seed, peer_seed, config, start_now)
        else {
            prop_assert!(false, "valid config should construct Prober");
            return Ok(());
        };

        let Ok(req) = prober.start("peer-b", nonce, start_now) else {
            prop_assert!(false, "start should succeed for configured idle peer");
            return Ok(());
        };
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, start_now), Err(ProbeError::InFlight));

        let respond_offset = (timeout - 1).min((timeout * respond_frac) / 100);
        let respond_at = start_now + respond_offset;
        let max_receive_extra = (timeout - 1) - respond_offset;
        let receive_at = respond_at + ((max_receive_extra * receive_frac) / 100);

        let Ok(resp) = respond(
            &peer_key,
            "peer-b",
            &req,
            &prober_key.verifying_key(),
            respond_at,
        ) else {
            prop_assert!(false, "respond should succeed before timeout");
            return Ok(());
        };

        prop_assert_eq!(prober.receive(&resp, receive_at), Ok(()));
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 0);

        let expected_expiry = receive_at.saturating_add(ttl);
        let ev = prober.evidence("peer-b", receive_at);
        prop_assert_eq!(
            ev,
            Some(Evidence {
                status: LinkStatus::Reachable,
                observed_at: receive_at,
                expires_at: expected_expiry,
            })
        );
        prop_assert_eq!(prober.fresh_evidence_count(receive_at), 1);
        prop_assert_eq!(prober.evidence("peer-b", expected_expiry), None);
        prop_assert_eq!(prober.fresh_evidence_count(expected_expiry), 0);

        let obs = prober.observation(receive_at);
        prop_assert!(obs.is_some());
        if let Some(o) = obs {
            prop_assert_eq!(o.observer, "peer-a");
            prop_assert_eq!(o.scope, "scope-prop");
            prop_assert_eq!(o.observed_at, receive_at);
            prop_assert_eq!(o.expires_at, expected_expiry);
            prop_assert_eq!(o.links.get("peer-b"), Some(&LinkStatus::Reachable));
        }
        prop_assert_eq!(prober.observation(expected_expiry), None);
    }

    /// Tampered, misdirected, out-of-window, or late responses are refused
    /// with their exact `ProbeError` and leave in-flight and evidence state
    /// completely unchanged.
    #[test]
    fn tampered_or_late_responses_are_rejected_without_state_change(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in 2_u64..10_000_u64,
        ttl in positive_duration_strategy(),
        start_now in 1_u64..1_000_000_000_u64,
    ) {
        let config = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        let Ok((mut prober, prober_key, peer_key)) =
            make_prober(prober_seed, peer_seed, config, start_now)
        else {
            prop_assert!(false, "valid config should construct Prober");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, start_now) else {
            prop_assert!(false, "start should succeed");
            return Ok(());
        };
        let Ok(valid_resp) = respond(
            &peer_key,
            "peer-b",
            &req,
            &prober_key.verifying_key(),
            start_now,
        ) else {
            prop_assert!(false, "respond should succeed");
            return Ok(());
        };

        let mut wrong_prober = valid_resp.clone();
        wrong_prober.prober = "peer-z".to_owned();
        prop_assert_eq!(prober.receive(&wrong_prober, start_now), Err(ProbeError::WrongProber));

        let mut wrong_scope = valid_resp.clone();
        wrong_scope.scope = "other-scope".to_owned();
        prop_assert_eq!(prober.receive(&wrong_scope, start_now), Err(ProbeError::WrongScope));

        let mut wrong_nonce = valid_resp.clone();
        wrong_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_nonce, start_now), Err(ProbeError::WrongNonce));

        let mut wrong_digest = valid_resp.clone();
        wrong_digest.request_digest[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&wrong_digest, start_now), Err(ProbeError::WrongRequest));

        prop_assert_eq!(
            prober.receive(&valid_resp, start_now + timeout),
            Err(ProbeError::Late)
        );

        let mut bad_time = valid_resp.clone();
        bad_time.responded_at = start_now - 1;
        prop_assert_eq!(prober.receive(&bad_time, start_now), Err(ProbeError::BadTime));

        let mut bad_sig = valid_resp;
        bad_sig.signature[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_sig, start_now), Err(ProbeError::BadSignature));

        // All refusals must leave in-flight and evidence untouched.
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.evidence("peer-b", start_now), None);
    }

    /// `respond` checks target identity, prober signature, and expiry in exact
    /// precedence order (`NotForMe` -> `BadSignature` -> `Expired`).
    #[test]
    fn respond_enforces_target_signature_and_expiry_precedence(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in positive_duration_strategy(),
        start_now in bounded_time_strategy(),
    ) {
        let config = ProbeConfig {
            interval: 60,
            jitter: 5,
            timeout,
            ttl: 60,
        };
        let Ok((mut prober, prober_key, peer_key)) =
            make_prober(prober_seed, peer_seed, config, start_now)
        else {
            prop_assert!(false, "valid config should construct Prober");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, start_now) else {
            prop_assert!(false, "start should succeed");
            return Ok(());
        };

        prop_assert_eq!(
            respond(
                &peer_key,
                "peer-other",
                &req,
                &prober_key.verifying_key(),
                start_now + timeout,
            ),
            Err(RespondError::NotForMe)
        );

        let mut bad_sig_req = req.clone();
        bad_sig_req.signature[0] ^= 0x80;
        prop_assert_eq!(
            respond(
                &peer_key,
                "peer-b",
                &bad_sig_req,
                &prober_key.verifying_key(),
                start_now + timeout,
            ),
            Err(RespondError::BadSignature)
        );

        prop_assert_eq!(
            respond(
                &peer_key,
                "peer-b",
                &req,
                &prober_key.verifying_key(),
                start_now + timeout,
            ),
            Err(RespondError::Expired)
        );
    }

    /// `expire` marks timed-out probes `Unreachable` at `request.expires_at`,
    /// and `disable`/`enable` drops all probe-derived state while preserving
    /// configured peers.
    #[test]
    fn expire_marks_unreachable_and_disable_clears_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        timeout in positive_duration_strategy(),
        ttl in positive_duration_strategy(),
        start_now in bounded_time_strategy(),
    ) {
        let config = ProbeConfig {
            interval: 60,
            jitter: 5,
            timeout,
            ttl,
        };
        let Ok((mut prober, _prober_key, _peer_key)) =
            make_prober(prober_seed, peer_seed, config, start_now)
        else {
            prop_assert!(false, "valid config should construct Prober");
            return Ok(());
        };
        let Ok(req) = prober.start("peer-b", nonce, start_now) else {
            prop_assert!(false, "start should succeed");
            return Ok(());
        };

        prop_assert!(prober.expire(req.expires_at - 1).is_empty());
        prop_assert!(prober.in_flight("peer-b"));

        let expired = prober.expire(req.expires_at);
        prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert_eq!(
            prober.evidence("peer-b", req.expires_at),
            Some(Evidence {
                status: LinkStatus::Unreachable,
                observed_at: req.expires_at,
                expires_at: req.expires_at.saturating_add(ttl),
            })
        );

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(req.expires_at), 0);
        prop_assert!(prober.due(req.expires_at).is_empty());
        prop_assert_eq!(
            prober.start("peer-b", nonce, req.expires_at),
            Err(ProbeError::Disabled)
        );

        let resume_at = req.expires_at.saturating_add(10);
        prober.enable(resume_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(resume_at), vec!["peer-b".to_owned()]);
    }

    /// `Evidence::is_fresh` and `remaining_ttl` stay consistent and saturate
    /// cleanly at `0` across all `u64` timestamps.
    #[test]
    fn evidence_freshness_and_remaining_ttl_saturate_cleanly(
        observed_at in timestamp_strategy(),
        expires_at in timestamp_strategy(),
        now in timestamp_strategy(),
        reachable in any::<bool>(),
    ) {
        let ev = Evidence {
            status: if reachable {
                LinkStatus::Reachable
            } else {
                LinkStatus::Unreachable
            },
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
        prop_assert_eq!(ev.remaining_ttl(now) > 0, ev.is_fresh(now));
    }
}
