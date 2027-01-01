"""Partition the same web apps as build-apps.sh and verify run-local outputs."""

import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent / "id"
WEB = ROOT / "examples/roc-web-wasm"
# Observed compile times on main run 51274992831 (#27967). The first
# two apps alone cost more than a typical whole shard. Start them in the
# first matrix wave and distribute regular work across the other six.
HEAVY = (
    "abyss-ledger",
    "guildhall-frontier",
    "dragon-inn-door",
    "horde-vanguard",
    "bastion-turn",
    "street-brawler",
    "holdem",
    "patience",
)


def groups(root):
    names = sorted(
        p.parent.parent.name
        for p in (root / "apps").glob("*/web/build.sh")
        if p.is_file() and not p.is_symlink()
    )
    if not names:
        raise ValueError("empty browser catalog")
    parts = [[name] if name in names else [] for name in HEAVY]
    # If an anchor disappears, fill its slot before rotating other apps.
    # Otherwise an empty shard would break the fixed artifact matrix.
    empty = [i for i, group in enumerate(parts) if not group]
    regular = [i for i, group in enumerate(parts) if i >= 2 or not group]
    ordinary = [name for name in names if name not in HEAVY]
    for slot, name in zip(empty, ordinary):
        parts[slot].append(name)
    for index, name in enumerate(ordinary[len(empty) :]):
        parts[regular[index % len(regular)]].append(name)
    return parts


def input_hash(root, names):
    """Key only this shard's apps, plus the shared host and compiler inputs."""
    repo = root.parent.parent
    h = hashlib.sha256()
    h.update(b"roc-web-wasm-v2\0")
    h.update(json.dumps(names).encode() + b"\0")

    def add_file(path):
        rel = path.relative_to(repo).as_posix()
        h.update(rel.encode() + b"\0")
        h.update(path.read_bytes() + b"\0")

    for path in (
        root / "flake.lock",
        root / "nix/roc.nix",
        root / "nix/roc-version",
        root / "examples/roc-toolchain.sh",
        root / "examples/wasm-size-budget.sh",
        root / "examples/wasm-size-budgets.txt",
        root / "scripts/build-midway.sh",
        repo / "pkgs/id-explorer/starter-tools.nix",
        repo / "pkgs/id-explorer/browser_shards.py",
        repo / "pkgs/id-explorer/test/checkpoint-replays.mjs",
    ):
        if path.is_file():
            add_file(path)

    def add_dir(base, exclude=None):
        for path in sorted(base.rglob("*")):
            if not path.is_file() or path.is_symlink():
                continue
            if exclude and path.is_relative_to(base / exclude):
                continue
            add_file(path)

    add_dir(root / "packages")
    add_dir(root / "examples/roc-web-wasm", "web/apps")
    for name in names:
        add_dir(root / "apps" / name, f"web/{name}-web.wasm")
    return h.hexdigest()[:32]


def outputs(names):
    return {name + "-web.wasm" for name in names}


def collect(parts, source, dest, apps):
    expected = {
        source / f"roc-web-{i}" / name
        for i, group in enumerate(parts)
        for name in outputs(group)
    }
    actual = set(source.glob("*/*"))
    if actual != expected:
        raise ValueError(
            f"missing modules {expected - actual}, extra modules {actual - expected}"
        )
    for path in sorted(expected):
        if path.is_symlink() or not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"invalid module {path}")
        subprocess.run(["wasm-tools", "validate", path], check=True)
    dest.mkdir(parents=True, exist_ok=True)
    for path in expected:
        shutil.copyfile(path, dest / path.name)
        # Match build-apps.sh for consumers that load the app-local build.
        app = path.name.removesuffix("-web.wasm")
        shutil.copyfile(path, apps / app / "web" / path.name)


def main(args):
    parts = groups(ROOT)
    if args == ["collect"]:
        collect(
            parts,
            ROOT.parent / "id-explorer/roc-inputs",
            WEB / "web/apps",
            ROOT / "apps",
        )
    elif (
        len(args) == 2 and args[0] == "build" and args[1] in map(str, range(len(parts)))
    ):
        names = parts[int(args[1])]
        if not names:
            raise ValueError("empty shard")
        subprocess.run(["bash", WEB / "build-apps.sh", *names], check=True)
        # Replay known failures on fresh instances before uploading the
        # shard. The assembled catalog still runs its complete play check.
        subprocess.run(
            [
                "node",
                ROOT.parent / "id-explorer/test/checkpoint-replays.mjs",
                WEB / "web/apps",
                *names,
            ],
            check=True,
            timeout=90,
        )
        dest = ROOT.parent / "id-explorer/roc-output"
        dest.mkdir()
        for name in outputs(names):
            shutil.copyfile(WEB / "web/apps" / name, dest / name)
    else:
        raise SystemExit("usage: browser_shards.py build INDEX | collect")


if __name__ == "__main__":
    main(sys.argv[1:])
