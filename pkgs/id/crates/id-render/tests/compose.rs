#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Behaviour tests for stage 3 (compose). Each test names the
//! decision-record behaviour it verifies: the #5854 cascade as
//! executed by #5855 §2.1 stage 3.

use std::collections::{BTreeMap, BTreeSet};

use id_render::compose::{
    AssertionInput, ComposeData, OverrideInput, Specificity, TargetSpec, ThemeTables, WinningLayer,
};
use id_render::{compose_document, parse_and_validate};

const BUTTON_PATH: &str = "document/page[0]/form[0]/button[0]";

const FORM_DOC: &str = r#"<document version="1">
  <page title="Settings">
    <form action="save">
      <button action="save">Save</button>
    </form>
  </page>
</document>"#;

const FORM_DOC_WITH_CSS: &str = r#"<document version="1">
  <page title="Settings">
    <form action="save">
      <button action="save">Save<raw kind="css">button { colour-role: hotpink; letter-spacing: 0.02em; }</raw></button>
    </form>
  </page>
</document>"#;

fn target(name: &str) -> TargetSpec {
    TargetSpec {
        name: name.to_string(),
        form_factor: "desktop".to_string(),
        capabilities: BTreeSet::new(),
    }
}

fn theme(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn assertion(path: &str, property: &str, token: &str, specificity: Specificity) -> AssertionInput {
    AssertionInput {
        element_path: path.to_string(),
        property: property.to_string(),
        token: token.to_string(),
        specificity,
    }
}

fn find<'a>(
    node: &'a id_render::compose::ComposedElement,
    path: &str,
) -> Option<&'a id_render::compose::ComposedElement> {
    if node.path == path {
        return Some(node);
    }
    for child in &node.children {
        if let id_render::compose::ComposedNode::Element(el) = child {
            if let Some(found) = find(el, path) {
                return Some(found);
            }
        }
    }
    None
}

#[test]
fn cascade_style_override_beats_assertion_decision_5854_s2_1() {
    // Layers low→high: the layer-4a style override wins over the
    // layer-3 assertion for the same property; the token stays
    // role-named and its theme value is resolved alongside.
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    let data = ComposeData {
        assertions: vec![assertion(
            BUTTON_PATH,
            "colour-role",
            "accent",
            Specificity::Instance,
        )],
        overrides: vec![OverrideInput::Style {
            element_path: BUTTON_PATH.to_string(),
            property: "colour-role".to_string(),
            token: "brand".to_string(),
            specificity: Specificity::KindDefault,
        }],
        theme: ThemeTables {
            base: theme(&[("accent", "green"), ("brand", "purple")]),
            ..Default::default()
        },
    };
    let composed = compose_document(&doc, &target("web"), &data).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    assert_eq!(button.properties.len(), 1);
    let prop = &button.properties[0];
    assert_eq!(prop.layer, WinningLayer::StyleOverride);
    assert_eq!(prop.token.as_deref(), Some("brand"));
    assert_eq!(prop.theme_value.as_deref(), Some("purple"));
}

#[test]
fn specificity_within_assertions_and_tie_is_an_error_decision_5854_s2_2_s6a() {
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    // Instance beats kind default within layer 3.
    let data = ComposeData {
        assertions: vec![
            assertion(
                BUTTON_PATH,
                "colour-role",
                "accent",
                Specificity::KindDefault,
            ),
            assertion(BUTTON_PATH, "colour-role", "brand", Specificity::Instance),
        ],
        theme: ThemeTables {
            base: theme(&[("accent", "green"), ("brand", "purple")]),
            ..Default::default()
        },
        ..Default::default()
    };
    let composed = compose_document(&doc, &target("web"), &data).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    assert_eq!(button.properties[0].token.as_deref(), Some("brand"));

    // Two different tokens at the same specificity: a build
    // error, never resolved by declaration order.
    let data = ComposeData {
        assertions: vec![
            assertion(BUTTON_PATH, "colour-role", "accent", Specificity::Instance),
            assertion(BUTTON_PATH, "colour-role", "brand", Specificity::Instance),
        ],
        ..Default::default()
    };
    let errors = compose_document(&doc, &target("web"), &data).expect_err("tie must fail");
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("same-specificity tie")),
        "{errors:?}"
    );
}

fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let head = rest.remove(i);
        for mut tail in permutations(&rest) {
            tail.insert(0, head.clone());
            out.push(tail);
        }
    }
    out
}

#[test]
fn cascade_winner_is_independent_of_declaration_order_decision_5854_invariant_2() {
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    let theme_tables = ThemeTables {
        base: theme(&[("accent", "green"), ("brand", "purple"), ("sage", "olive")]),
        ..Default::default()
    };

    // A lower-specificity pair that ties with itself, under one
    // unique instance-level winner: no tie at the top, so every
    // ordering must compose to the instance winner.
    let unique_top = [
        assertion(
            BUTTON_PATH,
            "colour-role",
            "accent",
            Specificity::KindDefault,
        ),
        assertion(
            BUTTON_PATH,
            "colour-role",
            "brand",
            Specificity::KindDefault,
        ),
        assertion(BUTTON_PATH, "colour-role", "sage", Specificity::Instance),
    ];
    for order in permutations(&unique_top) {
        let data = ComposeData {
            assertions: order,
            theme: theme_tables.clone(),
            ..Default::default()
        };
        let composed = compose_document(&doc, &target("web"), &data)
            .expect("unique top-specificity winner must compose in every order");
        let button = find(&composed.root, BUTTON_PATH).expect("button present");
        assert_eq!(button.properties[0].token.as_deref(), Some("sage"));
    }

    // Two different tokens at the top specificity, with a lower
    // candidate present: the tie is an error in every ordering.
    let top_tie = [
        assertion(BUTTON_PATH, "colour-role", "sage", Specificity::KindDefault),
        assertion(BUTTON_PATH, "colour-role", "accent", Specificity::Instance),
        assertion(BUTTON_PATH, "colour-role", "brand", Specificity::Instance),
    ];
    for order in permutations(&top_tie) {
        let data = ComposeData {
            assertions: order,
            theme: theme_tables.clone(),
            ..Default::default()
        };
        let errors = compose_document(&doc, &target("web"), &data)
            .expect_err("top-specificity tie must fail in every order");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("same-specificity tie")),
            "{errors:?}"
        );
    }

    // Same invariant for style overrides (layer 4a).
    let style_top = [
        OverrideInput::Style {
            element_path: BUTTON_PATH.to_string(),
            property: "colour-role".to_string(),
            token: "sage".to_string(),
            specificity: Specificity::KindDefault,
        },
        OverrideInput::Style {
            element_path: BUTTON_PATH.to_string(),
            property: "colour-role".to_string(),
            token: "accent".to_string(),
            specificity: Specificity::Instance,
        },
        OverrideInput::Style {
            element_path: BUTTON_PATH.to_string(),
            property: "colour-role".to_string(),
            token: "brand".to_string(),
            specificity: Specificity::Instance,
        },
    ];
    for order in permutations(&style_top) {
        let data = ComposeData {
            overrides: order,
            theme: theme_tables.clone(),
            ..Default::default()
        };
        let errors = compose_document(&doc, &target("web"), &data)
            .expect_err("style top-specificity tie must fail in every order");
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("same-specificity tie")),
            "{errors:?}"
        );
    }
}

#[test]
fn theme_layering_mode_beats_target_beats_base_and_mode_fallback_warns_decision_5854_s3() {
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    let data = ComposeData {
        assertions: vec![
            assertion(BUTTON_PATH, "colour-role", "accent", Specificity::Instance),
            assertion(BUTTON_PATH, "emphasis", "primary", Specificity::Instance),
        ],
        theme: ThemeTables {
            base: theme(&[("accent", "base-green"), ("primary", "base-bold")]),
            target: theme(&[("accent", "target-green"), ("primary", "target-bold")]),
            mode: Some(("dark".to_string(), theme(&[("accent", "dark-green")]))),
        },
        ..Default::default()
    };
    let composed = compose_document(&doc, &target("web"), &data).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    let colour = &button.properties[0];
    assert_eq!(colour.theme_value.as_deref(), Some("dark-green"));
    // `primary` is not named by the mode variant: it falls back
    // to the target value, with the §3 fallback warning.
    let emphasis = &button.properties[1];
    assert_eq!(emphasis.theme_value.as_deref(), Some("target-bold"));
    assert!(
        composed
            .report
            .warnings
            .iter()
            .any(|w| w.message.contains("mode variant `dark` supplies no value")),
        "{:?}",
        composed.report.warnings
    );
}

#[test]
fn unresolved_token_warns_and_stays_role_named_decision_5854_s6c() {
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    let data = ComposeData {
        assertions: vec![assertion(
            BUTTON_PATH,
            "colour-role",
            "accent",
            Specificity::Instance,
        )],
        ..Default::default()
    };
    let composed = compose_document(&doc, &target("web"), &data).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    assert_eq!(button.properties[0].theme_value, None);
    assert!(
        composed
            .report
            .warnings
            .iter()
            .any(|w| w.message.contains("has no value in any theme layer")),
        "{:?}",
        composed.report.warnings
    );
}

#[test]
fn raw_css_wins_on_web_and_is_a_reported_override_decision_5854_s6b() {
    // The parent's worked example shape (#5854 §8a): raw CSS on
    // web wins per property over the assertion-derived value and
    // is reported, never silent.
    let doc = parse_and_validate(FORM_DOC_WITH_CSS).expect("builds");
    let data = ComposeData {
        assertions: vec![assertion(
            BUTTON_PATH,
            "colour-role",
            "accent",
            Specificity::Instance,
        )],
        theme: ThemeTables {
            base: theme(&[("accent", "green")]),
            ..Default::default()
        },
        ..Default::default()
    };
    let composed = compose_document(&doc, &target("web"), &data).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    let colour = button
        .properties
        .iter()
        .find(|p| p.property == "colour-role")
        .expect("colour resolved");
    assert_eq!(colour.layer, WinningLayer::RawCss);
    assert_eq!(colour.raw_value.as_deref(), Some("hotpink"));
    assert_eq!(composed.report.reported_overrides.len(), 1);
    assert_eq!(
        composed.report.reported_overrides[0].property,
        "colour-role"
    );
    // A raw-CSS-only property also resolves, without displacing
    // anything (no reported override for it).
    assert!(
        button
            .properties
            .iter()
            .any(|p| p.property == "letter-spacing" && p.layer == WinningLayer::RawCss)
    );
}

#[test]
fn raw_css_is_ignored_off_web_with_a_warning_decision_5854_s2_3_s6d() {
    let doc = parse_and_validate(FORM_DOC_WITH_CSS).expect("builds");
    let data = ComposeData {
        assertions: vec![assertion(
            BUTTON_PATH,
            "colour-role",
            "accent",
            Specificity::Instance,
        )],
        theme: ThemeTables {
            base: theme(&[("accent", "green")]),
            ..Default::default()
        },
        ..Default::default()
    };
    let composed = compose_document(&doc, &target("gui"), &data).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    // The assertion-derived value stands; no raw-CSS property
    // appears in the resolved IR for a non-web target.
    assert_eq!(button.properties.len(), 1);
    assert_eq!(button.properties[0].layer, WinningLayer::Assertion);
    assert_eq!(
        composed.report.reported_overrides,
        [] as [id_render::compose::ReportedOverride; 0]
    );
    assert!(
        composed
            .report
            .warnings
            .iter()
            .any(|w| w.message.contains("raw CSS on target `gui` is ignored")),
        "{:?}",
        composed.report.warnings
    );
}

#[test]
fn presentation_override_supersedes_appearance_but_keeps_fallback_decision_5854_s2_1() {
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    let data = ComposeData {
        assertions: vec![assertion(
            BUTTON_PATH,
            "colour-role",
            "accent",
            Specificity::Instance,
        )],
        overrides: vec![OverrideInput::Presentation {
            element_path: BUTTON_PATH.to_string(),
            presentation: "image-button-pack".to_string(),
            specificity: Specificity::Instance,
        }],
        theme: ThemeTables {
            base: theme(&[("accent", "green")]),
            ..Default::default()
        },
        ..Default::default()
    };
    let composed = compose_document(&doc, &target("gui"), &data).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    assert_eq!(button.presentation.as_deref(), Some("image-button-pack"));
    // The assertion set remains, as the fallback standard
    // rendering (#5853 §2.4 via #5854 §2.1 layer 4).
    assert_eq!(button.properties.len(), 1);
    assert_eq!(
        composed.report.presentation_overrides,
        vec![(BUTTON_PATH.to_string(), "image-button-pack".to_string())]
    );
}

#[test]
fn unused_data_entries_warn_decision_5854_s6e() {
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    let data = ComposeData {
        assertions: vec![assertion(
            "document/page[0]/form[0]/button[9]",
            "colour-role",
            "accent",
            Specificity::Instance,
        )],
        overrides: vec![OverrideInput::Style {
            element_path: "document/page[3]".to_string(),
            property: "colour-role".to_string(),
            token: "brand".to_string(),
            specificity: Specificity::Instance,
        }],
        ..Default::default()
    };
    let composed = compose_document(&doc, &target("web"), &data).expect("composes");
    assert_eq!(composed.report.warnings.len(), 2);
    assert!(
        composed
            .report
            .warnings
            .iter()
            .all(|w| w.message.contains("binds no element")),
        "{:?}",
        composed.report.warnings
    );
}

#[test]
fn target_locality_other_targets_declarations_do_not_leak_decision_5854_s2_4() {
    // The same document composed for a target whose data carries
    // no declarations renders layers 1–3 only: no properties, no
    // presentation, no report entries.
    let doc = parse_and_validate(FORM_DOC).expect("builds");
    let composed =
        compose_document(&doc, &target("native"), &ComposeData::default()).expect("composes");
    let button = find(&composed.root, BUTTON_PATH).expect("button present");
    assert_eq!(
        button.properties,
        [] as [id_render::compose::ResolvedProperty; 0]
    );
    assert_eq!(button.presentation, None);
    assert_eq!(
        composed.report.warnings,
        [] as [id_render::compose::CompositionWarning; 0]
    );
    assert_eq!(
        composed.report.reported_overrides,
        [] as [id_render::compose::ReportedOverride; 0]
    );
}

#[test]
fn malformed_raw_css_warns_instead_of_dropping_silently_decision_5854_invariant_9() {
    let src = r#"<document version="1">
  <page title="Settings">
    <form action="save">
      <button action="save">Save<raw kind="css">button { colour-role }</raw></button>
    </form>
  </page>
</document>"#;
    let doc = parse_and_validate(src).expect("builds");
    let composed =
        compose_document(&doc, &target("web"), &ComposeData::default()).expect("composes");
    assert!(
        composed
            .report
            .warnings
            .iter()
            .any(|w| w.message.contains("unparseable raw CSS fragment")),
        "{:?}",
        composed.report.warnings
    );
}

#[test]
fn raw_js_allowlist_blocks_bypass_attempts_and_emits_only_manifest_scripts_on_web() {
    use id_render::compose::{
        ALLOWED_JS_MANIFEST, ComposedNode, is_allowlisted_js, lookup_approved_js,
    };

    let table_entry = ALLOWED_JS_MANIFEST
        .iter()
        .find(|entry| entry.canonical_src == "/try/tables/table-enhance.mjs")
        .expect("table-enhance manifest entry");
    let valid_integrity = table_entry
        .integrity_blake3
        .expect("table-enhance integrity digest");

    // Direct allowlist unit checks: exact canonical_src passes; bypass attempts fail.
    assert!(is_allowlisted_js("/try/tables/table-enhance.mjs", "", ""));
    assert!(is_allowlisted_js(
        "/try/tables/table-enhance.mjs",
        valid_integrity,
        ""
    ));
    assert_eq!(
        lookup_approved_js("/try/tables/table-enhance.mjs", "", "").map(|e| e.id),
        Some("table-enhance")
    );
    assert!(!is_allowlisted_js(
        "https://evil.example/?table-enhance.mjs",
        "",
        ""
    ));
    assert!(!is_allowlisted_js(
        "",
        "",
        "// id-safe-js: table-enhance.mjs\nalert(1)"
    ));
    assert!(!is_allowlisted_js(
        "/try/tables/table-enhance.mjs",
        "",
        "alert(1)"
    ));
    assert!(!is_allowlisted_js(
        "/try/tables/table-enhance.mjs",
        "blake3:0000000000000000000000000000000000000000000000000000000000000000",
        ""
    ));
    assert!(!is_allowlisted_js(
        "/try/tables/../tables/table-enhance.mjs",
        "",
        ""
    ));

    // Validation rules: src/integrity require kind="js", integrity requires blake3:<64-hex>.
    let html_with_src = r#"<document version="1"><page title="P"><raw kind="html" src="/try/tables/table-enhance.mjs"></raw></page></document>"#;
    let err = parse_and_validate(html_with_src).unwrap_err();
    assert!(
        err.iter()
            .any(|e| e.message.contains("only permitted when kind=\"js\"")),
        "{err:?}"
    );
    let bad_integrity = r#"<document version="1"><page title="P"><raw kind="js" src="/try/tables/table-enhance.mjs" integrity="sha256:deadbeef"></raw></page></document>"#;
    let err = parse_and_validate(bad_integrity).unwrap_err();
    assert!(
        err.iter().any(|e| e.message.contains("blake3:<64-hex>")),
        "{err:?}"
    );

    // Valid allowlisted <raw kind="js" src="/try/tables/table-enhance.mjs">:
    // emits <script type="module" src="..."> on web with 0 warnings, drops cleanly off-web.
    let valid_src = format!(
        r#"<document version="1"><page title="P"><raw kind="js" src="/try/tables/table-enhance.mjs" integrity="{valid_integrity}"></raw></page></document>"#
    );
    let valid_doc = parse_and_validate(&valid_src).expect("allowlisted raw js validates");
    let web_composed =
        compose_document(&valid_doc, &target("web"), &ComposeData::default()).expect("composes");
    assert!(
        web_composed.report.warnings.is_empty(),
        "unexpected warnings: {:?}",
        web_composed.report.warnings
    );
    let page = find(&web_composed.root, "document/page[0]").expect("page");
    assert!(
        page.children.iter().any(|child| matches!(
            child,
            ComposedNode::RawHtml(raw)
                if raw.content == "<script type=\"module\" src=\"/try/tables/table-enhance.mjs\"></script>"
        )),
        "expected emitted module script on web target: {:?}",
        page.children
    );

    let native_composed =
        compose_document(&valid_doc, &target("native"), &ComposeData::default()).expect("composes");
    assert!(
        native_composed.report.warnings.is_empty(),
        "non-web drop should produce zero warnings: {:?}",
        native_composed.report.warnings
    );
    let native_page = find(&native_composed.root, "document/page[0]").expect("page");
    assert!(
        native_page.children.is_empty(),
        "non-web target must drop allowlisted JS cleanly: {:?}",
        native_page.children
    );

    // Bypass attempts in document composition emit raw-js-impurity and drop untrusted JS.
    for bypass_doc_src in [
        r#"<document version="1"><page title="P"><raw kind="js" src="https://evil.example/?table-enhance.mjs"></raw></page></document>"#,
        "<document version=\"1\"><page title=\"P\"><raw kind=\"js\">// id-safe-js: table-enhance.mjs\nalert(1)</raw></page></document>",
        r#"<document version="1"><page title="P"><raw kind="js" src="/try/tables/table-enhance.mjs">alert(1)</raw></page></document>"#,
        r#"<document version="1"><page title="P"><raw kind="html"><script>alert(1)</script></raw></page></document>"#,
    ] {
        let bypass_doc = parse_and_validate(bypass_doc_src).expect("bypass doc parses/validates");
        let composed = compose_document(&bypass_doc, &target("web"), &ComposeData::default())
            .expect("composes with warning");
        assert!(
            composed
                .report
                .warnings
                .iter()
                .any(|w| w.message.contains("raw-js-impurity")),
            "expected raw-js-impurity warning for {bypass_doc_src}: {:?}",
            composed.report.warnings
        );
        let page = find(&composed.root, "document/page[0]").expect("page");
        assert!(
            !page.children.iter().any(|node| match node {
                ComposedNode::RawHtml(raw) =>
                    raw.content.contains("script") || raw.content.contains("alert"),
                ComposedNode::Element(el) => el
                    .children
                    .iter()
                    .any(|c| matches!(c, ComposedNode::RawHtml(r) if r.content.contains("script"))),
                ComposedNode::Text(_) => false,
            }),
            "untrusted JS must be dropped from composed output for {bypass_doc_src}: {:?}",
            page.children
        );
    }
}

#[test]
fn raw_html_blocks_inline_event_handlers_and_dangerous_uris_without_false_positives() {
    use id_render::compose::ComposedNode;

    fn has_any_raw_html(el: &id_render::compose::ComposedElement) -> bool {
        el.children.iter().any(|child| match child {
            ComposedNode::RawHtml(_) => true,
            ComposedNode::Element(nested) => has_any_raw_html(nested),
            ComposedNode::Text(_) => false,
        })
    }

    // All untrusted executable HTML vectors MUST emit `raw-js-impurity` and be dropped.
    for payload in [
        r#"<img src="x" onerror="alert(1)">"#,
        r#"<svg onload="alert(1)">"#,
        r#"<div ONCLICK = "evil()">hi</div>"#,
        r#"<img/onmouseover="alert(1)">"#,
        r#"<a href="javascript:alert(1)">click</a>"#,
        "<a href=\"  \tJaVa\nScRiPt:alert(1)\">click</a>",
        r#"<a href="&#106;avascript:alert(1)">click</a>"#,
        r#"<a href="vbscript:msgbox(1)">click</a>"#,
        r#"<a href="data:text/html,<script>alert(1)</script>">click</a>"#,
        r#"<a href="data: text/html;base64,PHNjcmlwdD4=">click</a>"#,
    ] {
        let src = format!(
            r#"<document version="1"><page title="P"><raw kind="html">{payload}</raw></page></document>"#
        );
        let doc = parse_and_validate(&src).expect("raw html doc validates");
        let composed = compose_document(&doc, &target("web"), &ComposeData::default())
            .expect("composes with warning");
        assert!(
            composed
                .report
                .warnings
                .iter()
                .any(|w| w.message.contains("raw-js-impurity")),
            "expected raw-js-impurity warning for {payload}: {:?}",
            composed.report.warnings
        );
        let page = find(&composed.root, "document/page[0]").expect("page");
        assert!(
            !has_any_raw_html(page),
            "untrusted raw html payload must be dropped for {payload}: {:?}",
            page.children
        );
    }

    // Clean benign HTML (including words like `action=`, `button=`, `data-option=`)
    // MUST compose with zero warnings and preserve its RawHtml content.
    for benign in [
        r#"<div class="card" data-option="one"><b>OK</b></div>"#,
        r#"<form action="/submit"><button data-action="save">Go</button></form>"#,
        r#"<p>Plain text mentioning action=1, button=2, and onerror=3 outside tags.</p>"#,
    ] {
        let src = format!(
            r#"<document version="1"><page title="P"><raw kind="html">{benign}</raw></page></document>"#
        );
        let doc = parse_and_validate(&src).expect("benign raw html validates");
        let composed = compose_document(&doc, &target("web"), &ComposeData::default())
            .expect("benign raw html composes");
        assert!(
            composed.report.warnings.is_empty(),
            "unexpected false-positive warning for benign HTML {benign}: {:?}",
            composed.report.warnings
        );
        let page = find(&composed.root, "document/page[0]").expect("page");
        assert!(
            has_any_raw_html(page),
            "benign raw html must be preserved for {benign}: {:?}",
            page.children
        );
    }
}

#[test]
fn raw_html_blocks_html5_comments_leading_zero_entities_srcdoc_depth_scriptable_data_and_quoted_meta_refresh()
 {
    use id_render::compose::ComposedNode;

    fn has_any_raw_html(el: &id_render::compose::ComposedElement) -> bool {
        el.children.iter().any(|child| match child {
            ComposedNode::RawHtml(_) => true,
            ComposedNode::Element(nested) => has_any_raw_html(nested),
            ComposedNode::Text(_) => false,
        })
    }

    let bypass_payloads = [
        // 1. HTML5 comment closers (`<!-->`, `<!--->`, `--!>`)
        r#"<!--><img src="x" onerror="alert(1)">"#,
        r#"<!---><svg onload="alert(1)">"#,
        r#"<!-- harmless --!><img src="x" onerror="alert(1)">"#,
        r#"<!-- --!><a href="javascript:alert(1)">x</a> -->"#,
        // 2. Leading-zero numeric HTML entities (decimal & hex, > 8 digits)
        r#"<a href="&#00000000106;avascript:alert(1)">click</a>"#,
        r#"<a href="&#x0000006a;avascript:alert(1)">click</a>"#,
        r#"<a href="&#0000000000000000106;avascript:alert(1)">click</a>"#,
        r#"<a href="&#x00000000006A;avascript:alert(1)">click</a>"#,
        r#"<a href="java&#0000000009;script:alert(1)">click</a>"#,
        // 3. `srcdoc` nesting fail-closed at depth >= 2 (both malicious and benign inner leaf)
        r#"<iframe srcdoc="<iframe srcdoc='&lt;iframe srcdoc=&quot;&lt;p&gt;deep&lt;/p&gt;&quot;&gt;'>"></iframe>"#,
        r#"<iframe srcdoc="<iframe srcdoc='&lt;iframe srcdoc=&quot;&lt;img src=x onerror=alert(1)&gt;&quot;&gt;'>"></iframe>"#,
        r#"<iframe srcdoc="<iframe srcdoc='&lt;img src=x onerror=alert(1)&gt;'>"></iframe>"#,
        // 4. Scriptable `data:` MIME types across URL attributes (plain, case, whitespace, entity-obfuscated)
        r#"<object data="data:image/svg+xml,<svg onload=alert(1)>"></object>"#,
        r#"<iframe src="data:image/svg+xml;base64,PHN2Zy8+"></iframe>"#,
        r#"<a href="data:application/xhtml+xml,<html/>">x</a>"#,
        r#"<form action="data:text/html;base64,PHNjcmlwdD4="></form>"#,
        "<button formaction=\"  DaTa:\tImAgE/sVg+XmL;base64,PHN2Zy8+\">go</button>",
        r#"<svg><a xlink:href="data:application/xhtml+xml;charset=utf-8,<html/>">x</a></svg>"#,
        r#"<a href="&#00000000100;ata:image&sol;svg&plus;xml,<svg/>">x</a>"#,
        r#"<a href="data:&#x00000061;pplication/xhtml+xml;base64,PHg+">x</a>"#,
        // 5. Quoted, whitespace-padded, entity-encoded, and `url=`-omitted `meta refresh` bypasses
        r#"<meta http-equiv="refresh" content="0; url='javascript:alert(1)'">"#,
        r#"<meta http-equiv="refresh" content='0; url="javascript:alert(1)"'>"#,
        r#"<meta http-equiv="refresh" content="0; URL = &#39;  &#00000000106;avascript:alert(1)&#39;">"#,
        r#"<meta http-equiv="refresh" content="0; url=&quot;vbscript:msgbox(1)&quot;">"#,
        r#"<meta http-equiv="refresh" content="0; url='data:image/svg+xml,<svg/>'">"#,
        r#"<meta http-equiv="refresh" content="0; url=&quot;data:application/xhtml+xml;base64,PHg+&quot;">"#,
        r#"<meta http-equiv="refresh" content="0; url='data:text/html;base64,PHNjcmlwdD4='">"#,
        r#"<meta http-equiv="refresh" content="0; 'javascript:alert(1)'">"#,
        // 6. Leading-dot meta refresh delays, &comma;/&period; entities, and XML data: URIs
        r#"<meta http-equiv="refresh" content=".5;javascript:alert(1)">"#,
        r#"<meta http-equiv="refresh" content=".;javascript:alert(1)">"#,
        r#"<meta http-equiv="refresh" content="0&comma;javascript:alert(1)">"#,
        r#"<meta http-equiv="refresh" content="0&period;5;javascript:alert(1)">"#,
        r#"<iframe src="data:text/xml;base64,PHg6c2NyaXB0IHhtbG5zOng9Imh0dHA6Ly93d3cudzMub3JnLzE5OTkveGh0bWwiPmFsZXJ0KDEpPC94OnNjcmlwdD4="></iframe>"#,
        r#"<object data="data:application/xml;base64,PHg6c2NyaXB0IHhtbG5zOng9Imh0dHA6Ly93d3cudzMub3JnLzE5OTkveGh0bWwiPmFsZXJ0KDEpPC94OnNjcmlwdD4="></object>"#,
        // 7. WHATWG HTML5 §4.2.5.3 whitespace-only separators and multi-dot delays
        r#"<meta http-equiv="refresh" content="0 javascript:alert(1)">"#,
        "<meta http-equiv=\"refresh\" content=\"0\tjavascript:alert(1)\">",
        r#"<meta http-equiv="refresh" content="0&NewLine;javascript:alert(1)">"#,
        r#"<meta http-equiv="refresh" content=".5 javascript:alert(1)">"#,
        r#"<meta http-equiv="refresh" content="0..5;javascript:alert(1)">"#,
        r#"<meta http-equiv="refresh" content="0.5.1;javascript:alert(1)">"#,
        r#"<meta http-equiv="refresh" content="..5;javascript:alert(1)">"#,
    ];

    for payload in bypass_payloads {
        let src = format!(
            r#"<document version="1"><page title="P"><raw kind="html">{payload}</raw></page></document>"#
        );
        let doc = parse_and_validate(&src).expect("raw html bypass doc validates");
        let composed = compose_document(&doc, &target("web"), &ComposeData::default())
            .expect("composes with warning");
        assert!(
            composed
                .report
                .warnings
                .iter()
                .any(|w| w.message.contains("raw-js-impurity")),
            "expected raw-js-impurity warning for bypass {payload}: {:?}",
            composed.report.warnings
        );
        let page = find(&composed.root, "document/page[0]").expect("page");
        assert!(
            !has_any_raw_html(page),
            "bypass payload must be dropped from composed output for {payload}: {:?}",
            page.children
        );
    }

    // Benign equivalents (standard comments, safe data:image/png, shallow benign srcdoc,
    // benign meta refresh to https URL) MUST pass cleanly with zero warnings.
    for benign in [
        r#"<!-- normal comment --><p>Hello</p>"#,
        r#"<!--><b>safe after empty comment</b>"#,
        r#"<img src="data:image/png;base64,iVBORw0KGgo=" alt="pixel">"#,
        r#"<iframe srcdoc="<p>Safe embedded copy</p>"></iframe>"#,
        r#"<meta http-equiv="refresh" content="5; url='https://example.com/next'">"#,
        r#"<meta http-equiv="refresh" content="0; https://example.com">"#,
        r#"<meta name="description" content="0 items in cart">"#,
        r#"<meta name="viewport" content="width=device-width, initial-scale=1">"#,
    ] {
        let src = format!(
            r#"<document version="1"><page title="P"><raw kind="html">{benign}</raw></page></document>"#
        );
        let doc = parse_and_validate(&src).expect("benign raw html validates");
        let composed = compose_document(&doc, &target("web"), &ComposeData::default())
            .expect("benign raw html composes");
        assert!(
            composed.report.warnings.is_empty(),
            "unexpected false-positive warning for benign HTML {benign}: {:?}",
            composed.report.warnings
        );
        let page = find(&composed.root, "document/page[0]").expect("page");
        assert!(
            has_any_raw_html(page),
            "benign raw html must be preserved for {benign}: {:?}",
            page.children
        );
    }
}
