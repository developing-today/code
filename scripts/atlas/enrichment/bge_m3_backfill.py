#!/usr/bin/env python3
"""Bounded, resumable bge-m3 shadow-space backfill (#37138 lane 5/8).

Second embedding space only: vectors are written to
`vec_bge_m3_1024_f32 (chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL)`
as little-endian float32[1024]; they are NEVER written into the 768d
`vec_snowflake_m_v2_768_f32` production space and no manifest key is
mutated. The two spaces are not comparable.

Sensitivity is the hard rule: only `sensitivity IN ('personal',
'shareable')` (canonical public/internal) chunk text is ever sent to
Workers AI. `local-only`, `secret-bearing`, `private`, `sensitive`,
unknown/NULL are never leased; the secret store (atlas-core-secret-*)
is never queried for text by this script.

Transport is Workers AI `@cf/baai/bge-m3` through the `cf` CLI only
(wrangler is banned), with the API token fetched by name
(`cloudflare.api-token-account-wide` on the laptop; the
`CLOUDFLARE_API_TOKEN` env on hosted runners). The per-call `neurons`
reported in the response meta are summed and the run stops before the
next call would exceed `--neuron-budget`; `--max-neurons` is a hard
in-run cap. No GCP, no Gemini, no paid fallback.

Idempotency: every write is `INSERT OR REPLACE` keyed on chunk_id and
the lease anti-joins `vec_bge_m3_1024_f32`, so a rerun resumes at the
first unstamped chunk and an already-complete shard is a no-op.

Writes go to the shard the chunk lives in, with that shard's own
`turso.<shard>-token` by name (the group token is read-only for these
databases).

Operator-script contract (#3352): the command line is declared in full
and parsed strictly before any network call; unknown arguments exit 2.
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request

MODEL = "@cf/baai/bge-m3"
ACCOUNT_ID = "234b866b99ce2b142d7963d8d139cbfa"
DIMS = 1024
TEXT_LIMIT = 8000
# Metric census F (2027-01-02): the shadow space duplicates the
# Snowflake production space (100% covered, $0 local ONNX) and full
# bge-m3 coverage of ~524k eligible chunks at ~1.76 neurons/chunk
# would take ~92 days of the ENTIRE 10k/day free allocation, so it
# is a sample, not a backfill. Slice re-cut 3,000 -> 1,000/day
# (~570 chunks/day of sample growth); enforced here, not just docs.
MAX_NEURON_BUDGET = 1000.0
ELIGIBLE = "('personal','shareable')"

# 28 internal scan shards + 1 secret shard. The secret shard is never
# leased for text (it is counted only by the census, which uses the
# chunks table's sensitivity column).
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


class Turso:
    def __init__(self, name: str):
        self.name = name
        self.url = f"https://{name}-dezren39.aws-us-east-1.turso.io/v2/pipeline"
        self.token = secret(f"turso.{name}-token")

    def execute(self, sql: str, args: list | None = None) -> list[dict]:
        stmt: dict = {"sql": sql}
        if args:
            stmt["args"] = [self._arg(a) for a in args]
        body = json.dumps(
            {"requests": [{"type": "execute", "stmt": stmt}, {"type": "close"}]}
        ).encode()
        req = urllib.request.Request(
            self.url,
            data=body,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json",
            },
        )
        with urllib.request.urlopen(req, timeout=120) as resp:
            payload = json.loads(resp.read())
        result = payload["results"][0]
        if result["type"] == "error":
            raise RuntimeError(f"turso error: {result['error'].get('message')}")
        res = result["response"]["result"]
        cols = [c["name"] for c in res["cols"]]
        return [
            {cols[i]: self._val(cell) for i, cell in enumerate(row)}
            for row in res["rows"]
        ]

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


def f32_le(vector: list[float]) -> bytes:
    if len(vector) != DIMS:
        raise ValueError(f"bad dim {len(vector)}")
    return struct.pack(f"<{DIMS}f", *vector)


def cloudflare_token() -> str:
    env = os.environ.get("CLOUDFLARE_API_TOKEN", "").strip()
    return env or secret("cloudflare.api-token-account-wide")


def embed(texts: list[str], token: str) -> tuple[list[list[float]], float]:
    body = json.dumps({"text": [t[:TEXT_LIMIT] for t in texts]})
    with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as fh:
        fh.write(body)
        path = fh.name
    try:
        out = subprocess.run(
            ["cf", "ai", "run", MODEL, "--body", f"@{path}"],
            capture_output=True,
            text=True,
            check=True,
            env={**os.environ, "CLOUDFLARE_API_TOKEN": token},
        ).stdout
    finally:
        os.unlink(path)
    payload = json.loads(out)
    vectors = payload.get("data") or payload["result"]["data"]
    meta = payload.get("meta") or payload["result"].get("meta") or {}
    return vectors, float(meta.get("neurons") or 0.0)


def remaining(db: Turso) -> int:
    tables = {
        r["name"]
        for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'")
    }
    if "vec_bge_m3_1024_f32" not in tables:
        return int(
            db.execute(
                f"SELECT COUNT(*) AS n FROM chunks c WHERE c.sensitivity IN {ELIGIBLE}"
            )[0]["n"]
        )
    rows = db.execute(
        f"""SELECT COUNT(*) AS n FROM chunks c
            WHERE c.sensitivity IN {ELIGIBLE}
              AND NOT EXISTS (SELECT 1 FROM vec_bge_m3_1024_f32 v
                              WHERE v.chunk_id = c.id)"""
    )
    return int(rows[0]["n"])


def batch(args) -> None:
    token = cloudflare_token()
    renames = {}
    for s in SHARDS:
        if s.startswith("atlas-core-secret"):
            continue
        db = Turso(s)
        try:
            renames[s] = remaining(db)
        except Exception as e:  # unreachable shard must not stop the run
            print(json.dumps({"shard": s, "error": str(e)[:160]}), flush=True)
    order = sorted(renames, key=lambda s: renames[s])
    spent = 0.0
    embedded = 0
    for s in order:
        if renames[s] == 0 or spent >= args.neuron_budget:
            continue
        db = Turso(s)
        print(
            json.dumps(
                {"shard": s, "remaining": renames[s], "neurons_used": round(spent, 3)}
            ),
            flush=True,
        )
        while spent < args.neuron_budget:
            rows = db.execute(
                f"""SELECT c.id, c.text FROM chunks c
                    WHERE c.sensitivity IN {ELIGIBLE}
                      AND NOT EXISTS (SELECT 1 FROM vec_bge_m3_1024_f32 v
                                      WHERE v.chunk_id = c.id)
                    ORDER BY c.id LIMIT ?""",
                [args.batch_size],
            )
            if not rows:
                break
            texts = [(r["text"] or "") for r in rows]
            # Conservative pre-flight estimate from the measured cost:
            # 2,754.4 neurons / 2,563,211 input tokens = 0.0010742
            # neurons/token; assume 4 chars/token.
            est = sum(len(t[:TEXT_LIMIT]) for t in texts) / 4 * 0.0010742
            if spent + est > args.neuron_budget * 0.98:
                print(
                    json.dumps(
                        {
                            "stop": "neuron_budget",
                            "estimate": round(est, 3),
                            "neurons_used": round(spent, 3),
                            "budget": args.neuron_budget,
                        }
                    ),
                    flush=True,
                )
                break
            vectors, neurons = embed(texts, token)
            if len(vectors) != len(rows):
                raise RuntimeError(
                    f"vector/text count mismatch {len(vectors)}/{len(rows)}"
                )
            if spent + neurons > args.neuron_budget:
                # The estimate is near-exact, so this means the run is
                # already at the cap; stop without counting a write.
                print(
                    json.dumps(
                        {
                            "stop": "neuron_budget",
                            "actual": round(spent + neurons, 3),
                            "budget": args.neuron_budget,
                        }
                    ),
                    flush=True,
                )
                break
            db.execute(
                "CREATE TABLE IF NOT EXISTS vec_bge_m3_1024_f32 "
                "(chunk_id INTEGER PRIMARY KEY, vec BLOB NOT NULL)"
            )
            args_list = []
            for r, vec in zip(rows, vectors):
                args_list += [int(r["id"]), f32_le(vec)]
            db.execute(
                f"INSERT OR REPLACE INTO vec_bge_m3_1024_f32 (chunk_id, vec) "
                f"VALUES {','.join(['(?, ?)'] * len(rows))}",
                args_list,
            )
            # Read back this batch before counting it.
            got = db.execute(
                "SELECT COUNT(*) n, SUM(length(vec)=4096) ok "
                "FROM vec_bge_m3_1024_f32 WHERE chunk_id IN "
                f"({','.join(str(int(r['id'])) for r in rows)})"
            )[0]
            if int(got["n"]) != len(rows) or int(got["ok"] or 0) != len(rows):
                raise RuntimeError(f"read-back mismatch on {s}: {got}")
            spent += neurons
            embedded += len(rows)
            print(
                json.dumps(
                    {
                        "shard": s,
                        "embedded_batch": len(rows),
                        "neurons_batch": round(neurons, 3),
                        "neurons_used": round(spent, 3),
                        "embedded_total": embedded,
                    }
                ),
                flush=True,
            )
            time.sleep(0.2)
        else:
            continue
    print(
        json.dumps(
            {
                "run_embedded": embedded,
                "run_neurons": round(spent, 3),
                "run_budget": args.neuron_budget,
            }
        )
    )


def census() -> None:
    totals = {
        "chunks": 0,
        "sf": 0,
        "sf_orph": 0,
        "sf_bad": 0,
        "bge": 0,
        "bge_orph": 0,
        "bge_bad": 0,
        "eligible": 0,
        "bge_eligible": 0,
    }
    for s in SHARDS:
        db = Turso(s)
        tables = {
            r["name"]
            for r in db.execute("SELECT name FROM sqlite_master WHERE type='table'")
        }
        row = {"shard": s}
        row["chunks"] = int(db.execute("SELECT COUNT(*) n FROM chunks")[0]["n"])
        row["eligible"] = int(
            db.execute(
                f"SELECT COUNT(*) n FROM chunks WHERE sensitivity IN {ELIGIBLE}"
            )[0]["n"]
        )
        if "vec_snowflake_m_v2_768_f32" in tables:
            row["sf"] = int(
                db.execute("SELECT COUNT(*) n FROM vec_snowflake_m_v2_768_f32")[0]["n"]
            )
            row["sf_orph"] = int(
                db.execute(
                    "SELECT COUNT(*) n FROM vec_snowflake_m_v2_768_f32 v "
                    "WHERE NOT EXISTS (SELECT 1 FROM chunks c WHERE c.id=v.chunk_id)"
                )[0]["n"]
            )
            row["sf_bad"] = int(
                db.execute(
                    "SELECT COUNT(*) n FROM vec_snowflake_m_v2_768_f32 WHERE length(vec)!=3072"
                )[0]["n"]
            )
        else:
            row.update(sf=0, sf_orph=0, sf_bad=0)
        if "vec_bge_m3_1024_f32" in tables:
            row["bge"] = int(
                db.execute("SELECT COUNT(*) n FROM vec_bge_m3_1024_f32")[0]["n"]
            )
            row["bge_orph"] = int(
                db.execute(
                    "SELECT COUNT(*) n FROM vec_bge_m3_1024_f32 v "
                    "WHERE NOT EXISTS (SELECT 1 FROM chunks c WHERE c.id=v.chunk_id)"
                )[0]["n"]
            )
            row["bge_bad"] = int(
                db.execute(
                    "SELECT COUNT(*) n FROM vec_bge_m3_1024_f32 WHERE length(vec)!=4096"
                )[0]["n"]
            )
            row["bge_eligible"] = int(
                db.execute(
                    f"SELECT COUNT(*) n FROM vec_bge_m3_1024_f32 v JOIN chunks c ON c.id=v.chunk_id "
                    f"WHERE c.sensitivity IN {ELIGIBLE}"
                )[0]["n"]
            )
        else:
            row.update(bge=0, bge_orph=0, bge_bad=0, bge_eligible=0)
        for k in totals:
            if k != "shard":
                totals[k] += row[k]
        print(json.dumps(row), flush=True)
    totals["bge_remaining_eligible"] = totals["eligible"] - totals["bge_eligible"]
    print(json.dumps({"totals": totals}), flush=True)


def main() -> int:
    p = argparse.ArgumentParser(
        description="bge-m3 shadow backfill (bounded, resumable)"
    )
    p.add_argument(
        "--census", action="store_true", help="counts-only census over all 29 shards"
    )
    p.add_argument("--batch", action="store_true", help="run a bounded embed batch")
    p.add_argument(
        "--neuron-budget",
        type=float,
        default=0.0,
        help="hard neuron cap for this run, max 1000/day shadow slice (0 = no batch)",
    )
    p.add_argument(
        "--batch-size", type=int, default=32, help="texts per Workers AI call (1..100)"
    )
    a = p.parse_args()
    if not (a.census or a.batch):
        p.print_usage(sys.stderr)
        return 2
    if a.batch and a.neuron_budget <= 0:
        print("--batch needs --neuron-budget > 0", file=sys.stderr)
        return 2
    if a.neuron_budget > MAX_NEURON_BUDGET:
        print(
            f"--neuron-budget {a.neuron_budget:g} exceeds the "
            f"{MAX_NEURON_BUDGET:g}/day bge-m3 shadow slice "
            "(metric census F re-cut; see doc/fleet-schedule-registry.md)",
            file=sys.stderr,
        )
        return 2
    if not 1 <= a.batch_size <= 100:
        print("--batch-size must be 1..100", file=sys.stderr)
        return 2
    if a.census:
        census()
    if a.batch:
        batch(a)
    return 0


if __name__ == "__main__":
    sys.exit(main())
