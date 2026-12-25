#!/usr/bin/env python3
"""Drift census v1 — pinned-vs-running across the three estate planes (#14134 slice U1).

Argument contract (#3352): this script declares its whole command line —
`--plane {laptop,sandbox,cloudflare}` (repeatable, default all three),
`--fixture PATH` (a JSON observation snapshot; tests use this instead of
live collection), `--format {json,text}`, `--root PATH`, `--window-s`
and `--now`. A sandbox fixture is keyed by binary and supplies `pinned`,
`running`, optional `lag_s`, `overrides`, and `held`; absent observations
stay visible as unreadable rows. The script parses strictly against that
declaration before it runs any collector. Anything unaccounted for is a
usage error with exit 2.

Oracle: the design of record
`doc/2026-11-24T06-25-30Z_design_auto-update-system/` section 4 —
one daily, READ-ONLY census; per service it lists pinned version,
running version, lag age, state (converged / pending / held / drifted)
and open overrides/held updates; silence means converged.

Hard rule (§4): the census NEVER fixes. It runs no restarts, swaps,
deploys or writes to a running system. Every collector here is a read
(`nixos-version`, `--version`, `git rev-parse`, a read-only NPM registry
version request, or a caller-supplied snapshot); the module has no write path, and
`test_drift_census.py` asserts none is introduced.

States:
  converged  pinned == running.
  pending    running is behind, but the running side converged inside
             the drift window (its last activation falls within the
             window, so a pass may still be settling).
  drifted    running is behind and beyond the drift window, or reports a
             version that cannot be read (the census never assumes a
             match it did not observe).
  held       an override or held update pins the running version where it
             is; reported as held, never as drift.

Read-only provability: `--format text` exits 0 and prints rows; nothing
here mutates state. Exit 1 means the census itself could not build a
row for an in-scope plane, not that something drifted.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote
from urllib.request import urlopen

STATES = ("converged", "pending", "held", "drifted")
DEFAULT_WINDOW_S = 24 * 60 * 60

# The seed inventory the design's §4 census names (section 7 inventory).
LAPTOP_SERVICES = ("system-generation",)
# The laptop plane's running side: the active generation's activation time.
# lstat of this seam is read-only; following it would read the store path,
# whose mtime is epoch 1.
RUNNING_SYSTEM = Path("/run/current-system")
SANDBOX_BINARIES = ("fleet", "tailscale", "bws", "op", "restic")

# Version-probe arguments are per-binary: restic rejects --version and
# uses the `version` subcommand (#21329). Every SANDBOX_BINARIES entry
# must appear here explicitly, so a new binary cannot silently inherit
# the wrong flag form.
SANDBOX_VERSION_ARGS = {
    # `version` includes Source rev, which matches the fleet-static pin
    # in bootstrap.sh. `--version` prints Cargo package version instead.
    "fleet": ("version",),
    "tailscale": ("--version",),
    "bws": ("--version",),
    "op": ("--version",),
    "restic": ("version",),
}


def sandbox_version_argv(name: str) -> list[str]:
    """Read-only version-probe argv for one sandbox binary."""
    return [shutil.which(name) or name, *SANDBOX_VERSION_ARGS[name]]


def sandbox_running_version(name: str, output: str | None) -> str:
    """Normalize a seat probe to the same value as its bootstrap pin."""
    if name == "fleet":
        match = re.search(r"^Source rev:\s*([0-9a-f]{7,40})\s*$", output or "", re.M)
        # bootstrap.sh pins the published release's seven-character tag;
        # Fleet embeds the full source SHA in release builds.
        return match.group(1)[:7] if match else "unreadable"
    return _version_of(output)


_VERSION_RE = re.compile(r"(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.]+)*)")

UPDATE_EXCEPTION_PROBES = {
    "claude": {
        "installed": ["claude", "--version"],
        "latest": {"kind": "npm-registry", "package": "@anthropic-ai/claude-code"},
        "update_channel": "vendor-self-update",
    },
    "codex": {
        "installed": ["codex", "--version"],
        "latest": {"kind": "npm-registry", "package": "@openai/codex"},
        "update_channel": "vendor-self-update",
    },
    "codebase-memory-mcp": {
        "installed": {"kind": "npm-cache-package", "package": "codebase-memory-mcp"},
        "latest": {"kind": "npm-registry", "package": "codebase-memory-mcp"},
        "update_channel": "npm-npx-cache",
    },
}


class Row:
    """One census row. Plain class: the test harness imports this file by path."""

    def __init__(
        self, plane, service, pinned, running, lag_s, state, overrides, held, reason=""
    ):
        self.plane, self.service = plane, service
        self.pinned, self.running, self.lag_s = pinned, running, lag_s
        self.state, self.overrides, self.held, self.reason = (
            state,
            overrides,
            held,
            reason,
        )

    def as_dict(self) -> dict:
        return {
            k: getattr(self, k)
            for k in (
                "plane",
                "service",
                "pinned",
                "running",
                "lag_s",
                "state",
                "overrides",
                "held",
                "reason",
            )
        }


def _run(argv: list[str], timeout_s: int = 30) -> str | None:
    """One read-only probe. Returns stdout or None when unavailable."""
    try:
        proc = subprocess.run(argv, capture_output=True, text=True, timeout=timeout_s)
    except (OSError, subprocess.SubprocessError):
        return None
    if proc.returncode != 0:
        return None
    return proc.stdout.strip()


def _version_of(text: str | None) -> str:
    """First version-shaped token; 'unreadable' when absent."""
    if not text:
        return "unreadable"
    match = _VERSION_RE.search(text)
    return match.group(1) if match else "unreadable"


def _pin_of(url: str) -> str:
    """A pin's version, or its release tag when the URL carries no semver."""
    version = _version_of(url)
    if version != "unreadable":
        return version
    tag = re.search(r"/releases/download/([^/]+)/", url)
    return tag.group(1) if tag else "unreadable"


def classify(
    *,
    pinned: str,
    running: str,
    lag_s: int | None,
    window_s: int,
    overrides: list,
    held: list,
) -> Row:
    """The one state decision (§4 vocabulary). Pure."""
    if pinned == "unreadable":
        state, reason = "drifted", "pin unreadable"
    elif running == "unreadable" or running == "":
        state, reason = "drifted", "running version unreadable"
    elif held or overrides:
        state, reason = "held", "held by override or held update"
    elif pinned == running:
        state, reason = "converged", ""
    elif lag_s is not None and lag_s <= window_s:
        state, reason = "pending", "behind inside the drift window"
    elif lag_s is None:
        state, reason = "drifted", "behind; lag unknown"
    else:
        state, reason = "drifted", "behind beyond the drift window"
    return Row("-", "-", pinned, running, lag_s, state, overrides, held, reason)


def evaluate(
    plane: str,
    service: str,
    pinned: str,
    running: str,
    lag_s: int | None,
    window_s: int,
    overrides: list,
    held: list,
) -> Row:
    row = classify(
        pinned=pinned,
        running=running,
        lag_s=lag_s,
        window_s=window_s,
        overrides=overrides,
        held=held,
    )
    row.plane, row.service = plane, service
    return row


# ---------------------------------------------------------------- pins


def laptop_pin(root: Path) -> str:
    """The laptop pin is the flake on main (§4): origin/main's commit."""
    return _run(["git", "-C", str(root), "rev-parse", "origin/main"]) or "unreadable"


def sandbox_pins(root: Path) -> dict[str, str]:
    """Read Fleet's pin from bootstrap and other binary pins from its TSV."""
    try:
        bootstrap = (root / "scripts" / "muse" / "bootstrap.sh").read_text()
    except OSError:
        return {}

    pinned: dict[str, str] = {}
    fleet_match = re.search(
        r'FLEET_URL="\$\{FLEET_URL:-([^}]+)\}"', bootstrap
    ) or re.search(r'FLEET_URL="([^"]+)"', bootstrap)
    if fleet_match:
        fleet_pin = re.search(
            r"/releases/download/fleet-static-([0-9a-f]{7,40})/",
            fleet_match.group(1),
        )
        if fleet_pin:
            pinned["fleet"] = fleet_pin.group(1)

    table_path = root / "scripts" / "muse" / "pinned-binaries.tsv"
    try:
        lines = [
            line
            for line in table_path.read_text().splitlines()
            if line.strip() and not line.startswith("#")
        ]
    except OSError:
        return pinned

    header = "binary\tversion\turl\tsha256\tformat\tversion_args"
    table_pins: dict[str, str] = {}
    valid = bool(lines) and lines[0] == header
    seen: set[str] = set()
    for line in lines[1:] if valid else ():
        fields = line.split("\t")
        if len(fields) != 6 or not all(fields) or fields[0] in seen:
            valid = False
            break
        name, version = fields[0], fields[1]
        seen.add(name)
        if name not in SANDBOX_BINARIES or version == "-":
            continue
        if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.+-]+)?", version):
            valid = False
            break
        table_pins[name] = version
    if valid:
        pinned.update(table_pins)
    return pinned


# ---------------------------------------------------------- collectors


def _lag_since(root: Path, rev: str, now: datetime) -> int | None:
    """Seconds between a commit's committer time and now; None when unknown."""
    ts = _run(["git", "-C", str(root), "log", "-1", "--format=%ct", rev])
    if not ts or not ts.isdigit():
        return None
    return max(0, int(now.timestamp()) - int(ts))


def _running_generation_age_s(now: datetime) -> int | None:
    """Age of the active system generation, in seconds.

    §4 lag age is the running side's lag. The pin commit's own age is
    main's activity, not the machine's staleness: a fresh commit used to
    reset the row to `pending` for a full window while the generation
    stayed days old. The activation time of `/run/current-system` is the
    read-only record of when the machine last converged.
    """
    try:
        activated = os.lstat(RUNNING_SYSTEM).st_mtime
    except OSError:
        return None
    return max(0, int(now.timestamp() - activated))


def collect_laptop(
    root: Path, now: datetime, window_s: int, fixture: dict | None = None
) -> list[Row]:
    """The laptop generation and vendor exceptions, all read-only."""
    observed = (fixture or {}).get("laptop")
    if isinstance(observed, dict):
        pin = observed.get("pinned", "unreadable")
        running = observed.get("running", "unreadable")
        lag = observed.get("lag_s")
    else:
        pin = laptop_pin(root)
        running = "unreadable"
        out = _run(["nixos-version", "--json"])
        if out:
            try:
                running = json.loads(out).get("configurationRevision") or "unreadable"
            except ValueError:
                pass
        lag = _running_generation_age_s(now) if running != "unreadable" else None
    rows = [
        evaluate(
            "laptop",
            LAPTOP_SERVICES[0],
            pin[:12],
            running[:12] if running != "unreadable" else running,
            lag,
            window_s,
            [],
            [],
        )
    ]
    rows.extend(collect_vendor_exceptions(root, fixture))
    return rows


def load_vendor_exceptions(root: Path) -> list[dict]:
    """Load U7 update exceptions, rejecting unowned or probe-contract drift."""
    path = root / "nixos" / "auto-update-exceptions.json"
    try:
        document = json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as e:
        raise ValueError(f"cannot read update exception manifest {path}: {e}") from e
    if not isinstance(document, dict) or document.get("schema_version") != 1:
        raise ValueError("update exception manifest must have schema_version 1")
    exceptions = document.get("exceptions")
    if not isinstance(exceptions, list):
        raise ValueError("update exception manifest must contain an exceptions array")
    seen: set[str] = set()
    for entry in exceptions:
        if not isinstance(entry, dict):
            raise ValueError("update exception entry must be an object")
        service = entry.get("service")
        if service not in UPDATE_EXCEPTION_PROBES or service in seen:
            raise ValueError(
                f"unsupported or duplicate update exception service: {service!r}"
            )
        seen.add(service)
        expected = UPDATE_EXCEPTION_PROBES[service]
        if (
            not isinstance(entry.get("owner"), str)
            or not entry["owner"].strip()
            or not isinstance(entry.get("reason"), str)
            or not entry["reason"].strip()
            or entry.get("update_channel") != expected["update_channel"]
            or entry.get("installed_probe") != expected["installed"]
            or entry.get("latest_probe") != expected["latest"]
            or entry.get("force_converge") is not False
            or not isinstance(entry.get("decision"), str)
            or not entry["decision"].startswith(
                "https://github.com/developing-today/code/issues/"
            )
        ):
            raise ValueError(
                f"update exception {service!r} is missing its owned, read-only probe contract"
            )
    return exceptions


def _npm_cache_package_version(
    package: str, cache_dir: Path | None = None
) -> str | None:
    """Read one unambiguous npx-cached package version without invoking npm."""
    if cache_dir is None:
        cache_dir = Path(os.environ.get("npm_config_cache", Path.home() / ".npm"))
    versions: set[str] = set()
    for node_modules in (cache_dir / "_npx").glob("*/node_modules"):
        manifest = node_modules / package / "package.json"
        try:
            document = json.loads(manifest.read_text())
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(document, dict) and document.get("name") == package:
            version = document.get("version")
            if isinstance(version, str) and version.strip():
                versions.add(version.strip())
    return versions.pop() if len(versions) == 1 else None


def _npm_latest(package: str) -> str | None:
    """Read the package's current release version without invoking npm or writing its cache."""
    url = "https://registry.npmjs.org/" + quote(package, safe="@/") + "/latest"
    try:
        with urlopen(url, timeout=15) as response:
            document = json.loads(response.read(256 * 1024))
    except (OSError, TimeoutError, json.JSONDecodeError):
        return None
    version = document.get("version") if isinstance(document, dict) else None
    return version if isinstance(version, str) else None


def _version_tuple(value: str) -> tuple[int, ...] | None:
    version = _version_of(value)
    if version == "unreadable":
        return None
    core = re.split(r"[-+]", version, maxsplit=1)[0]
    try:
        return tuple(int(part) for part in core.split("."))
    except ValueError:
        return None


def collect_vendor_exceptions(root: Path, fixture: dict | None = None) -> list[Row]:
    """Probe U7 vendor exceptions and report lag; this census never updates them."""
    exceptions = load_vendor_exceptions(root)
    fixture_versions = (fixture or {}).get("vendor_versions")
    fixture_mode = fixture is not None
    rows = []
    for entry in exceptions:
        service = entry["service"]
        if fixture_mode:
            observations = (
                fixture_versions.get(service, {})
                if isinstance(fixture_versions, dict)
                else {}
            )
            installed_text = (
                observations.get("installed")
                if isinstance(observations, dict)
                else None
            )
            latest_text = (
                observations.get("latest") if isinstance(observations, dict) else None
            )
        else:
            installed_probe = entry["installed_probe"]
            if (
                isinstance(installed_probe, dict)
                and installed_probe.get("kind") == "npm-cache-package"
            ):
                installed_text = _npm_cache_package_version(installed_probe["package"])
            else:
                installed_text = _run(installed_probe)
            latest_text = _npm_latest(entry["latest_probe"]["package"])
        running = _version_of(installed_text)
        latest = _version_of(latest_text)
        running_order = _version_tuple(running)
        latest_order = _version_tuple(latest)
        if running_order is None or latest_order is None:
            state = "drifted"
            status = "version probe unreadable"
        elif running_order < latest_order:
            state = "drifted"
            status = f"running version behind latest release {latest}"
        elif running_order > latest_order:
            state = "converged"
            status = f"running version {running} is ahead of the release index {latest}"
        else:
            state = "converged"
            status = f"running version matches latest release {latest}"
        reason = (
            f"{entry['update_channel']} exception owned by {entry['owner']}: "
            f"{status}; {entry['reason']} "
            "No forced convergence."
        )
        rows.append(
            Row("laptop", service, latest, running, None, state, [], [], reason)
        )
    return rows


def collect_sandbox(
    root: Path, window_s: int, fixture: dict | None = None
) -> list[Row]:
    """Seat binaries vs their bootstrap pins, or caller-supplied observations.

    A sandbox fixture maps each binary name to the same pinned/running/lag
    fields used by the laptop fixture, with optional overrides and held
    updates. Supplying any fixture selects fixture mode: missing sandbox
    observations stay visible as unreadable rows and no seat binaries are
    probed.
    """
    sandbox_fixture = (fixture or {}).get("sandbox")
    fixture_mode = fixture is not None
    if fixture_mode and not isinstance(sandbox_fixture, dict):
        sandbox_fixture = {}
    pinned = {} if fixture_mode else sandbox_pins(root)
    rows = []
    for name in SANDBOX_BINARIES:
        observation = sandbox_fixture.get(name) if fixture_mode else None
        if fixture_mode:
            if isinstance(observation, dict):
                pin = observation.get("pinned", "unreadable")
                running = observation.get("running", "unreadable")
                lag = observation.get("lag_s")
                overrides = observation.get("overrides", [])
                held = observation.get("held", [])
            else:
                pin, running, lag, overrides, held = (
                    "unreadable",
                    "unreadable",
                    None,
                    [],
                    [],
                )
        else:
            pin = pinned.get(name, "unreadable")
            running = sandbox_running_version(name, _run(sandbox_version_argv(name)))
            lag, overrides, held = None, [], []
        if not isinstance(pin, str) or not pin:
            pin = "unreadable"
        if not isinstance(running, str) or not running:
            running = "unreadable"
        if not isinstance(lag, int) or isinstance(lag, bool):
            lag = None
        if not isinstance(overrides, list):
            overrides = []
        if not isinstance(held, list):
            held = []
        rows.append(
            evaluate("sandbox", name, pin, running, lag, window_s, overrides, held)
        )
    return rows


def collect_cloudflare(
    root: Path, now: datetime, fixture: dict | None, window_s: int
) -> list[Row]:
    """Input is #14107's commit-age machinery; the census consumes it, never a second system.

    The snapshot is `{"main_rev": SHA, "workers": {name: deployed SHA}}`
    as #14107 records it. Without a snapshot the plane reports nothing
    rather than a guessed value.
    """
    if not fixture:
        return []
    pin = fixture.get("main_rev", "unreadable")
    rows = []
    for worker, running in sorted(fixture.get("workers", {}).items()):
        # A moving main pin must not reset an old deployment's drift window.
        # Measure each running revision independently; missing commit history
        # remains unknown (and therefore visible), never a fresh-pin estimate.
        lag = (
            _lag_since(root, running, now)
            if running != pin and running != "unreadable"
            else None
        )
        rows.append(evaluate("cloudflare", worker, pin, running, lag, window_s, [], []))
    return rows


# ------------------------------------------------------------- output


def summary(rows: list[Row]) -> dict:
    """Census summary. Silence means converged; anything else is the report."""
    counts = {s: sum(1 for r in rows if r.state == s) for s in STATES}
    needs_attention = [r.service for r in rows if r.state in ("held", "drifted")]
    return {
        "total": len(rows),
        "counts": counts,
        "silent": not needs_attention,
        "needs_you": needs_attention,
        "rows": [r.as_dict() for r in rows],
    }


def render_text(report: dict) -> str:
    lines = [
        f"census: {report['total']} rows "
        f"({', '.join(f'{k}={v}' for k, v in report['counts'].items())})"
    ]
    for row in report["rows"]:
        lag = "?" if row["lag_s"] is None else f"{row['lag_s']}s"
        line = (
            f"  {row['plane']}/{row['service']}: {row['state']} "
            f"pinned={row['pinned']} running={row['running']} lag={lag}"
        )
        if row["reason"]:
            line += f" ({row['reason']})"
        lines.append(line)
    if report["silent"]:
        lines.append("converged — nothing needs you")
    else:
        lines.append(f"needs you: {', '.join(report['needs_you'])}")
    return "\n".join(lines)


PLANES = ("laptop", "sandbox", "cloudflare")


def build(
    planes: list[str], root: Path, fixture: dict | None, now: datetime, window_s: int
) -> dict:
    rows: list[Row] = []
    if "laptop" in planes:
        rows += collect_laptop(root, now, window_s, fixture)
    if "sandbox" in planes:
        rows += collect_sandbox(root, window_s, fixture)
    if "cloudflare" in planes:
        rows += collect_cloudflare(
            root, now, (fixture or {}).get("cloudflare"), window_s
        )
    return summary(rows)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Drift census v1 (#14134 U1): pinned vs running, three planes, read-only.",
        allow_abbrev=False,
    )
    parser.add_argument(
        "--plane",
        action="append",
        choices=PLANES,
        help="plane to census (repeatable; default all three)",
    )
    parser.add_argument(
        "--fixture",
        type=Path,
        default=None,
        help="JSON observation snapshot (tests / offline)",
    )
    parser.add_argument("--format", choices=("json", "text"), default="text")
    parser.add_argument(
        "--root", type=Path, default=Path(__file__).resolve().parent.parent
    )
    parser.add_argument("--now", default=None, help="ISO-8601 instant (tests)")
    parser.add_argument("--window-s", type=int, default=DEFAULT_WINDOW_S)
    args = parser.parse_args(argv)

    fixture = None
    if args.fixture is not None:
        if not args.fixture.is_file():
            print(f"drift-census: fixture not found: {args.fixture}", file=sys.stderr)
            return 2
        fixture = json.loads(args.fixture.read_text())

    now = (
        datetime.fromisoformat(args.now).astimezone(timezone.utc)
        if args.now
        else datetime.now(timezone.utc)
    )
    report = build(args.plane or list(PLANES), args.root, fixture, now, args.window_s)
    print(
        json.dumps(report, indent=2, sort_keys=True)
        if args.format == "json"
        else render_text(report)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
