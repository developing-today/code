"""Collect optional, separately transported browser producer receipts.

Old Wasm-only cache shards can lack receipts; report rather than fabricate.
A receipt-present shard must contain exactly its full expected set and bind
each staged final Wasm and source entry to the current compiler version pin.
"""

import argparse
import json
from pathlib import Path
import shutil
import sys

import browser_shards

sys.path.insert(0, str(browser_shards.ROOT / "scripts"))
from roc_wasm_provenance import artifact_identity, read_receipt, source_identity

SUFFIX = "-web.provenance.json"


def require_dir(path):
    if path.is_symlink() or not path.is_dir():
        raise ValueError(f"expected a regular directory: {path}")


def collect(parts, source, wasm, dest, apps, pin):
    require_dir(source)
    require_dir(wasm)
    if not pin or pin.strip() != pin:
        raise ValueError("expected non-empty compiler pin")
    expected = {f"roc-receipts-{i}": set(group) for i, group in enumerate(parts)}
    receipts = {}
    present = set()
    for shard in sorted(source.iterdir()):
        require_dir(shard)
        if shard.name not in expected:
            raise ValueError(f"unknown receipt shard: {shard.name}")
        present.add(shard.name)
        names = expected[shard.name]
        files = {p.name: p for p in shard.iterdir()}
        required = {name + SUFFIX for name in names}
        if set(files) != required:
            raise ValueError(f"{shard.name}: missing or extra receipt files")
        for name in sorted(names):
            path = files[name + SUFFIX]
            if path.is_symlink() or not path.is_file() or path.stat().st_size > 8192:
                raise ValueError(f"{name}: expected small regular receipt")
            raw = path.read_bytes()
            record = read_receipt(path)
            if path.read_bytes() != raw:
                raise ValueError(f"{name}: receipt changed during collection")
            if record["schema"] not in (2, 3) or record["compiler"]["version"] != pin:
                raise ValueError(
                    f"{name}: source-bound receipt and compiler pin required"
                )
            entry = apps / name / "web/main.roc"
            if entry.is_symlink() or source_identity(entry) != record["source"]:
                raise ValueError(f"{name}: source receipt mismatch")
            if artifact_identity(wasm / (name + "-web.wasm")) != record["artifact"]:
                raise ValueError(f"{name}: staged Wasm receipt mismatch")
            if name in receipts:
                raise ValueError(f"{name}: duplicate receipt across shards")
            receipts[name] = raw
    # Never overwrite a previous collection or leave an apparently complete
    # result on validation failure. All supplied shards are checked first.
    dest.mkdir()
    try:
        for name, raw in sorted(receipts.items()):
            with (dest / (name + SUFFIX)).open("xb") as f:
                f.write(raw)
    except BaseException:
        shutil.rmtree(dest)
        raise
    all_apps = set().union(*expected.values())
    return {
        "verifiedApps": sorted(receipts),
        "missingApps": sorted(all_apps - receipts.keys()),
        "verifiedShards": sorted(present),
        "missingShards": sorted(expected.keys() - present),
    }


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--receipt-inputs", type=Path, required=True)
    parser.add_argument("--wasm-dir", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        root = browser_shards.ROOT
        result = collect(
            browser_shards.groups(root),
            args.receipt_inputs,
            args.wasm_dir,
            args.out,
            root / "apps",
            (root / "nix/roc-version").read_text().strip(),
        )
        print(json.dumps(result, sort_keys=True))
        return 0
    except (OSError, ValueError) as exc:
        print(f"browser_receipts: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
