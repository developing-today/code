#!/usr/bin/env python3
"""Strict preflight gate for the C9133 cloud (D1/R2) evidence run (#10187).

The cloud run is contingent: it may start only when approved credentials, a
finite spend cap, a named region, and a representative corpus snapshot with
its digest are all available. This runner enforces that trigger and makes
NO cloud call itself:

- Every preflight item is checked before any work. Any missing or invalid
  item is a refusal (exit 3) that names the item; no result is written.
- With --fixture PATH the runner validates a recorded cloud result fixture
  through validate_results.py and, only if it validates, copies it to
  --result PATH. Fixture mode is how the pipeline is exercised until the
  contingent trigger is met; it performs no provider calls.
- Without --fixture, a passing preflight prints the approved run envelope
  (provider, region, spend cap, corpus digest) and exits 4: the live
  provider execution step is a separate, separately approved action and
  is never implied by a passing preflight.

CLI contract: the entire argv is validated, including duplicates and
unknown arguments, before file reads or output writes. Credential values
are never printed; only the presence of the required keys is checked.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import math
import re
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent
RUNNER_VERSION = "id-benchmarks-cloud/1"
OPTIONS = {"--credentials", "--spend-cap-usd", "--region", "--corpus", "--corpus-digest", "--result", "--fixture"}
REQUIRED = {"--credentials", "--spend-cap-usd", "--region", "--corpus", "--corpus-digest", "--result"}
CREDENTIAL_KEYS = ("account_id", "api_token")
DIGEST_RE = re.compile(r"sha256:[0-9a-f]{64}")


class PreflightError(ValueError):
    pass


def parse_args(argv: list[str]) -> dict[str, str]:
    values: dict[str, str] = {}
    index = 0
    while index < len(argv):
        token = argv[index]
        if token.startswith("--") and "=" in token:
            option, value = token.split("=", 1)
        else:
            option, value = token, None
        if option not in OPTIONS:
            raise PreflightError(f"unknown argument: {token}")
        if option in values:
            raise PreflightError(f"duplicate option: {option}")
        if value is None:
            index += 1
            if index >= len(argv) or argv[index].startswith("--"):
                raise PreflightError(f"{option} requires a value")
            value = argv[index]
        if not value:
            raise PreflightError(f"{option} requires a non-empty value")
        values[option] = value
        index += 1
    missing = REQUIRED - values.keys()
    if missing:
        raise PreflightError("missing required option(s): " + ", ".join(sorted(missing)))
    if not DIGEST_RE.fullmatch(values["--corpus-digest"]):
        raise PreflightError("--corpus-digest must be sha256: followed by 64 lowercase hex digits")
    return values


def check_preflight(values: dict[str, str]) -> dict[str, Any]:
    """Return the approved run envelope or raise PreflightError naming the item."""
    credentials_path = Path(values["--credentials"])
    if not credentials_path.is_file():
        raise PreflightError(f"approved credentials not available: {credentials_path} does not exist")
    try:
        credentials = json.loads(credentials_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise PreflightError("approved credentials file is not readable JSON") from exc
    if not isinstance(credentials, dict):
        raise PreflightError("approved credentials file must contain a JSON object")
    missing_keys = [key for key in CREDENTIAL_KEYS
                    if not (isinstance(credentials.get(key), str) and credentials[key])]
    if missing_keys:
        raise PreflightError("approved credentials are missing key(s): " + ", ".join(missing_keys))

    try:
        spend_cap = float(values["--spend-cap-usd"])
    except ValueError as exc:
        raise PreflightError("--spend-cap-usd must be a number") from exc
    if not math.isfinite(spend_cap) or spend_cap <= 0:
        raise PreflightError("--spend-cap-usd must be a finite positive amount")

    region = values["--region"].strip()
    if not region:
        raise PreflightError("--region must name a region")

    corpus_path = Path(values["--corpus"])
    if not corpus_path.is_file():
        raise PreflightError(f"corpus snapshot not available: {corpus_path} does not exist")
    corpus = corpus_path.read_bytes()
    actual = "sha256:" + hashlib.sha256(corpus).hexdigest()
    if actual != values["--corpus-digest"]:
        raise PreflightError(
            f"corpus digest mismatch: declared {values['--corpus-digest']}, computed {actual}")

    return {
        "runner_version": RUNNER_VERSION,
        "provider": "cloudflare",
        "region": region,
        "spend_cap_usd": spend_cap,
        "corpus_digest": actual,
        "corpus_bytes": len(corpus),
        "provider_calls": 0,
    }


def load_validator():
    spec = importlib.util.spec_from_file_location("validate_results", ROOT / "validate_results.py")
    if spec is None or spec.loader is None:
        raise PreflightError("validate_results.py is not loadable")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main(argv: list[str]) -> int:
    try:
        values = parse_args(argv)
        envelope = check_preflight(values)
    except PreflightError as exc:
        print(f"preflight refusal: {exc}", file=sys.stderr)
        return 3
    fixture = values.get("--fixture")
    if fixture is None:
        print("preflight passed: " + json.dumps(envelope, sort_keys=True))
        print("live cloud execution is a separate approved step; no cloud call was made",
              file=sys.stderr)
        return 4
    try:
        document = json.loads(Path(fixture).read_text(encoding="utf-8"))
        load_validator().validate_result(document)
    except (OSError, json.JSONDecodeError, ValueError) as exc:
        print(f"fixture result rejected: {exc}", file=sys.stderr)
        return 1
    result_path = Path(values["--result"])
    result_path.write_text(json.dumps(document, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print("fixture cloud result validated and written: " + json.dumps(envelope, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
