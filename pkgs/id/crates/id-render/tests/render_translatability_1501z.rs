//! Integration contract tests for `id_render::translatability`.
//!
//! Covers the 39x7 cross-platform component translatability catalogue
//! (`CATALOGUE`, `PORTABLE_KIND_COUNT`, `TOTAL_CELL_COUNT`), structural audit
//! (`validate_catalogue`), `PlatformFamily` and `FidelityGrade` helpers, and
//! cross-platform parity comparison invariants.

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_audit_and_dimensions_hold_across_all_273_cells() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(TOTAL_CELL_COUNT, 273);
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);

    for row in CATALOGUE {
        assert_eq!(lookup(row.kind), Some(row));
        for platform in PlatformFamily::ALL {
            let direct = row.cell(platform);
            assert_eq!(direct.platform, platform);
            assert_eq!(cell(row.kind, platform), Some(direct));
            assert_eq!(grade(row.kind, platform), Some(direct.grade));
            assert_eq!(
                degradation_contract(row.kind, platform),
                direct.degradation_contract
            );
            if direct.grade.is_native() {
                assert!(!direct.grade.requires_degradation_contract());
                assert_eq!(direct.degradation_contract, None);
            } else {
                assert!(direct.grade.requires_degradation_contract());
                assert!(
                    direct
                        .degradation_contract
                        .is_some_and(|contract| !contract.trim().is_empty())
                );
            }
        }
    }
}

#[test]
fn platform_family_and_fidelity_grade_metadata_are_consistent() {
    for (idx, platform) in PlatformFamily::ALL.into_iter().enumerate() {
        assert_eq!(platform.index(), idx);
        let kebab = platform.as_str();
        assert_eq!(PlatformFamily::parse(kebab), Some(platform));
        assert_eq!(
            PlatformFamily::parse(&format!("  {kebab}  ")),
            Some(platform)
        );
        assert_eq!(format!("{platform}"), kebab);
    }
    assert_eq!(PlatformFamily::parse(""), None);
    assert_eq!(PlatformFamily::parse("ios-swiftui"), None);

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
fn platform_summaries_match_grade_buckets_and_degraded_cells() {
    let mut cell_sum = 0;
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.is_fully_native(), summary.degraded() == 0);
        assert_eq!(degraded_cells(platform).len(), summary.degraded());

        let by_grade_sum: usize = FidelityGrade::ALL
            .into_iter()
            .map(|g| kinds_with_grade(platform, g).len())
            .sum();
        assert_eq!(by_grade_sum, PORTABLE_KIND_COUNT);
        assert_eq!(
            kinds_with_grade(platform, FidelityGrade::Native).len(),
            summary.native
        );
        cell_sum += summary.total();
    }
    assert_eq!(cell_sum, TOTAL_CELL_COUNT);
}

#[test]
fn compare_platforms_is_irreflexive_and_symmetric_in_kind_sets() {
    for left in PlatformFamily::ALL {
        assert!(compare_platforms(left, left).is_empty());
        for right in PlatformFamily::ALL {
            let lr = compare_platforms(left, right);
            let rl = compare_platforms(right, left);
            assert_eq!(lr.len(), rl.len());
            for ((lk, lg, rg), (rk, rl_g, rr_g)) in lr.iter().zip(rl.iter()) {
                assert_eq!(lk, rk);
                assert_eq!(lg, rr_g);
                assert_eq!(rg, rl_g);
                assert_ne!(lg, rg);
            }
        }
    }
}

#[test]
fn universally_native_and_unknown_kind_queries_behave_deterministically() {
    let universal = universally_native_kinds();
    assert!(!universal.is_empty());
    for kind in &universal {
        assert_eq!(
            platforms_with_grade(kind, FidelityGrade::Native).len(),
            PlatformFamily::COUNT
        );
        if let Some(row) = lookup(kind) {
            assert!(row.is_universally_native());
            assert_eq!(row.worst_grade(), FidelityGrade::Native);
        }
    }

    assert_eq!(lookup("not-a-real-kind"), None);
    assert_eq!(cell("not-a-real-kind", PlatformFamily::Wasm), None);
    assert_eq!(grade("not-a-real-kind", PlatformFamily::WebHtml), None);
    assert_eq!(
        degradation_contract("not-a-real-kind", PlatformFamily::Gopher),
        None
    );
    assert!(platforms_with_grade("not-a-real-kind", FidelityGrade::Native).is_empty());
}
