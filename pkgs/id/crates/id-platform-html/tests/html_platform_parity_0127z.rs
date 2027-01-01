//! Cross-platform parity and website-equivalents regression suite for
//! `id-platform-html` (`roc-html`) (Refs #21555, #18621, #25105).
//!
//! Covers semantic HTML5 + WASM-in-HTML lowering, plain-text fallback escaping,
//! `HtmlPlatformState` registry lifecycle, `html_platform_router` GET/POST/404
//! handling, escaped `SiteMetadata::render_head`, disallowed URL rejection, and
//! fail-closed `AnonymousAccess` spectator read-only enforcement.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};
use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};
use tower::ServiceExt as _;

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct CounterDriver {
    count: AtomicU64,
}

impl CounterDriver {
    const fn new(initial: u64) -> Self {
        Self {
            count: AtomicU64::new(initial),
        }
    }
}

impl HtmlAppDriver for CounterDriver {
    fn view(&self) -> String {
        let current = self.count.load(Ordering::SeqCst);
        format!("count={current}")
    }

    fn handle_input(&self, input: &str) -> String {
        if input == "inc" {
            self.count.fetch_add(1, Ordering::SeqCst);
        }
        self.view()
    }
}

#[test]
fn render_view_to_html_handles_semantic_json_and_legacy_plain_text_fallback() {
    let semantic_json = r#"{
        "kind": "semantic/1",
        "title": "Roc Counter",
        "root": {
            "kind": "page",
            "attrs": {},
            "children": [
                { "kind": "heading", "attrs": { "level": 1 }, "text": "Counter App", "children": [] },
                { "kind": "embed-slot", "attrs": { "kind": "wasm", "app": "counter" }, "text": "Fallback view", "children": [] }
            ]
        },
        "actions": [
            { "id": "inc", "action": "inc", "label": "Increment" }
        ]
    }"#;
    let html = render_view_to_html("counter", semantic_json, "/native/counter");
    assert!(html.contains("<!DOCTYPE html>") || html.contains("<!doctype html>"));
    assert!(html.contains("Counter App"));
    assert!(html.contains("/native/counter"));

    let plain = render_view_to_html("notes", "a < b & c > d", "/native/notes");
    assert!(plain.contains("a &lt; b &amp; c &gt; d"));
    assert!(plain.contains("/native/notes"));
    assert!(plain.contains("<form"));
}

#[test]
fn html_platform_state_registry_register_contains_sorted_ids_and_unregister() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.contains("beta"));
    assert!(state.app_ids().is_empty());

    state.register("zebra", Arc::new(CounterDriver::new(1)));
    state.register("alpha", Arc::new(CounterDriver::new(2)));
    state.register("mid", Arc::new(CounterDriver::new(3)));

    assert!(!state.is_empty());
    assert_eq!(state.len(), 3);
    assert!(state.contains("alpha"));
    assert_eq!(
        state.app_ids(),
        vec!["alpha".to_owned(), "mid".to_owned(), "zebra".to_owned()]
    );
    assert!(format!("{state:?}").contains("app_count: 3"));

    assert!(state.unregister("mid"));
    assert!(!state.unregister("mid"));
    assert_eq!(state.len(), 2);
    assert!(!state.contains("mid"));
}

#[tokio::test]
async fn html_platform_router_serves_index_get_post_and_404_routes() -> TestResult {
    let state = HtmlPlatformState::new();
    state.register("counter", Arc::new(CounterDriver::new(10)));
    let app = html_platform_router(state);

    // Index page advertises the #18621 standalone non-world surface and registered app.
    let index_resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty())?)
        .await?;
    assert_eq!(index_resp.status(), StatusCode::OK);
    let index_bytes = to_bytes(index_resp.into_body(), 1_048_576).await?;
    let index_html = String::from_utf8(index_bytes.to_vec())?;
    assert!(index_html.contains("Standalone app surface"));
    assert!(index_html.contains("/native/counter"));

    // GET /native/counter renders initial driver state.
    let get_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/native/counter")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(get_resp.status(), StatusCode::OK);
    let get_bytes = to_bytes(get_resp.into_body(), 1_048_576).await?;
    let get_html = String::from_utf8(get_bytes.to_vec())?;
    assert!(get_html.contains("count=10"));

    // POST /native/counter with action=inc advances driver state.
    let post_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/native/counter")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("action=inc"))?,
        )
        .await?;
    assert_eq!(post_resp.status(), StatusCode::OK);
    let post_bytes = to_bytes(post_resp.into_body(), 1_048_576).await?;
    let post_html = String::from_utf8(post_bytes.to_vec())?;
    assert!(post_html.contains("count=11"));

    // Unknown app returns 404.
    let missing_resp = app
        .oneshot(
            Request::builder()
                .uri("/native/does-not-exist")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[test]
fn site_metadata_render_head_escapes_all_fields_and_defaults_og_type() -> TestResult {
    let mut meta = SiteMetadata {
        title: "Drew's <Roc> & \"HTML\" Hub".to_owned(),
        description: Some("Fast <zero-wasm> & 'clean' pages".to_owned()),
        canonical_url: Some("https://example.org/hub?a=1&b=2".to_owned()),
        og_type: None,
        og_image_url: Some("/assets/og.png".to_owned()),
        atom_feed_url: None,
    };

    assert!(!meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "website");

    let head = meta.render_head()?;
    assert!(head.contains("<title>Drew&#39;s &lt;Roc&gt; &amp; &quot;HTML&quot; Hub</title>"));
    assert!(head.contains("Fast &lt;zero-wasm&gt; &amp; &#39;clean&#39; pages"));
    assert!(head.contains("href=\"https://example.org/hub?a=1&amp;b=2\""));
    assert!(head.contains("property=\"og:type\" content=\"website\""));
    assert!(head.contains("property=\"og:image\" content=\"/assets/og.png\""));
    assert!(!head.contains("application/atom+xml"));

    meta.og_type = Some("article".to_owned());
    meta.atom_feed_url = Some("/hub/feed.atom".to_owned());
    assert!(meta.has_atom_feed());
    assert_eq!(meta.effective_og_type(), "article");
    let head_with_atom = meta.render_head()?;
    assert!(head_with_atom.contains("property=\"og:type\" content=\"article\""));
    assert!(head_with_atom.contains("type=\"application/atom+xml\""));
    assert!(head_with_atom.contains("href=\"/hub/feed.atom\""));
    Ok(())
}

#[test]
fn site_metadata_rejects_empty_title_and_disallowed_url_schemes_across_all_url_fields() {
    let blank_title = SiteMetadata {
        title: "   \t\n ".to_owned(),
        ..SiteMetadata::default()
    };
    assert_eq!(blank_title.render_head(), Err(MetadataError::EmptyTitle));
    assert_eq!(MetadataError::EmptyTitle.class(), "empty_title");
    assert!(!MetadataError::EmptyTitle.to_string().is_empty());

    let bad_urls = [
        "javascript:alert(1)",
        "data:text/html,<script>",
        "//scheme-relative.example/p",
        "relative/no-leading-slash",
        "ftp://example.org/file",
    ];
    for bad in bad_urls {
        let m_canon = SiteMetadata {
            title: "Valid".to_owned(),
            canonical_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_canon.render_head(), Err(MetadataError::BadUrl));

        let m_img = SiteMetadata {
            title: "Valid".to_owned(),
            og_image_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_img.render_head(), Err(MetadataError::BadUrl));

        let m_atom = SiteMetadata {
            title: "Valid".to_owned(),
            atom_feed_url: Some(bad.to_owned()),
            ..SiteMetadata::default()
        };
        assert_eq!(m_atom.render_head(), Err(MetadataError::BadUrl));
    }
    assert_eq!(MetadataError::BadUrl.class(), "bad_url");
    assert!(!MetadataError::BadUrl.to_string().is_empty());
}

#[test]
fn anonymous_access_fail_closed_default_and_spectator_read_only_ceiling() {
    let closed = AnonymousAccess::default();
    assert!(!closed.is_enabled());
    assert_eq!(closed.route_count(), 0);
    assert!(!closed.allows_read_route("/native/weather"));
    assert_eq!(
        closed.authorize("/native/weather", GuestAction::Read),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(
        closed.authorize("/native/weather", GuestAction::Write),
        Err(AnonymousError::NotEnabled)
    );
    assert_eq!(AnonymousError::NotEnabled.class(), "not_enabled");

    let open = AnonymousAccess::spectator([
        "/native/weather".to_owned(),
        "/native/status".to_owned(),
        "/native/weather".to_owned(),
    ]);
    assert!(open.is_enabled());
    assert_eq!(open.route_count(), 2);
    assert!(open.allows_read_route("/native/weather"));
    assert!(open.allows_read_route("/native/status"));
    assert!(!open.allows_read_route("/native/admin"));

    assert_eq!(open.authorize("/native/weather", GuestAction::Read), Ok(()));
    assert_eq!(
        open.authorize("/native/weather", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    assert_eq!(AnonymousError::ExceedsCeiling.class(), "exceeds_ceiling");

    assert_eq!(
        open.authorize("/native/admin", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        AnonymousError::RouteNotDeclared.class(),
        "route_not_declared"
    );
}
