#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_core::graph::link_display::{
    Answer, FrameError, Graph, GraphData, Intent, LinkData, ObjectData, QueryIn, Readers,
    UriShape, build_frame, respond,
};

#[test]
fn all_five_intents_and_target_not_in_frame_errors() {
    for (name, intent) in [
        ("identify", Intent::Identify),
        ("identify-link", Intent::IdentifyLink),
        ("open", Intent::Open),
        ("inspect-link", Intent::InspectLink),
        ("focus", Intent::Focus),
    ] {
        assert_eq!(Intent::parse(name), Some(intent));
    }
    assert_eq!(Intent::parse("delete"), None);

    let g = Graph::new(GraphData {
        areas: BTreeMap::from([("pub".to_owned(), Readers::Everyone("public".to_owned()))]),
        objects: vec![
            ObjectData {
                object_id: "a".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-01T00:00:00Z".to_owned(),
                title: Some("A".to_owned()),
                body: Some("Body A".to_owned()),
            },
            ObjectData {
                object_id: "a2".to_owned(),
                kind: "note".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
                title: Some("A2".to_owned()),
                body: Some("Body A2".to_owned()),
            },
            ObjectData {
                object_id: "b".to_owned(),
                kind: "note".to_owned(),
                author: "bob".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-03T00:00:00Z".to_owned(),
                title: Some("B".to_owned()),
                body: None,
            },
        ],
        links: vec![
            LinkData {
                object_id: "sup".to_owned(),
                verb: "supersede".to_owned(),
                source: "a2".to_owned(),
                target: "a".to_owned(),
                author: "alice".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-02T00:00:00Z".to_owned(),
            },
            LinkData {
                object_id: "l1".to_owned(),
                verb: "reply".to_owned(),
                source: "b".to_owned(),
                target: "a".to_owned(),
                author: "bob".to_owned(),
                area: "pub".to_owned(),
                created_claim: "2026-01-03T00:00:00Z".to_owned(),
            },
        ],
    });

    let frame = build_frame(
        &g,
        "v",
        &QueryIn {
            focus: "a".to_owned(),
            ..QueryIn::default()
        },
    )
    .unwrap();

    let id_ans = respond(&g, &frame, Intent::Identify, "a").unwrap();
    assert!(!id_ans.frame_changes());
    assert!(matches!(id_ans, Answer::Identify { show, .. } if show.claim_untrusted));

    let link_ans = respond(&g, &frame, Intent::IdentifyLink, "l1").unwrap();
    assert!(!link_ans.frame_changes());
    assert!(matches!(link_ans, Answer::IdentifyLink { show, .. } if show.verb == "reply"));

    // Edited node opens as Head (chain root id); unedited opens as Obj.
    assert_eq!(
        respond(&g, &frame, Intent::Open, "a").unwrap(),
        Answer::Navigate {
            object: "a".to_owned(),
            uri_shape: UriShape::Head,
        }
    );
    assert_eq!(
        respond(&g, &frame, Intent::Open, "b").unwrap(),
        Answer::Navigate {
            object: "b".to_owned(),
            uri_shape: UriShape::Obj,
        }
    );
    assert_eq!(
        respond(&g, &frame, Intent::InspectLink, "l1").unwrap(),
        Answer::Navigate {
            object: "l1".to_owned(),
            uri_shape: UriShape::Obj,
        }
    );

    let focus_ans = respond(&g, &frame, Intent::Focus, "b").unwrap();
    assert!(focus_ans.frame_changes());
    assert!(matches!(focus_ans, Answer::Refocus(ref f) if f.focus == "b"));

    assert_eq!(
        respond(&g, &frame, Intent::Identify, "missing"),
        Err(FrameError::TargetNotInFrame)
    );
}
