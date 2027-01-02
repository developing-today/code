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
    GopherLowerOptions, HtmlLowerOptions, SemanticDoc, SemanticDocNode, lower_semantic_gopher,
    lower_semantic_html,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

const BUILTIN_DOC_1: &str = concat!(
    "id Gopher Platform (RFC 1436)\n",
    "Standalone Gopher server with RFC 1436 section 3.6 dot-stuffing:\n",
    ".leading-dot\n",
    ".escaped leading dot\n",
    ".dot-stuffed line preserved\n",
    "End of document.",
);

fn sanitize_gopher_field(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !c.is_control() && c != '\t')
        .collect()
}

/// Encode a plain-text Gopher document (item type `0`) using RFC 1436 §3.6
/// dot-stuffing, strict `\r\n` line endings, zero control/ESC bytes, and a
/// terminating `.\r\n` sentinel.
#[must_use]
pub fn dot_stuff_gopher_text(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let clean: String = line
            .chars()
            .filter(|&c| !c.is_control() || c == '\t')
            .collect();
        if clean.starts_with('.') {
            out.push('.');
        }
        out.push_str(&clean);
        out.push_str("\r\n");
    }
    out.push_str(".\r\n");
    out
}

/// Decode a dot-stuffed RFC 1436 §3.6 plain-text Gopher document back into
/// newline-delimited lines. Returns `None` if `encoded` does not end with the
/// required standalone `.\r\n` terminator.
#[must_use]
pub fn unstuff_gopher_text(encoded: &str) -> Option<String> {
    if encoded == ".\r\n" {
        return Some(String::new());
    }
    let body = encoded.strip_suffix("\r\n.\r\n")?;
    let mut out = String::with_capacity(body.len());
    for (idx, line) in body.split("\r\n").enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if let Some(rest) = line.strip_prefix("..") {
            out.push('.');
            out.push_str(rest);
        } else {
            out.push_str(line);
        }
    }
    Some(out)
}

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

    /// Remove the app driver registered under `app_id`, returning `true` if one
    /// was present.
    pub fn unregister(&self, app_id: &str) -> bool {
        self.apps
            .lock()
            .is_ok_and(|mut guard| guard.remove(app_id).is_some())
    }

    /// Return the number of registered apps.
    #[must_use]
    pub fn len(&self) -> usize {
        self.apps.lock().map_or(0, |guard| guard.len())
    }

    /// Return `true` when no apps are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Return `true` when an app driver is registered under `app_id`.
    #[must_use]
    pub fn contains(&self, app_id: &str) -> bool {
        self.apps
            .lock()
            .is_ok_and(|guard| guard.contains_key(app_id))
    }

    /// Return the sorted list of registered app IDs.
    #[must_use]
    pub fn app_ids(&self) -> Vec<String> {
        self.apps
            .lock()
            .map(|guard| guard.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Dispatch a single RFC 1436 selector line (without trailing CRLF) into a
    /// canonical RFC 1436 Gopher menu or dot-stuffed text document terminated
    /// with `.\r\n`.
    #[must_use]
    pub fn dispatch_selector(&self, raw_line: &str, host: &str, port: u16) -> String {
        let trimmed = raw_line.trim_end_matches(['\r', '\n']);
        let (selector, query) = match trimmed.split_once('\t') {
            Some((s, q)) => (s, Some(q)),
            None => (trimmed, None),
        };
        let clean_host = sanitize_gopher_field(host);
        let url_host = if clean_host.contains(':') && !clean_host.starts_with('[') {
            format!("[{clean_host}]")
        } else {
            clean_host.clone()
        };
        let normalized = selector.trim_start_matches('/');
        if normalized.is_empty() {
            let mut menu = String::new();
            let _ = write!(menu, "iid Gopher Platform\tfake\t(NULL)\t0\r\n");
            // #18621 surface declaration, visible before a client opens
            // any app: this platform is a separate, non-world surface.
            let _ = write!(
                menu,
                "iStandalone app surface - not a world session: apps here run outside any world, with no world authority, history, or journal.\tfake\t(NULL)\t0\r\n"
            );
            let _ = write!(
                menu,
                "0About id Gopher Platform\t/doc/1\t{clean_host}\t{port}\r\n"
            );
            let _ = write!(menu, "1Apps Directory\t/apps\t{clean_host}\t{port}\r\n");
            let _ = write!(menu, "7Search Apps\t/search\t{clean_host}\t{port}\r\n");
            let _ = write!(
                menu,
                "hWeb Gateway\tURL:http://{url_host}:{port}/\t{clean_host}\t{port}\r\n"
            );
            let names: Vec<String> = self
                .apps
                .lock()
                .map(|g| g.keys().cloned().collect())
                .unwrap_or_default();
            for name in names {
                let clean_name = sanitize_gopher_field(&name);
                let _ = write!(
                    menu,
                    "1{clean_name}\t/apps/{clean_name}\t{clean_host}\t{port}\r\n"
                );
            }
            menu.push_str(".\r\n");
            return menu;
        }

        if normalized == "apps" {
            let mut menu = String::new();
            let _ = write!(menu, "iRegistered Apps\tfake\t(NULL)\t0\r\n");
            let names: Vec<String> = self
                .apps
                .lock()
                .map(|g| g.keys().cloned().collect())
                .unwrap_or_default();
            if names.is_empty() {
                let _ = write!(menu, "iNo apps registered\tfake\t(NULL)\t0\r\n");
            } else {
                for name in names {
                    let clean_name = sanitize_gopher_field(&name);
                    let _ = write!(
                        menu,
                        "1{clean_name}\t/apps/{clean_name}\t{clean_host}\t{port}\r\n"
                    );
                }
            }
            let _ = write!(menu, "1Root Menu\t/\t{clean_host}\t{port}\r\n");
            menu.push_str(".\r\n");
            return menu;
        }

        if normalized == "doc/1" {
            return dot_stuff_gopher_text(BUILTIN_DOC_1);
        }

        if normalized == "search" {
            let mut menu = String::new();
            let clean_query = query
                .map(sanitize_gopher_field)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let names: Vec<String> = self
                .apps
                .lock()
                .map(|g| g.keys().cloned().collect())
                .unwrap_or_default();
            if let Some(q) = clean_query {
                let _ = write!(menu, "iSearch results for: {q}\tfake\t(NULL)\t0\r\n");
                let needle = q.to_ascii_lowercase();
                for name in names {
                    if name.to_ascii_lowercase().contains(&needle) {
                        let clean_name = sanitize_gopher_field(&name);
                        let _ = write!(
                            menu,
                            "1{clean_name}\t/apps/{clean_name}\t{clean_host}\t{port}\r\n"
                        );
                    }
                }
                let _ = write!(menu, "0Match: {q}\t/doc/1\t{clean_host}\t{port}\r\n");
            } else {
                let _ = write!(
                    menu,
                    "iSearch Apps (send /search with tab-delimited query)\tfake\t(NULL)\t0\r\n"
                );
                let _ = write!(menu, "7Search Apps\t/search\t{clean_host}\t{port}\r\n");
                let _ = write!(
                    menu,
                    "0About id Gopher Platform\t/doc/1\t{clean_host}\t{port}\r\n"
                );
                for name in names {
                    let clean_name = sanitize_gopher_field(&name);
                    let _ = write!(
                        menu,
                        "1{clean_name}\t/apps/{clean_name}\t{clean_host}\t{port}\r\n"
                    );
                }
            }
            let _ = write!(menu, "1Root Menu\t/\t{clean_host}\t{port}\r\n");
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
            let clean_selector = sanitize_gopher_field(selector);
            return format!("3Unknown selector: {clean_selector}\tfake\t(NULL)\t0\r\n.\r\n");
        };

        let raw_view = driver.handle_selector(&sub_selector, query);
        let base_selector = extract_session_base_selector(app_id, &sub_selector);
        render_view_as_gopher_with_base(app_id, &base_selector, &raw_view, &clean_host, port)
    }
}

const MAX_QUICK_BUTTONS: usize = 8;

fn is_valid_session_id(sid: &str) -> bool {
    !sid.is_empty()
        && sid.len() <= 64
        && sid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn extract_session_base_selector(app_id: &str, sub_selector: &str) -> String {
    let clean_app = sanitize_gopher_field(app_id);
    if let Some(rest) = sub_selector.strip_prefix("/s/") {
        let sid = rest.split('/').next().unwrap_or("");
        if is_valid_session_id(sid) {
            return format!("/apps/{clean_app}/s/{sid}");
        }
    }
    format!("/apps/{clean_app}")
}

/// Render a guest view string (`semantic/1` or plain text) into RFC 1436 Gopher
/// menu bytes ending in `.\r\n`.
#[must_use]
pub fn render_view_as_gopher(app_id: &str, raw_view: &str, host: &str, port: u16) -> String {
    let base_selector = format!("/apps/{}", sanitize_gopher_field(app_id));
    render_view_as_gopher_with_base(app_id, &base_selector, raw_view, host, port)
}

fn render_view_as_gopher_with_base(
    app_id: &str,
    base_selector: &str,
    raw_view: &str,
    host: &str,
    port: u16,
) -> String {
    let clean_host = sanitize_gopher_field(host);
    let opts = GopherLowerOptions {
        host: clean_host.clone(),
        port,
        base_selector: base_selector.to_owned(),
    };
    match parse_surface(raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = to_render_doc(&surface);
            lower_semantic_gopher(&doc, &opts)
        }
        Ok(Some(other)) => text_to_gopher_menu(
            app_id,
            &other.text_projection(),
            base_selector,
            &clean_host,
            port,
        ),
        _ => text_to_gopher_menu(app_id, raw_view, base_selector, &clean_host, port),
    }
}

fn parse_quick_buttons(text: &str) -> Vec<String> {
    let mut buttons = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed
            .strip_prefix("Buttons:")
            .or_else(|| trimmed.strip_prefix("buttons:"))
        else {
            continue;
        };
        let rest = rest.trim();
        // Support either `Buttons: [a, b, c]` or `Buttons: [a] [b] [c]`.
        let mut cursor = rest;
        while let Some(open) = cursor.find('[') {
            let after_open = &cursor[open + 1..];
            let Some(close) = after_open.find(']') else {
                break;
            };
            let inside = &after_open[..close];
            for token in inside.split([',', '|']) {
                let clean = sanitize_gopher_field(token.trim());
                if clean.is_empty() {
                    continue;
                }
                if !buttons.contains(&clean) {
                    buttons.push(clean);
                    if buttons.len() >= MAX_QUICK_BUTTONS {
                        return buttons;
                    }
                }
            }
            cursor = &after_open[close + 1..];
        }
    }
    buttons
}

fn text_to_gopher_menu(
    title: &str,
    text: &str,
    base_selector: &str,
    host: &str,
    port: u16,
) -> String {
    let mut out = String::new();
    let clean_title = sanitize_gopher_field(title);
    let clean_base = sanitize_gopher_field(base_selector)
        .trim_end_matches('/')
        .to_owned();
    let clean_host = sanitize_gopher_field(host);
    let _ = write!(out, "i{clean_title}\tfake\t(NULL)\t0\r\n");
    for line in text.lines() {
        let clean = sanitize_gopher_field(line);
        let _ = write!(out, "i{clean}\tfake\t(NULL)\t0\r\n");
    }
    let _ = write!(
        out,
        "7Send Command / Input\t{clean_base}/input\t{clean_host}\t{port}\r\n"
    );
    let _ = write!(
        out,
        "1Help\t{clean_base}/action/help\t{clean_host}\t{port}\r\n"
    );
    let _ = write!(
        out,
        "1Reset\t{clean_base}/action/reset\t{clean_host}\t{port}\r\n"
    );
    let _ = write!(out, "1Refresh\t{clean_base}\t{clean_host}\t{port}\r\n");
    for button in parse_quick_buttons(text) {
        let _ = write!(
            out,
            "1{button}\t{clean_base}/action/{button}\t{clean_host}\t{port}\r\n"
        );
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
            let mut buf = BufReader::new(reader.take(4096));
            let mut raw_buf = Vec::new();
            if buf.read_until(b'\n', &mut raw_buf).await.is_ok() {
                let response = std::str::from_utf8(&raw_buf).map_or_else(
                    |_| "3Invalid selector encoding\tfake\t(NULL)\t0\r\n.\r\n".to_owned(),
                    |line| reg.dispatch_selector(line, &h, port),
                );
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

    fn assert_strict_gopher_menu(raw: &str) {
        assert!(!raw.contains('\x1b'));
        assert!(!raw.contains('\u{009b}'));
        assert!(raw.ends_with("\r\n.\r\n") || raw == ".\r\n");
        let bytes = raw.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                assert!(idx > 0 && bytes[idx - 1] == b'\r', "bare LF at {idx}");
            }
            if b == b'\r' {
                assert!(
                    idx + 1 < bytes.len() && bytes[idx + 1] == b'\n',
                    "bare CR at {idx}"
                );
            }
        }
        let body = raw.strip_suffix(".\r\n").unwrap();
        for line in body.split("\r\n").filter(|l| !l.is_empty()) {
            assert_ne!(line, ".");
            let fields: Vec<&str> = line[1..].split('\t').collect();
            assert_eq!(fields.len(), 4, "invalid RFC 1436 line: {line:?}");
            assert!(
                fields[3].parse::<u16>().is_ok(),
                "invalid port in line: {line:?}"
            );
        }
    }

    #[test]
    fn root_menu_emits_all_five_item_types_for_empty_and_populated_registries() {
        let empty = GopherRegistry::new();
        let empty_root = empty.dispatch_selector("", "::1", 7070);
        assert_strict_gopher_menu(&empty_root);
        let empty_types: std::collections::BTreeSet<char> = empty_root
            .strip_suffix(".\r\n")
            .unwrap()
            .split("\r\n")
            .filter_map(|l| l.chars().next())
            .collect();
        for expected in ['i', '0', '1', '7', 'h'] {
            assert!(
                empty_types.contains(&expected),
                "missing item type {expected:?} in empty root: {empty_root:?}"
            );
        }
        assert!(empty_root.contains("URL:http://[::1]:7070/"));

        // Pre-bracketed IPv6 caller must not be double-bracketed.
        let pre_bracketed = empty.dispatch_selector("", "[::1]", 7070);
        assert_strict_gopher_menu(&pre_bracketed);
        assert!(pre_bracketed.contains("URL:http://[::1]:7070/"));
        assert!(!pre_bracketed.contains("[[::1]]"));

        let populated = GopherRegistry::new();
        populated.register("chess", Arc::new(StaticDriver));
        let root = populated.dispatch_selector("", "127.0.0.1", 7070);
        assert_strict_gopher_menu(&root);
        let types: std::collections::BTreeSet<char> = root
            .strip_suffix(".\r\n")
            .unwrap()
            .split("\r\n")
            .filter_map(|l| l.chars().next())
            .collect();
        for expected in ['i', '0', '1', '7', 'h'] {
            assert!(types.contains(&expected));
        }
        assert!(root.contains("1chess\t/apps/chess\t127.0.0.1\t7070\r\n"));

        let apps_menu = populated.dispatch_selector("/apps", "127.0.0.1", 7070);
        assert_strict_gopher_menu(&apps_menu);
        assert!(apps_menu.contains("1chess\t/apps/chess\t127.0.0.1\t7070\r\n"));
    }

    #[test]
    fn root_menu_declares_standalone_non_world_surface() {
        // Oracle: #18621 acceptance — the Gopher root, visible before a
        // client opens any app, declares this platform a separate,
        // non-world surface.
        let reg = GopherRegistry::new();
        let root = reg.dispatch_selector("", "127.0.0.1", 7070);
        assert!(
            root.contains("not a world session"),
            "root menu must declare the non-world surface: {root:?}"
        );
        assert!(root.contains("no world authority, history, or journal"));
    }

    #[test]
    fn search_and_doc_dot_stuffing_and_unknown_selector_sanitization() {
        let reg = GopherRegistry::new();
        reg.register("chess", Arc::new(StaticDriver));
        reg.register("qotd", Arc::new(StaticDriver));

        let hit = reg.dispatch_selector("/search\tchess", "127.0.0.1", 7070);
        assert_strict_gopher_menu(&hit);
        assert!(hit.contains("chess"));
        assert!(hit.contains("1chess\t/apps/chess\t127.0.0.1\t7070\r\n"));
        assert!(!hit.contains("1qotd\t/apps/qotd\t"));

        let empty_q = reg.dispatch_selector("/search", "127.0.0.1", 7070);
        assert_strict_gopher_menu(&empty_q);
        assert!(empty_q.contains("7Search Apps\t/search\t127.0.0.1\t7070\r\n"));

        let sanitized_q =
            reg.dispatch_selector("/search\t\x1b[31mroc-pure\tbad", "127.0.0.1", 7070);
        assert_strict_gopher_menu(&sanitized_q);
        assert!(sanitized_q.contains("roc-pure"));

        let doc = reg.dispatch_selector("/doc/1", "127.0.0.1", 7070);
        assert!(!doc.contains('\x1b'));
        assert!(!doc.contains('\u{009b}'));
        assert!(doc.ends_with("\r\n.\r\n"));
        assert!(doc.contains("\r\n..leading-dot\r\n"));
        assert!(doc.contains("\r\n..escaped leading dot\r\n"));
        assert!(doc.contains("\r\n..dot-stuffed"));

        let unstuffed: String = doc
            .strip_suffix("\r\n.\r\n")
            .unwrap()
            .split("\r\n")
            .map(|l| {
                l.strip_prefix("..")
                    .map_or_else(|| l.to_owned(), |r| format!(".{r}"))
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(unstuffed.contains("\n.leading-dot"));
        assert!(unstuffed.contains("\n.escaped leading dot"));
        assert!(unstuffed.contains("\n.dot-stuffed"));

        let unknown = reg.dispatch_selector("/bad\x1b[31mpath", "127.0.0.1", 7070);
        assert_strict_gopher_menu(&unknown);
        assert!(unknown.starts_with("3Unknown selector:"));
    }

    #[tokio::test]
    async fn invalid_utf8_selector_over_tcp_returns_rfc1436_error_menu() {
        let registry = GopherRegistry::new();
        registry.register("qotd", Arc::new(StaticDriver));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(serve_gopher(listener, registry));

        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"/search\tfoo\x9b2J\r\n").await.unwrap();
        let mut resp = Vec::new();
        s.read_to_end(&mut resp).await.unwrap();
        assert!(
            !resp.is_empty(),
            "must return RFC 1436 error menu, not 0-byte EOF"
        );
        assert!(!resp.contains(&0x1b));
        assert!(!resp.contains(&0x9b));
        let text = String::from_utf8(resp).unwrap();
        assert_strict_gopher_menu(&text);
        assert_eq!(text, "3Invalid selector encoding\tfake\t(NULL)\t0\r\n.\r\n");

        handle.abort();
    }

    #[test]
    fn registry_introspection_and_unregister_lifecycle() {
        let reg = GopherRegistry::new();
        assert!(reg.is_empty());
        assert_eq!(reg.len(), 0);
        assert!(!reg.contains("qotd"));
        assert!(reg.app_ids().is_empty());

        reg.register("qotd", Arc::new(StaticDriver));
        reg.register("chess", Arc::new(StaticDriver));
        assert!(!reg.is_empty());
        assert_eq!(reg.len(), 2);
        assert!(reg.contains("qotd"));
        assert!(reg.contains("chess"));
        assert_eq!(reg.app_ids(), vec!["chess".to_owned(), "qotd".to_owned()]);

        assert!(reg.unregister("chess"));
        assert!(!reg.unregister("chess"));
        assert_eq!(reg.len(), 1);
        assert!(!reg.contains("chess"));
        assert_eq!(reg.app_ids(), vec!["qotd".to_owned()]);

        let missing = reg.dispatch_selector("/apps/chess", "127.0.0.1", 7070);
        assert_strict_gopher_menu(&missing);
        assert!(missing.starts_with("3Unknown selector:"));
    }

    #[test]
    fn unstuff_gopher_text_round_trips_and_rejects_unterminated_input() {
        assert_eq!(
            unstuff_gopher_text(&dot_stuff_gopher_text("")),
            Some(String::new())
        );

        let sample = "Header\n.leading-dot\n..double-dot\nplain line";
        let stuffed = dot_stuff_gopher_text(sample);
        assert_eq!(unstuff_gopher_text(&stuffed).as_deref(), Some(sample));

        let doc = GopherRegistry::new().dispatch_selector("/doc/1", "127.0.0.1", 7070);
        let decoded = unstuff_gopher_text(&doc).unwrap();
        assert!(decoded.contains("\n.leading-dot\n"));
        assert!(decoded.contains("\n.escaped leading dot\n"));
        assert!(decoded.contains("\n.dot-stuffed line preserved\n"));

        assert_eq!(unstuff_gopher_text("unterminated\r\n"), None);
        assert_eq!(unstuff_gopher_text("inline.\r\n"), None);
    }

    #[test]
    fn text_to_gopher_menu_emits_bounded_interactive_selectors_and_quick_buttons() {
        let raw = "Board: ---------\nButtons: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]";
        let menu = render_view_as_gopher("tic-tac-toe", raw, "127.0.0.1", 7070);
        assert_strict_gopher_menu(&menu);
        assert!(menu.contains("7Send Command / Input\t/apps/tic-tac-toe/input\t127.0.0.1\t7070\r\n"));
        assert!(menu.contains("1Help\t/apps/tic-tac-toe/action/help\t127.0.0.1\t7070\r\n"));
        assert!(menu.contains("1Reset\t/apps/tic-tac-toe/action/reset\t127.0.0.1\t7070\r\n"));
        assert!(menu.contains("1Refresh\t/apps/tic-tac-toe\t127.0.0.1\t7070\r\n"));
        // Bounded at MAX_QUICK_BUTTONS (8): 0..=7 present, 8/9/10 omitted.
        for idx in 0..8 {
            let needle = format!("1{idx}\t/apps/tic-tac-toe/action/{idx}\t127.0.0.1\t7070\r\n");
            assert!(menu.contains(&needle), "missing button {idx} in:\n{menu}");
        }
        assert!(!menu.contains("/action/8\t"));
        assert!(!menu.contains("/action/9\t"));
    }

    #[test]
    fn doc_1_uses_standalone_gopher_server_label() {
        let doc = GopherRegistry::new().dispatch_selector("/doc/1", "127.0.0.1", 7070);
        assert!(doc.contains("Standalone Gopher server"));
        assert!(!doc.contains("roc-gopher"));
    }

    #[test]
    fn extract_session_base_selector_enforces_sid_bounds_and_charset() {
        assert_eq!(
            extract_session_base_selector("tic-tac-toe", "/s/sess-a/action/0"),
            "/apps/tic-tac-toe/s/sess-a"
        );
        let max_sid = "a".repeat(64);
        assert_eq!(
            extract_session_base_selector("tic-tac-toe", &format!("/s/{max_sid}/action/0")),
            format!("/apps/tic-tac-toe/s/{max_sid}")
        );
        // Empty, >64 bytes, or invalid chars must not be echoed as a session prefix.
        let overlong_sid = "a".repeat(65);
        assert_eq!(
            extract_session_base_selector("tic-tac-toe", "/s/"),
            "/apps/tic-tac-toe"
        );
        assert_eq!(
            extract_session_base_selector("tic-tac-toe", &format!("/s/{overlong_sid}/action/0")),
            "/apps/tic-tac-toe"
        );
        assert_eq!(
            extract_session_base_selector("tic-tac-toe", "/s/bad!sid/action/0"),
            "/apps/tic-tac-toe"
        );
    }
}
