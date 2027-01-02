//! Standalone zero-WASM semantic HTML5 + WASM-in-HTML platform (`roc-html`).
//!
//! Serves pure Roc apps emitting `WorldSurface::Semantic` (`Ui.roc`) natively
//! as semantic HTML5 + ARIA + `<form>` POSTs with **zero WebAssembly and zero
//! terminal emulator**. When an app explicitly declares `<embed-slot kind="wasm">`,
//! lowers that slot to `<roc-wasm-app>` paired with a `<noscript>` semantic
//! fallback (embedding the WASM platform cleanly inside the HTML platform).
//!
//! The [`site_equivalents`] module (#21555, `IDEA-0605`) adds the
//! website-equivalents serving leg: escaped declarative SEO, OpenGraph, and
//! Atom `<head>` metadata (rejecting non-`http(s)`/non-root-relative URLs)
//! and an explicit, fail-closed public-anonymous read-only spectator mode.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use axum::Router;
use axum::extract::{Form, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use id_core::world_presentation::{
    SemanticAction, SemanticNode, SemanticSurface, WorldSurface, parse_surface,
};
use id_render::lower_semantic::{
    HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode, lower_semantic_html,
};
use serde_json::Value;
use tokio::net::TcpListener;

pub mod site_equivalents;

/// Convert a validated `id-core` [`SemanticSurface`] into `id-render`'s
/// target-neutral [`SemanticDoc`].
#[must_use]
pub fn to_render_doc(surface: &SemanticSurface) -> SemanticDoc {
    SemanticDoc {
        title: surface.title.clone(),
        root: convert_node(&surface.root),
        actions: surface.actions.iter().map(convert_action).collect(),
    }
}

fn convert_action(action: &SemanticAction) -> SemanticDocAction {
    SemanticDocAction {
        id: action.id.clone(),
        action: action.action.clone(),
        label: action.label.clone(),
    }
}

fn value_to_attr_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn convert_node(node: &SemanticNode) -> SemanticDocNode {
    match node {
        SemanticNode::TextFragment(s) => SemanticDocNode::Text(s.clone()),
        SemanticNode::Element(el) => SemanticDocNode::Element {
            kind: el.kind.clone(),
            attrs: el
                .attrs
                .iter()
                .map(|(k, v)| (k.clone(), value_to_attr_string(v)))
                .collect(),
            text: el.text.clone(),
            children: el.children.iter().map(convert_node).collect(),
        },
    }
}

/// Module script tag auto-attached when rendered HTML contains `data-table-caps`.
pub const TABLE_ENHANCE_SCRIPT_TAG: &str =
    "<script type=\"module\" src=\"/try/tables/table-enhance.mjs\"></script>";

fn maybe_attach_table_enhance_script(mut html: String) -> String {
    if html.contains("data-table-caps") && !html.contains("/try/tables/table-enhance.mjs") {
        if let Some(pos) = html.rfind("</body>") {
            html.insert_str(pos, TABLE_ENHANCE_SCRIPT_TAG);
        } else {
            html.push_str(TABLE_ENHANCE_SCRIPT_TAG);
        }
    }
    html
}

/// Render any guest view string (`semantic/1` JSON, `screen/1`, `text/1`, or
/// legacy plain text) into a native HTML5 document.
#[must_use]
pub fn render_view_to_html(app_id: &str, raw_view: &str, action_route: &str) -> String {
    match parse_surface(raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = to_render_doc(&surface);
            maybe_attach_table_enhance_script(lower_semantic_html(
                &doc,
                &HtmlLowerOptions {
                    action_route: action_route.to_owned(),
                    full_document: true,
                    wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
                },
            ))
        }
        Ok(Some(other)) => render_text_view_to_html(app_id, other.text_projection(), action_route),
        _ => render_text_view_to_html(app_id, raw_view.to_owned(), action_route),
    }
}

fn render_text_view_to_html(app_id: &str, text: String, action_route: &str) -> String {
    let doc = SemanticDoc {
        title: app_id.to_owned(),
        root: SemanticDocNode::Element {
            kind: "page".to_owned(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![
                SemanticDocNode::Element {
                    kind: "heading".to_owned(),
                    attrs: BTreeMap::from([("level".to_owned(), "1".to_owned())]),
                    text: Some(app_id.to_owned()),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "pre".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(text),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "form".to_owned(),
                    attrs: BTreeMap::from([("action".to_owned(), action_route.to_owned())]),
                    text: None,
                    children: vec![
                        SemanticDocNode::Element {
                            kind: "field".to_owned(),
                            attrs: BTreeMap::from([
                                ("name".to_owned(), "input".to_owned()),
                                ("label".to_owned(), "Input".to_owned()),
                            ]),
                            text: None,
                            children: Vec::new(),
                        },
                        SemanticDocNode::Element {
                            kind: "button".to_owned(),
                            attrs: BTreeMap::new(),
                            text: Some("Send".to_owned()),
                            children: Vec::new(),
                        },
                    ],
                },
            ],
        },
        actions: Vec::new(),
    };
    lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: action_route.to_owned(),
            full_document: true,
            wasm_embed_script: None,
        },
    )
}

/// Pure host callback interface allowing any Roc/Wasm/Rust app driver to plug
/// directly into the standalone `roc-html` HTTP server.
pub trait HtmlAppDriver: Send + Sync {
    /// Return the current view string (`semantic/1` JSON or plain text).
    fn view(&self) -> String;
    /// Apply a form/action input string and return the updated view string.
    fn handle_input(&self, input: &str) -> String;
}

/// Shared state for [`html_platform_router`].
#[derive(Clone, Default)]
pub struct HtmlPlatformState {
    apps: Arc<Mutex<BTreeMap<String, Arc<dyn HtmlAppDriver>>>>,
}

impl std::fmt::Debug for HtmlPlatformState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.apps.lock().map_or(0, |g| g.len());
        f.debug_struct("HtmlPlatformState")
            .field("app_count", &count)
            .finish()
    }
}

impl HtmlPlatformState {
    /// Create an empty `roc-html` app registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an app driver under `app_id`.
    pub fn register(&self, app_id: impl Into<String>, driver: Arc<dyn HtmlAppDriver>) {
        if let Ok(mut guard) = self.apps.lock() {
            guard.insert(app_id.into(), driver);
        }
    }

    fn get_driver(&self, app_id: &str) -> Option<Arc<dyn HtmlAppDriver>> {
        self.apps.lock().ok()?.get(app_id).cloned()
    }

    /// Number of registered app drivers.
    #[must_use]
    pub fn len(&self) -> usize {
        self.apps.lock().map_or(0, |g| g.len())
    }

    /// Whether no app drivers are currently registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether an app driver is registered under `app_id`.
    #[must_use]
    pub fn contains(&self, app_id: &str) -> bool {
        self.apps.lock().is_ok_and(|g| g.contains_key(app_id))
    }

    /// Sorted list of registered app IDs.
    #[must_use]
    pub fn app_ids(&self) -> Vec<String> {
        self.list_ids()
    }

    /// Unregister the app driver under `app_id`, returning `true` if one was removed.
    pub fn unregister(&self, app_id: &str) -> bool {
        self.apps
            .lock()
            .ok()
            .and_then(|mut g| g.remove(app_id))
            .is_some()
    }

    fn list_ids(&self) -> Vec<String> {
        self.apps
            .lock()
            .map(|g| g.keys().cloned().collect())
            .unwrap_or_default()
    }
}

/// Build an Axum [`Router`] serving registered apps natively.
///
/// Exposes `/native/{app}`, allowlisted `roc-web-wasm` embed assets at
/// `/static/roc-web-wasm/{file}`, the semantic table enhancer at
/// `/try/tables/table-enhance.mjs`, and an index page at `/`.
pub fn html_platform_router(state: HtmlPlatformState) -> Router {
    Router::new()
        .route("/", get(index_handler))
        .route("/native/{app}", get(get_app_handler).post(post_app_handler))
        .route(
            "/static/roc-web-wasm/{file}",
            get(static_roc_web_wasm_handler),
        )
        .route(
            "/try/tables/table-enhance.mjs",
            get(static_table_enhance_handler),
        )
        .with_state(state)
}

/// Serve registered apps on `listener` using [`html_platform_router`] until
/// the listener stops accepting connections.
pub async fn serve_html(listener: TcpListener, state: HtmlPlatformState) -> Result<()> {
    axum::serve(listener, html_platform_router(state)).await?;
    Ok(())
}

async fn index_handler(State(state): State<HtmlPlatformState>) -> Html<String> {
    let items: Vec<SemanticDocNode> = state
        .list_ids()
        .into_iter()
        .map(|id| SemanticDocNode::Element {
            kind: "item".to_owned(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![SemanticDocNode::Element {
                kind: "link".to_owned(),
                attrs: BTreeMap::from([("to".to_owned(), format!("/native/{id}"))]),
                text: Some(id),
                children: Vec::new(),
            }],
        })
        .collect();
    let doc = SemanticDoc {
        title: "Native HTML Apps".to_owned(),
        root: SemanticDocNode::Element {
            kind: "page".to_owned(),
            attrs: BTreeMap::from([("title".to_owned(), "Native HTML Apps".to_owned())]),
            text: None,
            children: vec![
                // #18621 surface declaration, visible before a client
                // opens any app: this platform is a separate, non-world
                // surface.
                SemanticDocNode::Element {
                    kind: "text".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(
                        "Standalone app surface - not a world session: apps here run \
                         outside any world, with no world authority, history, or journal."
                            .to_owned(),
                    ),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "list".to_owned(),
                    attrs: BTreeMap::from([("kind".to_owned(), "unordered".to_owned())]),
                    text: None,
                    children: items,
                },
            ],
        },
        actions: Vec::new(),
    };
    Html(lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: "/".to_owned(),
            full_document: true,
            wasm_embed_script: None,
        },
    ))
}

async fn get_app_handler(
    State(state): State<HtmlPlatformState>,
    Path(app_id): Path<String>,
) -> Response {
    let Some(driver) = state.get_driver(&app_id) else {
        return (StatusCode::NOT_FOUND, format!("unknown app: {app_id}")).into_response();
    };
    let raw = driver.view();
    let route = format!("/native/{app_id}");
    Html(render_view_to_html(&app_id, &raw, &route)).into_response()
}

async fn post_app_handler(
    State(state): State<HtmlPlatformState>,
    Path(app_id): Path<String>,
    Form(fields): Form<BTreeMap<String, String>>,
) -> Response {
    let Some(driver) = state.get_driver(&app_id) else {
        return (StatusCode::NOT_FOUND, format!("unknown app: {app_id}")).into_response();
    };
    let payload = fields
        .get("action")
        .or_else(|| fields.get("input"))
        .or_else(|| fields.get("move"))
        .or_else(|| fields.get("command"))
        .cloned()
        .unwrap_or_else(|| serde_json::to_string(&fields).unwrap_or_default());
    let raw = driver.handle_input(&payload);
    let route = format!("/native/{app_id}");
    Html(render_view_to_html(&app_id, &raw, &route)).into_response()
}

/// Serve strictly allowlisted `roc-web-wasm` browser host assets embedded at compile time
/// for semantic HTML documents containing `<embed-slot kind="wasm">`.
async fn static_roc_web_wasm_handler(Path(file): Path<String>) -> Response {
    const EMBED_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/embed.mjs"
    ));
    const RUNTIME_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/runtime.mjs"
    ));
    const RENDERER_MJS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/renderer.mjs"
    ));
    const STYLES_CSS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/roc-web-wasm/web/styles.css"
    ));

    let (content_type, body) = match file.as_str() {
        "embed.mjs" => ("text/javascript; charset=utf-8", EMBED_MJS),
        "runtime.mjs" => ("text/javascript; charset=utf-8", RUNTIME_MJS),
        "renderer.mjs" => ("text/javascript; charset=utf-8", RENDERER_MJS),
        "styles.css" => ("text/css; charset=utf-8", STYLES_CSS),
        _ => {
            return (
                StatusCode::NOT_FOUND,
                [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
                "not found",
            )
                .into_response();
        }
    };

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
        .into_response()
}

const TABLE_ENHANCE_MJS: &str = include_str!("../assets/table-enhance.mjs");

/// Serve the repo-published semantic table enhancement module embedded at
/// compile time for pages containing `data-table-caps`.
async fn static_table_enhance_handler() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        TABLE_ENHANCE_MJS,
    )
        .into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    struct CounterDriver(Mutex<u64>);

    impl HtmlAppDriver for CounterDriver {
        fn view(&self) -> String {
            let n = *self.0.lock().unwrap();
            format!(
                r#"{{"kind":"semantic","version":1,"title":"Counter","root":{{"kind":"page","attrs":{{"title":"Count: {n}"}},"children":[{{"kind":"text","text":"Value={n}"}}]}},"actions":[{{"id":"inc","action":"inc","label":"Increment"}}]}}"#
            )
        }

        fn handle_input(&self, input: &str) -> String {
            if input.trim() == "inc" {
                *self.0.lock().unwrap() += 1;
            }
            self.view()
        }
    }

    #[tokio::test]
    async fn serves_zero_wasm_semantic_html_and_handles_form_post() {
        let state = HtmlPlatformState::new();
        state.register("counter", Arc::new(CounterDriver(Mutex::new(0))));
        let app = html_platform_router(state);

        let resp = app
            .clone()
            .oneshot(Request::get("/native/counter").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = String::from_utf8(
            to_bytes(resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(body.contains("Value=0"));
        assert!(!body.contains("WebAssembly"));
        assert!(!body.contains("<script"));

        let post_resp = app
            .oneshot(
                Request::post("/native/counter")
                    .header("content-type", "application/x-www-form-urlencoded")
                    .body(Body::from("action=inc"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post_resp.status(), StatusCode::OK);
        let body2 = String::from_utf8(
            to_bytes(post_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(body2.contains("Value=1"));
    }

    struct PlainTextDriver(Mutex<String>);

    impl HtmlAppDriver for PlainTextDriver {
        fn view(&self) -> String {
            self.0.lock().unwrap().clone()
        }

        fn handle_input(&self, input: &str) -> String {
            let mut guard = self.0.lock().unwrap();
            *guard = format!("last={input}");
            guard.clone()
        }
    }

    async fn http_exchange(addr: std::net::SocketAddr, request: &[u8]) -> std::io::Result<String> {
        let stream = tokio::net::TcpStream::connect(addr).await?;
        let mut written = 0usize;
        while written < request.len() {
            stream.writable().await?;
            match stream.try_write(&request[written..]) {
                Ok(n) => written += n,
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(err) => return Err(err),
            }
        }

        let mut response = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            stream.readable().await?;
            match stream.try_read(&mut buf) {
                Ok(0) => break,
                Ok(n) => response.extend_from_slice(&buf[..n]),
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(err) => return Err(err),
            }
        }
        Ok(String::from_utf8(response).unwrap())
    }

    #[tokio::test]
    async fn serve_html_serves_real_tcp_requests_and_plain_text_forms() {
        let state = HtmlPlatformState::new();
        state.register(
            "plain",
            Arc::new(PlainTextDriver(Mutex::new("initial-board".to_owned()))),
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(serve_html(listener, state));

        // #18621: the index, visible before a client opens any app,
        // declares this platform a separate, non-world surface.
        let index = http_exchange(
            addr,
            b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
        assert!(index.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(index.contains("/native/plain"));
        assert!(
            index.contains("not a world session"),
            "index must declare the non-world surface: {index}"
        );
        assert!(index.contains("no world authority, history, or journal"));
        assert!(!index.contains("<script"));
        assert!(!index.contains("WebAssembly"));

        let view = http_exchange(
            addr,
            b"GET /native/plain HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await
        .unwrap();
        assert!(view.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(view.contains("<h1>plain</h1>"));
        assert!(view.contains("<pre>initial-board</pre>"));
        assert!(view.contains("<form method=\"post\" action=\"/native/plain\">"));
        assert!(view.contains("name=\"input\""));
        assert!(view.contains(">Send</button>"));
        assert!(!view.contains("<script"));
        assert!(!view.contains("WebAssembly"));
        assert!(!view.contains('\x1b'));

        for (body, expected) in [
            ("input=0", "last=0"),
            ("move=e2e4", "last=e2e4"),
            ("command=status", "last=status"),
        ] {
            let req = format!(
                "POST /native/plain HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let post = http_exchange(addr, req.as_bytes()).await.unwrap();
            assert!(post.starts_with("HTTP/1.1 200 OK\r\n"));
            assert!(post.contains(expected), "expected {expected} in {post}");
            assert!(!post.contains("<script"));
        }

        handle.abort();
    }

    #[tokio::test]
    async fn serves_allowlisted_roc_web_wasm_assets_and_rejects_unknown_files() {
        let app = html_platform_router(HtmlPlatformState::new());

        for (file, expected_ct, needle) in [
            (
                "embed.mjs",
                "text/javascript; charset=utf-8",
                "registerRocWasmApp",
            ),
            (
                "runtime.mjs",
                "text/javascript; charset=utf-8",
                "WebWasmApp",
            ),
            (
                "renderer.mjs",
                "text/javascript; charset=utf-8",
                "renderSurface",
            ),
            ("styles.css", "text/css; charset=utf-8", ":root"),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::get(format!("/static/roc-web-wasm/{file}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "expected 200 for {file}");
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
            let body = String::from_utf8(
                to_bytes(resp.into_body(), 1024 * 1024)
                    .await
                    .unwrap()
                    .to_vec(),
            )
            .unwrap();
            assert!(body.contains(needle), "expected {needle} in {file}");
        }

        for rejected in [
            "does-not-exist.mjs",
            "app.mjs",
            "index.html",
            "..%2fCargo.toml",
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::get(format!("/static/roc-web-wasm/{rejected}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::NOT_FOUND,
                "expected 404 for {rejected}"
            );
            assert_eq!(
                resp.headers()
                    .get(header::X_CONTENT_TYPE_OPTIONS)
                    .and_then(|v| v.to_str().ok()),
                Some("nosniff")
            );
        }
    }

    #[test]
    fn semantic_v2_tables_agree_between_core_and_render() {
        assert_eq!(
            id_core::world_presentation::ALLOWED_SEMANTIC_V2_KINDS,
            id_render::semantic_v2::SEMANTIC_V2_KINDS
        );
        assert_eq!(
            id_core::world_presentation::SEMANTIC_TONES,
            id_render::semantic_v2::TONES
        );
        assert_eq!(
            id_core::world_presentation::MAX_SPARKLINE_POINTS,
            id_render::semantic_v2::MAX_SPARKLINE_POINTS
        );
    }

    #[test]
    fn semantic_v2_view_renders_natively_end_to_end() {
        let view = r#"{"kind":"semantic","version":2,"title":"Ops","root":{"kind":"page","children":[
            {"kind":"meter","attrs":{"label":"Queue","value":7,"max":20}},
            {"kind":"sparkline","attrs":{"title":"Latency","points":"3,1,2"}}
        ]},"actions":[]}"#;
        let html = render_view_to_html("ops", view, "/ops/action");
        assert!(
            html.contains("<meter min=\"0\" max=\"20\" value=\"7\" aria-label=\"Queue\">"),
            "{html}"
        );
        assert!(html.contains("<figure class=\"id-sparkline\">"), "{html}");
        assert!(html.contains("<tr><td>3</td><td>2</td></tr>"), "{html}");
    }

    #[test]
    fn semantic_v2_audio_view_renders_natively_end_to_end() {
        let view = r#"{"kind":"semantic","version":2,"title":"Stage Audio","root":{"kind":"page","children":[
            {"kind":"audio-cue","attrs":{"cue":"bell","caption":"Harbor bell","gain":0.75}},
            {"kind":"speech-utterance","attrs":{"speaker":"Captain"},"text":"Cast off"},
            {"kind":"music-score","attrs":{"title":"Sea Shanty","format":"midi","tempo":120}},
            {"kind":"ambient-loop","attrs":{"caption":"Harbor surf","gain":0.5}},
            {"kind":"spatial-source","attrs":{"caption":"Buoy","x":2,"y":0,"z":-4}}
        ]},"actions":[]}"#;
        let html = render_view_to_html("stage", view, "/stage/action");
        assert!(html.contains("data-audio-cue=\"1\""), "{html}");
        assert!(html.contains("[Harbor bell]"), "{html}");
        assert!(
            html.contains("<p class=\"id-speech\" role=\"status\" aria-live=\"polite\"><strong>Captain: </strong>Cast off</p>"),
            "{html}"
        );
        assert!(html.contains("data-music-score=\"1\""), "{html}");
        assert!(html.contains("data-ambient-loop=\"1\""), "{html}");
        assert!(html.contains("data-spatial-source=\"1\""), "{html}");
    }

    #[test]
    fn html_platform_state_registry_queries_and_unregister() {
        struct StubHtmlDriver;

        impl HtmlAppDriver for StubHtmlDriver {
            fn view(&self) -> String {
                "ok".to_owned()
            }

            fn handle_input(&self, _input: &str) -> String {
                "ok".to_owned()
            }
        }

        let state = HtmlPlatformState::new();
        assert!(state.is_empty());
        assert_eq!(state.len(), 0);
        assert!(!state.contains("notes"));
        assert!(state.app_ids().is_empty());
        assert!(!state.unregister("notes"));

        state.register("zebra", Arc::new(StubHtmlDriver));
        state.register("alpha", Arc::new(StubHtmlDriver));
        assert!(!state.is_empty());
        assert_eq!(state.len(), 2);
        assert!(state.contains("alpha"));
        assert!(state.contains("zebra"));
        assert_eq!(
            state.app_ids(),
            vec!["alpha".to_owned(), "zebra".to_owned()]
        );

        assert!(state.unregister("alpha"));
        assert!(!state.unregister("alpha"));
        assert_eq!(state.len(), 1);
        assert!(!state.contains("alpha"));
        assert_eq!(state.app_ids(), vec!["zebra".to_owned()]);
    }

    #[test]
    fn auto_attaches_table_enhance_script_only_when_data_table_caps_present() {
        let plain_view = r#"{"kind":"semantic","version":2,"title":"Plain","root":{"kind":"page","children":[{"kind":"table","children":[{"kind":"row","children":[{"kind":"cell","text":"A"}]}]}]},"actions":[]}"#;
        let plain_html = render_view_to_html("plain", plain_view, "/plain/action");
        assert!(!plain_html.contains("data-table-caps"), "{plain_html}");
        assert!(
            !plain_html.contains("/try/tables/table-enhance.mjs"),
            "{plain_html}"
        );

        let caps_view = r#"{"kind":"semantic","version":2,"title":"Caps","root":{"kind":"page","children":[{"kind":"table","attrs":{"sortable":true,"resizable":true},"children":[{"kind":"row","children":[{"kind":"cell","text":"A"}]}]}]},"actions":[]}"#;
        let caps_html = render_view_to_html("caps", caps_view, "/caps/action");
        assert!(caps_html.contains("data-table-caps"), "{caps_html}");
        assert!(
            caps_html.contains(TABLE_ENHANCE_SCRIPT_TAG),
            "{caps_html}"
        );
        assert_eq!(
            caps_html.matches("/try/tables/table-enhance.mjs").count(),
            1,
            "{caps_html}"
        );
    }

    #[tokio::test]
    async fn serves_table_enhance_script_clean_title_and_semantic_table_structure() {
        struct TableDriver;

        impl HtmlAppDriver for TableDriver {
            fn view(&self) -> String {
                r#"{"kind":"semantic","version":2,"title":"Leaderboard","root":{"kind":"page","children":[{"kind":"table","attrs":{"title":"Scores","sortable":true,"resizable":true,"default-sort":"Score:desc"},"children":[{"kind":"row","children":[{"kind":"cell","attrs":{"kind":"header"},"text":"Player"},{"kind":"cell","attrs":{"kind":"header"},"text":"Score"}]},{"kind":"row","children":[{"kind":"cell","text":"Ada"},{"kind":"cell","text":"10"}]},{"kind":"row","children":[{"kind":"cell","text":"Grace"},{"kind":"cell","text":"42"}]}]}]},"actions":[]}"#
                    .to_owned()
            }

            fn handle_input(&self, _input: &str) -> String {
                self.view()
            }
        }

        let state = HtmlPlatformState::new();
        state.register("scores", Arc::new(TableDriver));
        let app = html_platform_router(state);

        // 1. Index uses clean "Native HTML Apps" title (no "roc-html" user-facing title).
        let index_resp = app
            .clone()
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(index_resp.status(), StatusCode::OK);
        let index_body = String::from_utf8(
            to_bytes(index_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(
            index_body.contains("<title>Native HTML Apps</title>"),
            "{index_body}"
        );
        assert!(!index_body.contains("roc-html Apps"), "{index_body}");

        // 2. GET /try/tables/table-enhance.mjs returns 200 OK with JS headers & module source.
        let js_resp = app
            .clone()
            .oneshot(
                Request::get("/try/tables/table-enhance.mjs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(js_resp.status(), StatusCode::OK);
        assert_eq!(
            js_resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/javascript; charset=utf-8")
        );
        assert_eq!(
            js_resp
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        let js_body = String::from_utf8(
            to_bytes(js_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(js_body.contains("export function enhanceTable"), "{js_body}");

        // 3. Semantic table renders <thead>, <tbody>, data-table-caps, default sort, and script tag.
        let page_resp = app
            .oneshot(Request::get("/native/scores").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(page_resp.status(), StatusCode::OK);
        let html = String::from_utf8(
            to_bytes(page_resp.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(html.contains("data-table-caps=\"sortable resizable\""), "{html}");
        assert!(html.contains("data-default-sort=\"Score:desc\""), "{html}");
        assert!(
            html.contains("<thead><tr><th scope=\"col\">Player</th><th scope=\"col\">Score</th></tr></thead>"),
            "{html}"
        );
        assert!(
            html.contains("<tbody><tr><td>Grace</td><td>42</td></tr><tr><td>Ada</td><td>10</td></tr></tbody>"),
            "{html}"
        );
        assert!(html.contains(TABLE_ENHANCE_SCRIPT_TAG), "{html}");
    }

    #[test]
    fn embedded_table_enhance_matches_id_explorer_source() {
        // Oracle: inside a monorepo checkout, the crate-local vendored asset
        // (`assets/table-enhance.mjs`, kept inside `pkgs/id/` so Docker builds
        // are self-contained) must equal `pkgs/id-explorer/tables/table-enhance.mjs`
        // byte-for-byte. Inside a `pkgs/id`-only Docker context the sibling file
        // is absent and this check is a no-op.
        let monorepo_copy = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../id-explorer/tables/table-enhance.mjs");
        if monorepo_copy.exists() {
            let canonical = std::fs::read_to_string(&monorepo_copy)
                .expect("monorepo table-enhance.mjs should be readable UTF-8");
            assert_eq!(
                TABLE_ENHANCE_MJS,
                canonical,
                "pkgs/id/crates/id-platform-html/assets/table-enhance.mjs drifted from {}",
                monorepo_copy.display()
            );
        }
    }
}
