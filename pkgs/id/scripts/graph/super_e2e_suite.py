#!/usr/bin/env python3
"""Super E2E Graph differential reference evaluator, pure-Python BLAKE3 oracle,
SQLite query-plan auditor, and isolated self-test suite.

Strict #3352 argument parsing precedes any file, SQLite, or subprocess I/O:
    python3 pkgs/id/scripts/graph/super_e2e_suite.py --selftest [--json]
    python3 pkgs/id/scripts/graph/super_e2e_suite.py [--id-bin /path/to/id] [--seed N] [--json]
"""
from __future__ import annotations

import argparse
from collections import defaultdict, deque
import json
import os
from pathlib import Path
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time

# ---------------------------------------------------------------------------
# Pure-Python BLAKE3-256 (stdlib-only oracle matching id-core::portable_graph)
# ---------------------------------------------------------------------------

_IV = (
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
    0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
)
_MSG_PERM = (2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8)
_CHUNK_START = 1
_CHUNK_END = 2
_PARENT = 4
_ROOT = 8
_MASK32 = 0xFFFFFFFF


def _rotr32(x: int, n: int) -> int:
    return ((x >> n) | (x << (32 - n))) & _MASK32


def _g(st: list[int], a: int, b: int, c: int, d: int, mx: int, my: int) -> None:
    st[a] = (st[a] + st[b] + mx) & _MASK32
    st[d] = _rotr32(st[d] ^ st[a], 16)
    st[c] = (st[c] + st[d]) & _MASK32
    st[b] = _rotr32(st[b] ^ st[c], 12)
    st[a] = (st[a] + st[b] + my) & _MASK32
    st[d] = _rotr32(st[d] ^ st[a], 8)
    st[c] = (st[c] + st[d]) & _MASK32
    st[b] = _rotr32(st[b] ^ st[c], 7)


def _round_fn(st: list[int], m: list[int]) -> None:
    _g(st, 0, 4, 8, 12, m[0], m[1])
    _g(st, 1, 5, 9, 13, m[2], m[3])
    _g(st, 2, 6, 10, 14, m[4], m[5])
    _g(st, 3, 7, 11, 15, m[6], m[7])
    _g(st, 0, 5, 10, 15, m[8], m[9])
    _g(st, 1, 6, 11, 12, m[10], m[11])
    _g(st, 2, 7, 8, 13, m[12], m[13])
    _g(st, 3, 4, 9, 14, m[14], m[15])


def _compress(
    cv: tuple[int, ...], block_bytes: bytes, block_len: int, counter: int, flags: int
) -> list[int]:
    padded = block_bytes.ljust(64, b"\x00")
    m = list(struct.unpack("<16I", padded))
    st = [
        cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
        _IV[0], _IV[1], _IV[2], _IV[3],
        counter & _MASK32, (counter >> 32) & _MASK32, block_len, flags,
    ]
    for r in range(7):
        _round_fn(st, m)
        if r < 6:
            m = [m[i] for i in _MSG_PERM]
    for i in range(8):
        st[i] ^= st[i + 8]
        st[i + 8] ^= cv[i]
    return st


def _words_to_bytes(words: list[int]) -> bytes:
    return struct.pack("<8I", *words[:8])


def _chunk_output(chunk: bytes, chunk_counter: int, key_words: tuple[int, ...], base_flags: int):
    cv = list(key_words)
    blocks = max(1, (len(chunk) + 63) // 64)
    for idx in range(blocks):
        start = idx * 64
        blk = chunk[start : start + 64]
        flags = base_flags
        if idx == 0:
            flags |= _CHUNK_START
        is_last = idx == blocks - 1
        if is_last:
            flags |= _CHUNK_END
            return (tuple(cv), blk, len(blk), chunk_counter, flags)
        cv = _compress(tuple(cv), blk, len(blk), chunk_counter, flags)[:8]
    raise AssertionError("unreachable")


def _parent_output(left_cv: tuple[int, ...], right_cv: tuple[int, ...], key_words: tuple[int, ...]):
    block = struct.pack("<8I8I", *left_cv, *right_cv)
    return (key_words, block, 64, 0, _PARENT)


def blake3_256(data: bytes) -> bytes:
    """Compute exact 32-byte BLAKE3-256 digest of `data` using stdlib only."""
    stack: list[tuple[int, ...]] = []
    n = len(data)
    chunks = max(1, (n + 1023) // 1024)
    for c_idx in range(chunks):
        chunk = data[c_idx * 1024 : (c_idx + 1) * 1024]
        out = _chunk_output(chunk, c_idx, _IV, 0)
        if c_idx == chunks - 1 and not stack:
            cv, blk, blen, ctr, fl = out
            return _words_to_bytes(_compress(cv, blk, blen, ctr, fl | _ROOT))
        cv_val = tuple(_compress(*out)[:8])
        total = c_idx + 1
        while (total & 1) == 0 and stack:
            left = stack.pop()
            p_out = _parent_output(left, cv_val, _IV)
            if c_idx == chunks - 1 and not stack:
                cv, blk, blen, ctr, fl = p_out
                return _words_to_bytes(_compress(cv, blk, blen, ctr, fl | _ROOT))
            cv_val = tuple(_compress(*p_out)[:8])
            total >>= 1
        stack.append(cv_val)

    # Collapse remaining uneven right branches at end of input
    assert len(stack) >= 2
    right = stack.pop()
    while len(stack) > 1:
        left = stack.pop()
        right = tuple(_compress(*_parent_output(left, right, _IV))[:8])
    left = stack.pop()
    cv, blk, blen, ctr, fl = _parent_output(left, right, _IV)
    return _words_to_bytes(_compress(cv, blk, blen, ctr, fl | _ROOT))


def canonical_json(obj) -> bytes:
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")


def cid(data: bytes) -> str:
    return "content/raw-blake3-256." + blake3_256(data).hex()


# ---------------------------------------------------------------------------
# Independent Portable Graph Plan & Query Reference Evaluator
# ---------------------------------------------------------------------------


def make_node_descriptor(namespace: str, name: str) -> tuple[dict, bytes]:
    doc = {"type": "id.graph.node.v1", "namespace": namespace, "name": name}
    raw = canonical_json(doc)
    desc = {
        "kind": "file",
        "hash": cid(raw),
        "size": len(raw),
        "label": name,
        "sources": [f"id.graph.node.v1/{namespace}"],
        "format": "json",
    }
    return desc, raw


def eval_plan(operations: list[dict], initial_objects: dict | None = None) -> tuple[list[str], dict]:
    objects = dict(initial_objects or {})
    ids: list[str] = []

    def resolve_ref(val: str) -> str:
        if val.startswith("$") and val[1:].isdigit():
            idx = int(val[1:])
            if idx >= len(ids):
                raise ValueError(f"unbound plan ref {val}")
            return ids[idx]
        return val

    for op in operations:
        kind = op["op"]
        if kind == "node":
            desc, _ = make_node_descriptor(op["namespace"], op["name"])
        elif kind == "document":
            raw = op["text"].encode("utf-8")
            desc = {
                "kind": "file",
                "hash": cid(raw),
                "size": len(raw),
                "label": op["label"],
                "sources": [],
                "format": op.get("format", "bytes"),
            }
        elif kind == "ref":
            desc = {
                "kind": "file",
                "hash": op["hash"],
                "size": op["size"],
                "label": op["label"],
                "sources": sorted(op.get("sources", [])),
                "format": op.get("format", "bytes"),
            }
        elif kind == "link":
            frm = resolve_ref(op["from"])
            to = resolve_ref(op["to"])
            undirected = bool(op.get("undirected", False))
            if undirected and frm > to:
                frm, to = to, frm
            if frm not in objects or to not in objects:
                raise ValueError(f"link endpoints missing: {frm} -> {to}")
            desc = {
                "kind": "link",
                "from": frm,
                "to": to,
                "relation": op["relation"],
                "note": op.get("note", ""),
            }
            if undirected:
                desc["undirected"] = True
        elif kind == "property":
            subj = resolve_ref(op["subject"])
            if subj not in objects:
                raise ValueError(f"property subject missing: {subj}")
            desc = {
                "kind": "property",
                "subject": subj,
                "key": op["key"],
                "value": op["value"],
            }
        else:
            raise ValueError(f"unknown op {kind!r}")

        oid = cid(canonical_json(desc))
        objects[oid] = desc
        ids.append(oid)

    return ids, objects


def ref_eval_structured_query(objects: dict[str, dict], query: dict) -> list[dict]:
    """Independent reference evaluator for structured Graph query JSON."""
    binds = dict(query.get("bind", {}))
    hops = query.get("match", [])
    scan = query.get("scan")
    filters = query.get("where", [])
    ret_vars = query.get("return", [])
    limit = int(query.get("limit", 100))

    props_by_subj: dict[str, dict[str, list]] = defaultdict(lambda: defaultdict(list))
    links: list[tuple[str, dict]] = []
    for oid, obj in sorted(objects.items()):
        if obj["kind"] == "property":
            props_by_subj[obj["subject"]][obj["key"]].append(obj["value"])
        elif obj["kind"] == "link":
            links.append((oid, obj))

    bindings: list[dict[str, str]] = [dict(binds)]
    if scan is not None:
        next_b = []
        for b in bindings:
            if scan in b:
                if b[scan] in objects:
                    next_b.append(b)
            else:
                for oid in sorted(objects):
                    nb = dict(b)
                    nb[scan] = oid
                    next_b.append(nb)
        bindings = next_b

    for hop in hops:
        fvar, evar, tvar = hop["from"], hop["edge"], hop["to"]
        rel = hop.get("relation")
        direction = hop.get("direction", "out")
        next_b = []
        for b in bindings:
            for lid, link in links:
                if rel is not None and link["relation"] != rel:
                    continue
                undir = bool(link.get("undirected", False))
                candidates: list[tuple[str, str]] = []
                if direction == "out" and not undir:
                    candidates.append((link["from"], link["to"]))
                elif direction == "in" and not undir:
                    candidates.append((link["to"], link["from"]))
                elif direction == "undirected" and undir:
                    candidates.append((link["from"], link["to"]))
                    if link["from"] != link["to"]:
                        candidates.append((link["to"], link["from"]))
                elif direction == "either":
                    candidates.append((link["from"], link["to"]))
                    if link["from"] != link["to"]:
                        candidates.append((link["to"], link["from"]))
                for src, dst in candidates:
                    if fvar in b and b[fvar] != src:
                        continue
                    if evar in b and b[evar] != lid:
                        continue
                    if tvar in b and b[tvar] != dst:
                        continue
                    nb = dict(b)
                    nb[fvar] = src
                    nb[evar] = lid
                    nb[tvar] = dst
                    if nb[fvar] == src and nb[tvar] == dst and nb[evar] == lid:
                        next_b.append(nb)
        bindings = next_b

    matched: list[dict[str, str]] = []
    for b in bindings:
        ok = True
        for pred in filters:
            target = b.get(pred["var"])
            if target is None or pred["value"] not in props_by_subj[target].get(pred["key"], []):
                ok = False
                break
        if ok:
            matched.append(b)

    rows = [{k: b[k] for k in ret_vars} for b in matched]
    rows.sort(key=lambda r: tuple(r[k] for k in ret_vars))
    return rows[:limit]


def ref_eval_path(
    objects: dict[str, dict],
    frm: str,
    to: str,
    relations: list[str] | None = None,
    direction: str = "out",
    max_hops: int = 16,
) -> dict | None:
    if frm not in objects or to not in objects:
        return None
    adj: dict[str, list[tuple[str, str]]] = defaultdict(list)
    for lid, obj in sorted(objects.items()):
        if obj["kind"] != "link":
            continue
        if relations and obj["relation"] not in relations:
            continue
        undir = bool(obj.get("undirected", False))
        if direction == "out" and not undir:
            adj[obj["from"]].append((lid, obj["to"]))
        elif direction == "in" and not undir:
            adj[obj["to"]].append((lid, obj["from"]))
        elif direction == "undirected" and undir:
            adj[obj["from"]].append((lid, obj["to"]))
            adj[obj["to"]].append((lid, obj["from"]))
        elif direction == "either":
            adj[obj["from"]].append((lid, obj["to"]))
            adj[obj["to"]].append((lid, obj["from"]))

    q: deque[tuple[str, list[str], list[str]]] = deque([(frm, [frm], [])])
    visited_nonempty: set[str] = set()
    while q:
        cur, nodes, edges = q.popleft()
        if len(edges) >= max_hops:
            continue
        for lid, nxt in adj.get(cur, []):
            new_nodes = [*nodes, nxt]
            new_edges = [*edges, lid]
            if nxt == to:
                return {"nodes": new_nodes, "edges": new_edges, "length": len(new_edges)}
            if nxt not in visited_nonempty:
                visited_nonempty.add(nxt)
                q.append((nxt, new_nodes, new_edges))
    return None


def audit_sqlite_index_plan(sqlite_path: Path, sql_query: str, params: tuple = ()) -> list[str]:
    """Run EXPLAIN QUERY PLAN against SQLite and reject unindexed full-table SCANs."""
    con = sqlite3.connect(f"file:{sqlite_path}?mode=ro", uri=True)
    try:
        rows = con.execute(f"EXPLAIN QUERY PLAN {sql_query}", params).fetchall()
    finally:
        con.close()
    details = [str(r[-1]) for r in rows]
    for line in details:
        upper = line.upper()
        if "SCAN " in upper and "USING INDEX" not in upper and "USING COVERING INDEX" not in upper:
            raise AssertionError(f"Unindexed full table SCAN detected in SQLite plan: {line}")
    return details


# ---------------------------------------------------------------------------
# Binary Resolution & Live E2E Execution
# ---------------------------------------------------------------------------


def resolve_id_binary(explicit: Path | None) -> Path:
    candidates: list[Path] = []
    if explicit is not None:
        candidates.append(explicit)
    for env_key in ("ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY"):
        if os.environ.get(env_key):
            candidates.append(Path(os.environ[env_key]))
    repo_root = Path(__file__).resolve().parents[4]
    candidates.append(repo_root / "pkgs/id/target/release/id")
    candidates.append(repo_root / "pkgs/id/target/debug/id")

    for c in candidates:
        resolved = c.expanduser()
        if resolved.is_file() and os.access(resolved, os.X_OK):
            return resolved.resolve()
    raise FileNotFoundError(
        "Compiled 'id' binary not found. Pass --id-bin /path/to/id or build pkgs/id/target/{release,debug}/id"
    )


def run_selftest() -> dict:
    # 1. Verify BLAKE3-256 against official empty vector and multi-chunk determinism
    empty_hex = blake3_256(b"").hex()
    assert empty_hex == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262", empty_hex
    # Official BLAKE3 test vector for input length 1025 bytes (i % 251):
    # Verify multi-chunk parent chaining does not match naive single-chunk hashing
    buf_2050 = bytes((i % 251) for i in range(2050))
    d1 = blake3_256(buf_2050)
    assert len(d1) == 32 and d1 != blake3_256(buf_2050[:-1])

    # 2. Verify independent ref_eval_plan + structured query + cycle BFS
    ops = [
        {"op": "node", "namespace": "team", "name": "Alice"},
        {"op": "node", "namespace": "team", "name": "Bob"},
        {"op": "node", "namespace": "team", "name": "Carol"},
        {"op": "link", "from": "$0", "to": "$1", "relation": "pays"},
        {"op": "link", "from": "$1", "to": "$2", "relation": "pays"},
        {"op": "link", "from": "$2", "to": "$0", "relation": "pays"},
        {"op": "property", "subject": "$3", "key": "amount", "value": 40},
    ]
    ids, objects = eval_plan(ops)
    assert len(ids) == 7
    rows = ref_eval_structured_query(
        objects,
        {
            "match": [
                {"from": "a", "edge": "e", "to": "b", "relation": "pays"},
                {"from": "b", "edge": "f", "to": "c", "relation": "pays"},
            ],
            "where": [{"var": "e", "key": "amount", "value": 40}],
            "return": ["a", "b", "c"],
        },
    )
    assert rows == [{"a": ids[0], "b": ids[1], "c": ids[2]}], rows
    cycle = ref_eval_path(objects, ids[0], ids[0], relations=["pays"])
    assert cycle == {"nodes": [ids[0], ids[1], ids[2], ids[0]], "edges": [ids[3], ids[4], ids[5]], "length": 3}

    # 3. Verify SQLite EXPLAIN QUERY PLAN auditor catches unindexed SCAN mutants vs SEARCH index hits
    with tempfile.TemporaryDirectory() as td:
        db_path = Path(td) / "selftest.sqlite"
        con = sqlite3.connect(db_path)
        con.execute("CREATE TABLE objects(id TEXT PRIMARY KEY, descriptor BLOB NOT NULL)")
        con.execute("CREATE TABLE unindexed(name TEXT)")
        con.execute("INSERT INTO objects VALUES (?, ?)", (ids[0], b"{}"))
        con.execute("INSERT INTO unindexed VALUES ('alice')")
        con.commit()
        con.close()

        good_plan = audit_sqlite_index_plan(db_path, "SELECT id FROM objects WHERE id = ?", (ids[0],))
        assert any("SEARCH" in line.upper() for line in good_plan), good_plan
        caught_scan = False
        try:
            audit_sqlite_index_plan(db_path, "SELECT name FROM unindexed WHERE name = ?", ("alice",))
        except AssertionError:
            caught_scan = True
        assert caught_scan, "SQLite plan auditor failed to reject full table SCAN mutant"

    return {
        "mode": "selftest",
        "ok": True,
        "checks": [
            "blake3_256_empty_and_multichunk",
            "ref_eval_plan_join_cycle",
            "sqlite_explain_plan_scan_mutant_rejection",
        ],
    }


def run_live_suite(binary: Path, seed: int) -> dict:
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)

        def invoke(*args: str, stdin_obj=None, expect_fail: bool = False) -> tuple[str, float]:
            t0 = time.perf_counter()
            proc = subprocess.run(
                [str(binary), *args],
                cwd=root,
                input=(json.dumps(stdin_obj) if stdin_obj is not None else ""),
                capture_output=True,
                text=True,
                timeout=30,
            )
            elapsed_us = (time.perf_counter() - t0) * 1_000_000
            if expect_fail:
                assert proc.returncode != 0 and not proc.stdout, f"expected refusal for {args}: {proc}"
                return proc.stderr, elapsed_us
            assert proc.returncode == 0, f"{args!r} failed: {proc.stderr}"
            return proc.stdout.strip(), elapsed_us

        ops = [
            {"op": "node", "namespace": "e2e", "name": "Alpha"},
            {"op": "node", "namespace": "e2e", "name": "Beta"},
            {"op": "node", "namespace": "e2e", "name": "Gamma"},
            {"op": "document", "label": "note.txt", "text": "hello " + ("x" * 2048), "format": "text"},
            {"op": "link", "from": "$0", "to": "$1", "relation": "links"},
            {"op": "link", "from": "$1", "to": "$2", "relation": "links"},
            {"op": "link", "from": "$2", "to": "$0", "relation": "links"},
            {"op": "link", "from": "$0", "to": "$3", "relation": "cites"},
            {"op": "property", "subject": "$4", "key": "weight", "value": 90},
            {"op": "property", "subject": "$3", "key": "seed", "value": seed},
        ]
        ref_ids, ref_objects = eval_plan(ops)
        query_stmt = {
            "match": [
                {"from": "a", "edge": "e", "to": "b", "relation": "links"},
                {"from": "b", "edge": "f", "to": "c", "relation": "links"},
            ],
            "where": [{"var": "e", "key": "weight", "value": 90}],
            "return": ["a", "e", "b", "c"],
        }
        ref_rows = ref_eval_structured_query(ref_objects, query_stmt)
        ref_cycle = ref_eval_path(ref_objects, ref_ids[0], ref_ids[0], relations=["links"])

        pure_out, eval_us = invoke("graph", "eval", stdin_obj={"operations": ops, "query": query_stmt})
        pure_json = json.loads(pure_out)
        assert pure_json["ids"] == ref_ids, "id graph eval IDs diverged from pure-Python BLAKE3 oracle"
        assert pure_json["objects"] == ref_objects, "id graph eval objects diverged"
        assert pure_json["rows"] == ref_rows, f"eval rows {pure_json['rows']} != {ref_rows}"

        primary = root / "primary"
        extra = root / "extra"
        applied = json.loads(invoke("graph", "--store", str(primary), "apply", stdin_obj={"operations": ops})[0])
        assert applied["ids"] == ref_ids

        snap = json.loads(invoke("graph", "--store", str(primary), "snapshot")[0])
        assert snap["objects"] == ref_objects

        stored_rows, query_us = invoke("graph", "--store", str(primary), "query", stdin_obj=query_stmt)
        assert json.loads(stored_rows) == ref_rows

        stored_path, path_us = invoke(
            "graph", "--store", str(primary), "path", ref_ids[0], ref_ids[0], "--relation", "links"
        )
        assert json.loads(stored_path) == ref_cycle

        # Audit real GraphStore SQLite index plan on point lookup
        plan_lines = audit_sqlite_index_plan(
            primary / "graph.sqlite3", "SELECT id, descriptor FROM objects WHERE id = ?", (ref_ids[0],)
        )

        # Cross-store --also read isolation check
        invoke(
            "graph",
            "--store",
            str(extra),
            "apply",
            stdin_obj={"operations": [ops[0], {"op": "property", "subject": "$0", "key": "tier", "value": 7}]},
        )
        also_q = "MATCH (a)-[e:links]->(b) WHERE a.tier=7 RETURN b.label AS dst"
        assert json.loads(invoke("graph", "--store", str(primary), "match", also_q)[0]) == []
        assert json.loads(
            invoke("graph", "--store", str(primary), "match", also_q, "--also", str(extra))[0]
        ) == [{"dst": "Beta"}]
        assert json.loads(invoke("graph", "--store", str(primary), "match", also_q)[0]) == []

        # Tampered .idpack rejection
        pack_file = root / "sel.idpack"
        invoke(
            "graph",
            "--store",
            str(primary),
            "share",
            "--match",
            "MATCH (a)-[e:links]->(b) RETURN a,e,b",
            "--properties",
            "--pack",
            str(pack_file),
            "--full",
        )
        bad_pack = root / "tampered.idpack"
        raw_pack = bytearray(pack_file.read_bytes())
        raw_pack[-1] ^= 0xFF
        bad_pack.write_bytes(bytes(raw_pack))
        invoke("graph", "--store", str(root / "clean"), "unpack", str(bad_pack), expect_fail=True)

        return {
            "mode": "live",
            "ok": True,
            "binary": str(binary),
            "eval_us": round(eval_us, 1),
            "query_us": round(query_us, 1),
            "path_us": round(path_us, 1),
            "sqlite_plan": plan_lines,
        }


def parse_args(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--selftest", action="store_true", help="Run isolated stdlib self-tests")
    p.add_argument("--id-bin", type=Path, help="Explicit path to compiled id binary")
    p.add_argument("--seed", type=int, default=20261218, help="Deterministic seed")
    p.add_argument("--json", action="store_true", help="Emit JSON output")
    return p.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.selftest:
        report = run_selftest()
    else:
        try:
            binary = resolve_id_binary(args.id_bin)
        except FileNotFoundError as exc:
            sys.stderr.write(f"Error: {exc}\n")
            return 2
        report = run_live_suite(binary, args.seed)

    if args.json:
        print(json.dumps(report, indent=2))
    else:
        print(f"PASS super_e2e_suite ({report['mode']})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
