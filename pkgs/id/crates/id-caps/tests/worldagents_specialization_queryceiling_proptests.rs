//! Property-based tests for `world_agents`, `specialization`, and `query_ceiling`.
//!
//! Covers `WorldAgents`/`ConcurrencyCaps`/`JoinRefusal` invariants,
//! `SpecializationManifest` canonical hashing & divergence severity ordering,
//! and `CeilingQueryCap` monotonic attenuation and expiry boundaries
//! (`Refs #20785`, `Refs #4403`).

use std::collections::BTreeMap;

use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1,
    SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationKind,
    SpecializationManifest,
};
use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, JoinRefusal, NotPresent, PresenceEvent, WorldAgents,
};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_divergence() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

fn arb_spec_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::RawHttpHeaders),
        Just(SpecializationKind::HttpCookies),
        Just(SpecializationKind::HttpSseStream),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::KittyKeyboard),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::GeminiClientCert),
        Just(SpecializationKind::LocalFsAccess),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn arb_join_refusal() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        ident_strategy().prop_map(|granted| JoinRefusal::WrongWorld { granted }),
        Just(JoinRefusal::OutsideCeiling),
        Just(JoinRefusal::AlreadyPresent),
        (ident_strategy(), 0_u32..64).prop_map(|(role, cap)| JoinRefusal::RoleAtCap { role, cap }),
        Just(JoinRefusal::LedgerCheckedOut),
    ]
}

fn frontier_at(input: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

proptest! {
    #[test]
    fn world_agents_caps_refusal_and_empty_state(
        world in ident_strategy(),
        role in ident_strategy(),
        cap in 0_u32..100,
        refusal in arb_join_refusal(),
        agent_key in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let caps = ConcurrencyCaps::none().with(role.clone(), cap);
        let json = serde_json::to_string(&caps).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let back: ConcurrencyCaps =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(back, caps.clone());

        let mut agents = WorldAgents::new(world.clone(), caps);
        prop_assert_eq!(agents.world(), world.as_str());
        prop_assert_eq!(agents.caps().cap(&role), Some(cap));
        prop_assert_eq!(agents.holding(&role), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.session(&agent_key).is_none());
        prop_assert!(agents.spend(&agent_key, now).is_none());

        agents.set_caps(ConcurrencyCaps::none());
        prop_assert_eq!(agents.caps().cap(&role), None);

        prop_assert!(!refusal.to_string().is_empty());
        let r_json = serde_json::to_string(&refusal).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let r_back: JoinRefusal =
            serde_json::from_str(&r_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(r_back, refusal.clone());

        let ev = PresenceEvent {
            seq: 1,
            kind: EVENT_AGENT_JOIN.to_owned(),
            world,
            agent_key,
            agent_label: "a1".to_owned(),
            owner: "owner".to_owned(),
            role,
            refusal: Some(refusal),
            at: now,
        };
        let ev_json = serde_json::to_string(&ev).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let ev_back: PresenceEvent =
            serde_json::from_str(&ev_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(ev_back, ev);
        prop_assert!(!NotPresent { agent_key }.to_string().is_empty(), "condition must hold");
    }

    #[test]
    fn specialization_manifest_digest_and_severity_invariants(
        id in ident_strategy(),
        platform in ident_strategy(),
        kind in arb_spec_kind(),
        div1 in arb_divergence(),
        div2 in arb_divergence(),
    ) {
        prop_assert_eq!(div1.cmp(&div2), div1.ordinal().cmp(&div2.ordinal()));
        prop_assert_eq!(
            div1.requires_blocking_interstitial(),
            div1 == DivergenceSeverity::RulesDivergent
        );
        prop_assert!(!div1.wire_name().is_empty());
        prop_assert!(!kind.wire_name().is_empty());
        prop_assert_eq!(EquivalenceMode::IdenticalRules.wire_name(), "identical-rules");
        prop_assert_eq!(EquivalenceMode::PlatformDivergent.wire_name(), "platform-divergent");

        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![SpecializationEntry {
                id,
                platform,
                kind,
                divergence: div1,
                summary: "summary".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "fallback".to_owned(),
                requires_capabilities: Vec::new(),
                params: BTreeMap::new(),
            }],
        };
        prop_assert_eq!(manifest.canonical_bytes(), manifest.canonical_bytes());
        prop_assert_eq!(manifest.digest(), manifest.digest());
        prop_assert_eq!(manifest.digest_hex().len(), 64);

        let json = serde_json::to_string(&manifest).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let back: SpecializationManifest =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(back, manifest);
    }

    #[test]
    fn ceiling_query_cap_expiry_admits_and_attenuation(
        graph_bytes in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        ceil_seq in 0_u64..1_000_000,
        req_seq in 0_u64..1_000_000,
        expires_at in 0_u64..1_000_000,
        req_expires in 0_u64..1_000_000,
        now in 0_u64..1_000_000,
    ) {
        let cap = CeilingQueryCap {
            graph: LogicalGraphId::new(graph_bytes),
            query_digest,
            ceiling: frontier_at("feed", ceil_seq),
            expires_at,
        };
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);

        let probe_frontier = frontier_at("feed", req_seq);
        prop_assert_eq!(cap.admits(&probe_frontier), req_seq <= ceil_seq);

        // Incomparable input frontier is never admitted and cannot attenuate.
        let other_frontier = frontier_at("other_input", req_seq);
        prop_assert!(!cap.admits(&other_frontier));
        if req_expires <= expires_at {
            prop_assert_eq!(
                cap.attenuate(req_expires, other_frontier),
                Err(CeilingAttenuateError::IncomparableCeiling)
            );
        }

        // Attenuation succeeds iff req_expires <= expires_at && req_seq <= ceil_seq.
        let att = cap.attenuate(req_expires, probe_frontier);
        if req_expires > expires_at {
            prop_assert_eq!(
                att,
                Err(CeilingAttenuateError::LaterExpiry {
                    cap_expires_at: expires_at,
                    requested: req_expires,
                })
            );
        } else if req_seq > ceil_seq {
            prop_assert_eq!(att, Err(CeilingAttenuateError::RaisedCeiling));
        } else {
            let narrowed = att.map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert_eq!(narrowed.graph, cap.graph);
            prop_assert_eq!(narrowed.query_digest, cap.query_digest);
            prop_assert_eq!(narrowed.expires_at, req_expires);
        }
    }
}
