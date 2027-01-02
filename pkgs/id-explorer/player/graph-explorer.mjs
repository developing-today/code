/**
 * Interactive DOM/SVG Graph Explorer for boards, keys, notes, pages, and
 * cross-app links (`issue:KEY`, `page:ID`, `note:ID`, etc.).
 *
 * Exports pure graph helpers for Node tests alongside `createGraphExplorer`
 * for mounting in `player.mjs` or any web surface.
 */

import { attachAutoHints } from "./auto-hints.mjs";

const SUBJECT_KINDS = [
  ["id.issue-board/v1:issue:", "issue-board", "issue"],
  ["id.jira/v1:issue:", "issue-board", "issue"],
  ["id.workspace-pages/v1:page:", "workspace-pages", "page"],
  ["id.notion/v1:page:", "workspace-pages", "page"],
  ["id.vault/v1:note:", "vault", "note"],
  ["id.obsidian/v1:note:", "vault", "note"],
  ["id.bookmarks/v1:bookmark:", "bookmarks", "bookmark"],
  ["id.checklist/v1:item:", "checklist", "item"],
  ["id.todo/v1:task:", "todo", "task"],
  ["id.notebook/v1:cell:", "notebook", "cell"],
  ["id.qotd/v1:quote:", "qotd", "quote"],
  ["id.forums/v1:thread:", "forums", "thread"],
  ["id.phpbb/v1:thread:", "forums", "thread"],
  ["id.microblog/v1:post:", "microblog", "post"],
  ["id.irc/v1:message:", "irc", "message"],
  ["id.contacts/v1:contact:", "contacts", "contact"],
  ["id.cal-personal/v1:event:", "cal-personal", "event"],
  ["id.timers/v1:timer:", "timers", "timer"],
  ["id.sticky-didit/v1:sticky:", "sticky-didit", "sticky"],
  ["id.paste-vault/v1:paste:", "paste-vault", "paste"],
  ["id.atlas-notes/v1:note:", "atlas-notes", "atlas-note"],
  ["id.meeting-planner/v1:meeting:", "meeting-planner", "meeting"],
];

const KIND_COLORS = {
  issue: "#f59e0b",
  page: "#38bdf8",
  note: "#a78bfa",
  bookmark: "#34d399",
  item: "#fb7185",
  task: "#fb7185",
  cell: "#60a5fa",
  quote: "#fbbf24",
  thread: "#2dd4bf",
  post: "#c084fc",
  "atlas-note": "#818cf8",
  meeting: "#4ade80",
  unknown: "#94a3b8",
};

/**
 * Canonicalize a graph subject URI into `{ ref, app, kind, id }`.
 */
export function parseSubjectRef(subject) {
  const s = String(subject || "");
  for (const [prefix, app, kind] of SUBJECT_KINDS) {
    if (s.startsWith(prefix)) {
      const id = s.slice(prefix.length);
      return { ref: `${kind}:${id}`, app, kind, id };
    }
  }
  const colon = s.indexOf(":");
  if (colon > 0) {
    const kind = s.slice(0, colon);
    const id = s.slice(colon + 1);
    return { ref: s, app: kind, kind, id };
  }
  return { ref: s, app: "unknown", kind: "unknown", id: s };
}

/**
 * Parse `subject<TAB>predicate<TAB>json` triple lines into `{ nodes, edges }`.
 * Handles cross-app `links_to`, `blocks`, and `cross_ref` edges cleanly.
 */
export function parseGraphTriples(text) {
  const nodeMap = new Map();
  const edges = [];
  const edgeSeen = new Set();

  const ensureNode = (rawId, defaults = {}) => {
    const parsed = parseSubjectRef(rawId);
    const key = parsed.ref;
    if (!nodeMap.has(key)) {
      nodeMap.set(key, {
        id: key,
        subject: rawId,
        app: defaults.app || parsed.app,
        kind: defaults.kind || parsed.kind,
        label: defaults.label || parsed.id || key,
        meta: {},
      });
    }
    return nodeMap.get(key);
  };

  const lines = String(text || "").split(/\r?\n/);
  for (const raw of lines) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const parts = line.split("\t");
    if (parts.length < 3) continue;
    const [subject, predicate, objRaw] = parts;
    let value;
    try {
      value = JSON.parse(objRaw);
    } catch {
      value = objRaw;
    }

    const src = ensureNode(subject);
    if (predicate === "title" && typeof value === "string" && value.trim()) {
      src.label = value.trim();
    } else if (
      predicate === "status" ||
      predicate === "ref" ||
      predicate === "kind"
    ) {
      if (typeof value === "string") src.meta[predicate] = value;
    } else if (
      predicate === "links_to" ||
      predicate === "blocks" ||
      predicate === "depends_on" ||
      predicate === "cross_ref" ||
      predicate === "tagged"
    ) {
      if (typeof value === "string" && value.trim()) {
        const tgt = ensureNode(value.trim());
        const edgeKey = `${src.id}|${predicate}|${tgt.id}`;
        if (!edgeSeen.has(edgeKey)) {
          edgeSeen.add(edgeKey);
          edges.push({ from: src.id, to: tgt.id, rel: predicate });
        }
      }
    }
  }

  return {
    nodes: Array.from(nodeMap.values()),
    edges,
  };
}

/**
 * Filter a `{ nodes, edges }` graph by `app`, `kind`, and substring `query`.
 */
export function filterGraph(graph, { app = "", kind = "", query = "" } = {}) {
  const q = String(query || "").trim().toLowerCase();
  const nodes = (Array.isArray(graph?.nodes) ? graph.nodes : []).filter((n) => {
    if (!n || typeof n !== "object") return false;
    if (app && app !== "all" && n.app !== app) return false;
    if (kind && kind !== "all" && n.kind !== kind) return false;
    if (q) {
      const hay = `${n.id ?? ""} ${n.label ?? ""} ${n.app ?? ""} ${n.kind ?? ""}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
  const allowed = new Set(nodes.map((n) => n.id));
  const edges = (Array.isArray(graph?.edges) ? graph.edges : []).filter(
    (e) => e && typeof e === "object" && allowed.has(e.from) && allowed.has(e.to),
  );
  return { nodes, edges };
}

/**
 * Return `{ node, incoming, outgoing }` for a selected node ID.
 */
export function selectNodeNeighborhood(graph, nodeId) {
  const node = (Array.isArray(graph?.nodes) ? graph.nodes : []).find((n) => n && typeof n === "object" && n.id === nodeId) || null;
  if (!node) return { node: null, incoming: [], outgoing: [] };
  const rawEdges = Array.isArray(graph?.edges) ? graph.edges : [];
  const incoming = rawEdges.filter((e) => e && typeof e === "object" && e.to === nodeId);
  const outgoing = rawEdges.filter((e) => e && typeof e === "object" && e.from === nodeId);
  return { node, incoming, outgoing };
}

/**
 * Compute deterministic circular/ring SVG layout coordinates for nodes.
 */
export function computeGraphLayout(nodes, width = 640, height = 360) {
  const positions = new Map();
  const list = Array.isArray(nodes) ? nodes.filter((n) => n && typeof n === "object") : [];
  const cx = width / 2;
  const cy = height / 2;
  const rx = Math.max(80, width * 0.36);
  const ry = Math.max(60, height * 0.34);
  const count = list.length;
  if (count === 0) return positions;
  if (count === 1) {
    positions.set(list[0].id, { x: cx, y: cy });
    return positions;
  }
  for (let i = 0; i < count; i++) {
    const angle = (Math.PI * 2 * i) / count - Math.PI / 2;
    positions.set(list[i].id, {
      x: Math.round(cx + Math.cos(angle) * rx),
      y: Math.round(cy + Math.sin(angle) * ry),
    });
  }
  return positions;
}

/**
 * Mount the interactive Graph Explorer UI inside `container`.
 *
 * @param {HTMLElement} container
 * @param {object} [options]
 * @param {{nodes: Array, edges: Array}} [options.graph]
 * @param {(node: object) => void} [options.onJump]
 * @param {() => void} [options.onClose]
 */
export function createGraphExplorer(container, options = {}) {
  const doc = container.ownerDocument || document;
  let graph = options.graph || { nodes: [], edges: [] };
  let activeKind = "all";
  let query = "";
  let selectedId = null;

  const root = doc.createElement("div");
  root.className = "id-graph-explorer";
  root.setAttribute("role", "region");
  root.setAttribute("aria-label", "Graph Explorer");

  const toolbar = doc.createElement("div");
  toolbar.className = "id-ge-toolbar";

  const title = doc.createElement("span");
  title.className = "id-ge-title";
  title.textContent = "Graph Explorer";
  toolbar.appendChild(title);

  const searchInput = doc.createElement("input");
  searchInput.type = "search";
  searchInput.className = "id-ge-search";
  searchInput.placeholder = "Filter nodes, keys, refs…";
  searchInput.setAttribute("aria-label", "Filter graph nodes");
  toolbar.appendChild(searchInput);

  const kindBar = doc.createElement("div");
  kindBar.className = "id-ge-kinds";
  const kindButtons = new Map();
  function syncKindButtons() {
    const discovered = new Set();
    for (const n of graph?.nodes || []) {
      if (n?.kind && typeof n.kind === "string") discovered.add(n.kind);
    }
    const kinds = discovered.size
      ? ["all", ...Array.from(discovered).sort()]
      : ["all", "issue", "page", "note", "bookmark"];
    if (activeKind !== "all" && !discovered.has(activeKind)) {
      activeKind = "all";
    }
    while (kindBar.firstChild) kindBar.removeChild(kindBar.firstChild);
    kindButtons.clear();
    for (const k of kinds) {
      const btn = doc.createElement("button");
      btn.type = "button";
      btn.className = "id-ge-kind-btn";
      btn.textContent = k;
      btn.addEventListener("click", () => {
        activeKind = k;
        render();
      });
      kindButtons.set(k, btn);
      kindBar.appendChild(btn);
    }
  }
  syncKindButtons();
  toolbar.appendChild(kindBar);

  if (typeof options.onClose === "function") {
    const closeBtn = doc.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "id-ge-close";
    closeBtn.textContent = "×";
    closeBtn.setAttribute("aria-label", "Close Graph Explorer");
    closeBtn.addEventListener("click", () => options.onClose());
    toolbar.appendChild(closeBtn);
  }
  root.appendChild(toolbar);

  const body = doc.createElement("div");
  body.className = "id-ge-body";

  const svgNS = "http://www.w3.org/2000/svg";
  const svg = doc.createElementNS(svgNS, "svg");
  svg.setAttribute("class", "id-ge-canvas");
  svg.setAttribute("viewBox", "0 0 640 360");
  body.appendChild(svg);

  const inspector = doc.createElement("div");
  inspector.className = "id-ge-inspector";
  body.appendChild(inspector);

  root.appendChild(body);
  container.appendChild(root);

  searchInput.addEventListener("input", () => {
    query = searchInput.value;
    render();
  });

  const searchHints =
    typeof options.attachHints === "function"
      ? options.attachHints(searchInput)
      : attachAutoHints(searchInput, {
          fetchHints: () => {
            const localNodes = (graph?.nodes || []).map((n) => ({
              ref: n.id,
              label: n.label || n.id,
              source: "graph",
              detail: n.app || n.kind || "",
            }));
            if (typeof options.fetchHints === "function") {
              const extra = options.fetchHints();
              if (Array.isArray(extra)) return [...localNodes, ...extra];
            }
            return localNodes;
          },
          useGraphClient: Boolean(options.useGraphClient),
          graphClientOptions: options.graphClientOptions,
        });

  function render() {
    for (const [k, btn] of kindButtons.entries()) {
      btn.classList.toggle("active", k === activeKind);
    }

    const filtered = filterGraph(graph, { kind: activeKind, query });
    while (svg.firstChild) svg.removeChild(svg.firstChild);

    if (filtered.nodes.length === 0) {
      const empty = doc.createElementNS(svgNS, "text");
      empty.setAttribute("x", "320");
      empty.setAttribute("y", "180");
      empty.setAttribute("text-anchor", "middle");
      empty.setAttribute("class", "id-ge-empty");
      empty.textContent = "No matching graph nodes";
      svg.appendChild(empty);
      renderInspector(null);
      return;
    }

    const positions = computeGraphLayout(filtered.nodes, 640, 360);

    for (const edge of filtered.edges) {
      const p1 = positions.get(edge.from);
      const p2 = positions.get(edge.to);
      if (!p1 || !p2) continue;
      const line = doc.createElementNS(svgNS, "line");
      line.setAttribute("x1", String(p1.x));
      line.setAttribute("y1", String(p1.y));
      line.setAttribute("x2", String(p2.x));
      line.setAttribute("y2", String(p2.y));
      line.setAttribute(
        "class",
        selectedId && (edge.from === selectedId || edge.to === selectedId)
          ? "id-ge-edge active"
          : "id-ge-edge",
      );
      svg.appendChild(line);

      const lbl = doc.createElementNS(svgNS, "text");
      lbl.setAttribute("x", String(Math.round((p1.x + p2.x) / 2)));
      lbl.setAttribute("y", String(Math.round((p1.y + p2.y) / 2) - 4));
      lbl.setAttribute("text-anchor", "middle");
      lbl.setAttribute("class", "id-ge-edge-label");
      lbl.textContent = edge.rel;
      svg.appendChild(lbl);
    }

    for (const node of filtered.nodes) {
      const pos = positions.get(node.id);
      const g = doc.createElementNS(svgNS, "g");
      g.setAttribute(
        "class",
        node.id === selectedId ? "id-ge-node selected" : "id-ge-node",
      );
      g.setAttribute("transform", `translate(${pos.x},${pos.y})`);
      g.style.cursor = "pointer";

      const circle = doc.createElementNS(svgNS, "circle");
      circle.setAttribute("r", node.id === selectedId ? "16" : "13");
      circle.setAttribute(
        "fill",
        KIND_COLORS[node.kind] || KIND_COLORS.unknown,
      );
      g.appendChild(circle);

      const text = doc.createElementNS(svgNS, "text");
      text.setAttribute("y", "28");
      text.setAttribute("text-anchor", "middle");
      text.setAttribute("class", "id-ge-node-label");
      text.textContent = String(node.label ?? node.id ?? "").slice(0, 22);
      g.appendChild(text);

      g.addEventListener("click", () => {
        selectedId = node.id;
        render();
      });
      svg.appendChild(g);
    }

    renderInspector(selectedId);
  }

  function renderInspector(nodeId) {
    while (inspector.firstChild) inspector.removeChild(inspector.firstChild);
    const { node, incoming, outgoing } = selectNodeNeighborhood(graph, nodeId);
    if (!node) {
      const hint = doc.createElement("p");
      hint.className = "id-ge-hint";
      hint.textContent = "Click any node to inspect links & jump to target.";
      inspector.appendChild(hint);
      return;
    }

    const head = doc.createElement("div");
    head.className = "id-ge-ins-head";
    head.textContent = `${node.label} (${node.id})`;
    inspector.appendChild(head);

    if (typeof options.onJump === "function") {
      const jump = doc.createElement("button");
      jump.type = "button";
      jump.className = "id-ge-jump-btn";
      jump.textContent = `Open [[${node.id}]]`;
      jump.addEventListener("click", () => options.onJump(node));
      inspector.appendChild(jump);
    }

    const makeList = (heading, items, key) => {
      if (items.length === 0) return;
      const h = doc.createElement("div");
      h.className = "id-ge-ins-sub";
      h.textContent = heading;
      inspector.appendChild(h);
      for (const e of items) {
        const b = doc.createElement("button");
        b.type = "button";
        b.className = "id-ge-rel-btn";
        b.textContent = `${e.rel} -> [[${e[key]}]]`;
        b.addEventListener("click", () => {
          selectedId = e[key];
          render();
        });
        inspector.appendChild(b);
      }
    };

    makeList("Outgoing links", outgoing, "to");
    makeList("Incoming backlinks", incoming, "from");
  }

  render();

  return {
    setGraph(nextGraph) {
      graph = nextGraph || { nodes: [], edges: [] };
      syncKindButtons();
      render();
    },
    selectNode(nodeId) {
      selectedId = nodeId;
      render();
    },
    destroy() {
      searchHints?.destroy?.();
      if (root.parentNode) root.parentNode.removeChild(root);
    },
  };
}
