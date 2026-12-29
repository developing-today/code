#!/usr/bin/env python3
"""Usage: python3 verify_peer.py /path/to/id

Parse the single required argument before starting any processes or creating files.
Use temporary Iroh identities, direct local connections and temporary graph stores.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
import time


def check(condition, message):
    if not condition:
        raise AssertionError(message)


def verify(binary, root):
    def run(args, *, fail=False):
        proc = subprocess.run(args, cwd=root, stdin=subprocess.DEVNULL, capture_output=True,
                              text=True, timeout=30)
        if fail:
            check(proc.returncode > 0, f"expected refusal: {args!r}, got {proc!r}")
            return
        check(proc.returncode == 0, f"{args!r}: {proc.stderr}")
        return proc.stdout.strip()

    def device(name):
        return [binary, "--data-dir", root / name]

    def cmd(name, *args):
        inline = "0" if name == "bob" else "4096"
        return [*device(name), "graph", "--store", root / f"{name}-graph",
                "--inline", inline, *args]

    def query(name, *args):
        return json.loads(run(cmd(name, *args)))

    alice, bob, eve = [run([*device(name), "id"]) for name in ("alice", "bob", "eve")]
    check(len({alice, bob, eve}) == 3 and
          all(re.fullmatch("[0-9a-f]{64}", key) for key in (alice, bob, eve)),
          "expected three different Iroh identities")

    def preview():
        return query("alice", "share", "--owner", alice, "--prefix", "apps")["pin"]

    def exchange(label, *, content=True, recipient="bob", deny=False, extra=(),
                 stale=None, require_pin=True):
        ticket = root / f"{label}.json"
        flags = ["--content"] if content else []
        pin = preview()
        offer = cmd("alice", "offer", "--owner", alice, "--prefix", "apps", "--peer", bob,
                    "--expect-pin", pin, "--ticket", ticket, "--timeout", "20", *flags)
        with subprocess.Popen(offer, cwd=root, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) as peer:
            try:
                deadline = time.monotonic() + 15
                while not ticket.exists():
                    if peer.poll() is not None:
                        raise AssertionError(f"listener exited before ticket: {peer.communicate()!r}")
                    check(time.monotonic() < deadline, "listener ticket timed out")
                    time.sleep(0.05)
                fetch = cmd(recipient, "fetch", ticket, "--from", alice,
                            "--timeout", "20", *flags, *extra)
                if stale is not None:
                    check(stale != pin, "expected a different inventory")
                    before = query(recipient, "snapshot")
                    wrong = subprocess.run([*fetch, "--expect-pin", stale], cwd=root,
                                           stdin=subprocess.DEVNULL, capture_output=True,
                                           text=True, timeout=10)
                    check(wrong.returncode > 0 and "differs from selected inventory" in wrong.stderr,
                          "a changed ticket must be refused before connecting")
                    check(query(recipient, "snapshot") == before, "changed inventory was imported")
                    check(peer.poll() is None, "a local refusal consumed the offer")
                if require_pin:
                    fetch.extend(["--expect-pin", pin])
                reply = run(fetch, fail=deny)
                out, err = peer.communicate(timeout=25)
                check(peer.returncode > 0 if deny else peer.returncode == 0,
                      f"unexpected offer result {peer.returncode}: {out} {err}")
                if not deny:
                    return json.loads(reply)["transferred_bytes"]
            finally:
                if peer.poll() is None:
                    peer.kill()
                    peer.communicate(timeout=5)

    # Oracle: two distinct descriptors under apps share one content hash. A sibling
    # path with the same textual prefix and its unrelated payload stay off the wire.
    payload = "Málaga orchard\n".encode()
    source = root / "source"
    source.write_bytes(payload)
    first = run(cmd("alice", "add", source, "--label", "chat"))
    alias = run(cmd("alice", "add", source, "--label", "alias"))
    source.write_bytes(b"excluded")
    other = run(cmd("alice", "add", source, "--label", "other"))
    chat = query("alice", "bind", "apps/chat", first)
    alt = query("alice", "bind", "apps/tools/alias", alias)
    query("alice", "bind", "apps2/private", other)
    names = query("alice", "names", "--owner", alice, "--prefix", "apps")
    check({b["id"] for b in names} == {chat["id"], alt["id"]}, "wrong area selection")
    area = ("names", "--owner", alice, "--prefix", "apps")
    page = query("alice", *area, "--limit", "1")
    check(page == {"bindings": [chat], "next": "apps/chat"}, "wrong starting path")
    check(query("alice", *area, "--limit", "1", "--after", page["next"]) ==
          {"bindings": [alt], "next": None}, "wrong continuation path")
    run(cmd("alice", *area, "--after", "apps/chat"), fail=True)
    run(cmd("alice", *area, "--limit", "1", "--after", "apps2/private"), fail=True)

    # Oracle: a valid ticket alone cannot authorize a different authenticated peer.
    before = query("eve", "snapshot")
    exchange("denied", recipient="eve", deny=True)
    check(query("eve", "snapshot") == before, "refused peer gained descriptors")

    check(exchange("references", content=False) == 0, "reference transfer sent content")
    objects = query("bob", "snapshot")["objects"]
    check(set(objects) == {first, alias, chat["id"], alt["id"]}, "incorrect reference closure")
    run(cmd("bob", "get", first, root / "absent"), fail=True)
    heads = query("bob", "resolve", "apps/chat", "--owner", bob, "--owner", alice)["heads"]
    check(heads == [chat], "missing first owner's name did not fall back to Alice")

    # Oracle: byte counts reflect distinct missing hashes, including a same-size
    # corrupted file. Bob stores Alice's inline bytes in the local bucket.
    check(exchange("hydrate") == len(payload), "aliases transferred redundant bytes")
    check(exchange("repeat", require_pin=False) == 0, "warm cache transferred source bytes")
    bucket = root / "bob-graph" / "blobs" / objects[first]["hash"].split(".")[-1]
    check(bucket.read_bytes() == payload, "wrong bucket placement")
    bucket.write_bytes(b"!" * len(payload))
    check(exchange("repair") == len(payload), "damaged content was not repaired")
    run(cmd("bob", "get", alias, root / "recovered"))
    check((root / "recovered").read_bytes() == payload, "wrong repaired content")
    check(query("bob", "snapshot")["objects"] == objects, "cache placement changed IDs")

    # Oracle: the first matching owner wins and a higher signed generation
    # replaces only that owner's previous answer on the receiving device.
    local = query("bob", "bind", "apps/chat", alias)
    heads = query("bob", "resolve", "apps/chat", "--owner", bob, "--owner", alice)["heads"]
    check(heads == [local], "first owner's answer was ignored")
    original_pin = preview()
    changed = query("alice", "bind", "apps/chat", alias)
    check(changed["generation"] > chat["generation"], "generation did not advance")
    check(exchange("update", stale=original_pin) == 0, "name-only update resent bytes")
    check(query("bob", "resolve", "apps/chat", "--owner", alice)["heads"] == [changed],
          "replicated generation did not resolve")
    check(query("bob", "resolve", "apps/chat", "--owner", bob)["heads"] == [local],
          "Alice's update replaced Bob's answer")
    # Oracle: a large multi-frame source is rejected before any descriptor
    # commits on a small budget, then transferred exactly once with room.
    larger = bytes(range(256)) * 2049
    source.write_bytes(larger)
    big = run(cmd("alice", "add", source, "--label", "binary"))
    query("alice", "bind", "apps/large", big)
    before = query("bob", "snapshot")
    exchange("budget", deny=True, extra=("--max-bytes", "1024"))
    check(query("bob", "snapshot") == before, "byte budget failure changed the graph")
    check(exchange("multi") == len(larger), "incorrect large source count")
    run(cmd("bob", "get", big, root / "multi"))
    check((root / "multi").read_bytes() == larger, "multi-frame source changed")
    check(exchange("warm") == 0, "large payload was sent twice")
    print("Verified Iroh peer refusal, scoped names, deduplication, cache repair and owner fallback")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    executable = args.binary.resolve(strict=True)
    with tempfile.TemporaryDirectory() as directory:
        verify(executable, Path(directory))
