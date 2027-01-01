"""Partition plugin tests between the live Go probes and standalone Bun.

Run from pkgs/mcpx. The Go probes fail on Bun skips. Verify their actual
pass events as well as the file partition before accepting a basic run.
Parse one exact mode before reading files or invoking Bun (#3352).
"""

import argparse
import json
import re
import subprocess
from pathlib import Path


def partition():
    registry = json.loads(Path("../../.github/test-suite-registry.json").read_text())
    registered = next(s for s in registry["suites"] if s["id"] == "mcpx.plugin.v2")
    required = {p.removeprefix("pkgs/mcpx/") for p in registered["paths"]}
    v2 = {
        str(p)
        for p in Path("plugin/opencode/v2").rglob("*")
        if p.is_file() and re.search(r"[.](?:test|spec)[.](?:[cm]?[jt]sx?)$", p.name)
    }
    if not required or required - v2:
        raise SystemExit(f"missing registered V2 tests: {sorted(required - v2)}")

    # Use the real commands as the assignment list. An unrecognized or
    # renamed probe is a hard failure, not permission to drop a suite.
    commands = {}
    source = Path("internal/e2e/plugin_test.go").read_text()
    for name, body in re.findall(
        r"^func (Test\w+)\(t \*testing.T\) \{(.*?)^\}", source, re.M | re.S
    ):
        for target in re.findall(
            r'^\s*cmd := exec.Command\(bun, "test", "([^"]+)"\)', body, re.M
        ):
            if target in commands:
                raise SystemExit(f"duplicate plugin probe for {target}")
            commands[target] = name
    if "plugin/core/" not in commands or len(commands) != 10:
        raise SystemExit(
            f"expected one live core suite and nine V2 probes, found {commands}"
        )
    probes = set(commands) - {"plugin/core/"}
    if probes - required or not (v2 - probes):
        raise SystemExit(f"invalid plugin probe partition: {commands}")
    return commands, sorted(v2 - probes)


def check_probes(commands, results):
    passed = set()
    with results.open() as events:
        for line in events:
            event = json.loads(line)
            if event.get("Action") == "pass" and event.get("Package", "").endswith(
                "/internal/e2e"
            ):
                passed.add(event.get("Test"))
    for target, name in commands.items():
        if name not in passed:
            raise SystemExit(f"{target}: missing successful E2E probe {name}")
        print(f"{target}: passed in {name}")


def event_file(value):
    if not value.strip() or value.startswith("-"):
        raise argparse.ArgumentTypeError(f"expected an event path, got {value!r}")
    return Path(value)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--run-standalone", action="count", default=0)
    modes.add_argument("--check-e2e", type=event_file, action="append", default=[])
    args = parser.parse_args()
    if not args.run_standalone and not args.check_e2e:
        parser.error("choose --run-standalone or --check-e2e")
    if args.run_standalone > 1:
        parser.error("duplicate --run-standalone")
    if len(args.check_e2e) > 1:
        parser.error("duplicate --check-e2e")
    commands, standalone = partition()
    if args.run_standalone:
        subprocess.run(["bun", "test", *("./" + f for f in standalone)], check=True)
    else:
        check_probes(commands, args.check_e2e[0])
