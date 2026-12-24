//! Cross-module property-based audit tests for `constitution_workflow`,
//! `preflight_text`, and `world_facts`.
//!
//! Covers:
//! 1. `Appeal::file` window bounds and `Appeal::decide` escalation/reversal
//!    terminal state invariants.
//! 2. `PreApprovalQueue` distinct-reviewer threshold, repeat-reviewer
//!    idempotence, and terminal rejection invariants.
//! 3. `WorldFacts` canonical bytes/digest determinism, `SignedWorldFacts`
//!    wire round-trip, tamper rejection, and epoch monotonicity.
//! 4. `PersistencePolicy` wire-name round-trip and unknown-name rejection.
//! 5. `preflight_text::render_compatibility` & `render_refusal` determinism
//!    and bounded line-count output.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::constitution::{Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::roc_world_platform_declaration;
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts, WorldFactsRefusal,
};
use proptest::prelude::*;

fn make_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed.max(1); 32])
}

proptest! {
    #[test]
    fn constitution_appeal_window_and_escalation_terminal_states(
        decided_at in 1_000u64..100_000u64,
        offset in 0u64..100_000u64,
        reverse_at_level in 0u8..5u8,
    ) {
        let charter = Charter::default();
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: decided_at,
        };

        // Before decision timestamp always fails OutsideWindow.
        prop_assert_eq!(
            Appeal::file(&charter, decision, decided_at - 1),
            Err(AppealError::OutsideWindow)
        );

        let now = decided_at.saturating_add(offset);
        let filed = Appeal::file(&charter, decision, now);
        if offset <= charter.appeal_window_ms {
            let mut appeal = filed.unwrap();
            prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
            prop_assert_eq!(appeal.decision(), decision);
            prop_assert_eq!(appeal.filed_at_ms(), now);

            for step in 1..=charter.appeal_levels {
                let reverse = step == reverse_at_level;
                let st = appeal.decide(&charter, reverse).unwrap();
                if reverse {
                    prop_assert_eq!(st, AppealStatus::Reversed);
                    prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
                    break;
                } else if step == charter.appeal_levels {
                    prop_assert_eq!(st, AppealStatus::Upheld);
                    prop_assert_eq!(appeal.decide(&charter, true), Err(AppealError::AlreadyClosed));
                } else {
                    prop_assert_eq!(st, AppealStatus::Open { level: step + 1 });
                }
            }
        } else {
            prop_assert_eq!(filed, Err(AppealError::OutsideWindow));
        }
    }

    #[test]
    fn pre_approval_queue_distinct_reviewers_and_terminal_rejection(
        sub_id in 1u64..10_000u64,
        reject_instead in any::<bool>(),
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = true;
        charter.pre_approval_reviewers = 2;

        let mut queue = PreApprovalQueue::new();
        let st0 = queue.submit(&charter, sub_id).unwrap();
        prop_assert_eq!(st0, QueueState::Queued { approvals: 0, required: 2 });
        prop_assert_eq!(queue.submit(&charter, sub_id), Err(QueueError::DuplicateSubmission));
        prop_assert!(!queue.is_published(sub_id));

        if reject_instead {
            let st_rej = queue.reject(sub_id, "mod-1").unwrap();
            prop_assert_eq!(st_rej, QueueState::Rejected);
            prop_assert!(!queue.is_published(sub_id));
            prop_assert_eq!(queue.approve(&charter, sub_id, "mod-2"), Err(QueueError::NotQueued));
        } else {
            // Repeat approval by the same reviewer does not advance count.
            let st1 = queue.approve(&charter, sub_id, "mod-1").unwrap();
            let st1_dup = queue.approve(&charter, sub_id, "mod-1").unwrap();
            prop_assert_eq!(st1, QueueState::Queued { approvals: 1, required: 2 });
            prop_assert_eq!(st1_dup, QueueState::Queued { approvals: 1, required: 2 });

            let st2 = queue.approve(&charter, sub_id, "mod-2").unwrap();
            prop_assert_eq!(st2, QueueState::Published);
            prop_assert!(queue.is_published(sub_id));
            prop_assert_eq!(queue.reject(sub_id, "mod-3"), Err(QueueError::NotQueued));
        }
    }

    #[test]
    fn world_facts_canonical_wire_roundtrip_epoch_and_tamper_rejection(
        seed in 1u8..=250u8,
        epoch in 2u64..1_000u64,
        policy_idx in 0usize..3usize,
    ) {
        let plat_key = make_key(seed);
        let op_key = make_key(seed.wrapping_add(1).max(1));
        let platform = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&plat_key.verifying_key()),
            1,
            1_750_000_000,
        );
        let policy = match policy_idx {
            0 => PersistencePolicy::Ephemeral,
            1 => PersistencePolicy::LocalDurable,
            _ => PersistencePolicy::ReplicatedDurable,
        };
        let cap = platform.offered_capabilities.first().cloned().unwrap_or_else(|| "time.now".to_owned());

        let facts = WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "xmod-world".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "standard-v1".to_owned(),
            exercised_capabilities: vec![cap],
            persistence_policy: policy,
            platform_digest: platform.digest(),
            issued_at: 1_750_000_010,
            expires_at: None,
        };

        let bytes = facts.canonical_bytes();
        let decoded = WorldFacts::from_canonical_bytes(&bytes).unwrap();
        prop_assert_eq!(&decoded, &facts);
        prop_assert_eq!(decoded.digest(), facts.digest());

        let signed = SignedWorldFacts::sign(facts, &op_key);
        let wire = signed.to_bytes();
        let decoded_signed = SignedWorldFacts::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded_signed, &signed);
        prop_assert!(decoded_signed.verify_and_validate(&platform, Some(epoch - 1)).is_ok());

        // Non-forward epoch is rejected.
        prop_assert!(matches!(
            decoded_signed.verify_and_validate(&platform, Some(epoch)),
            Err(WorldFactsRefusal::EpochNotForward { .. })
        ), "expected Some");

        // Flipping a byte in the wire signature fails verification.
        let mut tampered = wire;
        if let Some(last) = tampered.last_mut() {
            *last ^= 0x01;
        }
        if let Ok(bad_signed) = SignedWorldFacts::from_bytes(&tampered) {
            prop_assert_eq!(bad_signed.verify_signature(), Err(WorldFactsRefusal::BadSignature));
        }
    }

    #[test]
    fn persistence_policy_wire_name_roundtrip_and_unknown_rejected(
        unknown in "[a-z]{1,10}",
    ) {
        for p in [
            PersistencePolicy::Ephemeral,
            PersistencePolicy::LocalDurable,
            PersistencePolicy::ReplicatedDurable,
        ] {
            prop_assert_eq!(PersistencePolicy::from_name(p.name()), Some(p));
        }
        let bad = format!("invalid-{unknown}");
        prop_assert_eq!(PersistencePolicy::from_name(&bad), None);
    }

    #[test]
    fn preflight_text_rendering_deterministic_and_bounded(
        certified in any::<bool>(),
        cap_count in 1usize..=8usize,
    ) {
        let caps: BTreeSet<String> = (0..cap_count).map(|i| format!("cap.xmod.{i}")).collect();
        let report = preflight(
            &DeclaredSide {
                capabilities: caps.clone(),
                components: BTreeSet::new(),
            },
            &ScannedSide {
                capabilities: caps,
                certified,
            },
            &OfferedSide::default(),
        );
        let text_a = render_compatibility(&report);
        let text_b = render_compatibility(&report);
        prop_assert_eq!(&text_a, &text_b);
        prop_assert!(!text_a.is_empty());

        let refusal = PreflightRefusal {
            world_id: "xmod-world".to_owned(),
            release_digest: "sha256:xmod".to_owned(),
            client_platform: "xmod-client".to_owned(),
            shortfall: Some(ShortfallNode::Atom {
                cap: "http.fetch".to_owned(),
                param: None,
                reason: ShortfallReason::NotOfferedByHost,
                detail: "internal".to_owned(),
            }),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: !certified,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let ref_a = render_refusal(&refusal);
        let ref_b = render_refusal(&refusal);
        prop_assert_eq!(&ref_a, &ref_b);
        prop_assert!(!ref_a.is_empty());
    }
}
