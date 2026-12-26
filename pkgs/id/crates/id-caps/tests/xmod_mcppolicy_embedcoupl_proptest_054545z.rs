//! Cross-module property-based tests for `mcp_policy` and `embed_coupling`.
//!
//! Run telemetry:
//! - Active Model: Gemini (the runtime exposes only the generic name Gemini)
//! - Timestamp (UTC): 2026-12-25T05:45:45Z
//! - Timestamp (America/Chicago): 2026-12-24T23:45:45-06:00
//! - Seed: `Gemini|2026-12-25T05:45:45Z|2026-12-24T23:45:45-06:00`
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::composition_purity::CapabilityProfile;
use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::mcp_bridge::BridgeSession;
use id_caps::mcp_policy::{
    AuditError, AuditOutcome, CapabilityCeiling, CeilingLeg, PolicyOutcome, PolicySession, Quota,
    RefusalKind, RoleGrant, verify_audit_chain,
};
use id_caps::role_config::QuotaClass;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn unknown_provider_name() -> impl Strategy<Value = String> {
    "unregistered_prov_[a-z]{3,8}_[0-9]{1,3}"
}

fn channel_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{2,14}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn coupling_direction_carries_host_data_truth_table(
        name in channel_name(),
    ) {
        prop_assert!(CouplingDirection::HostToChild.carries_host_data());
        prop_assert!(!CouplingDirection::ChildToHost.carries_host_data());
        prop_assert!(CouplingDirection::Both.carries_host_data());

        let ch = EmbedChannel::new(&name, CouplingDirection::Both);
        prop_assert_eq!(ch.name, name);
        prop_assert_eq!(ch.direction, CouplingDirection::Both);
    }

    #[test]
    fn embed_evaluation_viewport_only_vs_data_coupled_and_fail_closed_refusals(
        ch_name in channel_name(),
        unreg in unknown_provider_name(),
    ) {
        let host_pure = CapabilityProfile::empty_pure();
        let child_pure = CapabilityProfile::empty_pure();
        let waived = BTreeSet::new();

        // No channels => ViewportOnly with Separate disclosure and admitted = true.
        let vp = evaluate_embed(&host_pure, &child_pure, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(vp.kind, EmbedKind::ViewportOnly);
        prop_assert!(vp.admitted());
        prop_assert!(matches!(vp.disclosure, EmbedDisclosure::Separate { .. }), "expected Separate disclosure");
        prop_assert_eq!(vp.envelope_level, PurityLevel::L1Pure);

        // Declared channel => DataCoupled with Union disclosure.
        let channels = vec![EmbedChannel::new(&ch_name, CouplingDirection::HostToChild)];
        let dc = evaluate_embed(&host_pure, &child_pure, &channels, &waived, &PROVIDER_REGISTRY);
        prop_assert_eq!(dc.kind, EmbedKind::DataCoupled);
        prop_assert!(dc.admitted());
        prop_assert!(matches!(dc.disclosure, EmbedDisclosure::Union { .. }), "expected Union disclosure");

        // Unregistered provider fails closed into unannotated + UnannotatedProviders refusal.
        let names = BTreeSet::from([unreg.clone()]);
        let unreg_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &names);
        let unann = unannotated_names(&unreg_profile, &PROVIDER_REGISTRY);
        prop_assert!(unann.contains(&unreg));

        let refused = evaluate_embed(&host_pure, &unreg_profile, &channels, &waived, &PROVIDER_REGISTRY);
        prop_assert!(!refused.admitted());
        prop_assert!(refused.refusals.iter().any(|r| matches!(
            r,
            EmbedRefusal::UnannotatedProviders { names } if names.contains(&unreg)
        )), "expected UnannotatedProviders refusal");

        // Uncertified scan on host or child fails closed with UncertifiedScan refusal.
        let mut uncert_child = CapabilityProfile::empty_pure();
        uncert_child.certified = false;
        let refused_uncert = evaluate_embed(&host_pure, &uncert_child, &[], &waived, &PROVIDER_REGISTRY);
        prop_assert!(!refused_uncert.admitted());
        prop_assert!(refused_uncert.refusals.iter().any(|r| matches!(
            r,
            EmbedRefusal::UncertifiedScan { .. }
        )), "expected UncertifiedScan refusal");
    }

    #[test]
    fn ceiling_leg_and_audit_outcome_codes_are_stable(
        tool in "[a-z]{2,8}\\.[a-z]{2,8}",
        world in "world-[a-z0-9]{2,10}",
        axis in "[a-z_]{3,12}",
        tok in 0u64..1000,
        cur in 1001u64..2000,
    ) {
        let legs = [
            CeilingLeg::Tool(tool),
            CeilingLeg::World(world),
            CeilingLeg::ObjectClass("board".to_owned()),
            CeilingLeg::ClassNotEstablished,
            CeilingLeg::Program("app".to_owned()),
            CeilingLeg::NoProgram,
        ];
        for leg in &legs {
            let rendered = leg.to_string();
            prop_assert!(!rendered.is_empty());
            let parsed_leg = CeilingLeg::from_detail(&rendered);
            prop_assert_eq!(parsed_leg.as_ref(), Some(leg));
        }

        prop_assert_eq!(AuditOutcome::Executed.refusal_code(), None);
        prop_assert_eq!(
            AuditOutcome::RefusedCeiling { detail: "x".to_owned() }.refusal_code(),
            Some("ceiling")
        );
        prop_assert_eq!(
            AuditOutcome::RefusedQuota { axis }.refusal_code(),
            Some("quota")
        );
        prop_assert_eq!(AuditOutcome::RefusedParked.refusal_code(), Some("parked"));
        prop_assert_eq!(
            AuditOutcome::RefusedStaleInput { token: tok, current: cur }.refusal_code(),
            Some("stale_input")
        );
    }

    #[test]
    fn policy_session_refuses_outside_ceiling_and_verifies_signed_audit_chain(
        key_bytes in any::<[u8; 32]>(),
        agent_key in any::<[u8; 32]>(),
        tool in "[a-z]{3,10}\\.[a-z]{3,10}",
        t0 in 1_000u64..100_000u64,
    ) {
        let host_key = SigningKey::from_bytes(&key_bytes);
        let bridge_res = BridgeSession::start(&[]);
        prop_assert!(bridge_res.is_ok());
        if let Ok(bridge) = bridge_res {
            let grant = RoleGrant {
                agent_key,
                agent_label: "auditor".to_owned(),
                owner: "alice".to_owned(),
                world: "world-audit".to_owned(),
                capability_ref: "cap-ref-054545z".to_owned(),
                ceiling: CapabilityCeiling {
                    tools: BTreeSet::new(),
                    worlds: BTreeSet::from(["world-audit".to_owned()]),
                    object_classes: BTreeSet::new(),
                    program_allowlist: BTreeSet::new(),
                },
                role: "reader".to_owned(),
                quota_class: QuotaClass {
                    budget: Quota {
                        frames: 10,
                        tool_calls: 10,
                        program_invocations: 10,
                    },
                    replenishment: None,
                },
                rate_limits: Vec::new(),
            };
            let mut session = PolicySession::new(grant, bridge, host_key, t0);
            prop_assert!(!session.is_parked());
            prop_assert_eq!(session.spend(t0), Quota::zero());
            prop_assert!(session.verify_audit().is_ok());

            // Calling any tool not in the empty ceiling must be refused with RefusalKind::Ceiling.
            let outcome = session.act(&tool, &serde_json::json!({}), t0 + 1);
            prop_assert!(matches!(
                outcome,
                PolicyOutcome::Refused(ref r) if r.kind == RefusalKind::Ceiling && r.park_event.is_none()
            ));

            // Audit chain must record the refusal and verify cleanly under the host key.
            let events = session.audit_events();
            prop_assert_eq!(events.len(), 1);
            prop_assert!(session.verify_audit().is_ok());
            prop_assert!(verify_audit_chain(events, &session.host_verifying_key()).is_ok());

            // Tampering with the event tool name must break hash/signature verification.
            let mut tampered = events.to_vec();
            tampered[0].tool.push_str("_tampered");
            let tamper_res = verify_audit_chain(&tampered, &session.host_verifying_key());
            prop_assert!(matches!(
                tamper_res,
                Err(AuditError::HashMismatch { seq: 0 } | AuditError::BadSignature { seq: 0 })
            ), "expected audit chain rejection");
        }
    }
}
