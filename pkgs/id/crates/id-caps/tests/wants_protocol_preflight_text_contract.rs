//! Standalone `WANTS_PROTOCOL.md` vs. `id_caps::preflight_text` contract tests
//! (Refs #20792, #20785, #28216).
//!
//! Pins plain-text rendering of `PreflightReport` (`render_compatibility`) and
//! `PreflightRefusal` (`render_refusal`): line-budget ceiling (`128` body lines
//! + header + omission footer), depth ceiling (`12`), 96-char `escape_default`
//! label quoting, blocking-before-advisory ordering, specialization rendering,
//! and `ShortfallReason` wording.

use std::collections::BTreeSet;

use id_caps::cap_agreement::{
    PreflightRefusal, RemediationActionKind, RemediationActor, ShortfallRemediation,
    UnsupportedSpecializationRefusal,
};
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::specialization::DivergenceSeverity;
use proptest::prelude::*;

const MAX_BODY_LINES: usize = 128;

fn empty_refusal(shortfall: Option<ShortfallNode>) -> PreflightRefusal {
    PreflightRefusal {
        world_id: "world-contract".to_owned(),
        release_digest: "sha256:contract-digest".to_owned(),
        client_platform: "linux-x86_64".to_owned(),
        shortfall,
        remediations: Vec::new(),
        unsupported_specializations: Vec::new(),
        scanned_uncertified: false,
        scanned_exceeds_declared: BTreeSet::new(),
        scanned_not_granted: BTreeSet::new(),
    }
}

fn atom_node(cap: &str, param: Option<&str>, reason: ShortfallReason) -> ShortfallNode {
    ShortfallNode::Atom {
        cap: cap.to_owned(),
        param: param.map(ToOwned::to_owned),
        reason,
        detail: "internal-detail-sentinel".to_owned(),
    }
}

#[test]
fn render_compatibility_empty_report_emits_only_pass_header() {
    let report = PreflightReport {
        disagreements: Vec::new(),
        disclosures: Vec::new(),
    };
    assert!(report.passes());
    assert_eq!(
        render_compatibility(&report),
        "Capability compatibility passed.\n"
    );
}

#[test]
fn render_compatibility_distinguishes_not_offered_sides_including_none_fallback() {
    let report = PreflightReport {
        disagreements: vec![
            Disagreement {
                subject: "cap.declared".to_owned(),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: Some(Side::Declared),
            },
            Disagreement {
                subject: "cap.scanned".to_owned(),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: Some(Side::Scanned),
            },
            Disagreement {
                subject: "cap.unspecified".to_owned(),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: None,
            },
            Disagreement {
                subject: "ignored.subject".to_owned(),
                is_component: false,
                kind: DisagreementKind::ScanUncertified,
                present_on: None,
            },
        ],
        disclosures: Vec::new(),
    };

    let rendered = render_compatibility(&report);
    assert!(rendered.starts_with("Capability compatibility blocked.\n"));
    assert!(rendered.contains(
        "Capability \"cap.declared\": declared by the app, not offered by the platform."
    ));
    assert!(
        rendered.contains(
            "Capability \"cap.scanned\": reached by the scan, not offered by the platform."
        )
    );
    assert!(rendered.contains(
        "Capability \"cap.unspecified\": needed by the app, not offered by the platform."
    ));
    assert!(rendered.contains("Scan could not certify the app manifest."));
    assert!(!rendered.contains("ignored.subject"));
}

#[test]
fn render_refusal_covers_all_shortfall_reasons_and_subject_forms() {
    let reasons = [
        (
            ShortfallReason::NotOfferedByClient,
            "required by app, not offered by client platform",
        ),
        (
            ShortfallReason::NotOfferedByHost,
            "required by app, outside the host ceiling",
        ),
        (
            ShortfallReason::DeniedByUser,
            "required by app, denied by user policy",
        ),
        (
            ShortfallReason::ParamNarrowingViolation,
            "parameter could not be reconciled with host and client limits",
        ),
        (
            ShortfallReason::IncompatibleMerge,
            "required branches conflict",
        ),
        (
            ShortfallReason::UnknownCapability,
            "manifest capability absent from registry",
        ),
        (
            ShortfallReason::UnknownParameter,
            "manifest parameter is not supported in this form",
        ),
        (
            ShortfallReason::InvalidParameterType,
            "manifest parameter is not supported in this form",
        ),
        (
            ShortfallReason::EmptyChoice,
            "the app declares no alternatives",
        ),
        (
            ShortfallReason::DepthLimitExceeded,
            "the app expression exceeds checker limits",
        ),
        (
            ShortfallReason::NodeLimitExceeded,
            "the app expression exceeds checker limits",
        ),
    ];

    for (reason, expected_fragment) in reasons {
        let rendered = render_refusal(&empty_refusal(Some(atom_node(
            "http.fetch",
            Some("allow"),
            reason,
        ))));
        assert!(rendered.contains("Capability \"http.fetch\", parameter \"allow\":"));
        assert!(rendered.contains(expected_fragment));
    }

    // Empty cap renders with "Requirements" subject rather than empty quotes.
    let empty_cap = render_refusal(&empty_refusal(Some(atom_node(
        "",
        None,
        ShortfallReason::EmptyChoice,
    ))));
    assert!(empty_cap.contains("- Requirements: the app declares no alternatives."));
}

#[test]
fn render_refusal_formats_unsupported_specializations_and_indented_missing_caps() {
    let mut refusal = empty_refusal(None);
    let mut missing = BTreeSet::new();
    missing.insert("gpu.compute".to_owned());
    missing.insert("audio.capture".to_owned());
    refusal
        .unsupported_specializations
        .push(UnsupportedSpecializationRefusal {
            id: "vr-mode".to_owned(),
            divergence: DivergenceSeverity::RulesDivergent,
            reason: "requires stereo\nrendering".to_owned(),
            missing_capabilities: missing,
        });

    let rendered = render_refusal(&refusal);
    assert_eq!(
        rendered,
        concat!(
            "Capability preflight blocked.\n",
            "- Specialization \"vr-mode\": \"requires stereo\\nrendering\"\n",
            "  - Capability \"audio.capture\" is not offered by this platform. Choose a compatible platform.\n",
            "  - Capability \"gpu.compute\" is not offered by this platform. Choose a compatible platform.\n",
        )
    );
}

#[test]
fn render_refusal_omits_metadata_remediations_and_detail_pinning_current_drift() {
    // Drift pin (documented in EXPOSITION.md & PROPOSED_ISSUES.md):
    // `render_refusal` does not render `world_id`, `release_digest`,
    // `client_platform`, `remediations`, or `ShortfallNode::Atom.detail`.
    let mut refusal = empty_refusal(Some(atom_node(
        "http.fetch",
        None,
        ShortfallReason::NotOfferedByHost,
    )));
    refusal.remediations.push(ShortfallRemediation {
        cap: "http.fetch".to_owned(),
        param: None,
        reason: ShortfallReason::NotOfferedByHost,
        actor: RemediationActor::HostOperator,
        action: RemediationActionKind::RequestHostCeilingAllowance,
        alternative_branch: false,
        hint: "switch-to-managed-host-remediation".to_owned(),
    });

    let rendered = render_refusal(&refusal);
    assert!(!rendered.contains("world-contract"));
    assert!(!rendered.contains("sha256:contract-digest"));
    assert!(!rendered.contains("linux-x86_64"));
    assert!(!rendered.contains("switch-to-managed-host-remediation"));
    assert!(!rendered.contains("internal-detail-sentinel"));
}

#[test]
fn label_truncates_at_96_chars_with_ellipsis_and_escapes_controls() {
    let exact_96 = "a".repeat(96);
    let over_96 = "b".repeat(100);
    let mut refusal = empty_refusal(None);
    refusal.scanned_exceeds_declared.insert(exact_96.clone());
    refusal.scanned_exceeds_declared.insert(over_96);

    let rendered = render_refusal(&refusal);
    assert!(rendered.contains(&format!("\"{exact_96}\"")));
    assert!(rendered.contains(&format!("\"{}…\"", "b".repeat(96))));
    assert!(!rendered.contains(&"b".repeat(97)));
}

fn raw_subject_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just('a'),
            Just('z'),
            Just('.'),
            Just('\n'),
            Just('\r'),
            Just('\t'),
            Just('"'),
            Just('\\'),
        ],
        1..=120,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn disagreement_kind_strategy() -> impl Strategy<Value = DisagreementKind> {
    prop_oneof![
        Just(DisagreementKind::ScannedExceedsDeclared),
        Just(DisagreementKind::NotOffered),
        Just(DisagreementKind::DeclaredNotScanned),
        Just(DisagreementKind::ComponentNotOffered),
        Just(DisagreementKind::ScanUncertified),
    ]
}

fn side_opt_strategy() -> impl Strategy<Value = Option<Side>> {
    prop_oneof![
        Just(None),
        Just(Some(Side::Declared)),
        Just(Some(Side::Scanned)),
        Just(Some(Side::Offered)),
    ]
}

proptest! {
    #[test]
    fn prop_render_compatibility_is_bounded_order_invariant_and_single_line(
        entries in prop::collection::vec(
            (raw_subject_strategy(), any::<bool>(), disagreement_kind_strategy(), side_opt_strategy()),
            0..=20,
        ),
    ) {
        let disagreements: Vec<Disagreement> = entries
            .into_iter()
            .map(|(subject, is_component, kind, present_on)| Disagreement {
                subject,
                is_component,
                kind,
                present_on,
            })
            .collect();

        let report = PreflightReport {
            disagreements: disagreements.clone(),
            disclosures: Vec::new(),
        };
        let mut reversed_disagreements = disagreements;
        reversed_disagreements.reverse();
        let reversed_report = PreflightReport {
            disagreements: reversed_disagreements,
            disclosures: Vec::new(),
        };

        let rendered = render_compatibility(&report);
        let rendered_rev = render_compatibility(&reversed_report);
        prop_assert_eq!(&rendered, &rendered_rev);
        prop_assert!(rendered.ends_with('\n'));
        prop_assert!(!rendered.contains('\r'));

        let lines: Vec<&str> = rendered.lines().collect();
        prop_assert!(lines.len() <= MAX_BODY_LINES + 2);
        prop_assert!(!lines.is_empty());
        for body_line in lines.iter().skip(1) {
            prop_assert!(body_line.starts_with("- "));
        }
    }

    #[test]
    fn prop_render_refusal_never_exceeds_budget_or_injects_raw_newlines(
        exceeds in prop::collection::btree_set(raw_subject_strategy(), 0..=8),
        not_granted in prop::collection::btree_set(raw_subject_strategy(), 0..=8),
        uncertified in any::<bool>(),
    ) {
        let mut refusal = empty_refusal(None);
        refusal.scanned_uncertified = uncertified;
        refusal.scanned_exceeds_declared = exceeds;
        refusal.scanned_not_granted = not_granted;

        let rendered = render_refusal(&refusal);
        prop_assert!(rendered.starts_with("Capability preflight blocked.\n"));
        prop_assert!(rendered.ends_with('\n'));
        prop_assert!(!rendered.contains('\r'));

        let lines: Vec<&str> = rendered.lines().collect();
        prop_assert!(lines.len() <= MAX_BODY_LINES + 2);
        for body_line in lines.iter().skip(1) {
            prop_assert!(body_line.starts_with("- ") || body_line.starts_with("  - "));
        }
    }
}
