#!/usr/bin/env python3
"""Usage: python3 verify_federation.py /path/to/id

Parse the sole binary argument before opening files or starting subprocesses.
All identities, tickets, collection data and direct Iroh listeners are temporary.
"""
import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import re
import subprocess
import tempfile
import time


def check(condition, message):
    if not condition:
        raise AssertionError(message)


@contextmanager
def listening(command, ticket, root):
    """Keep each host alive across queries and clean up even after a timeout."""
    with tempfile.TemporaryFile(mode="w+t") as log:
        host = subprocess.Popen(command, cwd=root, stdin=subprocess.DEVNULL,
                                stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 15
            while not ticket.exists():
                check(host.poll() is None, "query host exited before issuing a ticket")
                check(time.monotonic() < deadline, "query host ticket timed out")
                time.sleep(0.05)
            yield
            check(host.poll() is None, "query host exited unexpectedly")
        except Exception:
            log.seek(0)
            print("Query host log", command, log.read()[-4096:])
            raise
        finally:
            if host.poll() is None:
                host.terminate()
                try:
                    host.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    host.kill()
                    host.wait(timeout=5)


def verify(binary, root):
    def run(command, *, fail=False):
        result = subprocess.run(command, cwd=root, stdin=subprocess.DEVNULL,
                                capture_output=True, text=True, timeout=45)
        if fail:
            check(result.returncode > 0, f"expected refusal from {command!r}, got {result!r}")
            return
        check(result.returncode == 0, f"{command!r}: {result.stderr}")
        return result.stdout.strip()

    def identity(name):
        return [binary, "--data-dir", root / name]

    def store(name):
        return root / f"{name}-collection"

    def graph(name, *args):
        # Use the same authorized origin identity with a fresh destination.
        device = "origin" if name == "replica" else name
        return [*identity(device), "graph", "--store", store(name), *args]

    def objects(name):
        return json.loads(run(graph(name, "snapshot")))["objects"]

    def add(name, label, payload):
        source = root / "source"
        source.write_bytes(payload)
        return run(graph(name, "add", source, "--label", label))

    def policy(name, **settings):
        filename = root / f"{name}.json"
        filename.write_text(json.dumps(settings), encoding="utf-8")
        return filename

    def host(name, config, ticket):
        args = graph(name, "query-host", "--policy", config, "--ticket", ticket,
                     "--requests", "30", "--timeout", "100")
        return listening(args, ticket, root)

    origin, relay, leaf, guest = keys = [
        run([*identity(name), "id"]) for name in ("origin", "relay", "leaf", "guest")
    ]
    check(len(set(keys)) == 4 and all(re.fullmatch("[0-9a-f]{64}", k) for k in keys),
          "expected four distinct Iroh public IDs")

    # Oracle: neither collection alone spans the path. Their shared descriptor
    # ID is the only valid join key. The unrelated file must never be imported.
    owner = add("origin", "owner", b"owner")
    shared = add("origin", "shared", b"same")
    run(graph("origin", "link", owner, "owns", shared))
    check(add("leaf", "shared", b"same") == shared, "different shared IDs")
    payload = "Café orchard\n".encode()
    target = add("leaf", "target", payload)
    edge = run(graph("leaf", "link", shared, "likes", target))
    add("leaf", "private", b"unrelated")
    likes = "MATCH (a)-[e:likes]->(b) RETURN a,b"
    joined = "MATCH (o)-[r:owns]->(a), (a)-[e:likes]->(b) RETURN o,b"
    expected = [{"a": shared, "b": target}]
    path_rows = [{"o": owner, "b": target}]
    initial = objects("origin")
    for name in ("origin", "leaf"):
        check(json.loads(run(graph(name, "match", joined))) == [], "unexpected local join")
    union = run(graph("origin", "match", joined, "--also", store("leaf")))
    check(json.loads(union) == path_rows, "cross-collection query lost the join")

    leaf_ticket = root / "leaf.ticket"
    relay_ticket = root / "relay.ticket"
    relations = ["likes", "owns"]
    common = dict(origins=[origin], relations=relations, allow_direct=True, max_return="content")
    leaf_policy = policy("answer", callers=[relay], **common)
    relay_policy = policy("forward", callers=[origin, guest], forward=True,
                          peers={leaf: str(leaf_ticket)}, **common)
    route = dict(path=[relay, leaf], trust=90, relations=relations, objects=500)
    peers = {relay: str(relay_ticket)}
    normal = policy("routes", peers=peers, routes=[route], allow_direct=True)

    def ask(pattern, *flags, name="origin", config=normal):
        result = run(graph(name, "federate", "--policy", config, "--match", pattern, *flags))
        return json.loads(result)

    cycle = policy("cycle", peers=peers, routes=[dict(route, path=[relay, leaf, relay])])
    run(graph("origin", "federate", "--policy", cycle, "--match", likes), fail=True)
    with host("leaf", leaf_policy, leaf_ticket), host("relay", relay_policy, relay_ticket):
        # Oracle: the origin has only the relay ticket. Both return modes
        # must deliver the same signed answer from the leaf via that route.
        for flags in ([], ["--direct"]):
            answer = ask(likes, *flags)
            check(answer["rows"] == expected and answer["sources"] and not answer["partial"],
                  f"bad federated answer {flags}: {answer!r}")
        check(ask(joined, "--split")["rows"] == path_rows, "distributed join failed")

        # Oracle: a missing branch cannot erase a good one. A caller with
        # transport access but no origin grant cannot obtain the result.
        outage = policy("outage", peers={**peers, guest: str(root / "missing.ticket")},
                        routes=[route, dict(route, path=[guest])])
        answer = ask(likes, config=outage)
        check(answer["partial"] and answer["rows"] == expected, f"lost partial answer: {answer!r}")
        denied = ask(likes, name="guest")
        check(denied["partial"] and denied["rows"] == [], f"unauthorized answer: {denied!r}")
        check(objects("origin") == initial, "an ID-only query imported graph objects")

        # Oracle: a projected edge needs only its two endpoints. The first
        # transfer brings no new bytes. The second fills the missing payload.
        projected = "MATCH (a)-[e:likes]->(b) RETURN e"
        expected_objects = {shared, edge, target}
        for mode in ("refs", "content"):
            answer = ask(projected, "--replicate", mode, name="replica")
            check(answer["rows"] == [{"e": edge}] and not answer["partial"],
                  f"bad {mode} answer: {answer!r}")
            check(set(objects("replica")) == expected_objects, f"wrong {mode} closure")
            run(graph("replica", "get", target, root / mode), fail=(mode == "refs"))
        check((root / "content").read_bytes() == payload, "source bytes changed in transit")
    print("Verified cross-store joins, relayed and direct answers, trust boundaries and replication")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    executable = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as directory:
        verify(executable, Path(directory))
