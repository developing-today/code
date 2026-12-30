#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Offline-replay adversarial tests for `id_caps::ceiling_audit`.
//!
//! Covers empty-registry pure baseline, deterministic offline replay across repeated
//! enumerations, unknown-class and F13.7 side-contract findings, fail-closed
//! `UnscopedImpure` default-ceiling detection even at maximum purity thresholds,
//! declared-purity downgrade/wildcard/unregistered rejection, and finding helpers.

use id_caps::cap_class::{CLASS_CHAT_WRITE, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_RECORDS};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry, audit_registry_with_purity_ceiling,
};
use id_caps::world_caps::{
    ArgumentSchema, DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderManifest,
    ProviderRegistry, ProviderSide, PurityLevel, RequiredScope,
};

const fn make_manifest(
    name: &'static str,
    version: u32,
    default_ceiling: DefaultCeiling,
    side: ProviderSide,
    class: &'static str,
) -> ProviderManifest {
    ProviderManifest {
        name,
        version,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling,
        side,
        class,
    }
}

static EMPTY_CATALOG: &[ProviderManifest] = &[];

static MIXED_ADVERSARIAL: &[ProviderManifest] = &[
    make_manifest(
        "Screen",
        1,
        DefaultCeiling::Included,
        ProviderSide::Host,
        CLASS_NONE,
    ),
    make_manifest(
        "client.file.squat",
        2,
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_WORLD_RECORDS,
    ),
    make_manifest(
        "mystery.cap",
        3,
        DefaultCeiling::Included,
        ProviderSide::Host,
        CLASS_UNKNOWN,
    ),
    make_manifest(
        "client.default.leak",
        4,
        DefaultCeiling::Included,
        ProviderSide::Client,
        CLASS_CHAT_WRITE,
    ),
];

#[test]
fn offline_replay_empty_registry_produces_pure_baseline_and_no_findings() {
    let reg = ProviderRegistry::new(EMPTY_CATALOG);
    let audit = audit_registry_with_purity_ceiling(&reg, PurityLevel::L1Pure);
    assert!(audit.entries.is_empty());
    assert!(audit.findings.is_empty());
    assert_eq!(audit.in_default_ceiling().count(), 0);
    assert_eq!(audit.purity_findings().count(), 0);
    assert_eq!(audit.effective_default_purity_level(), PurityLevel::L1Pure);
}

#[test]
fn offline_replay_audit_is_deterministic_across_repeated_offline_runs() {
    let first = audit_default_registry();
    let second = audit_default_registry();
    assert_eq!(first, second);

    let first_p = audit_default_registry_with_purity_ceiling(PurityLevel::L3JournalPure);
    let second_p = audit_default_registry_with_purity_ceiling(PurityLevel::L3JournalPure);
    assert_eq!(first_p, second_p);
}

#[test]
fn offline_replay_unknown_class_and_side_contract_violations_flag_without_silent_bypass() {
    let reg = ProviderRegistry::new(MIXED_ADVERSARIAL);
    let audit = audit_registry(&reg);
    assert_eq!(audit.entries.len(), 4);
    assert_eq!(audit.in_default_ceiling().count(), 3);

    // Unclassified provider in default ceiling must raise both IncludedAtEntry and UndescribableInDefaultCeiling.
    let mystery_findings: Vec<CeilingAuditFinding> =
        audit.findings_for("mystery.cap").copied().collect();
    assert!(
        mystery_findings.contains(&CeilingAuditFinding::IncludedAtEntry {
            name: "mystery.cap",
        })
    );
    assert!(
        mystery_findings.contains(&CeilingAuditFinding::UndescribableInDefaultCeiling {
            name: "mystery.cap",
        })
    );

    // Host provider squatting in client.* namespace raises SideContractViolation even when excluded.
    let squat_findings: Vec<CeilingAuditFinding> =
        audit.findings_for("client.file.squat").copied().collect();
    assert_eq!(squat_findings.len(), 1);
    assert!(matches!(
        squat_findings[0],
        CeilingAuditFinding::SideContractViolation {
            name: "client.file.squat",
            ..
        }
    ));
    assert!(!squat_findings[0].is_purity_finding());

    // Client-side provider included in default ceiling raises both IncludedAtEntry and SideContractViolation.
    let client_findings: Vec<CeilingAuditFinding> =
        audit.findings_for("client.default.leak").copied().collect();
    assert!(
        client_findings.contains(&CeilingAuditFinding::IncludedAtEntry {
            name: "client.default.leak",
        })
    );
    assert!(client_findings.iter().any(|f| matches!(
        f,
        CeilingAuditFinding::SideContractViolation {
            name: "client.default.leak",
            ..
        }
    )));
}

#[test]
fn offline_replay_unscoped_impure_in_default_ceiling_fails_closed_even_at_max_threshold() {
    let reg = ProviderRegistry::new(MIXED_ADVERSARIAL);
    let audit_max = audit_registry_with_purity_ceiling(&reg, PurityLevel::UnscopedImpure);
    assert_eq!(
        audit_max.effective_default_purity_level(),
        PurityLevel::UnscopedImpure
    );
    assert!(audit_max.purity_findings().any(|f| matches!(
        f,
        CeilingAuditFinding::UnscopedImpureInDefaultCeiling {
            name: "mystery.cap"
        }
    )));

    // Lowering the threshold to L1Pure also flags DefaultCeilingBreaksPureBaseline for non-L1 defaults.
    let audit_l1 = audit_registry_with_purity_ceiling(&reg, PurityLevel::L1Pure);
    assert!(audit_l1.purity_findings().any(|f| matches!(
        f,
        CeilingAuditFinding::DefaultCeilingBreaksPureBaseline {
            name: "mystery.cap",
            min_level: PurityLevel::UnscopedImpure,
        }
    )));
    for finding in audit_l1.purity_findings() {
        assert!(finding.is_purity_finding());
        assert!(!finding.provider_name().is_empty());
    }
}

#[test]
fn offline_replay_declared_purity_rejects_downgrades_wildcards_and_unregistered_names() {
    let violations = audit_declared_purity(
        &PROVIDER_REGISTRY,
        &[
            ("chat.say", PurityLevel::L1Pure),
            ("time.now", PurityLevel::L1Pure),
            ("*", PurityLevel::UnscopedImpure),
            ("<unknown>", PurityLevel::UnscopedImpure),
            ("RegistryProbe", PurityLevel::UnscopedImpure),
            ("nonexistent.offline.replay", PurityLevel::UnscopedImpure),
        ],
    );
    assert_eq!(violations.len(), 6);
    for finding in &violations {
        assert!(finding.is_purity_finding());
        assert!(matches!(
            finding,
            CeilingAuditFinding::PurityLevelExceedsDeclaration { .. }
        ));
    }
    assert_eq!(
        violations[0],
        CeilingAuditFinding::PurityLevelExceedsDeclaration {
            name: "chat.say",
            declared: PurityLevel::L1Pure,
            derived: PurityLevel::L4GraphContained,
        }
    );
}
