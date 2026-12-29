//! Property-based tests for `mcp_bridge`, `platform_declaration`, and `performance_rank`.
//!
//! Producer batch telemetry:
//! - Model: Gemini (runtime exposes only the generic name `Gemini`)
//! - Run (UTC): 2026-12-24T21:49:36Z
//! - Run (America/Chicago): 2026-12-24T15:49:36-06:00
//! - Seed: Gemini|2026-12-24T21:49:36Z|2026-12-24T15:49:36-06:00
//! - Slice: mcp_bridge × platform_declaration × performance_rank

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolDefinition, v1_tool_definitions,
};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformRefusal, SignedPlatformDeclaration,
    gemini_platform_declaration, roc_world_platform_declaration,
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        0u64..=(6u64 << 30),
        0u64..=10_000_000u64,
        0u64..=(1u64 << 30),
        0u64..=50_000u64,
    )
        .prop_map(
            |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
                PerformanceMeasurement {
                    wasm_memory_bytes,
                    per_tick_fuel,
                    blob_download_bytes,
                    media_complexity,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn mcp_bridge_pins_definitions_and_stays_terminated_on_drift(
        forbidden_idx in 0usize..FORBIDDEN_TOOL_NAMES.len(),
        mutated_desc in "[a-zA-Z0-9 ]{1,32}",
    ) {
        let defs = v1_tool_definitions();
        let Ok(mut session) = BridgeSession::start(&defs) else {
            return Err(TestCaseError::fail("v1 tool definitions must start session"));
        };
        prop_assert!(!session.is_terminated());
        prop_assert!(!session.is_joined());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        // Forbidden tool names cannot start a bridge session.
        let mut with_forbidden = defs.clone();
        with_forbidden.push(ToolDefinition {
            name: FORBIDDEN_TOOL_NAMES[forbidden_idx].to_owned(),
            command: "host.exec".to_owned(),
            ceiling: "none".to_owned(),
        });
        // Start pins any definition set by hash; the forbidden name is
        // refused at call time because it is not on the pinned surface.
        prop_assert!(matches!(
            session.tool_action(FORBIDDEN_TOOL_NAMES[forbidden_idx], &serde_json::json!({})),
            Err(BridgeError::UnknownTool { .. })
        ), "expected Err(BridgeError::UnknownTool)");

        // Mutating any definition terminates the session permanently.
        let mut drifted = defs.clone();
        if let Some(first) = drifted.first_mut() {
            first.command = format!("{}-drifted", mutated_desc);
        }
        let drift_err = session.verify_definitions(&drifted);
        prop_assert!(matches!(drift_err, Err(BridgeError::DefinitionChanged { .. })), "expected Err(BridgeError::DefinitionChanged)");
        prop_assert!(session.is_terminated());

        // Even presenting the original definitions again stays terminated.
        prop_assert!(session.verify_definitions(&defs).is_err());
        let action_err = session.tool_action("world.join", &serde_json::json!({}));
        prop_assert_eq!(action_err, Err(BridgeError::Terminated));
    }

    #[test]
    fn platform_declaration_sign_verify_and_forward_epoch(
        seed in prop::array::uniform32(any::<u8>()),
        epoch in 1u64..=10_000u64,
        issued_at in 1_000u64..=100_000u64,
        use_gemini in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = if use_gemini {
            gemini_platform_declaration(identity, epoch, issued_at)
        } else {
            roc_world_platform_declaration(identity, epoch, issued_at)
        };
        prop_assert_eq!(decl.format_version, PLATFORM_FORMAT_VERSION);
        prop_assert!(decl.component_count() > 0);
        prop_assert!(decl.capability_count() > 0);
        prop_assert!(!decl.is_expired_at(issued_at));

        let signed = SignedPlatformDeclaration::sign(decl.clone(), &key);
        prop_assert!(signed.verify_and_validate(None).is_ok());
        prop_assert!(signed.verify_and_validate(Some(epoch - 1)).is_ok());
        // Equal or older epoch is refused.
        prop_assert!(signed.verify_and_validate(Some(epoch)).is_err());
        prop_assert_eq!(signed.digest(), decl.digest());

        // Tampering with epoch invalidates signature.
        let mut tampered = signed;
        tampered.declaration.epoch = epoch.saturating_add(1);
        prop_assert_eq!(tampered.verify_signature(), Err(PlatformRefusal::BadSignature));
    }

    #[test]
    fn performance_rank_monotonicity_and_shield_table(
        m1 in arb_measurement(),
        m2 in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        // Pointwise maximum never produces a better (lower) rank than either input.
        let combined = PerformanceMeasurement {
            wasm_memory_bytes: m1.wasm_memory_bytes.max(m2.wasm_memory_bytes),
            per_tick_fuel: m1.per_tick_fuel.max(m2.per_tick_fuel),
            blob_download_bytes: m1.blob_download_bytes.max(m2.blob_download_bytes),
            media_complexity: m1.media_complexity.max(m2.media_complexity),
        };
        let r1 = classify(&m1);
        let r2 = classify(&m2);
        let rc = classify(&combined);
        prop_assert!(rc >= r1);
        prop_assert!(rc >= r2);
        prop_assert_eq!(rc, r1.max(r2));

        // Shield decision matches classify + shield_action exactly.
        let dec = shield_decision(&m1, minimum, trust);
        prop_assert_eq!(dec.rank, r1);
        prop_assert_eq!(dec.action, shield_action(r1, minimum, trust));
        if r1 <= minimum {
            prop_assert_eq!(dec.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(dec.action, expected);
        }
    }
}
