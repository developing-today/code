#!/usr/bin/env python3
"""Check a built id binary against the independent portable graph reader.

    python3 verify_native.py /path/to/id

Strict argument parsing precedes any process or collection access. All state is temporary.
"""
import argparse
from contextlib import closing, redirect_stdout
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
from unittest.mock import patch

from collection import Collection, cid
from match_syntax import parse
from patterns import match
from projection import searchable
from selection import requested_files


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def verify(binary, root, core_graph=None):
    def invoke(*args, data=None, fail=False):
        result = subprocess.run([binary, *map(str, args)], cwd=root, input=data,
                                capture_output=True, timeout=30)
        if fail:
            check(result.returncode != 0 and not result.stdout, "invalid command accepted")
            return
        check(result.returncode == 0, result.stderr.decode(errors="replace"))
        return result.stdout.decode().strip()

    def native(*args, store="source", data=None, fail=False, inline=4096):
        return invoke("graph", "--store", store, "--inline", inline, *args, data=data, fail=fail)

    def py(*args):
        return invoke_py(root, args)

    # Oracle: deterministic IDs and identical pure vs committed batches, including
    # nested references, a second-order edge and structural and custom properties.
    operations = [
        {"op": "document", "label": "hello ☀", "text": "héllo\n", "format": "text"},
        {"op": "document", "label": "second", "text": "world", "format": "text"},
        {"op": "link", "from": "$0", "to": "$1", "relation": "cites"},
        {"op": "link", "from": "$1", "to": "$0", "relation": "related", "undirected": True},
        {"op": "link", "from": "$2", "to": "$3", "relation": "supports"},
        {"op": "property", "subject": "$2", "key": "confidence", "value": 95},
        {"op": "property", "subject": "$5", "key": "reviewed", "value": True},
    ]
    proposal = json.dumps({"operations": operations}).encode()
    preview = json.loads(invoke("--data-dir", "unused", "graph", "eval", data=proposal))
    check(not (root / "unused").exists(), "eval touched --data-dir")
    check(json.loads(invoke("graph", "eval", data=proposal)) == preview, "unstable eval")
    check(json.loads(native("apply", data=proposal))["ids"] == preview["ids"], "wrong host IDs")
    a, b, e, shared, proof, rating, reviewed = preview["ids"]
    snapshot = json.loads(native("snapshot"))
    check(snapshot["objects"] == preview["objects"], "snapshot disagrees with pure result")
    check(json.loads(native("show", e))["properties"][0]["id"] == rating, "missing direct assertion")
    check(json.loads(native("show", rating))["properties"][0]["id"] == reviewed, "missing nested assertion")
    pattern = ("MATCH (a)-[e:cites]->(b), (e)-[s:supports]->(r) "
               "WHERE e.confidence=95 RETURN s")
    statement = {"match": [{"from": "a", "edge": "e", "to": "b", "relation": "cites"},
                           {"from": "e", "edge": "s", "to": "r", "relation": "supports"}],
                 "where": [{"var": "e", "key": "confidence", "value": 95}], "return": ["s"]}
    rows = [{"s": proof}]
    check(json.loads(native("match", pattern)) == rows, "textual join")
    check(json.loads(native("query", data=json.dumps(statement).encode())) == rows, "structured join")
    for var, identifier in (("a", a), ("b", b), ("e", e), ("s", proof), ("r", shared)):
        anchored = pattern.replace("WHERE", f"WHERE {var}.id='{identifier}' AND")
        check(json.loads(native("match", anchored)) == rows, "indexed anchor " + var)
    unknown = pattern.replace("WHERE", f"WHERE a.id='{cid(b'unknown')}' AND")
    check(json.loads(native("match", unknown)) == [], "empty anchored query")
    pure_query = {**snapshot, "query": statement}
    check(json.loads(invoke("graph", "eval", data=json.dumps(pure_query).encode()))["rows"] == rows,
          "pure and host query disagreement")

    # Oracle: a bad final dependency cannot leave the first property behind.
    bad = {"operations": [{"op": "property", "subject": a, "key": "early", "value": 0},
                          {"op": "link", "from": b, "to": cid(b"unknown"), "relation": "r"}]}
    native("apply", data=json.dumps(bad).encode(), fail=True)
    native("apply", data=b'{"operations":[],"operations":[]}', fail=True)
    native("apply", data=b'{"operations":[],"store":"forbidden"}', fail=True)
    check(json.loads(native("snapshot")) == snapshot, "partial app commit")
    print("Verified pure replay, stored joins, link IDs and failed-batch rollback")

    # Oracle: Python reads the same live store. Canonical full and reference
    # packs must be byte-for-byte identical, irrespective of storage placement.
    with closing(Collection(root / "source")) as source:
        check(source.objects() == snapshot["objects"], "incompatible descriptor bytes")
        check(match(source, parse(pattern)) == [{"s.id": proof}], "independent MATCH mismatch")
        source.pack(root / "reference")
        source.pack(root / "full", full=True)
        check(source.read(source.objects()[a]) == "héllo\n".encode(), "bad inline bytes")
    opts = ["share", "--match", pattern, "--properties"]
    pin = json.loads(native(*opts))["pin"]
    check(pin == cid((root / "reference").read_bytes()), "different selection pin")
    native(*opts, "--expect-pin", pin, "--pack", "native", "--full")
    check((root / "native").read_bytes() == (root / "full").read_bytes(), "different pack bytes")
    native("unpack", "reference", "--expect-pin", pin, store="replica")
    wanted = json.loads(native("missing", "--pack", "reference", store="replica"))
    (root / "request").write_text(json.dumps(wanted))
    with closing(Collection(root / "source")) as source:
        files = requested_files(source.objects(), pin, wanted)
        source.pack_selected(root / "reply", files, True)
    native("unpack", "full", "--requested", "request", store="replica", fail=True)
    native("unpack", "reply", "--requested", "request", store="replica", inline=0)
    native("get", a, "recovered", store="replica")
    check((root / "recovered").read_bytes() == "héllo\n".encode(), "bad recovered bytes")
    with closing(Collection(root / "replica")) as replica:
        check(replica.placement(cid(b"world")) == "bucket", "wrong bucket placement")
        check(not replica.missing(), "missing data after import")
        replica.pack(root / "again", full=True)
    check((root / "again").read_bytes() == (root / "full").read_bytes(), "roundtrip drift")
    native("unpack", "reference", store="other")
    (root / "wanted").write_text(py("--store", "other", "missing", "--pack", "reference"))
    native(*opts, "--requested", "wanted", "--pack", "native-reply", "--full")
    py("--store", "other", "unpack", "native-reply", "--requested", "wanted")
    check(json.loads(py("--store", "other", "missing")) == [], "Python could not hydrate")
    (root / "bad").write_bytes((root / "full").read_bytes()[:-1] + b"!")
    native("unpack", "bad", store="clean", fail=True)
    check(json.loads(native("snapshot", store="clean"))["objects"] == {}, "partial pack import")
    check(native("link", a, "related", b, "--undirected") == shared, "symmetric ID mismatch")
    print("Verified byte-identical native/Python packs, scoped requests in both directions and placements")
    verify_atlas(binary, root)
    if core_graph:
        # Oracle: a real Roc stdio session proposes exactly one parent link.
        # Its endpoints and ID must agree in pure and committed native queries.
        session = f"object {a} Child\nobject {b} Parent\nparent {a} {b}\ngraph-plan\nquit\n"
        output = subprocess.check_output([core_graph], input=session.encode(), cwd=root, timeout=30)
        lines = [line for line in output.splitlines() if line.startswith(b'{"operations":')]
        check(len(lines) == 1, f"expected one Core Graph proposal, got {output!r}")
        plan = json.loads(lines[0])
        check(len(plan["operations"]) == 1, "unexpected app writes")
        query = {"match": [{"from": "a", "edge": "e", "relation": "parent", "to": "b"}],
                 "return": ["a", "e", "b"]}
        preview_input = json.dumps({**snapshot, **plan, "query": query}).encode()
        pure = json.loads(invoke("graph", "eval", data=preview_input))
        committed = json.loads(native("apply", data=lines[0]))
        check(committed["ids"] == pure["ids"], "host changed the proposed link ID")
        expected = [{"a": a, "b": b, "e": committed["ids"][0]}]
        check(pure["rows"] == expected, "incorrect pure projection of app proposal")
        rows = native("match", "MATCH (a)-[e:parent]->(b) RETURN a,e,b")
        check(json.loads(rows) == expected, "incorrect committed parent relation")
        print("Verified Core Graph stdio proposal through pure and stored native queries")


def invoke_py(cwd, args):
    import sys
    cli = Path(__file__).resolve().with_name("graph.py")
    return subprocess.check_output([sys.executable, cli, *args], cwd=cwd, timeout=30).decode()


def verify_atlas(binary, root):
    # Oracle: the terminal re-asks export permission even for a prior search hit.
    # A denied export cannot reach the binary. An approved one preserves exact
    # source bytes and is searchable through the sibling graph reader.
    main = Path(__file__).resolve().parents[2] / "apps/atlas-notes/stdio/main.py"
    spec = importlib.util.spec_from_file_location("atlas_terminal", main)
    terminal = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(terminal)
    source = {"source_id": "notes", "revision_id": "r1"}
    hit = {"source": source, "score": 1, "provenance_id": "p1"}
    data = json.dumps({"format": "id.atlas-note.v1", "source": source,
                       "provenance_id": "p1", "text": "Málaga orchard"}).encode()
    store = root / "notes"

    def serve(_port, _app, operation, payload):
        if operation == "session":
            return {"session": "sample"}
        if operation == "search":
            return {"response": {"reader_id": "a", "generation": "1", "policy_epoch": 1,
                                 "hits": [hit], "status": {"kind": "ready"}}, "token": "t"}
        check(operation == "export" and payload == {"token": "t", "index": 0, "session": "sample"},
              "missing export authority")
        if denied:
            raise ValueError("revoked")
        return data

    for denied in (True, False):
        output = io.StringIO()
        with patch.dict(os.environ, ID_GRAPH_STORE=str(store), ID_GRAPH_BIN=str(binary)), \
                patch.object(terminal, "request", side_effect=serve), \
                patch("builtins.input", side_effect=["search orchard", "graph 1", "quit"]), \
                redirect_stdout(output):
            terminal.terminal(1, {"id": "atlas-notes", "name": "fixture"})
        if denied:
            check(not store.exists(), "revoked revision was saved")
        else:
            check("Saved graph ID" in output.getvalue(), output.getvalue())
    with closing(Collection(store)) as graph:
        objects = graph.objects()
        check(len(objects) == 4, "missing revision metadata")
        ids = [i for i, obj in objects.items() if obj["kind"] == "file"]
        check(graph.read(objects[ids[0]]) == data, "changed Atlas revision")
        check(searchable(graph)[ids[0]] == "Málaga orchard", "wrong search projection")
    print("Verified Atlas Notes grant refusal and authorized native export with a fixture service")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--core-graph", type=Path, help="also verify the built Roc stdio app")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        app = args.core_graph.resolve(strict=True) if args.core_graph else None
        verify(args.binary.resolve(strict=True), Path(directory), app)
