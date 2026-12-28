//! Integration tests for `id_render::semantic_v2` deterministic degradation into `semantic/1`.
//!
//! Refs #21537, #5855.

use std::borrow::Cow;
use std::collections::BTreeMap;

use id_render::lower_semantic::SemanticDocNode;
use id_render::semantic_v2::{
    Charset, MAX_SPARKLINE_POINTS, METER_BAR_CELLS, SEMANTIC_V2_KINDS, TONES, contains_v2, degrade,
    degrade_cow, is_v2_kind,
};

fn elem(
    kind: &str,
    attrs: &[(&str, &str)],
    text: Option<&str>,
    children: Vec<SemanticDocNode>,
) -> SemanticDocNode {
    let mut map = BTreeMap::new();
    for (k, v) in attrs {
        map.insert((*k).to_owned(), (*v).to_owned());
    }
    SemanticDocNode::Element {
        kind: kind.to_owned(),
        attrs: map,
        text: text.map(str::to_owned),
        children,
    }
}

fn collect_all_text(node: &SemanticDocNode, out: &mut String) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(s),
        SemanticDocNode::Element { text, children, .. } => {
            if let Some(t) = text {
                out.push_str(t);
            }
            for child in children {
                collect_all_text(child, out);
            }
        }
    }
}

#[test]
fn v2_predicates_and_degrade_cow_borrow_pure_semantic_v1_trees() {
    assert_eq!(TONES, &["info", "success", "warning", "error"]);
    assert_eq!(METER_BAR_CELLS, 10);
    assert_eq!(MAX_SPARKLINE_POINTS, 512);

    for kind in SEMANTIC_V2_KINDS {
        assert!(is_v2_kind(kind));
    }
    assert!(!is_v2_kind("page"));
    assert!(!is_v2_kind("text"));
    assert!(!is_v2_kind("link"));

    let pure_v1 = elem(
        "page",
        &[("title", "Pure V1")],
        None,
        vec![elem("text", &[], Some("Hello"), vec![])],
    );
    assert!(!contains_v2(&pure_v1));
    assert!(matches!(
        degrade_cow(&pure_v1, Charset::Unicode),
        Cow::Borrowed(_)
    ));

    let with_badge = elem(
        "page",
        &[],
        None,
        vec![elem(
            "badge",
            &[("tone", "success")],
            Some("Online"),
            vec![],
        )],
    );
    assert!(contains_v2(&with_badge));
    assert!(matches!(
        degrade_cow(&with_badge, Charset::Ascii),
        Cow::Owned(_)
    ));
}

#[test]
fn degrade_eliminates_all_v2_kinds_deterministically_for_unicode_and_ascii() {
    let doc = elem(
        "page",
        &[("title", "Telemetry")],
        None,
        vec![
            elem(
                "meter",
                &[
                    ("value", "75"),
                    ("max", "100"),
                    ("label", "Battery"),
                    ("unit", "%"),
                ],
                None,
                vec![],
            ),
            elem("badge", &[("tone", "info")], Some("Synced"), vec![]),
            elem(
                "toast",
                &[("tone", "warning")],
                Some("High latency"),
                vec![],
            ),
            elem(
                "sparkline",
                &[("points", "10,20,15,30"), ("title", "RTT"), ("unit", "ms")],
                None,
                vec![],
            ),
            elem(
                "tree",
                &[("label", "Nodes")],
                None,
                vec![elem(
                    "tree-item",
                    &[("label", "edge-1"), ("expanded", "false")],
                    None,
                    vec![elem("tree-item", &[("label", "worker-a")], None, vec![])],
                )],
            ),
            elem(
                "audio-cue",
                &[("caption", "Sync complete chime")],
                None,
                vec![],
            ),
            elem(
                "speech-utterance",
                &[("speaker", "System")],
                Some("Deployment healthy"),
                vec![],
            ),
        ],
    );

    assert!(contains_v2(&doc));

    let uni_a = degrade(&doc, Charset::Unicode);
    let uni_b = degrade(&doc, Charset::Unicode);
    assert_eq!(uni_a, uni_b);
    assert!(!contains_v2(&uni_a));

    let asc_a = degrade(&doc, Charset::Ascii);
    let asc_b = degrade(&doc, Charset::Ascii);
    assert_eq!(asc_a, asc_b);
    assert!(!contains_v2(&asc_a));

    // Verify badge -> strong and toast -> alert mappings on direct nodes.
    let badge_out = degrade(
        &elem("badge", &[("tone", "success")], Some("OK"), vec![]),
        Charset::Ascii,
    );
    assert!(matches!(
        badge_out,
        SemanticDocNode::Element { ref kind, .. } if kind == "strong"
    ));
    let toast_out = degrade(
        &elem("toast", &[("tone", "error")], Some("Failed"), vec![]),
        Charset::Ascii,
    );
    assert!(matches!(
        toast_out,
        SemanticDocNode::Element { ref kind, .. } if kind == "alert"
    ));

    // ASCII degradation must produce strictly ASCII text content.
    let mut ascii_text = String::new();
    collect_all_text(&asc_a, &mut ascii_text);
    assert!(ascii_text.is_ascii());
    assert!(ascii_text.contains("Battery"));
    assert!(ascii_text.contains("Deployment healthy"));
}
