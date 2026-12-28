//! Cross-module property-based tests for `world_scopes` and `constitution_workflow`.
//!
//! Producer run: 2026-12-26T16:13:59Z (2026-12-26T10:13:59-06:00 America/Chicago)
//! Active model: Gemini (runtime exposes only the generic name `Gemini`)
//! Seed: Gemini|2026-12-26T16:13:59Z|2026-12-26T10:13:59-06:00
//! Refs #4403, Refs #25105

use id_caps::constitution::{Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_valid_world_scope_bits() -> impl Strategy<Value = u8> {
    0u8..=WorldScopes::all_recognized().bits()
}

proptest! {
    #[test]
    fn world_scopes_bits_names_roundtrip_and_attenuation(
        a_bits in arb_valid_world_scope_bits(),
        b_bits in arb_valid_world_scope_bits(),
    ) {
        let a_opt = WorldScopes::from_bits(a_bits);
        let b_opt = WorldScopes::from_bits(b_bits);
        prop_assert!(a_opt.is_some());
        prop_assert!(b_opt.is_some());

        // Top unrecognized bit (0b1000_0000) must fail closed.
        prop_assert_eq!(WorldScopes::from_bits(a_bits | 0b1000_0000), None);

        if let (Some(a), Some(b)) = (a_opt, b_opt) {
            prop_assert_eq!(a.bits(), a_bits);
            prop_assert_eq!(a.is_empty(), a_bits == 0);
            prop_assert_eq!(WorldScopes::from_names(a.names()), Some(a));

            // Set algebra laws
            prop_assert_eq!(a.union(b), b.union(a));
            prop_assert_eq!(a.intersect(b), b.intersect(a));
            prop_assert!(a.union(b).contains(a));
            prop_assert!(a.contains(a.intersect(b)));
            prop_assert!(a.difference(b).intersect(b).is_empty());

            // Attenuation requires DELEGATE, a requested set that keeps
            // JOIN, and a subset of implied() (world_scopes.rs attenuate).
            let att = a.attenuate(b);
            if a.contains(WorldScopes::DELEGATE)
                && b.contains(WorldScopes::JOIN)
                && a.implied().contains(b)
            {
                prop_assert_eq!(att, Some(b));
            } else {
                prop_assert_eq!(att, None);
            }
        }
    }

    #[test]
    fn appeal_window_and_escalation_levels_behave_deterministically(
        decided_at_ms in 100u64..1_000_000u64,
        offset_ms in 0u64..2_000_000u64,
        reverse_at_level in 1u8..=5u8,
    ) {
        let charter = Charter::default();
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms,
        };

        // Filing strictly before decision must fail OutsideWindow.
        prop_assert_eq!(
            Appeal::file(&charter, decision, decided_at_ms - 1),
            Err(AppealError::OutsideWindow)
        );

        let now_ms = decided_at_ms.saturating_add(offset_ms);
        let filed = Appeal::file(&charter, decision, now_ms);
        if offset_ms <= charter.appeal_window_ms {
            prop_assert!(filed.is_ok());
            if let Ok(mut appeal) = filed {
                prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
                prop_assert_eq!(appeal.filed_at_ms(), now_ms);
                prop_assert_eq!(appeal.decision(), decision);

                // Walk levels until terminal.
                let mut cur_level = 1u8;
                loop {
                    let should_reverse = cur_level == reverse_at_level;
                    let step = appeal.decide(&charter, should_reverse);
                    prop_assert!(step.is_ok());
                    if let Ok(st) = step {
                        if should_reverse {
                            prop_assert_eq!(st, AppealStatus::Reversed);
                            break;
                        } else if cur_level >= charter.appeal_levels {
                            prop_assert_eq!(st, AppealStatus::Upheld);
                            break;
                        } else {
                            cur_level += 1;
                            prop_assert_eq!(st, AppealStatus::Open { level: cur_level });
                        }
                    } else {
                        break;
                    }
                }
                // Once terminal, further decide() must fail AlreadyClosed.
                prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
            }
        } else {
            prop_assert_eq!(filed, Err(AppealError::OutsideWindow));
        }
    }

    #[test]
    fn pre_approval_queue_reject_prevents_publication(
        item_id in 1u64..100_000u64,
    ) {
        // The default charter opts out of pre-approval; the queue only
        // queues (and can therefore reject) under an opted-in charter.
        let charter = Charter {
            pre_approval: true,
            ..Charter::default()
        };
        let mut queue = PreApprovalQueue::new();
        prop_assert_eq!(queue.state(item_id), None);
        prop_assert!(!queue.is_published(item_id));

        let sub = queue.submit(&charter, item_id);
        prop_assert!(sub.is_ok());
        let rej = queue.reject(item_id, "reviewer-1");
        prop_assert!(rej.is_ok());
        prop_assert!(!queue.is_published(item_id));
    }
}
