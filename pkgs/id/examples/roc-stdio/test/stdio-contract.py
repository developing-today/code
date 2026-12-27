#!/usr/bin/env python3
"""Terminal (stdio) contract for every built Roc app (#23089).

Every app ships a terminal binary beside its web module, but until now
only a handful were ever run. This drives each built
apps/<id>/stdio/<id>-stdio binary the way a person at a terminal would
and requires that it:

  1. renders a first screen and leaves on `quit` with exit status 0,
  2. survives a help request, an empty line and a line of junk bytes,
  3. leaves cleanly at end of input without `quit`,
  4. writes no ESC byte (the host strips them; a leak is a host bug),
  5. gives the same output on a second identical run (no hidden clock
     or randomness, so a replayed session draws the same screens).

Usage: stdio-contract.py [--apps-dir DIR] [--timeout SECONDS]
                         [--shard K/N] [app-id ...]

The shard is taken over apps with stdio/main.roc in C-locale order, the
same order build-stdio-apps.sh uses. An app whose binary was not built
is counted and skipped. Exits 1 when any app fails.
"""

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

DEFAULT_APPS = Path(__file__).resolve().parents[3] / "apps"
SESSION = b"help\n\nzz\x07\xff junk ;|%\nquit\n"


def run(binary: Path, stdin: bytes, timeout: float):
    env = dict(os.environ, ID_DISPLAY="text")
    try:
        done = subprocess.run(
            [str(binary)],
            input=stdin,
            capture_output=True,
            timeout=timeout,
            env=env,
            cwd=binary.parent,
        )
    except subprocess.TimeoutExpired:
        return None
    return done


def check_app(binary: Path, timeout: float) -> str | None:
    first = run(binary, SESSION, timeout)
    if first is None:
        return f"no exit within {timeout:g}s after quit"
    if first.returncode != 0:
        tail = first.stderr.decode("utf-8", "replace").strip()[-160:]
        return f"exit status {first.returncode} after quit ({tail})"
    if not first.stdout.strip():
        return "drew nothing"
    if b"\x1b" in first.stdout:
        return "wrote an ESC byte"
    again = run(binary, SESSION, timeout)
    if again is None or again.stdout != first.stdout:
        return "a second identical session drew different output"
    eof = run(binary, b"help\n", timeout)
    if eof is None:
        return f"no exit within {timeout:g}s at end of input"
    if eof.returncode != 0:
        return f"exit status {eof.returncode} at end of input"
    return None


def parse_shard(text: str):
    match = re.fullmatch(r"(\d+)/([1-9]\d*)", text)
    if not match or int(match[1]) >= int(match[2]):
        raise argparse.ArgumentTypeError("--shard expects K/N with K < N")
    return int(match[1]), int(match[2])


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description="Run every built Roc terminal app against the stdio contract.")
    parser.add_argument("--apps-dir", type=Path, default=DEFAULT_APPS)
    parser.add_argument("--timeout", type=float, default=30.0)
    parser.add_argument("--shard", type=parse_shard)
    parser.add_argument("apps", nargs="*")
    args = parser.parse_args(argv)

    apps_dir = args.apps_dir.resolve()
    apps = sorted(
        (p.parent.parent.name for p in apps_dir.glob("*/stdio/main.roc")),
        key=lambda name: name.encode(),
    )
    if args.shard:
        index, count = args.shard
        apps = [a for i, a in enumerate(apps) if i % count == index]
    if args.apps:
        unknown = sorted(set(args.apps) - set(apps))
        if unknown:
            print(f"stdio contract: unknown or out-of-shard apps: {' '.join(unknown)}", file=sys.stderr)
            return 2
        apps = [a for a in apps if a in set(args.apps)]

    passed = failed = unbuilt = 0
    for app in apps:
        binary = apps_dir / app / "stdio" / f"{app}-stdio"
        if not binary.is_file():
            unbuilt += 1
            continue
        problem = check_app(binary, args.timeout)
        if problem:
            failed += 1
            print(f"FAIL {app}: {problem}")
        else:
            passed += 1
            print(f"ok   {app}")
    print(f"stdio contract: {passed} passed, {failed} failed, {unbuilt} without a built binary")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
