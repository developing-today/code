"""Python mirror of web/search-core.js (same weights/formula; parity-tested
on shared vectors in tests/). Used server-side for pause/Enter queries and
in notebooks, so ranking is explainable identically on every surface."""

import bisect, math, re, time

WEIGHTS = {
    "catalog": 1.0,
    "history": 1.6,
    "neighbors": 0.9,
    "users": 0.8,
    "leaderboards": 0.7,
}


def tokenize(s):
    return re.findall(r"[a-z0-9]+", (s or "").lower())


class LocalIndex:
    def __init__(self):
        self.docs = {}
        self.postings = {}
        self._terms = None

    def add(self, doc):
        if doc["id"] in self.docs:
            self.remove(doc["id"])
        self.docs[doc["id"]] = doc
        for t in set(tokenize(doc["title"]) + tokenize(doc.get("desc", ""))):
            self.postings.setdefault(t, set()).add(doc["id"])
        self._terms = None

    def remove(self, doc_id):
        self.docs.pop(doc_id, None)
        for s in self.postings.values():
            s.discard(doc_id)
        self._terms = None

    def add_all(self, docs):
        for d in docs:
            self.add(d)

    def _prefix(self, q):
        if self._terms is None:
            self._terms = sorted(self.postings)
        i = bisect.bisect_left(self._terms, q)
        out = {}
        while i < len(self._terms) and self._terms[i].startswith(q):
            for doc_id in self.postings[self._terms[i]]:
                out[doc_id] = max(
                    out.get(doc_id, 0), 1.0 if self._terms[i] == q else 0.75
                )
            i += 1
        return out

    def search(self, query, limit=20, now_ms=None, seed_ids=()):
        qs = tokenize(query)
        if not qs:
            return []
        now_ms = now_ms if now_ms is not None else time.time() * 1000
        cand = {}
        for qi, q in enumerate(qs):
            for doc_id, s in self._prefix(q).items():
                cur = cand.setdefault(doc_id, [0.0, 0])
                if qi == 0 or cur[1] == qi:
                    cur[0] += s
                    cur[1] += 1
        seeds = set(seed_ids)
        results = []
        for doc_id, (total, matched) in cand.items():
            if matched < len(qs) or doc_id not in self.docs:
                continue
            d = self.docs[doc_id]
            text = total / len(qs)
            parts = {
                "text": text,
                "titleBoost": 0.5
                if d["title"].lower().startswith(query.strip().lower())
                else 0,
                "pop": math.log1p(d.get("popularity", 0)) / 10,
                "recency": math.exp(-(now_ms - d["ts"]) / (30 * 864e5))
                if d.get("ts")
                else 0,
                "neighbor": 1.0 if seeds & set(d.get("neighbors", [])) else 0,
                "board": 1 / math.sqrt(d["rank"]) if d.get("rank") else 0,
                "source": WEIGHTS.get(d.get("source"), 1.0),
            }
            score = (
                text
                + parts["titleBoost"]
                + 0.3 * parts["pop"]
                + 0.4 * parts["recency"]
                + 0.6 * parts["neighbor"]
                + 0.4 * parts["board"]
            ) * parts["source"]
            results.append({**d, "score": score, "parts": parts, "provenance": "local"})
        results.sort(key=lambda r: -r["score"])
        picked, rest, per = [], [], {}
        for r in results:
            per[r.get("source")] = per.get(r.get("source"), 0) + 1
            (picked if per[r.get("source")] <= 5 else rest).append(r)
        return (picked + rest)[:limit]


def merge_results(local, server, limit=20):
    by_id = {r["id"]: r for r in local}
    for s in server:
        by_id[s["id"]] = {
            **s,
            "provenance": "server",
            "score": max(s.get("score", 0), by_id.get(s["id"], {}).get("score", 0)),
        }
    return sorted(by_id.values(), key=lambda r: -r["score"])[:limit]
