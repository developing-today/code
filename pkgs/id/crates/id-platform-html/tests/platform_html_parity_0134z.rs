//! Cross-platform Roc HTML host multi-app registry ordering, action reset flow,
//! and static asset allowlist traversal tests for `id-platform-html`
//! (Refs #4403, #3447).

use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use id_platform_html::{
    HtmlAppDriver, HtmlPlatformState, html_platform_router, render_view_to_html,
};
use tower::ServiceExt;

struct SuperRocDriver {
    label: String,
    ticks: Mutex<u64>,
}

impl SuperRocDriver {
    fn new(label: &str, initial: u64) -> Self {
        Self {
            label: label.to_owned(),
            ticks: Mutex::new(initial),
        }
    }
}

impl HtmlAppDriver for SuperRocDriver {
    fn view(&self) -> String {
        let count = self.ticks.lock().map_or(0, |g| *g);
        format!(
            r#"{{"kind":"semantic","version":1,"title":"{}","root":{{"kind":"page","attrs":{{"title":"{}: {count}"}},"children":[{{"kind":"text","text":"Ticks={count}"}}]}},"actions":[{{"id":"inc","action":"inc","label":"Inc"}},{{"id":"reset","action":"reset","label":"Reset"}}]}}"#,
            self.label, self.label
        )
    }

    fn handle_input(&self, input: &str) -> String {
        if let Ok(mut guard) = self.ticks.lock() {
            match input.trim() {
                "inc" => *guard = guard.saturating_add(1),
                "reset" => *guard = 0,
                _ => {}
            }
        }
        self.view()
    }
}

#[test]
fn multi_app_registry_maintains_sorted_ids_and_idempotent_reregistration() {
    let state = HtmlPlatformState::new();
    state.register("super-web", Arc::new(SuperRocDriver::new("Web", 1)));
    state.register(
        "android-bridge",
        Arc::new(SuperRocDriver::new("Android", 2)),
    );
    state.register("cli-mirror", Arc::new(SuperRocDriver::new("CLI", 3)));

    assert_eq!(state.len(), 3);
    assert_eq!(
        state.app_ids(),
        vec![
            "android-bridge".to_owned(),
            "cli-mirror".to_owned(),
            "super-web".to_owned(),
        ]
    );

    // Re-registering an existing ID replaces cleanly without duplicating entries.
    state.register("super-web", Arc::new(SuperRocDriver::new("WebV2", 10)));
    assert_eq!(state.len(), 3);
    assert!(state.contains("super-web"));

    let rendered = render_view_to_html("super-web", "Parity check", "/native/super-web");
    assert!(rendered.contains("Parity check"));
    assert!(rendered.contains("/native/super-web"));
    assert!(rendered.contains("<form"));
}

#[tokio::test]
async fn router_handles_inc_reset_actions_and_blocks_disallowed_static_paths() -> Result<()> {
    let state = HtmlPlatformState::new();
    state.register("super-app", Arc::new(SuperRocDriver::new("Super", 3)));
    let app = html_platform_router(state);

    // POST action=inc advances 3 -> 4
    let inc_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/native/super-app")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("action=inc"))?,
        )
        .await
        .map_err(|err| anyhow!("{err}"))?;
    assert_eq!(inc_res.status(), StatusCode::OK);
    let inc_body = String::from_utf8(to_bytes(inc_res.into_body(), 1024 * 1024).await?.to_vec())?;
    assert!(inc_body.contains("Ticks=4"));

    // POST action=reset returns counter to 0
    let reset_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/native/super-app")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("action=reset"))?,
        )
        .await
        .map_err(|err| anyhow!("{err}"))?;
    assert_eq!(reset_res.status(), StatusCode::OK);
    let reset_body =
        String::from_utf8(to_bytes(reset_res.into_body(), 1024 * 1024).await?.to_vec())?;
    assert!(reset_body.contains("Ticks=0"));

    // Non-allowlisted static paths return 404 with nosniff header
    for blocked in [
        "/static/roc-web-wasm/index.html",
        "/static/roc-web-wasm/app.wasm",
        "/static/roc-web-wasm/..%2Fsecret.txt",
    ] {
        let res = app
            .clone()
            .oneshot(Request::builder().uri(blocked).body(Body::empty())?)
            .await
            .map_err(|err| anyhow!("{err}"))?;
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            res.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
    }
    Ok(())
}
