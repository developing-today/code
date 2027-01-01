//! Integration contract tests for `id-platform-html` (`roc-html`) lowering,
//! HTTP router input precedence, and `site_equivalents` fail-closed policies.
//!
//! Refs #21555, #18621.

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use id_core::world_presentation::{WorldSurface, parse_surface};
use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};
use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html, to_render_doc,
};
use id_render::lower_semantic::SemanticDocNode;
use tower::ServiceExt;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct RecordingDriver {
    last_input: Mutex<String>,
}

impl RecordingDriver {
    fn new(initial: &str) -> Self {
        Self {
            last_input: Mutex::new(initial.to_owned()),
        }
    }
}

impl HtmlAppDriver for RecordingDriver {
    fn view(&self) -> String {
        let current = self
            .last_input
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        format!("recorded:{current}")
    }

    fn handle_input(&self, input: &str) -> String {
        if let Ok(mut guard) = self.last_input.lock() {
            *guard = input.to_owned();
        }
        self.view()
    }
}

#[test]
fn to_render_doc_converts_scalar_attrs_text_and_actions() -> TestResult {
    let raw = r#"{
        "kind": "semantic",
        "version": 1,
        "title": "Parity Board",
        "root": {
            "kind": "page",
            "attrs": {
                "title": "Board",
                "active": true,
                "count": 42,
                "optional": null
            },
            "children": [
                "inline fragment",
                {
                    "kind": "text",
                    "text": "hello world"
                }
            ]
        },
        "actions": [
            { "id": "act-1", "action": "step", "label": "Step Forward" }
        ]
    }"#;

    let parsed = parse_surface(raw)?;
    let Some(WorldSurface::Semantic(surface)) = parsed else {
        return Err("expected Semantic surface".into());
    };

    let doc = to_render_doc(&surface);
    assert_eq!(doc.title, "Parity Board");
    assert_eq!(doc.actions.len(), 1);
    assert_eq!(doc.actions[0].id, "act-1");
    assert_eq!(doc.actions[0].action, "step");
    assert_eq!(doc.actions[0].label, "Step Forward");

    match doc.root {
        SemanticDocNode::Element {
            kind,
            attrs,
            children,
            ..
        } => {
            assert_eq!(kind, "page");
            assert_eq!(attrs.get("title").map(String::as_str), Some("Board"));
            assert_eq!(attrs.get("active").map(String::as_str), Some("true"));
            assert_eq!(attrs.get("count").map(String::as_str), Some("42"));
            assert_eq!(attrs.get("optional").map(String::as_str), Some(""));
            assert_eq!(children.len(), 2);
            assert!(matches!(&children[0], SemanticDocNode::Text(s) if s == "inline fragment"));
        }
        SemanticDocNode::Text(_) => return Err("expected page Element root".into()),
    }
    Ok(())
}

#[test]
fn render_view_to_html_handles_semantic_v2_and_plain_fallback_cleanly() {
    let semantic_v2 = r#"{
        "kind": "semantic",
        "version": 2,
        "title": "Telemetry",
        "root": {
            "kind": "page",
            "children": [
                { "kind": "meter", "attrs": { "label": "Load", "value": 4, "max": 10 } },
                { "kind": "sparkline", "attrs": { "title": "Trend", "points": "1,4,2" } },
                { "kind": "audio-cue", "attrs": { "cue": "chime", "caption": "Ready chime", "gain": 0.5 } }
            ]
        },
        "actions": []
    }"#;
    let html_v2 = render_view_to_html("telemetry", semantic_v2, "/native/telemetry");
    assert!(html_v2.contains("<meter min=\"0\" max=\"10\" value=\"4\" aria-label=\"Load\">"));
    assert!(html_v2.contains("<figure class=\"id-sparkline\">"));
    assert!(html_v2.contains("data-audio-cue=\"1\""));
    assert!(html_v2.contains("[Ready chime]"));
    assert!(!html_v2.contains("<script"));

    let plain = render_view_to_html("plain-app", "a < b & c", "/native/plain-app");
    assert!(plain.contains("<h1>plain-app</h1>"));
    assert!(plain.contains("<pre>a &lt; b &amp; c</pre>"));
    assert!(plain.contains("<form method=\"post\" action=\"/native/plain-app\">"));
    assert!(plain.contains("name=\"input\""));
    assert!(plain.contains(">Send</button>"));
    assert!(!plain.contains("<script"));
    assert!(!plain.contains("WebAssembly"));
}

#[tokio::test]
async fn router_enforces_post_field_precedence_and_registry_lifecycle() -> TestResult {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert!(format!("{state:?}").contains("app_count: 0"));

    state.register("beta", Arc::new(RecordingDriver::new("init")));
    state.register("alpha", Arc::new(RecordingDriver::new("init")));
    assert_eq!(state.len(), 2);
    assert_eq!(state.app_ids(), vec!["alpha".to_owned(), "beta".to_owned()]);
    assert!(state.contains("alpha"));
    assert!(format!("{state:?}").contains("app_count: 2"));

    let router = html_platform_router(state.clone());

    let missing_get = router
        .clone()
        .oneshot(Request::get("/native/missing").body(Body::empty())?)
        .await?;
    assert_eq!(missing_get.status(), StatusCode::NOT_FOUND);
    let missing_body =
        String::from_utf8(to_bytes(missing_get.into_body(), 64 * 1024).await?.to_vec())?;
    assert_eq!(missing_body, "unknown app: missing");

    let missing_post = router
        .clone()
        .oneshot(
            Request::post("/native/missing")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("action=go"))?,
        )
        .await?;
    assert_eq!(missing_post.status(), StatusCode::NOT_FOUND);

    // Precedence: action > input > move > command > sorted JSON object fallback
    let cases = [
        ("action=act&input=in&move=mv&command=cmd", "recorded:act"),
        ("input=in&move=mv&command=cmd", "recorded:in"),
        ("move=mv&command=cmd", "recorded:mv"),
        ("command=cmd&extra=x", "recorded:cmd"),
        (
            "zeta=2&alpha=1",
            "recorded:{&quot;alpha&quot;:&quot;1&quot;,&quot;zeta&quot;:&quot;2&quot;}",
        ),
    ];
    for (form_body, expected_needle) in cases {
        let resp = router
            .clone()
            .oneshot(
                Request::post("/native/alpha")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from(form_body))?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let html = String::from_utf8(to_bytes(resp.into_body(), 64 * 1024).await?.to_vec())?;
        assert!(
            html.contains(expected_needle),
            "form `{form_body}` did not yield `{expected_needle}` in `{html}`"
        );
    }

    assert!(state.unregister("alpha"));
    assert!(!state.unregister("alpha"));
    assert_eq!(state.app_ids(), vec!["beta".to_owned()]);
    Ok(())
}

#[test]
fn site_metadata_escapes_all_fields_and_rejects_disallowed_urls_everywhere() -> TestResult {
    let base = SiteMetadata {
        title: "Ops & <Status> 'Live'".to_owned(),
        description: Some("Track \"nodes\" & <alerts>".to_owned()),
        canonical_url: Some("https://example.org/status?a=1&b=2".to_owned()),
        og_type: Some("article\"<x>".to_owned()),
        og_image_url: Some("http://example.org/img.png".to_owned()),
        atom_feed_url: Some("/status/feed.atom".to_owned()),
    };
    assert!(base.has_atom_feed());
    assert_eq!(base.effective_og_type(), "article\"<x>");

    let head = base.render_head()?;
    assert!(head.contains("<title>Ops &amp; &lt;Status&gt; &#39;Live&#39;</title>"));
    assert!(head.contains("content=\"Track &quot;nodes&quot; &amp; &lt;alerts&gt;\""));
    assert!(head.contains("href=\"https://example.org/status?a=1&amp;b=2\""));
    assert!(head.contains("property=\"og:type\" content=\"article&quot;&lt;x&gt;\""));
    assert!(head.contains("property=\"og:image\" content=\"http://example.org/img.png\""));
    assert!(head.contains("href=\"/status/feed.atom\""));
    assert!(!head.contains("<Status>"));

    let mut empty = base.clone();
    empty.title = " \t\n ".to_owned();
    let empty_err = empty.render_head().err();
    assert_eq!(empty_err, Some(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert_eq!(
        MetadataError::EmptyTitle.to_string(),
        "a site must declare a non-empty title"
    );

    let rejected_urls = [
        "javascript:alert(1)",
        "data:text/html,hi",
        "vbscript:msgbox(1)",
        "//cdn.example.org/x",
        "relative/feed.atom",
        "ftp://example.org/file",
        "",
    ];
    for bad in rejected_urls {
        let mut m1 = base.clone();
        m1.canonical_url = Some(bad.to_owned());
        assert_eq!(
            m1.render_head(),
            Err(MetadataError::BadUrl),
            "canonical {bad}"
        );

        let mut m2 = base.clone();
        m2.og_image_url = Some(bad.to_owned());
        assert_eq!(
            m2.render_head(),
            Err(MetadataError::BadUrl),
            "og_image {bad}"
        );

        let mut m3 = base.clone();
        m3.atom_feed_url = Some(bad.to_owned());
        assert_eq!(
            m3.render_head(),
            Err(MetadataError::BadUrl),
            "atom_feed {bad}"
        );
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    assert_eq!(
        MetadataError::BadUrl.to_string(),
        "a metadata URL must be http(s) or root-relative"
    );
    Ok(())
}

#[test]
fn anonymous_access_enforces_fail_closed_refusal_precedence() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/native/public"));
    assert_eq!(
        closed.authorize("/native/public", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    // NotEnabled takes precedence over Write when spectator mode is disabled.
    assert_eq!(
        closed.authorize("/native/public", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );

    let open = AnonymousAccess::spectator([
        "/native/public".to_owned(),
        "/native/public".to_owned(),
        "/native/status".to_owned(),
    ]);
    assert!(open.is_enabled());
    assert_eq!(open.route_count(), 2);
    assert!(open.allows_read_route("/native/public"));
    assert!(open.allows_read_route("/native/status"));
    assert!(!open.allows_read_route("/native/private"));

    assert_eq!(open.authorize("/native/public", GuestAction::Read), Ok(()));
    assert_eq!(
        open.authorize("/native/public", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    // Write refusal takes precedence over undeclared route when enabled.
    assert_eq!(
        open.authorize("/native/private", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(
        open.authorize("/native/private", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );

    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
    assert_eq!(
        AnonymousError::NotEnabled.to_string(),
        "this site does not allow public-anonymous access"
    );
    assert_eq!(
        AnonymousError::ExceedsCeiling.to_string(),
        "anonymous access is read-only"
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.to_string(),
        "this route is not open to anonymous readers"
    );
}
