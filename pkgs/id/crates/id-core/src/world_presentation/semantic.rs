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

/// Allowed element tag names: the 39-element unified vocabulary (#21535).
///
/// That is the 32 elements of decision #5849, plus `code`, `pre` and
/// `divider` for program text and breaks, plus the four layout and embed
/// elements `panel`, `split`, `status-bar` and `embed-slot`. `id-render`'s
/// source registry (`id_render::vocabulary::REGISTRY`) names the same 39,
/// plus its two source-only kinds `conditional` and `raw`; a test in
/// `id-platform-html` fails if the two lists drift apart.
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

/// Element kinds added by `semantic/2` (#21537, first slice).
///
/// A document may use them only when its `version` is `2`; a `semantic/1` document
/// that names one is rejected, so `semantic/1` stays exactly as strict as
/// it was. `id-render`'s `semantic_v2` module lowers and degrades them.
pub const ALLOWED_SEMANTIC_V2_KINDS: &[&str] = &[
    "meter",
    "badge",
    "toast",
    "sparkline",
    "tree",
    "tree-item",
    "audio-cue",
    "speech-utterance",
    "music-score",
    "ambient-loop",
    "spatial-source",
];

/// Accepted `format` attribute spellings on `music-score` (`semantic/2`).
pub const SEMANTIC_MUSIC_SCORE_FORMATS: &[&str] = &["midi", "xm", "mml", "procedural", "blob"];

/// Accepted values of the `tone` attribute on `badge` and `toast`.
pub const SEMANTIC_TONES: &[&str] = &["info", "success", "warning", "error"];

/// Most points a `sparkline` may carry in its `points` attribute.
pub const MAX_SPARKLINE_POINTS: usize = 512;

/// Highest `semantic/N` version this module accepts.
pub const MAX_SEMANTIC_VERSION: u8 = 2;

/// Forbidden presentation-only attributes rejected by `#5849`.
const FORBIDDEN_ATTRS: &[&str] = &["class", "style", "width", "color", "align"];

/// A validated `semantic/1` surface document emitted by pure Roc `Ui.roc`
/// apps for zero-WASM native HTML, terminal, Gopher, and Gemini lowering.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticSurface {
    /// Wire format version: `1` for `semantic/1`, `2` for `semantic/2`
    /// (which adds [`ALLOWED_SEMANTIC_V2_KINDS`]).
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
            (1..=MAX_SEMANTIC_VERSION).contains(&self.version),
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
        validate_node(&self.root, 0, &mut count, self.version, None)?;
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

fn validate_node(
    node: &SemanticNode,
    depth: usize,
    count: &mut usize,
    version: u8,
    parent: Option<&str>,
) -> Result<()> {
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
            let is_v2 = ALLOWED_SEMANTIC_V2_KINDS.contains(&el.kind.as_str());
            ensure!(
                ALLOWED_SEMANTIC_KINDS.contains(&el.kind.as_str()) || is_v2,
                "unknown semantic element kind {:?}",
                el.kind
            );
            ensure!(
                !is_v2 || version >= 2,
                "semantic element kind {:?} requires semantic/2",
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
            if is_v2 {
                validate_v2_element(el, parent)?;
            }
            for child in &el.children {
                validate_node(child, depth + 1, count, version, Some(el.kind.as_str()))?;
            }
        }
    }
    Ok(())
}

/// A finite number from a numeric attribute, given either as a JSON
/// number or as a decimal string.
fn attr_number(el: &SemanticElement, key: &str) -> Option<f64> {
    let raw = match el.attrs.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    raw.filter(|v| v.is_finite())
}

/// Parse a `sparkline`'s `points`: comma-separated finite numbers, at
/// least one and at most [`MAX_SPARKLINE_POINTS`].
fn parse_sparkline_points(raw: &str) -> Option<Vec<f64>> {
    let points: Option<Vec<f64>> = raw
        .split(',')
        .map(|p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect();
    points.filter(|p| !p.is_empty() && p.len() <= MAX_SPARKLINE_POINTS)
}

fn has_content(el: &SemanticElement) -> bool {
    let mut text = String::new();
    for child in &el.children {
        collect_inline_text(child, &mut text);
    }
    el.text.as_deref().is_some_and(|t| !t.trim().is_empty()) || !text.trim().is_empty()
}

fn element_children_are_tree_items(el: &SemanticElement) -> bool {
    el.children.iter().all(|child| match child {
        SemanticNode::Element(c) => c.kind == "tree-item",
        SemanticNode::TextFragment(t) => t.trim().is_empty(),
    })
}

/// Shape rules for the `semantic/2` kinds, checked after the generic
/// attribute rules.
fn validate_v2_element(el: &SemanticElement, parent: Option<&str>) -> Result<()> {
    match el.kind.as_str() {
        "meter" => {
            let value = attr_number(el, "value");
            let max = attr_number(el, "max");
            ensure!(
                value.is_some() && max.is_some(),
                "meter needs numeric value and max"
            );
            let min = match el.attrs.get("min") {
                None => Some(0.0),
                Some(_) => attr_number(el, "min"),
            };
            ensure!(
                min.zip(max).is_some_and(|(lo, hi)| hi > lo),
                "meter needs a numeric min below max"
            );
        }
        "badge" | "toast" => {
            if let Some(tone) = el.attrs.get("tone") {
                ensure!(
                    tone.as_str().is_some_and(|t| SEMANTIC_TONES.contains(&t)),
                    "{} tone must be one of {:?}",
                    el.kind,
                    SEMANTIC_TONES
                );
            }
            ensure!(has_content(el), "{} needs text", el.kind);
        }
        "sparkline" => {
            ensure!(
                attr_str(el, "points")
                    .and_then(parse_sparkline_points)
                    .is_some(),
                "sparkline points must be 1 to {MAX_SPARKLINE_POINTS} comma-separated finite numbers"
            );
        }
        "tree" => {
            ensure!(
                element_children_are_tree_items(el),
                "tree children must be tree-item elements"
            );
        }
        "tree-item" => {
            ensure!(
                matches!(parent, Some("tree" | "tree-item")),
                "tree-item must sit inside a tree or tree-item"
            );
            let labelled = attr_str(el, "label").is_some_and(|l| !l.trim().is_empty())
                || el.text.as_deref().is_some_and(|t| !t.trim().is_empty());
            ensure!(labelled, "tree-item needs a label or text");
            ensure!(
                element_children_are_tree_items(el),
                "tree-item children must be tree-item elements"
            );
            if let Some(expanded) = el.attrs.get("expanded") {
                ensure!(
                    matches!(expanded, Value::Bool(_))
                        || matches!(expanded.as_str(), Some("true" | "false")),
                    "tree-item expanded must be true or false"
                );
            }
        }
        "audio-cue" | "ambient-loop" => {
            if el.attrs.contains_key("gain") {
                ensure!(
                    attr_number(el, "gain").is_some_and(|g| (0.0..=1.0).contains(&g)),
                    "{} gain must be between 0 and 1",
                    el.kind
                );
            }
        }
        "music-score" => {
            if let Some(format) = el.attrs.get("format") {
                ensure!(
                    format.as_str().is_some_and(|f| {
                        SEMANTIC_MUSIC_SCORE_FORMATS
                            .contains(&f.trim().to_ascii_lowercase().as_str())
                    }),
                    "music-score format must be one of {:?}",
                    SEMANTIC_MUSIC_SCORE_FORMATS
                );
            }
            if el.attrs.contains_key("tempo") {
                ensure!(
                    attr_number(el, "tempo").is_some_and(|bpm| (20.0..=320.0).contains(&bpm)),
                    "music-score tempo must be between 20 and 320 BPM"
                );
            }
        }
        "spatial-source" => {
            for axis in ["x", "y", "z"] {
                if el.attrs.contains_key(axis) {
                    ensure!(
                        attr_number(el, axis).is_some_and(|c| (-10_000.0..=10_000.0).contains(&c)),
                        "spatial-source coordinate {axis} must be within -10000..=10000"
                    );
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn format_projection_number(v: f64) -> String {
    let rounded = (v * 1000.0).round() / 1000.0;
    let mut s = format!("{rounded:.3}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" { "0".to_owned() } else { s }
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

fn projected_audio_label(
    el: &SemanticElement,
    preferred: &str,
    alternate: &str,
    default: &str,
) -> String {
    let readable = |key| {
        attr_str(el, key)
            .map(strip_controls)
            .filter(|label| !label.trim().is_empty())
    };
    readable(preferred)
        .or_else(|| readable(alternate))
        .unwrap_or_else(|| default.to_owned())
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
            "meter" => {
                let label = attr_str(el, "label")
                    .map(strip_controls)
                    .filter(|l| !l.trim().is_empty())
                    .unwrap_or_else(|| "Meter".to_owned());
                let unit = attr_str(el, "unit")
                    .map(|u| format!(" {}", strip_controls(u)))
                    .unwrap_or_default();
                match (attr_number(el, "value"), attr_number(el, "max")) {
                    (Some(v), Some(m)) => lines.push(format!(
                        "{pad}{label}: {}/{}{unit}",
                        format_projection_number(v),
                        format_projection_number(m)
                    )),
                    _ => lines.push(format!("{pad}{label}: unknown")),
                }
            }
            "badge" | "toast" => {
                let mut body = String::new();
                collect_inline_text(node, &mut body);
                let body = body.trim();
                match attr_str(el, "tone") {
                    Some(t) => lines.push(format!("{pad}[{}] {body}", strip_controls(t))),
                    None => lines.push(format!("{pad}[{body}]")),
                }
            }
            "sparkline" => {
                let title = attr_str(el, "title")
                    .map(strip_controls)
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "Series".to_owned());
                let values = attr_str(el, "points")
                    .and_then(parse_sparkline_points)
                    .map_or_else(
                        || "no data".to_owned(),
                        |p| {
                            p.into_iter()
                                .map(format_projection_number)
                                .collect::<Vec<_>>()
                                .join(" ")
                        },
                    );
                lines.push(format!("{pad}{title}: {values}"));
            }
            "tree-item" => {
                let label = attr_str(el, "label")
                    .or(el.text.as_deref())
                    .map(strip_controls)
                    .unwrap_or_default();
                lines.push(format!("{pad}- {}", label.trim()));
                for child in &el.children {
                    project_node(child, indent + 1, link_index, lines);
                }
            }
            "audio-cue" => {
                let caption = attr_str(el, "caption")
                    .map(strip_controls)
                    .filter(|c| !c.trim().is_empty())
                    .unwrap_or_else(|| "Sound cue".to_owned());
                lines.push(format!("{pad}[{}]", caption.trim()));
            }
            "speech-utterance" => {
                let mut words = String::new();
                collect_inline_text(node, &mut words);
                let words = words.trim();
                let words = if words.is_empty() { "Dialogue" } else { words };
                match attr_str(el, "speaker")
                    .map(strip_controls)
                    .filter(|s| !s.trim().is_empty())
                {
                    Some(speaker) => lines.push(format!("{pad}{}: {words}", speaker.trim())),
                    None => lines.push(format!("{pad}{words}")),
                }
            }
            "music-score" => {
                let label = projected_audio_label(el, "title", "caption", "Music");
                let mut parts = Vec::new();
                if let Some(fmt) = attr_str(el, "format")
                    .map(|f| f.trim().to_ascii_lowercase())
                    .filter(|f| SEMANTIC_MUSIC_SCORE_FORMATS.contains(&f.as_str()))
                {
                    parts.push(fmt);
                }
                if let Some(tempo) =
                    attr_number(el, "tempo").filter(|bpm| (20.0..=320.0).contains(bpm))
                {
                    parts.push(format!("{} BPM", format_projection_number(tempo)));
                }
                if parts.is_empty() {
                    lines.push(format!("{pad}[{}]", label.trim()));
                } else {
                    lines.push(format!("{pad}[{} ({})]", label.trim(), parts.join("; ")));
                }
            }
            "ambient-loop" => {
                let label = projected_audio_label(el, "caption", "label", "Ambient");
                match attr_number(el, "gain").filter(|g| (0.0..=1.0).contains(g)) {
                    Some(gain) => lines.push(format!(
                        "{pad}[{} (loop; {}%)]",
                        label.trim(),
                        format_projection_number((gain * 100.0).round())
                    )),
                    None => lines.push(format!("{pad}[{} (loop)]", label.trim())),
                }
            }
            "spatial-source" => {
                let label = projected_audio_label(el, "caption", "label", "Sound source");
                let has_any = ["x", "y", "z"].iter().any(|k| el.attrs.contains_key(*k));
                if has_any {
                    let x = el
                        .attrs
                        .get("x")
                        .map_or(Some(0.0), |_| attr_number(el, "x"))
                        .filter(|v| (-10_000.0..=10_000.0).contains(v));
                    let y = el
                        .attrs
                        .get("y")
                        .map_or(Some(0.0), |_| attr_number(el, "y"))
                        .filter(|v| (-10_000.0..=10_000.0).contains(v));
                    let z = el
                        .attrs
                        .get("z")
                        .map_or(Some(0.0), |_| attr_number(el, "z"))
                        .filter(|v| (-10_000.0..=10_000.0).contains(v));
                    if let (Some(x), Some(y), Some(z)) = (x, y, z) {
                        lines.push(format!(
                            "{pad}[Spatial: {} at {}, {}, {}]",
                            label.trim(),
                            format_projection_number(x),
                            format_projection_number(y),
                            format_projection_number(z)
                        ));
                    } else {
                        lines.push(format!("{pad}[Spatial: {}]", label.trim()));
                    }
                } else {
                    lines.push(format!("{pad}[Spatial: {}]", label.trim()));
                }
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
    fn settings_holds_preferences_on_the_wire() {
        // `Ui.settings` has always emitted this shape; before #21535 the
        // wire validator rejected it as an unknown kind.
        let json = r#"{
            "kind": "semantic",
            "version": 1,
            "title": "Prefs",
            "root": {
                "kind": "settings",
                "attrs": {"title": "Preferences"},
                "children": [
                    {"kind": "preference", "attrs": {"kind": "toggle", "label": "Dark mode", "bind": "dark", "value": true}}
                ]
            },
            "actions": []
        }"#;
        let parsed = parse_surface(json).unwrap().unwrap();
        let WorldSurface::Semantic(surface) = parsed else {
            panic!("expected WorldSurface::Semantic");
        };
        let SemanticNode::Element(root) = &surface.root else {
            panic!("expected an element root");
        };
        assert_eq!(root.kind, "settings");
        assert_eq!(root.children.len(), 1);
        assert_eq!(ALLOWED_SEMANTIC_KINDS.len(), 39);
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

    fn v2_surface(version: u8, root: &str) -> String {
        format!(
            r#"{{"kind":"semantic","version":{version},"title":"T","root":{root},"actions":[]}}"#
        )
    }

    #[test]
    fn semantic_v2_kinds_need_version_two() {
        let meter = r#"{"kind":"meter","attrs":{"label":"Disk","value":3,"max":"10","unit":"GB"}}"#;
        assert!(parse_surface(&v2_surface(1, meter)).is_err());
        let parsed = parse_surface(&v2_surface(2, meter)).unwrap().unwrap();
        let WorldSurface::Semantic(surface) = parsed else {
            panic!("expected WorldSurface::Semantic");
        };
        assert_eq!(surface.version, 2);
        assert!(surface.text_projection().contains("Disk: 3/10 GB"));
        assert!(parse_surface(&v2_surface(3, r#"{"kind":"text","text":"x"}"#)).is_err());
    }

    #[test]
    fn semantic_v2_shapes_are_checked() {
        let bad = [
            r#"{"kind":"meter","attrs":{"value":3}}"#,
            r#"{"kind":"meter","attrs":{"value":3,"max":2,"min":5}}"#,
            r#"{"kind":"meter","attrs":{"value":"x","max":2}}"#,
            r#"{"kind":"badge","attrs":{"tone":"loud"},"text":"x"}"#,
            r#"{"kind":"badge","attrs":{"tone":"info"}}"#,
            r#"{"kind":"sparkline","attrs":{"points":"1,,2"}}"#,
            r#"{"kind":"sparkline","attrs":{}}"#,
            r#"{"kind":"tree","children":[{"kind":"text","text":"x"}]}"#,
            r#"{"kind":"tree-item","attrs":{"label":"orphan"}}"#,
            r#"{"kind":"tree","children":[{"kind":"tree-item"}]}"#,
            r#"{"kind":"tree","children":[{"kind":"tree-item","attrs":{"label":"a","expanded":"maybe"}}]}"#,
        ];
        for root in bad {
            assert!(parse_surface(&v2_surface(2, root)).is_err(), "{root}");
        }
        let many = vec!["1"; MAX_SPARKLINE_POINTS + 1].join(",");
        let too_many = format!(r#"{{"kind":"sparkline","attrs":{{"points":"{many}"}}}}"#);
        assert!(parse_surface(&v2_surface(2, &too_many)).is_err());
    }

    #[test]
    fn semantic_v2_document_projects_every_value() {
        let root = r#"{"kind":"page","children":[
            {"kind":"badge","attrs":{"tone":"warning"},"text":"3 stale"},
            {"kind":"toast","children":["Saved"]},
            {"kind":"sparkline","attrs":{"title":"Load","points":"1, 4.5,2"}},
            {"kind":"tree","attrs":{"label":"Files"},"children":[
                {"kind":"tree-item","attrs":{"label":"src","expanded":false},"children":[
                    {"kind":"tree-item","text":"main.rs"}
                ]}
            ]}
        ]}"#;
        let parsed = parse_surface(&v2_surface(2, root)).unwrap().unwrap();
        let WorldSurface::Semantic(surface) = parsed else {
            panic!("expected WorldSurface::Semantic");
        };
        let text = surface.text_projection();
        assert!(text.contains("[warning] 3 stale"), "{text}");
        assert!(text.contains("[Saved]"), "{text}");
        assert!(text.contains("Load: 1 4.5 2"), "{text}");
        assert!(text.contains("- src"), "{text}");
        assert!(text.contains("- main.rs"), "{text}");
    }

    #[test]
    fn wire_audio_projection_preserves_readable_alternate_labels() {
        let root = r#"{"kind":"page","children":[
            {"kind":"music-score","attrs":{"title":"  ","caption":"Evening score"}},
            {"kind":"ambient-loop","attrs":{"caption":"  ","label":"Window rain"}},
            {"kind":"spatial-source","attrs":{"caption":"  ","label":"Harbor buoy"}}
        ]}"#;
        let parsed = parse_surface(&v2_surface(2, root)).unwrap().unwrap();
        let WorldSurface::Semantic(surface) = parsed else {
            panic!("expected WorldSurface::Semantic");
        };
        let text = surface.text_projection();
        assert!(text.contains("[Evening score]"), "{text}");
        assert!(text.contains("[Window rain (loop)]"), "{text}");
        assert!(text.contains("[Spatial: Harbor buoy]"), "{text}");
    }

    #[test]
    fn semantic_v2_audio_primitives_validate_and_project() {
        let cue = r#"{"kind":"audio-cue","attrs":{"caption":"Harbor bell","gain":0.75}}"#;
        assert!(parse_surface(&v2_surface(1, cue)).is_err());

        for bad_root in [
            r#"{"kind":"audio-cue","attrs":{"gain":1.5}}"#,
            r#"{"kind":"ambient-loop","attrs":{"gain":-0.1}}"#,
            r#"{"kind":"music-score","attrs":{"format":"ogg"}}"#,
            r#"{"kind":"music-score","attrs":{"tempo":10}}"#,
            r#"{"kind":"music-score","attrs":{"tempo":321}}"#,
            r#"{"kind":"spatial-source","attrs":{"x":10001}}"#,
            r#"{"kind":"spatial-source","attrs":{"z":-10001}}"#,
        ] {
            assert!(
                parse_surface(&v2_surface(2, bad_root)).is_err(),
                "{bad_root}"
            );
        }

        let root = r#"{"kind":"page","children":[
            {"kind":"audio-cue","attrs":{"caption":"Harbor bell","gain":0.75}},
            {"kind":"speech-utterance","attrs":{"speaker":"Captain"},"text":"Cast off"},
            {"kind":"music-score","attrs":{"title":"Sea Shanty","format":"midi","tempo":120}},
            {"kind":"ambient-loop","attrs":{"caption":"Harbor surf","gain":0.5}},
            {"kind":"spatial-source","attrs":{"caption":"Buoy","x":2,"z":-4}}
        ]}"#;
        let parsed = parse_surface(&v2_surface(2, root)).unwrap().unwrap();
        let WorldSurface::Semantic(surface) = parsed else {
            panic!("expected WorldSurface::Semantic");
        };
        let text = surface.text_projection();
        assert!(text.contains("[Harbor bell]"), "{text}");
        assert!(text.contains("Captain: Cast off"), "{text}");
        assert!(text.contains("[Sea Shanty (midi; 120 BPM)]"), "{text}");
        assert!(text.contains("[Harbor surf (loop; 50%)]"), "{text}");
        assert!(text.contains("[Spatial: Buoy at 2, 0, -4]"), "{text}");
    }
}
