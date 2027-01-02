//! Default `id` Layout View 5-region HTML renderer, QOTD API, Global All-`id`
//! Interactive Stream + WebSocket, and Discover/Sidebar recommendations.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use id_core::layout::{SessionDescriptor, SessionStatus};
use serde::Deserialize;
use serde_json::{Value, json};

use super::graph::{D5Dataset, D5FrameRequest, compute_d5_frame};
use super::{
    DefaultHomeState, RecommendationEdge, StreamEntry, blake3_bytes, blake3_hex,
    escape_json_for_script, persistence_error_response, truncate_ellipsis,
};
use crate::default_home_routes::viewers_media::{find_disk_web_wasm, is_valid_wasm_app_slug};
use crate::{AppState, templates::html_escape};

// =============================================================================
// Default `id` Layout View (5-Region Responsive HTML + Zero-JS Mode)
// =============================================================================

/// Query parameters accepted by `GET /` and `GET /default-home`.
#[derive(Debug, Default, Deserialize)]
pub struct DefaultHomeQuery {
    /// Active SM/MD page (`explore_graph|explore|stream|discover|apps|qotd`).
    pub view: Option<String>,
    /// Set to `zero-js` for strict zero-script semantic HTML5 output.
    pub mode: Option<String>,
    /// Optional document identifier for the `#17070` offline draft editor panel.
    #[serde(rename = "docId", alias = "doc_id")]
    pub doc_id: Option<String>,
    /// Set to `full` for the expanded graph (`?graph=full&focus=<id>&radius=<1..4>`);
    /// any other value keeps the quick-navigation graph panel.
    pub graph: Option<String>,
    /// Focus node id for the expanded graph; unknown/private ids fall back to
    /// the first public node without revealing whether the id exists.
    pub focus: Option<String>,
    /// Expanded-graph radius, parsed leniently and clamped to `1..=4`
    /// (kept as text so a malformed value cannot fail the whole page query).
    pub radius: Option<String>,
}

/// Normalize a requested `view` query parameter to one of [`VALID_DEFAULT_VIEWS`].
pub fn normalize_default_view(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or("explore_graph") {
        "stream" => "stream",
        "discover" => "discover",
        "apps" => "apps",
        "qotd" => "qotd",
        _ => "explore_graph",
    }
}

fn sanitize_doc_id(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or("untitled")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(128)
        .collect();
    if cleaned.is_empty() {
        "untitled".to_owned()
    } else {
        cleaned
    }
}

/// Default radius for the expanded graph: one ring wider than the
/// quick-navigation panel (radius 2), so Expand always shows more than the
/// direct neighbourhood even before the reader picks a radius.
const GRAPH_FULL_DEFAULT_RADIUS: usize = 3;
const GRAPH_QUICK_RADIUS: usize = 2;

/// Parsed `graph`/`focus`/`radius` query state for the graph panel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct GraphViewParams {
    full: bool,
    focus: Option<String>,
    radius: usize,
}

fn parse_graph_view_params(
    graph: Option<&str>,
    focus: Option<&str>,
    radius: Option<&str>,
) -> GraphViewParams {
    let full = graph.map(str::trim) == Some("full");
    if !full {
        return GraphViewParams {
            full: false,
            focus: None,
            radius: GRAPH_QUICK_RADIUS,
        };
    }
    let radius = radius
        .and_then(|raw| raw.trim().parse::<i64>().ok())
        .map_or(GRAPH_FULL_DEFAULT_RADIUS, |raw| {
            usize::try_from(raw.clamp(1, 4)).unwrap_or(GRAPH_FULL_DEFAULT_RADIUS)
        });
    let focus = focus
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
        .map(|raw| raw.chars().take(256).collect());
    GraphViewParams {
        full: true,
        focus,
        radius,
    }
}

/// Plain-anchor href for the expanded graph; zero-JS readers stay zero-JS.
fn graph_full_href(focus: Option<&str>, radius: usize, zero_js_only: bool) -> String {
    let mut href = String::from("/?graph=full");
    if let Some(focus) = focus.filter(|raw| !raw.is_empty()) {
        href.push_str("&focus=");
        href.push_str(&urlencoding::encode(focus));
    }
    let _ = write!(href, "&radius={}", radius.clamp(1, 4));
    if zero_js_only {
        href.push_str("&mode=zero-js");
    }
    href
}

fn graph_quick_href(zero_js_only: bool) -> &'static str {
    if zero_js_only { "/?mode=zero-js" } else { "/" }
}

fn graph_frame_for_focus(
    public_d5: &D5Dataset,
    focus_id: String,
    params: &GraphViewParams,
) -> Value {
    compute_d5_frame(
        &D5FrameRequest {
            viewer: Some("anon".to_owned()),
            focus: Some(focus_id),
            radius: Some(i64::try_from(params.radius).unwrap_or(2)),
            budget: Some(if params.full { 200 } else { 50 }),
            verbs: None,
            authors: None,
            since: None,
            until: None,
            within: None,
            dataset: None,
        },
        public_d5,
    )
}

/// Compute the panel frame from the public dataset only. A requested focus
/// that is unknown or not public falls back to the first public node, so the
/// response never reveals whether a private id exists.
fn compute_graph_frame(public_d5: &D5Dataset, params: &GraphViewParams) -> Option<Value> {
    if let Some(focus_id) = &params.focus {
        let frame = graph_frame_for_focus(public_d5, focus_id.clone(), params);
        if frame.get("ok").and_then(Value::as_bool) == Some(true) {
            return Some(frame);
        }
    }
    public_d5
        .first_readable_focus("anon")
        .map(|focus_id| graph_frame_for_focus(public_d5, focus_id, params))
}

fn graph_node_str<'a>(node: &'a Value, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("")
}

fn graph_node_u64(node: &Value, key: &str) -> u64 {
    node.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn graph_node_badges(node: &Value) -> Vec<&str> {
    node.get("badges")
        .and_then(Value::as_array)
        .map(|badges| badges.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn graph_label_of<'a>(nodes: &'a [Value], id: &'a str) -> &'a str {
    nodes
        .iter()
        .find(|node| graph_node_str(node, "id") == id)
        .map_or(id, |node| graph_node_str(node, "label"))
}

fn graph_frame_nodes(frame: Option<&Value>) -> &[Value] {
    frame
        .and_then(|f| f.get("nodes"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn graph_polar_xy(
    ring: u64,
    angle: u64,
    center: (f64, f64),
    step: f64,
    bounds: (f64, f64),
) -> (f64, f64) {
    let rad = (f64::from(u32::try_from(angle).unwrap_or(0)) / 65536.0) * std::f64::consts::TAU;
    let dist = f64::from(u32::try_from(ring).unwrap_or(0)) * step;
    let cx = dist
        .mul_add(rad.cos(), center.0)
        .clamp(10.0, bounds.0 - 10.0);
    let cy = dist
        .mul_add(rad.sin(), center.1)
        .clamp(10.0, bounds.1 - 10.0);
    (cx, cy)
}

/// Quick-navigation panel: the original compact polar SVG + node list, with
/// node positions clipped inside the viewBox and an Expand anchor into the
/// full graph. Kept as the default so the home page stays a quick nav.
fn render_graph_quick_panel(frame: Option<&Value>, zero_js_only: bool) -> String {
    let nodes = graph_frame_nodes(frame);
    let mut quick_nodes_html = String::new();
    let mut quick_svg_parts = String::new();
    for node in nodes {
        let id = graph_node_str(node, "id");
        let label = graph_node_str(node, "label");
        let kind = graph_node_str(node, "kind");
        let ring = graph_node_u64(node, "ring");
        let angle = graph_node_u64(node, "angle");
        let _ = writeln!(
            quick_nodes_html,
            "<li data-node-id=\"{}\" data-ring=\"{}\" data-angle=\"{}\">{} [{}]</li>",
            html_escape(id),
            ring,
            angle,
            html_escape(label),
            html_escape(kind),
        );
        let (cx, cy) = graph_polar_xy(ring, angle, (140.0, 90.0), 52.0, (280.0, 180.0));
        let fill = if ring == 0 { "#2563eb" } else { "#475569" };
        let _ = write!(
            quick_svg_parts,
            "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"6\" fill=\"{fill}\"><title>{}</title></circle>",
            html_escape(label),
        );
    }
    if quick_nodes_html.is_empty() {
        quick_nodes_html.push_str("<li class=\"empty-state\">No graph nodes yet.</li>\n");
    }
    let focus = frame.and_then(|f| f.get("focus")).and_then(Value::as_str);
    let expand_href = graph_full_href(focus, GRAPH_FULL_DEFAULT_RADIUS, zero_js_only);
    format!(
        "<section id=\"graph-panel\" data-graph-mode=\"quick\">\n\
         <h2>D5 Polar Graph</h2>\n\
         <nav class=\"graph-panel-nav\" aria-label=\"Graph view\">\
         <a class=\"graph-expand-link\" href=\"{}\">Expand graph</a></nav>\n\
         <svg class=\"polar-svg\" viewBox=\"0 0 280 180\" role=\"img\" aria-label=\"D5 Polar Radial Graph\">\n\
         <circle cx=\"140\" cy=\"90\" r=\"52\" fill=\"none\" stroke=\"#cbd5e1\" stroke-dasharray=\"3 3\"/>\n\
         <circle cx=\"140\" cy=\"90\" r=\"84\" fill=\"none\" stroke=\"#e2e8f0\" stroke-dasharray=\"3 3\"/>\n\
         {quick_svg_parts}</svg>\n\
         <ul id=\"graph-nodes-list\">{quick_nodes_html}</ul>\n\
         </section>",
        html_escape(&expand_href),
    )
}

fn graph_edge_stroke(verb: &str) -> &'static str {
    match verb {
        "reply" => "#2563eb",
        "quote" => "#7c3aed",
        "embed" => "#059669",
        "mention" => "#d97706",
        "attach" => "#db2777",
        "nest" => "#475569",
        _ => "#94a3b8",
    }
}

/// Expanded graph (`?graph=full`): wider SVG with labelled, clickable nodes
/// and drawn edges, a focus detail rail, and a semantic node list. Pure
/// anchors and server-rendered SVG, so it works unchanged with zero JS.
fn render_graph_full_panel(
    frame: Option<&Value>,
    params: &GraphViewParams,
    zero_js_only: bool,
) -> String {
    let nodes = graph_frame_nodes(frame);
    let edges: &[Value] = frame
        .and_then(|f| f.get("edges"))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let focus_id = frame
        .and_then(|f| f.get("focus"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let radius = params.radius;

    let mut nav_html = format!(
        "<a class=\"graph-back-link\" href=\"{}\">Back to quick graph</a> \
         <span class=\"graph-radius-label\">Radius:</span>",
        graph_quick_href(zero_js_only),
    );
    for candidate in 1..=4_usize {
        let href = graph_full_href(
            (!focus_id.is_empty()).then_some(focus_id),
            candidate,
            zero_js_only,
        );
        let current = if candidate == radius {
            " aria-current=\"true\""
        } else {
            ""
        };
        let _ = write!(
            nav_html,
            " <a class=\"graph-radius-link\" data-radius=\"{candidate}\" href=\"{}\"{current}>{candidate}</a>",
            html_escape(&href),
        );
    }

    if nodes.is_empty() {
        return format!(
            "<section id=\"graph-panel\" data-graph-mode=\"full\" data-radius=\"{radius}\">\n\
             <h2>Full Graph</h2>\n\
             <nav class=\"graph-panel-nav\" aria-label=\"Graph view\">{nav_html}</nav>\n\
             <p class=\"empty-state\">No graph nodes yet.</p>\n\
             <aside class=\"graph-detail-rail\" aria-label=\"Graph focus details\">\
             <h3>Focus details</h3><p>No focus node.</p></aside>\n\
             </section>"
        );
    }

    // Expanded geometry: one ring step fills the frame at the chosen radius;
    // positions and labels are clipped/anchored inside the viewBox.
    let step = 208.0 / f64::from(u32::try_from(radius).unwrap_or(3).max(1));
    let mut positions: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    for node in nodes {
        positions.insert(
            graph_node_str(node, "id"),
            graph_polar_xy(
                graph_node_u64(node, "ring"),
                graph_node_u64(node, "angle"),
                (360.0, 260.0),
                step,
                (720.0, 520.0),
            ),
        );
    }
    let mut svg = String::new();
    for ring in 1..=radius {
        let guide = step * f64::from(u32::try_from(ring).unwrap_or(1));
        let _ = write!(
            svg,
            "<circle cx=\"360\" cy=\"260\" r=\"{guide:.1}\" fill=\"none\" stroke=\"#e2e8f0\" stroke-dasharray=\"3 3\"/>"
        );
    }
    for edge in edges {
        let source = graph_node_str(edge, "source");
        let target = graph_node_str(edge, "target");
        let (Some(&(x1, y1)), Some(&(x2, y2))) = (positions.get(source), positions.get(target))
        else {
            continue;
        };
        let verb = graph_node_str(edge, "verb");
        let dim = edge.get("dim").and_then(Value::as_bool).unwrap_or(false);
        let dash = if dim || verb == "mention" {
            " stroke-dasharray=\"4 3\""
        } else {
            ""
        };
        let opacity = if dim { "0.35" } else { "0.8" };
        let _ = write!(
            svg,
            "<line class=\"graph-edge\" data-edge-id=\"{}\" data-verb=\"{}\" \
             x1=\"{x1:.1}\" y1=\"{y1:.1}\" x2=\"{x2:.1}\" y2=\"{y2:.1}\" \
             stroke=\"{}\" stroke-opacity=\"{opacity}\"{dash}>\
             <title>{} -{}-&gt; {}</title></line>",
            html_escape(graph_node_str(edge, "id")),
            html_escape(verb),
            graph_edge_stroke(verb),
            html_escape(graph_label_of(nodes, source)),
            html_escape(verb),
            html_escape(graph_label_of(nodes, target)),
        );
    }
    for node in nodes {
        let id = graph_node_str(node, "id");
        let label = graph_node_str(node, "label");
        let kind = graph_node_str(node, "kind");
        let author = graph_node_str(node, "author");
        let ring = graph_node_u64(node, "ring");
        let more = graph_node_u64(node, "more");
        let dim = node.get("dim").and_then(Value::as_bool).unwrap_or(false);
        let (cx, cy) = positions.get(id).copied().unwrap_or((360.0, 260.0));
        let (node_r, fill) = match ring {
            0 => (10.0, "#2563eb"),
            1 => (7.0, "#334155"),
            _ => (6.0, "#64748b"),
        };
        let opacity = if dim { "0.65" } else { "1" };
        let mut short_label = truncate_ellipsis(label, 30);
        if more > 0 {
            let _ = write!(short_label, " (+{more} more)");
        }
        let (text_x, anchor) = if cx < 120.0 {
            ((cx - 12.0).max(4.0), "start")
        } else if cx > 600.0 {
            ((cx + 12.0).min(716.0), "end")
        } else {
            (cx.clamp(40.0, 680.0), "middle")
        };
        let text_y = if cy > 44.0 {
            cy - node_r - 4.0
        } else {
            cy + node_r + 13.0
        }
        .clamp(12.0, 512.0);
        let href = graph_full_href(Some(id), radius, zero_js_only);
        let _ = write!(
            svg,
            "<a class=\"graph-node-link\" data-node-id=\"{}\" href=\"{}\">\
             <circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{node_r:.0}\" fill=\"{fill}\" fill-opacity=\"{opacity}\">\
             <title>{} [{}] by {}</title></circle>\
             <text class=\"graph-node-label\" x=\"{text_x:.1}\" y=\"{text_y:.1}\" text-anchor=\"{anchor}\">{}</text></a>",
            html_escape(id),
            html_escape(&href),
            html_escape(label),
            html_escape(kind),
            html_escape(author),
            html_escape(&short_label),
        );
    }

    let mut list_html = String::new();
    for node in nodes {
        let id = graph_node_str(node, "id");
        let badges = graph_node_badges(node);
        let more = graph_node_u64(node, "more");
        let mut suffix = String::new();
        for badge in &badges {
            let _ = write!(suffix, " ({})", html_escape(badge));
        }
        if more > 0 {
            let _ = write!(suffix, " (+{more} more)");
        }
        let href = graph_full_href(Some(id), radius, zero_js_only);
        let _ = writeln!(
            list_html,
            "<li data-node-id=\"{}\" data-ring=\"{}\" data-angle=\"{}\">\
             <a href=\"{}\">{}</a> [{}] by {}{}</li>",
            html_escape(id),
            graph_node_u64(node, "ring"),
            graph_node_u64(node, "angle"),
            html_escape(&href),
            html_escape(graph_node_str(node, "label")),
            html_escape(graph_node_str(node, "kind")),
            html_escape(graph_node_str(node, "author")),
            suffix,
        );
    }

    let focus_node = nodes
        .iter()
        .find(|node| graph_node_str(node, "id") == focus_id)
        .or_else(|| nodes.first());
    let cuts = frame.and_then(|f| f.get("cuts"));
    let budget_cut = cuts
        .and_then(|c| c.get("budget"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let radius_cut = cuts
        .and_then(|c| c.get("radius"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let tree_floor = frame
        .and_then(|f| f.get("treeFloor"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let detail_html = focus_node.map_or_else(
        || "<h3>Focus details</h3><p>No focus node.</p>".to_owned(),
        |node| {
            let badges = graph_node_badges(node);
            let badges_text = if badges.is_empty() {
                "none".to_owned()
            } else {
                badges.join(", ")
            };
            let shows = graph_node_str(node, "shows");
            let shows_row = if shows.is_empty() || shows == graph_node_str(node, "id") {
                String::new()
            } else {
                format!("<dt>Shows</dt><dd>{}</dd>", html_escape(shows))
            };
            let created = graph_node_str(node, "created_claim");
            let created_row = if created.is_empty() {
                String::new()
            } else {
                format!("<dt>Created claim</dt><dd>{}</dd>", html_escape(created))
            };
            format!(
                "<h3>Focus details</h3>\
                 <p class=\"graph-focus-label\"><strong>{}</strong></p>\
                 <dl>\
                 <dt>Focus</dt><dd>{}</dd>{shows_row}\
                 <dt>Kind</dt><dd>{}</dd>\
                 <dt>Author</dt><dd>{}</dd>{created_row}\
                 <dt>Badges</dt><dd>{}</dd>\
                 <dt>More</dt><dd>+{} more</dd>\
                 <dt>Radius</dt><dd>{radius}</dd>\
                 <dt>Nodes</dt><dd>{}</dd>\
                 <dt>Edges</dt><dd>{}</dd>\
                 <dt>Cuts</dt><dd>Budget cut: {}; Radius cut: {}</dd>\
                 </dl>\
                 <h4>Tree</h4>\
                 <pre class=\"graph-tree-floor\">{}</pre>",
                html_escape(graph_node_str(node, "label")),
                html_escape(graph_node_str(node, "id")),
                html_escape(graph_node_str(node, "kind")),
                html_escape(graph_node_str(node, "author")),
                html_escape(&badges_text),
                graph_node_u64(node, "more"),
                nodes.len(),
                edges.len(),
                if budget_cut { "yes" } else { "no" },
                if radius_cut { "yes" } else { "no" },
                html_escape(tree_floor),
            )
        },
    );

    format!(
        "<section id=\"graph-panel\" data-graph-mode=\"full\" data-focus=\"{}\" data-radius=\"{radius}\">\n\
         <h2>Full Graph</h2>\n\
         <nav class=\"graph-panel-nav\" aria-label=\"Graph view\">{nav_html}</nav>\n\
         <div class=\"graph-full-layout\">\n\
         <div class=\"graph-full-main\">\
         <svg class=\"graph-full-svg\" viewBox=\"0 0 720 520\" role=\"img\" \
         aria-label=\"Expanded D5 Polar Radial Graph\">{svg}</svg>\n\
         <ul id=\"graph-nodes-list\">{list_html}</ul></div>\n\
         <aside class=\"graph-detail-rail\" aria-label=\"Graph focus details\">{detail_html}</aside>\n\
         </div>\n</section>",
        html_escape(focus_id),
    )
}

fn render_graph_panel(
    frame: Option<&Value>,
    params: &GraphViewParams,
    zero_js_only: bool,
) -> String {
    if params.full {
        render_graph_full_panel(frame, params, zero_js_only)
    } else {
        render_graph_quick_panel(frame, zero_js_only)
    }
}

/// Render the full 5-region Default `id` Layout View HTML document.
///
/// Includes semantic landmarks for all 5 coordinated regions (`#region-qotd`,
/// `#region-stream`, `#region-center`, `#region-discover`, `#region-apps`),
/// responsive XL/LG/MD/SM media queries with zero horizontal overflow,
/// strict HTML-escaping of all stream entries, and an opt-in `zero_js_only`
/// mode that omits every `<script>` and `<roc-wasm-app>` element.
pub fn render_default_home_html(
    state: &DefaultHomeState,
    active_view: &str,
    zero_js_only: bool,
) -> String {
    render_default_home_html_with_doc(state, active_view, zero_js_only, None)
}

/// Render the 5-region Default `id` Layout View HTML document pinned to `doc_id`
/// for the embedded `#17070` offline-draft editor panel.
pub fn render_default_home_html_with_doc(
    state: &DefaultHomeState,
    active_view: &str,
    zero_js_only: bool,
    doc_id: Option<&str>,
) -> String {
    render_default_home_html_with_graph(state, active_view, zero_js_only, doc_id, None, None, None)
}

/// Render the Default `id` Layout View with graph query state applied:
/// `graph=full&focus=<id>&radius=<1..4>` swaps the quick-navigation graph
/// panel for the expanded graph; anything else keeps the quick panel.
#[allow(clippy::too_many_arguments)]
pub fn render_default_home_html_with_graph(
    state: &DefaultHomeState,
    active_view: &str,
    zero_js_only: bool,
    doc_id: Option<&str>,
    graph: Option<&str>,
    focus: Option<&str>,
    radius: Option<&str>,
) -> String {
    let graph_params = parse_graph_view_params(graph, focus, radius);
    let graph_mode = if graph_params.full { "full" } else { "quick" };
    let normalized_view = if graph_params.full {
        "explore_graph"
    } else {
        normalize_default_view(Some(active_view))
    };
    let safe_doc_id = sanitize_doc_id(doc_id);
    let qotd = select_daily_qotd(state, "2026-11-30", false, false);
    let stream_entries = state.snapshot_stream();
    let public_d5 = state.snapshot_d5_graph().public_only();
    let d5_frame = compute_graph_frame(&public_d5, &graph_params);
    let graph_panel_html = render_graph_panel(d5_frame.as_ref(), &graph_params, zero_js_only);

    let mut stream_html = String::new();
    for entry in &stream_entries {
        let reply_badge = entry.reply_to.as_deref().map_or_else(String::new, |r| {
            format!(
                " <span class=\"reply-ref\">in reply to {}</span>",
                html_escape(r)
            )
        });
        let extra = if entry.kind == "app_result" {
            let rk = entry.result_kind.as_deref().unwrap_or("score");
            let oc = entry.outcome.as_deref().unwrap_or("ok");
            format!(
                " <span class=\"result-meta\">[{}: {}]</span>",
                html_escape(rk),
                html_escape(oc)
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            stream_html,
            "<article class=\"stream-entry\" data-entry-id=\"{}\" data-kind=\"{}\">\
             <strong>{}</strong> <span class=\"kind-badge\">{}</span>{}{}<p>{}</p></article>",
            html_escape(&entry.id),
            html_escape(&entry.kind),
            html_escape(&entry.author),
            html_escape(&entry.kind),
            reply_badge,
            extra,
            html_escape(&entry.body),
        );
    }

    let qotd_banner = qotd
        .get("banner")
        .and_then(Value::as_str)
        .unwrap_or("Simplicity is prerequisite for reliability.");

    // The default-view artifact is optional on disk. Do not start a fetch
    // for a missing fallback when serving a standalone ID binary.
    let has_default_wasm = !zero_js_only && find_disk_web_wasm("default-view").is_some();
    let embed_pane_html = if zero_js_only {
        "<div id=\"child-pane-static\" data-containment=\"embed\">Embedded child pane (pure semantic fallback)</div>"
    } else if !has_default_wasm {
        r#"<roc-wasm-app id="child-embed-pane" app="default-view" session-id="sess-embed-default-view" caps="layout.self" mode="embed" data-containment="embed">Default view module is not installed.<noscript>Pure semantic fallback for embedded child pane.</noscript></roc-wasm-app>"#
    } else {
        "<roc-wasm-app id=\"child-embed-pane\" app=\"default-view\" session-id=\"sess-embed-default-view\" caps=\"layout.self\" src=\"/static/default-view-web.wasm\" mode=\"embed\" data-containment=\"embed\"><noscript>Pure semantic fallback for embedded child pane.</noscript></roc-wasm-app>"
    };

    let active_sessions: Vec<SessionDescriptor> = state
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|s| s.status != SessionStatus::Destroyed)
        .cloned()
        .collect();
    let bg_count = active_sessions.len();
    let next_session_num = state.next_session_num.load(Ordering::Relaxed);

    let mut open_tabs_html = String::new();
    for session in &active_sessions {
        let slot_id = session.slot_id.as_deref().unwrap_or("");
        let _ = writeln!(
            open_tabs_html,
            "        <li class=\"app-tab\" data-session-id=\"{}\" data-slot-id=\"{}\">{} ({} #{})</li>",
            html_escape(&session.session_id),
            html_escape(slot_id),
            html_escape(&session.app_id),
            html_escape(&session.session_id),
            session.tick_count,
        );
    }

    let script_block = if zero_js_only {
        String::new()
    } else {
        const SCRIPT_PREFIX: &str = "<script type=\"module\">\nimport { defaultSessionPool, WasmSessionPool } from '/static/roc-web-wasm/embed.mjs';\n\nconst initialSessionsPayload = ";
        const SCRIPT_MID: &str = ";\nconst activeDocId = ";
        const SCRIPT_SUFFIX: &str = r";

const trackedSessions = new Map();
const pendingOps = new Set();
const BG_GAME_SID = 'bg-game-asteroids';
let bgTickTimer = null;
let pageUnloading = false;
window.addEventListener('beforeunload', () => { pageUnloading = true; });
window.addEventListener('pagehide', () => { pageUnloading = true; });

function trackOp(promise) {
  pendingOps.add(promise);
  promise.finally(() => pendingOps.delete(promise));
  return promise;
}

function getPoolDescriptor(sid) {
  return defaultSessionPool.listSessions().find((d) => d.sessionId === sid) ?? null;
}

function renderTabs() {
  const list = document.getElementById('open-tabs-list');
  const bgBtn = document.getElementById('bg-count');
  const poolById = new Map(defaultSessionPool.listSessions().map((d) => [d.sessionId, d]));
  if (list) {
    list.innerHTML = '';
    for (const meta of trackedSessions.values()) {
      const desc = poolById.get(meta.session_id);
      const count = (desc?.tickCount ?? meta.tick_count ?? 0) + meta.inputSteps;
      const li = document.createElement('li');
      li.className = 'app-tab';
      li.setAttribute('data-session-id', meta.session_id);
      li.setAttribute('data-slot-id', meta.slot_id);
      li.textContent = `${meta.app_id} (${meta.session_id} #${count})`;
      if (meta.status === 'faulted') li.textContent += ' — stopped after an error';
      else if (meta.wasm_src === null) li.textContent += ' — unavailable';
      list.appendChild(li);
    }
  }
  if (bgBtn) {
    bgBtn.textContent = `Background (${trackedSessions.size})`;
    bgBtn.setAttribute('data-bg-count', String(trackedSessions.size));
  }
}

function updateBgBadge() {
  const bgTicksEl = document.getElementById('bg-ticks');
  const desc = getPoolDescriptor(BG_GAME_SID);
  if (bgTicksEl) {
    bgTicksEl.textContent = String(desc?.tickCount ?? trackedSessions.get(BG_GAME_SID)?.tick_count ?? 0);
  }
}

async function mountRealSession({
  session_id,
  slot_id = '',
  app_id = 'default-view',
  wasm_src = '/static/default-view-web.wasm',
  status = 'foreground',
  caps = ['layout.self', 'time.tick'],
}) {
  let meta = trackedSessions.get(session_id);
  if (!meta) {
    meta = {
      session_id,
      slot_id,
      app_id,
      wasm_src,
      mounts: 0,
      inputSteps: 0,
    };
    trackedSessions.set(session_id, meta);
  }
  const mounted = await defaultSessionPool.mount({
    sessionId: session_id,
    appId: app_id,
    slotId: slot_id,
    pageId: 'workspace',
    mode: 'embed',
    src: wasm_src,
    allowedCaps: caps,
  });
  meta.status = status;
  meta.wasm_src = wasm_src;
  if (!mounted.reused) {
    meta.mounts += 1;
  } else if (meta.mounts === 0) {
    meta.mounts = 1;
  }
  if (status === 'background') {
    defaultSessionPool.background(session_id);
  }
  renderTabs();
  return meta;
}

function waitForChildEmbedReady() {
  const childEl = document.getElementById('child-embed-pane');
  if (!childEl || !childEl.hasAttribute('src') || childEl.sessionState === 'ready') {
    return Promise.resolve(true);
  }
  return new Promise((resolve) => {
    childEl.addEventListener('roc-wasm-ready', () => resolve(true), { once: true });
    childEl.addEventListener('roc-wasm-error', () => resolve(false), { once: true });
  });
}

const readyPromise = (async () => {
  try {
    await waitForChildEmbedReady();
    const seeds = Array.isArray(initialSessionsPayload.sessions) ? initialSessionsPayload.sessions : [];
    for (const s of seeds) {
      if (pageUnloading) { return false; }
      if (s.status === 'faulted' || s.wasm_src === null) {
        // Retain the tab without claiming an unavailable app is running.
        trackedSessions.set(s.session_id, { ...s, mounts: 0, inputSteps: 0 });
        continue;
      }
      await mountRealSession({
        session_id: s.session_id,
        slot_id: s.slot_id || '',
        app_id: s.app_id || 'default-view',
        wasm_src: s.wasm_src || '/static/default-view-web.wasm',
        status: s.status || 'foreground',
        caps: ['layout.self', 'time.tick'],
      });
    }
    if (!pageUnloading) {
      renderTabs();
      updateBgBadge();
    }
    return true;
  } catch (err) {
    if (pageUnloading) { return false; }
    throw err;
  }
})();

const launchBgBtn = document.getElementById('launch-bg-game-btn');
if (launchBgBtn) {
  launchBgBtn.addEventListener('click', () => {
    trackOp((async () => {
      await readyPromise;
      await fetch('/api/sessions', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          session_id: BG_GAME_SID,
          app_id: 'asteroids',
          slot_id: 'slot-bg-game',
          page_id: 'background',
          mode: 'embed',
          status: 'background',
        }),
      }).catch(() => {});
      await mountRealSession({
        session_id: BG_GAME_SID,
        slot_id: 'slot-bg-game',
        app_id: 'asteroids',
        wasm_src: '/apps/asteroids-web.wasm',
        status: 'background',
        caps: ['layout.self', 'time.tick'],
      });
      defaultSessionPool.tickBackground(Date.now(), {
        onlyBackground: true,
        respectInterval: false,
      });
      updateBgBadge();
      const badge = document.getElementById('bg-session-badge');
      if (badge) {
        badge.setAttribute('data-bg-active', 'true');
        badge.setAttribute('data-bg-session', BG_GAME_SID);
      }
      if (bgTickTimer === null) {
        bgTickTimer = window.setInterval(() => {
          defaultSessionPool.tickBackground(Date.now(), {
            onlyBackground: true,
            respectInterval: true,
          });
          updateBgBadge();
        }, 100);
      }
    })());
  });
}

const draftKey = 'id_draft_' + activeDocId;
window.__idDraftState = { offline: false, persisted: false, synced: false, content: 'Initial note content' };
const editorTa = document.getElementById('editor-textarea');
const offlineBtn = document.getElementById('simulate-offline-btn');
const reopenBtn = document.getElementById('reopen-online-btn');
const saveBtn = document.getElementById('save-btn');
const draftStatusEl = document.getElementById('draft-status');
if (offlineBtn) {
  offlineBtn.addEventListener('click', () => {
    window.__idDraftState.offline = true;
    if (saveBtn) { saveBtn.disabled = true; }
    if (draftStatusEl) { draftStatusEl.textContent = 'offline'; }
  });
}
if (editorTa) {
  editorTa.addEventListener('input', () => {
    window.__idDraftState.content = editorTa.value;
    if (window.__idDraftState.offline) {
      window.__idDraftState.persisted = true;
      try { localStorage.setItem(draftKey, editorTa.value); } catch (_e) {}
      if (draftStatusEl) { draftStatusEl.textContent = 'offline-draft-saved'; }
    } else if (saveBtn) {
      saveBtn.disabled = false;
      saveBtn.removeAttribute('disabled');
    }
  });
}
if (reopenBtn) {
  reopenBtn.addEventListener('click', () => {
    window.__idDraftState.offline = false;
    let saved = null;
    try { saved = localStorage.getItem(draftKey); } catch (_e) {}
    if (saved !== null) {
      if (editorTa) { editorTa.value = saved; }
      window.__idDraftState.content = saved;
      window.__idDraftState.persisted = true;
    }
    if (saveBtn) {
      saveBtn.disabled = false;
      saveBtn.removeAttribute('disabled');
    }
    if (draftStatusEl) { draftStatusEl.textContent = 'reopened'; }
  });
}
if (saveBtn) {
  saveBtn.addEventListener('click', () => {
    const val = editorTa ? editorTa.value : '';
    fetch('/api/drafts/sync', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ docId: activeDocId, content: val }),
    }).then((resp) => {
      if (resp.ok) {
        window.__idDraftState.synced = true;
        try { localStorage.removeItem(draftKey); } catch (_e) {}
        if (draftStatusEl) { draftStatusEl.textContent = 'synced'; }
      }
    }).catch(() => {});
  });
}

const streamForm = document.getElementById('stream-compose-form');
if (streamForm) {
  streamForm.addEventListener('submit', (ev) => {
    const quickInput = document.getElementById('stream-input');
    const formBody = document.getElementById('stream-body');
    const quickVal = quickInput ? quickInput.value.trim() : '';
    const bodyVal = formBody ? formBody.value.trim() : '';
    if (quickVal && !bodyVal) {
      ev.preventDefault();
      fetch('/api/stream/post', {
        method: 'POST',
        headers: { 'content-type': 'application/json', 'accept': 'application/json' },
        body: JSON.stringify({ kind: 'chat', author: 'user-ui', body: quickVal }),
      }).then(() => {
        const ul = document.getElementById('stream-list');
        if (ul) {
          const li = document.createElement('li');
          li.textContent = quickVal;
          ul.appendChild(li);
        }
        if (quickInput) { quickInput.value = ''; }
      }).catch(() => {});
    } else {
      pageUnloading = true;
    }
  });
}

function setMobilePage(pageName) {
  document.body.setAttribute('data-active-page', pageName);
  const btns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
  for (let i = 0; i < btns.length; i++) {
    const active = btns[i].getAttribute('data-target-page') === pageName;
    btns[i].setAttribute('aria-current', active ? 'page' : 'false');
  }
}

const launchBtn = document.getElementById('btn-launch-app');
if (launchBtn) {
  launchBtn.addEventListener('click', () => {
    trackOp((async () => {
      await readyPromise;
      const resp = await fetch('/api/sessions', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({
          app_id: 'asteroids',
          mode: 'embed',
          status: 'background',
        }),
      });
      const data = resp.ok ? await resp.json() : null;
      const desc = data?.session;
      const sid = desc?.session_id || `sess-live-${initialSessionsPayload.nextId++}`;
      const slotId = desc?.slot_id || `slot-${trackedSessions.size + 1}`;
      const appId = desc?.app_id || 'asteroids';
      await mountRealSession({
        session_id: sid,
        slot_id: slotId,
        app_id: appId,
        wasm_src: '/apps/asteroids-web.wasm',
        status: 'background',
        caps: ['layout.self', 'time.tick'],
      });
    })());
  });
}

const navBtns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
for (let i = 0; i < navBtns.length; i++) {
  navBtns[i].addEventListener('click', (ev) => {
    setMobilePage(ev.currentTarget.getAttribute('data-target-page'));
  });
}

const drawerBtn = document.getElementById('btn-toggle-drawer');
if (drawerBtn) {
  drawerBtn.addEventListener('click', () => {
    const open = document.body.getAttribute('data-drawer-open') === 'true';
    document.body.setAttribute('data-drawer-open', open ? 'false' : 'true');
  });
}

window.__idWasmHost = Object.freeze({
  ready: readyPromise,
  whenIdle: async () => {
    await readyPromise;
    while (pendingOps.size > 0) {
      await Promise.all([...pendingOps]);
    }
  },
  isRealSessionPool: () => WasmSessionPool.isSessionPool(defaultSessionPool),
  tickSessions: () => {
    defaultSessionPool.tickBackground(Date.now(), {
      onlyBackground: false,
      respectInterval: false,
    });
    const poolById = new Map(defaultSessionPool.listSessions().map((d) => [d.sessionId, d]));
    for (const [sid, meta] of trackedSessions.entries()) {
      if (defaultSessionPool.has(sid)) {
        const desc = poolById.get(sid);
        if ((desc?.tickCount ?? 0) === 0) {
          defaultSessionPool.sendInput(sid, 1, 'j');
          meta.inputSteps += 1;
        }
      }
    }
    renderTabs();
    return window.__idWasmHost.listTrackedSessions();
  },
  listTrackedSessions: () => {
    const poolById = new Map(defaultSessionPool.listSessions().map((d) => [d.sessionId, d]));
    return Array.from(trackedSessions.values()).map((m) => {
      const d = poolById.get(m.session_id);
      return {
        session_id: m.session_id,
        slot_id: m.slot_id,
        app_id: m.app_id,
        inPool: defaultSessionPool.has(m.session_id),
        status: d?.status ?? (m.status === 'faulted' ? 'faulted' : 'missing'),
        tickCount: d?.tickCount ?? m.tick_count ?? 0,
        counter: (d?.tickCount ?? m.tick_count ?? 0) + m.inputSteps,
        restartCount: Math.max(0, m.mounts - 1),
        snapshot: defaultSessionPool.has(m.session_id) ? defaultSessionPool.getSnapshot(m.session_id) : null,
      };
    });
  },
  getBgGameSession: () => {
    const d = getPoolDescriptor(BG_GAME_SID);
    const m = trackedSessions.get(BG_GAME_SID);
    if (!d) return null;
    return {
      sessionId: d.sessionId,
      appId: d.appId,
      status: d.status,
      ticks: d.tickCount,
      restartCount: m ? Math.max(0, m.mounts - 1) : 0,
      snapshot: defaultSessionPool.getSnapshot(BG_GAME_SID),
    };
  },
});
</script>";
        let pool_sessions: Vec<Value> = active_sessions
            .iter()
            .map(|s| {
                let wasm_src = if s.status == SessionStatus::Faulted {
                    None
                } else if is_valid_wasm_app_slug(&s.app_id)
                    && find_disk_web_wasm(&s.app_id).is_some()
                {
                    Some(format!("/apps/{}-web.wasm", s.app_id))
                } else {
                    has_default_wasm.then(|| "/static/default-view-web.wasm".to_owned())
                };
                json!({
                    "session_id": s.session_id,
                    "slot_id": s.slot_id.as_deref().unwrap_or(""),
                    "app_id": s.app_id,
                    "wasm_src": wasm_src,
                    "status": s.status,
                    "tick_count": s.tick_count
                })
            })
            .collect();
        let pool_json = serde_json::to_string(&json!({
            "nextId": next_session_num,
            "sessions": pool_sessions
        }))
        .unwrap_or_else(|_err| r#"{"nextId":2,"sessions":[]}"#.to_owned());
        let safe_pool_json = escape_json_for_script(&pool_json);
        let doc_json =
            serde_json::to_string(&safe_doc_id).unwrap_or_else(|_err| "\"untitled\"".to_owned());
        let safe_doc_json = escape_json_for_script(&doc_json);
        let mut script = String::with_capacity(
            SCRIPT_PREFIX.len()
                + safe_pool_json.len()
                + SCRIPT_MID.len()
                + safe_doc_json.len()
                + SCRIPT_SUFFIX.len(),
        );
        script.push_str(SCRIPT_PREFIX);
        script.push_str(&safe_pool_json);
        script.push_str(SCRIPT_MID);
        script.push_str(&safe_doc_json);
        script.push_str(SCRIPT_SUFFIX);
        script
    };

    let mut stream_list_html = String::new();
    for entry in &stream_entries {
        let _ = writeln!(
            stream_list_html,
            "          <li>{}: {}</li>",
            html_escape(&entry.author),
            html_escape(&entry.body),
        );
    }

    let now_ms = now_epoch_ms();
    let ssr_recent = collect_recent_items(state);
    let mut recent_list_html = String::new();
    if ssr_recent.is_empty() {
        recent_list_html.push_str(
            "          <li class=\"empty-state\">No recent sessions or documents.</li>\n",
        );
    } else {
        for item in &ssr_recent {
            let title = item.get("title").and_then(Value::as_str).unwrap_or("");
            let id = item.get("id").and_then(Value::as_str).unwrap_or("");
            let _ = writeln!(
                recent_list_html,
                "          <li data-recent-id=\"{}\">{} ({})</li>",
                html_escape(id),
                html_escape(title),
                html_escape(id),
            );
        }
    }

    let all_edges = state.snapshot_recommendation_edges();
    let ssr_public_recs = select_capped_recommendations(&all_edges, None, None, false, now_ms);
    let mut recs_list_html = String::new();
    if ssr_public_recs.is_empty() {
        recs_list_html
            .push_str("          <li class=\"empty-state\">No recommendations yet.</li>\n");
    } else {
        for edge in &ssr_public_recs {
            let _ = writeln!(
                recs_list_html,
                "          <li data-reco-id=\"{}\">{} &mdash; <small>{}</small></li>",
                html_escape(&edge.object_id),
                html_escape(&edge.title),
                html_escape(&edge.reason),
            );
        }
    }

    let ssr_activity = collect_activity_items(state);
    let mut activity_list_html = String::new();
    if ssr_activity.is_empty() {
        activity_list_html
            .push_str("          <li class=\"empty-state\">No recent activity.</li>\n");
    } else {
        for act in &ssr_activity {
            let summary = act.get("summary").and_then(Value::as_str).unwrap_or("");
            let _ = writeln!(
                activity_list_html,
                "          <li>{}</li>",
                html_escape(summary)
            );
        }
    }

    let full_graph_css = if graph_params.full {
        "\n    .graph-full-layout { display: grid; grid-template-columns: minmax(0, 1fr) minmax(210px, 300px); gap: 12px; align-items: start; }\
         \n    .graph-full-main { min-width: 0; }\
         \n    .graph-full-svg { width: 100%; max-width: 720px; height: auto; border: 1px solid #e2e8f0; background: #f8fafc; }\
         \n    .graph-node-label { font-size: 11px; fill: #111827; pointer-events: none; }\
         \n    .graph-edge { stroke-width: 1.5; }\
         \n    .graph-detail-rail { border: 1px solid #cbd5e1; background: #f8fafc; padding: 10px; min-width: 0; }\
         \n    .graph-detail-rail dl { display: grid; grid-template-columns: auto 1fr; gap: 4px 8px; }\
         \n    .graph-detail-rail dt { font-weight: 600; }\
         \n    .graph-detail-rail dd { margin: 0; overflow-wrap: anywhere; }\
         \n    .graph-tree-floor { white-space: pre-wrap; overflow-wrap: anywhere; background: #fff; border: 1px solid #e2e8f0; padding: 8px; max-height: 320px; overflow: auto; }\
         \n    @media (max-width: 1023px) {\
         \n      .graph-full-layout { grid-template-columns: 1fr; }\
         \n    }\
         \n    @media (min-width: 1280px) {\
         \n      body[data-graph-mode=\"full\"] .workspace-grid { grid-template-columns: minmax(180px, 1fr) minmax(560px, 3.2fr) minmax(180px, 1fr); }\
         \n    }"
    } else {
        ""
    };

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>ID Default View</title>
  <style>
    * {{ box-sizing: border-box; }}
    html, body {{ margin: 0; padding: 0; width: 100%; font-family: system-ui, sans-serif; color: #111; background: #fff; }}
    .shell {{ display: flex; flex-direction: column; min-height: 100vh; width: 100%; }}
    .region-pane {{ min-width: 0; max-width: 100%; overflow-wrap: anywhere; }}
    #region-qotd {{ padding: 8px 12px; border-bottom: 1px solid #cbd5e1; background: #f8fafc; }}
    #mobile-page-nav {{ display: none; flex-wrap: wrap; gap: 4px; padding: 6px 8px; border-bottom: 1px solid #cbd5e1; background: #eef2ff; }}
    #mobile-page-nav button, #mobile-page-nav a {{ font-size: 12px; padding: 4px 6px; border: 1px solid #94a3b8; background: #fff; color: #111; text-decoration: none; cursor: pointer; }}
    #lg-drawer-bar {{ display: none; padding: 4px 12px; border-bottom: 1px solid #e2e8f0; }}
    .workspace-grid {{ display: grid; grid-template-columns: minmax(200px, 1fr) minmax(460px, 2.4fr) minmax(200px, 1fr); gap: 12px; padding: 12px; flex: 1; width: 100%; }}
    #region-stream, #region-center, #region-discover {{ border: 1px solid #cbd5e1; padding: 10px; background: #fff; }}
    #region-apps {{ border-top: 1px solid #cbd5e1; padding: 8px 12px; background: #f8fafc; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }}
    #apps-launcher {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    #open-tabs-list {{ display: flex; flex-wrap: wrap; gap: 6px; list-style: none; margin: 0; padding: 0; }}
    .app-tab {{ padding: 4px 8px; border: 1px solid #64748b; background: #fff; font-size: 13px; }}
    roc-wasm-app {{ display: block; max-width: 100%; max-height: 180px; overflow: auto; }}
    #wasm-session-dock {{ display: flex; flex-wrap: wrap; gap: 6px; max-width: 100%; overflow: hidden; }}
    .stream-form {{ display: flex; flex-direction: column; gap: 6px; margin-top: 8px; }}
    .stream-form input, .stream-form select, .stream-form button, #editor-container textarea {{ max-width: 100%; width: 100%; }}
    .stream-entry {{ border-bottom: 1px solid #e2e8f0; padding: 6px 0; }}
    .polar-svg {{ width: 100%; max-width: 280px; height: auto; border: 1px solid #e2e8f0; background: #f8fafc; }}
    .graph-panel-nav {{ display: flex; flex-wrap: wrap; gap: 8px; align-items: center; margin: 6px 0; }}{full_graph_css}
    @media (min-width: 1024px) and (max-width: 1279px) {{
      #lg-drawer-bar {{ display: block; }}
      .workspace-grid {{ grid-template-columns: minmax(220px, 1fr) minmax(420px, 2fr); }}
      #region-discover {{ display: none; }}
      body[data-drawer-open="true"] #region-discover {{ display: block; grid-column: 1 / -1; }}
    }}
    @media (min-width: 640px) and (max-width: 1023px) {{
      #mobile-page-nav {{ display: flex; }}
      .workspace-grid {{ grid-template-columns: 1fr; }}
      body[data-active-page="explore_graph"] #region-stream,
      body[data-active-page="explore_graph"] #region-discover {{ display: none; }}
      body[data-active-page="stream"] #region-center,
      body[data-active-page="stream"] #region-discover {{ display: none; }}
      body[data-active-page="discover"] #region-center,
      body[data-active-page="discover"] #region-stream {{ display: none; }}
    }}
    @media (max-width: 639px) {{
      #mobile-page-nav {{ display: flex; }}
      .workspace-grid {{ display: block; padding: 8px; }}
      #region-qotd, #region-stream, #region-center, #region-discover, #region-apps {{ display: none; width: 100%; }}
      body[data-active-page="explore_graph"] #region-center {{ display: block; }}
      body[data-active-page="stream"] #region-stream {{ display: block; }}
      body[data-active-page="discover"] #region-discover {{ display: block; }}
      body[data-active-page="apps"] #region-apps {{ display: flex; }}
      body[data-active-page="qotd"] #region-qotd {{ display: block; }}
    }}
  </style>
</head>
<body data-active-page="{view}" data-graph-mode="{graph_mode}" data-drawer-open="false">
  <div class="shell">
    <header id="region-qotd" class="region-pane" data-region="qotd" data-page="qotd">
      <strong>QOTD:</strong> <span id="qotd-banner-text">{qotd}</span>
    </header>

    <noscript>
      <nav id="zero-js-nav" aria-label="Zero-JS Workspace Navigation" style="display:flex;flex-wrap:wrap;gap:6px;padding:6px 12px;border-bottom:1px solid #cbd5e1;background:#fefce8;">
        <span>Zero-JS Mode:</span>
        <a href="/?view=explore_graph">Explore+Graph</a>
        <a href="/?view=stream">Stream</a>
        <a href="/?view=discover">Discover</a>
        <a href="/?view=apps">Apps/BG</a>
        <a href="/?view=qotd">QOTD</a>
      </nav>
    </noscript>

    <nav id="mobile-page-nav" data-mobile-nav="true" aria-label="Workspace Pages">
      <button type="button" data-target-page="explore_graph" data-page-btn="explore">Explore+Graph</button>
      <button type="button" data-target-page="stream" data-page-btn="stream">Stream</button>
      <button type="button" data-target-page="discover" data-page-btn="discover">Discover</button>
      <button type="button" data-target-page="apps" data-page-btn="apps">Apps/BG</button>
      <button type="button" data-target-page="qotd" data-page-btn="qotd">QOTD</button>
    </nav>

    <div id="lg-drawer-bar">
      <button type="button" id="btn-toggle-drawer">Toggle Discover Drawer</button>
    </div>

    <div class="workspace-grid">
      <aside id="region-stream" class="region-pane" data-region="stream" data-page="stream" aria-label="Global Stream">
        <h2>Global Stream</h2>
        <p class="stream-subtitle">Global chat &amp; live activity stream</p>
        <div id="stream-entries">{stream_html}</div>
        <ul id="stream-list">
{stream_list_html}        </ul>
        <form id="stream-compose-form" class="stream-form" method="POST" action="/api/stream/post">
          <label for="stream-kind">Kind</label>
          <select id="stream-kind" name="kind">
            <option value="chat">chat</option>
            <option value="forums">forums</option>
            <option value="microblog">microblog</option>
            <option value="app_result">app_result</option>
          </select>
          <label for="stream-author">Author</label>
          <input id="stream-author" name="author" type="text" value="alice">
          <label for="stream-reply-to">Reply To</label>
          <input id="stream-reply-to" name="replyTo" type="text" value="">
          <label for="stream-body">Message</label>
          <input id="stream-body" name="body" type="text" placeholder="Write to global stream">
          <label for="stream-input">Quick Stream Post</label>
          <input id="stream-input" name="quickInput" type="text" placeholder="Quick live post">
          <button id="stream-submit" type="submit">Post Entry</button>
        </form>
      </aside>

      <main id="region-center" class="region-pane" data-region="center-explorer-graph" data-page="explore_graph" aria-label="Explorer and Graph">
        <h1>Explorer &amp; Graph</h1>
        {graph_panel_html}
        <section id="editor-container" data-doc-id="{doc_id}" data-hash="draft-hash-v1">
          <h2>Offline Draft Editor</h2>
          <label for="editor-textarea">Draft note</label>
          <textarea id="editor-textarea" rows="4">Initial note content</textarea>
          <div>
            <button type="button" id="simulate-offline-btn">Simulate Offline</button>
            <button type="button" id="reopen-online-btn">Reopen Online</button>
            <button type="button" id="save-btn" disabled>Save Draft</button>
            <span id="draft-status" role="status">clean</span>
          </div>
        </section>
        <section id="explorer-panel">
          <h2>World explorer</h2>
          <ul>
            <li><a href="/files">Browse local files</a></li>
            <li><a href="/native/default-view">Native semantic view</a></li>
            <li><a href="/embed/default-view">Embedded WASM view</a></li>
          </ul>
        </section>
      </main>

      <aside id="region-discover" class="region-pane" data-region="right-sidebar" data-page="discover" aria-label="Recent, Recommendations and Activity">
        <h2>Recent documents</h2>
        <ul id="recent-list">
{recent_list_html}        </ul>
        <h2>Recommendations</h2>
        <ul id="recs-list">
{recs_list_html}        </ul>
        <h2>Live Activity</h2>
        <ul id="activity-list">
{activity_list_html}        </ul>
        <h3>Recent tags</h3>
        <ul id="recent-tags-list"><li>docs</li><li>m6</li></ul>
        <h3>Popular tags</h3>
        <ul id="popular-tags-list"><li>layout</li><li>graph</li></ul>
      </aside>
    </div>

    <footer id="region-apps" class="region-pane" data-region="tabs-bar" data-page="apps" aria-label="Open Apps and Background Sessions">
      <nav id="apps-launcher" aria-label="Apps">
        <a href="/apps/graph">Core graph</a>
        <a href="/apps/docs-viewer">Docs</a>
        <a href="/apps/image-viewer">Images</a>
        <a href="/apps/decks">Decks</a>
        <a href="/vault/editor">Notes</a>
        <a href="/forums/board/general">Forum</a>
        <a href="/hosting-console" id="link-hosting-console">LAN &amp; Persistence</a>
      </nav>
      <ul id="open-tabs-list">
{open_tabs_html}      </ul>
      <button type="button" id="btn-launch-app">+ Launch App</button>
      <span id="bg-count" data-bg-count="{bg_count}">Background ({bg_count})</span>
      <button type="button" id="launch-bg-game-btn">Launch BG Game</button>
      <span id="bg-session-badge" data-bg-session="bg-game-asteroids">BG Ticks: <span id="bg-ticks">0</span></span>
      <div id="wasm-session-dock" aria-label="Mounted WASM Sessions"></div>
      {embed_pane_html}
    </footer>
  </div>
  {script_block}
</body>
</html>"##,
        view = html_escape(normalized_view),
        qotd = html_escape(qotd_banner),
        doc_id = html_escape(&safe_doc_id),
    )
}

/// HTTP handler for `GET /` (non-partial) and `GET /default-home`.
pub async fn default_home_page_handler(
    State(state): State<AppState>,
    Query(query): Query<DefaultHomeQuery>,
) -> impl IntoResponse {
    let view = normalize_default_view(query.view.as_deref());
    let zero_js_only = query.mode.as_deref() == Some("zero-js") || query.view.is_some();
    Html(render_default_home_html_with_graph(
        &state.default_home,
        view,
        zero_js_only,
        query.doc_id.as_deref(),
        query.graph.as_deref(),
        query.focus.as_deref(),
        query.radius.as_deref(),
    ))
}

// =============================================================================
// QOTD API (`GET /api/qotd`, `POST /api/qotd`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct QotdQuery {
    date: Option<String>,
    corpus: Option<String>,
    oversize: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QotdSubmitRequest {
    author: Option<String>,
    text: String,
}

fn select_daily_qotd(
    state: &DefaultHomeState,
    date_str: &str,
    empty_corpus: bool,
    oversize: bool,
) -> Value {
    if empty_corpus {
        return json!({
            "id": "q-fallback",
            "author": "ID Curated",
            "text": "Local-first tools keep working even when the corpus is empty.",
            "quote": "Local-first tools keep working even when the corpus is empty.",
            "fallback": true,
            "date": date_str,
            "banner": "Local-first tools keep working even when the corpus is empty."
        });
    }
    let quotes = state
        .qotd_quotes
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    if quotes.is_empty() {
        return select_daily_qotd(state, date_str, true, oversize);
    }
    let digest = blake3_bytes(format!("qotd:{date_str}").as_bytes());
    let idx = usize::from(digest[0]) % quotes.len();
    let q = &quotes[idx];
    let raw_text = if oversize {
        let mut s = String::new();
        for i in 0..10 {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(&q.text);
        }
        s
    } else {
        q.text.clone()
    };
    let banner = truncate_ellipsis(&raw_text, 120);
    json!({
        "id": q.id,
        "author": q.author,
        "text": raw_text,
        "quote": raw_text,
        "date": date_str,
        "fallback": false,
        "banner": banner
    })
}

async fn api_qotd_get(
    State(state): State<AppState>,
    Query(query): Query<QotdQuery>,
) -> impl IntoResponse {
    let date = query.date.as_deref().unwrap_or("2026-11-30");
    let empty_corpus = query.corpus.as_deref() == Some("empty");
    let oversize = query.oversize.as_deref() == Some("1");
    let mut payload = select_daily_qotd(&state.default_home, date, empty_corpus, oversize);
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_owned(), Value::Bool(true));
    }
    (StatusCode::OK, Json(payload))
}

async fn api_qotd_post(
    State(state): State<AppState>,
    Json(req): Json<QotdSubmitRequest>,
) -> impl IntoResponse {
    let text = req.text.trim();
    if text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "empty_quote" })),
        );
    }
    let author = req
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Anonymous")
        .to_owned();
    match state
        .default_home
        .submit_qotd(author, text.to_owned())
        .await
    {
        Ok(quote) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "quote": quote })),
        ),
        Err(err) => persistence_error_response(&err),
    }
}

// =============================================================================
// Global All-`id` Interactive Stream + WebSocket (`/api/stream*`, `/ws/stream`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct StreamListQuery {
    kind: Option<String>,
}

fn stream_entry_digest(entry: &StreamEntry) -> String {
    let encoded = serde_json::to_vec(entry).unwrap_or_default();
    blake3_hex(&encoded)
}

fn stream_entry_item_json(entry: &StreamEntry, replies: Vec<Value>) -> Value {
    let digest = stream_entry_digest(entry);
    let mut val = serde_json::to_value(entry).unwrap_or_else(|_err| json!({}));
    if let Some(obj) = val.as_object_mut() {
        obj.insert("content_digest".to_owned(), Value::String(digest));
        obj.insert("replies".to_owned(), Value::Array(replies));
    }
    val
}

async fn api_stream_get(
    State(state): State<AppState>,
    Query(query): Query<StreamListQuery>,
) -> impl IntoResponse {
    let kind_filter = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let entries: Vec<StreamEntry> = state
        .default_home
        .snapshot_stream()
        .into_iter()
        .filter(|e| kind_filter.is_none_or(|k| e.kind == k))
        .collect();
    let lc = &state.default_home.routes_state().layout_caps;
    let items: Vec<Value> = entries
        .iter()
        .map(|e| stream_entry_item_json(e, lc.replies_for_stream_item(&e.id)))
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "kind": kind_filter.unwrap_or("all"),
            "entries": entries,
            "items": items
        })),
    )
}

#[derive(Debug, Deserialize)]
struct StreamPostPayload {
    id: Option<String>,
    kind: Option<String>,
    author: Option<String>,
    body: Option<String>,
    #[serde(rename = "replyTo", alias = "reply_to")]
    reply_to: Option<String>,
    parent_id: Option<String>,
    target: Option<String>,
    source_app: Option<String>,
    context: Option<Value>,
    app_id: Option<String>,
    result_kind: Option<String>,
    outcome: Option<String>,
    app_result: Option<Value>,
}

fn validate_custom_stream_id(raw: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(raw_id) = raw else {
        return Ok(None);
    };
    let trimmed = raw_id.trim();
    let is_reserved_prefix = trimmed
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("st-"));
    if trimmed.is_empty()
        || trimmed.len() > 128
        || is_reserved_prefix
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("invalid_stream_id");
    }
    Ok(Some(trimmed.to_owned()))
}

async fn api_stream_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let is_json = content_type.contains("application/json");

    let parsed: StreamPostPayload = if is_json {
        match serde_json::from_slice(&raw) {
            Ok(v) => v,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "invalid_json" })),
                )
                    .into_response();
            }
        }
    } else {
        parse_form_stream_payload(&raw)
    };

    let custom_id = match validate_custom_stream_id(parsed.id.as_deref()) {
        Ok(id) => id,
        Err(code) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": code })),
            )
                .into_response();
        }
    };

    let is_app_result = parsed.kind.as_deref() == Some("app_result") || parsed.app_result.is_some();
    let kind = if is_app_result {
        "app_result".to_owned()
    } else {
        match parsed.kind.as_deref() {
            Some(
                "chat"
                | "forums"
                | "microblog"
                | "vault"
                | "photo-feed"
                | "issue-board"
                | "phpbb"
                | "tweet"
                | "app_result",
            ) => parsed.kind.unwrap_or_else(|| "chat".to_owned()),
            _ => "chat".to_owned(),
        }
    };
    let author = parsed
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("anonymous")
        .to_owned();
    let reply_to = parsed
        .reply_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let enriched_app_result = parsed.app_result.and_then(|val| {
        let mut obj = val.as_object()?.clone();
        let has_audit = obj
            .get("audit_hash")
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        let (has_valid_witness, has_forged_witness) = match obj.get("witnesses") {
            None | Some(Value::Null) => (false, false),
            Some(Value::Array(ws)) if ws.is_empty() => (false, false),
            Some(Value::Array(ws)) => {
                let payload_val = json!({
                    "app_id": obj.get("app_id").cloned().unwrap_or(Value::Null),
                    "result_kind": obj.get("result_kind").cloned().unwrap_or(Value::Null),
                    "outcome": obj.get("outcome").cloned().unwrap_or(Value::Null),
                    "score": obj.get("score").cloned().unwrap_or(Value::Null),
                });
                let all_valid = ws.iter().all(|w| {
                    let pub_raw = w.get("pubkey").and_then(Value::as_str).unwrap_or("");
                    let sig_raw = w.get("signature").and_then(Value::as_str).unwrap_or("");
                    crate::default_home_routes::apps_common::verify_ed25519_canonical(
                        &payload_val,
                        sig_raw,
                        pub_raw,
                    )
                });
                (all_valid, !all_valid)
            }
            Some(_) => (false, true),
        };
        let explicit_false = obj.get("attested").and_then(Value::as_bool) == Some(false);
        let attested = !explicit_false && !has_forged_witness && (has_audit || has_valid_witness);
        let badge = if attested { "signed" } else { "unattested" };
        obj.insert("attested".to_owned(), Value::Bool(attested));
        obj.insert("badge".to_owned(), Value::String(badge.to_owned()));
        Some(Value::Object(obj))
    });

    let body = parsed.body.unwrap_or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("summary").and_then(Value::as_str))
            .unwrap_or("")
            .to_owned()
    });
    let app_id = parsed.app_id.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("app_id").and_then(Value::as_str))
            .map(str::to_owned)
    });
    let result_kind = parsed.result_kind.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("result_kind").and_then(Value::as_str))
            .map(str::to_owned)
    });
    let outcome = parsed.outcome.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("outcome").and_then(Value::as_str))
            .map(str::to_owned)
    });

    let entry = match state
        .default_home
        .append_stream_entry_persisted(move |suggested| StreamEntry {
            id: custom_id.unwrap_or(suggested),
            kind,
            author,
            body,
            reply_to,
            app_id,
            result_kind,
            outcome,
            app_result: enriched_app_result,
        })
        .await
    {
        Ok(entry) => entry,
        Err(err) => return persistence_error_response(&err).into_response(),
    };

    if is_json || accept.contains("application/json") {
        let item = stream_entry_item_json(&entry, Vec::new());
        let status = if is_app_result {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        };
        (
            status,
            Json(json!({ "ok": true, "entry": entry, "item": item })),
        )
            .into_response()
    } else {
        Redirect::to("/?view=stream").into_response()
    }
}

async fn api_stream_reply(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> Response {
    // D3 cross-app reply backlink targeting an existing stream item (T3-04 / J2)
    if let Some(target_id) = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let entries = state.default_home.snapshot_stream();
        let Some(target_entry) = entries.iter().find(|e| e.id == target_id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "target_not_found" })),
            )
                .into_response();
        };
        let target_digest = stream_entry_digest(target_entry);
        let reply = json!({
            "verb": "reply",
            "target": target_id,
            "source_app": req.source_app.unwrap_or_else(|| "chat".to_owned()),
            "author": req.author.unwrap_or_else(|| "anonymous".to_owned()),
            "body": req.body.unwrap_or_default(),
            "context": req.context,
        });
        state
            .default_home
            .routes_state()
            .layout_caps
            .push_stream_reply(target_id, reply.clone());
        if let Err(resp) = state
            .default_home
            .persist_route_namespace(crate::default_home_routes::NS_LAYOUT_CAPS)
            .await
        {
            return resp;
        }
        return (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "reply": reply,
                "target_digest": target_digest
            })),
        )
            .into_response();
    }

    let Some(parent) = req
        .reply_to
        .as_deref()
        .or(req.parent_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "missing_reply_target" })),
        )
            .into_response();
    };
    let kind = req.kind.unwrap_or_else(|| "chat".to_owned());
    let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
    let body = req.body.unwrap_or_default();
    let app_id = req.app_id;
    let result_kind = req.result_kind;
    let outcome = req.outcome;
    match state
        .default_home
        .append_stream_entry_persisted(move |id| StreamEntry {
            id,
            kind,
            author,
            body,
            reply_to: Some(parent),
            app_id,
            result_kind,
            outcome,
            app_result: None,
        })
        .await
    {
        Ok(entry) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "entry": entry })),
        )
            .into_response(),
        Err(err) => persistence_error_response(&err).into_response(),
    }
}

async fn api_stream_post_v2(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> Response {
    let custom_id = match validate_custom_stream_id(req.id.as_deref()) {
        Ok(id) => id,
        Err(code) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": code })),
            )
                .into_response();
        }
    };
    let kind = req.kind.as_deref().unwrap_or("chat");

    // Cross-app reply to an existing StreamItem (`social.suite.mjs:437-441`)
    if kind == "reply" {
        let Some(parent_id) = req
            .parent_id
            .as_deref()
            .or(req.reply_to.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "missing_parent_id" })),
            )
                .into_response();
        };
        let parent_exists = state
            .default_home
            .snapshot_stream()
            .iter()
            .any(|e| e.id == parent_id);
        if !parent_exists {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "parent_not_found" })),
            )
                .into_response();
        }
        let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
        let body = req.body.unwrap_or_default();
        let parent_for_entry = parent_id.clone();
        let author_for_resp = author.clone();
        let body_for_resp = body.clone();
        return match state
            .default_home
            .append_stream_entry_persisted(move |id| StreamEntry {
                id,
                kind: "reply".to_owned(),
                author,
                body,
                reply_to: Some(parent_for_entry),
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            })
            .await
        {
            Ok(entry) => (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "reply": {
                        "id": entry.id,
                        "author": author_for_resp,
                        "body": body_for_resp,
                        "verb": "reply",
                    },
                    "parent_id": parent_id,
                })),
            )
                .into_response(),
            Err(err) => persistence_error_response(&err).into_response(),
        };
    }

    if kind == "app_result" {
        let Some(ar) = req.app_result.as_ref().and_then(Value::as_object) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "missing_app_result" })),
            )
                .into_response();
        };
        let rk = ar.get("result_kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(rk, "match" | "score" | "completion" | "artifact") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "unknown_result_kind" })),
            )
                .into_response();
        }
        let witnesses = ar
            .get("witnesses")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let attested = !witnesses.is_empty();
        if attested {
            let payload_val = json!({
                "app_id": ar.get("app_id").cloned().unwrap_or(Value::Null),
                "result_kind": rk,
                "outcome": ar.get("outcome").cloned().unwrap_or(Value::Null),
                "score": ar.get("score").cloned().unwrap_or(Value::Null),
            });
            for w in &witnesses {
                let pub_raw = w.get("pubkey").and_then(Value::as_str).unwrap_or("");
                let sig_raw = w.get("signature").and_then(Value::as_str).unwrap_or("");
                if !crate::default_home_routes::apps_common::verify_ed25519_canonical(
                    &payload_val,
                    sig_raw,
                    pub_raw,
                ) {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "ok": false, "error": "invalid_witness_signature" })),
                    )
                        .into_response();
                }
            }
        }
        let mut enriched = ar.clone();
        enriched.insert("attested".to_owned(), Value::Bool(attested));
        enriched.insert(
            "badge".to_owned(),
            Value::String(if attested {
                "verified".to_owned()
            } else {
                "unattested".to_owned()
            }),
        );
        let summary = ar
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("app result")
            .to_owned();
        let author = req.author.unwrap_or_else(|| "host".to_owned());
        let reply_to = req.reply_to;
        let app_id = ar.get("app_id").and_then(Value::as_str).map(str::to_owned);
        let result_kind = Some(rk.to_owned());
        let outcome = ar.get("outcome").and_then(Value::as_str).map(str::to_owned);
        let app_result = Some(Value::Object(enriched));
        return match state
            .default_home
            .append_stream_entry_persisted(move |suggested| StreamEntry {
                id: custom_id.unwrap_or(suggested),
                kind: "app_result".to_owned(),
                author,
                body: summary,
                reply_to,
                app_id,
                result_kind,
                outcome,
                app_result,
            })
            .await
        {
            Ok(item) => (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response(),
            Err(err) => persistence_error_response(&err).into_response(),
        };
    }

    let kind_owned = kind.to_owned();
    let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
    let body = req.body.unwrap_or_default();
    let reply_to = req.reply_to;
    let app_id = req.app_id;
    let result_kind = req.result_kind;
    let outcome = req.outcome;
    match state
        .default_home
        .append_stream_entry_persisted(move |suggested| StreamEntry {
            id: custom_id.unwrap_or(suggested),
            kind: kind_owned,
            author,
            body,
            reply_to,
            app_id,
            result_kind,
            outcome,
            app_result: None,
        })
        .await
    {
        Ok(item) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "item": item })),
        )
            .into_response(),
        Err(err) => persistence_error_response(&err).into_response(),
    }
}

async fn ws_stream_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    // #21546: the first text frame authenticates an IdentityStore token;
    // later text frames are posts, the same body `/api/stream` takes.
    ws.max_message_size(crate::routes::MAX_JSON_WS_MESSAGE_BYTES)
        .max_frame_size(crate::routes::MAX_JSON_WS_MESSAGE_BYTES)
        .on_upgrade(move |socket| {
            handle_stream_ws(
                socket,
                Arc::clone(&state.default_home),
                state.identity.clone(),
            )
        })
}

/// What `/ws/stream` sends for one read of the entry broadcast, or `None`
/// when the broadcast is gone and the socket should end (#21546).
///
/// A client that fell more than the broadcast's capacity behind used to
/// miss entries without a word. It now gets a `lagged` frame with the
/// count it missed, then a fresh `snapshot` that replaces what it holds,
/// the same frame a new socket opens with.
fn stream_broadcast_frames(
    read: Result<StreamEntry, tokio::sync::broadcast::error::RecvError>,
    home: &DefaultHomeState,
) -> Option<Vec<String>> {
    use tokio::sync::broadcast::error::RecvError;
    let frames = match read {
        Ok(entry) => vec![json!({ "type": "entry", "entry": entry })],
        Err(RecvError::Lagged(skipped)) => {
            tracing::warn!(
                skipped,
                "default home WS stream lagged; resending the snapshot"
            );
            vec![
                json!({ "type": "lagged", "skipped": skipped }),
                json!({ "type": "snapshot", "entries": home.snapshot_stream() }),
            ]
        }
        Err(RecvError::Closed) => return None,
    };
    Some(
        frames
            .iter()
            .filter_map(|frame| serde_json::to_string(frame).ok())
            .collect(),
    )
}

/// First client frame on `/ws/stream`: identity tokens are verified by the
/// same store used by collaborative WebSockets before any writes are read.
#[derive(Debug, Deserialize)]
struct StreamWsAuthFrame {
    #[serde(rename = "type")]
    kind: String,
    token: Option<String>,
}

async fn handle_stream_ws(
    mut socket: WebSocket,
    home: Arc<DefaultHomeState>,
    identity_store: crate::IdentityStore,
) {
    let snapshot = home.snapshot_stream();
    if let Ok(payload) = serde_json::to_string(&json!({ "type": "snapshot", "entries": snapshot }))
        && socket.send(Message::Text(payload.into())).await.is_err()
    {
        return;
    }
    let mut rx = home.stream_tx.subscribe();
    let mut authenticated_author: Option<String> = None;
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if authenticated_author.is_none() {
                            let auth = serde_json::from_str::<StreamWsAuthFrame>(text.as_str());
                            let Some(auth) = auth.ok().filter(|frame| frame.kind == "auth") else {
                                let _ = socket.send(Message::Text(
                                    json!({ "type": "error", "error": "authentication_required" })
                                        .to_string()
                                        .into(),
                                )).await;
                                let _ = socket.send(Message::Close(None)).await;
                                break;
                            };
                            let identity = match auth.token.as_deref() {
                                Some(token) => identity_store.verify_token(token).await,
                                None => None,
                            };
                            let Some(identity) = identity else {
                                let _ = socket.send(Message::Text(
                                    json!({ "type": "error", "error": "authentication_required" })
                                        .to_string()
                                        .into(),
                                )).await;
                                let _ = socket.send(Message::Close(None)).await;
                                break;
                            };
                            // The name is user-editable. Persist the stable ID
                            // so a client cannot impersonate another author by
                            // choosing their display name.
                            let author = format!("client:{}", identity.client_id);
                            authenticated_author = Some(author.clone());
                            if socket.send(Message::Text(
                                json!({
                                    "type": "authenticated",
                                    "client_id": identity.client_id,
                                    "author": author,
                                })
                                .to_string()
                                .into(),
                            )).await.is_err() {
                                break;
                            }
                            continue;
                        }
                        if let Ok(req) = serde_json::from_str::<StreamPostPayload>(text.as_str()) {
                            let kind = req.kind.unwrap_or_else(|| "chat".to_owned());
                            let author = authenticated_author
                                .as_deref()
                                .unwrap_or("authenticated-client")
                                .to_owned();
                            let body = req.body.unwrap_or_default();
                            let reply_to = req.reply_to;
                            let app_id = req.app_id;
                            let result_kind = req.result_kind;
                            let outcome = req.outcome;
                            if let Err(err) = home
                                .append_stream_entry_persisted(move |id| StreamEntry {
                                    id,
                                    kind,
                                    author,
                                    body,
                                    reply_to,
                                    app_id,
                                    result_kind,
                                    outcome,
                                    app_result: None,
                                })
                                .await
                            {
                                tracing::error!(error = %err, "default home WS stream persistence failed");
                                if let Ok(payload) = serde_json::to_string(&json!({
                                    "type": "error",
                                    "error": "persistence_failed"
                                })) && socket.send(Message::Text(payload.into())).await.is_err()
                                {
                                    break;
                                }
                            }
                        }
                    }
                    // A read error (a message over the cap, a broken frame)
                    // ends the socket rather than reading on past it.
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    _ => {}
                }
            }
            broadcast_msg = rx.recv() => {
                let Some(frames) = stream_broadcast_frames(broadcast_msg, &home) else {
                    break;
                };
                let mut gone = false;
                for payload in frames {
                    if socket.send(Message::Text(payload.into())).await.is_err() {
                        gone = true;
                        break;
                    }
                }
                if gone {
                    break;
                }
            }
        }
    }
}

fn parse_form_stream_payload(raw: &[u8]) -> StreamPostPayload {
    let text = String::from_utf8_lossy(raw);
    let mut kind = None;
    let mut author = None;
    let mut body = None;
    let mut reply_to = None;
    for pair in text.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let decoded = urlencoding::decode(&v.replace('+', " "))
                .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned);
            match k {
                "kind" => kind = Some(decoded),
                "author" => author = Some(decoded),
                "body" => body = Some(decoded),
                "replyTo" | "reply_to" => reply_to = Some(decoded),
                _ => {}
            }
        }
    }
    StreamPostPayload {
        id: None,
        kind,
        author,
        body,
        reply_to,
        parent_id: None,
        target: None,
        source_app: None,
        context: None,
        app_id: None,
        result_kind: None,
        outcome: None,
        app_result: None,
    }
}

// =============================================================================
// Discover / Sidebar & Store-Backed Provenance Recommendations
// =============================================================================

const MAX_RECO_EDGES_PER_BATCH: usize = 256;

#[derive(Debug, Deserialize)]
struct ViewerQuery {
    viewer: Option<String>,
    subject: Option<String>,
    opt_out: Option<bool>,
    now_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct IngestRecoEdgeInput {
    subject_id: Option<String>,
    object_id: String,
    title: Option<String>,
    reason: Option<String>,
    rule_id: Option<String>,
    signal: Option<String>,
    author: Option<String>,
    readable_by: Option<Vec<String>>,
    is_public: Option<bool>,
    #[serde(rename = "private")]
    is_private: Option<bool>,
    captured_at: Option<String>,
    inputs_ref: Option<String>,
    age_hours: Option<u32>,
    expires_at_ms: Option<u64>,
    cohort_k: Option<usize>,
    top1_pct: Option<bool>,
    score: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum IngestRecoEdgesRequest {
    Batch { edges: Vec<IngestRecoEdgeInput> },
    Single(Box<IngestRecoEdgeInput>),
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn format_epoch_secs_rfc3339(secs: u64) -> String {
    let days_since_epoch = i64::try_from(secs / 86_400).unwrap_or(0);
    let secs_of_day = secs % 86_400;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (proleptic Gregorian calendar).
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = u64::try_from(z - era * 146_097).unwrap_or(0);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = i64::try_from(yoe).unwrap_or(0) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn now_rfc3339_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format_epoch_secs_rfc3339(secs)
}

fn score_to_millis(score: f64) -> u32 {
    let clamped = if score.is_finite() {
        score.clamp(0.0, 1.0)
    } else {
        0.5
    };
    format!("{:.0}", clamped * 1000.0)
        .parse::<u32>()
        .unwrap_or(500)
        .min(1000)
}

fn viewer_can_read(edge: &RecommendationEdge, viewer: Option<&str>) -> bool {
    if let Some(readers) = &edge.readable_by {
        return viewer.is_some_and(|v| readers.iter().any(|r| r == v));
    }
    if edge.is_public {
        return true;
    }
    edge.author
        .as_deref()
        .is_some_and(|a| viewer.is_some_and(|v| v == a))
}

fn collect_recent_items(state: &DefaultHomeState) -> Vec<Value> {
    let mut recent = Vec::new();
    let sessions = state
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    for s in sessions
        .iter()
        .filter(|s| s.status != SessionStatus::Destroyed)
    {
        recent.push(json!({
            "id": s.session_id,
            "title": format!("{} ({})", s.app_id, s.page_id),
            "app_id": s.app_id,
        }));
    }
    let scopes = state
        .scoped_hashes
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    for (scope_id, map) in scopes.iter() {
        for (hash, rec) in map {
            recent.push(json!({
                "id": hash,
                "title": rec.alias,
                "scope": scope_id,
            }));
        }
    }
    recent
}

fn collect_activity_items(state: &DefaultHomeState) -> Vec<Value> {
    let entries = state.snapshot_stream();
    entries
        .iter()
        .rev()
        .take(10)
        .map(|e| {
            json!({
                "id": e.id,
                "kind": e.kind,
                "author": e.author,
                "summary": format!("{}: {}", e.author, truncate_ellipsis(&e.body, 80)),
            })
        })
        .collect()
}

fn build_sidebar_data(state: &DefaultHomeState, envelopes: &[Value]) -> Value {
    json!({
        "recent": collect_recent_items(state),
        "recommendations": envelopes,
        "activity": collect_activity_items(state),
    })
}

fn select_capped_recommendations<'a>(
    edges: &'a [RecommendationEdge],
    viewer: Option<&str>,
    subject: Option<&str>,
    opt_out: bool,
    now_ms: u64,
) -> Vec<&'a RecommendationEdge> {
    let mut surviving: Vec<&'a RecommendationEdge> = edges
        .iter()
        .filter(|edge| {
            // Unconditionally drop self-recommendation edges whether `?subject=` is scoped or omitted.
            if edge.subject_id.as_deref().map(str::trim) == Some(edge.object_id.trim()) {
                return false;
            }
            if let Some(subj) = subject
                && (edge.subject_id.as_deref() != Some(subj) || edge.object_id == subj)
            {
                return false;
            }
            if !viewer_can_read(edge, viewer) {
                return false;
            }
            if edge.age_hours > 48 {
                return false;
            }
            if edge.expires_at_ms.is_some_and(|exp| exp <= now_ms) {
                return false;
            }
            if edge.signal == "similar-user" && (edge.cohort_k < 5 || opt_out) {
                return false;
            }
            true
        })
        .collect();

    surviving.sort_by(|a, b| {
        b.score_millis
            .cmp(&a.score_millis)
            .then_with(|| a.version.cmp(&b.version))
    });

    let (top1, mut normal): (Vec<&'a RecommendationEdge>, Vec<&'a RecommendationEdge>) =
        surviving.into_iter().partition(|edge| edge.top1_pct);

    // Enforce <= 20% top-1% popularity slot cap (at most floor(normal / 4) top1 edges).
    let max_top1 = normal.len() / 4;
    normal.extend(top1.into_iter().take(max_top1));
    normal.sort_by(|a, b| {
        b.score_millis
            .cmp(&a.score_millis)
            .then_with(|| a.version.cmp(&b.version))
    });
    normal
}

fn build_recommendations_payload(
    state: &DefaultHomeState,
    viewer: Option<&str>,
    subject: Option<&str>,
    opt_out: bool,
    now_ms: u64,
) -> Value {
    let all_edges = state.snapshot_recommendation_edges();
    let ranked = select_capped_recommendations(&all_edges, viewer, subject, opt_out, now_ms);

    let mut by_version = ranked.clone();
    by_version.sort_by_key(|e| e.version);
    let envelopes: Vec<Value> = by_version
        .iter()
        .map(|edge| {
            json!({
                "object_id": edge.object_id,
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": edge.captured_at,
                "version": edge.version,
                "inputs_ref": edge.inputs_ref,
                "payload": {
                    "title": edge.title,
                    "reason": edge.reason,
                    "rule_id": edge.rule_id,
                }
            })
        })
        .collect();

    let items: Vec<Value> = ranked
        .iter()
        .map(|edge| {
            json!({
                "object_id": edge.object_id,
                "signal": edge.signal,
                "cohort_k": edge.cohort_k,
                "age_hours": edge.age_hours,
                "top1_pct": edge.top1_pct,
                "score": f64::from(edge.score_millis) / 1000.0,
            })
        })
        .collect();

    let sidebar = build_sidebar_data(state, &envelopes);
    json!({
        "ok": true,
        "viewer": viewer,
        "subject_id": subject,
        "envelopes": envelopes,
        "items": items,
        "retentionPolicies": {
            "hot-short": { "window_hours": 24, "floor_count": 2 },
            "recommendation": { "window_days": 30, "floor_count": 10 },
            "search-history": { "window_days": 90, "floor_count": 20, "query_text_enabled": false },
            "snapshot-audit": { "window_days": 365, "floor_count": 50 }
        },
        "sidebar": sidebar
    })
}

async fn api_recommendations_edges_post(
    State(state): State<AppState>,
    Json(req): Json<IngestRecoEdgesRequest>,
) -> impl IntoResponse {
    let raw_edges = match req {
        IngestRecoEdgesRequest::Batch { edges } => edges,
        IngestRecoEdgesRequest::Single(edge) => vec![*edge],
    };
    if raw_edges.is_empty() || raw_edges.len() > MAX_RECO_EDGES_PER_BATCH {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_edges_batch" })),
        );
    }
    for edge in &raw_edges {
        let oid = edge.object_id.trim();
        if oid.is_empty() || oid.len() > 256 {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "invalid_object_id" })),
            );
        }
    }

    let mut created = Vec::with_capacity(raw_edges.len());
    for input in raw_edges {
        let object_id = input.object_id.trim().to_owned();
        let subject_id = input
            .subject_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let title = input
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| object_id.clone(), str::to_owned);
        let reason = input
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| "related workspace item".to_owned(), str::to_owned);
        let rule_id = input
            .rule_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| "graph-neighbor".to_owned(), str::to_owned);
        let signal = input
            .signal
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| "cooccur".to_owned(), str::to_owned);
        let author = input
            .author
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let readable_by = input.readable_by.map(|list| {
            list.into_iter()
                .map(|r| r.trim().to_owned())
                .filter(|r| !r.is_empty())
                .collect::<Vec<_>>()
        });
        let is_public = if input.is_private == Some(true) {
            false
        } else if let Some(explicit) = input.is_public {
            explicit
        } else {
            readable_by.is_none()
        };
        let captured_at = input
            .captured_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(now_rfc3339_utc, str::to_owned);
        let inputs_ref = input
            .inputs_ref
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || {
                    let digest = blake3_hex(
                        format!(
                            "{}:{}:{}:{}",
                            subject_id.as_deref().unwrap_or(""),
                            object_id,
                            signal,
                            rule_id
                        )
                        .as_bytes(),
                    );
                    let short = digest.get(..16).unwrap_or(&digest);
                    format!("inputs:blake3:{short}")
                },
                str::to_owned,
            );
        let age_hours = input.age_hours.unwrap_or(0);
        let expires_at_ms = input.expires_at_ms;
        let cohort_k = input.cohort_k.unwrap_or(10);
        let top1_pct = input.top1_pct.unwrap_or(false);
        let score_millis = score_to_millis(input.score.unwrap_or(0.5));

        match state
            .default_home
            .add_recommendation_edge_persisted(move |version| RecommendationEdge {
                version,
                subject_id,
                object_id,
                title,
                reason,
                rule_id,
                signal,
                author,
                readable_by,
                is_public,
                captured_at,
                inputs_ref,
                age_hours,
                expires_at_ms,
                cohort_k,
                top1_pct,
                score_millis,
            })
            .await
        {
            Ok(edge) => created.push(edge),
            Err(err) => return persistence_error_response(&err),
        }
    }
    let total = state.default_home.snapshot_recommendation_edges().len();
    (
        StatusCode::CREATED,
        Json(json!({ "ok": true, "edges": created, "count": total })),
    )
}

async fn api_recommendations(
    State(state): State<AppState>,
    Query(query): Query<ViewerQuery>,
) -> impl IntoResponse {
    let viewer = query
        .viewer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let subject = query
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let opt_out = query.opt_out.unwrap_or(false);
    let now_ms = query.now_ms.unwrap_or_else(now_epoch_ms);
    (
        StatusCode::OK,
        Json(build_recommendations_payload(
            &state.default_home,
            viewer,
            subject,
            opt_out,
            now_ms,
        )),
    )
}

async fn api_home_sidebar(
    State(state): State<AppState>,
    Query(query): Query<ViewerQuery>,
) -> impl IntoResponse {
    let viewer = query
        .viewer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let subject = query
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let opt_out = query.opt_out.unwrap_or(false);
    let now_ms = query.now_ms.unwrap_or_else(now_epoch_ms);
    let full = build_recommendations_payload(&state.default_home, viewer, subject, opt_out, now_ms);
    let sidebar = full.get("sidebar").cloned().unwrap_or_else(|| json!({}));
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "viewer": viewer,
            "recent": sidebar.get("recent").cloned().unwrap_or_else(|| json!([])),
            "recommendations": sidebar.get("recommendations").cloned().unwrap_or_else(|| json!([])),
            "activity": sidebar.get("activity").cloned().unwrap_or_else(|| json!([])),
        })),
    )
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/default-home", get(default_home_page_handler))
        .route("/api/qotd", get(api_qotd_get).post(api_qotd_post))
        .route("/api/stream", get(api_stream_get).post(api_stream_post_v2))
        .route("/api/stream/post", post(api_stream_post))
        .route("/api/stream/reply", post(api_stream_reply))
        .route("/ws/stream", get(ws_stream_handler))
        .route("/api/home/sidebar", get(api_home_sidebar))
        .route("/api/recommendations", get(api_recommendations))
        .route(
            "/api/recommendations/edges",
            post(api_recommendations_edges_post),
        )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::{DefaultHomeState, render_default_home_html, stream_broadcast_frames};
    use serde_json::Value;
    use tokio::sync::broadcast::error::RecvError;

    fn parsed(frames: &[String]) -> Vec<Value> {
        frames
            .iter()
            .map(|frame| serde_json::from_str(frame).unwrap())
            .collect()
    }

    #[test]
    fn a_broadcast_entry_is_one_entry_frame() {
        let home = DefaultHomeState::new();
        let entry = home.snapshot_stream()[0].clone();
        let frames = parsed(&stream_broadcast_frames(Ok(entry.clone()), &home).unwrap());
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["type"], "entry");
        assert_eq!(frames[0]["entry"]["id"], entry.id.as_str());
    }

    #[test]
    fn a_lagged_client_is_told_and_given_a_fresh_snapshot() {
        let home = DefaultHomeState::new();
        let frames = parsed(&stream_broadcast_frames(Err(RecvError::Lagged(7)), &home).unwrap());
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0]["type"], "lagged");
        assert_eq!(frames[0]["skipped"], 7);
        assert_eq!(frames[1]["type"], "snapshot");
        assert_eq!(
            frames[1]["entries"].as_array().unwrap().len(),
            home.snapshot_stream().len()
        );
    }

    #[test]
    fn a_closed_broadcast_ends_the_socket() {
        let home = DefaultHomeState::new();
        assert!(stream_broadcast_frames(Err(RecvError::Closed), &home).is_none());
    }

    #[test]
    fn a_receiver_that_falls_behind_reads_lagged_then_resyncs() {
        // The real channel, not a hand-made error: overrun the capacity
        // before the receiver reads, as a slow socket would.
        let home = DefaultHomeState::new();
        let entry = home.snapshot_stream()[0].clone();
        let (tx, mut rx) = tokio::sync::broadcast::channel(2);
        for _ in 0..5 {
            tx.send(entry.clone()).unwrap();
        }
        let read = rx.try_recv().map_err(|err| match err {
            tokio::sync::broadcast::error::TryRecvError::Lagged(n) => RecvError::Lagged(n),
            other => panic!("expected a lag, got {other:?}"),
        });
        let frames = parsed(&stream_broadcast_frames(read, &home).unwrap());
        assert_eq!(frames[0]["type"], "lagged");
        assert_eq!(frames[0]["skipped"], 3);
        assert_eq!(frames[1]["type"], "snapshot");
    }

    #[test]
    fn draft_editor_has_a_label_and_live_status() {
        let html = render_default_home_html(&DefaultHomeState::new(), "explore_graph", true);

        assert!(html.contains(r#"<label for="editor-textarea">Draft note</label>"#));
        assert!(html.contains(r#"<span id="draft-status" role="status">clean</span>"#));
    }

    // Oracle: the seeded chain a-b-c-d-e puts obj-e at hop 4 from obj-a, so
    // radius is the only thing that can include/exclude it; obj-f is a second
    // direct neighbour, and obj-a-head superseding obj-a forces the
    // `edited` badge with `shows=obj-a-head` on the focus node.
    fn graph_state() -> DefaultHomeState {
        use super::super::graph::{D5Link, D5Object};
        let obj = |id: &str, kind: &str, label: &str, author: &str| D5Object {
            id: id.to_owned(),
            kind: kind.to_owned(),
            label: label.to_owned(),
            author: author.to_owned(),
            created_claim: "2026-11-01T10:00:00Z".to_owned(),
            readable_by: None,
        };
        let link = |id: &str, verb: &str, source: &str, target: &str, author: &str| D5Link {
            id: id.to_owned(),
            verb: verb.to_owned(),
            source: source.to_owned(),
            target: target.to_owned(),
            author: author.to_owned(),
            created_claim: "2026-11-02T10:00:00Z".to_owned(),
            readable_by: None,
        };
        let mut private = obj("obj-private", "note", "Secret Private Label", "alice");
        private.readable_by = Some(vec!["alice".to_owned()]);
        let home = DefaultHomeState::new();
        home.upsert_d5_graph(
            vec![
                obj("obj-a", "note", "Root Original", "alice"),
                obj("obj-a-head", "note", "Root Head", "alice"),
                obj("obj-b", "note", "Bee <script>alert(1)</script>", "bob"),
                obj("obj-c", "doc", "Cee", "carol"),
                obj("obj-d", "note", "Dee", "dave"),
                obj("obj-e", "note", "Ee", "erin"),
                obj("obj-f", "note", "Eff", "frank"),
                private,
            ],
            vec![
                link("lnk-sup", "supersede", "obj-a-head", "obj-a", "alice"),
                link("lnk-b", "reply", "obj-b", "obj-a", "bob"),
                link("lnk-c", "quote", "obj-c", "obj-b", "carol"),
                link("lnk-d", "mention", "obj-d", "obj-c", "dave"),
                link("lnk-e", "attach", "obj-e", "obj-d", "erin"),
                link("lnk-f", "nest", "obj-f", "obj-a", "frank"),
            ],
            true,
        )
        .unwrap();
        home
    }

    fn render_graph(
        home: &DefaultHomeState,
        graph: Option<&str>,
        focus: Option<&str>,
        radius: Option<&str>,
    ) -> String {
        super::render_default_home_html_with_graph(
            home,
            "explore_graph",
            true,
            None,
            graph,
            focus,
            radius,
        )
    }

    #[test]
    fn graph_params_clamp_radius_and_ignore_focus_when_quick() {
        // Oracle: the query contract itself — full radius clamps to 1..=4,
        // malformed/missing radius defaults to 3, quick mode is radius 2
        // with no focus override.
        assert_eq!(
            super::parse_graph_view_params(Some("full"), None, Some("99")).radius,
            4
        );
        assert_eq!(
            super::parse_graph_view_params(Some("full"), None, Some("0")).radius,
            1
        );
        assert_eq!(
            super::parse_graph_view_params(Some("full"), None, Some("-3")).radius,
            1
        );
        assert_eq!(
            super::parse_graph_view_params(Some("full"), None, Some("bogus")).radius,
            3
        );
        assert_eq!(
            super::parse_graph_view_params(Some("full"), None, None).radius,
            3
        );
        let quick = super::parse_graph_view_params(None, Some("obj-e"), Some("4"));
        assert!(!quick.full && quick.focus.is_none() && quick.radius == 2);
        assert_eq!(
            super::graph_full_href(Some("a b&c"), 9, true),
            "/?graph=full&focus=a%20b%26c&radius=4&mode=zero-js"
        );
    }

    #[test]
    fn quick_panel_is_kept_with_expand_link_and_no_detail_rail() {
        // Oracle: seeded chain at quick radius 2 reaches obj-c, not obj-e.
        let html = render_graph(&graph_state(), None, None, None);
        assert!(html.contains(r#"data-graph-mode="quick""#));
        assert!(html.contains("Expand graph"));
        assert!(html.contains("graph=full&amp;focus=obj-a&amp;radius=3&amp;mode=zero-js"));
        assert!(html.contains(r#"data-node-id="obj-c""#));
        assert!(!html.contains(r#"data-node-id="obj-e""#));
        assert!(!html.contains("graph-detail-rail"));
        assert!(!html.contains("graph-edge"));
    }

    #[test]
    fn full_graph_radius4_draws_edges_labels_refocus_and_detail_rail() {
        // Oracle: five drawn links among the six visible nodes at radius 4;
        // focus detail comes from the supersede head (edited/shows).
        let html = render_graph(&graph_state(), Some("full"), Some("obj-a"), Some("4"));
        assert!(html.contains(r#"data-graph-mode="full" data-focus="obj-a" data-radius="4""#));
        assert!(html.contains("Back to quick graph"));
        assert!(html.contains(r#"viewBox="0 0 720 520""#));
        assert_eq!(html.matches("class=\"graph-edge\"").count(), 5);
        for verb in ["reply", "quote", "mention", "attach", "nest"] {
            assert!(
                html.contains(&format!(r#"data-verb="{verb}""#)),
                "missing {verb} edge"
            );
        }
        // Labels are rendered as SVG text, nodes are refocus anchors.
        assert!(html.contains(">Ee</text>"));
        assert!(html.contains("focus=obj-e&amp;radius=4&amp;mode=zero-js"));
        for candidate in 1..=4 {
            assert!(html.contains(&format!(r#"data-radius="{candidate}""#)));
        }
        // Detail rail: focus kind/author/badges/more/cuts/treeFloor.
        assert!(html.contains("graph-detail-rail"));
        assert!(html.contains("<dt>Kind</dt><dd>note</dd>"));
        assert!(html.contains("<dt>Author</dt><dd>alice</dd>"));
        assert!(html.contains("<dt>Badges</dt><dd>edited</dd>"));
        assert!(html.contains("<dt>Shows</dt><dd>obj-a-head</dd>"));
        assert!(html.contains("<dt>More</dt><dd>+0 more</dd>"));
        assert!(html.contains("Budget cut: no; Radius cut: no"));
        assert!(html.contains("graph-tree-floor"));
        assert!(html.contains("Root Head [note] (edited)"));
        // Zero-JS compatible and XSS-safe: no script element, label escaped.
        assert!(!html.contains("<script"));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("Secret Private Label"));
    }

    #[test]
    fn full_graph_radius1_cuts_and_reports_more() {
        // Oracle: radius 1 keeps only direct neighbours obj-b/obj-f; obj-c
        // beyond obj-b makes the radius cut and obj-b's `more` count 1.
        let html = render_graph(&graph_state(), Some("full"), Some("obj-a"), Some("1"));
        assert!(html.contains(r#"data-radius="1""#));
        assert!(html.contains(r#"data-node-id="obj-b""#));
        assert!(!html.contains(r#"data-node-id="obj-c""#));
        assert!(html.contains("Radius cut: yes"));
        assert!(html.contains("(+1 more)"));
    }

    #[test]
    fn full_graph_clamped_and_default_radius_in_render() {
        // Oracle: 99 clamps to 4 (obj-e visible); bogus defaults to 3
        // (obj-d visible, obj-e not).
        let home = graph_state();
        let clamped = render_graph(&home, Some("full"), Some("obj-a"), Some("99"));
        assert!(clamped.contains(r#"data-radius="4""#));
        assert!(clamped.contains(r#"data-node-id="obj-e""#));
        let defaulted = render_graph(&home, Some("full"), Some("obj-a"), Some("bogus"));
        assert!(defaulted.contains(r#"data-radius="3""#));
        assert!(defaulted.contains(r#"data-node-id="obj-d""#));
        assert!(!defaulted.contains(r#"data-node-id="obj-e""#));
    }

    #[test]
    fn full_graph_unknown_or_private_focus_falls_back_without_leaking() {
        // Oracle: private/unknown focus must be indistinguishable — both
        // fall back to the first public node and echo neither id nor label.
        let home = graph_state();
        for focus in ["obj-private", "obj-does-not-exist"] {
            let html = render_graph(&home, Some("full"), Some(focus), Some("2"));
            assert!(html.contains(r#"data-focus="obj-a""#), "focus {focus}");
            assert!(!html.contains(focus), "focus {focus} leaked");
            assert!(!html.contains("Secret Private Label"));
        }
    }

    #[test]
    fn full_graph_empty_dataset_still_renders_back_and_rail() {
        let html = render_graph(&DefaultHomeState::new(), Some("full"), None, None);
        assert!(html.contains(r#"data-graph-mode="full""#));
        assert!(html.contains("No graph nodes yet."));
        assert!(html.contains("Back to quick graph"));
        assert!(html.contains("graph-detail-rail"));
        assert!(!html.contains("<script"));
    }
}
