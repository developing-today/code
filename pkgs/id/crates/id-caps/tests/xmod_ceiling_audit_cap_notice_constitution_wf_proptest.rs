//! Cross-module property-based tests for `ceiling_audit`, `cap_notice`,
//! and `constitution_workflow` invariants in `id-caps`.

use std::collections::BTreeSet;

use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, honesty_line_for_policy, uncomputable_notice,
};
use id_caps::ceiling_audit::{
    audit_default_registry, audit_default_registry_with_purity_ceiling, audit_registry,
};
use id_caps::constitution::{Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueState,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}".prop_map(String::from)
}

proptest! {
    #[test]
    fn ceiling_audit_default_registry_parity_and_purity_ceiling(
        _unused in 0u8..4,
    ) {
        let a = audit_default_registry();
        let b = audit_registry(&PROVIDER_REGISTRY);
        prop_assert_eq!(&a.entries, &b.entries);
        prop_assert_eq!(&a.findings, &b.findings);
        prop_assert_eq!(
            a.in_default_ceiling().count(),
            PROVIDER_REGISTRY.default_ceiling_names().len()
        );

        let strict = audit_default_registry_with_purity_ceiling(PurityLevel::L1Pure);
        prop_assert_eq!(strict.entries.len(), a.entries.len());
    }

    #[test]
    fn cap_notice_honesty_line_and_uncomputable_fail_closed(
        world_name in ident_strategy(),
        other_policy in "[a-z_]{3,16}",
    ) {
        prop_assert_eq!(
            honesty_line_for_policy("grant-on-use"),
            Some(GRANT_ON_USE_HONESTY_LINE)
        );
        if other_policy != "grant-on-use" {
            prop_assert_eq!(honesty_line_for_policy(&other_policy), None);
        }

        let notice = uncomputable_notice(&world_name, "grant-on-use");
        prop_assert_eq!(notice.world_name.as_str(), world_name.as_str());
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.fetch_source_lines().is_empty());
        let deniable: BTreeSet<&str> = notice.deniable_classes();
        prop_assert!(!deniable.is_empty());
    }

    #[test]
    fn constitution_workflow_appeal_window_escalation_and_queue_invariants(
        decided_at in 1_000u64..=10_000_000,
        offset_frac in 0u64..=100,
        reverse_at_first in any::<bool>(),
        submission_id in 1u64..=10_000,
    ) {
        let charter = Charter::default();
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: decided_at,
        };

        // Non-community power (WorldAdmin) cannot be appealed.
        let admin_decision = AppealedDecision {
            power: Power::InstallProgram,
            decided_at_ms: decided_at,
        };
        prop_assert_eq!(
            Appeal::file(&charter, admin_decision, decided_at),
            Err(AppealError::AdminDecision)
        );

        // Before decision or after window fails closed.
        prop_assert_eq!(
            Appeal::file(&charter, decision, decided_at - 1),
            Err(AppealError::OutsideWindow)
        );
        let past_deadline = decided_at.saturating_add(charter.appeal_window_ms).saturating_add(1);
        prop_assert_eq!(
            Appeal::file(&charter, decision, past_deadline),
            Err(AppealError::OutsideWindow)
        );

        // Within window opens at level 1 and terminates cleanly.
        let within = decided_at.saturating_add((charter.appeal_window_ms / 100) * offset_frac);
        let filed = Appeal::file(&charter, decision, within);
        prop_assert!(filed.is_ok());
        if let Ok(mut appeal) = filed {
            prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
            if reverse_at_first {
                prop_assert_eq!(appeal.decide(&charter, true), Ok(AppealStatus::Reversed));
                prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
            } else {
                for _ in 0..charter.appeal_levels {
                    let _ = appeal.decide(&charter, false);
                }
                prop_assert_eq!(appeal.status(), AppealStatus::Upheld);
                prop_assert_eq!(appeal.decide(&charter, true), Err(AppealError::AlreadyClosed));
            }
        }

        // Default charter has no pre-approval queue, so submit publishes immediately.
        let mut queue = PreApprovalQueue::new();
        // Current contract: an immediate publish is reported as
        // PublishedDirectly (distinct from a queued-then-published state).
        prop_assert_eq!(queue.submit(&charter, submission_id), Ok(QueueState::PublishedDirectly));
        prop_assert!(queue.is_published(submission_id));
    }
}
