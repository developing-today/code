"""List the Roc entrypoints and suites a change can affect.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False``; unaccounted arguments exit
with status 2. This reads files and ``git diff`` only and changes nothing.

``roc-check-apps.sh --changed REF`` uses this to check only what a branch
can break: every app whose files changed, every package whose files changed,
and every app or package that imports one of those, however indirectly. A
shared package's change reaches all of its consumers, so a branch that edits
``examples/roc-world`` still checks nearly every app.
"""

import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEPENDENCY = re.compile(r'"([^"\n]+/(?:package|main)\.roc)"')


def unit_of(rel):
    """The app or package directory that owns a path relative to pkgs/id."""
    parts = Path(rel).parts
    if len(parts) >= 2 and parts[0] == "apps":
        return ("app", parts[1])
    if len(parts) >= 2 and parts[0] == "packages":
        return ("package", parts[1])
    if len(parts) >= 2 and parts[0] == "examples" and parts[1] == "roc-world":
        return ("package", "roc-world")
    return None


def manifests(root):
    yield from sorted((root / "apps").glob("*/*/main.roc"))
    yield from sorted((root / "packages").glob("*/package.roc"))
    yield from sorted((root / "packages").glob("*/main.roc"))
    yield from sorted((root / "packages").glob("*/tests/package.roc"))
    world = root / "examples/roc-world/package.roc"
    if world.is_file():
        yield world


def dependencies(root):
    """Map each app or package to the packages its manifests import."""
    deps = {}
    for manifest in manifests(root):
        owner = unit_of(manifest.relative_to(root).as_posix())
        if owner is None:
            continue
        for target in DEPENDENCY.findall(manifest.read_text(encoding="utf-8")):
            resolved = (manifest.parent / target).resolve()
            try:
                dep = unit_of(resolved.relative_to(root.resolve()).as_posix())
            except ValueError:
                continue
            if dep and dep != owner and dep[0] == "package":
                deps.setdefault(owner, set()).add(dep)
    return deps


def affected(root, changed):
    """Every app and package that a change to these paths can reach."""
    deps = dependencies(root)
    users = {}
    for owner, targets in deps.items():
        for target in targets:
            users.setdefault(target, set()).add(owner)
    todo = [unit for unit in (unit_of(rel) for rel in changed) if unit]
    seen = set()
    while todo:
        unit = todo.pop()
        if unit in seen:
            continue
        seen.add(unit)
        todo.extend(users.get(unit, ()))
    return seen


def targets(root, units):
    """The entrypoints to check and the suites to test for these units."""
    checks, tests = [], []
    for kind, name in sorted(units):
        if kind == "app":
            app = root / "apps" / name
            if not (app / "app.toml").is_file():
                continue
            checks += [
                p.relative_to(root).as_posix() for p in sorted(app.glob("*/main.roc"))
            ]
            tests += [
                (app / sub / "main.roc").relative_to(root).as_posix()
                for sub in ("core", "game")
                if (app / sub / "main.roc").is_file()
            ]
        elif name != "roc-world":
            suite = root / "packages" / name / "tests/package.roc"
            if suite.is_file():
                tests.append(suite.relative_to(root).as_posix())
    return checks, tests


def changed_paths(root, base):
    """Paths under pkgs/id that differ between ``base`` and the work tree."""
    out = subprocess.run(
        ["git", "diff", "--name-only", "--relative", base, "--", "."],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return [line for line in out.splitlines() if line]


def main(argv):
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0], allow_abbrev=False
    )
    parser.add_argument(
        "base", help="the git revision to compare against, such as origin/main"
    )
    parser.add_argument(
        "--kind",
        choices=("check", "test"),
        required=True,
        help="print entrypoints to roc check, or suites to roc test",
    )
    parser.add_argument("--root", type=Path, default=ROOT, help=argparse.SUPPRESS)
    args = parser.parse_args(argv)
    checks, tests = targets(
        args.root, affected(args.root, changed_paths(args.root, args.base))
    )
    for path in checks if args.kind == "check" else tests:
        print(path)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
