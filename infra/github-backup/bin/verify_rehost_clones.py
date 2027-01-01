#!/usr/bin/env python3
"""Verify every live rehost endpoint against its reconstructed source mirror.

Operator CLI contract (#3352): all flags are parsed strictly before creating
a temporary directory or starting any git or HTTP subprocess. Unknown,
abbreviated, missing-value, or invalid arguments exit with code 2.

Command line:
    --root PATH [--repo OWNER/REPO] [--base-url URL]
    [--include-pull-refs] [--allowed-fork-owners OWNER[,OWNER...]]
    [--pulls-metadata PATH] [--pulls-meta-dir DIR]
    [--publish-summary PATH] [--verify-mode auto|full|incremental]
    [--large-pack-threshold-bytes INT]
    [--check-api] [--expected-generation-id ID]
    [--summary-json PATH]

Verification contract:
  1. Always runs real `git ls-remote --symref <base-url>/<repo>` and asserts
     exact equality of HEAD symref, HEAD oid, heads/tags (with peeled targets),
     and eligible refs/pull/<N>/head (when --include-pull-refs is enabled),
     with zero leaked tombstoned or private/untrusted fork refs.
  2. For small/normal repos (< --large-pack-threshold-bytes) or
     `--verify-mode full`, performs a full cold `git clone --bare --quiet`
     (plus PR ref fetch when enabled) and checks full local ref equality.
  3. For multi-GB repos (>= --large-pack-threshold-bytes) under `auto` or
     `incremental`, runs either a real Git incremental delta `git fetch`
     (when a bounded commit-only delta base set applies) or a bounded
     Git Smart-HTTP `POST /git-upload-pack` header probe validating HTTP 200,
     `application/x-git-upload-pack-result`, `0008NAK\\n`, `PACK` magic,
     version (2 or 3), and non-zero object count without triggering a 90s
     Worker timeout on multi-GB streams.
  4. When --check-api is passed, validates `/api/v1/<owner>/<repo>/status`,
     `/api/v1/<owner>/<repo>/pulls?limit=5` (when --pulls-metadata is given),
     and up to 3 exported PRs' `/pulls/<N>/{comments,reviews,checks}` endpoints
     (when --pulls-meta-dir is given).
"""

import argparse
import contextlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request

import bundle_cold
import rehost_publish
from ghb_common import mirror_path, valid_mirror
from plain_mirror import FLEET_REPOS

BASE_URL = "https://git.security.cab"
VERIFIER_USER_AGENT = "fleet-verify-rehost-clones/1.0"
CLONE_TIMEOUT_SECONDS = 3600
API_TIMEOUT_SECONDS = 30
UPLOAD_PACK_PROBE_TIMEOUT_SECONDS = 30
DEFAULT_LARGE_PACK_THRESHOLD_BYTES = 1073741824  # 1 GiB
MAX_INCREMENTAL_FETCH_BASE_OIDS = 32
MAX_PULLS_META_API_SAMPLES = 3
CLEANUP_ATTEMPTS = 5
CLEANUP_RETRY_SECONDS = 0.25
VALID_VERIFY_MODES = ("auto", "full", "incremental")
PRESERVED_SYNC_FILENAME = "rehost-preserved-sync.json"

OID_RE = re.compile(r"^[0-9a-f]{40}(?:[0-9a-f]{24})?$")
PULL_META_FILE_RE = re.compile(r"^([1-9]\d*)\.json$")

# A verify clone is thrown away seconds after it is made, so git's automatic
# housekeeping is pure cost here — and worse, it is a race: since git 2.47,
# clone/fetch detach auto-maintenance into the background
# (maintenance.autoDetach), and the detached process keeps writing into the
# fresh clone (gc.log, commit-graphs, repacked objects) after the foreground
# command returns. Deleting the clone in that window fails with ENOTEMPTY
# (#32430, run 51929582944). Disable every flavour of automatic background
# work for every git command this script runs.
GIT_CONFIG_FLAGS = (
    "-c",
    "gc.auto=0",
    "-c",
    "maintenance.auto=false",
    "-c",
    "maintenance.autoDetach=false",
)


def _format_git_error_detail(stderr_text, stdout_text, max_chars=800):
    """Preserve both head and tail of git output so fatal: lines are never hidden."""
    detail = (stderr_text or "").strip() or (stdout_text or "").strip()
    if len(detail) <= max_chars:
        return detail
    head_len = max_chars // 3
    tail_len = max_chars - head_len - 5
    return f"{detail[:head_len]} ... {detail[-tail_len:]}"


def _run_git(args):
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0")
    try:
        result = subprocess.run(
            ["git", *GIT_CONFIG_FLAGS, *args],
            capture_output=True,
            text=True,
            timeout=CLONE_TIMEOUT_SECONDS,
            stdin=subprocess.DEVNULL,
            env=env,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"git {' '.join(args[:3])} timed out") from exc
    if result.returncode:
        detail = _format_git_error_detail(result.stderr, result.stdout)
        raise RuntimeError(f"git {' '.join(args[:3])} failed: {detail}")
    return result.stdout.strip()


def _remove_tree(path):
    """Remove a throwaway tree; retry transient failures, never raise.

    Deleting a directory another process is still writing into fails with
    ENOTEMPTY (#32430): a short retry lets a lingering writer finish, and if
    the tree still resists, the caller must not learn about it as a failed
    verification — the tree lives under a unique per-run staging root, so the
    next run starts empty regardless. A leftover is reported on stderr with
    its path instead of flipping a completed verify to FAILED.
    """
    for attempt in range(CLEANUP_ATTEMPTS):
        try:
            shutil.rmtree(path)
            return True
        except FileNotFoundError:
            return True
        except OSError:
            if attempt + 1 < CLEANUP_ATTEMPTS:
                time.sleep(CLEANUP_RETRY_SECONDS * (attempt + 1))
    print(
        f"github-backup: warning: could not remove temporary tree {path}; "
        "leaving it for the OS temp reaper",
        file=sys.stderr,
    )
    return False


@contextlib.contextmanager
def _temp_workspace(prefix, dir=None):
    """Unique temp directory whose cleanup can never raise (see _remove_tree)."""
    path = tempfile.mkdtemp(prefix=prefix, dir=dir)
    try:
        yield path
    finally:
        _remove_tree(path)


def _validate_repo_name(repo):
    parts = repo.split("/")
    if len(parts) != 2 or not all(
        bundle_cold.REPO_PART.fullmatch(part) for part in parts
    ):
        raise ValueError(
            f"repo must be OWNER/REPO using safe path components: {repo!r}"
        )


def _validate_base_url(url):
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme not in ("https", "http") or not parsed.netloc:
        raise ValueError(f"--base-url must be an http(s) URL: {url!r}")
    return url.rstrip("/")


def _load_json_object(path, label):
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    if not isinstance(doc, dict):
        raise ValueError(f"{label} must be a JSON object: {path}")
    return doc


def _load_preserved_sync_map(root):
    marker = os.path.join(root, PRESERVED_SYNC_FILENAME)
    if not os.path.isfile(marker):
        return {}
    try:
        doc = _load_json_object(marker, PRESERVED_SYNC_FILENAME)
    except (OSError, ValueError):
        return {}
    return doc


def _fetch_json_api(url, label):
    req = urllib.request.Request(
        url, headers={"Accept": "application/json", "User-Agent": VERIFIER_USER_AGENT}
    )
    try:
        with urllib.request.urlopen(req, timeout=API_TIMEOUT_SECONDS) as resp:
            status_code = resp.getcode()
            body = resp.read().decode("utf-8")
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")[:300]
        raise RuntimeError(f"{label} returned HTTP {exc.code}: {detail}") from exc
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        raise RuntimeError(f"{label} request failed: {exc}") from exc
    if status_code != 200:
        raise RuntimeError(f"{label} returned HTTP {status_code}")
    try:
        doc = json.loads(body)
    except ValueError as exc:
        raise RuntimeError(f"{label} returned invalid JSON") from exc
    if not isinstance(doc, dict):
        raise RuntimeError(f"{label} returned non-object JSON")
    return doc


def _fetch_status_api(base_url, repo):
    url = f"{base_url.rstrip('/')}/api/v1/{repo}/status"
    return _fetch_json_api(url, f"status API for {repo}")


def verify_api_status(
    base_url,
    repo,
    expected_head_ref,
    expected_head,
    *,
    expected_pull_refs_count=None,
    expected_generation_id=None,
    status_doc=None,
):
    """Validate /api/v1/<owner>/<repo>/status against expected source mirror."""
    doc = status_doc if status_doc is not None else _fetch_status_api(base_url, repo)
    if doc.get("ok") is not True:
        raise RuntimeError(f"status API ok != true for {repo}: {doc!r}")
    if doc.get("repo") != repo:
        raise RuntimeError(
            f"status API repo mismatch: expected {repo}, got {doc.get('repo')!r}"
        )
    if doc.get("read_only") is not True:
        raise RuntimeError(
            f"status API read_only != true for {repo}: {doc.get('read_only')!r}"
        )
    if doc.get("head") != expected_head:
        raise RuntimeError(
            f"status API head mismatch for {repo}: "
            f"expected {expected_head}, got {doc.get('head')!r}"
        )
    if doc.get("head_ref") != expected_head_ref:
        raise RuntimeError(
            f"status API head_ref mismatch for {repo}: "
            f"expected {expected_head_ref}, got {doc.get('head_ref')!r}"
        )
    if doc.get("stale") is not False:
        raise RuntimeError(
            f"status API stale != false for {repo}: {doc.get('stale')!r}"
        )
    gen_id = doc.get("generation_id")
    if expected_generation_id is not None and gen_id != expected_generation_id:
        raise RuntimeError(
            f"status API generation_id mismatch for {repo}: "
            f"expected {expected_generation_id!r}, got {gen_id!r}"
        )
    if "tombstones_count" in doc:
        tc = doc["tombstones_count"]
        if not isinstance(tc, int) or isinstance(tc, bool) or tc < 0:
            raise RuntimeError(
                f"status API invalid tombstones_count for {repo}: {tc!r}"
            )
    if expected_pull_refs_count is not None and "pull_refs_count" in doc:
        prc = doc["pull_refs_count"]
        if prc != expected_pull_refs_count:
            raise RuntimeError(
                f"status API pull_refs_count mismatch for {repo}: "
                f"expected {expected_pull_refs_count}, got {prc!r}"
            )
    return doc


def _public_pr_body_numbers(pulls_metadata, *, repo, allowed_fork_owners):
    """Return mapping of public PR number -> expected body string when present."""
    expected = {}
    for entry in pulls_metadata or []:
        if not isinstance(entry, dict):
            continue
        num = entry.get("number")
        if not isinstance(num, int) or isinstance(num, bool) or num <= 0:
            continue
        verdict = rehost_publish.classify_pull_entry(
            entry, repo=repo, allowed_fork_owners=allowed_fork_owners
        )
        if (
            verdict["visibility"] != "public"
            or entry.get("private") is True
            or entry.get("head_repo_private") is True
            or entry.get("is_private_fork") is True
        ):
            continue
        if (
            isinstance(entry.get("body"), str)
            and entry.get("body_available") is not False
        ):
            expected[num] = entry["body"]
    return expected


def verify_api_pulls(
    base_url,
    repo,
    pulls_metadata,
    *,
    allowed_fork_owners=None,
    publish_summary=None,
):
    """Validate /api/v1/<owner>/<repo>/pulls?limit=5 freshness and PR body parity."""
    url = f"{base_url.rstrip('/')}/api/v1/{repo}/pulls?limit=5"
    doc = _fetch_json_api(url, f"pulls API for {repo}")
    if doc.get("ok") is not True:
        raise RuntimeError(f"pulls API ok != true for {repo}: {doc!r}")

    summary_matches = isinstance(publish_summary, dict) and publish_summary.get(
        "repo"
    ) in (None, repo)
    purged = bool(
        summary_matches
        and (
            publish_summary.get("purge_all_pulls_meta") is True
            or publish_summary.get("pulls_json_purged") is True
        )
    )
    if purged:
        if doc.get("source") != "unavailable" or doc.get("pulls") != []:
            raise RuntimeError(
                f"pulls API must be unavailable/empty after non-public purge for {repo}: {doc!r}"
            )
        return doc

    if doc.get("source") != "pulls_manifest":
        raise RuntimeError(
            f"pulls API source mismatch for {repo}: "
            f"expected 'pulls_manifest', got {doc.get('source')!r}"
        )
    if doc.get("stale") is not False:
        raise RuntimeError(f"pulls API stale != false for {repo}: {doc.get('stale')!r}")
    gen_at = doc.get("generated_at")
    if not isinstance(gen_at, str) or not gen_at.strip():
        raise RuntimeError(f"pulls API missing fresh generated_at for {repo}")
    pulls_list = doc.get("pulls")
    if not isinstance(pulls_list, list):
        raise RuntimeError(f"pulls API missing pulls list for {repo}")

    expected_bodies = _public_pr_body_numbers(
        pulls_metadata, repo=repo, allowed_fork_owners=allowed_fork_owners
    )
    if not expected_bodies:
        return doc

    checked_body = False
    for item in pulls_list:
        if not isinstance(item, dict):
            continue
        num = item.get("number")
        if num in expected_bodies:
            if item.get("body_available") is not True or not isinstance(
                item.get("body"), str
            ):
                raise RuntimeError(
                    f"pulls API missing body/body_available for public PR #{num} in {repo}"
                )
            checked_body = True

    if not checked_body:
        # None of the top-5 open PRs carried a string body (e.g. only closed PRs
        # or older PRs did): verify one public PR with a body directly via /pulls/<N>.
        sample_num = max(expected_bodies)
        detail = _fetch_json_api(
            f"{base_url.rstrip('/')}/api/v1/{repo}/pulls/{sample_num}",
            f"pull #{sample_num} API for {repo}",
        )
        if (
            detail.get("ok") is not True
            or detail.get("stale") is not False
            or detail.get("body_available") is not True
            or not isinstance(detail.get("body"), str)
        ):
            raise RuntimeError(
                f"pull #{sample_num} API failed body/body_available check for {repo}: {detail!r}"
            )
    return doc


def _discover_exported_pull_meta_numbers(pulls_meta_dir, repo):
    if not pulls_meta_dir:
        return []
    owner, name = repo.split("/", 1)
    meta_dir = os.path.join(pulls_meta_dir, owner, name, "pulls-meta")
    if not os.path.isdir(meta_dir):
        return []
    nums = []
    for entry in os.listdir(meta_dir):
        match = PULL_META_FILE_RE.fullmatch(entry)
        if match and os.path.isfile(os.path.join(meta_dir, entry)):
            nums.append(int(match.group(1)))
    return sorted(nums, reverse=True)


def verify_api_pulls_meta(
    base_url,
    repo,
    pulls_meta_dir,
    *,
    max_samples=MAX_PULLS_META_API_SAMPLES,
    publish_summary=None,
):
    """Verify /pulls/<N>/{comments,reviews,checks} for up to 3 exported PR manifests."""
    summary_matches = isinstance(publish_summary, dict) and publish_summary.get(
        "repo"
    ) in (None, repo)
    if summary_matches and (
        publish_summary.get("purge_all_pulls_meta") is True
        or publish_summary.get("pulls_json_purged") is True
    ):
        return []
    if summary_matches and isinstance(
        publish_summary.get("pulls_meta_exported_numbers"), list
    ):
        exported_nums = sorted(
            {
                int(n)
                for n in publish_summary["pulls_meta_exported_numbers"]
                if isinstance(n, int) and not isinstance(n, bool) and n > 0
            },
            reverse=True,
        )
    else:
        exported_nums = _discover_exported_pull_meta_numbers(pulls_meta_dir, repo)
    sampled = exported_nums[:max_samples]
    for num in sampled:
        for sub in ("comments", "reviews", "checks"):
            url = f"{base_url.rstrip('/')}/api/v1/{repo}/pulls/{num}/{sub}?limit=5"
            doc = _fetch_json_api(url, f"pulls/{num}/{sub} API for {repo}")
            if doc.get("ok") is not True:
                raise RuntimeError(
                    f"pulls/{num}/{sub} API ok != true for {repo}: {doc!r}"
                )
            if doc.get("source") != "pulls_meta_manifest":
                raise RuntimeError(
                    f"pulls/{num}/{sub} API source mismatch for {repo}: "
                    f"expected 'pulls_meta_manifest', got {doc.get('source')!r}"
                )
            if doc.get("completeness") not in ("complete", "partial"):
                raise RuntimeError(
                    f"pulls/{num}/{sub} API unexpected completeness for {repo}: "
                    f"{doc.get('completeness')!r}"
                )
            if doc.get("stale") is not False:
                raise RuntimeError(
                    f"pulls/{num}/{sub} API stale != false for {repo}: {doc.get('stale')!r}"
                )
    return sampled


def _canonical_ref_tuples(refs_list):
    return sorted((r["name"], r["oid"], r.get("peeled")) for r in refs_list)


def parse_ls_remote_symref(output):
    """Parse `git ls-remote --symref` output into (head_ref, head_oid, refs_list)."""
    head_ref = None
    head_oid = None
    by_name = {}
    peeled_by_name = {}
    for raw_line in (output or "").splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if line.startswith("ref: "):
            parts = line[len("ref: ") :].split("\t")
            if len(parts) == 2 and parts[1] == "HEAD":
                head_ref = parts[0].strip()
            continue
        parts = line.split("\t")
        if len(parts) != 2:
            parts = line.split()
        if len(parts) != 2:
            continue
        oid, refname = parts[0].strip(), parts[1].strip()
        if refname == "HEAD":
            head_oid = oid
            continue
        if refname.endswith("^{}"):
            peeled_by_name[refname[:-3]] = oid
            continue
        by_name[refname] = oid

    refs = [
        {"name": name, "oid": oid, "peeled": peeled_by_name.get(name)}
        for name, oid in sorted(by_name.items())
    ]
    return head_ref, head_oid, refs


def _filter_ls_remote_refs(refs, *, include_pull_refs):
    out = []
    for ref in refs:
        name = ref["name"]
        if name.startswith(("refs/heads/", "refs/tags/")):
            out.append(ref)
        elif include_pull_refs and name.startswith("refs/pull/"):
            out.append(ref)
    return out


def _verify_ls_remote(
    base_url,
    repo,
    expected,
    *,
    include_pull_refs,
    preserved_sync_entry=None,
):
    """Run real `git ls-remote --symref` and assert full ref equality."""
    remote_url = f"{base_url.rstrip('/')}/{repo}"
    ls_out = _run_git(["ls-remote", "--symref", remote_url])
    live_head_ref, live_head_oid, all_live_refs = parse_ls_remote_symref(ls_out)

    expected_head_ref, expected_head, expected_refs = expected

    if preserved_sync_entry is not None and not include_pull_refs:
        if live_head_ref != expected_head_ref or not (
            isinstance(live_head_oid, str) and OID_RE.fullmatch(live_head_oid)
        ):
            raise RuntimeError(
                f"live ls-remote HEAD invalid for preserved sync repo {repo} "
                f"(head_ref={live_head_ref!r}, head={live_head_oid!r})"
            )
        live_heads_tags = _filter_ls_remote_refs(all_live_refs, include_pull_refs=False)
        if not live_heads_tags:
            raise RuntimeError(f"live ls-remote advertised no refs for {repo}")
        if live_head_oid != expected_head:
            preserved_head = preserved_sync_entry.get("head")
            if live_head_oid != preserved_head:
                status_doc = _fetch_status_api(base_url, repo)
                if (
                    status_doc.get("ok") is not True
                    or status_doc.get("read_only") is not True
                    or status_doc.get("source_provenance") != "github-hosted-sync"
                    or status_doc.get("head") != live_head_oid
                ):
                    raise RuntimeError(
                        f"live preserved-sync HEAD {live_head_oid} does not match "
                        f"source ({expected_head}), preserved ({preserved_head}), "
                        f"or live github-hosted-sync status for {repo}"
                    )
        return live_head_ref, live_head_oid, live_heads_tags

    live_refs = _filter_ls_remote_refs(
        all_live_refs, include_pull_refs=include_pull_refs
    )
    if (
        live_head_ref != expected_head_ref
        or live_head_oid != expected_head
        or _canonical_ref_tuples(live_refs) != _canonical_ref_tuples(expected_refs)
    ):
        live_names = {r["name"] for r in live_refs}
        exp_names = {r["name"] for r in expected_refs}
        missing = sorted(exp_names - live_names)[:5]
        extra = sorted(live_names - exp_names)[:5]
        raise RuntimeError(
            f"live ls-remote refs differ from source mirror for {repo} "
            f"(source head={expected_head}, live head={live_head_oid}, "
            f"source head_ref={expected_head_ref}, live head_ref={live_head_ref}, "
            f"missing={missing}, extra={extra})"
        )
    return live_head_ref, live_head_oid, live_refs


def _pkt_line(payload):
    raw = payload.encode("utf-8") if isinstance(payload, str) else payload
    return f"{len(raw) + 4:04x}".encode("ascii") + raw


def probe_upload_pack_header(base_url, repo, want_oid):
    """Bounded Smart-HTTP POST /git-upload-pack probe validating NAK + PACK header.

    Reads only the first 20 bytes (8-byte `0008NAK\\n` + 12-byte Git pack header)
    and closes the response cleanly so multi-GB packs verify Worker + R2 pack
    framing without hitting 90s Worker streaming timeouts.
    """
    if not isinstance(want_oid, str) or not OID_RE.fullmatch(want_oid):
        raise ValueError(f"invalid want OID for upload-pack probe: {want_oid!r}")
    url = f"{base_url.rstrip('/')}/{repo}/git-upload-pack"
    req_body = _pkt_line(f"want {want_oid} ofs-delta\n") + b"0000" + _pkt_line("done\n")
    req = urllib.request.Request(
        url,
        data=req_body,
        method="POST",
        headers={
            "Content-Type": "application/x-git-upload-pack-request",
            "Accept": "application/x-git-upload-pack-result",
            "User-Agent": VERIFIER_USER_AGENT,
        },
    )
    try:
        with urllib.request.urlopen(
            req, timeout=UPLOAD_PACK_PROBE_TIMEOUT_SECONDS
        ) as resp:
            status_code = resp.getcode()
            content_type = (resp.headers.get("Content-Type") or "").lower()
            if status_code != 200:
                raise RuntimeError(
                    f"upload-pack probe returned HTTP {status_code} for {repo}"
                )
            if not content_type.startswith("application/x-git-upload-pack-result"):
                raise RuntimeError(
                    f"upload-pack probe unexpected Content-Type for {repo}: {content_type!r}"
                )
            buf = bytearray()
            while len(buf) < 20:
                chunk = resp.read(20 - len(buf))
                if not chunk:
                    break
                buf.extend(chunk)
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")[:300]
        raise RuntimeError(
            f"upload-pack probe returned HTTP {exc.code} for {repo}: {detail}"
        ) from exc
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        raise RuntimeError(f"upload-pack probe failed for {repo}: {exc}") from exc

    raw = bytes(buf)
    if len(raw) >= 8 and raw[4:8] == b"ERR ":
        err_text = raw[4:].decode("utf-8", errors="replace").strip()
        raise RuntimeError(
            f"upload-pack probe received in-band error for {repo}: {err_text}"
        )
    if len(raw) < 20:
        raise RuntimeError(
            f"upload-pack probe truncated response for {repo}: got {len(raw)} bytes"
        )
    if raw[:8] != b"0008NAK\n":
        raise RuntimeError(
            f"upload-pack probe missing 0008NAK\\n header for {repo}: got {raw[:8]!r}"
        )
    if raw[8:12] != b"PACK":
        raise RuntimeError(
            f"upload-pack probe invalid PACK magic for {repo}: got {raw[8:12]!r}"
        )
    pack_version, obj_count = struct.unpack(">II", raw[12:20])
    if pack_version not in (2, 3):
        raise RuntimeError(
            f"upload-pack probe invalid pack version for {repo}: {pack_version}"
        )
    if obj_count <= 0:
        raise RuntimeError(
            f"upload-pack probe reported zero objects for {repo}: {obj_count}"
        )
    return {"pack_version": pack_version, "object_count": obj_count}


def _local_mirror_pack_bytes(mirror):
    pack_dir = os.path.join(mirror, "objects", "pack")
    if not os.path.isdir(pack_dir):
        return 0
    total = 0
    try:
        for name in os.listdir(pack_dir):
            if name.endswith(".pack"):
                path = os.path.join(pack_dir, name)
                if os.path.isfile(path):
                    total += os.path.getsize(path)
    except OSError:
        return 0
    return total


def _resolve_repo_pack_bytes(repo, mirror, *, publish_summary=None, status_doc=None):
    if isinstance(publish_summary, dict) and publish_summary.get("repo") == repo:
        candidates = [
            publish_summary.get("pack_bytes"),
            publish_summary.get("full_fallback_pack_bytes"),
        ]
        ints = [
            v
            for v in candidates
            if isinstance(v, int) and not isinstance(v, bool) and v >= 0
        ]
        if ints:
            return max(ints)
    if isinstance(status_doc, dict):
        pb = status_doc.get("pack_bytes")
        if isinstance(pb, int) and not isinstance(pb, bool) and pb >= 0:
            return pb
    return _local_mirror_pack_bytes(mirror)


def _eligible_incremental_fetch_bases(mirror, repo, publish_summary, threshold_bytes):
    """Return commit-only independent base_oids when real `git fetch` can hit delta."""
    if not isinstance(publish_summary, dict) or publish_summary.get("repo") != repo:
        return None
    if publish_summary.get("incremental") is not True:
        return None
    delta_bytes = publish_summary.get("delta_pack_bytes")
    if (
        not isinstance(delta_bytes, int)
        or isinstance(delta_bytes, bool)
        or delta_bytes <= 0
        or delta_bytes >= threshold_bytes
    ):
        return None
    raw_bases = publish_summary.get("delta_base_oids")
    if (
        not isinstance(raw_bases, list)
        or not raw_bases
        or len(raw_bases) > MAX_INCREMENTAL_FETCH_BASE_OIDS
    ):
        return None
    bases = [oid for oid in raw_bases if isinstance(oid, str) and OID_RE.fullmatch(oid)]
    if len(bases) != len(raw_bases):
        return None
    # Real `git fetch` only sends commit OIDs in `have` lines (never tag objects)
    # and stops sending ancestors once a descendant is ACKed as `common`.
    for oid in bases:
        try:
            obj_type = _run_git(["--git-dir", mirror, "cat-file", "-t", oid])
        except RuntimeError:
            return None
        if obj_type != "commit":
            return None
    if len(bases) > 1:
        try:
            indep = _run_git(
                ["--git-dir", mirror, "merge-base", "--independent", *bases]
            ).splitlines()
        except RuntimeError:
            return None
        if set(o.strip() for o in indep if o.strip()) != set(bases):
            return None
    return bases


def _verify_incremental_delta_fetch(
    base_url, repo, mirror, work, head_ref, expected_head, base_oids
):
    """Seed a temp bare repo with exact delta base_oids and run a real `git fetch`."""
    seed = os.path.join(work, "delta-seed.git")
    _run_git(["init", "--bare", "--quiet", seed])
    for idx, oid in enumerate(base_oids):
        _run_git(
            [
                "--git-dir",
                seed,
                "fetch",
                "--quiet",
                "--no-tags",
                mirror,
                f"{oid}:refs/heads/base-{idx}",
            ]
        )
    _run_git(
        [
            "--git-dir",
            seed,
            "fetch",
            "--quiet",
            "--no-tags",
            f"{base_url.rstrip('/')}/{repo}",
            f"+{head_ref}:refs/remotes/rehost/head",
        ]
    )
    fetched = _run_git(["--git-dir", seed, "rev-parse", "refs/remotes/rehost/head"])
    if fetched != expected_head:
        raise RuntimeError(
            f"incremental delta fetch head mismatch for {repo}: "
            f"expected {expected_head}, got {fetched}"
        )
    obj_type = _run_git(["--git-dir", seed, "cat-file", "-t", expected_head])
    if obj_type != "commit":
        raise RuntimeError(
            f"incremental delta fetch expected commit object for {repo}, got {obj_type!r}"
        )


def verify_repo(
    repo,
    root,
    staging,
    *,
    base_url=BASE_URL,
    include_pull_refs=False,
    allowed_fork_owners=None,
    pulls_metadata=None,
    pulls_meta_dir=None,
    publish_summary=None,
    verify_mode="auto",
    large_pack_threshold_bytes=DEFAULT_LARGE_PACK_THRESHOLD_BYTES,
    check_api=False,
    expected_generation_id=None,
    report=None,
):
    """Return (verified_head, refs_count) after live ls-remote + pack + API verification."""
    if verify_mode not in VALID_VERIFY_MODES:
        raise ValueError(f"unsupported verify_mode: {verify_mode!r}")
    mirror = mirror_path(root, repo)
    if not valid_mirror(mirror):
        raise ValueError(f"source mirror is invalid: {mirror}")
    if include_pull_refs:
        expected = rehost_publish.collect_refs(
            mirror,
            include_pull_refs=True,
            allowed_fork_owners=allowed_fork_owners,
            pulls_metadata=pulls_metadata,
            repo=repo,
        )
    else:
        expected = rehost_publish.collect_refs(mirror)

    preserved_map = _load_preserved_sync_map(root)
    preserved_entry = (
        preserved_map.get(repo)
        if not include_pull_refs and isinstance(preserved_map.get(repo), dict)
        else None
    )

    # 1. Always run real `git ls-remote --symref` first.
    live_head_ref, live_head, live_refs = _verify_ls_remote(
        base_url,
        repo,
        expected,
        include_pull_refs=include_pull_refs,
        preserved_sync_entry=preserved_entry,
    )

    # Optionally fetch /status once when --check-api is enabled so pack_bytes
    # is available before selecting clone vs multi-GB probe.
    status_doc = None
    if check_api:
        status_doc = _fetch_status_api(base_url, repo)

    pack_bytes = _resolve_repo_pack_bytes(
        repo, mirror, publish_summary=publish_summary, status_doc=status_doc
    )
    use_large_path = verify_mode == "incremental" or (
        verify_mode == "auto" and pack_bytes >= large_pack_threshold_bytes
    )

    owner, name = repo.split("/", 1)
    verify_mode_used = "full_clone"
    with _temp_workspace(prefix=f"{owner}-{name}.", dir=staging) as work:
        if not use_large_path:
            clone = os.path.join(work, "repo.git")
            _run_git(
                ["clone", "--bare", "--quiet", f"{base_url.rstrip('/')}/{repo}", clone]
            )
            if include_pull_refs:
                # git clone --bare does not fetch refs/pull/* by default.
                listing = _run_git(
                    [
                        "ls-remote",
                        "--refs",
                        f"{base_url.rstrip('/')}/{repo}",
                        "refs/pull/*/head",
                    ]
                )
                if listing:
                    _run_git(
                        [
                            "--git-dir",
                            clone,
                            "fetch",
                            "--quiet",
                            "--no-tags",
                            "origin",
                            "+refs/pull/*/head:refs/pull/*/head",
                        ]
                    )
                actual = rehost_publish.collect_refs(
                    clone,
                    include_pull_refs=True,
                    allowed_fork_owners=allowed_fork_owners,
                    pulls_metadata=pulls_metadata,
                    repo=repo,
                )
            else:
                actual = rehost_publish.collect_refs(clone)

            if preserved_entry is None:
                if include_pull_refs:
                    if (
                        actual[0] != expected[0]
                        or actual[1] != expected[1]
                        or _canonical_ref_tuples(actual[2])
                        != _canonical_ref_tuples(expected[2])
                    ):
                        raise RuntimeError(
                            f"live clone refs differ from source mirror for {repo} "
                            f"(source head={expected[1]}, live head={actual[1]})"
                        )
                elif actual != expected:
                    raise RuntimeError(
                        f"live clone refs differ from source mirror for {repo} "
                        f"(source head={expected[1]}, live head={actual[1]})"
                    )
            else:
                if actual[0] != live_head_ref or actual[1] != live_head:
                    raise RuntimeError(
                        f"live clone HEAD differs from ls-remote for preserved sync repo {repo} "
                        f"(ls-remote={live_head}, clone={actual[1]})"
                    )
            verify_mode_used = "full_clone"
        else:
            delta_bases = (
                None
                if preserved_entry is not None
                else _eligible_incremental_fetch_bases(
                    mirror, repo, publish_summary, large_pack_threshold_bytes
                )
            )
            if delta_bases:
                _verify_incremental_delta_fetch(
                    base_url,
                    repo,
                    mirror,
                    work,
                    expected[0],
                    expected[1],
                    delta_bases,
                )
                verify_mode_used = "incremental_fetch"
            else:
                probe_oid = live_head if preserved_entry is not None else expected[1]
                probe_upload_pack_header(base_url, repo, probe_oid)
                verify_mode_used = "ls_remote_and_upload_pack_probe"

    if report is not None:
        report["verify_mode_used"] = verify_mode_used
        report["pack_bytes"] = pack_bytes

    pull_refs_count = sum(1 for r in expected[2] if r["name"].startswith("refs/pull/"))
    if check_api:
        verify_api_status(
            base_url,
            repo,
            live_head_ref if preserved_entry is not None else expected[0],
            live_head if preserved_entry is not None else expected[1],
            expected_pull_refs_count=pull_refs_count if include_pull_refs else None,
            expected_generation_id=expected_generation_id,
            status_doc=status_doc,
        )
        if pulls_metadata is not None:
            verify_api_pulls(
                base_url,
                repo,
                pulls_metadata,
                allowed_fork_owners=allowed_fork_owners,
                publish_summary=publish_summary,
            )
        if pulls_meta_dir is not None:
            sampled = verify_api_pulls_meta(
                base_url,
                repo,
                pulls_meta_dir,
                publish_summary=publish_summary,
            )
            if report is not None:
                report["pulls_meta_api_checked_numbers"] = sampled

    verified_head = live_head if preserved_entry is not None else expected[1]
    verified_refs_count = (
        len(live_refs) if preserved_entry is not None else len(expected[2])
    )
    return verified_head, verified_refs_count


def run_all(
    root,
    *,
    repos=None,
    base_url=BASE_URL,
    include_pull_refs=False,
    allowed_fork_owners=None,
    pulls_metadata=None,
    pulls_meta_dir=None,
    publish_summary=None,
    verify_mode="auto",
    large_pack_threshold_bytes=DEFAULT_LARGE_PACK_THRESHOLD_BYTES,
    check_api=False,
    expected_generation_id=None,
    summary_json=None,
):
    target_repos = list(FLEET_REPOS) if repos is None else list(repos)
    failures = []
    results = []
    with _temp_workspace(prefix="github-backup-rehost-verify-") as staging:
        for repo in target_repos:
            repo_report = {}
            try:
                head, refs = verify_repo(
                    repo,
                    root,
                    staging,
                    base_url=base_url,
                    include_pull_refs=include_pull_refs,
                    allowed_fork_owners=allowed_fork_owners,
                    pulls_metadata=pulls_metadata,
                    pulls_meta_dir=pulls_meta_dir,
                    publish_summary=publish_summary,
                    verify_mode=verify_mode,
                    large_pack_threshold_bytes=large_pack_threshold_bytes,
                    check_api=check_api,
                    expected_generation_id=expected_generation_id,
                    report=repo_report,
                )
            except (OSError, RuntimeError, ValueError) as exc:
                print(
                    f"github-backup: rehost clone {repo}: FAILED: {exc}",
                    file=sys.stderr,
                )
                failures.append(repo)
                results.append({"repo": repo, "ok": False, "error": str(exc)[:600]})
                continue
            mode_used = repo_report.get("verify_mode_used", "full_clone")
            print(
                f"github-backup: rehost clone {repo}: verified HEAD {head} "
                f"({refs} heads/tags"
                + ("+pulls" if include_pull_refs else "")
                + f", mode={mode_used})"
            )
            entry = {
                "repo": repo,
                "ok": True,
                "head": head,
                "refs_count": refs,
                "verify_mode_used": mode_used,
            }
            if "pulls_meta_api_checked_numbers" in repo_report:
                entry["pulls_meta_api_checked_numbers"] = repo_report[
                    "pulls_meta_api_checked_numbers"
                ]
            results.append(entry)

    if summary_json:
        payload = {
            "ok": not failures,
            "base_url": base_url,
            "include_pull_refs": include_pull_refs,
            "verify_mode": verify_mode,
            "large_pack_threshold_bytes": large_pack_threshold_bytes,
            "check_api": check_api,
            "results": results,
            "failures": failures,
        }
        os.makedirs(os.path.dirname(os.path.abspath(summary_json)), exist_ok=True)
        with open(summary_json, "w", encoding="utf-8") as fh:
            json.dump(payload, fh, indent=2, sort_keys=True)
            fh.write("\n")

    if failures:
        print(
            "github-backup: rehost clone failures: " + ", ".join(failures),
            file=sys.stderr,
        )
        return 1
    return 0


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--root", required=True, help="hosted backup tree root")
    parser.add_argument(
        "--repo",
        help="optional single OWNER/REPO to verify instead of all FLEET_REPOS",
    )
    parser.add_argument(
        "--base-url",
        default=BASE_URL,
        help="rehost base URL (default: https://git.security.cab)",
    )
    parser.add_argument(
        "--include-pull-refs",
        action="store_true",
        help="also verify eligible refs/pull/<N>/head refs",
    )
    parser.add_argument(
        "--allowed-fork-owners",
        action="append",
        default=[],
        help="allowlisted fork owner login(s) (repeatable or comma-separated)",
    )
    parser.add_argument(
        "--pulls-metadata",
        help="optional JSON file containing PR metadata for fork isolation and /pulls API parity",
    )
    parser.add_argument(
        "--pulls-meta-dir",
        help="optional directory containing exported <owner>/<repo>/pulls-meta/<N>.json manifests for live API parity",
    )
    parser.add_argument(
        "--publish-summary",
        help="optional JSON summary file produced by rehost_publish.py",
    )
    parser.add_argument(
        "--verify-mode",
        choices=VALID_VERIFY_MODES,
        default="auto",
        help="verification mode: auto (default), full, or incremental",
    )
    parser.add_argument(
        "--large-pack-threshold-bytes",
        type=int,
        default=DEFAULT_LARGE_PACK_THRESHOLD_BYTES,
        help="pack byte threshold above which auto mode uses ls-remote + incremental fetch / upload-pack probe (default: 1073741824)",
    )
    parser.add_argument(
        "--check-api",
        action="store_true",
        help="validate /api/v1/<owner>/<repo>/status, /pulls, and /pulls/<N>/{comments,reviews,checks}",
    )
    parser.add_argument(
        "--expected-generation-id",
        help="optional generation_id expected from /api/v1/<owner>/<repo>/status",
    )
    parser.add_argument(
        "--summary-json",
        help="optional path to write a bounded JSON verification receipt",
    )
    return parser


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    try:
        args = _parser().parse_args(argv)
    except SystemExit as exc:
        return int(exc.code or 0)
    try:
        base_url = _validate_base_url(args.base_url)
        if args.large_pack_threshold_bytes <= 0:
            raise ValueError("--large-pack-threshold-bytes must be > 0")
        repos = None
        if args.repo is not None:
            _validate_repo_name(args.repo)
            repos = [args.repo]
        pulls_metadata = None
        if args.pulls_metadata:
            pulls_metadata = rehost_publish.load_pulls_metadata(args.pulls_metadata)
        pulls_meta_dir = None
        if args.pulls_meta_dir:
            pulls_meta_dir = os.path.abspath(os.path.expanduser(args.pulls_meta_dir))
            if not os.path.isdir(pulls_meta_dir):
                raise ValueError(
                    f"--pulls-meta-dir is not an existing directory: {pulls_meta_dir}"
                )
        publish_summary = None
        if args.publish_summary:
            publish_summary = _load_json_object(
                args.publish_summary, "--publish-summary"
            )
    except (OSError, ValueError) as exc:
        print(f"github-backup: invalid argument: {exc}", file=sys.stderr)
        return 2

    root = os.path.abspath(os.path.expanduser(args.root))
    return run_all(
        root,
        repos=repos,
        base_url=base_url,
        include_pull_refs=args.include_pull_refs,
        allowed_fork_owners=args.allowed_fork_owners,
        pulls_metadata=pulls_metadata,
        pulls_meta_dir=pulls_meta_dir,
        publish_summary=publish_summary,
        verify_mode=args.verify_mode,
        large_pack_threshold_bytes=args.large_pack_threshold_bytes,
        check_api=args.check_api,
        expected_generation_id=args.expected_generation_id,
        summary_json=args.summary_json,
    )


if __name__ == "__main__":
    raise SystemExit(main())
