//! Cross-module property-based tests for `cap_state`, `surface_host`, and
//! `transport_suitability` (audit batch `2026-12-24T22:44:38Z`).
//!
//! Covers:
//! - Canonical JSON round-trip and fail-closed kind/version/field rejection in
//!   `cap_state`
//! - Serialized revision progression, abandon contract, and `into_surfaces`
//!   continuity in `surface_host`
//! - Declaration range/list validation and `transport_preflight` warning
//!   ordering and blocking semantics in `transport_suitability`

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_delegation::AgentId;
use id_caps::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause, ShortfallReason,
    evaluate_requirements,
};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::transport_suitability::{
    ClientTransport, DeliveryCarrier, LatencyClass, MAX_CARRIER_TIER, MAX_COMFORTABLE_RTT_MS,
    MAX_TICK_HZ, MAX_WARNING_CHARS, TransportSuitability, TransportWarningKind,
    transport_preflight,
};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, WorkSurfaces,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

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

fn setup_host_and_registry() -> (SurfaceHost, RoleRegistry, SurfaceActor) {
    let world = "audit-world";
    let now = 1_800_000_000u64;
    let mut registry = RoleRegistry::new(world);
    registry.install_starters("owner", now);
    let agent = AgentId([7u8; 32]);
    let _ = registry.grant("participant", agent, "owner", now);
    let actor = SurfaceActor::agent(agent, "participant");
    let owner = SurfaceActor::owner("owner");

    let mut surfaces = WorkSurfaces::new(world);
    let def = DocumentDefinition {
        name: "notes".to_owned(),
        conflict_model: ConflictModel::AppendOnly,
        roles: BTreeMap::from([(
            "participant".to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: true,
            },
        )]),
    };
    let _ = surfaces.define_document(&owner, def, now);
    (SurfaceHost::new(surfaces), registry, actor)
}

proptest! {
    #[test]
    fn cap_state_event_roundtrips_and_rejects_invalid_envelopes(
        offer_optional in any::<bool>(),
        deny_optional in any::<bool>(),
        bad_version in 2u32..50u32,
        bad_kind in "[a-z_]{1,12}",
    ) {
        prop_assume!(bad_kind != CAP_STATE_KIND);

        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("time.now"),
            optional: vec![OptionalClause {
                id: "opt-rand".to_owned(),
                expr: CapExpr::atom("random.u64"),
                degrade_note: Some("Deterministic fallback active.".to_owned()),
            }],
        };

        let host = if offer_optional {
            CapOfferSet::from_names(["time.now", "random.u64"])
        } else {
            CapOfferSet::from_names(["time.now"])
        };
        let mut denied = BTreeSet::new();
        if deny_optional {
            denied.insert("random.u64".to_owned());
        }

        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &host,
            client_offers: &host,
            user_denied: &denied,
            release_digest: "sha256:audit-224438z",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        prop_assert!(outcome.is_satisfied());

        let event_opt = CapStateEvent::from_outcome(&outcome);
        prop_assert!(event_opt.is_some());
        if let Some(event) = event_opt {
            prop_assert_eq!(event.kind.as_str(), CAP_STATE_KIND);
            prop_assert_eq!(event.version, CAP_STATE_VERSION);
            prop_assert!(event.cap_granted("time.now"));
            let expect_opt_granted = offer_optional && !deny_optional;
            prop_assert_eq!(event.optional_granted("opt-rand"), expect_opt_granted);
            prop_assert_eq!(event.optional_count(), 1);

            let json = event.to_json();
            prop_assert!(json.is_ok());
            if let Ok(text) = json {
                let parsed = CapStateEvent::from_json(&text);
                prop_assert!(parsed.is_ok());
                if let Ok(roundtripped) = parsed {
                    prop_assert_eq!(roundtripped, event.clone());
                }
            }

            // Wrong kind must fail closed with WrongKind.
            let mut wrong_kind = event.clone();
            wrong_kind.kind = bad_kind.clone();
            if let Ok(text) = wrong_kind.to_json() {
                let err = CapStateEvent::from_json(&text);
                prop_assert!(matches!(err, Err(CapStateError::WrongKind(k)) if k == bad_kind));
            }

            // Unsupported version must fail closed with UnsupportedVersion.
            let mut wrong_ver = event.clone();
            wrong_ver.version = bad_version;
            if let Ok(text) = wrong_ver.to_json() {
                let err = CapStateEvent::from_json(&text);
                prop_assert!(matches!(err, Err(CapStateError::UnsupportedVersion(v)) if v == bad_version));
            }

            // Granted optional carrying a reason must fail closed with Json error.
            let mut contradictory = event;
            contradictory.optional.insert(
                "opt-rand".to_owned(),
                CapStateOptional {
                    granted: true,
                    reason: Some(ShortfallReason::NotOfferedByHost),
                    degrade_note: None,
                },
            );
            if let Ok(text) = contradictory.to_json() {
                prop_assert!(matches!(CapStateEvent::from_json(&text), Err(CapStateError::Json(_))));
            }
        }
    }

    #[test]
    fn surface_host_serializes_sequential_appends_and_abandons_cleanly(
        appends in prop::collection::vec("[a-z0-9 ]{1,24}", 1..8),
    ) {
        let (host, registry, actor) = setup_host_and_registry();
        prop_assert!(host.serializes());
        let now = 1_800_000_010u64;

        let mut expected_rev = 0u64;
        for chunk in &appends {
            let res = host.edit_with_retry(&registry, &actor, "notes", 3, now, |_view, _stale| {
                Some(EditOp::Append {
                    text: chunk.clone(),
                })
            });
            prop_assert!(res.is_ok());
            if let Ok(outcome) = res {
                expected_rev += 1;
                prop_assert!(outcome.is_edited());
                prop_assert!(!outcome.is_abandoned());
                prop_assert_eq!(outcome.revision(), Some(expected_rev));
                prop_assert_eq!(outcome.rejections(), 0);
                prop_assert!(!outcome.had_conflicts());
            }
        }

        // Returning None abandons without advancing revision.
        let abandon = host.edit_with_retry(&registry, &actor, "notes", 3, now, |_view, _stale| None);
        prop_assert_eq!(abandon, Ok(RetryOutcome::Abandoned { rejections: 0 }));

        // Restart continuity via into_surfaces preserves state.
        let restarted = SurfaceHost::new(host.into_surfaces());
        prop_assert!(restarted.serializes());
        let view_res = restarted.read(|s| s.document(&registry, &actor, "notes", now));
        prop_assert!(view_res.is_ok());
        if let Ok(view) = view_res {
            prop_assert_eq!(view.revision, expected_rev);
        }
    }

    #[test]
    fn transport_suitability_validates_bounds_and_preflight_orders_warnings(
        latency_class in arb_latency_class(),
        tick_hz in 1u32..=MAX_TICK_HZ,
        rtt_ms in 1u32..=MAX_COMFORTABLE_RTT_MS,
        min_tier in 0u8..=MAX_CARRIER_TIER,
        supports_asymmetric in any::<bool>(),
        client_carrier in arb_carrier(),
        client_poll_ms in prop::option::of(1u32..10_000u32),
        client_rtt_ms in prop::option::of(1u32..100_000u32),
        client_tier in prop::option::of(0u8..=MAX_CARRIER_TIER),
    ) {
        let target_tick_hz = if latency_class == LatencyClass::Async {
            None
        } else {
            Some(tick_hz)
        };
        let decl = TransportSuitability {
            latency_class,
            target_tick_hz,
            max_comfortable_rtt_ms: Some(rtt_ms),
            min_carrier_tier: Some(min_tier),
            supports_asymmetric,
            preferred_carriers: vec![DeliveryCarrier::Quic, DeliveryCarrier::WebSocket],
            degraded_carriers: vec![DeliveryCarrier::Poll],
            degraded_warning: Some("Polling degrades responsiveness.".to_owned()),
        };
        prop_assert!(decl.validate().is_ok());

        let client = ClientTransport {
            carrier: client_carrier,
            poll_interval_ms: client_poll_ms,
            rtt_ms: client_rtt_ms,
            carrier_tier: client_tier,
        };
        let preflight = transport_preflight(&decl, &client);

        // Warnings must always be sorted in TransportWarningKind order.
        let kinds: Vec<TransportWarningKind> = preflight.warnings.iter().map(|w| w.kind).collect();
        let mut sorted = kinds.clone();
        sorted.sort();
        prop_assert_eq!(kinds, sorted);

        // Blocking holds iff client_tier is known and strictly below min_tier.
        let expect_block = client_tier.is_some_and(|t| t < min_tier);
        prop_assert_eq!(preflight.blocks(), expect_block);

        // Invalid bounds must fail closed.
        let mut over_tier = decl.clone();
        over_tier.min_carrier_tier = Some(MAX_CARRIER_TIER + 1);
        prop_assert!(over_tier.validate().is_err());

        let mut over_warn = decl.clone();
        over_warn.degraded_warning = Some("x".repeat(MAX_WARNING_CHARS + 1));
        prop_assert!(over_warn.validate().is_err());

        let mut overlap = decl;
        overlap.degraded_carriers.push(DeliveryCarrier::Quic);
        prop_assert!(overlap.validate().is_err());

        // Carrier ordering invariant.
        prop_assert_eq!(
            DeliveryCarrier::BEST_FIRST,
            [
                DeliveryCarrier::Quic,
                DeliveryCarrier::WebSocket,
                DeliveryCarrier::Sse,
                DeliveryCarrier::Poll,
            ]
        );
    }
}
