#!/usr/bin/env python3
"""Snowflake 768d serving-vector backfill (#37138 lane 5/8, #37288).

The shards-native ingest (#35226) lands chunks keyword-searchable with
a `vec_pending` row in `ingest_ledger`; no free hosted route serves
`snowflake-arctic-embed-m-v2.0`, so the vector is produced by the
local ONNX contract instead: the pinned model snapshot (tokenizer.json
+ onnx/model.onnx, SHA-256 verified), documents prompt-free, no
truncation, right-pad id 0, CLS pooling, L2 normalize -- exactly the
corpus pipeline `pkgs/atlas-search/crates/atlas-embed` parity-tests.
Vectors land in `vec_snowflake_m_v2_768_f32` as f32[768] little-endian
(3072 bytes) in the shard the chunk lives in, and the ledger row flips
to `vec_done`. $0: no GCP, no Gemini, no Workers AI neurons.

Lease is the anti-join `chunks.id` vs the vec table, oldest id first,
so a rerun resumes and newly ingested chunks are picked up without a
separate queue. Sensitivity is the hard rule: only
`personal`/`shareable` (canonical internal/public) chunk text is ever
leased by the hosted schedule; `local-only`, `secret-bearing`,
`private`, `sensitive`, unknown/NULL are counted as refused, never
fetched. The secret shard is never leased at all. (A purely local run
may pass --include-sensitive-local; the workflow never does.)

Tokens by name only: `ATLAS_TURSO_PLATFORM_TOKEN` (hosted, OIDC
secrets-door grant for turso.platform-api-token-atlas-search) mints a
short-lived full-access token per shard; locally the per-shard
`turso.<shard>-token` is fetched via `fleet secrets get`. Output is
counts only; chunk text is never printed.

Operator-script contract (#3352): the command line is declared in full
and parsed strictly before any network call; unknown arguments exit 2.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import struct
import subprocess
import sys
import time
import urllib.error
import urllib.request

MODEL_ID = "Snowflake/snowflake-arctic-embed-m-v2.0"
MODEL_REV = "95c2741480856aa9666782eb4afe11959938017f"
MODEL_SHA256 = "c0c53d7f49a2db60761b92b7bbf5be87a7b3cf5d92dbbd7f1b5028bd5a40aa39"
TOKENIZER_SHA256 = "f1cc44ad7faaeec47241864835473fd5403f2da94673f3f764a77ebcb0a803ec"
DIMS = 768
VEC_BYTES = DIMS * 4
VEC_TABLE = "vec_snowflake_m_v2_768_f32"
MODEL_CONTEXT = 8192
ELIGIBLE = "('personal','shareable')"

# 28 internal scan shards + 1 secret shard (counted by census only,
# never leased for text).
SHARDS = [f"atlas-core-internal-agent-tooling-0{i}" for i in (1, 2, 3, 4)] + [
    "atlas-core-internal-cloudflare-01",
    "atlas-core-internal-fleet-repos-01",
    "atlas-core-internal-fleet-repos-02",
    "atlas-core-internal-fleet-repos-03",
    "atlas-core-internal-home-lab-01",
    "atlas-core-internal-home-lab-02",
    "atlas-core-internal-infra-nix-01",
    "atlas-core-internal-infra-nix-02",
    "atlas-core-internal-media-01",
    "atlas-core-internal-misc-01",
    "atlas-core-internal-models-and-plans-01",
    "atlas-core-internal-models-and-plans-02",
    "atlas-core-internal-people-pets-01",
    "atlas-core-internal-personal-admin-01",
    "atlas-core-internal-personal-admin-02",
    "atlas-core-internal-personal-admin-03",
    "atlas-core-internal-personal-admin-04",
    "atlas-core-internal-security-01",
    "atlas-core-internal-work-engineering-01",
    "atlas-core-internal-work-engineering-02",
    "atlas-core-internal-work-engineering-03",
    "atlas-core-internal-work-engineering-04",
    "atlas-core-internal-work-engineering-05",
    "atlas-core-internal-work-engineering-06",
    "atlas-core-secret-main-01",
]


def secret(name: str) -> str:
    return subprocess.run(
        ["fleet", "secrets", "get", name], capture_output=True, text=True, check=True
    ).stdout.strip()


def mint_write_token(platform_token: str, db: str) -> str:
    req = urllib.request.Request(
        f"https://api.turso.tech/v1/organizations/dezren39/databases/{db}"
        "/auth/tokens?expiration=1h&authorization=full-access",
        data=b"",
        method="POST",
        headers={"Authorization": f"Bearer {platform_token}"},
    )
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.load(resp)["jwt"]


class Turso:
    def __init__(self, name: str):
        self.name = name
        self.url = f"https://{name}-dezren39.aws-us-east-1.turso.io/v2/pipeline"
        self.platform = os.environ.get("ATLAS_TURSO_PLATFORM_TOKEN", "").strip()
        self.minted_at = 0.0
        self.token = ""
        self._refresh_token()

    def _refresh_token(self) -> None:
        # Minted write tokens expire after 1h (verified live: hosted
        # drain died 401 at +60min); refresh well inside that.
        self.token = (
            mint_write_token(self.platform, self.name)
            if self.platform
            else secret(f"turso.{self.name}-token")
        )
        self.minted_at = time.monotonic()

    def execute(self, sql: str, args: list | None = None) -> list[dict]:
        return self.execute_many([(sql, args)])[0]

    def execute_many(self, stmts: list) -> list[list[dict]]:
        if self.platform and time.monotonic() - self.minted_at > 1800:
            self._refresh_token()
        try:
            return self._execute_many(stmts)
        except urllib.error.HTTPError as exc:
            if exc.code != 401 or not self.platform:
                raise
            self._refresh_token()
            return self._execute_many(stmts)

    def _execute_many(self, stmts: list) -> list[list[dict]]:
        requests = []
        for sql, args in stmts:
            stmt: dict = {"sql": sql}
            if args:
                stmt["args"] = [self._arg(a) for a in args]
            requests.append({"type": "execute", "stmt": stmt})
        requests.append({"type": "close"})
        req = urllib.request.Request(
            self.url,
            data=json.dumps({"requests": requests}).encode(),
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
            },
        )
        with urllib.request.urlopen(req, timeout=180) as resp:
            payload = json.loads(resp.read())
        out = []
        for result in payload["results"][: len(stmts)]:
            if result["type"] == "error":
                raise RuntimeError(f"turso error: {result['error'].get('message')}")
            res = result["response"]["result"]
            cols = [c["name"] for c in res["cols"]]
            out.append(
                [
                    {cols[i]: self._val(cell) for i, cell in enumerate(row)}
                    for row in res["rows"]
                ]
            )
        return out

    @staticmethod
    def _arg(value):
        if value is None:
            return {"type": "null"}
        if isinstance(value, bool):
            return {"type": "integer", "value": "1" if value else "0"}
        if isinstance(value, int):
            return {"type": "integer", "value": str(value)}
        if isinstance(value, float):
            return {"type": "float", "value": value}
        if isinstance(value, bytes):
            return {"type": "blob", "base64": base64.b64encode(value).decode()}
        return {"type": "text", "value": str(value)}

    @staticmethod
    def _val(cell):
        if cell["type"] == "null":
            return None
        if cell["type"] == "integer":
            return int(cell["value"])
        if cell["type"] == "float":
            return float(cell["value"])
        return cell.get("value")


def f32_le(vector) -> bytes:
    if len(vector) != DIMS:
        raise ValueError(f"bad dim {len(vector)}")
    return struct.pack(f"<{DIMS}f", *[float(x) for x in vector])


def sha256_file(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for block in iter(lambda: fh.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def ensure_model(model_dir: str) -> None:
    """Download the pinned snapshot if absent; always hash-verify."""
    files = [
        ("tokenizer.json", TOKENIZER_SHA256),
        (os.path.join("onnx", "model.onnx"), MODEL_SHA256),
    ]
    for rel, want in files:
        path = os.path.join(model_dir, rel)
        if not os.path.exists(path):
            os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
            url = (
                f"https://huggingface.co/{MODEL_ID}/resolve/"
                f"{MODEL_REV}/{rel.replace(os.sep, '/')}"
            )
            tmp = path + ".part"
            urllib.request.urlretrieve(url, tmp)
            os.replace(tmp, path)
        got = sha256_file(path)
        if got != want:
            raise RuntimeError(f"model file hash mismatch: {rel}")


class Embedder:
    """Local ONNX Snowflake embedder, corpus-pipeline contract."""

    def __init__(self, model_dir: str):
        ensure_model(model_dir)
        import numpy as np  # noqa: F401  (fail early with a clear name)
        import onnxruntime as ort
        from tokenizers import Tokenizer

        self.tokenizer = Tokenizer.from_file(os.path.join(model_dir, "tokenizer.json"))
        # tokenizers 0.23.x (the Gate A fixture version); the setters
        # are the 1.x spelling of the same switches.
        if hasattr(self.tokenizer, "no_truncation"):
            self.tokenizer.no_truncation()
            self.tokenizer.no_padding()
        else:
            self.tokenizer.truncation = None
            self.tokenizer.padding = None
        opts = ort.SessionOptions()
        opts.intra_op_num_threads = min(4, os.cpu_count() or 4)
        opts.enable_cpu_mem_arena = False
        opts.inter_op_num_threads = 2
        self.session = ort.InferenceSession(
            os.path.join(model_dir, "onnx", "model.onnx"),
            opts,
            providers=["CPUExecutionProvider"],
        )

    def embed(self, texts: list[str]) -> list[bytes]:
        import numpy as np

        encodings = self.tokenizer.encode_batch(texts)
        id_lists = [e.ids for e in encodings]
        for ids in id_lists:
            if not ids:
                raise ValueError("empty token list")
            if len(ids) > MODEL_CONTEXT:
                raise ValueError(f"input {len(ids)} tokens > context")
        width = max(len(ids) for ids in id_lists)
        input_ids = np.zeros((len(id_lists), width), dtype=np.int64)
        attention = np.zeros((len(id_lists), width), dtype=np.int64)
        for i, ids in enumerate(id_lists):
            input_ids[i, : len(ids)] = ids
            attention[i, : len(ids)] = 1
        hidden = self.session.run(
            None, {"input_ids": input_ids, "attention_mask": attention}
        )[0]
        cls = hidden[:, 0, :].astype(np.float32)
        norms = np.linalg.norm(cls, axis=1, keepdims=True)
        if bool((norms == 0).any()):
            raise ValueError("zero-norm embedding")
        unit = (cls / norms).astype(np.float32)
        return [f32_le(row) for row in unit]


def missing_counts(db: Turso) -> dict:
    tables = {
        r["name"]
        for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'")
    }
    out = {"chunks": int(db.execute("SELECT COUNT(*) n FROM chunks")[0]["n"])}
    if VEC_TABLE in tables:
        out["vec"] = int(db.execute(f"SELECT COUNT(*) n FROM {VEC_TABLE}")[0]["n"])
        out["missing"] = int(
            db.execute(
                f"SELECT COUNT(*) n FROM chunks c WHERE NOT EXISTS "
                f"(SELECT 1 FROM {VEC_TABLE} v WHERE v.chunk_id = c.id)"
            )[0]["n"]
        )
        out["missing_eligible"] = int(
            db.execute(
                f"SELECT COUNT(*) n FROM chunks c "
                f"WHERE c.sensitivity IN {ELIGIBLE} AND NOT EXISTS "
                f"(SELECT 1 FROM {VEC_TABLE} v WHERE v.chunk_id = c.id)"
            )[0]["n"]
        )
        out["bad_dim"] = int(
            db.execute(
                f"SELECT COUNT(*) n FROM {VEC_TABLE} WHERE length(vec) != {VEC_BYTES}"
            )[0]["n"]
        )
        out["orphans"] = int(
            db.execute(
                f"SELECT COUNT(*) n FROM {VEC_TABLE} v WHERE NOT EXISTS "
                f"(SELECT 1 FROM chunks c WHERE c.id = v.chunk_id)"
            )[0]["n"]
        )
    else:
        out.update(
            vec=0,
            missing=out["chunks"],
            missing_eligible=int(
                db.execute(
                    f"SELECT COUNT(*) n FROM chunks WHERE sensitivity IN {ELIGIBLE}"
                )[0]["n"]
            ),
            bad_dim=0,
            orphans=0,
        )
    out["missing_refused"] = out["missing"] - out["missing_eligible"]
    if "ingest_ledger" in tables:
        rows = db.execute(
            "SELECT vec_state, COUNT(*) n FROM ingest_ledger GROUP BY vec_state"
        )
        out["ledger"] = {r["vec_state"]: int(r["n"]) for r in rows}
    return out


def census(shards: list[str]) -> dict:
    totals = {
        "chunks": 0,
        "vec": 0,
        "missing": 0,
        "missing_eligible": 0,
        "missing_refused": 0,
        "bad_dim": 0,
        "orphans": 0,
        "vec_pending": 0,
        "vec_done": 0,
        "shards": 0,
    }
    for name in shards:
        row = {"shard": name, **missing_counts(Turso(name))}
        ledger = row.pop("ledger", {})
        row["vec_pending"] = ledger.get("vec_pending", 0)
        row["vec_done"] = ledger.get("vec_done", 0)
        for key in totals:
            if key != "shards":
                totals[key] += row[key]
        totals["shards"] += 1
        print(json.dumps(row), flush=True)
    totals["coverage_pct"] = (
        round(100.0 * (totals["chunks"] - totals["missing"]) / totals["chunks"], 4)
        if totals["chunks"]
        else 100.0
    )
    print(json.dumps({"totals": totals}), flush=True)
    return totals


def lease(db: Turso, limit: int, include_sensitive: bool) -> list[dict]:
    gate = "" if include_sensitive else f"c.sensitivity IN {ELIGIBLE} AND "
    return db.execute(
        f"SELECT c.id, c.text FROM chunks c WHERE {gate}NOT EXISTS "
        f"(SELECT 1 FROM {VEC_TABLE} v WHERE v.chunk_id = c.id) "
        f"ORDER BY c.id LIMIT ?",
        [limit],
    )


def write_batch(db: Turso, rows: list[dict], vecs: list[bytes]) -> None:
    stmts = [
        (
            f"CREATE TABLE IF NOT EXISTS {VEC_TABLE} "
            f"(chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL)",
            None,
        )
    ]
    args: list = []
    for row, vec in zip(rows, vecs):
        args += [int(row["id"]), vec]
    stmts.append(
        (
            f"INSERT OR REPLACE INTO {VEC_TABLE} (chunk_id, vec) VALUES "
            + ",".join(["(?, ?)"] * len(rows)),
            args,
        )
    )
    tables = {
        r["name"]
        for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'")
    }
    if "ingest_ledger" in tables:
        ids = ",".join(str(int(r["id"])) for r in rows)
        stmts.append(
            (
                f"UPDATE ingest_ledger SET vec_state = 'vec_done' "
                f"WHERE chunk_id IN ({ids}) AND vec_state = 'vec_pending'",
                None,
            )
        )
    db.execute_many(stmts)
    got = db.execute(
        f"SELECT COUNT(*) n, SUM(length(vec) = {VEC_BYTES}) ok "
        f"FROM {VEC_TABLE} WHERE chunk_id IN "
        f"({','.join(str(int(r['id'])) for r in rows)})"
    )[0]
    if int(got["n"]) != len(rows) or int(got["ok"] or 0) != len(rows):
        raise RuntimeError(f"read-back mismatch: {got}")


def group_rows(
    rows: list[dict], max_group: int, token_budget: int = 16384
) -> list[list[dict]]:
    """Length-sorted groups; est. padded tokens (chars/4) bounded."""
    ordered = sorted(rows, key=lambda r: len(r["text"] or ""))
    groups, cur = [], []
    for row in ordered:
        est_tokens = max(1, len(row["text"] or "") // 4)
        if cur and (
            len(cur) >= max_group or est_tokens * (len(cur) + 1) > token_budget
        ):
            groups.append(cur)
            cur = []
        cur.append(row)
    if cur:
        groups.append(cur)
    return groups


def run(args) -> int:
    shards = [
        s for s in (args.shards or SHARDS) if not s.startswith("atlas-core-secret")
    ]
    embedder = None
    embedded = 0
    for name in shards:
        if embedded >= args.max_chunks:
            break
        db = Turso(name)
        counts = missing_counts(db)
        print(
            json.dumps(
                {
                    "shard": name,
                    "missing": counts["missing"],
                    "missing_eligible": counts["missing_eligible"],
                    "missing_refused": counts["missing_refused"],
                    "vec_pending": counts.get("ledger", {}).get("vec_pending", 0),
                }
            ),
            flush=True,
        )
        while embedded < args.max_chunks:
            limit = min(512, args.max_chunks - embedded)
            rows = lease(db, limit, args.include_sensitive_local)
            if not rows:
                break
            if embedder is None:
                embedder = Embedder(args.model_dir)
            # Length-sort the lease and group under a padded-token
            # budget: padding waste and activation memory stay bounded
            # while short chunks batch wide. The corpus contract makes
            # vectors batch-composition invariant (Gate A).
            for group in group_rows(rows, args.batch_size):
                texts = [(r["text"] or " ") for r in group]
                vecs = embedder.embed(texts)
                if args.dry_run:
                    print(
                        json.dumps({"shard": name, "dry_run_batch": len(group)}),
                        flush=True,
                    )
                    embedded += len(group)
                    break
                write_batch(db, group, vecs)
                embedded += len(group)
                print(
                    json.dumps(
                        {
                            "shard": name,
                            "embedded_batch": len(group),
                            "embedded_total": embedded,
                        }
                    ),
                    flush=True,
                )
            if args.dry_run:
                break
    print(
        json.dumps(
            {
                "run_embedded": embedded,
                "run_max_chunks": args.max_chunks,
                "dry_run": args.dry_run,
                "model": f"{MODEL_ID}@{MODEL_REV}",
                "neurons": 0,
                "spend_usd": 0,
            }
        ),
        flush=True,
    )
    return 0


def main(argv=None) -> int:
    p = argparse.ArgumentParser(
        description="Snowflake 768d backfill (local ONNX, bounded)"
    )
    p.add_argument("command", choices=["census", "run"])
    p.add_argument(
        "--max-chunks",
        type=int,
        default=2000,
        help="hard cap on chunks embedded this run",
    )
    p.add_argument(
        "--batch-size", type=int, default=32, help="max texts per ONNX batch (1..128)"
    )
    p.add_argument(
        "--model-dir",
        default=os.environ.get(
            "ATLAS_MODEL_DIR", os.path.expanduser("~/.cache/atlas-snowflake")
        ),
        help="pinned model snapshot dir (downloaded if absent)",
    )
    p.add_argument(
        "--shard",
        action="append",
        dest="shards",
        help="restrict to this shard (repeatable)",
    )
    p.add_argument(
        "--include-sensitive-local",
        action="store_true",
        help="LOCAL ONLY: also lease refused tiers; the "
        "hosted workflow never passes this",
    )
    p.add_argument(
        "--dry-run",
        action="store_true",
        help="lease + embed one batch per shard, no writes",
    )
    args = p.parse_args(argv)
    if args.max_chunks < 1:
        print("--max-chunks must be >= 1", file=sys.stderr)
        return 2
    if not 1 <= args.batch_size <= 128:
        print("--batch-size must be 1..128", file=sys.stderr)
        return 2
    if args.command == "census":
        census(args.shards or SHARDS)
        return 0
    return run(args)


if __name__ == "__main__":
    sys.exit(main())
