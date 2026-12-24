//! Property-based test suite for `id_caps::ceiling_audit` (#18318, #7944, #5905).
//!
//! Complementary to `ceiling_audit_b85_tests.rs` and `b93_ceiling_audit_oracle.rs`:
//! exercises registry enumeration determinism, default-ceiling finding bijections,
//! Track G purity-ceiling lattice invariants, and fail-closed `audit_declared_purity`
//! rejection across arbitrary sub-registries and thresholds.

use id_caps::cap_class::{CLASS_CHAT_WRITE, CLASS_UNKNOWN, CLASS_WORLD_RECORDS};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry,
    audit_default_registry_with_purity_ceiling, audit_registry,
    audit_registry_with_purity_ceiling,
};
use id_caps::world_caps::{
    ArgumentSchema, DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderManifest,
    ProviderRegistry, ProviderSide, PurityLevel, RequiredScope,
};
use proptest::prelude::*;

const ALL_PURITY_LEVELS: [PurityLevel; 7] = [
    PurityLevel::L1Pure,
    PurityLevel::L2ReproducibleWithDeps,
    PurityLevel::L3JournalPure,
    PurityLevel::L4GraphContained,
    PurityLevel::L5FetchImpure,
    PurityLevel::L6GathererPipeline,
    PurityLevel::UnscopedImpure,
];

const fn mk_manifest(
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

static STATIC_POOL: &[ProviderManifest] = &[
    mk_manifest(
        "records.read",
        1,
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_WORLD_RECORDS,
    ),
    mk_manifest(
        "chat.say",
        1,
        DefaultCeiling::Included,
        ProviderSide::Host,
        CLASS_CHAT_WRITE,
    ),
    mk_manifest(
        "client.notify",
        2,
        DefaultCeiling::Included,
        ProviderSide::Client,
        CLASS_WORLD_RECORDS,
    ),
    mk_manifest(
        "client.file.read",
        1,
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_WORLD_RECORDS,
    ),
    mk_manifest(
        "future.unknown.inc",
        1,
        DefaultCeiling::Included,
        ProviderSide::Host,
        CLASS_UNKNOWN,
    ),
    mk_manifest(
        "future.unknown.exc",
        1,
        DefaultCeiling::Excluded,
        ProviderSide::Host,
        CLASS_UNKNOWN,
    ),
];

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    (0..ALL_PURITY_LEVELS.len()).prop_map(|idx| ALL_PURITY_LEVELS[idx])
}

proptest! {
    #[test]
    fn registry_enumeration_and_finding_bijections_hold(
        lo in 0..=STATIC_POOL.len(),
        hi in 0..=STATIC_POOL.len(),
    ) {
        let (start, end) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let slice = &STATIC_POOL[start..end];
        let reg = ProviderRegistry::new(slice);

        let a1 = audit_registry(&reg);
        let a2 = audit_registry(&reg);
        prop_assert_eq!(&a1, &a2);
        prop_assert_eq!(a1.entries.len(), slice.len());

        // Every entry preserves registration order and IncludedAtEntry bijection
        for (entry, manifest) in a1.entries.iter().zip(slice.iter()) {
            prop_assert_eq!(entry.name, manifest.name);
            prop_assert_eq!(entry.manifest_version, manifest.version);
            prop_assert_eq!(entry.in_default_ceiling, manifest.default_ceiling == DefaultCeiling::Included);

            let has_included = a1
                .findings_for(entry.name)
                .any(|f| matches!(f, CeilingAuditFinding::IncludedAtEntry { .. }));
            prop_assert_eq!(has_included, entry.in_default_ceiling);

            let has_undescribable = a1
                .findings_for(entry.name)
                .any(|f| matches!(f, CeilingAuditFinding::UndescribableInDefaultCeiling { .. }));
            prop_assert_eq!(has_undescribable, entry.in_default_ceiling && entry.class == CLASS_UNKNOWN);

            let has_side = a1
                .findings_for(entry.name)
                .any(|f| matches!(f, CeilingAuditFinding::SideContractViolation { .. }));
            prop_assert_eq!(has_side, manifest.side_contract_violation().is_some());
        }

        // Empty default ceiling joins to L1Pure identity
        if a1.in_default_ceiling().count() == 0 {
            prop_assert_eq!(a1.effective_default_purity_level(), PurityLevel::L1Pure);
        }
    }

    #[test]
    fn purity_ceiling_audit_is_fail_closed_and_monotonic(
        lo in 0..=STATIC_POOL.len(),
        hi in 0..=STATIC_POOL.len(),
        max_purity in arb_purity_level(),
    ) {
        let (start, end) = if lo <= hi { (lo, hi) } else { (hi, lo) };
        let reg = ProviderRegistry::new(&STATIC_POOL[start..end]);

        let base = audit_registry(&reg);
        let with_purity = audit_registry_with_purity_ceiling(&reg, max_purity);

        // Base D7 entries and findings prefix are preserved verbatim
        prop_assert_eq!(&with_purity.entries, &base.entries);
        prop_assert_eq!(&with_purity.findings[..base.findings.len()], &base.findings[..]);

        // UnscopedImpure in default ceiling ALWAYS raises UnscopedImpureInDefaultCeiling
        for entry in with_purity.in_default_ceiling() {
            let flagged_unscoped = with_purity
                .findings_for(entry.name)
                .any(|f| matches!(f, CeilingAuditFinding::UnscopedImpureInDefaultCeiling { .. }));
            prop_assert_eq!(flagged_unscoped, entry.min_purity_level == PurityLevel::UnscopedImpure);

            let flagged_baseline = with_purity
                .findings_for(entry.name)
                .any(|f| matches!(f, CeilingAuditFinding::DefaultCeilingBreaksPureBaseline { .. }));
            prop_assert_eq!(flagged_baseline, entry.min_purity_level > max_purity);
        }

        // Default process-wide registry helper matches direct call
        prop_assert_eq!(
            audit_default_registry_with_purity_ceiling(max_purity),
            audit_registry_with_purity_ceiling(&PROVIDER_REGISTRY, max_purity)
        );
    }

    #[test]
    fn declared_purity_fails_closed_on_probes_and_undercertified_levels(
        declared in arb_purity_level(),
        probe_idx in 0usize..4,
    ) {
        const FAIL_CLOSED_PROBES: [&str; 4] = ["*", "<unknown>", "RegistryProbe", "unregistered.cap"];
        let probe = FAIL_CLOSED_PROBES[probe_idx];

        let findings = audit_declared_purity(&PROVIDER_REGISTRY, &[(probe, declared)]);
        prop_assert_eq!(findings.len(), 1);
        prop_assert!(matches!(
            findings[0],
            CeilingAuditFinding::PurityLevelExceedsDeclaration {
                name,
                declared: d,
                derived: PurityLevel::UnscopedImpure,
            } if name == probe && d == declared
        ), "expected PurityLevelExceedsDeclaration");
        prop_assert!(findings[0].is_purity_finding());
        prop_assert_eq!(findings[0].provider_name(), probe);

        // Process-wide default registry audit is deterministic
        prop_assert_eq!(audit_default_registry(), audit_registry(&PROVIDER_REGISTRY));
    }
}
