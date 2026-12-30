"""Fail when a shared Roc package holds a module that nothing compiles.

`roc check` and `roc test` on a package only reach the modules that its
`package [...]` header exports and the modules those import. A module file
that is neither exported nor imported by a sibling is never compiled, so it
can be broken without any check noticing. This guard lists such files under
packages/*/ and examples/*/ (platform and app files are skipped) and exits 1
when it finds one. Export the module, import it from a sibling, or delete it.

It also rejects a module that was retired in favour of another one, such as
id-foundation's Range, which shadows Roc's builtin Range type and was
replaced by Interval (#32020). Patch producers have replayed it, so the
guard names the module to use instead.
"""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
HEADER = re.compile(r"^package\s*\[([^\]]*)\]", re.MULTILINE)
IMPORT = re.compile(r"^import\s+([A-Z][A-Za-z0-9_]*)\b", re.MULTILINE)
NOT_A_MODULE = re.compile(r"^(platform|app|hosted)\b", re.MULTILINE)
# Retired module files and what replaced them.
RETIRED = {
    "packages/id-foundation/Range.roc": "Interval (Range shadows Roc's builtin Range type; #32020)",
    "packages/id-foundation/Pagination.roc": "id-interaction Pagination (#32030)",
    "packages/id-runtime/TokenBucket.roc": "id-runtime RateLimit (#32030)",
    "packages/id-foundation/TokenBucket.roc": "id-runtime RateLimit (#32030)",
    "packages/id-foundation/BackoffPlan.roc": "id-runtime Backoff (#32030)",
    "packages/id-foundation/SlidingQuota.roc": "id-runtime SlidingWindow, or id-foundation Quota for a plain budget (#32030)",
    "packages/id-sync/PeerHeartbeat.roc": "id-runtime HeartbeatWatch.health_at (#32030)",
    "packages/id-runtime/ThrottleGate.roc": "id-runtime Cooldown (#32030)",
    "packages/id-sync/SequenceGap.roc": "id-sync Cursor.inspect (#32030)",
}


def retired(root):
    return [(rel, use) for rel, use in RETIRED.items() if (root / rel).is_file()]


def first_code(text):
    for line in text.splitlines():
        stripped = line.strip()
        if stripped and not stripped.startswith("#"):
            return stripped
    return ""


def orphans(root):
    found = []
    for manifest in sorted(root.glob("packages/*/package.roc")) + sorted(
        root.glob("examples/*/package.roc")
    ):
        match = HEADER.search(manifest.read_text(encoding="utf-8"))
        if not match:
            continue
        exported = {name.strip() for name in match.group(1).split(",") if name.strip()}
        directory = manifest.parent
        modules, imported = {}, set()
        for path in sorted(directory.glob("*.roc")):
            text = path.read_text(encoding="utf-8")
            imported.update(IMPORT.findall(text))
            if path.name in ("package.roc", "main.roc") or NOT_A_MODULE.match(
                first_code(text)
            ):
                continue
            modules[path.stem] = path
        for name, path in modules.items():
            if name not in exported and name not in imported:
                found.append(path.relative_to(root).as_posix())
    return found


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0], allow_abbrev=False
    )
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument(
        "files",
        nargs="*",
        help="only report these module files (paths relative to the root or to pkgs/id's parent)",
    )
    args = parser.parse_args(argv)
    found = orphans(args.root)
    gone = retired(args.root)
    if args.files:
        wanted = {name.removeprefix("pkgs/id/") for name in args.files}
        found = [rel for rel in found if rel in wanted]
        gone = [(rel, use) for rel, use in gone if rel in wanted]
    for rel, use in gone:
        print(f"{rel}: this module was retired; delete it and use {use}")
    found = [rel for rel in found if rel not in dict(gone)]
    for rel in found:
        print(
            f"{rel}: not exported by its package.roc and not imported by a sibling, so nothing compiles it"
        )
    if found:
        print(
            f"{len(found)} uncompiled package module(s); export each one or import it from a sibling"
        )
    if found or gone:
        return 1
    print("every shared package module is exported or imported by a sibling")
    return 0


if __name__ == "__main__":
    sys.exit(main())
