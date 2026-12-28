//! Cross-module property-based tests for `composition_purity` and `mcp_policy`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T10:49:53Z
//! - Run timestamp (America/Chicago): 2026-12-27T04:49:53-06:00
//! - Randomization seed: Gemini|2026-12-27T10:49:53Z|2026-12-27T04:49:53-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, evaluate, evaluate_dual_vector, profile_purity_level,
};
use id_caps::mcp_bridge::{BridgeSession, ToolAction, v1_tool_definitions};
use id_caps::mcp_policy::{
    AuditOutcome, CapabilityCeiling, CeilingLeg, PolicyOutcome, PolicyRefusal, PolicySession,
    Quota, RefusalKind, RoleGrant,
};
use id_caps::role_config::QuotaClass;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;
use serde_json::json;

const TEST_NOW: u64 = 1_700_000_000;

fn registered_names_vec() -> Vec<String> {
    PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name.to_owned())
        .collect()
}

fn cap_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let all = registered_names_vec();
    let count = all.len().max(1);
    prop::collection::vec(0usize..count, 0..=8).prop_map(move |idxs| {
        idxs.into_iter()
            .filter_map(|i| all.get(i).cloned())
            .collect()
    })
}

fn make_grant(world: &str, allowed_tools: BTreeSet<String>) -> RoleGrant {
    RoleGrant {
        agent_key: [5; 32],
        agent_label: "auditor".to_owned(),
        owner: "drew".to_owned(),
        world: world.to_owned(),
        capability_ref: "grant-104953z".to_owned(),
        ceiling: CapabilityCeiling {
            tools: allowed_tools,
            worlds: BTreeSet::from([world.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
            program_allowlist: BTreeSet::from(["scorekeeper".to_owned()]),
        },
        role: "auditor".to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 16,
                tool_calls: 64,
                program_invocations: 4,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

fn make_session(grant: RoleGrant, key_byte: u8) -> PolicySession {
    let bridge = BridgeSession::start(&v1_tool_definitions()).unwrap();
    PolicySession::new(
        grant,
        bridge,
        SigningKey::from_bytes(&[key_byte; 32]),
        TEST_NOW,
    )
}

proptest! {
    #[test]
    fn embed_vs_integrate_purity_monotone_and_isolated(
        parent_names in cap_subset_strategy(),
        child_names in cap_subset_strategy(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        let embed = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(embed.is_isolated());
        prop_assert!(!embed.is_unified());
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert_eq!(&embed.parent_effective, &parent);
        prop_assert_eq!(&embed.child_effective, &child);

        let integrate = evaluate(CompositionMode::Integrate, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(!integrate.is_isolated());
        prop_assert!(integrate.is_unified());
        prop_assert!(integrate.allow_direct_ipc);
        let merged = parent.upsert(&child);
        prop_assert_eq!(&integrate.parent_effective, &merged);
        prop_assert_eq!(&integrate.child_effective, &merged);
        prop_assert_eq!(integrate.unified.as_ref(), Some(&merged));

        let empty_channels = BTreeSet::new();
        let dv_embed = evaluate_dual_vector(
            CompositionMode::Embed,
            &parent,
            &child,
            &empty_channels,
            &PROVIDER_REGISTRY,
        );
        let dv_integrate = evaluate_dual_vector(
            CompositionMode::Integrate,
            &parent,
            &child,
            &empty_channels,
            &PROVIDER_REGISTRY,
        );

        let parent_level = profile_purity_level(&parent, &PROVIDER_REGISTRY);
        let child_level = profile_purity_level(&child, &PROVIDER_REGISTRY);
        let joined = parent_level.join(child_level);
        prop_assert!(dv_embed.self_level <= dv_embed.envelope_level);
        prop_assert_eq!(dv_integrate.self_level, joined);
        prop_assert_eq!(dv_integrate.envelope_level, joined);
    }

    #[test]
    fn uncertified_profile_fails_closed_across_upsert(
        parent_names in cap_subset_strategy(),
        child_names in cap_subset_strategy(),
    ) {
        let mut parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        parent.certified = false;
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);

        prop_assert_eq!(
            profile_purity_level(&parent, &PROVIDER_REGISTRY),
            PurityLevel::UnscopedImpure
        );
        let merged = parent.upsert(&child);
        prop_assert!(!merged.certified);
        prop_assert_eq!(
            profile_purity_level(&merged, &PROVIDER_REGISTRY),
            PurityLevel::UnscopedImpure
        );
    }

    #[test]
    fn ceiling_leg_display_roundtrips(ident in "[a-z][a-z0-9._-]{1,24}") {
        for leg in [
            CeilingLeg::Tool(ident.clone()),
            CeilingLeg::World(ident.clone()),
            CeilingLeg::ObjectClass(ident),
        ] {
            let rendered = leg.to_string();
            prop_assert_eq!(CeilingLeg::from_detail(&rendered), Some(leg));
        }
    }

    #[test]
    fn mcp_policy_disallowed_tool_refused_zero_charge_and_chain_valid(
        world in "[a-z][a-z0-9-]{2,16}",
        key_byte in 1u8..=250u8,
    ) {
        let mut tools: BTreeSet<String> = v1_tool_definitions()
            .iter()
            .map(|d| d.name.clone())
            .collect();
        tools.remove("chat.post");

        let mut session = make_session(make_grant(&world, tools), key_byte);
        let join_out = session.act("world.join", &json!({ "capability": "cap-1" }), TEST_NOW);
        prop_assert!(matches!(join_out, PolicyOutcome::Executed(ToolAction::SendFrame(_))), "expected PolicyOutcome::Executed");

        let spend_before = session.spend(TEST_NOW);
        let refused = session.act("chat.post", &json!({ "text": "probe" }), TEST_NOW + 1);
        prop_assert!(matches!(
            refused,
            PolicyOutcome::Refused(PolicyRefusal {
                kind: RefusalKind::Ceiling,
                ..
            })
        ), "expected PolicyOutcome::Refused");
        prop_assert_eq!(session.spend(TEST_NOW + 1), spend_before);
        let last = session.audit_events().last().unwrap();
        prop_assert!(matches!(last.outcome, AuditOutcome::RefusedCeiling { .. }), "expected AuditOutcome::RefusedCeiling");
        prop_assert_eq!(last.quota_charged, Quota::zero());
        prop_assert!(session.verify_audit().is_ok());
    }

    #[test]
    fn cross_module_embed_isolation_preserves_policy_exit_and_audit_chain(
        parent_names in cap_subset_strategy(),
        child_names in cap_subset_strategy(),
        key_byte in 1u8..=250u8,
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        let outcome = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
        prop_assert!(outcome.is_isolated());

        // Bind a minimal MCP ceiling (only world.join) and verify world.leave always succeeds
        // even when no in-world tool is granted, keeping the signed audit chain valid.
        let tools = BTreeSet::from(["world.join".to_owned()]);
        let mut session = make_session(make_grant("isolated-world", tools), key_byte);
        let _ = session.act("world.join", &json!({ "capability": "cap-iso" }), TEST_NOW);
        let leave = session.act("world.leave", &json!({}), TEST_NOW + 2);
        prop_assert!(!matches!(leave, PolicyOutcome::Refused(_)), "expected PolicyOutcome::Refused");
        prop_assert!(session.verify_audit().is_ok());
    }
}
