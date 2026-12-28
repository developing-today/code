//! Cross-module property-based tests for `preflight_text` and `lock_diff` (074644z).
//!
//! Covers:
//! - `preflight_text::render_compatibility` header verdict consistency, blocking-before-advisory
//!   ordering, line-budget capping (`MAX_LINES = 128` + omission footer), and control-character
//!   escaping in subject labels.
//! - `preflight_text::render_refusal` fail-closed header, uncertified/exceeds/not-granted
//!   reporting, and bounded output under large sets.
//! - `lock_diff::diff_locks` verb ordering, self-diff emptiness, symmetry between `Added` and
//!   `Removed`, and exact node/depth reporting.
//! - `lock_diff::assess_effect` neutrality on identical sets, widening/narrowing duality on
//!   swapped before/after sets, and `lock_or_pass` fallback to `LockExpr::Const(true)`.

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::cap_agreement::PreflightRefusal;
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_role_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("member".to_owned()),
        Just("builder".to_owned()),
        Just("moderator".to_owned()),
        Just("guest".to_owned()),
    ]
}

fn arb_tag_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("verified".to_owned()),
        Just("muted".to_owned()),
        Just("trusted".to_owned()),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    let leaf = prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        arb_role_name().prop_map(LockExpr::Role),
        arb_tag_name().prop_map(LockExpr::Tag),
    ];
    leaf.prop_recursive(2, 8, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AllOf),
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AnyOf),
            inner.prop_map(|e| LockExpr::Not(Box::new(e))),
        ]
    })
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=5)
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        prop::collection::btree_set(arb_role_name(), 0..=3),
        prop::collection::btree_set(arb_tag_name(), 0..=3),
    )
        .prop_map(|(roles, tags)| AdmissionFacts {
            agent: [1u8; 32],
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: None,
        })
}

fn arb_disagreement_kind() -> impl Strategy<Value = DisagreementKind> {
    prop_oneof![
        Just(DisagreementKind::ScannedExceedsDeclared),
        Just(DisagreementKind::NotOffered),
        Just(DisagreementKind::DeclaredNotScanned),
        Just(DisagreementKind::ComponentNotOffered),
        Just(DisagreementKind::ScanUncertified),
    ]
}

fn arb_side() -> impl Strategy<Value = Option<Side>> {
    prop_oneof![
        Just(None),
        Just(Some(Side::Declared)),
        Just(Some(Side::Scanned)),
        Just(Some(Side::Offered)),
    ]
}

fn arb_disagreement() -> impl Strategy<Value = Disagreement> {
    (
        "[a-z0-9._\n\r\t-]{1,40}",
        any::<bool>(),
        arb_disagreement_kind(),
        arb_side(),
    )
        .prop_map(|(subject, is_component, kind, present_on)| Disagreement {
            subject,
            is_component,
            kind,
            present_on,
        })
}

proptest! {
    #[test]
    fn compatibility_header_matches_passes_and_escapes_newlines(
        disagreements in prop::collection::vec(arb_disagreement(), 0..24),
    ) {
        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        let first_line = rendered.lines().next().unwrap_or("");
        if report.passes() {
            prop_assert_eq!(first_line, "Capability compatibility passed.");
        } else {
            prop_assert_eq!(first_line, "Capability compatibility blocked.");
        }
        // Every non-header line starts with "- " (no injected raw newlines from subjects).
        for line in rendered.lines().skip(1) {
            prop_assert!(line.starts_with("- "), "unexpected line format: {line}");
        }
        // Header + at most 128 body lines + at most 1 omission notice.
        prop_assert!(rendered.lines().count() <= 130);
    }

    #[test]
    fn compatibility_places_blocking_before_advisory_and_caps_budget(
        blocking_count in 1usize..10,
        advisory_count in 1usize..140,
    ) {
        let mut disagreements = Vec::new();
        for i in 0..advisory_count {
            disagreements.push(Disagreement {
                subject: format!("adv.cap.{i:03}"),
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: None,
            });
        }
        for i in 0..blocking_count {
            disagreements.push(Disagreement {
                subject: format!("blk.cap.{i:03}"),
                is_component: false,
                kind: DisagreementKind::ScannedExceedsDeclared,
                present_on: None,
            });
        }
        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        let body: Vec<&str> = rendered.lines().skip(1).collect();
        let first_adv = body.iter().position(|l| l.starts_with("- Advisory:"));
        let last_blk = body
            .iter()
            .rposition(|l| l.starts_with("- Capability \"blk."));
        if let (Some(adv_idx), Some(blk_idx)) = (first_adv, last_blk) {
            prop_assert!(blk_idx < adv_idx);
        }
        if blocking_count + advisory_count > 128 {
            prop_assert_eq!(body.last().copied(), Some("- Additional details omitted."));
            prop_assert_eq!(body.len(), 129);
        }
    }

    #[test]
    fn refusal_rendering_is_always_blocked_and_bounded(
        uncertified in any::<bool>(),
        exceeds in prop::collection::btree_set("[a-z0-9._\n-]{1,24}", 0..80),
        not_granted in prop::collection::btree_set("[a-z0-9._\n-]{1,24}", 0..80),
    ) {
        let refusal = PreflightRefusal {
            world_id: "w-1".to_owned(),
            release_digest: "deadbeef".to_owned(),
            client_platform: "linux".to_owned(),
            shortfall: None,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: uncertified,
            scanned_exceeds_declared: exceeds.clone(),
            scanned_not_granted: not_granted.clone(),
        };
        let rendered = render_refusal(&refusal);
        prop_assert_eq!(rendered.lines().next(), Some("Capability preflight blocked."));
        prop_assert!(rendered.lines().count() <= 130);
        if uncertified {
            prop_assert!(rendered.contains("Scan could not certify the app manifest."));
        }
        let total = usize::from(uncertified) + exceeds.len() + not_granted.len();
        if total > 128 {
            prop_assert!(rendered.ends_with("- Additional details omitted.\n"));
        }
    }

    #[test]
    fn diff_locks_self_is_empty_and_reverse_is_symmetric(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());
        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());
        // Strictly sorted by verb.
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }
        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fn1, depth: fd1, .. },
                    LockChange::Removed { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                    prop_assert!(f.is_added() && r.is_removed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(r.kind_name(), "removed");
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*fn1));
                    prop_assert_eq!(r.before_depth(), Some(*rd1));
                    prop_assert_eq!(r.after_depth(), None);
                }
                (
                    LockChange::Removed { nodes: fn1, depth: fd1, .. },
                    LockChange::Added { nodes: rn1, depth: rd1, .. },
                ) => {
                    prop_assert_eq!(fn1, rn1);
                    prop_assert_eq!(fd1, rd1);
                    prop_assert!(f.is_removed() && r.is_added());
                }
                (
                    LockChange::Changed {
                        before_nodes: fbn,
                        after_nodes: fan,
                        before_depth: fbd,
                        after_depth: fad,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                    prop_assert!(f.is_changed() && r.is_changed());
                    prop_assert_eq!(f.kind_name(), "changed");
                }
                _ => prop_assert!(false, "asymmetric LockChange pair: {f:?} vs {r:?}"),
            }
        }
    }

    #[test]
    fn assess_effect_duality_and_lock_or_pass_default(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 0..16),
    ) {
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);
        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);
        prop_assert_eq!(fwd.is_widening(), matches!(fwd, LockEffect::Widens | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_narrowing(), matches!(fwd, LockEffect::Narrows | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_neutral(), matches!(fwd, LockEffect::Neutral));
        if !before.contains_key(&verb) {
            prop_assert_eq!(lock_or_pass(&before, verb), LockExpr::Const(true));
        }
    }
}
