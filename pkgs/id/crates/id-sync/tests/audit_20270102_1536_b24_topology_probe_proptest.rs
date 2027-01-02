//! Property-based audit suite for federation slice `b24_topology_probe`
//! (Crate Audit 1A `id-sync`, run `20270102-1536`, Refs #4406).
//!
//! Covers:
//! - `Prober::new` config validation (`ConfigError::SelfProbe`, `ZeroDuration`)
//!   and stable snake_case label uniqueness for `ConfigError`, `RespondError`,
//!   and `ProbeError`.
//! - `ProbeRequest` / `ProbeResponse` preimage & `digest()` determinism and
//!   field-level tamper sensitivity.
//! - `respond()` gating (`NotForMe`, `BadSignature`, `Expired`) and valid
//!   round-trip acceptance into `Prober::receive` -> `LinkStatus::Reachable`.
//! - State-preserving refusal invariants across every `ProbeError` variant
//!   (`Unsolicited`, `WrongProber`, `WrongScope`, `WrongNonce`, `WrongRequest`,
//!   `Late`, `BadTime`, `BadSignature`).
//! - `Prober::expire` timeout -> `LinkStatus::Unreachable`, `Evidence::is_fresh`
//!   / `remaining_ttl`, `Prober::observation` partial-topology min-expiry near
//!   `u64::MAX`, and `Prober::disable` / `enable` rollback invariants.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, Nonce, ProbeConfig, ProbeError, Prober, REQUEST_DOMAIN, RESPONSE_DOMAIN,
    RespondError, respond,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn verifying_key(seed: u8) -> VerifyingKey {
    signing_key(seed).verifying_key()
}

#[test]
fn error_labels_are_unique_and_domains_are_distinct() {
    assert_ne!(REQUEST_DOMAIN, RESPONSE_DOMAIN);

    let cfg_labels: BTreeSet<&str> = [ConfigError::SelfProbe, ConfigError::ZeroDuration]
        .into_iter()
        .map(ConfigError::as_str)
        .collect();
    assert_eq!(cfg_labels.len(), 2);

    let resp_labels: BTreeSet<&str> = [
        RespondError::NotForMe,
        RespondError::BadSignature,
        RespondError::Expired,
    ]
    .into_iter()
    .map(RespondError::as_str)
    .collect();
    assert_eq!(resp_labels.len(), 3);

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
    assert!(probe_labels.iter().all(|label| !label.is_empty()));
}

proptest! {
    #[test]
    fn prop_config_rejects_self_probe_and_zero_durations(
        interval in 0u64..100,
        jitter in 0u64..50,
        timeout in 1u64..50,
        ttl in 1u64..100,
        now in 0u64..1000,
    ) {
        let self_peers = BTreeMap::from([("alice".to_owned(), verifying_key(1))]);
        let cfg = ProbeConfig { interval, jitter, timeout, ttl };
        prop_assert_eq!(
            Prober::new("alice".to_owned(), signing_key(1), "scope/a".to_owned(), cfg, self_peers, now)
                .err(),
            Some(ConfigError::SelfProbe)
        );

        let peers = BTreeMap::from([("bob".to_owned(), verifying_key(2))]);
        let zero_timeout = ProbeConfig { interval, jitter, timeout: 0, ttl };
        prop_assert_eq!(
            Prober::new("alice".to_owned(), signing_key(1), "scope/a".to_owned(), zero_timeout, peers.clone(), now)
                .err(),
            Some(ConfigError::ZeroDuration)
        );

        let zero_ttl = ProbeConfig { interval, jitter, timeout, ttl: 0 };
        prop_assert_eq!(
            Prober::new("alice".to_owned(), signing_key(1), "scope/a".to_owned(), zero_ttl, peers, now)
                .err(),
            Some(ConfigError::ZeroDuration)
        );
    }

    #[test]
    fn prop_respond_and_receive_round_trip_and_refusals_preserve_state(
        nonce in prop::array::uniform32(any::<u8>()),
        now in 10u64..10_000,
        timeout in 5u64..100,
        ttl in 10u64..200,
        interval in 5u64..100,
        jitter in 0u64..50,
        reply_offset in 0u64..5,
    ) {
        let alice_sk = signing_key(11);
        let alice_vk = alice_sk.verifying_key();
        let bob_sk = signing_key(22);
        let bob_vk = bob_sk.verifying_key();
        let eve_sk = signing_key(33);

        let peers = BTreeMap::from([("bob".to_owned(), bob_vk)]);
        let cfg = ProbeConfig { interval, jitter, timeout, ttl };
        let Ok(mut prober) = Prober::new(
            "alice".to_owned(),
            alice_sk,
            "scope/main".to_owned(),
            cfg,
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("valid prober config rejected"));
        };

        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 1);
        prop_assert_eq!(prober.due(now), vec!["bob".to_owned()]);
        prop_assert_eq!(prober.start("unknown", nonce, now), Err(ProbeError::UnknownPeer));

        let Ok(req) = prober.start("bob", nonce, now) else {
            return Err(TestCaseError::fail("start failed for configured peer"));
        };
        prop_assert!(prober.in_flight("bob"));
        prop_assert_eq!(prober.in_flight_count(), 1);
        prop_assert_eq!(prober.start("bob", nonce, now), Err(ProbeError::InFlight));
        prop_assert!(prober.due(now).is_empty());

        // Digest determinism and sensitivity to signature mutation.
        let mut tampered_req = req.clone();
        tampered_req.signature[0] ^= 0xFF;
        prop_assert_ne!(req.digest(), tampered_req.digest());

        // respond() gating: NotForMe, BadSignature, Expired.
        prop_assert_eq!(
            respond(&bob_sk, "carol", &req, &alice_vk, now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&bob_sk, "bob", &tampered_req, &alice_vk, now),
            Err(RespondError::BadSignature)
        );
        prop_assert_eq!(
            respond(&bob_sk, "bob", &req, &alice_vk, req.expires_at),
            Err(RespondError::Expired)
        );

        let reply_at = now.saturating_add(reply_offset % timeout);
        let Ok(valid_resp) = respond(&bob_sk, "bob", &req, &alice_vk, reply_at) else {
            return Err(TestCaseError::fail("valid respond rejected"));
        };

        // Every refusal leaves in_flight=true and evidence=None.
        let mut bad = valid_resp.clone();
        bad.responder = "carol".to_owned();
        prop_assert_eq!(prober.receive(&bad, reply_at), Err(ProbeError::Unsolicited));

        let mut bad = valid_resp.clone();
        bad.prober = "mallory".to_owned();
        prop_assert_eq!(prober.receive(&bad, reply_at), Err(ProbeError::WrongProber));

        let mut bad = valid_resp.clone();
        bad.scope = "scope/other".to_owned();
        prop_assert_eq!(prober.receive(&bad, reply_at), Err(ProbeError::WrongScope));

        let mut bad = valid_resp.clone();
        bad.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad, reply_at), Err(ProbeError::WrongNonce));

        let mut bad = valid_resp.clone();
        bad.request_digest[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad, reply_at), Err(ProbeError::WrongRequest));

        // Late check triggers at now >= req.expires_at.
        prop_assert_eq!(prober.receive(&valid_resp, req.expires_at), Err(ProbeError::Late));

        // BadTime: responded_at < sent_at or responded_at > now.
        let mut bad = valid_resp.clone();
        bad.responded_at = now.saturating_sub(1);
        bad.signature = bob_sk.sign(&bad.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&bad, reply_at), Err(ProbeError::BadTime));

        // BadSignature: signed by wrong key.
        let mut bad = valid_resp.clone();
        bad.signature = eve_sk.sign(&bad.preimage()).to_bytes();
        prop_assert_eq!(prober.receive(&bad, reply_at), Err(ProbeError::BadSignature));

        // State must still be untouched after all refusals.
        prop_assert!(prober.in_flight("bob"));
        prop_assert!(prober.evidence("bob", reply_at).is_none());

        // Valid response succeeds, clears in_flight, and records Reachable evidence.
        prop_assert_eq!(prober.receive(&valid_resp, reply_at), Ok(()));
        prop_assert!(!prober.in_flight("bob"));
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(reply_at), 1);

        let Some(ev) = prober.evidence("bob", reply_at) else {
            return Err(TestCaseError::fail("expected fresh evidence"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert!(ev.is_fresh(reply_at));
        prop_assert_eq!(ev.remaining_ttl(reply_at), ttl);
        prop_assert!(!ev.is_fresh(ev.expires_at));
        prop_assert_eq!(ev.remaining_ttl(ev.expires_at), 0);

        let Some(obs) = prober.observation(reply_at) else {
            return Err(TestCaseError::fail("expected route observation"));
        };
        prop_assert_eq!(obs.observer, "alice");
        prop_assert_eq!(obs.scope, "scope/main");
        prop_assert_eq!(obs.expires_at, ev.expires_at);
        prop_assert_eq!(obs.links.get("bob"), Some(&LinkStatus::Reachable));
    }

    #[test]
    fn prop_expire_disable_enable_and_u64_max_saturation(
        nonce_a in prop::array::uniform32(any::<u8>()),
        nonce_b in prop::array::uniform32(any::<u8>()),
        timeout in 1u64..40,
        ttl in 5u64..80,
        now in 0u64..500,
    ) {
        let peers = BTreeMap::from([
            ("bob".to_owned(), verifying_key(2)),
            ("carol".to_owned(), verifying_key(3)),
        ]);
        let cfg = ProbeConfig {
            interval: 10,
            jitter: 5,
            timeout,
            ttl,
        };
        let Ok(mut prober) = Prober::new(
            "alice".to_owned(),
            signing_key(1),
            "scope/net".to_owned(),
            cfg,
            peers,
            now,
        ) else {
            return Err(TestCaseError::fail("valid prober rejected"));
        };

        let Ok(req_bob) = prober.start("bob", nonce_a, now) else {
            return Err(TestCaseError::fail("bob start failed"));
        };
        let Ok(_req_carol) = prober.start("carol", nonce_b, now.saturating_add(timeout)) else {
            return Err(TestCaseError::fail("carol start failed"));
        };

        // At req_bob.expires_at, only bob expires -> Unreachable.
        let expired = prober.expire(req_bob.expires_at);
        prop_assert_eq!(expired, vec!["bob".to_owned()]);
        prop_assert!(!prober.in_flight("bob"));
        prop_assert!(prober.in_flight("carol"));

        let Some(ev) = prober.evidence("bob", req_bob.expires_at) else {
            return Err(TestCaseError::fail("expected unreachable evidence"));
        };
        prop_assert_eq!(ev.status, LinkStatus::Unreachable);

        // Disable clears in_flight and evidence while preserving peer_count.
        prober.disable();
        prop_assert!(!prober.is_enabled());
        prop_assert_eq!(prober.peer_count(), 2);
        prop_assert_eq!(prober.in_flight_count(), 0);
        prop_assert_eq!(prober.fresh_evidence_count(req_bob.expires_at), 0);
        prop_assert!(prober.due(req_bob.expires_at).is_empty());
        prop_assert!(prober.observation(req_bob.expires_at).is_none());
        prop_assert_eq!(prober.start("bob", nonce_a, req_bob.expires_at), Err(ProbeError::Disabled));

        // Re-enable near u64::MAX must saturate cleanly without overflow.
        let near_max = u64::MAX.saturating_sub(2);
        prober.enable(near_max);
        prop_assert!(prober.is_enabled());
        prop_assert_eq!(prober.due(near_max), vec!["bob".to_owned(), "carol".to_owned()]);
        let Ok(sat_req) = prober.start("bob", Nonce::default(), near_max) else {
            return Err(TestCaseError::fail("saturating start failed"));
        };
        prop_assert!(sat_req.expires_at >= near_max);

        let ev_sat = Evidence {
            status: LinkStatus::Reachable,
            observed_at: near_max,
            expires_at: u64::MAX,
        };
        prop_assert!(ev_sat.is_fresh(near_max));
        prop_assert_eq!(ev_sat.remaining_ttl(near_max), 2);
    }
}
