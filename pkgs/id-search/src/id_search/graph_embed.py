"""Graph + embed integration.

Proposal (issue #37553):
- One node table is the join point. Every searchable thing (file, dir,
  app, user, classification, summary, trace) is a node with a stable id,
  content hash, sensitivity, and optional embedding (content-addressed:
  identical content shares one vector).
- Edges are cheap typed associations (contains, authored, classified_as,
  similar_to, played, links). Graph DB runs standalone locally: this
  module has zero network/Atlas dependency; persistence is caller-owned
  (SQLite/libSQL rows = nodes/edges/vectors).
- Query = seed both ways, merge RRF:
    vector seed -> nearest nodes -> graph expansion (bounded hops)
    graph seed  -> neighbors -> embedding rerank vs query vector
  Ubiquitous nodes (license attached everywhere) dampened by degree.
- Peer queries: envelope {query, clearance, budget{hops,results,ms},
  seen_ids} forwarded to peers; results merged RRF, deduped, clearance
  pre-filtered at every hop so private never surfaces/ranks/counts.
- Atlas is an optional venue/adapter: export nodes as Atlas documents,
  import Atlas hits as nodes. Nothing here requires it.
- Cost: embed once per content hash; edges/metadata local; vector scan
  local (DiskANN index when hosted); network only for peer fan-out,
  bounded by budget + seen_ids to stop loops.
"""
from __future__ import annotations
import hashlib, math, time
from dataclasses import dataclass, field

SENS = {"public": 0, "internal": 1, "private": 2, "sensitive": 3, "secret": 4}

@dataclass
class Node:
    id: str
    kind: str
    title: str = ""
    content_hash: str = ""
    sensitivity: str = "public"
    vector: list[float] | None = None
    meta: dict = field(default_factory=dict)

@dataclass
class Edge:
    src: str; dst: str; rel: str; weight: float = 1.0

def content_id(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()

def _cos(a, b):
    d = sum(x*y for x, y in zip(a, b))
    na = math.sqrt(sum(x*x for x in a)); nb = math.sqrt(sum(y*y for y in b))
    return d / (na * nb) if na and nb else 0.0

class GraphEmbed:
    """Standalone local graph+vector store."""
    def __init__(self):
        self.nodes: dict[str, Node] = {}
        self.edges: list[Edge] = []
        self._adj: dict[str, list[Edge]] = {}
        self._vectors: dict[str, list[float]] = {}  # content_hash -> vector (embed once)

    def add_node(self, node: Node) -> Node:
        if node.content_hash and node.vector:
            self._vectors.setdefault(node.content_hash, node.vector)
        if node.content_hash and not node.vector:
            node.vector = self._vectors.get(node.content_hash)  # reuse, no re-embed
        self.nodes[node.id] = node
        return node

    def add_edge(self, src, dst, rel, weight=1.0):
        e = Edge(src, dst, rel, weight)
        self.edges.append(e)
        self._adj.setdefault(src, []).append(e)
        self._adj.setdefault(dst, []).append(Edge(dst, src, rel + ":rev", weight))
        return e

    def degree(self, nid): return len(self._adj.get(nid, []))

    def _visible(self, node, clearance):
        return SENS.get(node.sensitivity, 0) <= SENS.get(clearance, 0)

    def vector_search(self, qvec, clearance="public", limit=20):
        hits = [(n.id, _cos(qvec, n.vector)) for n in self.nodes.values()
                if n.vector and self._visible(n, clearance)]
        return sorted(hits, key=lambda x: -x[1])[:limit]

    def expand(self, seed_ids, clearance="public", hops=1, limit=50):
        seen, frontier, out = set(seed_ids), list(seed_ids), []
        for _ in range(hops):
            nxt = []
            for nid in frontier:
                for e in self._adj.get(nid, []):
                    if e.dst in seen: continue
                    node = self.nodes.get(e.dst)
                    if not node or not self._visible(node, clearance): continue
                    seen.add(e.dst); nxt.append(e.dst)
                    damp = 1.0 / (1.0 + math.log1p(self.degree(e.dst)))  # ubiquitous dampening
                    out.append((e.dst, e.weight * damp))
            frontier = nxt
        return sorted(out, key=lambda x: -x[1])[:limit]

    def hybrid(self, qvec=None, seed_ids=(), clearance="public", hops=1, limit=20):
        """RRF merge vector + graph-expansion rankings."""
        rankings = []
        if qvec:
            rankings.append([i for i, _ in self.vector_search(qvec, clearance, limit * 2)])
        seeds = list(seed_ids) or (rankings[0][:5] if rankings else [])
        if seeds:
            rankings.append([i for i, _ in self.expand(seeds, clearance, hops, limit * 2)])
        scores: dict[str, float] = {}
        for ranking in rankings:
            for rank, nid in enumerate(ranking):
                scores[nid] = scores.get(nid, 0.0) + 1.0 / (10 + rank + 1)
        return sorted(scores.items(), key=lambda x: -x[1])[:limit]

    # --- peer protocol ---
    def peer_query(self, envelope: dict) -> dict:
        """Answer a peer envelope locally; caller forwards to other peers."""
        budget = envelope.get("budget", {})
        t0 = time.monotonic()
        hits = self.hybrid(envelope.get("qvec"), envelope.get("seed_ids", ()),
                           envelope.get("clearance", "public"),
                           hops=min(budget.get("hops", 1), 3),
                           limit=min(budget.get("results", 20), 100))
        seen = set(envelope.get("seen_ids", []))
        hits = [(i, s) for i, s in hits if i not in seen]
        return {"hits": [{"id": i, "score": s, "kind": self.nodes[i].kind,
                          "title": self.nodes[i].title} for i, s in hits],
                "seen_ids": sorted(seen | {i for i, _ in hits}),
                "ms": round((time.monotonic() - t0) * 1000, 2)}

    @staticmethod
    def merge_peer_results(results: list[dict], limit=20):
        scores: dict[str, float] = {}; meta = {}
        for r in results:
            for rank, h in enumerate(r.get("hits", [])):
                scores[h["id"]] = scores.get(h["id"], 0.0) + 1.0 / (10 + rank + 1)
                meta[h["id"]] = h
        return [{**meta[i], "score": s} for i, s in
                sorted(scores.items(), key=lambda x: -x[1])[:limit]]

    # --- Atlas adapter (optional) ---
    def export_atlas_docs(self, clearance="public"):
        return [{"id": n.id, "kind": n.kind, "title": n.title,
                 "content_hash": n.content_hash, "sensitivity": n.sensitivity}
                for n in self.nodes.values() if self._visible(n, clearance)]

    def import_atlas_hits(self, hits):
        for h in hits:
            if h["id"] not in self.nodes:
                self.add_node(Node(h["id"], h.get("kind", "doc"), h.get("title", ""),
                                   sensitivity=h.get("sensitivity", "public")))
