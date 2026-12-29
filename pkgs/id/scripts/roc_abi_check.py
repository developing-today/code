"""Reject unrecorded divergence in the three checked-in generated Roc host ABIs.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before reading host ABI sources;
any unaccounted argument exits with status 2.
"""
import argparse
import difflib
import json
from pathlib import Path
import re
import sys

HOSTS = ("roc-world", "roc-web-wasm", "roc-stdio")
MARKER = "\n// Provided Symbols\n"
DECLARATION = re.compile(r"pub extern fn (roc_\w+)\([^;]*\)\s+callconv\(\.c\)\s+[^;]+;")


def split_abi(text):
    core, marker, tail = text.partition(MARKER)
    if not marker or MARKER in tail:
        raise ValueError("expected one Provided Symbols section")
    result = {}
    for line in tail.splitlines():
        line = line.strip()
        if not line or line.startswith("//"):
            continue
        match = DECLARATION.fullmatch(line)
        if match is None:
            raise ValueError("unrecognized app declaration: " + line)
        symbol = match.group(1)
        if symbol in result:
            raise ValueError("duplicate app declaration: " + symbol)
        result[symbol] = line
    if not result:
        raise ValueError("no app declarations")
    return core.rstrip(), result


def compare(world, other, host, allowed):
    world_core, expected = split_abi(world)
    other_core, actual = split_abi(other)
    issues = []
    if world_core != other_core:
        changes = difflib.unified_diff(
            world_core.splitlines(), other_core.splitlines(),
            fromfile="roc-world shared core", tofile=host + " shared core", lineterm="",
        )
        issues.append("\n".join(changes))
    names = set(actual) | set(expected) | set(allowed)
    for name in sorted(names):
        left, right = expected.get(name), actual.get(name)
        entry = allowed.get(name)
        if entry is None:
            if left != right:
                issues.append(f"{host}: {name}: unlisted delta: {left!r} -> {right!r}")
        elif not isinstance(entry.get("reason"), str) or not entry["reason"].strip():
            issues.append(f"{host}: {name}: exception must have a reason")
        elif left == right or (left, right) != (entry.get("world"), entry.get("host")):
            issues.append(f"{host}: {name}: stale exception: {left!r} -> {right!r}")
    return issues


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.parse_args(argv)
    root = Path(__file__).resolve().parents[1]
    sources = {
        host: (root / f"examples/{host}/host/src/roc_platform_abi.zig").read_text(encoding="utf-8")
        for host in HOSTS
    }
    allowed = json.loads((root / "scripts/roc-abi-deltas.json").read_text(encoding="utf-8"))
    problems = []
    for host in set(allowed) - set(HOSTS[1:]):
        problems.append(f"{host}: unmatched host in exception table")
    for host in HOSTS[1:]:
        try:
            problems.extend(compare(sources[HOSTS[0]], sources[host], host, allowed.get(host, {})))
        except ValueError as error:
            problems.append(f"{host}: {error}")
    for problem in problems:
        print(problem, file=sys.stderr)
    if not problems:
        print("Roc ABI: checked three hosts, "
              f"{sum(len(entries) for entries in allowed.values())} documented app deltas")
    return int(bool(problems))


if __name__ == "__main__":
    sys.exit(main())
