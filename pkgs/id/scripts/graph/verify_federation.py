#!/usr/bin/env python3
"""Usage: python3 verify_federation.py /path/to/id

Parse the sole binary argument before opening files or starting subprocesses.
All identities, tickets, collection data and direct Iroh listeners are temporary.
"""
import argparse
from contextlib import ExitStack, contextmanager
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
        advanced = likes.replace(" RETURN", " WHERE a.label<>b.label AND b.label ENDS WITH 'get' RETURN")
        check(ask(advanced)["rows"] == expected, "whole query dropped the field comparison")
        for unsafe in ("MATCH (n) RETURN n", "MATCH (a)-[e:likes]->(b) RETURN b.label"):
            run(graph("origin", "federate", "--policy", normal, "--match", unsafe), fail=True)
        spanning = joined.replace(" RETURN", " WHERE o.label=b.label RETURN")
        run(graph("origin", "federate", "--policy", normal, "--match", spanning, "--split"), fail=True)

        # Oracle: a missing branch cannot erase a good one. A caller with
        # transport access but no origin grant cannot obtain the result.
        outage = policy("outage", peers={**peers, guest: str(root / "missing.ticket")},
                        routes=[route, dict(route, path=[guest])])
        answer = ask(likes, config=outage)
        check(answer["partial"] and answer["rows"] == expected, f"lost partial answer: {answer!r}")
        denied = ask(likes, name="guest")
        check(denied["partial"] and denied["rows"] == [], f"unauthorized answer: {denied!r}")
        check(objects("origin") == initial, "an ID-only query imported graph objects")

        # A verified longer route should outrank a failed shortcut. Planning
        # must not change the observations, and skipped routes mean partial.
        plan = ask(likes, "--explain", "--fanout", "1", config=outage)
        good, bad = plan["ranked"]
        check(plan["selected"] == plan["skipped"] == 1 and good["path"] == [relay, leaf]
              and good["hits"] > 0 and bad["path"] == [guest] and bad["attempts"] > 0
              and bad["successes"] == 0 and good["score"] > bad["score"], f"bad ranking: {plan!r}")
        check(ask(likes, "--explain", "--fanout", "1", config=outage) == plan,
              "planning changed route history")
        answer = ask(likes, "--fanout", "1", config=outage)
        check(answer["partial"] and answer["skipped"] == 1 and answer["rows"] == expected
              and [s["path"] for s in answer["sources"]] == [[relay, leaf]],
              f"fanout ignored ranking: {answer!r}")
        floor = policy("floor", peers=peers, routes=[route], min_trust=91)
        check(not ask(likes, "--explain", config=floor)["ranked"], "history bypassed trust floor")

        # An empty destination must join two remote fragments. The guest
        # can serve owns IDs only, and both owners share the same join key.
        guest_ticket = root / "guest.ticket"
        restricted = policy("restricted", callers=[origin], origins=[origin],
                            relations=["owns"], max_return="ids")
        split = policy("split", peers={**peers, guest: str(guest_ticket)},
                       routes=[dict(route, relations=["likes"]),
                               dict(route, path=[guest], relations=["owns"])])
        check(add("guest", "shared", b"same") == shared, "different guest join key")
        visitor = add("guest", "visitor", b"visitor")
        other = add("guest", "other", b"other")
        for person in (visitor, other):
            run(graph("guest", "link", person, "owns", shared))
        with host("guest", restricted, guest_ticket):
            filtered = joined.replace(" RETURN", f" WHERE (o.label STARTS WITH 'vis' OR o.label='none') "
                                       f"AND b.label CONTAINS 'arg' AND b.id='{target}' RETURN")
            answer = ask(filtered, "--split", name="replica", config=split)
            parts = {s["path"][-1]: (s["fragments"], s["counts"])
                     for s in answer["sources"] if s["verified"]}
            check(not answer["partial"] and answer["local_counts"] == [0, 0]
                  and answer["rows"] == [{"o": visitor, "b": target}]
                  and parts == {guest: ([0], [1]), leaf: ([1], [1])},
                  f"wrong remote fragment results: {answer!r}")
            owns = "MATCH (o)-[r:owns]->(a) RETURN r"
            for mode in ("refs", "content"):
                denied = ask(owns, "--replicate", mode, name="replica", config=split)
                check(denied["partial"] and not denied["rows"] and not objects("replica")
                      and [s["verified"] for s in denied["sources"]] == [False],
                      f"restricted guest served {mode}: {denied!r}")
            allowed = ask(owns, name="replica", config=split)
            check(not allowed["partial"] and len(allowed["rows"]) == 2 and not objects("replica"),
                  f"guest stopped serving IDs after denials: {allowed!r}")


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

    # Oracle: seven distinct intermediaries and the leaf exercise all eight
    # allowed hops. Requiring the same origin throughout is insufficient
    # unless the leaf also approves every earlier intermediary.
    chain = [f"hop{i}" for i in range(7)] + ["leaf"]
    path = [run([*identity(name), "id"]) for name in chain]
    tickets = [root / f"long-{i}.ticket" for i in range(len(path))]
    longroute = policy("long", allow_direct=True, peers={path[0]: str(tickets[0])},
                       routes=[dict(route, path=path)])
    with ExitStack() as hosts:
        for i in reversed(range(len(path))):
            if i + 1 < len(path):
                forwarding = dict(forward=True, peers={path[i + 1]: str(tickets[i + 1])})
            else:
                forwarding = {}
            config = policy(f"long-{i}", callers=[path[i - 1] if i else origin],
                            transit=path[:max(i - 1, 0)], **common, **forwarding)
            hosts.enter_context(host(chain[i], config, tickets[i]))
        for mode in ([], ["--direct"]):
            report = ask(likes, *mode, config=longroute)
            check(not report["partial"] and report["rows"] == expected
                  and report["sources"][0]["path"] == path,
                  f"eight-hop path failed: {report!r}")
    print("Verified both return modes with seven relays and an eighth answering peer")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    executable = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as directory:
        verify(executable, Path(directory))
