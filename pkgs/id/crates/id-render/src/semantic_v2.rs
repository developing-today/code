//! `semantic/2` component kinds and their deterministic degradation into
//! `semantic/1` (#21537, first slice).
//!
//! `semantic/2` adds component kinds to the `semantic/1` vocabulary. This
//! slice carries four of the twelve kinds named in the Track D research
//! (`doc/2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs`):
//!
//! - `meter`: a bounded quantity (`value`, `max`, optional `min`, `label`,
//!   `unit`).
//! - `badge` and `toast`: a short status marker or a transient status
//!   message (`tone` is `info`, `success`, `warning` or `error`).
//! - `sparkline`: a compact series (`points` as comma-separated numbers,
//!   optional `title` and `unit`). The raw points always survive, so a
//!   reader without graphics can inspect every value.
//! - `tree` with nested `tree-item` children (`label`, optional
//!   `expanded`).
//! - `audio-cue`: a native text fallback using only the authored `caption`.
//! - `speech-utterance`: a native transcript using authored text and optional `speaker`.
//!
//! Every lowerer that has no native form for a kind gets the output of
//! [`degrade`], which rewrites each `semantic/2` element into `semantic/1`
//! elements it already knows. The rewrite is a pure function of the node
//! and the [`Charset`], so a Gopher client and a plain terminal see the
//! same values, and collapsing a tree is never applied in text: whether a
//! branch is open is presentation state, not content.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::lower_semantic::{SemanticDocNode, is_directional_formatting};

/// Element kinds added by `semantic/2` in this slice.
pub const SEMANTIC_V2_KINDS: &[&str] = &[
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

/// Accepted values of the `tone` attribute on `badge` and `toast`.
pub const TONES: &[&str] = &["info", "success", "warning", "error"];

/// Most points a `sparkline` may carry.
pub const MAX_SPARKLINE_POINTS: usize = 512;

/// Width, in cells, of the text bar drawn for a `meter`.
pub const METER_BAR_CELLS: usize = 10;

/// Character repertoire a degraded document may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charset {
    /// Unicode block elements (terminal, Gemini).
    Unicode,
    /// Printable ASCII only (Gopher).
    Ascii,
}

const UNICODE_RAMP: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
const ASCII_RAMP: [char; 8] = ['_', '.', ',', '-', '=', '+', '*', '#'];

/// True if `kind` is one of the `semantic/2` kinds in [`SEMANTIC_V2_KINDS`].
#[must_use]
pub fn is_v2_kind(kind: &str) -> bool {
    SEMANTIC_V2_KINDS.contains(&kind)
}

/// True if any element in the tree under `node` has a `semantic/2` kind.
#[must_use]
pub fn contains_v2(node: &SemanticDocNode) -> bool {
    match node {
        SemanticDocNode::Text(_) => false,
        SemanticDocNode::Element { kind, children, .. } => {
            is_v2_kind(kind) || children.iter().any(contains_v2)
        }
    }
}

/// Rewrite `node` so it uses only `semantic/1` kinds, borrowing it
/// unchanged when it holds no `semantic/2` element.
#[must_use]
pub fn degrade_cow(node: &SemanticDocNode, charset: Charset) -> Cow<'_, SemanticDocNode> {
    if contains_v2(node) {
        Cow::Owned(degrade(node, charset))
    } else {
        Cow::Borrowed(node)
    }
}

/// Rewrite every `semantic/2` element under `node` into `semantic/1`
/// elements. Elements of other kinds keep their kind, attributes and text;
/// only their children are rewritten.
#[must_use]
pub fn degrade(node: &SemanticDocNode, charset: Charset) -> SemanticDocNode {
    match node {
        SemanticDocNode::Text(s) => SemanticDocNode::Text(s.clone()),
        SemanticDocNode::Element {
            kind,
            attrs,
            text,
            children,
        } => match kind.as_str() {
            "meter" => text_element("text", meter_line(attrs, charset)),
            "badge" => text_element("strong", badge_line(attrs, text.as_deref(), children)),
            "toast" => text_element("alert", badge_line(attrs, text.as_deref(), children)),
            "sparkline" => degrade_sparkline(attrs, charset),
            "audio-cue" => degrade_audio_cue(attrs),
            "speech-utterance" => degrade_speech(attrs, text.as_deref(), children),
            "music-score" => degrade_music_score(attrs),
            "ambient-loop" => degrade_ambient_loop(attrs),
            "spatial-source" => degrade_spatial_source(attrs),
            "tree" => element(
                "list",
                tree_title_attrs(attrs),
                None,
                tree_items(children, charset),
            ),
            "tree-item" => degrade_tree_item(attrs, text.as_deref(), children, charset),
            _ => SemanticDocNode::Element {
                kind: kind.clone(),
                attrs: attrs.clone(),
                text: text.clone(),
                children: children.iter().map(|c| degrade(c, charset)).collect(),
            },
        },
    }
}

fn element(
    kind: &str,
    attrs: BTreeMap<String, String>,
    text: Option<String>,
    children: Vec<SemanticDocNode>,
) -> SemanticDocNode {
    SemanticDocNode::Element {
        kind: kind.to_owned(),
        attrs,
        text,
        children,
    }
}

fn text_element(kind: &str, text: String) -> SemanticDocNode {
    element(kind, BTreeMap::new(), Some(text), Vec::new())
}

pub(crate) fn tree_title(attrs: &BTreeMap<String, String>) -> Option<String> {
    attrs
        .get("label")
        .and_then(|label| one_line_text(label))
        .or_else(|| attrs.get("title").and_then(|title| one_line_text(title)))
}

fn tree_title_attrs(attrs: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    tree_title(attrs).map_or_else(BTreeMap::new, |title| {
        BTreeMap::from([("title".to_owned(), title)])
    })
}

fn inline_text(text: Option<&str>, children: &[SemanticDocNode]) -> String {
    let mut out = text.unwrap_or_default().to_owned();
    for child in children {
        collect_text(child, &mut out);
    }
    out.trim().to_owned()
}

fn collect_text(node: &SemanticDocNode, out: &mut String) {
    match node {
        SemanticDocNode::Text(s) => out.push_str(s),
        SemanticDocNode::Element { text, children, .. } => {
            if let Some(t) = text {
                out.push_str(t);
            }
            for child in children {
                collect_text(child, out);
            }
        }
    }
}

/// Parse a numeric attribute, accepting only finite values.
#[must_use]
pub fn parse_number(raw: Option<&String>) -> Option<f64> {
    raw.and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
}

/// Parse a `sparkline`'s `points` attribute: comma-separated finite
/// numbers, at least one and at most [`MAX_SPARKLINE_POINTS`].
#[must_use]
pub fn parse_points(raw: &str) -> Option<Vec<f64>> {
    parse_point_fields(raw.split(','))
}

fn parse_point_fields<'a>(fields: impl Iterator<Item = &'a str>) -> Option<Vec<f64>> {
    // One surplus field distinguishes an exact-limit series from overflow.
    // Do not parse or allocate entries for the rest of an over-limit series.
    let points: Option<Vec<f64>> = fields
        .take(MAX_SPARKLINE_POINTS + 1)
        .map(|p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect();
    points.filter(|p| !p.is_empty() && p.len() <= MAX_SPARKLINE_POINTS)
}

/// Format a number without trailing zeros: integers print bare, other
/// values with at most three decimals.
#[must_use]
pub fn format_number(v: f64) -> String {
    if v.is_finite() && v.abs() >= 1e21 {
        return format!("{v:e}");
    }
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

/// The resolved numbers of a `meter`: `(min, value, max)`, with `value`
/// clamped into range and `min` defaulting to zero. `None` when `value`
/// or `max` is missing or `max <= min`.
#[must_use]
pub fn meter_values(attrs: &BTreeMap<String, String>) -> Option<(f64, f64, f64)> {
    let min = parse_number(attrs.get("min")).unwrap_or(0.0);
    let max = parse_number(attrs.get("max"))?;
    let value = parse_number(attrs.get("value"))?;
    (max > min).then(|| (min, value.clamp(min, max), max))
}

// Finite endpoints of opposite sign can have an infinite difference.
// Halve all three inputs only in that case, preserving the normal fast path.
pub(crate) fn finite_range_fraction(value: f64, min: f64, max: f64) -> f64 {
    let span = max - min;
    if span.is_finite() {
        (value - min) / span
    } else {
        (value * 0.5 - min * 0.5) / (max * 0.5 - min * 0.5)
    }
}

/// Whole percent of `value` between `min` and `max`, rounded down.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the ratio is clamped to 0..=1 before scaling, so the result fits in 0..=100"
)]
pub fn meter_percent(min: f64, value: f64, max: f64) -> u8 {
    let ratio = finite_range_fraction(value, min, max).clamp(0.0, 1.0);
    (ratio * 100.0).floor() as u8
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "cell counts are tiny and the ratio is clamped to 0..=1"
)]
fn meter_bar(min: f64, value: f64, max: f64, charset: Charset) -> String {
    let ratio = finite_range_fraction(value, min, max).clamp(0.0, 1.0);
    let filled = ((ratio * METER_BAR_CELLS as f64).round() as usize).min(METER_BAR_CELLS);
    let (on, off) = match charset {
        Charset::Unicode => ('█', '░'),
        Charset::Ascii => ('#', '-'),
    };
    let mut bar = String::from("[");
    bar.extend(std::iter::repeat_n(on, filled));
    bar.extend(std::iter::repeat_n(off, METER_BAR_CELLS - filled));
    bar.push(']');
    bar
}

pub(crate) fn meter_number(value: f64) -> String {
    // Keep the normal compact display, but never show a nonzero reading
    // or range endpoint as zero solely because of decimal formatting.
    if value != 0.0 && value.abs() < 0.0005 {
        format!("{value:e}")
    } else {
        format_number(value)
    }
}

fn meter_line(attrs: &BTreeMap<String, String>, charset: Charset) -> String {
    let label = attrs.get("label").and_then(|label| one_line_text(label));
    let label = label.as_deref().unwrap_or("Meter");
    let Some((min, value, max)) = meter_values(attrs) else {
        return format!("{label}: unknown");
    };
    let unit = attrs
        .get("unit")
        .and_then(|unit| one_line_text(unit))
        .map_or_else(String::new, |unit| format!(" {unit}"));
    format!(
        "{label}: {} {}/{}{unit} ({}%)",
        meter_bar(min, value, max, charset),
        meter_number(value),
        meter_number(max),
        meter_percent(min, value, max),
    )
}

/// The `tone` of a `badge` or `toast`, if it is one of [`TONES`].
#[must_use]
pub fn tone(attrs: &BTreeMap<String, String>) -> Option<&'static str> {
    let raw = attrs.get("tone")?;
    TONES.iter().copied().find(|t| *t == raw.trim())
}

fn badge_line(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
) -> String {
    let body = one_line_text(&inline_text(text, children));
    match (tone(attrs), body.as_deref()) {
        (Some(tone), Some(text)) => format!("[{tone}] {text}"),
        (Some(tone), None) => format!("[{tone}]"),
        (None, Some(text)) => format!("[{text}]"),
        (None, None) => "[Status]".to_owned(),
    }
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the level is clamped to 0..=7 before the cast"
)]
fn ramp_char(v: f64, lo: f64, hi: f64, charset: Charset) -> char {
    let ramp = match charset {
        Charset::Unicode => &UNICODE_RAMP,
        Charset::Ascii => &ASCII_RAMP,
    };
    if hi <= lo {
        return ramp[ramp.len() / 2];
    }
    let level = (finite_range_fraction(v, lo, hi) * 7.0)
        .round()
        .clamp(0.0, 7.0) as usize;
    ramp[level]
}

fn glyphs_for_range(points: &[f64], lo: f64, hi: f64, charset: Charset) -> String {
    points
        .iter()
        .map(|&v| ramp_char(v, lo, hi, charset))
        .collect()
}

/// Render `points` as one character per point on the [`Charset`]'s ramp.
#[must_use]
pub fn sparkline_glyphs(points: &[f64], charset: Charset) -> String {
    sparkline_summary(points).map_or_else(String::new, |(lo, hi, _)| {
        glyphs_for_range(points, lo, hi, charset)
    })
}

/// `min`, `max` and `last` of a non-empty series.
#[must_use]
pub fn sparkline_summary(points: &[f64]) -> Option<(f64, f64, f64)> {
    let last = *points.last()?;
    let (lo, hi) = points
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &value| {
            (lo.min(value), hi.max(value))
        });
    Some((lo, hi, last))
}

// Machine-readable coordinates and raw values must round-trip. Keep
// extreme magnitudes short without rounding small values to zero.
pub(crate) fn format_exact_value(value: f64) -> String {
    if value != 0.0 && !(1e-3..1e21).contains(&value.abs()) {
        format!("{value:e}")
    } else {
        value.to_string()
    }
}

fn degrade_sparkline(attrs: &BTreeMap<String, String>, charset: Charset) -> SemanticDocNode {
    let title = attrs.get("title").and_then(|title| one_line_text(title));
    let title = title.as_deref().unwrap_or("Series");
    let unit = attrs
        .get("unit")
        .and_then(|unit| one_line_text(unit))
        .map_or_else(String::new, |unit| format!(" {unit}"));
    let Some(points) = attrs.get("points").and_then(|p| parse_points(p)) else {
        return text_element("text", format!("{title}: no data"));
    };
    let Some((lo, hi, last)) = sparkline_summary(&points) else {
        return text_element("text", format!("{title}: no data"));
    };
    let mut values = String::new();
    for (i, v) in points.iter().enumerate() {
        if i > 0 {
            values.push(' ');
        }
        let _ = write!(values, "{}", format_exact_value(*v));
    }
    element(
        "section",
        BTreeMap::new(),
        None,
        vec![
            text_element(
                "text",
                format!(
                    "{title}: {} (min {}, max {}, last {}{unit})",
                    glyphs_for_range(&points, lo, hi, charset),
                    format_number(lo),
                    format_number(hi),
                    format_number(last),
                ),
            ),
            text_element("pre", values),
        ],
    )
}

/// Normalize an attribute string to a single line with control and
/// directional-formatting code points stripped.
#[must_use]
pub fn one_line_text(raw: &str) -> Option<String> {
    let mut normalized = String::new();
    let mut space = false;
    for ch in raw.chars() {
        if is_directional_formatting(ch) {
            continue;
        }
        if ch.is_whitespace() || ch.is_control() {
            space = !normalized.is_empty();
            continue;
        }
        if space {
            normalized.push(' ');
            space = false;
        }
        normalized.push(ch);
    }
    (!normalized.is_empty()).then_some(normalized)
}

/// Allowlisted `music-score` `format` attribute spellings.
pub const MUSIC_SCORE_FORMATS: &[&str] = &["midi", "xm", "mml", "procedural", "blob"];

/// Author-facing one-line caption for an `audio-cue` element.
#[must_use]
pub fn audio_cue_caption(attrs: &BTreeMap<String, String>) -> String {
    attrs
        .get("caption")
        .and_then(|value| one_line_text(value))
        .unwrap_or_else(|| "Sound cue".to_owned())
}

/// Validated `0.0..=1.0` gain for an `audio-cue` element.
#[must_use]
pub fn audio_cue_gain(attrs: &BTreeMap<String, String>) -> Option<f64> {
    parse_number(attrs.get("gain")).filter(|v| (0.0..=1.0).contains(v))
}

// Keep authored text, not any media reference or playback metadata.
fn degrade_audio_cue(attrs: &BTreeMap<String, String>) -> SemanticDocNode {
    text_element("text", format!("[{}]", audio_cue_caption(attrs)))
}

/// Sanitized `(speaker, words)` pair for a `speech-utterance` element.
#[must_use]
pub fn speech_parts(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
) -> (Option<String>, String) {
    let words = text
        .and_then(one_line_text)
        .or_else(|| one_line_text(&inline_text(None, children)));
    let Some(words) = words else {
        return (None, "[Speech]".to_owned());
    };
    let speaker = attrs.get("speaker").and_then(|name| one_line_text(name));
    (speaker, words)
}

fn degrade_speech(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
) -> SemanticDocNode {
    let (speaker, words) = speech_parts(attrs, text, children);
    let line = match speaker {
        Some(name) => format!("{name}: {words}"),
        None => words,
    };
    text_element("text", line)
}

/// Allowlisted lowercase format of a `music-score` element, if present.
#[must_use]
pub fn music_score_format(attrs: &BTreeMap<String, String>) -> Option<&'static str> {
    let raw = attrs.get("format")?.trim().to_ascii_lowercase();
    MUSIC_SCORE_FORMATS
        .iter()
        .copied()
        .find(|allowed| *allowed == raw)
}

/// Validated `20..=320` BPM tempo of a `music-score` element, if present.
#[must_use]
pub fn music_score_tempo(attrs: &BTreeMap<String, String>) -> Option<f64> {
    parse_number(attrs.get("tempo")).filter(|bpm| (20.0..=320.0).contains(bpm))
}

fn first_readable_audio_label(
    attrs: &BTreeMap<String, String>,
    preferred: &str,
    alternate: &str,
    default: &str,
) -> String {
    attrs
        .get(preferred)
        .and_then(|value| one_line_text(value))
        .or_else(|| attrs.get(alternate).and_then(|value| one_line_text(value)))
        .unwrap_or_else(|| default.to_owned())
}

/// The readable name shared by the music region and its text caption.
pub(crate) fn music_score_label(attrs: &BTreeMap<String, String>) -> String {
    first_readable_audio_label(attrs, "title", "caption", "Music")
}

/// Deterministic readable fallback label for a `music-score` element.
#[must_use]
pub fn music_score_summary(attrs: &BTreeMap<String, String>) -> String {
    let label = music_score_label(attrs);
    let mut parts = Vec::new();
    if let Some(fmt) = music_score_format(attrs) {
        parts.push(fmt.to_owned());
    }
    if let Some(tempo) = music_score_tempo(attrs) {
        parts.push(format!("{} BPM", format_number(tempo)));
    }
    if parts.is_empty() {
        format!("[{label}]")
    } else {
        format!("[{label} ({})]", parts.join("; "))
    }
}

fn degrade_music_score(attrs: &BTreeMap<String, String>) -> SemanticDocNode {
    text_element("text", music_score_summary(attrs))
}

/// Validated `0.0..=1.0` gain for an `ambient-loop` element.
#[must_use]
pub fn ambient_loop_gain(attrs: &BTreeMap<String, String>) -> Option<f64> {
    parse_number(attrs.get("gain")).filter(|v| (0.0..=1.0).contains(v))
}

/// Deterministic readable fallback label for an `ambient-loop` element.
#[must_use]
pub fn ambient_loop_summary(attrs: &BTreeMap<String, String>) -> String {
    let label = first_readable_audio_label(attrs, "caption", "label", "Ambient");
    match ambient_loop_gain(attrs) {
        Some(gain) => format!(
            "[{label} (loop; {}%)]",
            format_number((gain * 100.0).round())
        ),
        None => format!("[{label} (loop)]"),
    }
}

fn degrade_ambient_loop(attrs: &BTreeMap<String, String>) -> SemanticDocNode {
    text_element("text", ambient_loop_summary(attrs))
}

/// Validated `[x, y, z]` coordinates within `-10_000..=10_000` for a
/// `spatial-source` element when at least one axis is supplied validly.
#[must_use]
pub fn spatial_source_coords(attrs: &BTreeMap<String, String>) -> Option<[f64; 3]> {
    let has_any = ["x", "y", "z"].iter().any(|k| attrs.contains_key(*k));
    if !has_any {
        return None;
    }
    let parse_axis = |key: &str| match attrs.get(key) {
        None => Some(0.0),
        Some(raw) => parse_number(Some(raw)).filter(|v| (-10_000.0..=10_000.0).contains(v)),
    };
    Some([parse_axis("x")?, parse_axis("y")?, parse_axis("z")?])
}

/// Deterministic readable fallback label for a `spatial-source` element.
#[must_use]
pub fn spatial_source_summary(attrs: &BTreeMap<String, String>) -> String {
    let label = first_readable_audio_label(attrs, "caption", "label", "Sound source");
    match spatial_source_coords(attrs) {
        Some([x, y, z]) => format!(
            "[Spatial: {label} at {}, {}, {}]",
            format_number(x),
            format_number(y),
            format_number(z)
        ),
        None => format!("[Spatial: {label}]"),
    }
}

fn degrade_spatial_source(attrs: &BTreeMap<String, String>) -> SemanticDocNode {
    text_element("text", spatial_source_summary(attrs))
}

fn tree_items(children: &[SemanticDocNode], charset: Charset) -> Vec<SemanticDocNode> {
    children
        .iter()
        .filter_map(|child| match child {
            SemanticDocNode::Element { kind, .. } if kind == "tree-item" => {
                Some(degrade(child, charset))
            }
            SemanticDocNode::Text(s)
                if !s.chars().any(|ch| {
                    !ch.is_whitespace() && !ch.is_control() && !is_directional_formatting(ch)
                }) =>
            {
                None
            }
            other => Some(element(
                "item",
                BTreeMap::new(),
                None,
                vec![degrade(other, charset)],
            )),
        })
        .collect()
}

fn degrade_tree_item(
    attrs: &BTreeMap<String, String>,
    text: Option<&str>,
    children: &[SemanticDocNode],
    charset: Charset,
) -> SemanticDocNode {
    let explicit_label = attrs
        .get("label")
        .and_then(|label| one_line_text(label))
        .or_else(|| text.and_then(one_line_text));
    let (label, nested_children) = if let Some(label) = explicit_label {
        (label, children)
    } else {
        // Leading text fragments can be the authored label. A nested node
        // (including a child tree item) is never borrowed for that label.
        let prefix = children
            .iter()
            .take_while(|node| matches!(node, SemanticDocNode::Text(_)))
            .count();
        match one_line_text(&inline_text(None, &children[..prefix])) {
            Some(label) => (label, &children[prefix..]),
            None => ("(item)".to_owned(), children),
        }
    };
    let nested = tree_items(nested_children, charset);
    let kids = if nested.is_empty() {
        Vec::new()
    } else {
        vec![element("list", BTreeMap::new(), None, nested)]
    };
    element("item", BTreeMap::new(), Some(label), kids)
}

#[cfg(test)]
#[expect(
    clippy::panic,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn el(
        kind: &str,
        attrs: &[(&str, &str)],
        text: Option<&str>,
        children: Vec<SemanticDocNode>,
    ) -> SemanticDocNode {
        SemanticDocNode::Element {
            kind: kind.into(),
            attrs: attrs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            text: text.map(str::to_owned),
            children,
        }
    }

    fn kinds(node: &SemanticDocNode, out: &mut Vec<String>) {
        if let SemanticDocNode::Element { kind, children, .. } = node {
            out.push(kind.clone());
            for c in children {
                kinds(c, out);
            }
        }
    }

    fn text_of(node: &SemanticDocNode) -> String {
        let mut s = String::new();
        collect_text(node, &mut s);
        s
    }

    #[test]
    fn numbers_format_without_trailing_zeros() {
        assert_eq!(format_number(3.0), "3");
        assert_eq!(format_number(2.5), "2.5");
        assert_eq!(format_number(1.0 / 3.0), "0.333");
        assert_eq!(format_number(-0.0001), "0");
        assert_eq!(format_number(-12.25), "-12.25");
    }

    #[test]
    fn finite_extreme_ranges_keep_meter_and_sparkline_output() {
        let large = 1e308;
        assert_eq!(format_number(large), "1e308");
        assert_eq!(format_number(-large), "-1e308");
        assert_eq!(meter_percent(-large, 0.0, large), 50);
        assert_eq!(meter_percent(-large, large, large), 100);
        assert_eq!(
            meter_bar(-large, 0.0, large, Charset::Ascii),
            "[#####-----]"
        );
        assert_eq!(
            sparkline_glyphs(&[-large, 0.0, large], Charset::Unicode),
            "▁▅█"
        );
    }

    #[test]
    fn meter_degrades_to_one_text_line_in_both_charsets() {
        let m = el(
            "meter",
            &[
                ("label", "Disk"),
                ("value", "3"),
                ("max", "10"),
                ("unit", "GB"),
            ],
            None,
            vec![],
        );
        let uni = degrade(&m, Charset::Unicode);
        assert_eq!(text_of(&uni), "Disk: [███░░░░░░░] 3/10 GB (30%)");
        let ascii = degrade(&m, Charset::Ascii);
        assert_eq!(text_of(&ascii), "Disk: [###-------] 3/10 GB (30%)");
        assert!(text_of(&ascii).is_ascii());
    }

    #[test]
    fn native_meter_preserves_nonzero_values_below_decimal_precision() {
        let small = el(
            "meter",
            &[("value", "0.000125"), ("max", "0.00025"), ("unit", "s")],
            None,
            vec![],
        );
        let zero = el(
            "meter",
            &[("value", "-0"), ("max", "0.00025"), ("unit", "s")],
            None,
            vec![],
        );
        for charset in [Charset::Unicode, Charset::Ascii] {
            assert!(text_of(&degrade(&small, charset)).ends_with(" 1.25e-4/2.5e-4 s (50%)"));
            assert!(text_of(&degrade(&zero, charset)).ends_with(" 0/2.5e-4 s (0%)"));
        }
    }

    #[test]
    fn native_meter_normalizes_label_and_unit_without_losing_words() {
        let authored = el(
            "meter",
            &[
                ("label", "  \u{202e}مساحة\nالقرص "),
                ("unit", " GiB /\tث \u{0007}"),
                ("value", "3"),
                ("max", "10"),
            ],
            None,
            vec![],
        );
        let blank_unit = el(
            "meter",
            &[("unit", "\u{0007}\u{202e}"), ("value", "10"), ("max", "10")],
            None,
            vec![],
        );
        let unknown = el("meter", &[("label", "\u{202e}\n")], None, vec![]);
        for charset in [Charset::Unicode, Charset::Ascii] {
            let shown = degrade(&authored, charset);
            assert!(text_of(&shown).starts_with("مساحة القرص: "));
            assert!(text_of(&shown).ends_with(" 3/10 GiB / ث (30%)"));
            assert!(!text_of(&shown).chars().any(char::is_control));
            assert!(text_of(&degrade(&blank_unit, charset)).ends_with(" 10/10 (100%)"));
            assert_eq!(text_of(&degrade(&unknown, charset)), "Meter: unknown");
        }
    }

    #[test]
    fn meter_clamps_and_reports_unknown() {
        let over = el("meter", &[("value", "15"), ("max", "10")], None, vec![]);
        assert_eq!(
            text_of(&degrade(&over, Charset::Ascii)),
            "Meter: [##########] 10/10 (100%)"
        );
        let ranged = el(
            "meter",
            &[("value", "15"), ("min", "10"), ("max", "20")],
            None,
            vec![],
        );
        assert_eq!(
            text_of(&degrade(&ranged, Charset::Ascii)),
            "Meter: [#####-----] 15/20 (50%)"
        );
        let bad = el("meter", &[("value", "x"), ("max", "10")], None, vec![]);
        assert_eq!(text_of(&degrade(&bad, Charset::Ascii)), "Meter: unknown");
        let inverted = el(
            "meter",
            &[("value", "1"), ("min", "5"), ("max", "5")],
            None,
            vec![],
        );
        assert_eq!(
            text_of(&degrade(&inverted, Charset::Ascii)),
            "Meter: unknown"
        );
    }

    #[test]
    fn badge_and_toast_carry_tone_in_text() {
        let b = el("badge", &[("tone", "warning")], Some("3 stale"), vec![]);
        let d = degrade(&b, Charset::Unicode);
        assert_eq!(text_of(&d), "[warning] 3 stale");
        let mut k = Vec::new();
        kinds(&d, &mut k);
        assert_eq!(k, ["strong"]);

        let t = el(
            "toast",
            &[("tone", "bogus")],
            None,
            vec![SemanticDocNode::Text("Saved".into())],
        );
        let d = degrade(&t, Charset::Unicode);
        assert_eq!(text_of(&d), "[Saved]");
        let mut k = Vec::new();
        kinds(&d, &mut k);
        assert_eq!(k, ["alert"]);
    }

    #[test]
    fn native_status_text_is_readable_when_blank_or_multiline() {
        let empty = el("badge", &[], Some("\u{202e}\n"), vec![]);
        let tone_only = el("toast", &[("tone", "warning")], Some("\u{0007}"), vec![]);
        let authored = el(
            "toast",
            &[("tone", "success")],
            Some("  \u{202e}تم\n"),
            vec![SemanticDocNode::Text("الحفظ  ".into())],
        );
        for charset in [Charset::Unicode, Charset::Ascii] {
            assert_eq!(text_of(&degrade(&empty, charset)), "[Status]");
            assert_eq!(text_of(&degrade(&tone_only, charset)), "[warning]");
            assert_eq!(text_of(&degrade(&authored, charset)), "[success] تم الحفظ");
        }
    }

    #[test]
    fn sparkline_keeps_every_point_and_summary() {
        let s = el(
            "sparkline",
            &[("title", "Load"), ("points", "1, 4,2,8"), ("unit", "ms")],
            None,
            vec![],
        );
        let d = degrade(&s, Charset::Unicode);
        let txt = text_of(&d);
        assert!(
            txt.starts_with("Load: ▁▄▂█ (min 1, max 8, last 8 ms)"),
            "{txt}"
        );
        assert!(txt.ends_with("1 4 2 8"), "{txt}");
        let a = text_of(&degrade(&s, Charset::Ascii));
        assert!(a.is_ascii(), "{a}");
        assert!(a.contains("_-.#"), "{a}");
    }

    #[test]
    fn native_sparkline_raw_values_round_trip_without_summary_rounding() {
        let encoded = "0.00004,-0,1.23456789,-1e308,5e-324";
        let node = el("sparkline", &[("points", encoded)], None, vec![]);
        let expected: Vec<_> = parse_points(encoded)
            .unwrap()
            .into_iter()
            .map(f64::to_bits)
            .collect();
        for charset in [Charset::Ascii, Charset::Unicode] {
            let SemanticDocNode::Element { children, .. } = degrade(&node, charset) else {
                panic!("expected a sparkline section");
            };
            let raw = text_of(&children[1]);
            assert!(raw.is_ascii(), "{raw}");
            let actual: Vec<_> = raw
                .split_whitespace()
                .map(|word| word.parse::<f64>().unwrap().to_bits())
                .collect();
            assert_eq!(actual, expected, "{raw}");
        }
    }

    #[test]
    fn native_sparkline_normalizes_title_and_unit_without_losing_data() {
        let authored = el(
            "sparkline",
            &[
                ("title", " \u{202e}زمن\nالتحميل "),
                ("unit", " ms\t/ طلب "),
                ("points", "1,2"),
            ],
            None,
            vec![],
        );
        let unknown = el("sparkline", &[("title", "\u{202e}\n")], None, vec![]);
        for (charset, glyphs) in [(Charset::Ascii, "_#"), (Charset::Unicode, "▁█")] {
            let summary = format!("زمن التحميل: {glyphs} (min 1, max 2, last 2 ms / طلب)");
            let shown = text_of(&degrade(&authored, charset));
            assert!(shown.starts_with(&summary), "{shown}");
            assert!(shown.ends_with("1 2"), "{shown}");
            assert_eq!(text_of(&degrade(&unknown, charset)), "Series: no data");
        }
    }

    #[test]
    fn sparkline_fallback_keeps_each_glyph_at_the_point_limit() {
        let encoded = vec!["-2,6"; MAX_SPARKLINE_POINTS / 2].join(",");
        let s = el(
            "sparkline",
            &[("title", "Load"), ("points", &encoded), ("unit", "ms")],
            None,
            vec![],
        );
        for (charset, pair) in [(Charset::Ascii, "_#"), (Charset::Unicode, "▁█")] {
            let expected = format!(
                "Load: {} (min -2, max 6, last 6 ms)",
                pair.repeat(MAX_SPARKLINE_POINTS / 2)
            );
            assert!(text_of(&degrade(&s, charset)).starts_with(&expected));
        }
    }

    #[test]
    fn sparkline_point_budget_is_exact_and_stops_reading_after_overflow() {
        let exact = vec!["1.25"; MAX_SPARKLINE_POINTS].join(",");
        assert_eq!(parse_points(&exact), Some(vec![1.25; MAX_SPARKLINE_POINTS]));
        assert_eq!(parse_points(&format!("{exact},2")), None);

        let mut seen = 0;
        let many = std::iter::repeat_n("1.25", MAX_SPARKLINE_POINTS * 10).inspect(|_| seen += 1);
        assert_eq!(parse_point_fields(many), None);
        assert_eq!(seen, MAX_SPARKLINE_POINTS + 1);
    }

    #[test]
    fn sparkline_flat_and_invalid_series() {
        let flat = el("sparkline", &[("points", "5,5,5")], None, vec![]);
        assert!(text_of(&degrade(&flat, Charset::Unicode)).starts_with("Series: ▅▅▅"));
        let bad = el("sparkline", &[("points", "1,,2")], None, vec![]);
        assert_eq!(text_of(&degrade(&bad, Charset::Unicode)), "Series: no data");
        let too_many = vec!["1"; MAX_SPARKLINE_POINTS + 1].join(",");
        assert!(parse_points(&too_many).is_none());
        assert!(parse_points("nan").is_none());
    }

    #[test]
    fn tree_becomes_nested_lists_and_ignores_collapse() {
        let tree = el(
            "tree",
            &[("label", "Files")],
            None,
            vec![
                el(
                    "tree-item",
                    &[("label", "src"), ("expanded", "false")],
                    None,
                    vec![el("tree-item", &[], Some("main.rs"), vec![])],
                ),
                el("tree-item", &[("label", "README.md")], None, vec![]),
            ],
        );
        let d = degrade(&tree, Charset::Unicode);
        let mut k = Vec::new();
        kinds(&d, &mut k);
        assert_eq!(k, ["list", "item", "list", "item", "item"]);
        assert_eq!(text_of(&d), "srcmain.rsREADME.md");
        let title = match &d {
            SemanticDocNode::Element { attrs, .. } => attrs.get("title").cloned(),
            SemanticDocNode::Text(_) => None,
        };
        assert_eq!(title.as_deref(), Some("Files"));
    }

    #[test]
    fn native_tree_omits_nonrendering_text_items_without_losing_labels() {
        let node = el(
            "tree",
            &[],
            None,
            vec![
                SemanticDocNode::Text(" \t\u{202e}\u{0007} ".to_owned()),
                SemanticDocNode::Text("ملفات".to_owned()),
                el(
                    "tree-item",
                    &[("label", "Branch")],
                    None,
                    vec![SemanticDocNode::Text("\u{2067}\n\u{2069}".to_owned())],
                ),
            ],
        );
        for charset in [Charset::Ascii, Charset::Unicode] {
            let SemanticDocNode::Element { children, .. } = degrade(&node, charset) else {
                panic!("expected a tree list");
            };
            assert_eq!(children.len(), 2);
            assert_eq!(text_of(&children[0]), "ملفات");
            let SemanticDocNode::Element { text, children, .. } = &children[1] else {
                panic!("expected the branch item");
            };
            assert_eq!(text.as_deref(), Some("Branch"));
            assert!(children.is_empty());
        }
    }

    #[test]
    fn native_tree_title_falls_back_to_readable_authored_title() {
        let blank_label = el(
            "tree",
            &[("label", " \u{202e}\t"), ("title", " دليل\nالملفات ")],
            None,
            vec![el("tree-item", &[], Some("child"), vec![])],
        );
        let explicit = el(
            "tree",
            &[("label", "\u{202e}Chosen\nlabel"), ("title", "Ignored")],
            None,
            vec![],
        );
        let empty = el(
            "tree",
            &[("label", "\u{0007}"), ("title", "\u{202e}")],
            None,
            vec![],
        );
        for charset in [Charset::Ascii, Charset::Unicode] {
            let title_for = |node| match degrade(node, charset) {
                SemanticDocNode::Element { mut attrs, .. } => attrs.remove("title"),
                SemanticDocNode::Text(_) => None,
            };
            assert_eq!(title_for(&blank_label).as_deref(), Some("دليل الملفات"));
            assert_eq!(text_of(&degrade(&blank_label, charset)), "child");
            assert_eq!(title_for(&explicit).as_deref(), Some("Chosen label"));
            assert_eq!(title_for(&empty), None);
        }
    }

    #[test]
    fn native_tree_item_uses_a_single_readable_label_in_both_charsets() {
        let item = el(
            "tree-item",
            &[("label", "  \u{2067}دليل\u{2069}\n\t  الملفات  ")],
            Some("suppressed body"),
            vec![el("tree-item", &[], Some(" child \t node "), vec![])],
        );
        for charset in [Charset::Ascii, Charset::Unicode] {
            let lowered = degrade(&item, charset);
            assert_eq!(text_of(&lowered), "دليل الملفاتchild node");
            let mut observed = Vec::new();
            kinds(&lowered, &mut observed);
            assert_eq!(observed, ["item", "list", "item"]);
        }
    }

    #[test]
    fn native_tree_item_falls_back_from_a_non_rendering_label() {
        let with_text = el(
            "tree-item",
            &[("label", " \u{2067}\u{2069}\t")],
            Some(" Folder\nname "),
            vec![],
        );
        let without_text = el(
            "tree-item",
            &[("label", "\u{2067}\u{2069}")],
            Some("  \n "),
            vec![],
        );
        for charset in [Charset::Ascii, Charset::Unicode] {
            assert_eq!(text_of(&degrade(&with_text, charset)), "Folder name");
            assert_eq!(text_of(&degrade(&without_text, charset)), "(item)");
        }
    }

    #[test]
    fn native_tree_item_labels_from_leading_text_without_flattening_children() {
        let child = el("tree-item", &[], Some("child"), vec![]);
        let item = el(
            "tree-item",
            &[("label", "\u{202e}")],
            None,
            vec![
                SemanticDocNode::Text("\u{202e}دليل ".into()),
                SemanticDocNode::Text("\nالملفات".into()),
                child.clone(),
                SemanticDocNode::Text("note".into()),
            ],
        );
        let explicit = el(
            "tree-item",
            &[("label", "Explicit")],
            None,
            vec![SemanticDocNode::Text("separate".into()), child.clone()],
        );
        let child_only = el("tree-item", &[], None, vec![child]);
        for charset in [Charset::Ascii, Charset::Unicode] {
            let lowered = degrade(&item, charset);
            assert_eq!(text_of(&lowered), "دليل الملفاتchildnote");
            let mut observed = Vec::new();
            kinds(&lowered, &mut observed);
            assert_eq!(observed, ["item", "list", "item", "item"]);
            assert_eq!(
                text_of(&degrade(&explicit, charset)),
                "Explicitseparatechild"
            );
            assert_eq!(text_of(&degrade(&child_only, charset)), "(item)child");
        }
    }

    #[test]
    fn audio_cue_retains_only_its_authored_caption_in_both_charsets() {
        let cue = el(
            "audio-cue",
            &[
                ("caption", "  Station\nbell \u{0007} rings  "),
                ("src", "media-location"),
                ("autoplay", "true"),
            ],
            Some("other text"),
            vec![],
        );
        for charset in [Charset::Ascii, Charset::Unicode] {
            let lowered = degrade_cow(&cue, charset);
            assert_eq!(
                lowered.as_ref(),
                &text_element("text", "[Station bell rings]".to_owned())
            );
            assert!(!contains_v2(lowered.as_ref()));
        }
    }

    #[test]
    fn audio_cue_without_an_authored_caption_uses_a_neutral_label() {
        for attrs in [&[][..], &[("caption", "\n \u{0007}")][..]] {
            let cue = el("audio-cue", attrs, None, vec![]);
            assert_eq!(text_of(&degrade(&cue, Charset::Unicode)), "[Sound cue]");
        }
    }

    #[test]
    fn speech_utterance_keeps_authored_words_without_synthesis_metadata() {
        let speech = el(
            "speech-utterance",
            &[
                ("speaker", " Station\tguide "),
                ("voice", "synthesis-id"),
                ("src", "media-location"),
            ],
            Some("Boarding\nstarts \u{0007} now."),
            vec![],
        );
        for charset in [Charset::Ascii, Charset::Unicode] {
            let lowered = degrade_cow(&speech, charset);
            assert_eq!(
                lowered.as_ref(),
                &text_element("text", "Station guide: Boarding starts now.".to_owned())
            );
            assert!(!contains_v2(lowered.as_ref()));
        }
    }

    #[test]
    fn speech_utterance_handles_missing_label_or_missing_words() {
        let unlabeled = el("speech-utterance", &[], Some("All aboard."), vec![]);
        assert_eq!(
            text_of(&degrade(&unlabeled, Charset::Unicode)),
            "All aboard."
        );
        let missing = el(
            "speech-utterance",
            &[("speaker", "Guide")],
            Some("\n "),
            vec![],
        );
        assert_eq!(text_of(&degrade(&missing, Charset::Unicode)), "[Speech]");
    }

    #[test]
    fn speech_fallback_keeps_nested_authored_words_without_duplicating_direct_text() {
        let children = vec![
            SemanticDocNode::Text("Next\n".into()),
            el("strong", &[], Some("stop"), vec![]),
            SemanticDocNode::Text(": Central.".into()),
        ];
        let nested = el(
            "speech-utterance",
            &[("speaker", "Guide")],
            None,
            children.clone(),
        );
        let explicit = el(
            "speech-utterance",
            &[],
            Some("Use the level entrance."),
            children,
        );
        let empty = el(
            "speech-utterance",
            &[("speaker", "Guide")],
            None,
            vec![SemanticDocNode::Text("\u{2067}\n\u{2069}".into())],
        );
        for charset in [Charset::Unicode, Charset::Ascii] {
            assert_eq!(
                text_of(&degrade(&nested, charset)),
                "Guide: Next stop: Central."
            );
            assert_eq!(
                text_of(&degrade(&explicit, charset)),
                "Use the level entrance."
            );
            assert_eq!(text_of(&degrade(&empty, charset)), "[Speech]");
        }
    }

    #[test]
    fn native_media_text_keeps_rtl_words_without_directional_formatting_controls() {
        let cue = el(
            "audio-cue",
            &[("caption", "\u{2067}جرس\u{2069} المحطة")],
            None,
            vec![],
        );
        let speech = el(
            "speech-utterance",
            &[("speaker", "\u{2067}المرشد\u{2069}")],
            Some("\u{2067}أهلاً\u{2069} بكم"),
            vec![],
        );
        assert_eq!(text_of(&degrade(&cue, Charset::Unicode)), "[جرس المحطة]");
        assert_eq!(
            text_of(&degrade(&speech, Charset::Unicode)),
            "المرشد: أهلاً بكم"
        );
    }

    #[test]
    fn v1_documents_are_borrowed_untouched() {
        let doc = el(
            "page",
            &[("title", "x")],
            None,
            vec![el("text", &[], Some("hi"), vec![])],
        );
        assert!(matches!(
            degrade_cow(&doc, Charset::Ascii),
            Cow::Borrowed(_)
        ));
        let mixed = el(
            "page",
            &[],
            None,
            vec![el("badge", &[], Some("new"), vec![])],
        );
        let out = degrade_cow(&mixed, Charset::Ascii);
        assert!(matches!(out, Cow::Owned(_)));
        assert!(!contains_v2(&out));
    }

    #[test]
    fn audio_fallbacks_use_readable_alternates_when_primary_labels_are_blank() {
        let music = BTreeMap::from([
            ("title".to_owned(), " \n ".to_owned()),
            ("caption".to_owned(), "Harbor theme".to_owned()),
        ]);
        assert_eq!(music_score_summary(&music), "[Harbor theme]");
        let mut sound = BTreeMap::from([
            ("caption".to_owned(), " \t ".to_owned()),
            ("label".to_owned(), "Rain outside".to_owned()),
        ]);
        assert_eq!(ambient_loop_summary(&sound), "[Rain outside (loop)]");
        assert_eq!(spatial_source_summary(&sound), "[Spatial: Rain outside]");

        sound.insert("caption".to_owned(), "Rain on the roof".to_owned());
        assert_eq!(ambient_loop_summary(&sound), "[Rain on the roof (loop)]");
        sound.remove("label");
        sound.insert("caption".to_owned(), String::new());
        assert_eq!(spatial_source_summary(&sound), "[Spatial: Sound source]");
    }

    #[test]
    fn music_ambient_and_spatial_primitives_degrade_and_sanitize() {
        let doc = el(
            "page",
            &[],
            None,
            vec![
                el(
                    "music-score",
                    &[
                        ("title", "Harbor\u{202e}\nTheme"),
                        ("format", "XM"),
                        ("tempo", "132"),
                    ],
                    None,
                    vec![],
                ),
                el(
                    "music-score",
                    &[("format", "exe"), ("tempo", "9999")],
                    None,
                    vec![],
                ),
                el(
                    "ambient-loop",
                    &[("caption", "Surf"), ("gain", "0.25")],
                    None,
                    vec![],
                ),
                el("ambient-loop", &[("gain", "-1")], None, vec![]),
                el(
                    "spatial-source",
                    &[("label", "Beacon"), ("x", "4"), ("z", "-6")],
                    None,
                    vec![],
                ),
                el("spatial-source", &[("x", "NaN")], None, vec![]),
            ],
        );
        assert!(contains_v2(&doc));
        let degraded = degrade(&doc, Charset::Ascii);
        assert!(!contains_v2(&degraded));
        let text = text_of(&degraded);
        assert!(text.contains("[Harbor Theme (xm; 132 BPM)]"), "{text}");
        assert!(text.contains("[Music]"), "{text}");
        assert!(text.contains("[Surf (loop; 25%)]"), "{text}");
        assert!(text.contains("[Ambient (loop)]"), "{text}");
        assert!(text.contains("[Spatial: Beacon at 4, 0, -6]"), "{text}");
        assert!(text.contains("[Spatial: Sound source]"), "{text}");
    }
}
