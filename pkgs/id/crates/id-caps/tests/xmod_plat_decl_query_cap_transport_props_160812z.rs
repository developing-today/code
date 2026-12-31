//! Cross-module property-based tests for `platform_declaration`, `query_cap`,
//! and `transport_suitability` invariants (`id-caps` audit 2026-12-24T16:08:12Z).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{
    PlatformRefusal, SignedPlatformDeclaration, gemini_platform_declaration,
    roc_world_platform_declaration,
};
use id_caps::query_cap::{
    AttenuateError, PathIssueError, QueryCap, QueryPathCap, ServeError, serve, serve_path,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_TICK_HZ,
    TransportSuitability, TransportWarningKind, transport_preflight,
};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn make_graph(n: u8) -> LogicalGraphId {
    LogicalGraphId::new([n; 32])
}

fn make_assertion(graph_id: u8, record_id: u8) -> StoredAssertion {
    StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(
            HashProfile::RawBlake3_256,
            [record_id; 32],
        )),
        index: 0,
        graph: make_graph(graph_id),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    }
}

fn make_query(graph_id: u8) -> Query {
    let s = Variable::new("s").expect("valid variable name");
    Query {
        patterns: vec![TriplePattern {
            graph: Some(make_graph(graph_id)),
            subject: Some(TermPattern::Var(s.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![s],
        limit: None,
        cursor: None,
    }
}

fn arb_latency() -> impl Strategy<Value = LatencyClass> {
    prop_oneof![
        Just(LatencyClass::Realtime),
        Just(LatencyClass::Interactive),
        Just(LatencyClass::TurnBased),
        Just(LatencyClass::Async),
    ]
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop_oneof![
        Just(DeliveryCarrier::Poll),
        Just(DeliveryCarrier::Sse),
        Just(DeliveryCarrier::WebSocket),
        Just(DeliveryCarrier::Quic),
    ]
}

proptest! {
    #[test]
    fn platform_declaration_sign_verify_and_epoch_monotonicity(
        key_seed in 1u8..250,
        epoch in 1u64..10_000,
        issued_at in 1_000u64..1_000_000,
        use_roc_world in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_roc_world {
            roc_world_platform_declaration(identity, epoch, issued_at)
        } else {
            gemini_platform_declaration(identity, epoch, issued_at)
        };

        prop_assert_eq!(decl.canonical_bytes(), decl.clone().canonical_bytes());
        prop_assert_eq!(decl.digest(), decl.clone().digest());

        let signed = SignedPlatformDeclaration::sign(decl, &key);
        prop_assert!(signed.verify_signature().is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());
        prop_assert_eq!(
            signed.verify_and_validate(Some(epoch)),
            Err(PlatformRefusal::EpochNotForward { previous: epoch, offered: epoch })
        );

        let mut tampered = signed;
        tampered.signature[0] ^= 0x01;
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    #[test]
    fn query_cap_attenuation_is_monotone_and_serves_only_before_expiry(
        graph_id in 1u8..100,
        expires_at in 100u64..10_000,
        narrower in 1u64..10_000,
        now in 0u64..10_100,
    ) {
        let snap = Snapshot::new(vec![
            make_assertion(graph_id, 1),
            make_assertion(graph_id.wrapping_add(1), 2),
        ]);
        let q = make_query(graph_id);
        let cap = QueryCap::issue_for_snapshot(make_graph(graph_id), &q, &snap, expires_at);

        if narrower > expires_at {
            prop_assert_eq!(
                cap.attenuate(narrower),
                Err(AttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: narrower,
                })
            );
        } else {
            let att = cap.attenuate(narrower).expect("earlier expiry must succeed");
            prop_assert_eq!(att.is_expired(now), now >= narrower);
            let res = serve(&att, &q, &snap, &Profile::INITIAL, now);
            if now >= narrower {
                prop_assert!(matches!(res, Err(ServeError::Expired { .. })), "expected Err");
            } else {
                let page = res.expect("valid non-expired cap must serve");
                prop_assert_eq!(page.rows.len(), 1);
                prop_assert!(page.complete);
            }
        }
    }

    #[test]
    fn query_path_cap_rejects_empty_and_enforces_membership(
        g1 in 1u8..100,
        g2 in 101u8..200,
    ) {
        let snap = Snapshot::new(vec![make_assertion(g1, 1), make_assertion(g2, 2)]);
        let empty: Vec<Query> = Vec::new();
        prop_assert_eq!(
            QueryPathCap::issue_for_snapshot(make_graph(g1), &empty, &snap, 5_000),
            Err(PathIssueError::EmptyPathSet)
        );

        let q1 = make_query(g1);
        let q2 = make_query(g2);
        let path_cap = QueryPathCap::issue_for_snapshot(
            make_graph(g1),
            std::slice::from_ref(&q1),
            &snap,
            5_000,
        )
        .expect("non-empty path cap");
        prop_assert!(path_cap.names(&q1));
        prop_assert!(!path_cap.names(&q2));
        prop_assert!(serve_path(&path_cap, &q1, &snap, &Profile::INITIAL, 1_000).is_ok());
        prop_assert!(matches!(
            serve_path(&path_cap, &q2, &snap, &Profile::INITIAL, 1_000),
            Err(ServeError::DigestNotInSet)
        ));
    }

    #[test]
    fn transport_suitability_validates_bounds_and_preflight_blocks_below_min_tier(
        latency in arb_latency(),
        carrier in arb_carrier(),
        min_tier in 0u8..=MAX_CARRIER_TIER,
        client_tier in 0u8..=MAX_CARRIER_TIER,
        tick_hz in 1u32..=MAX_TICK_HZ,
    ) {
        let decl = TransportSuitability {
            latency_class: latency,
            target_tick_hz: if matches!(latency, LatencyClass::Async) { None } else { Some(tick_hz) },
            max_comfortable_rtt_ms: Some(150),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: false,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("polling adds latency".to_owned()),
        };
        prop_assert!(decl.validate().is_ok());

        let mut bad_tier = decl.clone();
        bad_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(bad_tier.validate().is_err());

        let client = ClientTransport {
            carrier,
            poll_interval_ms: if carrier == DeliveryCarrier::Poll { Some(2_000) } else { None },
            rtt_ms: Some(50),
            carrier_tier: Some(client_tier),
        };
        let preflight = transport_preflight(&decl, &client);
        let has_tier_warn = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::BelowMinTier);
        prop_assert_eq!(has_tier_warn, client_tier < min_tier);
        prop_assert_eq!(preflight.blocks(), client_tier < min_tier);
    }

    #[test]
    fn cross_module_platform_declaration_and_transport_preflight_agree_on_push_carrier(
        key_seed in 1u8..200,
        epoch in 1u64..1_000,
        carrier in arb_carrier(),
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let id = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let roc_decl = roc_world_platform_declaration(id, epoch, 10_000);
        let signed = SignedPlatformDeclaration::sign(roc_decl, &key);
        prop_assert!(signed.verify_and_validate(None).is_ok());

        let suit = TransportSuitability {
            latency_class: LatencyClass::Realtime,
            target_tick_hz: Some(60),
            max_comfortable_rtt_ms: Some(120),
            min_carrier_tier: Some(1),
            supports_asymmetric: false,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        let client = ClientTransport {
            carrier,
            poll_interval_ms: None,
            rtt_ms: Some(40),
            carrier_tier: Some(2),
        };
        let preflight = transport_preflight(&suit, &client);
        let has_poll_warn = preflight
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollingLatency);
        prop_assert_eq!(has_poll_warn, !carrier.pushes());
        prop_assert!(!preflight.blocks());
    }
}
