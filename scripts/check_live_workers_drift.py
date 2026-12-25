#!/usr/bin/env python3
"""Compare live Cloudflare Workers against deploy/units.json.

Strict operator script argument contract (#3352):
  All accepted flags are declared below and parsed with allow_abbrev=False
  before any network request, subprocess call, or file write. Unknown,
  abbreviated, duplicate, or stray positional arguments exit 2.

Usage:
  check_live_workers_drift.py [--registry PATH] (--live-workers | --live-json PATH)
                              [--fail-on-unaccounted] [--out PATH]

Environment (required with --live-workers):
  CLOUDFLARE_API_TOKEN   Bearer token with Workers Scripts Read permission.
  CLOUDFLARE_ACCOUNT_ID  Cloudflare account ID to query.

Exit codes:
  0  Report produced (and 0 unaccounted live Workers, or --fail-on-unaccounted omitted)
  1  Unaccounted live Worker(s) detected with --fail-on-unaccounted, or API/IO error
  2  Argument / schema usage error

Refs #25896, #28196.
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any


class _StrictParser(argparse.ArgumentParser):
    def error(self, message: str) -> None:  # type: ignore[override]
        sys.stderr.write(f"usage error: {message}\n")
        raise SystemExit(2)


class _NoDuplicateAction(argparse.Action):
    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        if getattr(namespace, "_seen_" + self.dest, False):
            parser.error(f"duplicate flag: {option_string}")
        setattr(namespace, "_seen_" + self.dest, True)
        setattr(namespace, self.dest, values)


class _NoDuplicateStoreTrue(argparse.Action):
    def __init__(self, option_strings: Any, dest: str, **kwargs: Any) -> None:
        super().__init__(
            option_strings=option_strings, dest=dest, nargs=0, default=False, **kwargs
        )

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        if getattr(namespace, "_seen_" + self.dest, False):
            parser.error(f"duplicate flag: {option_string}")
        setattr(namespace, "_seen_" + self.dest, True)
        setattr(namespace, self.dest, True)


def build_parser() -> argparse.ArgumentParser:
    parser = _StrictParser(
        prog="check_live_workers_drift.py",
        description="Compare live Cloudflare Workers against deploy/units.json.",
        allow_abbrev=False,
    )
    parser.add_argument(
        "--registry",
        default="deploy/units.json",
        action=_NoDuplicateAction,
        help="Path to deploy/units.json (default: deploy/units.json)",
    )
    src = parser.add_mutually_exclusive_group(required=True)
    src.add_argument(
        "--live-workers",
        action=_NoDuplicateStoreTrue,
        help="Query live Cloudflare Workers API using CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN",
    )
    src.add_argument(
        "--live-json",
        action=_NoDuplicateAction,
        help="Read live Worker scripts from a local JSON file (array of strings/objects or Cloudflare API envelope)",
    )
    parser.add_argument(
        "--fail-on-unaccounted",
        action=_NoDuplicateStoreTrue,
        help="Exit 1 if any live Worker is not accounted for in units[], live_resources[], or exclusions[]",
    )
    parser.add_argument(
        "--out",
        default=None,
        action=_NoDuplicateAction,
        help="Optional output path for the deterministic JSON drift report",
    )
    return parser


def _parse_worker_names(raw: Any) -> list[str]:
    if isinstance(raw, dict):
        items = raw.get("result")
        if items is None and isinstance(raw.get("workers"), list):
            items = raw["workers"]
        if items is None:
            raise ValueError(
                "live workers JSON object must contain 'result' or 'workers' list"
            )
    elif isinstance(raw, list):
        items = raw
    else:
        raise ValueError(
            "live workers JSON must be a list or an object with 'result'/'workers'"
        )

    names: set[str] = set()
    for idx, entry in enumerate(items):
        if isinstance(entry, str) and entry.strip():
            names.add(entry.strip())
        elif isinstance(entry, dict):
            wid = entry.get("id") or entry.get("name")
            if isinstance(wid, str) and wid.strip():
                names.add(wid.strip())
            else:
                raise ValueError(
                    f"live workers entry[{idx}] missing non-empty 'id' or 'name'"
                )
        else:
            raise ValueError(
                f"live workers entry[{idx}] must be a non-empty string or object"
            )
    return sorted(names)


def fetch_live_workers(account_id: str, token: str) -> list[str]:
    url = f"https://api.cloudflare.com/client/v4/accounts/{account_id}/workers/scripts"
    req = urllib.request.Request(
        url,
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": "application/json",
            "User-Agent": "fleet-live-workers-drift/1",
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            payload = json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        raise RuntimeError(
            f"Cloudflare GET /accounts/{account_id}/workers/scripts failed with HTTP {exc.code}"
        ) from exc
    if not isinstance(payload, dict) or not payload.get("success", False):
        raise RuntimeError("Cloudflare Workers API returned success=false")
    return _parse_worker_names(payload)


def load_accounted_names(
    registry: dict[str, Any],
) -> tuple[dict[str, str], dict[str, str], dict[str, str]]:
    if registry.get("schema") != "deploy-units/v1":
        raise ValueError(f"unexpected registry schema: {registry.get('schema')!r}")
    units = registry.get("units")
    if not isinstance(units, list):
        raise ValueError("registry 'units' must be a list")

    unit_ids: dict[str, str] = {}
    live_res: dict[str, str] = {}
    for u in units:
        if not isinstance(u, dict) or not isinstance(u.get("id"), str):
            raise ValueError("each registry unit must be an object with string 'id'")
        uid = u["id"]
        unit_ids[uid] = f"unit:{uid}"
        for lr in u.get("live_resources") or []:
            if isinstance(lr, dict):
                ltype = str(lr.get("type") or "")
                lid = lr.get("id")
                if (
                    ltype in ("cf-worker", "worker", "cloudflare-worker")
                    and isinstance(lid, str)
                    and lid.strip()
                ):
                    live_res[lid.strip()] = f"live_resource:{uid}"
            elif isinstance(lr, str) and lr.strip():
                live_res[lr.strip()] = f"live_resource:{uid}"

    exclusions: dict[str, str] = {}
    for ex in registry.get("exclusions") or []:
        if isinstance(ex, dict) and isinstance(ex.get("id"), str) and ex["id"].strip():
            exclusions[ex["id"].strip()] = f"exclusion:{ex['id'].strip()}"
        elif isinstance(ex, str) and ex.strip():
            exclusions[ex.strip()] = f"exclusion:{ex.strip()}"

    return unit_ids, live_res, exclusions


def compute_drift(registry: dict[str, Any], live_workers: list[str]) -> dict[str, Any]:
    unit_ids, live_res, exclusions = load_accounted_names(registry)
    live_sorted = sorted(set(live_workers))
    accounted: list[dict[str, str]] = []
    unaccounted: list[str] = []

    for wid in live_sorted:
        if wid in unit_ids:
            accounted.append({"id": wid, "source": unit_ids[wid]})
        elif wid in live_res:
            accounted.append({"id": wid, "source": live_res[wid]})
        elif wid in exclusions:
            accounted.append({"id": wid, "source": exclusions[wid]})
        else:
            unaccounted.append(wid)

    by_source = {
        "unit": sum(1 for row in accounted if row["source"].startswith("unit:")),
        "live_resource": sum(
            1 for row in accounted if row["source"].startswith("live_resource:")
        ),
        "exclusion": sum(
            1 for row in accounted if row["source"].startswith("exclusion:")
        ),
    }

    return {
        "schema": "fleet-live-workers-drift/v1",
        "ok": len(unaccounted) == 0,
        "counts": {
            "live_total": len(live_sorted),
            "accounted": len(accounted),
            "unaccounted": len(unaccounted),
            **by_source,
        },
        "accounted": accounted,
        "unaccounted": unaccounted,
    }


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    reg_path = Path(args.registry)
    if not reg_path.is_file():
        sys.stderr.write(f"usage error: registry file not found: {reg_path}\n")
        return 2

    try:
        registry = json.loads(reg_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        sys.stderr.write(f"usage error: failed to read registry JSON: {exc}\n")
        return 2

    if args.live_json is not None:
        live_path = Path(args.live_json)
        if not live_path.is_file():
            sys.stderr.write(f"usage error: --live-json file not found: {live_path}\n")
            return 2
        try:
            live_workers = _parse_worker_names(
                json.loads(live_path.read_text(encoding="utf-8"))
            )
        except (OSError, json.JSONDecodeError, ValueError) as exc:
            sys.stderr.write(f"usage error: invalid --live-json: {exc}\n")
            return 2
    else:
        account_id = os.environ.get("CLOUDFLARE_ACCOUNT_ID", "").strip()
        token = os.environ.get("CLOUDFLARE_API_TOKEN", "").strip()
        if not account_id or not token:
            sys.stderr.write(
                "usage error: --live-workers requires CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN\n"
            )
            return 2
        try:
            live_workers = fetch_live_workers(account_id, token)
        except (
            RuntimeError,
            ValueError,
            urllib.error.URLError,
            json.JSONDecodeError,
        ) as exc:
            sys.stderr.write(f"error: {exc}\n")
            return 1

    try:
        report = compute_drift(registry, live_workers)
    except ValueError as exc:
        sys.stderr.write(f"usage error: {exc}\n")
        return 2

    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.out is not None:
        out_path = Path(args.out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(rendered, encoding="utf-8")

    c = report["counts"]
    print(
        f"live-workers-drift: live={c['live_total']} accounted={c['accounted']} "
        f"(unit={c['unit']}, live_resource={c['live_resource']}, exclusion={c['exclusion']}) "
        f"unaccounted={c['unaccounted']}"
    )
    if report["unaccounted"]:
        print(f"unaccounted: {', '.join(report['unaccounted'])}")
        if args.fail_on_unaccounted:
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
