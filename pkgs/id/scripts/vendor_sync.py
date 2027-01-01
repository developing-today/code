#!/usr/bin/env python3
"""Automated vendor mirroring, cartridge auto-discovery, and zero-loss sync pipeline.

Argument contract (#3352):
  Every argument is declared and parsed strictly with allow_abbrev=False
  before any subprocess, network, or file I/O. Unknown flags, stray
  positionals, empty option values, or missing/conflicting mode flags
  exit with code 2.

Usage:
  vendor_sync.py --check [--source <id>] [--sources-file <path>] [--lock-file <path>] [--json]
  vendor_sync.py --sync [--dry-run] [--source <id>] [--sources-file <path>] [--lock-file <path>] [--json]
  vendor_sync.py --mirror [--dry-run] [--source <id>] [--sources-file <path>] [--lock-file <path>] [--json]

Exit codes:
  0 - All checks / syncs / mirrors succeeded with zero regressions or license violations.
  1 - Policy or regression failure (forbidden SPDX, disagreement/unknown license state,
      lost cartridge ID, missing source, or unpinned/mismatched commit SHA).
  2 - CLI usage error (#3352), file I/O error, or GitHub API/network error.
"""

from __future__ import annotations

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
from datetime import datetime, timezone
from email.utils import parsedate_to_datetime
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
from typing import Any, Callable
from urllib.error import HTTPError, URLError
from urllib.parse import quote, unquote
from urllib.request import Request, urlopen

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parents[2]
DEFAULT_SOURCES_FILE = SCRIPT_DIR / "vendor_sources.json"
DEFAULT_LOCK_FILE = SCRIPT_DIR / "vendor_lock.json"

SOURCES_SCHEMA = "id.vendor-sources/v1"
LOCK_SCHEMA = "id.vendor-lock/v1"

SHA256_RE = re.compile(r"^[0-9a-f]{64}$")
CARTRIDGE_ID_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*/[a-z0-9]+(?:-[a-z0-9]+)*$")
KEBAB_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
SAFE_ID_RE = re.compile(r"^[A-Za-z0-9._-]+$")
GH_IDENT_RE = re.compile(r"^[A-Za-z0-9._-]+$")
GH_BRANCH_RE = re.compile(r"^[A-Za-z0-9._/-]+$")

APPROVED_CHIP8_VERDICTS = frozenset(
    {
        "ALLOW_BASE_CHIP8",
        "ALLOW_AFTER_31680_SCHIP",
        "ALLOW_AFTER_31680_XOCHIP",
    }
)
CHIP8_PLATFORM_TO_SYSTEM = {
    "chip8": "chip8",
    "schip": "superchip",
    "xochip": "xochip",
}

GENERIC_FILENAMES = frozenset(
    {
        "rom.bin",
        "output.rom",
        "output.ulx",
        "cart.p8",
        "game.p8",
        "cart.c",
        "main.zig",
        "main.c",
        "main.rs",
        "make.sh",
        "makefile",
        "cmakelists.txt",
        # Round 5 additions (0 regressions across all 759 locked IDs):
        "pxt.json",
        "main.ts",
        "main.py",
        "game.py",
        "game.tic",
        "game.lk12",
        "main.p8",
        "main.asm",
        "story.ulx",
        "story.ni",
        "make.bat",
        "cart.wasm",
        "build.zig",
        "cargo.toml",
    }
)

# Generic filenames whose stem is omitted when a non-generic parent directory
# already identifies the cartridge. Note: cart.c / main.zig intentionally stay
# excluded so existing locked IDs microw8/c-cart and microw8/zig-main never drift.
OMIT_STEM_GENERIC_FILENAMES = frozenset(
    {
        "rom.bin",
        "output.rom",
        "output.ulx",
        "cart.p8",
        "game.p8",
        "pxt.json",
        "main.ts",
        "main.py",
        "game.py",
        "game.tic",
        "game.lk12",
        "main.p8",
        "main.asm",
        "story.ulx",
        "story.ni",
        "make.bat",
        "cart.wasm",
        "build.zig",
        "cargo.toml",
    }
)

# Note: "demo" and singular "game" are intentionally omitted because sgdk locks
# genesis/demo-bad-apple, genesis/demo-starfield-donut, and genesis/game-*.
GENERIC_PARENT_DIRS = frozenset(
    {
        "sample",
        "examples",
        "out",
        "release",
        "bin",
        "src",
        "dist",
        "build",
        "roms",
        "rom",
        "carts",
        "cart",
        "games",
        "stories",
        "tests",
        "testdata",
        "fixtures",
        "web",
        "releases",
    }
)

# Leading container dirs stripped in project-dir mode.
# "games" is intentionally excluded (gba-butano & vircon32-console-software lock */games-*).
PROJECT_DIR_LEADING_CONTAINERS = frozenset(
    {
        "examples",
        "samples",
        "sample",
        "demos",
        "snes-examples",
        "tests",
        "fixtures",
        "build",
    }
)

# Only tests/fixtures strip consecutively (e.g. tests/fixtures/<game>/pxt.json);
# examples/demos/* and examples/games/* stay single-stripped to preserve psn00bsdk & snes-opensnes.
PROJECT_DIR_REPEATABLE_CONTAINERS = frozenset({"tests", "fixtures"})

FORK_CREATE_DELAY_SECONDS = 3.0
GH_API_MAX_RETRIES = 4
GH_API_BASE_BACKOFF_SECONDS = 2.0
GH_API_MAX_BACKOFF_SECONDS = 60.0
_RETRY_AFTER_RE = re.compile(r"retry-after\s*[:=]\s*([^\r\n;]+)", re.IGNORECASE)
_RETRY_AFTER_NUM_RE = re.compile(r"^\d+(?:\.\d+)?$")
_HTTP_429_RE = re.compile(r"\bhttp\s+429\b|\bstatus\s*[:=]\s*429\b", re.IGNORECASE)

_REPO_EXT_SUFFIX_RE = re.compile(
    r"\.(?:rom|ulx|p8|tic|nes|gb|gbc|gba|zzt|ch8|wasm|uw8|v32|lk12|nx|com|sfc|smc|md|bin|exe|z64|mkcd)$",
    re.IGNORECASE,
)


def _load_check_licenses() -> Any:
    path = SCRIPT_DIR / "check_licenses.py"
    spec = importlib.util.spec_from_file_location("check_licenses", path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Failed to load check_licenses.py from {path}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


CHECK_LICENSES = _load_check_licenses()
PolicyError = CHECK_LICENSES.PolicyError
COMMIT_SHA40_RE = CHECK_LICENSES.COMMIT_SHA40_RE
SHIPPABLE_LICENSE_STATES = CHECK_LICENSES.SHIPPABLE_LICENSE_STATES
parse_spdx_expression = CHECK_LICENSES.parse_spdx_expression
classify_license_state = CHECK_LICENSES.classify_license_state
validate_commit_pinned_url = CHECK_LICENSES.validate_commit_pinned_url


class SyncNetworkError(RuntimeError):
    """Raised when a GitHub API or raw content request fails."""


def _to_kebab_slug(raw: str) -> str:
    """Convert an arbitrary identifier or filename into strict lowercase kebab-case."""
    s = re.sub(r"([a-z0-9])([A-Z])", r"\1-\2", raw)
    s = re.sub(r"[^a-zA-Z0-9]+", "-", s).strip("-").lower()
    s = re.sub(r"-{2,}", "-", s)
    return s or "item"


def _humanize_title(raw: str) -> str:
    """Convert a slug or filename stem into a readable title."""
    s = re.sub(r"^[0-9]{2}_", "", raw)
    s = re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", s)
    s = re.sub(r"[_-]+", " ", s).strip()
    return s if s else raw


def _glob_to_regex(pattern: str) -> re.Pattern[str]:
    """Compile a POSIX glob pattern supporting **, *, ?, and [...] character classes."""
    i = 0
    n = len(pattern)
    out: list[str] = ["^"]
    while i < n:
        ch = pattern[i]
        if ch == "*":
            if i + 1 < n and pattern[i + 1] == "*":
                if i + 2 < n and pattern[i + 2] == "/":
                    out.append("(?:.+/)?")
                    i += 3
                else:
                    out.append(".*")
                    i += 2
            else:
                out.append("[^/]*")
                i += 1
        elif ch == "?":
            out.append("[^/]")
            i += 1
        elif ch == "[":
            j = i + 1
            if j < n and pattern[j] in ("!", "^"):
                j += 1
            if j < n and pattern[j] == "]":
                j += 1
            while j < n and pattern[j] != "]":
                j += 1
            if j >= n:
                out.append(re.escape(ch))
                i += 1
            else:
                cls = pattern[i + 1 : j]
                if cls.startswith("!"):
                    cls = "^" + cls[1:]
                out.append(f"[{cls}]")
                i = j + 1
        else:
            out.append(re.escape(ch))
            i += 1
    out.append("$")
    return re.compile("".join(out))


def match_glob(path: str, pattern: str) -> bool:
    return bool(_glob_to_regex(pattern).match(path))


def _matches_any(path: str, patterns: list[str]) -> bool:
    return any(match_glob(path, pat) for pat in patterns)


def _extract_json_metadata(path: str, data: bytes) -> dict[str, str]:
    """Best-effort JSON metadata extraction for MakeCode Arcade pxt.json and .mkcd bundles."""
    p = Path(path)
    name_lower = p.name.lower()
    ext = p.suffix.lower()
    if name_lower != "pxt.json" and ext != ".mkcd":
        return {}
    if not data or len(data) > 524_288:
        return {}
    if ext == ".mkcd" and not data.lstrip().startswith(b"{"):
        return {}
    try:
        obj = json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError):
        return {}
    if not isinstance(obj, dict):
        return {}

    def _clean_str(val: Any, *, max_len: int = 240) -> str | None:
        if not isinstance(val, str):
            return None
        collapsed = re.sub(r"\s+", " ", val).strip()
        if not collapsed:
            return None
        return collapsed[:max_len]

    meta: dict[str, str] = {}
    if name_lower == "pxt.json":
        raw_name = _clean_str(obj.get("name"))
        if raw_name and raw_name.lower() == "untitled":
            raw_name = None
        raw_desc = _clean_str(obj.get("description"))
        raw_author = _clean_str(obj.get("author"))
        title = raw_name or raw_desc
        if title:
            meta["title"] = title
        if raw_desc:
            meta["description"] = raw_desc
        if raw_author:
            meta["author"] = raw_author
    else:
        raw_title = _clean_str(obj.get("title")) or _clean_str(obj.get("name"))
        raw_desc = _clean_str(obj.get("description"))
        raw_author = _clean_str(obj.get("author"))
        if raw_title:
            meta["title"] = raw_title
        if raw_desc:
            meta["description"] = raw_desc
        if raw_author:
            meta["author"] = raw_author
    return meta


def _extract_text_metadata(path: str, data: bytes) -> tuple[str | None, str | None]:
    """Best-effort title & author extraction from cartridge source headers or JSON manifests."""
    p = Path(path)
    name_lower = p.name.lower()
    ext = p.suffix.lower()

    if name_lower == "pxt.json" or ext == ".mkcd":
        json_meta = _extract_json_metadata(path, data)
        if name_lower == "pxt.json":
            return json_meta.get("title"), json_meta.get("author")
        if json_meta.get("title") or json_meta.get("author"):
            return json_meta.get("title"), json_meta.get("author")

    if ext not in (
        ".lua",
        ".fnl",
        ".fth",
        ".py",
        ".nx",
        ".wat",
        ".c",
        ".zig",
        ".p8",
        ".tal",
        ".asm",
        ".s",
        ".6502",
        ".8o",
        ".mkcd",
        ".ts",
        ".inf",
        ".ni",
        ".bas",
    ):
        return None, None
    try:
        head = data[:2048].decode("utf-8", errors="ignore")
    except Exception:
        return None, None
    title: str | None = None
    author: str | None = None
    for line in head.splitlines()[:25]:
        stripped = line.strip()
        m_title = re.match(r"^(?:--|#|//|;;?|')\s*title:\s*(.+)$", stripped, re.IGNORECASE)
        if m_title and not title:
            title = m_title.group(1).strip()
        m_author = re.match(r"^(?:--|#|//|;;?|')\s*author:\s*(.+)$", stripped, re.IGNORECASE)
        if m_author and not author:
            author = m_author.group(1).strip()
    return title, author


def _slug_from_repo_name(repo_name: str) -> str:
    return _to_kebab_slug(_REPO_EXT_SUFFIX_RE.sub("", repo_name))


def _derive_slug_from_path(path: str, mode: str, repo_name: str | None = None) -> str:
    """Derive a clean kebab-case cartridge slug from a repo-relative path."""
    p = Path(path)
    parts = list(p.parts)
    name_lower = p.name.lower()

    if mode == "project-dir":
        if p.suffix.lower() == ".v32":
            return _to_kebab_slug(p.stem)
        # Strip filename (Make.sh, Make.bat, Makefile, CMakeLists.txt, pxt.json)
        # and leading category container.
        dir_parts = parts[:-1]
        if dir_parts and dir_parts[0].lower() in PROJECT_DIR_LEADING_CONTAINERS:
            stripped = dir_parts[0].lower()
            dir_parts = dir_parts[1:]
            if stripped in PROJECT_DIR_REPEATABLE_CONTAINERS:
                while dir_parts and dir_parts[0].lower() in PROJECT_DIR_REPEATABLE_CONTAINERS:
                    dir_parts = dir_parts[1:]
        if not dir_parts and repo_name:
            return _slug_from_repo_name(repo_name)
        return _to_kebab_slug("-".join(dir_parts))

    if name_lower in GENERIC_FILENAMES:
        dir_parts = [
            seg
            for seg in parts[:-1]
            if seg.lower() not in GENERIC_PARENT_DIRS
        ]
        if not dir_parts and repo_name:
            return _slug_from_repo_name(repo_name)
        if name_lower not in OMIT_STEM_GENERIC_FILENAMES:
            dir_parts.append(p.stem)
        return _to_kebab_slug("-".join(dir_parts))

    return _to_kebab_slug(p.stem)


def _blob_url(owner: str, repo: str, sha: str, path: str) -> str:
    quoted = quote(path, safe="/")
    return f"https://github.com/{owner}/{repo}/blob/{sha}/{quoted}"


def _tree_url(owner: str, repo: str, sha: str) -> str:
    return f"https://github.com/{owner}/{repo}/tree/{sha}"


def _parse_retry_after(text: str) -> float | None:
    m = _RETRY_AFTER_RE.search(text or "")
    if not m:
        return None
    raw_val = m.group(1).strip()
    if not raw_val:
        return None
    if _RETRY_AFTER_NUM_RE.fullmatch(raw_val):
        try:
            val = float(raw_val)
        except ValueError:
            return None
        if val <= 0:
            return None
        return min(val, GH_API_MAX_BACKOFF_SECONDS)
    try:
        dt = parsedate_to_datetime(raw_val)
    except (TypeError, ValueError):
        return None
    if dt is None:
        return None
    if dt.tzinfo is None:
        dt = dt.replace(tzinfo=timezone.utc)
    delta = (dt - datetime.now(timezone.utc)).total_seconds()
    if delta <= 0:
        return None
    return min(delta, GH_API_MAX_BACKOFF_SECONDS)


def _is_rate_limit_error(stderr: str) -> bool:
    low = (stderr or "").lower()
    if _HTTP_429_RE.search(low) or "too many requests" in low:
        return True
    return any(
        sig in low
        for sig in (
            "was submitted too quickly",
            "secondary rate limit",
            "api rate limit",
            "abuse detection",
            "retry-after",
        )
    )


def _atomic_write_json(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path: str | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8",
            dir=path.parent,
            prefix=f".{path.name}.",
            suffix=".tmp",
            delete=False,
        ) as fh:
            tmp_path = fh.name
            fh.write(json.dumps(payload, indent=2) + "\n")
            fh.flush()
            os.fsync(fh.fileno())
        os.replace(tmp_path, path)
    except BaseException:
        if tmp_path is not None:
            try:
                os.unlink(tmp_path)
            except OSError:
                pass
        raise


def _gh_api_json(
    endpoint: str,
    *,
    method: str = "GET",
    fields: dict[str, Any] | None = None,
    allow_404: bool = False,
    max_retries: int = GH_API_MAX_RETRIES,
) -> Any:
    """Call GitHub REST API via the authenticated `gh` CLI with 403/429 backoff."""
    cmd = ["gh", "api", endpoint]
    if method != "GET":
        cmd.extend(["-X", method])
    if fields:
        for k, v in fields.items():
            if isinstance(v, bool):
                cmd.extend(["-F", f"{k}={'true' if v else 'false'}"])
            else:
                cmd.extend(["-f", f"{k}={v}"])
    for attempt in range(max(0, max_retries) + 1):
        proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if proc.returncode == 0:
            if not proc.stdout.strip():
                return {}
            try:
                return json.loads(proc.stdout)
            except json.JSONDecodeError as exc:
                raise SyncNetworkError(
                    f"gh api {endpoint} returned invalid JSON: {exc}"
                ) from exc
        if allow_404 and ("404" in proc.stderr or "Not Found" in proc.stderr):
            return None
        if _is_rate_limit_error(proc.stderr) and attempt < max_retries:
            retry_after = _parse_retry_after(proc.stderr)
            delay = (
                retry_after
                if retry_after is not None
                else min(
                    GH_API_MAX_BACKOFF_SECONDS,
                    GH_API_BASE_BACKOFF_SECONDS * (2**attempt),
                )
            )
            time.sleep(delay)
            continue
        raise SyncNetworkError(
            f"gh api {method} {endpoint} failed (exit {proc.returncode}): {proc.stderr.strip()}"
        )
    raise SyncNetworkError(f"gh api {method} {endpoint} exhausted retries")


def fetch_raw_github_bytes(owner: str, repo: str, sha: str, path: str) -> bytes:
    """Fetch exact file bytes at a pinned 40-char commit SHA from raw.githubusercontent.com."""
    quoted = quote(path, safe="/")
    url = f"https://raw.githubusercontent.com/{owner}/{repo}/{sha}/{quoted}"
    req = Request(url, headers={"User-Agent": "developing-today-vendor-sync/1.0"})
    last_err: Exception | None = None
    for attempt in range(3):
        try:
            with urlopen(req, timeout=30) as resp:
                return resp.read()
        except (HTTPError, URLError, TimeoutError, OSError) as exc:
            last_err = exc
            if attempt < 2:
                time.sleep(0.5 * (attempt + 1))
    raise SyncNetworkError(f"Failed fetching {url}: {last_err}")


def discover_cartridges(
    source: dict[str, Any],
    tree_paths: list[str],
    upstream_sha: str,
    vendor_sha: str,
    vendor_org: str,
    fetch_bytes_fn: Callable[[str], bytes],
    *,
    repo_root: Path = REPO_ROOT,
    max_workers: int = 8,
) -> list[dict[str, Any]]:
    """Auto-discover cartridges for a source without manual per-cartridge registration."""
    discovery = source.get("discovery")
    if not discovery or source.get("kind") != "cartridge":
        return []

    mode = discovery.get("mode")
    if mode not in ("manifest-json", "glob", "project-dir"):
        raise PolicyError(f"source {source['id']!r}: unsupported discovery.mode {mode!r}")

    owner = source["upstreamOwner"]
    repo = source["upstreamRepo"]
    vendor_repo = source["vendorRepo"]
    default_spdx = source["declaredSpdx"]
    source_system_id = source["systemId"]

    if mode == "manifest-json":
        inv_rel = discovery.get("inventoryPath")
        if inv_rel:
            if not _is_safe_rel_path(inv_rel):
                raise PolicyError(
                    f"source {source['id']!r}: inventoryPath {inv_rel!r} must be a safe relative POSIX path"
                )
            resolved_root = repo_root.resolve()
            inv_path = (resolved_root / inv_rel).resolve()
            try:
                inv_path.relative_to(resolved_root)
            except ValueError as exc:
                raise PolicyError(
                    f"source {source['id']!r}: inventoryPath {inv_rel!r} escapes repo root"
                ) from exc
            inv_data = json.loads(inv_path.read_text(encoding="utf-8"))
            approved = [
                e for e in inv_data.get("entries", []) if e.get("verdict") in APPROVED_CHIP8_VERDICTS
            ]
            local_roms_dir = (inv_path.parent / "roms").resolve()
            try:
                local_roms_dir.relative_to(resolved_root)
            except ValueError as exc:
                raise PolicyError(
                    f"source {source['id']!r}: local roms dir escapes repo root"
                ) from exc
            items: list[dict[str, Any]] = []

            def _resolve_inv_entry(entry: dict[str, Any]) -> dict[str, Any]:
                eid = entry.get("id")
                if not isinstance(eid, str) or not SAFE_ID_RE.fullmatch(eid) or eid in (".", ".."):
                    raise PolicyError(
                        f"source {source['id']!r}: unsafe cartridge entry id {eid!r}"
                    )
                rel_rom = f"roms/{eid}.ch8"
                sys_id = CHIP8_PLATFORM_TO_SYSTEM.get(entry.get("platform", "chip8"), source_system_id)
                slug = _to_kebab_slug(eid)
                cart_id = f"{sys_id}/{slug}"
                local_file = (local_roms_dir / f"{eid}.ch8").resolve()
                try:
                    local_file.relative_to(local_roms_dir)
                except ValueError as exc:
                    raise PolicyError(
                        f"source {source['id']!r}: local ROM path for {eid!r} escapes roms dir"
                    ) from exc
                expected_sha = entry.get("sha256", "")
                if local_file.is_file():
                    raw = local_file.read_bytes()
                    digest = hashlib.sha256(raw).hexdigest()
                else:
                    raw = fetch_bytes_fn(rel_rom)
                    digest = hashlib.sha256(raw).hexdigest()
                if expected_sha and digest != expected_sha:
                    raise PolicyError(
                        f"source {source['id']!r}: SHA-256 mismatch for {rel_rom} "
                        f"(expected {expected_sha}, got {digest})"
                    )
                spdx = entry.get("spdx") or default_spdx
                parse_spdx_expression(spdx)
                return {
                    "cartridgeId": cart_id,
                    "path": rel_rom,
                    "title": entry.get("title") or _humanize_title(eid),
                    "author": entry.get("creator") or owner,
                    "spdx": spdx,
                    "licenseState": "declared",
                    "sha256": digest,
                    "upstreamUrl": _blob_url(owner, repo, upstream_sha, rel_rom),
                    "vendorUrl": _blob_url(vendor_org, vendor_repo, vendor_sha, rel_rom),
                }

            with ThreadPoolExecutor(max_workers=max_workers) as pool:
                futures = [pool.submit(_resolve_inv_entry, e) for e in approved]
                for fut in as_completed(futures):
                    items.append(fut.result())
            items.sort(key=lambda c: c["cartridgeId"])
            return items

        # Generic manifest-json (no local inventoryPath)
        manifest_path = discovery.get("manifestPath", "programs.json")
        if not _is_safe_rel_path(manifest_path):
            raise PolicyError(
                f"source {source['id']!r}: manifestPath {manifest_path!r} must be a safe relative POSIX path"
            )
        manifest_raw = json.loads(fetch_bytes_fn(manifest_path).decode("utf-8"))
        if not isinstance(manifest_raw, (dict, list)):
            raise PolicyError(
                f"source {source['id']!r}: manifest {manifest_path!r} must be a JSON object or array, "
                f"got {type(manifest_raw).__name__}"
            )
        entries_iter = (
            list(manifest_raw.items())
            if isinstance(manifest_raw, dict)
            else [(str(i), v) for i, v in enumerate(manifest_raw)]
        )
        items = []
        seen_manifest_ids: dict[str, str] = {}
        for key, meta in entries_iter:
            if not isinstance(meta, dict):
                continue
            rel_path = meta.get("path") or f"roms/{key}.ch8"
            if not _is_safe_rel_path(rel_path) or rel_path not in tree_paths:
                continue
            spdx = meta.get("spdx") or default_spdx
            parse_spdx_expression(spdx)
            raw = fetch_bytes_fn(rel_path)
            digest = hashlib.sha256(raw).hexdigest()
            slug = _to_kebab_slug(key)
            cid = f"{source_system_id}/{slug}"
            if cid in seen_manifest_ids:
                raise PolicyError(
                    f"source {source['id']!r}: duplicate cartridgeId {cid!r} in manifest-json for "
                    f"{seen_manifest_ids[cid]!r} and {rel_path!r}"
                )
            seen_manifest_ids[cid] = rel_path
            authors = meta.get("authors")
            author = ", ".join(authors) if isinstance(authors, list) and authors else (meta.get("author") or owner)
            items.append(
                {
                    "cartridgeId": cid,
                    "path": rel_path,
                    "title": meta.get("title") or _humanize_title(key),
                    "author": str(author),
                    "spdx": spdx,
                    "licenseState": "declared",
                    "sha256": digest,
                    "upstreamUrl": _blob_url(owner, repo, upstream_sha, rel_path),
                    "vendorUrl": _blob_url(vendor_org, vendor_repo, vendor_sha, rel_path),
                }
            )
        items.sort(key=lambda c: c["cartridgeId"])
        return items

    # glob or project-dir
    includes = list(discovery.get("includePatterns") or [])
    excludes = list(discovery.get("excludePatterns") or [])
    matched = sorted(
        p
        for p in tree_paths
        if _matches_any(p, includes) and not _matches_any(p, excludes)
    )

    # Compute slugs and disambiguate any collisions using parent directory segments.
    raw_slugs: dict[str, list[str]] = {}
    for path in matched:
        slug = _derive_slug_from_path(path, mode, repo_name=repo)
        raw_slugs.setdefault(slug, []).append(path)

    path_to_slug: dict[str, str] = {}
    for slug, paths in raw_slugs.items():
        if len(paths) == 1:
            path_to_slug[paths[0]] = slug
        else:
            for path in paths:
                p = Path(path)
                disambig = _to_kebab_slug("-".join(p.parts[:-1] + (p.stem,)))
                if p.suffix:
                    # Include extension if same stem exists in multiple languages (e.g. bunny.lua vs bunny.fth)
                    same_stem = [x for x in paths if Path(x).with_suffix("") == p.with_suffix("")]
                    if len(same_stem) > 1:
                        disambig = _to_kebab_slug(f"{disambig}-{p.suffix.lstrip('.')}")
                path_to_slug[path] = disambig

    # Verify uniqueness after disambiguation
    seen_slugs: dict[str, str] = {}
    for path, slug in path_to_slug.items():
        if slug in seen_slugs:
            raise PolicyError(
                f"source {source['id']!r}: duplicate cartridge slug {slug!r} for "
                f"{seen_slugs[slug]!r} and {path!r}"
            )
        seen_slugs[slug] = path

    def _build_entry(path: str) -> dict[str, Any]:
        raw = fetch_bytes_fn(path)
        digest = hashlib.sha256(raw).hexdigest()
        slug = path_to_slug[path]
        extracted_title, extracted_author = _extract_text_metadata(path, raw)
        p_obj = Path(path)
        if p_obj.name.lower() in GENERIC_FILENAMES:
            parent_name = p_obj.parent.name
            default_title = (
                _humanize_title(parent_name)
                if parent_name and parent_name.lower() not in GENERIC_PARENT_DIRS
                else _humanize_title(slug)
            )
        else:
            default_title = _humanize_title(p_obj.stem)
        return {
            "cartridgeId": f"{source_system_id}/{slug}",
            "path": path,
            "title": extracted_title or default_title,
            "author": extracted_author or owner,
            "spdx": default_spdx,
            "licenseState": "declared",
            "sha256": digest,
            "upstreamUrl": _blob_url(owner, repo, upstream_sha, path),
            "vendorUrl": _blob_url(vendor_org, vendor_repo, vendor_sha, path),
        }

    entries: list[dict[str, Any]] = []
    if max_workers <= 1 or len(matched) <= 1:
        for path in matched:
            entries.append(_build_entry(path))
    else:
        with ThreadPoolExecutor(max_workers=max_workers) as pool:
            futures = [pool.submit(_build_entry, p) for p in matched]
            for fut in as_completed(futures):
                entries.append(fut.result())

    entries.sort(key=lambda c: c["cartridgeId"])
    return entries


def disambiguate_cross_source_cartridge_ids(
    next_sources: dict[str, dict[str, Any]],
    *,
    prev_lock: dict[str, Any] | None = None,
    mutable_source_ids: set[str] | None = None,
) -> dict[str, list[tuple[str, str]]]:
    """Deterministically disambiguate cross-source colliding cartridgeIds in place.

    Preserves all immutable sources (when mutable_source_ids is given) and all
    (sourceId, cartridgeId) pairs already locked in prev_lock, then assigns
    remaining entries in sorted sourceId order. Colliding entries receive a
    deterministic kebab-case disambiguated slug prefixed with their source tag.

    Returns a mapping of sourceId -> list of (old_cartridge_id, new_cartridge_id)
    renames performed.
    """
    prev_owned: dict[str, set[str]] = {}
    if isinstance(prev_lock, dict) and isinstance(prev_lock.get("sources"), dict):
        for sid, rec in prev_lock["sources"].items():
            if isinstance(rec, dict) and isinstance(rec.get("cartridges"), list):
                prev_owned[sid] = {
                    c["cartridgeId"]
                    for c in rec["cartridges"]
                    if isinstance(c, dict) and isinstance(c.get("cartridgeId"), str)
                }

    all_sids = sorted(next_sources.keys())
    mutable = set(all_sids) if mutable_source_ids is None else (set(mutable_source_ids) & set(all_sids))

    claimed: dict[str, str] = {}
    source_used: dict[str, set[str]] = {sid: set() for sid in all_sids}
    finalized: dict[str, set[int]] = {sid: set() for sid in all_sids}

    # Pass 1a: claim all cartridgeIds belonging to immutable sources first.
    for sid in all_sids:
        if sid in mutable:
            continue
        carts = next_sources[sid].get("cartridges") or []
        for idx, c in enumerate(carts):
            cid = c.get("cartridgeId", "")
            if isinstance(cid, str) and cid:
                claimed.setdefault(cid, sid)
                source_used[sid].add(cid)
            finalized[sid].add(idx)

    # Pass 1b: preserve already-locked (sid, cartridgeId) ownership from prev_lock.
    for sid in all_sids:
        if sid not in mutable:
            continue
        owned = prev_owned.get(sid)
        if not owned:
            continue
        carts = next_sources[sid].get("cartridges") or []
        for idx, c in enumerate(carts):
            cid = c.get("cartridgeId", "")
            if isinstance(cid, str) and cid in owned and cid not in claimed and cid not in source_used[sid]:
                claimed[cid] = sid
                source_used[sid].add(cid)
                finalized[sid].add(idx)

    # Pass 2: assign remaining entries and disambiguate any cross-source collisions.
    renames: dict[str, list[tuple[str, str]]] = {}
    for sid in all_sids:
        if sid not in mutable:
            continue
        carts = next_sources[sid].get("cartridges") or []
        pending_indices = [idx for idx in range(len(carts)) if idx not in finalized[sid]]
        pending_indices.sort(
            key=lambda i: (str(carts[i].get("cartridgeId", "")), str(carts[i].get("path", "")))
        )
        for idx in pending_indices:
            c = carts[idx]
            cid = str(c.get("cartridgeId", ""))
            if cid not in claimed and cid not in source_used[sid]:
                claimed[cid] = sid
                source_used[sid].add(cid)
                finalized[sid].add(idx)
                continue

            if "/" in cid:
                sys_id, slug = cid.split("/", 1)
            else:
                sys_id = str(next_sources[sid].get("systemId", "unknown"))
                slug = _to_kebab_slug(cid)

            prefix = f"{sys_id}-"
            source_tag = sid[len(prefix) :] if sid.startswith(prefix) and len(sid) > len(prefix) else sid

            candidates = [
                f"{sys_id}/{_to_kebab_slug(f'{source_tag}-{slug}')}",
                f"{sys_id}/{_to_kebab_slug(f'{sid}-{slug}')}",
            ]
            chosen: str | None = None
            for cand in candidates:
                if cand not in claimed and cand not in source_used[sid]:
                    chosen = cand
                    break
            if chosen is None:
                base_slug = _to_kebab_slug(f"{sid}-{slug}")
                n = 2
                while True:
                    cand = f"{sys_id}/{base_slug}-{n}"
                    if cand not in claimed and cand not in source_used[sid]:
                        chosen = cand
                        break
                    n += 1

            c["cartridgeId"] = chosen
            claimed[chosen] = sid
            source_used[sid].add(chosen)
            finalized[sid].add(idx)
            renames.setdefault(sid, []).append((cid, chosen))

        if carts:
            carts.sort(key=lambda item: item["cartridgeId"])

    return renames


def _is_safe_rel_path(raw: Any) -> bool:
    """Return True iff raw is a clean relative POSIX path (no traversal, percent-encoded traversal, whitespace padding, absolute, drive, backslash, or control chars)."""
    if not isinstance(raw, str) or not raw or raw != raw.strip():
        return False
    if raw.startswith("/") or "\\" in raw or any(ord(c) < 0x20 or ord(c) == 0x7F for c in raw):
        return False
    if re.match(r"^[A-Za-z]:", raw):
        return False
    parts = raw.split("/")
    for seg in parts:
        if not seg or seg != seg.strip() or seg in (".", ".."):
            return False
        decoded = seg
        for _ in range(2):
            decoded = unquote(decoded)
            if (
                not decoded
                or decoded != decoded.strip()
                or decoded.strip() in ("", ".", "..")
                or "/" in decoded
                or "\\" in decoded
                or any(ord(c) < 0x20 or ord(c) == 0x7F for c in decoded)
            ):
                return False
    decoded_whole = raw
    for _ in range(2):
        decoded_whole = unquote(decoded_whole)
        if (
            not decoded_whole
            or decoded_whole != decoded_whole.strip()
            or decoded_whole.startswith("/")
            or "\\" in decoded_whole
            or re.match(r"^[A-Za-z]:", decoded_whole)
            or any(ord(c) < 0x20 or ord(c) == 0x7F for c in decoded_whole)
        ):
            return False
    return True


def check_zero_loss(
    prev_lock: dict[str, Any] | None,
    next_lock: dict[str, Any],
    *,
    checked_source_ids: set[str] | None = None,
) -> tuple[bool, list[str], dict[str, int]]:
    """Fail-closed monotonic zero-loss regression guard.

    Returns (ok, errors, added_counts). Fails if any previously tracked source
    or any previously tracked cartridgeId is missing in next_lock, or if an
    existing prev_lock is malformed.
    """
    if prev_lock is None:
        added = {
            sid: len(srec.get("cartridges") or [])
            for sid, srec in (next_lock.get("sources") or {}).items()
            if isinstance(srec, dict)
        }
        return True, [], added

    if not isinstance(prev_lock, dict) or not isinstance(prev_lock.get("sources"), dict):
        return (
            False,
            ["INVALID_PREV_LOCK: existing lock file is malformed (expected object with dict 'sources')"],
            {},
        )

    errors: list[str] = []
    added_counts: dict[str, int] = {}
    prev_sources = prev_lock["sources"]
    next_sources = next_lock.get("sources") or {}

    for sid, prev_src in sorted(prev_sources.items()):
        if checked_source_ids is not None and sid not in checked_source_ids:
            continue
        if not isinstance(prev_src, dict):
            errors.append(f"INVALID_PREV_LOCK: source {sid!r} record is not an object")
            continue
        if sid not in next_sources or not isinstance(next_sources[sid], dict):
            errors.append(f"REGRESSION_SOURCE_REMOVED: source {sid!r} is missing from new lock")
            continue
        prev_carts = prev_src.get("cartridges")
        if not isinstance(prev_carts, list) or any(
            not isinstance(c, dict) or not isinstance(c.get("cartridgeId"), str)
            for c in prev_carts
        ):
            errors.append(f"INVALID_PREV_LOCK: source {sid!r} cartridges list is malformed")
            continue
        prev_ids = {c["cartridgeId"] for c in prev_carts}
        next_ids = {
            c["cartridgeId"]
            for c in (next_sources[sid].get("cartridges") or [])
            if isinstance(c, dict) and isinstance(c.get("cartridgeId"), str)
        }
        lost = sorted(prev_ids - next_ids)
        if lost:
            errors.append(
                f"REGRESSION_CARTRIDGE_LOST: source {sid!r} lost {len(lost)} cartridge(s): "
                + ", ".join(lost)
            )
        added_counts[sid] = len(next_ids - prev_ids)

    return len(errors) == 0, errors, added_counts


def validate_sources_config(data: Any) -> list[str]:
    """Validate vendor_sources.json structure and SPDX declarations."""
    errors: list[str] = []
    if not isinstance(data, dict):
        return ["vendor_sources.json must be a JSON object"]
    if data.get("schema") != SOURCES_SCHEMA:
        errors.append(f"schema must be {SOURCES_SCHEMA!r}")
    vendor_org = data.get("vendorOrg")
    if (
        not isinstance(vendor_org, str)
        or not GH_IDENT_RE.fullmatch(vendor_org)
        or vendor_org in (".", "..")
    ):
        errors.append("vendorOrg must be a valid GitHub org identifier")
    sources = data.get("sources")
    if not isinstance(sources, list) or not sources:
        errors.append("sources must be a non-empty list")
        return errors

    seen_ids: set[str] = set()
    for idx, src in enumerate(sources):
        label = f"sources[{idx}]"
        if not isinstance(src, dict):
            errors.append(f"{label}: must be an object")
            continue
        sid = src.get("id")
        if not isinstance(sid, str) or not KEBAB_RE.match(sid):
            errors.append(f"{label}: id must be kebab-case")
            continue
        if sid in seen_ids:
            errors.append(f"{label}: duplicate source id {sid!r}")
        seen_ids.add(sid)
        if src.get("kind") not in ("cartridge", "vm"):
            errors.append(f"{sid}: kind must be 'cartridge' or 'vm'")
        for f in ("systemId", "upstreamOwner", "upstreamRepo", "defaultBranch", "vendorRepo", "licenseFile", "licenseEvidence"):
            if not isinstance(src.get(f), str) or not src[f].strip():
                errors.append(f"{sid}: field {f!r} must be a non-empty string")
        lic_file = src.get("licenseFile")
        if isinstance(lic_file, str) and lic_file.strip() and not _is_safe_rel_path(lic_file):
            errors.append(f"{sid}: field 'licenseFile' must be a safe relative POSIX path, got {lic_file!r}")
        discovery = src.get("discovery")
        if discovery is not None:
            if not isinstance(discovery, dict):
                errors.append(f"{sid}: field 'discovery' must be an object")
            else:
                for path_key in ("manifestPath", "inventoryPath"):
                    if path_key in discovery and discovery[path_key] is not None:
                        path_val = discovery[path_key]
                        if not _is_safe_rel_path(path_val):
                            errors.append(
                                f"{sid}: discovery.{path_key} must be a safe relative POSIX path, got {path_val!r}"
                            )
        for ident_field in ("upstreamOwner", "upstreamRepo", "vendorRepo"):
            val = src.get(ident_field)
            if isinstance(val, str) and (
                not GH_IDENT_RE.fullmatch(val) or val in (".", "..")
            ):
                errors.append(f"{sid}: field {ident_field!r} must be a valid GitHub identifier, got {val!r}")
        branch = src.get("defaultBranch")
        if isinstance(branch, str) and (
            not GH_BRANCH_RE.fullmatch(branch)
            or ".." in branch
            or branch.startswith("-")
            or branch.startswith("/")
            or branch.endswith("/")
            or "//" in branch
        ):
            errors.append(f"{sid}: field 'defaultBranch' is invalid: {branch!r}")
        try:
            parse_spdx_expression(src.get("declaredSpdx", ""))
        except PolicyError as exc:
            errors.append(f"{sid}: {exc}")
        if src.get("copyleftFamily") not in CHECK_LICENSES.ALLOWED_COPYLEFT_FAMILIES:
            errors.append(f"{sid}: invalid copyleftFamily {src.get('copyleftFamily')!r}")
    return errors


def validate_lock_file(
    sources_cfg: dict[str, Any],
    lock_data: Any,
    *,
    source_filter: str | None = None,
) -> list[str]:
    """Offline deterministic validation of vendor_lock.json against vendor_sources.json."""
    errors: list[str] = []
    if not isinstance(lock_data, dict):
        return ["vendor_lock.json must be a JSON object"]
    if lock_data.get("schema") != LOCK_SCHEMA:
        errors.append(f"lock schema must be {LOCK_SCHEMA!r}")
    vendor_org = sources_cfg.get("vendorOrg", "")
    if lock_data.get("vendorOrg") != vendor_org:
        errors.append(f"lock vendorOrg {lock_data.get('vendorOrg')!r} != {vendor_org!r}")

    lock_sources = lock_data.get("sources")
    if not isinstance(lock_sources, dict):
        return errors + ["lock.sources must be an object"]

    configured = {s["id"]: s for s in sources_cfg.get("sources", [])}
    target_ids = [source_filter] if source_filter else sorted(configured.keys())

    global_seen_cart_ids: dict[str, str] = {}
    if source_filter is not None:
        for other_sid in sorted(lock_sources.keys()):
            if other_sid == source_filter:
                continue
            other_rec = lock_sources.get(other_sid)
            if not isinstance(other_rec, dict):
                continue
            other_carts = other_rec.get("cartridges")
            if not isinstance(other_carts, list):
                continue
            for other_c in other_carts:
                if isinstance(other_c, dict):
                    other_cid = other_c.get("cartridgeId")
                    if isinstance(other_cid, str) and other_cid not in global_seen_cart_ids:
                        global_seen_cart_ids[other_cid] = other_sid

    for sid in target_ids:
        if sid not in configured:
            errors.append(f"unknown source id {sid!r}")
            continue
        if sid not in lock_sources:
            errors.append(f"source {sid!r} missing from vendor_lock.json")
            continue
        rec = lock_sources[sid]
        if not isinstance(rec, dict):
            errors.append(f"lock.sources[{sid!r}] must be an object")
            continue
        cfg = configured[sid]
        expected_upstream_prefix = f"https://github.com/{cfg['upstreamOwner']}/{cfg['upstreamRepo']}/"
        expected_vendor_prefix = f"https://github.com/{vendor_org}/{cfg['vendorRepo']}/"
        up_rev = rec.get("upstreamRevision", "")
        ven_rev = rec.get("vendorRevision", "")
        if not isinstance(up_rev, str) or not COMMIT_SHA40_RE.match(up_rev):
            errors.append(f"{sid}: upstreamRevision must be a 40-char lowercase hex SHA")
        if not isinstance(ven_rev, str) or not COMMIT_SHA40_RE.match(ven_rev):
            errors.append(f"{sid}: vendorRevision must be a 40-char lowercase hex SHA")
        up_url = rec.get("upstreamUrl", "")
        ven_url = rec.get("vendorUrl", "")
        try:
            cleaned_up = validate_commit_pinned_url(up_url, up_rev, "upstreamUrl", sid)
            if not cleaned_up.startswith(expected_upstream_prefix):
                errors.append(
                    f"{sid}: upstreamUrl {cleaned_up!r} must start with {expected_upstream_prefix!r}"
                )
        except PolicyError as exc:
            errors.append(str(exc))
        try:
            cleaned_ven = validate_commit_pinned_url(ven_url, ven_rev, "vendorUrl", sid)
            if not cleaned_ven.startswith(expected_vendor_prefix):
                errors.append(
                    f"{sid}: vendorUrl {cleaned_ven!r} must start with {expected_vendor_prefix!r}"
                )
        except PolicyError as exc:
            errors.append(str(exc))

        if rec.get("declaredSpdx") != cfg.get("declaredSpdx"):
            errors.append(
                f"{sid}: lock declaredSpdx {rec.get('declaredSpdx')!r} != configured {cfg.get('declaredSpdx')!r}"
            )
        state = rec.get("licenseState")
        if state not in SHIPPABLE_LICENSE_STATES:
            errors.append(f"{sid}: licenseState {state!r} is not shippable")
        try:
            computed_state = classify_license_state(rec.get("declaredSpdx"), rec.get("detectedSpdx"))
            if computed_state not in SHIPPABLE_LICENSE_STATES:
                errors.append(
                    f"{sid}: classified licenseState {computed_state!r} is not shippable "
                    f"(declared={rec.get('declaredSpdx')!r}, detected={rec.get('detectedSpdx')!r})"
                )
        except PolicyError as exc:
            errors.append(f"{sid}: {exc}")

        carts = rec.get("cartridges")
        if not isinstance(carts, list):
            errors.append(f"{sid}: cartridges must be a list")
            continue
        count = rec.get("cartridgeCount")
        if not isinstance(count, int) or isinstance(count, bool) or count != len(carts):
            errors.append(f"{sid}: cartridgeCount {count!r} != {len(carts)}")

        seen_cart_ids: set[str] = set()
        for c_idx, c in enumerate(carts):
            if not isinstance(c, dict):
                errors.append(f"{sid}: cartridges[{c_idx}] must be an object")
                continue
            cid = c.get("cartridgeId", "")
            if not isinstance(cid, str) or not CARTRIDGE_ID_RE.match(cid):
                errors.append(f"{sid}: invalid cartridgeId {cid!r}")
            elif cid in seen_cart_ids:
                errors.append(f"{sid}: duplicate cartridgeId {cid!r}")
            elif cid in global_seen_cart_ids:
                errors.append(
                    f"{sid}: duplicate cartridgeId {cid!r} across sources "
                    f"(already defined in {global_seen_cart_ids[cid]!r})"
                )
            else:
                global_seen_cart_ids[cid] = sid
            seen_cart_ids.add(cid)
            if not _is_safe_rel_path(c.get("path")):
                errors.append(f"{sid}/{cid}: path must be a safe relative POSIX path, got {c.get('path')!r}")
            if not isinstance(c.get("sha256"), str) or not SHA256_RE.match(c["sha256"]):
                errors.append(f"{sid}/{cid}: sha256 must be 64-char lowercase hex")
            if c.get("licenseState") not in SHIPPABLE_LICENSE_STATES:
                errors.append(f"{sid}/{cid}: licenseState {c.get('licenseState')!r} not shippable")
            try:
                parse_spdx_expression(c.get("spdx", ""))
                c_up = validate_commit_pinned_url(c.get("upstreamUrl", ""), up_rev, "upstreamUrl", f"{sid}/{cid}")
                if not c_up.startswith(expected_upstream_prefix):
                    errors.append(
                        f"{sid}/{cid}: upstreamUrl {c_up!r} must start with {expected_upstream_prefix!r}"
                    )
                c_ven = validate_commit_pinned_url(c.get("vendorUrl", ""), ven_rev, "vendorUrl", f"{sid}/{cid}")
                if not c_ven.startswith(expected_vendor_prefix):
                    errors.append(
                        f"{sid}/{cid}: vendorUrl {c_ven!r} must start with {expected_vendor_prefix!r}"
                    )
            except PolicyError as exc:
                errors.append(str(exc))

    return errors


def _mirror_repo_to_vendor_org(
    source: dict[str, Any],
    vendor_org: str,
    upstream_sha: str,
    *,
    fork_create_delay: float = FORK_CREATE_DELAY_SECONDS,
    sleep_fn: Callable[[float], None] = time.sleep,
) -> str:
    """Create or sync a fork in developing-today-vendored and verify the 40-char HEAD SHA."""
    owner = source["upstreamOwner"]
    repo = source["upstreamRepo"]
    branch = source["defaultBranch"]
    vendor_repo = source["vendorRepo"]

    existing = _gh_api_json(f"repos/{vendor_org}/{vendor_repo}", allow_404=True)
    if existing is None:
        _gh_api_json(
            f"repos/{owner}/{repo}/forks",
            method="POST",
            fields={
                "organization": vendor_org,
                "name": vendor_repo,
                "default_branch_only": True,
            },
        )
        if fork_create_delay > 0:
            sleep_fn(fork_create_delay)
    else:
        # Check if already at upstream_sha; if so return immediately, else merge-upstream.
        cur_commit = _gh_api_json(
            f"repos/{vendor_org}/{vendor_repo}/commits/{branch}",
            allow_404=True,
        )
        cur_sha = cur_commit.get("sha") if isinstance(cur_commit, dict) else None
        if cur_sha == upstream_sha:
            return cur_sha
        try:
            _gh_api_json(
                f"repos/{vendor_org}/{vendor_repo}/merge-upstream",
                method="POST",
                fields={"branch": branch},
            )
        except SyncNetworkError:
            # Re-check below; if still mismatched we will fail closed.
            pass

    # Poll until the fork's default branch commit is visible and matches upstream_sha.
    last_sha: str | None = None
    for attempt in range(15):
        commit_obj = _gh_api_json(
            f"repos/{vendor_org}/{vendor_repo}/commits/{branch}",
            allow_404=True,
        )
        if isinstance(commit_obj, dict) and isinstance(commit_obj.get("sha"), str):
            last_sha = commit_obj["sha"]
            if last_sha == upstream_sha:
                return last_sha
        sleep_fn(min(1.0 + attempt * 0.5, 4.0))

    raise SyncNetworkError(
        f"Mirror {vendor_org}/{vendor_repo}@{branch} did not converge to upstream SHA "
        f"{upstream_sha} (got {last_sha!r})"
    )


def sync_source_live(
    source: dict[str, Any],
    vendor_org: str,
    *,
    repo_root: Path = REPO_ROOT,
) -> dict[str, Any]:
    """Query live GitHub upstream metadata, classify license state, and auto-discover cartridges."""
    owner = source["upstreamOwner"]
    repo = source["upstreamRepo"]
    branch = source["defaultBranch"]
    vendor_repo = source["vendorRepo"]

    repo_meta = _gh_api_json(f"repos/{owner}/{repo}")
    lic_obj = repo_meta.get("license") if isinstance(repo_meta, dict) else None
    detected_spdx = lic_obj.get("spdx_id") if isinstance(lic_obj, dict) else None
    declared_spdx = source["declaredSpdx"]

    license_state = classify_license_state(declared_spdx, detected_spdx)
    if license_state not in SHIPPABLE_LICENSE_STATES:
        raise PolicyError(
            f"source {source['id']!r}: non-shippable licenseState {license_state!r} "
            f"(declared={declared_spdx!r}, detected={detected_spdx!r})"
        )

    commit_obj = _gh_api_json(f"repos/{owner}/{repo}/commits/{branch}")
    upstream_sha = commit_obj.get("sha", "") if isinstance(commit_obj, dict) else ""
    if not COMMIT_SHA40_RE.match(upstream_sha):
        raise SyncNetworkError(
            f"source {source['id']!r}: invalid upstream commit SHA {upstream_sha!r}"
        )

    cartridges: list[dict[str, Any]] = []
    if source.get("kind") == "cartridge" and source.get("discovery"):
        tree_obj = _gh_api_json(f"repos/{owner}/{repo}/git/trees/{upstream_sha}?recursive=1")
        if not isinstance(tree_obj, dict):
            raise SyncNetworkError(
                f"source {source['id']!r}: invalid GitHub git tree response for {owner}/{repo}@{upstream_sha}"
            )
        if tree_obj.get("truncated"):
            raise SyncNetworkError(
                f"TREE_TRUNCATED: source {source['id']!r} ({owner}/{repo}@{upstream_sha}) "
                "returned a truncated recursive git tree; refusing partial cartridge discovery"
            )
        tree_entries = tree_obj.get("tree")
        if not isinstance(tree_entries, list):
            raise SyncNetworkError(
                f"source {source['id']!r}: invalid GitHub git tree entries for {owner}/{repo}@{upstream_sha}"
            )
        tree_paths = [
            e["path"]
            for e in tree_entries
            if (
                isinstance(e, dict)
                and e.get("type") == "blob"
                and e.get("mode", "100644") in ("100644", "100755")
                and _is_safe_rel_path(e.get("path"))
            )
        ]
        cartridges = discover_cartridges(
            source,
            tree_paths,
            upstream_sha,
            upstream_sha,
            vendor_org,
            lambda rel_path: fetch_raw_github_bytes(owner, repo, upstream_sha, rel_path),
            repo_root=repo_root,
        )

    return {
        "id": source["id"],
        "kind": source["kind"],
        "systemId": source["systemId"],
        "upstreamUrl": _tree_url(owner, repo, upstream_sha),
        "upstreamRevision": upstream_sha,
        "vendorUrl": _tree_url(vendor_org, vendor_repo, upstream_sha),
        "vendorRevision": upstream_sha,
        "mirrored": False,
        "declaredSpdx": declared_spdx,
        "detectedSpdx": detected_spdx if isinstance(detected_spdx, str) else "NOASSERTION",
        "licenseState": license_state,
        "copyleftFamily": source["copyleftFamily"],
        "cartridgeCount": len(cartridges),
        "cartridges": cartridges,
    }


def _nonempty_path(raw: str) -> Path:
    if not raw.strip():
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def _nonempty_str(raw: str) -> str:
    if not raw.strip():
        raise argparse.ArgumentTypeError("value must not be empty")
    return raw.strip()


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        allow_abbrev=False,
        description="Automated vendor mirroring, cartridge auto-discovery, and zero-loss sync.",
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check",
        action="store_true",
        help="Offline validation of vendor_sources.json and vendor_lock.json.",
    )
    mode.add_argument(
        "--sync",
        action="store_true",
        help="Query upstreams, auto-discover cartridges, enforce zero-loss guard, and update vendor_lock.json.",
    )
    mode.add_argument(
        "--mirror",
        action="store_true",
        help="Run --sync checks, then mirror/sync all target repos into developing-today-vendored.",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Compute sync/mirror plan without mutating GitHub or writing vendor_lock.json.",
    )
    parser.add_argument(
        "--source",
        type=_nonempty_str,
        default=None,
        help="Optional single source id from vendor_sources.json.",
    )
    parser.add_argument(
        "--sources-file",
        type=_nonempty_path,
        default=DEFAULT_SOURCES_FILE,
        help=f"Path to vendor_sources.json (default: {DEFAULT_SOURCES_FILE}).",
    )
    parser.add_argument(
        "--lock-file",
        type=_nonempty_path,
        default=DEFAULT_LOCK_FILE,
        help=f"Path to vendor_lock.json (default: {DEFAULT_LOCK_FILE}).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        dest="emit_json",
        help="Emit machine-readable JSON summary to stdout.",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)

    try:
        sources_cfg = json.loads(args.sources_file.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
        print(f"FAIL unable to read sources file {args.sources_file}: {exc}", file=sys.stderr)
        return 2

    cfg_errors = validate_sources_config(sources_cfg)
    if cfg_errors:
        for err in cfg_errors:
            print(f"FAIL {err}", file=sys.stderr)
        return 1

    all_sources = sources_cfg["sources"]
    by_id = {s["id"]: s for s in all_sources}
    if args.source and args.source not in by_id:
        print(f"FAIL unknown --source {args.source!r}", file=sys.stderr)
        return 2

    prev_lock: dict[str, Any] | None = None
    if args.lock_file.is_file():
        try:
            prev_lock = json.loads(args.lock_file.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
            print(f"FAIL unable to read lock file {args.lock_file}: {exc}", file=sys.stderr)
            return 2

    if args.check:
        if prev_lock is None:
            print(f"FAIL lock file does not exist: {args.lock_file}", file=sys.stderr)
            return 1
        lock_errors = validate_lock_file(sources_cfg, prev_lock, source_filter=args.source)
        if lock_errors:
            for err in lock_errors:
                print(f"FAIL {err}", file=sys.stderr)
            return 1
        target_sids = [args.source] if args.source else sorted(by_id.keys())
        total_carts = sum(
            prev_lock["sources"][sid]["cartridgeCount"] for sid in target_sids
        )
        mirrored_count = sum(
            1 for sid in target_sids if prev_lock["sources"][sid].get("mirrored") is True
        )
        summary = {
            "ok": True,
            "mode": "check",
            "vendorOrg": sources_cfg["vendorOrg"],
            "sourcesChecked": len(target_sids),
            "mirroredSources": mirrored_count,
            "totalCartridges": total_carts,
        }
        if args.emit_json:
            print(json.dumps(summary, indent=2))
        else:
            print(
                f"VENDOR_LOCK_OK sources={len(target_sids)} mirrored={mirrored_count} "
                f"cartridges={total_carts}"
            )
        return 0

    # --sync or --mirror
    if prev_lock is not None and (not isinstance(prev_lock, dict) or not isinstance(prev_lock.get("sources"), dict)):
        print(
            f"FAIL existing lock file {args.lock_file} is malformed (expected object with dict 'sources')",
            file=sys.stderr,
        )
        return 1
    vendor_org = sources_cfg["vendorOrg"]
    target_sources = [by_id[args.source]] if args.source else all_sources
    prev_sources_map = prev_lock["sources"] if isinstance(prev_lock, dict) else {}
    next_sources: dict[str, Any] = dict(prev_sources_map) if args.source else {}

    try:
        for src in target_sources:
            rec = sync_source_live(src, vendor_org, repo_root=REPO_ROOT)
            prev_rec = prev_sources_map.get(src["id"])
            if isinstance(prev_rec, dict):
                if (
                    prev_rec.get("mirrored") is True
                    and prev_rec.get("vendorRevision") == rec["upstreamRevision"]
                ):
                    rec["mirrored"] = True
            next_sources[src["id"]] = rec
    except PolicyError as exc:
        print(f"FAIL policy: {exc}", file=sys.stderr)
        return 1
    except SyncNetworkError as exc:
        print(f"FAIL network: {exc}", file=sys.stderr)
        return 2

    disambiguate_cross_source_cartridge_ids(
        next_sources,
        prev_lock=prev_lock,
        mutable_source_ids=({args.source} if args.source else None),
    )

    next_lock = {
        "schema": LOCK_SCHEMA,
        "vendorOrg": vendor_org,
        "generatedBy": "pkgs/id/scripts/vendor_sync.py",
        "sources": {k: next_sources[k] for k in sorted(next_sources.keys())},
    }

    # Fail-closed zero-loss guard BEFORE any mirroring or disk writes!
    checked_ids = {args.source} if args.source else None
    ok_zero_loss, reg_errors, added_counts = check_zero_loss(
        prev_lock, next_lock, checked_source_ids=checked_ids
    )
    if not ok_zero_loss:
        for err in reg_errors:
            print(f"FAIL {err}", file=sys.stderr)
        return 1

    # Validate candidate lock before mirroring/writing
    val_errors = validate_lock_file(sources_cfg, next_lock, source_filter=args.source)
    if val_errors:
        for err in val_errors:
            print(f"FAIL {err}", file=sys.stderr)
        return 1

    if args.mirror and not args.dry_run:
        mirrored_any = False
        try:
            for src in target_sources:
                rec = next_lock["sources"][src["id"]]
                verified_sha = _mirror_repo_to_vendor_org(
                    src, vendor_org, rec["upstreamRevision"]
                )
                rec["vendorRevision"] = verified_sha
                rec["vendorUrl"] = _tree_url(vendor_org, src["vendorRepo"], verified_sha)
                rec["mirrored"] = True
                mirrored_any = True
                _atomic_write_json(args.lock_file, next_lock)
        except SyncNetworkError as exc:
            if mirrored_any:
                _atomic_write_json(args.lock_file, next_lock)
            print(f"FAIL mirror: {exc}", file=sys.stderr)
            return 2

    if not args.dry_run:
        _atomic_write_json(args.lock_file, next_lock)

    total_carts = sum(
        next_lock["sources"][s["id"]]["cartridgeCount"] for s in target_sources
    )
    mirrored_count = sum(
        1 for s in target_sources if next_lock["sources"][s["id"]].get("mirrored") is True
    )
    summary = {
        "ok": True,
        "mode": "mirror" if args.mirror else "sync",
        "dryRun": bool(args.dry_run),
        "vendorOrg": vendor_org,
        "sourcesProcessed": len(target_sources),
        "mirroredSources": mirrored_count,
        "totalCartridges": total_carts,
        "addedCartridges": added_counts,
    }
    if args.emit_json:
        print(json.dumps(summary, indent=2))
    else:
        print(
            f"VENDOR_SYNC_OK mode={summary['mode']} dry_run={args.dry_run} "
            f"sources={len(target_sources)} mirrored={mirrored_count} "
            f"cartridges={total_carts}"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
