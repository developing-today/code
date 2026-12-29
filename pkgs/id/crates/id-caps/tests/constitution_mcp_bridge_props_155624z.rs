//! Property-based tests for `constitution` and `mcp_bridge` invariants.
//!
//! Covers authority partitioning, charter validation bounds, threshold
//! monotonicity, `ratify` precedence rules, and MCP bridge v1 surface
//! pinning, forbidden-tool exclusion, and sticky session termination.

use id_caps::constitution::{
    Authority, Charter, ConstitutionError, MAX_APPEAL_LEVELS, MAX_PERIOD_MS,
    MAX_PRE_APPROVAL_REVIEWERS, Outcome, Power, Proposal, Tally, Threshold, ratify,
};
use id_caps::mcp_bridge::{
    BridgeError, BridgeSession, FORBIDDEN_TOOL_NAMES, ToolAction, v1_tool_definitions,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_valid_threshold() -> impl Strategy<Value = Threshold> {
    (1u8..=100u8, 51u8..=100u8).prop_map(|(quorum_percent, approve_percent)| Threshold {
        quorum_percent,
        approve_percent,
    })
}

fn arb_power() -> impl Strategy<Value = Power> {
    prop::sample::select(Power::ALL.to_vec())
}

proptest! {
    #[test]
    fn constitution_threshold_monotonicity_and_bounds(
        threshold in arb_valid_threshold(),
        eligible in 1u64..=10_000u64,
        approve in 0u64..=10_000u64,
        reject in 0u64..=10_000u64,
    ) {
        // Zero eligible voters never passes.
        prop_assert!(!threshold.met_by(Tally { eligible: 0, approve: 0, reject: 0 }));

        let approve_clamped = approve % (eligible + 1);
        let max_reject = eligible - approve_clamped;
        let reject_clamped = reject % (max_reject + 1);
        let base = Tally {
            eligible,
            approve: approve_clamped,
            reject: reject_clamped,
        };

        // Turning a reject into an approve (or adding an approve within eligible) cannot flip pass -> fail.
        if threshold.met_by(base) && approve_clamped < eligible {
            let stronger = if reject_clamped > 0 {
                Tally {
                    eligible,
                    approve: approve_clamped + 1,
                    reject: reject_clamped - 1,
                }
            } else {
                Tally {
                    eligible,
                    approve: approve_clamped + 1,
                    reject: 0,
                }
            };
            prop_assert!(threshold.met_by(stronger));
        }

        // Cast votes exceeding eligible always fail closed.
        let over_cast = Tally {
            eligible,
            approve: eligible,
            reject: 1,
        };
        prop_assert!(!threshold.met_by(over_cast));
    }

    #[test]
    fn constitution_charter_validation_rejects_out_of_range_fields(
        bad_period in (MAX_PERIOD_MS + 1)..=u64::MAX,
        bad_appeals in (MAX_APPEAL_LEVELS + 1)..=u8::MAX,
        bad_reviewers in (MAX_PRE_APPROVAL_REVIEWERS + 1)..=u8::MAX,
        bad_approve in 0u8..=50u8,
    ) {
        let default_charter = Charter::default();
        prop_assert!(default_charter.validate().is_ok());

        let mut c_period = default_charter.clone();
        c_period.notice_ms = bad_period;
        prop_assert_eq!(
            c_period.validate(),
            Err(ConstitutionError::PeriodTooLong { field: "notice_ms" })
        );

        let mut c_appeals = default_charter.clone();
        c_appeals.appeal_levels = bad_appeals;
        prop_assert_eq!(c_appeals.validate(), Err(ConstitutionError::BadAppealLevels));

        let mut c_reviewers = default_charter.clone();
        c_reviewers.pre_approval_reviewers = bad_reviewers;
        prop_assert_eq!(c_reviewers.validate(), Err(ConstitutionError::BadReviewerCount));

        let mut c_thresh = default_charter.clone();
        c_thresh.ordinary.approve_percent = bad_approve;
        prop_assert_eq!(
            c_thresh.validate(),
            Err(ConstitutionError::BadThreshold { field: "ordinary" })
        );

        let mut c_weak = default_charter;
        c_weak.ordinary = Threshold { quorum_percent: 60, approve_percent: 70 };
        c_weak.amendment = Threshold { quorum_percent: 50, approve_percent: 70 };
        prop_assert_eq!(c_weak.validate(), Err(ConstitutionError::WeakAmendment));
    }

    #[test]
    fn constitution_ratify_preserves_authority_and_delay_invariants(
        power in arb_power(),
        opened_at_ms in 0u64..=10_000_000_000u64,
        delta_ms in 0u64..=1_000_000_000u64,
    ) {
        let charter = Charter::default();
        let mut next_charter = Charter::default();
        next_charter.amendment_delay_ms = 0;

        let proposal = Proposal {
            power,
            opened_at_ms,
            amended: if power == Power::AmendCharter {
                Some(next_charter)
            } else {
                None
            },
        };
        let unanimous = Tally {
            eligible: 100,
            approve: 100,
            reject: 0,
        };
        let now_ms = opened_at_ms.saturating_add(delta_ms);

        let outcome = match ratify(&charter, &proposal, unanimous, now_ms) {
            Ok(outcome) => outcome,
            Err(err) => return Err(TestCaseError::fail(format!("unexpected ratify error: {err}"))),
        };

        match power.authority() {
            Authority::Invariant => prop_assert_eq!(outcome, Outcome::Forbidden),
            Authority::HostOperator => prop_assert_eq!(outcome, Outcome::HostOnly),
            Authority::WorldAdmin => {
                if delta_ms < charter.notice_ms {
                    prop_assert_eq!(
                        outcome,
                        Outcome::NoticePending {
                            until_ms: opened_at_ms.saturating_add(charter.notice_ms),
                        }
                    );
                } else {
                    prop_assert_eq!(outcome, Outcome::AwaitsAdmin);
                }
            }
            Authority::Community => {
                if delta_ms < charter.notice_ms {
                    prop_assert_eq!(
                        outcome,
                        Outcome::NoticePending {
                            until_ms: opened_at_ms.saturating_add(charter.notice_ms),
                        }
                    );
                } else if power == Power::AmendCharter {
                    // Must use current charter's amendment_delay_ms, not next_charter's 0.
                    prop_assert_eq!(
                        outcome,
                        Outcome::Effective {
                            effective_at_ms: now_ms.saturating_add(charter.amendment_delay_ms),
                        }
                    );
                } else {
                    prop_assert_eq!(outcome, Outcome::Effective { effective_at_ms: now_ms });
                }
            }
        }
    }

    #[test]
    fn mcp_bridge_mutation_triggers_sticky_termination_and_unknown_tools_fail_closed(
        idx in 0usize..7usize,
        suffix in "[a-z0-9]{1,8}",
        unknown_tool in "[a-z]{3,8}\\.[a-z]{3,8}",
    ) {
        let defs = v1_tool_definitions();
        prop_assert_eq!(defs.len(), 7);

        let mut session = match BridgeSession::start(&defs) {
            Ok(session) => session,
            Err(err) => return Err(TestCaseError::fail(format!("start failed: {err:?}"))),
        };
        prop_assert!(!session.is_terminated());
        prop_assert!(session.verify_definitions(&defs).is_ok());

        // Unknown tool names not in v1 surface fail closed with UnknownTool.
        let is_v1 = defs.iter().any(|d| d.name == unknown_tool);
        if !is_v1 {
            prop_assert_eq!(
                session.tool_action(&unknown_tool, &json!({})),
                Err(BridgeError::UnknownTool { name: unknown_tool })
            );
        }

        // Mutating any single tool definition terminates the session permanently.
        let mut mutated = defs.clone();
        mutated[idx].ceiling.push_str(&suffix);
        let verify_err = session.verify_definitions(&mutated);
        prop_assert!(matches!(verify_err, Err(BridgeError::DefinitionChanged { .. })));
        prop_assert!(session.is_terminated());

        // Presenting the original definitions afterwards cannot revive the session.
        prop_assert!(matches!(
            session.verify_definitions(&defs),
            Err(BridgeError::DefinitionChanged { .. })
        ));
        prop_assert_eq!(
            session.tool_action("world.join", &json!({})),
            Err(BridgeError::Terminated)
        );
    }
}

#[test]
fn constitution_power_counts_and_mcp_bridge_forbidden_tools_and_lifecycle() {
    let mut admin = 0usize;
    let mut host = 0usize;
    let mut community = 0usize;
    let mut invariant = 0usize;
    for power in Power::ALL {
        match power.authority() {
            Authority::WorldAdmin => admin += 1,
            Authority::HostOperator => host += 1,
            Authority::Community => community += 1,
            Authority::Invariant => invariant += 1,
        }
    }
    assert_eq!((admin, host, community, invariant), (5, 3, 7, 3));

    let defs = v1_tool_definitions();
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert!(!defs.iter().any(|d| d.name == forbidden));
    }

    let Ok(mut session) = BridgeSession::start(&defs) else {
        assert!(false, "BridgeSession::start should succeed on v1_tool_definitions");
        return;
    };
    for forbidden in FORBIDDEN_TOOL_NAMES {
        assert_eq!(
            session.tool_action(forbidden, &json!({})),
            Err(BridgeError::UnknownTool {
                name: forbidden.to_owned(),
            })
        );
    }
    assert_eq!(
        session.tool_action("screen.read", &json!({})),
        Err(BridgeError::NotJoined {
            tool: "screen.read",
        })
    );
    let join_res = session.tool_action(
        "world.join",
        &json!({ "world_id": "w1", "join_cap": "cap-token" }),
    );
    assert!(matches!(join_res, Ok(ToolAction::SendFrame(_))));
    assert!(session.is_joined());
    assert_eq!(
        session.tool_action(
            "world.join",
            &json!({ "world_id": "w1", "join_cap": "cap-token" }),
        ),
        Err(BridgeError::AlreadyJoined)
    );
    session.observe_frame(&json!({ "type": "view", "revision": 4, "data": "hello" }));
    assert_eq!(session.view_revision(), 4);
    assert_eq!(session.screen_text(), Some("hello"));
    assert_eq!(
        session.tool_action("world.leave", &json!({})),
        Ok(ToolAction::Close)
    );
    assert!(!session.is_joined());
    assert!(!session.is_subscribed());
}
