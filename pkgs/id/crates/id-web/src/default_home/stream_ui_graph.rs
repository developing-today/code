//! D5 polar radial graph panel renderer (quick-navigation and expanded views)
//! for the Default `id` Layout View.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;

use super::graph::{D5Dataset, D5FrameRequest, compute_d5_frame};
use super::truncate_ellipsis;
use crate::templates::html_escape;

/// Default radius for the expanded graph: one ring wider than the
/// quick-navigation panel (radius 2), so Expand always shows more than the
/// direct neighbourhood even before the reader picks a radius.
const GRAPH_FULL_DEFAULT_RADIUS: usize = 3;
const GRAPH_QUICK_RADIUS: usize = 2;

/// Parsed `graph`/`focus`/`radius` query state for the graph panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GraphViewParams {
    pub(super) full: bool,
    pub(super) focus: Option<String>,
    pub(super) radius: usize,
}

pub(super) fn parse_graph_view_params(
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
pub(super) fn graph_full_href(focus: Option<&str>, radius: usize, zero_js_only: bool) -> String {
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
pub(super) fn compute_graph_frame(
    public_d5: &D5Dataset,
    params: &GraphViewParams,
) -> Option<Value> {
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

pub(super) fn render_graph_panel(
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

/// CSS rules used only by the expanded graph panel (`?graph=full`).
/// Kept out of quick-navigation mode so the default home document does not
/// emit unused full-graph, edge, or detail-rail selectors.
pub(super) const fn graph_full_style(full: bool) -> &'static str {
    if !full {
        return "";
    }
    concat!(
        "    .graph-full-layout { display: grid; grid-template-columns: minmax(0, 1fr) minmax(210px, 300px); gap: 12px; align-items: start; }\n",
        "    .graph-full-main { min-width: 0; }\n",
        "    .graph-full-svg { width: 100%; max-width: 720px; height: auto; border: 1px solid #e2e8f0; background: #f8fafc; }\n",
        "    .graph-node-label { font-size: 11px; fill: #111827; pointer-events: none; }\n",
        "    .graph-edge { stroke-width: 1.5; }\n",
        "    .graph-detail-rail { border: 1px solid #cbd5e1; background: #f8fafc; padding: 10px; min-width: 0; }\n",
        "    .graph-detail-rail dl { display: grid; grid-template-columns: auto 1fr; gap: 4px 8px; }\n",
        "    .graph-detail-rail dt { font-weight: 600; }\n",
        "    .graph-detail-rail dd { margin: 0; overflow-wrap: anywhere; }\n",
        "    .graph-tree-floor { white-space: pre-wrap; overflow-wrap: anywhere; background: #fff; border: 1px solid #e2e8f0; padding: 8px; max-height: 320px; overflow: auto; }\n",
        "    @media (max-width: 1023px) {\n",
        "      .graph-full-layout { grid-template-columns: 1fr; }\n",
        "    }\n",
        "    @media (min-width: 1280px) {\n",
        "      body[data-graph-mode=\"full\"] .workspace-grid { grid-template-columns: minmax(180px, 1fr) minmax(560px, 3.2fr) minmax(180px, 1fr); }\n",
        "    }\n",
    )
}
