//! Contract tests locking the `ceiling_audit` D7 & Track G purity-ceiling audit
//! against `WANTS_PROTOCOL.md` (`pkgs/id/crates/id-caps`).
//!
//! Covers:
//! - Shipped `PROVIDER_REGISTRY` enumeration completeness (`audit_default_registry`):
//!   every entry enumerated, exact 1-to-1 match between `IncludedAtEntry` findings
//!   and `PROVIDER_REGISTRY.default_ceiling_names()`, and zero `SideContractViolation`
//!   or `UndescribableInDefaultCeiling` findings on the shipped catalog.
//! - Track G purity-ceiling audit (`audit_default_registry_with_purity_ceiling`):
//!   `speech.synthesize` fail-closed `UnscopedImpureInDefaultCeiling` even at
//!   `PurityLevel::UnscopedImpure`, exact `DefaultCeilingBreaksPureBaseline`
//!   set at `L4GraphContained` and `L1Pure`, and `effective_default_purity_level()`.
//! - Synthetic registry fixtures locking `SideContractViolation` (client included
//!   by default, host squatting in `client.`), `UndescribableInDefaultCeiling`
//!   (`CLASS_UNKNOWN` included vs excluded), and pure-only `L1Pure` baselines.
//! - Fail-closed `audit_declared_purity` on unknown names, `"*"`, `"<unknown>"`,
//!   `"RegistryProbe"`, and `derived > declared` overflows.
//! - `proptest!` purity-ceiling monotonicity: lowering `max_default_purity`
//!   never shrinks the set of `DefaultCeilingBreaksPureBaseline` findings.

use std::collections::BTreeSet;

use id_caps::cap_class::{CLASS_CHAT_WRITE, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_RECORDS};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry, audit_registry_with_purity_ceiling,
};
use id_caps::world_caps::{
    ArgumentSchema, DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderManifest,
    ProviderRegistry, ProviderSide, PurityLevel, RequiredScope,
};
use proptest::prelude::*;

const fn synthetic_manifest(
    name: &'static str,
    default_ceiling: DefaultCeiling,
    side: ProviderSide,
    class: &'static str,
) -> ProviderManifest {
    ProviderManifest {
        name,
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling,
        side,
        class,
    }
}

static PURE_ONLY_CATALOG: &[ProviderManifest] = &[synthetic_manifest(
    "Screen",
    DefaultCeiling::Included,
    ProviderSide::Host,
    CLASS_NONE,
)];

static MIXED_VIOLATIONS_CATALOG: &[ProviderManifest] = &[
    synthetic_manifest(
        "records.read",
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_WORLD_RECORDS,
    ),
    synthetic_manifest(
        "client.notify",
        DefaultCeiling::Included,
        ProviderSide::Client,
        CLASS_CHAT_WRITE,
    ),
    synthetic_manifest(
        "client.file.read",
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_WORLD_RECORDS,
    ),
    synthetic_manifest(
        "future.unclassified",
        DefaultCeiling::Included,
        ProviderSide::Host,
        CLASS_UNKNOWN,
    ),
    synthetic_manifest(
        "future.excluded",
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_UNKNOWN,
    ),
];

#[test]
fn shipped_catalog_audit_matches_default_ceiling_with_zero_side_or_unknown_violations() {
    let audit = audit_default_registry();
    assert_eq!(audit.entries.len(), PROVIDER_REGISTRY.entries().len());

    let included_names: BTreeSet<String> = audit
        .findings
        .iter()
        .filter_map(|finding| match finding {
            CeilingAuditFinding::IncludedAtEntry { name } => Some(String::from(*name)),
            _ => None,
        })
        .collect();
    assert_eq!(included_names, PROVIDER_REGISTRY.default_ceiling_names());
    assert_eq!(
        audit.in_default_ceiling().count(),
        PROVIDER_REGISTRY.default_ceiling_names().len()
    );

    // Shipped catalog satisfies F13.7 side contract and has no CLASS_UNKNOWN in default ceiling.
    assert!(!audit.findings.iter().any(|finding| matches!(
        finding,
        CeilingAuditFinding::SideContractViolation { .. }
            | CeilingAuditFinding::UndescribableInDefaultCeiling { .. }
    )));
    // Base audit_default_registry raises no purity findings.
    assert_eq!(audit.purity_findings().count(), 0);
}

#[test]
fn shipped_catalog_purity_audit_flags_speech_synthesize_even_at_top_ceiling() {
    let audit_l4 = audit_default_registry_with_purity_ceiling(PurityLevel::L4GraphContained);
    assert_eq!(
        audit_l4.effective_default_purity_level(),
        PurityLevel::UnscopedImpure
    );
    let l4_purity: Vec<CeilingAuditFinding> = audit_l4.purity_findings().copied().collect();
    assert_eq!(
        l4_purity,
        vec![
            CeilingAuditFinding::UnscopedImpureInDefaultCeiling {
                name: "speech.synthesize",
            },
            CeilingAuditFinding::DefaultCeilingBreaksPureBaseline {
                name: "speech.synthesize",
                min_level: PurityLevel::UnscopedImpure,
            },
        ]
    );

    // Fail-closed: UnscopedImpureInDefaultCeiling fires even when max_default_purity is top.
    let audit_top = audit_default_registry_with_purity_ceiling(PurityLevel::UnscopedImpure);
    assert_eq!(
        audit_top.purity_findings().copied().collect::<Vec<_>>(),
        vec![CeilingAuditFinding::UnscopedImpureInDefaultCeiling {
            name: "speech.synthesize",
        }]
    );

    // At L1Pure baseline, Screen is clean while impure default-ceiling providers are flagged.
    let audit_l1 = audit_default_registry_with_purity_ceiling(PurityLevel::L1Pure);
    let l1_breakers: BTreeSet<&'static str> = audit_l1
        .purity_findings()
        .filter_map(|finding| match finding {
            CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { name, .. } => Some(*name),
            _ => None,
        })
        .collect();
    assert!(l1_breakers.contains("chat.say"));
    assert!(l1_breakers.contains("time.now"));
    assert!(l1_breakers.contains("speech.synthesize"));
    assert!(!l1_breakers.contains("Screen"));
}

#[test]
fn synthetic_registry_raises_exact_side_contract_and_unknown_class_findings() {
    let pure_audit = audit_registry_with_purity_ceiling(
        &ProviderRegistry::new(PURE_ONLY_CATALOG),
        PurityLevel::L1Pure,
    );
    assert_eq!(
        pure_audit.effective_default_purity_level(),
        PurityLevel::L1Pure
    );
    assert_eq!(pure_audit.purity_findings().count(), 0);
    assert_eq!(
        pure_audit.findings,
        vec![CeilingAuditFinding::IncludedAtEntry { name: "Screen" }]
    );

    let mixed = audit_registry(&ProviderRegistry::new(MIXED_VIOLATIONS_CATALOG));
    assert_eq!(mixed.entries.len(), 5);
    assert_eq!(mixed.findings_for("records.read").count(), 0);
    assert_eq!(mixed.findings_for("future.excluded").count(), 0);

    // client.notify included -> IncludedAtEntry + SideContractViolation
    assert_eq!(mixed.findings_for("client.notify").count(), 2);
    assert!(
        mixed
            .findings_for("client.notify")
            .any(|f| matches!(f, CeilingAuditFinding::SideContractViolation { .. }))
    );

    // client.file.read host squatter -> SideContractViolation only
    assert_eq!(mixed.findings_for("client.file.read").count(), 1);
    assert!(
        mixed
            .findings_for("client.file.read")
            .any(|f| matches!(f, CeilingAuditFinding::SideContractViolation { .. }))
    );

    // future.unclassified included -> IncludedAtEntry + UndescribableInDefaultCeiling
    assert!(mixed.findings_for("future.unclassified").any(|f| matches!(
        f,
        CeilingAuditFinding::UndescribableInDefaultCeiling {
            name: "future.unclassified"
        }
    )));
}

#[test]
fn audit_declared_purity_enforces_certified_lattice_and_fails_closed() {
    let ok = audit_declared_purity(
        &PROVIDER_REGISTRY,
        &[
            ("Screen", PurityLevel::L1Pure),
            ("time.now", PurityLevel::L3JournalPure),
            ("chat.say", PurityLevel::L4GraphContained),
            ("http.fetch", PurityLevel::L5FetchImpure),
        ],
    );
    assert!(ok.is_empty());

    let bad = audit_declared_purity(
        &PROVIDER_REGISTRY,
        &[
            ("http.fetch", PurityLevel::L4GraphContained),
            ("speech.synthesize", PurityLevel::UnscopedImpure),
            ("*", PurityLevel::UnscopedImpure),
            ("<unknown>", PurityLevel::UnscopedImpure),
            ("RegistryProbe", PurityLevel::UnscopedImpure),
            ("no.such.provider", PurityLevel::UnscopedImpure),
        ],
    );
    assert_eq!(bad.len(), 6);
    assert_eq!(
        bad[0],
        CeilingAuditFinding::PurityLevelExceedsDeclaration {
            name: "http.fetch",
            declared: PurityLevel::L4GraphContained,
            derived: PurityLevel::L5FetchImpure,
        }
    );
    for finding in &bad {
        assert!(finding.is_purity_finding());
        assert!(!finding.provider_name().is_empty());
    }
}

proptest! {
    #[test]
    fn purity_ceiling_baseline_findings_are_antitone_in_threshold(
        low_idx in 0usize..7usize,
        high_idx in 0usize..7usize,
    ) {
        let levels = [
            PurityLevel::L1Pure,
            PurityLevel::L2ReproducibleWithDeps,
            PurityLevel::L3JournalPure,
            PurityLevel::L4GraphContained,
            PurityLevel::L5FetchImpure,
            PurityLevel::L6GathererPipeline,
            PurityLevel::UnscopedImpure,
        ];
        let (lo, hi) = if low_idx <= high_idx {
            (levels[low_idx], levels[high_idx])
        } else {
            (levels[high_idx], levels[low_idx])
        };

        let audit_lo = audit_default_registry_with_purity_ceiling(lo);
        let audit_hi = audit_default_registry_with_purity_ceiling(hi);

        let breaks_lo: BTreeSet<&'static str> = audit_lo
            .purity_findings()
            .filter_map(|f| match f {
                CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { name, .. } => Some(*name),
                _ => None,
            })
            .collect();
        let breaks_hi: BTreeSet<&'static str> = audit_hi
            .purity_findings()
            .filter_map(|f| match f {
                CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { name, .. } => Some(*name),
                _ => None,
            })
            .collect();

        prop_assert!(breaks_hi.is_subset(&breaks_lo));
    }
}
