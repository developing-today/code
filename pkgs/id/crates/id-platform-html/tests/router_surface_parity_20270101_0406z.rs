//! Additive integration tests for `id_platform_html` Axum router contracts,
//! POST field precedence, allowlisted `roc-web-wasm` static assets, semantic
//! vs plain-text HTML5 lowering, and `site_equivalents` metadata/spectator
//! invariants (Refs #21555, Refs #18621).

use std::error::Error;
use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use id_platform_html::site_equivalents::{
    AnonymousAccess, AnonymousError, GuestAction, MetadataError, SiteMetadata,
};
use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};
use tower::ServiceExt;

#[derive(Debug)]
struct EchoDriver {
    last_input: Mutex<String>,
}

impl EchoDriver {
    fn new(initial: &str) -> Self {
        Self {
            last_input: Mutex::new(initial.to_owned()),
        }
    }
}

impl HtmlAppDriver for EchoDriver {
    fn view(&self) -> String {
        self.last_input
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn handle_input(&self, input: &str) -> String {
        if let Ok(mut guard) = self.last_input.lock() {
            *guard = format!("handled:{input}");
            return guard.clone();
        }
        String::new()
    }
}

async fn read_body_string(body: Body) -> Result<String, Box<dyn Error>> {
    let bytes = to_bytes(body, 1024 * 1024).await?;
    Ok(String::from_utf8(bytes.to_vec())?)
}

#[tokio::test]
async fn index_declares_non_world_surface_and_lists_sorted_apps() -> Result<(), Box<dyn Error>> {
    let state = HtmlPlatformState::new();
    state.register("beta", Arc::new(EchoDriver::new("b")));
    state.register("alpha", Arc::new(EchoDriver::new("a")));
    let app = html_platform_router(state);

    let resp = app
        .oneshot(Request::get("/").body(Body::empty())?)
        .await?;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = read_body_string(resp.into_body()).await?;

    assert!(body.contains("Standalone app surface - not a world session"));
    let alpha_pos = body
        .find("/native/alpha")
        .ok_or("missing /native/alpha link on index")?;
    let beta_pos = body
        .find("/native/beta")
        .ok_or("missing /native/beta link on index")?;
    assert!(alpha_pos < beta_pos, "index app links must be sorted");
    Ok(())
}

#[tokio::test]
async fn native_routes_enforce_404_and_post_field_precedence() -> Result<(), Box<dyn Error>> {
    let state = HtmlPlatformState::new();
    state.register("echo", Arc::new(EchoDriver::new("boot")));
    let app = html_platform_router(state);

    let missing_get = app
        .clone()
        .oneshot(Request::get("/native/missing").body(Body::empty())?)
        .await?;
    assert_eq!(missing_get.status(), StatusCode::NOT_FOUND);
    assert!(
        read_body_string(missing_get.into_body())
            .await?
            .contains("unknown app: missing")
    );

    let missing_post = app
        .clone()
        .oneshot(
            Request::post("/native/missing")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("action=noop"))?,
        )
        .await?;
    assert_eq!(missing_post.status(), StatusCode::NOT_FOUND);

    let cases = [
        ("action=act1&input=in1&move=mv1&command=cmd1", "handled:act1"),
        ("input=in2&move=mv2&command=cmd2", "handled:in2"),
        ("move=mv3&command=cmd3", "handled:mv3"),
        ("command=cmd4", "handled:cmd4"),
        ("custom=val5", "val5"),
    ];
    for (form_body, expected_substr) in cases {
        let resp = app
            .clone()
            .oneshot(
                Request::post("/native/echo")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(form_body))?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        let html = read_body_string(resp.into_body()).await?;
        assert!(
            html.contains(expected_substr),
            "expected '{expected_substr}' in response for '{form_body}'"
        );
    }
    Ok(())
}

#[tokio::test]
async fn static_roc_web_wasm_handler_serves_allowlist_and_blocks_unknown_files()
-> Result<(), Box<dyn Error>> {
    let app = html_platform_router(HtmlPlatformState::new());

    let allowed = [
        ("embed.mjs", "text/javascript; charset=utf-8"),
        ("runtime.mjs", "text/javascript; charset=utf-8"),
        ("renderer.mjs", "text/javascript; charset=utf-8"),
        ("styles.css", "text/css; charset=utf-8"),
    ];
    for (file, expected_ct) in allowed {
        let resp = app
            .clone()
            .oneshot(
                Request::get(format!("/static/roc-web-wasm/{file}"))
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(expected_ct)
        );
        assert_eq!(
            resp.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            resp.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );
    }

    let denied = app
        .oneshot(
            Request::get("/static/roc-web-wasm/secret.env")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        denied
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(read_body_string(denied.into_body()).await?, "not found");
    Ok(())
}

#[test]
fn semantic_html_lowering_and_site_equivalents_respect_safety_contracts()
-> Result<(), MetadataError> {
    let semantic_json = r#"{"kind":"semantic","version":1,"title":"ZeroWasm","root":{"kind":"page","attrs":{"title":"Main"},"children":[{"kind":"text","text":"Ready"}]},"actions":[{"id":"go","action":"go","label":"Go"}]}"#;
    let html = render_view_to_html("zw", semantic_json, "/native/zw");
    assert!(html.contains("Ready"));
    assert!(html.contains("/native/zw"));
    assert!(!html.contains("<script"));

    let escaped = render_view_to_html("plain", "<img src=x onerror=1>", "/native/plain");
    assert!(escaped.contains("&lt;img src=x onerror=1&gt;"));
    assert!(!escaped.contains("<img src=x onerror=1>"));

    let root_rel = SiteMetadata {
        title: "Docs".to_owned(),
        description: Some("Root-relative URLs".to_owned()),
        canonical_url: Some("/docs".to_owned()),
        og_type: None,
        og_image_url: Some("/assets/og.png".to_owned()),
        atom_feed_url: Some("/docs/feed.atom".to_owned()),
    };
    let head = root_rel.render_head()?;
    assert!(head.contains("href=\"/docs\""));
    assert!(head.contains("content=\"/assets/og.png\""));
    assert!(head.contains("href=\"/docs/feed.atom\""));

    assert_eq!(
        SiteMetadata::default().render_head().err(),
        Some(MetadataError::EmptyTitle)
    );

    let spectator = AnonymousAccess::spectator(["/native/pub".to_owned()]);
    assert_eq!(spectator.authorize("/native/pub", GuestAction::Read), Ok(()));
    assert_eq!(
        spectator.authorize("/native/priv", GuestAction::Read),
        Err(AnonymousError::RouteNotDeclared)
    );
    assert_eq!(
        spectator.authorize("/native/pub", GuestAction::Write),
        Err(AnonymousError::ExceedsCeiling)
    );
    Ok(())
}
