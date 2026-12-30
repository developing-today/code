//! Cross-platform translatability catalogue parity and contract tests.
//!
//! Covers the `39 x 7 = 273` cell translatability matrix in
//! `id_render::translatability` across `WebHtml`, `Wasm`, `NativeGui`,
//! `TerminalTui`, `PlainStdio`, `Gemini`, and `Gopher`.

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};
use id_render::vocabulary::NON_PORTABLE_KINDS;

#[test]
fn catalogue_passes_structural_audit_and_exact_dimensions() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(
        CATALOGUE.len() * PlatformFamily::COUNT,
        TOTAL_CELL_COUNT
    );
}

#[test]
fn platform_family_roundtrips_indices_and_kebab_names() {
    assert_eq!(PlatformFamily::ALL.len(), PlatformFamily::COUNT);
    for (expected_idx, platform) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(platform.index(), expected_idx);
        let wire = platform.as_str();
        assert_eq!(PlatformFamily::parse(wire), Some(platform));
        assert_eq!(
            PlatformFamily::parse(&format!("  {wire}  ")),
            Some(platform)
        );
        assert_eq!(format!("{platform}"), wire);
    }
    assert_eq!(PlatformFamily::parse(""), None);
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
    assert_eq!(PlatformFamily::parse("WEB-HTML"), None);
}

#[test]
fn fidelity_grade_ordering_and_contract_requirements() {
    assert_eq!(FidelityGrade::ALL.len(), 4);
    assert!(FidelityGrade::Native < FidelityGrade::StructuredDegradation);
    assert!(FidelityGrade::StructuredDegradation < FidelityGrade::TextFallback);
    assert!(FidelityGrade::TextFallback < FidelityGrade::LinkBridge);

    for g in FidelityGrade::ALL {
        assert_eq!(format!("{g}"), g.as_str());
        assert_eq!(g.is_native(), g == FidelityGrade::Native);
        assert_eq!(g.requires_degradation_contract(), !g.is_native());
    }
}

#[test]
fn per_platform_summaries_conserve_portable_kind_count_and_match_degraded_cells() {
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);

        let degraded = degraded_cells(platform);
        assert_eq!(degraded.len(), summary.degraded());
        for (kind, entry) in degraded {
            assert_eq!(entry.platform, platform);
            assert!(entry.grade.requires_degradation_contract());
            assert!(
                entry
                    .degradation_contract
                    .is_some_and(|text| !text.trim().is_empty()),
                "degraded cell ({kind}, {platform}) must carry a non-empty contract"
            );
            assert_eq!(grade(kind, platform), Some(entry.grade));
            assert_eq!(
                degradation_contract(kind, platform),
                entry.degradation_contract
            );
        }

        let sum_by_grade: usize = FidelityGrade::ALL
            .iter()
            .map(|&g| kinds_with_grade(platform, g).len())
            .sum();
        assert_eq!(sum_by_grade, PORTABLE_KIND_COUNT);
    }
}

#[test]
fn compare_platforms_is_reflexive_and_antisymmetric() {
    for a in PlatformFamily::ALL {
        assert!(compare_platforms(a, a).is_empty());
        for b in PlatformFamily::ALL {
            let ab = compare_platforms(a, b);
            let ba = compare_platforms(b, a);
            assert_eq!(ab.len(), ba.len());
            for ((ka, ga1, gb1), (kb, gb2, ga2)) in ab.iter().zip(ba.iter()) {
                assert_eq!(ka, kb);
                assert_eq!(ga1, ga2);
                assert_eq!(gb1, gb2);
                assert_ne!(ga1, gb1);
            }
        }
    }
}

#[test]
fn universally_native_and_row_helpers_agree_with_catalogue() {
    let universal = universally_native_kinds();
    for row in CATALOGUE {
        assert_eq!(lookup(row.kind), Some(row));
        assert_eq!(
            universal.contains(&row.kind),
            row.is_universally_native()
        );
        let native_list = row.native_platforms();
        assert_eq!(
            native_list,
            platforms_with_grade(row.kind, FidelityGrade::Native)
        );
        if row.is_universally_native() {
            assert_eq!(row.worst_grade(), FidelityGrade::Native);
            assert_eq!(native_list.len(), PlatformFamily::COUNT);
        }
        for platform in PlatformFamily::ALL {
            let c = cell(row.kind, platform);
            assert_eq!(c, Some(row.cell(platform)));
            assert!(row.cell(platform).grade <= row.worst_grade());
        }
    }
}

#[test]
fn non_portable_and_unknown_kinds_return_none_or_empty() {
    for &directive in NON_PORTABLE_KINDS {
        assert_eq!(lookup(directive), None);
        assert_eq!(cell(directive, PlatformFamily::WebHtml), None);
        assert_eq!(grade(directive, PlatformFamily::WebHtml), None);
        assert_eq!(
            degradation_contract(directive, PlatformFamily::WebHtml),
            None
        );
        assert!(platforms_with_grade(directive, FidelityGrade::Native).is_empty());
    }
    assert_eq!(lookup("not-a-semantic-kind"), None);
    assert!(platforms_with_grade("not-a-semantic-kind", FidelityGrade::Native).is_empty());
}
