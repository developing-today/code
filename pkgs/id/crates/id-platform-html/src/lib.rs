//! Standalone zero-WASM semantic HTML5 + WASM-in-HTML platform (`roc-html`).
//!
//! Serves pure Roc apps emitting `WorldSurface::Semantic` (`Ui.roc`) natively
//! as semantic HTML5 + ARIA + `<form>` POSTs with **zero WebAssembly and zero
//! terminal emulator**. When an app explicitly declares `<embed-slot kind="wasm">`,
//! lowers that slot to `<roc-wasm-app>` paired with a `<noscript>` semantic
//! fallback (embedding the WASM platform cleanly inside the HTML platform).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use id_core::world_presentation::{
    SemanticAction, SemanticNode, SemanticSurface, WorldSurface, parse_surface,
};
use id_render::lower_semantic::{
    HtmlLowerOptions, SemanticDoc, SemanticDocAction, SemanticDocNode, lower_semantic_html,
};
use serde_json::Value;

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

/// Render any guest view string (`semantic/1` JSON, `screen/1`, `text/1`, or
/// legacy plain text) into a native HTML5 document.
#[must_use]
pub fn render_view_to_html(app_id: &str, raw_view: &str, action_route: &str) -> String {
    match parse_surface(raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = to_render_doc(&surface);
            lower_semantic_html(
                &doc,
                &HtmlLowerOptions {
                    action_route: action_route.to_owned(),
                    full_document: true,
                    wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
                },
            )
        }
        Ok(Some(other)) => {
            let text = other.text_projection();
            let doc = SemanticDoc {
                title: app_id.to_owned(),
                root: SemanticDocNode::Element {
                    kind: "pre".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(text),
                    children: Vec::new(),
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
        _ => {
            let doc = SemanticDoc {
                title: app_id.to_owned(),
                root: SemanticDocNode::Element {
                    kind: "pre".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(raw_view.to_owned()),
                    children: Vec::new(),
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
    }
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

    fn list_ids(&self) -> Vec<String> {
        self.apps
            .lock()
            .map(|g| g.keys().cloned().collect())
            .unwrap_or_default()
    }
}

/// Build an Axum [`Router`] serving registered apps natively at `/native/{app}`
/// and an index page at `/`.
pub fn html_platform_router(state: HtmlPlatformState) -> Router {
    Router::new()
        .route("/", get(index_handler))
        .route("/native/{app}", get(get_app_handler).post(post_app_handler))
        .with_state(state)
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
        title: "roc-html Apps".to_owned(),
        root: SemanticDocNode::Element {
            kind: "page".to_owned(),
            attrs: BTreeMap::from([("title".to_owned(), "Native HTML Apps".to_owned())]),
            text: None,
            children: vec![SemanticDocNode::Element {
                kind: "list".to_owned(),
                attrs: BTreeMap::from([("kind".to_owned(), "unordered".to_owned())]),
                text: None,
                children: items,
            }],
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
    let payload = fields.get("action").cloned().unwrap_or_else(|| {
        fields
            .get("input")
            .cloned()
            .unwrap_or_else(|| serde_json::to_string(&fields).unwrap_or_default())
    });
    let raw = driver.handle_input(&payload);
    let route = format!("/native/{app_id}");
    Html(render_view_to_html(&app_id, &raw, &route)).into_response()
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
}
