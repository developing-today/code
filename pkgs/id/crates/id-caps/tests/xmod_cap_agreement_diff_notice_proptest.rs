//! Cross-module property-based audit tests for `cap_agreement`, `cap_diff`,
//! `cap_notice`, and `cap_disclosure`.
//!
//! Covers:
//! 1. `cap_diff::compare` reflexivity, anti-triggering on subsets, maximal-class
//!    idempotence, and `uncomputable_diff` fail-closed trigger.
//! 2. `cap_notice::notice_for_diff` + `apply_choice` invariants across
//!    `DontConnect`, `ConnectOnce`, and `ConnectAndRemember` (baseline preservation
//!    and load-bearing denial refusal).
//! 3. `cap_notice::uncomputable_notice` fail-closed prompting and
//!    `honesty_line_for_policy` consistency.
//! 4. `cap_disclosure::CapabilityDisclosure::from_scan` &
//!    `ReleaseCapabilityDisclosure::from_bound_scan` unknown-cap rejection and
//!    `None` scan remaining `unknown` (never certified-empty).
//! 5. `cap_agreement::remediate_shortfall` non-empty deterministic remediation
//!    for unsatisfied `CapExpr` shortfall trees.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_agreement::remediate_shortfall;
use id_caps::cap_class::CLASS_UNKNOWN;
use id_caps::cap_diff::{compare, covered_by, maximal_classes, message_set, uncomputable_diff};
use id_caps::cap_disclosure::{
    CapabilityDisclosure, DisclosureError, ReleaseAuditTarget, ReleaseCapabilityDisclosure,
    ReleaseDisclosureError,
};
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::cap_notice::{
    NoticeChoice, apply_choice, honesty_line_for_policy, notice_for_diff, uncomputable_notice,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const SAMPLE_CAPS: [&str; 4] = ["time.now", "random.u64", "http.fetch", "chat.say"];

proptest! {
    #[test]
    fn cap_diff_reflexive_subset_silent_and_uncomputable_triggers(
        base_mask in 0u8..16u8,
        new_mask in 0u8..16u8,
    ) {
        let mut base_decl = BTreeSet::new();
        let mut new_decl = BTreeSet::new();
        let empty_opt = BTreeSet::new();
        for (i, cap) in SAMPLE_CAPS.iter().enumerate() {
            if (base_mask & (1 << i)) != 0 {
                base_decl.insert((*cap).to_owned());
            }
            if (new_mask & (1 << i)) != 0 {
                new_decl.insert((*cap).to_owned());
            }
        }

        let base_ms = message_set(&PROVIDER_REGISTRY, &base_decl, &empty_opt);
        let new_ms = message_set(&PROVIDER_REGISTRY, &new_decl, &empty_opt);

        // Idempotence of maximal_classes and reflexivity of compare.
        prop_assert_eq!(maximal_classes(&base_ms), base_ms.clone());
        prop_assert!(!compare(&base_ms, &base_ms).triggers());

        // Every class in a subset is covered by the superset.
        let diff = compare(&base_ms, &new_ms);
        for cls in &diff.new_classes {
            prop_assert!(!covered_by(&base_ms, cls));
        }
        if new_ms.is_subset(&base_ms) {
            prop_assert!(!diff.triggers());
        }

        // Fail-closed uncomputable diff always triggers with CLASS_UNKNOWN.
        let unc = uncomputable_diff();
        prop_assert!(unc.triggers());
        prop_assert_eq!(unc.new_classes, vec![CLASS_UNKNOWN.to_owned()]);
    }

    #[test]
    fn cap_notice_apply_choice_respects_dont_connect_once_and_remember(
        world in "[a-z][a-z0-9-]{1,12}",
        grant_on_use in any::<bool>(),
    ) {
        let policy = if grant_on_use { "grant-on-use" } else { "declare-up-front" };
        let empty_base: BTreeSet<&str> = BTreeSet::new();
        let declared: BTreeSet<String> = ["http.fetch".to_owned(), "chat.say".to_owned()].into();
        let optional = BTreeSet::new();
        let new_ms = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        let diff = compare(&empty_base, &new_ms);
        let load_bearing: BTreeSet<&str> = BTreeSet::new();

        let notice = notice_for_diff(
            &world,
            &PROVIDER_REGISTRY,
            &declared,
            &optional,
            &load_bearing,
            &diff,
            &[],
            policy,
        );
        prop_assert_eq!(notice.should_prompt(), diff.triggers());
        prop_assert_eq!(notice.grant_on_use, honesty_line_for_policy(policy).is_some());

        let new_owned: BTreeSet<String> = new_ms.iter().map(|s| (*s).to_owned()).collect();
        let no_denials: BTreeSet<&str> = BTreeSet::new();

        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_owned, &no_denials);
        prop_assert!(!dont.connects);
        prop_assert_eq!(dont.remembered, None);

        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_owned, &no_denials);
        prop_assert!(once.connects);
        prop_assert_eq!(once.remembered, None);

        let rem = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_owned, &no_denials);
        prop_assert!(rem.connects);
        prop_assert_eq!(rem.remembered, Some(new_owned));
    }

    #[test]
    fn uncomputable_notice_always_prompts_and_denying_unknown_refuses(
        world in "[a-z][a-z0-9-]{1,12}",
    ) {
        let notice = uncomputable_notice(&world, "declare-up-front");
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.uncomputable);
        prop_assert!(notice.deniable_classes().contains(CLASS_UNKNOWN));

        let new_owned: BTreeSet<String> = [CLASS_UNKNOWN.to_owned()].into();
        let denied: BTreeSet<&str> = [CLASS_UNKNOWN].into();
        let applied = apply_choice(NoticeChoice::ConnectAndRemember, &notice, &new_owned, &denied);
        prop_assert!(!applied.connects);
        prop_assert!(applied.load_bearing_refusal);
        prop_assert_eq!(applied.remembered, None);
    }

    #[test]
    fn cap_disclosure_unknown_rejected_and_missing_scan_stays_unknown(
        mask in 0u8..16u8,
        unknown_suffix in "[a-z0-9]{1,10}",
        rel_byte in any::<u8>(),
        prog_byte in any::<u8>(),
    ) {
        let mut known = BTreeSet::new();
        for (i, cap) in SAMPLE_CAPS.iter().enumerate() {
            if (mask & (1 << i)) != 0 {
                known.insert((*cap).to_owned());
            }
        }

        let disc = CapabilityDisclosure::from_scan(known.clone(), None).unwrap();
        prop_assert_eq!(disc.requested_not_observed(), None);
        let val = serde_json::to_value(&disc).unwrap();
        prop_assert_eq!(val["discovered_used"]["state"].as_str(), Some("unknown"));

        let target = ReleaseAuditTarget {
            release: [rel_byte; 32],
            program: [prog_byte; 32],
        };
        let rel_disc = ReleaseCapabilityDisclosure::from_bound_scan(target, known.clone(), None);
        prop_assert!(rel_disc.is_ok());

        let mut with_unknown = known;
        let bad = format!("xmod.unknown.{unknown_suffix}");
        with_unknown.insert(bad.clone());
        let err = CapabilityDisclosure::from_scan(with_unknown.clone(), None).unwrap_err();
        prop_assert_eq!(err, DisclosureError::UnknownRequested([bad.clone()].into()));

        let rel_err = ReleaseCapabilityDisclosure::from_bound_scan(target, with_unknown, None).unwrap_err();
        prop_assert_eq!(
            rel_err,
            ReleaseDisclosureError::Disclosure(DisclosureError::UnknownRequested([bad].into()))
        );
    }

    #[test]
    fn cap_agreement_remediate_shortfall_non_empty_and_deterministic(
        cap_idx in 0usize..4usize,
        reason_idx in 0usize..4usize,
    ) {
        let cap = SAMPLE_CAPS[cap_idx];
        let reason = match reason_idx {
            0 => ShortfallReason::NotOfferedByHost,
            1 => ShortfallReason::NotOfferedByClient,
            2 => ShortfallReason::DeniedByUser,
            _ => ShortfallReason::UnknownCapability,
        };
        let node = ShortfallNode::Atom {
            cap: cap.to_owned(),
            param: None,
            reason,
            detail: "xmod shortfall".to_owned(),
        };
        let rem_a = remediate_shortfall(&node);
        let rem_b = remediate_shortfall(&node);
        prop_assert_eq!(&rem_a, &rem_b);
        prop_assert!(!rem_a.is_empty());
    }
}
