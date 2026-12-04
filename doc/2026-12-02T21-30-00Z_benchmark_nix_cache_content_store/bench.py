#!/usr/bin/env python3
"""Benchmark gate for #9521: is a derivation (and a flake) per item affordable?

Runs one evaluator ("tool") over a set of workloads and prints a JSON receipt.
Each run uses fresh content, seeded by tool, item count and run id, so no arm
reuses another arm's store paths.

Arms, for N items of S bytes each:
  raw        one `nix eval` that writes every item with builtins.toFile:
             content-addressed store files, no derivation. The floor.
  mono       one flake whose packages are N derivations, one per item.
  mono-ca    as mono, with __contentAddressed derivations (Nix only).
  per-item   one flake per item, sharded by content-hash prefix, plus a root
             flake with one path input per item ("a flake per item").

For each arm it records wall time per step and the store paths and bytes the
arm added. It never touches anything outside the run directory and the local
Nix store, and it never substitutes or uploads.
"""

import argparse
import hashlib
import json
import os
import random
import statistics
import subprocess
import sys
import time
from pathlib import Path

SYSTEM = "x86_64-linux"
COMMON = [
    "--option",
    "substituters",
    "",
    "--option",
    "eval-cache",
    "false",
    "--option",
    "max-jobs",
    "4",
]

BUILDER = (
    'derivation {{ name = "{name}"; system = "{system}"; builder = "/bin/sh"; '
    'args = [ "-c" "printf %s \\"$content\\" > $out" ]; content = "{content}";{extra} }}'
)


def store_listing():
    return set(os.listdir("/nix/store"))


def path_bytes(path):
    p = Path("/nix/store") / path
    if p.is_symlink() or p.is_file():
        return p.lstat().st_size
    total = 0
    for root, _dirs, files in os.walk(p):
        for f in files:
            total += (Path(root) / f).lstat().st_size
    return total


def classify(name):
    if name.endswith(".drv"):
        return "drv"
    if name.endswith("-source"):
        return "source"
    if name.endswith(".lock") or name.startswith("."):
        return "meta"
    return "output"


def growth(before, after):
    new = sorted(after - before)
    kinds = {}
    for name in new:
        k = classify(name)
        entry = kinds.setdefault(k, {"paths": 0, "bytes": 0})
        entry["paths"] += 1
        entry["bytes"] += path_bytes(name)
    total = {
        "paths": sum(v["paths"] for v in kinds.values()),
        "bytes": sum(v["bytes"] for v in kinds.values()),
    }
    return {"total": total, "by_kind": kinds}


def run(cmd, cwd=None, timeout=1800):
    start = time.perf_counter()
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout)
    elapsed = time.perf_counter() - start
    return {
        "seconds": round(elapsed, 3),
        "rc": proc.returncode,
        "stderr_tail": proc.stderr.strip().splitlines()[-6:] if proc.returncode else [],
        "stdout": proc.stdout,
    }


def contents(seed, n, size):
    rng = random.Random(seed)
    alphabet = "0123456789abcdef"
    return ["".join(rng.choice(alphabet) for _ in range(size)) for _ in range(n)]


def item_name(content):
    return "item-" + hashlib.sha256(content.encode()).hexdigest()[:16]


def drv_expr(content, ca):
    extra = (
        ' __contentAddressed = true; outputHashMode = "recursive"; outputHashAlgo = "sha256";'
        if ca
        else ""
    )
    return BUILDER.format(
        name=item_name(content), system=SYSTEM, content=content, extra=extra
    )


def arm_raw(nix, work, items):
    work.mkdir(parents=True)
    expr = work / "raw.nix"
    expr.write_text(
        "[\n"
        + "\n".join(f'(builtins.toFile "{item_name(c)}" "{c}")' for c in items)
        + "\n]\n"
    )
    before = store_listing()
    step = run([nix, "eval", *COMMON, "--json", "--file", str(expr)])
    return {"steps": {"eval": strip(step)}, "store": growth(before, store_listing())}


def write_mono(work, items, ca):
    work.mkdir(parents=True)
    body = "\n".join(f'      "{item_name(c)}" = {drv_expr(c, ca)};' for c in items)
    (work / "flake.nix").write_text(
        "{\n  outputs = { self }: {\n    packages."
        + SYSTEM
        + " = {\n"
        + body
        + "\n    };\n  };\n}\n"
    )


def arm_mono(nix, work, items, ca):
    write_mono(work, items, ca)
    flake = f"path:{work}"
    before = store_listing()
    steps = {}
    steps["eval_drvpaths"] = strip(
        run(
            [
                nix,
                "eval",
                *COMMON,
                "--json",
                f"{flake}#packages.{SYSTEM}",
                "--apply",
                "ps: builtins.mapAttrs (n: p: p.drvPath) ps",
            ]
        )
    )
    steps["build_all"] = strip(
        run(
            [
                nix,
                "build",
                *COMMON,
                "--no-link",
                f"{flake}#packages.{SYSTEM}.{item_name(items[0])}",
            ]
            + [f"{flake}#packages.{SYSTEM}.{item_name(c)}" for c in items[1:]]
        )
    )
    reeval = [
        strip(
            run(
                [
                    nix,
                    "eval",
                    *COMMON,
                    "--json",
                    f"{flake}#packages.{SYSTEM}",
                    "--apply",
                    "ps: builtins.length (builtins.attrNames ps)",
                ]
            )
        )
        for _ in range(3)
    ]
    steps["reeval_median"] = median_step(reeval)
    return {"steps": steps, "store": growth(before, store_listing())}


def arm_per_item(nix, work, items, single_samples):
    items_dir = work / "items"
    root = work / "root"
    root.mkdir(parents=True)
    inputs, outputs = [], []
    for c in items:
        name = item_name(c)
        shard = hashlib.sha256(c.encode()).hexdigest()[:2]
        d = items_dir / shard / name
        d.mkdir(parents=True)
        (d / "flake.nix").write_text(
            "{\n  outputs = { self }: {\n    packages."
            + SYSTEM
            + ".default = "
            + drv_expr(c, False)
            + ";\n  };\n}\n"
        )
        inputs.append(f'    "{name}".url = "path:{d}";')
        outputs.append(f'      "{name}" = inputs."{name}".packages.{SYSTEM}.default;')
    (root / "flake.nix").write_text(
        "{\n  inputs = {\n" + "\n".join(inputs) + "\n  };\n"
        "  outputs = { self, ... }@inputs: {\n    packages."
        + SYSTEM
        + " = {\n"
        + "\n".join(outputs)
        + "\n    };\n  };\n}\n"
    )
    flake = f"path:{root}"
    before = store_listing()
    steps = {}
    steps["lock"] = strip(run([nix, "flake", "lock", *COMMON, flake]))
    steps["eval_drvpaths"] = strip(
        run(
            [
                nix,
                "eval",
                *COMMON,
                "--json",
                f"{flake}#packages.{SYSTEM}",
                "--apply",
                "ps: builtins.mapAttrs (n: p: p.drvPath) ps",
            ]
        )
    )
    steps["build_all"] = strip(
        run(
            [nix, "build", *COMMON, "--no-link"]
            + [f"{flake}#packages.{SYSTEM}.{item_name(c)}" for c in items]
        )
    )
    reeval = [
        strip(
            run(
                [
                    nix,
                    "eval",
                    *COMMON,
                    "--json",
                    f"{flake}#packages.{SYSTEM}",
                    "--apply",
                    "ps: builtins.length (builtins.attrNames ps)",
                ]
            )
        )
        for _ in range(3)
    ]
    steps["reeval_median"] = median_step(reeval)
    singles = []
    for c in items[:single_samples]:
        name = item_name(c)
        shard = hashlib.sha256(c.encode()).hexdigest()[:2]
        singles.append(
            run(
                [
                    nix,
                    "eval",
                    *COMMON,
                    "--raw",
                    f"path:{items_dir / shard / name}#packages.{SYSTEM}.default.drvPath",
                ]
            )
        )
    steps["single_item_eval"] = {
        "samples": len(singles),
        "median_seconds": round(statistics.median(s["seconds"] for s in singles), 3)
        if singles
        else None,
        "failures": sum(1 for s in singles if s["rc"]),
    }
    lock = root / "flake.lock"
    steps["lock_file_bytes"] = lock.stat().st_size if lock.exists() else None
    return {"steps": steps, "store": growth(before, store_listing())}


def strip(step):
    step = dict(step)
    step.pop("stdout", None)
    return step


def median_step(steps):
    return {
        "seconds": round(statistics.median(s["seconds"] for s in steps), 3),
        "rc": max(s["rc"] for s in steps),
        "stderr_tail": next((s["stderr_tail"] for s in steps if s["rc"]), []),
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tool", required=True, help="label, e.g. nix-2.35 or lix-2.95")
    ap.add_argument("--nix", default="nix", help="the nix binary to run")
    ap.add_argument("--work", required=True)
    ap.add_argument("--counts", default="100,500")
    ap.add_argument("--size", type=int, default=4096)
    ap.add_argument("--single-samples", type=int, default=20)
    ap.add_argument("--run-id", default=str(time.time_ns()))
    ap.add_argument("--no-ca", action="store_true", help="skip the mono-ca arm")
    args = ap.parse_args()

    version = subprocess.run(
        [args.nix, "--version"], capture_output=True, text=True
    ).stdout.strip()
    receipt = {"tool": args.tool, "version": version, "size": args.size, "runs": []}
    work = Path(args.work)
    for n in [int(x) for x in args.counts.split(",")]:

        def fresh(arm):
            return contents(f"{args.run_id}:{args.tool}:{n}:{arm}", n, args.size)

        entry = {"n": n, "raw_content_bytes": n * args.size, "arms": {}}
        base = work / f"{args.tool}-{n}"
        entry["arms"]["raw"] = arm_raw(args.nix, base / "raw", fresh("raw"))
        entry["arms"]["mono"] = arm_mono(args.nix, base / "mono", fresh("mono"), False)
        if not args.no_ca:
            entry["arms"]["mono-ca"] = arm_mono(
                args.nix, base / "mono-ca", fresh("mono-ca"), True
            )
        entry["arms"]["per-item"] = arm_per_item(
            args.nix, base / "per-item", fresh("per-item"), args.single_samples
        )
        receipt["runs"].append(entry)
        print(f"done n={n}", file=sys.stderr)
    json.dump(receipt, sys.stdout, indent=1)
    print()


if __name__ == "__main__":
    main()
