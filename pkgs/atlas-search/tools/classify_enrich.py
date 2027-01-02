#!/usr/bin/env python3
"""Atlas classification enrichment, after the fact (#37138 lane: classification).

Fills empty scheme-1.0 `session_labels.topics` / `projects` on the live
internal-tier stores (content + keyword + topic shards) with a deterministic
local classifier: one-vs-rest multinomial naive Bayes trained on the corpus's
own already-labelled sessions (title + source path + client/kind + first
messages). No hosted model is called, so no record text leaves the machine,
no GCP/Workers-AI spend occurs, and secret-tier stores are never touched
(only `atlas-core-internal-*` databases are enumerated or written).

Rules enforced in code:
- Only empty topics/projects are filled; existing labels, kind and
  sensitivity are never modified (sensitivity is never lowered).
- A label is written only when its posterior clears --threshold; sessions
  with no label above threshold stay empty and are counted as remaining.
- Writes are guarded (`WHERE topics IN ('','[]')`) so reruns are idempotent
  and a concurrent labeller's value is never overwritten.
- Every write stamps confidence JSON with method/model/threshold and the
  per-field confidence, preserving the other confidence fields.
- Dry-run by default; --execute performs the guarded updates on every
  internal store that holds the session (content, keyword, shards).
- Secrets are fetched by name only (Bitwarden Secrets Manager via bws);
  values are never printed or logged.

Usage:
  classify_enrich.py [--execute] [--train-size 4000] [--project-batch 1500]
                     [--threshold 0.60] [--report PATH] [--predictions PATH]
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import sys
import urllib.request
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

METHOD = "classify-enrich-nb-v1"
ORG = "dezren39"
CONTENT_DB = "atlas-core-internal-content"
# Secret names only; values resolved at runtime, never logged.
SECRET_CONTENT = "turso.atlas-core-internal-content-token"
SECRET_INTERNAL = "turso.atlas-core-internal-token"
SECRET_PLATFORM = "turso.platform-api-token-atlas-search"
STOP = set(
    "the a an and or of to in for on with is are was were be been this that it "
    "as at by from you your i we they he she them his her its our their my me "
    "do does did have has had will would can could should not no yes if then "
    "than so such into about over after before when where which who what how "
    "all any each other some more most also just like using use used via per".split()
)
TOKEN_RE = re.compile(r"[a-z][a-z0-9_+-]{1,30}")


def tokenize(text: str) -> list[str]:
    return [t for t in TOKEN_RE.findall((text or "").lower()) if t not in STOP]


def doc_tokens(row: dict) -> list[str]:
    parts = [
        row.get("title") or "",
        (row.get("source_path") or "").replace("/", " ").replace("-", " "),
        f"client_{row.get('client') or ''}",
        f"kind_{row.get('kind') or ''}",
        (row.get("text") or "")[:3000],
    ]
    # Title/path/client/kind are stronger signals than body text: repeat them.
    head = tokenize(" ".join(parts[:4]))
    return head * 3 + tokenize(parts[4])


class MultiLabelNB:
    """One-vs-rest multinomial NB over a closed label vocabulary."""

    def __init__(self, alpha: float = 0.1):
        self.alpha = alpha
        self.labels: list[str] = []
        self.log_prior: dict[str, float] = {}
        self.log_like: dict[str, dict[str, float]] = {}
        self.log_like_neg: dict[str, dict[str, float]] = {}
        self.default: dict[str, float] = {}
        self.default_neg: dict[str, float] = {}

    def fit(self, docs: list[list[str]], label_sets: list[list[str]]):
        self.labels = sorted({lab for labs in label_sets for lab in labs})
        vocab = Counter(t for doc in docs for t in doc)
        # Drop hapax tokens: noise, and keeps the model small/deterministic.
        keep = {t for t, c in vocab.items() if c >= 3}
        n = len(docs)
        for lab in self.labels:
            pos = Counter()
            neg = Counter()
            n_pos = 0
            for doc, labs in zip(docs, label_sets):
                if lab in labs:
                    n_pos += 1
                    pos.update(t for t in doc if t in keep)
                else:
                    neg.update(t for t in doc if t in keep)
            self.log_prior[lab] = math.log((n_pos + 1) / (n + 2))
            v = max(len(keep), 1)
            tot_p = sum(pos.values()) + self.alpha * v
            tot_n = sum(neg.values()) + self.alpha * v
            self.log_like[lab] = {
                t: math.log((c + self.alpha) / tot_p) for t, c in pos.items()
            }
            self.log_like_neg[lab] = {
                t: math.log((c + self.alpha) / tot_n) for t, c in neg.items()
            }
            self.default[lab] = math.log(self.alpha / tot_p)
            self.default_neg[lab] = math.log(self.alpha / tot_n)
        return self

    def predict_proba(self, doc: list[str]) -> dict[str, float]:
        counts = Counter(doc)
        out = {}
        for lab in self.labels:
            lp = self.log_prior[lab]
            ln = math.log1p(-math.exp(lp)) if lp < 0 else -30.0
            ll, lln = self.log_like[lab], self.log_like_neg[lab]
            dp, dn = self.default[lab], self.default_neg[lab]
            for tok, c in counts.items():
                lp += c * ll.get(tok, dp)
                ln += c * lln.get(tok, dn)
            out[lab] = 1.0 / (1.0 + math.exp(max(-30.0, min(30.0, ln - lp))))
        return out

    def predict(self, doc: list[str], threshold: float, max_labels: int = 3):
        probs = self.predict_proba(doc)
        ranked = sorted(probs.items(), key=lambda kv: -kv[1])
        chosen = [(lab, p) for lab, p in ranked if p >= threshold][:max_labels]
        return chosen, ranked


def parse_labels(raw) -> list[str]:
    try:
        val = json.loads(raw or "[]")
        return [str(x) for x in val] if isinstance(val, list) else []
    except (ValueError, TypeError):
        return []


def evaluate(model: MultiLabelNB, rows: list[dict], field: str, threshold: float):
    """Agreement with existing labels on held-out rows (not ground truth)."""
    n = top1 = any_overlap = exact = predicted = 0
    for row in rows:
        truth = parse_labels(row.get(field))
        if not truth:
            continue
        chosen, ranked = model.predict(doc_tokens(row), threshold)
        pred = [lab for lab, _ in chosen]
        n += 1
        predicted += bool(pred)
        top1 += bool(ranked and ranked[0][0] in truth)
        any_overlap += bool(set(pred) & set(truth))
        exact += set(pred) == set(truth)
    if not n:
        return {"n": 0}
    return {
        "n": n,
        "coverage_predicted": round(predicted / n, 4),
        "top1_in_truth": round(top1 / n, 4),
        "any_overlap": round(any_overlap / n, 4),
        "exact_set": round(exact / n, 4),
    }


# ---------------------------------------------------------------- Turso I/O
def secret_by_name(name: str) -> str:
    out = subprocess.run(
        ["bash", "-c", 'source ~/tools/bws-env.sh >/dev/null 2>&1; printf %s "$BWS_ACCESS_TOKEN"'],
        capture_output=True, text=True, timeout=30,
    )
    access = out.stdout.strip()
    if not access:
        raise RuntimeError("bws access token unavailable (~/tools/bws-env.sh)")
    env = {**os.environ, "BWS_ACCESS_TOKEN": access}
    bws = str(Path.home() / "tools/bin/bws")
    items = json.loads(subprocess.run(
        [bws, "secret", "list", "-o", "json"], capture_output=True, text=True,
        env=env, timeout=60, check=True).stdout)
    sid = next(i["id"] for i in items if i.get("key") == name)
    got = json.loads(subprocess.run(
        [bws, "secret", "get", sid, "-o", "json"], capture_output=True,
        text=True, env=env, timeout=60, check=True).stdout)
    return (got[0] if isinstance(got, list) else got)["value"]


def turso(host: str, token: str, stmts: list[tuple[str, list]]):
    reqs = []
    for sql, args in stmts:
        enc = []
        for v in args:
            if v is None:
                enc.append({"type": "null"})
            elif isinstance(v, int):
                enc.append({"type": "integer", "value": str(v)})
            else:
                enc.append({"type": "text", "value": str(v)})
        reqs.append({"type": "execute", "stmt": {"sql": sql, "args": enc}})
    reqs.append({"type": "close"})
    req = urllib.request.Request(
        f"https://{host}/v2/pipeline", data=json.dumps({"requests": reqs}).encode(),
        headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=180) as resp:
        payload = json.load(resp)
    out = []
    for res in payload["results"]:
        if res["type"] == "error":
            raise RuntimeError(str(res["error"])[:300])
        if res["type"] != "ok" or res["response"]["type"] != "execute":
            continue
        result = res["response"]["result"]
        cols = [c["name"] for c in result["cols"]]
        rows = []
        for row in result["rows"]:
            vals = []
            for cell in row:
                if cell["type"] == "null":
                    vals.append(None)
                elif cell["type"] == "integer":
                    vals.append(int(cell["value"]))
                else:
                    vals.append(cell.get("value"))
            rows.append(dict(zip(cols, vals)))
        out.append({"rows": rows, "affected": result.get("affected_row_count") or 0})
    return out


def host_for(db: str) -> str:
    return f"{db}-{ORG}.aws-us-east-1.turso.io"


def list_internal_dbs(platform_token: str) -> list[str]:
    req = urllib.request.Request(
        f"https://api.turso.tech/v1/organizations/{ORG}/databases",
        headers={"Authorization": f"Bearer {platform_token}"})
    with urllib.request.urlopen(req, timeout=60) as resp:
        data = json.load(resp)
    names = []
    for db in data.get("databases", []):
        name = db.get("Name") or db.get("name") or ""
        # Internal tier only: secret-tier stores are never enumerated for use.
        if name.startswith("atlas-core-internal-"):
            names.append(name)
    return sorted(names)


def add_first_messages(query, rows: list[dict]) -> None:
    texts: dict[str, str] = {}
    ids = [r["id"] for r in rows]
    for i in range(0, len(ids), 500):
        chunk = ids[i:i + 500]
        ph = ",".join("?" * len(chunk))
        for m in query(
            f"SELECT session_id, substr(text,1,1500) t FROM messages "
            f"WHERE seq<=1 AND session_id IN ({ph})", chunk):
            sid = m["session_id"]
            texts[sid] = (texts.get(sid, "") + " " + (m["t"] or ""))[:3000]
    for r in rows:
        r["text"] = texts.get(r["id"], "")


def stamp_confidence(raw, field: str, prob: float) -> str:
    try:
        conf = json.loads(raw or "{}")
        if not isinstance(conf, dict):
            conf = {}
    except ValueError:
        conf = {}
    conf[field] = "high" if prob >= 0.9 else "med" if prob >= 0.75 else "low"
    conf["enrichment"] = {
        "method": METHOD,
        "field": field,
        "posterior": round(prob, 4),
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
    }
    return json.dumps(conf)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--execute", action="store_true", help="perform guarded writes")
    ap.add_argument("--train-size", type=int, default=4000)
    ap.add_argument("--project-batch", type=int, default=1500)
    ap.add_argument("--threshold", type=float, default=0.60)
    ap.add_argument("--holdout", type=int, default=800)
    ap.add_argument("--report", default="")
    ap.add_argument("--predictions", default="")
    args = ap.parse_args(argv)

    content_token = secret_by_name(SECRET_CONTENT)
    host = host_for(CONTENT_DB)

    def query(sql, params=()):
        return turso(host, content_token, [(sql, list(params))])[0]["rows"]

    census = query(
        "SELECT (SELECT count(*) FROM sessions) sessions, "
        "(SELECT count(*) FROM session_labels) labels, "
        "sum(topics IN ('','[]') OR topics IS NULL) topics_empty, "
        "sum(projects IN ('','[]') OR projects IS NULL) projects_empty "
        "FROM session_labels")[0]
    train = query(
        "SELECT s.id,s.client,s.title,s.source_path,l.kind,l.topics,l.projects "
        "FROM sessions s JOIN session_labels l ON l.session_id=s.id "
        f"WHERE l.topics NOT IN ('','[]') ORDER BY random() LIMIT {int(args.train_size)}")
    gap_topics = query(
        "SELECT s.id,s.client,s.title,s.source_path,l.kind,l.topics,l.projects,l.confidence "
        "FROM sessions s JOIN session_labels l ON l.session_id=s.id "
        "WHERE l.topics IN ('','[]') OR l.topics IS NULL")
    gap_projects = query(
        "SELECT s.id,s.client,s.title,s.source_path,l.kind,l.topics,l.projects,l.confidence "
        "FROM sessions s JOIN session_labels l ON l.session_id=s.id "
        "WHERE (l.projects IN ('','[]') OR l.projects IS NULL) "
        "AND l.topics NOT IN ('','[]') ORDER BY s.created_at "
        f"LIMIT {int(args.project_batch)}")
    batch = gap_topics + gap_projects
    add_first_messages(query, train)
    add_first_messages(query, batch)

    holdout, fit_rows = train[:args.holdout], train[args.holdout:]
    models = {}
    evals = {}
    for field in ("topics", "projects"):
        rows = [r for r in fit_rows if parse_labels(r.get(field))]
        model = MultiLabelNB().fit(
            [doc_tokens(r) for r in rows], [parse_labels(r[field]) for r in rows])
        models[field] = model
        evals[field] = evaluate(model, holdout, field, args.threshold)

    predictions = []
    for row in batch:
        for field in ("topics", "projects"):
            if parse_labels(row.get(field)):
                continue
            chosen, ranked = models[field].predict(doc_tokens(row), args.threshold)
            predictions.append({
                "session_id": row["id"], "field": field,
                "labels": [lab for lab, _ in chosen],
                "posterior": round(chosen[0][1], 4) if chosen else (
                    round(ranked[0][1], 4) if ranked else 0.0),
                "top": ranked[0][0] if ranked else None,
                "confidence_before": row.get("confidence"),
            })
    filled = [p for p in predictions if p["labels"]]
    report = {
        "method": METHOD, "executed": bool(args.execute),
        "threshold": args.threshold, "census_before": census,
        "train_rows": len(fit_rows), "holdout_eval": evals,
        "batch_sessions": len(batch),
        "batch_topics_empty": len(gap_topics),
        "batch_projects_empty": len(gap_projects) + sum(
            1 for r in gap_topics if not parse_labels(r.get("projects"))),
        "predictions_filled": len(filled),
        "predictions_below_threshold": len(predictions) - len(filled),
        "filled_by_field": dict(Counter(p["field"] for p in filled)),
        "label_distribution": dict(Counter(
            lab for p in filled for lab in p["labels"])),
        "spend_usd": 0.0, "provider": "deterministic-local (no hosted model)",
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
    }

    if args.execute and filled:
        dbs = list_internal_dbs(secret_by_name(SECRET_PLATFORM))
        # Content first, then keyword + shards; every store guarded + idempotent.
        ordered = [CONTENT_DB] + [d for d in dbs if d != CONTENT_DB]
        writes = {}
        for db in ordered:
            token_name = f"turso.{db}-token"
            try:
                token = secret_by_name(token_name)
            except Exception:
                token = secret_by_name(SECRET_INTERNAL)
            stmts = []
            for p in filled:
                field = p["field"]  # topics|projects, from fixed tuple above
                stmts.append((
                    f"UPDATE session_labels SET {field}=?, confidence=? "
                    f"WHERE session_id=? AND ({field} IN ('','[]') OR {field} IS NULL)",
                    [json.dumps(p["labels"]),
                     stamp_confidence(p["confidence_before"], field, p["posterior"]),
                     p["session_id"]]))
            affected = 0
            for i in range(0, len(stmts), 200):
                for res in turso(host_for(db), token, stmts[i:i + 200]):
                    affected += res["affected"]
            writes[db] = affected
        report["writes_by_store"] = writes
        report["census_after"] = query(
            "SELECT sum(topics IN ('','[]') OR topics IS NULL) topics_empty, "
            "sum(projects IN ('','[]') OR projects IS NULL) projects_empty "
            "FROM session_labels")[0]

    if args.predictions:
        Path(args.predictions).write_text(
            "".join(json.dumps(p) + "\n" for p in predictions))
    text = json.dumps(report, indent=2)
    if args.report:
        Path(args.report).write_text(text + "\n")
    print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
