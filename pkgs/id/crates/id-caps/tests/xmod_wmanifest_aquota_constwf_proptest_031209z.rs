//! Cross-module property-based tests for `world_manifest`, `agent_quota_ledger`,
//! and `constitution_workflow` (`20261225-031209z`, Refs #4403, Refs #25105).
//!
//! Run telemetry:
//! - Active model: Gemini (the runtime exposes only the generic name `Gemini`)
//! - Timestamp (UTC): `2026-12-25T03:12:09Z`
//! - Timestamp (`America/Chicago`): `2026-12-24T21:12:09-06:00`
//! - Randomization seed: `Gemini|2026-12-25T03:12:09Z|2026-12-24T21:12:09-06:00`

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::constitution::{
    Charter, MAX_APPEAL_LEVELS, MAX_PRE_APPROVAL_REVIEWERS, Power, Threshold,
};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::world_manifest::{
    WorldState, apply, check_schedule_horizon, diff, fold_reported_ceiling, parse, plan, round_trip,
};
use proptest::prelude::*;

fn valid_charter(
    appeal_levels: u8,
    appeal_window_ms: u64,
    pre_approval: bool,
    reviewers: u8,
) -> Charter {
    Charter {
        ordinary: Threshold {
            quorum_percent: 20,
            approve_percent: 51,
        },
        amendment: Threshold {
            quorum_percent: 40,
            approve_percent: 67,
        },
        notice_ms: 1_000,
        amendment_delay_ms: 1_000,
        appeal_levels,
        appeal_window_ms,
        moderator_term_ms: 0,
        recall: Threshold {
            quorum_percent: 25,
            approve_percent: 60,
        },
        pre_approval,
        pre_approval_reviewers: reviewers,
    }
}

fn make_quota_class(frames: u64, tool_calls: u64, invocations: u64, every_secs: u64) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames,
            tool_calls,
            program_invocations: invocations,
        },
        replenishment: Some(Replenishment {
            every_secs,
            amount: Quota {
                frames: frames.max(1),
                tool_calls: tool_calls.max(1),
                program_invocations: invocations.max(1),
            },
        }),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_world_manifest_round_trip_plan_apply_idempotence(
        seed in 1_u64..100_000_u64,
        include_time in any::<bool>(),
        include_rand in any::<bool>(),
        schedule_at in 2_000_u64..100_000_u64,
    ) {
        let mut grants = Vec::new();
        if include_time {
            grants.push("time.now".to_owned());
        }
        if include_rand {
            grants.push("rand.bytes".to_owned());
        }

        let grants_toml = grants
            .iter()
            .map(|g| format!("\"{g}\""))
            .collect::<Vec<_>>()
            .join(", ");
        // Current contract (world_manifest.rs `plan`): the seed is part of
        // install identity — it is only carried by an `InstallModule` step.
        // A seed-only manifest with no module installed or desired plans
        // no install, so the seed would never land in `WorldState`. The
        // manifest therefore names a module hash, exactly like
        // production's own seed tests (`module_hash = "abc"` + `seed`).
        let raw = format!(
            "module_hash = \"abc123\"\nseed = {seed}\ngrants = [{grants_toml}]\n\n[schedules]\ntick = {schedule_at}\n"
        );

        let Ok(manifest) = parse(&raw) else {
            prop_assert!(false, "valid manifest TOML must parse");
            return Ok(());
        };
        prop_assert!(manifest.validate().is_ok());

        let Ok(rt) = round_trip(&manifest) else {
            prop_assert!(false, "valid manifest must round-trip");
            return Ok(());
        };
        prop_assert_eq!(rt.seed, Some(seed));
        prop_assert_eq!(rt.grants, Some(grants.clone()));

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());
        prop_assert!(check_schedule_horizon(&steps, 1_000).is_ok());
        prop_assert!(!diff(&manifest, &state).is_empty());

        let Ok(applied) = apply(&steps, &mut state) else {
            prop_assert!(false, "planned steps must apply cleanly");
            return Ok(());
        };
        prop_assert_eq!(applied, steps.len());
        prop_assert_eq!(state.seed, Some(seed));
        prop_assert_eq!(state.grants.clone(), grants.clone());
        prop_assert_eq!(state.schedules.get("tick").copied(), Some(schedule_at));

        // Second plan against converged state is empty (idempotence).
        let second_steps = plan(&manifest, &state);
        prop_assert!(second_steps.is_empty());

        // Reported ceiling folding preserves elements verbatim.
        prop_assert_eq!(fold_reported_ceiling(grants.clone()), Some(grants));
    }

    #[test]
    fn prop_agent_quota_ledger_store_checkout_generation_and_replenishment(
        agent_byte in 1_u8..=250_u8,
        budget_frames in 5_u64..100_u64,
        budget_tools in 5_u64..100_u64,
        charge_frames in 1_u64..5_u64,
        charge_tools in 1_u64..5_u64,
        every_secs in 10_u64..300_u64,
        t0 in 1_000_u64..100_000_u64,
    ) {
        let key = [agent_byte; 32];
        let class = make_quota_class(budget_frames, budget_tools, 4, every_secs);
        let mut store = QuotaLedgerStore::new();

        let Ok(mut handle_v1) = store.open(key, "world-a", "scout", class.clone(), t0) else {
            prop_assert!(false, "first checkout must succeed");
            return Ok(());
        };
        prop_assert!(store.is_checked_out(&key, "world-a"));
        prop_assert!(store.open(key, "world-a", "scout", class.clone(), t0).is_err());

        let step = Quota {
            frames: charge_frames,
            tool_calls: charge_tools,
            program_invocations: 1,
        };
        prop_assert!(handle_v1.can_admit(t0, step));
        prop_assert!(handle_v1.charge(t0, step).is_ok());
        prop_assert_eq!(handle_v1.spend_at(t0), step);

        // Release checkout and reopen as generation 2; stale generation 1 close must be ignored.
        prop_assert!(store.release(&key, "world-a").is_some());
        let Ok(handle_v2) = store.open(key, "world-a", "scout", class.clone(), t0 + 1) else {
            prop_assert!(false, "reopen after release must succeed");
            return Ok(());
        };
        prop_assert!(!store.close(handle_v1));
        prop_assert!(store.is_checked_out(&key, "world-a"));
        prop_assert!(store.close(handle_v2));
        prop_assert!(!store.is_checked_out(&key, "world-a"));

        // Freestanding ledger replenishes after `every_secs`.
        let mut freestanding = AgentQuotaLedger::open(key, "world-b", "builder", class, t0);
        let full_frames = Quota {
            frames: budget_frames,
            tool_calls: 0,
            program_invocations: 0,
        };
        prop_assert!(freestanding.charge(t0, full_frames).is_ok());
        let extra = Quota {
            frames: 1,
            tool_calls: 0,
            program_invocations: 0,
        };
        prop_assert!(freestanding.charge(t0 + 1, extra).is_err());
        prop_assert!(freestanding.can_admit(t0 + every_secs, extra));
    }

    #[test]
    fn prop_constitution_workflow_appeal_escalation_and_authority_bounds(
        levels in 1_u8..=MAX_APPEAL_LEVELS.min(5),
        window_ms in 100_u64..10_000_u64,
        decided_at in 1_000_u64..50_000_u64,
        offset in 0_u64..=10_000_u64,
        reverse_at_step in 0_u8..=6_u8,
    ) {
        let charter = valid_charter(levels, window_ms, true, 1);
        prop_assert!(charter.validate().is_ok());

        // Non-community powers are always refused with their specific error variant.
        let host_decision = AppealedDecision {
            power: Power::RunWorld,
            decided_at_ms: decided_at,
        };
        prop_assert_eq!(
            Appeal::file(&charter, host_decision, decided_at),
            Err(AppealError::HostDecision)
        );
        let admin_decision = AppealedDecision {
            power: Power::InstallProgram,
            decided_at_ms: decided_at,
        };
        prop_assert_eq!(
            Appeal::file(&charter, admin_decision, decided_at),
            Err(AppealError::AdminDecision)
        );
        let inv_decision = AppealedDecision {
            power: Power::RewriteLog,
            decided_at_ms: decided_at,
        };
        prop_assert_eq!(
            Appeal::file(&charter, inv_decision, decided_at),
            Err(AppealError::InvariantDecision)
        );

        let comm_decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: decided_at,
        };
        let filed_at = decided_at.saturating_add(offset);
        if offset > window_ms {
            prop_assert_eq!(
                Appeal::file(&charter, comm_decision, filed_at),
                Err(AppealError::OutsideWindow)
            );
            return Ok(());
        }

        let Ok(mut appeal) = Appeal::file(&charter, comm_decision, filed_at) else {
            prop_assert!(false, "in-window community appeal must file");
            return Ok(());
        };
        prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
        prop_assert_eq!(appeal.filed_at_ms(), filed_at);

        let mut closed = false;
        for step in 1..=levels {
            let reverse = step == reverse_at_step;
            let Ok(status) = appeal.decide(&charter, reverse) else {
                prop_assert!(false, "open appeal must accept decision");
                return Ok(());
            };
            if reverse {
                prop_assert_eq!(status, AppealStatus::Reversed);
                closed = true;
                break;
            } else if step == levels {
                prop_assert_eq!(status, AppealStatus::Upheld);
                closed = true;
            } else {
                prop_assert_eq!(status, AppealStatus::Open { level: step + 1 });
            }
        }
        prop_assert!(closed);
        prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
    }

    #[test]
    fn prop_pre_approval_queue_distinct_reviewer_threshold_and_rejection_terminal(
        reviewers in 1_u8..=MAX_PRE_APPROVAL_REVIEWERS.min(5),
        sub_id in 1_u64..10_000_u64,
        pre_approval in any::<bool>(),
    ) {
        let charter = valid_charter(1, 1_000, pre_approval, reviewers);
        prop_assert!(charter.validate().is_ok());

        let mut queue = PreApprovalQueue::new();
        let Ok(initial) = queue.submit(&charter, sub_id) else {
            prop_assert!(false, "first submit must succeed");
            return Ok(());
        };
        prop_assert_eq!(
            queue.submit(&charter, sub_id),
            Err(QueueError::DuplicateSubmission)
        );

        if !pre_approval {
            prop_assert_eq!(initial, QueueState::PublishedDirectly);
            prop_assert!(queue.is_published(sub_id));
            prop_assert_eq!(
                queue.approve(&charter, sub_id, "rev-0"),
                Err(QueueError::NotQueued)
            );
            return Ok(());
        }

        prop_assert_eq!(
            initial,
            QueueState::Queued {
                approvals: 0,
                required: reviewers,
            }
        );
        prop_assert!(!queue.is_published(sub_id));
        prop_assert_eq!(
            queue.approve(&charter, sub_id, ""),
            Err(QueueError::EmptyReviewer)
        );

        for i in 0..reviewers {
            let name = format!("reviewer-{i}");
            let Ok(st) = queue.approve(&charter, sub_id, &name) else {
                prop_assert!(false, "distinct reviewer approval must succeed");
                return Ok(());
            };
            if i + 1 < reviewers {
                prop_assert_eq!(
                    st,
                    QueueState::Queued {
                        approvals: i + 1,
                        required: reviewers,
                    }
                );
                // Repeat approval by same reviewer does not advance count.
                let Ok(repeat) = queue.approve(&charter, sub_id, &name) else {
                    prop_assert!(false, "repeat reviewer approval must remain queued");
                    return Ok(());
                };
                prop_assert_eq!(repeat, st);
            } else {
                prop_assert_eq!(st, QueueState::Published);
                prop_assert!(queue.is_published(sub_id));
            }
        }

        // Rejection on a second submission is terminal.
        let rej_id = sub_id.saturating_add(1);
        prop_assert!(queue.submit(&charter, rej_id).is_ok());
        prop_assert_eq!(queue.reject(rej_id, "mod-1"), Ok(QueueState::Rejected));
        prop_assert!(!queue.is_published(rej_id));
        prop_assert_eq!(
            queue.approve(&charter, rej_id, "mod-2"),
            Err(QueueError::NotQueued)
        );
    }
}
