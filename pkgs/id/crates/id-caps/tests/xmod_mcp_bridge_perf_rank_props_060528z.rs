//! Cross-module property-based tests for `mcp_bridge`, `platform_performance`,
//! and `performance_rank` (Run 141, `060528z`; Refs #20785, #4403, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::num::{NonZeroU32, NonZeroU64};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance::{
    InsufficientPerformanceSampling, PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceBudgetStatus,
    PerformanceEvidenceRefusal, PerformanceEvidenceStatus, PerformanceLimitDimension,
    PerformanceSamplingFloor, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    assess_fixture_update_budget, assess_sampled_fixture_update_budget, assess_update_budget,
    classify_performance_evidence,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        prop_oneof![
            0_u64..=(5_u64 << 30),
            Just(16 << 20),
            Just(64 << 20),
            Just(256 << 20),
            Just(1 << 30),
            Just(4 << 30),
            Just(u64::MAX),
        ],
        prop_oneof![
            0_u64..=6_000_000_u64,
            Just(10_000),
            Just(50_000),
            Just(200_000),
            Just(1_000_000),
            Just(5_000_000),
            Just(u64::MAX),
        ],
        prop_oneof![
            0_u64..=(600_u64 << 20),
            Just(1 << 20),
            Just(8 << 20),
            Just(32 << 20),
            Just(128 << 20),
            Just(512 << 20),
            Just(u64::MAX),
        ],
        prop_oneof![
            0_u64..=30_000_u64,
            Just(100),
            Just(400),
            Just(1_600),
            Just(6_400),
            Just(25_600),
            Just(u64::MAX),
        ],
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

fn make_declaration(seed: u8) -> (SigningKey, SignedPlatformDeclaration) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let decl = SignedPlatformDeclaration::sign(
        gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        ),
        &key,
    );
    (key, decl)
}

fn make_valid_evidence(
    decl: &SignedPlatformDeclaration,
    fixture_digest: String,
    host_profile: String,
    minimum_updates_per_second: u64,
    sample_count: u32,
    measurement_window_ms: u64,
) -> PlatformPerformanceEvidence {
    PlatformPerformanceEvidence {
        format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
        base_declaration_digest: decl.declaration.digest(),
        guest: "roc-world-example".to_owned(),
        guest_version: "sha256:guest-fixture-v1".to_owned(),
        runtime: "roc-wasm".to_owned(),
        runtime_version: "1.0.0".to_owned(),
        fixture: "ecs-entity-query".to_owned(),
        fixture_version: "1".to_owned(),
        fixture_digest,
        entity_count: 10_000,
        update_count: 100_000,
        query_profile: vec!["position.iter".to_owned(), "velocity.get".to_owned()],
        component_access: vec!["position:read".to_owned(), "velocity:read".to_owned()],
        host_profile,
        cpu_model: "Example CPU".to_owned(),
        cpu_cores: 8,
        memory_bytes: 16_u64 * 1024 * 1024 * 1024,
        os_release: "linux-6.1".to_owned(),
        minimum_updates_per_second,
        sample_count,
        measurement_window_ms,
    }
}

fn hex_of(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0f)] as char);
    }
    out
}

proptest! {
    #[test]
    fn mcp_bridge_definition_pin_tamper_permanently_terminates(
        idx in 0_usize..7_usize,
        suffix in "[a-z0-9_-]{1,12}",
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs).unwrap();
        let pinned = session.pinned_definition_hash();
        prop_assert!(!session.is_terminated());
        prop_assert_eq!(session.verify_definitions(&defs), Ok(()));

        let mut tampered = defs.clone();
        tampered[idx].ceiling.push_str(&suffix);
        let err = session.verify_definitions(&tampered).unwrap_err();
        match err {
            BridgeError::DefinitionChanged { expected, actual } => {
                prop_assert_eq!(expected, pinned);
                prop_assert_ne!(actual, pinned);
            }
            other => prop_assert!(false, "expected DefinitionChanged, got {other:?}"),
        }
        prop_assert!(session.is_terminated());

        // Re-presenting original definitions cannot un-terminate the session.
        prop_assert!(matches!(
            session.verify_definitions(&defs),
            Err(BridgeError::DefinitionChanged { expected, .. }) if expected == pinned
        ), "expected Err(BridgeError::DefinitionChanged)");
        prop_assert_eq!(
            session.tool_action("world.join", &json!({ "capability": "cap-1" })),
            Err(BridgeError::Terminated)
        );
    }

    #[test]
    fn mcp_bridge_unknown_tools_are_refused_without_state_change(
        unknown in "[a-z]{1,8}\\.[a-z]{1,8}".prop_filter("not a v1 tool", |name| {
            !v1_tool_definitions().iter().any(|d| d.name == *name)
        }),
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs).unwrap();
        prop_assert_eq!(
            session.tool_action(&unknown, &json!({})),
            Err(BridgeError::UnknownTool { name: unknown })
        );
        prop_assert!(!session.is_joined());
        prop_assert!(!session.is_terminated());

        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert_eq!(
                session.tool_action(forbidden, &json!({})),
                Err(BridgeError::UnknownTool {
                    name: forbidden.to_owned(),
                })
            );
        }
    }

    #[test]
    fn mcp_bridge_join_invoke_hex_and_screen_read_drain_invariants(
        cap in "[a-zA-Z0-9_-]{1,24}",
        payload in "[a-zA-Z0-9 _:-]{0,48}",
        screen in "[a-zA-Z0-9 _:-]{1,32}",
        chat_msg in "[a-zA-Z0-9 _:-]{1,32}",
        revision in 1_u64..10_000_u64,
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs).unwrap();

        // Pre-join calls to session-scoped tools fail with NotJoined.
        prop_assert_eq!(
            session.tool_action("screen.read", &json!({})),
            Err(BridgeError::NotJoined { tool: "screen.read" })
        );

        let join = session
            .tool_action(
                "world.join",
                &json!({
                    "capability": cap,
                    "after": revision,
                }),
            )
            .unwrap();
        prop_assert!(session.is_joined());
        prop_assert_eq!(
            join,
            ToolAction::SendFrame(json!({
                "type": "join",
                "capability": cap,
                "after": revision,
                "agent_profile": true,
            }))
        );
        prop_assert_eq!(
            session.tool_action("world.join", &json!({ "capability": "dup" })),
            Err(BridgeError::AlreadyJoined)
        );

        // program.invoke encodes payload bytes as exact lowercase hex.
        let invoke = session
            .tool_action(
                "program.invoke",
                &json!({
                    "program": "demo",
                    "object": "obj-1",
                    "arguments": payload,
                    "screen_revision": revision,
                }),
            )
            .unwrap();
        prop_assert_eq!(
            invoke,
            ToolAction::SendFrame(json!({
                "type": "input",
                "data_hex": hex_of(payload.as_bytes()),
                "screen_revision": revision,
            }))
        );

        // Observe full view and semantic_diff; screen.read renders and drains pending changes.
        session.observe_frame(&json!({
            "type": "view",
            "view_revision": revision,
            "data": screen,
        }));
        session.observe_frame(&json!({
            "type": "semantic_diff",
            "view_revision": revision + 1,
            "changes": [
                { "kind": "chat_posted", "text": chat_msg },
                { "kind": "object_changed", "entity_ref": "ent-42", "state": "open" },
            ],
        }));
        prop_assert_eq!(session.view_revision(), revision + 1);
        prop_assert_eq!(session.pending_changes().len(), 2);

        let ToolAction::Local(rendered) = session.tool_action("screen.read", &json!({})).unwrap()
        else {
            prop_assert!(false, "screen.read must return ToolAction::Local");
            unreachable!();
        };
        prop_assert!(rendered.starts_with(&screen));
        prop_assert!(rendered.contains(&chat_msg));
        prop_assert!(session.pending_changes().is_empty());

        // object.inspect finds the observed entity_ref.
        let ToolAction::Local(inspected) = session
            .tool_action("object.inspect", &json!({ "entity_ref": "ent-42" }))
            .unwrap()
        else {
            prop_assert!(false, "object.inspect must return ToolAction::Local");
            unreachable!();
        };
        prop_assert!(inspected.contains("object_changed"));

        // world.leave closes and resets joined/subscribed state.
        prop_assert_eq!(
            session.tool_action("world.leave", &json!({})),
            Ok(ToolAction::Close)
        );
        prop_assert!(!session.is_joined());
        prop_assert!(!session.is_subscribed());
    }

    #[test]
    fn platform_performance_signed_budget_and_sampling_floor(
        key_seed in 1_u8..=250_u8,
        observed_ups in 1_u64..=500_000_u64,
        required_ups in 1_u64..=500_000_u64,
        samples in 1_u32..=20_u32,
        floor_samples in 1_u32..=20_u32,
        window_ms in 100_u64..=5_000_u64,
        floor_window_ms in 100_u64..=5_000_u64,
        host_profile in "[a-z0-9-]{3,16}",
    ) {
        let (key, decl) = make_declaration(key_seed);
        let fixture_digest = "b".repeat(64);
        let ev = make_valid_evidence(
            &decl,
            fixture_digest.clone(),
            host_profile.clone(),
            observed_ups,
            samples,
            window_ms,
        );
        let signed = SignedPlatformPerformanceEvidence::sign(ev.clone(), &key);

        // Absent evidence is always Unknown.
        prop_assert_eq!(
            classify_performance_evidence(&decl, None),
            Ok(PerformanceEvidenceStatus::Unknown)
        );
        prop_assert_eq!(
            assess_update_budget(&decl, None, &host_profile, required_ups),
            PerformanceBudgetStatus::Unknown
        );

        // Signed evidence verifies and yields deterministic digest.
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&signed)),
            Ok(PerformanceEvidenceStatus::Verified(&signed.evidence))
        );
        prop_assert_eq!(ev.digest().len(), 64);
        prop_assert_eq!(ev.digest(), signed.evidence.digest());

        // Sampling floor vs budget classification.
        let floor = PerformanceSamplingFloor {
            samples: NonZeroU32::new(floor_samples).unwrap(),
            window_ms: NonZeroU64::new(floor_window_ms).unwrap(),
        };
        let sampled = assess_sampled_fixture_update_budget(
            &decl,
            Some(&signed),
            &host_profile,
            &fixture_digest,
            required_ups,
            floor,
        );
        if samples < floor_samples || window_ms < floor_window_ms {
            prop_assert_eq!(
                sampled,
                Err(InsufficientPerformanceSampling {
                    observed_samples: samples,
                    observed_window_ms: window_ms,
                })
            );
        } else if observed_ups >= required_ups {
            let status = sampled.unwrap();
            prop_assert!(status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::MeetsBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                }
            );
        } else {
            let status = sampled.unwrap();
            prop_assert!(!status.meets_budget());
            prop_assert_eq!(
                status,
                PerformanceBudgetStatus::BelowBudget {
                    required_updates_per_second: required_ups,
                    observed_updates_per_second: observed_ups,
                    limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
                }
            );
        }
    }

    #[test]
    fn platform_performance_refuses_tampering_mismatches_and_zero_budget(
        key_seed in 1_u8..=250_u8,
        delta in 1_u64..=1_000_u64,
    ) {
        let (key, decl) = make_declaration(key_seed);
        let digest_a = "a".repeat(64);
        let digest_b = "c".repeat(64);
        let ev = make_valid_evidence(&decl, digest_a, "host-a".to_owned(), 50_000, 5, 1_000);
        let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);

        // Tampering with signed throughput invalidates signature.
        let mut tampered = signed.clone();
        tampered.evidence.minimum_updates_per_second =
            tampered.evidence.minimum_updates_per_second.saturating_add(delta);
        prop_assert_eq!(
            classify_performance_evidence(&decl, Some(&tampered)),
            Err(PerformanceEvidenceRefusal::BadSignature)
        );

        // Host profile mismatch is refused.
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), "host-b", 10_000),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                expected: "host-b".to_owned(),
                observed: "host-a".to_owned(),
            })
        );

        // Fixture digest mismatch is refused.
        prop_assert_eq!(
            assess_fixture_update_budget(&decl, Some(&signed), "host-a", &digest_b, 10_000),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::FixtureDigestMismatch {
                expected: digest_b,
                observed: "a".repeat(64),
            })
        );

        // Zero required throughput is refused.
        prop_assert_eq!(
            assess_update_budget(&decl, Some(&signed), "host-a", 0),
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::InvalidRequiredThroughput)
        );
    }

    #[test]
    fn performance_rank_classify_is_monotonic_and_worst_dimension_decides(
        a in arb_measurement(),
        b in arb_measurement(),
    ) {
        let upper = PerformanceMeasurement {
            wasm_memory_bytes: a.wasm_memory_bytes.max(b.wasm_memory_bytes),
            per_tick_fuel: a.per_tick_fuel.max(b.per_tick_fuel),
            blob_download_bytes: a.blob_download_bytes.max(b.blob_download_bytes),
            media_complexity: a.media_complexity.max(b.media_complexity),
        };
        prop_assert!(classify(&a) <= classify(&upper));
        prop_assert!(classify(&b) <= classify(&upper));

        // Worst single dimension determines the overall rank.
        let zero = PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        };
        let worst_single = [
            classify(&PerformanceMeasurement {
                wasm_memory_bytes: a.wasm_memory_bytes,
                ..zero
            }),
            classify(&PerformanceMeasurement {
                per_tick_fuel: a.per_tick_fuel,
                ..zero
            }),
            classify(&PerformanceMeasurement {
                blob_download_bytes: a.blob_download_bytes,
                ..zero
            }),
            classify(&PerformanceMeasurement {
                media_complexity: a.media_complexity,
                ..zero
            }),
        ]
        .into_iter()
        .max()
        .unwrap();
        prop_assert_eq!(classify(&a), worst_single);
    }

    #[test]
    fn performance_rank_shield_decision_and_serde_roundtrip(
        measurement in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let decision = shield_decision(&measurement, minimum, trust);
        let rank = classify(&measurement);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(rank, minimum, trust));

        if rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected);
        }

        // JSON round-trips for all serde-enabled rank/shield types.
        let m_json = serde_json::to_string(&measurement).unwrap();
        prop_assert_eq!(
            serde_json::from_str::<PerformanceMeasurement>(&m_json).unwrap(),
            measurement
        );
        let r_json = serde_json::to_string(&rank).unwrap();
        prop_assert_eq!(
            serde_json::from_str::<PerformanceRank>(&r_json).unwrap(),
            rank
        );
        let t_json = serde_json::to_string(&trust).unwrap();
        prop_assert_eq!(
            serde_json::from_str::<PetnameTrust>(&t_json).unwrap(),
            trust
        );
        let a_json = serde_json::to_string(&decision.action).unwrap();
        prop_assert_eq!(
            serde_json::from_str::<ShieldAction>(&a_json).unwrap(),
            decision.action
        );
    }
}

#[test]
fn platform_performance_refuses_unsorted_or_duplicate_profiles() {
    let (key, decl) = make_declaration(9);
    let mut ev = make_valid_evidence(&decl, "d".repeat(64), "host-a".to_owned(), 50_000, 3, 500);
    ev.query_profile = vec!["z.iter".to_owned(), "a.get".to_owned()];
    let signed = SignedPlatformPerformanceEvidence::sign(ev, &key);
    assert_eq!(
        classify_performance_evidence(&decl, Some(&signed)),
        Err(PerformanceEvidenceRefusal::InvalidProfile("query_profile"))
    );

    let mut dup = make_valid_evidence(&decl, "d".repeat(64), "host-a".to_owned(), 50_000, 3, 500);
    dup.component_access = vec!["pos:read".to_owned(), "pos:read".to_owned()];
    let signed_dup = SignedPlatformPerformanceEvidence::sign(dup, &key);
    assert_eq!(
        classify_performance_evidence(&decl, Some(&signed_dup)),
        Err(PerformanceEvidenceRefusal::InvalidProfile(
            "component_access"
        ))
    );
}
