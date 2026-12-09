//! The semantic UI surface (`semantic/1`): [`SemanticSurface`],
//! [`SemanticNode`], [`SemanticElement`], and [`SemanticAction`].
//!
//! Matches the exact `semantic/1` JSON wire schema emitted by `Ui.roc`
//! (`pkgs/id/examples/roc-world/Ui.roc`) and consumed by `id-render`
//! lowerers (HTML5, terminal TUI/plain text, RFC 1436 Gopher, and
//! `text/gemini`) as well as the standalone `roc-web-wasm` renderer.

use std::collections::BTreeMap;

use super::*;

/// Maximum serialized `semantic/1` document size in bytes.
pub const MAX_SEMANTIC_BYTES: usize = 256 * 1024;
/// Maximum nesting depth permitted in a `semantic/1` node tree.
pub const MAX_SEMANTIC_DEPTH: usize = 64;
/// Maximum total nodes permitted in a `semantic/1` document.
pub const MAX_SEMANTIC_NODES: usize = 4096;
/// Maximum top-level actions permitted in a `semantic/1` document.
pub const MAX_SEMANTIC_ACTIONS: usize = 64;

/// Allowed portable `semantic/1` element tag names (39 portable kinds).
///
/// Reconciles the 32 `#5849` portable elements with the 7 runtime `semantic/1`
/// elements (`code`, `pre`, `divider`, `panel`, `split`, `status-bar`,
/// `embed-slot`), matching `id-render::vocabulary::REGISTRY` minus compile-time
/// directives.
pub const ALLOWED_SEMANTIC_KINDS: &[&str] = &[
    "document",
    "page",
    "section",
    "nav",
    "heading",
    "card",
    "list",
    "item",
    "table",
    "row",
    "cell",
    "image",
    "link",
    "master-detail",
    "detail",
    "text",
    "strong",
    "emphasis",
    "form",
    "field",
    "alert",
    "button",
    "dialog",
    "menu",
    "menu-item",
    "toolbar",
    "sidebar",
    "tabs",
    "tab",
    "settings",
    "preference",
    "note",
    "code",
    "pre",
    "divider",
    "panel",
    "split",
    "status-bar",
    "embed-slot",
];

/// Forbidden presentation-only attributes rejected by `#5849`.
const FORBIDDEN_ATTRS: &[&str] = &["class", "style", "width", "color", "align"];

/// A validated `semantic/1` surface document emitted by pure Roc `Ui.roc`
/// apps for zero-WASM native HTML, terminal, Gopher, and Gemini lowering.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticSurface {
    /// Wire format version; `semantic/1` requires `1`.
    pub version: u8,
    /// Document title (control-character free).
    pub title: String,
    /// Root semantic node.
    pub root: SemanticNode,
    /// Top-level document actions.
    #[serde(default)]
    pub actions: Vec<SemanticAction>,
}

/// One top-level semantic action descriptor.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticAction {
    /// Stable action identifier.
    pub id: String,
    /// Action verb or command payload sent back to the guest.
    pub action: String,
    /// Human-readable label.
    pub label: String,
}

/// One node in a `semantic/1` tree: either an inline text fragment or a
/// structured element.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum SemanticNode {
    /// Plain inline text fragment.
    TextFragment(String),
    /// Structured semantic element.
    Element(SemanticElement),
}

/// One structured element in a `semantic/1` tree.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticElement {
    /// Element tag name from [`ALLOWED_SEMANTIC_KINDS`].
    pub kind: String,
    /// Element attributes stored under `"attrs"` so `attrs.kind` never
    /// collides with `kind`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attrs: BTreeMap<String, Value>,
    /// Optional leaf text payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Optional child nodes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SemanticNode>,
}

/// Returns true if `raw` is a safe URL for `href`, `to`, or `src` attributes
/// (rejecting `javascript:`, `vbscript:`, `data:`, control bytes, and protocol-
/// relative `//` or `/\` bypasses).
#[must_use]
pub fn is_safe_semantic_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    if trimmed.starts_with("//") || trimmed.starts_with("/\\") || trimmed.starts_with('\\') {
        return false;
    }
    if trimmed.starts_with('/') || trimmed.starts_with('#') || trimmed.starts_with('?') {
        return true;
    }
    if let Some((scheme, _rest)) = trimmed.split_once(':') {
        let lower = scheme.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "http" | "https" | "id" | "gopher" | "gemini" | "mailto" | "ssh" | "telnet"
        )
    } else {
        true
    }
}

fn has_forbidden_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

impl SemanticSurface {
    /// Validate bounds, depth, element vocabulary, forbidden presentation
    /// attributes, URL safety, and absence of terminal escape bytes.
    ///
    /// # Errors
    ///
    /// Returns an error if the document violates any `semantic/1` invariant.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1,
            "unsupported semantic surface version {}",
            self.version
        );
        ensure!(
            !has_forbidden_control(&self.title),
            "semantic title contains control character"
        );
        ensure!(
            self.actions.len() <= MAX_SEMANTIC_ACTIONS,
            "semantic actions exceed {MAX_SEMANTIC_ACTIONS}"
        );
        for action in &self.actions {
            ensure!(
                !action.id.trim().is_empty()
                    && !has_forbidden_control(&action.id)
                    && !has_forbidden_control(&action.action)
                    && !has_forbidden_control(&action.label),
                "invalid semantic action"
            );
        }
        let mut count = 0usize;
        validate_node(&self.root, 0, &mut count)?;
        ensure!(
            serde_json::to_vec(self)?.len() <= MAX_SEMANTIC_BYTES,
            "semantic surface exceeds {MAX_SEMANTIC_BYTES} bytes"
        );
        Ok(())
    }

    /// Deterministic, escape-free, line-oriented text projection required for
    /// every [`WorldSurface`] variant.
    #[must_use]
    pub fn text_projection(&self) -> String {
        let mut lines = Vec::new();
        if !self.title.trim().is_empty() {
            lines.push(strip_controls(&self.title));
        }
        let mut link_index = 1usize;
        project_node(&self.root, 0, &mut link_index, &mut lines);
        for action in &self.actions {
            lines.push(format!(
                "[Action {}] {}",
                strip_controls(&action.id),
                strip_controls(&action.label)
            ));
        }
        lines.join("\n")
    }
}

fn validate_node(node: &SemanticNode, depth: usize, count: &mut usize) -> Result<()> {
    ensure!(
        depth <= MAX_SEMANTIC_DEPTH,
        "semantic tree exceeds max depth {MAX_SEMANTIC_DEPTH}"
    );
    *count += 1;
    ensure!(
        *count <= MAX_SEMANTIC_NODES,
        "semantic tree exceeds max nodes {MAX_SEMANTIC_NODES}"
    );
    match node {
        SemanticNode::TextFragment(text) => {
            ensure!(
                !has_forbidden_control(text),
                "semantic text fragment contains control character"
            );
        }
        SemanticNode::Element(el) => {
            ensure!(
                ALLOWED_SEMANTIC_KINDS.contains(&el.kind.as_str()),
                "unknown semantic element kind {:?}",
                el.kind
            );
            if let Some(text) = &el.text {
                ensure!(
                    !has_forbidden_control(text),
                    "semantic element text contains control character"
                );
            }
            for (k, v) in &el.attrs {
                let lower = k.to_ascii_lowercase();
                ensure!(
                    !FORBIDDEN_ATTRS.contains(&lower.as_str()),
                    "forbidden presentation attribute {k:?}"
                );
                ensure!(
                    !has_forbidden_control(k),
                    "semantic attribute key contains control character"
                );
                if matches!(lower.as_str(), "href" | "to" | "src")
                    && let Some(url) = v.as_str()
                {
                    ensure!(
                        is_safe_semantic_url(url),
                        "unsafe URL in semantic attribute {k:?}: {url:?}"
                    );
                }
                if let Some(s) = v.as_str() {
                    ensure!(
                        !has_forbidden_control(s),
                        "semantic attribute value contains control character"
                    );
                }
            }
            for child in &el.children {
                validate_node(child, depth + 1, count)?;
            }
        }
    }
    Ok(())
}

fn strip_controls(s: &str) -> String {
    s.chars().filter(|&c| !c.is_control() || c == ' ').collect()
}

fn attr_str<'a>(el: &'a SemanticElement, key: &str) -> Option<&'a str> {
    el.attrs.get(key).and_then(Value::as_str)
}

fn collect_inline_text(node: &SemanticNode, out: &mut String) {
    match node {
        SemanticNode::TextFragment(s) => out.push_str(&strip_controls(s)),
        SemanticNode::Element(el) => {
            if let Some(t) = &el.text {
                out.push_str(&strip_controls(t));
            }
            for child in &el.children {
                collect_inline_text(child, out);
            }
        }
    }
}

fn project_node(
    node: &SemanticNode,
    indent: usize,
    link_index: &mut usize,
    lines: &mut Vec<String>,
) {
    let pad = "  ".repeat(indent.min(8));
    match node {
        SemanticNode::TextFragment(s) => {
            let clean = strip_controls(s);
            if !clean.trim().is_empty() {
                lines.push(format!("{pad}{clean}"));
            }
        }
        SemanticNode::Element(el) => match el.kind.as_str() {
            "heading" => {
                let mut txt = String::new();
                collect_inline_text(node, &mut txt);
                if !txt.trim().is_empty() {
                    lines.push(format!("{pad}# {txt}"));
                }
            }
            "link" => {
                let mut label = String::new();
                collect_inline_text(node, &mut label);
                let target = attr_str(el, "to")
                    .or_else(|| attr_str(el, "href"))
                    .unwrap_or("");
                let idx = *link_index;
                *link_index += 1;
                lines.push(format!("{pad}[{idx}] {label} ({})", strip_controls(target)));
            }
            "button" => {
                let mut label = String::new();
                collect_inline_text(node, &mut label);
                if label.is_empty() {
                    attr_str(el, "label")
                        .unwrap_or("button")
                        .clone_into(&mut label);
                }
                lines.push(format!("{pad}[Button: {}]", strip_controls(&label)));
            }
            "field" => {
                let name = attr_str(el, "name")
                    .or_else(|| attr_str(el, "id"))
                    .unwrap_or("field");
                let label = attr_str(el, "label").unwrap_or(name);
                let val = attr_str(el, "value").unwrap_or("");
                lines.push(format!(
                    "{pad}Field {}: [{}]",
                    strip_controls(label),
                    strip_controls(val)
                ));
            }
            "embed-slot" => {
                let app = attr_str(el, "app").unwrap_or("embedded");
                let fb = attr_str(el, "fallback").unwrap_or("");
                if fb.is_empty() {
                    lines.push(format!("{pad}[Embedded app: {}]", strip_controls(app)));
                } else {
                    lines.push(format!(
                        "{pad}[Embedded app: {}] {}",
                        strip_controls(app),
                        strip_controls(fb)
                    ));
                }
            }
            "item" => {
                let mut txt = String::new();
                if let Some(t) = &el.text {
                    txt.push_str(&strip_controls(t));
                }
                if el.children.is_empty() {
                    if !txt.trim().is_empty() {
                        lines.push(format!("{pad}- {txt}"));
                    }
                } else {
                    if !txt.trim().is_empty() {
                        lines.push(format!("{pad}- {txt}"));
                    }
                    for child in &el.children {
                        project_node(child, indent + 1, link_index, lines);
                    }
                }
            }
            "row" => {
                let mut cells = Vec::new();
                for child in &el.children {
                    let mut c = String::new();
                    collect_inline_text(child, &mut c);
                    cells.push(c.trim().to_owned());
                }
                if !cells.is_empty() {
                    lines.push(format!("{pad}| {} |", cells.join(" | ")));
                }
            }
            "divider" => {
                lines.push(format!("{pad}---"));
            }
            _ => {
                if let Some(title) = attr_str(el, "title")
                    && !title.trim().is_empty()
                {
                    lines.push(format!("{pad}== {} ==", strip_controls(title)));
                }
                if let Some(t) = &el.text
                    && !t.trim().is_empty()
                {
                    lines.push(format!("{pad}{}", strip_controls(t)));
                }
                for child in &el.children {
                    project_node(child, indent + 1, link_index, lines);
                }
            }
        },
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn semantic_surface_roundtrip_and_text_projection() {
        let json = r#"{
            "kind": "semantic",
            "version": 1,
            "title": "Demo Page",
            "root": {
                "kind": "page",
                "attrs": {"title": "Home"},
                "children": [
                    {"kind": "heading", "attrs": {"level": 1}, "text": "Welcome"},
                    {"kind": "link", "attrs": {"to": "/next"}, "text": "Next Page"},
                    {"kind": "embed-slot", "attrs": {"kind": "wasm", "app": "chess", "slot": "main", "mode": "embed", "fallback": "Play Chess"}}
                ]
            },
            "actions": [{"id": "refresh", "action": "reload", "label": "Refresh"}]
        }"#;
        let parsed = parse_surface(json).unwrap().unwrap();
        let WorldSurface::Semantic(surface) = parsed else {
            panic!("expected WorldSurface::Semantic");
        };
        assert_eq!(surface.title, "Demo Page");
        let text = surface.text_projection();
        assert!(!text.contains('\x1b'));
        assert!(text.contains("Demo Page"));
        assert!(text.contains("# Welcome"));
        assert!(text.contains("[1] Next Page (/next)"));
        assert!(text.contains("[Embedded app: chess] Play Chess"));
        assert!(text.contains("[Action refresh] Refresh"));
    }

    #[test]
    fn semantic_surface_rejects_forbidden_attr_and_javascript_url() {
        let bad_attr = r#"{
            "kind": "semantic",
            "version": 1,
            "title": "Bad",
            "root": {"kind": "text", "attrs": {"style": "color:red"}, "text": "hi"},
            "actions": []
        }"#;
        assert!(parse_surface(bad_attr).is_err());

        let bad_url = r#"{
            "kind": "semantic",
            "version": 1,
            "title": "Bad",
            "root": {"kind": "link", "attrs": {"href": "javascript:alert(1)"}, "text": "x"},
            "actions": []
        }"#;
        assert!(parse_surface(bad_url).is_err());

        let proto_rel = r#"{
            "kind": "semantic",
            "version": 1,
            "title": "Bad",
            "root": {"kind": "link", "attrs": {"href": "/\\evil.com"}, "text": "x"},
            "actions": []
        }"#;
        assert!(parse_surface(proto_rel).is_err());
    }

    #[test]
    fn allowed_semantic_kinds_has_39_unique_entries_and_accepts_settings() {
        use std::collections::BTreeSet;

        assert_eq!(ALLOWED_SEMANTIC_KINDS.len(), 39);
        let unique: BTreeSet<&str> = ALLOWED_SEMANTIC_KINDS.iter().copied().collect();
        assert_eq!(
            unique.len(),
            ALLOWED_SEMANTIC_KINDS.len(),
            "ALLOWED_SEMANTIC_KINDS must not contain duplicates"
        );
        assert!(unique.contains("settings"));

        let settings_json = r#"{
            "kind": "semantic",
            "version": 1,
            "title": "App Settings",
            "root": {
                "kind": "settings",
                "attrs": {"title": "Preferences"},
                "children": [
                    {
                        "kind": "preference",
                        "attrs": {
                            "kind": "toggle",
                            "label": "Compact Mode",
                            "bind": "ui.compact",
                            "value": true
                        }
                    }
                ]
            },
            "actions": []
        }"#;
        let parsed = parse_surface(settings_json).unwrap().unwrap();
        let WorldSurface::Semantic(surface) = parsed else {
            panic!("expected WorldSurface::Semantic");
        };
        surface.validate().unwrap();
        let text = surface.text_projection();
        assert!(text.contains("App Settings"));
        assert!(text.contains("Preferences"));
        assert!(!text.contains('\x1b'));
    }

    #[test]
    fn allowed_semantic_kinds_matches_id_render_vocabulary_registry() {
        use std::collections::BTreeSet;
        use std::path::Path;

        let vocab_path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../id-render/src/vocabulary.rs");
        let source = std::fs::read_to_string(&vocab_path).unwrap_or_else(|err| {
            panic!(
                "failed to read id-render vocabulary at {}: {err}",
                vocab_path.display()
            )
        });

        let start = source
            .find("pub const REGISTRY: &[ElementSpec] = &[")
            .expect("REGISTRY declaration missing in vocabulary.rs");
        let rest = &source[start..];
        let end = rest
            .find("\n];")
            .expect("REGISTRY closing delimiter missing in vocabulary.rs");
        let body = &rest[..end];

        let mut registry_names = Vec::new();
        for raw_line in body.lines() {
            let line = raw_line.split("//").next().unwrap_or("").trim();
            if let Some(after) = line.strip_prefix("name: \"")
                && let Some((name, _)) = after.split_once('"')
            {
                registry_names.push(name.to_owned());
            }
        }
        assert_eq!(
            registry_names.len(),
            41,
            "expected 41 total REGISTRY entries (39 portable + conditional + raw)"
        );

        let non_portable: BTreeSet<&str> = ["conditional", "raw"].into_iter().collect();
        let registry_portable: BTreeSet<String> = registry_names
            .iter()
            .filter(|n| !non_portable.contains(n.as_str()))
            .cloned()
            .collect();
        let semantic_set: BTreeSet<String> = ALLOWED_SEMANTIC_KINDS
            .iter()
            .map(|&s| s.to_owned())
            .collect();

        assert_eq!(
            semantic_set, registry_portable,
            "ALLOWED_SEMANTIC_KINDS must exactly equal id-render vocabulary::REGISTRY portable kinds"
        );
    }
}
