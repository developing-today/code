#!/usr/bin/env python3
"""Pull-based convergence planner/verifier for laptop and sandbox targets (#28199).

Reads `deploy/units.json` (filtering to `laptop-service` and `systemd-set`
targets), a verified release manifest JSON (tag, SHA, asset digest, artifact
URL), and a local installed-state JSON. Computes a deterministic convergence plan
using actions:

  - up-to-date              installed SHA & digest match verified release
  - pull-update             verified forward update ready to pull & verify
  - no-release              unit has no entry in the provided manifest
  - refuse-unverified-digest manifest missing/bad digest, unverified flag, or
                             tampered local artifact bytes during --apply
  - refuse-stale-sha        target SHA is older, diverged, or not provably a
                             descendant of installed SHA
  - refuse-dirty-target     installed target is marked dirty (never overwritten)

Operator script argument contract (#3352):
  Every option is declared below and parsed strictly (allow_abbrev=False,
  duplicate single-value options rejected, empty --opt= rejected, unknown flags
  and stray positionals rejected) before any subprocess, network fetch, or file
  write. Exit code 2 on any usage error. Dry-run is the default and honored on
  every code path; live mutation requires explicit --apply plus local SHA-256
  verification.

Exit codes:
  0  clean plan / apply succeeded (no refusals)
  1  runtime error during --apply (download / IO / apply-cmd failure)
  2  usage / argument error
  3  one or more targets refused (stale SHA, unverified digest, dirty target)
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from typing import Any, Callable
import urllib.parse
import urllib.request

PLAN_SCHEMA = "fleet-laptop-converge/v1"
TARGET_KINDS = ("laptop-service", "systemd-set")
SHA_RE = re.compile(r"^[0-9a-f]{40}$")
DIGEST_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
UNIT_ID_RE = re.compile(r"^[a-z0-9][a-z0-9._-]{0,62}$")
REFUSAL_ACTIONS = {
    "refuse-unverified-digest",
    "refuse-stale-sha",
    "refuse-dirty-target",
}
ALLOWED_URL_SCHEMES = {"https", "file"}


class StrictParser(argparse.ArgumentParser):
    """Fail-closed ArgumentParser exiting 2 with offending token named."""

    def error(self, message: str) -> None:  # type: ignore[override]
        sys.stderr.write(f"laptop_converge: usage error: {message}\n")
        raise SystemExit(2)


class SingleValueAction(argparse.Action):
    """Reject duplicate occurrences and empty values of single-value options."""

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        seen = getattr(namespace, "_seen_opts", set())
        if option_string in seen:
            parser.error(f"duplicate option: {option_string}")
        if not isinstance(values, str) or not values:
            parser.error(f"{option_string} requires a non-empty value")
        seen.add(option_string)
        setattr(namespace, "_seen_opts", seen)
        setattr(namespace, self.dest, values)


class UniqueFlagAction(argparse.Action):
    """Reject duplicate occurrences of boolean flags."""

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        seen = getattr(namespace, "_seen_opts", set())
        if option_string in seen:
            parser.error(f"duplicate option: {option_string}")
        seen.add(option_string)
        setattr(namespace, "_seen_opts", seen)
        setattr(namespace, self.dest, True)


class UnitListAction(argparse.Action):
    """Collect repeatable --unit values validated against unit id grammar."""

    def __call__(
        self,
        parser: argparse.ArgumentParser,
        namespace: argparse.Namespace,
        values: Any,
        option_string: str | None = None,
    ) -> None:
        if not isinstance(values, str) or not UNIT_ID_RE.match(values):
            parser.error(f"invalid --unit: {values!r}")
        current = list(getattr(namespace, self.dest, None) or [])
        if values in current:
            parser.error(f"duplicate --unit: {values}")
        current.append(values)
        setattr(namespace, self.dest, current)


@dataclass(frozen=True)
class UnitTarget:
    unit: str
    kind: str
    environment: str
    dest_class: str
    services_nix_target: str | None


@dataclass(frozen=True)
class PlanEntry:
    unit: str
    kind: str
    environment: str
    action: str
    reason: str
    target_tag: str | None
    target_sha: str | None
    target_digest: str | None
    artifact_url: str | None
    installed_tag: str | None
    installed_sha: str | None
    installed_digest: str | None
    applied: bool = False


def build_parser() -> StrictParser:
    parser = StrictParser(
        prog="laptop_converge.py",
        description="Deterministic pull-based convergence planner/verifier for laptop & sandbox units.",
        allow_abbrev=False,
    )
    parser.add_argument(
        "--units-json",
        action=SingleValueAction,
        default="deploy/units.json",
        help="Path to deploy/units.json registry (default: deploy/units.json)",
    )
    parser.add_argument(
        "--manifest",
        action=SingleValueAction,
        required=True,
        help="Path to verified release manifest JSON",
    )
    parser.add_argument(
        "--state",
        action=SingleValueAction,
        required=True,
        help="Path to local installed-state JSON",
    )
    parser.add_argument(
        "--kind",
        action=SingleValueAction,
        choices=("all", "laptop-service", "systemd-set"),
        default="all",
        help="Filter target unit kind (default: all)",
    )
    parser.add_argument(
        "--unit",
        dest="units",
        action=UnitListAction,
        default=[],
        help="Restrict to specific target unit id (repeatable)",
    )
    parser.add_argument(
        "--repo-dir",
        action=SingleValueAction,
        default=None,
        help="Optional git repo path for commit ancestry verification",
    )
    parser.add_argument(
        "--format",
        dest="output_format",
        action=SingleValueAction,
        choices=("json", "text"),
        default="json",
        help="Output format (default: json)",
    )
    parser.add_argument(
        "--out",
        action=SingleValueAction,
        default=None,
        help="Optional file path to write JSON plan/result",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--dry-run",
        action=UniqueFlagAction,
        nargs=0,
        default=False,
        help="Compute convergence plan without fetching or mutating (default)",
    )
    mode.add_argument(
        "--apply",
        action=UniqueFlagAction,
        nargs=0,
        default=False,
        help="Fetch, SHA-256 verify, and apply pull-update targets",
    )
    parser.add_argument(
        "--download-dir",
        action=SingleValueAction,
        default=None,
        help="Directory for downloaded artifacts (required with --apply unless --artifact-dir is set)",
    )
    parser.add_argument(
        "--artifact-dir",
        action=SingleValueAction,
        default=None,
        help="Optional directory with pre-downloaded artifacts to verify locally",
    )
    parser.add_argument(
        "--apply-cmd",
        action=SingleValueAction,
        default=None,
        help="Optional executable invoked per verified pull-update target during --apply",
    )
    return parser


def load_targets(
    units_json_path: Path,
    kind_filter: str = "all",
    unit_filter: list[str] | None = None,
) -> list[UnitTarget]:
    data = json.loads(units_json_path.read_text(encoding="utf-8"))
    raw_units = data.get("units")
    if not isinstance(raw_units, list):
        raise ValueError(f"{units_json_path}: 'units' must be a list")

    allowed_kinds = TARGET_KINDS if kind_filter == "all" else (kind_filter,)
    by_id: dict[str, UnitTarget] = {}
    for item in raw_units:
        if not isinstance(item, dict):
            continue
        kind = item.get("kind")
        if kind not in allowed_kinds:
            continue
        uid = item.get("id")
        if not isinstance(uid, str) or not uid:
            continue
        dest = item.get("destination") or {}
        by_id[uid] = UnitTarget(
            unit=uid,
            kind=kind,
            environment=str(dest.get("environment") or ""),
            dest_class=str(dest.get("class") or ""),
            services_nix_target=item.get("services_nix_target"),
        )

    if unit_filter:
        missing = [u for u in unit_filter if u not in by_id]
        if missing:
            raise ValueError(
                f"requested unit(s) not found among {list(allowed_kinds)} targets: {', '.join(missing)}"
            )
        selected = [by_id[u] for u in unit_filter]
    else:
        selected = list(by_id.values())

    return sorted(selected, key=lambda t: t.unit)


def normalize_manifest(raw: Any) -> dict[str, dict[str, Any]]:
    """Accept either {units: {id: entry}} or {units: [entry...]} or single-unit dict."""
    if not isinstance(raw, dict):
        raise ValueError("manifest JSON must be an object")
    units = raw.get("units")
    if isinstance(units, dict):
        out: dict[str, dict[str, Any]] = {}
        for k, v in units.items():
            if isinstance(v, dict):
                out[str(k)] = v
        return out
    if isinstance(units, list):
        out = {}
        for item in units:
            if isinstance(item, dict) and isinstance(item.get("unit"), str):
                out[item["unit"]] = item
        return out
    if isinstance(raw.get("unit"), str):
        return {raw["unit"]: raw}
    raise ValueError(
        "manifest JSON must contain 'units' mapping/list or single 'unit' field"
    )


def normalize_state(raw: Any) -> dict[str, dict[str, Any]]:
    if not isinstance(raw, dict):
        raise ValueError("state JSON must be an object")
    units = raw.get("units", raw)
    if not isinstance(units, dict):
        raise ValueError("state JSON 'units' must be an object")
    return {str(k): v for k, v in units.items() if isinstance(v, dict)}


def is_dirty_marker(value: str | None) -> bool:
    if not isinstance(value, str):
        return False
    return ".dirty" in value or value.endswith("-dirty") or "+dirty" in value


def is_valid_artifact_url(url: Any) -> bool:
    if not isinstance(url, str) or not url or any(ch.isspace() for ch in url):
        return False
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme not in ALLOWED_URL_SCHEMES:
        return False
    if parsed.scheme == "https" and not parsed.netloc:
        return False
    if parsed.scheme == "file" and not parsed.path:
        return False
    return True


def make_git_ancestry_fn(repo_dir: Path) -> Callable[[str, str], bool]:
    def is_ancestor(old_sha: str, new_sha: str) -> bool:
        proc = subprocess.run(
            [
                "git",
                "-C",
                str(repo_dir),
                "merge-base",
                "--is-ancestor",
                old_sha,
                new_sha,
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            check=False,
        )
        return proc.returncode == 0

    return is_ancestor


def compute_plan(
    targets: list[UnitTarget],
    manifest: dict[str, dict[str, Any]],
    state: dict[str, dict[str, Any]],
    ancestry_fn: Callable[[str, str], bool] | None = None,
) -> list[PlanEntry]:
    """Pure deterministic planner. Always sorts entries by unit id."""
    entries: list[PlanEntry] = []
    for target in sorted(targets, key=lambda t: t.unit):
        inst = state.get(target.unit) or {}
        inst_tag = inst.get("tag") if isinstance(inst.get("tag"), str) else None
        inst_sha = inst.get("sha") if isinstance(inst.get("sha"), str) else None
        inst_digest = (
            inst.get("asset_digest")
            if isinstance(inst.get("asset_digest"), str)
            else None
        )
        inst_dirty = bool(inst.get("dirty", False)) or is_dirty_marker(inst_tag)

        rel = manifest.get(target.unit)
        if rel is None:
            entries.append(
                PlanEntry(
                    unit=target.unit,
                    kind=target.kind,
                    environment=target.environment,
                    action="no-release",
                    reason="no verified release entry in manifest",
                    target_tag=None,
                    target_sha=None,
                    target_digest=None,
                    artifact_url=None,
                    installed_tag=inst_tag,
                    installed_sha=inst_sha,
                    installed_digest=inst_digest,
                )
            )
            continue

        t_tag = rel.get("tag") if isinstance(rel.get("tag"), str) else None
        t_sha = rel.get("sha") if isinstance(rel.get("sha"), str) else None
        t_digest = (
            rel.get("asset_digest")
            if isinstance(rel.get("asset_digest"), str)
            else None
        )
        t_url = (
            rel.get("artifact_url")
            if isinstance(rel.get("artifact_url"), str)
            else None
        )
        t_verified = rel.get("verified", True)
        ancestor_shas = rel.get("ancestor_shas")

        def mk(action: str, reason: str) -> PlanEntry:
            return PlanEntry(
                unit=target.unit,
                kind=target.kind,
                environment=target.environment,
                action=action,
                reason=reason,
                target_tag=t_tag,
                target_sha=t_sha,
                target_digest=t_digest,
                artifact_url=t_url,
                installed_tag=inst_tag,
                installed_sha=inst_sha,
                installed_digest=inst_digest,
            )

        # Fail closed on missing/invalid/unverified release metadata first.
        if t_verified is not True:
            entries.append(
                mk("refuse-unverified-digest", "manifest entry is not marked verified")
            )
            continue
        if not t_tag or is_dirty_marker(t_tag):
            entries.append(
                mk("refuse-unverified-digest", "manifest tag is missing or dirty")
            )
            continue
        if not t_sha or not SHA_RE.match(t_sha):
            entries.append(
                mk("refuse-unverified-digest", f"invalid target sha: {t_sha!r}")
            )
            continue
        if not t_digest or not DIGEST_RE.match(t_digest):
            entries.append(
                mk(
                    "refuse-unverified-digest",
                    f"invalid or missing asset_digest: {t_digest!r}",
                )
            )
            continue
        if not is_valid_artifact_url(t_url):
            entries.append(
                mk(
                    "refuse-unverified-digest",
                    f"invalid or unsupported artifact_url: {t_url!r}",
                )
            )
            continue

        # Never clobber a dirty local target.
        if inst_dirty:
            entries.append(
                mk(
                    "refuse-dirty-target",
                    "local installed target is dirty; refusing overwrite",
                )
            )
            continue

        # Idempotent match.
        if inst_sha == t_sha and inst_digest == t_digest:
            entries.append(
                mk("up-to-date", "installed sha and digest match verified release")
            )
            continue

        # Same SHA but different digest is suspicious -> refuse!
        if inst_sha == t_sha and inst_digest is not None and inst_digest != t_digest:
            entries.append(
                mk(
                    "refuse-unverified-digest",
                    f"same sha {t_sha} has conflicting digest (installed={inst_digest}, manifest={t_digest})",
                )
            )
            continue

        # Monotonic ancestry guard when an installed SHA is already recorded.
        if inst_sha is not None:
            if not SHA_RE.match(inst_sha):
                entries.append(
                    mk(
                        "refuse-dirty-target",
                        f"installed sha is malformed: {inst_sha!r}",
                    )
                )
                continue
            is_fwd = False
            if isinstance(ancestor_shas, list):
                is_fwd = inst_sha in ancestor_shas
            if not is_fwd and ancestry_fn is not None:
                is_fwd = ancestry_fn(inst_sha, t_sha)
            if not is_fwd:
                entries.append(
                    mk(
                        "refuse-stale-sha",
                        f"target sha {t_sha} is not proven to descend from installed sha {inst_sha}",
                    )
                )
                continue

        entries.append(
            mk(
                "pull-update",
                "fresh verified release"
                if inst_sha is None
                else f"verified forward update {inst_sha[:12]} -> {t_sha[:12]}",
            )
        )
    return entries


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(65536), b""):
            h.update(chunk)
    return f"sha256:{h.hexdigest()}"


def fetch_artifact_to(
    entry: PlanEntry,
    dest_dir: Path,
    artifact_dir: Path | None,
) -> Path:
    """Resolve artifact locally or download to a temp file inside dest_dir."""
    assert entry.artifact_url is not None
    parsed = urllib.parse.urlparse(entry.artifact_url)
    asset_basename = Path(parsed.path).name or f"{entry.unit}.artifact"
    dest_dir.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(
        prefix=f"{entry.unit}-", suffix=".tmp", dir=str(dest_dir)
    )
    os.close(fd)
    tmp_path = Path(tmp_name)
    try:
        if artifact_dir is not None:
            cand = artifact_dir / asset_basename
            if not cand.is_file():
                cand = artifact_dir / entry.unit
            if not cand.is_file():
                raise FileNotFoundError(
                    f"artifact not found in {artifact_dir} for unit '{entry.unit}'"
                )
            tmp_path.write_bytes(cand.read_bytes())
        elif parsed.scheme == "file":
            src = Path(urllib.request.url2pathname(parsed.path))
            tmp_path.write_bytes(src.read_bytes())
        else:
            with urllib.request.urlopen(entry.artifact_url, timeout=60) as resp:  # noqa: S310
                tmp_path.write_bytes(resp.read())
        return tmp_path
    except Exception:
        tmp_path.unlink(missing_ok=True)
        raise


def atomic_write_json(path: Path, data: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=f".{path.name}.", dir=str(path.parent))
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            json.dump(data, fh, indent=2, sort_keys=True)
            fh.write("\n")
        os.replace(tmp_name, path)
    except Exception:
        Path(tmp_name).unlink(missing_ok=True)
        raise


def apply_plan(
    entries: list[PlanEntry],
    state_raw: dict[str, Any],
    state_path: Path,
    download_dir: Path,
    artifact_dir: Path | None,
    apply_cmd: str | None,
) -> tuple[list[PlanEntry], bool, bool]:
    """Fetch, SHA-256 verify, and apply pull-update entries.

    Returns `(updated_entries, had_refusal, had_error)`.
    """
    updated: list[PlanEntry] = []
    had_refusal = False
    had_error = False
    state_units = state_raw.get("units")
    if not isinstance(state_units, dict):
        state_units = dict(state_raw)
        state_raw = {"units": state_units}

    state_changed = False
    for entry in entries:
        if entry.action != "pull-update":
            if entry.action in REFUSAL_ACTIONS:
                had_refusal = True
            updated.append(entry)
            continue

        tmp_art: Path | None = None
        try:
            tmp_art = fetch_artifact_to(entry, download_dir, artifact_dir)
            computed = sha256_file(tmp_art)
            if computed != entry.target_digest:
                tmp_art.unlink(missing_ok=True)
                had_refusal = True
                updated.append(
                    PlanEntry(
                        **{
                            **asdict(entry),
                            "action": "refuse-unverified-digest",
                            "reason": f"downloaded SHA-256 {computed} != manifest {entry.target_digest}",
                            "applied": False,
                        }
                    )
                )
                continue

            if apply_cmd is not None:
                proc = subprocess.run(
                    [
                        apply_cmd,
                        "--unit",
                        entry.unit,
                        "--tag",
                        entry.target_tag or "",
                        "--sha",
                        entry.target_sha or "",
                        "--digest",
                        computed,
                        "--artifact",
                        str(tmp_art),
                    ],
                    check=False,
                )
                if proc.returncode != 0:
                    had_error = True
                    updated.append(
                        PlanEntry(
                            **{
                                **asdict(entry),
                                "action": "apply-failed",
                                "reason": f"apply-cmd exited {proc.returncode}",
                                "applied": False,
                            }
                        )
                    )
                    tmp_art.unlink(missing_ok=True)
                    continue

            final_path = download_dir / f"{entry.unit}-{entry.target_sha[:12]}"
            os.replace(tmp_art, final_path)
            tmp_art = None
            state_units[entry.unit] = {
                "tag": entry.target_tag,
                "sha": entry.target_sha,
                "asset_digest": computed,
                "dirty": False,
                "artifact_path": str(final_path),
            }
            state_changed = True
            updated.append(PlanEntry(**{**asdict(entry), "applied": True}))
        except Exception as exc:
            if tmp_art is not None:
                tmp_art.unlink(missing_ok=True)
            had_error = True
            updated.append(
                PlanEntry(
                    **{
                        **asdict(entry),
                        "action": "apply-failed",
                        "reason": str(exc),
                        "applied": False,
                    }
                )
            )

    if state_changed:
        atomic_write_json(state_path, state_raw)
    return updated, had_refusal, had_error


def summarize(entries: list[PlanEntry]) -> dict[str, int]:
    counts: dict[str, int] = {}
    for e in entries:
        counts[e.action] = counts.get(e.action, 0) + 1
    return dict(sorted(counts.items()))


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    # Extra strict checks before any side effect.
    units_path = Path(args.units_json)
    manifest_path = Path(args.manifest)
    state_path = Path(args.state)
    if not units_path.is_file():
        parser.error(f"--units-json not found: {units_path}")
    if not manifest_path.is_file():
        parser.error(f"--manifest not found: {manifest_path}")
    if not state_path.is_file():
        parser.error(f"--state not found: {state_path}")
    if args.apply and not args.download_dir:
        parser.error("--apply requires --download-dir")
    if args.artifact_dir and not Path(args.artifact_dir).is_dir():
        parser.error(f"--artifact-dir is not a directory: {args.artifact_dir}")
    if args.repo_dir and not Path(args.repo_dir).is_dir():
        parser.error(f"--repo-dir is not a directory: {args.repo_dir}")
    if args.apply_cmd and (
        not Path(args.apply_cmd).is_file() or not os.access(args.apply_cmd, os.X_OK)
    ):
        parser.error(f"--apply-cmd is not an executable regular file: {args.apply_cmd}")

    try:
        targets = load_targets(
            units_path, kind_filter=args.kind, unit_filter=args.units or None
        )
        manifest = normalize_manifest(
            json.loads(manifest_path.read_text(encoding="utf-8"))
        )
        state_raw = json.loads(state_path.read_text(encoding="utf-8"))
        state = normalize_state(state_raw)
    except ValueError as exc:
        parser.error(str(exc))

    ancestry_fn = make_git_ancestry_fn(Path(args.repo_dir)) if args.repo_dir else None
    entries = compute_plan(targets, manifest, state, ancestry_fn=ancestry_fn)

    had_refusal = any(e.action in REFUSAL_ACTIONS for e in entries)
    had_error = False
    mode = "dry-run"
    if args.apply:
        mode = "apply"
        entries, had_refusal, had_error = apply_plan(
            entries=entries,
            state_raw=state_raw,
            state_path=state_path,
            download_dir=Path(args.download_dir),
            artifact_dir=Path(args.artifact_dir) if args.artifact_dir else None,
            apply_cmd=args.apply_cmd,
        )

    result = {
        "schema": PLAN_SCHEMA,
        "mode": mode,
        "ok": not had_refusal and not had_error,
        "summary": summarize(entries),
        "target_count": len(entries),
        "targets": [asdict(e) for e in entries],
    }

    if args.out:
        atomic_write_json(Path(args.out), result)

    if args.output_format == "json":
        print(json.dumps(result, indent=2))
    else:
        for e in entries:
            print(f"{e.unit} ({e.kind}): {e.action} - {e.reason}")

    if had_error:
        return 1
    if had_refusal:
        return 3
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
