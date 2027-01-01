//! Cross-table parity tests between `id_render::gui_table`, `id_render::vocabulary`,
//! and the 39x7 `id_render::translatability` catalogue (`Refs #5853`, `Refs #5855`).

use std::collections::BTreeSet;

use id_render::gui_table::{
    DEFAULT_STATES, STATE_SETS, is_interactive_kind, missing_states, state_set,
};
use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};
use id_render::vocabulary::{NON_PORTABLE_KINDS, REGISTRY};

#[test]
fn catalogue_validates_and_matches_39x7_dimensions() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(TOTAL_CELL_COUNT, 39 * 7);

    let portable_registry_count = REGISTRY
        .iter()
        .filter(|spec| !NON_PORTABLE_KINDS.contains(&spec.name))
        .count();
    assert_eq!(portable_registry_count, PORTABLE_KIND_COUNT);

    for non_portable in NON_PORTABLE_KINDS {
        assert!(lookup(non_portable).is_none());
        assert!(platforms_with_grade(non_portable, FidelityGrade::Native).is_empty());
    }
}

#[test]
fn gui_table_interactive_kinds_are_portable_and_present_in_catalogue() {
    let mut seen_kinds = BTreeSet::new();
    for (kind, states) in STATE_SETS {
        assert!(
            seen_kinds.insert(*kind),
            "duplicate interactive kind {kind}"
        );
        assert!(!NON_PORTABLE_KINDS.contains(kind));
        assert!(is_interactive_kind(kind));
        assert_eq!(state_set(kind), *states);
        assert!(states.contains(&"default"));

        let row = lookup(kind);
        assert!(
            row.is_some(),
            "interactive kind {kind} missing from CATALOGUE"
        );
        assert!(cell(kind, PlatformFamily::NativeGui).is_some());
        assert!(grade(kind, PlatformFamily::NativeGui).is_some());
    }

    // All six non-interactive wire-format runtime kinds resolve strictly to DEFAULT_STATES.
    for runtime_kind in ["code", "pre", "divider", "panel", "split", "status-bar"] {
        assert!(!is_interactive_kind(runtime_kind));
        assert_eq!(state_set(runtime_kind), DEFAULT_STATES);
        assert!(lookup(runtime_kind).is_some());
    }

    // embed-slot is interactive and carries focus/disabled lifecycle states.
    assert!(is_interactive_kind("embed-slot"));
    assert_eq!(state_set("embed-slot"), &["default", "focus", "disabled"]);
}

#[test]
fn missing_states_preserves_table_order_and_handles_duplicates_and_unknowns() {
    assert_eq!(
        missing_states("field", &["hover", "hover", "extra", "default"]),
        vec!["focus", "active", "disabled", "error"]
    );
    assert_eq!(
        missing_states("preference", &["default", "error"]),
        vec!["hover", "focus", "active", "disabled"]
    );
    assert_eq!(
        missing_states("embed-slot", &["default"]),
        vec!["focus", "disabled"]
    );
    assert!(missing_states("embed-slot", &["disabled", "default", "focus"]).is_empty());

    // Non-interactive and unknown kinds require only DEFAULT_STATES ("default").
    assert_eq!(missing_states("status-bar", &[]), vec!["default"]);
    assert!(missing_states("status-bar", &["default"]).is_empty());
    assert_eq!(missing_states("nonexistent-kind", &[]), vec!["default"]);
    assert!(missing_states("nonexistent-kind", &["default", "hover"]).is_empty());
}

#[test]
fn platform_family_roundtrip_and_grade_summary_invariants() {
    for (expected_idx, family) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(family.index(), expected_idx);
        assert_eq!(PlatformFamily::parse(family.as_str()), Some(family));
        let padded = format!("  {}  ", family.as_str());
        assert_eq!(PlatformFamily::parse(&padded), Some(family));
        assert_eq!(family.to_string(), family.as_str());

        let summary = summary_for_platform(family);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.is_fully_native(), summary.degraded() == 0);

        let degraded = degraded_cells(family);
        assert_eq!(degraded.len(), summary.degraded());
        for (kind, fidelity) in degraded {
            assert_eq!(fidelity.platform, family);
            assert_ne!(fidelity.grade, FidelityGrade::Native);
            assert!(fidelity.degradation_contract.is_some());
            assert_eq!(
                degradation_contract(kind, family),
                fidelity.degradation_contract
            );
        }

        let native_kinds = kinds_with_grade(family, FidelityGrade::Native);
        assert_eq!(native_kinds.len(), summary.native);
        for kind in native_kinds {
            assert_eq!(grade(kind, family), Some(FidelityGrade::Native));
            assert_eq!(degradation_contract(kind, family), None);
        }
    }

    assert_eq!(PlatformFamily::parse(""), None);
    assert_eq!(PlatformFamily::parse("WEB-HTML"), None);
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
}

#[test]
fn compare_platforms_is_antisymmetric_and_universally_native_kinds_match_rows() {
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

    let universal = universally_native_kinds();
    assert!(!universal.is_empty());
    for kind in universal {
        if let Some(row) = lookup(kind) {
            assert!(row.is_universally_native());
            assert_eq!(row.worst_grade(), FidelityGrade::Native);
            assert_eq!(row.native_platforms().as_slice(), &PlatformFamily::ALL);
            assert_eq!(
                platforms_with_grade(kind, FidelityGrade::Native).as_slice(),
                &PlatformFamily::ALL
            );
        } else {
            assert!(false, "universally native kind {kind} missing from lookup");
        }
    }
}
