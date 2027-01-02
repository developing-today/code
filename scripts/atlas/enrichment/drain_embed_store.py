#!/usr/bin/env python3
"""Idempotent drain of the ai-router KV `embed-store:*` queue into Atlas.

The ai-router stores every embed in Atlas (`router_embeds` in the
`atlas-core-internal-fleet-repos-01` shard) and only falls back to the
`METER` KV queue when the Turso write fails (#37249). Records that
reached that queue contain the already-computed vector, so draining
them costs $0 in model spend: this tool reads each queued JSON record,
upserts it into `router_embeds` with `INSERT OR REPLACE` keyed on
(content_hash, space, model), reads the row back, and only then deletes
the KV key. A rerun with an empty queue is a no-op; a rerun with a
leftover key re-upserts the same row.

Secrets by name only (values never printed):
`cloudflare.api-token-account-wide` (KV API) and
`turso.atlas-core-internal-fleet-repos-01-token` (shard write). The
secret content tier is never opened; blocked tiers keep hash+vector
only, exactly as the router stored them.

Operator-script contract (#3352): the whole command line is declared
and parsed strictly before any network call; unknown arguments exit 2.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import urllib.parse
import urllib.request

ACCOUNT_ID = "234b866b99ce2b142d7963d8d139cbfa"
KV_NAMESPACE = "4a2e799ffaa34a25a74192a2ae4286e0"  # ai-router METER binding
SHARD = "atlas-core-internal-fleet-repos-01"
PREFIX = "embed-store:"

CREATE_TABLE = """CREATE TABLE IF NOT EXISTS router_embeds (
  content_hash TEXT NOT NULL, space TEXT NOT NULL, model TEXT NOT NULL,
  dims INTEGER NOT NULL, vector_json TEXT NOT NULL, category TEXT NOT NULL,
  kind TEXT NOT NULL, confidence REAL, sensitivity TEXT NOT NULL,
  text TEXT, created_at TEXT NOT NULL,
  PRIMARY KEY (content_hash, space, model))"""


def secret(name: str) -> str:
    return subprocess.run(
        ["fleet", "secrets", "get", name], capture_output=True, text=True, check=True
    ).stdout.strip()


def http(method: str, url: str, token: str, body=None, raw: bool = False):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(
        url,
        data=data,
        method=method,
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
        },
    )
    with urllib.request.urlopen(req, timeout=90) as resp:
        data = resp.read()
        return data if raw else json.loads(data)


def turso(sql: str, args: list | None = None) -> list[dict]:
    token = secret(f"turso.{SHARD}-token")
    stmt: dict = {"sql": sql}
    if args:
        stmt["args"] = [
            {"type": "null"}
            if a is None
            else {"type": "integer", "value": str(a)}
            if isinstance(a, int)
            else {"type": "float", "value": a}
            if isinstance(a, float)
            else {"type": "text", "value": str(a)}
            for a in args
        ]
    payload = http(
        "POST",
        f"https://{SHARD}-dezren39.aws-us-east-1.turso.io/v2/pipeline",
        token,
        {"requests": [{"type": "execute", "stmt": stmt}, {"type": "close"}]},
    )
    result = payload["results"][0]
    if result["type"] == "error":
        raise RuntimeError(result["error"].get("message"))
    res = result["response"]["result"]
    cols = [c["name"] for c in res["cols"]]
    return [
        {
            cols[i]: (c["value"] if c["type"] != "null" else None)
            for i, c in enumerate(row)
        }
        for row in res["rows"]
    ]


def valid_record(r: dict) -> None:
    """Refuse a malformed queued record rather than write a broken row."""
    for key in ("content_hash", "space", "model", "dims", "vector"):
        if key not in r:
            raise ValueError(f"queued record missing {key}")
    if not isinstance(r["vector"], list) or len(r["vector"]) != int(r["dims"]):
        raise ValueError(f"vector/dims mismatch in {r['content_hash']}")


def main() -> int:
    p = argparse.ArgumentParser(description="Drain KV embed-store queue into Atlas")
    p.add_argument("--dry-run", action="store_true", help="list keys, write nothing")
    a = p.parse_args()
    cf = secret("cloudflare.api-token-account-wide")
    base = (
        f"https://api.cloudflare.com/client/v4/accounts/{ACCOUNT_ID}"
        f"/storage/kv/namespaces/{KV_NAMESPACE}"
    )
    keys = http(
        "GET", f"{base}/keys?prefix={urllib.parse.quote(PREFIX)}&limit=1000", cf
    )["result"]
    print(json.dumps({"queue_depth_before": len(keys)}), flush=True)
    if a.dry_run:
        print(json.dumps([k["name"] for k in keys]), flush=True)
        return 0
    turso(CREATE_TABLE)
    drained = 0
    for k in keys:
        key = k["name"]
        record = json.loads(
            http(
                "GET", f"{base}/values/{urllib.parse.quote(key, safe='')}", cf, raw=True
            )
        )
        valid_record(record)
        turso(
            "INSERT OR REPLACE INTO router_embeds VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            [
                record["content_hash"],
                record["space"],
                record["model"],
                int(record["dims"]),
                json.dumps(record["vector"]),
                record.get("category") or "",
                record.get("kind") or "",
                float(record.get("confidence") or 0),
                record.get("sensitivity") or "unspecified",
                record.get("text"),
                record.get("created_at"),
            ],
        )
        got = turso(
            "SELECT content_hash,space,model,dims,length(vector_json) n "
            "FROM router_embeds WHERE content_hash=? AND space=? AND model=?",
            [record["content_hash"], record["space"], record["model"]],
        )
        if not got:
            raise SystemExit(f"read-back failed for {key}; key left in place")
        http(
            "DELETE", f"{base}/values/{urllib.parse.quote(key, safe='')}", cf, raw=True
        )
        drained += 1
        print(json.dumps({"drained": key, "row": got[0]}), flush=True)
    remaining = http(
        "GET", f"{base}/keys?prefix={urllib.parse.quote(PREFIX)}&limit=1000", cf
    )["result"]
    print(
        json.dumps(
            {
                "queue_depth_before": len(keys),
                "drained": drained,
                "queue_depth_after": len(remaining),
                "router_embeds_rows": turso("SELECT COUNT(*) n FROM router_embeds")[0][
                    "n"
                ],
            }
        ),
        flush=True,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
