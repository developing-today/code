#!/usr/bin/env python3
"""Publish one planned mirror to the Cloudflare rehost bucket (#8584, #32234).

Operator CLI contract (#3352): all flags are parsed strictly before any
filesystem, git, or rclone operation; unknown/abbreviated/invalid arguments
exit with code 2.

Command line:
    --repo OWNER/REPO [--bucket NAME] [--root PATH]
    [--include-pull-refs] [--allowed-fork-owners OWNER[,OWNER...]]
    [--pulls-metadata PATH] [--pulls-meta-dir DIR]
    [--pulls-meta-summary PATH] [--incremental]
    [--max-delta-chain N] [--max-delta-ratio F]
    [--max-tombstones N] [--max-retained-generations N]
    [--source-provenance github-hosted-sync|github-hosted-daily|manual]
    [--stale-after-seconds N] [--summary-json PATH]

The rclone remote `r2bak` must already be configured through its
environment variables; this command never reads or prints credentials.

What the rehost Worker serves is pre-generated here, per repo:

    <owner>/<repo>/packs/<pack-hash>.pack              base or delta pack
    <owner>/<repo>/generations/<gen_id>/manifest.json  immutable generation
    <owner>/<repo>/pulls.json                          optional PR snapshot
    <owner>/<repo>/pulls-meta/<N>.json                 optional public PR manifests
    <owner>/<repo>/refs.json                           v1-compatible index

Publish order is the consistency rule: any new pack(s) are uploaded and
read-back-verified first, the immutable generation manifest is uploaded
and read-back-verified next, optional pulls.json and validated public
pulls-meta/<N>.json manifests are uploaded and verified (with any
non-public pulls-meta objects purged), and refs.json (the commit point
the Worker trusts) is uploaded and read-back-verified last. After
refs.json verifies, old packs are pruned except those referenced by the
current or previous generation (including any base pack referenced by an
active delta pack).
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone

import bundle_cold
import export_pr_metadata
from ghb_common import backup_root, load_plan, mirror_path, valid_mirror

BUCKET_PART = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_-]*$")
PACK_NAME = re.compile(r"^[0-9a-f]{40,64}\.pack$")
OID_RE = re.compile(r"^[0-9a-f]{40}(?:[0-9a-f]{24})?$")
PULL_HEAD_RE = re.compile(r"^refs/pull/(\d+)/head$")
PULL_META_FILE_RE = re.compile(r"^([1-9]\d*)\.json$")
GENERATION_ID_RE = re.compile(r"^[0-9]{8}T[0-9]{6}Z-[0-9a-f]{7,12}-([0-9]{4,})$")
DEFAULT_BUCKET = "fleet-git-rehost"
DEFAULT_MAX_DELTA_CHAIN = 4
DEFAULT_MAX_DELTA_RATIO = 0.5
DEFAULT_MAX_TOMBSTONES = 500
DEFAULT_MAX_RETAINED_GENERATIONS = 20
DEFAULT_STALE_AFTER_SYNC = 3600
DEFAULT_STALE_AFTER_DAILY = 93600
VALID_PROVENANCE = ("github-hosted-sync", "github-hosted-daily", "manual")
# R2 quota: every multipart UploadPart is a Class A operation. rclone's
# default 5MiB S3 chunk turned one ~4.1GiB full pack into ~847 Class A
# ops per 15-minute sync (~3.4k/hour, 269% of the daily Class A pace,
# measured 2027-01-02). 128MiB chunks cut that to ~34 parts per pack;
# concurrency 2 bounds the in-flight chunk buffers on the runner.
RCLONE_UPLOAD_ARGS = (
    "--s3-chunk-size",
    "128M",
    "--s3-upload-concurrency",
    "2",
)
# Pack generation and transfers of the large fleet repos take far
# longer than the quick helper calls ghb_common.run bounds.
LONG_TIMEOUT_SECONDS = 3600


def _run(argv, timeout=LONG_TIMEOUT_SECONDS, input_text=None):
    try:
        # stdin is DEVNULL unless a finite bounded input_text string is
        # explicitly supplied: git pack-objects reads object names from
        # stdin when its revision arguments run out, so an inherited
        # stdin that never reaches EOF hangs the publish forever (found
        # live 2026-11-24: two proof runs blocked at 0 CPU until killed).
        kwargs = {
            "capture_output": True,
            "text": True,
            "timeout": timeout,
        }
        if input_text is None:
            kwargs["stdin"] = subprocess.DEVNULL
        else:
            kwargs["input"] = input_text
        result = subprocess.run(argv, **kwargs)
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"{argv[0]} timed out") from exc
    if result.returncode:
        detail = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(f"{' '.join(argv[:3])} failed: {detail[:400]}")
    return result.stdout.strip()


def _git(mirror, *args, timeout=LONG_TIMEOUT_SECONDS, input_text=None):
    if input_text is None:
        return _run(["git", "--git-dir", mirror, *args], timeout=timeout)
    return _run(
        ["git", "--git-dir", mirror, *args],
        timeout=timeout,
        input_text=input_text,
    )


def _sha256_file(path):
    digest = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _normalize_allowed_owners(allowed_fork_owners):
    if not allowed_fork_owners:
        return set()
    owners = set()
    for item in allowed_fork_owners:
        for part in str(item).split(","):
            cleaned = part.strip().lower()
            if cleaned:
                owners.add(cleaned)
    return owners


def _extract_head_repo(meta):
    head_repo = meta.get("head_repo")
    if isinstance(head_repo, str) and head_repo.strip():
        return head_repo.strip()
    head = meta.get("head")
    if isinstance(head, dict):
        repo_obj = head.get("repo")
        if isinstance(repo_obj, dict):
            full_name = repo_obj.get("full_name")
            if isinstance(full_name, str) and full_name.strip():
                return full_name.strip()
    return None


def _extract_is_private(meta):
    if (
        meta.get("head_repo_private") is True
        or meta.get("private") is True
        or meta.get("is_private_fork") is True
    ):
        return True
    vis = meta.get("visibility")
    if isinstance(vis, str) and vis.strip().lower() == "private":
        return True
    for side in ("head", "base"):
        side_obj = meta.get(side)
        if isinstance(side_obj, dict):
            repo_obj = side_obj.get("repo")
            if isinstance(repo_obj, dict):
                if repo_obj.get("private") is True:
                    return True
                rvis = repo_obj.get("visibility")
                if isinstance(rvis, str) and rvis.strip().lower() == "private":
                    return True
    return False


def _extract_visibility(meta, is_private):
    if is_private:
        return "private"
    candidates = [meta.get("visibility")]
    for side in ("head", "base"):
        side_obj = meta.get(side)
        if isinstance(side_obj, dict):
            repo_obj = side_obj.get("repo")
            if isinstance(repo_obj, dict):
                candidates.append(repo_obj.get("visibility"))
    normalized = [
        c.strip().lower() for c in candidates if isinstance(c, str) and c.strip()
    ]
    for vis in normalized:
        if vis != "public":
            return vis
    if normalized:
        return normalized[0]
    return "public"


def load_pulls_metadata(path):
    """Load and validate PR metadata JSON (list or {'pulls': [...]})."""
    with open(path, encoding="utf-8") as fh:
        raw = json.load(fh)
    if isinstance(raw, list):
        items = raw
    elif isinstance(raw, dict) and isinstance(raw.get("pulls"), list):
        items = raw["pulls"]
    else:
        raise ValueError(
            "pulls metadata JSON must be a list or an object with a 'pulls' list"
        )
    normalized = []
    for entry in items:
        if not isinstance(entry, dict):
            raise ValueError("each entry in pulls metadata must be an object")
        number = entry.get("number")
        if not isinstance(number, int) or isinstance(number, bool) or number <= 0:
            raise ValueError(f"invalid PR number in pulls metadata: {number!r}")
        normalized.append(entry)
    return normalized


def _index_pulls_metadata(pulls_metadata):
    if not pulls_metadata:
        return {}
    by_num = {}
    for entry in pulls_metadata:
        num = entry.get("number")
        if isinstance(num, int) and not isinstance(num, bool) and num > 0:
            by_num[num] = entry
    return by_num


def classify_pull_entry(meta, *, repo, allowed_fork_owners):
    """Evaluate fork/visibility isolation for one PR metadata record.

    Returns dict: {eligible, fork, untrusted, visibility, reason, head_repo}.
    Fail-closed: missing metadata, unknown head repo, private forks, and
    non-allowlisted fork owners are marked eligible=False, untrusted=True.
    """
    if not isinstance(meta, dict):
        return {
            "eligible": False,
            "fork": True,
            "untrusted": True,
            "visibility": "unknown",
            "reason": "missing_metadata",
            "head_repo": None,
        }
    allowed = _normalize_allowed_owners(allowed_fork_owners)
    repo_lower = (repo or "").strip().lower()
    head_repo = _extract_head_repo(meta)
    is_private = _extract_is_private(meta)
    visibility = _extract_visibility(meta, is_private)

    if head_repo and repo_lower and head_repo.lower() != repo_lower:
        is_fork = True
    elif "is_fork" in meta and isinstance(meta["is_fork"], bool):
        is_fork = meta["is_fork"]
    elif head_repo and repo_lower:
        is_fork = head_repo.lower() != repo_lower
    else:
        is_fork = True

    head_repo_obj = (
        meta["head"].get("repo")
        if isinstance(meta.get("head"), dict)
        and isinstance(meta["head"].get("repo"), dict)
        else None
    )
    base_repo_obj = (
        meta["base"].get("repo")
        if isinstance(meta.get("base"), dict)
        and isinstance(meta["base"].get("repo"), dict)
        else None
    )
    non_public_vis = None
    for candidate in (
        meta.get("visibility"),
        head_repo_obj.get("visibility") if head_repo_obj is not None else None,
        base_repo_obj.get("visibility") if base_repo_obj is not None else None,
    ):
        if isinstance(candidate, str) and candidate.strip().lower() in (
            "private",
            "internal",
            "restricted",
        ):
            non_public_vis = candidate.strip().lower()
            break

    if is_private or non_public_vis is not None:
        vis_out = "private" if is_private else non_public_vis
        reason = "private_fork" if is_fork else "non_public_visibility"
        return {
            "eligible": False,
            "fork": True,
            "untrusted": True,
            "visibility": vis_out,
            "reason": reason,
            "head_repo": head_repo,
        }
    if not head_repo:
        return {
            "eligible": False,
            "fork": True,
            "untrusted": True,
            "visibility": visibility if is_private else "unknown",
            "reason": "unknown_head_repo",
            "head_repo": None,
        }

    head_repo_lower = head_repo.lower()
    head_owner = head_repo_lower.split("/", 1)[0] if "/" in head_repo_lower else ""

    if not is_fork and repo_lower and head_repo_lower == repo_lower:
        return {
            "eligible": True,
            "fork": False,
            "untrusted": False,
            "visibility": visibility,
            "reason": "same_repo",
            "head_repo": head_repo,
        }
    if head_owner and head_owner in allowed:
        if is_private:
            return {
                "eligible": False,
                "fork": True,
                "untrusted": True,
                "visibility": "private",
                "reason": "private_fork",
                "head_repo": head_repo,
            }
        return {
            "eligible": True,
            "fork": True,
            "untrusted": False,
            "visibility": visibility,
            "reason": "allowlisted_fork",
            "head_repo": head_repo,
        }
    return {
        "eligible": False,
        "fork": True,
        "untrusted": True,
        "visibility": visibility,
        "reason": "untrusted_fork_owner",
        "head_repo": head_repo,
    }


def classify_refs(
    mirror,
    *,
    include_pull_refs=False,
    allowed_fork_owners=None,
    pulls_metadata=None,
    repo=None,
):
    """Return (head_ref, head, eligible_refs, excluded_pull_refs)."""
    head_ref = _git(mirror, "symbolic-ref", "HEAD")
    ref_prefixes = ["refs/heads", "refs/tags"]
    if include_pull_refs:
        ref_prefixes.append("refs/pull")
    listing = _git(
        mirror,
        "for-each-ref",
        "--format=%(refname) %(objectname) %(*objectname)",
        *ref_prefixes,
    )
    pull_meta_by_num = _index_pulls_metadata(pulls_metadata)
    eligible_refs = []
    excluded_pull_refs = []
    for line in listing.splitlines():
        fields = line.split(" ")
        if len(fields) < 2:
            raise RuntimeError(f"unexpected for-each-ref line: {line!r}")
        name = fields[0]
        oid = fields[1]
        peeled = fields[2] if len(fields) > 2 and fields[2] else None
        if name.startswith("refs/pull/"):
            if not include_pull_refs:
                continue
            match = PULL_HEAD_RE.fullmatch(name)
            if not match:
                continue
            pr_num = int(match.group(1))
            meta = pull_meta_by_num.get(pr_num)
            verdict = classify_pull_entry(
                meta, repo=repo, allowed_fork_owners=allowed_fork_owners
            )
            if verdict["eligible"]:
                eligible_refs.append(
                    {
                        "name": name,
                        "oid": oid,
                        "peeled": peeled,
                        "kind": "pull",
                        "eligible": True,
                        "fork": verdict["fork"],
                        "untrusted": False,
                        "visibility": verdict["visibility"],
                    }
                )
            else:
                excluded_pull_refs.append(
                    {
                        "name": name,
                        "eligible": False,
                        "fork": verdict["fork"],
                        "untrusted": True,
                        "visibility": verdict["visibility"],
                        "reason": verdict["reason"],
                    }
                )
            continue

        entry = {"name": name, "oid": oid, "peeled": peeled}
        if include_pull_refs:
            entry["kind"] = (
                "head"
                if name.startswith("refs/heads/")
                else "tag"
                if name.startswith("refs/tags/")
                else "other"
            )
            entry["eligible"] = True
            entry["fork"] = False
        eligible_refs.append(entry)

    if not eligible_refs:
        raise RuntimeError("mirror has no heads or tags to publish")
    head = next((r["oid"] for r in eligible_refs if r["name"] == head_ref), None)
    if head is None:
        raise RuntimeError(f"HEAD target {head_ref} is not among the published refs")
    return head_ref, head, eligible_refs, excluded_pull_refs


def collect_refs(
    mirror,
    *,
    include_pull_refs=False,
    allowed_fork_owners=None,
    pulls_metadata=None,
    repo=None,
):
    """(head_ref, head, refs) for advertisement: heads + tags (+ eligible PRs)."""
    head_ref, head, refs, _excluded = classify_refs(
        mirror,
        include_pull_refs=include_pull_refs,
        allowed_fork_owners=allowed_fork_owners,
        pulls_metadata=pulls_metadata,
        repo=repo,
    )
    return head_ref, head, refs


def _ref_oids(head, refs):
    oids = set()
    if isinstance(head, str) and OID_RE.fullmatch(head):
        oids.add(head)
    for ref in refs:
        oid = ref.get("oid")
        if isinstance(oid, str) and OID_RE.fullmatch(oid):
            oids.add(oid)
        peeled = ref.get("peeled")
        if isinstance(peeled, str) and OID_RE.fullmatch(peeled):
            oids.add(peeled)
    return sorted(oids)


def normalize_pulls_for_publish(
    pulls_metadata,
    *,
    repo,
    allowed_fork_owners,
    generated_at,
    source_provenance,
    stale_after_seconds,
):
    """Build IC-1 pulls.json payload, omitting private fork PR entries.

    Preserves PR `body` and `body_available` strictly for public PRs; fails
    closed (`body: None, body_available: False`) whenever visibility is not
    `"public"` or the PR/head repo is private.
    """
    out = []
    for entry in sorted(pulls_metadata, key=lambda e: e["number"]):
        verdict = classify_pull_entry(
            entry, repo=repo, allowed_fork_owners=allowed_fork_owners
        )
        if (
            verdict["visibility"] in ("private", "internal", "restricted")
            or entry.get("private") is True
            or entry.get("head_repo_private") is True
            or entry.get("is_private_fork") is True
        ):
            continue
        labels = entry.get("labels")
        if isinstance(labels, list):
            norm_labels = [
                lbl["name"]
                if isinstance(lbl, dict) and isinstance(lbl.get("name"), str)
                else str(lbl)
                for lbl in labels
            ]
        else:
            norm_labels = []
        author = entry.get("author")
        if not isinstance(author, str):
            user = entry.get("user")
            author = user.get("login", "") if isinstance(user, dict) else ""
        head_obj = entry.get("head") if isinstance(entry.get("head"), dict) else {}
        base_obj = entry.get("base") if isinstance(entry.get("base"), dict) else {}
        merged_at = entry.get("merged_at")
        merged = entry.get("merged")
        if not isinstance(merged, bool):
            merged = bool(merged_at)
        raw_body = entry.get("body")
        explicit_body_available = entry.get("body_available")
        head_repo_private = entry.get("head_repo_private") is True
        entry_private = (
            entry.get("private") is True or entry.get("is_private_fork") is True
        )
        is_public_body = (
            verdict["visibility"] == "public"
            and not entry_private
            and not head_repo_private
            and not (verdict["fork"] and head_repo_private)
        )
        if (
            is_public_body
            and isinstance(raw_body, str)
            and explicit_body_available is not False
        ):
            body_value = export_pr_metadata.sanitize_text(raw_body)
            body_available = True
        else:
            body_value = None
            body_available = False
        sanitized_title = export_pr_metadata.sanitize_text(
            str(entry.get("title") or "")
        )
        out.append(
            {
                "number": entry["number"],
                "title": sanitized_title if isinstance(sanitized_title, str) else "",
                "body": body_value,
                "body_available": body_available,
                "state": str(entry.get("state") or "open"),
                "draft": bool(entry.get("draft", False)),
                "merged": merged,
                "merged_at": merged_at if isinstance(merged_at, str) else None,
                "head_ref": str(entry.get("head_ref") or head_obj.get("ref") or ""),
                "head_sha": str(entry.get("head_sha") or head_obj.get("sha") or ""),
                "head_repo": verdict["head_repo"],
                "is_fork": verdict["fork"],
                "eligible": verdict["eligible"],
                "untrusted": verdict["untrusted"],
                "visibility": verdict["visibility"],
                "base_ref": str(entry.get("base_ref") or base_obj.get("ref") or ""),
                "labels": norm_labels,
                "author": author,
                "html_url": export_pr_metadata.sanitize_url(entry.get("html_url")),
                "gh_updated_at": str(
                    entry.get("gh_updated_at") or entry.get("updated_at") or ""
                ),
            }
        )
    return {
        "repo": repo,
        "generated_at": generated_at,
        "source_provenance": source_provenance,
        "stale_after_seconds": stale_after_seconds,
        "pulls": out,
    }


def load_pulls_meta_summary(path):
    """Load and validate an optional fetch_pr_metadata.py JSON summary."""
    with open(path, encoding="utf-8") as fh:
        raw = json.load(fh)
    if not isinstance(raw, dict):
        raise ValueError("pulls-meta summary JSON must be an object")
    skipped = raw.get("skipped_non_public_numbers")
    if skipped is not None:
        if not isinstance(skipped, list) or any(
            not isinstance(n, int) or isinstance(n, bool) or n <= 0 for n in skipped
        ):
            raise ValueError(
                "pulls-meta summary 'skipped_non_public_numbers' must be a list of positive ints"
            )
    return raw


def _collect_non_public_pull_numbers(
    pulls_metadata, *, repo, allowed_fork_owners, pulls_meta_summary=None
):
    numbers = set()
    if pulls_metadata:
        for entry in pulls_metadata:
            num = entry.get("number")
            if not isinstance(num, int) or isinstance(num, bool) or num <= 0:
                continue
            verdict = classify_pull_entry(
                entry, repo=repo, allowed_fork_owners=allowed_fork_owners
            )
            if (
                verdict["visibility"] != "public"
                or entry.get("private") is True
                or entry.get("head_repo_private") is True
                or entry.get("is_private_fork") is True
            ):
                numbers.add(num)
    if isinstance(pulls_meta_summary, dict):
        for num in pulls_meta_summary.get("skipped_non_public_numbers") or []:
            if isinstance(num, int) and not isinstance(num, bool) and num > 0:
                numbers.add(num)
    return numbers


def _validate_pull_meta_manifest(path, expected_repo, expected_number):
    try:
        with open(path, encoding="utf-8") as fh:
            doc = json.load(fh)
    except (OSError, ValueError):
        return False
    if not isinstance(doc, dict):
        return False
    if doc.get("repo") != expected_repo:
        return False
    if doc.get("number") != expected_number or isinstance(doc.get("number"), bool):
        return False
    if doc.get("visibility") != "public":
        return False
    if (
        doc.get("private") is True
        or doc.get("head_repo_private") is True
        or doc.get("is_private_fork") is True
    ):
        return False
    return True


def _sync_pulls_meta_to_r2(
    bucket,
    prefix,
    repo,
    staging,
    *,
    pulls_meta_dir=None,
    pulls_meta_summary=None,
    pulls_metadata=None,
    allowed_fork_owners=None,
):
    """Upload validated public pulls-meta/<N>.json manifests and purge non-public ones."""
    purge_all = bool(
        isinstance(pulls_meta_summary, dict)
        and pulls_meta_summary.get("purge_all_pulls_meta") is True
    )
    purge_numbers = _collect_non_public_pull_numbers(
        pulls_metadata,
        repo=repo,
        allowed_fork_owners=allowed_fork_owners,
        pulls_meta_summary=pulls_meta_summary,
    )
    exported_numbers = []
    purged_numbers = []

    if purge_all:
        listing = _lsf_optional(bucket, f"{prefix}/pulls-meta/")
        for raw in listing.splitlines():
            name = raw.strip()
            match = PULL_META_FILE_RE.fullmatch(name)
            if not match:
                continue
            _run(
                [
                    "rclone",
                    "deletefile",
                    _remote(bucket, f"{prefix}/pulls-meta/{name}"),
                ]
            )
            purged_numbers.append(int(match.group(1)))
        return exported_numbers, sorted(purged_numbers)

    if pulls_meta_dir is not None:
        owner, name = repo.split("/", 1)
        real_root = os.path.realpath(pulls_meta_dir)
        local_meta_dir = os.path.join(pulls_meta_dir, owner, name, "pulls-meta")
        if os.path.isdir(local_meta_dir) and not os.path.islink(local_meta_dir):
            real_meta_dir = os.path.realpath(local_meta_dir)
            try:
                dir_contained = (
                    os.path.commonpath([real_root, real_meta_dir]) == real_root
                )
            except ValueError:
                dir_contained = False
            if dir_contained:
                for filename in sorted(os.listdir(local_meta_dir)):
                    match = PULL_META_FILE_RE.fullmatch(filename)
                    if not match:
                        continue
                    pr_num = int(match.group(1))
                    local_file = os.path.join(local_meta_dir, filename)
                    if os.path.islink(local_file) or not os.path.isfile(local_file):
                        continue
                    real_file = os.path.realpath(local_file)
                    try:
                        file_contained = (
                            os.path.commonpath([real_meta_dir, real_file])
                            == real_meta_dir
                            and real_file != real_meta_dir
                        )
                    except ValueError:
                        file_contained = False
                    if not file_contained:
                        continue
                    if pr_num in purge_numbers or not _validate_pull_meta_manifest(
                        local_file, repo, pr_num
                    ):
                        purge_numbers.add(pr_num)
                        continue
                    _upload_and_verify_bytes(
                        bucket,
                        f"{prefix}/pulls-meta/{filename}",
                        local_file,
                        staging,
                        f"pulls-meta-{pr_num}",
                    )
                    exported_numbers.append(pr_num)

    if purge_numbers:
        listing = _lsf_optional(bucket, f"{prefix}/pulls-meta/")
        for raw in listing.splitlines():
            name = raw.strip()
            match = PULL_META_FILE_RE.fullmatch(name)
            if not match:
                continue
            pr_num = int(match.group(1))
            if pr_num in purge_numbers:
                _run(
                    [
                        "rclone",
                        "deletefile",
                        _remote(bucket, f"{prefix}/pulls-meta/{name}"),
                    ]
                )
                purged_numbers.append(pr_num)

    return sorted(exported_numbers), sorted(purged_numbers)


def make_generation_id(now_dt, head_oid, previous_gen_id=None):
    """Deterministic monotonic generation ID: <YYYYMMDDTHHMMSSZ>-<head8>-<seq>."""
    stamp = now_dt.astimezone(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    short_head = head_oid[:8]
    seq = 1
    if isinstance(previous_gen_id, str):
        match = GENERATION_ID_RE.fullmatch(previous_gen_id)
        if match:
            seq = int(match.group(1)) + 1
    return f"{stamp}-{short_head}-{seq:04d}"


def compute_tombstones(
    previous_doc,
    current_refs,
    deleted_at,
    max_tombstones=DEFAULT_MAX_TOMBSTONES,
):
    """Compute bounded tombstones for refs deleted since previous_doc.

    Invariants:
    - No ref currently present in current_refs appears in tombstones.
    - No duplicate ref names appear in tombstones.
    - len(tombstones) <= max_tombstones (keeps the most recent deletions).
    """
    current_names = {r["name"] for r in current_refs}
    by_ref = {}
    if isinstance(previous_doc, dict):
        prior_tombstones = previous_doc.get("tombstones")
        if isinstance(prior_tombstones, list):
            for entry in prior_tombstones:
                if (
                    isinstance(entry, dict)
                    and isinstance(entry.get("ref"), str)
                    and isinstance(entry.get("deleted_at"), str)
                    and isinstance(entry.get("last_oid"), str)
                ):
                    ref_name = entry["ref"]
                    if ref_name not in current_names:
                        by_ref[ref_name] = {
                            "ref": ref_name,
                            "deleted_at": entry["deleted_at"],
                            "last_oid": entry["last_oid"],
                        }
        prior_refs = previous_doc.get("refs")
        if isinstance(prior_refs, list):
            for entry in prior_refs:
                if (
                    isinstance(entry, dict)
                    and isinstance(entry.get("name"), str)
                    and isinstance(entry.get("oid"), str)
                ):
                    ref_name = entry["name"]
                    if ref_name not in current_names and ref_name not in by_ref:
                        by_ref[ref_name] = {
                            "ref": ref_name,
                            "deleted_at": deleted_at,
                            "last_oid": entry["oid"],
                        }
    ordered = sorted(by_ref.values(), key=lambda t: (t["deleted_at"], t["ref"]))
    if max_tombstones <= 0:
        return []
    return ordered[-max_tombstones:]


def build_pack(mirror, staging, revs=None):
    """One self-contained pack (all objects, or reachable from revs only)."""
    base = os.path.join(staging, "pack")
    if revs is None:
        pack_hash = _git(mirror, "pack-objects", "--all", "--delta-base-offset", base)
    else:
        revs_input = "\n".join(revs) + "\n"
        pack_hash = _git(
            mirror,
            "pack-objects",
            "--revs",
            "--delta-base-offset",
            base,
            input_text=revs_input,
        )
    pack_path = os.path.join(staging, f"pack-{pack_hash}.pack")
    if not os.path.isfile(pack_path):
        raise RuntimeError(f"pack-objects did not produce {pack_path}")
    return pack_path, pack_hash


def _valid_pack_entry(entry):
    if not isinstance(entry, dict):
        return False
    key = entry.get("key")
    size = entry.get("bytes")
    sha = entry.get("sha256")
    kind = entry.get("kind")
    if kind not in ("base", "delta", "full"):
        return False
    if not isinstance(key, str) or not PACK_NAME.fullmatch(os.path.basename(key)):
        return False
    if not isinstance(size, int) or isinstance(size, bool) or size < 0:
        return False
    if not isinstance(sha, str) or len(sha) != 64:
        return False
    return True


def _existing_oids_in_mirror(mirror, candidate_oids):
    valid = [
        oid for oid in candidate_oids if isinstance(oid, str) and OID_RE.fullmatch(oid)
    ]
    if not valid:
        return []
    output = _git(
        mirror,
        "cat-file",
        "--batch-check=%(objectname) %(objecttype)",
        input_text="\n".join(valid) + "\n",
    )
    found = []
    for line in output.splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[1] != "missing" and OID_RE.fullmatch(parts[0]):
            found.append(parts[0])
    return sorted(set(found))


def build_incremental_pack(
    mirror,
    staging,
    current_revs,
    current_tip_oids,
    previous_doc,
    available_packs,
    *,
    max_delta_chain=DEFAULT_MAX_DELTA_CHAIN,
    max_delta_ratio=DEFAULT_MAX_DELTA_RATIO,
):
    """Attempt a bounded incremental delta pack against previous_doc.

    Returns (result_dict, None) on success or (None, fallback_reason) when
    safety invariants require falling back to a full base pack.
    """
    if not isinstance(previous_doc, dict):
        return None, "no_previous_generation"
    prev_packs = previous_doc.get("packs")
    if not isinstance(prev_packs, list) or not prev_packs:
        return None, "no_previous_pack_chain"
    if not all(_valid_pack_entry(p) for p in prev_packs):
        return None, "invalid_previous_pack_chain"
    base_packs = [p for p in prev_packs if p["kind"] == "base"]
    if len(base_packs) != 1 or prev_packs[0]["kind"] != "base":
        return None, "invalid_base_pack_position"
    base_pack = base_packs[0]
    if base_pack["bytes"] <= 0:
        return None, "empty_base_pack"
    prev_deltas = [p for p in prev_packs if p["kind"] == "delta"]

    for pack in prev_packs:
        if os.path.basename(pack["key"]) not in available_packs:
            return None, f"missing_previous_pack:{os.path.basename(pack['key'])}"

    base_candidates = {
        oid
        for oid in (base_pack.get("covers_oids") or [])
        if isinstance(oid, str) and OID_RE.fullmatch(oid)
    }
    if not base_candidates:
        return None, "missing_base_pack_covers_oids"

    prev_candidates = set(base_candidates)
    if isinstance(previous_doc.get("head"), str):
        prev_candidates.add(previous_doc["head"])
    for ref in previous_doc.get("refs") or []:
        if isinstance(ref, dict):
            if isinstance(ref.get("oid"), str):
                prev_candidates.add(ref["oid"])
            if isinstance(ref.get("peeled"), str):
                prev_candidates.add(ref["peeled"])
    for pack in prev_packs:
        for oid in pack.get("covers_oids") or []:
            if isinstance(oid, str):
                prev_candidates.add(oid)

    try:
        prev_shared_oids = _existing_oids_in_mirror(mirror, sorted(prev_candidates))
        if prev_shared_oids:
            reuse_input = (
                "\n".join(current_revs)
                + "\n"
                + "\n".join(f"^{oid}" for oid in prev_shared_oids)
                + "\n"
            )
            reuse_listing = _git(
                mirror, "rev-list", "--objects", "--stdin", input_text=reuse_input
            )
            if not any(line.strip() for line in reuse_listing.splitlines()):
                # Ref-only update (e.g. deletion or branch alias to existing commit):
                # reuse previous pack chain without increasing chain length.
                return {
                    "reused": True,
                    "packs": [dict(p) for p in prev_packs],
                    "new_pack": None,
                    "pack_path": None,
                    "delta_chain_length": len(prev_deltas),
                }, None

        # Multi-hop delta-pack invariant: build every delta cumulatively against
        # `base_pack["covers_oids"]` ONLY (never mixing intermediate Gen N-2 OIDs).
        # Then `base_oids` is ALWAYS the exact conjunctive prerequisite set required
        # by `delta.pack`, and every tip in `covers_oids` is complete given
        # `objects(base_oids) ∪ objects(delta.pack)`.
        base_shared_oids = _existing_oids_in_mirror(mirror, sorted(base_candidates))
        if len(base_shared_oids) != len(base_candidates):
            return None, "base_oid_missing_in_mirror"
        if not base_shared_oids:
            return None, "no_shared_base_oids"

        rev_input = (
            "\n".join(current_revs)
            + "\n"
            + "\n".join(f"^{oid}" for oid in base_shared_oids)
            + "\n"
        )
        obj_listing = _git(
            mirror, "rev-list", "--objects", "--stdin", input_text=rev_input
        )
        obj_ids = []
        seen = set()
        for line in obj_listing.splitlines():
            if not line:
                continue
            oid = line.split(" ", 1)[0]
            if OID_RE.fullmatch(oid) and oid not in seen:
                seen.add(oid)
                obj_ids.append(oid)

        if not obj_ids:
            # All current objects are already contained in the base pack.
            return {
                "reused": True,
                "packs": [dict(p) for p in prev_packs],
                "new_pack": None,
                "pack_path": None,
                "delta_chain_length": len(prev_deltas),
            }, None

        if len(prev_deltas) >= max_delta_chain:
            return (
                None,
                f"delta_chain_limit_reached:{len(prev_deltas)}>={max_delta_chain}",
            )

        base_name = os.path.join(staging, "delta")
        delta_hash = _git(
            mirror,
            "pack-objects",
            "--delta-base-offset",
            base_name,
            input_text="\n".join(obj_ids) + "\n",
        )
        delta_path = os.path.join(staging, f"delta-{delta_hash}.pack")
        if not os.path.isfile(delta_path):
            return None, "delta_pack_missing"
        delta_bytes = os.path.getsize(delta_path)
        if delta_bytes <= 0:
            return None, "delta_pack_empty"
        if delta_bytes > base_pack["bytes"] * max_delta_ratio:
            return None, f"delta_ratio_exceeded:{delta_bytes}/{base_pack['bytes']}"

        # Verify delta pack is well-formed and indexable on its own.
        _git(mirror, "index-pack", delta_path)
        idx_path = delta_path[:-5] + ".idx"
        if os.path.isfile(idx_path):
            os.unlink(idx_path)

        delta_sha256 = _sha256_file(delta_path)
        new_delta = {
            "key": f"packs/{delta_hash}.pack",
            "bytes": delta_bytes,
            "sha256": delta_sha256,
            "kind": "delta",
            "base_oids": base_shared_oids,
            "covers_oids": sorted(current_tip_oids),
        }
        return {
            "reused": False,
            "packs": [dict(p) for p in prev_packs if p["kind"] != "full"] + [new_delta],
            "new_pack": new_delta,
            "pack_path": delta_path,
            "delta_chain_length": len(prev_deltas) + 1,
        }, None
    except (OSError, RuntimeError, ValueError) as exc:
        return None, f"incremental_error:{exc}"


def _remote(bucket, key):
    return f"r2bak:{bucket}/{key}"


def _download(bucket, key, dest):
    _run(["rclone", "copyto", _remote(bucket, key), dest])


def _upload_and_verify_file(bucket, key, local_path, staging, label):
    expected_sha = _sha256_file(local_path)
    _run(["rclone", "copyto", local_path, _remote(bucket, key), *RCLONE_UPLOAD_ARGS])
    readback = os.path.join(staging, f"{label}.readback")
    _download(bucket, key, readback)
    try:
        if _sha256_file(readback) != expected_sha:
            raise RuntimeError(f"downloaded R2 {label} SHA-256 does not match: {key}")
    finally:
        if os.path.exists(readback):
            os.unlink(readback)
    return expected_sha


def _upload_and_verify_bytes(bucket, key, local_path, staging, label):
    _run(["rclone", "copyto", local_path, _remote(bucket, key), *RCLONE_UPLOAD_ARGS])
    readback = os.path.join(staging, f"{label}.readback")
    _download(bucket, key, readback)
    try:
        with open(local_path, "rb") as fh:
            local_bytes = fh.read()
        with open(readback, "rb") as fh:
            if fh.read() != local_bytes:
                raise RuntimeError(f"downloaded R2 {label} does not match the upload")
    finally:
        if os.path.exists(readback):
            os.unlink(readback)


_MISSING_PREFIX_MARKERS = (
    "directory not found",
    "object not found",
    "no such file or directory",
    "doesn't exist",
    "nosuchkey",
)


def _lsf_optional(bucket, key_prefix):
    """Run rclone lsf, returning '' when the prefix does not exist yet."""
    try:
        return _run(["rclone", "lsf", _remote(bucket, key_prefix)])
    except RuntimeError as exc:
        lower = str(exc).lower()
        if any(marker in lower for marker in _MISSING_PREFIX_MARKERS):
            return ""
        raise


def _list_packs(bucket, prefix):
    listing = _lsf_optional(bucket, f"{prefix}/packs/")
    return {name.strip() for name in listing.splitlines() if name.strip()}


def _read_previous_doc(bucket, prefix, staging):
    """The refs.json currently published, or None when unpublished."""
    dest = os.path.join(staging, "previous-refs.json")
    try:
        _download(bucket, f"{prefix}/refs.json", dest)
    except RuntimeError:
        return None
    try:
        with open(dest, encoding="utf-8") as fh:
            doc = json.load(fh)
    except (OSError, ValueError):
        return None
    return doc if isinstance(doc, dict) else None


def _pack_names_from_doc(doc):
    names = set()
    if not isinstance(doc, dict):
        return names
    pack = doc.get("pack")
    if isinstance(pack, str) and pack:
        names.add(os.path.basename(pack))
    packs = doc.get("packs")
    if isinstance(packs, list):
        for entry in packs:
            if isinstance(entry, dict) and isinstance(entry.get("key"), str):
                names.add(os.path.basename(entry["key"]))
    return names


def _prune_packs(bucket, prefix, keep):
    listing = _run(["rclone", "lsf", _remote(bucket, f"{prefix}/packs/")])
    for name in listing.splitlines():
        name = name.strip()
        if name in keep or not PACK_NAME.fullmatch(name):
            continue
        _run(["rclone", "deletefile", _remote(bucket, f"{prefix}/packs/{name}")])


def _prune_generations(bucket, prefix, keep_ids, max_retained):
    try:
        listing = _run(["rclone", "lsf", _remote(bucket, f"{prefix}/generations/")])
    except RuntimeError:
        return
    gen_ids = []
    for raw in listing.splitlines():
        name = raw.strip().rstrip("/")
        match = GENERATION_ID_RE.fullmatch(name)
        if match:
            gen_ids.append((int(match.group(1)), name[:16], name))
    gen_ids.sort()
    ordered_names = [entry[2] for entry in gen_ids]
    retain = set(keep_ids)
    if max_retained > 0:
        retain.update(ordered_names[-max_retained:])
    for gen_id in ordered_names:
        if gen_id in retain:
            continue
        try:
            _run(
                [
                    "rclone",
                    "deletefile",
                    _remote(bucket, f"{prefix}/generations/{gen_id}/manifest.json"),
                ]
            )
        except RuntimeError:
            pass


def publish_repo(
    repo,
    root,
    bucket,
    *,
    include_pull_refs=False,
    allowed_fork_owners=None,
    pulls_metadata=None,
    pulls_meta_dir=None,
    pulls_meta_summary=None,
    incremental=False,
    max_delta_chain=DEFAULT_MAX_DELTA_CHAIN,
    max_delta_ratio=DEFAULT_MAX_DELTA_RATIO,
    max_tombstones=DEFAULT_MAX_TOMBSTONES,
    max_retained_generations=DEFAULT_MAX_RETAINED_GENERATIONS,
    source_provenance="github-hosted-daily",
    stale_after_seconds=None,
):
    """Publish one mirror; returns the verified refs document."""
    parts = repo.split("/")
    if len(parts) != 2 or not all(
        bundle_cold.REPO_PART.fullmatch(part) and ".." not in part for part in parts
    ):
        raise ValueError("repo must be OWNER/REPO using safe path components")
    if not BUCKET_PART.fullmatch(bucket):
        raise ValueError("bucket must be a safe R2 bucket name")
    if source_provenance not in VALID_PROVENANCE:
        raise ValueError(f"unsupported source_provenance: {source_provenance}")
    if stale_after_seconds is None:
        stale_after_seconds = (
            DEFAULT_STALE_AFTER_SYNC
            if source_provenance == "github-hosted-sync"
            else DEFAULT_STALE_AFTER_DAILY
        )
    if stale_after_seconds <= 0:
        raise ValueError("stale_after_seconds must be > 0")
    if max_delta_chain < 0:
        raise ValueError("max_delta_chain must be >= 0")
    if not (0.0 < max_delta_ratio <= 1.0):
        raise ValueError("max_delta_ratio must be in (0.0, 1.0]")
    if max_tombstones < 0:
        raise ValueError("max_tombstones must be >= 0")
    if max_retained_generations < 2:
        raise ValueError("max_retained_generations must be >= 2")

    plan, _problems = load_plan(root)
    if not any(item["repo"] == repo for item in plan):
        raise ValueError(f"{repo} is not in the backup plan")
    mirror = mirror_path(root, repo)
    if not valid_mirror(mirror):
        raise ValueError(f"{mirror} is not a valid mirror")

    prefix = f"{parts[0]}/{parts[1]}"
    staging_root = os.path.join(root, "rehost-staging", parts[0])
    os.makedirs(staging_root, exist_ok=True)
    staging = tempfile.mkdtemp(prefix=parts[1] + ".", dir=staging_root)
    publish_started = time.monotonic()
    try:
        previous = _read_previous_doc(bucket, prefix, staging)
        head_ref, head, refs, excluded_pull_refs = classify_refs(
            mirror,
            include_pull_refs=include_pull_refs,
            allowed_fork_owners=allowed_fork_owners,
            pulls_metadata=pulls_metadata,
            repo=repo,
        )
        now_dt = datetime.now(timezone.utc)
        generated_at = now_dt.isoformat().replace("+00:00", "Z")
        parent_generation_id = (
            previous.get("generation_id")
            if isinstance(previous, dict)
            and isinstance(previous.get("generation_id"), str)
            else None
        )
        generation_id = make_generation_id(now_dt, head, parent_generation_id)
        tombstones = compute_tombstones(
            previous, refs, generated_at, max_tombstones=max_tombstones
        )
        current_revs = sorted({head_ref} | {r["name"] for r in refs})
        current_tip_oids = _ref_oids(head, refs)
        pull_refs_count = sum(1 for r in refs if r["name"].startswith("refs/pull/"))

        inc_result = None
        fallback_reason = None
        if incremental:
            available_packs = _list_packs(bucket, prefix)
            inc_result, fallback_reason = build_incremental_pack(
                mirror,
                staging,
                current_revs,
                current_tip_oids,
                previous,
                available_packs,
                max_delta_chain=max_delta_chain,
                max_delta_ratio=max_delta_ratio,
            )

        if inc_result is not None:
            is_incremental = True
            packs = inc_result["packs"]
            delta_chain_length = inc_result["delta_chain_length"]
            if not inc_result["reused"] and inc_result["new_pack"] is not None:
                pack_key = f"{prefix}/{inc_result['new_pack']['key']}"
                _upload_and_verify_file(
                    bucket, pack_key, inc_result["pack_path"], staging, "delta-pack"
                )
            # Guarantee a self-contained Gen-N fallback pack whenever the base
            # pack does not already cover every current tip OID.
            tip_set = set(current_tip_oids)
            base_covers = set(packs[0].get("covers_oids") or [])
            has_covering_full = any(
                p["kind"] == "full"
                and tip_set.issubset(set(p.get("covers_oids") or []))
                for p in packs
            )
            if not tip_set.issubset(base_covers) and not has_covering_full:
                # Never pack objects exclusive to untrusted/excluded PR refs.
                revs_for_pack = current_revs if include_pull_refs else None
                full_path, full_hash = build_pack(mirror, staging, revs=revs_for_pack)
                full_key = f"{prefix}/packs/{full_hash}.pack"
                full_sha256 = _upload_and_verify_file(
                    bucket, full_key, full_path, staging, "full-fallback-pack"
                )
                full_bytes = os.path.getsize(full_path)
                full_entry = {
                    "key": f"packs/{full_hash}.pack",
                    "bytes": full_bytes,
                    "sha256": full_sha256,
                    "kind": "full",
                    "base_oids": [],
                    "covers_oids": current_tip_oids,
                }
                packs = [packs[0], full_entry] + [
                    p for p in packs[1:] if p["kind"] == "delta"
                ]
        else:
            is_incremental = False
            delta_chain_length = 0
            # Never pack objects exclusive to untrusted/excluded PR refs.
            revs_for_pack = current_revs if include_pull_refs else None
            pack_path, pack_hash = build_pack(mirror, staging, revs=revs_for_pack)
            pack_key = f"{prefix}/packs/{pack_hash}.pack"
            pack_sha256 = _upload_and_verify_file(
                bucket, pack_key, pack_path, staging, "pack"
            )
            pack_bytes = os.path.getsize(pack_path)
            packs = [
                {
                    "key": f"packs/{pack_hash}.pack",
                    "bytes": pack_bytes,
                    "sha256": pack_sha256,
                    "kind": "base",
                    "base_oids": [],
                    "covers_oids": current_tip_oids,
                }
            ]

        base_pack = packs[0]
        delta_pack_bytes = sum(p["bytes"] for p in packs if p["kind"] == "delta")
        full_fallback_packs = [p for p in packs if p["kind"] == "full"]
        if full_fallback_packs:
            full_fallback_pack_bytes = sum(p["bytes"] for p in full_fallback_packs)
        else:
            full_fallback_pack_bytes = base_pack["bytes"]
        total_pack_bytes = (
            base_pack["bytes"]
            + delta_pack_bytes
            + sum(p["bytes"] for p in full_fallback_packs)
        )
        publish_elapsed_seconds = round(time.monotonic() - publish_started, 3)

        # 1. Immutable generation manifest uploaded and SHA-256 read-back verified FIRST.
        manifest_doc = {
            "version": 1,
            "repo": repo,
            "generation_id": generation_id,
            "parent_generation_id": parent_generation_id,
            "incremental": is_incremental,
            "incremental_fallback_reason": fallback_reason,
            "head_ref": head_ref,
            "head": head,
            "pack": base_pack["key"],
            "pack_bytes": base_pack["bytes"],
            "pack_sha256": base_pack["sha256"],
            "base_pack_bytes": base_pack["bytes"],
            "delta_pack_bytes": delta_pack_bytes,
            "full_fallback_pack_bytes": full_fallback_pack_bytes,
            "total_pack_bytes": total_pack_bytes,
            "delta_chain_length": delta_chain_length,
            "publish_elapsed_seconds": publish_elapsed_seconds,
            "pull_refs_count": pull_refs_count,
            "excluded_pull_refs_count": len(excluded_pull_refs),
            "generated_at": generated_at,
            "source_provenance": source_provenance,
            "stale_after_seconds": stale_after_seconds,
            "packs": packs,
            "tombstones": tombstones,
            "refs": refs,
        }
        manifest_path = os.path.join(staging, "manifest.json")
        with open(manifest_path, "w", encoding="utf-8") as fh:
            json.dump(manifest_doc, fh, indent=2, sort_keys=True)
            fh.write("\n")
        manifest_key = f"{prefix}/generations/{generation_id}/manifest.json"
        existing_manifest = _lsf_optional(
            bucket, f"{prefix}/generations/{generation_id}/"
        )
        if "manifest.json" in existing_manifest.splitlines():
            raise RuntimeError(
                f"immutable generation manifest already exists: {manifest_key}"
            )
        _upload_and_verify_file(
            bucket, manifest_key, manifest_path, staging, "generation-manifest"
        )

        purge_all_pulls = bool(
            isinstance(pulls_meta_summary, dict)
            and pulls_meta_summary.get("purge_all_pulls_meta") is True
        )
        pulls_json_purged = False

        # 2. Optional pulls.json snapshot uploaded and verified before commit point.
        # When repo visibility became non-public (`purge_all_pulls_meta: True`),
        # skip uploading pulls.json and purge any stale `<prefix>/pulls.json`
        # from R2 BEFORE refs.json commits.
        if purge_all_pulls:
            existing_root = _lsf_optional(bucket, f"{prefix}/")
            if "pulls.json" in (line.strip() for line in existing_root.splitlines()):
                _run(["rclone", "deletefile", _remote(bucket, f"{prefix}/pulls.json")])
            pulls_json_purged = True
        elif pulls_metadata is not None:
            pulls_doc = normalize_pulls_for_publish(
                pulls_metadata,
                repo=repo,
                allowed_fork_owners=allowed_fork_owners,
                generated_at=generated_at,
                source_provenance=source_provenance,
                stale_after_seconds=stale_after_seconds,
            )
            pulls_path = os.path.join(staging, "pulls.json")
            with open(pulls_path, "w", encoding="utf-8") as fh:
                json.dump(pulls_doc, fh, indent=2, sort_keys=True)
                fh.write("\n")
            _upload_and_verify_bytes(
                bucket, f"{prefix}/pulls.json", pulls_path, staging, "pulls.json"
            )

        # 2.5 Optional per-PR pulls-meta/<N>.json manifests uploaded & verified
        # (and any non-public pulls-meta objects purged) BEFORE refs.json commits.
        pulls_meta_exported_numbers, _pulls_meta_purged_numbers = (
            _sync_pulls_meta_to_r2(
                bucket,
                prefix,
                repo,
                staging,
                pulls_meta_dir=pulls_meta_dir,
                pulls_meta_summary=pulls_meta_summary,
                pulls_metadata=pulls_metadata,
                allowed_fork_owners=allowed_fork_owners,
            )
        )

        # 3. refs.json last: it is the commit point of the publish.
        publish_elapsed_seconds = round(time.monotonic() - publish_started, 3)
        doc = {
            "version": 1,
            "repo": repo,
            "head_ref": head_ref,
            "head": head,
            "pack": base_pack["key"],
            "pack_bytes": base_pack["bytes"],
            "pack_sha256": base_pack["sha256"],
            "base_pack_bytes": base_pack["bytes"],
            "delta_pack_bytes": delta_pack_bytes,
            "full_fallback_pack_bytes": full_fallback_pack_bytes,
            "total_pack_bytes": total_pack_bytes,
            "delta_chain_length": delta_chain_length,
            "publish_elapsed_seconds": publish_elapsed_seconds,
            "generated_at": generated_at,
            "generation_id": generation_id,
            "parent_generation_id": parent_generation_id,
            "incremental": is_incremental,
            "pull_refs_count": pull_refs_count,
            "excluded_pull_refs_count": len(excluded_pull_refs),
            "pulls_meta_uploaded_count": len(pulls_meta_exported_numbers),
            "pulls_meta_exported_numbers": pulls_meta_exported_numbers,
            "pulls_json_purged": pulls_json_purged,
            "purge_all_pulls_meta": purge_all_pulls,
            "tombstones": tombstones,
            "source_provenance": source_provenance,
            "stale_after_seconds": stale_after_seconds,
            "packs": packs,
            "refs": refs,
        }
        doc_path = os.path.join(staging, "refs.json")
        with open(doc_path, "w", encoding="utf-8") as fh:
            json.dump(doc, fh, indent=2, sort_keys=True)
            fh.write("\n")
        _upload_and_verify_bytes(
            bucket, f"{prefix}/refs.json", doc_path, staging, "refs.json"
        )

        # 4. Safe pruning: keep all packs referenced by current OR previous
        # generation (which preserves every base pack referenced by an active delta).
        keep_packs = _pack_names_from_doc(doc) | _pack_names_from_doc(previous)
        _prune_packs(bucket, prefix, keep_packs)

        keep_gens = {generation_id}
        if parent_generation_id:
            keep_gens.add(parent_generation_id)
        _prune_generations(bucket, prefix, keep_gens, max_retained_generations)
        return doc
    finally:
        shutil.rmtree(staging, ignore_errors=True)


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--repo", required=True, help="planned repository as OWNER/REPO"
    )
    parser.add_argument("--bucket", default=DEFAULT_BUCKET, help="existing R2 bucket")
    parser.add_argument(
        "--root", help="backup tree root (defaults to configured backup_root)"
    )
    parser.add_argument(
        "--include-pull-refs",
        action="store_true",
        help="publish eligible refs/pull/<N>/head refs subject to fork/visibility isolation",
    )
    parser.add_argument(
        "--allowed-fork-owners",
        action="append",
        default=[],
        help="allowlisted fork owner login(s) (repeatable or comma-separated)",
    )
    parser.add_argument(
        "--pulls-metadata",
        help="optional JSON file containing PR metadata for fork isolation and pulls.json",
    )
    parser.add_argument(
        "--pulls-meta-dir",
        help="optional root directory containing exported <owner>/<repo>/pulls-meta/<N>.json manifests",
    )
    parser.add_argument(
        "--pulls-meta-summary",
        help="optional JSON summary from fetch_pr_metadata.py for non-public pulls-meta purging",
    )
    parser.add_argument(
        "--incremental",
        action="store_true",
        help="emit a bounded delta pack against the previous generation when safe",
    )
    parser.add_argument(
        "--max-delta-chain",
        type=int,
        default=DEFAULT_MAX_DELTA_CHAIN,
        help="maximum delta pack chain length before falling back to a base pack",
    )
    parser.add_argument(
        "--max-delta-ratio",
        type=float,
        default=DEFAULT_MAX_DELTA_RATIO,
        help="maximum delta pack size ratio relative to base pack before base fallback",
    )
    parser.add_argument(
        "--max-tombstones",
        type=int,
        default=DEFAULT_MAX_TOMBSTONES,
        help="maximum number of deleted-ref tombstones retained across generations",
    )
    parser.add_argument(
        "--max-retained-generations",
        type=int,
        default=DEFAULT_MAX_RETAINED_GENERATIONS,
        help="minimum number of recent generation manifests retained (at least 2)",
    )
    parser.add_argument(
        "--source-provenance",
        choices=VALID_PROVENANCE,
        default="github-hosted-daily",
        help="provenance tag recorded in manifests and refs.json",
    )
    parser.add_argument(
        "--stale-after-seconds",
        type=int,
        default=None,
        help="freshness staleness threshold in seconds",
    )
    parser.add_argument(
        "--summary-json",
        help="optional path to write a bounded JSON publish receipt",
    )
    return parser


def _validate_args(args):
    parts = args.repo.split("/")
    if len(parts) != 2 or not all(
        bundle_cold.REPO_PART.fullmatch(part) and ".." not in part for part in parts
    ):
        raise ValueError("--repo must be OWNER/REPO using safe path components")
    if not BUCKET_PART.fullmatch(args.bucket):
        raise ValueError("--bucket must be a safe R2 bucket name")
    if args.max_delta_chain < 0:
        raise ValueError("--max-delta-chain must be >= 0")
    if not (0.0 < args.max_delta_ratio <= 1.0):
        raise ValueError("--max-delta-ratio must be in (0.0, 1.0]")
    if args.max_tombstones < 0:
        raise ValueError("--max-tombstones must be >= 0")
    if args.max_retained_generations < 2:
        raise ValueError("--max-retained-generations must be >= 2")
    if args.stale_after_seconds is not None and args.stale_after_seconds <= 0:
        raise ValueError("--stale-after-seconds must be > 0")


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    try:
        args = _parser().parse_args(argv)
    except SystemExit as exc:
        # argparse exits 2 on unaccounted input and 0 on --help (#3352).
        return int(exc.code or 0)
    try:
        _validate_args(args)
    except ValueError as exc:
        print(f"github-backup: invalid argument: {exc}", file=sys.stderr)
        return 2

    pulls_metadata = None
    if args.pulls_metadata:
        try:
            pulls_metadata = load_pulls_metadata(args.pulls_metadata)
        except (OSError, ValueError) as exc:
            print(f"github-backup: invalid --pulls-metadata: {exc}", file=sys.stderr)
            return 2

    pulls_meta_dir = None
    if args.pulls_meta_dir:
        pulls_meta_dir = os.path.abspath(os.path.expanduser(args.pulls_meta_dir))
        if not os.path.isdir(pulls_meta_dir):
            print(
                f"github-backup: invalid --pulls-meta-dir: not a directory: {pulls_meta_dir}",
                file=sys.stderr,
            )
            return 2

    pulls_meta_summary = None
    if args.pulls_meta_summary:
        try:
            pulls_meta_summary = load_pulls_meta_summary(args.pulls_meta_summary)
        except (OSError, ValueError) as exc:
            print(
                f"github-backup: invalid --pulls-meta-summary: {exc}", file=sys.stderr
            )
            return 2

    root = (
        os.path.abspath(os.path.expanduser(args.root)) if args.root else backup_root()
    )
    try:
        doc = publish_repo(
            args.repo,
            root,
            args.bucket,
            include_pull_refs=args.include_pull_refs,
            allowed_fork_owners=args.allowed_fork_owners,
            pulls_metadata=pulls_metadata,
            pulls_meta_dir=pulls_meta_dir,
            pulls_meta_summary=pulls_meta_summary,
            incremental=args.incremental,
            max_delta_chain=args.max_delta_chain,
            max_delta_ratio=args.max_delta_ratio,
            max_tombstones=args.max_tombstones,
            max_retained_generations=args.max_retained_generations,
            source_provenance=args.source_provenance,
            stale_after_seconds=args.stale_after_seconds,
        )
    except (OSError, RuntimeError, ValueError) as exc:
        print(f"github-backup: {args.repo}: {exc}", file=sys.stderr)
        return 1

    if args.summary_json:
        newest_delta = next(
            (p for p in reversed(doc.get("packs") or []) if p.get("kind") == "delta"),
            None,
        )
        delta_base_oids = (
            list(newest_delta.get("base_oids") or []) if newest_delta else []
        )
        summary = {
            "repo": doc["repo"],
            "generation_id": doc["generation_id"],
            "parent_generation_id": doc["parent_generation_id"],
            "head_ref": doc["head_ref"],
            "head": doc["head"],
            "incremental": doc["incremental"],
            "delta_chain_length": doc["delta_chain_length"],
            "delta_base_oids_count": len(delta_base_oids),
            "pack": doc["pack"],
            "pack_bytes": doc["pack_bytes"],
            "base_pack_bytes": doc["base_pack_bytes"],
            "delta_pack_bytes": doc["delta_pack_bytes"],
            "full_fallback_pack_bytes": doc["full_fallback_pack_bytes"],
            "total_pack_bytes": doc["total_pack_bytes"],
            "publish_elapsed_seconds": doc["publish_elapsed_seconds"],
            "refs_count": len(doc["refs"]),
            "pull_refs_count": doc["pull_refs_count"],
            "excluded_pull_refs_count": doc["excluded_pull_refs_count"],
            "pulls_meta_uploaded_count": doc.get("pulls_meta_uploaded_count", 0),
            "pulls_meta_exported_numbers": doc.get("pulls_meta_exported_numbers", []),
            "pulls_json_purged": doc.get("pulls_json_purged", False),
            "purge_all_pulls_meta": doc.get("purge_all_pulls_meta", False),
            "tombstones_count": len(doc["tombstones"]),
            "source_provenance": doc["source_provenance"],
            "generated_at": doc["generated_at"],
        }
        if 0 < len(delta_base_oids) <= 32:
            summary["delta_base_oids"] = delta_base_oids
        os.makedirs(os.path.dirname(os.path.abspath(args.summary_json)), exist_ok=True)
        with open(args.summary_json, "w", encoding="utf-8") as fh:
            json.dump(summary, fh, indent=2, sort_keys=True)
            fh.write("\n")

    print(
        f"github-backup: {args.repo}: verified rehost publish "
        f"({doc['head']}, gen {doc['generation_id']}, pack {doc['pack']}, "
        f"{len(doc['refs'])} refs, incremental={doc['incremental']})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
