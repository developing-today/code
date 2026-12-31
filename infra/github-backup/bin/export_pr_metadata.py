#!/usr/bin/env python3
"""Export normalized public PR metadata manifests for fleet-git-rehost (#32402).

Reads a PR metadata snapshot JSON document (exported from the #8580 D1 mirror
or GitHub sync) and writes versioned, read-only R2 layout objects:

  <output-dir>/<owner>/<repo>/pulls-meta/<number>.json

Non-public repositories, non-public PRs, and private forks are strictly omitted
from public R2 exports. Deleted comments/reviews have their bodies cleared and
are marked `deleted: true` so API readers filter them by default while
preserving upstream IDs, timestamps, and edit flags. Actions logs and artifacts
are never exported.

Operator script argument contract (#3352):
  Every argument is declared and parsed strictly before any file read, file
  write, or subprocess call. Unknown flags, stray positionals, and valueless
  options exit with status 2 naming the offending argument. `--opt=value` is
  parsed identically to `--opt value`. `--dry-run` is honored on every path.

  Boolean flags:
    --dry-run        Validate and print JSON summary without writing files
    --help, -h       Print this usage text and exit 0

  Value options:
    --repo OWNER/NAME              Repository name (required)
    --input-json PATH              Input snapshot JSON file (required)
    --output-dir DIR               Root directory for exported objects (required unless --dry-run)
    --number INT                   Optional single PR number to export
    --visibility public|private|internal
                                   Repository visibility override (default: read from input)
    --source-provenance STR        Provenance tag (default: github-hosted-sync)
    --completeness complete|partial|unavailable
                                   Completeness state override (default: read from input or complete)
    --stale-after-seconds INT      Freshness TTL in seconds (default: 3600)
    --generated-at ISO             Deterministic ISO-8601 UTC timestamp (default: now UTC)
"""

from __future__ import annotations

import datetime as dt
import json
import os
import re
import sys
import tempfile
import urllib.parse
from pathlib import Path
from typing import Any

REPO_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*/[A-Za-z0-9][A-Za-z0-9._-]*$")
HEX_SHA_RE = re.compile(r"^[0-9a-fA-F]{7,40}$")
URL_IN_TEXT_RE = re.compile(r"https?://[^\s<>\"'`\)\}\]]+", re.IGNORECASE)
MAILTO_IN_TEXT_RE = re.compile(r"mailto:[^\s<>\"'`\)\}\]]+", re.IGNORECASE)
EMAIL_IN_TEXT_RE = re.compile(
    r"(?<![A-Za-z0-9._%+-])"
    r"[A-Za-z0-9._%+-]+@"
    r"(?![vV]?\d+\.\d)"
    r"(?:[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?\.)+"
    r"[A-Za-z]{2,}"
    r"(?![A-Za-z0-9_-]|\.[A-Za-z0-9]|:[A-Za-z0-9._/~-])"
)

FORBIDDEN_URL_HOSTS = (
    "actions.githubusercontent.com",
    "pipelines.actions.githubusercontent.com",
    "objects.githubusercontent.com",
)
FORBIDDEN_URL_HOST_SUFFIXES = (
    ".actions.githubusercontent.com",
    ".blob.core.windows.net",
)
FORBIDDEN_URL_PATH_RE = re.compile(
    r"(/actions/(?:runs|jobs)/[^/]+/logs(?:/|$)|/actions/artifacts/[^/]+/zip(?:/|$))",
    re.IGNORECASE,
)
SIGNED_QUERY_KEYS = frozenset(
    {
        "x-amz-signature",
        "x-amz-credential",
        "x-amz-security-token",
        "x-amz-algorithm",
        "sig",
        "signature",
        "se",
        "sp",
        "sv",
        "sr",
        "token",
        "access_token",
        "auth",
        "apikey",
        "api_key",
        "key",
        "jwt",
        "bearer",
    }
)


def _is_valid_repo(repo: Any) -> bool:
    if not isinstance(repo, str) or not REPO_RE.fullmatch(repo):
        return False
    return all(".." not in part for part in repo.split("/", 1))


def is_forbidden_url(url: str) -> bool:
    """Return True if URL points to Actions logs/blobs or carries signed/secret params."""
    try:
        parsed = urllib.parse.urlparse(url)
        raw_host = parsed.hostname
    except ValueError:
        return True
    if parsed.scheme.lower() not in ("http", "https") or not parsed.netloc:
        return True
    if parsed.username or parsed.password:
        return True
    host = (raw_host or "").lower().rstrip(".")
    if not host:
        return True
    if host in FORBIDDEN_URL_HOSTS or any(
        host.endswith(suffix) for suffix in FORBIDDEN_URL_HOST_SUFFIXES
    ):
        return True
    raw_path = parsed.path or ""
    if FORBIDDEN_URL_PATH_RE.search(raw_path) or FORBIDDEN_URL_PATH_RE.search(
        urllib.parse.unquote(raw_path)
    ):
        return True
    if parsed.query:
        for key, _val in urllib.parse.parse_qsl(parsed.query, keep_blank_values=True):
            if key.strip().lower() in SIGNED_QUERY_KEYS:
                return True
    return False


def sanitize_url(url: Any) -> str | None:
    if not isinstance(url, str):
        return None
    cleaned = url.strip()
    if not cleaned:
        return None
    if is_forbidden_url(cleaned):
        return None
    return cleaned


def sanitize_text(text: Any) -> str | None:
    if not isinstance(text, str):
        return None

    def _replace_url(match: re.Match[str]) -> str:
        raw = match.group(0)
        trimmed = raw.rstrip(".,;:!?")
        suffix = raw[len(trimmed) :]
        if not trimmed or is_forbidden_url(trimmed):
            return "[redacted-url]" + suffix
        return raw

    def _replace_mailto(match: re.Match[str]) -> str:
        raw = match.group(0)
        trimmed = raw.rstrip(".,;:!?")
        suffix = raw[len(trimmed) :]
        return "[redacted-email]" + suffix

    redacted = URL_IN_TEXT_RE.sub(_replace_url, text)
    redacted = MAILTO_IN_TEXT_RE.sub(_replace_mailto, redacted)
    redacted = EMAIL_IN_TEXT_RE.sub("[redacted-email]", redacted)
    return redacted


VALID_VISIBILITIES = {"public", "private", "internal"}
VALID_COMPLETENESS = {"complete", "partial", "unavailable"}
MAX_SUMMARY_LEN = 4096

BOOL_FLAGS = {"--dry-run", "--help", "-h"}
VALUE_OPTIONS = {
    "--repo",
    "--input-json",
    "--output-dir",
    "--number",
    "--visibility",
    "--source-provenance",
    "--completeness",
    "--stale-after-seconds",
    "--generated-at",
}


class UsageError(Exception):
    """Strict CLI argument parsing error (exit status 2)."""


def parse_args(argv: list[str]) -> dict[str, Any]:
    opts: dict[str, Any] = {
        "dry_run": False,
        "help": False,
        "repo": None,
        "input_json": None,
        "output_dir": None,
        "number": None,
        "visibility": None,
        "source_provenance": "github-hosted-sync",
        "completeness": None,
        "stale_after_seconds": 3600,
        "generated_at": None,
    }
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg in BOOL_FLAGS:
            if arg in ("--help", "-h"):
                opts["help"] = True
            elif arg == "--dry-run":
                opts["dry_run"] = True
            i += 1
            continue

        if "=" in arg:
            flag, value = arg.split("=", 1)
            if flag in BOOL_FLAGS:
                raise UsageError(
                    f"Boolean flag {flag!r} does not accept a value: {arg!r}"
                )
            if flag not in VALUE_OPTIONS:
                raise UsageError(f"Unknown option: {arg!r}")
            if value == "":
                raise UsageError(f"Option {flag!r} requires a non-empty value")
            i += 1
        elif arg in VALUE_OPTIONS:
            flag = arg
            if i + 1 >= len(argv):
                raise UsageError(f"Option {flag!r} requires a value")
            value = argv[i + 1]
            if value == "":
                raise UsageError(f"Option {flag!r} requires a non-empty value")
            if value.startswith("-") and value != "-":
                raise UsageError(
                    f"Option {flag!r} requires a value, got flag {value!r}"
                )
            i += 2
        elif arg.startswith("-"):
            raise UsageError(f"Unknown flag: {arg!r}")
        else:
            raise UsageError(f"Unexpected positional argument: {arg!r}")

        key = flag[2:].replace("-", "_")
        opts[key] = value

    if opts["help"]:
        return opts

    if not _is_valid_repo(opts["repo"]):
        raise UsageError(
            f"Invalid or missing --repo: {opts['repo']!r} (expected OWNER/NAME)"
        )
    if not opts["input_json"]:
        raise UsageError("Missing required option --input-json")
    if not opts["dry_run"] and not opts["output_dir"]:
        raise UsageError("Missing required option --output-dir (or pass --dry-run)")

    if opts["number"] is not None:
        if not re.fullmatch(r"[1-9]\d*", str(opts["number"])):
            raise UsageError(
                f"Invalid --number: {opts['number']!r} (expected positive integer)"
            )
        opts["number"] = int(opts["number"])

    if opts["visibility"] is not None and opts["visibility"] not in VALID_VISIBILITIES:
        raise UsageError(
            f"Invalid --visibility: {opts['visibility']!r} (expected one of {sorted(VALID_VISIBILITIES)})"
        )

    if (
        opts["completeness"] is not None
        and opts["completeness"] not in VALID_COMPLETENESS
    ):
        raise UsageError(
            f"Invalid --completeness: {opts['completeness']!r} (expected one of {sorted(VALID_COMPLETENESS)})"
        )

    if not re.fullmatch(r"0|[1-9]\d*", str(opts["stale_after_seconds"])):
        raise UsageError(
            f"Invalid --stale-after-seconds: {opts['stale_after_seconds']!r} (expected non-negative integer)"
        )
    opts["stale_after_seconds"] = int(opts["stale_after_seconds"])

    if opts["generated_at"] is None:
        opts["generated_at"] = dt.datetime.now(dt.timezone.utc).strftime(
            "%Y-%m-%dT%H:%M:%S.000Z"
        )
    else:
        raw_ts = str(opts["generated_at"])
        try:
            dt.datetime.fromisoformat(raw_ts.replace("Z", "+00:00"))
        except ValueError as exc:
            raise UsageError(
                f"Invalid --generated-at ISO-8601 timestamp: {raw_ts!r}"
            ) from exc

    return opts


def is_public_record(obj: dict[str, Any], default_visibility: str | None) -> bool:
    if default_visibility is not None and default_visibility != "public":
        return False
    vis = obj.get("visibility", default_visibility)
    if vis is not None and vis != "public":
        return False
    if (
        obj.get("private") is True
        or obj.get("head_repo_private") is True
        or obj.get("is_private_fork") is True
    ):
        return False
    for side in ("head", "base"):
        side_obj = obj.get(side)
        if isinstance(side_obj, dict):
            repo_obj = side_obj.get("repo")
            if isinstance(repo_obj, dict):
                if repo_obj.get("private") is True:
                    return False
                rvis = repo_obj.get("visibility")
                if rvis is not None and str(rvis).strip().lower() != "public":
                    return False
    return vis == "public"


def normalize_comment(raw: dict[str, Any]) -> dict[str, Any]:
    kind = "review" if raw.get("kind") == "review" else "issue"
    deleted = bool(raw.get("deleted") is True or raw.get("deleted_at"))
    created_at = raw.get("created_at") or raw.get("gh_created_at")
    updated_at = raw.get("updated_at") or raw.get("gh_updated_at") or created_at
    edited = bool(
        raw["edited"]
        if isinstance(raw.get("edited"), bool)
        else (created_at and updated_at and str(updated_at) > str(created_at))
    )
    item: dict[str, Any] = {
        "id": raw.get("id", raw.get("comment_id")),
        "kind": kind,
        "body": None if deleted else sanitize_text(raw.get("body")),
        "author": raw.get("author"),
        "html_url": sanitize_url(raw.get("html_url")),
        "created_at": created_at,
        "updated_at": updated_at,
        "edited": edited,
        "deleted": deleted,
    }
    if deleted and raw.get("deleted_at"):
        item["deleted_at"] = raw["deleted_at"]
    if kind == "review":
        item["path"] = raw.get("path")
        item["line"] = raw.get("line") if isinstance(raw.get("line"), int) else None
        item["side"] = raw.get("side")
        item["commit_id"] = raw.get("commit_id")
        item["in_reply_to_id"] = raw.get("in_reply_to_id")
        item["thread_id"] = (
            str(raw["thread_id"]) if raw.get("thread_id") is not None else None
        )
        resolved = raw.get("thread_resolved")
        item["thread_resolved"] = (
            bool(resolved)
            if isinstance(resolved, (bool, int)) and resolved is not None
            else None
        )
    return item


def normalize_review(raw: dict[str, Any]) -> dict[str, Any]:
    deleted = bool(raw.get("deleted") is True or raw.get("deleted_at"))
    submitted_at = raw.get("submitted_at")
    updated_at = raw.get("updated_at") or submitted_at
    edited = bool(
        raw["edited"]
        if isinstance(raw.get("edited"), bool)
        else (submitted_at and updated_at and str(updated_at) > str(submitted_at))
    )
    state = raw.get("state")
    return {
        "id": raw.get("id", raw.get("review_id")),
        "state": state.upper() if isinstance(state, str) else None,
        "body": None if deleted else sanitize_text(raw.get("body")),
        "author": raw.get("author"),
        "commit_id": raw.get("commit_id"),
        "html_url": sanitize_url(raw.get("html_url")),
        "submitted_at": submitted_at,
        "dismissed_at": raw.get("dismissed_at"),
        "edited": edited,
        "deleted": deleted,
    }


def normalize_check(raw: dict[str, Any], head_sha: str | None) -> dict[str, Any] | None:
    raw_sha = raw.get("head_sha")
    if isinstance(raw_sha, str) and raw_sha:
        sha = raw_sha.lower()
        if not HEX_SHA_RE.match(sha):
            return None
        if head_sha and sha != head_sha:
            # Never mix checks from a different head SHA into this PR manifest.
            return None
    else:
        sha = head_sha
    summary = sanitize_text(raw.get("summary"))
    if isinstance(summary, str) and len(summary) > MAX_SUMMARY_LEN:
        summary = summary[:MAX_SUMMARY_LEN]
    return {
        "id": str(raw.get("id", raw.get("check_id", ""))),
        "source": "status" if raw.get("source") == "status" else "check_run",
        "name": raw.get("name"),
        "app_slug": raw.get("app_slug"),
        "status": raw.get("status"),
        "conclusion": raw.get("conclusion"),
        "summary": summary if isinstance(summary, str) else None,
        "details_url": sanitize_url(raw.get("details_url")),
        "started_at": raw.get("started_at"),
        "completed_at": raw.get("completed_at"),
        "updated_at": raw.get("updated_at") or raw.get("gh_updated_at"),
        "head_sha": sha,
    }


def build_manifest(
    repo: str,
    pr_doc: dict[str, Any],
    default_visibility: str | None,
    source_provenance: str,
    completeness_override: str | None,
    stale_after_seconds: int,
    generated_at: str,
) -> dict[str, Any]:
    raw_head_sha = pr_doc.get("head_sha")
    head_sha = (
        raw_head_sha.lower() if isinstance(raw_head_sha, str) and raw_head_sha else None
    )
    completeness = completeness_override or pr_doc.get("completeness") or "complete"
    if completeness not in VALID_COMPLETENESS:
        completeness = "partial"

    comments = [
        normalize_comment(c)
        for c in (pr_doc.get("comments") or [])
        if isinstance(c, dict)
    ]
    reviews = [
        normalize_review(r)
        for r in (pr_doc.get("reviews") or [])
        if isinstance(r, dict)
    ]
    checks: list[dict[str, Any]] = []
    for c in pr_doc.get("checks") or []:
        if not isinstance(c, dict):
            continue
        norm = normalize_check(c, head_sha)
        if norm is not None:
            checks.append(norm)

    return {
        "version": 1,
        "repo": repo,
        "number": int(pr_doc["number"]),
        "visibility": "public",
        "head_sha": head_sha,
        "completeness": completeness,
        "source_provenance": source_provenance,
        "stale_after_seconds": stale_after_seconds,
        "generated_at": generated_at,
        "comments": comments,
        "reviews": reviews,
        "checks": checks,
    }


def write_json_atomic(path: Path, payload: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    data = json.dumps(payload, indent=2, sort_keys=True) + "\n"
    fd, tmp_name = tempfile.mkstemp(
        prefix=".tmp-", suffix=".json", dir=str(path.parent)
    )
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(tmp_name, path)
    except Exception:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def export_pr_metadata(
    *,
    repo: str,
    snapshot: dict[str, Any],
    output_dir: str | Path | None = None,
    number: int | None = None,
    visibility: str | None = None,
    source_provenance: str = "github-hosted-sync",
    completeness: str | None = None,
    stale_after_seconds: int = 3600,
    generated_at: str | None = None,
    dry_run: bool = False,
) -> dict[str, Any]:
    """Validate and atomically export public PR metadata manifests for one repo."""
    if not _is_valid_repo(repo):
        raise ValueError(f"Invalid repo: {repo!r} (expected OWNER/NAME)")
    if not isinstance(snapshot, dict):
        raise ValueError("snapshot must be a JSON object")
    if visibility is not None and visibility not in VALID_VISIBILITIES:
        raise ValueError(
            f"Invalid visibility: {visibility!r} (expected one of {sorted(VALID_VISIBILITIES)})"
        )
    if completeness is not None and completeness not in VALID_COMPLETENESS:
        raise ValueError(
            f"Invalid completeness: {completeness!r} (expected one of {sorted(VALID_COMPLETENESS)})"
        )
    if (
        not isinstance(stale_after_seconds, int)
        or isinstance(stale_after_seconds, bool)
        or stale_after_seconds < 0
    ):
        raise ValueError(
            f"Invalid stale_after_seconds: {stale_after_seconds!r} (expected non-negative integer)"
        )
    if not dry_run and output_dir is None:
        raise ValueError("output_dir is required unless dry_run is True")
    if generated_at is None:
        generated_at = dt.datetime.now(dt.timezone.utc).strftime(
            "%Y-%m-%dT%H:%M:%S.000Z"
        )
    else:
        dt.datetime.fromisoformat(str(generated_at).replace("Z", "+00:00"))

    owner, name = repo.split("/", 1)
    snap_vis = snapshot.get("visibility")
    if snapshot.get("private") is True:
        default_visibility = "private"
    elif visibility is not None and visibility != "public":
        default_visibility = visibility
    elif snap_vis is not None and snap_vis != "public":
        default_visibility = snap_vis
    else:
        default_visibility = visibility or snap_vis
        if default_visibility is None and snapshot.get("private") is False:
            default_visibility = "public"

    raw_pulls = snapshot.get("pulls")
    if raw_pulls is None and "number" in snapshot:
        raw_pulls = [snapshot]
    if not isinstance(raw_pulls, list):
        raise ValueError(
            "input JSON must contain a 'pulls' list or single PR object"
        )

    exported: list[int] = []
    skipped_non_public: list[int] = []
    output_root = Path(output_dir) if output_dir is not None else None

    for pr_doc in raw_pulls:
        if not isinstance(pr_doc, dict) or "number" not in pr_doc:
            continue
        pr_number = int(pr_doc["number"])
        if number is not None and pr_number != number:
            continue
        if not is_public_record(pr_doc, default_visibility):
            skipped_non_public.append(pr_number)
            continue
        manifest = build_manifest(
            repo=repo,
            pr_doc=pr_doc,
            default_visibility=default_visibility,
            source_provenance=source_provenance,
            completeness_override=completeness,
            stale_after_seconds=stale_after_seconds,
            generated_at=generated_at,
        )
        if not dry_run and output_root is not None:
            dest = output_root / owner / name / "pulls-meta" / f"{pr_number}.json"
            write_json_atomic(dest, manifest)
        exported.append(pr_number)

    return {
        "ok": True,
        "repo": repo,
        "dry_run": bool(dry_run),
        "exported_count": len(exported),
        "exported_numbers": exported,
        "skipped_non_public_count": len(skipped_non_public),
        "skipped_non_public_numbers": skipped_non_public,
        "generated_at": generated_at,
    }


def main(argv: list[str] | None = None) -> int:
    try:
        opts = parse_args(sys.argv[1:] if argv is None else argv)
    except UsageError as exc:
        print(f"export_pr_metadata.py: usage error: {exc}", file=sys.stderr)
        return 2

    if opts["help"]:
        print(__doc__.strip())
        return 0

    input_path = Path(opts["input_json"])
    if not input_path.is_file():
        print(
            f"export_pr_metadata.py: input file not found: {input_path}",
            file=sys.stderr,
        )
        return 1

    snapshot = json.loads(input_path.read_text(encoding="utf-8"))
    if not isinstance(snapshot, dict):
        print("export_pr_metadata.py: input JSON must be an object", file=sys.stderr)
        return 1

    try:
        summary = export_pr_metadata(
            repo=opts["repo"],
            snapshot=snapshot,
            output_dir=opts["output_dir"],
            number=opts["number"],
            visibility=opts["visibility"],
            source_provenance=opts["source_provenance"],
            completeness=opts["completeness"],
            stale_after_seconds=opts["stale_after_seconds"],
            generated_at=opts["generated_at"],
            dry_run=opts["dry_run"],
        )
    except ValueError as exc:
        print(f"export_pr_metadata.py: {exc}", file=sys.stderr)
        return 1

    print(json.dumps(summary))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
