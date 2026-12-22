"""Partition the same web apps as build-apps.sh and verify run-local outputs."""

from pathlib import Path
import shutil
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent / "id"
WEB = ROOT / "examples/roc-web-wasm"
# Spread large compiles across workers. New apps join the regular rotation.
HEAVY = (
    "abyss-ledger",
    "core-arena",
    "deck-delver",
    "echo-spire",
    "guildhall-frontier",
    "horde-vanguard",
    "sand-factory",
    "street-brawler",
)


def groups(root):
    names = sorted(
        p.parent.parent.name
        for p in (root / "apps").glob("*/web/build.sh")
        if p.is_file() and not p.is_symlink()
    )
    if not names:
        raise ValueError("empty browser catalog")
    parts = [[] for _ in HEAVY]
    ordinary = 0
    for name in names:
        if name in HEAVY:
            parts[HEAVY.index(name)].append(name)
        else:
            parts[ordinary % len(parts)].append(name)
            ordinary += 1
    return parts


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
        dest = ROOT.parent / "id-explorer/roc-output"
        dest.mkdir()
        for name in outputs(names):
            shutil.copyfile(WEB / "web/apps" / name, dest / name)
    else:
        raise SystemExit("usage: browser_shards.py build INDEX | collect")


if __name__ == "__main__":
    main(sys.argv[1:])
