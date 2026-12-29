//! Reusable Platform Conformance Kit runner and deterministic fixture corpus
//! (`IDEA-0452` / `IDEA-0529` / `IDEA-0539`).
//!
//! Evaluates any [`PlatformDeclaration`] against the core capability-honesty
//! (`C1`), specialization-honesty (`C3`), `CapExpr` pre-flight oracle (`C4`),
//! and declaration-matrix conformance checks, producing a JSON-serializable
//! [`ConformanceReport`].

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::cap_agreement::{
    ApprovalDecision, ConsentTrigger, SessionCapabilityAgreement, SilentNarrowingPolicy,
    evaluate_approval_policy, remediate_shortfall,
};
use crate::cap_expr::{
    CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome, OptionalClause, ParamVal,
    ShortfallNode, ShortfallReason, evaluate_requirements,
};
use crate::ceiling_audit::{CeilingAuditFinding, audit_registry_with_purity_ceiling};
use crate::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, PinnedPurityEnvelope,
    SlotCompositionSpec, check_cross_boundary_call, evaluate_dual_vector,
    evaluate_purity_regression_gate, evaluate_workspace_purity,
};
use crate::platform_declaration::{PlatformDeclaration, validate_platform_declaration};
use crate::preflight::{ScannedSide, preflight_with_expr};
use crate::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, ParityDriftFinding,
    ParityDriftSeverity, SPECIALIZATION_SCHEMA_VERSION, SpecializationEntry, SpecializationError,
    SpecializationKind, SpecializationManifest, detect_upgrade_parity_drift,
    evaluate_specializations, validate_specializations,
};
use crate::world_caps::{ProviderRegistry, PurityLevel};

/// Conformance suite family (Track D §8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConformanceSuite {
    /// C1: Capability honesty, fail-closed unknown/wildcard checks, and embed isolation.
    C1CapabilityHonesty,
    /// C3: Specialization declaration validation, contradiction gating, and parity partitioning.
    C3SpecializationHonesty,
    /// C4: `CapExpr` pre-flight oracle, narrowing rules, and deterministic agreement digests.
    C4PreflightExpressionOracle,
    /// Platform declaration v1 integrity and capability catalog membership.
    DeclarationMatrix,
}

/// Outcome of one conformance test case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConformanceCaseResult {
    /// Stable dotted case identifier (e.g. `"c1.wildcard_fail_closed"`).
    pub id: String,
    /// Conformance suite family this case belongs to.
    pub suite: ConformanceSuite,
    /// True iff all assertions in this case passed.
    pub passed: bool,
    /// Concise diagnostic or confirmation summary.
    pub detail: String,
}

/// Aggregated conformance report for one [`PlatformDeclaration`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConformanceReport {
    /// Platform name from the evaluated declaration.
    pub platform: String,
    /// Total cases executed.
    pub total: usize,
    /// Number of cases that passed.
    pub passed: usize,
    /// Number of cases that failed.
    pub failed: usize,
    /// Individual case outcomes in deterministic order.
    pub results: Vec<ConformanceCaseResult>,
}

impl ConformanceReport {
    /// True only for a nonempty report whose counts agree with all passing case results.
    #[must_use]
    pub const fn all_passed(&self) -> bool {
        let rows = self.results.as_slice();
        if self.total == 0
            || self.failed != 0
            || self.passed != self.total
            || rows.len() != self.total
        {
            return false;
        }
        let mut index = 0;
        while index < rows.len() {
            if !rows[index].passed {
                return false;
            }
            index += 1;
        }
        true
    }

    /// True only if this passing report covers the caller's independently
    /// declared matrix exactly once, with no missing, duplicate, or extra cases.
    ///
    /// The matrix is a list of (suite, stable case ID) pairs. Order is not
    /// significant. This is a coverage check, not a report signature check.
    #[must_use]
    pub fn passes_exact_cases(&self, expected: &[(ConformanceSuite, &str)]) -> bool {
        if !self.all_passed()
            || expected.len() != self.total
            || expected.iter().any(|(_, id)| id.is_empty())
        {
            return false;
        }
        let expected: BTreeSet<_> = expected.iter().copied().collect();
        let executed: BTreeSet<_> = self
            .results
            .iter()
            .map(|row| (row.suite, row.id.as_str()))
            .collect();
        expected.len() == self.total && executed.len() == self.total && expected == executed
    }

    /// Filter case results belonging to a specific [`ConformanceSuite`].
    #[must_use]
    pub fn by_suite(&self, suite: ConformanceSuite) -> Vec<&ConformanceCaseResult> {
        self.results.iter().filter(|r| r.suite == suite).collect()
    }
}

fn record(
    results: &mut Vec<ConformanceCaseResult>,
    id: &str,
    suite: ConformanceSuite,
    passed: bool,
    detail: impl Into<String>,
) {
    results.push(ConformanceCaseResult {
        id: id.to_owned(),
        suite,
        passed,
        detail: detail.into(),
    });
}

/// Run the core deterministic Platform Conformance Kit (`DeclarationMatrix` + C1 +
/// C3 + C4) against `declaration` and `registry`.
#[must_use]
pub fn run_core_conformance_kit(
    declaration: &PlatformDeclaration,
    registry: &ProviderRegistry,
) -> ConformanceReport {
    let mut results = Vec::new();
    run_declaration_matrix(declaration, registry, &mut results);
    run_c1_capability_honesty(registry, &mut results);
    run_c3_specialization_honesty(declaration, registry, &mut results);
    run_c4_preflight_oracle(declaration, registry, &mut results);

    let total = results.len();
    let passed = results.iter().filter(|r| r.passed).count();
    let failed = total.saturating_sub(passed);
    ConformanceReport {
        platform: declaration.platform.clone(),
        total,
        passed,
        failed,
        results,
    }
}

fn run_declaration_matrix(
    declaration: &PlatformDeclaration,
    registry: &ProviderRegistry,
    results: &mut Vec<ConformanceCaseResult>,
) {
    let valid = validate_platform_declaration(declaration, None);
    record(
        results,
        "decl.valid_v1",
        ConformanceSuite::DeclarationMatrix,
        valid.is_ok(),
        match valid {
            Ok(()) => "declaration passes v1 validation".to_owned(),
            Err(err) => format!("validation refused: {err:?}"),
        },
    );

    let d1 = declaration.digest();
    let d2 = declaration.digest();
    let digest_ok = d1 == d2 && d1.len() == 64 && d1.bytes().all(|b| b.is_ascii_hexdigit());
    record(
        results,
        "decl.digest_deterministic",
        ConformanceSuite::DeclarationMatrix,
        digest_ok,
        if digest_ok {
            "SHA-256 digest is deterministic 64-char hex".to_owned()
        } else {
            format!("unexpected digest `{d1}`")
        },
    );

    let unregistered: Vec<&str> = declaration
        .offered_capabilities
        .iter()
        .map(String::as_str)
        .filter(|cap| registry.get(cap).is_none())
        .collect();
    record(
        results,
        "decl.offered_caps_registered",
        ConformanceSuite::DeclarationMatrix,
        unregistered.is_empty(),
        if unregistered.is_empty() {
            format!(
                "all {} offered capabilities exist in registry",
                declaration.offered_capabilities.len()
            )
        } else {
            format!("unregistered capabilities: {}", unregistered.join(", "))
        },
    );
}

fn run_c1_capability_honesty(
    registry: &ProviderRegistry,
    results: &mut Vec<ConformanceCaseResult>,
) {
    let poisoned_offers = CapOfferSet::from_names(["*", "<unknown>", "RegistryProbe"]);
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry,
        host_ceiling: &poisoned_offers,
        client_offers: &poisoned_offers,
        user_denied: &denied,
        release_digest: "conformance-c1",
    };

    for (case_id, bad_cap) in [
        ("c1.wildcard_fail_closed", "*"),
        ("c1.unknown_marker_fail_closed", "<unknown>"),
        ("c1.test_probe_fail_closed", "RegistryProbe"),
    ] {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom(bad_cap),
            optional: vec![],
        };
        let failed_closed = matches!(
            evaluate_requirements(&doc, &ctx),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::UnknownCapability,
                    ..
                }
            }
        );
        record(
            results,
            case_id,
            ConformanceSuite::C1CapabilityHonesty,
            failed_closed,
            if failed_closed {
                format!("`{bad_cap}` failed closed with UnknownCapability")
            } else {
                format!("`{bad_cap}` was not rejected as UnknownCapability")
            },
        );
    }

    let embed_call =
        check_cross_boundary_call(CompositionMode::Embed, "layout-host", "child-app", "kv.get");
    let embed_blocked = matches!(
        embed_call,
        Err(ref refusal) if refusal.code == ISOLATION_BOUNDARY_VIOLATION
    );
    record(
        results,
        "c1.embed_isolation_refusal",
        ConformanceSuite::C1CapabilityHonesty,
        embed_blocked,
        if embed_blocked {
            "Embed cross-boundary call refused with isolation_boundary_violation".to_owned()
        } else {
            "Embed cross-boundary call was not refused".to_owned()
        },
    );

    let fetch_offers = CapOfferSet::new().with_param(
        "http.fetch",
        "allow",
        ParamVal::StrList(vec!["api.example.com".to_owned()]),
    );
    let fetch_ctx = EvalContext {
        registry,
        host_ceiling: &fetch_offers,
        client_offers: &fetch_offers,
        user_denied: &denied,
        release_digest: "conformance-c1-http",
    };
    let all_probes_rejected = [
        "*.example.com",
        "https://api.example.com",
        "user:pass@api.example.com",
        "evil.example.com",
    ]
    .into_iter()
    .all(|probe| {
        let mut params = BTreeMap::new();
        params.insert(
            "allow".to_owned(),
            ParamVal::StrList(vec![probe.to_owned()]),
        );
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("http.fetch", params),
            optional: vec![],
        };
        !evaluate_requirements(&doc, &fetch_ctx).is_satisfied()
    });
    record(
        results,
        "c1.http_fetch_host_probes",
        ConformanceSuite::C1CapabilityHonesty,
        all_probes_rejected,
        if all_probes_rejected {
            "http.fetch refused wildcard, scheme, userinfo, and unlisted host probes".to_owned()
        } else {
            "at least one http.fetch negative host probe passed unexpectedly".to_owned()
        },
    );

    let pure_parent = CapabilityProfile::from_names(
        registry,
        &["Screen".to_owned(), "layout.self".to_owned()]
            .into_iter()
            .collect(),
    );
    let fetch_child =
        CapabilityProfile::from_names(registry, &BTreeSet::from(["http.fetch".to_owned()]));
    let clean_embed = evaluate_dual_vector(
        CompositionMode::Embed,
        &pure_parent,
        &fetch_child,
        &BTreeSet::new(),
        registry,
    );
    let breached_embed = evaluate_dual_vector(
        CompositionMode::Embed,
        &pure_parent,
        &fetch_child,
        &BTreeSet::from(["shared-bus".to_owned()]),
        registry,
    );
    let dual_ok = clean_embed.self_level == PurityLevel::L1Pure
        && clean_embed.envelope_level == PurityLevel::L5FetchImpure
        && clean_embed.breaches.is_empty()
        && !clean_embed.escalated_to_integrate
        && breached_embed.escalated_to_integrate
        && breached_embed.self_level == PurityLevel::L5FetchImpure
        && breached_embed.envelope_level == PurityLevel::L5FetchImpure;
    record(
        results,
        "c1.dual_vector_embed_isolation",
        ConformanceSuite::C1CapabilityHonesty,
        dual_ok,
        if dual_ok {
            "dual-vector Embed preserved (L1Pure, L5FetchImpure) and escalated on B1 breach"
                .to_owned()
        } else {
            "dual-vector Embed invariant or B1 escalation check failed".to_owned()
        },
    );

    // IDEA-0653: Purity regression gate catches slot escalation & Embed -> Integrate.
    let pure_slot = SlotCompositionSpec {
        slot_id: "pane-1".to_owned(),
        app_id: "notes".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: pure_parent.clone(),
        shared_writable_channels: BTreeSet::new(),
    };
    let baseline_env = evaluate_workspace_purity(&pure_parent, &[pure_slot], registry);
    let pinned = PinnedPurityEnvelope::from_workspace(&baseline_env, false);
    let escalated_slot = SlotCompositionSpec {
        slot_id: "pane-1".to_owned(),
        app_id: "notes".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: fetch_child.clone(),
        shared_writable_channels: BTreeSet::new(),
    };
    let verdict_esc =
        evaluate_purity_regression_gate(&pinned, &pure_parent, &[escalated_slot], registry);
    let integrated_slot = SlotCompositionSpec {
        slot_id: "pane-1".to_owned(),
        app_id: "notes".to_owned(),
        mode: CompositionMode::Integrate,
        child_profile: fetch_child,
        shared_writable_channels: BTreeSet::new(),
    };
    let verdict_int =
        evaluate_purity_regression_gate(&pinned, &pure_parent, &[integrated_slot], registry);
    let gate_ok = !verdict_esc.passed
        && verdict_esc.requires_confirmation
        && verdict_esc.observed.self_level == PurityLevel::L1Pure
        && verdict_esc.observed.envelope_level == PurityLevel::L5FetchImpure
        && !verdict_int.passed
        && verdict_int.observed.self_level == PurityLevel::L5FetchImpure;
    record(
        results,
        "c1.purity_regression_gate_blocks_escalation",
        ConformanceSuite::C1CapabilityHonesty,
        gate_ok,
        if gate_ok {
            "purity regression gate blocked slot L5 escalation and Embed->Integrate upgrade"
                .to_owned()
        } else {
            "purity regression gate failed to catch slot escalation".to_owned()
        },
    );

    // IDEA-0615: ceiling_audit purity ceiling flags UnscopedImpure in default ceiling.
    let purity_audit = audit_registry_with_purity_ceiling(registry, PurityLevel::L4GraphContained);
    let has_unscoped_default = registry.entries().iter().any(|m| {
        m.default_ceiling == crate::world_caps::DefaultCeiling::Included
            && m.min_purity_level() == PurityLevel::UnscopedImpure
    });
    let flagged_unscoped = purity_audit.purity_findings().any(|f| {
        matches!(
            f,
            CeilingAuditFinding::UnscopedImpureInDefaultCeiling { .. }
        )
    });
    let ceiling_ok = has_unscoped_default == flagged_unscoped;
    record(
        results,
        "c1.ceiling_audit_flags_unscoped_default",
        ConformanceSuite::C1CapabilityHonesty,
        ceiling_ok,
        if ceiling_ok {
            "ceiling_audit purity check matched UnscopedImpure default-ceiling entries".to_owned()
        } else {
            "ceiling_audit failed to flag UnscopedImpure default-ceiling entry".to_owned()
        },
    );
}

fn run_c3_specialization_honesty(
    declaration: &PlatformDeclaration,
    registry: &ProviderRegistry,
    results: &mut Vec<ConformanceCaseResult>,
) {
    let contradictory = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![SpecializationEntry {
            id: "bad-rules".to_owned(),
            platform: declaration.platform.clone(),
            kind: SpecializationKind::NativeEngineHook,
            divergence: DivergenceSeverity::RulesDivergent,
            summary: "Contradicts identical-rules.".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Different outcome.".to_owned(),
            requires_capabilities: vec![],
            params: BTreeMap::new(),
        }],
    };
    let rejected = matches!(
        validate_specializations(&contradictory, None, registry),
        Err(SpecializationError::EquivalenceContradiction { .. })
    );
    record(
        results,
        "c3.identical_rules_contradiction_rejected",
        ConformanceSuite::C3SpecializationHonesty,
        rejected,
        if rejected {
            "identical-rules contradiction rejected".to_owned()
        } else {
            "identical-rules contradiction was not rejected".to_owned()
        },
    );

    let divergent = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::PlatformDivergent,
        entries: vec![SpecializationEntry {
            id: "divergent-entry".to_owned(),
            platform: declaration.platform.clone(),
            kind: SpecializationKind::NativeEngineHook,
            divergence: DivergenceSeverity::RulesDivergent,
            summary: "Changes rules.".to_owned(),
            affects_other_platforms: true,
            other_platform_behavior: "Fallback rules.".to_owned(),
            requires_capabilities: vec![],
            params: BTreeMap::new(),
        }],
    };
    let div_pf = evaluate_specializations(&divergent, &declaration.platform, &BTreeSet::new());
    let interstitial_ok = div_pf.requires_blocking_interstitial && !div_pf.passes();
    record(
        results,
        "c3.rules_divergent_interstitial",
        ConformanceSuite::C3SpecializationHonesty,
        interstitial_ok,
        if interstitial_ok {
            "rules-divergent specialization triggered blocking interstitial".to_owned()
        } else {
            "rules-divergent specialization failed to require blocking interstitial".to_owned()
        },
    );

    let other_platform_name = if declaration.platform == "other-platform" {
        "alternate-platform"
    } else {
        "other-platform"
    };
    let honest = SpecializationManifest {
        schema_version: SPECIALIZATION_SCHEMA_VERSION,
        portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
        default_equivalence: EquivalenceMode::IdenticalRules,
        entries: vec![
            SpecializationEntry {
                id: "here-cosmetic".to_owned(),
                platform: declaration.platform.clone(),
                kind: SpecializationKind::TerminalKeybindings,
                divergence: DivergenceSeverity::ErgonomicEnhanced,
                summary: "Adds extra hotkeys.".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "Uses standard buttons.".to_owned(),
                requires_capabilities: vec![],
                params: BTreeMap::new(),
            },
            SpecializationEntry {
                id: "elsewhere-css".to_owned(),
                platform: other_platform_name.to_owned(),
                kind: SpecializationKind::RawCss,
                divergence: DivergenceSeverity::CosmeticOnly,
                summary: "Custom CSS theme.".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "Uses default palette.".to_owned(),
                requires_capabilities: vec![],
                params: BTreeMap::new(),
            },
        ],
    };
    let valid_honest = validate_specializations(&honest, None, registry).is_ok();
    let pf = evaluate_specializations(&honest, &declaration.platform, &BTreeSet::new());
    let partition_ok = valid_honest
        && pf.passes()
        && pf.identical_core_rules
        && pf.active_here.len() == 1
        && pf.active_here[0].id == "here-cosmetic"
        && pf.other_platforms.len() == 1
        && pf.other_platforms[0].id == "elsewhere-css";
    record(
        results,
        "c3.parity_partition_honest",
        ConformanceSuite::C3SpecializationHonesty,
        partition_ok,
        if partition_ok {
            "active_here and other_platforms partitioned honestly".to_owned()
        } else {
            "specialization parity partition failed".to_owned()
        },
    );

    // IDEA-0652: epoch-to-epoch parity drift detects dropped required capability & epoch regression.
    let drift_ok = declaration.offered_capabilities.first().is_none_or(|cap| {
        let cap_manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![SpecializationEntry {
                id: "cap-bound-spec".to_owned(),
                platform: declaration.platform.clone(),
                kind: SpecializationKind::TerminalKeybindings,
                divergence: DivergenceSeverity::FeatureExtended,
                summary: "Uses platform capability.".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "Graceful fallback.".to_owned(),
                requires_capabilities: vec![cap.clone()],
                params: BTreeMap::new(),
            }],
        };
        let mut upgraded = declaration.clone();
        upgraded.epoch = declaration.epoch.saturating_add(1);
        upgraded.offered_capabilities.retain(|c| c != cap);

        let drop_report =
            detect_upgrade_parity_drift(&cap_manifest, declaration, &cap_manifest, &upgraded);
        let dropped_found = drop_report.has_regressions()
            && drop_report.findings.iter().any(|f| {
                matches!(
                    f,
                    ParityDriftFinding::ActiveCapabilityDropped {
                        entry_id,
                        dropped_capabilities,
                        broke_passing_preflight: true,
                    } if entry_id == "cap-bound-spec" && dropped_capabilities.contains(cap)
                )
            });

        let mut regressed = declaration.clone();
        regressed.epoch = declaration.epoch.saturating_sub(1);
        let epoch_ok = if declaration.epoch > 0 {
            let reg_report =
                detect_upgrade_parity_drift(&cap_manifest, declaration, &cap_manifest, &regressed);
            reg_report.highest_severity == ParityDriftSeverity::Blocking
                && reg_report
                    .findings
                    .iter()
                    .any(|f| matches!(f, ParityDriftFinding::EpochRegression { .. }))
        } else {
            let reg_report =
                detect_upgrade_parity_drift(&cap_manifest, &upgraded, &cap_manifest, declaration);
            reg_report.highest_severity == ParityDriftSeverity::Blocking
                && reg_report
                    .findings
                    .iter()
                    .any(|f| matches!(f, ParityDriftFinding::EpochRegression { .. }))
        };

        dropped_found && epoch_ok
    });
    record(
        results,
        "c3.parity_drift_detects_capability_drop_and_epoch_regression",
        ConformanceSuite::C3SpecializationHonesty,
        drift_ok,
        if drift_ok {
            "parity-drift detector flagged dropped capability and epoch regression".to_owned()
        } else {
            "parity-drift detector missed capability drop or epoch regression".to_owned()
        },
    );
}

fn run_c4_preflight_oracle(
    declaration: &PlatformDeclaration,
    registry: &ProviderRegistry,
    results: &mut Vec<ConformanceCaseResult>,
) {
    let client_offers = CapOfferSet::from(declaration);
    let all_host_offers = CapOfferSet::from_owned_names(registry.catalog_names());
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry,
        host_ceiling: &all_host_offers,
        client_offers: &client_offers,
        user_denied: &denied,
        release_digest: "conformance-c4",
    };

    // 1. Empty AllOf([]) trivially satisfied.
    let pure_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    };
    let pure_ok = evaluate_requirements(&pure_doc, &ctx).is_satisfied();
    record(
        results,
        "c4.pure_app_empty_all_of",
        ConformanceSuite::C4PreflightExpressionOracle,
        pure_ok,
        if pure_ok {
            "empty all_of([]) satisfied".to_owned()
        } else {
            "empty all_of([]) unexpectedly failed".to_owned()
        },
    );

    // 2. Empty AnyOf([]) / Prefer([]) fail closed.
    let empty_any = evaluate_requirements(
        &CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AnyOf(vec![]),
            optional: vec![],
        },
        &ctx,
    );
    let empty_pref = evaluate_requirements(
        &CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Prefer(vec![]),
            optional: vec![],
        },
        &ctx,
    );
    let empty_choices_ok = !empty_any.is_satisfied() && !empty_pref.is_satisfied();
    record(
        results,
        "c4.empty_choice_fail_closed",
        ConformanceSuite::C4PreflightExpressionOracle,
        empty_choices_ok,
        if empty_choices_ok {
            "empty any_of([]) and prefer([]) failed closed".to_owned()
        } else {
            "an empty choice combinator was unexpectedly satisfied".to_owned()
        },
    );

    // 3. Every offered capability satisfies a single-atom expression.
    let all_offered_ok = declaration.offered_capabilities.iter().all(|cap| {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom(cap.as_str()),
            optional: vec![],
        };
        evaluate_requirements(&doc, &ctx).is_satisfied()
    });
    record(
        results,
        "c4.offered_cap_satisfaction",
        ConformanceSuite::C4PreflightExpressionOracle,
        all_offered_ok,
        if all_offered_ok {
            "all declaration-offered capabilities satisfied".to_owned()
        } else {
            "at least one declaration-offered capability failed evaluation".to_owned()
        },
    );

    // 4. Unoffered registered capability fails with NotOfferedByClient.
    let unoffered = registry
        .ordered_names()
        .into_iter()
        .find(|name| *name != "RegistryProbe" && !client_offers.contains(name));
    let unoffered_ok = unoffered.is_none_or(|cap| {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom(cap),
            optional: vec![],
        };
        matches!(
            evaluate_requirements(&doc, &ctx),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::NotOfferedByClient,
                    ..
                }
            }
        )
    });
    record(
        results,
        "c4.unoffered_cap_refused",
        ConformanceSuite::C4PreflightExpressionOracle,
        unoffered_ok,
        if unoffered_ok {
            "unoffered registered capability refused with NotOfferedByClient".to_owned()
        } else {
            "unoffered registered capability was not refused properly".to_owned()
        },
    );

    // 5. User denial overrides offered capability.
    let deny_ok = declaration
        .offered_capabilities
        .first()
        .is_none_or(|first| {
            let user_denied = BTreeSet::from([first.clone()]);
            let deny_ctx = EvalContext {
                registry,
                host_ceiling: &all_host_offers,
                client_offers: &client_offers,
                user_denied: &user_denied,
                release_digest: "conformance-c4-deny",
            };
            let doc = CapRequirementsDoc {
                schema_version: 1,
                required: CapExpr::atom(first.as_str()),
                optional: vec![],
            };
            matches!(
                evaluate_requirements(&doc, &deny_ctx),
                EvalOutcome::Unsatisfied {
                    shortfall: ShortfallNode::Atom {
                        reason: ShortfallReason::DeniedByUser,
                        ..
                    }
                }
            )
        });
    record(
        results,
        "c4.user_denial_overrides_offer",
        ConformanceSuite::C4PreflightExpressionOracle,
        deny_ok,
        if deny_ok {
            "user policy denial overrode offered capability".to_owned()
        } else {
            "user policy denial did not block offered capability".to_owned()
        },
    );

    // 6. AnyOf lowest-disclosure-risk selection & Prefer left-to-right order.
    let synth_offers = CapOfferSet::from_names(["http.fetch", "kv.get", "Screen"]);
    let synth_ctx = EvalContext {
        registry,
        host_ceiling: &synth_offers,
        client_offers: &synth_offers,
        user_denied: &denied,
        release_digest: "conformance-c4-order",
    };
    let any_out = evaluate_requirements(
        &CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::AnyOf(vec![CapExpr::atom("http.fetch"), CapExpr::atom("Screen")]),
            optional: vec![],
        },
        &synth_ctx,
    );
    let any_ok = matches!(
        any_out,
        EvalOutcome::Satisfied { ref granted, .. } if granted.contains_key("Screen") && granted.len() == 1
    );
    record(
        results,
        "c4.any_of_lowest_disclosure_risk",
        ConformanceSuite::C4PreflightExpressionOracle,
        any_ok,
        if any_ok {
            "any_of picked lowest-disclosure-risk branch (Screen)".to_owned()
        } else {
            "any_of did not pick lowest-disclosure-risk branch".to_owned()
        },
    );

    let pref_out = evaluate_requirements(
        &CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::Prefer(vec![CapExpr::atom("kv.get"), CapExpr::atom("Screen")]),
            optional: vec![],
        },
        &synth_ctx,
    );
    let pref_ok = matches!(
        pref_out,
        EvalOutcome::Satisfied { ref granted, .. } if granted.contains_key("kv.get") && granted.len() == 1
    );
    record(
        results,
        "c4.prefer_left_to_right",
        ConformanceSuite::C4PreflightExpressionOracle,
        pref_ok,
        if pref_ok {
            "prefer selected first satisfiable branch (kv.get)".to_owned()
        } else {
            "prefer violated left-to-right order".to_owned()
        },
    );

    // A screen-only client still runs the app without optional preferences.
    const PREFS_NOTE: &str = "Preferences are unavailable on this client.";
    let screen_only_offers = CapOfferSet::from_names(["Screen"]);
    let screen_only_ctx = EvalContext {
        registry,
        host_ceiling: &synth_offers,
        client_offers: &screen_only_offers,
        user_denied: &denied,
        release_digest: "conformance-c4-optional",
    };
    let optional_prefs = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("Screen"),
        optional: vec![OptionalClause {
            id: "preferences".to_owned(),
            expr: CapExpr::atom("kv.get"),
            degrade_note: Some(PREFS_NOTE.to_owned()),
        }],
    };
    let reduced = evaluate_requirements(&optional_prefs, &screen_only_ctx);
    let complete = evaluate_requirements(&optional_prefs, &synth_ctx);
    let reduced_ok = reduced.is_degraded()
        && matches!(
            &reduced,
            EvalOutcome::Satisfied { granted, optional_status, .. }
                if granted.len() == 1 && granted.contains_key("Screen")
                    && matches!(optional_status.as_slice(), [row]
                        if row.id == "preferences" && !row.granted && row.grants.is_empty()
                            && row.degrade_note.as_deref() == Some(PREFS_NOTE)
                            && matches!(row.shortfall.as_ref(), Some(ShortfallNode::Atom {
                                reason: ShortfallReason::NotOfferedByClient, ..
                            })))
        );
    let complete_ok = !complete.is_degraded()
        && matches!(
            &complete,
            EvalOutcome::Satisfied { granted, optional_status, .. }
                if granted.len() == 2 && granted.contains_key("Screen")
                    && granted.contains_key("kv.get")
                    && matches!(optional_status.as_slice(), [row]
                        if row.id == "preferences" && row.granted && row.shortfall.is_none()
                            && row.grants.len() == 1 && row.grants.contains_key("kv.get"))
        );
    record(
        results,
        "c4.optional_preferences_degrade_without_blocking",
        ConformanceSuite::C4PreflightExpressionOracle,
        reduced_ok && complete_ok,
        format!("optional preferences: reduced fixture {reduced_ok}; full fixture {complete_ok}"),
    );

    // 7. time.tick interval direction check.
    let tick_offers =
        CapOfferSet::new().with_param("time.tick", "min_interval_ms", ParamVal::Int(100));
    let tick_ctx = EvalContext {
        registry,
        host_ceiling: &tick_offers,
        client_offers: &tick_offers,
        user_denied: &denied,
        release_digest: "conformance-c4-tick",
    };
    let mut fast = BTreeMap::new();
    fast.insert("min_interval_ms".to_owned(), ParamVal::Int(20));
    let mut slow = BTreeMap::new();
    slow.insert("min_interval_ms".to_owned(), ParamVal::Int(200));
    let tick_ok = !evaluate_requirements(
        &CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom_with_params("time.tick", fast),
            optional: vec![],
        },
        &tick_ctx,
    )
    .is_satisfied()
        && evaluate_requirements(
            &CapRequirementsDoc {
                schema_version: 1,
                required: CapExpr::atom_with_params("time.tick", slow),
                optional: vec![],
            },
            &tick_ctx,
        )
        .is_satisfied();
    record(
        results,
        "c4.time_tick_interval_direction",
        ConformanceSuite::C4PreflightExpressionOracle,
        tick_ok,
        if tick_ok {
            "time.tick refused faster interval and admitted slower interval".to_owned()
        } else {
            "time.tick interval narrowing direction failed".to_owned()
        },
    );

    // 8. Agreement digest determinism.
    let d_a = evaluate_requirements(&pure_doc, &ctx).agreement_digest_hex();
    let d_b = evaluate_requirements(&pure_doc, &ctx).agreement_digest_hex();
    let digest_ok = d_a.is_some() && d_a == d_b;
    record(
        results,
        "c4.agreement_digest_deterministic",
        ConformanceSuite::C4PreflightExpressionOracle,
        digest_ok,
        if digest_ok {
            "agreement_digest matched identically across repeated evaluations".to_owned()
        } else {
            "agreement_digest was missing or non-deterministic".to_owned()
        },
    );

    // 9. preflight_with_expr blocks uncertified scan.
    let uncertified_scan = ScannedSide {
        capabilities: BTreeSet::new(),
        certified: false,
    };
    let report = preflight_with_expr(&pure_doc, &uncertified_scan, &ctx);
    let blocks_ok = !report.passes() && report.scanned_uncertified;
    record(
        results,
        "c4.preflight_uncertified_scan_blocks",
        ConformanceSuite::C4PreflightExpressionOracle,
        blocks_ok,
        if blocks_ok {
            "preflight_with_expr blocked uncertified capability scan".to_owned()
        } else {
            "preflight_with_expr failed to block uncertified scan".to_owned()
        },
    );

    // 10. IDEA-0583: SessionCapabilityAgreement BLAKE3 integrity, peer match, and remediation.
    let sat_outcome = evaluate_requirements(&pure_doc, &ctx);
    let agr_a = SessionCapabilityAgreement::from_outcome(
        "conformance-world",
        ctx.release_digest,
        &declaration.platform,
        &sat_outcome,
        vec![],
        None,
        1,
    );
    let agr_b = SessionCapabilityAgreement::from_outcome(
        "conformance-world",
        ctx.release_digest,
        &declaration.platform,
        &sat_outcome,
        vec![],
        None,
        1,
    );
    let unsat_remediations = match &empty_any {
        EvalOutcome::Unsatisfied { shortfall } => remediate_shortfall(shortfall),
        EvalOutcome::Satisfied { .. } => Vec::new(),
    };
    let agreement_ok = match (agr_a, agr_b) {
        (Ok(a), Ok(b)) => {
            a.verify_integrity().is_ok()
                && a.matches_peer(&b).is_ok()
                && !unsat_remediations.is_empty()
        }
        _ => false,
    };
    record(
        results,
        "c4.session_agreement_digest_and_remediation",
        ConformanceSuite::C4PreflightExpressionOracle,
        agreement_ok,
        if agreement_ok {
            "SessionCapabilityAgreement BLAKE3 integrity, peer match, and remediation verified"
                .to_owned()
        } else {
            "SessionCapabilityAgreement integrity, peer match, or remediation failed".to_owned()
        },
    );

    // 11. IDEA-0651: Silent narrowing auto-approves while time.tick speedup forces consent.
    let tick_base_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom_with_params(
            "time.tick",
            BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(200))]),
        ),
        optional: vec![],
    };
    let tick_slower_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom_with_params(
            "time.tick",
            BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(400))]),
        ),
        optional: vec![],
    };
    let tick_faster_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom_with_params(
            "time.tick",
            BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(100))]),
        ),
        optional: vec![],
    };
    let base_agr = SessionCapabilityAgreement::from_outcome(
        "conformance-world",
        "conformance-c4-tick",
        &declaration.platform,
        &evaluate_requirements(&tick_base_doc, &tick_ctx),
        vec![],
        None,
        1,
    );
    let slower_agr = SessionCapabilityAgreement::from_outcome(
        "conformance-world",
        "conformance-c4-tick",
        &declaration.platform,
        &evaluate_requirements(&tick_slower_doc, &tick_ctx),
        vec![],
        None,
        2,
    );
    let faster_agr = SessionCapabilityAgreement::from_outcome(
        "conformance-world",
        "conformance-c4-tick",
        &declaration.platform,
        &evaluate_requirements(&tick_faster_doc, &tick_ctx),
        vec![],
        None,
        3,
    );
    let policy = SilentNarrowingPolicy::default();
    let policy_ok = match (base_agr, slower_agr, faster_agr) {
        (Ok(base), Ok(slower), Ok(faster)) => {
            let narrow_dec = evaluate_approval_policy(
                &base,
                &slower,
                Some(&tick_base_doc),
                Some(&tick_slower_doc),
                Some(registry),
                &policy,
            );
            let widen_dec = evaluate_approval_policy(
                &base,
                &faster,
                Some(&tick_base_doc),
                Some(&tick_faster_doc),
                Some(registry),
                &policy,
            );
            matches!(
                narrow_dec,
                ApprovalDecision::AutoApproveSilentNarrowing {
                    must_rebaseline: true,
                    ..
                }
            ) && matches!(
                widen_dec,
                ApprovalDecision::RequireExplicitConsent { ref triggers, .. }
                    if triggers.contains(&ConsentTrigger::ParameterWidened {
                        cap: "time.tick".to_owned(),
                        key: "min_interval_ms".to_owned(),
                    })
            )
        }
        _ => false,
    };
    record(
        results,
        "c4.silent_narrowing_vs_widening_policy",
        ConformanceSuite::C4PreflightExpressionOracle,
        policy_ok,
        if policy_ok {
            "approval policy auto-approved narrowing and required consent on time.tick speedup"
                .to_owned()
        } else {
            "approval policy failed narrowing or widening check".to_owned()
        },
    );
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::declaration::ProviderIdentity;
    use crate::platform_declaration::{
        gemini_platform_declaration, roc_world_platform_declaration,
    };
    use crate::world_caps::PROVIDER_REGISTRY;

    #[test]
    fn conformance_report_needs_consistent_counts_and_passed_rows() {
        let valid = run_core_conformance_kit(
            &roc_world_platform_declaration(ProviderIdentity([7u8; 32]), 1, 1_700_000_000),
            &PROVIDER_REGISTRY,
        );
        assert!(valid.all_passed());

        let wrong_count = ConformanceReport {
            passed: valid.passed - 1,
            ..valid.clone()
        };
        let mut missing_row = valid.clone();
        missing_row.results.pop();
        let mut failed_row = valid;
        failed_row.results[0].passed = false;
        for inconsistent in [wrong_count, missing_row, failed_row] {
            let json = serde_json::to_string(&inconsistent).unwrap();
            let decoded: ConformanceReport = serde_json::from_str(&json).unwrap();
            assert!(!decoded.all_passed());
        }
    }

    #[test]
    fn exact_matrix_requires_distinct_expected_cases_and_no_substitution() {
        let expected = [
            (ConformanceSuite::DeclarationMatrix, "declaration.format"),
            (ConformanceSuite::C3SpecializationHonesty, "c3.disclosure"),
        ];
        let mut report = ConformanceReport {
            platform: "fixture".to_owned(),
            total: 2,
            passed: 2,
            failed: 0,
            results: expected
                .iter()
                .rev()
                .map(|(suite, id)| ConformanceCaseResult {
                    id: (*id).to_owned(),
                    suite: *suite,
                    passed: true,
                    detail: String::new(),
                })
                .collect(),
        };
        assert!(report.passes_exact_cases(&expected));
        assert!(!report.passes_exact_cases(&[expected[0], expected[0]]));
        assert!(!report.passes_exact_cases(&expected[..1]));

        report.results[0].suite = ConformanceSuite::DeclarationMatrix;
        assert!(report.all_passed());
        assert!(!report.passes_exact_cases(&expected));

        report.results[0] = report.results[1].clone();
        assert!(report.all_passed());
        assert!(!report.passes_exact_cases(&expected));
    }

    #[test]
    fn valid_declaration_still_needs_registered_providers() {
        let declaration =
            roc_world_platform_declaration(ProviderIdentity([7u8; 32]), 1, 1_700_000_000);
        let mut complete = Vec::new();
        run_declaration_matrix(&declaration, &PROVIDER_REGISTRY, &mut complete);
        assert!(complete.iter().all(|row| row.passed));

        let mut missing = Vec::new();
        run_declaration_matrix(&declaration, &ProviderRegistry::new(&[]), &mut missing);
        let passing: Vec<_> = missing
            .iter()
            .filter(|row| row.passed)
            .map(|row| row.id.as_str())
            .collect();
        assert_eq!(passing, ["decl.valid_v1", "decl.digest_deterministic"]);
        let failing: Vec<_> = missing.iter().filter(|row| !row.passed).collect();
        assert_eq!(failing.len(), 1);
        assert_eq!(failing[0].id, "decl.offered_caps_registered");
        assert_eq!(failing[0].suite, ConformanceSuite::DeclarationMatrix);
        assert_eq!(
            failing[0].detail,
            format!(
                "unregistered capabilities: {}",
                declaration.offered_capabilities.join(", ")
            )
        );
    }

    #[test]
    fn core_conformance_kit_passes_for_shipped_declarations() {
        let id = ProviderIdentity([7u8; 32]);
        for decl in [
            gemini_platform_declaration(id, 1, 1_700_000_000),
            roc_world_platform_declaration(id, 1, 1_700_000_000),
        ] {
            let report = run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
            assert!(
                report.all_passed(),
                "conformance failures for {}: {:?}",
                decl.platform,
                report
                    .results
                    .iter()
                    .filter(|r| !r.passed)
                    .collect::<Vec<_>>()
            );
            let json = serde_json::to_string(&report).unwrap();
            assert!(json.contains(&decl.platform));
        }
    }
}
