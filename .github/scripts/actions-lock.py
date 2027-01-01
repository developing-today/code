#!/usr/bin/env python3
"""Manage and verify the GitHub Actions SHA lockfile (.github/actions-lock.json).

Operator script argument contract (#3352):
  Every argument is declared below and parsed strictly with allow_abbrev=False
  before any subprocess, network request, or file write runs. Unknown flags,
  stray positional arguments, missing option values, and incompatible flag
  combinations exit with status 2 naming the offending argument.

Usage:
  actions-lock.py --check [--root DIR] [--lock FILE] [--allow-file PATH ...] [--json]
  actions-lock.py --write [--root DIR] [--lock FILE] [--dry-run] [--json]
  actions-lock.py --update [--root DIR] [--lock FILE] [--only OWNER/REPO ...] [--dry-run] [--json]

Modes (exactly one required):
  --check   Verify every third-party `uses:` across .github/workflows/*.{yml,yaml}
            and .github/actions/*/action.{yml,yaml} is SHA-pinned and matches the
            lockfile. Offline and read-only.
  --write   Regenerate the lockfile from current repository SHA pins without
            network access. Preserves existing tag/resolved_at metadata for
            unchanged SHAs and prunes resolved pending_pins entries.
  --update  Query the GitHub API (via `gh api`, or HTTPS with GITHUB_TOKEN /
            GH_TOKEN when `gh` is unavailable) for each tracked action's latest
            release tag, dereference annotated tags to commit SHAs, and update
            both the lockfile and matching SHA-pinned `uses:` lines.

Safety & exclusions:
  - Local actions (`./`), internal reusable workflows (`developing-today/`,
    `dezren39/`), `docker://` image refs, and actions listed in
    `excluded_actions` (default: `dtolnay/rust-toolchain`, whose tag is a Rust
    toolchain version) are excluded from lockfile enforcement.
  - `pending_pins` entries temporarily exempt named (file, action) pairs whose
    floating pin is being resolved in a separate PR. Once the file is pinned to
    the locked SHA, `--check` passes and `--write`/`--update` prune the entry.
  - `--dry-run` is honored on every write code path in `--write` and `--update`.
  - Tokens read from GITHUB_TOKEN / GH_TOKEN are never printed or logged.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
from typing import Any, Callable
import urllib.error
import urllib.parse
import urllib.request

SCHEMA_VERSION = 1
DEFAULT_EXCLUDED_ACTIONS = ["dtolnay/rust-toolchain"]
DEFAULT_EXCLUDED_PREFIXES = ["./", "developing-today/", "dezren39/", "docker://"]

SHA_RE = re.compile(r"^[0-9a-f]{40}$")
REPO_RE = re.compile(r"^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$")
USES_LINE_RE = re.compile(
    r"^(?P<prefix>\s*(?:-\s*)?uses:\s*)"
    r"(?P<quote>['\"]?)"
    r"(?P<spec>[^'\"\s#]+)"
    r"(?P=quote)"
    r"(?P<suffix>\s*(?:#.*)?)$"
)
NEWLINE_RE = re.compile(r"(\r?\n)$")


@dataclass(frozen=True)
class UsesOccurrence:
    rel_path: str
    line_no: int
    spec: str
    action: str  # normalized owner/repo
    full_path: str  # owner/repo or owner/repo/subpath
    ref: str
    is_sha: bool
    comment: str


@dataclass(frozen=True)
class CheckResult:
    ok: bool
    files_scanned: int
    locked_actions: int
    pinned_uses: int
    pending_uses: int
    allowed_floating_uses: int
    errors: list[str]
    warnings: list[str]
    notes: list[str]


def utc_now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def default_root() -> Path:
    return Path(__file__).resolve().parents[2]


def _validate_non_empty_option(
    parser: argparse.ArgumentParser, flag: str, value: str
) -> str:
    if not value or value.startswith("-") or "\n" in value or "\r" in value:
        parser.error(f"invalid value for {flag}: {value!r}")
    return value


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="actions-lock.py",
        description="Manage and verify .github/actions-lock.json",
        allow_abbrev=False,
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check", action="store_true", help="verify workflow pins match lockfile"
    )
    mode.add_argument(
        "--write", action="store_true", help="write lockfile from repo state (offline)"
    )
    mode.add_argument(
        "--update",
        action="store_true",
        help="update lockfile and workflows from GitHub API",
    )

    parser.add_argument(
        "--root",
        metavar="DIR",
        default=None,
        help="repository root directory (default: inferred from script path)",
    )
    parser.add_argument(
        "--lock",
        metavar="FILE",
        default=None,
        help="lockfile path (default: <root>/.github/actions-lock.json)",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="report changes without writing files (--write / --update only)",
    )
    parser.add_argument(
        "--allow-file",
        action="append",
        default=[],
        metavar="PATH",
        help="temporarily allow floating refs in this repo-relative file (--check only, repeatable)",
    )
    parser.add_argument(
        "--only",
        action="append",
        default=[],
        metavar="OWNER/REPO",
        help="restrict --update to specific action(s) (repeatable)",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="emit JSON output to stdout",
    )

    args = parser.parse_args(argv)

    if args.root is not None:
        raw_root = _validate_non_empty_option(parser, "--root", args.root)
        root = Path(raw_root).resolve()
        if not root.is_dir():
            parser.error(f"--root directory does not exist: {raw_root!r}")
    else:
        root = default_root()
    args.root = root

    if args.lock is not None:
        raw_lock = _validate_non_empty_option(parser, "--lock", args.lock)
        lock_path = Path(raw_lock)
        if not lock_path.is_absolute():
            lock_path = (root / lock_path).resolve()
    else:
        lock_path = root / ".github" / "actions-lock.json"
    args.lock = lock_path

    if args.check and args.dry_run:
        parser.error("--dry-run cannot be combined with --check")
    if args.allow_file and not args.check:
        parser.error("--allow-file is only valid with --check")
    if args.only and not args.update:
        parser.error("--only is only valid with --update")

    normalized_allow: list[str] = []
    for raw in args.allow_file:
        val = _validate_non_empty_option(parser, "--allow-file", raw)
        norm = val.replace("\\", "/")
        while norm.startswith("./"):
            norm = norm[2:]
        normalized_allow.append(norm)
    args.allow_file = normalized_allow

    normalized_only: list[str] = []
    for raw in args.only:
        val = _validate_non_empty_option(parser, "--only", raw)
        if not REPO_RE.match(val):
            parser.error(
                f"invalid action repository for --only: {val!r} (expected owner/repo)"
            )
        normalized_only.append(val)
    args.only = normalized_only

    return args


def discover_yaml_files(root: Path) -> list[Path]:
    files: list[Path] = []
    wf_dir = root / ".github" / "workflows"
    if wf_dir.is_dir():
        for ext in ("*.yml", "*.yaml"):
            files.extend(p for p in wf_dir.glob(ext) if p.is_file())
    act_dir = root / ".github" / "actions"
    if act_dir.is_dir():
        for name in ("action.yml", "action.yaml"):
            files.extend(p for p in act_dir.glob(f"*/{name}") if p.is_file())
    return sorted(set(files))


def parse_uses_spec(spec: str) -> tuple[str, str, str] | None:
    """Return (owner/repo, full_path, ref) or None if spec has no @ref."""
    if "@" not in spec:
        return None
    full_path, ref = spec.rsplit("@", 1)
    if not full_path or not ref:
        return None
    parts = full_path.split("/")
    if len(parts) < 2:
        return None
    action = f"{parts[0]}/{parts[1]}"
    return action, full_path, ref


def is_excluded(
    spec: str,
    action: str,
    excluded_prefixes: list[str],
    excluded_actions: set[str],
) -> bool:
    for prefix in excluded_prefixes:
        if spec.startswith(prefix):
            return True
    return action in excluded_actions


def scan_uses(
    root: Path,
    excluded_prefixes: list[str] | None = None,
    excluded_actions: list[str] | None = None,
) -> tuple[list[Path], list[UsesOccurrence]]:
    prefixes = list(
        DEFAULT_EXCLUDED_PREFIXES if excluded_prefixes is None else excluded_prefixes
    )
    if "docker://" not in prefixes:
        prefixes.append("docker://")
    excluded = set(
        DEFAULT_EXCLUDED_ACTIONS if excluded_actions is None else excluded_actions
    )

    files = discover_yaml_files(root)
    occurrences: list[UsesOccurrence] = []
    for path in files:
        rel_path = path.relative_to(root).as_posix()
        text = path.read_text(encoding="utf-8")
        for line_no, raw_line in enumerate(text.splitlines(), start=1):
            stripped = raw_line.lstrip()
            if stripped.startswith("#"):
                continue
            m = USES_LINE_RE.match(raw_line)
            if not m:
                continue
            spec = m.group("spec")
            parsed = parse_uses_spec(spec)
            if parsed is None:
                continue
            action, full_path, ref = parsed
            if is_excluded(spec, action, prefixes, excluded):
                continue
            suffix = m.group("suffix") or ""
            comment = ""
            if "#" in suffix:
                comment = suffix.split("#", 1)[1].strip()
            occurrences.append(
                UsesOccurrence(
                    rel_path=rel_path,
                    line_no=line_no,
                    spec=spec,
                    action=action,
                    full_path=full_path,
                    ref=ref,
                    is_sha=bool(SHA_RE.match(ref)),
                    comment=comment,
                )
            )
    return files, occurrences


def load_lockfile(lock_path: Path) -> dict[str, Any]:
    if not lock_path.is_file():
        raise ValueError(f"lockfile does not exist: {lock_path}")
    try:
        data = json.loads(lock_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise ValueError(f"lockfile is invalid JSON ({lock_path}): {exc}") from exc
    if not isinstance(data, dict):
        raise ValueError("lockfile root must be a JSON object")
    if data.get("schema_version") != SCHEMA_VERSION:
        raise ValueError(
            f"unsupported schema_version {data.get('schema_version')!r}; expected {SCHEMA_VERSION}"
        )
    actions = data.get("actions")
    if not isinstance(actions, dict):
        raise ValueError("lockfile 'actions' must be a JSON object")
    for name, entry in actions.items():
        if not isinstance(name, str) or not REPO_RE.match(name):
            raise ValueError(f"invalid action key in lockfile: {name!r}")
        if not isinstance(entry, dict):
            raise ValueError(f"lockfile entry for {name!r} must be a JSON object")
        sha = entry.get("sha")
        if not isinstance(sha, str) or not SHA_RE.match(sha):
            raise ValueError(f"lockfile entry for {name!r} has invalid sha: {sha!r}")
    return data


def pending_pin_lookup(lock_data: dict[str, Any]) -> dict[tuple[str, str], str]:
    lookup: dict[tuple[str, str], str] = {}
    raw = lock_data.get("pending_pins", [])
    if not isinstance(raw, list):
        return lookup
    for item in raw:
        if not isinstance(item, dict):
            continue
        rel_file = item.get("file")
        reason = str(item.get("reason", "")).strip()
        acts = item.get("actions", [])
        if isinstance(rel_file, str) and isinstance(acts, list):
            for act in acts:
                if isinstance(act, str):
                    lookup[(rel_file, act)] = reason
    return lookup


def check_lock(
    root: Path,
    lock_path: Path,
    allow_files: list[str] | None = None,
) -> CheckResult:
    allow_set = set(allow_files or [])
    errors: list[str] = []
    warnings: list[str] = []
    notes: list[str] = []

    try:
        lock_data = load_lockfile(lock_path)
    except ValueError as exc:
        return CheckResult(
            ok=False,
            files_scanned=0,
            locked_actions=0,
            pinned_uses=0,
            pending_uses=0,
            allowed_floating_uses=0,
            errors=[str(exc)],
            warnings=[],
            notes=[],
        )

    excluded_prefixes = lock_data.get("excluded_prefixes", DEFAULT_EXCLUDED_PREFIXES)
    excluded_actions = lock_data.get("excluded_actions", DEFAULT_EXCLUDED_ACTIONS)
    actions = lock_data["actions"]
    pending = pending_pin_lookup(lock_data)
    pending_seen: set[tuple[str, str]] = set()

    files, occurrences = scan_uses(
        root,
        excluded_prefixes=excluded_prefixes,
        excluded_actions=excluded_actions,
    )

    pinned_uses = 0
    pending_uses = 0
    allowed_floating_uses = 0

    for occ in occurrences:
        key = (occ.rel_path, occ.action)
        if not occ.is_sha:
            if key in pending:
                pending_seen.add(key)
                pending_uses += 1
                reason = pending[key]
                suffix = f" ({reason})" if reason else ""
                warnings.append(
                    f"pending pin: {occ.rel_path}:{occ.line_no}: {occ.spec}{suffix}"
                )
            elif occ.rel_path in allow_set:
                allowed_floating_uses += 1
                warnings.append(
                    f"allowed floating ref: {occ.rel_path}:{occ.line_no}: {occ.spec}"
                )
            else:
                errors.append(
                    f"unpinned action: {occ.rel_path}:{occ.line_no}: {occ.spec} "
                    f"(pin to a 40-char commit SHA)"
                )
            continue

        pinned_uses += 1
        entry = actions.get(occ.action)
        if entry is None:
            errors.append(
                f"missing lock entry: {occ.rel_path}:{occ.line_no}: {occ.action}@{occ.ref} "
                f"(run `actions-lock.py --write`)"
            )
            continue
        locked_sha = entry["sha"]
        if occ.ref != locked_sha:
            errors.append(
                f"sha mismatch: {occ.rel_path}:{occ.line_no}: {occ.action}@{occ.ref} "
                f"does not match lockfile {locked_sha}"
            )

    for key in sorted(set(pending) - pending_seen):
        notes.append(
            f"resolved pending pin can be removed from lockfile: {key[0]} ({key[1]})"
        )

    return CheckResult(
        ok=len(errors) == 0,
        files_scanned=len(files),
        locked_actions=len(actions),
        pinned_uses=pinned_uses,
        pending_uses=pending_uses,
        allowed_floating_uses=allowed_floating_uses,
        errors=errors,
        warnings=warnings,
        notes=notes,
    )


def format_lock_json(data: dict[str, Any]) -> str:
    return json.dumps(data, indent=2, sort_keys=False) + "\n"


def _prune_pending_pins(
    pending_raw: list[dict[str, Any]],
    floating_pairs: set[tuple[str, str]],
) -> list[dict[str, Any]]:
    kept: list[dict[str, Any]] = []
    for item in pending_raw:
        if not isinstance(item, dict):
            continue
        rel_file = item.get("file")
        acts = item.get("actions", [])
        if not isinstance(rel_file, str) or not isinstance(acts, list):
            continue
        remaining = sorted(
            a for a in acts if isinstance(a, str) and (rel_file, a) in floating_pairs
        )
        if remaining:
            entry = dict(item)
            entry["actions"] = remaining
            kept.append(entry)
    return kept


def write_lock(
    root: Path,
    lock_path: Path,
    dry_run: bool = False,
) -> tuple[bool, dict[str, Any], list[str]]:
    existing: dict[str, Any] = {}
    if lock_path.is_file():
        existing = load_lockfile(lock_path)

    excluded_prefixes = list(
        existing.get("excluded_prefixes", DEFAULT_EXCLUDED_PREFIXES)
    )
    excluded_actions = list(existing.get("excluded_actions", DEFAULT_EXCLUDED_ACTIONS))
    existing_actions: dict[str, Any] = existing.get("actions", {})
    existing_pending_raw = existing.get("pending_pins", [])
    pending_map = pending_pin_lookup(existing)

    _, occurrences = scan_uses(
        root,
        excluded_prefixes=excluded_prefixes,
        excluded_actions=excluded_actions,
    )

    errors: list[str] = []
    shas_by_action: dict[str, set[str]] = {}
    counts_by_action: dict[str, int] = {}
    comments_by_action: dict[str, set[str]] = {}
    floating_pairs: set[tuple[str, str]] = set()

    for occ in occurrences:
        if not occ.is_sha:
            if (occ.rel_path, occ.action) in pending_map:
                floating_pairs.add((occ.rel_path, occ.action))
                continue
            errors.append(
                f"cannot write lockfile with unpinned action: "
                f"{occ.rel_path}:{occ.line_no}: {occ.spec}"
            )
            continue
        shas_by_action.setdefault(occ.action, set()).add(occ.ref)
        counts_by_action[occ.action] = counts_by_action.get(occ.action, 0) + 1
        if occ.comment:
            comments_by_action.setdefault(occ.action, set()).add(occ.comment)

    for action, sha_set in sorted(shas_by_action.items()):
        if len(sha_set) > 1:
            errors.append(
                f"multiple SHAs pinned for {action}: {', '.join(sorted(sha_set))}"
            )

    if errors:
        return False, {}, errors

    now = utc_now_iso()
    actions_out: dict[str, Any] = {}
    all_actions = sorted(set(shas_by_action) | {a for _, a in floating_pairs})
    for action in all_actions:
        prev = existing_actions.get(action, {})
        if action in shas_by_action:
            sha = next(iter(shas_by_action[action]))
            uses_count = counts_by_action[action]
        elif (
            isinstance(prev, dict)
            and isinstance(prev.get("sha"), str)
            and SHA_RE.match(prev["sha"])
        ):
            sha = prev["sha"]
            uses_count = 0
        else:
            errors.append(f"pending action {action} has no existing locked SHA")
            continue

        if isinstance(prev, dict) and prev.get("sha") == sha and prev.get("tag"):
            tag = str(prev["tag"])
            resolved_at = str(prev.get("resolved_at") or now)
        else:
            comments = sorted(comments_by_action.get(action, set()))
            tag = comments[-1] if comments else ""
            resolved_at = now

        actions_out[action] = {
            "sha": sha,
            "tag": tag,
            "resolved_at": resolved_at,
            "uses_count": uses_count,
        }

    if errors:
        return False, {}, errors

    pruned_pending = _prune_pending_pins(existing_pending_raw, floating_pairs)
    lock_out: dict[str, Any] = {
        "schema_version": SCHEMA_VERSION,
        "updated_at": now,
        "excluded_actions": excluded_actions,
        "excluded_prefixes": excluded_prefixes,
    }
    if pruned_pending:
        lock_out["pending_pins"] = pruned_pending
    lock_out["actions"] = actions_out

    if not dry_run:
        lock_path.parent.mkdir(parents=True, exist_ok=True)
        lock_path.write_text(format_lock_json(lock_out), encoding="utf-8")

    return True, lock_out, []


def github_api_get(endpoint: str) -> Any:
    """GET a GitHub REST endpoint using `gh api` when available, else HTTPS."""
    gh = shutil.which("gh")
    if gh is not None:
        proc = subprocess.run(
            [gh, "api", endpoint],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            raise RuntimeError(f"gh api {endpoint} failed: {proc.stderr.strip()}")
        return json.loads(proc.stdout)

    url = f"https://api.github.com/{endpoint.lstrip('/')}"
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": "developing-today-actions-lock/1",
    }
    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(url, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            return json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        raise RuntimeError(f"GitHub API {endpoint} returned HTTP {exc.code}") from exc


def resolve_latest_release(
    action: str,
    api_get: Callable[[str], Any] = github_api_get,
) -> tuple[str, str]:
    """Resolve an action's latest release tag (or latest tag) to (tag, commit_sha)."""
    tag: str | None = None
    try:
        rel = api_get(f"repos/{action}/releases/latest")
        if (
            isinstance(rel, dict)
            and isinstance(rel.get("tag_name"), str)
            and rel["tag_name"]
        ):
            tag = rel["tag_name"]
    except RuntimeError:
        tag = None

    if not tag:
        tags = api_get(f"repos/{action}/tags?per_page=1")
        if isinstance(tags, list) and tags and isinstance(tags[0], dict):
            name = tags[0].get("name")
            if isinstance(name, str) and name:
                tag = name
    if not tag:
        raise RuntimeError(f"could not determine latest release or tag for {action}")

    encoded_tag = urllib.parse.quote(tag, safe="")
    ref_data = api_get(f"repos/{action}/git/ref/tags/{encoded_tag}")
    obj = ref_data.get("object") if isinstance(ref_data, dict) else None
    if not isinstance(obj, dict):
        raise RuntimeError(f"unexpected tag ref payload for {action}@{tag}")

    obj_type = obj.get("type")
    obj_sha = obj.get("sha")
    if not isinstance(obj_sha, str) or not SHA_RE.match(obj_sha):
        raise RuntimeError(f"invalid tag object sha for {action}@{tag}: {obj_sha!r}")

    if obj_type == "tag":
        tag_obj = api_get(f"repos/{action}/git/tags/{obj_sha}")
        commit_obj = tag_obj.get("object") if isinstance(tag_obj, dict) else None
        commit_sha = commit_obj.get("sha") if isinstance(commit_obj, dict) else None
        if not isinstance(commit_sha, str) or not SHA_RE.match(commit_sha):
            raise RuntimeError(f"invalid annotated tag target sha for {action}@{tag}")
        return tag, commit_sha
    if obj_type == "commit":
        return tag, obj_sha
    raise RuntimeError(
        f"unsupported git ref object type {obj_type!r} for {action}@{tag}"
    )


def rewrite_workflow_pins(
    root: Path,
    updates: dict[str, tuple[str, str]],
    excluded_prefixes: list[str],
    excluded_actions: list[str],
    dry_run: bool = False,
) -> tuple[int, int]:
    """Update SHA-pinned uses: lines for actions in `updates` ({action: (sha, tag)}).

    Returns (files_changed, lines_changed).
    """
    if not updates:
        return 0, 0
    prefixes = list(excluded_prefixes)
    if "docker://" not in prefixes:
        prefixes.append("docker://")
    excluded = set(excluded_actions)

    files_changed = 0
    lines_changed = 0

    for path in discover_yaml_files(root):
        raw_text = path.read_text(encoding="utf-8")
        new_lines: list[str] = []
        changed_here = False
        for line in raw_text.splitlines(keepends=True):
            nl_match = NEWLINE_RE.search(line)
            newline = nl_match.group(1) if nl_match else ""
            body = line[: -len(newline)] if newline else line
            if body.lstrip().startswith("#"):
                new_lines.append(line)
                continue
            m = USES_LINE_RE.match(body)
            if not m:
                new_lines.append(line)
                continue
            spec = m.group("spec")
            parsed = parse_uses_spec(spec)
            if parsed is None:
                new_lines.append(line)
                continue
            action, full_path, ref = parsed
            if is_excluded(spec, action, prefixes, excluded):
                new_lines.append(line)
                continue
            if action not in updates or not SHA_RE.match(ref):
                new_lines.append(line)
                continue
            new_sha, new_tag = updates[action]
            quote = m.group("quote")
            comment_part = f" # {new_tag}" if new_tag else ""
            new_body = (
                f"{m.group('prefix')}{quote}{full_path}@{new_sha}{quote}{comment_part}"
            )
            if new_body != body:
                changed_here = True
                lines_changed += 1
            new_lines.append(new_body + newline)

        if changed_here:
            files_changed += 1
            if not dry_run:
                path.write_text("".join(new_lines), encoding="utf-8")

    return files_changed, lines_changed


def update_lock(
    root: Path,
    lock_path: Path,
    only: list[str] | None = None,
    dry_run: bool = False,
    api_get: Callable[[str], Any] = github_api_get,
) -> dict[str, Any]:
    lock_data = load_lockfile(lock_path)
    original_lock_json = format_lock_json(lock_data)
    excluded_prefixes = list(
        lock_data.get("excluded_prefixes", DEFAULT_EXCLUDED_PREFIXES)
    )
    excluded_actions = list(lock_data.get("excluded_actions", DEFAULT_EXCLUDED_ACTIONS))
    actions = lock_data["actions"]

    targets = sorted(only) if only else sorted(actions.keys())
    unknown = [t for t in targets if t not in actions]
    if unknown:
        raise ValueError(f"action(s) not present in lockfile: {', '.join(unknown)}")

    now = utc_now_iso()
    changes: list[dict[str, str]] = []
    sha_or_tag_updates: dict[str, tuple[str, str]] = {}

    for action in targets:
        prev = actions[action]
        old_sha = prev["sha"]
        old_tag = str(prev.get("tag", ""))
        new_tag, new_sha = resolve_latest_release(action, api_get=api_get)
        if new_sha != old_sha or new_tag != old_tag:
            changes.append(
                {
                    "action": action,
                    "old_sha": old_sha,
                    "old_tag": old_tag,
                    "new_sha": new_sha,
                    "new_tag": new_tag,
                }
            )
            sha_or_tag_updates[action] = (new_sha, new_tag)
            actions[action] = {
                "sha": new_sha,
                "tag": new_tag,
                "resolved_at": now,
                "uses_count": prev.get("uses_count", 0),
            }

    files_changed, lines_changed = rewrite_workflow_pins(
        root,
        sha_or_tag_updates,
        excluded_prefixes=excluded_prefixes,
        excluded_actions=excluded_actions,
        dry_run=dry_run,
    )

    # Refresh uses_count and prune resolved pending_pins based on repo state.
    _, occurrences = scan_uses(
        root,
        excluded_prefixes=excluded_prefixes,
        excluded_actions=excluded_actions,
    )
    lock_metadata_changed = False
    if not dry_run:
        counts: dict[str, int] = {}
        floating_pairs: set[tuple[str, str]] = set()
        pending_map = pending_pin_lookup(lock_data)
        for occ in occurrences:
            if occ.is_sha:
                counts[occ.action] = counts.get(occ.action, 0) + 1
            elif (occ.rel_path, occ.action) in pending_map:
                floating_pairs.add((occ.rel_path, occ.action))
        for action, entry in actions.items():
            entry["uses_count"] = counts.get(action, 0)
        if "pending_pins" in lock_data:
            pruned = _prune_pending_pins(lock_data["pending_pins"], floating_pairs)
            if pruned:
                lock_data["pending_pins"] = pruned
            else:
                lock_data.pop("pending_pins", None)
        lock_metadata_changed = format_lock_json(lock_data) != original_lock_json

    if (changes or lock_metadata_changed) and not dry_run:
        lock_data["updated_at"] = now
        lock_path.write_text(format_lock_json(lock_data), encoding="utf-8")

    return {
        "changed": bool(changes or lines_changed or lock_metadata_changed),
        "dry_run": dry_run,
        "checked_actions": len(targets),
        "updated_actions": changes,
        "files_changed": files_changed,
        "lines_changed": lines_changed,
    }


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)

    if args.check:
        res = check_lock(args.root, args.lock, allow_files=args.allow_file)
        if args.json:
            print(
                json.dumps(
                    {
                        "ok": res.ok,
                        "files_scanned": res.files_scanned,
                        "locked_actions": res.locked_actions,
                        "pinned_uses": res.pinned_uses,
                        "pending_uses": res.pending_uses,
                        "allowed_floating_uses": res.allowed_floating_uses,
                        "errors": res.errors,
                        "warnings": res.warnings,
                        "notes": res.notes,
                    },
                    indent=2,
                )
            )
        else:
            for msg in res.warnings:
                print(f"actions-lock: WARN: {msg}", file=sys.stderr)
            for msg in res.notes:
                print(f"actions-lock: NOTE: {msg}", file=sys.stderr)
            for msg in res.errors:
                print(f"actions-lock: ERROR: {msg}", file=sys.stderr)
            if res.ok:
                print(
                    f"actions-lock: OK ({res.files_scanned} files scanned, "
                    f"{res.locked_actions} locked actions, {res.pinned_uses} pinned uses, "
                    f"{res.pending_uses} pending pin(s))"
                )
            else:
                print(
                    f"actions-lock: FAILED ({len(res.errors)} error(s))",
                    file=sys.stderr,
                )
        return 0 if res.ok else 1

    if args.write:
        ok, data, errors = write_lock(args.root, args.lock, dry_run=args.dry_run)
        if not ok:
            if args.json:
                print(json.dumps({"ok": False, "errors": errors}, indent=2))
            else:
                for msg in errors:
                    print(f"actions-lock: ERROR: {msg}", file=sys.stderr)
            return 1
        if args.json:
            print(
                json.dumps(
                    {
                        "ok": True,
                        "dry_run": args.dry_run,
                        "lock_path": str(args.lock),
                        "locked_actions": len(data["actions"]),
                    },
                    indent=2,
                )
            )
        else:
            verb = "would write" if args.dry_run else "wrote"
            print(
                f"actions-lock: {verb} {args.lock} "
                f"({len(data['actions'])} locked actions)"
            )
        return 0

    try:
        summary = update_lock(
            args.root,
            args.lock,
            only=args.only or None,
            dry_run=args.dry_run,
        )
    except (ValueError, RuntimeError) as exc:
        if args.json:
            print(json.dumps({"ok": False, "error": str(exc)}, indent=2))
        else:
            print(f"actions-lock: ERROR: {exc}", file=sys.stderr)
        return 1

    if args.json:
        print(json.dumps({"ok": True, **summary}, indent=2))
    else:
        verb = "would update" if args.dry_run else "updated"
        if summary["changed"]:
            print(
                f"actions-lock: {verb} {len(summary['updated_actions'])} action(s) "
                f"across {summary['files_changed']} file(s) "
                f"({summary['lines_changed']} line(s))"
            )
            for item in summary["updated_actions"]:
                print(
                    f"  - {item['action']}: {item['old_tag'] or item['old_sha']} "
                    f"({item['old_sha'][:12]}) -> {item['new_tag']} ({item['new_sha'][:12]})"
                )
        else:
            print(
                f"actions-lock: up to date ({summary['checked_actions']} action(s) checked)"
            )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
