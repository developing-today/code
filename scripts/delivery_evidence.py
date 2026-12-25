#!/usr/bin/env python3
"""Independent, read-only delivery evidence verifier (`fleet.delivery-evidence/v1`).

Re-derives delivery facts independently from read-only GitHub API (`gh api` GET)
and `git ls-remote` queries, evaluates named assertions for mandatory proofs
P1-P8 and extra proofs X1-X14, reports any disagreement between workflow claims
and API-derived facts (API/tag wins), and emits canonical `fleet.delivery-evidence/v1`
JSON plus a deterministic rendered Markdown index.

Pipeline (pure/impure split):
  collect  (impure, GET-only) -> snapshot/ (projected allowlisted API JSON)
  evaluate (pure)             -> evidence.json (fleet.delivery-evidence/v1)
  render   (pure)             -> README.md (deterministic Markdown index)
  check    (pure)             -> schema + self-hash + redaction + link checks

Argument contract (#3352):
  The entire command line is declared below and parsed strictly before any
  subprocess, network call, or file write. Unknown flags, abbreviated flags,
  duplicate single-value options, valueless options, stray positionals, and
  `--opt=value` forms are all usage errors naming the offending argument
  (exit 2). Safety flags (`--probe-live`, `--recompute-asset-digests`) are
  opt-in booleans honoured on every code path.

Exit codes:
  0  all selected assertions pass (or render/check succeeded with all pass)
  1  at least one assertion failed, unresolved DISAGREEMENT, or check failed
  2  usage error or unreadable/invalid input
  3  inconclusive (data unsettled/unavailable within deadline, or blocked-hands)
  4  redaction violation (secret-shaped value or env secret detected; nothing written)

Usage:
  python3 -I scripts/delivery_evidence.py collect \
    --manifest PATH --snapshot-dir DIR [--repo OWNER/REPO] [--gh-bin PATH] \
    [--git-bin PATH] [--settle-seconds N] [--deadline-seconds N] \
    [--max-requests N] [--probe-live] [--recompute-asset-digests] [--now ISO-8601]
  python3 -I scripts/delivery_evidence.py evaluate \
    --manifest PATH --snapshot-dir DIR --out PATH [--only ID] ... \
    [--sla-seconds N] [--gate-budget-seconds N] [--tolerance-seconds N]
  python3 -I scripts/delivery_evidence.py render \
    --evidence PATH --out PATH [--link-base REL]
  python3 -I scripts/delivery_evidence.py check \
    --evidence PATH [--snapshot-dir DIR] [--rendered PATH] [--schema PATH]
"""

from __future__ import annotations

import argparse
import copy
import dataclasses
import hashlib
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

EVIDENCE_SCHEMA_VERSION = "fleet.delivery-evidence/v1"
SNAPSHOT_SCHEMA_VERSION = "fleet.evidence-snapshot/v1"
MANIFEST_SCHEMA_VERSION = "fleet.proof-manifest/v1"
ATTESTATION_HEADER = "release-attestation:v1"

DEFAULT_SCHEMA_PATH = Path(__file__).resolve().parent / "delivery_evidence.schema.json"

ALLOWED_VERDICTS = ("pass", "fail", "inconclusive")
ALLOWED_OUTCOMES = (
    "released",
    "failed",
    "carried-forward",
    "blocked",
    "skipped-no-change",
    "refused",
    "verify-failed",
    "planned-only",
)
ALLOWED_LIGHT_RUNNERS = frozenset(
    {"ubuntu-latest", "ubuntu-slim", "ubuntu-24.04", "ubuntu-22.04"}
)
OPERATOR_SECRET_NAMES = frozenset({"BWS_ACCESS_TOKEN", "OP_SERVICE_ACCOUNT_TOKEN"})

ALL_PROOF_IDS = (
    "P1",
    "P2",
    "P3",
    "P4",
    "P5",
    "P6",
    "P7",
    "P8",
    "X1",
    "X2",
    "X3",
    "X4",
    "X5",
    "X6",
    "X7",
    "X8",
    "X9",
    "X10",
    "X11",
    "X12",
    "X13",
    "X14",
)

PROOF_TITLES = {
    "P1": "No-op change starts no heavy runner",
    "P2": "Changed unit deploys from main",
    "P3": "Shared inputs select dependents",
    "P4": "One failure does not block independent passing release",
    "P5": "Failed unit carries forward",
    "P6": "Overlapping batches cannot promote out of order",
    "P7": "Retries do not duplicate tags or releases",
    "P8": "Fleet publishes its own next binary",
    "X1": "Verified binary-only release (publish, not install)",
    "X2": "IaC-backed deploy (saved plan, no destroy, zero drift)",
    "X3": "Main-only production guard",
    "X4": "Plan-only promotes nothing",
    "X5": "Unmapped path triggers explicit conservative selection or block",
    "X6": "Missing or stale evidence refused",
    "X7": "Post-promotion verify failure marked not successful",
    "X8": "Timing report separates queue from build/test/deploy",
    "X9": "Clean-env two-secret bootstrap via Fleet",
    "X10": "15-minute batching and coalescing without cancellation",
    "X11": "Fallback schedule no-change exits before build runners",
    "X12": "Artifact reuse (test digest == promote digest)",
    "X13": "Repo and unit tags peel to same commit",
    "X14": "Permissions: default read-only, App token via Fleet",
}

EXIT_OK = 0
EXIT_FAIL = 1
EXIT_USAGE = 2
EXIT_INCONCLUSIVE = 3
EXIT_REDACTION = 4

FULL_SHA_RE = re.compile(r"^[0-9a-f]{40}$")
DIGEST_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
REPO_RE = re.compile(r"^[^/\s]+/[^/\s]+$")
SEMVER_RE = re.compile(
    r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$"
)
UNIT_TAG_RE = re.compile(r"^(?P<unit>[^/]+)/v(?P<version>.+)$")
JOB_CLASS_RES = (
    ("gate", re.compile(r"^gate:\s*(.*)$")),
    ("plan", re.compile(r"^plan:\s*(.*)$")),
    ("build", re.compile(r"^build:\s*(\S+)")),
    ("test", re.compile(r"^test:\s*(\S+)")),
    ("promote", re.compile(r"^promote:\s*(\S+)")),
    ("verify", re.compile(r"^verify:\s*(\S+)")),
    ("record", re.compile(r"^record:\s*(.*)$")),
)
BUILD_STEP_RE = re.compile(
    r"\b(build|compile|cargo\s+build|go\s+build|npm\s+run\s+build|make\b|build\.sh)\b",
    re.IGNORECASE,
)
INSTALL_STEP_RE = re.compile(
    r"\b(install|systemctl|launchctl|scp\b|rsync\b|ansible|ssh\b|deploy\s+host)\b",
    re.IGNORECASE,
)

# Secret-redaction regexes (fail-closed; never log matched secret value).
SECRET_PATTERNS = (
    ("github_classic_token", re.compile(r"gh[pousr]_[A-Za-z0-9]{20,}")),
    ("github_fine_grained_pat", re.compile(r"github_pat_[A-Za-z0-9_]{20,}")),
    ("aws_access_key", re.compile(r"AKIA[0-9A-Z]{16}")),
    ("slack_token", re.compile(r"xox[abprs]-[A-Za-z0-9-]{10,}")),
    ("private_key_pem", re.compile(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----")),
    ("bearer_token", re.compile(r"Bearer\s+[A-Za-z0-9._~+/=-]{16,}")),
    (
        "jwt",
        re.compile(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b"),
    ),
    ("bws_or_op_token", re.compile(r"\b(?:bws|ops)_[A-Za-z0-9_]{16,}\b")),
    ("op_ref_with_value", re.compile(r"op://[^\s\"']+[?=][^\s\"']+")),
    (
        "url_secret_query",
        re.compile(
            r"[?&](?:token|sig|signature|key|secret|access_token|api_key)=[^&#\s\"']+"
        ),
    ),
)
SECRET_ENV_NAME_RE = re.compile(
    r"(TOKEN|SECRET|KEY|PASSWORD|PASSWD|CREDENTIAL)", re.IGNORECASE
)

RATE_LIMIT_RE = re.compile(
    r"API rate limit exceeded|secondary rate limit|HTTP\s+429|HTTP\s+50[234]|"
    r"Bad Gateway|Service Unavailable|Gateway Timeout|connection reset|TLS handshake timeout",
    re.IGNORECASE,
)


class UsageError(Exception):
    """Strict CLI argument or unreadable input error (exit 2)."""


class RedactionError(Exception):
    """Fail-closed secret redaction violation (exit 4)."""


class ReadOnlyGuardError(Exception):
    """Attempted non-GET or non-read-only subprocess invocation."""


class SchemaValidationError(Exception):
    """JSON Schema validation failure."""


# ---------------------------------------------------------------------------
# Strict CLI parser (#3352)
# ---------------------------------------------------------------------------


@dataclasses.dataclass(frozen=True)
class CommandSpec:
    value_flags: frozenset[str]
    repeatable_flags: frozenset[str]
    bool_flags: frozenset[str]
    required_flags: frozenset[str]


COMMAND_SPECS = {
    "collect": CommandSpec(
        value_flags=frozenset(
            {
                "--manifest",
                "--snapshot-dir",
                "--repo",
                "--gh-bin",
                "--git-bin",
                "--settle-seconds",
                "--deadline-seconds",
                "--max-requests",
                "--now",
            }
        ),
        repeatable_flags=frozenset(),
        bool_flags=frozenset({"--probe-live", "--recompute-asset-digests"}),
        required_flags=frozenset({"--manifest", "--snapshot-dir"}),
    ),
    "evaluate": CommandSpec(
        value_flags=frozenset(
            {
                "--manifest",
                "--snapshot-dir",
                "--out",
                "--sla-seconds",
                "--gate-budget-seconds",
                "--tolerance-seconds",
            }
        ),
        repeatable_flags=frozenset({"--only"}),
        bool_flags=frozenset(),
        required_flags=frozenset({"--manifest", "--snapshot-dir", "--out"}),
    ),
    "render": CommandSpec(
        value_flags=frozenset({"--evidence", "--out", "--link-base"}),
        repeatable_flags=frozenset(),
        bool_flags=frozenset(),
        required_flags=frozenset({"--evidence", "--out"}),
    ),
    "check": CommandSpec(
        value_flags=frozenset(
            {"--evidence", "--snapshot-dir", "--rendered", "--schema"}
        ),
        repeatable_flags=frozenset(),
        bool_flags=frozenset(),
        required_flags=frozenset({"--evidence"}),
    ),
}


def parse_iso8601(value: str) -> datetime:
    if not isinstance(value, str) or not value.strip():
        raise UsageError(f"invalid ISO-8601 timestamp: {value!r}")
    s = value.strip()
    if s.endswith("Z"):
        s = s[:-1] + "+00:00"
    try:
        dt = datetime.fromisoformat(s)
    except ValueError as exc:
        raise UsageError(f"invalid ISO-8601 timestamp: {value!r}") from exc
    if dt.tzinfo is None:
        raise UsageError(f"ISO-8601 timestamp must include timezone: {value!r}")
    return dt.astimezone(timezone.utc)


def _parse_non_negative_number(
    opt: str, raw: str, *, integer: bool = False
) -> int | float:
    try:
        num: int | float = int(raw) if integer else float(raw)
    except ValueError as exc:
        raise UsageError(f"invalid value for {opt}: {raw!r}") from exc
    if num < 0:
        raise UsageError(f"value for {opt} must be >= 0: {raw!r}")
    return num


def parse_args(argv: list[str]) -> argparse.Namespace:
    """Strictly parse whole argv before any subprocess, network, or file write."""
    if not argv or argv[0] in ("-h", "--help"):
        raise UsageError(
            "expected subcommand (collect | evaluate | render | check); pass --help with a subcommand"
        )
    command = argv[0]
    if command not in COMMAND_SPECS:
        raise UsageError(
            f"unknown subcommand: {command!r} (expected one of {sorted(COMMAND_SPECS)})"
        )

    spec = COMMAND_SPECS[command]
    rest = argv[1:]

    # Refuse `--opt=value`, unknown/abbreviated flags, duplicates, valueless options,
    # and stray positionals before invoking anything.
    values: dict[str, Any] = {}
    repeated: dict[str, list[str]] = {flag: [] for flag in spec.repeatable_flags}
    bools: dict[str, bool] = {flag: False for flag in spec.bool_flags}
    seen_single: set[str] = set()

    i = 0
    while i < len(rest):
        tok = rest[i]
        if tok in ("-h", "--help"):
            raise UsageError(
                f"usage: delivery_evidence.py {command} (see module docstring)"
            )
        if tok.startswith("--") and "=" in tok:
            raise UsageError(
                f"inline --opt=value form is refused; use separate flag and value: {tok!r}"
            )
        if tok in spec.bool_flags:
            if tok in seen_single:
                raise UsageError(f"duplicate flag: {tok!r}")
            seen_single.add(tok)
            bools[tok] = True
            i += 1
            continue
        if tok in spec.value_flags or tok in spec.repeatable_flags:
            if tok in spec.value_flags:
                if tok in seen_single:
                    raise UsageError(f"duplicate option: {tok!r}")
                seen_single.add(tok)
            if i + 1 >= len(rest):
                raise UsageError(f"option requires a value: {tok!r}")
            val = rest[i + 1]
            if val == "" or (val.startswith("-") and not re.match(r"^-\d", val)):
                raise UsageError(f"option requires a value (got {val!r}): {tok!r}")
            if tok in spec.repeatable_flags:
                repeated[tok].append(val)
            else:
                values[tok] = val
            i += 2
            continue
        if tok.startswith("-"):
            raise UsageError(f"unknown or abbreviated flag for {command}: {tok!r}")
        raise UsageError(f"unexpected positional argument for {command}: {tok!r}")

    for req in sorted(spec.required_flags):
        if req not in values:
            raise UsageError(f"missing required option for {command}: {req}")

    ns = argparse.Namespace(command=command)
    if command == "collect":
        ns.manifest = values["--manifest"]
        ns.snapshot_dir = values["--snapshot-dir"]
        ns.repo = values.get("--repo")
        if ns.repo is not None and not REPO_RE.fullmatch(ns.repo):
            raise UsageError(
                f"invalid --repo format (expected OWNER/REPO): {ns.repo!r}"
            )
        ns.gh_bin = values.get("--gh-bin", "gh")
        ns.git_bin = values.get("--git-bin", "git")
        ns.settle_seconds = _parse_non_negative_number(
            "--settle-seconds", values.get("--settle-seconds", "20")
        )
        ns.deadline_seconds = _parse_non_negative_number(
            "--deadline-seconds", values.get("--deadline-seconds", "120")
        )
        ns.max_requests = int(
            _parse_non_negative_number(
                "--max-requests", values.get("--max-requests", "600"), integer=True
            )
        )
        if ns.max_requests < 1:
            raise UsageError(f"--max-requests must be >= 1: {ns.max_requests}")
        ns.probe_live = bools["--probe-live"]
        ns.recompute_asset_digests = bools["--recompute-asset-digests"]
        ns.now = values.get("--now")
        if ns.now is not None:
            parse_iso8601(ns.now)
    elif command == "evaluate":
        ns.manifest = values["--manifest"]
        ns.snapshot_dir = values["--snapshot-dir"]
        ns.out = values["--out"]
        only = repeated["--only"]
        for pid in only:
            if pid not in ALL_PROOF_IDS:
                raise UsageError(
                    f"unknown proof id for --only: {pid!r} (expected one of {ALL_PROOF_IDS})"
                )
        ns.only = tuple(only)
        ns.sla_seconds = _parse_non_negative_number(
            "--sla-seconds", values.get("--sla-seconds", "900")
        )
        ns.gate_budget_seconds = _parse_non_negative_number(
            "--gate-budget-seconds", values.get("--gate-budget-seconds", "180")
        )
        ns.tolerance_seconds = _parse_non_negative_number(
            "--tolerance-seconds", values.get("--tolerance-seconds", "2")
        )
    elif command == "render":
        ns.evidence = values["--evidence"]
        ns.out = values["--out"]
        ns.link_base = values.get("--link-base", "")
    elif command == "check":
        ns.evidence = values["--evidence"]
        ns.snapshot_dir = values.get("--snapshot-dir")
        ns.rendered = values.get("--rendered")
        ns.schema = values.get("--schema", str(DEFAULT_SCHEMA_PATH))
    return ns


# ---------------------------------------------------------------------------
# Secret redaction scanner & fail-closed atomic write
# ---------------------------------------------------------------------------


def scan_for_secrets(text: str, env: dict[str, str] | None = None) -> list[str]:
    """Return list of rule names triggered by `text` (never returns matched secret values)."""
    findings: list[str] = []
    for name, pat in SECRET_PATTERNS:
        if pat.search(text):
            findings.append(name)
    env_map = os.environ if env is None else env
    for k, v in env_map.items():
        if not SECRET_ENV_NAME_RE.search(k):
            continue
        if isinstance(v, str) and len(v) >= 8 and v in text:
            findings.append(f"env_exact:{k}")
    return sorted(set(findings))


def assert_no_secrets(
    text: str, context: str, env: dict[str, str] | None = None
) -> None:
    findings = scan_for_secrets(text, env=env)
    if findings:
        raise RedactionError(
            f"redaction violation in {context}: triggered rules {findings} (output refused)"
        )


def atomic_write_text(
    path: Path,
    text: str,
    *,
    env: dict[str, str] | None = None,
    context: str | None = None,
) -> None:
    """Scan `text` for secrets BEFORE touching disk; write atomically on success."""
    assert_no_secrets(text, context or str(path), env=env)
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=".de-tmp-", dir=str(path.parent))
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def canonical_json(obj: Any, *, pretty: bool = False) -> str:
    if pretty:
        return json.dumps(obj, sort_keys=True, indent=2, ensure_ascii=False) + "\n"
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def sha256_hex(data: bytes | str) -> str:
    raw = data.encode("utf-8") if isinstance(data, str) else data
    return hashlib.sha256(raw).hexdigest()


def compute_index_sha256(evidence: dict[str, Any]) -> str:
    """Self-hash over canonical JSON excluding `index_sha256` and `observation_meta`."""
    body = {
        k: v
        for k, v in evidence.items()
        if k not in ("index_sha256", "observation_meta")
    }
    return sha256_hex(canonical_json(body, pretty=False))


# ---------------------------------------------------------------------------
# Pure stdlib JSON Schema Draft 2020-12 validator
# ---------------------------------------------------------------------------


def _resolve_ref(root_schema: dict[str, Any], ref: str) -> dict[str, Any]:
    if not ref.startswith("#/"):
        raise SchemaValidationError(f"unsupported external $ref: {ref!r}")
    node: Any = root_schema
    for part in ref[2:].split("/"):
        if not isinstance(node, dict) or part not in node:
            raise SchemaValidationError(f"unresolvable $ref: {ref!r}")
        node = node[part]
    return node


def _json_type_matches(value: Any, expected: str) -> bool:
    if expected == "null":
        return value is None
    if expected == "boolean":
        return isinstance(value, bool)
    if expected == "integer":
        return isinstance(value, int) and not isinstance(value, bool)
    if expected == "number":
        return isinstance(value, (int, float)) and not isinstance(value, bool)
    if expected == "string":
        return isinstance(value, str)
    if expected == "array":
        return isinstance(value, list)
    if expected == "object":
        return isinstance(value, dict)
    return False


def validate_schema(
    instance: Any,
    schema: dict[str, Any],
    *,
    root_schema: dict[str, Any] | None = None,
    path: str = "$",
) -> list[str]:
    """Validate `instance` against JSON Schema subset; returns list of error strings."""
    root = schema if root_schema is None else root_schema
    errors: list[str] = []

    if "$ref" in schema:
        target = _resolve_ref(root, schema["$ref"])
        errors.extend(validate_schema(instance, target, root_schema=root, path=path))
        return errors

    if "oneOf" in schema:
        branch_matches = 0
        for branch in schema["oneOf"]:
            if not validate_schema(instance, branch, root_schema=root, path=path):
                branch_matches += 1
        if branch_matches != 1:
            errors.append(
                f"{path}: matched {branch_matches} oneOf branches (expected 1)"
            )
        return errors

    if "const" in schema and instance != schema["const"]:
        errors.append(f"{path}: expected const {schema['const']!r}, got {instance!r}")
        return errors

    if "enum" in schema and instance not in schema["enum"]:
        errors.append(f"{path}: value {instance!r} not in enum {schema['enum']!r}")
        return errors

    if "type" in schema:
        types = schema["type"] if isinstance(schema["type"], list) else [schema["type"]]
        if not any(_json_type_matches(instance, t) for t in types):
            errors.append(
                f"{path}: expected type {types}, got {type(instance).__name__}"
            )
            return errors

    if isinstance(instance, str):
        if "minLength" in schema and len(instance) < schema["minLength"]:
            errors.append(
                f"{path}: string shorter than minLength {schema['minLength']}"
            )
        if "pattern" in schema and re.search(schema["pattern"], instance) is None:
            errors.append(
                f"{path}: string {instance!r} does not match pattern {schema['pattern']!r}"
            )

    if isinstance(instance, (int, float)) and not isinstance(instance, bool):
        if "minimum" in schema and instance < schema["minimum"]:
            errors.append(f"{path}: number {instance} < minimum {schema['minimum']}")

    if isinstance(instance, list) and "items" in schema:
        item_schema = schema["items"]
        for idx, item in enumerate(instance):
            errors.extend(
                validate_schema(
                    item, item_schema, root_schema=root, path=f"{path}[{idx}]"
                )
            )

    if isinstance(instance, dict):
        props = schema.get("properties", {})
        for req in schema.get("required", []):
            if req not in instance:
                errors.append(f"{path}: missing required key {req!r}")
        addl = schema.get("additionalProperties", True)
        for k, v in instance.items():
            if k in props:
                errors.extend(
                    validate_schema(v, props[k], root_schema=root, path=f"{path}.{k}")
                )
            elif addl is False:
                errors.append(f"{path}: unexpected additional property {k!r}")
            elif isinstance(addl, dict):
                errors.extend(
                    validate_schema(v, addl, root_schema=root, path=f"{path}.{k}")
                )
    return errors


# ---------------------------------------------------------------------------
# Read-only gh/git safety guards & retry/settle collector
# ---------------------------------------------------------------------------


_FORBIDDEN_GH_PREFIXES = (
    "-X",
    "--method",
    "-f",
    "--field",
    "-F",
    "--raw-field",
    "--input",
)


def validate_gh_readonly_args(args: list[str]) -> None:
    """Allow only `gh api <endpoint>` GET calls; refuse any write/body override."""
    if not args or args[0] != "api":
        raise ReadOnlyGuardError(
            f"only `gh api` GET calls are permitted, got: {args[:2]!r}"
        )
    for arg in args[1:]:
        if arg in ("-X", "--method", "-f", "--field", "-F", "--raw-field", "--input"):
            raise ReadOnlyGuardError(
                f"write/body override refused in read-only gh call: {arg!r}"
            )
        for pref in _FORBIDDEN_GH_PREFIXES:
            if arg.startswith(pref + "=") or (
                pref in ("-X", "-f", "-F") and arg.startswith(pref)
            ):
                raise ReadOnlyGuardError(
                    f"write/body override refused in read-only gh call: {arg!r}"
                )
        if "/logs" in arg or arg.endswith("/zip"):
            raise ReadOnlyGuardError(
                f"fetching Actions logs or artifact zips is forbidden: {arg!r}"
            )


def validate_git_readonly_args(args: list[str]) -> None:
    """Allow only `git ls-remote ...` calls."""
    if not args or args[0] != "ls-remote":
        raise ReadOnlyGuardError(
            f"only `git ls-remote` is permitted, got: {args[:2]!r}"
        )


def minimal_child_env(base_env: dict[str, str] | None = None) -> dict[str, str]:
    """Minimal environment for child gh/git processes."""
    src = os.environ if base_env is None else base_env
    keep = (
        "PATH",
        "HOME",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "GH_HOST",
    )
    out = {k: src[k] for k in keep if k in src}
    out["GIT_TERMINAL_PROMPT"] = "0"
    return out


def _parse_retry_after(stderr_and_headers: str) -> float | None:
    m = re.search(r"retry-after:\s*(\d+(?:\.\d+)?)", stderr_and_headers, re.IGNORECASE)
    if m:
        return max(0.0, float(m.group(1)))
    m = re.search(r"x-ratelimit-reset:\s*(\d+)", stderr_and_headers, re.IGNORECASE)
    if m:
        return max(0.0, float(m.group(1)) - time.time())
    return None


def _is_retryable_read_error(returncode: int, stderr: str) -> bool:
    if returncode == 0:
        return False
    return bool(RATE_LIMIT_RE.search(stderr))


def _default_runner(
    cmd: list[str], env: dict[str, str]
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(cmd, env=env, capture_output=True, text=True, check=False)


def fetch_with_retry(
    cmd: list[str],
    *,
    is_git: bool = False,
    runner: Callable[
        [list[str], dict[str, str]], subprocess.CompletedProcess[str]
    ] = _default_runner,
    sleep_fn: Callable[[float], None] = time.sleep,
    clock_fn: Callable[[], float] = time.monotonic,
    rng: random.Random | None = None,
    max_attempts: int = 4,
    deadline_seconds: float = 120.0,
    env: dict[str, str] | None = None,
) -> tuple[int, str, str, int]:
    """Execute a validated read-only gh/git command with bounded jittered retries.

    Returns (returncode, stdout, stderr, attempts_used).
    """
    if is_git:
        validate_git_readonly_args(cmd[1:])
    else:
        validate_gh_readonly_args(cmd[1:])

    child_env = minimal_child_env(env)
    r = rng if rng is not None else random.Random(0)
    start = clock_fn()
    delay = 2.0
    attempts = 0
    last_rc = 1
    last_out = ""
    last_err = ""

    while attempts < max_attempts:
        attempts += 1
        proc = runner(cmd, child_env)
        last_rc, last_out, last_err = proc.returncode, proc.stdout, proc.stderr
        assert_no_secrets(last_err, f"stderr:{cmd[0]}", env=env)
        if last_rc == 0:
            return last_rc, last_out, last_err, attempts
        if not _is_retryable_read_error(last_rc, last_err) or attempts >= max_attempts:
            return last_rc, last_out, last_err, attempts
        retry_after = _parse_retry_after(last_err)
        wait = retry_after if retry_after is not None else delay + r.uniform(0.0, 2.0)
        elapsed = clock_fn() - start
        if elapsed + wait > deadline_seconds:
            return last_rc, last_out, last_err, attempts
        sleep_fn(wait)
        delay *= 2.0
    return last_rc, last_out, last_err, attempts


def collect_settled(
    fetch_fn: Callable[[], tuple[int, Any, bool, str]],
    *,
    settle_seconds: float = 20.0,
    deadline_seconds: float = 120.0,
    sleep_fn: Callable[[float], None] = time.sleep,
    clock_fn: Callable[[], float] = time.monotonic,
    rng: random.Random | None = None,
) -> tuple[Any, bool, int, str]:
    """Read -> wait settle -> re-read until two consecutive canonical reads match & terminal.

    `fetch_fn()` returns (status_code, projected_payload, is_terminal, err_detail).
    Returns (last_payload, settled, total_reads, last_err).
    """
    r = rng if rng is not None else random.Random(0)
    start = clock_fn()
    prev_hash: str | None = None
    last_payload: Any = None
    last_err = ""
    reads = 0
    backoff = max(0.0, settle_seconds)

    while True:
        reads += 1
        status, payload, is_terminal, err = fetch_fn()
        last_payload = payload
        last_err = err
        if status == 200 and is_terminal:
            cur_hash = sha256_hex(canonical_json(payload, pretty=False))
            if prev_hash == cur_hash:
                return payload, True, reads, ""
            prev_hash = cur_hash
        else:
            prev_hash = None

        elapsed = clock_fn() - start
        wait = (
            backoff
            if reads == 1
            else min(max(backoff, 1.0) * (1.5 ** (reads - 1)), 30.0)
        )
        if reads > 1 and wait > 0:
            wait += r.uniform(0.0, min(1.0, wait * 0.25))
        if elapsed + wait > deadline_seconds or (
            reads >= 2 and settle_seconds == 0 and not is_terminal
        ):
            if reads >= 2 and status == 200 and is_terminal and prev_hash is not None:
                # One final check exceeded deadline -> inconclusive.
                return (
                    last_payload,
                    False,
                    reads,
                    "deadline exceeded before two matching terminal reads",
                )
            return (
                last_payload,
                False,
                reads,
                last_err or "deadline exceeded before settling",
            )
        sleep_fn(wait)


# ---------------------------------------------------------------------------
# Allowlist projections (drop undeclared fields / emails / download tokens)
# ---------------------------------------------------------------------------


def _pick(obj: dict[str, Any], keys: tuple[str, ...]) -> dict[str, Any]:
    return {k: obj.get(k) for k in keys if k in obj}


def project_run(raw: dict[str, Any]) -> dict[str, Any]:
    out = _pick(
        raw,
        (
            "id",
            "name",
            "path",
            "event",
            "status",
            "conclusion",
            "head_branch",
            "head_sha",
            "run_number",
            "run_attempt",
            "created_at",
            "run_started_at",
            "updated_at",
            "previous_attempt_url",
            "check_suite_id",
            "html_url",
        ),
    )
    actor = raw.get("triggering_actor")
    if isinstance(actor, dict) and "login" in actor:
        out["triggering_actor"] = actor["login"]
    elif isinstance(actor, str):
        out["triggering_actor"] = actor
    if isinstance(raw.get("referenced_workflows"), list):
        out["referenced_workflows"] = [
            _pick(rw, ("path", "sha", "ref"))
            for rw in raw["referenced_workflows"]
            if isinstance(rw, dict)
        ]
    return out


def project_job(raw: dict[str, Any]) -> dict[str, Any]:
    out = _pick(
        raw,
        (
            "id",
            "run_id",
            "run_attempt",
            "name",
            "status",
            "conclusion",
            "created_at",
            "started_at",
            "completed_at",
            "runner_id",
            "runner_name",
            "runner_group_name",
            "labels",
            "html_url",
        ),
    )
    check_url = raw.get("check_run_url")
    if isinstance(check_url, str):
        m = re.search(r"/check-runs/(\d+)$", check_url)
        if m:
            out["check_run_id"] = int(m.group(1))
    if isinstance(raw.get("steps"), list):
        out["steps"] = [
            _pick(
                s,
                (
                    "name",
                    "status",
                    "conclusion",
                    "number",
                    "started_at",
                    "completed_at",
                ),
            )
            for s in raw["steps"]
            if isinstance(s, dict)
        ]
    return out


def project_artifact(raw: dict[str, Any]) -> dict[str, Any]:
    out = _pick(
        raw,
        (
            "id",
            "name",
            "size_in_bytes",
            "expired",
            "created_at",
            "updated_at",
            "digest",
        ),
    )
    wr = raw.get("workflow_run")
    if isinstance(wr, dict):
        out["workflow_run"] = _pick(wr, ("id", "head_sha", "head_branch"))
    return out


def project_release(raw: dict[str, Any]) -> dict[str, Any]:
    out = _pick(
        raw,
        (
            "id",
            "tag_name",
            "name",
            "draft",
            "prerelease",
            "immutable",
            "target_commitish",
            "created_at",
            "published_at",
            "html_url",
        ),
    )
    author = raw.get("author")
    if isinstance(author, dict) and "login" in author:
        out["author"] = author["login"]
    elif isinstance(author, str):
        out["author"] = author
    if isinstance(raw.get("assets"), list):
        out["assets"] = [
            _pick(a, ("id", "name", "size", "digest", "state", "updated_at"))
            for a in raw["assets"]
            if isinstance(a, dict)
        ]
    return out


def project_tag_object(raw: dict[str, Any]) -> dict[str, Any]:
    out = _pick(raw, ("sha", "tag", "message"))
    tagger = raw.get("tagger")
    if isinstance(tagger, dict):
        # Intentionally drop tagger.email.
        out["tagger"] = _pick(tagger, ("name", "date"))
    obj = raw.get("object")
    if isinstance(obj, dict):
        out["object"] = _pick(obj, ("sha", "type"))
    return out


def project_check_run(raw: dict[str, Any]) -> dict[str, Any]:
    out = _pick(
        raw,
        (
            "id",
            "name",
            "status",
            "conclusion",
            "started_at",
            "completed_at",
            "details_url",
        ),
    )
    app = raw.get("app")
    if isinstance(app, dict) and "slug" in app:
        out["app_slug"] = app["slug"]
    output = raw.get("output")
    if isinstance(output, dict):
        out["output"] = _pick(output, ("title", "summary"))
    return out


def project_deployment(raw: dict[str, Any]) -> dict[str, Any]:
    return _pick(raw, ("id", "sha", "ref", "environment", "created_at", "updated_at"))


def project_deployment_status(raw: dict[str, Any]) -> dict[str, Any]:
    return _pick(
        raw,
        (
            "id",
            "state",
            "environment",
            "environment_url",
            "log_url",
            "created_at",
            "description",
        ),
    )


def project_compare(raw: dict[str, Any]) -> dict[str, Any]:
    return _pick(raw, ("status", "ahead_by", "behind_by", "total_commits"))


def project_branch(raw: dict[str, Any]) -> dict[str, Any]:
    out = {"name": raw.get("name"), "protected": bool(raw.get("protected", False))}
    commit = raw.get("commit")
    if isinstance(commit, dict) and "sha" in commit:
        out["commit_sha"] = commit["sha"]
    return out


def project_secret_names(raw: dict[str, Any]) -> dict[str, Any]:
    secrets = raw.get("secrets", [])
    names = sorted(
        s["name"]
        for s in secrets
        if isinstance(s, dict) and isinstance(s.get("name"), str)
    )
    return {"names": names}


def strip_url_userinfo_and_query(url: str) -> str:
    parsed = urllib.parse.urlsplit(url)
    host = parsed.hostname or ""
    if parsed.port:
        host = f"{host}:{parsed.port}"
    return urllib.parse.urlunsplit((parsed.scheme, host, parsed.path, "", ""))


def probe_live_endpoint(
    url: str, allowed_hosts: set[str], timeout: float = 10.0
) -> dict[str, Any]:
    """Optional unauthenticated GET probe with no redirects and host allowlist."""
    parsed = urllib.parse.urlsplit(url)
    if parsed.scheme not in ("https", "http"):
        return {
            "error": f"unsupported scheme: {parsed.scheme}",
            "http_status": None,
            "observed": None,
        }
    if parsed.hostname not in allowed_hosts:
        return {
            "error": f"host not allowlisted: {parsed.hostname}",
            "http_status": None,
            "observed": None,
        }
    clean_url = strip_url_userinfo_and_query(url)

    class _NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(
            self, req: Any, fp: Any, code: int, msg: str, headers: Any, newurl: str
        ) -> Any:
            return None

    opener = urllib.request.build_opener(_NoRedirect)
    req = urllib.request.Request(clean_url, method="GET")
    try:
        with opener.open(req, timeout=timeout) as resp:
            body = resp.read(4096).decode("utf-8", errors="replace").strip()
            return {
                "url": clean_url,
                "http_status": resp.status,
                "observed": body[:256],
                "probe": "generator",
            }
    except urllib.error.HTTPError as exc:
        return {
            "url": clean_url,
            "http_status": exc.code,
            "observed": None,
            "probe": "generator",
        }
    except Exception as exc:
        return {
            "url": clean_url,
            "http_status": None,
            "observed": None,
            "error": type(exc).__name__,
            "probe": "generator",
        }


# ---------------------------------------------------------------------------
# Pure oracles & parsers (directly tested by PBT/MBT/mutation suites)
# ---------------------------------------------------------------------------


def parse_semver(version: str) -> tuple[int, int, int, tuple[Any, ...]] | None:
    """Parse SemVer string into a comparable tuple (major, minor, patch, prerelease_key)."""
    if not isinstance(version, str):
        return None
    m = SEMVER_RE.fullmatch(version)
    if not m:
        return None
    major, minor, patch = int(m.group(1)), int(m.group(2)), int(m.group(3))
    pre = m.group(4)
    if pre is None:
        # Release > any prerelease per SemVer 2.0.0.
        pre_key: tuple[Any, ...] = (1, ())
    else:
        parts = []
        for p in pre.split("."):
            if p.isdigit():
                parts.append((0, int(p)))
            else:
                parts.append((1, p))
        pre_key = (0, tuple(parts))
    return (major, minor, patch, pre_key)


def semver_gt(a: str, b: str) -> bool:
    pa, pb = parse_semver(a), parse_semver(b)
    if pa is None or pb is None:
        return False
    return pa > pb


def parse_ls_remote_tags(text: str) -> dict[str, dict[str, Any]]:
    """Parse `git ls-remote --tags` output using the annotated-tag peel rule.

    Annotated iff BOTH `refs/tags/<name>` and `refs/tags/<name>^{}` lines appear
    with distinct 40-hex SHAs. Lightweight tag has only `refs/tags/<name>`.
    """
    raw_base: dict[str, list[str]] = {}
    raw_peeled: dict[str, list[str]] = {}
    for line in text.splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) != 2:
            continue
        sha, ref = parts
        if not FULL_SHA_RE.fullmatch(sha):
            continue
        if not ref.startswith("refs/tags/"):
            continue
        name = ref[len("refs/tags/") :]
        if name.endswith("^{}"):
            base = name[:-3]
            raw_peeled.setdefault(base, []).append(sha)
        else:
            raw_base.setdefault(name, []).append(sha)

    result: dict[str, dict[str, Any]] = {}
    for name in sorted(set(raw_base) | set(raw_peeled)):
        bases = raw_base.get(name, [])
        peels = raw_peeled.get(name, [])
        duplicate = len(bases) > 1 or len(peels) > 1
        base_sha = bases[0] if bases else None
        peel_sha = peels[0] if peels else None
        if base_sha is not None and peel_sha is not None and base_sha != peel_sha:
            result[name] = {
                "tag_object": base_sha,
                "peeled_commit": peel_sha,
                "annotated": True,
                "duplicate": duplicate,
                "count": len(bases),
            }
        elif base_sha is not None and peel_sha is None:
            result[name] = {
                "tag_object": None,
                "peeled_commit": base_sha,
                "annotated": False,
                "duplicate": duplicate,
                "count": len(bases),
            }
        else:
            # Malformed: dangling ^{} or identical base/peel.
            result[name] = {
                "tag_object": base_sha,
                "peeled_commit": peel_sha or base_sha,
                "annotated": False,
                "malformed": True,
                "duplicate": duplicate,
                "count": len(bases),
            }
    return result


def parse_attestation(message: str | None) -> dict[str, Any] | None:
    """Parse `release-attestation:v1` block matching pkgs/deploy/deploy.py grammar.

    Fail closed: returns None when missing required fields, bad semver, bad 40-hex
    commit sha, malformed `run:` line, or any non-`success` conclusion.
    Also parses additive fields (`artifact:`, `fleet:`, `unit-tags:`).
    """
    if not message:
        return None
    lines = message.splitlines()
    try:
        start = lines.index(ATTESTATION_HEADER)
    except ValueError:
        return None
    fields: dict[str, str] = {}
    runs: list[tuple[str, str, str, str]] = []
    for line in lines[start + 1 :]:
        if line.startswith("run: "):
            parts = line[len("run: ") :].rsplit(" ", 3)
            if len(parts) != 4:
                return None
            runs.append((parts[0], parts[1], parts[2], parts[3]))
        elif ": " in line:
            key, value = line.split(": ", 1)
            fields[key.strip()] = value.strip()
        elif line.strip() == "":
            continue
        else:
            break

    app = fields.get("app")
    version = fields.get("version")
    commit = fields.get("commit")
    if not app or not version or not commit or not runs:
        return None
    if parse_semver(version) is None or not FULL_SHA_RE.fullmatch(commit):
        return None
    if any(conclusion != "success" for _w, _i, conclusion, _s in runs):
        return None
    out: dict[str, Any] = {
        "app": app,
        "version": version,
        "commit": commit,
        "runs": runs,
    }
    if "artifact" in fields:
        out["artifact"] = fields["artifact"]
    if "fleet" in fields:
        out["fleet"] = fields["fleet"]
    if "unit-tags" in fields:
        raw_ut = fields["unit-tags"]
        out["unit_tags"] = [t.strip() for t in re.split(r"[,\s]+", raw_ut) if t.strip()]
    return out


def classify_job(name: str) -> tuple[str | None, str | None]:
    """Classify job name into (bucket_kind, unit_or_label)."""
    for kind, pat in JOB_CLASS_RES:
        m = pat.match(name)
        if m:
            return kind, m.group(1).strip() if m.group(1) else None
    return None, None


def compute_timing_buckets(
    jobs: list[dict[str, Any]],
    *,
    run_created_at: str | None = None,
    run_updated_at: str | None = None,
    t0_push_at: str | None = None,
    t0_source: str | None = None,
    sla_seconds: float = 900.0,
    tolerance_seconds: float = 2.0,
) -> dict[str, Any]:
    """Compute separate queue/build/test/deploy/verify durations from job API timestamps.

    Skipped jobs (`runner_id is None`) contribute 0 to every bucket.
    Queue delay is per-job (`started_at - created_at`), never run-level.
    """
    queue_s = 0.0
    build_s = 0.0
    test_s = 0.0
    deploy_s = 0.0
    verify_s = 0.0
    other_s = 0.0
    unclassified: list[str] = []
    violations: list[str] = []
    per_unit: dict[str, dict[str, float]] = {}

    for job in jobs:
        name = str(job.get("name", ""))
        runner_id = job.get("runner_id")
        if runner_id is None:
            continue
        c_raw, s_raw, e_raw = (
            job.get("created_at"),
            job.get("started_at"),
            job.get("completed_at"),
        )
        if not c_raw or not s_raw or not e_raw:
            violations.append(f"missing timestamps on runner-assigned job {name!r}")
            continue
        try:
            c_dt, s_dt, e_dt = (
                parse_iso8601(c_raw),
                parse_iso8601(s_raw),
                parse_iso8601(e_raw),
            )
        except UsageError:
            violations.append(f"invalid ISO-8601 timestamp on job {name!r}")
            continue
        if not (c_dt <= s_dt <= e_dt):
            violations.append(f"non-monotonic timestamps on job {name!r}")
            continue

        jq = (s_dt - c_dt).total_seconds()
        jr = (e_dt - s_dt).total_seconds()
        queue_s += jq

        kind, target = classify_job(name)
        if kind is None:
            unclassified.append(name)
            other_s += jr
        elif kind == "build":
            build_s += jr
        elif kind == "test":
            test_s += jr
        elif kind == "promote":
            deploy_s += jr
        elif kind == "verify":
            verify_s += jr
        else:
            other_s += jr

        if target and kind in ("build", "test", "promote", "verify"):
            unit_key = target.split()[0]
            ub = per_unit.setdefault(
                unit_key,
                {
                    "queue_s": 0.0,
                    "build_s": 0.0,
                    "test_s": 0.0,
                    "deploy_s": 0.0,
                    "verify_s": 0.0,
                },
            )
            ub["queue_s"] += jq
            bkey = "deploy_s" if kind == "promote" else f"{kind}_s"
            ub[bkey] += jr

    batch_wait_s: float | None = None
    sla_met: bool | None = None
    if t0_push_at and run_created_at:
        try:
            t0_dt = parse_iso8601(t0_push_at)
            rc_dt = parse_iso8601(run_created_at)
            delta = (rc_dt - t0_dt).total_seconds()
            if delta < 0:
                violations.append(f"negative batch_wait_s={delta}")
                batch_wait_s = 0.0
            else:
                batch_wait_s = round(delta, 3)
            sla_met = delta <= sla_seconds
        except UsageError:
            violations.append("invalid t0_push_at or run_created_at")

    wall_s: float | None = None
    if run_created_at and run_updated_at:
        try:
            wall_dt = (
                parse_iso8601(run_updated_at) - parse_iso8601(run_created_at)
            ).total_seconds()
            wall_s = round(max(0.0, wall_dt), 3)
        except UsageError:
            violations.append("invalid run_created_at or run_updated_at")

    total_sum = queue_s + build_s + test_s + deploy_s + verify_s + other_s
    # Note: parallel jobs can make Σ job durations > wall_s; check each job fits in wall
    # when checking single-chain runs, and check total_sum invariant against summed wall
    # or explicit flag. For single-job or serial runs Σ <= wall_s + tolerance.
    # Always report rounded exact numbers.
    if (
        wall_s is not None
        and len([j for j in jobs if j.get("runner_id") is not None]) <= 1
    ):
        if total_sum > wall_s + tolerance_seconds:
            violations.append(
                f"sum of buckets ({total_sum:.2f}s) exceeds wall ({wall_s:.2f}s)"
            )

    return {
        "batch_wait_s": batch_wait_s,
        "queue_s": round(queue_s, 3),
        "build_s": round(build_s, 3),
        "test_s": round(test_s, 3),
        "deploy_s": round(deploy_s, 3),
        "verify_s": round(verify_s, 3),
        "other_s": round(other_s, 3),
        "wall_s": wall_s,
        "sla_15min_met": sla_met,
        "t0_source": t0_source,
        "unclassified_jobs": sorted(unclassified),
        "invariants_ok": len(violations) == 0 and len(unclassified) == 0,
        "violations": violations,
        "per_unit": per_unit,
    }


def check_no_heavy_runner(
    runs_with_jobs: list[tuple[dict[str, Any], list[dict[str, Any]]]],
    *,
    gate_budget_seconds: float = 180.0,
    light_runner_labels: frozenset[str] = ALLOWED_LIGHT_RUNNERS,
) -> dict[str, Any]:
    """Direct set predicate for 'no heavy runner started' (runner_id != null, NOT labels)."""
    violations: list[str] = []
    gate_runner_jobs = 0
    non_gate_runner_jobs = 0
    for run, jobs in runs_with_jobs:
        run_id = run.get("id")
        assigned = [j for j in jobs if j.get("runner_id") is not None]
        gate_in_run = 0
        for j in assigned:
            name = str(j.get("name", ""))
            kind, _ = classify_job(name)
            labels = set(j.get("labels") or [])
            if kind != "gate":
                non_gate_runner_jobs += 1
                violations.append(
                    f"run {run_id}: non-gate job {name!r} allocated runner_id={j.get('runner_id')}"
                )
                continue
            gate_in_run += 1
            gate_runner_jobs += 1
            if labels and not labels.issubset(light_runner_labels):
                violations.append(
                    f"run {run_id}: gate job {name!r} used non-light labels {sorted(labels)}"
                )
            s_raw, e_raw = j.get("started_at"), j.get("completed_at")
            if s_raw and e_raw:
                try:
                    dur = (parse_iso8601(e_raw) - parse_iso8601(s_raw)).total_seconds()
                    if dur > gate_budget_seconds:
                        violations.append(
                            f"run {run_id}: gate job {name!r} duration {dur:.1f}s > budget {gate_budget_seconds:.1f}s"
                        )
                except UsageError:
                    violations.append(
                        f"run {run_id}: gate job {name!r} has invalid timestamps"
                    )
        if gate_in_run > 1:
            violations.append(
                f"run {run_id}: {gate_in_run} gate runner jobs allocated (max 1)"
            )
    return {
        "ok": len(violations) == 0 and non_gate_runner_jobs == 0,
        "gate_runner_jobs": gate_runner_jobs,
        "non_gate_runner_jobs": non_gate_runner_jobs,
        "violations": violations,
    }


def _match_glob(path: str, pattern: str) -> bool:
    """Simple POSIX-like glob matcher supporting **, *, and prefix/exact paths."""
    p = pattern.replace("\\", "/").lstrip("/")
    s = path.replace("\\", "/").lstrip("/")
    regex_parts = []
    i = 0
    while i < len(p):
        if p[i : i + 3] == "**/":
            regex_parts.append("(?:.*/)?")
            i += 3
        elif p[i : i + 2] == "**":
            regex_parts.append(".*")
            i += 2
        elif p[i] == "*":
            regex_parts.append("[^/]*")
            i += 1
        elif p[i] == "?":
            regex_parts.append("[^/]")
            i += 1
        else:
            regex_parts.append(re.escape(p[i]))
            i += 1
    return re.fullmatch("".join(regex_parts), s) is not None


def compute_expected_closure(
    dependency_map: dict[str, Any],
    changed_paths: list[str],
) -> dict[str, Any]:
    """Independent reference planner: transitive closure over paths, shared_inputs, and deps."""
    units_def: dict[str, dict[str, Any]] = dependency_map.get("units", {})
    ignore_globs: list[str] = dependency_map.get("ignore", [])

    directly_hit: dict[str, list[str]] = {}
    unmapped: list[str] = []

    for path in sorted(set(changed_paths)):
        if any(_match_glob(path, g) for g in ignore_globs):
            continue
        matched_any = False
        for uid, spec in sorted(units_def.items()):
            globs = list(spec.get("paths", [])) + list(spec.get("shared_inputs", []))
            if any(_match_glob(path, g) for g in globs):
                directly_hit.setdefault(uid, []).append(path)
                matched_any = True
        if not matched_any:
            unmapped.append(path)

    # Reverse dependency graph: dep -> dependents.
    rev_deps: dict[str, set[str]] = {uid: set() for uid in units_def}
    for uid, spec in units_def.items():
        for dep in spec.get("deps", []):
            rev_deps.setdefault(dep, set()).add(uid)

    selected = set(directly_hit.keys())
    queue = list(selected)
    reasons: dict[str, list[str]] = {
        uid: list(paths) for uid, paths in directly_hit.items()
    }
    while queue:
        cur = queue.pop(0)
        for nxt in sorted(rev_deps.get(cur, set())):
            if nxt not in selected:
                selected.add(nxt)
                queue.append(nxt)
            reasons.setdefault(nxt, []).append(f"dep:{cur}")

    return {
        "selected": sorted(selected),
        "deployable_selected": sorted(
            u for u in selected if units_def.get(u, {}).get("kind") != "lib"
        ),
        "unmapped": sorted(unmapped),
        "reasons": {k: sorted(set(v)) for k, v in sorted(reasons.items())},
    }


def parse_workflow_static(text: str) -> dict[str, Any]:
    """Static regex/indent-aware scan of workflow YAML (permissions, secrets, triggers)."""
    top_perms: dict[str, str] = {}
    in_perms = False
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip(" "))
        if indent == 0:
            if stripped == "permissions:" or stripped.startswith("permissions:"):
                in_perms = True
                val = stripped[len("permissions:") :].strip()
                if val in ("read-all", "write-all"):
                    top_perms["*"] = val
                    in_perms = False
                elif val == "{}":
                    top_perms["__empty__"] = "none"
                    in_perms = False
            else:
                in_perms = False
        elif in_perms and indent > 0 and ":" in stripped:
            k, v = stripped.split(":", 1)
            top_perms[k.strip()] = v.strip().strip("\"'")

    secrets_refs = sorted(
        set(re.findall(r"\bsecrets\.([A-Za-z_][A-Za-z0-9_]*)\b", text))
    )
    has_prt = bool(re.search(r"^\s*pull_request_target\s*:", text, re.MULTILINE))
    schedule_crons = re.findall(r"cron:\s*[\"']([^\"']+)[\"']", text)
    return {
        "top_level_permissions": top_perms,
        "secrets_referenced": secrets_refs,
        "has_pull_request_target": has_prt,
        "schedule_crons": schedule_crons,
    }


def intervals_overlap(
    a_start: str | None, a_end: str | None, b_start: str | None, b_end: str | None
) -> bool:
    if not (a_start and a_end and b_start and b_end):
        return False
    as_dt, ae_dt = parse_iso8601(a_start), parse_iso8601(a_end)
    bs_dt, be_dt = parse_iso8601(b_start), parse_iso8601(b_end)
    return as_dt < be_dt and bs_dt < ae_dt


def _make_assertion(
    aid: str,
    verdict: str,
    oracle: str,
    detail: str,
    evidence_refs: list[str] | None = None,
) -> dict[str, Any]:
    assert verdict in ALLOWED_VERDICTS, f"invalid verdict {verdict!r}"
    return {
        "id": aid,
        "verdict": verdict,
        "oracle": oracle,
        "detail": detail,
        "evidence_refs": sorted(set(evidence_refs or [])),
    }


def _aggregate_verdict(
    assertions: list[dict[str, Any]], disagreements: list[dict[str, Any]]
) -> str:
    if any(a["verdict"] == "fail" for a in assertions) or disagreements:
        return "fail"
    if not assertions or any(a["verdict"] == "inconclusive" for a in assertions):
        return "inconclusive"
    return "pass"


def _empty_unit_record(
    proof_id: str,
    unit: str,
    sha: str,
    outcome: str = "planned-only",
    dest_type: str = "github-release",
    env: str = "production",
    ref: str | None = None,
) -> dict[str, Any]:
    if outcome not in ALLOWED_OUTCOMES:
        raise ValueError(
            f"outcome {outcome!r} not in closed vocabulary {ALLOWED_OUTCOMES}"
        )
    return {
        "schema": EVIDENCE_SCHEMA_VERSION,
        "proof": proof_id,
        "unit": unit,
        "sha": sha,
        "artifact_digest": None,
        "artifact": None,
        "checks": [],
        "outcome": outcome,
        "destination": {"type": dest_type, "env": env, "ref": ref},
        "tags": [],
        "release": None,
        "fleet": None,
        "live_verify": None,
        "timings": {
            "batch_wait_s": None,
            "queue_s": None,
            "build_s": None,
            "test_s": None,
            "deploy_s": None,
            "verify_s": None,
            "other_s": None,
            "wall_s": None,
            "sla_15min_met": None,
            "t0_source": None,
            "unclassified_jobs": [],
        },
        "attempt": None,
        "sources": [],
        "disagreements": [],
    }


def _checks_from_jobs(jobs: list[dict[str, Any]]) -> list[dict[str, Any]]:
    out = []
    for j in sorted(
        jobs, key=lambda x: (str(x.get("name", "")), int(x.get("id") or 0))
    ):
        out.append(
            {
                "name": str(j.get("name", "")),
                "check_run_id": j.get("check_run_id", j.get("id")),
                "job_id": j.get("id"),
                "run_id": j.get("run_id"),
                "attempt": j.get("run_attempt"),
                "conclusion": j.get("conclusion"),
                "runner_id": j.get("runner_id"),
                "started_at": j.get("started_at"),
                "completed_at": j.get("completed_at"),
                "url": j.get("html_url"),
            }
        )
    return out


# ---------------------------------------------------------------------------
# Snapshot helpers
# ---------------------------------------------------------------------------


def _snap_get(snapshot: dict[str, Any], key: str, default: Any = None) -> Any:
    return snapshot.get("data", {}).get(key, default)


def _snap_has(snapshot: dict[str, Any], key: str) -> bool:
    return key in snapshot.get("data", {})


def _tags_dict(raw: Any) -> dict[str, dict[str, Any]]:
    if isinstance(raw, str):
        return parse_ls_remote_tags(raw)
    if isinstance(raw, dict):
        return raw
    return {}


def _release_asset_digest(
    release: dict[str, Any] | None, *, skip_sidecar: bool = True
) -> str | None:
    if not isinstance(release, dict):
        return None
    for a in release.get("assets", []) or []:
        name = str(a.get("name", ""))
        if skip_sidecar and name.endswith(".sha256"):
            continue
        if isinstance(a.get("digest"), str) and DIGEST_RE.fullmatch(a["digest"]):
            return a["digest"]
    return None


def _sidecar_digest(release: dict[str, Any] | None) -> str | None:
    if not isinstance(release, dict):
        return None
    for a in release.get("assets", []) or []:
        name = str(a.get("name", ""))
        if name.endswith(".sha256"):
            if isinstance(a.get("content"), str):
                m = re.search(r"\b([0-9a-f]{64})\b", a["content"])
                if m:
                    return f"sha256:{m.group(1)}"
            if isinstance(a.get("digest"), str) and DIGEST_RE.fullmatch(a["digest"]):
                return a["digest"]
    return None


# ---------------------------------------------------------------------------
# Proof evaluators: P1-P8 and X1-X14
# ---------------------------------------------------------------------------


def _eval_p1(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P1"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    prefix = f"proof/{pid}"
    noop_runs = _snap_get(snap, f"{prefix}/runs")
    control_runs = _snap_get(snap, f"{prefix}/control_runs")
    if noop_runs is None:
        assertions.append(
            _make_assertion(
                "P1.no-heavy",
                "inconclusive",
                "predicate-definition",
                "missing noop runs in snapshot",
            )
        )
        return _finish_proof(
            pid,
            spec,
            assertions,
            disagreements,
            [],
            {},
            None,
            ["missing snapshot data"],
        )

    pairs = [(r, r.get("jobs", [])) for r in noop_runs]
    pred = check_no_heavy_runner(pairs, gate_budget_seconds=cfg["gate_budget_seconds"])
    assertions.append(
        _make_assertion(
            "P1.no-heavy",
            "pass" if pred["ok"] else "fail",
            "predicate-definition",
            "no heavy runner allocated"
            if pred["ok"]
            else "; ".join(pred["violations"]),
            [f"run:{r.get('id')}" for r in noop_runs],
        )
    )
    assertions.append(
        _make_assertion(
            "P1.gate-light",
            "pass"
            if pred["ok"] and pred["gate_runner_jobs"] <= len(noop_runs)
            else "fail",
            "predicate-definition",
            f"gate_runner_jobs={pred['gate_runner_jobs']} across {len(noop_runs)} run(s)",
        )
    )
    assertions.append(
        _make_assertion(
            "P1.no-delivery-run-builds",
            "pass" if pred["non_gate_runner_jobs"] == 0 else "fail",
            "predicate-definition",
            f"non_gate_runner_jobs={pred['non_gate_runner_jobs']}",
        )
    )

    if control_runs is None:
        assertions.append(
            _make_assertion(
                "P1.control-nonvacuous",
                "inconclusive",
                "control-nonvacuous",
                "missing control_runs in snapshot",
            )
        )
    else:
        has_ctrl_build = any(
            classify_job(str(j.get("name", "")))[0] == "build"
            and j.get("runner_id") is not None
            for r in control_runs
            for j in r.get("jobs", [])
        )
        assertions.append(
            _make_assertion(
                "P1.control-nonvacuous",
                "pass" if has_ctrl_build else "fail",
                "control-nonvacuous",
                "paired deployable control allocated build runner"
                if has_ctrl_build
                else "control run lacked build runner job",
            )
        )

    tb, ta = (
        _snap_get(snap, f"{prefix}/tags_before"),
        _snap_get(snap, f"{prefix}/tags_after"),
    )
    rb, ra = (
        _snap_get(snap, f"{prefix}/releases_before"),
        _snap_get(snap, f"{prefix}/releases_after"),
    )
    db, da = (
        _snap_get(snap, f"{prefix}/deployments_before"),
        _snap_get(snap, f"{prefix}/deployments_after"),
    )
    if tb is None or ta is None or rb is None or ra is None or db is None or da is None:
        assertions.append(
            _make_assertion(
                "P1.no-tags",
                "inconclusive",
                "snapshot-diff-empty",
                "missing before/after snapshot",
            )
        )
    else:
        unchanged = (
            _tags_dict(tb) == _tags_dict(ta)
            and sorted(r.get("id") for r in rb) == sorted(r.get("id") for r in ra)
            and sorted(d.get("id") for d in db) == sorted(d.get("id") for d in da)
        )
        assertions.append(
            _make_assertion(
                "P1.no-tags",
                "pass" if unchanged else "fail",
                "snapshot-diff-empty",
                "tag/release/deployment sets unchanged"
                if unchanged
                else "unexpected tag/release/deployment delta on no-op",
            )
        )

    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_p2(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P2"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs")
    if not runs:
        assertions.append(
            _make_assertion(
                "P2.on-main", "inconclusive", "ancestry-main", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    sha = spec.get("batch_sha") or run.get("head_sha", "")
    unit = (spec.get("units") or ["unknown"])[0]
    jobs = run.get("jobs", [])
    cmp_info = _snap_get(snap, f"{prefix}/compare", {})
    cmp_status = cmp_info.get("status") if isinstance(cmp_info, dict) else None
    on_main = run.get("head_branch") == "main" and cmp_status in ("identical", "behind")
    assertions.append(
        _make_assertion(
            "P2.on-main",
            "pass" if on_main else ("inconclusive" if cmp_status is None else "fail"),
            "ancestry-main",
            f"head_branch={run.get('head_branch')}, compare.status={cmp_status}",
        )
    )

    chain_order = ["plan", "build", "test", "promote", "verify"]
    chain_jobs: list[dict[str, Any] | None] = []
    for stage in chain_order:
        matched = [j for j in jobs if classify_job(str(j.get("name", "")))[0] == stage]
        chain_jobs.append(matched[0] if matched else None)
    if any(j is None for j in chain_jobs):
        missing = [chain_order[i] for i, j in enumerate(chain_jobs) if j is None]
        assertions.append(
            _make_assertion(
                "P2.chain", "fail", "stage-order", f"missing stage jobs: {missing}"
            )
        )
    else:
        ok = all(j.get("conclusion") == "success" for j in chain_jobs if j is not None)
        ordered = True
        for i in range(len(chain_jobs) - 1):
            a, b = chain_jobs[i], chain_jobs[i + 1]
            if a and b and a.get("completed_at") and b.get("started_at"):
                if parse_iso8601(b["started_at"]) < parse_iso8601(a["completed_at"]):
                    ordered = False
        assertions.append(
            _make_assertion(
                "P2.chain",
                "pass" if (ok and ordered) else "fail",
                "stage-order",
                "plan->build->test->promote->verify all success and ordered"
                if (ok and ordered)
                else f"ok={ok}, ordered={ordered}",
            )
        )

    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    tag_objs = _snap_get(snap, f"{prefix}/tag_objects", {})
    new_tags = sorted(set(ta) - set(tb))
    unit_new_tags = [t for t in new_tags if t.startswith(f"{unit}/v")]
    bystander_tags = [
        t
        for t in new_tags
        if not t.startswith(f"{unit}/v") and not t.startswith("repo/v")
    ]

    tag_ok = False
    tag_records: list[dict[str, Any]] = []
    if len(unit_new_tags) == 1:
        tname = unit_new_tags[0]
        ti = ta[tname]
        tobj = tag_objs.get(tname, {})
        att = parse_attestation(tobj.get("message"))
        ver = tname[len(f"{unit}/v") :]
        att_agrees = (
            att is not None
            and att["app"] == unit
            and att["version"] == ver
            and att["commit"] == sha
        )
        tag_ok = (
            bool(ti.get("annotated")) and ti.get("peeled_commit") == sha and att_agrees
        )
        if att is not None and not att_agrees:
            disagreements.append(
                {
                    "proof": pid,
                    "unit": unit,
                    "field": "attestation",
                    "claim": {
                        "app": att["app"],
                        "version": att["version"],
                        "commit": att["commit"],
                    },
                    "observed": {"app": unit, "version": ver, "commit": sha},
                    "detail": "tag attestation disagrees with tag name/peeled commit",
                }
            )
        tag_records.append(
            {
                "name": tname,
                "annotated": bool(ti.get("annotated")),
                "tag_object": ti.get("tag_object"),
                "peeled_commit": ti.get("peeled_commit"),
                "attestation": {
                    "parsed": att is not None,
                    "agrees": att_agrees,
                    "app": att["app"] if att else None,
                    "version": att["version"] if att else None,
                    "commit": att["commit"] if att else None,
                },
            }
        )
    assertions.append(
        _make_assertion(
            "P2.tag",
            "pass" if tag_ok else "fail",
            "peel-rule",
            f"new unit tags={unit_new_tags}, ok={tag_ok}",
        )
    )

    releases = _snap_get(snap, f"{prefix}/releases_after", [])
    matched_rels = [
        r for r in releases if unit_new_tags and r.get("tag_name") == unit_new_tags[0]
    ]
    arts = run.get("artifacts", [])
    art_digest = arts[0].get("digest") if arts else None
    rel = matched_rels[0] if len(matched_rels) == 1 else None
    rel_digest = _release_asset_digest(rel)
    rel_ok = (
        rel is not None
        and not rel.get("draft")
        and rel_digest is not None
        and art_digest is not None
        and rel_digest == art_digest
    )
    if art_digest and rel_digest and art_digest != rel_digest:
        disagreements.append(
            {
                "proof": pid,
                "unit": unit,
                "field": "artifact_digest",
                "claim": art_digest,
                "observed": rel_digest,
                "detail": "release asset digest differs from run artifact digest",
            }
        )
    assertions.append(
        _make_assertion(
            "P2.release",
            "pass" if rel_ok else "fail",
            "digest-equality",
            f"rel_count={len(matched_rels)}, rel_digest={rel_digest}, art_digest={art_digest}",
        )
    )

    lv_map = _snap_get(snap, f"{prefix}/live_verify", {})
    lv = lv_map.get(unit)
    if lv is None:
        assertions.append(
            _make_assertion(
                "P2.live", "inconclusive", "live-verify", "missing live_verify record"
            )
        )
    else:
        lv_ok = (
            lv.get("expected") is not None
            and lv.get("observed") == lv.get("expected")
            and lv.get("http_status", 200) == 200
        )
        assertions.append(
            _make_assertion(
                "P2.live",
                "pass" if lv_ok else "fail",
                "live-verify",
                f"expected={lv.get('expected')}, observed={lv.get('observed')}",
            )
        )

    bystander_jobs = [
        j.get("name")
        for j in jobs
        if classify_job(str(j.get("name", "")))[0] in ("build", "promote")
        and classify_job(str(j.get("name", "")))[1] not in (unit, None)
        and j.get("runner_id") is not None
    ]
    assertions.append(
        _make_assertion(
            "P2.no-bystanders",
            "pass" if (not bystander_tags and not bystander_jobs) else "fail",
            "no-bystanders",
            f"bystander_tags={bystander_tags}, bystander_jobs={bystander_jobs}",
        )
    )

    timings = compute_timing_buckets(
        jobs,
        run_created_at=run.get("created_at"),
        run_updated_at=run.get("updated_at"),
        t0_push_at=spec.get("t0_push_at"),
        t0_source=spec.get("t0_source"),
        sla_seconds=cfg["sla_seconds"],
        tolerance_seconds=cfg["tolerance_seconds"],
    )
    urec = _empty_unit_record(
        pid,
        unit,
        sha,
        outcome="released" if (tag_ok and rel_ok) else "failed",
        ref=rel.get("html_url") if rel else None,
    )
    urec["artifact_digest"] = rel_digest or art_digest
    urec["checks"] = _checks_from_jobs(jobs)
    urec["tags"] = tag_records
    if lv:
        urec["live_verify"] = {
            "method": str(lv.get("method", "http-version")),
            "url": lv.get("url"),
            "expected": lv.get("expected"),
            "observed": lv.get("observed"),
            "http_status": lv.get("http_status"),
            "at": lv.get("at"),
            "probe": lv.get("probe", "workflow")
            if lv.get("probe") in ("workflow", "generator", "none")
            else "workflow",
            "agrees": bool(lv.get("observed") == lv.get("expected")),
        }
    urec["timings"] = {k: timings[k] for k in urec["timings"]}
    return _finish_proof(
        pid,
        spec,
        assertions,
        disagreements,
        [urec],
        {"run": str(run.get("html_url") or "")},
        urec["timings"],
        [],
    )


def _eval_p3(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P3"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    plan = _snap_get(snap, f"{prefix}/plan")
    runs = _snap_get(snap, f"{prefix}/runs", [])
    if not isinstance(plan, dict) or not runs:
        assertions.append(
            _make_assertion(
                "P3.selected-set",
                "inconclusive",
                "protocol-model",
                "missing plan or runs",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    dep_map = plan.get("dependency_map", {})
    changed_paths = plan.get("changed_paths", [])
    expected = compute_expected_closure(dep_map, changed_paths)
    actual_sel = sorted(set(plan.get("selected", [])))
    exp_sel = expected["selected"]
    assertions.append(
        _make_assertion(
            "P3.selected-set",
            "pass" if actual_sel == exp_sel else "fail",
            "reference-closure",
            f"actual={actual_sel}, expected={exp_sel}",
        )
    )
    if actual_sel != exp_sel:
        disagreements.append(
            {
                "proof": pid,
                "unit": None,
                "field": "selected_units",
                "claim": actual_sel,
                "observed": exp_sel,
                "detail": "planner selected set differs from independent reference transitive closure",
            }
        )

    reasons = plan.get("affected_reasons", {})
    reasons_ok = all(
        bool(reasons.get(u))
        and any(tok in str(reasons.get(u)) for tok in expected["reasons"].get(u, []))
        for u in exp_sel
    )
    assertions.append(
        _make_assertion(
            "P3.reason",
            "pass" if reasons_ok else "fail",
            "reference-closure",
            "every selected unit cites matching path/glob/dep"
            if reasons_ok
            else f"reasons={reasons}",
        )
    )

    jobs = runs[0].get("jobs", [])
    built = sorted(
        {
            classify_job(str(j.get("name", "")))[1]
            for j in jobs
            if classify_job(str(j.get("name", "")))[0] == "build"
            and j.get("runner_id") is not None
        }
    )
    assertions.append(
        _make_assertion(
            "P3.jobs-match-plan",
            "pass" if built == actual_sel else "fail",
            "plan-jobs-equality",
            f"built={built}, selected={actual_sel}",
        )
    )

    all_units = set(dep_map.get("units", {}).keys())
    non_deps = all_units - set(exp_sel)
    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    touched_non_deps = sorted(
        u
        for u in non_deps
        if u in built or any(t.startswith(f"{u}/v") for t in set(ta) - set(tb))
    )
    assertions.append(
        _make_assertion(
            "P3.non-dependents-untouched",
            "pass" if not touched_non_deps else "fail",
            "no-bystanders",
            "no non-dependents built or tagged"
            if not touched_non_deps
            else f"touched={touched_non_deps}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_p4(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P4"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    plan = _snap_get(snap, f"{prefix}/plan", {})
    if not runs:
        assertions.append(
            _make_assertion(
                "P4.failed-unit", "inconclusive", "protocol-model", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    jobs = run.get("jobs", [])
    f_unit = spec.get("failing_unit", "app-a")
    d_unit = spec.get("dependent_unit", "app-c")
    i_unit = spec.get("independent_unit", "solo")
    sha = spec.get("batch_sha") or run.get("head_sha", "")
    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    new_tags = set(ta) - set(tb)
    rels = _snap_get(snap, f"{prefix}/releases_after", [])
    check_runs = _snap_get(snap, f"{prefix}/check_runs", [])

    f_test_fail = any(
        classify_job(str(j.get("name", ""))) == ("test", f_unit)
        and j.get("conclusion") == "failure"
        for j in jobs
    )
    f_no_rel = not any(t.startswith(f"{f_unit}/v") for t in new_tags) and not any(
        str(r.get("tag_name", "")).startswith(f"{f_unit}/v")
        and r.get("target_commitish") == sha
        for r in rels
    )
    assertions.append(
        _make_assertion(
            "P4.failed-unit",
            "pass" if (f_test_fail and f_no_rel) else "fail",
            "failure-isolation",
            f"f={f_unit}, test_fail={f_test_fail}, no_release={f_no_rel}",
        )
    )

    d_promote = [
        j for j in jobs if classify_job(str(j.get("name", ""))) == ("promote", d_unit)
    ]
    d_skipped = bool(d_promote) and all(
        j.get("runner_id") is None and j.get("conclusion") == "skipped"
        for j in d_promote
    )
    blocked_map = plan.get("blocked", {}) if isinstance(plan, dict) else {}
    d_blocked_by = f_unit in blocked_map.get(d_unit, [])
    summary_names_both = any(
        f_unit in str((cr.get("output") or {}).get("summary", ""))
        and d_unit in str((cr.get("output") or {}).get("summary", ""))
        for cr in check_runs
    )
    assertions.append(
        _make_assertion(
            "P4.dependents-blocked",
            "pass" if (d_skipped and d_blocked_by and summary_names_both) else "fail",
            "failure-isolation",
            f"d_skipped={d_skipped}, blocked_by={d_blocked_by}, summary_names_both={summary_names_both}",
        )
    )

    i_tagged = any(
        t.startswith(f"{i_unit}/v") and ta[t].get("peeled_commit") == sha
        for t in new_tags
    )
    i_verify_ok = any(
        classify_job(str(j.get("name", ""))) == ("verify", i_unit)
        and j.get("conclusion") == "success"
        for j in jobs
    )
    assertions.append(
        _make_assertion(
            "P4.independent-released",
            "pass" if (i_tagged and i_verify_ok) else "fail",
            "failure-isolation",
            f"i={i_unit}, tagged={i_tagged}, verify_ok={i_verify_ok}",
        )
    )
    assertions.append(
        _make_assertion(
            "P4.run-conclusion",
            "pass" if run.get("conclusion") == "failure" else "fail",
            "non-green-on-partial-failure",
            f"run.conclusion={run.get('conclusion')}",
        )
    )

    outcomes = {
        f_unit: "failed" if (f_test_fail and f_no_rel) else "released",
        d_unit: "blocked" if d_skipped else "released",
        i_unit: "released" if (i_tagged and i_verify_ok) else "failed",
    }
    expected_outcomes = {f_unit: "failed", d_unit: "blocked", i_unit: "released"}
    assertions.append(
        _make_assertion(
            "P4.outcome",
            "pass" if outcomes == expected_outcomes else "fail",
            "protocol-model",
            f"outcomes={outcomes}",
        )
    )
    units = [
        _empty_unit_record(pid, u, sha, outcome=o) for u, o in sorted(outcomes.items())
    ]
    return _finish_proof(pid, spec, assertions, disagreements, units, {}, None, [])


def _eval_p5(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P5"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    plan = _snap_get(snap, f"{prefix}/plan")
    runs = _snap_get(snap, f"{prefix}/runs", [])
    if not isinstance(plan, dict) or not runs:
        assertions.append(
            _make_assertion(
                "P5.carry-forward",
                "inconclusive",
                "protocol-model",
                "missing plan or runs",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    f_unit = spec.get("failing_unit", "app-a")
    i_unit = spec.get("independent_unit", "solo")
    b2_sha = spec.get("batch_sha") or runs[0].get("head_sha", "")
    prev_batch_sha = spec.get("prev_batch_sha")
    f_last_rel_sha = spec.get("last_released_sha")
    f_plan = (plan.get("units") or {}).get(f_unit, {})
    carry_ok = (
        f_plan.get("status") == "select"
        and f_plan.get("affected_reason") == "carry-forward"
        and f_plan.get("base_inputs_ref") == f_last_rel_sha
        and f_plan.get("base_inputs_ref") != prev_batch_sha
    )
    assertions.append(
        _make_assertion(
            "P5.carry-forward",
            "pass" if carry_ok else "fail",
            "carry-forward-baseline",
            f"f_plan={f_plan}, expected_base={f_last_rel_sha}, prev_batch={prev_batch_sha}",
        )
    )

    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    new_tags = set(ta) - set(tb)
    f_rel_now = any(
        t.startswith(f"{f_unit}/v") and ta[t].get("peeled_commit") == b2_sha
        for t in new_tags
    )
    assertions.append(
        _make_assertion(
            "P5.released-now",
            "pass" if f_rel_now else "fail",
            "peel-rule",
            f"f_unit={f_unit} tagged at b2_sha={b2_sha}: {f_rel_now}",
        )
    )

    jobs = runs[0].get("jobs", [])
    i_built = any(
        classify_job(str(j.get("name", ""))) == ("build", i_unit)
        and j.get("runner_id") is not None
        for j in jobs
    )
    i_tagged = any(t.startswith(f"{i_unit}/v") for t in new_tags)
    assertions.append(
        _make_assertion(
            "P5.no-rebuild-of-I",
            "pass"
            if (not i_built and not i_tagged and i_unit not in plan.get("selected", []))
            else "fail",
            "carry-forward-baseline",
            f"i_unit={i_unit}, built={i_built}, tagged={i_tagged}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_p6(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P6"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    run_a = _snap_get(snap, f"{prefix}/run_a")
    run_b = _snap_get(snap, f"{prefix}/run_b")
    if not isinstance(run_a, dict) or not isinstance(run_b, dict):
        assertions.append(
            _make_assertion(
                "P6.ancestry",
                "inconclusive",
                "concurrent-deploys-serialize",
                "missing run_a/run_b",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    unit = (spec.get("units") or ["wrk"])[0]
    cmp_ab = _snap_get(snap, f"{prefix}/compare", {})
    assertions.append(
        _make_assertion(
            "P6.ancestry",
            "pass" if cmp_ab.get("status") == "ahead" else "fail",
            "ancestry-order",
            f"compare a...b status={cmp_ab.get('status')}",
        )
    )

    jobs_a = run_a.get("jobs", [])
    jobs_b = run_b.get("jobs", [])
    a_bt = [
        j
        for j in jobs_a
        if classify_job(str(j.get("name", "")))[0] in ("build", "test")
    ]
    b_bt = [
        j
        for j in jobs_b
        if classify_job(str(j.get("name", "")))[0] in ("build", "test")
    ]
    ov = any(
        intervals_overlap(
            ja.get("started_at"),
            ja.get("completed_at"),
            jb.get("started_at"),
            jb.get("completed_at"),
        )
        for ja in a_bt
        for jb in b_bt
    )
    no_cancel = (
        run_a.get("conclusion") != "cancelled"
        and run_b.get("conclusion") != "cancelled"
    )
    assertions.append(
        _make_assertion(
            "P6.overlap",
            "pass" if (ov and no_cancel) else "fail",
            "concurrent-deploys-serialize",
            f"build_test_overlap={ov}, no_cancel={no_cancel}",
        )
    )

    pa = [j for j in jobs_a if classify_job(str(j.get("name", "")))[0] == "promote"]
    pb = [j for j in jobs_b if classify_job(str(j.get("name", "")))[0] == "promote"]
    b_first = False
    if pa and pb and pa[0].get("started_at") and pb[0].get("started_at"):
        b_first = parse_iso8601(pb[0]["started_at"]) < parse_iso8601(
            pa[0]["started_at"]
        )
    assertions.append(
        _make_assertion(
            "P6.b-first",
            "pass" if b_first else "fail",
            "concurrent-deploys-serialize",
            f"b_promote_before_a={b_first}",
        )
    )

    ta = _tags_dict(_snap_get(snap, f"{prefix}/tags_after"))
    sha_a = run_a.get("head_sha")
    sha_b = run_b.get("head_sha")
    a_refused = bool(pa) and pa[0].get("conclusion") in ("skipped", "failure")
    a_no_tag = not any(
        t.startswith(f"{unit}/v") and v.get("peeled_commit") == sha_a
        for t, v in ta.items()
    )
    assertions.append(
        _make_assertion(
            "P6.a-refused",
            "pass" if (a_refused and a_no_tag) else "fail",
            "stale-promote-refused",
            f"a_conclusion={pa[0].get('conclusion') if pa else None}, a_no_tag={a_no_tag}",
        )
    )

    lv = (_snap_get(snap, f"{prefix}/live_verify") or {}).get(unit, {})
    final_ok = (
        lv.get("observed") == spec.get("expected_b_version", sha_b)
        and lv.get("observed") is not None
    )
    assertions.append(
        _make_assertion(
            "P6.final-state",
            "pass" if final_ok else "fail",
            "live-verify",
            f"final observed={lv.get('observed')}, expected={spec.get('expected_b_version', sha_b)}",
        )
    )

    # Monotonic version order: no tag at sha_a with higher version than tag at sha_b.
    a_vers = [
        t[len(f"{unit}/v") :]
        for t, v in ta.items()
        if t.startswith(f"{unit}/v") and v.get("peeled_commit") == sha_a
    ]
    b_vers = [
        t[len(f"{unit}/v") :]
        for t, v in ta.items()
        if t.startswith(f"{unit}/v") and v.get("peeled_commit") == sha_b
    ]
    mono = bool(b_vers) and not any(semver_gt(av, bv) for av in a_vers for bv in b_vers)
    assertions.append(
        _make_assertion(
            "P6.monotonic",
            "pass" if mono else "fail",
            "version-monotonic",
            f"a_vers={a_vers}, b_vers={b_vers}",
        )
    )

    # Serialized: promote intervals for same (unit, env) are disjoint.
    same_unit_overlap = False
    if (
        pa
        and pb
        and pa[0].get("runner_id") is not None
        and pb[0].get("runner_id") is not None
    ):
        same_unit_overlap = intervals_overlap(
            pa[0].get("started_at"),
            pa[0].get("completed_at"),
            pb[0].get("started_at"),
            pb[0].get("completed_at"),
        )
    assertions.append(
        _make_assertion(
            "P6.serialized",
            "pass" if not same_unit_overlap else "fail",
            "concurrent-deploys-serialize",
            f"same_unit_promote_overlap={same_unit_overlap}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_p7(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P7"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    if not runs:
        assertions.append(
            _make_assertion(
                "P7.attempts", "inconclusive", "redeploy-idempotent", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    claim = _snap_get(snap, f"{prefix}/evidence_claim", {})
    noop_reported = bool(claim.get("noop"))
    attempts_ok = (
        int(run.get("run_attempt") or 0) >= 2
        and bool(run.get("previous_attempt_url"))
        and noop_reported
    )
    assertions.append(
        _make_assertion(
            "P7.attempts",
            "pass" if attempts_ok else "fail",
            "redeploy-idempotent",
            f"run_attempt={run.get('run_attempt')}, noop={noop_reported}",
        )
    )

    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    tag_name = spec.get("expected_tag") or (sorted(ta)[0] if ta else "")
    one_tag = (
        tag_name in ta
        and not ta[tag_name].get("duplicate")
        and ta[tag_name].get("count", 1) == 1
        and (
            tag_name not in tb
            or tb[tag_name].get("tag_object") == ta[tag_name].get("tag_object")
        )
    )
    assertions.append(
        _make_assertion(
            "P7.one-tag",
            "pass" if one_tag else "fail",
            "redeploy-idempotent",
            f"tag={tag_name}, one_tag={one_tag}",
        )
    )

    rb = _snap_get(snap, f"{prefix}/releases_before", [])
    ra = _snap_get(snap, f"{prefix}/releases_after", [])
    ra_match = [r for r in ra if r.get("tag_name") == tag_name]
    rb_match = [r for r in rb if r.get("tag_name") == tag_name]
    one_rel = len(ra_match) == 1 and (
        not rb_match
        or (
            rb_match[0].get("id") == ra_match[0].get("id")
            and _release_asset_digest(rb_match[0]) == _release_asset_digest(ra_match[0])
        )
    )
    assertions.append(
        _make_assertion(
            "P7.one-release",
            "pass" if one_rel else "fail",
            "redeploy-idempotent",
            f"releases_after_count={len(ra_match)}, one_rel={one_rel}",
        )
    )

    ledger = _snap_get(snap, f"{prefix}/ledger", [])
    keys = [(e.get("unit"), e.get("version")) for e in ledger]
    one_ledger = bool(keys) and len(keys) == len(set(keys))
    assertions.append(
        _make_assertion(
            "P7.one-ledger",
            "pass" if one_ledger else "fail",
            "ledger-mirrors-tags",
            f"ledger_entries={len(keys)}, unique={len(set(keys))}",
        )
    )

    fault_heals = spec.get("fault_variant", False)
    if fault_heals:
        peeled = ta.get(tag_name, {}).get("peeled_commit")
        healed = (
            len(ra_match) == 1
            and ra_match[0].get("target_commitish") == spec.get("batch_sha")
            and peeled == spec.get("batch_sha")
        )
        assertions.append(
            _make_assertion(
                "P7.fault-heals",
                "pass" if healed else "fail",
                "redeploy-idempotent",
                f"fault_heals={healed}",
            )
        )
    else:
        assertions.append(
            _make_assertion(
                "P7.fault-heals",
                "pass" if one_rel else "fail",
                "redeploy-idempotent",
                "release matches tag without duplicate (no fault injected)",
            )
        )

    dup_dispatch_tags = _snap_get(snap, f"{prefix}/tags_after_redispatch")
    if dup_dispatch_tags is None:
        assertions.append(
            _make_assertion(
                "P7.new-dispatch-idem",
                "inconclusive",
                "redeploy-idempotent",
                "missing tags_after_redispatch",
            )
        )
    else:
        idem = _tags_dict(dup_dispatch_tags) == ta
        assertions.append(
            _make_assertion(
                "P7.new-dispatch-idem",
                "pass" if idem else "fail",
                "redeploy-idempotent",
                "redispatch yielded no new version/tag"
                if idem
                else "redispatch mutated tag set",
            )
        )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_p8(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "P8"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    claim = _snap_get(snap, f"{prefix}/evidence_claim", {})
    if not runs:
        assertions.append(
            _make_assertion(
                "P8.bootstrap-published-before",
                "inconclusive",
                "bootstrap-chain",
                "missing runs",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    jobs = run.get("jobs", [])
    bs = claim.get("fleet_bootstrap", {})
    bs_digest = bs.get("digest")
    bs_ver = bs.get("version")
    rels_before = _snap_get(snap, f"{prefix}/releases_before", [])
    rels_after = _snap_get(snap, f"{prefix}/releases_after", [])
    run_created = parse_iso8601(run["created_at"]) if run.get("created_at") else None

    bs_prior_ok = False
    for r in rels_before:
        rd = _release_asset_digest(r)
        pub = parse_iso8601(r["published_at"]) if r.get("published_at") else None
        if (
            rd == bs_digest
            and pub is not None
            and run_created is not None
            and pub < run_created
        ):
            bs_prior_ok = True
            break
    assertions.append(
        _make_assertion(
            "P8.bootstrap-published-before",
            "pass" if bs_prior_ok else "fail",
            "bootstrap-chain",
            f"bootstrap={bs_ver} ({bs_digest}) published before run created_at={run.get('created_at')}",
        )
    )

    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    new_fleet_tags = sorted(t for t in set(ta) - set(tb) if t.startswith("fleet/v"))
    sha = spec.get("batch_sha") or run.get("head_sha", "")
    bs_num_ver = bs_ver.split("/v")[-1] if isinstance(bs_ver, str) else ""
    new_tag_ok = False
    new_tag_name = new_fleet_tags[0] if len(new_fleet_tags) == 1 else ""
    if new_tag_name:
        nv = new_tag_name[len("fleet/v") :]
        new_tag_ok = (
            bool(ta[new_tag_name].get("annotated"))
            and ta[new_tag_name].get("peeled_commit") == sha
            and semver_gt(nv, bs_num_ver)
        )
    assertions.append(
        _make_assertion(
            "P8.new-tag",
            "pass" if new_tag_ok else "fail",
            "peel-rule",
            f"new_fleet_tags={new_fleet_tags}, gt_bootstrap={new_tag_ok}",
        )
    )

    new_rel = next((r for r in rels_after if r.get("tag_name") == new_tag_name), None)
    rel_digest = _release_asset_digest(new_rel)
    sidecar = _sidecar_digest(new_rel)
    arts = run.get("artifacts", [])
    art_digest = arts[0].get("digest") if arts else None
    recomp = (_snap_get(snap, f"{prefix}/recomputed_digests") or {}).get("fleet")
    asset_ok = (
        rel_digest is not None
        and rel_digest == sidecar
        and rel_digest == art_digest
        and (recomp is None or recomp == rel_digest)
    )
    assertions.append(
        _make_assertion(
            "P8.asset",
            "pass" if asset_ok else "fail",
            "digest-equality",
            f"rel={rel_digest}, sidecar={sidecar}, artifact={art_digest}, recomputed={recomp}",
        )
    )

    diff_ok = (
        rel_digest is not None
        and bs_digest is not None
        and (rel_digest != bs_digest or bool(claim.get("source_identical")))
    )
    assertions.append(
        _make_assertion(
            "P8.digest-differs-or-explained",
            "pass" if diff_ok else "fail",
            "bootstrap-chain",
            f"new_digest==bootstrap_digest: {rel_digest == bs_digest}, source_identical={claim.get('source_identical')}",
        )
    )

    ev_fleet = claim.get("recorded_fleet", {})
    rec_ok = (
        bool(bs_ver and bs_digest)
        and ev_fleet.get("version") == bs_ver
        and ev_fleet.get("digest") == bs_digest
    )
    assertions.append(
        _make_assertion(
            "P8.recorded",
            "pass" if rec_ok else "fail",
            "evidence-complete",
            f"recorded_fleet={ev_fleet}, bootstrap={bs}",
        )
    )

    bs_job = next(
        (j for j in jobs if "bootstrap" in str(j.get("name", "")).lower()), None
    )
    build_job = next(
        (j for j in jobs if classify_job(str(j.get("name", "")))[0] == "build"), None
    )
    order_ok = (
        bs_job is not None
        and build_job is not None
        and bs_job.get("completed_at") is not None
        and build_job.get("started_at") is not None
        and parse_iso8601(bs_job["completed_at"])
        <= parse_iso8601(build_job["started_at"])
    )
    assertions.append(
        _make_assertion(
            "P8.job-order",
            "pass" if order_ok else "fail",
            "stage-order",
            f"bootstrap_completed_before_build={order_ok}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x1(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X1"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    rels = _snap_get(snap, f"{prefix}/releases_after", [])
    if not runs or not rels:
        assertions.append(
            _make_assertion(
                "X1.published",
                "inconclusive",
                "binary-only-release",
                "missing runs/releases",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    rel = rels[0]
    want_pre = bool(spec.get("prerelease", True))
    pub_ok = not rel.get("draft") and bool(rel.get("prerelease")) == want_pre
    assertions.append(
        _make_assertion(
            "X1.published",
            "pass" if pub_ok else "fail",
            "binary-only-release",
            f"draft={rel.get('draft')}, prerelease={rel.get('prerelease')} (expected {want_pre})",
        )
    )
    rel_d = _release_asset_digest(rel)
    sc_d = _sidecar_digest(rel)
    art_d = (run.get("artifacts") or [{}])[0].get("digest")
    assertions.append(
        _make_assertion(
            "X1.digest",
            "pass"
            if (rel_d is not None and rel_d == sc_d and rel_d == art_d)
            else "fail",
            "digest-equality",
            f"rel={rel_d}, sidecar={sc_d}, art={art_d}",
        )
    )
    jobs = run.get("jobs", [])
    checks_ok = bool(jobs) and all(
        j.get("conclusion") == "success" for j in jobs if j.get("runner_id") is not None
    )
    assertions.append(
        _make_assertion(
            "X1.verified",
            "pass" if checks_ok else "fail",
            "all-checks-success",
            f"runner_jobs_all_success={checks_ok}",
        )
    )
    promote_steps = [
        str(s.get("name", ""))
        for j in jobs
        if classify_job(str(j.get("name", "")))[0] == "promote"
        for s in j.get("steps", [])
    ]
    bad_steps = [s for s in promote_steps if INSTALL_STEP_RE.search(s)]
    dest_type = spec.get("destination_type", "github-release")
    assertions.append(
        _make_assertion(
            "X1.dest-type",
            "pass" if (dest_type == "github-release" and not bad_steps) else "fail",
            "publish-not-install",
            f"dest_type={dest_type}, install_steps={bad_steps}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x2(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X2"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    claim = _snap_get(snap, f"{prefix}/evidence_claim", {})
    iac = claim.get("iac_summary")
    runs = _snap_get(snap, f"{prefix}/runs", [])
    if not isinstance(iac, dict) or not runs:
        assertions.append(
            _make_assertion(
                "X2.plan-reuse",
                "inconclusive",
                "iac-contract",
                "missing iac_summary or runs",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    plan_art_d = next(
        (
            a.get("digest")
            for a in run.get("artifacts", [])
            if "plan" in str(a.get("name", "")).lower()
        ),
        None,
    )
    reuse_ok = plan_art_d is not None and iac.get("applied_plan_digest") == plan_art_d
    assertions.append(
        _make_assertion(
            "X2.plan-reuse",
            "pass" if reuse_ok else "fail",
            "digest-equality",
            f"applied_plan_digest={iac.get('applied_plan_digest')}, artifact={plan_art_d}",
        )
    )
    assertions.append(
        _make_assertion(
            "X2.no-destroy",
            "pass" if iac.get("destroy") == 0 else "fail",
            "iac-no-destroy",
            f"destroy={iac.get('destroy')}",
        )
    )
    sha = spec.get("batch_sha") or run.get("head_sha", "")
    serial_inc = (
        iac.get("serial_before") is not None
        and iac.get("serial_after") == iac.get("serial_before") + 1
        and iac.get("deployed_sha") == sha
    )
    assertions.append(
        _make_assertion(
            "X2.state",
            "pass" if serial_inc else "fail",
            "iac-state-serial",
            f"serial={iac.get('serial_before')}->{iac.get('serial_after')}, deployed_sha={iac.get('deployed_sha')}",
        )
    )
    assertions.append(
        _make_assertion(
            "X2.no-drift",
            "pass" if iac.get("post_apply_plan_exit_code") == 0 else "fail",
            "iac-zero-drift",
            f"post_apply_plan_exit_code={iac.get('post_apply_plan_exit_code')}",
        )
    )
    cmp_status = (_snap_get(snap, f"{prefix}/compare") or {}).get("status")
    assertions.append(
        _make_assertion(
            "X2.on-main",
            "pass"
            if (
                run.get("head_branch") == "main"
                and cmp_status in ("identical", "behind")
            )
            else "fail",
            "ancestry-main",
            f"head_branch={run.get('head_branch')}, compare={cmp_status}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x3(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X3"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    branch_main = _snap_get(snap, "repo/branch/main", {})
    if not runs:
        assertions.append(
            _make_assertion(
                "X3.refused", "inconclusive", "main-only-guard", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    jobs = run.get("jobs", [])
    gate_failed = any(
        classify_job(str(j.get("name", "")))[0] == "gate"
        and j.get("conclusion") == "failure"
        for j in jobs
    )
    assertions.append(
        _make_assertion(
            "X3.refused",
            "pass"
            if (
                run.get("conclusion") == "failure"
                and gate_failed
                and run.get("head_branch") != "main"
            )
            else "fail",
            "main-only-guard",
            f"branch={run.get('head_branch')}, run={run.get('conclusion')}, gate_failed={gate_failed}",
        )
    )
    post_guard = [
        j.get("name")
        for j in jobs
        if classify_job(str(j.get("name", "")))[0] in ("build", "promote")
        and j.get("runner_id") is not None
    ]
    assertions.append(
        _make_assertion(
            "X3.no-runner-after-guard",
            "pass" if not post_guard else "fail",
            "predicate-definition",
            f"post_guard_runner_jobs={post_guard}",
        )
    )
    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    rb, ra = (
        _snap_get(snap, f"{prefix}/releases_before", []),
        _snap_get(snap, f"{prefix}/releases_after", []),
    )
    unchanged = tb == ta and sorted(r.get("id") for r in rb) == sorted(
        r.get("id") for r in ra
    )
    assertions.append(
        _make_assertion(
            "X3.no-side-effects",
            "pass" if unchanged else "fail",
            "snapshot-diff-empty",
            "no tags or releases minted"
            if unchanged
            else "unexpected tag/release delta",
        )
    )
    if "protected" in branch_main:
        assertions.append(
            _make_assertion(
                "X3.branch-protection",
                "pass" if branch_main.get("protected") is True else "fail",
                "branch-protection-enabled",
                f"main.protected={branch_main.get('protected')}",
            )
        )
    else:
        assertions.append(
            _make_assertion(
                "X3.branch-protection",
                "inconclusive",
                "branch-protection-enabled",
                "missing repo/branch/main snapshot",
            )
        )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x4(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X4"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    if not runs:
        assertions.append(
            _make_assertion("X4.only-plan", "inconclusive", "plan-only", "missing runs")
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])
    run = runs[0]
    jobs = run.get("jobs", [])
    bad_jobs = [
        j.get("name")
        for j in jobs
        if j.get("runner_id") is not None
        and classify_job(str(j.get("name", "")))[0] not in ("gate", "plan")
    ]
    assertions.append(
        _make_assertion(
            "X4.only-plan",
            "pass" if not bad_jobs else "fail",
            "predicate-definition",
            f"non_plan_runner_jobs={bad_jobs}",
        )
    )
    has_plan_art = any(
        "plan" in str(a.get("name", "")).lower() for a in run.get("artifacts", [])
    )
    assertions.append(
        _make_assertion(
            "X4.plan-artifact",
            "pass" if has_plan_art else "fail",
            "artifact-present",
            f"plan_artifact_present={has_plan_art}",
        )
    )
    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    rb, ra = (
        _snap_get(snap, f"{prefix}/releases_before", []),
        _snap_get(snap, f"{prefix}/releases_after", []),
    )
    no_mint = (
        tb == ta
        and sorted(r.get("id") for r in rb) == sorted(r.get("id") for r in ra)
        and run.get("conclusion") == "success"
    )
    assertions.append(
        _make_assertion(
            "X4.no-mint",
            "pass" if no_mint else "fail",
            "snapshot-diff-empty",
            f"no_mint={no_mint}, conclusion={run.get('conclusion')}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x5(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X5"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    plan = _snap_get(snap, f"{prefix}/plan")
    runs = _snap_get(snap, f"{prefix}/runs", [])
    if not isinstance(plan, dict) or not runs:
        assertions.append(
            _make_assertion(
                "X5.explicit",
                "inconclusive",
                "unmapped-explicit",
                "missing plan or runs",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    unmapped = plan.get("unmapped", [])
    policy = plan.get("unmapped_policy")
    msg = str(plan.get("message", ""))
    explicit = (
        bool(unmapped)
        and policy in ("conservative", "block")
        and all(p in msg for p in unmapped)
    )
    assertions.append(
        _make_assertion(
            "X5.explicit",
            "pass" if explicit else "fail",
            "unmapped-explicit",
            f"unmapped={unmapped}, policy={policy}",
        )
    )
    jobs = run.get("jobs", [])
    built = sorted(
        {
            classify_job(str(j.get("name", "")))[1]
            for j in jobs
            if classify_job(str(j.get("name", "")))[0] == "build"
            and j.get("runner_id") is not None
        }
    )
    silent = (
        run.get("conclusion") == "success"
        and len(plan.get("selected", [])) == 0
        and len(built) == 0
    )
    assertions.append(
        _make_assertion(
            "X5.not-silent",
            "pass" if not silent else "fail",
            "unmapped-explicit",
            "not a silent skip"
            if not silent
            else "SILENT SKIP: success with 0 units and 0 builds",
        )
    )
    if policy == "block":
        consistent = len(built) == 0 and run.get("conclusion") == "failure"
    elif policy == "conservative":
        consistent = built == sorted(plan.get("selected", [])) and len(built) > 0
    else:
        consistent = False
    assertions.append(
        _make_assertion(
            "X5.jobs-consistent",
            "pass" if consistent else "fail",
            "plan-jobs-equality",
            f"policy={policy}, built={built}, selected={plan.get('selected')}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x6(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X6"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    if not runs:
        assertions.append(
            _make_assertion(
                "X6.refused", "inconclusive", "missing-stale-refused", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    jobs = run.get("jobs", [])
    check_runs = _snap_get(snap, f"{prefix}/check_runs", [])
    prom_fail = any(
        classify_job(str(j.get("name", "")))[0] == "promote"
        and j.get("conclusion") == "failure"
        for j in jobs
    )
    summary_says = any(
        re.search(
            r"\bevidence\b.*\b(missing|stale)\b|\b(missing|stale)\b.*\bevidence\b",
            str((cr.get("output") or {}).get("summary", "")),
            re.IGNORECASE,
        )
        for cr in check_runs
    )
    assertions.append(
        _make_assertion(
            "X6.refused",
            "pass" if (prom_fail and summary_says) else "fail",
            "missing-stale-refused",
            f"promote_failed={prom_fail}, summary_mentions_missing_or_stale={summary_says}",
        )
    )
    tb, ta = (
        _tags_dict(_snap_get(snap, f"{prefix}/tags_before")),
        _tags_dict(_snap_get(snap, f"{prefix}/tags_after")),
    )
    rb, ra = (
        _snap_get(snap, f"{prefix}/releases_before", []),
        _snap_get(snap, f"{prefix}/releases_after", []),
    )
    nothing = tb == ta and sorted(r.get("id") for r in rb) == sorted(
        r.get("id") for r in ra
    )
    assertions.append(
        _make_assertion(
            "X6.nothing-minted",
            "pass" if nothing else "fail",
            "snapshot-diff-empty",
            "no tag or release created" if nothing else "unexpected tag/release delta",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x7(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X7"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    deps = _snap_get(snap, f"{prefix}/deployments_after", [])
    ledger = _snap_get(snap, f"{prefix}/ledger", [])
    if not runs:
        assertions.append(
            _make_assertion(
                "X7.not-successful",
                "inconclusive",
                "verify-failure-red",
                "missing runs",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    dep_fail = any(
        any(st.get("state") == "failure" for st in d.get("statuses", [])) for d in deps
    )
    led_fail = any(e.get("status") == "verify_failed" for e in ledger)
    not_ok = run.get("conclusion") == "failure" and dep_fail and led_fail
    assertions.append(
        _make_assertion(
            "X7.not-successful",
            "pass" if not_ok else "fail",
            "verify-failure-red",
            f"run={run.get('conclusion')}, dep_failure={dep_fail}, ledger_verify_failed={led_fail}",
        )
    )
    ff = _snap_get(snap, f"{prefix}/fix_forward")
    if ff is None:
        assertions.append(
            _make_assertion(
                "X7.fix-forward",
                "inconclusive",
                "fix-forward-linked",
                "missing fix_forward record",
            )
        )
    else:
        fv, nv = ff.get("failed_version", ""), ff.get("fixed_version", "")
        ff_ok = (
            semver_gt(nv, fv)
            and bool(ff.get("verified"))
            and ff.get("retagged_failed") is False
        )
        assertions.append(
            _make_assertion(
                "X7.fix-forward",
                "pass" if ff_ok else "fail",
                "fix-forward-linked",
                f"failed={fv}, fixed={nv}, verified={ff.get('verified')}, retagged_failed={ff.get('retagged_failed')}",
            )
        )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x8(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X8"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    claim = _snap_get(snap, f"{prefix}/evidence_claim", {})
    if not runs:
        assertions.append(
            _make_assertion(
                "X8.recomputed", "inconclusive", "interval-reference", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    computed = compute_timing_buckets(
        run.get("jobs", []),
        run_created_at=run.get("created_at"),
        run_updated_at=run.get("updated_at"),
        t0_push_at=spec.get("t0_push_at"),
        t0_source=spec.get("t0_source"),
        sla_seconds=cfg["sla_seconds"],
        tolerance_seconds=cfg["tolerance_seconds"],
    )
    claimed_t = claim.get("timings", {})
    tol = cfg["tolerance_seconds"]
    recomp_ok = True
    for key in ("queue_s", "build_s", "test_s", "deploy_s"):
        if key not in claimed_t or claimed_t[key] is None:
            recomp_ok = False
            continue
        if abs(float(claimed_t[key]) - float(computed[key])) > tol:
            recomp_ok = False
            disagreements.append(
                {
                    "proof": pid,
                    "unit": None,
                    "field": f"timings.{key}",
                    "claim": claimed_t[key],
                    "observed": computed[key],
                    "detail": f"workflow timing differs from API-computed timing beyond tolerance {tol}s",
                }
            )
    assertions.append(
        _make_assertion(
            "X8.recomputed",
            "pass" if recomp_ok else "fail",
            "interval-reference",
            "claimed timings agree with API-derived buckets"
            if recomp_ok
            else "timing mismatch vs API",
        )
    )
    separate_ok = all(
        k in computed
        for k in ("batch_wait_s", "queue_s", "build_s", "test_s", "deploy_s")
    ) and (computed["batch_wait_s"] is not None)
    assertions.append(
        _make_assertion(
            "X8.separate",
            "pass" if separate_ok else "fail",
            "interval-reference",
            f"batch_wait_s={computed['batch_wait_s']}, queue_s={computed['queue_s']}, build_s={computed['build_s']}, test_s={computed['test_s']}, deploy_s={computed['deploy_s']}",
        )
    )
    assertions.append(
        _make_assertion(
            "X8.partition",
            "pass" if not computed["violations"] else "fail",
            "interval-reference",
            "timing invariants hold"
            if not computed["violations"]
            else "; ".join(computed["violations"]),
        )
    )
    assertions.append(
        _make_assertion(
            "X8.classified",
            "pass" if not computed["unclassified_jobs"] else "fail",
            "job-name-contract",
            "all runner jobs classified"
            if not computed["unclassified_jobs"]
            else f"unclassified={computed['unclassified_jobs']}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, computed, [])


def _eval_x9(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X9"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []

    if spec.get("blocked_hands") or not _snap_has(snap, "repo/actions/secrets"):
        assertions.append(
            _make_assertion(
                "X9.secret-names",
                "inconclusive",
                "two-secret-set",
                "blocked-hands: operator-provided BWS_ACCESS_TOKEN and OP_SERVICE_ACCOUNT_TOKEN not present in clean env",
            )
        )
        return _finish_proof(
            pid,
            spec,
            assertions,
            disagreements,
            [],
            {},
            None,
            [
                "blocked-hands: requires operator-provided BWS_ACCESS_TOKEN and OP_SERVICE_ACCOUNT_TOKEN"
            ],
            status_override="blocked-hands",
        )

    repo_secs = set((_snap_get(snap, "repo/actions/secrets") or {}).get("names", []))
    org_secs = set((_snap_get(snap, "repo/org/secrets") or {}).get("names", []))
    env_secs: set[str] = set()
    for e in (_snap_get(snap, "repo/environments") or {}).get("environments", []):
        env_secs.update(e.get("secrets", []))
    all_secs = repo_secs | org_secs | env_secs
    exact_ok = all_secs == OPERATOR_SECRET_NAMES
    assertions.append(
        _make_assertion(
            "X9.secret-names",
            "pass" if exact_ok else "fail",
            "two-secret-set",
            f"observed_secret_names={sorted(all_secs)}, expected={sorted(OPERATOR_SECRET_NAMES)}",
        )
    )

    runs = _snap_get(snap, f"{prefix}/runs", [])
    run = runs[0] if runs else None
    assertions.append(
        _make_assertion(
            "X9.run-success",
            "pass" if (run and run.get("conclusion") == "success") else "fail",
            "clean-env-run",
            f"conclusion={run.get('conclusion') if run else None}",
        )
    )
    jobs = run.get("jobs", []) if run else []
    fleet_step_ok = any(
        "app" in str(s.get("name", "")).lower() and s.get("conclusion") == "success"
        for j in jobs
        for s in j.get("steps", [])
    )
    assertions.append(
        _make_assertion(
            "X9.creds-via-fleet",
            "pass" if fleet_step_ok else "fail",
            "creds-via-fleet",
            f"fleet_app_token_step_success={fleet_step_ok}",
        )
    )
    wf_text = (_snap_get(snap, f"{prefix}/workflow_text") or {}).get("text", "")
    wf_scan = parse_workflow_static(wf_text)
    allowed_refs = OPERATOR_SECRET_NAMES | {"GITHUB_TOKEN"}
    extra_refs = sorted(set(wf_scan["secrets_referenced"]) - allowed_refs)
    assertions.append(
        _make_assertion(
            "X9.no-extra-secrets-referenced",
            "pass"
            if (bool(wf_text) and not extra_refs)
            else ("inconclusive" if not wf_text else "fail"),
            "static-workflow-scan",
            f"extra_secret_refs={extra_refs}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x10(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X10"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    next_run = _snap_get(snap, f"{prefix}/next_batch_run")
    commit_shas = spec.get("coalesced_shas", [])
    if not runs:
        assertions.append(
            _make_assertion(
                "X10.one-run", "inconclusive", "batch-coalescing", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    last_sha = commit_shas[-1] if commit_shas else runs[0].get("head_sha")
    one_run_ok = len(runs) == 1 and runs[0].get("head_sha") == last_sha
    assertions.append(
        _make_assertion(
            "X10.one-run",
            "pass" if one_run_ok else "fail",
            "batch-coalescing",
            f"delivery_runs={len(runs)}, batch_sha={runs[0].get('head_sha')}, expected_last={last_sha}",
        )
    )

    run = runs[0]
    t0 = spec.get("t0_push_at")
    bw = None
    if t0 and run.get("created_at"):
        bw = (parse_iso8601(run["created_at"]) - parse_iso8601(t0)).total_seconds()
    assertions.append(
        _make_assertion(
            "X10.sla",
            "pass"
            if (bw is not None and 0 <= bw <= cfg["sla_seconds"])
            else ("inconclusive" if bw is None else "fail"),
            "batch-sla-15min",
            f"batch_wait_s={bw}, sla_seconds={cfg['sla_seconds']}",
        )
    )

    if isinstance(next_run, dict):
        next_builds = [
            j
            for j in next_run.get("jobs", [])
            if classify_job(str(j.get("name", "")))[0] == "build"
        ]
        first_end = run.get("updated_at")
        ov = (
            bool(next_builds)
            and bool(first_end)
            and bool(next_builds[0].get("started_at"))
            and (parse_iso8601(next_builds[0]["started_at"]) < parse_iso8601(first_end))
        )
        assertions.append(
            _make_assertion(
                "X10.next-batch-overlaps",
                "pass" if ov else "fail",
                "batch-overlap",
                f"next_batch_started_before_first_end={ov}",
            )
        )
        no_cancel = (
            run.get("conclusion") != "cancelled"
            and next_run.get("conclusion") != "cancelled"
        )
    else:
        assertions.append(
            _make_assertion(
                "X10.next-batch-overlaps",
                "inconclusive",
                "batch-overlap",
                "missing next_batch_run",
            )
        )
        no_cancel = run.get("conclusion") != "cancelled"

    assertions.append(
        _make_assertion(
            "X10.no-cancel",
            "pass" if no_cancel else "fail",
            "no-cancellation",
            f"no_cancel={no_cancel}",
        )
    )
    inter_runs = _snap_get(snap, f"{prefix}/intermediate_runs", [])
    inter_builds = [
        j.get("name")
        for r in inter_runs
        for j in r.get("jobs", [])
        if classify_job(str(j.get("name", "")))[0] == "build"
        and j.get("runner_id") is not None
    ]
    assertions.append(
        _make_assertion(
            "X10.no-per-commit-build",
            "pass" if not inter_builds else "fail",
            "predicate-definition",
            f"intermediate_build_jobs={inter_builds}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x11(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X11"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    nc_runs = _snap_get(snap, f"{prefix}/no_change_runs")
    rec_runs = _snap_get(snap, f"{prefix}/recovery_runs")
    notes: list[str] = []
    if spec.get("surrogate"):
        notes.append("surrogate workflow_dispatch used for scheduled fallback path")

    if not nc_runs:
        assertions.append(
            _make_assertion(
                "X11.no-change-light",
                "inconclusive",
                "predicate-definition",
                "missing no_change_runs",
            )
        )
    else:
        pred = check_no_heavy_runner(
            [(r, r.get("jobs", [])) for r in nc_runs],
            gate_budget_seconds=cfg["gate_budget_seconds"],
        )
        assertions.append(
            _make_assertion(
                "X11.no-change-light",
                "pass" if pred["ok"] else "fail",
                "predicate-definition",
                "fallback no-change exited before build runners"
                if pred["ok"]
                else "; ".join(pred["violations"]),
            )
        )
    if not rec_runs:
        assertions.append(
            _make_assertion(
                "X11.recovery",
                "inconclusive",
                "fallback-recovery",
                "missing recovery_runs",
            )
        )
    else:
        selected_build = any(
            classify_job(str(j.get("name", "")))[0] == "build"
            and j.get("conclusion") == "success"
            for r in rec_runs
            for j in r.get("jobs", [])
        )
        assertions.append(
            _make_assertion(
                "X11.recovery",
                "pass" if selected_build else "fail",
                "fallback-recovery",
                f"pending_change_selected_and_built={selected_build}",
            )
        )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, notes)


def _eval_x12(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X12"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    runs = _snap_get(snap, f"{prefix}/runs", [])
    rels = _snap_get(snap, f"{prefix}/releases_after", [])
    claim = _snap_get(snap, f"{prefix}/evidence_claim", {})
    if not runs:
        assertions.append(
            _make_assertion(
                "X12.digest-equal", "inconclusive", "digest-equality", "missing runs"
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    run = runs[0]
    art_name = claim.get("artifact_name")
    arts = [
        a for a in run.get("artifacts", []) if not art_name or a.get("name") == art_name
    ]
    art = arts[0] if len(arts) == 1 else None
    art_d = art.get("digest") if art else None
    prom_d = claim.get("promote_input_digest")
    rel_d = _release_asset_digest(rels[0]) if rels else None
    dig_ok = (
        art is not None and art_d is not None and art_d == prom_d and art_d == rel_d
    )
    assertions.append(
        _make_assertion(
            "X12.digest-equal",
            "pass" if dig_ok else "fail",
            "digest-equality",
            f"art_count={len(arts)}, art={art_d}, promote_in={prom_d}, release={rel_d}",
        )
    )

    jobs = run.get("jobs", [])
    test_job = next(
        (j for j in jobs if classify_job(str(j.get("name", "")))[0] == "test"), None
    )
    prom_job = next(
        (j for j in jobs if classify_job(str(j.get("name", "")))[0] == "promote"), None
    )
    bad_steps = [
        str(s.get("name", ""))
        for s in (prom_job.get("steps", []) if prom_job else [])
        if BUILD_STEP_RE.search(str(s.get("name", "")))
    ]
    time_ok = False
    if (
        art
        and test_job
        and prom_job
        and art.get("created_at")
        and test_job.get("completed_at")
        and prom_job.get("started_at")
    ):
        time_ok = (
            parse_iso8601(art["created_at"])
            <= parse_iso8601(test_job["completed_at"])
            <= parse_iso8601(prom_job["started_at"])
        )
    assertions.append(
        _make_assertion(
            "X12.no-rebuild",
            "pass" if (not bad_steps and time_ok) else "fail",
            "artifact-reuse-order",
            f"rebuild_steps={bad_steps}, time_order_ok={time_ok}",
        )
    )
    attested_run_id = claim.get("attested_reuse_run_id")
    wr_id = ((art or {}).get("workflow_run") or {}).get("id")
    same_run = art is not None and (
        wr_id == run.get("id")
        or (attested_run_id is not None and wr_id == attested_run_id)
    )
    assertions.append(
        _make_assertion(
            "X12.same-run-or-attested",
            "pass" if same_run else "fail",
            "artifact-provenance",
            f"artifact.workflow_run.id={wr_id}, run.id={run.get('id')}, attested={attested_run_id}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x13(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X13"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    tags = _tags_dict(_snap_get(snap, f"{prefix}/tags_after"))
    tag_objs = _snap_get(snap, f"{prefix}/tag_objects", {})
    repo_tag = spec.get("repo_tag")
    unit_tags = spec.get("unit_tags", [])
    passing_units = set(spec.get("passing_units", []))
    sha = spec.get("batch_sha", "")

    if not repo_tag or repo_tag not in tags or not unit_tags:
        assertions.append(
            _make_assertion(
                "X13.same-commit",
                "inconclusive",
                "peel-rule",
                "missing repo_tag or unit_tags",
            )
        )
        return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])

    all_checked = [repo_tag] + list(unit_tags)
    same_ok = all(
        t in tags
        and bool(tags[t].get("annotated"))
        and tags[t].get("peeled_commit") == sha
        for t in all_checked
    )
    assertions.append(
        _make_assertion(
            "X13.same-commit",
            "pass" if same_ok else "fail",
            "peel-rule",
            f"all_tags_annotated_and_peel_to_{sha}: {same_ok}",
        )
    )

    att = parse_attestation((tag_objs.get(repo_tag) or {}).get("message"))
    listed = att.get("unit_tags", []) if att else []
    lists_ok = (
        bool(listed)
        and all(t in tags for t in listed)
        and set(listed) == set(unit_tags)
    )
    assertions.append(
        _make_assertion(
            "X13.lists-resolve",
            "pass" if lists_ok else "fail",
            "deploy-tag-set-atomic",
            f"listed={listed}, expected={unit_tags}",
        )
    )
    listed_units = {t.split("/v")[0] for t in listed}
    only_passing = bool(listed_units) and (
        not passing_units or listed_units == passing_units
    )
    assertions.append(
        _make_assertion(
            "X13.only-passing",
            "pass" if only_passing else "fail",
            "deploy-tag-set-atomic",
            f"listed_units={sorted(listed_units)}, passing_units={sorted(passing_units)}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _eval_x14(
    spec: dict[str, Any], snap: dict[str, Any], cfg: dict[str, Any]
) -> dict[str, Any]:
    pid = "X14"
    prefix = f"proof/{pid}"
    assertions: list[dict[str, Any]] = []
    disagreements: list[dict[str, Any]] = []
    perms_api = _snap_get(snap, "repo/actions/permissions/workflow", {})
    wf_text = (_snap_get(snap, f"{prefix}/workflow_text") or {}).get("text", "")
    rels = _snap_get(snap, f"{prefix}/releases_after", [])
    runs = _snap_get(snap, f"{prefix}/runs", [])

    def_read = perms_api.get("default_workflow_permissions") == "read"
    assertions.append(
        _make_assertion(
            "X14.default-read",
            "pass" if def_read else ("inconclusive" if not perms_api else "fail"),
            "permissions-least-privilege",
            f"default_workflow_permissions={perms_api.get('default_workflow_permissions')}",
        )
    )

    wf_scan = parse_workflow_static(wf_text) if wf_text else None
    if wf_scan is None:
        assertions.append(
            _make_assertion(
                "X14.top-level-read",
                "inconclusive",
                "permissions-least-privilege",
                "missing workflow_text",
            )
        )
        assertions.append(
            _make_assertion(
                "X14.no-pull-request-target",
                "inconclusive",
                "permissions-least-privilege",
                "missing workflow_text",
            )
        )
    else:
        tp = wf_scan["top_level_permissions"]
        tp_ok = (
            bool(tp)
            and tp.get("*") != "write-all"
            and all(v in ("read", "none") for v in tp.values())
        )
        assertions.append(
            _make_assertion(
                "X14.top-level-read",
                "pass" if tp_ok else "fail",
                "permissions-least-privilege",
                f"top_level_permissions={tp}",
            )
        )
        assertions.append(
            _make_assertion(
                "X14.no-pull-request-target",
                "pass" if not wf_scan["has_pull_request_target"] else "fail",
                "permissions-least-privilege",
                f"has_pull_request_target={wf_scan['has_pull_request_target']}",
            )
        )

    app_author = str(spec.get("expected_app_author", "developing-today-fleet[bot]"))
    author = rels[0].get("author") if rels else None
    assertions.append(
        _make_assertion(
            "X14.app-authored",
            "pass"
            if (author == app_author and author != "github-actions[bot]")
            else ("inconclusive" if not rels else "fail"),
            "app-token-authorship",
            f"release.author={author}, expected={app_author}",
        )
    )

    jobs = runs[0].get("jobs", []) if runs else []
    probe = next(
        (
            j
            for j in jobs
            if "token-denied" in str(j.get("name", "")).lower()
            or "probe" in str(j.get("name", "")).lower()
        ),
        None,
    )
    assertions.append(
        _make_assertion(
            "X14.default-token-denied",
            "pass"
            if (probe is not None and probe.get("conclusion") == "success")
            else ("inconclusive" if not runs else "fail"),
            "negative-permission-probe",
            f"probe_job={probe.get('name') if probe else None}, conclusion={probe.get('conclusion') if probe else None}",
        )
    )
    return _finish_proof(pid, spec, assertions, disagreements, [], {}, None, [])


def _finish_proof(
    pid: str,
    spec: dict[str, Any],
    assertions: list[dict[str, Any]],
    disagreements: list[dict[str, Any]],
    units: list[dict[str, Any]],
    links: dict[str, str],
    timings: dict[str, Any] | None,
    notes: list[str],
    *,
    status_override: str | None = None,
) -> dict[str, Any]:
    verdict = _aggregate_verdict(assertions, disagreements)
    status = status_override if status_override is not None else verdict
    if status_override == "blocked-hands":
        verdict = "inconclusive"
    clean_timings = None
    if timings is not None:
        clean_timings = {
            "batch_wait_s": timings.get("batch_wait_s"),
            "queue_s": timings.get("queue_s"),
            "build_s": timings.get("build_s"),
            "test_s": timings.get("test_s"),
            "deploy_s": timings.get("deploy_s"),
            "verify_s": timings.get("verify_s"),
            "other_s": timings.get("other_s"),
            "wall_s": timings.get("wall_s"),
            "sla_15min_met": timings.get("sla_15min_met"),
            "t0_source": timings.get("t0_source"),
            "unclassified_jobs": sorted(timings.get("unclassified_jobs") or []),
        }
    return {
        "id": pid,
        "title": PROOF_TITLES.get(pid, pid),
        "scenario": str(spec.get("scenario", "")),
        "verdict": verdict,
        "status": status,
        "base_sha": spec.get("base_sha"),
        "batch_sha": spec.get("batch_sha"),
        "assertions": sorted(assertions, key=lambda a: a["id"]),
        "disagreements": sorted(
            disagreements,
            key=lambda d: (str(d.get("proof")), str(d.get("unit")), d["field"]),
        ),
        "timings": clean_timings,
        "units": sorted(units, key=lambda u: (u["proof"], u["unit"], u["sha"])),
        "links": dict(sorted((k, v) for k, v in links.items() if v)),
        "notes": list(notes),
    }


EVALUATORS: dict[
    str, Callable[[dict[str, Any], dict[str, Any], dict[str, Any]], dict[str, Any]]
] = {
    "P1": _eval_p1,
    "P2": _eval_p2,
    "P3": _eval_p3,
    "P4": _eval_p4,
    "P5": _eval_p5,
    "P6": _eval_p6,
    "P7": _eval_p7,
    "P8": _eval_p8,
    "X1": _eval_x1,
    "X2": _eval_x2,
    "X3": _eval_x3,
    "X4": _eval_x4,
    "X5": _eval_x5,
    "X6": _eval_x6,
    "X7": _eval_x7,
    "X8": _eval_x8,
    "X9": _eval_x9,
    "X10": _eval_x10,
    "X11": _eval_x11,
    "X12": _eval_x12,
    "X13": _eval_x13,
    "X14": _eval_x14,
}


# ---------------------------------------------------------------------------
# Pure evaluate / render / check
# ---------------------------------------------------------------------------


def evaluate_evidence(
    manifest: dict[str, Any],
    snapshot: dict[str, Any],
    *,
    only: tuple[str, ...] = (),
    sla_seconds: float = 900.0,
    gate_budget_seconds: float = 180.0,
    tolerance_seconds: float = 2.0,
) -> dict[str, Any]:
    """Pure evaluator: manifest + snapshot -> canonical fleet.delivery-evidence/v1."""
    cfg = {
        "sla_seconds": sla_seconds,
        "gate_budget_seconds": gate_budget_seconds,
        "tolerance_seconds": tolerance_seconds,
    }
    repo = manifest.get("repo") or snapshot.get("repo") or "developing-today/code"
    only_set = set(only)
    proof_specs = [
        p for p in manifest.get("proofs", []) if not only_set or p.get("id") in only_set
    ]
    # Stable ordering by proof ID.
    order = {pid: i for i, pid in enumerate(ALL_PROOF_IDS)}
    proof_specs = sorted(
        proof_specs,
        key=lambda p: (order.get(p.get("id", ""), 999), str(p.get("id", ""))),
    )

    proof_results: list[dict[str, Any]] = []
    all_units: list[dict[str, Any]] = []
    all_disagreements: list[dict[str, Any]] = []

    for pspec in proof_specs:
        pid = pspec.get("id", "")
        fn = EVALUATORS.get(pid)
        if fn is None:
            continue
        res = fn(pspec, snapshot, cfg)
        proof_results.append(res)
        all_units.extend(res["units"])
        all_disagreements.extend(res["disagreements"])

    p_pass = sum(1 for p in proof_results if p["verdict"] == "pass")
    p_fail = sum(1 for p in proof_results if p["verdict"] == "fail")
    p_inc = sum(1 for p in proof_results if p["verdict"] == "inconclusive")
    p_blocked_hands = sum(1 for p in proof_results if p["status"] == "blocked-hands")
    all_assertions = [a for p in proof_results for a in p["assertions"]]
    a_pass = sum(1 for a in all_assertions if a["verdict"] == "pass")
    a_fail = sum(1 for a in all_assertions if a["verdict"] == "fail")
    a_inc = sum(1 for a in all_assertions if a["verdict"] == "inconclusive")

    if p_fail > 0 or all_disagreements:
        overall = "fail"
    elif not proof_results or p_inc > 0:
        overall = "inconclusive"
    else:
        overall = "pass"

    evidence: dict[str, Any] = {
        "schema": EVIDENCE_SCHEMA_VERSION,
        "repo": repo,
        "manifest_schema": str(manifest.get("schema", MANIFEST_SCHEMA_VERSION)),
        "overall_verdict": overall,
        "summary": {
            "total_proofs": len(proof_results),
            "pass": p_pass,
            "fail": p_fail,
            "inconclusive": p_inc,
            "blocked_hands": p_blocked_hands,
            "disagreements": len(all_disagreements),
            "total_assertions": len(all_assertions),
            "assertions_pass": a_pass,
            "assertions_fail": a_fail,
            "assertions_inconclusive": a_inc,
        },
        "proofs": proof_results,
        "units": sorted(all_units, key=lambda u: (u["proof"], u["unit"], u["sha"])),
        "disagreements": sorted(
            all_disagreements,
            key=lambda d: (str(d.get("proof")), str(d.get("unit")), d["field"]),
        ),
    }
    evidence["index_sha256"] = compute_index_sha256(evidence)
    return evidence


def _md_cell(value: Any) -> str:
    return (
        str(value if value is not None else "—").replace("|", "\\|").replace("\n", " ")
    )


def render_markdown(evidence: dict[str, Any], *, link_base: str = "") -> str:
    """Pure deterministic Markdown renderer with uniform tables and balanced fences."""
    s = evidence["summary"]
    lines: list[str] = [
        "# Fleet Delivery Evidence Index",
        "",
        f"- **Schema:** `{evidence['schema']}`",
        f"- **Repository:** `{evidence['repo']}`",
        f"- **Overall verdict:** **{evidence['overall_verdict']}**",
        f"- **Index SHA-256:** `{evidence['index_sha256']}`",
        f"- **Summary:** {s['pass']} pass / {s['fail']} fail / {s['inconclusive']} inconclusive ({s['blocked_hands']} blocked-hands) / {s['disagreements']} disagreements",
    ]
    if link_base:
        ev_link = f"{link_base.rstrip('/')}/evidence.json"
        lines.append(f"- **Evidence JSON:** [evidence.json]({ev_link})")
    lines.append("")

    # Surface disagreements and inconclusive/blocked-hands right at the top.
    if evidence["disagreements"]:
        lines += [
            "## Disagreements",
            "",
            "| Proof | Unit | Field | Claim | Observed | Detail |",
            "| --- | --- | --- | --- | --- | --- |",
        ]
        for d in evidence["disagreements"]:
            lines.append(
                f"| {_md_cell(d.get('proof'))} | {_md_cell(d.get('unit'))} | {_md_cell(d['field'])} "
                f"| {_md_cell(d['claim'])} | {_md_cell(d['observed'])} | {_md_cell(d['detail'])} |"
            )
        lines.append("")

    attention = [p for p in evidence["proofs"] if p["verdict"] != "pass"]
    if attention:
        lines += [
            "## Attention (fail / inconclusive / blocked-hands)",
            "",
            "| Proof | Status | Verdict | Title | Notes |",
            "| --- | --- | --- | --- | --- |",
        ]
        for p in attention:
            lines.append(
                f"| {_md_cell(p['id'])} | {_md_cell(p['status'])} | {_md_cell(p['verdict'])} "
                f"| {_md_cell(p['title'])} | {_md_cell('; '.join(p['notes']))} |"
            )
        lines.append("")

    lines += [
        "## Proof Matrix",
        "",
        "| Proof | Title | Status | Verdict | Assertions | Links |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for p in evidence["proofs"]:
        a_ok = sum(1 for a in p["assertions"] if a["verdict"] == "pass")
        a_tot = len(p["assertions"])
        link_md = ", ".join(f"[{k}]({v})" for k, v in sorted(p["links"].items())) or "—"
        lines.append(
            f"| {_md_cell(p['id'])} | {_md_cell(p['title'])} | {_md_cell(p['status'])} "
            f"| {_md_cell(p['verdict'])} | {a_ok}/{a_tot} | {link_md} |"
        )
    lines.append("")

    timed_proofs = [p for p in evidence["proofs"] if p.get("timings")]
    if timed_proofs:
        lines += [
            "## Timings (queue separated from build/test/deploy)",
            "",
            "| Proof | batch_wait_s | queue_s | build_s | test_s | deploy_s | verify_s | wall_s | SLA <=15m |",
            "| --- | --- | --- | --- | --- | --- | --- | --- | --- |",
        ]
        for p in timed_proofs:
            t = p["timings"]
            lines.append(
                f"| {_md_cell(p['id'])} | {_md_cell(t.get('batch_wait_s'))} | {_md_cell(t.get('queue_s'))} "
                f"| {_md_cell(t.get('build_s'))} | {_md_cell(t.get('test_s'))} | {_md_cell(t.get('deploy_s'))} "
                f"| {_md_cell(t.get('verify_s'))} | {_md_cell(t.get('wall_s'))} | {_md_cell(t.get('sla_15min_met'))} |"
            )
        lines.append("")

    if evidence["units"]:
        lines += [
            "## Per-Unit Evidence",
            "",
            "| Proof | Unit | SHA | Outcome | Artifact Digest | Destination | Live Verify |",
            "| --- | --- | --- | --- | --- | --- | --- |",
        ]
        for u in evidence["units"]:
            lv = u.get("live_verify")
            lv_s = f"{lv.get('observed')} (agrees={lv.get('agrees')})" if lv else "—"
            dest = u["destination"]
            dest_s = f"{dest['type']}:{dest['env']}"
            lines.append(
                f"| {_md_cell(u['proof'])} | {_md_cell(u['unit'])} | {_md_cell(u['sha'][:12])} "
                f"| {_md_cell(u['outcome'])} | {_md_cell(u['artifact_digest'])} "
                f"| {_md_cell(dest_s)} | {_md_cell(lv_s)} |"
            )
        lines.append("")

    lines.append("## Assertion Details")
    lines.append("")
    for p in evidence["proofs"]:
        lines += [
            f"### {p['id']} — {p['title']}",
            "",
            "| Assertion | Verdict | Oracle | Detail |",
            "| --- | --- | --- | --- |",
        ]
        for a in p["assertions"]:
            lines.append(
                f"| {_md_cell(a['id'])} | {_md_cell(a['verdict'])} | {_md_cell(a['oracle'])} | {_md_cell(a['detail'])} |"
            )
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def _slugify_heading(text: str) -> str:
    slug = text.strip().lower()
    slug = re.sub(r"[^\w\s-]", "", slug)
    slug = re.sub(r"\s+", "-", slug)
    return slug


def verify_markdown_links(md_text: str, base_dir: Path) -> list[str]:
    """Check balanced fences, uniform markdown tables, relative file links, and anchors."""
    errors: list[str] = []
    lines = md_text.splitlines()
    fence_open = False
    headings: set[str] = set()
    table_cols: int | None = None

    for idx, line in enumerate(lines, start=1):
        stripped = line.strip()
        if stripped.startswith("```"):
            fence_open = not fence_open
            table_cols = None
            continue
        if fence_open:
            continue
        hm = re.match(r"^#{1,6}\s+(.*)$", stripped)
        if hm:
            headings.add(_slugify_heading(hm.group(1)))
            table_cols = None
            continue
        if stripped.startswith("|") and stripped.endswith("|"):
            cols = len(re.findall(r"(?<!\\)\|", stripped)) - 1
            if table_cols is None:
                table_cols = cols
            elif cols != table_cols:
                errors.append(
                    f"line {idx}: inconsistent table column count ({cols} != {table_cols})"
                )
        else:
            table_cols = None

    if fence_open:
        errors.append("unbalanced fenced code block")

    for m in re.finditer(r"\[[^\]]+\]\(([^)\s]+)\)", md_text):
        target = m.group(1)
        if target.startswith(("http://", "https://", "mailto:")):
            continue
        if target.startswith("#"):
            anchor = target[1:]
            if anchor not in headings:
                errors.append(f"missing heading anchor: #{anchor}")
            continue
        path_part, _, frag = target.partition("#")
        full = (base_dir / path_part).resolve()
        if not full.exists():
            errors.append(f"broken relative link: {target}")
            continue
        if frag:
            lm = re.fullmatch(r"L(\d+)(?:-L(\d+))?", frag)
            if lm and full.is_file():
                line_count = len(
                    full.read_text(encoding="utf-8", errors="replace").splitlines()
                )
                start_l = int(lm.group(1))
                end_l = int(lm.group(2) or start_l)
                if start_l < 1 or end_l > line_count or start_l > end_l:
                    errors.append(
                        f"out-of-range line anchor in {target} (file has {line_count} lines)"
                    )
    return errors


# ---------------------------------------------------------------------------
# Snapshot I/O and collect command
# ---------------------------------------------------------------------------


def load_json_file(path: Path) -> Any:
    try:
        raw = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise UsageError(f"cannot read {path}: {exc}") from exc
    try:
        return json.loads(raw)
    except json.JSONDecodeError as exc:
        raise UsageError(f"invalid JSON in {path}: {exc}") from exc


def load_snapshot(snapshot_dir: Path) -> dict[str, Any]:
    index_path = snapshot_dir / "snapshot.json"
    idx = load_json_file(index_path)
    if not isinstance(idx, dict) or idx.get("schema") != SNAPSHOT_SCHEMA_VERSION:
        raise UsageError(f"invalid snapshot index schema in {index_path}")
    data: dict[str, Any] = {}
    entries = idx.get("entries", {})
    for key, entry in entries.items():
        if "file" in entry and entry["file"]:
            fpath = snapshot_dir / entry["file"]
            try:
                raw = fpath.read_text(encoding="utf-8")
            except OSError as exc:
                raise UsageError(
                    f"cannot read snapshot entry file {fpath}: {exc}"
                ) from exc
            if entry.get("data_sha256"):
                actual = sha256_hex(raw)
                if actual != entry["data_sha256"]:
                    raise UsageError(
                        f"snapshot hash mismatch for {key}: expected {entry['data_sha256']}, got {actual}"
                    )
            data[key] = json.loads(raw)
        elif "data" in entry:
            data[key] = entry["data"]
    return {
        "schema": idx["schema"],
        "repo": idx.get("repo"),
        "settled_all": bool(idx.get("settled_all", True)),
        "incomplete_keys": list(idx.get("incomplete_keys", [])),
        "entries": entries,
        "data": data,
    }


def _store_snapshot_entry(
    snapshot_dir: Path,
    entries: dict[str, Any],
    *,
    key: str,
    query: str,
    kind: str,
    status: int,
    settled: bool,
    attempts: int,
    observed_at: str,
    payload: Any,
    etag: str | None = None,
) -> None:
    text = canonical_json(payload, pretty=True)
    digest = sha256_hex(text)
    rel = f"data/{sha256_hex(key)[:16]}-{digest[:12]}.json"
    atomic_write_text(snapshot_dir / rel, text, context=f"snapshot:{key}")
    entries[key] = {
        "key": key,
        "query": query,
        "kind": kind,
        "status": status,
        "settled": settled,
        "attempts": attempts,
        "etag": etag,
        "observed_at": observed_at,
        "file": rel,
        "data_sha256": digest,
    }


def _run_gh_json(
    gh_bin: str,
    endpoint: str,
    *,
    paginate: bool = False,
    deadline_seconds: float = 120.0,
) -> tuple[int, Any, str, int]:
    args = [gh_bin, "api"]
    if paginate:
        args.append("--paginate")
    args.append(endpoint)
    rc, out, err, attempts = fetch_with_retry(
        args, is_git=False, deadline_seconds=deadline_seconds
    )
    if rc != 0:
        return rc, None, err.strip(), attempts
    try:
        return 200, json.loads(out), "", attempts
    except json.JSONDecodeError as exc:
        return 1, None, f"invalid JSON from gh api: {exc}", attempts


def cmd_collect(ns: argparse.Namespace) -> int:
    manifest = load_json_file(Path(ns.manifest))
    if not isinstance(manifest, dict):
        raise UsageError("manifest must be a JSON object")
    repo = ns.repo or manifest.get("repo")
    if not repo or not REPO_RE.fullmatch(repo):
        raise UsageError(
            "missing or invalid repo (pass --repo OWNER/REPO or set repo in manifest)"
        )

    observed_at = ns.now or datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    snap_dir = Path(ns.snapshot_dir)
    entries: dict[str, Any] = {}
    incomplete: list[str] = []
    requests_made = 0

    def budget_ok() -> bool:
        return requests_made < ns.max_requests

    def record_api(
        key: str,
        endpoint: str,
        projector: Callable[[Any], Any],
        is_terminal_fn: Callable[[Any], bool] = lambda _x: True,
        *,
        paginate: bool = False,
    ) -> Any:
        nonlocal requests_made
        if not budget_ok():
            incomplete.append(key)
            return None

        def _fetch() -> tuple[int, Any, bool, str]:
            nonlocal requests_made
            if not budget_ok():
                return 429, None, False, "request budget exhausted"
            rc, raw, err, att = _run_gh_json(
                ns.gh_bin,
                endpoint,
                paginate=paginate,
                deadline_seconds=ns.deadline_seconds,
            )
            requests_made += att
            if rc != 200:
                return rc, None, False, err
            proj = projector(raw)
            return 200, proj, is_terminal_fn(proj), ""

        payload, settled, reads, err = collect_settled(
            _fetch,
            settle_seconds=ns.settle_seconds,
            deadline_seconds=ns.deadline_seconds,
        )
        if not settled:
            incomplete.append(key)
        _store_snapshot_entry(
            snap_dir,
            entries,
            key=key,
            query=endpoint,
            kind="api",
            status=200 if payload is not None else 0,
            settled=settled,
            attempts=reads,
            observed_at=observed_at,
            payload=payload if payload is not None else {"error": err},
        )
        return payload

    # Repo-wide metadata (read-only, secret names only).
    record_api("repo/branch/main", f"repos/{repo}/branches/main", project_branch)
    record_api(
        "repo/actions/permissions/workflow",
        f"repos/{repo}/actions/permissions/workflow",
        lambda r: (
            _pick(
                r, ("default_workflow_permissions", "can_approve_pull_request_reviews")
            )
            if isinstance(r, dict)
            else {}
        ),
    )
    record_api(
        "repo/actions/secrets", f"repos/{repo}/actions/secrets", project_secret_names
    )

    for pspec in manifest.get("proofs", []):
        pid = pspec.get("id")
        if not pid:
            continue
        prefix = f"proof/{pid}"
        run_objs: list[dict[str, Any]] = []
        for rspec in pspec.get("runs", []):
            rid = rspec.get("run_id")
            if rid is None:
                continue
            r_obj = record_api(
                f"run/{rid}",
                f"repos/{repo}/actions/runs/{rid}",
                project_run,
                lambda r: isinstance(r, dict) and r.get("status") == "completed",
            )
            if isinstance(r_obj, dict):
                jobs_res = record_api(
                    f"run/{rid}/jobs",
                    f"repos/{repo}/actions/runs/{rid}/jobs?filter=all&per_page=100",
                    lambda r: [
                        project_job(j)
                        for j in (r.get("jobs", []) if isinstance(r, dict) else [])
                    ],
                    lambda js: all(j.get("status") == "completed" for j in js),
                )
                arts_res = record_api(
                    f"run/{rid}/artifacts",
                    f"repos/{repo}/actions/runs/{rid}/artifacts?per_page=100",
                    lambda r: [
                        project_artifact(a)
                        for a in (r.get("artifacts", []) if isinstance(r, dict) else [])
                    ],
                )
                r_obj = dict(r_obj)
                r_obj["jobs"] = jobs_res or []
                r_obj["artifacts"] = arts_res or []
                run_objs.append(r_obj)
        if run_objs:
            _store_snapshot_entry(
                snap_dir,
                entries,
                key=f"{prefix}/runs",
                query=f"proof:{pid}:runs",
                kind="api",
                status=200,
                settled=True,
                attempts=1,
                observed_at=observed_at,
                payload=run_objs,
            )

        if pspec.get("tags") and budget_ok():
            rc, out, err, att = fetch_with_retry(
                [ns.git_bin, "ls-remote", "--tags", f"https://github.com/{repo}.git"],
                is_git=True,
                deadline_seconds=ns.deadline_seconds,
            )
            requests_made += att
            if rc == 0:
                _store_snapshot_entry(
                    snap_dir,
                    entries,
                    key=f"{prefix}/tags_after",
                    query=f"git ls-remote --tags {repo}",
                    kind="git",
                    status=200,
                    settled=True,
                    attempts=att,
                    observed_at=observed_at,
                    payload=parse_ls_remote_tags(out),
                )
            else:
                incomplete.append(f"{prefix}/tags_after")

        for rtag in pspec.get("releases", []):
            rel = record_api(
                f"{prefix}/release/{rtag}",
                f"repos/{repo}/releases/tags/{urllib.parse.quote(rtag, safe='')}",
                project_release,
                lambda r: (
                    isinstance(r, dict)
                    and all(a.get("state") == "uploaded" for a in r.get("assets", []))
                ),
            )
            if isinstance(rel, dict):
                existing = entries.get(f"{prefix}/releases_after")
                rels_list = []
                if existing:
                    rels_list = load_json_file(snap_dir / existing["file"])
                rels_list.append(rel)
                _store_snapshot_entry(
                    snap_dir,
                    entries,
                    key=f"{prefix}/releases_after",
                    query=f"proof:{pid}:releases_after",
                    kind="api",
                    status=200,
                    settled=True,
                    attempts=1,
                    observed_at=observed_at,
                    payload=rels_list,
                )
                if ns.recompute_asset_digests and budget_ok():
                    recomputed: dict[str, str] = {}
                    existing_rec = entries.get(f"{prefix}/recomputed_digests")
                    if existing_rec:
                        recomputed = load_json_file(snap_dir / existing_rec["file"])
                    for asset in rel.get("assets", []):
                        aid = asset.get("id")
                        aname = str(asset.get("name", ""))
                        if (
                            aid is None
                            or not aname
                            or aname.endswith(".sha256")
                            or not budget_ok()
                        ):
                            continue
                        asset_cmd = [
                            ns.gh_bin,
                            "api",
                            "-H",
                            "Accept: application/octet-stream",
                            f"repos/{repo}/releases/assets/{aid}",
                        ]
                        validate_gh_readonly_args(asset_cmd[1:])
                        proc = subprocess.run(
                            asset_cmd,
                            env=minimal_child_env(),
                            capture_output=True,
                            check=False,
                        )
                        requests_made += 1
                        if proc.returncode == 0:
                            recomputed[aname] = f"sha256:{sha256_hex(proc.stdout)}"
                            unit_key = (pspec.get("units") or [None])[0]
                            if unit_key and unit_key not in recomputed:
                                recomputed[unit_key] = recomputed[aname]
                        else:
                            assert_no_secrets(
                                proc.stderr.decode("utf-8", errors="replace"),
                                f"stderr:recompute:{aname}",
                            )
                            incomplete.append(f"{prefix}/recomputed_digests/{aname}")
                    if recomputed:
                        _store_snapshot_entry(
                            snap_dir,
                            entries,
                            key=f"{prefix}/recomputed_digests",
                            query=f"proof:{pid}:recomputed_digests",
                            kind="api",
                            status=200,
                            settled=True,
                            attempts=1,
                            observed_at=observed_at,
                            payload=recomputed,
                        )

        if ns.probe_live:
            dest = pspec.get("destination") or {}
            hurl = dest.get("health_url")
            allowed = set(dest.get("allowed_hosts") or [])
            if hurl and allowed:
                probe_res = probe_live_endpoint(hurl, allowed)
                _store_snapshot_entry(
                    snap_dir,
                    entries,
                    key=f"{prefix}/live_verify",
                    query=strip_url_userinfo_and_query(hurl),
                    kind="live",
                    status=probe_res.get("http_status") or 0,
                    settled=probe_res.get("http_status") is not None,
                    attempts=1,
                    observed_at=observed_at,
                    payload={(pspec.get("units") or ["unknown"])[0]: probe_res},
                )

    index = {
        "schema": SNAPSHOT_SCHEMA_VERSION,
        "repo": repo,
        "manifest_sha256": sha256_hex(canonical_json(manifest, pretty=False)),
        "settled_all": len(incomplete) == 0,
        "incomplete_keys": sorted(set(incomplete)),
        "requests_made": requests_made,
        "budget_max": ns.max_requests,
        "entries": dict(sorted(entries.items())),
    }
    atomic_write_text(
        snap_dir / "snapshot.json",
        canonical_json(index, pretty=True),
        context="snapshot.json",
    )
    return EXIT_OK if not incomplete else EXIT_INCONCLUSIVE


def cmd_evaluate(ns: argparse.Namespace) -> int:
    manifest = load_json_file(Path(ns.manifest))
    snapshot = load_snapshot(Path(ns.snapshot_dir))
    evidence = evaluate_evidence(
        manifest,
        snapshot,
        only=ns.only,
        sla_seconds=ns.sla_seconds,
        gate_budget_seconds=ns.gate_budget_seconds,
        tolerance_seconds=ns.tolerance_seconds,
    )
    atomic_write_text(
        Path(ns.out),
        canonical_json(evidence, pretty=True),
        context=f"evidence:{ns.out}",
    )
    if evidence["overall_verdict"] == "pass":
        return EXIT_OK
    if evidence["overall_verdict"] == "fail":
        return EXIT_FAIL
    return EXIT_INCONCLUSIVE


def cmd_render(ns: argparse.Namespace) -> int:
    evidence = load_json_file(Path(ns.evidence))
    md = render_markdown(evidence, link_base=ns.link_base)
    atomic_write_text(Path(ns.out), md, context=f"render:{ns.out}")
    return EXIT_OK


def cmd_check(ns: argparse.Namespace) -> int:
    ev_path = Path(ns.evidence)
    try:
        raw_ev = ev_path.read_text(encoding="utf-8")
    except OSError as exc:
        raise UsageError(f"cannot read {ev_path}: {exc}") from exc
    assert_no_secrets(raw_ev, f"evidence:{ev_path}")
    try:
        evidence = json.loads(raw_ev)
    except json.JSONDecodeError as exc:
        raise UsageError(f"invalid JSON in {ev_path}: {exc}") from exc
    schema = load_json_file(Path(ns.schema))

    errors: list[str] = []
    errors.extend(validate_schema(evidence, schema))
    expected_hash = compute_index_sha256(evidence)
    if evidence.get("index_sha256") != expected_hash:
        errors.append(
            f"index_sha256 mismatch: file has {evidence.get('index_sha256')!r}, expected {expected_hash!r}"
        )
    if ns.snapshot_dir:
        load_snapshot(Path(ns.snapshot_dir))
    if ns.rendered:
        rp = Path(ns.rendered)
        try:
            md_text = rp.read_text(encoding="utf-8")
        except OSError as exc:
            raise UsageError(f"cannot read {rp}: {exc}") from exc
        assert_no_secrets(md_text, f"rendered:{rp}")
        errors.extend(verify_markdown_links(md_text, rp.parent))

    if errors:
        for e in errors:
            print(f"check: ERROR: {e}", file=sys.stderr)
        return EXIT_FAIL
    if evidence.get("overall_verdict") == "fail":
        return EXIT_FAIL
    if evidence.get("overall_verdict") == "inconclusive":
        return EXIT_INCONCLUSIVE
    return EXIT_OK


def main(argv: list[str] | None = None) -> int:
    try:
        ns = parse_args(sys.argv[1:] if argv is None else list(argv))
        if ns.command == "collect":
            return cmd_collect(ns)
        if ns.command == "evaluate":
            return cmd_evaluate(ns)
        if ns.command == "render":
            return cmd_render(ns)
        if ns.command == "check":
            return cmd_check(ns)
        raise UsageError(f"unhandled command: {ns.command!r}")
    except UsageError as exc:
        print(f"delivery_evidence: usage error: {exc}", file=sys.stderr)
        return EXIT_USAGE
    except ReadOnlyGuardError as exc:
        print(f"delivery_evidence: read-only guard refused: {exc}", file=sys.stderr)
        return EXIT_USAGE
    except RedactionError as exc:
        print(f"delivery_evidence: {exc}", file=sys.stderr)
        return EXIT_REDACTION


if __name__ == "__main__":
    raise SystemExit(main())
