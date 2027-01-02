"""Explicit run-local receipt envelopes for every browser shard."""

import argparse
import json
from pathlib import Path
import re
import shutil
import sys
from tempfile import TemporaryDirectory

import browser_shards
import browser_receipts
from roc_wasm_provenance import unique_fields


def expected_rows(root):
    return [
        {
            "schema": 1,
            "shard": i,
            "input_hash": browser_shards.input_hash(root, group),
            "members": sorted(group),
        }
        for i, group in enumerate(browser_shards.groups(root))
    ]


def small_json(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 65536:
        raise ValueError(f"expected a small regular JSON file: {path}")
    return json.loads(path.read_text(), object_pairs_hook=unique_fields)


def receipt_files(directory, names):
    browser_receipts.require_dir(directory)
    filenames = {name + browser_receipts.SUFFIX for name in names}
    files = list(directory.iterdir())
    if {p.name for p in files} != filenames or any(
        p.is_symlink() or not p.is_file() or p.stat().st_size > 8192 for p in files
    ):
        raise ValueError("invalid or incomplete receipt-member set")
    return files


def stage(row, state, receipt_dir, dest):
    if state not in ("complete", "legacy") or not re.fullmatch(
        r"[0-9a-f]{32}", row["input_hash"]
    ):
        raise ValueError("bad receipt envelope state or input hash")
    if state == "complete":
        files = receipt_files(receipt_dir, row["members"])
    else:
        if receipt_dir.exists() or receipt_dir.is_symlink():
            raise ValueError("legacy shard unexpectedly has receipt output")
        files = []
    dest.mkdir()
    try:
        (dest / "status.json").write_text(
            json.dumps({**row, "state": state}, sort_keys=True) + "\n"
        )
        if state == "complete":
            (dest / "receipts").mkdir()
            for file in files:
                shutil.copyfile(file, dest / "receipts" / file.name)
    except BaseException:
        shutil.rmtree(dest)
        raise


def collect_envelopes(rows, source, wasm, dest, apps, pin):
    browser_receipts.require_dir(source)
    required = {f"roc-receipts-{row['shard']}": row for row in rows}
    if len(required) != len(rows) or {p.name for p in source.iterdir()} != set(
        required
    ):
        raise ValueError("missing or extra receipt envelope shard")
    parts = [row["members"] for row in rows]
    if [row["shard"] for row in rows] != list(range(len(rows))):
        raise ValueError("invalid receipt shard ordering")
    with TemporaryDirectory() as temp:
        normalized = Path(temp)
        for name, row in sorted(required.items()):
            envelope = source / name
            browser_receipts.require_dir(envelope)
            status = small_json(envelope / "status.json")
            if (
                not isinstance(status, dict)
                or status.get("state") not in ("complete", "legacy")
                or status != {**row, "state": status.get("state")}
            ):
                raise ValueError(f"{name}: wrong receipt envelope identity")
            expected = (
                {"status.json", "receipts"}
                if status["state"] == "complete"
                else {"status.json"}
            )
            if {p.name for p in envelope.iterdir()} != expected:
                raise ValueError(f"{name}: extra or missing envelope entries")
            if status["state"] == "complete":
                files = receipt_files(envelope / "receipts", row["members"])
                target = normalized / name
                target.mkdir()
                for file in files:
                    shutil.copyfile(file, target / file.name)
        return browser_receipts.collect(parts, normalized, wasm, dest, apps, pin)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    sub = p.add_subparsers(dest="action", required=True)
    expected = sub.add_parser("expected", allow_abbrev=False)
    expected.add_argument("--out", type=Path, required=True)
    staged = sub.add_parser("stage", allow_abbrev=False)
    staged.add_argument("--shard", type=int, required=True)
    staged.add_argument("--hash", required=True)
    staged.add_argument("--state", choices=["complete", "legacy"], required=True)
    staged.add_argument("--receipts", type=Path, required=True)
    staged.add_argument("--out", type=Path, required=True)
    collect = sub.add_parser("collect", allow_abbrev=False)
    collect.add_argument("--expected", type=Path, required=True)
    collect.add_argument("--input", type=Path, required=True)
    collect.add_argument("--wasm-dir", type=Path, required=True)
    collect.add_argument("--out", type=Path, required=True)
    args = p.parse_args(argv)
    root = browser_shards.ROOT
    try:
        if args.action == "expected":
            with args.out.open("x") as file:
                json.dump(expected_rows(root), file, sort_keys=True)
        elif args.action == "stage":
            parts = browser_shards.groups(root)
            if args.shard < 0 or args.shard >= len(parts):
                raise ValueError("invalid shard index")
            # Hash was computed on the pristine checkout before any build.
            row = {
                "schema": 1,
                "shard": args.shard,
                "input_hash": args.hash,
                "members": sorted(parts[args.shard]),
            }
            stage(row, args.state, args.receipts, args.out)
        else:
            rows = small_json(args.expected)
            result = collect_envelopes(
                rows,
                args.input,
                args.wasm_dir,
                args.out,
                root / "apps",
                (root / "nix/roc-version").read_text().strip(),
            )
            print(json.dumps(result, sort_keys=True))
        return 0
    except (OSError, ValueError, TypeError, KeyError) as exc:
        print(f"browser_receipt_envelope: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
