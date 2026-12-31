//! Property-based tests for [`id_caps::preflight_text`] (Run `195054z`).
//!
//! Verifies compatibility/refusal headers, blocking-before-advisory ordering,
//! input-order invariance, `MAX_LINES` (128) and `MAX_DEPTH` (12) output
//! budgets, control-character escaping, and 96-character label truncation.

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use proptest::prelude::*;

const MAX_LINES: usize = 128;

fn arb_subject() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9._-]{1,24}",
        r"[a-z0-9._\n\r\t\x1b]{1,32}",
        "[a-z]{97,130}",
    ]
}

fn arb_kind() -> impl Strategy<Value = DisagreementKind> {
    prop::sample::select(vec![
        DisagreementKind::ScannedExceedsDeclared,
        DisagreementKind::NotOffered,
        DisagreementKind::DeclaredNotScanned,
        DisagreementKind::ComponentNotOffered,
        DisagreementKind::ScanUncertified,
    ])
}

fn arb_side() -> impl Strategy<Value = Option<Side>> {
    prop::sample::select(vec![
        None,
        Some(Side::Declared),
        Some(Side::Scanned),
        Some(Side::Offered),
    ])
}

fn arb_disagreement() -> impl Strategy<Value = Disagreement> {
    (arb_subject(), any::<bool>(), arb_kind(), arb_side()).prop_map(
        |(subject, is_component, kind, present_on)| Disagreement {
            subject,
            is_component,
            kind,
            present_on,
        },
    )
}

fn arb_shortfall_reason() -> impl Strategy<Value = ShortfallReason> {
    prop::sample::select(vec![
        ShortfallReason::NotOfferedByClient,
        ShortfallReason::NotOfferedByHost,
        ShortfallReason::DeniedByUser,
        ShortfallReason::ParamNarrowingViolation,
        ShortfallReason::IncompatibleMerge,
        ShortfallReason::UnknownCapability,
        ShortfallReason::UnknownParameter,
        ShortfallReason::InvalidParameterType,
        ShortfallReason::EmptyChoice,
        ShortfallReason::DepthLimitExceeded,
        ShortfallReason::NodeLimitExceeded,
    ])
}

fn arb_shortfall_node() -> impl Strategy<Value = ShortfallNode> {
    let leaf = (
        arb_subject(),
        prop::option::of(arb_subject()),
        arb_shortfall_reason(),
    )
        .prop_map(|(cap, param, reason)| ShortfallNode::Atom {
            cap,
            param,
            reason,
            detail: "internal".to_owned(),
        });

    leaf.prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 1..=3)
                .prop_map(|children| ShortfallNode::AllOfFailed { children }),
            prop::collection::vec(inner.clone(), 1..=3)
                .prop_map(|attempted| ShortfallNode::AnyOfNoneMatched { attempted }),
            prop::collection::vec(inner, 1..=3)
                .prop_map(|attempted| ShortfallNode::PreferNoneMatched { attempted }),
        ]
    })
}

proptest! {
    #[test]
    fn render_compatibility_header_ordering_escaping_and_budget(
        disagreements in prop::collection::vec(arb_disagreement(), 0..=40),
    ) {
        let report = PreflightReport {
            disagreements: disagreements.clone(),
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);

        prop_assert!(rendered.ends_with('\n'));
        prop_assert!(!rendered.contains('\r'));
        prop_assert!(!rendered.contains('\x1b'));

        let lines: Vec<&str> = rendered.lines().collect();
        let Some(&header) = lines.first() else {
            return Err(TestCaseError::fail("rendered compatibility output has no header"));
        };
        if report.passes() {
            prop_assert_eq!(header, "Capability compatibility passed.");
        } else {
            prop_assert_eq!(header, "Capability compatibility blocked.");
        }

        // For <= MAX_LINES disagreements, exact line count proves no newline injection.
        prop_assert_eq!(lines.len(), 1 + disagreements.len());

        // Blocking lines must always precede advisory lines.
        let mut seen_advisory = false;
        for line in lines.iter().skip(1) {
            if line.starts_with("- Advisory: capability ") {
                seen_advisory = true;
            } else {
                prop_assert!(!seen_advisory);
            }
        }

        // Input order invariance: reversing disagreements produces identical output.
        let mut reversed = disagreements;
        reversed.reverse();
        let rev_report = PreflightReport {
            disagreements: reversed,
            disclosures: Vec::new(),
        };
        prop_assert_eq!(render_compatibility(&rev_report), rendered);
    }

    #[test]
    fn render_compatibility_enforces_max_lines_budget(extra in 1usize..=30usize) {
        let count = MAX_LINES + extra;
        let disagreements: Vec<Disagreement> = (0..count)
            .map(|i| Disagreement {
                subject: format!("cap.{i}"),
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: None,
            })
            .collect();
        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        let lines: Vec<&str> = rendered.lines().collect();

        prop_assert_eq!(lines.len(), 1 + MAX_LINES + 1);
        prop_assert_eq!(lines.last().copied(), Some("- Additional details omitted."));
    }

    #[test]
    fn render_refusal_header_bounds_and_control_escaping(
        scanned_uncertified in any::<bool>(),
        exceeded in prop::collection::btree_set(arb_subject(), 0..=8),
        not_granted in prop::collection::btree_set(arb_subject(), 0..=8),
        shortfall in prop::option::of(arb_shortfall_node()),
    ) {
        let refusal = PreflightRefusal {
            world_id: "world-test".to_owned(),
            release_digest: "digest-test".to_owned(),
            client_platform: "shell-test".to_owned(),
            shortfall,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified,
            scanned_exceeds_declared: exceeded,
            scanned_not_granted: not_granted,
        };
        let rendered = render_refusal(&refusal);

        prop_assert!(rendered.starts_with("Capability preflight blocked.\n"));
        prop_assert!(rendered.ends_with('\n'));
        prop_assert!(!rendered.contains('\r'));
        prop_assert!(!rendered.contains('\x1b'));

        let lines: Vec<&str> = rendered.lines().collect();
        prop_assert!(lines.len() <= 1 + MAX_LINES + 1);
    }

    #[test]
    fn render_refusal_deep_shortfall_tree_caps_depth_safely(depth in 13usize..=20usize) {
        let mut tree = ShortfallNode::Atom {
            cap: "deep.cap".to_owned(),
            param: None,
            reason: ShortfallReason::NotOfferedByClient,
            detail: "deep".to_owned(),
        };
        for _ in 0..depth {
            tree = ShortfallNode::AllOfFailed {
                children: vec![tree],
            };
        }
        let refusal = PreflightRefusal {
            world_id: "world-deep".to_owned(),
            release_digest: "digest-deep".to_owned(),
            client_platform: "shell-deep".to_owned(),
            shortfall: Some(tree),
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: BTreeSet::new(),
            scanned_not_granted: BTreeSet::new(),
        };
        let rendered = render_refusal(&refusal);

        prop_assert!(rendered.starts_with("Capability preflight blocked.\n"));
        prop_assert!(rendered.ends_with("- Additional details omitted.\n"));
        prop_assert!(rendered.lines().count() <= 1 + MAX_LINES + 1);
    }
}

#[test]
fn long_subject_is_truncated_with_ellipsis() {
    let long_cap = "a".repeat(120);
    let report = PreflightReport {
        disagreements: vec![Disagreement {
            subject: long_cap,
            is_component: false,
            kind: DisagreementKind::DeclaredNotScanned,
            present_on: None,
        }],
        disclosures: Vec::new(),
    };
    let rendered = render_compatibility(&report);
    assert!(rendered.contains('…'));
    assert_eq!(rendered.lines().count(), 2);
}
