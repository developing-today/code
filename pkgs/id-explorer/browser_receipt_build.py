"""Observe fresh normal browser shard builds, emitting separate receipts.

The existing browser_shards.py path still owns parallel app builds, retries,
guest checks, and Wasm output. This wrapper must only run on cache misses;
it refuses pre-existing outputs and never stamps cached modules.
"""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import browser_shards

sys.path.insert(0, str(browser_shards.ROOT / "scripts"))
from roc_wasm_provenance import (
    artifact_identity,
    compiler_identity,
    digest,
    executable,
    source_identity,
)

SUFFIX = "-web.provenance.json"


def observe_build(root, names, wasm_output, receipt_output, compiler, pin, run_build):
    if not names or len(set(names)) != len(names):
        raise ValueError("empty or duplicate shard members")
    if any(p.exists() or p.is_symlink() for p in (wasm_output, receipt_output)):
        raise ValueError("existing shard output; observe only a fresh build")
    web_stage = root / "examples/roc-web-wasm/web/apps"
    identity = compiler_identity(compiler, pin)
    observed = {}
    for name in names:
        web = root / "apps" / name / "web"
        entry, recipe = web / "main.roc", web / "build.sh"
        local = web / (name + "-web.wasm")
        staged = web_stage / local.name
        if any(p.is_symlink() or not p.is_file() for p in (entry, recipe)):
            raise ValueError(f"{name}: ordinary source and recipe required")
        if any(p.exists() or p.is_symlink() for p in (local, staged)):
            raise ValueError(f"{name}: pre-existing Wasm; cannot stamp legacy output")
        observed[name] = (
            entry,
            recipe,
            source_identity(entry),
            digest(recipe),
            local,
            staged,
        )
    run_build({**os.environ, "ROC": str(compiler)})
    if compiler_identity(compiler, pin) != identity:
        raise ValueError("compiler identity changed during shard build")
    if wasm_output.is_symlink() or not wasm_output.is_dir():
        raise ValueError("missing regular shard output")
    if {p.name for p in wasm_output.iterdir()} != browser_shards.outputs(names):
        raise ValueError("shard Wasm membership mismatch")
    records = {}
    for name, (entry, recipe, source, recipe_hash, local, staged) in observed.items():
        if (
            entry.is_symlink()
            or recipe.is_symlink()
            or source_identity(entry) != source
            or digest(recipe) != recipe_hash
        ):
            raise ValueError(f"{name}: source or recipe changed during build")
        final = artifact_identity(wasm_output / local.name)
        if artifact_identity(local) != final or artifact_identity(staged) != final:
            raise ValueError(f"{name}: final output copies differ")
        records[name] = {
            "schema": 2,
            "compiler": identity,
            "source": source,
            "artifact": final,
        }
    receipt_output.mkdir()
    try:
        for name, record in sorted(records.items()):
            with (receipt_output / (name + SUFFIX)).open(
                "x", encoding="utf-8"
            ) as stream:
                json.dump(record, stream, sort_keys=True, indent=2)
                stream.write("\n")
    except BaseException:
        shutil.rmtree(receipt_output)
        raise
    return records


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("shard", type=int)
    args = parser.parse_args(argv)
    root = browser_shards.ROOT
    parts = browser_shards.groups(root)
    if args.shard < 0 or args.shard >= len(parts):
        parser.error("invalid shard index")
    explorer = root.parent / "id-explorer"
    try:
        records = observe_build(
            root,
            parts[args.shard],
            explorer / "roc-output",
            explorer / "roc-receipt-output",
            executable(os.environ.get("ROC", "roc")),
            (root / "nix/roc-version").read_text().strip(),
            lambda env: subprocess.run(
                [
                    sys.executable,
                    str(explorer / "browser_shards.py"),
                    "build",
                    str(args.shard),
                ],
                env=env,
                check=True,
            ),
        )
        print(f"Produced {len(records)} fresh final browser receipts")
        return 0
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        print(f"browser_receipt_build: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
