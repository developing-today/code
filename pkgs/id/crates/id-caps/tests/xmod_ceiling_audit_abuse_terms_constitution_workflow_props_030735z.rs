//! Cross-module property-based tests for `ceiling_audit`, `abuse_terms`,
//! and `constitution_workflow` (Run 138 / 030735z).
//!
//! Covers:
//! - D7 registry ceiling-composition audit determinism, Track G purity-ceiling
//!   monotonicity, and fail-closed declared-purity checks.
//! - `RateTerms` and `AbuseTerms` validation bounds, division-by-zero-safe
//!   bucket limits, chat policy construction, and strict serde round-trips.
//! - `Appeal` authority-split enforcement, appeal-window boundary checks,
//!   multi-level escalation/reversal terminal states, and `PreApprovalQueue`
//!   distinct-reviewer quorum and terminal rejection invariants.
//! - Cross-module composition of registry audit, validated abuse terms,
//!   pre-approval queue publication, and community appeals.

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS, RateTerms,
};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry,
};
use id_caps::constitution::{Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::world_caps::{PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_community_power() -> impl Strategy<Value = Power> {
    prop_oneof![
        Just(Power::ContentRules),
        Just(Power::ModeratorSets),
        Just(Power::Appeals),
        Just(Power::PreApproval),
        Just(Power::ModerationLibraries),
        Just(Power::QuotaPolicy),
        Just(Power::AmendCharter),
    ]
}

fn arb_host_power() -> impl Strategy<Value = Power> {
    prop_oneof![
        Just(Power::ServerCeiling),
        Just(Power::ServingPolicy),
        Just(Power::RunWorld),
    ]
}

fn arb_admin_power() -> impl Strategy<Value = Power> {
    prop_oneof![
        Just(Power::InstallProgram),
        Just(Power::SetCeiling),
        Just(Power::MintOperators),
        Just(Power::RevokeParticipant),
        Just(Power::ResourceEnvelope),
    ]
}

fn arb_invariant_power() -> impl Strategy<Value = Power> {
    prop_oneof![
        Just(Power::Attribution),
        Just(Power::WidenDisclosed),
        Just(Power::RewriteLog),
    ]
}

proptest! {
    /// Suite 1: Ceiling audit determinism, default-ceiling findings, and purity monotonicity.
    #[test]
    fn ceiling_audit_registry_determinism_and_default_purity_props(
        low in arb_purity_level(),
        high in arb_purity_level(),
    ) {
        let base = audit_default_registry();
        let explicit = audit_registry(&PROVIDER_REGISTRY);
        prop_assert_eq!(&base, &explicit);
        prop_assert_eq!(base.entries.len(), PROVIDER_REGISTRY.entries().len());

        // Every entry in the default ceiling must have an IncludedAtEntry finding.
        let mut expected_join = PurityLevel::L1Pure;
        for entry in base.in_default_ceiling() {
            expected_join = expected_join.join(entry.min_purity_level);
            let has_included = base
                .findings_for(entry.name)
                .any(|f| matches!(f, CeilingAuditFinding::IncludedAtEntry { name } if *name == entry.name));
            prop_assert!(has_included);
        }
        prop_assert_eq!(base.effective_default_purity_level(), expected_join);

        // Monotonicity: raising max_default_purity never increases baseline-break findings,
        // and UnscopedImpureInDefaultCeiling count is invariant across all thresholds.
        let (lo, hi) = if low <= high { (low, high) } else { (high, low) };
        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        let breaks_lo = audit_lo
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        let breaks_hi = audit_hi
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }))
            .count();
        prop_assert!(breaks_hi <= breaks_lo);

        let unscoped_lo = audit_lo
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::UnscopedImpureInDefaultCeiling { .. }))
            .count();
        let unscoped_hi = audit_hi
            .purity_findings()
            .filter(|f| matches!(f, CeilingAuditFinding::UnscopedImpureInDefaultCeiling { .. }))
            .count();
        prop_assert_eq!(unscoped_lo, unscoped_hi);
    }

    /// Suite 2: Declared-purity audit fails closed on unknown/wildcard names and certified overflows.
    #[test]
    fn ceiling_audit_declared_purity_fail_closed_props(
        entry_idx in 0usize..PRODUCTION_CATALOG_ENTRIES.len(),
        declared in arb_purity_level(),
        unknown_idx in 0usize..3usize,
    ) {
        let entry = &PRODUCTION_CATALOG_ENTRIES[entry_idx];
        let derived = PROVIDER_REGISTRY.min_purity_level_for_name(entry.name);
        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(entry.name, declared)]);
        let should_flag = derived > declared || !derived.is_certified();
        prop_assert_eq!(!findings.is_empty(), should_flag);
        if let Some(finding) = findings.first() {
            prop_assert!(finding.is_purity_finding());
            prop_assert_eq!(finding.provider_name(), entry.name);
        }

        // Unknown / wildcard names always fail closed even when declared is UnscopedImpure.
        let unknowns: [&'static str; 3] = ["*", "<unknown>", "RegistryProbe"];
        let bad_name = unknowns[unknown_idx];
        let bad_findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(bad_name, declared)]);
        prop_assert_eq!(bad_findings.len(), 1);
        prop_assert_eq!(
            bad_findings[0],
            CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name: bad_name,
                declared,
                derived: PurityLevel::UnscopedImpure,
            }
        );
    }

    /// Suite 3: RateTerms / AbuseTerms validation bounds and bucket-limit invariants.
    #[test]
    fn abuse_terms_rate_validation_and_bucket_limits_props(
        burst in prop_oneof![
            Just(0u32),
            1u32..=MAX_BURST,
            (MAX_BURST + 1)..=(MAX_BURST + 1000),
        ],
        window_secs in prop_oneof![
            Just(0u32),
            1u32..=MAX_WINDOW_SECS,
            (MAX_WINDOW_SECS + 1)..=(MAX_WINDOW_SECS + 600),
        ],
    ) {
        let rate = RateTerms::new(burst, window_secs);
        let terms = AbuseTerms { chat: rate };
        let expected_ok = (1..=MAX_BURST).contains(&burst)
            && (1..=MAX_WINDOW_SECS).contains(&window_secs)
            && burst >= window_secs;

        prop_assert_eq!(rate.validate().is_ok(), expected_ok);
        prop_assert_eq!(terms.validate().is_ok(), expected_ok);

        // bucket_limits never panics even when window_secs == 0.
        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);
        if expected_ok {
            prop_assert!(limits.frames_per_sec >= 1);
            prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs));
        }

        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    /// Suite 4: AbuseTerms serde round-trip, default equivalence, and deny_unknown_fields.
    #[test]
    fn abuse_terms_serde_roundtrip_and_deny_unknown_props(
        window_secs in 1u32..=MAX_WINDOW_SECS,
        extra_burst in 0u32..=5000u32,
    ) {
        let burst = window_secs.saturating_add(extra_burst).min(MAX_BURST);
        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        prop_assert!(terms.validate().is_ok());

        let json = serde_json::to_string(&terms);
        prop_assert!(json.is_ok());
        if let Ok(json_str) = json {
            let decoded: Result<AbuseTerms, _> = serde_json::from_str(&json_str);
            prop_assert!(decoded.is_ok());
            if let Ok(rt) = decoded {
                prop_assert_eq!(rt, terms);
            }
        }

        // Empty JSON object deserializes to default world-chat terms (50 / 10s).
        let default_dec: Result<AbuseTerms, _> = serde_json::from_str("{}");
        prop_assert!(default_dec.is_ok());
        if let Ok(def) = default_dec {
            prop_assert_eq!(def, AbuseTerms::default());
            prop_assert_eq!(def.chat.burst, DEFAULT_CHAT_BURST);
            prop_assert_eq!(def.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
        }

        // Unknown fields are rejected.
        let bad_json = format!(
            "{{\"chat\":{{\"burst\":{burst},\"window_secs\":{window_secs}}},\"extra\":1}}"
        );
        prop_assert!(serde_json::from_str::<AbuseTerms>(&bad_json).is_err());
    }

    /// Suite 5: Appeal authority-split enforcement and appeal-window boundaries.
    #[test]
    fn constitution_workflow_appeal_authority_split_and_window_props(
        comm_power in arb_community_power(),
        host_power in arb_host_power(),
        admin_power in arb_admin_power(),
        inv_power in arb_invariant_power(),
        decided_at_ms in 10_000u64..1_000_000u64,
        offset_ratio in 0u64..1000u64,
    ) {
        let charter = Charter::default();
        let window = charter.appeal_window_ms;
        let within_ms = decided_at_ms.saturating_add(offset_ratio % (window + 1));

        // Non-community powers are always rejected with their exact error class.
        let host_err = Appeal::file(
            &charter,
            AppealedDecision { power: host_power, decided_at_ms },
            within_ms,
        );
        prop_assert_eq!(host_err, Err(AppealError::HostDecision));
        prop_assert_eq!(AppealError::HostDecision.class(), "host_decision");

        let admin_err = Appeal::file(
            &charter,
            AppealedDecision { power: admin_power, decided_at_ms },
            within_ms,
        );
        prop_assert_eq!(admin_err, Err(AppealError::AdminDecision));
        prop_assert_eq!(AppealError::AdminDecision.class(), "admin_decision");

        let inv_err = Appeal::file(
            &charter,
            AppealedDecision { power: inv_power, decided_at_ms },
            within_ms,
        );
        prop_assert_eq!(inv_err, Err(AppealError::InvariantDecision));
        prop_assert_eq!(AppealError::InvariantDecision.class(), "invariant_decision");

        // Community power before decision or past deadline is OutsideWindow.
        let comm_dec = AppealedDecision { power: comm_power, decided_at_ms };
        prop_assert_eq!(
            Appeal::file(&charter, comm_dec, decided_at_ms - 1),
            Err(AppealError::OutsideWindow)
        );
        prop_assert_eq!(
            Appeal::file(&charter, comm_dec, decided_at_ms.saturating_add(window).saturating_add(1)),
            Err(AppealError::OutsideWindow)
        );

        // Community power inside [decided_at_ms, decided_at_ms + window] opens at level 1.
        let filed = Appeal::file(&charter, comm_dec, within_ms);
        prop_assert!(filed.is_ok());
        if let Ok(appeal) = filed {
            prop_assert_eq!(appeal.decision(), comm_dec);
            prop_assert_eq!(appeal.filed_at_ms(), within_ms);
            prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
        }
    }

    /// Suite 6: Appeal multi-level escalation, reversal, and terminal closure invariants.
    #[test]
    fn constitution_workflow_appeal_escalation_and_terminal_props(
        appeal_levels in 1u8..=5u8,
        reverse_at_opt in prop::option::of(1u8..=5u8),
        decided_at_ms in 1_000u64..100_000u64,
    ) {
        let mut charter = Charter::default();
        charter.appeal_levels = appeal_levels;
        let dec = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms,
        };

        let filed = Appeal::file(&charter, dec, decided_at_ms);
        prop_assert!(filed.is_ok());
        if let Ok(mut appeal) = filed {
            let reverse_level = reverse_at_opt.map(|r| ((r - 1) % appeal_levels) + 1);
            for lvl in 1..=appeal_levels {
                let do_reverse = reverse_level == Some(lvl);
                let res = appeal.decide(&charter, do_reverse);
                if do_reverse {
                    prop_assert_eq!(res, Ok(AppealStatus::Reversed));
                    prop_assert_eq!(appeal.status(), AppealStatus::Reversed);
                    break;
                } else if lvl == appeal_levels {
                    prop_assert_eq!(res, Ok(AppealStatus::Upheld));
                    prop_assert_eq!(appeal.status(), AppealStatus::Upheld);
                } else {
                    prop_assert_eq!(res, Ok(AppealStatus::Open { level: lvl + 1 }));
                }
            }

            // Once terminal, any further decide() returns AlreadyClosed.
            prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
            prop_assert_eq!(appeal.decide(&charter, true), Err(AppealError::AlreadyClosed));
            prop_assert_eq!(AppealError::AlreadyClosed.class(), "already_closed");
        }
    }

    /// Suite 7: PreApprovalQueue bypass vs opt-in distinct-reviewer quorum and rejection.
    #[test]
    fn constitution_workflow_pre_approval_queue_distinct_reviewers_props(
        sub_id in 1u64..10_000u64,
        required in 1u8..=6u8,
        reject_instead in any::<bool>(),
    ) {
        // Pre-approval OFF: publishes directly and refuses approve/reject.
        let mut charter_off = Charter::default();
        charter_off.pre_approval = false;
        let mut q_off = PreApprovalQueue::new();
        prop_assert_eq!(q_off.submit(&charter_off, sub_id), Ok(QueueState::PublishedDirectly));
        prop_assert!(q_off.is_published(sub_id));
        prop_assert_eq!(q_off.submit(&charter_off, sub_id), Err(QueueError::DuplicateSubmission));
        prop_assert_eq!(
            q_off.approve(&charter_off, sub_id, "rev1"),
            Err(QueueError::NotQueued)
        );
        prop_assert_eq!(q_off.reject(sub_id, "rev1"), Err(QueueError::NotQueued));

        // Pre-approval ON: requires `required` distinct non-empty reviewers.
        let mut charter_on = Charter::default();
        charter_on.pre_approval = true;
        charter_on.pre_approval_reviewers = required;
        let mut q_on = PreApprovalQueue::new();

        prop_assert_eq!(
            q_on.approve(&charter_on, sub_id, "rev1"),
            Err(QueueError::UnknownSubmission)
        );
        prop_assert_eq!(
            q_on.submit(&charter_on, sub_id),
            Ok(QueueState::Queued { approvals: 0, required })
        );
        prop_assert!(!q_on.is_published(sub_id));
        prop_assert_eq!(
            q_on.approve(&charter_on, sub_id, ""),
            Err(QueueError::EmptyReviewer)
        );
        prop_assert_eq!(q_on.reject(sub_id, ""), Err(QueueError::EmptyReviewer));

        if reject_instead {
            prop_assert_eq!(q_on.reject(sub_id, "mod_a"), Ok(QueueState::Rejected));
            prop_assert!(!q_on.is_published(sub_id));
            prop_assert_eq!(
                q_on.approve(&charter_on, sub_id, "mod_b"),
                Err(QueueError::NotQueued)
            );
            prop_assert_eq!(q_on.reject(sub_id, "mod_b"), Err(QueueError::NotQueued));
        } else {
            for k in 1..=required {
                let reviewer = format!("reviewer_{k}");
                let state = q_on.approve(&charter_on, sub_id, &reviewer);
                if k < required {
                    prop_assert_eq!(state, Ok(QueueState::Queued { approvals: k, required }));
                    // Re-approving with the same reviewer is strictly idempotent.
                    let repeat = q_on.approve(&charter_on, sub_id, &reviewer);
                    prop_assert_eq!(repeat, Ok(QueueState::Queued { approvals: k, required }));
                    prop_assert!(!q_on.is_published(sub_id));
                } else {
                    prop_assert_eq!(state, Ok(QueueState::Published));
                    prop_assert!(q_on.is_published(sub_id));
                }
            }
            // Post-publish approve/reject return NotQueued.
            prop_assert_eq!(
                q_on.approve(&charter_on, sub_id, "extra_rev"),
                Err(QueueError::NotQueued)
            );
            prop_assert_eq!(q_on.reject(sub_id, "extra_rev"), Err(QueueError::NotQueued));
        }
    }

    /// Suite 8: Cross-module composition of registry audit, AbuseTerms, PreApprovalQueue, and Appeal.
    #[test]
    fn xmod_governance_audit_abuse_terms_workflow_composition_props(
        sub_id in 100u64..5_000u64,
        window_secs in 1u32..=120u32,
        multiplier in 1u32..=20u32,
        decided_at_ms in 10_000u64..500_000u64,
    ) {
        // 1. Validate world abuse terms and audit default provider ceiling.
        let burst = window_secs.saturating_mul(multiplier).min(MAX_BURST);
        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        prop_assert!(terms.validate().is_ok());

        let audit = audit_default_registry_with_purity_ceiling(PurityLevel::L4GraphContained);
        prop_assert!(!audit.entries.is_empty());

        // 2. Submit and approve the world governance proposal in a 2-reviewer PreApprovalQueue.
        let mut charter = Charter::default();
        charter.pre_approval = true;
        charter.pre_approval_reviewers = 2;
        charter.appeal_levels = 2;

        let mut queue = PreApprovalQueue::new();
        prop_assert!(queue.submit(&charter, sub_id).is_ok());
        prop_assert!(queue.approve(&charter, sub_id, "alice").is_ok());
        prop_assert_eq!(queue.approve(&charter, sub_id, "bob"), Ok(QueueState::Published));
        prop_assert!(queue.is_published(sub_id));

        // 3. File and resolve an appeal against a community ContentRules decision; verify JSON round-trip.
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms,
        };
        let filed = Appeal::file(&charter, decision, decided_at_ms);
        prop_assert!(filed.is_ok());
        if let Ok(mut appeal) = filed {
            prop_assert_eq!(appeal.decide(&charter, false), Ok(AppealStatus::Open { level: 2 }));
            prop_assert_eq!(appeal.decide(&charter, true), Ok(AppealStatus::Reversed));

            let appeal_json = serde_json::to_string(&appeal);
            prop_assert!(appeal_json.is_ok());
            if let Ok(s) = appeal_json {
                let rt: Result<Appeal, _> = serde_json::from_str(&s);
                prop_assert_eq!(rt.ok(), Some(appeal));
            }
        }

        let queue_json = serde_json::to_string(&queue);
        prop_assert!(queue_json.is_ok());
        if let Ok(s) = queue_json {
            let rt: Result<PreApprovalQueue, _> = serde_json::from_str(&s);
            prop_assert_eq!(rt.ok(), Some(queue));
        }
    }
}
