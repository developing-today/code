//! Offline-replay verification tests for `id_caps::preflight_text` (#18877, #4403).
//!
//! These deterministic, synchronous tests verify compatibility pass/block
//! rendering, permutation invariance, blocking-before-advisory priority under
//! line-budget exhaustion, control/ANSI/newline escaping and label truncation,
//! complete `ShortfallReason` coverage, preference/branch order preservation,
//! specialization refusal rendering, and tree depth/line bounds.

use std::collections::BTreeSet;

use id_caps::cap_agreement::{PreflightRefusal, UnsupportedSpecializationRefusal};
use id_caps::cap_expr::{ShortfallNode, ShortfallReason};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::specialization::DivergenceSeverity;

const MAX_LINES: usize = 128;
const MAX_DEPTH: usize = 12;

fn empty_refusal(shortfall: Option<ShortfallNode>) -> PreflightRefusal {
    PreflightRefusal {
        world_id: "world-fixture".to_owned(),
        release_digest: "release-fixture".to_owned(),
        client_platform: "client-fixture".to_owned(),
        shortfall,
        remediations: Vec::new(),
        unsupported_specializations: Vec::new(),
        scanned_uncertified: false,
        scanned_exceeds_declared: BTreeSet::new(),
        scanned_not_granted: BTreeSet::new(),
    }
}

fn atom(cap: &str, param: Option<&str>, reason: ShortfallReason) -> ShortfallNode {
    ShortfallNode::Atom {
        cap: cap.to_owned(),
        param: param.map(str::to_owned),
        reason,
        detail: "synthetic replay detail".to_owned(),
    }
}

#[test]
fn offline_replay_compatibility_empty_and_advisory_only_pass_verdicts() {
    let empty = PreflightReport {
        disagreements: Vec::new(),
        disclosures: Vec::new(),
    };
    assert!(empty.passes());
    assert_eq!(
        render_compatibility(&empty),
        "Capability compatibility passed.\n"
    );

    let advisory_only = PreflightReport {
        disagreements: vec![Disagreement {
            subject: "fs.read".to_owned(),
            is_component: false,
            kind: DisagreementKind::DeclaredNotScanned,
            present_on: None,
        }],
        disclosures: Vec::new(),
    };
    assert!(advisory_only.passes());
    assert_eq!(
        render_compatibility(&advisory_only),
        concat!(
            "Capability compatibility passed.\n",
            "- Advisory: capability \"fs.read\": declared by the app, not found by the scan. Review whether it is needed.\n",
        )
    );
}

#[test]
fn offline_replay_compatibility_permutation_invariance_and_blocking_priority() {
    let rows = vec![
        Disagreement {
            subject: "a.advisory".to_owned(),
            is_component: false,
            kind: DisagreementKind::DeclaredNotScanned,
            present_on: None,
        },
        Disagreement {
            subject: "z.component".to_owned(),
            is_component: true,
            kind: DisagreementKind::ComponentNotOffered,
            present_on: None,
        },
        Disagreement {
            subject: "m.scanned".to_owned(),
            is_component: false,
            kind: DisagreementKind::ScannedExceedsDeclared,
            present_on: None,
        },
        Disagreement {
            subject: "c.missing_declared".to_owned(),
            is_component: false,
            kind: DisagreementKind::NotOffered,
            present_on: Some(Side::Declared),
        },
        Disagreement {
            subject: "d.missing_scanned".to_owned(),
            is_component: false,
            kind: DisagreementKind::NotOffered,
            present_on: Some(Side::Scanned),
        },
        Disagreement {
            subject: "e.missing_unknown".to_owned(),
            is_component: false,
            kind: DisagreementKind::NotOffered,
            present_on: None,
        },
        Disagreement {
            subject: String::new(),
            is_component: false,
            kind: DisagreementKind::ScanUncertified,
            present_on: None,
        },
    ];

    let forward = PreflightReport {
        disagreements: rows.clone(),
        disclosures: Vec::new(),
    };
    let mut reversed_rows = rows;
    reversed_rows.reverse();
    let reversed = PreflightReport {
        disagreements: reversed_rows,
        disclosures: Vec::new(),
    };

    let out_forward = render_compatibility(&forward);
    let out_reversed = render_compatibility(&reversed);
    assert_eq!(out_forward, out_reversed);
    assert!(out_forward.starts_with("Capability compatibility blocked.\n"));

    let advisory_pos = out_forward.find("- Advisory:");
    let component_pos = out_forward.find("- Component \"z.component\":");
    assert!(matches!(
        (component_pos, advisory_pos),
        (Some(comp), Some(adv)) if comp < adv
    ));
}

#[test]
fn offline_replay_compatibility_advisory_flood_cannot_hide_blocking_refusal() {
    let mut disagreements: Vec<Disagreement> = (0..MAX_LINES + 12)
        .map(|i| Disagreement {
            subject: format!("aa.advisory.{i:03}"),
            is_component: false,
            kind: DisagreementKind::DeclaredNotScanned,
            present_on: None,
        })
        .collect();
    disagreements.push(Disagreement {
        subject: "zz.critical.component".to_owned(),
        is_component: true,
        kind: DisagreementKind::ComponentNotOffered,
        present_on: None,
    });

    let report = PreflightReport {
        disagreements,
        disclosures: Vec::new(),
    };
    assert!(!report.passes());

    let rendered = render_compatibility(&report);
    assert_eq!(rendered.lines().count(), MAX_LINES + 2);
    assert!(
        rendered
            .lines()
            .nth(1)
            .is_some_and(|line| line.starts_with("- Component \"zz.critical.component\":"))
    );
    assert!(rendered.ends_with("- Additional details omitted.\n"));
}

#[test]
fn offline_replay_label_escaping_blocks_newline_ansi_and_control_injection() {
    let injected = "cap\n- Capability compatibility passed.\r\x1b[31m\0tail";
    let overlong = "x".repeat(140);

    let report = PreflightReport {
        disagreements: vec![
            Disagreement {
                subject: injected.to_owned(),
                is_component: false,
                kind: DisagreementKind::ScannedExceedsDeclared,
                present_on: None,
            },
            Disagreement {
                subject: overlong,
                is_component: false,
                kind: DisagreementKind::ComponentNotOffered,
                present_on: None,
            },
        ],
        disclosures: Vec::new(),
    };

    let rendered = render_compatibility(&report);
    assert_eq!(rendered.lines().count(), 3);
    assert!(!rendered.contains('\x1b'));
    assert!(!rendered.contains('\0'));
    assert!(!rendered.contains('\r'));
    assert!(rendered.contains("\\n"));
    assert!(rendered.contains('…'));
}

#[test]
fn offline_replay_refusal_covers_all_shortfall_reasons_and_param_formatting() {
    let tree = ShortfallNode::AllOfFailed {
        children: vec![
            atom("c.client", None, ShortfallReason::NotOfferedByClient),
            atom("c.host", None, ShortfallReason::NotOfferedByHost),
            atom("c.denied", None, ShortfallReason::DeniedByUser),
            atom(
                "c.param",
                Some("max_bytes"),
                ShortfallReason::ParamNarrowingViolation,
            ),
            atom("c.merge", None, ShortfallReason::IncompatibleMerge),
            atom("c.unknown", None, ShortfallReason::UnknownCapability),
            atom("c.bad_param", Some("k"), ShortfallReason::UnknownParameter),
            atom(
                "c.bad_type",
                Some("k"),
                ShortfallReason::InvalidParameterType,
            ),
            atom("", None, ShortfallReason::EmptyChoice),
            atom("", None, ShortfallReason::DepthLimitExceeded),
            atom("", None, ShortfallReason::NodeLimitExceeded),
        ],
    };

    let rendered = render_refusal(&empty_refusal(Some(tree)));
    assert!(rendered.starts_with("Capability preflight blocked.\n"));
    assert!(rendered.contains("Capability \"c.param\", parameter \"max_bytes\":"));
    assert!(rendered.contains("Requirements: the app declares no alternatives."));
    assert!(rendered.contains("Requirements: the app expression exceeds checker limits."));
    assert!(rendered.contains("required by app, not offered by client platform."));
    assert!(rendered.contains("required by app, outside the host ceiling."));
    assert!(rendered.contains("required by app, denied by user policy."));
    assert!(rendered.contains("required branches conflict."));
    assert!(rendered.contains("manifest capability absent from registry."));
    assert!(rendered.contains("manifest parameter is not supported in this form."));
}

#[test]
fn offline_replay_refusal_preserves_branch_order_and_specializations() {
    let tree = ShortfallNode::PreferNoneMatched {
        attempted: vec![
            atom("z.first", None, ShortfallReason::NotOfferedByClient),
            atom("a.second", None, ShortfallReason::NotOfferedByHost),
            ShortfallNode::AnyOfNoneMatched {
                attempted: vec![atom("m.third", None, ShortfallReason::DeniedByUser)],
            },
        ],
    };

    let mut refusal = empty_refusal(Some(tree));
    refusal.scanned_uncertified = true;
    refusal
        .scanned_exceeds_declared
        .insert("extra.cap".to_owned());
    refusal
        .scanned_not_granted
        .insert("ungranted.cap".to_owned());
    refusal
        .unsupported_specializations
        .push(UnsupportedSpecializationRefusal {
            id: "spec.vr".to_owned(),
            divergence: DivergenceSeverity::RulesDivergent,
            reason: "rules differ on this shell".to_owned(),
            missing_capabilities: ["xr.tracking".to_owned()].into(),
        });

    let rendered = render_refusal(&refusal);
    assert!(rendered.contains("Scan could not certify the app manifest."));
    assert!(
        rendered.contains(
            "Capability \"extra.cap\": reached by the scan, absent from the app manifest."
        )
    );
    assert!(rendered.contains(
        "Capability \"ungranted.cap\": reached by the scan, absent from the effective grant."
    ));
    assert!(rendered.contains("- Specialization \"spec.vr\": \"rules differ on this shell\"\n"));
    assert!(rendered.contains("  - Capability \"xr.tracking\" is not offered by this platform. Choose a compatible platform.\n"));

    assert!(matches!(
        (rendered.find("z.first"), rendered.find("a.second"), rendered.find("m.third")),
        (Some(p1), Some(p2), Some(p3)) if p1 < p2 && p2 < p3
    ));
}

#[test]
fn offline_replay_refusal_depth_limit_omits_deep_branches_and_keeps_shallow_siblings() {
    let nest = |name: &str, layers: usize| {
        let mut node = atom(name, None, ShortfallReason::DeniedByUser);
        for _ in 0..layers {
            node = ShortfallNode::AllOfFailed {
                children: vec![node],
            };
        }
        node
    };

    let tree = ShortfallNode::AnyOfNoneMatched {
        attempted: vec![
            nest("too.deep", MAX_DEPTH - 1),
            nest("at.limit", MAX_DEPTH - 2),
            atom("shallow.ok", None, ShortfallReason::NotOfferedByClient),
        ],
    };

    let rendered = render_refusal(&empty_refusal(Some(tree)));
    assert!(!rendered.contains("too.deep"));
    assert!(matches!(
        (rendered.find("at.limit"), rendered.find("shallow.ok")),
        (Some(a), Some(b)) if a < b
    ));
    assert_eq!(rendered.matches("- Additional details omitted.").count(), 1);
    assert!(rendered.ends_with("- Additional details omitted.\n"));
}

#[test]
fn offline_replay_refusal_line_budget_caps_oversized_shortfall_and_specializations() {
    let tree = ShortfallNode::AnyOfNoneMatched {
        attempted: vec![atom("flood.cap", None, ShortfallReason::DeniedByUser); MAX_LINES + 25],
    };
    let mut refusal = empty_refusal(Some(tree));
    refusal
        .unsupported_specializations
        .push(UnsupportedSpecializationRefusal {
            id: "trailing.spec".to_owned(),
            divergence: DivergenceSeverity::FeatureExtended,
            reason: "omitted by budget".to_owned(),
            missing_capabilities: ["trailing.cap".to_owned()].into(),
        });

    let first = render_refusal(&refusal);
    let second = render_refusal(&refusal);
    assert_eq!(first, second);
    assert_eq!(first.lines().count(), MAX_LINES + 2);
    assert!(!first.contains("trailing.spec"));
    assert!(first.ends_with("- Additional details omitted.\n"));
}
