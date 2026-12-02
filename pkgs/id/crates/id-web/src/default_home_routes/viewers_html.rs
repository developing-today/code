//! Genuine HTML5 allowlist sanitizer (`GET/POST /apps/html-viewer`,
//! `POST /api/html-viewer/sanitize`) and contained WASM embed page
//! (`GET /apps/html-viewer/embed`).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use axum::body::Bytes;
use axum::extract::Query;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::AppState;
use crate::templates::html_escape;

use super::apps_common::{html_nosniff, json_nosniff};

/// Maximum untrusted HTML fragment size accepted by the sanitizer (512 KiB).
const MAX_HTML_INPUT_BYTES: usize = 512 * 1024;

/// Strict Content-Security-Policy header enforced on sanitized HTML viewer pages.
const HTML_VIEWER_CSP: &str = "default-src 'none'; img-src 'self' https: data:; script-src 'none'; style-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'";

/// Default clean semantic article shown when no `html` payload is supplied.
const DEFAULT_CLEAN_ARTICLE: &str = "<article>\n\
  <h2>Clean Article</h2>\n\
  <p>Semantic sanitized web content with safe navigation to <a href=\"/apps/docs-viewer\">Docs</a>.</p>\n\
</article>";

/// Result of sanitizing untrusted HTML with [`sanitize_untrusted_html`].
#[derive(Debug, Clone)]
pub(crate) struct SanitizedHtml {
    /// Balanced, strictly allowlisted, re-escaped HTML output.
    pub html: String,
    /// Distinct lowercased tag names stripped or dropped during sanitization.
    pub stripped_tags: Vec<String>,
    /// Number of forbidden attributes dropped (including all `on*` handlers).
    pub stripped_attrs: usize,
    /// Number of unsafe URL attributes neutralized.
    pub neutralized_urls: usize,
}

/// Build the HTML Viewer and Sanitizer Axum router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/apps/html-viewer",
            get(html_viewer_page).post(html_viewer_post_page),
        )
        .route("/apps/html-viewer/embed", get(html_viewer_embed_page))
        .route("/api/html-viewer/sanitize", post(api_html_viewer_sanitize))
}

/// Decode HTML5 numeric (decimal/hex, with or without trailing `;`) and named
/// character references before URL scheme inspection so obfuscated schemes like
/// `&#106;avascript:`, `&#x6A;avascript:`, `java&#x09;script:`, and `&colon;`
/// cannot bypass allowlist checks.
fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some((ch, consumed)) = parse_html_entity(&input[i + 1..])
        {
            out.push(ch);
            i += 1 + consumed;
            continue;
        }
        let Some(ch) = input[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_numeric_char(code: u32) -> char {
    if code == 0 || (0xD800..=0xDFFF).contains(&code) || code > 0x10_FFFF {
        '\u{FFFD}'
    } else {
        char::from_u32(code).unwrap_or('\u{FFFD}')
    }
}

fn parse_html_entity(rest: &str) -> Option<(char, usize)> {
    let bytes = rest.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    if bytes[0] == b'#' {
        if bytes.get(1).is_some_and(|&b| b == b'x' || b == b'X') {
            let mut end = 2usize;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() && end < 12 {
                end += 1;
            }
            if end == 2 {
                return None;
            }
            let hex_str = &rest[2..end];
            let has_semi = bytes.get(end) == Some(&b';');
            let consumed = end + usize::from(has_semi);
            let code = u32::from_str_radix(hex_str, 16).unwrap_or(0xFFFD);
            return Some((decode_numeric_char(code), consumed));
        }
        let mut end = 1usize;
        while end < bytes.len() && bytes[end].is_ascii_digit() && end < 12 {
            end += 1;
        }
        if end == 1 {
            return None;
        }
        let dec_str = &rest[1..end];
        let has_semi = bytes.get(end) == Some(&b';');
        let consumed = end + usize::from(has_semi);
        let code = dec_str.parse::<u32>().unwrap_or(0xFFFD);
        return Some((decode_numeric_char(code), consumed));
    }

    let mut end = 0usize;
    while end < bytes.len() && bytes[end].is_ascii_alphanumeric() && end < 16 {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    let has_semi = bytes.get(end) == Some(&b';');
    let name = &rest[..end];
    let lower = name.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" if has_semi => Some('\''),
        "colon" if has_semi => Some(':'),
        "tab" if has_semi => Some('\t'),
        "newline" if has_semi => Some('\n'),
        "sol" if has_semi => Some('/'),
        "bsol" if has_semi => Some('\\'),
        "nbsp" if has_semi => Some('\u{00A0}'),
        _ => None,
    };
    mapped.map(|ch| (ch, end + usize::from(has_semi)))
}

fn is_drop_with_contents_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "iframe"
            | "object"
            | "embed"
            | "applet"
            | "svg"
            | "math"
            | "template"
            | "noembed"
            | "noframes"
            | "noscript"
            | "xmp"
            | "title"
            | "head"
            | "textarea"
            | "select"
            | "option"
            | "frame"
            | "frameset"
            | "portal"
            | "plaintext"
    )
}

fn is_rawtext_drop_tag(tag: &str) -> bool {
    matches!(
        tag,
        "script"
            | "style"
            | "xmp"
            | "iframe"
            | "noembed"
            | "noframes"
            | "noscript"
            | "textarea"
            | "title"
    )
}

fn allowlisted_container_tag(tag: &str) -> Option<&'static str> {
    match tag {
        "article" => Some("article"),
        "section" => Some("section"),
        "header" => Some("header"),
        "footer" => Some("footer"),
        "main" => Some("main"),
        "nav" => Some("nav"),
        "aside" => Some("aside"),
        "div" => Some("div"),
        "span" => Some("span"),
        "p" => Some("p"),
        "blockquote" => Some("blockquote"),
        "pre" => Some("pre"),
        "code" => Some("code"),
        "kbd" => Some("kbd"),
        "samp" => Some("samp"),
        "var" => Some("var"),
        "sub" => Some("sub"),
        "sup" => Some("sup"),
        "small" => Some("small"),
        "mark" => Some("mark"),
        "abbr" => Some("abbr"),
        "cite" => Some("cite"),
        "dfn" => Some("dfn"),
        "time" => Some("time"),
        "address" => Some("address"),
        "figure" => Some("figure"),
        "figcaption" => Some("figcaption"),
        "details" => Some("details"),
        "summary" => Some("summary"),
        "h1" => Some("h1"),
        "h2" => Some("h2"),
        "h3" => Some("h3"),
        "h4" => Some("h4"),
        "h5" => Some("h5"),
        "h6" => Some("h6"),
        "strong" => Some("strong"),
        "b" => Some("b"),
        "em" => Some("em"),
        "i" => Some("i"),
        "u" => Some("u"),
        "s" => Some("s"),
        "del" => Some("del"),
        "ins" => Some("ins"),
        "q" => Some("q"),
        "ul" => Some("ul"),
        "ol" => Some("ol"),
        "li" => Some("li"),
        "dl" => Some("dl"),
        "dt" => Some("dt"),
        "dd" => Some("dd"),
        "table" => Some("table"),
        "thead" => Some("thead"),
        "tbody" => Some("tbody"),
        "tfoot" => Some("tfoot"),
        "tr" => Some("tr"),
        "th" => Some("th"),
        "td" => Some("td"),
        "caption" => Some("caption"),
        "colgroup" => Some("colgroup"),
        "a" => Some("a"),
        "button" => Some("button"),
        _ => None,
    }
}

fn allowlisted_void_tag(tag: &str) -> Option<&'static str> {
    match tag {
        "br" => Some("br"),
        "hr" => Some("hr"),
        "img" => Some("img"),
        "col" => Some("col"),
        _ => None,
    }
}

fn is_global_safe_attr(attr: &str) -> bool {
    matches!(
        attr,
        "id" | "title" | "lang" | "dir" | "role" | "aria-label" | "aria-hidden" | "data-role"
    )
}

fn is_ascii_digits(val: &str) -> bool {
    !val.is_empty() && val.len() <= 8 && val.bytes().all(|b| b.is_ascii_digit())
}

fn strip_controls_and_ws_ascii(s: &str) -> String {
    s.chars()
        .filter(|&c| {
            let code = u32::from(c);
            !(code <= 0x20 || code == 0x7F)
        })
        .collect()
}

fn sanitize_href_url(raw_val: &str) -> (String, bool) {
    let decoded = decode_html_entities(raw_val);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        return ("#blocked-unsafe-url".to_owned(), true);
    }
    let normalized = strip_controls_and_ws_ascii(trimmed);
    let lower = normalized.to_ascii_lowercase();

    // Reject dangerous schemes, protocol-relative URLs, and backslash escapes
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:")
        || lower.starts_with("file:")
        || lower.starts_with("blob:")
        || normalized.starts_with("//")
        || normalized.starts_with("/\\")
        || normalized.starts_with('\\')
    {
        return ("#blocked-unsafe-url".to_owned(), true);
    }

    // Reject any embedded ASCII control characters in emitted href
    if trimmed
        .bytes()
        .any(|b| b <= 0x1F || b == 0x7F)
    {
        return ("#blocked-unsafe-url".to_owned(), true);
    }

    let safe = normalized.starts_with('/')
        || normalized.starts_with('#')
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("id://");

    if safe {
        (trimmed.to_owned(), false)
    } else {
        ("#blocked-unsafe-url".to_owned(), true)
    }
}

fn sanitize_img_src_url(raw_val: &str) -> Option<String> {
    let decoded = decode_html_entities(raw_val);
    let trimmed = decoded.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b <= 0x1F || b == 0x7F) {
        return None;
    }
    let normalized = strip_controls_and_ws_ascii(trimmed);
    let lower = normalized.to_ascii_lowercase();

    if normalized.starts_with("//") || normalized.starts_with("/\\") || normalized.starts_with('\\')
    {
        return None;
    }
    if normalized.starts_with('/')
        || lower.starts_with("http://")
        || lower.starts_with("https://")
    {
        return Some(trimmed.to_owned());
    }
    // Raster base64 data URIs ONLY (strictly forbids data:image/svg+xml and data:text/html)
    let raster_prefixes = [
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "data:image/gif;base64,",
        "data:image/webp;base64,",
    ];
    for prefix in raster_prefixes {
        if let Some(payload) = lower.strip_prefix(prefix)
            && !payload.is_empty()
            && payload
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        {
            return Some(trimmed.to_owned());
        }
    }
    None
}

fn sanitize_rel_value(raw_val: &str) -> Option<String> {
    let decoded = decode_html_entities(raw_val);
    let kept: Vec<&str> = decoded
        .split_whitespace()
        .filter(|tok| {
            matches!(
                tok.to_ascii_lowercase().as_str(),
                "noopener" | "noreferrer" | "nofollow" | "external" | "ugc"
            )
        })
        .collect();
    if kept.is_empty() {
        None
    } else {
        Some(kept.join(" "))
    }
}

fn truncate_utf8(input: &str, max_bytes: usize) -> &str {
    if input.len() <= max_bytes {
        return input;
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

fn find_rawtext_close(input: &str, from: usize, tag: &str) -> Option<usize> {
    let bytes = input.as_bytes();
    let tag_bytes = tag.as_bytes();
    let mut i = from;
    while i + 2 + tag_bytes.len() <= bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1] == b'/'
            && bytes[i + 2..i + 2 + tag_bytes.len()].eq_ignore_ascii_case(tag_bytes)
        {
            let after = i + 2 + tag_bytes.len();
            if after >= bytes.len()
                || bytes[after].is_ascii_whitespace()
                || bytes[after] == b'>'
                || bytes[after] == b'/'
            {
                let mut close = after;
                while close < bytes.len() && bytes[close] != b'>' {
                    close += 1;
                }
                return Some(if close < bytes.len() { close + 1 } else { close });
            }
        }
        i += 1;
    }
    None
}

fn parse_tag_attributes(input: &str, start: usize) -> (Vec<(String, String)>, bool, usize) {
    let bytes = input.as_bytes();
    let mut i = start;
    let mut attrs = Vec::new();
    let mut self_closing = false;

    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'>' {
            i += 1;
            break;
        }
        if bytes[i] == b'/' {
            i += 1;
            if i < bytes.len() && bytes[i] == b'>' {
                self_closing = true;
                i += 1;
                break;
            }
            continue;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let attr_name = input[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut attr_val = String::new();
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
                let quote = bytes[i];
                i += 1;
                let val_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                input[val_start..i].clone_into(&mut attr_val);
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let val_start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && bytes[i] != b'>'
                {
                    i += 1;
                }
                input[val_start..i].clone_into(&mut attr_val);
            }
        }
        if !attr_name.is_empty() {
            attrs.push((attr_name, attr_val));
        }
    }

    (attrs, self_closing, i)
}

/// Sanitize untrusted HTML using a genuine quote-aware HTML5 allowlist parser
/// with WHATWG entity decoding, strict per-tag attribute filtering, URL hygiene,
/// dangerous raw-content dropping, and balanced semantic re-serialization.
pub(crate) fn sanitize_untrusted_html(raw_input: &str) -> SanitizedHtml {
    let input = truncate_utf8(raw_input, MAX_HTML_INPUT_BYTES);
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut stripped_set: BTreeSet<String> = BTreeSet::new();
    let mut stripped_attrs: usize = 0;
    let mut neutralized_urls: usize = 0;
    let mut open_stack: Vec<&'static str> = Vec::new();
    let mut drop_nested: Option<(String, usize)> = None;

    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            if drop_nested.is_none() {
                let decoded = decode_html_entities(&input[start..i]);
                out.push_str(&html_escape(&decoded));
            }
            continue;
        }

        // HTML comments `<!-- ... -->`, `<!-->`, `<!--->`, `--!>`
        if input[i..].starts_with("<!--") {
            let after = i + 4;
            if input[after..].starts_with('>') {
                i = after + 1;
            } else if input[after..].starts_with("->") {
                i = after + 2;
            } else if let Some(rel) = input[after..].find("-->") {
                i = after + rel + 3;
            } else if let Some(rel) = input[after..].find("--!>") {
                i = after + rel + 4;
            } else {
                break;
            }
            continue;
        }

        // Doctypes, processing instructions, bogus comments `<!...` / `<?...`
        if input[i..].starts_with("<!") || input[i..].starts_with("<?") {
            if let Some(rel) = input[i + 2..].find('>') {
                i += 2 + rel + 1;
            } else {
                break;
            }
            continue;
        }

        // Closing tag `</name ...>`
        if input[i..].starts_with("</") {
            let mut pos = i + 2;
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            let name_start = pos;
            while pos < bytes.len()
                && (bytes[pos].is_ascii_alphanumeric() || matches!(bytes[pos], b'-' | b':'))
            {
                pos += 1;
            }
            let close_name = input[name_start..pos].to_ascii_lowercase();
            while pos < bytes.len() && bytes[pos] != b'>' {
                pos += 1;
            }
            if pos < bytes.len() {
                pos += 1;
            }
            i = pos;

            if let Some((ref drop_tag, ref mut depth)) = drop_nested {
                if close_name == *drop_tag {
                    *depth = depth.saturating_sub(1);
                    if *depth == 0 {
                        drop_nested = None;
                    }
                }
                continue;
            }

            if let Some(target_idx) = open_stack.iter().rposition(|&open| open == close_name) {
                while open_stack.len() > target_idx {
                    if let Some(tag) = open_stack.pop() {
                        let _ = write!(out, "</{tag}>");
                    }
                }
            }
            continue;
        }

        // Start tag `<name ...>` (must begin with ASCII letter; otherwise treat `<` as literal text)
        if !bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
            if drop_nested.is_none() {
                out.push_str("&lt;");
            }
            i += 1;
            continue;
        }

        let name_start = i + 1;
        let mut pos = name_start;
        while pos < bytes.len()
            && (bytes[pos].is_ascii_alphanumeric() || matches!(bytes[pos], b'-' | b':'))
        {
            pos += 1;
        }
        let tag_lower = input[name_start..pos].to_ascii_lowercase();
        let (attrs, self_closing, next_i) = parse_tag_attributes(input, pos);
        i = next_i;

        // If already discarding contents of a dangerous nested container (e.g. `<svg>`)
        if let Some((ref drop_tag, ref mut depth)) = drop_nested {
            if tag_lower == *drop_tag && !self_closing {
                *depth += 1;
            }
            continue;
        }

        // Dangerous tags dropped WITH all inner contents
        if is_drop_with_contents_tag(&tag_lower) {
            stripped_set.insert(tag_lower.clone());
            if !self_closing {
                if tag_lower == "plaintext" {
                    break;
                }
                if is_rawtext_drop_tag(&tag_lower) {
                    if let Some(after_close) = find_rawtext_close(input, i, &tag_lower) {
                        i = after_close;
                    } else {
                        break;
                    }
                } else {
                    drop_nested = Some((tag_lower, 1));
                }
            }
            continue;
        }

        let void_tag = allowlisted_void_tag(&tag_lower);
        let container_tag = allowlisted_container_tag(&tag_lower);
        let Some(canonical_tag) = void_tag.or(container_tag) else {
            stripped_set.insert(tag_lower);
            continue;
        };

        // Filter attributes against strict per-tag allowlist
        let mut kept_attrs: Vec<(String, Option<String>)> = Vec::new();
        let mut seen_attr_names: BTreeSet<String> = BTreeSet::new();
        let mut mark_sanitized_url = false;

        for (attr_name, raw_val) in attrs {
            if attr_name.starts_with("on") {
                stripped_attrs += 1;
                continue;
            }
            if !seen_attr_names.insert(attr_name.clone()) {
                continue;
            }
            if canonical_tag == "button" && attr_name == "type" {
                continue;
            }
            match (canonical_tag, attr_name.as_str()) {
                ("a", "href") => {
                    let (safe_href, blocked) = sanitize_href_url(&raw_val);
                    if blocked {
                        neutralized_urls += 1;
                        mark_sanitized_url = true;
                    }
                    kept_attrs.push(("href".to_owned(), Some(safe_href)));
                }
                ("a", "rel") => {
                    if let Some(rel) = sanitize_rel_value(&raw_val) {
                        kept_attrs.push(("rel".to_owned(), Some(rel)));
                    } else {
                        stripped_attrs += 1;
                    }
                }
                ("img", "src") => {
                    if let Some(safe_src) = sanitize_img_src_url(&raw_val) {
                        kept_attrs.push(("src".to_owned(), Some(safe_src)));
                    } else {
                        neutralized_urls += 1;
                        mark_sanitized_url = true;
                    }
                }
                ("img", "alt") => {
                    kept_attrs.push(("alt".to_owned(), Some(decode_html_entities(&raw_val))));
                }
                ("img", "width" | "height")
                | ("th" | "td", "colspan" | "rowspan")
                | ("ol", "start") => {
                    let dec = decode_html_entities(&raw_val);
                    if is_ascii_digits(dec.trim()) {
                        kept_attrs.push((attr_name, Some(dec.trim().to_owned())));
                    } else {
                        stripped_attrs += 1;
                    }
                }
                ("button", "disabled") => {
                    kept_attrs.push(("disabled".to_owned(), None));
                }
                ("th" | "td", "scope") => {
                    let dec = decode_html_entities(&raw_val).trim().to_ascii_lowercase();
                    if matches!(dec.as_str(), "row" | "col" | "rowgroup" | "colgroup") {
                        kept_attrs.push(("scope".to_owned(), Some(dec)));
                    } else {
                        stripped_attrs += 1;
                    }
                }
                ("ol", "reversed") => {
                    kept_attrs.push(("reversed".to_owned(), None));
                }
                (_, a) if is_global_safe_attr(a) => {
                    kept_attrs.push((attr_name, Some(decode_html_entities(&raw_val))));
                }
                _ => {
                    stripped_attrs += 1;
                }
            }
        }

        if canonical_tag == "button" {
            kept_attrs.push(("type".to_owned(), Some("button".to_owned())));
        }
        if mark_sanitized_url {
            kept_attrs.push(("data-sanitized-url".to_owned(), Some("true".to_owned())));
        }

        out.push('<');
        out.push_str(canonical_tag);
        for (k, v_opt) in kept_attrs {
            out.push(' ');
            out.push_str(&k);
            if let Some(val) = v_opt {
                let _ = write!(out, "=\"{}\"", html_escape(&val));
            }
        }
        out.push('>');

        if void_tag.is_none() {
            if self_closing {
                let _ = write!(out, "</{canonical_tag}>");
            } else {
                open_stack.push(canonical_tag);
            }
        }
    }

    // Balance all remaining unclosed allowlisted tags in LIFO order
    while let Some(tag) = open_stack.pop() {
        let _ = write!(out, "</{tag}>");
    }

    SanitizedHtml {
        html: out,
        stripped_tags: stripped_set.into_iter().collect(),
        stripped_attrs,
        neutralized_urls,
    }
}

fn render_html_viewer_document(sanitized: &SanitizedHtml) -> Response {
    let html = format!(
        "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID HTML Viewer</title>\n\
</head>\n\
<body>\n\
  <header><h1>ID HTML Viewer</h1></header>\n\
  <nav aria-label=\"HTML Viewer Navigation\">\n\
    <a href=\"/apps/html-viewer\">Clean</a>\n\
    <a href=\"/apps/docs-viewer\">Docs</a>\n\
  </nav>\n\
  <main id=\"viewer-root\">\n\
    {}\n\
  </main>\n\
</body>\n\
</html>\n",
        sanitized.html
    );
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_SECURITY_POLICY, HTML_VIEWER_CSP),
        ],
        html,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct HtmlViewerQuery {
    html: Option<String>,
    #[serde(rename = "doc")]
    _doc: Option<String>,
}

async fn html_viewer_page(Query(query): Query<HtmlViewerQuery>) -> Response {
    let raw = query.html.as_deref().unwrap_or(DEFAULT_CLEAN_ARTICLE);
    let sanitized = sanitize_untrusted_html(raw);
    render_html_viewer_document(&sanitized)
}

#[derive(Debug, Deserialize)]
struct HtmlSanitizeReq {
    html: String,
}

async fn html_viewer_post_page(raw_body: Bytes) -> Response {
    let input = if let Ok(parsed) = serde_json::from_slice::<HtmlSanitizeReq>(&raw_body) {
        parsed.html
    } else {
        String::from_utf8_lossy(&raw_body).into_owned()
    };
    let sanitized = sanitize_untrusted_html(&input);
    render_html_viewer_document(&sanitized)
}

async fn api_html_viewer_sanitize(Json(req): Json<HtmlSanitizeReq>) -> Response {
    let sanitized = sanitize_untrusted_html(&req.html);
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "sanitized_html": sanitized.html,
            "stripped_tags": sanitized.stripped_tags,
            "stripped_attrs": sanitized.stripped_attrs,
            "neutralized_urls": sanitized.neutralized_urls,
        }),
    )
}

async fn html_viewer_embed_page() -> Response {
    let html = "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID HTML Viewer — Embedded WASM</title>\n\
  <script type=\"module\" src=\"/static/roc-web-wasm/embed.mjs\"></script>\n\
</head>\n\
<body>\n\
  <header><h1>ID HTML Viewer (Embedded WASM)</h1></header>\n\
  <main>\n\
    <roc-wasm-app app=\"html-viewer\" src=\"/static/html-viewer-web.wasm\" mode=\"embed\"><noscript>Semantic fallback for embedded HTML viewer widget.</noscript></roc-wasm-app>\n\
  </main>\n\
</body>\n\
</html>\n"
        .to_owned();
    html_nosniff(StatusCode::OK, html)
}
