"""Graph explorer + ID search over classifications/summaries/embeds (#37553).

Classifications and summaries are first-class graph nodes, linked:
  content -[has_summary]-> summary -[summarizes]-> content
  content -[classified_as]-> classification -[labels]-> label nodes
  summary -[prev_version]-> summary (old versions tracked, never deleted)
  summary/classification/content each carry embed refs (content-addressed).

Explorer + ID search read the same view: follow embeds (vector neighbors),
read summary/classification, walk links. When no current summary exists,
best-match stale summary is shown (highest similarity to current content,
marked stale with diff ref) instead of nothing.

Find-related: Atlas embed-related hits + nearby graph links, RRF merged,
provenance tagged per hit (atlas|graph|both).
"""
from __future__ import annotations
from .graph_embed import GraphEmbed, Node, _cos, SENS

class Explorer:
    def __init__(self, graph: GraphEmbed | None = None):
        self.g = graph or GraphEmbed()
        self.summary_history: dict[str, list[str]] = {}  # content_id -> [summary_ids old..new]

    # --- linking ---
    def add_content(self, cid, title="", content_hash="", sensitivity="public", vector=None, kind="file"):
        return self.g.add_node(Node(cid, kind, title, content_hash, sensitivity, vector))

    def add_summary(self, cid, summary_id, text, vector=None, sensitivity="public",
                    summarized_hash="", current=True):
        n = self.g.add_node(Node(summary_id, "summary", text[:120],
                                 summarized_hash, sensitivity, vector,
                                 {"text": text, "current": current,
                                  "summarized_hash": summarized_hash}))
        hist = self.summary_history.setdefault(cid, [])
        if hist and hist[-1] != summary_id:
            self.g.add_edge(summary_id, hist[-1], "prev_version")
            prev = self.g.nodes.get(hist[-1])
            if prev: prev.meta["current"] = False
        if summary_id not in hist: hist.append(summary_id)
        self.g.add_edge(cid, summary_id, "has_summary")
        self.g.add_edge(summary_id, cid, "summarizes")
        return n

    def add_classification(self, cid, classification_id, labels: dict,
                           vector=None, sensitivity="public"):
        n = self.g.add_node(Node(classification_id, "classification", "",
                                 "", sensitivity, vector, {"labels": dict(labels)}))
        self.g.add_edge(cid, classification_id, "classified_as")
        for k, v in labels.items():
            lid = f"label:{k}={v}"
            if lid not in self.g.nodes:
                self.g.add_node(Node(lid, "label", f"{k}={v}", sensitivity=sensitivity))
            self.g.add_edge(classification_id, lid, "labels")
        return n

    # --- reading (explorer + ID search share this) ---
    def _visible(self, n, clearance):
        return SENS.get(n.sensitivity, 0) <= SENS.get(clearance, 0)

    def view(self, cid, clearance="public"):
        """Node + summary (current or best stale) + classification + embed + links."""
        node = self.g.nodes.get(cid)
        if not node or not self._visible(node, clearance): return None
        return {"id": cid, "kind": node.kind, "title": node.title,
                "content_hash": node.content_hash,
                "has_embed": bool(node.vector),
                "summary": self.best_summary(cid, clearance),
                "classification": self.classification(cid, clearance),
                "links": self.links(cid, clearance)}

    def classification(self, cid, clearance="public"):
        for e in self.g._adj.get(cid, []):
            if e.rel == "classified_as":
                n = self.g.nodes.get(e.dst)
                if n and self._visible(n, clearance):
                    return {"id": n.id, "labels": n.meta.get("labels", {}),
                            "has_embed": bool(n.vector)}
        return None

    def best_summary(self, cid, clearance="public"):
        """Current summary if present; else best-match stale (embed similarity
        to content, else newest), marked stale with diff ref."""
        hist = [self.g.nodes[s] for s in self.summary_history.get(cid, [])
                if s in self.g.nodes and self._visible(self.g.nodes[s], clearance)]
        if not hist: return None
        content = self.g.nodes.get(cid)
        for s in reversed(hist):
            if s.meta.get("current"):
                return self._summary_view(s, stale=False)
        def score(s):
            if content and content.vector and s.vector:
                return _cos(content.vector, s.vector)
            return 0.0
        best = max(hist, key=lambda s: (score(s), hist.index(s)))
        return self._summary_view(best, stale=True,
                                  diff_from=best.meta.get("summarized_hash"))

    def _summary_view(self, s, stale, diff_from=None):
        return {"id": s.id, "text": s.meta.get("text", ""), "stale": stale,
                "diff_from": diff_from, "has_embed": bool(s.vector),
                "versions": len(self.summary_history.get(
                    next((c for c, h in self.summary_history.items() if s.id in h), ""), []))}

    def summary_versions(self, cid, clearance="public"):
        return [self._summary_view(self.g.nodes[s], stale=not self.g.nodes[s].meta.get("current"))
                for s in self.summary_history.get(cid, [])
                if s in self.g.nodes and self._visible(self.g.nodes[s], clearance)]

    def links(self, cid, clearance="public"):
        out = []
        for e in self.g._adj.get(cid, []):
            n = self.g.nodes.get(e.dst)
            if n and self._visible(n, clearance):
                out.append({"id": e.dst, "rel": e.rel, "kind": n.kind, "title": n.title})
        return out

    def follow_embed(self, cid, clearance="public", limit=20):
        """Vector neighbors of a node's embed (explorer 'follow embed')."""
        node = self.g.nodes.get(cid)
        if not node or not node.vector: return []
        return [{"id": i, "score": s, "kind": self.g.nodes[i].kind}
                for i, s in self.g.vector_search(node.vector, clearance, limit + 1)
                if i != cid][:limit]

    # --- find related: Atlas embed + nearby links ---
    def find_related(self, cid, clearance="public", limit=20, atlas_fn=None, hops=1):
        """atlas_fn(vector, limit) -> [(id, score)] embed-related from Atlas.
        Merged RRF with graph expansion; provenance per hit."""
        node = self.g.nodes.get(cid)
        if not node: return []
        rankings, prov = [], {}
        if atlas_fn and node.vector:
            hits = [i for i, _ in atlas_fn(node.vector, limit * 2) if i != cid]
            rankings.append(hits)
            for i in hits: prov.setdefault(i, set()).add("atlas")
        graph_hits = [i for i, _ in self.g.expand([cid], clearance, hops, limit * 2)]
        rankings.append(graph_hits)
        for i in graph_hits: prov.setdefault(i, set()).add("graph")
        if node.vector:
            vec_hits = [h["id"] for h in self.follow_embed(cid, clearance, limit * 2)]
            rankings.append(vec_hits)
            for i in vec_hits: prov.setdefault(i, set()).add("embed")
        scores: dict[str, float] = {}
        for ranking in rankings:
            for rank, nid in enumerate(ranking):
                scores[nid] = scores.get(nid, 0.0) + 1.0 / (10 + rank + 1)
        out = []
        for nid, s in sorted(scores.items(), key=lambda x: -x[1])[:limit]:
            n = self.g.nodes.get(nid)
            if n and not self._visible(n, clearance): continue
            out.append({"id": nid, "score": s, "kind": n.kind if n else "atlas",
                        "title": n.title if n else "",
                        "provenance": sorted(prov.get(nid, [])),
                        "summary": self.best_summary(nid, clearance) if n else None,
                        "classification": self.classification(nid, clearance) if n else None})
        return out
