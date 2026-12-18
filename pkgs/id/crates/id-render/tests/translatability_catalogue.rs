#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use id_render::translatability::{
    self, CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT,
};
use id_render::{gui_table, native_table, parse_and_validate, vocabulary, web_table};

fn parse_allowed_semantic_kinds_from_id_core() -> Vec<String> {
    let semantic_rs =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../id-core/src/world_presentation/semantic.rs");
    let source = std::fs::read_to_string(&semantic_rs).unwrap_or_else(|err| {
        panic!(
            "failed to read semantic.rs at {}: {err}",
            semantic_rs.display()
        )
    });

    let start = source
        .find("pub const ALLOWED_SEMANTIC_KINDS: &[&str] = &[")
        .expect("ALLOWED_SEMANTIC_KINDS declaration missing in semantic.rs");
    let rest = &source[start..];
    let end = rest
        .find("\n];")
        .expect("ALLOWED_SEMANTIC_KINDS closing delimiter missing in semantic.rs");
    let body = &rest[..end];

    let mut kinds = Vec::new();
    for raw_line in body.lines().skip(1) {
        let uncommented = raw_line.split("//").next().unwrap_or("");
        let mut cursor = uncommented;
        while let Some(open) = cursor.find('"') {
            let after_open = &cursor[open + 1..];
            let close = after_open
                .find('"')
                .expect("unterminated string literal in ALLOWED_SEMANTIC_KINDS");
            kinds.push(after_open[..close].to_owned());
            cursor = &after_open[close + 1..];
        }
    }
    kinds
}

#[test]
fn three_way_39_element_vocabulary_bijection_and_table_coverage() {
    assert_eq!(translatability::validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(CATALOGUE.len(), 39);
    assert_eq!(TOTAL_CELL_COUNT, 273);
    assert_eq!(vocabulary::REGISTRY.len(), 41);
    assert_eq!(vocabulary::NON_PORTABLE_KINDS, &["conditional", "raw"]);
    assert!(!vocabulary::is_portable_kind("conditional"));
    assert!(!vocabulary::is_portable_kind("raw"));
    assert!(!vocabulary::is_portable_kind("nonexistent"));

    let allowed_vec = parse_allowed_semantic_kinds_from_id_core();
    assert_eq!(
        allowed_vec.len(),
        39,
        "ALLOWED_SEMANTIC_KINDS must have exactly 39 entries"
    );
    let allowed_set: BTreeSet<String> = allowed_vec.iter().cloned().collect();
    assert_eq!(
        allowed_set.len(),
        allowed_vec.len(),
        "ALLOWED_SEMANTIC_KINDS must contain zero duplicates"
    );

    let registry_portable: BTreeSet<String> = vocabulary::REGISTRY
        .iter()
        .filter(|spec| vocabulary::is_portable_kind(spec.name))
        .map(|spec| spec.name.to_owned())
        .collect();
    let catalogue_set: BTreeSet<String> = CATALOGUE.iter().map(|r| r.kind.to_owned()).collect();

    assert_eq!(registry_portable.len(), 39);
    assert_eq!(catalogue_set.len(), 39);
    assert_eq!(
        allowed_set, registry_portable,
        "id-core ALLOWED_SEMANTIC_KINDS must equal id-render vocabulary::REGISTRY portable kinds"
    );
    assert_eq!(
        registry_portable, catalogue_set,
        "vocabulary::REGISTRY portable kinds must equal translatability::CATALOGUE kinds"
    );

    for kind in &catalogue_set {
        if !matches!(kind.as_str(), "preference" | "note" | "embed-slot") {
            let web_mapped = web_table::element_row(kind).is_some()
                || web_table::variant_tag(kind, Some("1")).is_some()
                || web_table::variant_tag(kind, Some("unordered")).is_some()
                || web_table::variant_tag(kind, Some("text")).is_some()
                || web_table::variant_tag(kind, Some("info")).is_some()
                || web_table::variant_tag(kind, Some("data")).is_some();
            assert!(
                web_mapped,
                "portable kind {kind:?} is unmapped in web_table"
            );
        }

        if !matches!(
            kind.as_str(),
            "preference"
                | "note"
                | "code"
                | "pre"
                | "divider"
                | "panel"
                | "split"
                | "status-bar"
                | "embed-slot"
        ) {
            let native_mapped = native_table::control_row(kind).is_some()
                || native_table::variant_control(kind, Some("text"), "mac").is_some();
            assert!(
                native_mapped,
                "portable kind {kind:?} is unmapped in native_table"
            );
        }
    }

    for non_interactive in ["code", "pre", "divider", "panel", "split", "status-bar"] {
        assert_eq!(
            gui_table::state_set(non_interactive),
            gui_table::DEFAULT_STATES,
            "{non_interactive} should resolve to DEFAULT_STATES"
        );
    }

    let doc_src = r#"<document version="1">
      <page title="Reconciled">
        <code>id --version</code>
        <pre>fn main() {}</pre>
        <divider></divider>
        <panel title="Pane"><text>Hello</text></panel>
        <split dir="h"><panel title="A"></panel><panel title="B"></panel></split>
        <split dir="v"><panel title="Top"></panel></split>
        <status-bar title="Mode">Ready</status-bar>
        <embed-slot kind="wasm" app="chess" slot="main" mode="embed" fallback="Chess"></embed-slot>
      </page>
    </document>"#;
    parse_and_validate(doc_src).expect("reconciled 7 runtime elements must parse and validate");
}

#[test]
fn translatability_catalogue_query_apis_and_273_cell_invariants() {
    assert_eq!(PlatformFamily::ALL.len(), PlatformFamily::COUNT);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(FidelityGrade::ALL.len(), 4);

    for &grade in &FidelityGrade::ALL {
        assert_eq!(grade.to_string(), grade.as_str());
        assert_eq!(grade.requires_degradation_contract(), !grade.is_native());
    }

    let mut total_cells = 0usize;
    for &platform in &PlatformFamily::ALL {
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
        assert_eq!(platform.to_string(), platform.as_str());

        let summary = translatability::summary_for_platform(platform);
        assert_eq!(summary.total(), 39);
        total_cells += summary.total();

        let native_kinds = translatability::kinds_with_grade(platform, FidelityGrade::Native);
        let sd_kinds =
            translatability::kinds_with_grade(platform, FidelityGrade::StructuredDegradation);
        let tf_kinds = translatability::kinds_with_grade(platform, FidelityGrade::TextFallback);
        let lb_kinds = translatability::kinds_with_grade(platform, FidelityGrade::LinkBridge);

        assert_eq!(native_kinds.len(), summary.native);
        assert_eq!(sd_kinds.len(), summary.structured_degradation);
        assert_eq!(tf_kinds.len(), summary.text_fallback);
        assert_eq!(lb_kinds.len(), summary.link_bridge);

        let degraded = translatability::degraded_cells(platform);
        assert_eq!(
            degraded.len(),
            summary.structured_degradation + summary.text_fallback + summary.link_bridge
        );
        for (kind, cell) in degraded {
            assert!(!cell.grade.is_native());
            let contract = cell
                .degradation_contract
                .expect("degraded cell must carry a contract");
            assert_ne!(contract.trim(), "");
            assert_eq!(
                translatability::degradation_contract(kind, platform),
                Some(contract)
            );
            assert_eq!(translatability::grade(kind, platform), Some(cell.grade));
        }
    }
    assert_eq!(total_cells, 273);

    // Spot-check key contracts across all 7 platforms.
    assert_eq!(
        translatability::grade("embed-slot", PlatformFamily::Wasm),
        Some(FidelityGrade::Native)
    );
    assert_eq!(
        translatability::degradation_contract("embed-slot", PlatformFamily::Wasm),
        None
    );
    assert_eq!(
        translatability::grade("embed-slot", PlatformFamily::WebHtml),
        Some(FidelityGrade::StructuredDegradation)
    );
    assert!(
        translatability::degradation_contract("embed-slot", PlatformFamily::WebHtml)
            .unwrap()
            .contains("<noscript>")
    );
    assert_eq!(
        translatability::grade("preference", PlatformFamily::Gemini),
        Some(FidelityGrade::LinkBridge)
    );
    assert_eq!(
        translatability::grade("preference", PlatformFamily::Gopher),
        Some(FidelityGrade::LinkBridge)
    );
    assert_eq!(
        translatability::grade("settings", PlatformFamily::WebHtml),
        Some(FidelityGrade::Native)
    );
    assert_eq!(translatability::lookup("conditional"), None);
    assert_eq!(translatability::lookup("raw"), None);
    assert_eq!(
        translatability::cell("unknown", PlatformFamily::WebHtml),
        None
    );

    // Every single cell in CATALOGUE satisfies the strict contract bijection.
    let mut seen_kinds = BTreeMap::new();
    for row in CATALOGUE {
        assert_eq!(seen_kinds.insert(row.kind, true), None);
        for &platform in &PlatformFamily::ALL {
            let cell = row.cell(platform);
            assert_eq!(cell.platform, platform);
            if cell.grade.is_native() {
                assert_eq!(cell.degradation_contract, None);
            } else {
                assert!(
                    cell.degradation_contract
                        .is_some_and(|c| !c.trim().is_empty())
                );
            }
        }
    }
}
