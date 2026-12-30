//! Cross-module property tests for `transport_suitability` and `admission_lock`.
//!
//! Run telemetry:
//! - Model: Gemini (generic runtime name)
//! - Run UTC: 2026-12-25T19:46:08Z (America/Chicago: 2026-12-25T13:46:08-06:00)
//! - Seed: Gemini|2026-12-25T19:46:08Z|2026-12-25T13:46:08-06:00
//! - Slice: `transport_suitability.rs` (#05) x `admission_lock.rs` (#06)

use std::collections::BTreeSet;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_LOCK_DEPTH, NoLocks, Verb, evaluate,
    parse_lock_doc, scope_by_name, validate_lock,
};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, TransportSuitability, TransportWarningKind, transport_preflight,
};
use proptest::prelude::*;

fn arb_latency_class() -> impl Strategy<Value = LatencyClass> {
    prop::sample::select(vec![
        LatencyClass::Realtime,
        LatencyClass::Interactive,
        LatencyClass::TurnBased,
        LatencyClass::Async,
    ])
}

fn arb_carrier() -> impl Strategy<Value = DeliveryCarrier> {
    prop::sample::select(DeliveryCarrier::BEST_FIRST.to_vec())
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn arb_role_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "member".to_owned(),
        "moderator".to_owned(),
        "builder".to_owned(),
        "guest".to_owned(),
    ])
}

proptest! {
    #[test]
    fn transport_preflight_blocks_iff_below_min_tier_and_upgrade_hints_are_strictly_better(
        latency_class in arb_latency_class(),
        supports_asymmetric in any::<bool>(),
        min_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
        client_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
        carrier in arb_carrier(),
        rtt_ms in prop::option::of(1u32..=2_000),
        comfortable_rtt_ms in prop::option::of(1u32..=1_000),
    ) {
        let target_tick_hz = if latency_class == LatencyClass::Async {
            None
        } else {
            Some(20)
        };
        let declared = TransportSuitability {
            latency_class,
            target_tick_hz,
            max_comfortable_rtt_ms: comfortable_rtt_ms,
            min_carrier_tier: min_tier,
            supports_asymmetric,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        prop_assert!(declared.validate().is_ok());

        let client = ClientTransport {
            carrier,
            poll_interval_ms: Some(1_000),
            rtt_ms,
            carrier_tier: client_tier,
        };
        let preflight = transport_preflight(&declared, &client);

        let expected_below = matches!((client_tier, min_tier), (Some(c), Some(m)) if c < m);
        prop_assert_eq!(preflight.blocks(), expected_below);
        prop_assert_eq!(
            preflight
                .warnings
                .iter()
                .any(|w| w.kind == TransportWarningKind::BelowMinTier),
            expected_below
        );

        for hint in &preflight.upgrade_hints {
            prop_assert!(*hint > carrier);
            prop_assert!(hint.pushes());
            prop_assert!(hint.bidirectional() || supports_asymmetric);
        }
    }

    #[test]
    fn transport_declaration_validation_rejects_out_of_range_values(
        bad_tick in (MAX_TICK_HZ + 1)..=(MAX_TICK_HZ + 500),
        bad_rtt in (MAX_COMFORTABLE_RTT_MS + 1)..=(MAX_COMFORTABLE_RTT_MS + 500),
        bad_tier in (MAX_CARRIER_TIER + 1)..=u8::MAX,
    ) {
        let base = TransportSuitability {
            latency_class: LatencyClass::Interactive,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: None,
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };

        let mut with_bad_tick = base.clone();
        with_bad_tick.target_tick_hz = Some(bad_tick);
        prop_assert!(with_bad_tick.validate().is_err());

        let mut with_bad_rtt = base.clone();
        with_bad_rtt.max_comfortable_rtt_ms = Some(bad_rtt);
        prop_assert!(with_bad_rtt.validate().is_err());

        let mut with_bad_tier = base;
        with_bad_tier.min_carrier_tier = Some(bad_tier);
        prop_assert!(with_bad_tier.validate().is_err());
    }

    #[test]
    fn admission_lock_verb_roundtrip_and_negation_rules_hold(
        verb in arb_verb(),
        role in arb_role_name(),
        has_role in any::<bool>(),
        has_scope in any::<bool>(),
    ) {
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        let scope_name = match verb {
            Verb::Enter => "join",
            Verb::Use => "input",
            Verb::Speak => "chat",
            Verb::Build => "builder",
            Verb::Delegate => "delegate",
        };
        prop_assert_eq!(scope_by_name(scope_name), Some(verb.scope()));

        let negated_scope = LockExpr::Not(Box::new(LockExpr::Scope(scope_name.to_owned())));
        prop_assert_eq!(
            validate_lock(&negated_scope),
            Err(LockError::NegatedPresentedFact)
        );

        let negated_indirect = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: "room:lobby".to_owned(),
            verb,
        })));
        prop_assert_eq!(
            validate_lock(&negated_indirect),
            Err(LockError::NegatedPresentedFact)
        );

        let doc = format!(
            "[lock.{}]\nall-of = [ {{ role = \"{}\" }}, {{ scope = \"{}\" }} ]\n",
            verb.name(),
            role,
            scope_name
        );
        let parsed = parse_lock_doc(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(locks) = parsed {
            if let Some(lock) = locks.get(&verb) {
                let mut roles = BTreeSet::new();
                if has_role {
                    roles.insert(role);
                }
                let facts = AdmissionFacts {
                    roles,
                    scopes: if has_scope { Some(verb.scope()) } else { None },
                    ..AdmissionFacts::default()
                };
                let decision = evaluate(lock, &facts, &NoLocks);
                prop_assert_eq!(decision.admitted, has_role && has_scope);
            }
        }
    }

    #[test]
    fn combined_admission_and_transport_gate_is_monotone_and_depth_bounded(
        extra_depth in 1usize..=4,
        tier_lo in 0u8..=MAX_CARRIER_TIER,
        tier_hi in 0u8..=MAX_CARRIER_TIER,
        min_tier in 0u8..=MAX_CARRIER_TIER,
        has_role in any::<bool>(),
    ) {
        let mut deep = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH + extra_depth) {
            deep = LockExpr::Not(Box::new(deep));
        }
        prop_assert_eq!(validate_lock(&deep), Err(LockError::TooDeep));

        let (lo, hi) = if tier_lo <= tier_hi {
            (tier_lo, tier_hi)
        } else {
            (tier_hi, tier_lo)
        };
        let declared = TransportSuitability {
            latency_class: LatencyClass::TurnBased,
            target_tick_hz: None,
            max_comfortable_rtt_ms: None,
            min_carrier_tier: Some(min_tier),
            supports_asymmetric: true,
            preferred_carriers: Vec::new(),
            degraded_carriers: Vec::new(),
            degraded_warning: None,
        };
        let pre_lo = transport_preflight(
            &declared,
            &ClientTransport {
                carrier: DeliveryCarrier::WebSocket,
                poll_interval_ms: None,
                rtt_ms: None,
                carrier_tier: Some(lo),
            },
        );
        let pre_hi = transport_preflight(
            &declared,
            &ClientTransport {
                carrier: DeliveryCarrier::WebSocket,
                poll_interval_ms: None,
                rtt_ms: None,
                carrier_tier: Some(hi),
            },
        );
        if !pre_lo.blocks() {
            prop_assert!(!pre_hi.blocks());
        }

        let lock = LockExpr::Role("member".to_owned());
        let mut facts = AdmissionFacts::default();
        if has_role {
            facts.roles.insert("member".to_owned());
        }
        let d_base = evaluate(&lock, &facts, &NoLocks);
        facts.roles.insert("member".to_owned());
        let d_added = evaluate(&lock, &facts, &NoLocks);
        if d_base.admitted {
            prop_assert!(d_added.admitted);
        }
    }
}
