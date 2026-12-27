#!/usr/bin/env python3
"""Clone every live rehost endpoint and compare its full ref set to source.

Operator CLI contract (#3352): all flags are parsed strictly before creating
a temporary directory or starting any git or HTTP subprocess. Unknown,
abbreviated, missing-value, or invalid arguments exit with code 2.

Command line:
    --root PATH [--repo OWNER/REPO] [--base-url URL]
    [--include-pull-refs] [--allowed-fork-owners OWNER[,OWNER...]]
    [--pulls-metadata PATH] [--check-api] [--expected-generation-id ID]
    [--summary-json PATH]

The oracle is exact equality of the live clone's HEAD symref, HEAD oid, and
heads/tags (including peeled tag targets) — plus eligible refs/pull/<N>/head
when --include-pull-refs is enabled — with the reconstructed GitHub source
mirror. When --check-api is passed, it also checks
<base-url>/api/v1/<owner>/<repo>/status for head/head_ref, generation_id,
read_only, pull_refs_count, and tombstone consistency.
"""

import argparse
import contextlib
import json
import os
import shutil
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
CLONE_TIMEOUT_SECONDS = 3600
API_TIMEOUT_SECONDS = 30
CLEANUP_ATTEMPTS = 5
CLEANUP_RETRY_SECONDS = 0.25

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
        detail = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(f"git {' '.join(args[:3])} failed: {detail[:400]}")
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


def _fetch_status_api(base_url, repo):
    url = f"{base_url.rstrip('/')}/api/v1/{repo}/status"
    req = urllib.request.Request(url, headers={"Accept": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=API_TIMEOUT_SECONDS) as resp:
            status_code = resp.getcode()
            body = resp.read().decode("utf-8")
    except urllib.error.HTTPError as exc:
        detail = exc.read().decode("utf-8", errors="replace")[:300]
        raise RuntimeError(
            f"status API returned HTTP {exc.code} for {repo}: {detail}"
        ) from exc
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        raise RuntimeError(f"status API request failed for {repo}: {exc}") from exc
    if status_code != 200:
        raise RuntimeError(f"status API returned HTTP {status_code} for {repo}")
    try:
        doc = json.loads(body)
    except ValueError as exc:
        raise RuntimeError(f"status API returned invalid JSON for {repo}") from exc
    if not isinstance(doc, dict):
        raise RuntimeError(f"status API returned non-object JSON for {repo}")
    return doc


def verify_api_status(
    base_url,
    repo,
    expected_head_ref,
    expected_head,
    *,
    expected_pull_refs_count=None,
    expected_generation_id=None,
):
    """Validate /api/v1/<owner>/<repo>/status against expected source mirror."""
    doc = _fetch_status_api(base_url, repo)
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
    if not isinstance(doc.get("stale"), bool):
        raise RuntimeError(f"status API missing boolean 'stale' for {repo}")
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


def _canonical_ref_tuples(refs_list):
    return sorted((r["name"], r["oid"], r.get("peeled")) for r in refs_list)


def verify_repo(
    repo,
    root,
    staging,
    *,
    base_url=BASE_URL,
    include_pull_refs=False,
    allowed_fork_owners=None,
    pulls_metadata=None,
    check_api=False,
    expected_generation_id=None,
):
    """Return the verified source HEAD after a complete live clone check."""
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

    owner, name = repo.split("/", 1)
    with _temp_workspace(prefix=f"{owner}-{name}.", dir=staging) as work:
        clone = os.path.join(work, "repo.git")
        _run_git(["clone", "--bare", f"{base_url.rstrip('/')}/{repo}", clone])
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

    if include_pull_refs:
        if (
            actual[0] != expected[0]
            or actual[1] != expected[1]
            or _canonical_ref_tuples(actual[2]) != _canonical_ref_tuples(expected[2])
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

    pull_refs_count = sum(1 for r in expected[2] if r["name"].startswith("refs/pull/"))
    if check_api:
        verify_api_status(
            base_url,
            repo,
            expected[0],
            expected[1],
            expected_pull_refs_count=pull_refs_count if include_pull_refs else None,
            expected_generation_id=expected_generation_id,
        )
    return expected[1], len(expected[2])


def run_all(
    root,
    *,
    repos=None,
    base_url=BASE_URL,
    include_pull_refs=False,
    allowed_fork_owners=None,
    pulls_metadata=None,
    check_api=False,
    expected_generation_id=None,
    summary_json=None,
):
    target_repos = list(FLEET_REPOS) if repos is None else list(repos)
    failures = []
    results = []
    with _temp_workspace(prefix="github-backup-rehost-verify-") as staging:
        for repo in target_repos:
            try:
                if (
                    base_url == BASE_URL
                    and not include_pull_refs
                    and not check_api
                    and expected_generation_id is None
                ):
                    head, refs = verify_repo(repo, root, staging)
                else:
                    head, refs = verify_repo(
                        repo,
                        root,
                        staging,
                        base_url=base_url,
                        include_pull_refs=include_pull_refs,
                        allowed_fork_owners=allowed_fork_owners,
                        pulls_metadata=pulls_metadata,
                        check_api=check_api,
                        expected_generation_id=expected_generation_id,
                    )
            except (OSError, RuntimeError, ValueError) as exc:
                print(
                    f"github-backup: rehost clone {repo}: FAILED: {exc}",
                    file=sys.stderr,
                )
                failures.append(repo)
                results.append({"repo": repo, "ok": False, "error": str(exc)[:300]})
                continue
            print(
                f"github-backup: rehost clone {repo}: verified HEAD {head} "
                f"({refs} heads/tags" + ("+pulls" if include_pull_refs else "") + ")"
            )
            results.append({"repo": repo, "ok": True, "head": head, "refs_count": refs})

    if summary_json:
        payload = {
            "ok": not failures,
            "base_url": base_url,
            "include_pull_refs": include_pull_refs,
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
        help="optional JSON file containing PR metadata for fork isolation",
    )
    parser.add_argument(
        "--check-api",
        action="store_true",
        help="validate /api/v1/<owner>/<repo>/status consistency",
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
        repos = None
        if args.repo is not None:
            _validate_repo_name(args.repo)
            repos = [args.repo]
        pulls_metadata = None
        if args.pulls_metadata:
            pulls_metadata = rehost_publish.load_pulls_metadata(args.pulls_metadata)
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
        check_api=args.check_api,
        expected_generation_id=args.expected_generation_id,
        summary_json=args.summary_json,
    )


if __name__ == "__main__":
    raise SystemExit(main())
