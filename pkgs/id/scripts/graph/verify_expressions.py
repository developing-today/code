#!/usr/bin/env python3
"""Usage: python3 verify_expressions.py /path/to/id

Exercise pure graph plans and the native host against hand-computed answers.
Parse the sole argument before any file or process access. All state is temporary.
"""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def verify(binary, root):
    def invoke(*args, data=None, fail=False):
        proc = subprocess.run([binary, *args], cwd=root, capture_output=True, text=True,
                              input=json.dumps(data) if data is not None else "", timeout=30)
        if fail:
            check(proc.returncode > 0 and not proc.stdout, f"expected refusal: {proc!r}")
            return
        check(proc.returncode == 0, f"{args!r}: {proc.stderr}")
        return proc.stdout.strip()

    def native(*args, store="primary", **kwargs):
        return invoke("graph", "--store", root / store, *args, **kwargs)

    def node(name, namespace="team"):
        return {"op": "node", "namespace": namespace, "name": name}

    def link(start, relation, end):
        return {"op": "link", "from": f"${start}", "to": f"${end}", "relation": relation}

    def prop(subject, key, value):
        return {"op": "property", "subject": f"${subject}", "key": key, "value": value}

    # A triangle, a shortcut, a self-loop and two assertions linking payments
    # in opposite directions. Dave is isolated, and the other Alice is distinct.
    ops = [
        node("Alice"), node("Bob"), node("Carol"), node("Dave"), node("Alice", "other"),
        link(0, "pays", 1), link(1, "pays", 2), link(2, "pays", 0), link(0, "pays", 2),
        link(0, "reviews", 0), link(1, "reviews", 0),
        link(5, "backs", 6), link(6, "rebuts", 5),
        prop(0, "threshold", 20), prop(1, "threshold", 100), prop(2, "threshold", 0),
        prop(0, "role", "writer"), prop(0, "role", "reader"),
        prop(5, "tag", "verified"), prop(5, "tag", "external"),
    ]
    for i, amount in enumerate((40, 90, 20, 10), start=5):
        ops.extend([prop(i, "amount", amount), prop(i, "active", i != 7)])

    scan = "MATCH (n) WHERE n.nodeNamespace='team' RETURN n.label AS name ORDER BY name"
    preview = json.loads(invoke("--data-dir", root / "unused", "graph", "eval",
                                data={"operations": ops, "pattern": scan}))
    check(not (root / "unused").exists(), "pure evaluation created a data directory")
    check(preview["rows"] == [{"name": n} for n in ("Alice", "Bob", "Carol", "Dave")],
          f"node scan lost an isolated node or conflated namespaces: {preview['rows']!r}")
    committed = json.loads(native("apply", data={"operations": ops}))
    ids = committed["ids"]
    check(ids == preview["ids"] and ids[0] != ids[4], "node identity or replay mismatch")
    check(native("node", "team", "Alice") == ids[0], "native node ID drift")
    check(json.loads(native("snapshot"))["objects"] == preview["objects"], "snapshot drift")

    # Oracle: Alice's direct payment to Carol closes a two-edge cycle
    # through Carol's payment back to Alice. A single edge cannot close it.
    route = {"nodes": [ids[0], ids[2], ids[0]], "edges": [ids[8], ids[7]], "length": 2}
    search = {"from": "$0", "to": "$0", "relations": ["pays"]}
    pure = json.loads(invoke("graph", "eval", data={"operations": ops, "path": search}))
    check(pure["path"] == route, "wrong shortest payment cycle")
    path_args = ["path", ids[0], ids[0], "--relation", "pays"]
    check(json.loads(native(*path_args)) == route, "stored cycle differs from pure cycle")
    check(json.loads(native(*path_args, "--max-hops", "1")) is None, "ignored path cutoff")
    edge_cycle = json.loads(native("path", ids[5], ids[5]))
    check(edge_cycle["edges"] == [ids[11], ids[12]], "missing cycle between payment links")
    check(json.loads(native("path", ids[3], ids[0])) is None, "isolated Dave found a route")
    check(json.loads(native("path", ids[0], ids[0], "--relation", "reviews"))["length"] == 1,
          "self-loop is a one-step cycle")
    native(*path_args, "--max-hops", "65", fail=True)

    def expect(pattern, expected):
        # Both execution modes must match the independent fixture oracle.
        pure = json.loads(invoke("graph", "eval", data={"operations": ops, "pattern": pattern}))
        stored = json.loads(native("match", pattern))
        check(pure["rows"] == stored == expected,
              f"{pattern!r}: pure {pure['rows']!r}, stored {stored!r}, expected {expected!r}")

    expect(scan, preview["rows"])
    expect("MATCH (a)-[r:reviews]->(a) RETURN r", [{"r": ids[9]}])
    expect("MATCH (x)-[r:backs]->(e), (a)-[e:pays]->(b) "
           "RETURN e.amount AS amount, a.nodeName AS payer", [{"amount": 90, "payer": "Bob"}])
    expect("MATCH (a)-[e:pays]->(b)-[f:pays]->(c)-[g:pays]->(a) "
           "WHERE a.label='Alice' RETURN e,f,g", [{"e": ids[5], "f": ids[6], "g": ids[7]}])
    expect("MATCH (a)-[e:pays]->(b)-[f:pays]->(c), (e)-[x:backs]->(f)-[y:rebuts]->(e) "
           "RETURN x,y", [{"x": ids[11], "y": ids[12]}])

    # Of the active payments only Alice's 40 meets its sender's threshold.
    payments = "MATCH (a)-[e:pays]->(b) "
    expect(payments + "WHERE e.amount >= a.threshold AND NOT e.active=false "
           "AND (e.amount IN [20,40] OR b.label STARTS WITH 'Z') "
           "RETURN a.role AS roles, e.tag AS tags, b.label AS recipient",
           [{"roles": ["reader", "writer"], "tags": ["external", "verified"], "recipient": "Bob"}])
    expect(payments + f"WHERE e.id='{ids[5]}' AND e.amount > a.threshold "
           "RETURN e.amount AS paid, a.threshold AS floor", [{"paid": 40, "floor": 20}])
    expect(payments + "WHERE e.tag IS NULL RETURN COUNT(*) AS untagged", [{"untagged": 3}])
    expect(payments + "RETURN DISTINCT a.label AS payer ORDER BY payer",
           [{"payer": name} for name in ("Alice", "Bob", "Carol")])
    # Bob totals 90, Alice 50 and Carol 20. Page after aggregation, not before.
    expect(payments + "RETURN a.label AS payer, COUNT(*) AS payments, AVG(e.amount) AS mean, "
           "SUM(e.amount) AS total ORDER BY total DESC SKIP 1 LIMIT 1",
           [{"payer": "Alice", "payments": 2, "mean": 25, "total": 50}])

    # Only the secondary collection asserts a tier. No command may copy
    # this property into the primary collection to satisfy the join.
    extra = json.loads(native("apply", store="extra",
                              data={"operations": [node("Alice"), prop(0, "tier", 4)]}))
    check(extra["ids"][0] == ids[0], "node differs across collections")
    query = payments + "WHERE a.tier>=3 AND e.amount>20 RETURN a.tier AS tier, b.label AS recipient"
    check(json.loads(native("match", query)) == [], "unexpected local tier")
    check(json.loads(native("match", query, "--also", root / "extra")) ==
          [{"tier": 4, "recipient": "Bob"}], "missing cross-store assertion")
    check(json.loads(native("match", query)) == [], "union persisted a foreign assertion")

    # A property value that happens to look like a valid local ID cannot
    # serve as a sharing root. Only actual descriptor projections may do so.
    native("apply", data={"operations": [{"op": "property", "subject": ids[5],
                                          "key": "pointer", "value": ids[3]}]})
    projected = payments + "WHERE e.pointer IS NOT NULL RETURN e.pointer AS ref"
    check(json.loads(native("match", projected)) == [{"ref": ids[3]}], "missing pointer fixture")
    native("share", "--match", projected, fail=True)
    print("Verified named nodes, edge cycles, predicates, grouped pages and projection boundaries")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    exe = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as directory:
        verify(exe, Path(directory))
