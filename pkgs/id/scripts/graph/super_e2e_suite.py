#!/usr/bin/env python3
"""Super E2E Graph differential reference evaluator, pure-Python BLAKE3 oracle,
SQLite query-plan auditor, and isolated self-test suite.

Strict #3352 argument parsing precedes any file, SQLite, or subprocess I/O:
    python3 pkgs/id/scripts/graph/super_e2e_suite.py --selftest [--json]
    python3 pkgs/id/scripts/graph/super_e2e_suite.py [--id-bin /path/to/id] [--seed N] [--json]
All unknown flags, positionals, empty --id-bin values, duplicate options,
and --selftest combined with --id-bin exit 2. Explicit --id-bin never falls
back to env vars or repo build directories.
"""
from __future__ import annotations

import argparse
from collections import defaultdict, deque
import contextlib
import io
import json
import math
import os
from pathlib import Path
import sqlite3
import struct
import subprocess
import sys
import tempfile
import time
from urllib.parse import quote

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


_MAX_SAFE_INT = (1 << 53) - 1
_VALID_DIRECTIONS = frozenset(("out", "in", "undirected", "either"))


def _validate_canonical_value(obj) -> None:
    if obj is None or isinstance(obj, bool):
        return
    if isinstance(obj, int):
        return
    if isinstance(obj, float):
        if not math.isfinite(obj):
            raise ValueError(f"non-finite float forbidden in canonical JSON: {obj!r}")
        if obj == 0.0 and math.copysign(1.0, obj) < 0:
            raise ValueError("negative zero (-0.0) forbidden in canonical JSON")
        return
    if isinstance(obj, str):
        # Reject lone UTF-16 surrogates that cannot encode cleanly as UTF-8.
        obj.encode("utf-8")
        return
    if isinstance(obj, (list, tuple)):
        for item in obj:
            _validate_canonical_value(item)
        return
    if isinstance(obj, dict):
        for k, v in obj.items():
            if not isinstance(k, str):
                raise ValueError(f"canonical JSON object keys must be strings, got {type(k).__name__}")
            k.encode("utf-8")
            _validate_canonical_value(v)
        return
    raise ValueError(f"unsupported canonical JSON type: {type(obj).__name__}")


def _validate_property_value(val) -> None:
    if isinstance(val, bool):
        return
    if isinstance(val, int):
        if val < -_MAX_SAFE_INT or val > _MAX_SAFE_INT:
            raise ValueError(f"property integer out of safe range: {val}")
        return
    if isinstance(val, str):
        raw = val.encode("utf-8")
        if len(raw) > 4096:
            raise ValueError(f"property string exceeds 4096 UTF-8 bytes ({len(raw)})")
        return
    raise ValueError("expected boolean, safe integer or string up to 4096 bytes")


def _typed_key(val) -> tuple:
    if isinstance(val, bool):
        return ("bool", val)
    if isinstance(val, int):
        return ("int", val)
    if isinstance(val, float):
        return ("float", val)
    if isinstance(val, str):
        return ("str", val)
    return (type(val).__name__, canonical_json(val))


def canonical_json(obj) -> bytes:
    _validate_canonical_value(obj)
    return json.dumps(
        obj,
        sort_keys=True,
        separators=(",", ":"),
        ensure_ascii=False,
        allow_nan=False,
    ).encode("utf-8")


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
            _validate_property_value(op["value"])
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
    raw_limit = query.get("limit", 100)
    if isinstance(raw_limit, bool) or not isinstance(raw_limit, int):
        raise ValueError(f"limit must be a non-negative integer, got {raw_limit!r}")
    if raw_limit < 0:
        raise ValueError(f"limit must be non-negative, got {raw_limit}")
    limit = raw_limit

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
        if direction not in _VALID_DIRECTIONS:
            raise ValueError(f"invalid direction {direction!r}")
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
            if target is None:
                ok = False
                break
            want = _typed_key(pred["value"])
            vals = props_by_subj[target].get(pred["key"], [])
            if not any(_typed_key(v) == want for v in vals):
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
    if direction not in _VALID_DIRECTIONS:
        raise ValueError(f"invalid direction {direction!r}")
    if isinstance(max_hops, bool) or not isinstance(max_hops, int) or max_hops < 0:
        raise ValueError(f"max_hops must be a non-negative integer, got {max_hops!r}")
    allowed_relations: set[str] | None = None
    if relations is not None:
        if not isinstance(relations, (list, tuple, set, frozenset)):
            raise ValueError(
                f"relations must be a list, tuple, set, or frozenset of strings, got {type(relations).__name__}"
            )
        allowed_relations = set()
        for rel in relations:
            if not isinstance(rel, str):
                raise ValueError(f"relations entries must be strings, got {type(rel).__name__}")
            allowed_relations.add(rel)
    if frm not in objects or to not in objects:
        return None
    adj: dict[str, list[tuple[str, str]]] = defaultdict(list)
    for lid, obj in sorted(objects.items()):
        if obj["kind"] != "link":
            continue
        if allowed_relations is not None and obj["relation"] not in allowed_relations:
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
    """Run EXPLAIN QUERY PLAN against SQLite and reject full-table or full-index SCANs."""
    uri_path = quote(str(sqlite_path.resolve()), safe="/")
    con = sqlite3.connect(f"file:{uri_path}?mode=ro", uri=True)
    try:
        has_const_row_table = (
            con.execute(
                "SELECT 1 FROM sqlite_master WHERE type IN ('table', 'view') AND LOWER(name) = 'constant row'"
            ).fetchone()
            is not None
        )
        rows = con.execute(f"EXPLAIN QUERY PLAN {sql_query}", params).fetchall()
    finally:
        con.close()
    details = [str(r[-1]) for r in rows]
    for line in details:
        upper = line.upper()
        if "SCAN " in upper and (line != "SCAN CONSTANT ROW" or has_const_row_table):
            raise AssertionError(f"Full SCAN detected in SQLite plan: {line}")
    return details


# ---------------------------------------------------------------------------
# Binary Resolution & Live E2E Execution
# ---------------------------------------------------------------------------


def resolve_id_binary(explicit: Path | None) -> Path:
    if explicit is not None:
        resolved = explicit.expanduser()
        if not (resolved.is_file() and os.access(resolved, os.X_OK)):
            raise FileNotFoundError(
                f"Explicit --id-bin '{explicit}' does not exist or is not executable"
            )
        return resolved.resolve()

    for env_key in ("ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY"):
        if env_key in os.environ:
            raw_env = os.environ[env_key]
            if not raw_env.strip():
                raise ValueError(f"Explicit env {env_key} is empty or whitespace-only")
            resolved = Path(raw_env).expanduser()
            if not (resolved.is_file() and os.access(resolved, os.X_OK)):
                raise FileNotFoundError(
                    f"Explicit env {env_key}={raw_env!r} does not exist, is not a file, or is not executable"
                )
            return resolved.resolve()

    repo_root = Path(__file__).resolve().parents[4]
    # Prefer debug before release to avoid picking up stale release builds.
    candidates = [
        repo_root / "pkgs/id/target/debug/id",
        repo_root / "pkgs/id/target/release/id",
    ]
    for c in candidates:
        resolved = c.expanduser()
        if resolved.is_file() and os.access(resolved, os.X_OK):
            return resolved.resolve()
    raise FileNotFoundError(
        "Compiled 'id' binary not found. Pass --id-bin /path/to/id or build pkgs/id/target/{debug,release}/id"
    )


def run_selftest() -> dict:
    # 1. Verify BLAKE3-256 against exact known vectors (0B, 1025B, 2050B with i % 251)
    empty_hex = blake3_256(b"").hex()
    assert empty_hex == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262", empty_hex
    buf_1025 = bytes((i % 251) for i in range(1025))
    hex_1025 = blake3_256(buf_1025).hex()
    assert hex_1025 == "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444", hex_1025
    buf_2050 = bytes((i % 251) for i in range(2050))
    hex_2050 = blake3_256(buf_2050).hex()
    assert hex_2050 == "22bcb0fb57afafab8a092ac853d600925c2b6564445e876d6fb1ae8fbd973b62", hex_2050
    assert hex_2050 != blake3_256(buf_2050[:-1]).hex()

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

    # 2b. Verify strict bool/int typing, edge-case guards, and canonical JSON rejection
    bool_ops = [
        {"op": "node", "namespace": "t", "name": "N"},
        {"op": "property", "subject": "$0", "key": "flag", "value": 1},
        {"op": "property", "subject": "$0", "key": "zflag", "value": False},
    ]
    b_ids, b_objs = eval_plan(bool_ops)
    assert len(ref_eval_structured_query(b_objs, {"scan": "x", "where": [{"var": "x", "key": "flag", "value": True}], "return": ["x"]})) == 0
    assert len(ref_eval_structured_query(b_objs, {"scan": "x", "where": [{"var": "x", "key": "flag", "value": 1}], "return": ["x"]})) == 1
    assert len(ref_eval_structured_query(b_objs, {"scan": "x", "where": [{"var": "x", "key": "zflag", "value": False}], "return": ["x"]})) == 1
    assert len(ref_eval_structured_query(b_objs, {"scan": "x", "where": [{"var": "x", "key": "zflag", "value": 0}], "return": ["x"]})) == 0
    assert ref_eval_path(objects, ids[0], ids[0], relations=[]) is None
    for bad_call in (
        lambda: ref_eval_structured_query(objects, {"limit": -1, "return": []}),
        lambda: ref_eval_path(objects, ids[0], ids[0], direction="sideways"),
        lambda: ref_eval_path(objects, ids[0], ids[0], relations="pays_extra"),  # type: ignore[arg-type]
        lambda: ref_eval_path(objects, ids[0], ids[0], relations=b"pays"),  # type: ignore[arg-type]
        lambda: ref_eval_path(objects, ids[0], ids[0], relations={"pays": 1}),  # type: ignore[arg-type]
        lambda: ref_eval_path(objects, ids[0], ids[0], relations=memoryview(b"pays")),  # type: ignore[arg-type]
        lambda: ref_eval_path(objects, ids[0], ids[0], max_hops=-1),
        lambda: ref_eval_path(objects, ids[0], ids[0], max_hops=True),
        lambda: canonical_json({"bad": float("nan")}),
        lambda: canonical_json({"bad": -0.0}),
        lambda: canonical_json({"bad": "\ud800"}),
        lambda: eval_plan([{"op": "node", "namespace": "t", "name": "N"}, {"op": "property", "subject": "$0", "key": "k", "value": 1.0}]),
        lambda: eval_plan([{"op": "node", "namespace": "t", "name": "N"}, {"op": "property", "subject": "$0", "key": "k", "value": (1 << 53) + 1}]),
    ):
        try:
            bad_call()
        except ValueError:
            pass
        else:
            raise AssertionError("Expected ValueError on invalid JSON/query edge case")

    # 2c. Verify --seed safe integer bounds exit 2 via parse_args without Traceback
    for bad_seed in ("-0", str(_MAX_SAFE_INT + 1), str(-(_MAX_SAFE_INT + 1))):
        caught_exit = False
        try:
            with contextlib.redirect_stderr(io.StringIO()):
                parse_args(["--seed", bad_seed])
        except SystemExit as exc:
            caught_exit = exc.code == 2
        assert caught_exit, f"Expected exit 2 for out-of-range --seed {bad_seed}"

    # 3. Verify SQLite EXPLAIN QUERY PLAN auditor catches unindexed, covering-index, and
    # misleadingly named "constant row" table SCANs, allows SCAN CONSTANT ROW, and handles URI chars.
    with tempfile.TemporaryDirectory() as td:
        db_path = Path(td) / "self?test#1%2.sqlite"
        con = sqlite3.connect(db_path)
        con.execute("CREATE TABLE objects(id TEXT PRIMARY KEY, descriptor BLOB NOT NULL)")
        con.execute("CREATE TABLE unindexed(name TEXT)")
        con.execute("CREATE TABLE idx_scan(a INT, b INT)")
        con.execute("CREATE INDEX idx_scan_ab ON idx_scan(a, b)")
        con.execute("INSERT INTO objects VALUES (?, ?)", (ids[0], b"{}"))
        con.execute("INSERT INTO unindexed VALUES ('alice')")
        con.execute("INSERT INTO idx_scan VALUES (1, 2)")
        con.commit()
        con.close()

        good_plan = audit_sqlite_index_plan(db_path, "SELECT id FROM objects WHERE id = ?", (ids[0],))
        assert any("SEARCH" in line.upper() for line in good_plan), good_plan
        const_plan = audit_sqlite_index_plan(db_path, "SELECT 1")
        assert any("CONSTANT ROW" in line.upper() for line in const_plan), const_plan
        for bad_sql, bad_params in (
            ("SELECT name FROM unindexed WHERE name = ?", ("alice",)),
            ("SELECT a, b FROM idx_scan ORDER BY a", ()),
        ):
            caught_scan = False
            try:
                audit_sqlite_index_plan(db_path, bad_sql, bad_params)
            except AssertionError:
                caught_scan = True
            assert caught_scan, f"SQLite plan auditor failed to reject SCAN mutant: {bad_sql}"

        for tbl_name in ("constant row", "CONSTANT ROW"):
            db_const = Path(td) / f"const_{'upper' if tbl_name.isupper() else 'lower'}.sqlite"
            con_c = sqlite3.connect(db_const)
            con_c.execute(f'CREATE TABLE "{tbl_name}"(x INT)')
            con_c.execute(f'INSERT INTO "{tbl_name}" VALUES (1)')
            con_c.commit()
            con_c.close()
            caught_const_tbl = False
            try:
                audit_sqlite_index_plan(db_const, f'SELECT x FROM "{tbl_name}"')
            except AssertionError:
                caught_const_tbl = True
            assert caught_const_tbl, f'SQLite plan auditor failed to reject SCAN on table "{tbl_name}"'

        # 4. Verify resolve_id_binary(None) fails closed on invalid explicit env vars
        non_exec = Path(td) / "not_exec"
        non_exec.write_text("hi", encoding="utf-8")
        non_exec.chmod(0o644)
        missing_path = Path(td) / "missing_id"
        saved_env = {k: os.environ.get(k) for k in ("ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY")}
        try:
            for k in ("ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY"):
                for env_k in ("ID_BIN", "CARGO_BIN_EXE_id", "ID_BINARY"):
                    os.environ.pop(env_k, None)
                for bad_val in ("", "   ", str(missing_path), td, str(non_exec)):
                    os.environ[k] = bad_val
                    failed_closed = False
                    try:
                        resolve_id_binary(None)
                    except (FileNotFoundError, ValueError) as exc:
                        failed_closed = k in str(exc)
                    assert failed_closed, f"resolve_id_binary did not fail closed for {k}={bad_val!r}"
        finally:
            for k, old_v in saved_env.items():
                if old_v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = old_v

    return {
        "mode": "selftest",
        "ok": True,
        "checks": [
            "blake3_256_exact_vectors_0_1025_2050",
            "ref_eval_plan_join_cycle_typed_equality_and_arg_guards",
            "seed_safe_integer_bounds",
            "sqlite_explain_plan_scan_covering_index_and_constant_row_table_rejection",
            "resolve_id_binary_fail_closed_env",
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


def _non_empty_path(raw: str) -> Path:
    if not raw or not raw.strip():
        raise argparse.ArgumentTypeError("--id-bin requires a non-empty path")
    return Path(raw)


def _parse_seed(raw: str) -> int:
    text = raw.strip()
    digits = text[1:] if text.startswith("-") else text
    if not digits or not (digits.isascii() and digits.isdigit()):
        raise argparse.ArgumentTypeError(f"invalid --seed value: {raw!r}")
    val = int(text, 10)
    if text.startswith("-") and val == 0:
        raise argparse.ArgumentTypeError(f"invalid --seed value: {raw!r}")
    return val


class _SingleStoreAction(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest, None) is not None:
            parser.error(f"duplicate option {option_string}")
        setattr(namespace, self.dest, values)


class _SingleStoreTrueAction(argparse.Action):
    def __call__(self, parser, namespace, values, option_string=None):
        if getattr(namespace, self.dest, False):
            parser.error(f"duplicate option {option_string}")
        setattr(namespace, self.dest, True)


def parse_args(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument(
        "--selftest",
        action=_SingleStoreTrueAction,
        nargs=0,
        default=False,
        help="Run isolated stdlib self-tests",
    )
    p.add_argument(
        "--id-bin",
        action=_SingleStoreAction,
        type=_non_empty_path,
        default=None,
        help="Explicit path to compiled id binary",
    )
    p.add_argument(
        "--seed",
        action=_SingleStoreAction,
        type=_parse_seed,
        default=None,
        help="Deterministic seed",
    )
    p.add_argument(
        "--json",
        action=_SingleStoreTrueAction,
        nargs=0,
        default=False,
        help="Emit JSON output",
    )
    args = p.parse_args(argv)
    if args.selftest and args.id_bin is not None:
        p.error("--id-bin cannot be combined with --selftest")
    if args.seed is None:
        args.seed = 20261218
    elif args.seed < -_MAX_SAFE_INT or args.seed > _MAX_SAFE_INT:
        p.error(f"--seed out of safe integer range: {args.seed}")
    return args


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.selftest:
        report = run_selftest()
    else:
        try:
            binary = resolve_id_binary(args.id_bin)
        except (FileNotFoundError, ValueError) as exc:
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
