//! Pre-flight: the three-way pure checker of #18877 (IDEA-0525).
//!
//! An app's stated requirements (**declared**, from its manifest), the
//! capabilities its code actually reaches (**scanned**, a [`UsedCaps`]
//! record), and what a platform says it provides (**offered**, the
//! platform declaration of #18876 / IDEA-0524) are three separate
//! claims made by three separate parties. Pre-flight is the pure,
//! total function that compares them before anything executes and
//! answers: *will this app run on this platform, and where exactly do
//! the three disagree?*
//!
//! Every disagreement names the specific capability or component and
//! the sides involved. The checker never guesses: a name present on
//! one side and absent on another is reported, not resolved, and an
//! uncertified scan (a reachable capability position the scan could
//! not name) fails closed — pre-flight cannot certify what the scan
//! could not see.
//!
//! Slice 1 (#18877) is this pure core over synthetic inputs. The
//! offered record mirrors the field shape of #18876's
//! `PlatformDeclaration` (`components`, `offered_capabilities`), and
//! [`OfferedSide`] converts from a filed declaration by field copy;
//! the declared record mirrors the app manifest's stated
//! capability/component requirements. The starter-library fixture
//! acceptance (real apps against the platform declaration) is the
//! `starter_apps_fixture_acceptance` test below: it scans the in-tree starter
//! apps with #18744's scan and runs this checker over the three real
//! sides.

use std::collections::BTreeSet;

use crate::cap_agreement::{
    PreflightRefusal, SessionAgreementError, SessionCapabilityAgreement, remediate_shortfall,
    specialization_refusals,
};
use crate::cap_expr::{
    CapRequirementsDoc, EvalContext, EvalOutcome, collect_referenced_caps, evaluate_requirements,
};
use crate::platform_declaration::{PlatformDeclaration, SignedPlatformDeclaration};
use crate::platform_performance::{
    PerformanceBudgetStatus, SignedPlatformPerformanceEvidence, assess_update_budget,
};
use crate::specialization::SpecializationPreflight;
use crate::used_caps::UsedCaps;

/// The declared side: what the app's manifest states it requires.
///
/// `capabilities` are capability names (the manifest's stated
/// capability requirements); `components` are platform components the
/// app requires the platform to provide.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeclaredSide {
    /// Capability names the app declares it needs.
    pub capabilities: BTreeSet<String>,
    /// Platform components the app declares it needs.
    pub components: BTreeSet<String>,
}

/// The scanned side: what the app's code actually reaches.
///
/// Built from a [`UsedCaps`] scan via [`ScannedSide::from_used_caps`],
/// or directly for synthetic fixtures. `certified` is the scan's own
/// certification bit: false when a reachable capability position was
/// filled by a computed name the scan could not resolve.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScannedSide {
    /// Capability names the scan found reachable.
    pub capabilities: BTreeSet<String>,
    /// Whether the scan certifies the set is complete.
    pub certified: bool,
}

impl ScannedSide {
    /// Take the scanned side from a finished [`UsedCaps`] scan: the
    /// used set verbatim, with the scan's certification bit.
    #[must_use]
    pub fn from_used_caps(scan: &UsedCaps) -> Self {
        Self {
            capabilities: scan.used().clone(),
            certified: scan.certified(),
        }
    }
}

/// The offered side: what the platform declares it provides.
///
/// Mirrors #18876's `PlatformDeclaration`: `components` is its
/// provided-components list and `capabilities` its
/// `offered_capabilities` list, as sets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfferedSide {
    /// Capability names the platform offers an app.
    pub capabilities: BTreeSet<String>,
    /// Components the platform provides.
    pub components: BTreeSet<String>,
}

impl From<&PlatformDeclaration> for OfferedSide {
    /// The offered side of a filed platform declaration (#18876): its
    /// `offered_capabilities` and `components`, as sets — the field
    /// copy the slice-1 note promised, so a caller never re-derives
    /// the mapping by hand.
    fn from(declaration: &PlatformDeclaration) -> Self {
        Self {
            capabilities: declaration.offered_capabilities.iter().cloned().collect(),
            components: declaration.components.iter().cloned().collect(),
        }
    }
}

/// Which side of the comparison a disagreement subject was expected
/// on, or found on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    /// The app's manifest.
    Declared,
    /// The used-capability scan.
    Scanned,
    /// The platform's declaration.
    Offered,
}

/// The kind of a single three-way disagreement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DisagreementKind {
    /// Scanned but not declared: the code reaches a capability the
    /// manifest does not state. Blocking — the declared set is the
    /// contract a user approves.
    ScannedExceedsDeclared,
    /// Declared or scanned but not offered: the platform does not
    /// offer a capability the app needs. Blocking — the app cannot
    /// run here. `present_on` names the side(s) that need it.
    NotOffered,
    /// Declared but not scanned: the manifest states a capability the
    /// code never reaches. Not blocking — over-declaration is shown,
    /// not punished.
    DeclaredNotScanned,
    /// A component the app declares it needs is not among the
    /// platform's provided components. Blocking.
    ComponentNotOffered,
    /// The scan is not certified: a reachable capability position was
    /// filled by a computed name, so the scanned set may understate
    /// what the app reaches. Blocking (fail closed).
    ScanUncertified,
}

impl DisagreementKind {
    /// Whether this kind of disagreement stops the app running.
    #[must_use]
    pub const fn is_blocking(self) -> bool {
        !matches!(self, Self::DeclaredNotScanned)
    }
}

/// One named disagreement: the capability or component, the kind,
/// and the side that needed it (for [`DisagreementKind::NotOffered`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Disagreement {
    /// The capability or component name.
    pub subject: String,
    /// True when `subject` is a platform component, not a capability.
    pub is_component: bool,
    /// The kind of disagreement.
    pub kind: DisagreementKind,
    /// The side that needs the subject, for `NotOffered`; `None`
    /// otherwise.
    pub present_on: Option<Side>,
}

/// The outcome of a pre-flight check: every disagreement found, in
/// deterministic (sorted) order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreflightReport {
    /// All disagreements, sorted by (subject, kind).
    pub disagreements: Vec<Disagreement>,
}

/// Functional compatibility and measured performance are separate preflight
/// dimensions. Missing evidence leaves performance unknown, not satisfied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformPreflightAssessment {
    /// Capability/component compatibility against the signed declaration.
    pub functional: PreflightReport,
    /// Measured update-throughput status for the requested host and budget.
    pub performance: PerformanceBudgetStatus,
}

impl PlatformPreflightAssessment {
    /// Whether the app is functionally compatible, independent of its measured budget.
    #[must_use]
    pub fn functional_compatible(&self) -> bool {
        self.functional.passes()
    }

    /// Whether both functional compatibility and the requested update budget pass.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.functional_compatible() && self.performance.meets_budget()
    }
}

impl PreflightReport {
    /// True iff no blocking disagreement exists: the app may run on
    /// this platform as declared and as scanned.
    #[must_use]
    pub fn passes(&self) -> bool {
        self.disagreements.iter().all(|d| !d.kind.is_blocking())
    }

    /// The blocking disagreements only.
    pub fn blocking(&self) -> impl Iterator<Item = &Disagreement> {
        self.disagreements.iter().filter(|d| d.kind.is_blocking())
    }
}

/// Run pre-flight directly against a filed platform declaration:
/// the offered side is the declaration's own field copy
/// ([`OfferedSide::from`]), so a caller that has just verified a
/// signed declaration (#18876) checks an app against exactly what
/// the platform signed, never a hand-re-derived offer. Pure — this
/// registers nothing and grants nothing; it is the tutorial entry
/// point the Platform Development chapter's tiny-platform example
/// uses.
#[must_use]
pub fn preflight_against_declaration(
    declared: &DeclaredSide,
    scanned: &ScannedSide,
    declaration: &PlatformDeclaration,
) -> PreflightReport {
    preflight(declared, scanned, &OfferedSide::from(declaration))
}

/// Run pre-flight: compare the three sides and report every
/// disagreement. Pure and total — any three inputs produce a report.
#[must_use]
pub fn preflight(
    declared: &DeclaredSide,
    scanned: &ScannedSide,
    offered: &OfferedSide,
) -> PreflightReport {
    let mut disagreements = Vec::new();

    if !scanned.certified {
        disagreements.push(Disagreement {
            subject: String::new(),
            is_component: false,
            kind: DisagreementKind::ScanUncertified,
            present_on: None,
        });
    }

    for name in &scanned.capabilities {
        if !declared.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::ScannedExceedsDeclared,
                present_on: None,
            });
        }
        if !offered.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: Some(Side::Scanned),
            });
        }
    }

    for name in &declared.capabilities {
        if !scanned.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::DeclaredNotScanned,
                present_on: None,
            });
        }
        if !offered.capabilities.contains(name) && !scanned.capabilities.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: false,
                kind: DisagreementKind::NotOffered,
                present_on: Some(Side::Declared),
            });
        }
    }

    for name in &declared.components {
        if !offered.components.contains(name) {
            disagreements.push(Disagreement {
                subject: name.clone(),
                is_component: true,
                kind: DisagreementKind::ComponentNotOffered,
                present_on: None,
            });
        }
    }

    disagreements.sort();
    disagreements.dedup();
    PreflightReport { disagreements }
}

/// Run functional preflight and a separate signed update-throughput assessment.
/// The platform declaration stays v1; performance remains unknown when no
/// sidecar is supplied.
#[must_use]
pub fn preflight_with_update_budget(
    declared: &DeclaredSide,
    scanned: &ScannedSide,
    declaration: &SignedPlatformDeclaration,
    evidence: Option<&SignedPlatformPerformanceEvidence>,
    expected_host_profile: &str,
    required_updates_per_second: u64,
) -> PlatformPreflightAssessment {
    let offered = OfferedSide::from(&declaration.declaration);
    let functional = preflight(declared, scanned, &offered);
    // Test-first scaffold: capability compatibility is computed, while the
    // separate performance path is wired after its preflight oracle fails.
    let _ = (declaration, evidence, expected_host_profile, required_updates_per_second);
    let performance = PerformanceBudgetStatus::Unknown;
    PlatformPreflightAssessment {
        functional,
        performance,
    }
}

/// Pre-flight verdict combining a [`CapRequirementsDoc`] expression evaluation
/// with a static [`ScannedSide`] capability scan (`IDEA-0446` / `IDEA-0534`).
///
/// Passes only when:
/// 1. `scanned.certified` is true (fail-closed on dynamic/unknown capability use),
/// 2. the required capability expression is [`EvalOutcome::Satisfied`], and
/// 3. every scanned capability is both declared in the document and present in
///    the granted capability set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExprPreflightReport {
    /// Result of evaluating the capability-requirements document.
    pub outcome: EvalOutcome,
    /// True when `scanned.certified` was false (always blocking).
    pub scanned_uncertified: bool,
    /// Scanned capabilities not referenced anywhere in the declared document.
    pub scanned_exceeds_declared: BTreeSet<String>,
    /// Scanned capabilities absent from the granted set (populated when satisfied).
    pub scanned_not_granted: BTreeSet<String>,
}

impl ExprPreflightReport {
    /// True iff the scan is certified, the required expression is satisfied,
    /// and no scanned capability exceeds the declared or granted sets.
    #[must_use]
    pub fn passes(&self) -> bool {
        !self.scanned_uncertified
            && self.outcome.is_satisfied()
            && self.scanned_exceeds_declared.is_empty()
            && self.scanned_not_granted.is_empty()
    }

    /// Convert this pre-flight report into a BLAKE3-hashed
    /// [`SessionCapabilityAgreement`] or fail closed with a structured
    /// [`PreflightRefusal`] (`IDEA-0583`).
    ///
    /// Refuses whenever `!self.passes()` (including uncertified scans,
    /// undeclared/ungranted scanned capabilities, or an unsatisfied expression)
    /// OR when an optional [`SpecializationPreflight`] does not pass (blocking
    /// `rules-divergent` interstitial or missing active specialization caps).
    pub fn into_session_agreement(
        self,
        world_id: impl Into<String>,
        release_digest: impl Into<String>,
        client_platform: impl Into<String>,
        specializations: Option<&SpecializationPreflight>,
        server_bundle_hash: Option<[u8; 32]>,
        agreed_at_seq: u64,
    ) -> Result<SessionCapabilityAgreement, Box<PreflightRefusal>> {
        let world_id = world_id.into();
        let release_digest = release_digest.into();
        let client_platform = client_platform.into();

        let unsupported_specializations = specializations
            .map(specialization_refusals)
            .unwrap_or_default();
        let spec_blocks = specializations.is_some_and(|sp| !sp.passes())
            || !unsupported_specializations.is_empty();

        if !self.passes() || spec_blocks {
            let (shortfall, remediations) = match self.outcome {
                EvalOutcome::Unsatisfied { shortfall } => {
                    let hints = remediate_shortfall(&shortfall);
                    (Some(shortfall), hints)
                }
                EvalOutcome::Satisfied { .. } => (None, Vec::new()),
            };
            return Err(Box::new(PreflightRefusal {
                world_id,
                release_digest,
                client_platform,
                shortfall,
                remediations,
                unsupported_specializations,
                scanned_uncertified: self.scanned_uncertified,
                scanned_exceeds_declared: self.scanned_exceeds_declared,
                scanned_not_granted: self.scanned_not_granted,
            }));
        }

        let active_specializations = specializations
            .map(|sp| sp.active_here.iter().map(|a| a.id.clone()).collect())
            .unwrap_or_default();

        SessionCapabilityAgreement::from_outcome(
            world_id.clone(),
            release_digest.clone(),
            client_platform.clone(),
            &self.outcome,
            active_specializations,
            server_bundle_hash,
            agreed_at_seq,
        )
        .map_err(|err| match err {
            SessionAgreementError::Unsatisfied(refusal) => refusal,
            SessionAgreementError::EmptyField { .. } => Box::new(PreflightRefusal {
                world_id,
                release_digest,
                client_platform,
                shortfall: None,
                remediations: Vec::new(),
                unsupported_specializations,
                scanned_uncertified: self.scanned_uncertified,
                scanned_exceeds_declared: self.scanned_exceeds_declared,
                scanned_not_granted: self.scanned_not_granted,
            }),
        })
    }
}

/// Run expression-aware pre-flight comparing a [`CapRequirementsDoc`], a
/// [`ScannedSide`] scan, and an [`EvalContext`] (host ceiling, client offers,
/// and user policy).
#[must_use]
pub fn preflight_with_expr(
    doc: &CapRequirementsDoc,
    scanned: &ScannedSide,
    ctx: &EvalContext<'_>,
) -> ExprPreflightReport {
    let outcome = evaluate_requirements(doc, ctx);
    let mut declared_caps = collect_referenced_caps(&doc.required);
    for opt in &doc.optional {
        declared_caps.extend(collect_referenced_caps(&opt.expr));
    }

    let scanned_exceeds_declared: BTreeSet<String> = scanned
        .capabilities
        .iter()
        .filter(|cap| !declared_caps.contains(*cap))
        .cloned()
        .collect();

    let scanned_not_granted: BTreeSet<String> = match &outcome {
        EvalOutcome::Satisfied { granted, .. } => scanned
            .capabilities
            .iter()
            .filter(|cap| !granted.contains_key(*cap))
            .cloned()
            .collect(),
        EvalOutcome::Unsatisfied { .. } => BTreeSet::new(),
    };

    ExprPreflightReport {
        outcome,
        scanned_uncertified: !scanned.certified,
        scanned_exceeds_declared,
        scanned_not_granted,
    }
}

/// End-to-end deterministic pre-flight negotiation producing either a
/// BLAKE3-hashed [`SessionCapabilityAgreement`] or a structured
/// [`PreflightRefusal`] (`IDEA-0583`).
pub fn negotiate_preflight(
    world_id: impl Into<String>,
    client_platform: impl Into<String>,
    doc: &CapRequirementsDoc,
    scanned: &ScannedSide,
    specializations: Option<&SpecializationPreflight>,
    ctx: &EvalContext<'_>,
    server_bundle_hash: Option<[u8; 32]>,
    agreed_at_seq: u64,
) -> Result<SessionCapabilityAgreement, Box<PreflightRefusal>> {
    let report = preflight_with_expr(doc, scanned, ctx);
    report.into_session_agreement(
        world_id,
        ctx.release_digest,
        client_platform,
        specializations,
        server_bundle_hash,
        agreed_at_seq,
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::declaration::ProviderIdentity;
    use crate::platform_declaration::gemini_platform_declaration;
    use crate::platform_performance::{
        PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceEvidenceRefusal,
        PerformanceLimitDimension, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    };
    use ed25519_dalek::SigningKey;
    use crate::declaration::ProviderIdentity;
    use crate::platform_declaration::gemini_platform_declaration;
    use crate::platform_performance::{
        PERFORMANCE_EVIDENCE_FORMAT_VERSION, PerformanceEvidenceRefusal,
        PerformanceLimitDimension, PlatformPerformanceEvidence, SignedPlatformPerformanceEvidence,
    };
    use ed25519_dalek::SigningKey;

    fn side(caps: &[&str], components: &[&str]) -> (BTreeSet<String>, BTreeSet<String>) {
        (
            caps.iter().map(|s| (*s).to_owned()).collect(),
            components.iter().map(|s| (*s).to_owned()).collect(),
        )
    }

    fn declared(caps: &[&str], components: &[&str]) -> DeclaredSide {
        let (capabilities, components) = side(caps, components);
        DeclaredSide {
            capabilities,
            components,
        }
    }

    fn scanned(caps: &[&str], certified: bool) -> ScannedSide {
        ScannedSide {
            capabilities: caps.iter().map(|s| (*s).to_owned()).collect(),
            certified,
        }
    }

    fn offered(caps: &[&str], components: &[&str]) -> OfferedSide {
        let (capabilities, components) = side(caps, components);
        OfferedSide {
            capabilities,
            components,
        }
    }

    fn performance_key() -> SigningKey {
        SigningKey::from_bytes(&[29_u8; 32])
    }

    fn signed_platform() -> SignedPlatformDeclaration {
        SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&performance_key().verifying_key()),
                1,
                1_700_000_000,
            ),
            &performance_key(),
        )
    }

    fn signed_performance(
        declaration: &SignedPlatformDeclaration,
        host_profile: &str,
        minimum_updates_per_second: u64,
    ) -> SignedPlatformPerformanceEvidence {
        let evidence = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: declaration.declaration.digest(),
            guest: "ecs-fixture-guest".to_string(),
            guest_version: "sha256:fixture-guest-v1".to_string(),
            runtime: "ecs-reference-runtime".to_string(),
            runtime_version: "1.0.0".to_string(),
            fixture: "entity-iteration-query".to_string(),
            fixture_version: "1".to_string(),
            fixture_digest: "a".repeat(64),
            entity_count: 10_000,
            update_count: 100_000,
            query_profile: vec!["position.iter".to_string(), "velocity.read".to_string()],
            component_access: vec!["position:write".to_string(), "velocity:read".to_string()],
            host_profile: host_profile.to_string(),
            cpu_model: "reference CPU".to_string(),
            cpu_cores: 8,
            memory_bytes: 16 * 1024 * 1024 * 1024,
            os_release: "linux-6.1".to_string(),
            minimum_updates_per_second,
            sample_count: 5,
            measurement_window_ms: 1_000,
        };
        SignedPlatformPerformanceEvidence::sign(evidence, &performance_key())
    }

    fn matching_platform_sides(
        declaration: &SignedPlatformDeclaration,
    ) -> (DeclaredSide, ScannedSide) {
        let capabilities: BTreeSet<String> = declaration
            .declaration
            .offered_capabilities
            .iter()
            .cloned()
            .collect();
        let components: BTreeSet<String> = declaration
            .declaration
            .components
            .iter()
            .cloned()
            .collect();
        (
            DeclaredSide {
                capabilities: capabilities.clone(),
                components,
            },
            ScannedSide {
                capabilities,
                certified: true,
            },
        )
    }

    #[test]
    fn update_budget_is_separate_from_functional_capability_compatibility() {
        let declaration = signed_platform();
        let (declared, scanned) = matching_platform_sides(&declaration);
        let high = signed_performance(&declaration, "host-a", 60_000);
        let low = signed_performance(&declaration, "host-a", 40_000);

        let meets = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&high),
            "host-a",
            50_000,
        );
        let below = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&low),
            "host-a",
            50_000,
        );

        // Oracle: identical functional declarations remain compatible; only
        // the separate signed throughput measurement changes the budget result.
        assert!(meets.functional_compatible());
        assert!(below.functional_compatible());
        assert_eq!(
            meets.performance,
            PerformanceBudgetStatus::MeetsBudget {
                required_updates_per_second: 50_000,
                observed_updates_per_second: 60_000,
            }
        );
        assert_eq!(
            below.performance,
            PerformanceBudgetStatus::BelowBudget {
                required_updates_per_second: 50_000,
                observed_updates_per_second: 40_000,
                limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
            }
        );
        assert!(meets.passes());
        assert!(!below.passes());
    }

    #[test]
    fn missing_or_untrusted_performance_evidence_does_not_pass_the_budget() {
        let declaration = signed_platform();
        let (declared, scanned) = matching_platform_sides(&declaration);
        let missing = preflight_with_update_budget(
            &declared, &scanned, &declaration, None, "host-a", 50_000,
        );
        assert!(missing.functional_compatible());
        assert_eq!(missing.performance, PerformanceBudgetStatus::Unknown);
        assert!(!missing.passes());

        let mut bad_signature = signed_performance(&declaration, "host-a", 60_000);
        bad_signature.signature = [0; 64];
        let invalid = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&bad_signature),
            "host-a",
            50_000,
        );
        assert_eq!(
            invalid.performance,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::BadSignature)
        );
        assert!(!invalid.passes());
    }

    #[test]
    fn mismatched_base_and_host_profiles_do_not_pass() {
        let declaration = signed_platform();
        let (declared, scanned) = matching_platform_sides(&declaration);
        let mut wrong_base = signed_performance(&declaration, "host-a", 60_000);
        wrong_base.evidence.base_declaration_digest = "b".repeat(64);
        wrong_base.signature = performance_key()
            .sign(&wrong_base.evidence.canonical_bytes())
            .to_bytes();
        let base_mismatch = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&wrong_base),
            "host-a",
            50_000,
        );
        assert_eq!(
            base_mismatch.performance,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::BaseDeclarationMismatch)
        );
        assert!(!base_mismatch.passes());

        let wrong_host = signed_performance(&declaration, "host-b", 60_000);
        let host_mismatch = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&wrong_host),
            "host-a",
            50_000,
        );
        assert_eq!(
            host_mismatch.performance,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                expected: "host-a".to_string(),
                observed: "host-b".to_string(),
            })
        );
        assert!(!host_mismatch.passes());
    }

    fn performance_key() -> SigningKey {
        SigningKey::from_bytes(&[29_u8; 32])
    }

    fn signed_platform() -> SignedPlatformDeclaration {
        SignedPlatformDeclaration::sign(
            gemini_platform_declaration(
                ProviderIdentity::from_verifying_key(&performance_key().verifying_key()),
                1,
                1_700_000_000,
            ),
            &performance_key(),
        )
    }

    fn signed_performance(
        declaration: &SignedPlatformDeclaration,
        host_profile: &str,
        minimum_updates_per_second: u64,
    ) -> SignedPlatformPerformanceEvidence {
        let evidence = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: declaration.declaration.digest(),
            guest: "ecs-fixture-guest".to_string(),
            guest_version: "sha256:fixture-guest-v1".to_string(),
            runtime: "ecs-reference-runtime".to_string(),
            runtime_version: "1.0.0".to_string(),
            fixture: "entity-iteration-query".to_string(),
            fixture_version: "1".to_string(),
            fixture_digest: "a".repeat(64),
            entity_count: 10_000,
            update_count: 100_000,
            query_profile: vec!["position.iter".to_string(), "velocity.read".to_string()],
            component_access: vec!["position:write".to_string(), "velocity:read".to_string()],
            host_profile: host_profile.to_string(),
            cpu_model: "reference CPU".to_string(),
            cpu_cores: 8,
            memory_bytes: 16 * 1024 * 1024 * 1024,
            os_release: "linux-6.1".to_string(),
            minimum_updates_per_second,
            sample_count: 5,
            measurement_window_ms: 1_000,
        };
        SignedPlatformPerformanceEvidence::sign(evidence, &performance_key())
    }

    fn matching_platform_sides(
        declaration: &SignedPlatformDeclaration,
    ) -> (DeclaredSide, ScannedSide) {
        let capabilities: BTreeSet<String> = declaration
            .declaration
            .offered_capabilities
            .iter()
            .cloned()
            .collect();
        let components: BTreeSet<String> = declaration
            .declaration
            .components
            .iter()
            .cloned()
            .collect();
        (
            DeclaredSide {
                capabilities: capabilities.clone(),
                components,
            },
            ScannedSide {
                capabilities,
                certified: true,
            },
        )
    }

    #[test]
    fn update_budget_is_separate_from_functional_capability_compatibility() {
        let declaration = signed_platform();
        let (declared, scanned) = matching_platform_sides(&declaration);
        let high = signed_performance(&declaration, "host-a", 60_000);
        let low = signed_performance(&declaration, "host-a", 40_000);

        let meets = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&high),
            "host-a",
            50_000,
        );
        let below = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&low),
            "host-a",
            50_000,
        );

        // Oracle: identical functional declarations remain compatible; only
        // the separately signed update throughput changes the budget result.
        assert!(meets.functional_compatible());
        assert!(below.functional_compatible());
        assert!(meets.passes());
        assert_eq!(
            below.performance,
            PerformanceBudgetStatus::BelowBudget {
                required_updates_per_second: 50_000,
                observed_updates_per_second: 40_000,
                limiting_dimension: PerformanceLimitDimension::UpdateThroughput,
            }
        );
        assert!(!below.passes());
    }

    #[test]
    fn unknown_or_untrusted_performance_evidence_does_not_pass_the_budget() {
        let declaration = signed_platform();
        let (declared, scanned) = matching_platform_sides(&declaration);
        let missing = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            None,
            "host-a",
            50_000,
        );
        assert!(missing.functional_compatible());
        assert_eq!(missing.performance, PerformanceBudgetStatus::Unknown);
        assert!(!missing.passes());

        let mut bad_signature = signed_performance(&declaration, "host-a", 60_000);
        bad_signature.signature = [0; 64];
        let invalid = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&bad_signature),
            "host-a",
            50_000,
        );
        assert_eq!(
            invalid.performance,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::BadSignature)
        );
        assert!(!invalid.passes());
    }

    #[test]
    fn mismatched_base_and_host_profiles_do_not_pass() {
        let declaration = signed_platform();
        let (declared, scanned) = matching_platform_sides(&declaration);
        let mut wrong_base = signed_performance(&declaration, "host-a", 60_000);
        wrong_base.evidence.base_declaration_digest = "b".repeat(64);
        wrong_base.signature = performance_key()
            .sign(&wrong_base.evidence.canonical_bytes())
            .to_bytes();
        let base_mismatch = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&wrong_base),
            "host-a",
            50_000,
        );
        assert_eq!(
            base_mismatch.performance,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::BaseDeclarationMismatch)
        );
        assert!(!base_mismatch.passes());

        let wrong_host = signed_performance(&declaration, "host-b", 60_000);
        let host_mismatch = preflight_with_update_budget(
            &declared,
            &scanned,
            &declaration,
            Some(&wrong_host),
            "host-a",
            50_000,
        );
        assert_eq!(
            host_mismatch.performance,
            PerformanceBudgetStatus::Refused(PerformanceEvidenceRefusal::HostProfileMismatch {
                expected: "host-a".to_string(),
                observed: "host-b".to_string(),
            })
        );
        assert!(!host_mismatch.passes());
    }

    #[test]
    fn matching_sides_pass_with_no_disagreements() {
        let report = preflight(
            &declared(&["chat.say"], &["tls-server"]),
            &scanned(&["chat.say"], true),
            &offered(&["chat.say", "chat.read"], &["tls-server"]),
        );
        assert!(report.passes());
        assert!(report.disagreements.is_empty());
    }

    #[test]
    fn declared_only_is_shown_but_does_not_block() {
        let report = preflight(
            &declared(&["chat.say", "chat.read"], &[]),
            &scanned(&["chat.say"], true),
            &offered(&["chat.say", "chat.read"], &[]),
        );
        assert!(report.passes());
        assert_eq!(report.disagreements.len(), 1);
        assert_eq!(
            report.disagreements[0].kind,
            DisagreementKind::DeclaredNotScanned
        );
        assert_eq!(report.disagreements[0].subject, "chat.read");
    }

    #[test]
    fn scanned_exceeds_declared_blocks() {
        let report = preflight(
            &declared(&["chat.say"], &[]),
            &scanned(&["chat.say", "net.out"], true),
            &offered(&["chat.say", "net.out"], &[]),
        );
        assert!(!report.passes());
        assert_eq!(report.blocking().count(), 1);
        assert_eq!(
            report.disagreements[0].kind,
            DisagreementKind::ScannedExceedsDeclared
        );
        assert_eq!(report.disagreements[0].subject, "net.out");
    }

    #[test]
    fn offered_missing_capability_blocks_and_names_the_needing_side() {
        let report = preflight(
            &declared(&["chat.say"], &[]),
            &scanned(&["chat.say"], true),
            &offered(&[], &[]),
        );
        assert!(!report.passes());
        let not_offered: Vec<_> = report
            .disagreements
            .iter()
            .filter(|d| d.kind == DisagreementKind::NotOffered)
            .collect();
        assert_eq!(not_offered.len(), 1);
        assert_eq!(not_offered[0].subject, "chat.say");
        assert_eq!(not_offered[0].present_on, Some(Side::Scanned));
    }

    #[test]
    fn offered_missing_component_blocks() {
        let report = preflight(
            &declared(&["chat.say"], &["tls-server"]),
            &scanned(&["chat.say"], true),
            &offered(&["chat.say"], &[]),
        );
        assert!(!report.passes());
        assert_eq!(report.disagreements.len(), 1);
        assert_eq!(
            report.disagreements[0].kind,
            DisagreementKind::ComponentNotOffered
        );
        assert!(report.disagreements[0].is_component);
        assert_eq!(report.disagreements[0].subject, "tls-server");
    }

    #[test]
    fn simultaneous_disagreements_keep_source_side_and_stable_order() {
        use DisagreementKind::{
            ComponentNotOffered, DeclaredNotScanned, NotOffered, ScannedExceedsDeclared,
        };

        let report = preflight(
            &declared(
                &["layout.self", "embed.slot", "layout.inspect.page"],
                &["text"],
            ),
            &scanned(&["time.tick", "layout.self", "layout.inspect.page"], true),
            &offered(&["layout.self", "chat.read"], &["screen"]),
        );
        let reordered = preflight(
            &declared(
                &["layout.inspect.page", "embed.slot", "layout.self"],
                &["text"],
            ),
            &scanned(&["layout.inspect.page", "layout.self", "time.tick"], true),
            &offered(&["chat.read", "layout.self"], &["screen"]),
        );
        assert_eq!(report, reordered);
        assert!(!report.passes());
        assert_eq!(report.blocking().count(), 5);
        let diagnostics: Vec<_> = report
            .disagreements
            .iter()
            .map(|d| (d.subject.as_str(), d.is_component, d.kind, d.present_on))
            .collect();
        assert_eq!(
            diagnostics,
            [
                ("embed.slot", false, NotOffered, Some(Side::Declared)),
                ("embed.slot", false, DeclaredNotScanned, None),
                (
                    "layout.inspect.page",
                    false,
                    NotOffered,
                    Some(Side::Scanned)
                ),
                ("text", true, ComponentNotOffered, None),
                ("time.tick", false, ScannedExceedsDeclared, None),
                ("time.tick", false, NotOffered, Some(Side::Scanned)),
            ]
        );
    }

    #[test]
    fn offered_side_is_a_field_copy_of_the_platform_declaration() {
        use crate::declaration::ProviderIdentity;
        use crate::platform_declaration::gemini_platform_declaration;
        use ed25519_dalek::SigningKey;

        let key = SigningKey::from_bytes(&[7_u8; 32]);
        let declaration = gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        );
        let offered = OfferedSide::from(&declaration);
        assert_eq!(
            offered.capabilities,
            declaration
                .offered_capabilities
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>()
        );
        assert_eq!(
            offered.components,
            declaration
                .components
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>()
        );
    }

    /// The starter-library fixture set of #18877's acceptance sketch:
    /// the in-tree apps of `book/research/starter-catalogue.md`.
    const STARTER_APPS: &[&str] = &[
        "qr",
        "chess",
        "checkers",
        "tic-tac-toe",
        "connect-four",
        "reversi",
        "mancala",
        "go",
        "yacht",
        "farkle",
        "craps",
        "backgammon",
        "paddle-ball",
        "bricks",
        "light-trails",
        "trio-drop",
        "asteroids",
        "space-invaders",
        "pacifism",
        "decks",
        "cells",
        "colony",
        "orbit",
        "chip8",
    ];

    /// The declared side of one starter app, read from its manifest:
    /// the `[platforms] permissions` list is the app's stated
    /// capability requirement (see `id-cli`'s `app_manifest`); the
    /// starter manifests declare no required platform components.
    fn starter_declared(app_dir: &std::path::Path) -> DeclaredSide {
        let text = std::fs::read_to_string(app_dir.join("app.toml")).unwrap();
        let manifest: toml::Value = toml::from_str(&text).unwrap();
        let permissions = manifest
            .get("platforms")
            .and_then(|platforms| platforms.get("permissions"))
            .and_then(toml::Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(toml::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        DeclaredSide {
            capabilities: permissions,
            components: BTreeSet::new(),
        }
    }

    /// One starter app's expected fixture outcome against the gemini
    /// platform declaration: the capability its scan derives (and its
    /// manifest declares), or `None` for a capability-free app.
    /// Measured firsthand on the real tree (lane 1811-B-HC, dispatch
    /// run 47064784398, head `27355d2ca`): every app's scan is
    /// certified, and every manifest's declared set equals its scanned
    /// set exactly.
    fn starter_expected(app: &str) -> Option<&'static str> {
        match app {
            "chess" | "checkers" => Some("players"),
            "asteroids" | "space-invaders" | "pacifism" | "paddle-ball" | "bricks"
            | "light-trails" | "trio-drop" => Some("time.tick"),
            _ => None,
        }
    }

    // The starter-library fixture acceptance of #18877: the twenty-four
    // in-tree starter apps, scanned for real and checked three ways
    // against the one filed platform declaration (gemini, #18876).
    //
    // The oracle is the acceptance sketch read against what gemini
    // *is*: a presentation platform for pure Roc apps, offering only
    // the presentation family (`layout.self`, `embed.slot`,
    // `layout.inspect.page`). So the capability-free apps pass, and
    // the nine apps that reach a subscription capability are blocked
    // for exactly that one capability — `players` for the two-player
    // games, `time.tick` for the real-time games — and nothing else:
    // no manifest over- or under-declares, and no scan is uncertified.
    // The companion fixture below runs the same twenty-four apps against
    // the roc-world declaration, the platform these apps are actually
    // written for, under which all twenty-four pass.
    #[test]
    fn starter_apps_fixture_acceptance() {
        use crate::declaration::ProviderIdentity;
        use crate::platform_declaration::gemini_platform_declaration;
        use crate::used_caps::{FsSources, derive_used_caps};
        use ed25519_dalek::SigningKey;

        let apps_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
        let key = SigningKey::from_bytes(&[7_u8; 32]);
        let declaration = gemini_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        );
        let offered = OfferedSide::from(&declaration);
        for app in STARTER_APPS {
            let app_dir = apps_dir.join(app);
            let entry = app_dir.join("program/main.roc");
            let scan = derive_used_caps(&FsSources, &entry, None)
                .unwrap_or_else(|error| panic!("{app}: scan failed: {error:?}"));
            assert!(scan.certified(), "{app}: scan not certified");
            let declared = starter_declared(&app_dir);
            let scanned = ScannedSide::from_used_caps(&scan);
            assert_eq!(
                declared.capabilities, scanned.capabilities,
                "{app}: manifest declares exactly what the scan finds"
            );
            let report = preflight(&declared, &scanned, &offered);
            match starter_expected(app) {
                None => {
                    assert!(
                        report.passes() && report.disagreements.is_empty(),
                        "{app}: expected a clean pass, got {:?}",
                        report.disagreements
                    );
                }
                Some(capability) => {
                    assert!(!report.passes(), "{app}: expected a block");
                    assert_eq!(
                        report.disagreements.len(),
                        1,
                        "{app}: expected exactly the one not-offered disagreement, got {:?}",
                        report.disagreements
                    );
                    let disagreement = &report.disagreements[0];
                    assert_eq!(disagreement.subject, capability, "{app}");
                    assert_eq!(disagreement.kind, DisagreementKind::NotOffered, "{app}");
                    assert_eq!(disagreement.present_on, Some(Side::Scanned), "{app}");
                }
            }
        }
    }

    // The roc-world half of the #18877 fixture acceptance: the twenty-four
    // starter apps are roc-world programs (their `program/main.roc`
    // headers name `examples/roc-world/platform.roc` as their
    // platform, and their manifests list `roc-world` first among
    // supported platforms), so against the roc-world platform
    // declaration the acceptance sketch's outcome is a clean pass for
    // every app: each manifest declares exactly what its scan finds,
    // and the platform's runtime provider catalog (ABI.md) offers
    // both subscription capabilities the apps use — `players` for the
    // two-player games, `time.tick` for the real-time games — as well
    // as every request capability. This test is what completed the
    // declaration's offered set: the first transcription (PR #18913)
    // carried only the `RocCap.roc` request builders, and chess,
    // checkers, asteroids, space-invaders and pacifism were blocked
    // here on exactly the missing subscription names until the
    // declaration was completed against ABI.md's catalog.
    #[test]
    fn starter_apps_fixture_acceptance_roc_world() {
        use crate::declaration::ProviderIdentity;
        use crate::platform_declaration::roc_world_platform_declaration;
        use crate::used_caps::{FsSources, derive_used_caps};
        use ed25519_dalek::SigningKey;

        let apps_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
        let key = SigningKey::from_bytes(&[7_u8; 32]);
        let declaration = roc_world_platform_declaration(
            ProviderIdentity::from_verifying_key(&key.verifying_key()),
            1,
            1_700_000_000,
        );
        let offered = OfferedSide::from(&declaration);
        for app in STARTER_APPS {
            let app_dir = apps_dir.join(app);
            let entry = app_dir.join("program/main.roc");
            let scan = derive_used_caps(&FsSources, &entry, None)
                .unwrap_or_else(|error| panic!("{app}: scan failed: {error:?}"));
            assert!(scan.certified(), "{app}: scan not certified");
            let declared = starter_declared(&app_dir);
            let scanned = ScannedSide::from_used_caps(&scan);
            assert_eq!(
                declared.capabilities, scanned.capabilities,
                "{app}: manifest declares exactly what the scan finds"
            );
            let report = preflight(&declared, &scanned, &offered);
            assert!(
                report.passes() && report.disagreements.is_empty(),
                "{app}: expected a clean pass against roc-world, got {:?}",
                report.disagreements
            );
        }
    }

    /// The tiny platform of the Platform Development chapter's
    /// worked example (#18437 Phase 3 slice 3): three presentation
    /// components, two catalogue capabilities, signed by a test/operator-held key.
    /// The fixture demonstrates the pure declaration/pre-flight API
    /// only — it registers no platform and admits no guest.
    fn tiny_platform_declaration() -> crate::platform_declaration::PlatformDeclaration {
        use crate::declaration::{ContractVersion, ProviderIdentity};
        use crate::platform_declaration::{PLATFORM_FORMAT_VERSION, RESERVED_EXTENSIONS};
        use ed25519_dalek::SigningKey;

        let key = SigningKey::from_bytes(&[9_u8; 32]);
        crate::platform_declaration::PlatformDeclaration {
            format_version: PLATFORM_FORMAT_VERSION,
            platform: "tiny-notes".to_string(),
            identity: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch: 1,
            version: ContractVersion { major: 1, minor: 0 },
            issued_at: 1_700_000_000,
            expires_at: None,
            components: vec!["screen".to_string(), "text".to_string(), "form".to_string()],
            offered_capabilities: vec!["chat.say".to_string(), "records.read".to_string()],
            reserved_extensions: RESERVED_EXTENSIONS
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
        }
    }

    #[test]
    fn tiny_platform_fixture_passes_inside_the_offer() {
        use crate::platform_declaration::SignedPlatformDeclaration;
        use ed25519_dalek::SigningKey;

        let key = SigningKey::from_bytes(&[9_u8; 32]);
        let signed = SignedPlatformDeclaration::sign(tiny_platform_declaration(), &key);
        assert_eq!(signed.verify_and_validate(None), Ok(()));

        let report = preflight_against_declaration(
            &declared(&["chat.say"], &["screen", "form"]),
            &scanned(&["chat.say"], true),
            &signed.declaration,
        );
        assert!(report.passes());
        assert!(report.disagreements.is_empty());
    }

    #[test]
    fn tiny_platform_fixture_names_the_missing_capability() {
        use crate::platform_declaration::SignedPlatformDeclaration;
        use ed25519_dalek::SigningKey;

        let key = SigningKey::from_bytes(&[9_u8; 32]);
        let signed = SignedPlatformDeclaration::sign(tiny_platform_declaration(), &key);
        assert_eq!(signed.verify_and_validate(None), Ok(()));

        // The app also reaches `time.tick`, which tiny-notes does
        // not offer: pre-flight refuses and names exactly that
        // capability, needed on the scanned side.
        let report = preflight_against_declaration(
            &declared(&["chat.say", "time.tick"], &["screen", "form"]),
            &scanned(&["chat.say", "time.tick"], true),
            &signed.declaration,
        );
        assert!(!report.passes());
        assert_eq!(report.disagreements.len(), 1);
        let disagreement = &report.disagreements[0];
        assert_eq!(disagreement.subject, "time.tick");
        assert_eq!(disagreement.kind, DisagreementKind::NotOffered);
        assert_eq!(disagreement.present_on, Some(Side::Scanned));
        assert!(!disagreement.is_component);
    }

    #[test]
    fn tiny_platform_fixture_names_the_missing_surface_component() {
        use crate::platform_declaration::SignedPlatformDeclaration;
        use ed25519_dalek::SigningKey;

        let key = SigningKey::from_bytes(&[9_u8; 32]);
        let signed = SignedPlatformDeclaration::sign(tiny_platform_declaration(), &key);
        assert_eq!(signed.verify_and_validate(None), Ok(()));

        // The browser presenter offers screen, text and form, but not a
        // native scene presenter. A text projection is not the scene
        // component an app declared as required.
        let report = preflight_against_declaration(
            &declared(&["chat.say"], &["screen", "form", "scene"]),
            &scanned(&["chat.say"], true),
            &signed.declaration,
        );
        assert!(!report.passes());
        assert_eq!(report.disagreements.len(), 1);
        let disagreement = &report.disagreements[0];
        assert_eq!(disagreement.subject, "scene");
        assert_eq!(disagreement.kind, DisagreementKind::ComponentNotOffered);
        assert!(disagreement.is_component);
    }

    #[test]
    fn uncertified_scan_fails_closed() {
        let report = preflight(
            &declared(&["chat.say"], &[]),
            &scanned(&["chat.say"], false),
            &offered(&["chat.say"], &[]),
        );
        assert!(!report.passes());
        assert!(
            report
                .disagreements
                .iter()
                .any(|d| d.kind == DisagreementKind::ScanUncertified)
        );
    }
}
