//! Property-based audit suite for `id_sync::federation::slices::b24_topology_probe`.
//!
//! Run: `002038` (`2027-01-02T00:20:38Z` / `2027-01-01T18:20:38-06:00`, Refs #10265).
//! Statically audited only (`compiled_by_producer: false`).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn valid_config(interval: u64, jitter: u64, timeout: u64, ttl: u64) -> ProbeConfig {
    ProbeConfig {
        interval,
        jitter,
        timeout,
        ttl,
    }
}

proptest! {
    /// `Evidence::is_fresh` is strictly `now < expires_at`, and
    /// `remaining_ttl` equals `expires_at.saturating_sub(now)`.
    #[test]
    fn evidence_freshness_and_ttl_saturate_cleanly(
        observed_at in any::<u64>(),
        ttl in any::<u64>(),
        now in any::<u64>(),
    ) {
        let expires_at = observed_at.saturating_add(ttl);
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
        if now >= expires_at {
            prop_assert_eq!(ev.remaining_ttl(now), 0);
        }
    }

    /// `Prober::new` refuses self-probing and zero `timeout`/`ttl` cleanly.
    #[test]
    fn prober_new_enforces_config_invariants(
        interval in any::<u64>(),
        jitter in any::<u64>(),
        timeout in 1_u64..=10_000_u64,
        ttl in 1_u64..=10_000_u64,
        now in 0_u64..=10_000_u64,
    ) {
        let me_key = SigningKey::from_bytes(&[1_u8; 32]);
        let mut self_peers = BTreeMap::new();
        self_peers.insert(String::from("node-a"), me_key.verifying_key());
        let self_res = Prober::new(
            String::from("node-a"),
            me_key.clone(),
            String::from("scope"),
            valid_config(interval, jitter, timeout, ttl),
            self_peers,
            now,
        );
        prop_assert_eq!(self_res.err(), Some(ConfigError::SelfProbe));

        let peer_key = SigningKey::from_bytes(&[2_u8; 32]);
        let mut peers = BTreeMap::new();
        peers.insert(String::from("node-b"), peer_key.verifying_key());
        let zero_timeout = Prober::new(
            String::from("node-a"),
            me_key.clone(),
            String::from("scope"),
            valid_config(interval, jitter, 0, ttl),
            peers.clone(),
            now,
        );
        prop_assert_eq!(zero_timeout.err(), Some(ConfigError::ZeroDuration));

        let zero_ttl = Prober::new(
            String::from("node-a"),
            me_key,
            String::from("scope"),
            valid_config(interval, jitter, timeout, 0),
            peers,
            now,
        );
        prop_assert_eq!(zero_ttl.err(), Some(ConfigError::ZeroDuration));
    }

    /// Valid probe round-trip marks the peer reachable, rejects replay as
    /// `Unsolicited`, expires evidence strictly at `received_at + ttl`, and
    /// `disable`/`enable` drops derived state without losing configured peers.
    #[test]
    fn prober_round_trip_and_disable_lifecycle(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        start_at in 0_u64..=100_000_u64,
        rtt in 0_u64..=50_u64,
        timeout in 51_u64..=500_u64,
        ttl in 1_u64..=500_u64,
    ) {
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert(String::from("peer-b"), peer_key.verifying_key());

        let mut prober = match Prober::new(
            String::from("peer-a"),
            prober_key.clone(),
            String::from("scope-x"),
            valid_config(30, 10, timeout, ttl),
            peers,
            start_at,
        ) {
            Ok(p) => p,
            Err(e) => {
                prop_assert!(false, "unexpected config error: {e:?}");
                return Ok(());
            }
        };

        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(start_at), vec![String::from("peer-b")]);

        let req = match prober.start("peer-b", nonce, start_at) {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "unexpected start error: {e:?}");
                return Ok(());
            }
        };
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(prober.start("peer-b", nonce, start_at), Err(ProbeError::InFlight));

        let resp_at = start_at.saturating_add(rtt);
        let resp = match respond(&peer_key, "peer-b", &req, &prober_key.verifying_key(), resp_at) {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "unexpected respond error: {e:?}");
                return Ok(());
            }
        };

        let bad_target = respond(&peer_key, "other", &req, &prober_key.verifying_key(), resp_at);
        prop_assert_eq!(bad_target, Err(RespondError::NotForMe));

        prop_assert_eq!(prober.receive(&resp, resp_at), Ok(()));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.receive(&resp, resp_at), Err(ProbeError::Unsolicited));
        prop_assert_eq!(prober.fresh_evidence_count(resp_at), 1);

        let exp_at = resp_at.saturating_add(ttl);
        prop_assert_eq!(prober.fresh_evidence_count(exp_at), 0);
        prop_assert!(prober.observation(exp_at).is_none());

        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.fresh_evidence_count(resp_at), 0);
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.start("peer-b", nonce, resp_at), Err(ProbeError::Disabled));

        prober.enable(exp_at);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(exp_at), vec![String::from("peer-b")]);
    }
}

#[test]
fn domain_prefixes_and_error_labels_are_distinct() {
    assert_ne!(REQUEST_DOMAIN, RESPONSE_DOMAIN);
    assert!(!REQUEST_DOMAIN.is_empty());
    assert!(!RESPONSE_DOMAIN.is_empty());

    let probe_labels: BTreeSet<&str> = [
        ProbeError::Disabled,
        ProbeError::UnknownPeer,
        ProbeError::InFlight,
        ProbeError::Unsolicited,
        ProbeError::WrongProber,
        ProbeError::WrongScope,
        ProbeError::WrongNonce,
        ProbeError::WrongRequest,
        ProbeError::BadTime,
        ProbeError::Late,
        ProbeError::BadSignature,
    ]
    .into_iter()
    .map(ProbeError::as_str)
    .collect();
    assert_eq!(probe_labels.len(), 11);

    let respond_labels: BTreeSet<&str> = [
        RespondError::NotForMe,
        RespondError::BadSignature,
        RespondError::Expired,
    ]
    .into_iter()
    .map(RespondError::as_str)
    .collect();
    assert_eq!(respond_labels.len(), 3);

    let config_labels: BTreeSet<&str> = [ConfigError::SelfProbe, ConfigError::ZeroDuration]
        .into_iter()
        .map(ConfigError::as_str)
        .collect();
    assert_eq!(config_labels.len(), 2);
}
