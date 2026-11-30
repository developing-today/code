//! Standalone RFC 1436 Gopher platform server (`roc-gopher`) and semantic
//! HTML web-compat gateway.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use id_core::world_presentation::{WorldSurface, parse_surface};
use id_platform_html::to_render_doc;
use id_render::lower_semantic::{
    GopherLowerOptions, SemanticDoc, SemanticDocNode, lower_semantic_gopher, lower_semantic_html,
    HtmlLowerOptions,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

/// One app registered on a [`GopherServer`].
pub trait GopherAppDriver: Send + Sync {
    /// Serve a Gopher selector (and optional tab-separated type-7 query),
    /// returning a `semantic/1` JSON or plain-text view.
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String;
}

/// Shared registry of Gopher apps.
#[derive(Clone, Default)]
pub struct GopherRegistry {
    apps: Arc<Mutex<BTreeMap<String, Arc<dyn GopherAppDriver>>>>,
}

impl std::fmt::Debug for GopherRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.apps.lock().map_or(0, |g| g.len());
        f.debug_struct("GopherRegistry")
            .field("app_count", &count)
            .finish()
    }
}

impl GopherRegistry {
    /// Create an empty Gopher app registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an app driver under `app_id`.
    pub fn register(&self, app_id: impl Into<String>, driver: Arc<dyn GopherAppDriver>) {
        if let Ok(mut guard) = self.apps.lock() {
            guard.insert(app_id.into(), driver);
        }
    }

    /// Dispatch a single RFC 1436 selector line (without trailing CRLF) into a
    /// canonical RFC 1436 Gopher menu terminated with `.\r\n`.
    #[must_use]
    pub fn dispatch_selector(&self, raw_line: &str, host: &str, port: u16) -> String {
        let trimmed = raw_line.trim_end_matches(['\r', '\n']);
        let (selector, query) = match trimmed.split_once('\t') {
            Some((s, q)) => (s, Some(q)),
            None => (trimmed, None),
        };
        let normalized = selector.trim_start_matches('/');
        if normalized.is_empty() {
            let mut menu = String::new();
            let _ = write!(menu, "iid Gopher Platform\tfake\t(NULL)\t0\r\n");
            let names: Vec<String> = self
                .apps
                .lock()
                .map(|g| g.keys().cloned().collect())
                .unwrap_or_default();
            for name in names {
                let _ = write!(menu, "1{name}\t/apps/{name}\t{host}\t{port}\r\n");
            }
            menu.push_str(".\r\n");
            return menu;
        }

        let rest = normalized.strip_prefix("apps/").unwrap_or(normalized);
        let (app_id, sub_selector) = match rest.split_once('/') {
            Some((a, sub)) => (a, format!("/{sub}")),
            None => (rest, "/".to_owned()),
        };

        let driver = self.apps.lock().ok().and_then(|g| g.get(app_id).cloned());
        let Some(driver) = driver else {
            return format!("3Unknown selector: {selector}\tfake\t(NULL)\t0\r\n.\r\n");
        };

        let raw_view = driver.handle_selector(&sub_selector, query);
        render_view_as_gopher(app_id, &raw_view, host, port)
    }
}

/// Render a guest view string (`semantic/1` or plain text) into RFC 1436 Gopher
/// menu bytes ending in `.\r\n`.
#[must_use]
pub fn render_view_as_gopher(app_id: &str, raw_view: &str, host: &str, port: u16) -> String {
    let opts = GopherLowerOptions {
        host: host.to_owned(),
        port,
        base_selector: format!("/apps/{app_id}"),
    };
    match parse_surface(raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = to_render_doc(&surface);
            lower_semantic_gopher(&doc, &opts)
        }
        Ok(Some(other)) => text_to_gopher_menu(app_id, &other.text_projection()),
        _ => text_to_gopher_menu(app_id, raw_view),
    }
}

fn text_to_gopher_menu(title: &str, text: &str) -> String {
    let mut out = String::new();
    let _ = write!(out, "i{title}\tfake\t(NULL)\t0\r\n");
    for line in text.lines() {
        let clean: String = line.chars().filter(|&c| !c.is_control() && c != '\t').collect();
        let _ = write!(out, "i{clean}\tfake\t(NULL)\t0\r\n");
    }
    out.push_str(".\r\n");
    out
}

/// Render an RFC 1436 Gopher menu into a semantic HTML5 page for the
/// `/compat/gopher/{app}/{*selector}` web compatibility gateway.
#[must_use]
pub fn gopher_menu_to_compat_html(app_id: &str, gopher_menu: &str) -> String {
    let mut items = Vec::new();
    for line in gopher_menu.split("\r\n") {
        if line == "." || line.is_empty() {
            continue;
        }
        let mut chars = line.chars();
        let Some(item_type) = chars.next() else {
            continue;
        };
        let rest: String = chars.collect();
        let parts: Vec<&str> = rest.split('\t').collect();
        let display = parts.first().copied().unwrap_or("");
        let selector = parts.get(1).copied().unwrap_or("");
        match item_type {
            'i' => {
                items.push(SemanticDocNode::Element {
                    kind: "item".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(display.to_owned()),
                    children: Vec::new(),
                });
            }
            '0' | '1' | '7' => {
                let target = format!(
                    "/compat/gopher/{}/{}",
                    app_id,
                    selector.trim_start_matches('/')
                );
                items.push(SemanticDocNode::Element {
                    kind: "item".to_owned(),
                    attrs: BTreeMap::new(),
                    text: None,
                    children: vec![SemanticDocNode::Element {
                        kind: "link".to_owned(),
                        attrs: BTreeMap::from([("to".to_owned(), target)]),
                        text: Some(display.to_owned()),
                        children: Vec::new(),
                    }],
                });
            }
            'h' => {
                let url = selector.strip_prefix("URL:").unwrap_or(selector);
                items.push(SemanticDocNode::Element {
                    kind: "item".to_owned(),
                    attrs: BTreeMap::new(),
                    text: None,
                    children: vec![SemanticDocNode::Element {
                        kind: "link".to_owned(),
                        attrs: BTreeMap::from([("href".to_owned(), url.to_owned())]),
                        text: Some(display.to_owned()),
                        children: Vec::new(),
                    }],
                });
            }
            '3' => {
                items.push(SemanticDocNode::Element {
                    kind: "alert".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(display.to_owned()),
                    children: Vec::new(),
                });
            }
            _ => {}
        }
    }

    let doc = SemanticDoc {
        title: format!("Gopher: {app_id}"),
        root: SemanticDocNode::Element {
            kind: "page".to_owned(),
            attrs: BTreeMap::from([("title".to_owned(), format!("Gopher Compat — {app_id}"))]),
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
    lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: format!("/compat/gopher/{app_id}"),
            full_document: true,
            wasm_embed_script: None,
        },
    )
}

/// Bind and serve RFC 1436 Gopher requests on `listener` until the listener
/// stops accepting connections.
pub async fn serve_gopher(listener: TcpListener, registry: GopherRegistry) -> Result<()> {
    let local_addr: SocketAddr = listener.local_addr()?;
    let host = local_addr.ip().to_string();
    let port = local_addr.port();

    loop {
        let (stream, _) = listener.accept().await?;
        let reg = registry.clone();
        let h = host.clone();
        tokio::spawn(async move {
            let (reader, mut writer) = stream.into_split();
            let mut buf = BufReader::new(reader);
            let mut line = String::new();
            if buf.read_line(&mut line).await.is_ok() {
                let response = reg.dispatch_selector(&line, &h, port);
                let _ = writer.write_all(response.as_bytes()).await;
                let _ = writer.shutdown().await;
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpStream;

    struct StaticDriver;
    impl GopherAppDriver for StaticDriver {
        fn handle_selector(&self, selector: &str, _query: Option<&str>) -> String {
            format!(
                r#"{{"kind":"semantic","version":1,"title":"QOTD","root":{{"kind":"page","attrs":{{"title":"Quote"}},"children":[{{"kind":"text","text":"Selector={selector}"}},{{"kind":"link","attrs":{{"to":"/apps/qotd/next"}},"text":"Next Quote"}}]}},"actions":[]}}"#
            )
        }
    }

    #[tokio::test]
    async fn real_tcp_gopher_root_and_app_selector_end_with_dot_crlf() {
        let registry = GopherRegistry::new();
        registry.register("qotd", Arc::new(StaticDriver));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(serve_gopher(listener, registry));

        // Root menu
        let mut s1 = TcpStream::connect(addr).await.unwrap();
        s1.write_all(b"\r\n").await.unwrap();
        let mut out1 = String::new();
        s1.read_to_string(&mut out1).await.unwrap();
        assert!(out1.contains("1qotd\t/apps/qotd\t"));
        assert!(out1.ends_with(".\r\n"));

        // App menu + compat HTML gateway
        let mut s2 = TcpStream::connect(addr).await.unwrap();
        s2.write_all(b"/apps/qotd\r\n").await.unwrap();
        let mut out2 = String::new();
        s2.read_to_string(&mut out2).await.unwrap();
        assert!(out2.contains("1Next Quote\t/apps/qotd/next\t"));
        assert!(out2.ends_with(".\r\n"));

        let html = gopher_menu_to_compat_html("qotd", &out2);
        assert!(html.contains("Next Quote"));
        assert!(!html.contains("WebAssembly"));

        handle.abort();
    }
}
