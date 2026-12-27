//! Integration tests for `id_platform_html` registry, lowering, routing, and static asset allowlist
//! (#21555, #18621).

use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use id_platform_html::{HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html};
use tower::ServiceExt;

struct CounterDriver {
    count: Mutex<u64>,
}

impl CounterDriver {
    fn new(initial: u64) -> Self {
        Self {
            count: Mutex::new(initial),
        }
    }
}

impl HtmlAppDriver for CounterDriver {
    fn view(&self) -> String {
        let n = self.count.lock().map_or(0, |g| *g);
        format!(
            r#"{{"kind":"semantic","version":1,"title":"Counter","root":{{"kind":"page","attrs":{{"title":"Count: {n}"}},"children":[{{"kind":"text","text":"Value={n}"}}]}},"actions":[{{"id":"inc","action":"inc","label":"Increment"}}]}}"#
        )
    }

    fn handle_input(&self, input: &str) -> String {
        if let Ok(mut guard) = self.count.lock() {
            match input.trim() {
                "inc" => *guard += 1,
                "reset" => *guard = 0,
                _ => {}
            }
        }
        self.view()
    }
}

#[test]
fn html_platform_state_registry_sorts_ids_and_unregisters_cleanly() {
    let state = HtmlPlatformState::new();
    assert!(state.is_empty());
    assert_eq!(state.len(), 0);
    assert!(!state.contains("beta"));

    state.register("zeta", Arc::new(CounterDriver::new(1)));
    state.register("alpha", Arc::new(CounterDriver::new(2)));
    assert!(!state.is_empty());
    assert_eq!(state.len(), 2);
    assert!(state.contains("alpha"));
    assert_eq!(state.app_ids(), vec!["alpha".to_owned(), "zeta".to_owned()]);
    assert!(format!("{state:?}").contains("app_count: 2"));

    assert!(state.unregister("alpha"));
    assert!(!state.unregister("alpha"));
    assert_eq!(state.app_ids(), vec!["zeta".to_owned()]);
}

#[test]
fn render_view_to_html_handles_semantic_json_and_plain_text() {
    let semantic = r#"{"kind":"semantic","version":1,"title":"Demo","root":{"kind":"page","children":[{"kind":"text","text":"Hello Roc"}]},"actions":[{"id":"go","action":"go","label":"Go"}]}"#;
    let html = render_view_to_html("demo", semantic, "/native/demo");
    assert!(html.contains("Hello Roc"));
    assert!(html.contains("/native/demo"));

    let plain = render_view_to_html("notes", "Plain text body", "/native/notes");
    assert!(plain.contains("Plain text body"));
    assert!(plain.contains("/native/notes"));
    assert!(plain.contains("<form"));
}

#[tokio::test]
async fn router_serves_index_native_get_post_and_404_for_unknown_apps() -> Result<()> {
    let state = HtmlPlatformState::new();
    state.register("counter", Arc::new(CounterDriver::new(5)));
    let app = html_platform_router(state);

    // Index lists registered app and non-world surface notice
    let idx_res = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty())?)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    assert_eq!(idx_res.status(), StatusCode::OK);
    let idx_body = String::from_utf8(to_bytes(idx_res.into_body(), 1024 * 1024).await?.to_vec())?;
    assert!(idx_body.contains("/native/counter"));
    assert!(idx_body.contains("not a world session"));

    // GET /native/counter renders initial value
    let get_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/native/counter")
                .body(Body::empty())?,
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    assert_eq!(get_res.status(), StatusCode::OK);
    let get_body = String::from_utf8(to_bytes(get_res.into_body(), 1024 * 1024).await?.to_vec())?;
    assert!(get_body.contains("Value=5"));

    // POST /native/counter with action=inc increments counter
    let post_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/native/counter")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("action=inc"))?,
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    assert_eq!(post_res.status(), StatusCode::OK);
    let post_body =
        String::from_utf8(to_bytes(post_res.into_body(), 1024 * 1024).await?.to_vec())?;
    assert!(post_body.contains("Value=6"));

    // Unknown app returns 404 on both GET and POST
    let missing_get = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/native/missing")
                .body(Body::empty())?,
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    assert_eq!(missing_get.status(), StatusCode::NOT_FOUND);

    let missing_post = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/native/missing")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("input=hi"))?,
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    assert_eq!(missing_post.status(), StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn router_enforces_static_roc_web_wasm_allowlist_headers() -> Result<()> {
    let app = html_platform_router(HtmlPlatformState::new());

    for (file, expected_ct) in [
        ("embed.mjs", "text/javascript; charset=utf-8"),
        ("runtime.mjs", "text/javascript; charset=utf-8"),
        ("renderer.mjs", "text/javascript; charset=utf-8"),
        ("styles.css", "text/css; charset=utf-8"),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/static/roc-web-wasm/{file}"))
                    .body(Body::empty())?,
            )
            .await
            .map_err(|e| anyhow!("{e}"))?;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(expected_ct)
        );
        assert_eq!(
            res.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            res.headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-cache")
        );
    }

    let denied = app
        .oneshot(
            Request::builder()
                .uri("/static/roc-web-wasm/secret.txt")
                .body(Body::empty())?,
        )
        .await
        .map_err(|e| anyhow!("{e}"))?;
    assert_eq!(denied.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        denied
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    Ok(())
}
