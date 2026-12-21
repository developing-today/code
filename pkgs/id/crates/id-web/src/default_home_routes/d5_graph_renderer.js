// Interactive web renderer for the core graph app, slice 3c of #14037.
// id-web serves it at /apps/graph/renderer.js; apps/id-graph-poc inlines it.
//
// A port of D5 slice 2's web reference (web_reference.py: project, hit,
// keyboard_order) and slice 1's list/tree floor (view_reference.py:
// tree_lines), plus a DOM binding that draws a frame as SVG and maps
// pointer and keyboard gestures to D5's intents. check_web_app.py runs
// these functions under Node against the Python references.
//
// Labels only ever reach the page through textContent, never as markup.
(function (root) {
  "use strict";

  const TURN = 65536; // angles are integers in 1/65536 of a turn
  const NODE_RADIUS = 6.0; // px at zoom 1: the hit radius of a node
  const EDGE_SLOP = 4.0; // px: how far from an edge's line a pointer still hits it
  const MARGIN = 24.0; // px kept free at the viewport edge
  const SVG_NS = "http://www.w3.org/2000/svg";

  function ringSpacing(frame, width, height) {
    let outer = -Infinity;
    for (const node of frame.nodes) outer = Math.max(outer, node.ring);
    const usable = Math.min(width, height) / 2 - MARGIN;
    return usable / Math.max(outer + 0.5, 1);
  }

  function project(frame, width, height, zoom = 1.0, pan = [0.0, 0.0]) {
    const spacing = ringSpacing(frame, width, height) * zoom;
    const cx = width / 2 + pan[0];
    const cy = height / 2 + pan[1];
    const points = {};
    for (const node of frame.nodes) {
      const theta = (2 * Math.PI * node.angle) / TURN;
      const r = node.ring * spacing;
      points[node.id] = [cx + r * Math.sin(theta), cy - r * Math.cos(theta)];
    }
    return points;
  }

  function hit(frame, points, x, y, zoom = 1.0) {
    let best = null;
    for (const node of frame.nodes) {
      const [px, py] = points[node.id];
      const d = Math.hypot(x - px, y - py);
      if (d <= NODE_RADIUS * Math.max(zoom, 1.0) && (best === null || d < best[0])) {
        best = [d, "node", node.id];
      }
    }
    if (best !== null) return best.slice(1);
    for (const edge of frame.edges) {
      const [ax, ay] = points[edge.source];
      const [bx, by] = points[edge.target];
      const length = Math.hypot(bx - ax, by - ay);
      if (length === 0) continue;
      const t = Math.max(
        0.0,
        Math.min(1.0, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / length ** 2),
      );
      const d = Math.hypot(x - (ax + t * (bx - ax)), y - (ay + t * (by - ay)));
      if (d <= EDGE_SLOP && (best === null || d < best[0])) best = [d, "edge", edge.id];
    }
    return best === null ? null : best.slice(1);
  }

  function byAngleThenId(a, b) {
    if (a.angle !== b.angle) return a.angle - b.angle;
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
  }

  function children(frame) {
    const kids = {};
    for (const node of frame.nodes) kids[node.id] = [];
    for (const node of frame.nodes) {
      if (node.parent !== null) kids[node.parent].push(node);
    }
    for (const id of Object.keys(kids)) kids[id].sort(byAngleThenId);
    return kids;
  }

  function keyboardOrder(frame) {
    const kids = children(frame);
    const order = [];
    const walk = (id) => {
      order.push(id);
      for (const child of kids[id]) walk(child.id);
    };
    walk(frame.focus);
    return order;
  }

  function describe(node) {
    let text = `${node.label} [${node.kind}]`;
    for (const badge of node.badges) text += ` (${badge})`;
    if (node.more) text += ` (+${node.more} more)`;
    return text;
  }

  function treeLines(frame) {
    const byId = {};
    for (const node of frame.nodes) byId[node.id] = node;
    const kids = children(frame);
    const lines = [];
    const walk = (node, depth) => {
      if (node.via === null) {
        lines.push(describe(node));
      } else {
        const arrow = node.via.direction === "in" ? "<-" : "->";
        lines.push("  ".repeat(depth) + `${arrow} ${node.via.verb}: ` + describe(node));
      }
      for (const child of kids[node.id]) walk(child, depth + 1);
    };
    walk(byId[frame.focus], 0);
    const treeLinks = new Set(frame.nodes.filter((n) => n.via).map((n) => n.via.link));
    const extra = frame.edges.filter((e) => !treeLinks.has(e.id));
    if (extra.length) {
      lines.push("also linked:");
      for (const edge of extra) {
        lines.push(`  ${byId[edge.source].label} -${edge.verb}-> ${byId[edge.target].label}`);
      }
    }
    if (frame.cuts.budget) lines.push("(node budget reached)");
    return lines;
  }

  // ------------------------------------------------------------------
  // DOM binding.

  // `load(id)`, when given, returns a promise of the frame focused on `id`
  // (or null); a focus on a node with no frame in `data.frames` waits for it.
  // `data.onSelect(id)`, when set, hears every change of the selection, so a
  // panel beside the graph can follow it.
  function mount(doc, data, load) {
    const svg = doc.getElementById("graph");
    const floor = doc.getElementById("floor");
    const status = doc.getElementById("status");
    const width = data.width;
    const height = data.height;
    const state = { focus: data.focus, selected: null, frame: null, points: null, order: [] };

    function announce(text) {
      status.textContent = text;
    }

    function nodeById(id) {
      return state.frame.nodes.find((n) => n.id === id);
    }

    function draw() {
      state.frame = data.frames[state.focus];
      state.points = project(state.frame, width, height);
      state.order = keyboardOrder(state.frame);
      while (svg.firstChild) svg.removeChild(svg.firstChild);
      for (const edge of state.frame.edges) {
        const [ax, ay] = state.points[edge.source];
        const [bx, by] = state.points[edge.target];
        const line = doc.createElementNS(SVG_NS, "line");
        line.setAttribute("x1", ax.toFixed(1));
        line.setAttribute("y1", ay.toFixed(1));
        line.setAttribute("x2", bx.toFixed(1));
        line.setAttribute("y2", by.toFixed(1));
        line.setAttribute("class", edge.style);
        svg.appendChild(line);
      }
      for (const node of state.frame.nodes) {
        const [x, y] = state.points[node.id];
        const g = doc.createElementNS(SVG_NS, "g");
        g.setAttribute("class", node.id === state.selected ? `${node.role} selected` : node.role);
        const dot = doc.createElementNS(SVG_NS, "circle");
        dot.setAttribute("cx", x.toFixed(1));
        dot.setAttribute("cy", y.toFixed(1));
        dot.setAttribute("r", String(NODE_RADIUS));
        const text = doc.createElementNS(SVG_NS, "text");
        text.setAttribute("x", (x + 8).toFixed(1));
        text.setAttribute("y", (y + 4).toFixed(1));
        text.textContent = node.label;
        g.appendChild(dot);
        g.appendChild(text);
        svg.appendChild(g);
      }
      floor.textContent = treeLines(state.frame).join("\n");
    }

    function selected() {
      if (typeof data.onSelect === "function") data.onSelect(state.selected);
    }

    function identify(id) {
      state.selected = id;
      draw();
      announce(describe(nodeById(id)));
      selected();
    }

    function open(id) {
      state.selected = id;
      draw();
      announce(`open: ${describe(nodeById(id))}`);
      selected();
    }

    function inspectLink(edgeId) {
      const edge = state.frame.edges.find((e) => e.id === edgeId);
      const from = nodeById(edge.source).label;
      const to = nodeById(edge.target).label;
      announce(`link: ${from} -${edge.verb}-> ${to}`);
    }

    function focus(id) {
      if (!Object.prototype.hasOwnProperty.call(data.frames, id)) {
        const wanted = describe(nodeById(id));
        if (typeof load !== "function") {
          announce(`not loaded: ${wanted}`);
          return;
        }
        announce(`loading: ${wanted}`);
        load(id).then(
          (frame) => {
            if (frame) {
              data.frames[id] = frame;
              focus(id);
            } else {
              announce(`not loaded: ${wanted}`);
            }
          },
          () => announce(`not loaded: ${wanted}`),
        );
        return;
      }
      state.focus = id;
      state.selected = id;
      draw();
      announce(`focus: ${describe(nodeById(id))}`);
      selected();
    }

    function pointer(event) {
      const box = svg.getBoundingClientRect();
      const x = ((event.clientX - box.left) * width) / box.width;
      const y = ((event.clientY - box.top) * height) / box.height;
      return hit(state.frame, state.points, x, y);
    }

    svg.addEventListener("click", (event) => {
      const target = pointer(event);
      if (target === null) return;
      if (target[0] === "node") open(target[1]);
      else inspectLink(target[1]);
    });
    svg.addEventListener("dblclick", (event) => {
      const target = pointer(event);
      if (target !== null && target[0] === "node") focus(target[1]);
    });
    svg.addEventListener("keydown", (event) => {
      const at = state.order.indexOf(state.selected);
      if (event.key === "ArrowDown" || event.key === "ArrowRight") {
        identify(state.order[Math.min(at + 1, state.order.length - 1)]);
      } else if (event.key === "ArrowUp" || event.key === "ArrowLeft") {
        identify(state.order[Math.max(at - 1, 0)]);
      } else if (event.key === "Enter" && state.selected !== null) {
        open(state.selected);
      } else if (event.key === "f" && state.selected !== null) {
        focus(state.selected);
      } else {
        return;
      }
      event.preventDefault();
    });

    draw();
    return { state, identify, open, focus, inspectLink };
  }

  const api = { TURN, NODE_RADIUS, EDGE_SLOP, project, hit, keyboardOrder, treeLines, mount };
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.IdGraphRenderer = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : this);
