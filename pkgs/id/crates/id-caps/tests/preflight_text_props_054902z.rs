//! Property-based tests for `id_caps::preflight_text` (Run 054902z).
//!
//! Covers three-way compatibility rendering determinism, blocking-before-advisory
//! prioritization, line-budget capping, single-line label escaping/truncation,
//! refusal branch-order preservation, and shortfall depth capping.

use std::collections::BTreeSet;

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::preflight::{
    DeclaredSide, Disagreement, DisagreementKind, OfferedSide, PreflightReport, ScannedSide, Side,
    preflight,
};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use proptest::prelude::*;

const MAX_LINES: usize = 128;
const MAX_DEPTH: usize = 12;

fn arb_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[a-z]{1,6}\\.[a-z]{1,6}", 0..6)
}

fn arb_side() -> impl Strategy<Value = Option<Side>> {
    prop_oneof![
        Just(None),
        Just(Some(Side::Declared)),
        Just(Some(Side::Scanned)),
        Just(Some(Side::Offered)),
    ]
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

fn arb_disagreement() -> impl Strategy<Value = Disagreement> {
    (
        "[a-zA-Z0-9._-]{1,16}",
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

fn arb_shortfall_reason() -> impl Strategy<Value = ShortfallReason> {
    prop_oneof![
        Just(ShortfallReason::UnknownCapability),
        Just(ShortfallReason::NotOfferedByHost),
        Just(ShortfallReason::NotOfferedByClient),
        Just(ShortfallReason::DeniedByUser),
        Just(ShortfallReason::UnknownParameter),
        Just(ShortfallReason::InvalidParameterType),
        Just(ShortfallReason::ParamNarrowingViolation),
        Just(ShortfallReason::IncompatibleMerge),
        Just(ShortfallReason::EmptyChoice),
        Just(ShortfallReason::DepthLimitExceeded),
        Just(ShortfallReason::NodeLimitExceeded),
    ]
}

fn make_atom(cap: String, param: Option<String>, reason: ShortfallReason) -> ShortfallNode {
    ShortfallNode::Atom {
        cap,
        param,
        reason,
        detail: String::from("prop-detail"),
    }
}

fn base_refusal(shortfall: Option<ShortfallNode>) -> PreflightRefusal {
    PreflightRefusal {
        world_id: String::from("world-prop"),
        release_digest: String::from("digest-prop"),
        client_platform: String::from("shell-prop"),
        shortfall,
        remediations: Vec::new(),
        unsupported_specializations: Vec::new(),
        scanned_uncertified: false,
        scanned_exceeds_declared: BTreeSet::new(),
        scanned_not_granted: BTreeSet::new(),
    }
}

proptest! {
    #[test]
    fn compatibility_header_matches_passes_verdict(
        decl_caps in arb_cap_set(),
        decl_comps in arb_cap_set(),
        scan_caps in arb_cap_set(),
        certified in any::<bool>(),
        off_caps in arb_cap_set(),
        off_comps in arb_cap_set(),
    ) {
        let report = preflight(
            &DeclaredSide {
                capabilities: decl_caps,
                components: decl_comps,
            },
            &ScannedSide {
                capabilities: scan_caps,
                certified,
            },
            &OfferedSide {
                capabilities: off_caps,
                components: off_comps,
            },
        );
        let rendered = render_compatibility(&report);
        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }
    }

    #[test]
    fn compatibility_order_invariant_and_blocking_precedes_advisory(
        disagreements in prop::collection::vec(arb_disagreement(), 0..40),
    ) {
        let forward = PreflightReport {
            disagreements: disagreements.clone(),
            disclosures: Vec::new(),
        };
        let mut reversed_rows = disagreements;
        reversed_rows.reverse();
        let reversed = PreflightReport {
            disagreements: reversed_rows,
            disclosures: Vec::new(),
        };

        let text_fwd = render_compatibility(&forward);
        let text_rev = render_compatibility(&reversed);
        prop_assert_eq!(&text_fwd, &text_rev);

        let mut seen_advisory = false;
        for line in text_fwd.lines().skip(1) {
            if line == "- Additional details omitted." {
                continue;
            }
            if line.starts_with("- Advisory: ") {
                seen_advisory = true;
            } else {
                prop_assert!(
                    !seen_advisory,
                    "blocking line appeared after advisory line: {line}"
                );
            }
        }
    }

    #[test]
    fn compatibility_respects_line_budget_and_omission_marker(
        count in 0usize..=160,
    ) {
        let disagreements = (0..count)
            .map(|idx| Disagreement {
                subject: format!("cap.item.{idx:03}"),
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: None,
            })
            .collect();
        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let text = render_compatibility(&report);
        let line_count = text.lines().count();
        prop_assert!(line_count <= MAX_LINES + 2);
        if count > MAX_LINES {
            prop_assert_eq!(line_count, MAX_LINES + 2);
            prop_assert!(text.ends_with("- Additional details omitted.\n"));
        } else {
            prop_assert_eq!(line_count, count + 1);
            prop_assert!(!text.contains("- Additional details omitted."));
        }
    }

    #[test]
    fn compatibility_escapes_control_chars_and_truncates_long_labels(
        raw in "\\PC{0,140}",
        inject_newline in any::<bool>(),
    ) {
        let subject = if inject_newline {
            format!("{raw}\nfake-line\r\t\0")
        } else {
            raw
        };
        let char_len = subject.chars().count();
        let report = PreflightReport {
            disagreements: vec![Disagreement {
                subject,
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: None,
            }],
            disclosures: Vec::new(),
        };
        let text = render_compatibility(&report);
        // Header + exactly 1 bullet line: control chars must never split lines.
        prop_assert_eq!(text.lines().count(), 2);
        if char_len > 96 {
            prop_assert!(text.contains("…\""));
        }
    }

    #[test]
    fn refusal_always_blocked_bounded_and_preserves_alternative_order(
        uncertified in any::<bool>(),
        exceeds in prop::collection::btree_set("[a-z]{3,8}", 0..5),
        not_granted in prop::collection::btree_set("[a-z]{3,8}", 0..5),
        r0 in arb_shortfall_reason(),
        r1 in arb_shortfall_reason(),
        r2 in arb_shortfall_reason(),
        use_prefer in any::<bool>(),
    ) {
        let attempted = vec![
            make_atom(String::from("alpha.cap"), None, r0),
            make_atom(String::from("beta.cap"), Some(String::from("limit")), r1),
            make_atom(String::from("gamma.cap"), None, r2),
        ];
        let tree = if use_prefer {
            ShortfallNode::PreferNoneMatched { attempted }
        } else {
            ShortfallNode::AnyOfNoneMatched { attempted }
        };
        let mut refusal = base_refusal(Some(tree));
        refusal.scanned_uncertified = uncertified;
        refusal.scanned_exceeds_declared = exceeds;
        refusal.scanned_not_granted = not_granted;

        let text = render_refusal(&refusal);
        prop_assert!(text.starts_with("Capability preflight blocked.\n"));
        prop_assert!(text.lines().count() <= MAX_LINES + 2);
        prop_assert!(text.matches("- Additional details omitted.").count() <= 1);

        let pos_alpha = text.find("\"alpha.cap\"");
        let pos_beta = text.find("\"beta.cap\"");
        let pos_gamma = text.find("\"gamma.cap\"");
        prop_assert!(
            matches!((pos_alpha, pos_beta, pos_gamma), (Some(a), Some(b), Some(g)) if a < b && b < g),
            "alternatives lost original order in:\n{text}"
        );
    }

    #[test]
    fn refusal_depth_limit_caps_nesting_without_panic(
        layers in 0usize..=20,
        reason in arb_shortfall_reason(),
    ) {
        let mut node = make_atom(String::from("leaf.cap"), None, reason);
        for _ in 0..layers {
            node = ShortfallNode::AllOfFailed {
                children: vec![node],
            };
        }
        let text = render_refusal(&base_refusal(Some(node)));
        prop_assert!(text.starts_with("Capability preflight blocked.\n"));
        prop_assert!(text.lines().count() <= MAX_LINES + 2);
        for line in text.lines().skip(1) {
            let leading_spaces = line.bytes().take_while(|b| *b == b' ').count();
            prop_assert!(leading_spaces <= (MAX_DEPTH - 1) * 2);
        }
        if layers >= MAX_DEPTH {
            prop_assert!(!text.contains("\"leaf.cap\""));
            prop_assert!(text.ends_with("- Additional details omitted.\n"));
        } else {
            prop_assert!(text.contains("\"leaf.cap\""));
        }
    }
}
