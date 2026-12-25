//! Plain-text explanations of existing preflight results. These functions
//! do not reevaluate capabilities, alter consent or make a run decision.

use std::fmt::{self, Write as _};

use crate::cap_agreement::PreflightRefusal;
use crate::cap_expr::{ShortfallNode, ShortfallReason};
use crate::preflight::{DisagreementKind, PreflightReport, Side};

const MAX_LINES: usize = 128;
const MAX_DEPTH: usize = 12;

struct Report {
    text: String,
    remaining: usize,
    omitted: bool,
}

impl Report {
    fn new(header: &str) -> Self {
        Self {
            text: format!("{header}\n"),
            remaining: MAX_LINES,
            omitted: false,
        }
    }

    fn line(&mut self, depth: usize, content: fmt::Arguments<'_>) -> bool {
        if self.remaining == 0 {
            self.omitted = true;
            return false;
        }
        self.remaining -= 1;
        let _ = writeln!(self.text, "{:indent$}- {content}", "", indent = depth * 2);
        true
    }

    fn finish(mut self) -> String {
        if self.omitted {
            self.text.push_str("- Additional details omitted.\n");
        }
        self.text
    }
}

/// Quote bounded text so an identifier cannot create a new diagnostic line
/// or introduce terminal/formatting controls.
fn label(text: &str) -> String {
    let mut chars = text.chars();
    let mut out = String::from("\"");
    out.extend(chars.by_ref().take(96).flat_map(char::escape_default));
    if chars.next().is_some() {
        out.push('…');
    }
    out.push('"');
    out
}

/// Explain three-way declared/scanned/offered disagreements in text. Advisory
/// rows remain distinguishable from blocking rows; compound disclosure/consent
/// is deliberately separate and not implied by a compatibility verdict.
#[must_use]
pub fn render_compatibility(report: &PreflightReport) -> String {
    let mut out = Report::new(if report.passes() {
        "Capability compatibility passed."
    } else {
        "Capability compatibility blocked."
    });
    let mut ordered: Vec<_> = report.disagreements.iter().collect();
    // Explain the refusal before advisory rows can spend the output budget.
    // Retain the existing deterministic ordering within each group.
    ordered.sort_unstable_by_key(|row| (!row.kind.is_blocking(), *row));
    for item in ordered {
        let subject = label(&item.subject);
        let (kind, guide) = match item.kind {
            DisagreementKind::ScannedExceedsDeclared => (
                "Capability",
                "reached by the scan, absent from the app manifest. Declare it if needed, or remove its use.",
            ),
            DisagreementKind::NotOffered => (
                "Capability",
                match item.present_on {
                    Some(Side::Scanned) => {
                        "reached by the scan, not offered by the platform. Choose a compatible platform or remove its use."
                    }
                    Some(Side::Declared) => {
                        "declared by the app, not offered by the platform. Choose a compatible platform or revise the requirement."
                    }
                    _ => {
                        "needed by the app, not offered by the platform. Choose a compatible platform or revise the requirement."
                    }
                },
            ),
            DisagreementKind::DeclaredNotScanned => (
                "Advisory: capability",
                "declared by the app, not found by the scan. Review whether it is needed.",
            ),
            DisagreementKind::ComponentNotOffered => (
                "Component",
                "required by the app manifest, not offered by the platform. Choose a platform that provides it.",
            ),
            DisagreementKind::ScanUncertified => {
                if !out.line(0, format_args!("Scan could not certify the app manifest. Make capability names statically identifiable and scan again.")) {
                    break;
                }
                continue;
            }
        };
        if !out.line(0, format_args!("{kind} {subject}: {guide}")) {
            break;
        }
    }
    out.finish()
}

/// Explain an existing session refusal. Alternatives keep their original
/// preference/branch order; a refusal is never converted into a grant.
#[must_use]
pub fn render_refusal(refusal: &PreflightRefusal) -> String {
    let mut out = Report::new("Capability preflight blocked.");
    if refusal.scanned_uncertified {
        out.line(0, format_args!("Scan could not certify the app manifest. Make capability names statically identifiable and scan again."));
    }
    for cap in &refusal.scanned_exceeds_declared {
        if !out.line(
            0,
            format_args!("Capability {}: reached by the scan, absent from the app manifest. Declare it if needed, or remove its use.", label(cap)),
        ) {
            return out.finish();
        }
    }
    for cap in &refusal.scanned_not_granted {
        if !out.line(
            0,
            format_args!("Capability {}: reached by the scan, absent from the effective grant. Use an allowed alternative or remove its use.", label(cap)),
        ) {
            return out.finish();
        }
    }
    if let Some(tree) = &refusal.shortfall {
        node(&mut out, tree, 0);
    }
    for entry in &refusal.unsupported_specializations {
        if !out.line(
            0,
            format_args!(
                "Specialization {}: {}",
                label(&entry.id),
                label(&entry.reason)
            ),
        ) {
            break;
        }
        for cap in &entry.missing_capabilities {
            if !out.line(
                1,
                format_args!(
                    "Capability {} is not offered by this platform. Choose a compatible platform.",
                    label(cap)
                ),
            ) {
                return out.finish();
            }
        }
    }
    out.finish()
}

fn node(out: &mut Report, tree: &ShortfallNode, depth: usize) {
    if depth >= MAX_DEPTH {
        out.omitted = true;
        return;
    }
    let (title, branches) = match tree {
        ShortfallNode::Atom {
            cap, param, reason, ..
        } => {
            let (side, remediation) = match reason {
                ShortfallReason::NotOfferedByClient => (
                    "required by app, not offered by client platform",
                    "Choose a client platform that offers it.",
                ),
                ShortfallReason::NotOfferedByHost => (
                    "required by app, outside the host ceiling",
                    "Use a compatible host or revise the requirement.",
                ),
                ShortfallReason::DeniedByUser => (
                    "required by app, denied by user policy",
                    "Review the denial or use an allowed alternative.",
                ),
                ShortfallReason::ParamNarrowingViolation => (
                    "parameter could not be reconciled with host and client limits",
                    "Check the parameter value and the host and client limits.",
                ),
                ShortfallReason::IncompatibleMerge => (
                    "required branches conflict",
                    "Reconcile their parameter requirements.",
                ),
                ShortfallReason::UnknownCapability => (
                    "manifest capability absent from registry",
                    "Correct the manifest name.",
                ),
                ShortfallReason::UnknownParameter | ShortfallReason::InvalidParameterType => (
                    "manifest parameter is not supported in this form",
                    "Correct the manifest parameter.",
                ),
                ShortfallReason::EmptyChoice => (
                    "the app declares no alternatives",
                    "Declare at least one supported alternative.",
                ),
                ShortfallReason::DepthLimitExceeded | ShortfallReason::NodeLimitExceeded => (
                    "the app expression exceeds checker limits",
                    "Simplify the manifest expression.",
                ),
            };
            let subject = if cap.is_empty() {
                "Requirements".to_owned()
            } else if let Some(param) = param {
                format!("Capability {}, parameter {}", label(cap), label(param))
            } else {
                format!("Capability {}", label(cap))
            };
            out.line(depth, format_args!("{subject}: {side}. {remediation}"));
            return;
        }
        ShortfallNode::AllOfFailed { children } => ("Required branches failed:", children),
        ShortfallNode::AnyOfNoneMatched { attempted } => ("No alternative matched:", attempted),
        ShortfallNode::PreferNoneMatched { attempted } => {
            ("No preferred alternative matched:", attempted)
        }
    };
    if out.line(depth, format_args!("{title}")) {
        for child in branches {
            if out.remaining == 0 {
                out.omitted = true;
                break;
            }
            node(out, child, depth + 1);
            if depth + 1 >= MAX_DEPTH {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};

    fn refusal(tree: Option<ShortfallNode>) -> PreflightRefusal {
        PreflightRefusal {
            world_id: "fixture".into(),
            release_digest: "fixture-cut".into(),
            client_platform: "fixture-shell".into(),
            shortfall: tree,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: false,
            scanned_exceeds_declared: Default::default(),
            scanned_not_granted: Default::default(),
        }
    }

    fn atom(cap: &str, reason: ShortfallReason) -> ShortfallNode {
        ShortfallNode::Atom {
            cap: cap.into(),
            param: None,
            reason,
            detail: "internal diagnostic detail".into(),
        }
    }

    #[test]
    fn compatibility_explains_every_three_way_disagreement() {
        let report = preflight(
            &DeclaredSide {
                capabilities: ["fs.read".to_owned()].into(),
                components: ["gpu.core".to_owned()].into(),
            },
            &ScannedSide {
                capabilities: ["time.tick".to_owned()].into(),
                certified: false,
            },
            &OfferedSide::default(),
        );
        assert!(!report.passes());
        let expected = concat!(
            "Capability compatibility blocked.\n",
            "- Scan could not certify the app manifest. Make capability names statically identifiable and scan again.\n",
            "- Capability \"fs.read\": declared by the app, not offered by the platform. Choose a compatible platform or revise the requirement.\n",
            "- Component \"gpu.core\": required by the app manifest, not offered by the platform. Choose a platform that provides it.\n",
            "- Capability \"time.tick\": reached by the scan, absent from the app manifest. Declare it if needed, or remove its use.\n",
            "- Capability \"time.tick\": reached by the scan, not offered by the platform. Choose a compatible platform or remove its use.\n",
            "- Advisory: capability \"fs.read\": declared by the app, not found by the scan. Review whether it is needed.\n",
        );
        assert_eq!(render_compatibility(&report), expected);
        let mut reversed = report;
        reversed.disagreements.reverse();
        assert_eq!(render_compatibility(&reversed), expected);
        assert!(!reversed.passes());
    }

    #[test]
    fn compatibility_advisory_does_not_become_a_refusal() {
        let declared = DeclaredSide {
            capabilities: ["time.tick".to_owned()].into(),
            ..Default::default()
        };
        let offered = OfferedSide {
            capabilities: declared.capabilities.clone(),
            ..Default::default()
        };
        let report = preflight(
            &declared,
            &ScannedSide {
                certified: true,
                ..Default::default()
            },
            &offered,
        );
        assert!(report.passes());
        assert_eq!(
            render_compatibility(&report),
            concat!(
                "Capability compatibility passed.\n",
                "- Advisory: capability \"time.tick\": declared by the app, not found by the scan. Review whether it is needed.\n",
            )
        );
    }

    #[test]
    fn compatibility_keeps_the_blocking_reason_with_a_full_advisory_budget() {
        let capabilities: std::collections::BTreeSet<_> = (0..MAX_LINES + 10)
            .map(|row| format!("advisory-{row:03}"))
            .collect();
        let declared = DeclaredSide {
            capabilities: capabilities.clone(),
            components: ["zz-display".to_owned()].into(),
        };
        let offered = OfferedSide {
            capabilities,
            ..Default::default()
        };
        let report = preflight(
            &declared,
            &ScannedSide {
                certified: true,
                ..Default::default()
            },
            &offered,
        );
        assert!(!report.passes());
        let text = render_compatibility(&report);
        assert_eq!(text.lines().count(), MAX_LINES + 2);
        assert!(
            text.lines()
                .nth(1)
                .is_some_and(|line| line.starts_with("- Component \"zz-display\":"))
        );
        assert!(
            text.lines()
                .nth(2)
                .is_some_and(|line| line.starts_with("- Advisory:"))
        );
        assert!(text.ends_with("- Additional details omitted.\n"));
    }

    #[test]
    fn refusal_keeps_alternatives_ordered_and_untangles_sides() {
        let tree = ShortfallNode::AllOfFailed {
            children: vec![ShortfallNode::PreferNoneMatched {
                attempted: vec![
                    atom("drawing.basic", ShortfallReason::NotOfferedByClient),
                    atom("display.text", ShortfallReason::NotOfferedByHost),
                    atom("web.access", ShortfallReason::ParamNarrowingViolation),
                ],
            }],
        };
        let mut report = refusal(Some(tree));
        report.scanned_uncertified = true;
        report.scanned_exceeds_declared.insert("time.tick".into());
        report.scanned_not_granted.insert("local.cache".into());
        assert_eq!(
            render_refusal(&report),
            concat!(
                "Capability preflight blocked.\n",
                "- Scan could not certify the app manifest. Make capability names statically identifiable and scan again.\n",
                "- Capability \"time.tick\": reached by the scan, absent from the app manifest. Declare it if needed, or remove its use.\n",
                "- Capability \"local.cache\": reached by the scan, absent from the effective grant. Use an allowed alternative or remove its use.\n",
                "- Required branches failed:\n",
                "  - No preferred alternative matched:\n",
                "    - Capability \"drawing.basic\": required by app, not offered by client platform. Choose a client platform that offers it.\n",
                "    - Capability \"display.text\": required by app, outside the host ceiling. Use a compatible host or revise the requirement.\n",
                "    - Capability \"web.access\": parameter could not be reconciled with host and client limits. Check the parameter value and the host and client limits.\n",
            ),
        );
    }

    #[test]
    fn refusal_depth_limit_preserves_later_shallow_alternatives() {
        let nest = |name, layers| {
            let mut branch = atom(name, ShortfallReason::DeniedByUser);
            for _ in 0..layers {
                branch = ShortfallNode::AllOfFailed {
                    children: vec![branch],
                };
            }
            branch
        };
        let tree = ShortfallNode::AnyOfNoneMatched {
            attempted: vec![
                nest("outside.depth", MAX_DEPTH - 1),
                nest("inside.depth", MAX_DEPTH - 2),
                atom("shallow.alternative", ShortfallReason::NotOfferedByHost),
            ],
        };

        let text = render_refusal(&refusal(Some(tree)));
        assert!(!text.contains("outside.depth"));
        assert!(
            matches!(
                (text.find("inside.depth"), text.find("shallow.alternative")),
                (Some(inside), Some(shallow)) if inside < shallow
            ),
            "expected both alternatives in order: {text}"
        );
        assert_eq!(text.matches("- Additional details omitted.").count(), 1);
        assert!(text.ends_with("- Additional details omitted.\n"));
    }

    #[test]
    fn refusal_is_bounded_and_keeps_labels_on_one_line() {
        let tree = ShortfallNode::AnyOfNoneMatched {
            attempted: vec![atom("example\nitem", ShortfallReason::DeniedByUser); MAX_LINES + 10],
        };
        let text = render_refusal(&refusal(Some(tree)));
        assert_eq!(text.lines().count(), MAX_LINES + 2);
        assert!(text.contains("example\\nitem"));
        assert!(!text.contains("example\nitem"));
        assert!(text.ends_with("- Additional details omitted.\n"));
    }
}
