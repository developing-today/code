//! Cross-module property-based tests for `query_ceiling`, `factory_discreetness`,
//! and `transport_suitability` in `id-caps` (`Refs #20785`, `Refs #4403`, `Refs #25105`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::query_ceiling::{
    CeilingAttenuateError, CeilingQueryCap, CeilingServeError, serve_within_ceiling,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{ImpurityKind, PurityLevel, WANTS_VERSION};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::graph::query::{
    Profile, Query, Snapshot, StoredAssertion, TermPattern, TriplePattern, Variable,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use proptest::prelude::*;

fn make_graph(byte: u8) -> LogicalGraphId {
    LogicalGraphId::new([byte; 32])
}

fn make_query(graph_byte: u8) -> Query {
    let var = Variable::new("s").ok().unwrap_or_else(|| unreachable!());
    Query {
        patterns: vec![TriplePattern {
            graph: Some(make_graph(graph_byte)),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    }
}

fn make_snapshot(graph_byte: u8) -> Snapshot {
    let other_graph = graph_byte.wrapping_add(1);
    let make_assertion = |g: u8, r: u8| StoredAssertion {
        record: EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [r; 32])),
        index: 0,
        graph: make_graph(g),
        triple: Triple::new(
            Term::typed(1, vec![10]),
            Term::typed(2, vec![20]),
            Term::typed(3, vec![30]),
        ),
        source_record: None,
    };
    Snapshot::new(vec![
        make_assertion(graph_byte, 1),
        make_assertion(other_graph, 2),
    ])
}

fn make_frontier(input_name: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input_name), InputFrontier::list(head_seq, 0))])
}

fn parse_certified_used_caps(used: &BTreeSet<String>) -> Result<UsedCaps, String> {
    let used_vec: Vec<&str> = used.iter().map(String::as_str).collect();
    let payload = serde_json::json!({
        "v": WANTS_VERSION,
        "subject": "app:test",
        "used": used_vec,
        "certified": true,
        "scope": "whole-world",
        "entry_points": ["main.init"],
        "unreachable_refs": [],
    });
    let text = serde_json::to_string(&payload).map_err(|e| format!("{e}"))?;
    UsedCaps::parse_record(&text)
        .map(|(_, caps)| caps)
        .map_err(|e| format!("{e}"))
}

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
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

fn arb_impurity_kind() -> impl Strategy<Value = ImpurityKind> {
    prop_oneof![
        Just(ImpurityKind::Nondeterministic),
        Just(ImpurityKind::AmbientRead),
        Just(ImpurityKind::StateWrite),
        Just(ImpurityKind::ExternalIo),
        Just(ImpurityKind::CrossAppBridge),
        Just(ImpurityKind::Unknown),
    ]
}

fn arb_valid_suitability() -> impl Strategy<Value = TransportSuitability> {
    (
        arb_latency_class(),
        prop::option::of(1u32..=MAX_TICK_HZ),
        prop::option::of(1u32..=MAX_COMFORTABLE_RTT_MS),
        prop::option::of(0u8..=MAX_CARRIER_TIER),
        any::<bool>(),
        0u8..16u8,
        0u8..16u8,
        prop::option::of("[a-zA-Z0-9 .,-]{1,40}"),
    )
        .prop_map(
            |(
                latency_class,
                raw_tick,
                max_comfortable_rtt_ms,
                min_carrier_tier,
                supports_asymmetric,
                pref_mask,
                deg_mask,
                degraded_warning,
            )| {
                let target_tick_hz = if latency_class == LatencyClass::Async {
                    None
                } else {
                    raw_tick
                };
                let mut preferred_carriers = Vec::new();
                let mut degraded_carriers = Vec::new();
                for (bit, carrier) in DeliveryCarrier::BEST_FIRST.iter().enumerate() {
                    let flag = 1u8 << bit;
                    if (pref_mask & flag) != 0 {
                        preferred_carriers.push(*carrier);
                    } else if (deg_mask & flag) != 0 {
                        degraded_carriers.push(*carrier);
                    }
                }
                TransportSuitability {
                    latency_class,
                    target_tick_hz,
                    max_comfortable_rtt_ms,
                    min_carrier_tier,
                    supports_asymmetric,
                    preferred_carriers,
                    degraded_carriers,
                    degraded_warning: degraded_warning.filter(|w| !w.trim().is_empty()),
                }
            },
        )
}

proptest! {
    #[test]
    fn query_ceiling_expiry_ttl_and_query_match(
        graph_byte in any::<u8>(),
        head_seq in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let query = make_query(graph_byte);
        let other_query = make_query(graph_byte.wrapping_add(1));
        let cap = CeilingQueryCap::issue(
            make_graph(graph_byte),
            &query,
            make_frontier("feed", head_seq),
            expires_at,
        );

        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        prop_assert_eq!(cap.is_expired(now), cap.remaining_ttl_secs(now) == 0);
        prop_assert!(cap.matches_query(&query));
        prop_assert!(!cap.matches_query(&other_query));
    }

    #[test]
    fn query_ceiling_attenuation_precedence_and_monotone_admission(
        graph_byte in any::<u8>(),
        base_exp in any::<u64>(),
        req_exp in any::<u64>(),
        base_seq in any::<u64>(),
        req_seq in any::<u64>(),
        probe_seq in any::<u64>(),
        same_input in any::<bool>(),
    ) {
        let query = make_query(graph_byte);
        let base_cap = CeilingQueryCap::issue(
            make_graph(graph_byte),
            &query,
            make_frontier("feed", base_seq),
            base_exp,
        );
        let req_frontier = if same_input {
            make_frontier("feed", req_seq)
        } else {
            make_frontier("other-feed", req_seq)
        };

        let result = base_cap.attenuate(req_exp, req_frontier.clone());
        if req_exp > base_exp {
            let expected = CeilingAttenuateError::LaterExpiry {
                cap_expires_at: base_exp,
                requested: req_exp,
            };
            prop_assert_eq!(result, Err(expected));
            prop_assert_eq!(expected.code(), "cap_later_expiry");
        } else if !same_input {
            prop_assert_eq!(result, Err(CeilingAttenuateError::IncomparableCeiling));
            prop_assert_eq!(
                CeilingAttenuateError::IncomparableCeiling.code(),
                "cap_incomparable_ceiling"
            );
        } else if req_seq > base_seq {
            prop_assert_eq!(result, Err(CeilingAttenuateError::RaisedCeiling));
            prop_assert_eq!(
                CeilingAttenuateError::RaisedCeiling.code(),
                "cap_raised_ceiling"
            );
        } else {
            let narrowed = result.map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert_eq!(narrowed.graph, base_cap.graph);
            prop_assert_eq!(narrowed.query_digest, base_cap.query_digest);
            prop_assert_eq!(narrowed.expires_at, req_exp);
            prop_assert_eq!(narrowed.ceiling.clone(), req_frontier);
            let probe = make_frontier("feed", probe_seq);
            if narrowed.admits(&probe) {
                prop_assert!(base_cap.admits(&probe));
            }
        }
    }

    #[test]
    fn query_ceiling_serve_refusal_order_and_admission(
        graph_byte in any::<u8>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        ceiling_seq in any::<u64>(),
        snap_seq in any::<u64>(),
        wrong_query in any::<bool>(),
        incomparable in any::<bool>(),
    ) {
        let query = make_query(graph_byte);
        let presented_query = if wrong_query {
            make_query(graph_byte.wrapping_add(1))
        } else {
            query.clone()
        };
        let cap = CeilingQueryCap::issue(
            make_graph(graph_byte),
            &query,
            make_frontier("feed", ceiling_seq),
            expires_at,
        );
        let snap_frontier = if incomparable {
            make_frontier("other-feed", snap_seq)
        } else {
            make_frontier("feed", snap_seq)
        };
        let snapshot = make_snapshot(graph_byte);

        let res = serve_within_ceiling(
            &cap,
            &presented_query,
            &snapshot,
            &snap_frontier,
            &Profile::INITIAL,
            now,
        );

        if now >= expires_at {
            prop_assert_eq!(res, Err(CeilingServeError::Expired));
            prop_assert_eq!(CeilingServeError::Expired.class(), "cap_expired");
            prop_assert!(CeilingServeError::Expired.is_cap_refusal());
            prop_assert!(!CeilingServeError::Expired.is_frontier_refusal());
        } else if wrong_query {
            prop_assert_eq!(res, Err(CeilingServeError::DigestMismatch));
            prop_assert_eq!(CeilingServeError::DigestMismatch.class(), "cap_digest_mismatch");
            prop_assert!(CeilingServeError::DigestMismatch.is_cap_refusal());
            prop_assert!(!CeilingServeError::DigestMismatch.is_frontier_refusal());
        } else if incomparable {
            prop_assert_eq!(res, Err(CeilingServeError::IncomparableFrontier));
            prop_assert_eq!(
                CeilingServeError::IncomparableFrontier.class(),
                "cap_frontier_incomparable"
            );
            prop_assert!(CeilingServeError::IncomparableFrontier.is_cap_refusal());
            prop_assert!(CeilingServeError::IncomparableFrontier.is_frontier_refusal());
        } else if snap_seq > ceiling_seq {
            prop_assert_eq!(res, Err(CeilingServeError::AboveCeiling));
            prop_assert_eq!(
                CeilingServeError::AboveCeiling.class(),
                "cap_above_freshness_ceiling"
            );
            prop_assert!(CeilingServeError::AboveCeiling.is_cap_refusal());
            prop_assert!(CeilingServeError::AboveCeiling.is_frontier_refusal());
        } else {
            let page = res.map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert!(cap.admits(&snap_frontier));
            prop_assert_eq!(page.rows.len(), 1);
            prop_assert!(page.complete);
        }
    }

    #[test]
    fn factory_discreetness_uncertified_always_refused(
        include_pure in any::<bool>(),
        include_ambient in any::<bool>(),
        partial in any::<bool>(),
    ) {
        let mut used = BTreeSet::new();
        if include_pure {
            used.insert("layout.self".to_owned());
        }
        if include_ambient {
            used.insert("fs.sandbox.read".to_owned());
        }
        let mut entry_points = BTreeSet::new();
        entry_points.insert("main.init".to_owned());
        let scan = UsedCaps::new(used.clone(), false, entry_points, partial, BTreeSet::new())
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let res = verify_factory_discreetness(&scan, &used);
        prop_assert_eq!(res, Err(DiscreetnessRefusal::UncertifiedScan));
    }

    #[test]
    fn factory_discreetness_certified_precedence_and_proof_sets(
        use_pure in any::<bool>(),
        use_ambient_fs in any::<bool>(),
        use_ambient_layout in any::<bool>(),
        use_ext_io in any::<bool>(),
        use_bridge in any::<bool>(),
        use_state_kv in any::<bool>(),
        use_state_chat in any::<bool>(),
        omit_first_declared in any::<bool>(),
    ) {
        let mut used = BTreeSet::new();
        let mut expected_ambient = BTreeSet::new();
        let mut expected_exfil = BTreeSet::new();
        let mut expected_state = BTreeSet::new();

        if use_pure {
            used.insert("layout.self".to_owned());
        }
        if use_ambient_fs {
            used.insert("fs.sandbox.read".to_owned());
            expected_ambient.insert("fs.sandbox.read".to_owned());
        }
        if use_ambient_layout {
            used.insert("layout.inspect.page".to_owned());
            expected_ambient.insert("layout.inspect.page".to_owned());
        }
        if use_ext_io {
            used.insert("exec.python".to_owned());
            expected_exfil.insert("exec.python".to_owned());
        }
        if use_bridge {
            used.insert("portal.send".to_owned());
            expected_exfil.insert("portal.send".to_owned());
        }
        if use_state_kv {
            used.insert("kv.set".to_owned());
            expected_state.insert("kv.set".to_owned());
        }
        if use_state_chat {
            used.insert("chat.say".to_owned());
            expected_state.insert("chat.say".to_owned());
        }

        let scan = parse_certified_used_caps(&used).map_err(TestCaseError::fail)?;
        let mut declared = used.clone();
        let mut expected_undeclared = BTreeSet::new();
        if omit_first_declared && let Some(first) = used.iter().next().cloned() {
            declared.remove(&first);
            expected_undeclared.insert(first);
        }

        let res = verify_factory_discreetness(&scan, &declared);
        if !expected_undeclared.is_empty() {
            prop_assert_eq!(
                res,
                Err(DiscreetnessRefusal::UndeclaredUse {
                    undeclared: expected_undeclared,
                })
            );
        } else if !expected_exfil.is_empty() {
            prop_assert_eq!(
                res,
                Err(DiscreetnessRefusal::ExfiltrationReachable {
                    capabilities: expected_exfil,
                })
            );
        } else if !expected_state.is_empty() {
            prop_assert_eq!(
                res,
                Err(DiscreetnessRefusal::StateWriteReachable {
                    capabilities: expected_state,
                })
            );
        } else {
            let proof = res.map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert_eq!(proof.used, used);
            prop_assert_eq!(proof.declared, declared);
            prop_assert_eq!(proof.ambient_reads, expected_ambient);
        }
    }

    #[test]
    fn sense_key_projection_enforces_read_only_and_classifies_unlisted(
        pure_count in 0usize..4usize,
        ambient_count in 0usize..4usize,
        extra_kind in prop::option::of(arb_impurity_kind()),
        add_unclassified_impure in any::<bool>(),
    ) {
        let mut used_pure = BTreeSet::new();
        for idx in 0..pure_count {
            used_pure.insert(format!("pure.cap.{idx}"));
        }
        let mut used_impure = BTreeSet::new();
        let mut impurities = BTreeMap::new();
        for idx in 0..ambient_count {
            let name = format!("ambient.cap.{idx}");
            used_impure.insert(name.clone());
            impurities.insert(name, ImpurityKind::AmbientRead);
        }
        if let Some(kind) = extra_kind {
            let name = "extra.cap".to_owned();
            used_impure.insert(name.clone());
            impurities.insert(name, kind);
        }
        if add_unclassified_impure {
            used_impure.insert("unclassified.cap".to_owned());
        }

        let partition = PurityPartition {
            used_pure: used_pure.clone(),
            used_impure: used_impure.clone(),
            impurities,
            certified: true,
            certified_pure: used_impure.is_empty(),
            derived_level: PurityLevel::L1Pure,
        };

        let res = sense_key_projection(&partition);
        let has_non_ambient = matches!(extra_kind, Some(k) if k != ImpurityKind::AmbientRead);
        if has_non_ambient {
            let refusal = match res {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected non-ambient refusal")),
            };
            prop_assert_ne!(refusal.kind, ImpurityKind::AmbientRead);
            let refusal_text = format!("{refusal}");
            prop_assert!(!refusal_text.is_empty());
        } else if add_unclassified_impure {
            let refusal = match res {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected unclassified refusal")),
            };
            prop_assert_eq!(refusal.capability, "unclassified.cap");
            prop_assert_eq!(refusal.kind, ImpurityKind::Unknown);
        } else {
            let proj = res.map_err(|e| TestCaseError::fail(format!("{e}")))?;
            let mut expected = used_pure;
            expected.extend(used_impure);
            prop_assert_eq!(proj.read_only, expected);
        }
    }

    #[test]
    fn transport_validate_enforces_exact_bounds_and_disjointness(
        latency_class in arb_latency_class(),
        target_tick_hz in prop::option::of(prop_oneof![
            Just(0u32),
            1u32..=MAX_TICK_HZ,
            (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 100),
        ]),
        max_comfortable_rtt_ms in prop::option::of(prop_oneof![
            Just(0u32),
            1u32..=MAX_COMFORTABLE_RTT_MS,
            (MAX_COMFORTABLE_RTT_MS + 1)..=(MAX_COMFORTABLE_RTT_MS + 1000),
        ]),
        min_carrier_tier in prop::option::of(0u8..=8u8),
        preferred_carriers in prop::collection::vec(arb_carrier(), 0..=4),
        degraded_carriers in prop::collection::vec(arb_carrier(), 0..=4),
        warning_case in 0u8..5u8,
    ) {
        let degraded_warning = match warning_case {
            0 => None,
            1 => Some("   ".to_owned()),
            2 => Some("line1\nline2".to_owned()),
            3 => Some("x".repeat(MAX_WARNING_CHARS + 1)),
            _ => Some("Polling degrades responsiveness.".to_owned()),
        };

        let decl = TransportSuitability {
            latency_class,
            target_tick_hz,
            max_comfortable_rtt_ms,
            min_carrier_tier,
            supports_asymmetric: false,
            preferred_carriers: preferred_carriers.clone(),
            degraded_carriers: degraded_carriers.clone(),
            degraded_warning: degraded_warning.clone(),
        };

        let tick_ok = target_tick_hz.is_none_or(|hz| {
            (1..=MAX_TICK_HZ).contains(&hz) && latency_class != LatencyClass::Async
        });
        let rtt_ok = max_comfortable_rtt_ms
            .is_none_or(|rtt| (1..=MAX_COMFORTABLE_RTT_MS).contains(&rtt));
        let tier_ok = min_carrier_tier.is_none_or(|tier| tier <= MAX_CARRIER_TIER);
        let pref_set: BTreeSet<DeliveryCarrier> = preferred_carriers.iter().copied().collect();
        let deg_set: BTreeSet<DeliveryCarrier> = degraded_carriers.iter().copied().collect();
        let lists_ok = pref_set.len() == preferred_carriers.len()
            && deg_set.len() == degraded_carriers.len()
            && pref_set.is_disjoint(&deg_set);
        let warning_ok = degraded_warning.as_ref().is_none_or(|w| {
            !w.trim().is_empty()
                && w.chars().count() <= MAX_WARNING_CHARS
                && !w.chars().any(char::is_control)
        });

        let expected_ok = tick_ok && rtt_ok && tier_ok && lists_ok && warning_ok;
        prop_assert_eq!(decl.validate().is_ok(), expected_ok);
    }

    #[test]
    fn transport_preflight_order_blocking_and_upgrade_hints(
        declared in arb_valid_suitability(),
        carrier in arb_carrier(),
        poll_interval_ms in prop::option::of(prop_oneof![
            0u32..=2000u32,
            Just(u32::MAX),
        ]),
        rtt_ms in prop::option::of(0u32..=120_000u32),
        carrier_tier in prop::option::of(0u8..=4u8),
    ) {
        prop_assert!(declared.validate().is_ok());

        let client = ClientTransport {
            carrier,
            poll_interval_ms,
            rtt_ms,
            carrier_tier,
        };
        let report = transport_preflight(&declared, &client);

        // Strict TransportWarningKind ordering with no duplicate kinds.
        for pair in report.warnings.windows(2) {
            prop_assert!(pair[0].kind < pair[1].kind);
        }

        // Only BelowMinTier is blocking.
        let expected_blocking = matches!(
            (carrier_tier, declared.min_carrier_tier),
            (Some(tier), Some(min_tier)) if tier < min_tier
        );
        prop_assert_eq!(report.blocks(), expected_blocking);
        for warning in &report.warnings {
            prop_assert_eq!(
                warning.blocking,
                warning.kind == TransportWarningKind::BelowMinTier
            );
            prop_assert!(!warning.message.is_empty());
        }

        // Exact PollSlowerThanTick trigger (overflow-free via u64 widening).
        let has_poll_slower = report
            .warnings
            .iter()
            .any(|w| w.kind == TransportWarningKind::PollSlowerThanTick);
        let expected_poll_slower = !carrier.pushes()
            && matches!(
                (poll_interval_ms, declared.target_tick_hz),
                (Some(interval), Some(hz)) if u64::from(interval) * u64::from(hz) > 1000
            );
        prop_assert_eq!(has_poll_slower, expected_poll_slower);

        // Upgrade hints only appear for non-blocking warnings and respect all filters.
        let has_non_tier_warning = report
            .warnings
            .iter()
            .any(|w| w.kind != TransportWarningKind::BelowMinTier);
        if !has_non_tier_warning {
            prop_assert!(report.upgrade_hints.is_empty());
        }
        for hint in &report.upgrade_hints {
            prop_assert!(*hint > carrier);
            prop_assert!(hint.pushes());
            prop_assert!(!declared.degraded_carriers.contains(hint));
            prop_assert!(hint.bidirectional() || declared.supports_asymmetric);
        }
    }

    #[test]
    fn transport_suitability_toml_roundtrip(declared in arb_valid_suitability()) {
        prop_assert!(declared.validate().is_ok());
        let encoded = toml::to_string(&declared).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let decoded: TransportSuitability =
            toml::from_str(&encoded).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(decoded, declared);
    }
}
