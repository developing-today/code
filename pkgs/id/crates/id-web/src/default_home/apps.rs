//! Split from `default_home.rs` for the production-line guard (#18189).

use super::*;

// =============================================================================
// Native Semantic HTML5 (`/native/{app}`), Embed (`/embed/{app}`),
// and Gopher/Gemini Compat Gateways (`/compat/{gopher,gemini}/{app}/...`)
// =============================================================================

pub(crate) fn sanitize_app_slug(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(64)
        .collect();
    if cleaned.is_empty() {
        "default-view".to_owned()
    } else {
        cleaned
    }
}

pub(crate) fn build_app_semantic_doc(app: &str, last_action: Option<&str>) -> SemanticDoc {
    let mut nav_links = Vec::new();
    for (idx, (label, route)) in [
        ("Default View", "/".to_owned()),
        ("Native View", format!("/native/{app}")),
        ("Gopher Compat", format!("/compat/gopher/{app}/")),
        ("Gemini Compat", format!("/compat/gemini/{app}/")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut attrs = BTreeMap::new();
        attrs.insert("href".to_owned(), route);
        nav_links.push(SemanticDocNode::Element {
            kind: "link".to_owned(),
            attrs,
            text: Some(format!("[{}] {label}", idx + 1)),
            children: Vec::new(),
        });
    }

    let make_cell = |header_cell: bool, text: &str| {
        let mut attrs = BTreeMap::new();
        if header_cell {
            attrs.insert("kind".to_owned(), "header".to_owned());
        }
        SemanticDocNode::Element {
            kind: "cell".to_owned(),
            attrs,
            text: Some(text.to_owned()),
            children: Vec::new(),
        }
    };

    let status_text = last_action.map_or_else(
        || format!("READY app={app} surface=semantic-native"),
        |act| format!("ACTION={act} app={app} surface=semantic-native"),
    );

    SemanticDoc {
        title: format!("ID Native — {app}"),
        root: SemanticDocNode::Element {
            kind: "page".to_owned(),
            attrs: BTreeMap::new(),
            text: None,
            children: vec![
                SemanticDocNode::Element {
                    kind: "nav".to_owned(),
                    attrs: BTreeMap::from([("title".to_owned(), "App Navigation".to_owned())]),
                    text: None,
                    children: nav_links,
                },
                SemanticDocNode::Element {
                    kind: "heading".to_owned(),
                    attrs: BTreeMap::from([("level".to_owned(), "1".to_owned())]),
                    text: Some(format!("{app} (Native Semantic HTML5)")),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "text".to_owned(),
                    attrs: BTreeMap::new(),
                    text: Some(status_text),
                    children: Vec::new(),
                },
                SemanticDocNode::Element {
                    kind: "table".to_owned(),
                    attrs: BTreeMap::from([("title".to_owned(), "App Capabilities".to_owned())]),
                    text: None,
                    children: vec![
                        SemanticDocNode::Element {
                            kind: "row".to_owned(),
                            attrs: BTreeMap::new(),
                            text: None,
                            children: vec![
                                make_cell(true, "Surface"),
                                make_cell(true, "Status"),
                            ],
                        },
                        SemanticDocNode::Element {
                            kind: "row".to_owned(),
                            attrs: BTreeMap::new(),
                            text: None,
                            children: vec![
                                make_cell(false, "semantic-html5"),
                                make_cell(false, "active (zero-wasm)"),
                            ],
                        },
                    ],
                },
            ],
        },
        actions: Vec::new(),
    }
}

pub(crate) fn render_native_app_page(app: &str, last_action: Option<&str>) -> String {
    let doc = build_app_semantic_doc(app, last_action);
    let lowered_body = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: format!("/native/{app}"),
            full_document: false,
            wasm_embed_script: None,
        },
    );
    let safe_app = html_escape(app);
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
         <title>{safe_app} — Native Semantic HTML5</title>\n\
         </head>\n<body>\n<header><h1>{safe_app}</h1></header>\n\
         <main data-id-surface=\"semantic-native\">\n{lowered_body}\n\
         <form method=\"post\" action=\"/native/{safe_app}\" aria-label=\"App Action Form\">\n\
           <label for=\"native-action-input\">Action</label>\n\
           <input id=\"native-action-input\" name=\"action\" type=\"text\" value=\"\" aria-label=\"Action\">\n\
           <button type=\"submit\">Submit Action</button>\n\
         </form>\n</main>\n</body>\n</html>\n"
    )
}

pub(crate) async fn native_app_get(Path(app): Path<String>) -> impl IntoResponse {
    let clean = sanitize_app_slug(&app);
    Html(render_native_app_page(&clean, None))
}

pub(crate) async fn native_app_post(Path(app): Path<String>, raw: Bytes) -> impl IntoResponse {
    let clean = sanitize_app_slug(&app);
    let text = String::from_utf8_lossy(&raw);
    let action = text
        .split('&')
        .find_map(|pair| pair.split_once('=').filter(|(k, _)| *k == "action"))
        .map_or_else(
            || "submit".to_owned(),
            |(_, v)| {
                urlencoding::decode(&v.replace('+', " "))
                    .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned)
            },
        );
    Html(render_native_app_page(&clean, Some(&action)))
}

pub(crate) async fn embed_app_get(Path(app): Path<String>) -> impl IntoResponse {
    let clean = sanitize_app_slug(&app);
    let mut attrs = BTreeMap::new();
    attrs.insert("kind".to_owned(), "wasm".to_owned());
    attrs.insert("app".to_owned(), clean.clone());
    attrs.insert("slot".to_owned(), "main".to_owned());
    attrs.insert("mode".to_owned(), "embed".to_owned());
    attrs.insert("src".to_owned(), format!("/static/{clean}-web.wasm"));
    attrs.insert(
        "fallback".to_owned(),
        format!("Pure semantic fallback for {clean}."),
    );

    let doc = SemanticDoc {
        title: format!("{clean} — Contained WASM Embed"),
        root: SemanticDocNode::Element {
            kind: "embed-slot".to_owned(),
            attrs,
            text: None,
            children: Vec::new(),
        },
        actions: Vec::new(),
    };
    let lowered = lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: format!("/embed/{clean}"),
            full_document: true,
            wasm_embed_script: Some("/static/roc-web-wasm/embed.mjs".to_owned()),
        },
    );
    Html(lowered)
}

pub(crate) fn render_compat_gopher_html(app: &str, selector: &str) -> String {
    let doc = build_app_semantic_doc(app, Some(selector));
    let raw_menu = lower_semantic_gopher(
        &doc,
        &GopherLowerOptions {
            host: "127.0.0.1".to_owned(),
            port: 70,
            base_selector: format!("/compat/gopher/{app}"),
        },
    );
    let mut items_html = String::new();
    let mut link_idx = 0usize;
    for line in raw_menu.split("\r\n") {
        if line.is_empty() || line == "." {
            continue;
        }
        let mut chars = line.chars();
        let kind = chars.next().unwrap_or('i');
        let rest = chars.as_str();
        let parts: Vec<&str> = rest.split('\t').collect();
        let display = parts.first().copied().unwrap_or(rest);
        let sel = parts.get(1).copied().unwrap_or("");
        if kind == 'i' {
            let _ = writeln!(items_html, "<li>{}</li>", html_escape(display));
        } else {
            link_idx += 1;
            let href = format!(
                "/compat/gopher/{}/{}",
                html_escape(app),
                html_escape(sel.trim_start_matches('/'))
            );
            let _ = writeln!(
                items_html,
                "<li><a href=\"{href}\">[{link_idx}] {}</a></li>",
                html_escape(display)
            );
        }
    }
    if link_idx == 0 {
        let _ = writeln!(
            items_html,
            "<li><a href=\"/native/{}\">[1] Open {}</a></li>",
            html_escape(app),
            html_escape(app)
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>Gopher Gateway — {}</title></head>\n<body>\n\
         <header><nav aria-label=\"Gopher Gateway Navigation\">\
         <a href=\"/\">Home</a> <a href=\"/compat/gopher/{}/\">Root</a>\
         </nav></header>\n<main data-compat=\"gopher\">\n<h1>Gopher: {}</h1>\n\
         <ul>\n{items_html}</ul>\n</main>\n</body>\n</html>\n",
        html_escape(app),
        html_escape(app),
        html_escape(app)
    )
}

pub(crate) fn render_compat_gemini_html(app: &str, path: &str) -> String {
    let doc = build_app_semantic_doc(app, Some(path));
    let gemini = lower_semantic_gemini(&doc, &format!("/compat/gemini/{app}"));
    let mut body_html = String::new();
    let mut link_idx = 0usize;
    for line in gemini.body.lines() {
        if let Some(rest) = line.strip_prefix("=> ") {
            link_idx += 1;
            let mut parts = rest.splitn(2, char::is_whitespace);
            let target = parts.next().unwrap_or("/");
            let label = parts.next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(target);
            let safe_href = if target.starts_with('/') {
                target.to_owned()
            } else {
                format!("/compat/gemini/{app}/{}", target.trim_start_matches('/'))
            };
            let _ = writeln!(
                body_html,
                "<p><a href=\"{}\">[{link_idx}] {}</a></p>",
                html_escape(&safe_href),
                html_escape(label)
            );
        } else if let Some(h) = line.strip_prefix("# ") {
            let _ = writeln!(body_html, "<h2>{}</h2>", html_escape(h));
        } else if !line.trim().is_empty() {
            let _ = writeln!(body_html, "<p>{}</p>", html_escape(line));
        }
    }
    if link_idx == 0 {
        let _ = writeln!(
            body_html,
            "<p><a href=\"/native/{}\">[1] Open {}</a></p>",
            html_escape(app),
            html_escape(app)
        );
    }
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>Gemini Gateway — {}</title></head>\n<body>\n\
         <header><nav aria-label=\"Gemini Gateway Navigation\">\
         <a href=\"/\">Home</a> <a href=\"/compat/gemini/{}/\">Capsule Root</a>\
         </nav></header>\n<main data-compat=\"gemini\">\n<h1>Gemini: {}</h1>\n\
         {body_html}</main>\n</body>\n</html>\n",
        html_escape(app),
        html_escape(app),
        html_escape(app)
    )
}

pub(crate) async fn compat_gopher_root_handler(Path(app): Path<String>) -> impl IntoResponse {
    Html(render_compat_gopher_html(&sanitize_app_slug(&app), "/"))
}

pub(crate) async fn compat_gopher_selector_handler(
    Path((app, selector)): Path<(String, String)>,
) -> impl IntoResponse {
    Html(render_compat_gopher_html(
        &sanitize_app_slug(&app),
        &selector,
    ))
}

pub(crate) async fn compat_gemini_root_handler(Path(app): Path<String>) -> impl IntoResponse {
    Html(render_compat_gemini_html(&sanitize_app_slug(&app), "/"))
}

pub(crate) async fn compat_gemini_path_handler(
    Path((app, path)): Path<(String, String)>,
) -> impl IntoResponse {
    Html(render_compat_gemini_html(&sanitize_app_slug(&app), &path))
}
