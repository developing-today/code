//! Property-based tests for `federation::slices::b24_topology_probe`
//! (Run 224 audit, seed `2cda2e081ccca781`, Refs #10265 #9110 #4406).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::LinkStatus;
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, Evidence, Nonce, ProbeConfig, ProbeError, ProbeRequest, ProbeResponse, Prober,
    REQUEST_DOMAIN, RESPONSE_DOMAIN, RespondError, respond,
};
use proptest::prelude::*;

fn make_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

proptest! {
    /// Verifies that `ProbeRequest::preimage`/`digest` and `ProbeResponse::preimage`
    /// start with their domain prefixes and change whenever any bound field is altered.
    #[test]
    fn prop_preimage_and_digest_bind_every_field(
        prober in "[a-z0-9_-]{1,12}",
        target in "[a-z0-9_-]{1,12}",
        scope in "[a-z0-9_/:.-]{1,16}",
        nonce in any::<Nonce>(),
        sent_at in 0u64..=10_000,
        expires_delta in 1u64..=10_000,
        sig_byte in any::<u8>(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=255,
    ) {
        let req = ProbeRequest {
            prober: prober.clone(),
            target: target.clone(),
            scope: scope.clone(),
            nonce,
            sent_at,
            expires_at: sent_at.saturating_add(expires_delta),
            signature: [sig_byte; 64],
        };
        let pre = req.preimage();
        prop_assert!(pre.starts_with(REQUEST_DOMAIN));
        let digest = req.digest();

        // Altering nonce changes both preimage and digest.
        let mut alt_nonce = req.clone();
        alt_nonce.nonce[flip_idx] ^= flip_mask;
        prop_assert_ne!(alt_nonce.preimage(), pre.clone());
        prop_assert_ne!(alt_nonce.digest(), digest);

        // Altering expires_at changes both preimage and digest.
        let mut alt_exp = req.clone();
        alt_exp.expires_at = alt_exp.expires_at.wrapping_add(1);
        prop_assert_ne!(alt_exp.preimage(), pre.clone());
        prop_assert_ne!(alt_exp.digest(), digest);

        // Altering signature keeps preimage identical but changes digest.
        let mut alt_sig = req;
        alt_sig.signature[0] ^= flip_mask;
        prop_assert_eq!(alt_sig.preimage(), pre);
        prop_assert_ne!(alt_sig.digest(), digest);

        // ProbeResponse preimage starts with RESPONSE_DOMAIN and binds responded_at/digest.
        let resp = ProbeResponse {
            responder: target,
            prober,
            scope,
            nonce,
            request_digest: digest,
            responded_at: sent_at,
            signature: [0u8; 64],
        };
        let resp_pre = resp.preimage();
        prop_assert!(resp_pre.starts_with(RESPONSE_DOMAIN));
        let mut alt_resp = resp;
        alt_resp.responded_at = alt_resp.responded_at.wrapping_add(1);
        prop_assert_ne!(alt_resp.preimage(), resp_pre);
    }

    /// Verifies `respond()` validation precedence (`NotForMe` -> `BadSignature` -> `Expired`)
    /// and response field bindings on a valid request.
    #[test]
    fn prop_respond_validates_target_signature_and_expiry_precedence(
        prober_seed in 1u8..=100,
        responder_seed in 101u8..=200,
        nonce in any::<Nonce>(),
        sent_at in 10u64..=10_000,
        timeout in 2u64..=500,
        answer_offset in 0u64..=500,
    ) {
        let prober_key = make_key(prober_seed);
        let responder_key = make_key(responder_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), responder_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl: 120,
        };
        let prober_res = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            sent_at,
        );
        prop_assert!(prober_res.is_ok());
        if let Ok(mut prober) = prober_res {
            let req_res = prober.start("peer-b", nonce, sent_at);
            prop_assert!(req_res.is_ok());
            if let Ok(req) = req_res {
                // Wrong target triggers NotForMe even if expired and with a corrupted signature.
                let mut bad_all = req.clone();
                bad_all.signature[0] ^= 0xff;
                prop_assert_eq!(
                    respond(
                        &responder_key,
                        "peer-other",
                        &bad_all,
                        &prober_key.verifying_key(),
                        req.expires_at,
                    ),
                    Err(RespondError::NotForMe)
                );

                // Bad signature triggers BadSignature even if expired.
                prop_assert_eq!(
                    respond(
                        &responder_key,
                        "peer-b",
                        &bad_all,
                        &prober_key.verifying_key(),
                        req.expires_at,
                    ),
                    Err(RespondError::BadSignature)
                );

                // Valid signature at or after expires_at triggers Expired.
                prop_assert_eq!(
                    respond(
                        &responder_key,
                        "peer-b",
                        &req,
                        &prober_key.verifying_key(),
                        req.expires_at,
                    ),
                    Err(RespondError::Expired)
                );

                // Valid answer before expires_at succeeds and binds all fields.
                let answer_at = sent_at.saturating_add(answer_offset % timeout);
                let resp_res = respond(
                    &responder_key,
                    "peer-b",
                    &req,
                    &prober_key.verifying_key(),
                    answer_at,
                );
                prop_assert!(resp_res.is_ok());
                if let Ok(resp) = resp_res {
                    prop_assert_eq!(resp.responder, "peer-b");
                    prop_assert_eq!(resp.prober, "peer-a");
                    prop_assert_eq!(resp.scope, "scope-1");
                    prop_assert_eq!(resp.nonce, nonce);
                    prop_assert_eq!(resp.request_digest, req.digest());
                    prop_assert_eq!(resp.responded_at, answer_at);
                }
            }
        }
    }

    /// Verifies `Prober::new` config guards (`SelfProbe` before `ZeroDuration`)
    /// and `Evidence::is_fresh` / `remaining_ttl` boundary math.
    #[test]
    fn prop_prober_config_guards_and_evidence_freshness(
        seed in 1u8..=200,
        interval in 0u64..=1_000,
        jitter in 0u64..=1_000,
        timeout in 0u64..=5,
        ttl in 0u64..=5,
        observed_at in 0u64..=1_000,
        expires_at in 0u64..=2_000,
        now in 0u64..=2_500,
    ) {
        let key = make_key(seed);
        let cfg = ProbeConfig {
            interval,
            jitter,
            timeout,
            ttl,
        };

        // Self-probe is rejected first, even if timeout/ttl are zero.
        let mut self_peers = BTreeMap::new();
        self_peers.insert("self-node".to_owned(), key.verifying_key());
        prop_assert_eq!(
            Prober::new(
                "self-node".to_owned(),
                key.clone(),
                "s".to_owned(),
                cfg,
                self_peers,
                0,
            )
            .err(),
            Some(ConfigError::SelfProbe)
        );

        // Zero timeout or zero ttl is rejected with ZeroDuration.
        let mut other_peers = BTreeMap::new();
        other_peers.insert("other-node".to_owned(), make_key(seed.wrapping_add(1)).verifying_key());
        let res = Prober::new(
            "self-node".to_owned(),
            key,
            "s".to_owned(),
            cfg,
            other_peers,
            0,
        );
        if timeout == 0 || ttl == 0 {
            prop_assert_eq!(res.err(), Some(ConfigError::ZeroDuration));
        } else {
            prop_assert!(res.is_ok());
        }

        // Evidence::is_fresh and remaining_ttl invariants.
        let ev = Evidence {
            status: LinkStatus::Reachable,
            observed_at,
            expires_at,
        };
        prop_assert_eq!(ev.is_fresh(now), now < expires_at);
        prop_assert_eq!(ev.remaining_ttl(now), expires_at.saturating_sub(now));
        prop_assert_eq!(ev.remaining_ttl(now) > 0, ev.is_fresh(now));
    }

    /// Verifies `Prober::receive` refusal precedence and atomic no-op behavior on
    /// every error class, followed by a clean `Reachable` transition on a valid answer.
    #[test]
    fn prop_prober_roundtrip_and_receive_refusal_precedence(
        prober_seed in 1u8..=100,
        peer_seed in 101u8..=200,
        nonce in any::<Nonce>(),
        sent_at in 100u64..=5_000,
        timeout in 5u64..=200,
        ttl in 10u64..=500,
    ) {
        let prober_key = make_key(prober_seed);
        let peer_key = make_key(peer_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-1".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 15,
            timeout,
            ttl,
        };
        if let Ok(mut prober) = Prober::new(
            "me".to_owned(),
            prober_key.clone(),
            "world-scope".to_owned(),
            cfg,
            peers,
            sent_at,
        ) {
            prop_assert_eq!(prober.peer_count(), 1);
            prop_assert_eq!(prober.due(sent_at), vec!["peer-1".to_owned()]);
            prop_assert_eq!(prober.start("unknown", nonce, sent_at), Err(ProbeError::UnknownPeer));

            if let Ok(req) = prober.start("peer-1", nonce, sent_at) {
                prop_assert!(prober.in_flight("peer-1"));
                prop_assert_eq!(prober.in_flight_count(), 1);
                prop_assert_eq!(prober.start("peer-1", nonce, sent_at), Err(ProbeError::InFlight));

                let recv_at = sent_at + 1;
                if let Ok(valid_resp) = respond(
                    &peer_key,
                    "peer-1",
                    &req,
                    &prober_key.verifying_key(),
                    recv_at,
                ) {
                    // Unsolicited responder.
                    let mut r = valid_resp.clone();
                    r.responder = "other".to_owned();
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::Unsolicited));

                    // WrongProber.
                    let mut r = valid_resp.clone();
                    r.prober = "someone-else".to_owned();
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::WrongProber));

                    // WrongScope.
                    let mut r = valid_resp.clone();
                    r.scope = "wrong-scope".to_owned();
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::WrongScope));

                    // WrongNonce.
                    let mut r = valid_resp.clone();
                    r.nonce[0] ^= 1;
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::WrongNonce));

                    // WrongRequest.
                    let mut r = valid_resp.clone();
                    r.request_digest[0] ^= 1;
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::WrongRequest));

                    // Late (now >= expires_at) takes precedence over BadTime and BadSignature.
                    let mut r = valid_resp.clone();
                    r.signature[0] ^= 1;
                    prop_assert_eq!(prober.receive(&r, req.expires_at), Err(ProbeError::Late));

                    // BadTime (responded_at < sent_at or responded_at > now).
                    let mut r = valid_resp.clone();
                    r.responded_at = sent_at - 1;
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::BadTime));
                    let mut r = valid_resp.clone();
                    r.responded_at = recv_at + 1;
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::BadTime));

                    // BadSignature.
                    let mut r = valid_resp.clone();
                    r.signature[0] ^= 1;
                    prop_assert_eq!(prober.receive(&r, recv_at), Err(ProbeError::BadSignature));

                    // All refusals left in_flight intact and recorded no evidence.
                    prop_assert!(prober.in_flight("peer-1"));
                    prop_assert_eq!(prober.fresh_evidence_count(recv_at), 0);

                    // Valid response succeeds and records Reachable evidence.
                    prop_assert_eq!(prober.receive(&valid_resp, recv_at), Ok(()));
                    prop_assert!(!prober.in_flight("peer-1"));
                    prop_assert_eq!(prober.in_flight_count(), 0);
                    prop_assert_eq!(prober.fresh_evidence_count(recv_at), 1);
                    let ev = prober.evidence("peer-1", recv_at);
                    prop_assert_eq!(
                        ev,
                        Some(Evidence {
                            status: LinkStatus::Reachable,
                            observed_at: recv_at,
                            expires_at: recv_at.saturating_add(ttl),
                        })
                    );
                }
            }
        }
    }

    /// Verifies `expire()`, partial `observation()` minimum expiry calculation,
    /// and `disable()`/`enable()` rollback and schedule reset.
    #[test]
    fn prop_prober_expire_observation_and_disable_enable(
        nonce_a in any::<Nonce>(),
        nonce_b in any::<Nonce>(),
        timeout in 5u64..=50,
        ttl in 20u64..=200,
        start_a in 10u64..=100,
        delay_b in 1u64..=20,
    ) {
        let prober_key = make_key(1);
        let key_a = make_key(2);
        let key_b = make_key(3);
        let mut peers = BTreeMap::new();
        peers.insert("peer-a".to_owned(), key_a.verifying_key());
        peers.insert("peer-b".to_owned(), key_b.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        if let Ok(mut prober) = Prober::new(
            "me".to_owned(),
            prober_key.clone(),
            "scope-x".to_owned(),
            cfg,
            peers,
            start_a,
        ) {
            let start_b = start_a + delay_b;
            let req_a = prober.start("peer-a", nonce_a, start_a);
            let req_b = prober.start("peer-b", nonce_b, start_b);
            prop_assert!(req_a.is_ok() && req_b.is_ok());

            if let (Ok(ra), Ok(rb)) = (req_a, req_b) {
                // peer-b answers before timeout; peer-a times out.
                if let Ok(resp_b) = respond(
                    &key_b,
                    "peer-b",
                    &rb,
                    &prober_key.verifying_key(),
                    start_b + 1,
                ) {
                    prop_assert_eq!(prober.receive(&resp_b, start_b + 1), Ok(()));
                }

                // Expire peer-a at ra.expires_at.
                let expired = prober.expire(ra.expires_at);
                prop_assert_eq!(expired, vec!["peer-a".to_owned()]);
                prop_assert!(!prober.in_flight("peer-a"));

                // Observation at max(start_b + 1, ra.expires_at) includes both links
                // and has expires_at equal to min(ev_a.expires_at, ev_b.expires_at).
                let check_at = (start_b + 1).max(ra.expires_at);
                if let Some(obs) = prober.observation(check_at) {
                    prop_assert_eq!(obs.observer, "me");
                    prop_assert_eq!(obs.scope, "scope-x");
                    prop_assert_eq!(obs.observed_at, check_at);
                    let exp_a = ra.expires_at.saturating_add(ttl);
                    let exp_b = (start_b + 1).saturating_add(ttl);
                    if check_at < exp_a && check_at < exp_b {
                        prop_assert_eq!(obs.expires_at, exp_a.min(exp_b));
                        prop_assert_eq!(obs.links.get("peer-a"), Some(&LinkStatus::Unreachable));
                        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));
                    }
                }

                // Rollback via disable() drops all probe-derived state while keeping peers.
                prober.disable();
                prop_assert!(!prober.is_enabled());
                prop_assert_eq!(prober.peer_count(), 2);
                prop_assert_eq!(prober.in_flight_count(), 0);
                prop_assert_eq!(prober.fresh_evidence_count(check_at), 0);
                prop_assert!(prober.observation(check_at).is_none());
                prop_assert!(prober.due(check_at).is_empty());
                prop_assert_eq!(
                    prober.start("peer-a", nonce_a, check_at),
                    Err(ProbeError::Disabled)
                );

                // enable(resume_at) makes all configured peers due again at resume_at.
                let resume_at = check_at.saturating_add(50);
                prober.enable(resume_at);
                prop_assert!(prober.is_enabled());
                prop_assert!(prober.due(resume_at - 1).is_empty());
                prop_assert_eq!(
                    prober.due(resume_at),
                    vec!["peer-a".to_owned(), "peer-b".to_owned()]
                );
            }
        }
    }

    /// Verifies saturation and no-panic behavior at `jitter = 0`, `jitter = u64::MAX`,
    /// and `now` near `u64::MAX`.
    #[test]
    fn prop_prober_u64_max_and_jitter_boundaries(
        nonce in any::<Nonce>(),
        use_max_jitter in any::<bool>(),
        near_max_offset in 0u64..=10,
    ) {
        let prober_key = make_key(7);
        let peer_key = make_key(8);
        let mut peers = BTreeMap::new();
        peers.insert("peer-z".to_owned(), peer_key.verifying_key());

        let cfg = ProbeConfig {
            interval: u64::MAX / 2,
            jitter: if use_max_jitter { u64::MAX } else { 0 },
            timeout: 100,
            ttl: 100,
        };
        let now = u64::MAX - near_max_offset;
        if let Ok(mut prober) = Prober::new(
            "me".to_owned(),
            prober_key,
            "edge".to_owned(),
            cfg,
            peers,
            now,
        ) {
            let req = prober.start("peer-z", nonce, now);
            prop_assert!(req.is_ok());
            if let Ok(r) = req {
                prop_assert_eq!(r.expires_at, u64::MAX);
                prop_assert!(prober.in_flight("peer-z"));
            }
        }
    }
}

#[test]
fn error_as_str_labels_are_non_empty_and_unique() {
    let respond_labels: BTreeSet<&str> = [
        RespondError::NotForMe.as_str(),
        RespondError::BadSignature.as_str(),
        RespondError::Expired.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(respond_labels.len(), 3);

    let config_labels: BTreeSet<&str> = [
        ConfigError::SelfProbe.as_str(),
        ConfigError::ZeroDuration.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(config_labels.len(), 2);

    let probe_labels: BTreeSet<&str> = [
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
    ]
    .into_iter()
    .collect();
    assert_eq!(probe_labels.len(), 11);
    assert!(probe_labels.iter().all(|s| !s.is_empty()));
}
