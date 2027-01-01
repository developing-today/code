#!/usr/bin/env python3
"""Fetch bounded public PR metadata from GitHub REST and export R2 manifests (#32402).

Queries GitHub's REST API for public PR comments, inline review comments,
reviews, check runs, and commit statuses for selected recently-updated PRs,
sanitizes private/signed URLs, and invokes `export_pr_metadata.export_pr_metadata`
to atomically write `<output-dir>/<owner>/<repo>/pulls-meta/<N>.json`.

Fail-closed public-only guard (#32402):
  1. Queries `GET <api-base>/repos/<repo>` first. If `private` is truthy or
     `visibility != "public"`, refuses to export any PR metadata, marks all PR
     numbers as `skipped_non_public_numbers`, sets `purge_all_pulls_meta: true`,
     and exits 0 so the publisher purges any stale R2 `pulls-meta/` objects.
  2. Rejects any PR with `private`, `head_repo_private`, `is_private_fork`, or
     `visibility != "public"`, recording it in `skipped_non_public_numbers`.
  3. Strips/omits raw headers, tokens, emails, Actions log blobs, and signed
     download URLs (`X-Amz-Signature`, `sig=`, `token=`,
     `pipelines.actions.githubusercontent.com`, `/actions/runs/.../logs`).

Operator script argument contract (#3352):
  Every argument is declared and parsed strictly before any file read, file
  write, or network call. Unknown flags, stray positionals, and valueless
  options exit with status 2 naming the offending argument. `--opt=value` is
  parsed identically to `--opt value`. `--dry-run` is honored on every path
  (performs no file writes).

  Boolean flags:
    --dry-run                        Validate and print JSON summary without writing files
    --help, -h                       Print this usage text and exit 0

  Value options:
    --repo OWNER/NAME                Repository name (required)
    --pulls-json PATH                Input pulls-meta.json snapshot file (required)
    --output-dir DIR                 Root directory for exported manifests (required unless --dry-run)
    --summary-json PATH              Optional path to write bounded JSON summary
    --token-env VAR                  Optional environment variable name holding GitHub bearer token
    --api-base URL                   GitHub REST API base URL (default: https://api.github.com)
    --max-prs INT                    Maximum number of public PRs to fetch (default: 40)
    --max-pages-per-resource INT     Maximum pages per REST endpoint per PR (default: 5)
    --min-rate-remaining INT         Stop fetching additional PRs below this rate-limit budget (default: 100)
    --source-provenance STR          Provenance tag (default: github-hosted-sync)
    --stale-after-seconds INT        Freshness TTL in seconds (default: 3600)
"""

from __future__ import annotations

import datetime as dt
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

import export_pr_metadata
from export_pr_metadata import (
    FORBIDDEN_URL_HOSTS,
    FORBIDDEN_URL_HOST_SUFFIXES,
    FORBIDDEN_URL_PATH_RE,
    SIGNED_QUERY_KEYS,
    URL_IN_TEXT_RE,
    is_forbidden_url,
    sanitize_text,
    sanitize_url,
)

REPO_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*/[A-Za-z0-9][A-Za-z0-9._-]*$")
HEX_SHA_RE = re.compile(r"^[0-9a-fA-F]{7,40}$")
ENV_VAR_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


def _is_valid_repo(repo: Any) -> bool:
    if not isinstance(repo, str) or not REPO_RE.fullmatch(repo):
        return False
    return all(".." not in part for part in repo.split("/", 1))


HTTP_TIMEOUT_SECONDS = 30
DEFAULT_API_BASE = "https://api.github.com"

BOOL_FLAGS = {"--dry-run", "--help", "-h"}
VALUE_OPTIONS = {
    "--repo",
    "--pulls-json",
    "--output-dir",
    "--summary-json",
    "--token-env",
    "--api-base",
    "--max-prs",
    "--max-pages-per-resource",
    "--min-rate-remaining",
    "--source-provenance",
    "--stale-after-seconds",
}


class UsageError(Exception):
    """Strict CLI argument parsing error (exit status 2)."""


def parse_args(argv: list[str]) -> dict[str, Any]:
    opts: dict[str, Any] = {
        "dry_run": False,
        "help": False,
        "repo": None,
        "pulls_json": None,
        "output_dir": None,
        "summary_json": None,
        "token_env": None,
        "api_base": DEFAULT_API_BASE,
        "max_prs": 40,
        "max_pages_per_resource": 5,
        "min_rate_remaining": 100,
        "source_provenance": "github-hosted-sync",
        "stale_after_seconds": 3600,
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
    if not opts["pulls_json"]:
        raise UsageError("Missing required option --pulls-json")
    if not opts["dry_run"] and not opts["output_dir"]:
        raise UsageError("Missing required option --output-dir (or pass --dry-run)")

    if opts["token_env"] is not None:
        if not ENV_VAR_RE.fullmatch(str(opts["token_env"])):
            raise UsageError(
                f"Invalid --token-env: {opts['token_env']!r} (expected shell identifier)"
            )

    parsed_api = urllib.parse.urlparse(str(opts["api_base"]))
    if parsed_api.scheme not in ("http", "https") or not parsed_api.netloc:
        raise UsageError(
            f"Invalid --api-base: {opts['api_base']!r} (expected http(s) URL)"
        )
    opts["api_base"] = str(opts["api_base"]).rstrip("/")

    for name, min_val in (
        ("max_prs", 0),
        ("max_pages_per_resource", 1),
        ("min_rate_remaining", 0),
        ("stale_after_seconds", 0),
    ):
        raw = str(opts[name])
        if not re.fullmatch(r"0|[1-9]\d*", raw):
            raise UsageError(
                f"Invalid --{name.replace('_', '-')}: {opts[name]!r} (expected integer >= {min_val})"
            )
        val = int(raw)
        if val < min_val:
            raise UsageError(
                f"Invalid --{name.replace('_', '-')}: {val} (must be >= {min_val})"
            )
        opts[name] = val

    if not str(opts["source_provenance"]).strip():
        raise UsageError("Invalid --source-provenance: must be non-empty")

    return opts


def _is_public_pull_input(entry: dict[str, Any]) -> bool:
    if (
        entry.get("private") is True
        or entry.get("head_repo_private") is True
        or entry.get("is_private_fork") is True
    ):
        return False

    head = entry.get("head")
    head_repo_obj: dict[str, Any] | None = None
    if isinstance(head, dict) and "repo" in head:
        hr = head.get("repo")
        if not isinstance(hr, dict):
            return False
        head_repo_obj = hr
        if hr.get("private") is True:
            return False
        hvis = hr.get("visibility")
        if hvis is not None and str(hvis).strip().lower() != "public":
            return False

    base = entry.get("base")
    if isinstance(base, dict) and isinstance(base.get("repo"), dict):
        br = base["repo"]
        if br.get("private") is True:
            return False
        bvis = br.get("visibility")
        if bvis is not None and str(bvis).strip().lower() != "public":
            return False

    # Align fail-closed with rehost_publish.classify_pull_entry: missing or null
    # head_repo (e.g. deleted fork) cannot be proven public.
    if "head_repo" in entry:
        raw_head_repo = entry.get("head_repo")
        if not isinstance(raw_head_repo, str) or not raw_head_repo.strip():
            return False
        head_repo_name: str | None = raw_head_repo.strip()
    elif isinstance(head_repo_obj, dict):
        full_name = head_repo_obj.get("full_name")
        if not isinstance(full_name, str) or not full_name.strip():
            return False
        head_repo_name = full_name.strip()
    else:
        head_repo_name = None

    if not head_repo_name:
        return False

    vis = entry.get("visibility")
    if vis is None and isinstance(head_repo_obj, dict):
        vis = head_repo_obj.get("visibility")
    if not isinstance(vis, str) or vis.strip().lower() != "public":
        return False
    return True


def _extract_head_sha(entry: dict[str, Any]) -> str | None:
    raw = entry.get("head_sha")
    if not isinstance(raw, str) or not raw.strip():
        head = entry.get("head")
        if isinstance(head, dict):
            raw = head.get("sha")
    if isinstance(raw, str) and HEX_SHA_RE.fullmatch(raw.strip()):
        return raw.strip().lower()
    return None


def _allowed_prefixes(
    api_root: str, repo: str, repo_id: int | None, suffix: str
) -> tuple[str, ...]:
    prefixes = [f"{api_root}/repos/{repo}/{suffix}"]
    if repo_id is not None:
        prefixes.append(f"{api_root}/repositories/{repo_id}/{suffix}")
    return tuple(prefixes)


def _parse_next_link(
    link_header: str, allowed_prefixes: str | tuple[str, ...] | list[str]
) -> tuple[str | None, bool]:
    """Parse Link rel="next", returning (next_url, rejected_next).

    Accepts exact prefix or prefix + "?" against any entry in `allowed_prefixes`.
    If a rel="next" header entry is present but malformed or outside the allowlist,
    returns (None, True) so callers refuse to follow it AND record partial completeness.
    """
    if not link_header:
        return None, False
    prefixes = (
        (allowed_prefixes,)
        if isinstance(allowed_prefixes, str)
        else tuple(allowed_prefixes)
    )
    saw_rejected_next = False
    for part in link_header.split(","):
        if re.search(
            r';\s*rel\s*=\s*(?:"next"|next)(?=\s*(?:;|$))', part, re.IGNORECASE
        ):
            match = re.search(r"<([^>]+)>", part)
            if not match:
                saw_rejected_next = True
                continue
            candidate = match.group(1).strip()
            if any(
                candidate == prefix or candidate.startswith(prefix + "?")
                for prefix in prefixes
            ):
                return candidate, False
            saw_rejected_next = True
    return None, saw_rejected_next


class _SameOriginRedirectHandler(urllib.request.HTTPRedirectHandler):
    """Refuse any HTTP redirect that leaves the configured API origin."""

    def __init__(self, allowed_scheme: str, allowed_netloc: str):
        super().__init__()
        self._allowed_scheme = allowed_scheme.lower()
        self._allowed_netloc = allowed_netloc.lower()

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        resolved = urllib.parse.urljoin(req.full_url, newurl)
        parsed = urllib.parse.urlparse(resolved)
        if (
            parsed.scheme.lower() != self._allowed_scheme
            or parsed.netloc.lower() != self._allowed_netloc
        ):
            raise urllib.error.HTTPError(
                req.full_url,
                code,
                f"Refused cross-origin redirect to {parsed.scheme}://{parsed.netloc}",
                headers,
                fp,
            )
        return super().redirect_request(req, fp, code, msg, headers, resolved)


class GitHubRestClient:
    """Bounded GitHub REST JSON client with Link pagination and rate-limit tracking."""

    def __init__(
        self, *, api_base: str, token: str = "", timeout: int = HTTP_TIMEOUT_SECONDS
    ):
        self.api_base = api_base.rstrip("/")
        self.timeout = timeout
        self.rate_limit_remaining: int | None = None
        self.unauth_rate_limit_remaining: int | None = None
        self.last_pages_fetched: int = 0
        self._token = token
        self._headers = {
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "fleet-github-backup-rehost-sync",
        }
        parsed_base = urllib.parse.urlparse(self.api_base)
        self._opener = urllib.request.build_opener(
            _SameOriginRedirectHandler(parsed_base.scheme, parsed_base.netloc)
        )

    def _update_rate_limit(
        self, headers: Any, *, unauth_fallback: bool = False
    ) -> None:
        if headers is None:
            return
        raw = headers.get("X-RateLimit-Remaining")
        if raw is None:
            return
        try:
            val = int(str(raw).strip())
        except ValueError:
            return
        if unauth_fallback:
            self.unauth_rate_limit_remaining = val
        else:
            self.rate_limit_remaining = val

    def _open_json(
        self, url: str, *, include_auth: bool, unauth_fallback: bool = False
    ) -> tuple[Any, str]:
        req = urllib.request.Request(url, headers=dict(self._headers))
        if include_auth and self._token:
            # Never carry Authorization across redirects even on same-origin 3xx.
            req.add_unredirected_header("Authorization", f"Bearer {self._token}")
        with self._opener.open(req, timeout=self.timeout) as resp:
            self._update_rate_limit(resp.headers, unauth_fallback=unauth_fallback)
            link = resp.headers.get("Link") or ""
            data = json.load(resp)
            return data, link

    def get_json(self, url: str) -> tuple[Any, str]:
        try:
            return self._open_json(url, include_auth=bool(self._token))
        except urllib.error.HTTPError as exc:
            self._update_rate_limit(exc.headers)
            remaining = (
                str(exc.headers.get("X-RateLimit-Remaining")).strip()
                if exc.headers is not None
                and exc.headers.get("X-RateLimit-Remaining") is not None
                else None
            )
            retry_after = (
                exc.headers.get("Retry-After") if exc.headers is not None else None
            )
            # Safe public-only fallback: if an authenticated call returns a
            # non-rate-limit HTTP 403 (e.g., github.token with `checks: none`
            # hitting /check-runs or reading another public fleet repo), retry
            # ONCE without Authorization. Strictly fail-closed for private repos
            # because unauthenticated GitHub REST returns 404 on private repos.
            if (
                exc.code == 403
                and self._token
                and remaining != "0"
                and not retry_after
                and (
                    self.unauth_rate_limit_remaining is None
                    or self.unauth_rate_limit_remaining > 1
                )
            ):
                try:
                    return self._open_json(
                        url, include_auth=False, unauth_fallback=True
                    )
                except urllib.error.HTTPError as retry_exc:
                    self._update_rate_limit(retry_exc.headers, unauth_fallback=True)
                    raise
            raise

    def fetch_paginated(
        self,
        endpoint_url: str,
        *,
        allowed_prefix: str | None = None,
        allowed_prefixes: tuple[str, ...] | list[str] | None = None,
        max_pages: int,
        items_key: str | None = None,
    ) -> tuple[list[dict[str, Any]], bool, bool, dict[str, Any] | None]:
        """Fetch paginated endpoint, returning (items, truncated, had_error, first_envelope)."""
        items: list[dict[str, Any]] = []
        truncated = False
        had_error = False
        first_envelope: dict[str, Any] | None = None
        url: str | None = endpoint_url
        pages = 0
        self.last_pages_fetched = 0
        prefixes = (
            tuple(allowed_prefixes)
            if allowed_prefixes is not None
            else ((allowed_prefix,) if allowed_prefix is not None else ())
        )

        while url:
            if pages >= max_pages:
                truncated = True
                break
            try:
                payload, link = self.get_json(url)
            except (
                urllib.error.HTTPError,
                urllib.error.URLError,
                TimeoutError,
                OSError,
                ValueError,
            ):
                had_error = True
                break

            if items_key is None:
                if not isinstance(payload, list):
                    had_error = True
                    break
                batch = [x for x in payload if isinstance(x, dict)]
            else:
                if not isinstance(payload, dict):
                    had_error = True
                    break
                if first_envelope is None:
                    first_envelope = payload
                raw_batch = payload.get(items_key)
                if not isinstance(raw_batch, list):
                    had_error = True
                    break
                batch = [x for x in raw_batch if isinstance(x, dict)]

            pages += 1
            self.last_pages_fetched = pages
            items.extend(batch)
            next_url, rejected_next = _parse_next_link(link, prefixes)
            if rejected_next:
                had_error = True
                break
            if not next_url:
                break
            if pages >= max_pages:
                truncated = True
                break
            url = next_url

        return items, truncated, had_error, first_envelope


def _map_issue_comment(raw: dict[str, Any]) -> dict[str, Any]:
    return {
        "id": raw.get("id"),
        "kind": "issue",
        "body": sanitize_text(raw.get("body")),
        "author": (raw.get("user") or {}).get("login")
        if isinstance(raw.get("user"), dict)
        else None,
        "html_url": sanitize_url(raw.get("html_url")),
        "created_at": raw.get("created_at"),
        "updated_at": raw.get("updated_at"),
    }


def _map_review_comment(raw: dict[str, Any]) -> dict[str, Any]:
    line = raw.get("line")
    if not isinstance(line, int) or isinstance(line, bool):
        orig = raw.get("original_line")
        line = orig if isinstance(orig, int) and not isinstance(orig, bool) else None
    in_reply_to_id = raw.get("in_reply_to_id")
    thread_id = raw.get("thread_id")
    if thread_id is None:
        thread_id = in_reply_to_id if in_reply_to_id is not None else raw.get("id")
    return {
        "id": raw.get("id"),
        "kind": "review",
        "body": sanitize_text(raw.get("body")),
        "author": (raw.get("user") or {}).get("login")
        if isinstance(raw.get("user"), dict)
        else None,
        "html_url": sanitize_url(raw.get("html_url")),
        "created_at": raw.get("created_at"),
        "updated_at": raw.get("updated_at"),
        "path": raw.get("path"),
        "line": line,
        "side": raw.get("side"),
        "commit_id": raw.get("commit_id"),
        "in_reply_to_id": in_reply_to_id,
        "thread_id": str(thread_id) if thread_id is not None else None,
        "thread_resolved": raw.get("thread_resolved"),
    }


def _map_review(raw: dict[str, Any]) -> dict[str, Any]:
    submitted_at = raw.get("submitted_at")
    return {
        "id": raw.get("id"),
        "state": raw.get("state"),
        "body": sanitize_text(raw.get("body")),
        "author": (raw.get("user") or {}).get("login")
        if isinstance(raw.get("user"), dict)
        else None,
        "commit_id": raw.get("commit_id"),
        "html_url": sanitize_url(raw.get("html_url")),
        "submitted_at": submitted_at,
        "dismissed_at": raw.get("dismissed_at"),
        "updated_at": raw.get("updated_at") or submitted_at,
    }


def _map_check_run(raw: dict[str, Any], head_sha: str) -> dict[str, Any]:
    output = raw.get("output") if isinstance(raw.get("output"), dict) else {}
    summary = output.get("summary")
    if not isinstance(summary, str) or not summary.strip():
        summary = output.get("title")
    app_obj = raw.get("app") if isinstance(raw.get("app"), dict) else {}
    return {
        "id": str(raw.get("id", "")),
        "source": "check_run",
        "name": raw.get("name"),
        "app_slug": app_obj.get("slug"),
        "status": raw.get("status"),
        "conclusion": raw.get("conclusion"),
        "summary": sanitize_text(summary),
        "details_url": sanitize_url(raw.get("details_url") or raw.get("html_url")),
        "started_at": raw.get("started_at"),
        "completed_at": raw.get("completed_at"),
        "updated_at": raw.get("completed_at") or raw.get("started_at"),
        "head_sha": raw.get("head_sha") or head_sha,
    }


def _map_commit_status(raw: dict[str, Any], head_sha: str) -> dict[str, Any]:
    state = raw.get("state")
    state_norm = str(state).lower() if isinstance(state, str) else None
    if state_norm == "pending":
        status = "pending"
        conclusion = None
    elif state_norm in ("success", "failure", "error"):
        status = "completed"
        conclusion = state_norm
    else:
        status = state_norm
        conclusion = state_norm
    updated_at = raw.get("updated_at") or raw.get("created_at")
    return {
        "id": str(raw.get("id", "")),
        "source": "status",
        "name": raw.get("context"),
        "app_slug": None,
        "status": status,
        "conclusion": conclusion,
        "summary": sanitize_text(raw.get("description")),
        "details_url": sanitize_url(raw.get("target_url")),
        "started_at": raw.get("created_at"),
        "completed_at": updated_at if status == "completed" else None,
        "updated_at": updated_at,
        "head_sha": head_sha,
    }


def select_public_prs(
    pulls: list[dict[str, Any]], *, max_prs: int
) -> tuple[list[dict[str, Any]], list[int]]:
    """Filter public PRs, record non-public numbers, and prioritize open then closed by updated_at DESC."""
    public_open: list[dict[str, Any]] = []
    public_closed: list[dict[str, Any]] = []
    skipped_non_public: set[int] = set()
    seen: set[int] = set()

    for entry in pulls:
        if not isinstance(entry, dict):
            continue
        raw_num = entry.get("number")
        if not isinstance(raw_num, int) or isinstance(raw_num, bool) or raw_num <= 0:
            continue
        if raw_num in seen:
            continue
        seen.add(raw_num)
        if not _is_public_pull_input(entry):
            skipped_non_public.add(raw_num)
            continue
        state = str(entry.get("state") or "open").lower()
        if state == "open":
            public_open.append(entry)
        else:
            public_closed.append(entry)

    def _sort_key(e: dict[str, Any]) -> tuple[str, int]:
        ts = str(e.get("gh_updated_at") or e.get("updated_at") or "")
        return (ts, int(e["number"]))

    public_open.sort(key=_sort_key, reverse=True)
    public_closed.sort(key=_sort_key, reverse=True)
    selected = (public_open + public_closed)[:max_prs]
    return selected, sorted(skipped_non_public)


def fetch_and_export_pr_metadata(
    *,
    repo: str,
    pulls: list[dict[str, Any]],
    output_dir: str | Path | None,
    api_base: str = DEFAULT_API_BASE,
    token: str = "",
    max_prs: int = 40,
    max_pages_per_resource: int = 5,
    min_rate_remaining: int = 100,
    source_provenance: str = "github-hosted-sync",
    stale_after_seconds: int = 3600,
    dry_run: bool = False,
    client: GitHubRestClient | None = None,
) -> dict[str, Any]:
    """Fetch bounded PR metadata for public PRs and export via export_pr_metadata."""
    generated_at = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.000Z")
    rest = client or GitHubRestClient(api_base=api_base, token=token)
    api_root = rest.api_base

    # 1. Fail-closed repo visibility verification BEFORE fetching any PR data.
    repo_info, _link = rest.get_json(f"{api_root}/repos/{repo}")
    if not isinstance(repo_info, dict):
        raise RuntimeError(f"unexpected repo metadata payload for {repo}")

    raw_vis = repo_info.get("visibility")
    repo_vis = (
        str(raw_vis).strip().lower()
        if isinstance(raw_vis, str) and raw_vis.strip()
        else None
    )
    is_repo_private = (
        repo_info.get("private") is True or repo_info.get("private") is not False
    )
    if is_repo_private or repo_vis != "public":
        all_nums = sorted(
            {
                int(e["number"])
                for e in pulls
                if isinstance(e, dict)
                and isinstance(e.get("number"), int)
                and not isinstance(e.get("number"), bool)
                and int(e["number"]) > 0
            }
        )
        return {
            "ok": True,
            "repo": repo,
            "repo_visibility": repo_vis or "private",
            "purge_all_pulls_meta": True,
            "dry_run": bool(dry_run),
            "selected_count": 0,
            "exported_count": 0,
            "exported_numbers": [],
            "complete_numbers": [],
            "partial_numbers": [],
            "failed_pr_numbers": [],
            "skipped_non_public_count": len(all_nums),
            "skipped_non_public_numbers": all_nums,
            "rate_limit_remaining": rest.rate_limit_remaining,
            "rate_limit_stopped": False,
            "generated_at": generated_at,
        }

    raw_repo_id = repo_info.get("id")
    repo_id = (
        raw_repo_id
        if isinstance(raw_repo_id, int)
        and not isinstance(raw_repo_id, bool)
        and raw_repo_id > 0
        else None
    )

    selected, skipped_non_public = select_public_prs(pulls, max_prs=max_prs)
    fetched_pr_docs: list[dict[str, Any]] = []
    complete_numbers: list[int] = []
    partial_numbers: list[int] = []
    failed_pr_numbers: list[int] = []
    rate_limit_stopped = False

    for entry in selected:
        if (
            rest.rate_limit_remaining is not None
            and rest.rate_limit_remaining < min_rate_remaining
        ):
            rate_limit_stopped = True
            break

        number = int(entry["number"])
        head_sha = _extract_head_sha(entry)
        truncated_any = False
        error_any = False
        succeeded_endpoints = 0

        # 1. Issue comments
        issue_suffix = f"issues/{number}/comments"
        issue_raw, trunc, err, _env = rest.fetch_paginated(
            f"{api_root}/repos/{repo}/{issue_suffix}?per_page=100",
            allowed_prefixes=_allowed_prefixes(api_root, repo, repo_id, issue_suffix),
            max_pages=max_pages_per_resource,
        )
        if rest.last_pages_fetched > 0:
            succeeded_endpoints += 1
        truncated_any = truncated_any or trunc
        error_any = error_any or err

        # 2. Inline pull review comments
        review_comments_suffix = f"pulls/{number}/comments"
        review_comments_raw, trunc, err, _env = rest.fetch_paginated(
            f"{api_root}/repos/{repo}/{review_comments_suffix}?per_page=100",
            allowed_prefixes=_allowed_prefixes(
                api_root, repo, repo_id, review_comments_suffix
            ),
            max_pages=max_pages_per_resource,
        )
        if rest.last_pages_fetched > 0:
            succeeded_endpoints += 1
        truncated_any = truncated_any or trunc
        error_any = error_any or err

        # 3. Pull reviews
        reviews_suffix = f"pulls/{number}/reviews"
        reviews_raw, trunc, err, _env = rest.fetch_paginated(
            f"{api_root}/repos/{repo}/{reviews_suffix}?per_page=100",
            allowed_prefixes=_allowed_prefixes(api_root, repo, repo_id, reviews_suffix),
            max_pages=max_pages_per_resource,
        )
        if rest.last_pages_fetched > 0:
            succeeded_endpoints += 1
        truncated_any = truncated_any or trunc
        error_any = error_any or err

        # 4 & 5. Check runs + commit statuses for exact head_sha
        check_runs_raw: list[dict[str, Any]] = []
        statuses_raw: list[dict[str, Any]] = []
        status_sha = head_sha
        if head_sha:
            cr_suffix = f"commits/{head_sha}/check-runs"
            check_runs_raw, trunc, err, _env = rest.fetch_paginated(
                f"{api_root}/repos/{repo}/{cr_suffix}?per_page=100",
                allowed_prefixes=_allowed_prefixes(api_root, repo, repo_id, cr_suffix),
                max_pages=max_pages_per_resource,
                items_key="check_runs",
            )
            if rest.last_pages_fetched > 0:
                succeeded_endpoints += 1
            truncated_any = truncated_any or trunc
            error_any = error_any or err

            st_suffix = f"commits/{head_sha}/status"
            statuses_raw, trunc, err, st_env = rest.fetch_paginated(
                f"{api_root}/repos/{repo}/{st_suffix}?per_page=100",
                allowed_prefixes=_allowed_prefixes(api_root, repo, repo_id, st_suffix),
                max_pages=max_pages_per_resource,
                items_key="statuses",
            )
            if rest.last_pages_fetched > 0:
                succeeded_endpoints += 1
            truncated_any = truncated_any or trunc
            error_any = error_any or err
            if isinstance(st_env, dict) and isinstance(st_env.get("sha"), str):
                status_sha = st_env["sha"].lower()
        else:
            error_any = True

        # Do NOT export an empty "partial" manifest when 0 endpoints succeeded
        # (e.g., deleted PR returning 404 everywhere or total GitHub 500 outage)
        # so existing R2 manifests are never overwritten with empty arrays.
        if succeeded_endpoints == 0:
            failed_pr_numbers.append(number)
            continue

        completeness = (
            "complete" if (not truncated_any and not error_any) else "partial"
        )
        if completeness == "complete":
            complete_numbers.append(number)
        else:
            partial_numbers.append(number)

        comments = [_map_issue_comment(c) for c in issue_raw] + [
            _map_review_comment(c) for c in review_comments_raw
        ]
        reviews = [_map_review(r) for r in reviews_raw]
        checks: list[dict[str, Any]] = []
        if head_sha:
            checks.extend(_map_check_run(c, head_sha) for c in check_runs_raw)
            checks.extend(
                _map_commit_status(s, status_sha or head_sha) for s in statuses_raw
            )

        fetched_pr_docs.append(
            {
                "number": number,
                "visibility": "public",
                "head_sha": head_sha,
                "completeness": completeness,
                "comments": comments,
                "reviews": reviews,
                "checks": checks,
            }
        )

    export_summary = export_pr_metadata.export_pr_metadata(
        repo=repo,
        snapshot={"visibility": "public", "pulls": fetched_pr_docs},
        output_dir=output_dir,
        visibility="public",
        source_provenance=source_provenance,
        stale_after_seconds=stale_after_seconds,
        generated_at=generated_at,
        dry_run=dry_run,
    )

    combined_skipped = sorted(
        set(skipped_non_public)
        | set(export_summary.get("skipped_non_public_numbers") or [])
    )
    return {
        "ok": True,
        "repo": repo,
        "repo_visibility": "public",
        "purge_all_pulls_meta": False,
        "dry_run": bool(dry_run),
        "selected_count": len(selected),
        "exported_count": export_summary["exported_count"],
        "exported_numbers": export_summary["exported_numbers"],
        "complete_numbers": complete_numbers,
        "partial_numbers": partial_numbers,
        "failed_pr_numbers": failed_pr_numbers,
        "skipped_non_public_count": len(combined_skipped),
        "skipped_non_public_numbers": combined_skipped,
        "rate_limit_remaining": rest.rate_limit_remaining,
        "rate_limit_stopped": rate_limit_stopped,
        "generated_at": generated_at,
    }


def _load_pulls_json(path: Path) -> list[dict[str, Any]]:
    raw = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(raw, list):
        return [x for x in raw if isinstance(x, dict)]
    if isinstance(raw, dict) and isinstance(raw.get("pulls"), list):
        return [x for x in raw["pulls"] if isinstance(x, dict)]
    raise ValueError("pulls JSON must be a list or an object with a 'pulls' list")


def main(argv: list[str] | None = None) -> int:
    try:
        opts = parse_args(sys.argv[1:] if argv is None else argv)
    except UsageError as exc:
        print(f"fetch_pr_metadata.py: usage error: {exc}", file=sys.stderr)
        return 2

    if opts["help"]:
        print(__doc__.strip())
        return 0

    pulls_path = Path(opts["pulls_json"])
    if not pulls_path.is_file():
        print(
            f"fetch_pr_metadata.py: pulls JSON file not found: {pulls_path}",
            file=sys.stderr,
        )
        return 1

    try:
        pulls = _load_pulls_json(pulls_path)
    except (OSError, ValueError) as exc:
        print(f"fetch_pr_metadata.py: invalid --pulls-json: {exc}", file=sys.stderr)
        return 1

    token = ""
    if opts["token_env"]:
        token = os.environ.get(opts["token_env"], "").strip()

    try:
        summary = fetch_and_export_pr_metadata(
            repo=opts["repo"],
            pulls=pulls,
            output_dir=opts["output_dir"],
            api_base=opts["api_base"],
            token=token,
            max_prs=opts["max_prs"],
            max_pages_per_resource=opts["max_pages_per_resource"],
            min_rate_remaining=opts["min_rate_remaining"],
            source_provenance=opts["source_provenance"],
            stale_after_seconds=opts["stale_after_seconds"],
            dry_run=opts["dry_run"],
        )
    except (
        urllib.error.HTTPError,
        urllib.error.URLError,
        TimeoutError,
        OSError,
        RuntimeError,
        ValueError,
    ) as exc:
        print(f"fetch_pr_metadata.py: {opts['repo']}: {exc}", file=sys.stderr)
        return 1

    if not opts["dry_run"] and opts["summary_json"]:
        export_pr_metadata.write_json_atomic(Path(opts["summary_json"]), summary)

    print(json.dumps(summary))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
