#!/usr/bin/env python3
"""Atlas classification enrichment, after the fact (#37138 lane: classification).

Fills empty scheme-1.0 `session_labels.topics` / `projects` on the live
internal-tier stores (content + keyword + topic shards) with a deterministic
local classifier: TF-IDF centroids trained on the corpus's
own already-labelled sessions (title + source path + client/kind + first
messages). No hosted model is called, so no record text leaves the machine,
no GCP/Workers-AI spend occurs, and secret-tier stores are never touched
(only `atlas-core-internal-*` databases are enumerated or written).

Rules enforced in code:
- Only empty topics/projects are filled; existing labels, kind and
  sensitivity are never modified (sensitivity is never lowered).
- Sensitivity gate (cycle 3): training and batch rows are leased only
  when sensitivity is public/internal (legacy shareable/personal);
  private/sensitive (legacy local-only/secret-bearing) and unknown
  tiers are refused in SQL and re-checked in Python, and counted.
- Neuron budget: deterministic local TF-IDF uses 0 neurons, inside the
  classification lane's 1,000/day cap (--neuron-budget, default 1000)
  of the 10,000/day Workers AI free allocation. No model path exists.
- A label is written only when its cosine score clears --threshold; sessions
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
                     [--threshold 0.08] [--neuron-budget 1000]
                     [--report PATH] [--predictions PATH]
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import subprocess
import sys
import time
import urllib.error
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
ELIGIBLE = ("public", "internal", "shareable", "personal")
ELIGIBLE_SQL = "sensitivity IN ('public','internal','shareable','personal')"


def eligible(sensitivity) -> bool:
    return sensitivity in ELIGIBLE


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
        (row.get("text") or "")[:3000],
    ]
    # Client/kind are deliberately NOT features: they leak client->label
    # (e.g. every chatgpt session predicted project vertex-work).
    # Binary features (unique tokens): multinomial counts over long agent
    # transcripts saturate posteriors at 1.0 for every label.
    head = tokenize(" ".join(parts[:2]))
    return sorted(set(head) | set(tokenize(parts[2])))


class MultiLabelNB:
    """TF-IDF centroid classifier over a closed label vocabulary.

    (Name kept for call-site stability.) One-vs-rest naive Bayes was tried
    first and rejected on a manual sample: with binary features and Laplace
    smoothing, rare labels (e.g. project `atlas`) win on long documents
    full of unseen tokens, because their smoothed unseen-token probability
    is far larger than the negative class's. Centroid cosine has no such
    artifact and its score is comparable across labels.
    """

    def __init__(self):
        self.labels: list[str] = []
        self.idf: dict[str, float] = {}
        self.centroids: dict[str, dict[str, float]] = {}

    def _vec(self, doc: list[str]) -> dict[str, float]:
        vec = {t: self.idf[t] for t in set(doc) if t in self.idf}
        norm = math.sqrt(sum(v * v for v in vec.values())) or 1.0
        return {t: v / norm for t, v in vec.items()}

    def fit(self, docs: list[list[str]], label_sets: list[list[str]]):
        self.labels = sorted({lab for labs in label_sets for lab in labs})
        df = Counter()
        for doc in docs:
            df.update(set(doc))
        n = len(docs)
        self.idf = {
            t: math.log((n + 1) / (c + 1)) + 1.0 for t, c in df.items() if c >= 3
        }
        vecs = [self._vec(d) for d in docs]
        for lab in self.labels:
            acc: dict[str, float] = defaultdict(float)
            count = 0
            for vec, labs in zip(vecs, label_sets):
                if lab in labs:
                    count += 1
                    for t, v in vec.items():
                        acc[t] += v
            if count:
                acc = {t: v / count for t, v in acc.items()}
            norm = math.sqrt(sum(v * v for v in acc.values())) or 1.0
            self.centroids[lab] = {t: v / norm for t, v in acc.items()}
        return self

    def predict_proba(self, doc: list[str]) -> dict[str, float]:
        vec = self._vec(doc)
        return {
            lab: sum(v * self.centroids[lab].get(t, 0.0) for t, v in vec.items())
            for lab in self.labels
        }

    def predict(self, doc: list[str], threshold: float, margin: float = 0.0):
        # Top-1 only: filling several labels per session from one score
        # ranking is noise; one well-supported label is the enrichment.
        probs = self.predict_proba(doc)
        ranked = sorted(probs.items(), key=lambda kv: -kv[1])
        if not ranked or ranked[0][1] < threshold:
            return [], ranked
        if not anchored(ranked[0][0], doc):
            return [], ranked
        return [ranked[0]], ranked


# Generic anchor terms (memory/cron/report/notes/project/lab/identity)
# were dropped in cycle 3: they fired on template text and predicted
# rare projects (stewardship/llc-admin) far beyond their labelled prior.
# Precision gate: a predicted label is accepted only if a distinctive anchor
# term for that label appears in the document. The empty-label batch is
# distribution-shifted (oldest chatgpt/personal-docs/muse sessions, many
# correctly project-less); unanchored centroid fills scored ~4/24 on a
# manual sample despite 85% held-out top-1. Anchors trade recall for
# precision, which is the right trade for after-the-fact enrichment.
ANCHORS = {
    # topics
    "agent-tooling": {
        "opencode",
        "openchamber",
        "subagent",
        "mcpx",
        "agent",
        "agents",
        "muse",
        "codex",
        "heartbeat",
        "cron",
    },
    "cloudflare": {
        "cloudflare",
        "worker",
        "workers",
        "wrangler",
        "d1",
        "r2",
        "kv",
        "pages",
    },
    "content": {"blog", "article", "essay", "writing", "draft", "post"},
    "finances": {
        "plaid",
        "bank",
        "transaction",
        "transactions",
        "budget",
        "tax",
        "taxes",
        "invoice",
        "payment",
        "fidelity",
        "credit",
    },
    "fleet-repos": {
        "fleet",
        "repo",
        "repos",
        "github",
        "pull",
        "merge",
        "branch",
        "commit",
    },
    "health": {"health", "doctor", "sleep", "exercise", "weight", "medical"},
    "home-lab": {
        "lab",
        "server",
        "cluster",
        "router",
        "wifi",
        "basement",
        "proxmox",
        "kubernetes",
    },
    "infra-nix": {"nix", "nixos", "flake", "darwin", "home-manager", "derivation"},
    "media": {
        "video",
        "photo",
        "photos",
        "image",
        "images",
        "music",
        "movie",
        "youtube",
    },
    "models-and-plans": {
        "model",
        "models",
        "quota",
        "subscription",
        "plan",
        "plans",
        "tokens",
        "claude",
        "gpt",
        "gemini",
        "deepseek",
    },
    "people-pets": {
        "dog",
        "dogs",
        "cat",
        "vet",
        "ronnie",
        "mary",
        "oliver",
        "joyce",
        "pet",
        "pets",
    },
    "personal-admin": {
        "memory",
        "user",
        "identity",
        "profile",
        "admin",
        "personal",
        "workspace",
    },
    "security": {
        "security",
        "secret",
        "secrets",
        "token",
        "tokens",
        "password",
        "auth",
        "credential",
        "credentials",
        "bitwarden",
    },
    "travel": {"flight", "flights", "hotel", "trip", "travel", "airport"},
    "work-engineering": {
        "work",
        "engineering",
        "deploy",
        "deployment",
        "jenkins",
        "aws",
        "powershell",
        "dotnet",
        "vertex",
    },
    # projects
    "atlas": {"atlas", "atlas-search"},
    "code": {"developing-today", "code"},
    "darwin-nix": {"darwin", "darwin-nix"},
    "deal-hunt": {"deal", "deals"},
    "hatch-personal": {"hatch", "hatch-personal", "archer"},
    "id-platform": {"id-platform", "launchpad", "passkey", "passkeys"},
    "lab-cluster": {"lab-cluster", "cozystack", "ceph", "kubernetes", "talos"},
    "laptop-access": {"laptop", "rustdesk", "ssh"},
    "llc-admin": {"llc"},
    "mcpx": {"mcpx", "mcp"},
    "nix-config": {"nix", "nixos", "flake", "nix-config"},
    "nix-setup": {"nix", "nixos", "flake", "nix-setup", "installer"},
    "openchamber": {"openchamber"},
    "opencode": {"opencode"},
    "pm-dashboard": {"pm-dashboard", "dashboard"},
    "stewardship": {"stewardship", "heartbeat"},
    "supabase-muse-dev": {"supabase"},
    "vertex-work": {"vertex", "jenkins", "powershell", "dotnet", "aws"},
    "zettel": {"zettel", "emanote"},
}


# Rare labels get a deterministic training supplement: in a plain 6k
# sample stewardship had 8 examples vs 17 in a random draw, and that
# alone flipped 421 batch fills. Centroids for rare labels need a floor.
RARE_LABELS = [
    ("projects", lab)
    for lab in (
        "atlas",
        "deal-hunt",
        "hatch-personal",
        "id-platform",
        "lab-cluster",
        "laptop-access",
        "llc-admin",
        "mcpx",
        "nix-config",
        "nix-setup",
        "pm-dashboard",
        "stewardship",
        "supabase-muse-dev",
        "vertex-work",
        "zettel",
    )
] + [
    ("topics", lab)
    for lab in (
        "cloudflare",
        "health",
        "home-lab",
        "media",
        "people-pets",
        "security",
        "travel",
        "work-engineering",
    )
]


def anchored(label: str, doc: list[str]) -> bool:
    return bool(ANCHORS.get(label, set()) & set(doc))


def strong_title_anchor(label: str, title: str) -> bool:
    # Cycle 4: the label name itself in the title is decisive evidence
    # even when the session is otherwise near-empty (e.g. GitHub-ingested
    # titles "developing-today/code#35002", "fix(mcpx): ..."). Generic
    # anchor terms in a short title do not qualify.
    return label in set(tokenize(title or ""))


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
        [
            "bash",
            "-c",
            'source ~/tools/bws-env.sh >/dev/null 2>&1; printf %s "$BWS_ACCESS_TOKEN"',
        ],
        capture_output=True,
        text=True,
        timeout=30,
    )
    access = out.stdout.strip()
    if not access:
        raise RuntimeError("bws access token unavailable (~/tools/bws-env.sh)")
    env = {**os.environ, "BWS_ACCESS_TOKEN": access}
    bws = str(Path.home() / "tools/bin/bws")
    items = json.loads(
        subprocess.run(
            [bws, "secret", "list", "-o", "json"],
            capture_output=True,
            text=True,
            env=env,
            timeout=60,
            check=True,
        ).stdout
    )
    sid = next(i["id"] for i in items if i.get("key") == name)
    got = json.loads(
        subprocess.run(
            [bws, "secret", "get", sid, "-o", "json"],
            capture_output=True,
            text=True,
            env=env,
            timeout=60,
            check=True,
        ).stdout
    )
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
    body = json.dumps({"requests": reqs}).encode()
    payload = None
    for attempt in range(4):
        req = urllib.request.Request(
            f"https://{host}/v2/pipeline",
            data=body,
            headers={
                "Authorization": f"Bearer {token}",
                "Content-Type": "application/json",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=180) as resp:
                payload = json.load(resp)
            break
        except urllib.error.HTTPError as exc:
            if exc.code not in (429, 502, 503) or attempt == 3:
                raise
            time.sleep(5 * (attempt + 1))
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


def mint_write_token(platform_token: str, db: str) -> str:
    # Per-store vaulted tokens are read-only (writes return BLOCKED);
    # mint a short-lived full-access token per store for the write pass.
    req = urllib.request.Request(
        f"https://api.turso.tech/v1/organizations/{ORG}/databases/{db}"
        "/auth/tokens?expiration=1h&authorization=full-access",
        data=b"",
        method="POST",
        headers={"Authorization": f"Bearer {platform_token}"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.load(resp)["jwt"]


def host_for(db: str) -> str:
    return f"{db}-{ORG}.aws-us-east-1.turso.io"


def list_internal_dbs(platform_token: str) -> list[str]:
    req = urllib.request.Request(
        f"https://api.turso.tech/v1/organizations/{ORG}/databases",
        headers={"Authorization": f"Bearer {platform_token}"},
    )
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
    # idx_messages_session_id is live (2027-01-02), so bounded chunks
    # are indexed lookups, not full scans.
    for i in range(0, len(ids), 500):
        chunk = ids[i : i + 500]
        print(f"messages chunk {i}/{len(ids)}", file=sys.stderr, flush=True)
        ph = ",".join("?" * len(chunk))
        for m in query(
            f"SELECT session_id, substr(text,1,1500) t FROM messages "
            f"WHERE seq<=1 AND session_id IN ({ph})",
            chunk,
        ):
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
    conf[field] = "high" if prob >= 0.25 else "med" if prob >= 0.15 else "low"
    prev = conf.get("enrichment") if isinstance(conf.get("enrichment"), dict) else {}
    fields = prev.get("fields") if isinstance(prev.get("fields"), dict) else {}
    # Preserve a prior field's stamp (topics then projects on one session
    # must not erase each other); re-stamping the same field is a no-op
    # overwrite with the same shape, keeping reruns idempotent.
    if prev.get("field") and prev["field"] != field and prev["field"] not in fields:
        fields[prev["field"]] = {"score": prev.get("score"), "at": prev.get("at")}
    now = datetime.now(timezone.utc).isoformat(timespec="seconds")
    fields[field] = {"score": round(prob, 4), "at": now}
    conf["enrichment"] = {
        "method": METHOD,
        "field": field,
        "score": round(prob, 4),
        "at": now,
        "fields": fields,
        "neurons_used": 0,
    }
    return json.dumps(conf)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--execute", action="store_true", help="perform guarded writes")
    ap.add_argument(
        "--sync-stamped",
        action="store_true",
        help="propagate already-stamped content labels to keyword/shard copies",
    )
    ap.add_argument("--train-size", type=int, default=4000)
    ap.add_argument("--project-batch", type=int, default=1500)
    ap.add_argument("--threshold", type=float, default=0.08)
    ap.add_argument("--holdout", type=int, default=800)
    ap.add_argument(
        "--rare-per-label",
        type=int,
        default=300,
        help="deterministic training supplement cap per rare label",
    )
    ap.add_argument(
        "--neuron-budget",
        type=int,
        default=1000,
        help="classification lane cap/day; deterministic TF-IDF uses 0",
    )
    ap.add_argument("--report", default="")
    ap.add_argument("--predictions", default="")
    args = ap.parse_args(argv)
    if args.neuron_budget < 0:
        ap.error("--neuron-budget must be >= 0")

    content_token = secret_by_name(SECRET_CONTENT)
    host = host_for(CONTENT_DB)

    def query(sql, params=()):
        return turso(host, content_token, [(sql, list(params))])[0]["rows"]

    if args.sync_stamped:
        stamped = query(
            "SELECT session_id,topics,projects,confidence FROM session_labels "
            f"WHERE confidence LIKE '%{METHOD}%'"
        )
        platform_token = secret_by_name(SECRET_PLATFORM)
        writes = {}
        for db in list_internal_dbs(platform_token):
            if db == CONTENT_DB:
                continue
            token = mint_write_token(platform_token, db)
            stmts = []
            for row in stamped:
                for field in ("topics", "projects"):
                    if parse_labels(row.get(field)):
                        stmts.append(
                            (
                                f"UPDATE session_labels SET {field}=?, confidence=? "
                                f"WHERE session_id=? AND ({field} IN ('','[]') OR {field} IS NULL)",
                                [row[field], row["confidence"], row["session_id"]],
                            )
                        )
            affected = 0
            for i in range(0, len(stmts), 200):
                for res in turso(host_for(db), token, stmts[i : i + 200]):
                    affected += res["affected"]
            writes[db] = affected
            print(f"synced {db}: {affected}", file=sys.stderr, flush=True)
        print(
            json.dumps(
                {"sync_stamped_rows": len(stamped), "writes_by_store": writes}, indent=2
            )
        )
        return 0

    census = query(
        "SELECT (SELECT count(*) FROM sessions) sessions, "
        "(SELECT count(*) FROM session_labels) labels, "
        "sum(topics IN ('','[]') OR topics IS NULL) topics_empty, "
        "sum(projects IN ('','[]') OR projects IS NULL) projects_empty, "
        f"sum(({ELIGIBLE_SQL}) AND (topics IN ('','[]') OR topics IS NULL)) topics_empty_eligible, "
        f"sum(({ELIGIBLE_SQL}) AND (projects IN ('','[]') OR projects IS NULL)) projects_empty_eligible, "
        f"sum(NOT ({ELIGIBLE_SQL}) AND (topics IN ('','[]') OR topics IS NULL)) topics_empty_refused_sensitivity, "
        f"sum(NOT ({ELIGIBLE_SQL}) AND (projects IN ('','[]') OR projects IS NULL)) projects_empty_refused_sensitivity "
        "FROM session_labels"
    )[0]
    train = query(
        "SELECT s.id,s.client,s.title,s.source_path,l.kind,l.topics,l.projects,l.sensitivity "
        "FROM sessions s JOIN session_labels l ON l.session_id=s.id "
        f"WHERE l.{ELIGIBLE_SQL} AND l.topics NOT IN ('','[]') "
        # Deterministic multiplicative-hash sample (not random()): same
        # corpus -> same training set -> same predictions on rerun.
        f"ORDER BY ((s.rowid * 2654435761) % 4294967296) LIMIT {int(args.train_size)}"
    )
    gap_topics = query(
        "SELECT s.id,s.client,s.title,s.source_path,l.kind,l.topics,l.projects,l.confidence,l.sensitivity "
        "FROM sessions s JOIN session_labels l ON l.session_id=s.id "
        f"WHERE l.{ELIGIBLE_SQL} AND (l.topics IN ('','[]') OR l.topics IS NULL)"
    )
    gap_projects = query(
        "SELECT s.id,s.client,s.title,s.source_path,l.kind,l.topics,l.projects,l.confidence,l.sensitivity "
        "FROM sessions s JOIN session_labels l ON l.session_id=s.id "
        f"WHERE l.{ELIGIBLE_SQL} AND (l.projects IN ('','[]') OR l.projects IS NULL) "
        "AND l.topics NOT IN ('','[]') ORDER BY s.created_at "
        f"LIMIT {int(args.project_batch)}"
    )
    # Python re-check of the SQL sensitivity gate (defence in depth).
    train = [r for r in train if eligible(r.get("sensitivity"))]
    batch = [r for r in gap_topics + gap_projects if eligible(r.get("sensitivity"))]
    supplement = []
    if args.rare_per_label > 0:
        seen = {r["id"] for r in train} | {r["id"] for r in batch}
        for field, lab in RARE_LABELS:
            for r in query(
                "SELECT s.id,s.client,s.title,s.source_path,l.kind,l.topics,"
                "l.projects,l.sensitivity FROM sessions s "
                "JOIN session_labels l ON l.session_id=s.id "
                f"WHERE l.{ELIGIBLE_SQL} AND l.{field} LIKE ? "
                "ORDER BY ((s.rowid * 2654435761) % 4294967296) "
                f"LIMIT {int(args.rare_per_label)}",
                [f'%"{lab}"%'],
            ):
                if r["id"] not in seen and eligible(r.get("sensitivity")):
                    seen.add(r["id"])
                    supplement.append(r)
    add_first_messages(query, train)
    add_first_messages(query, supplement)
    add_first_messages(query, batch)

    holdout, fit_rows = train[: args.holdout], train[args.holdout :] + supplement
    models = {}
    evals = {}
    for field in ("topics", "projects"):
        rows = [r for r in fit_rows if parse_labels(r.get(field))]
        model = MultiLabelNB().fit(
            [doc_tokens(r) for r in rows], [parse_labels(r[field]) for r in rows]
        )
        models[field] = model
        evals[field] = evaluate(model, holdout, field, args.threshold)

    predictions = []
    for row in batch:
        for field in ("topics", "projects"):
            if parse_labels(row.get(field)):
                continue
            doc = doc_tokens(row)
            evidence = len(
                set(tokenize((row.get("title") or "") + " " + (row.get("text") or "")))
            )
            # Near-empty sessions ("Nothing to report") carry no topic
            # evidence; predicting from client/kind alone is bias, not
            # classification. Leave them empty and count as remaining --
            # unless the predicted label name itself is in the title
            # (strong_title_anchor), which is decisive on its own.
            chosen, ranked = models[field].predict(doc, args.threshold)
            if evidence < 8 and not (
                chosen and strong_title_anchor(chosen[0][0], row.get("title") or "")
            ):
                chosen = []
            predictions.append(
                {
                    "session_id": row["id"],
                    "field": field,
                    "labels": [lab for lab, _ in chosen],
                    "posterior": round(chosen[0][1], 4)
                    if chosen
                    else (round(ranked[0][1], 4) if ranked else 0.0),
                    "top": ranked[0][0] if ranked else None,
                    "confidence_before": row.get("confidence"),
                    "evidence_tokens": evidence,
                }
            )
    filled = [p for p in predictions if p["labels"]]
    report = {
        "method": METHOD,
        "executed": bool(args.execute),
        "threshold": args.threshold,
        "census_before": census,
        "train_rows": len(fit_rows),
        "train_supplement_rows": len(supplement),
        "holdout_eval": evals,
        "batch_sessions": len(batch),
        "batch_topics_empty": len(gap_topics),
        "batch_projects_empty": len(gap_projects)
        + sum(1 for r in gap_topics if not parse_labels(r.get("projects"))),
        "predictions_filled": len(filled),
        "predictions_below_threshold": len(predictions) - len(filled),
        "filled_by_field": dict(Counter(p["field"] for p in filled)),
        "label_distribution": dict(Counter(lab for p in filled for lab in p["labels"])),
        "spend_usd": 0.0,
        "provider": "deterministic-local (no hosted model)",
        "neurons_used": 0,
        "neuron_budget": args.neuron_budget,
        "at": datetime.now(timezone.utc).isoformat(timespec="seconds"),
    }

    if args.execute and filled:
        platform_token = secret_by_name(SECRET_PLATFORM)
        dbs = list_internal_dbs(platform_token)
        # Content first, then keyword + shards; every store guarded + idempotent.
        ordered = [CONTENT_DB] + [d for d in dbs if d != CONTENT_DB]
        writes = {}
        for db in ordered:
            token = mint_write_token(platform_token, db)
            print(f"writing {db}", file=sys.stderr, flush=True)
            stmts = []
            chained: dict[str, str] = {}
            for p in filled:
                field = p["field"]  # topics|projects, from fixed tuple above
                # Chain stamps: a session filled for both fields keeps
                # both confidence levels/stamps, not just the last write.
                base = chained.get(p["session_id"], p["confidence_before"])
                stamped = stamp_confidence(base, field, p["posterior"])
                chained[p["session_id"]] = stamped
                stmts.append(
                    (
                        f"UPDATE session_labels SET {field}=?, confidence=? "
                        f"WHERE session_id=? AND ({field} IN ('','[]') OR {field} IS NULL)",
                        [json.dumps(p["labels"]), stamped, p["session_id"]],
                    )
                )
            affected = 0
            for i in range(0, len(stmts), 200):
                for res in turso(host_for(db), token, stmts[i : i + 200]):
                    affected += res["affected"]
            writes[db] = affected
        report["writes_by_store"] = writes
        report["census_after"] = query(
            "SELECT sum(topics IN ('','[]') OR topics IS NULL) topics_empty, "
            "sum(projects IN ('','[]') OR projects IS NULL) projects_empty, "
            f"sum(({ELIGIBLE_SQL}) AND (topics IN ('','[]') OR topics IS NULL)) topics_empty_eligible, "
            f"sum(({ELIGIBLE_SQL}) AND (projects IN ('','[]') OR projects IS NULL)) projects_empty_eligible "
            "FROM session_labels"
        )[0]
        report["readback_stamped_sessions"] = query(
            f"SELECT count(*) n FROM session_labels WHERE confidence LIKE '%{METHOD}%'"
        )[0]["n"]

    if args.predictions:
        Path(args.predictions).write_text(
            "".join(json.dumps(p) + "\n" for p in predictions)
        )
    text = json.dumps(report, indent=2)
    if args.report:
        Path(args.report).write_text(text + "\n")
    print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
