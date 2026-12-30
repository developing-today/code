//! Cross-module property-based tests for `constitution` and `mcp_bridge`
//! (`id-caps`, Run 163 / `034907z`).
//!
//! Covers `Power -> Authority` partitioning, invariant/host preemption,
//! overflow-free `Threshold::met_by`, `Charter` validation boundaries and
//! `deny_unknown_fields`, `ratify` notice/amendment-delay/admin gating,
//! `BridgeSession` irreversible definition-pin termination, join/leave
//! lifecycle, forbidden-tool rejection, `program.invoke` hex encoding,
//! `observe_frame`/`screen_read` state transitions, and cross-module
//! governance-gated MCP tool execution.

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use proptest::prelude::*;

fn arb_power() -> impl Strategy<Value = Power> {
    (0usize..Power::ALL.len()).prop_map(|idx| Power::ALL[idx])
}

fn decode_lowercase_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            _ => return None,
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            _ => return None,
        };
        out.push((hi << 4) | lo);
    }
    Some(out)
}

proptest! {
    #[test]
    fn power_authority_partition_and_invariant_host_preemption(
        power in arb_power(),
        eligible in any::<u64>(),
        approve in any::<u64>(),
        reject in any::<u64>(),
        opened_at_ms in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        let charter = Charter::default();
        let amended = if power == Power::AmendCharter {
            Some(Charter::default())
        } else {
            None
        };
        let proposal = Proposal {
            power,
            opened_at_ms,
            amended,
        };
        let tally = Tally {
            eligible,
            approve,
            reject,
        };

        let outcome = ratify(&charter, &proposal, tally, now_ms)
            .map_err(|err| TestCaseError::fail(format!("valid charter/proposal errored: {err}")))?;

        match power.authority() {
            Authority::Invariant => prop_assert_eq!(outcome, Outcome::Forbidden),
            Authority::HostOperator => prop_assert_eq!(outcome, Outcome::HostOnly),
            Authority::WorldAdmin => {
                prop_assert!(matches!(
                    outcome,
                    Outcome::NoticePending { .. } | Outcome::NotPassed | Outcome::AwaitsAdmin
                ), "expected Outcome::NoticePending");
            }
            Authority::Community => {
                prop_assert!(matches!(
                    outcome,
                    Outcome::NoticePending { .. } | Outcome::NotPassed | Outcome::Effective { .. }
                ), "expected Outcome::NoticePending");
            }
        }
    }

    #[test]
    fn threshold_met_by_overflow_free_and_monotonic(
        quorum_percent in 1u8..=100,
        approve_percent in 51u8..=100,
        eligible in prop_oneof![Just(0u64), 1u64..10_000, Just(u64::MAX)],
        approve in prop_oneof![0u64..10_000, Just(u64::MAX)],
        reject in prop_oneof![0u64..10_000, Just(u64::MAX)],
    ) {
        let threshold = Threshold {
            quorum_percent,
            approve_percent,
        };
        let tally = Tally {
            eligible,
            approve,
            reject,
        };

        let cast = u128::from(approve) + u128::from(reject);
        let elig = u128::from(eligible);
        let expected = elig > 0
            && cast <= elig
            && cast * 100 >= elig * u128::from(quorum_percent)
            && u128::from(approve) * 100 >= cast * u128::from(approve_percent);

        prop_assert_eq!(threshold.met_by(tally), expected);

        // Monotonicity: adding one approval vote while staying <= eligible preserves passage.
        if expected && cast < elig {
            let stronger = Tally {
                eligible,
                approve: approve.saturating_add(1),
                reject,
            };
            prop_assert!(threshold.met_by(stronger));
        }
    }

    #[test]
    fn charter_validation_boundaries_and_serde_deny_unknown_fields(
        ord_q in prop_oneof![Just(0u8), 1u8..=100, Just(101u8)],
        ord_a in prop_oneof![Just(50u8), 51u8..=100, Just(101u8)],
        amd_q in prop_oneof![Just(0u8), 1u8..=100, Just(101u8)],
        amd_a in prop_oneof![Just(50u8), 51u8..=100, Just(101u8)],
        rec_q in prop_oneof![Just(0u8), 1u8..=100, Just(101u8)],
        rec_a in prop_oneof![Just(50u8), 51u8..=100, Just(101u8)],
        notice_ms in prop_oneof![0u64..1_000_000, Just(MAX_PERIOD_MS), Just(MAX_PERIOD_MS + 1)],
        appeal_levels in 0u8..=MAX_APPEAL_LEVELS + 2,
        pre_approval_reviewers in 0u8..=MAX_PRE_APPROVAL_REVIEWERS + 2,
        pre_approval in any::<bool>(),
    ) {
        let charter = Charter {
            ordinary: Threshold {
                quorum_percent: ord_q,
                approve_percent: ord_a,
            },
            amendment: Threshold {
                quorum_percent: amd_q,
                approve_percent: amd_a,
            },
            notice_ms,
            amendment_delay_ms: 1_000,
            appeal_levels,
            appeal_window_ms: 1_000,
            moderator_term_ms: 0,
            recall: Threshold {
                quorum_percent: rec_q,
                approve_percent: rec_a,
            },
            pre_approval,
            pre_approval_reviewers,
        };

        let thr_ok = |q: u8, a: u8| (1..=100).contains(&q) && (51..=100).contains(&a);
        let expected_ok = thr_ok(ord_q, ord_a)
            && thr_ok(amd_q, amd_a)
            && thr_ok(rec_q, rec_a)
            && amd_q >= ord_q
            && amd_a >= ord_a
            && notice_ms <= MAX_PERIOD_MS
            && (1..=MAX_APPEAL_LEVELS).contains(&appeal_levels)
            && (1..=MAX_PRE_APPROVAL_REVIEWERS).contains(&pre_approval_reviewers);

        prop_assert_eq!(charter.validate().is_ok(), expected_ok);

        let json = serde_json::to_string(&charter)
            .map_err(|err| TestCaseError::fail(format!("serialize charter failed: {err}")))?;
        let decoded: Charter = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize charter failed: {err}")))?;
        prop_assert_eq!(decoded, charter);

        let mut value: serde_json::Value = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("json value parse failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert("rogue_field".to_owned(), serde_json::json!(1));
        }
        let bad_json = serde_json::to_string(&value)
            .map_err(|err| TestCaseError::fail(format!("json value serialize failed: {err}")))?;
        prop_assert!(serde_json::from_str::<Charter>(&bad_json).is_err());
    }

    #[test]
    fn ratify_notice_amendment_delay_and_admin_gating(
        opened_at_ms in 0u64..10_000_000,
        notice_ms in 1u64..100_000,
        amendment_delay_ms in 1u64..100_000,
        early_delta in 1u64..100_000,
        after_delta in 0u64..100_000,
    ) {
        let mut charter = Charter::default();
        charter.notice_ms = notice_ms;
        charter.amendment_delay_ms = amendment_delay_ms;

        let passing_tally = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };
        let failing_tally = Tally {
            eligible: 100,
            approve: 10,
            reject: 90,
        };

        let until_ms = opened_at_ms.saturating_add(notice_ms);
        let early_now = until_ms.saturating_sub(early_delta.min(until_ms).max(1));
        let ready_now = until_ms.saturating_add(after_delta);

        // New charter tries to set amendment_delay_ms = 0; current charter's delay MUST apply.
        let mut zero_delay_next = Charter::default();
        zero_delay_next.amendment_delay_ms = 0;

        let amend_prop = Proposal {
            power: Power::AmendCharter,
            opened_at_ms,
            amended: Some(zero_delay_next),
        };

        if early_now < until_ms {
            prop_assert_eq!(
                ratify(&charter, &amend_prop, passing_tally, early_now),
                Ok(Outcome::NoticePending { until_ms })
            );
        }
        prop_assert_eq!(
            ratify(&charter, &amend_prop, failing_tally, ready_now),
            Ok(Outcome::NotPassed)
        );
        prop_assert_eq!(
            ratify(&charter, &amend_prop, passing_tally, ready_now),
            Ok(Outcome::Effective {
                effective_at_ms: ready_now.saturating_add(amendment_delay_ms),
            })
        );

        // AmendmentMismatch checks in both directions.
        let missing_charter = Proposal {
            power: Power::AmendCharter,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &missing_charter, passing_tally, ready_now),
            Err(ConstitutionError::AmendmentMismatch)
        );
        let stray_charter = Proposal {
            power: Power::ContentRules,
            opened_at_ms,
            amended: Some(Charter::default()),
        };
        prop_assert_eq!(
            ratify(&charter, &stray_charter, passing_tally, ready_now),
            Err(ConstitutionError::AmendmentMismatch)
        );

        // WorldAdmin power passing vote awaits admin acceptance.
        let admin_prop = Proposal {
            power: Power::SetCeiling,
            opened_at_ms,
            amended: None,
        };
        prop_assert_eq!(
            ratify(&charter, &admin_prop, passing_tally, ready_now),
            Ok(Outcome::AwaitsAdmin)
        );
    }

    #[test]
    fn mcp_v1_tool_surface_excludes_forbidden_and_pin_terminates_irreversibly(
        tool_idx in 0usize..7,
        field_choice in 0u8..3,
        suffix in "[a-z0-9]{1,8}",
    ) {
        let defs = v1_tool_definitions();
        prop_assert_eq!(defs.len(), 7);
        for forbidden in FORBIDDEN_TOOL_NAMES {
            prop_assert!(!defs.iter().any(|d| d.name == forbidden));
        }

        let mut session = BridgeSession::start(&defs)
            .map_err(|err| TestCaseError::fail(format!("start session failed: {err:?}")))?;
        prop_assert!(!session.is_terminated());
        prop_assert_eq!(session.verify_definitions(&defs), Ok(()));

        let mut mutated = defs.clone();
        match field_choice {
            0 => mutated[tool_idx].name.push_str(&suffix),
            1 => mutated[tool_idx].command.push_str(&suffix),
            _ => mutated[tool_idx].ceiling.push_str(&suffix),
        }

        let err = session.verify_definitions(&mutated);
        match err {
            Err(BridgeError::DefinitionChanged { expected, actual }) => {
                prop_assert_eq!(expected, session.pinned_definition_hash());
                prop_assert_ne!(expected, actual);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected DefinitionChanged, got {other:?}"
                )));
            }
        }
        prop_assert!(session.is_terminated());

        // Irreversible: even re-presenting original definitions remains refused, and tool_action returns Terminated.
        prop_assert!(session.verify_definitions(&defs).is_err());
        prop_assert_eq!(
            session.tool_action("world.join", &serde_json::json!({"capability": "cap"})),
            Err(BridgeError::Terminated)
        );
    }

    #[test]
    fn mcp_bridge_session_lifecycle_join_leave_and_forbidden_tools(
        capability in "[a-zA-Z0-9_-]{1,32}",
        after in prop::option::of(any::<u64>()),
        mod_hash in prop::option::of("[a-f0-9]{8,16}"),
        forbidden_idx in 0usize..FORBIDDEN_TOOL_NAMES.len(),
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;

        // Forbidden tools are always unknown.
        let forbidden = FORBIDDEN_TOOL_NAMES[forbidden_idx];
        prop_assert_eq!(
            session.tool_action(forbidden, &serde_json::json!({})),
            Err(BridgeError::UnknownTool {
                name: forbidden.to_owned(),
            })
        );

        // Pre-join calls fail with NotJoined.
        prop_assert_eq!(
            session.tool_action("screen.read", &serde_json::json!({})),
            Err(BridgeError::NotJoined {
                tool: "screen.read",
            })
        );

        let mut join_args = serde_json::json!({ "capability": capability });
        if let Some(a) = after
            && let Some(obj) = join_args.as_object_mut()
        {
            obj.insert("after".to_owned(), serde_json::json!(a));
        }
        if let Some(ref h) = mod_hash
            && let Some(obj) = join_args.as_object_mut()
        {
            obj.insert("expected_module_hash".to_owned(), serde_json::json!(h));
        }

        let action = session
            .tool_action("world.join", &join_args)
            .map_err(|err| TestCaseError::fail(format!("join failed: {err:?}")))?;
        prop_assert!(session.is_joined());
        match action {
            ToolAction::SendFrame(frame) => {
                prop_assert_eq!(frame.get("type").and_then(serde_json::Value::as_str), Some("join"));
                prop_assert_eq!(
                    frame.get("capability").and_then(serde_json::Value::as_str),
                    Some(capability.as_str())
                );
                prop_assert_eq!(
                    frame.get("agent_profile").and_then(serde_json::Value::as_bool),
                    Some(true)
                );
                prop_assert_eq!(
                    frame
                        .get("expected_module_hash")
                        .and_then(serde_json::Value::as_str),
                    mod_hash.as_deref()
                );
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected SendFrame on join, got {other:?}"
                )));
            }
        }

        // Duplicate join is refused.
        prop_assert_eq!(
            session.tool_action("world.join", &join_args),
            Err(BridgeError::AlreadyJoined)
        );

        // Leave closes session and resets joined/subscribed.
        let leave = session
            .tool_action("world.leave", &serde_json::json!({}))
            .map_err(|err| TestCaseError::fail(format!("leave failed: {err:?}")))?;
        prop_assert_eq!(leave, ToolAction::Close);
        prop_assert!(!session.is_joined());
        prop_assert!(!session.is_subscribed());
    }

    #[test]
    fn mcp_bridge_frame_translation_hex_encoding_and_argument_validation(
        program in "[a-z_]{1,12}",
        object in "[a-z0-9_]{1,12}",
        payload in ".*",
        revision in prop::option::of(any::<u64>()),
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;
        session
            .tool_action("world.join", &serde_json::json!({"capability": "cap-1"}))
            .map_err(|err| TestCaseError::fail(format!("join failed: {err:?}")))?;

        let mut invoke_args = serde_json::json!({
            "program": program,
            "object": object,
            "arguments": payload,
        });
        if let Some(rev) = revision
            && let Some(obj) = invoke_args.as_object_mut()
        {
            obj.insert("screen_revision".to_owned(), serde_json::json!(rev));
        }

        let action = session
            .tool_action("program.invoke", &invoke_args)
            .map_err(|err| TestCaseError::fail(format!("invoke failed: {err:?}")))?;
        match action {
            ToolAction::SendFrame(frame) => {
                prop_assert_eq!(frame.get("type").and_then(serde_json::Value::as_str), Some("input"));
                let hex = frame
                    .get("data_hex")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(|| TestCaseError::fail("missing data_hex"))?;
                prop_assert_eq!(hex.len(), payload.len() * 2);
                let decoded = decode_lowercase_hex(hex)
                    .ok_or_else(|| TestCaseError::fail("data_hex not valid lowercase hex"))?;
                prop_assert_eq!(decoded.as_slice(), payload.as_bytes());
                prop_assert_eq!(
                    frame.get("screen_revision").and_then(serde_json::Value::as_u64),
                    revision
                );
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected SendFrame, got {other:?}"
                )));
            }
        }

        // Empty program or empty subscribe args are rejected.
        prop_assert!(matches!(
            session.tool_action(
                "program.invoke",
                &serde_json::json!({"program": "", "object": "o", "arguments": "x"})
            ),
            Err(BridgeError::InvalidArguments {
                tool: "program.invoke",
                ..
            })
        ), "expected Err(BridgeError::InvalidArguments)");
        prop_assert!(matches!(
            session.tool_action("screen.subscribe", &serde_json::json!({})),
            Err(BridgeError::InvalidArguments {
                tool: "screen.subscribe",
                ..
            })
        ), "expected Err(BridgeError::InvalidArguments)");
    }

    #[test]
    fn mcp_bridge_observe_frame_and_screen_read_drains_pending_changes(
        screen in "[a-zA-Z0-9 ]{1,32}",
        chat_msg in "[a-zA-Z0-9 ]{1,32}",
        entity_id in "[a-z0-9]{1,12}",
        rev in 1u64..10_000,
    ) {
        let defs = v1_tool_definitions();
        let mut session = BridgeSession::start(&defs)
            .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;
        session
            .tool_action("world.join", &serde_json::json!({"capability": "cap-1"}))
            .map_err(|err| TestCaseError::fail(format!("join failed: {err:?}")))?;

        session.observe_frame(&serde_json::json!({
            "type": "screen_subscription",
            "view_revision": rev,
        }));
        prop_assert!(session.is_subscribed());
        prop_assert_eq!(session.view_revision(), rev);

        session.observe_frame(&serde_json::json!({
            "type": "view",
            "data": screen,
            "view_revision": rev,
        }));
        prop_assert_eq!(session.screen_text(), Some(screen.as_str()));

        // Patch view must not overwrite full screen text.
        session.observe_frame(&serde_json::json!({
            "type": "view",
            "data": "",
            "patch": "delta",
            "view_revision": rev + 1,
        }));
        prop_assert_eq!(session.screen_text(), Some(screen.as_str()));
        prop_assert_eq!(session.view_revision(), rev + 1);

        session.observe_frame(&serde_json::json!({
            "type": "semantic_diff",
            "changes": [
                { "kind": "chat_posted", "text": chat_msg },
                { "kind": "object_changed", "entity_ref": entity_id, "state": "open" }
            ]
        }));
        prop_assert_eq!(session.pending_changes().len(), 2);

        let inspected = session
            .tool_action("object.inspect", &serde_json::json!({"entity_ref": entity_id}))
            .map_err(|err| TestCaseError::fail(format!("inspect failed: {err:?}")))?;
        match inspected {
            ToolAction::Local(text) => prop_assert!(text.contains("object_changed")),
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Local inspect result, got {other:?}"
                )));
            }
        }

        let rendered = session.screen_read();
        prop_assert!(rendered.contains(&screen));
        prop_assert!(rendered.contains(&chat_msg));
        prop_assert!(session.pending_changes().is_empty());
    }

    #[test]
    fn xmod_constitution_ratification_gating_mcp_bridge_invoke(
        power in arb_power(),
        opened_at_ms in 0u64..100_000,
        ratify_offset_ms in 0u64..500_000,
        exec_offset_ms in 0u64..500_000,
        approve in 0u64..=100,
    ) {
        let mut charter = Charter::default();
        charter.notice_ms = 10_000;
        charter.amendment_delay_ms = 20_000;

        let amended = if power == Power::AmendCharter {
            Some(charter.clone())
        } else {
            None
        };
        let proposal = Proposal {
            power,
            opened_at_ms,
            amended,
        };
        let tally = Tally {
            eligible: 100,
            approve,
            reject: 100 - approve,
        };
        let ratify_now = opened_at_ms.saturating_add(ratify_offset_ms);
        let exec_now = ratify_now.saturating_add(exec_offset_ms);

        let outcome = ratify(&charter, &proposal, tally, ratify_now)
            .map_err(|err| TestCaseError::fail(format!("ratify failed: {err}")))?;

        let gate_allows = match outcome {
            Outcome::Effective { effective_at_ms } => exec_now >= effective_at_ms,
            Outcome::AwaitsAdmin
            | Outcome::NoticePending { .. }
            | Outcome::NotPassed
            | Outcome::HostOnly
            | Outcome::Forbidden => false,
        };

        // Invariant, HostOperator, and WorldAdmin powers never pass autonomous community gate.
        if power.authority() != Authority::Community {
            prop_assert!(!gate_allows);
        }

        // Amendment proposals never pass before amendment_delay_ms has elapsed.
        if power == Power::AmendCharter && exec_offset_ms < charter.amendment_delay_ms {
            prop_assert!(!gate_allows);
        }

        if gate_allows {
            let defs = v1_tool_definitions();
            let mut session = BridgeSession::start(&defs)
                .map_err(|err| TestCaseError::fail(format!("start failed: {err:?}")))?;
            session
                .tool_action("world.join", &serde_json::json!({"capability": "gov-cap"}))
                .map_err(|err| TestCaseError::fail(format!("join failed: {err:?}")))?;
            let action = session
                .tool_action(
                    "program.invoke",
                    &serde_json::json!({
                        "program": "governance",
                        "object": "charter",
                        "arguments": "apply",
                    }),
                )
                .map_err(|err| TestCaseError::fail(format!("invoke failed: {err:?}")))?;
            prop_assert!(matches!(action, ToolAction::SendFrame(_)), "expected ToolAction::SendFrame");
        }
    }
}
