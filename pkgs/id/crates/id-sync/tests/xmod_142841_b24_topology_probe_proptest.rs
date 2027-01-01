//! Integration property-based tests for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Focuses on error-label stability, saturating TTL/expiry math near `u64::MAX`,
//! configuration validation precedence, overflow-safe probe scheduling, and
//! partial observation aggregation (`Refs #10265`).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashSet};

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn peers_map(entries: &[(&str, &SigningKey)]) -> BTreeMap<String, VerifyingKey> {
    entries
        .iter()
        .map(|(id, key)| ((*id).to_owned(), key.verifying_key()))
        .collect()
}

#[test]
fn error_enum_labels_are_distinct_lowercase_snake() {
    let respond_labels = [
        RespondError::NotForMe.as_str(),
        RespondError::BadSignature.as_str(),
        RespondError::Expired.as_str(),
    ];
    let mut seen_respond = HashSet::new();
    for label in respond_labels {
        assert!(!label.is_empty());
        assert!(label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(seen_respond.insert(label));
    }

    let probe_labels = [
        ProbeError::Disabled.as_str(),
        ProbeError::UnknownPeer.as_str(),
        ProbeError::InFlight.as_str(),
        ProbeError::Unsolicited.as_str(),
        ProbeError::WrongProber.as_str(),
        ProbeError::WrongScope.as_str(),
        ProbeError::WrongNonce.as_str(),
        ProbeError::WrongRequest.as_str(),
        ProbeError::BadTime.as_str(),
        ProbeError::Late.as_str(),
        ProbeError::BadSignature.as_str(),
    ];
    let mut seen_probe = HashSet::new();
    for label in probe_labels {
        assert!(!label.is_empty());
        assert!(label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(seen_probe.insert(label));
    }

    let config_labels = [
        ConfigError::SelfProbe.as_str(),
        ConfigError::ZeroDuration.as_str(),
    ];
    let mut seen_config = HashSet::new();
    for label in config_labels {
        assert!(!label.is_empty());
        assert!(label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(seen_config.insert(label));
    }
}

proptest! {
    #[test]
    fn evidence_freshness_matches_positive_remaining_ttl(
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        reachable in any::<bool>(),
    ) {
        let status = if reachable {
            LinkStatus::Reachable
        } else {
            LinkStatus::Unreachable
        };
        let ev = Evidence {
            status,
            observed_at,
            expires_at,
        };

        let expected_fresh = now < expires_at;
        prop_assert_eq!(ev.is_fresh(now), expected_fresh);
        prop_assert_eq!(ev.remaining_ttl(now) > 0, expected_fresh);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
    }

    #[test]
    fn self_probe_error_takes_precedence_over_zero_duration(
        me in "[a-z0-9]{1,8}",
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in any::<u64>(),
        ttl in any::<u64>(),
        now in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&[1u8; 32]);
        let peers = peers_map(&[(&me, &key)]);
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let err = Prober::new(me, key, "scope".to_owned(), config, peers, now);
        prop_assert!(matches!(err, Err(ConfigError::SelfProbe)));
    }

    #[test]
    fn start_and_expire_saturate_without_overflow_near_u64_max(
        near_max_offset in 0u64..1000,
        timeout in 1u64..1000,
        ttl in 1u64..1000,
        interval in 0u64..1000,
        jitter in 0u64..1000,
        nonce in any::<[u8; 32]>(),
    ) {
        let now = u64::MAX.saturating_sub(near_max_offset);
        let prober_key = SigningKey::from_bytes(&[3u8; 32]);
        let peer_key = SigningKey::from_bytes(&[4u8; 32]);
        let peers = peers_map(&[("peer-b", &peer_key)]);
        let config = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };
        let prober_res = Prober::new(
            "peer-a".to_owned(),
            prober_key,
            "s".to_owned(),
            config,
            peers,
            now,
        );
        prop_assert!(prober_res.is_ok());
        if let Ok(mut prober) = prober_res {
            let req_res = prober.start("peer-b", nonce, now);
            prop_assert!(req_res.is_ok());
            if let Ok(req) = req_res {
                prop_assert_eq!(req.expires_at, now.saturating_add(timeout));
                prop_assert_eq!(prober.in_flight_count(), 1);
                let expired = prober.expire(u64::MAX);
                prop_assert_eq!(expired, vec!["peer-b".to_owned()]);
                prop_assert_eq!(prober.in_flight_count(), 0);
            }
        }
    }

    #[test]
    fn receive_updates_counters_and_observation_min_expiry(
        t0 in 0u64..10_000,
        delta1 in 1u64..50,
        delta2 in 1u64..50,
        ttl in 100u64..500,
        nonce1 in any::<[u8; 32]>(),
        nonce2 in any::<[u8; 32]>(),
    ) {
        let prober_key = SigningKey::from_bytes(&[11u8; 32]);
        let b_key = SigningKey::from_bytes(&[12u8; 32]);
        let c_key = SigningKey::from_bytes(&[13u8; 32]);
        let peers = peers_map(&[("peer-b", &b_key), ("peer-c", &c_key)]);
        let config = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 100,
            ttl,
        };
        let prober_res = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-obs".to_owned(),
            config,
            peers,
            t0,
        );
        prop_assert!(prober_res.is_ok());
        if let Ok(mut prober) = prober_res {
            let req_b = prober.start("peer-b", nonce1, t0);
            let req_c = prober.start("peer-c", nonce2, t0);
            prop_assert!(req_b.is_ok() && req_c.is_ok());
            if let (Ok(rb), Ok(rc)) = (req_b, req_c) {
                let recv_b_at = t0.saturating_add(delta1);
                let recv_c_at = recv_b_at.saturating_add(delta2);
                let resp_b = respond(&b_key, "peer-b", &rb, &prober_key.verifying_key(), recv_b_at);
                let resp_c = respond(&c_key, "peer-c", &rc, &prober_key.verifying_key(), recv_c_at);
                prop_assert!(resp_b.is_ok() && resp_c.is_ok());
                if let (Ok(sb), Ok(sc)) = (resp_b, resp_c) {
                    prop_assert_eq!(prober.receive(&sb, recv_b_at), Ok(()));
                    prop_assert_eq!(prober.receive(&sc, recv_c_at), Ok(()));
                    prop_assert_eq!(prober.in_flight_count(), 0);
                    prop_assert_eq!(prober.fresh_evidence_count(recv_c_at), 2);
                    if let Some(obs) = prober.observation(recv_c_at) {
                        prop_assert_eq!(obs.links.len(), 2);
                        prop_assert_eq!(obs.expires_at, recv_b_at.saturating_add(ttl));
                    } else {
                        prop_assert!(false, "expected observation with two fresh links");
                    }
                    prober.disable();
                    prop_assert!(!prober.is_enabled());
                    prop_assert_eq!(prober.fresh_evidence_count(recv_c_at), 0);
                    prop_assert!(prober.observation(recv_c_at).is_none());
                    prop_assert_eq!(prober.peer_count(), 2);
                }
            }
        }
    }
}
