#!/usr/bin/env python3
"""Synchronize one planned local Git mirror to its plain mirror destination.

Command line: --repo OWNER/REPO [--root PATH]. The destination is the
pre-created `developing-today/<repo>-mirror` repository; this command never
creates or deletes a remote repository. The destination's refs are made an
exact mirror of the planned local source and are checked after the push.
"""

import argparse
import os
import re
import subprocess
import sys
import time
from urllib.parse import urlparse

from ghb_common import backup_root, load_plan, mirror_path, valid_mirror


FLEET_REPOS = (
    "developing-today/code",
    "developing-today/fleet",
    "developing-today-forks/openchamber",
    "developing-today-forks/opencode",
)
REPO_PART = re.compile(r"^[A-Za-z0-9_.-]+$")
GIT_TIMEOUT_SECONDS = 1800

# Push robustness (#25769): since 2026-12-10 every hosted publish of
# developing-today/code has died on one bulk push — GitHub's remote
# answers "Internal Server Error" and rejects a single ref, and the
# one-shot bulk push lets that one ref hold every other ref (and the
# mirror's main) hostage for days. A transient-looking bulk failure is
# therefore retried with backoff, and a bulk push that still fails is
# retried ref by ref so the refs GitHub accepts land and only the
# refs it rejects are named in the failure.
PUSH_ATTEMPTS = 3
PUSH_RETRY_DELAY_SECONDS = (5, 20)
REF_PUSH_BATCH_SIZE = 50
SALVAGE_BATCH_SIZE = 8
MAX_SALVAGE_PARTITIONS = 256
TRANSIENT_PUSH_MARKERS = (
    "Internal Server Error",
    "remote rejected",
    "Connection reset",
    "Connection timed out",
    "Operation timed out",
    "timed out",
    "HTTP 500",
    "error: 500",
    "RPC failed",
    "502",
    "503",
)


def _push_error_is_transient(exc):
    return any(marker in str(exc) for marker in TRANSIENT_PUSH_MARKERS)


def _push_once(source, destination, refspecs, *, prune=False):
    args = ["--git-dir", source, "push"]
    if prune:
        args.append("--prune")
    args.append(destination)
    args.extend(refspecs)
    _git(args)


def _default_branch_ref(source, expected):
    """Identify default branch ref to push first so shared history lands in one push."""
    if os.path.isdir(source):
        try:
            sym = _git(["--git-dir", source, "symbolic-ref", "HEAD"])
            if sym in expected:
                return sym
        except RuntimeError:
            pass
    for candidate in ("refs/heads/main", "refs/heads/master"):
        if candidate in expected:
            return candidate
    return None


def _push_batch_with_bisect(
    source, destination, items, refspec_fn, failed, label_fn=None
):
    """Push a batch of refs, recursively bisecting down to single refs on error."""
    if not items:
        return
    try:
        _push_once(source, destination, [refspec_fn(item) for item in items])
        return
    except RuntimeError:
        if len(items) == 1:
            failed.append(label_fn(items[0]) if label_fn else items[0])
            return
    mid = len(items) // 2
    _push_batch_with_bisect(
        source, destination, items[:mid], refspec_fn, failed, label_fn=label_fn
    )
    _push_batch_with_bisect(
        source, destination, items[mid:], refspec_fn, failed, label_fn=label_fn
    )


def _push_ref_by_ref(
    source, destination, expected, *, prune=False, batch_size=REF_PUSH_BATCH_SIZE
):
    """Push default branch first, then remaining refs in bisected batches.

    Refs the destination already holds at the expected oid are skipped.
    Pushing the default branch first lands shared history in one <2 GB push,
    after which remaining refs transfer incrementally in bounded batches
    (bisecting down to 1 ref on any size or poison-ref rejection).
    With prune, destination-only refs are deleted in bounded bisected batches.
    """
    try:
        current = _refs(destination, remote=True)
    except RuntimeError:
        current = {}
    failed = []
    pending = [ref for ref in sorted(expected) if current.get(ref) != expected[ref]]
    default_ref = _default_branch_ref(source, expected)
    if default_ref and default_ref in pending:
        pending.remove(default_ref)
        try:
            _push_once(source, destination, [f"+{default_ref}:{default_ref}"])
        except RuntimeError:
            failed.append(default_ref)
    step = max(1, int(batch_size))
    for idx in range(0, len(pending), step):
        batch = pending[idx : idx + step]
        _push_batch_with_bisect(
            source, destination, batch, lambda ref: f"+{ref}:{ref}", failed
        )
    if prune:
        to_delete = sorted(set(current) - set(expected))
        for idx in range(0, len(to_delete), step):
            batch = to_delete[idx : idx + step]
            _push_batch_with_bisect(
                source,
                destination,
                batch,
                lambda ref: f":{ref}",
                failed,
                label_fn=lambda ref: f"{ref} (delete)",
            )
    return failed


def _resume_salvage(source, destination, expected, ref):
    """Transfer a partitioned archive in bounded, fast-forward-only steps.

    A single ref can exceed the push limit even after ref bisection. The
    archived build in #35496 has 102 commits and over 4 GB midway through
    its history. Use only the original commits on the intended mirror ref.
    A partial transfer stays red and can resume from its last accepted tip.
    """
    main = "refs/heads/main"
    if (
        not ref.startswith("refs/heads/salvage/archive/")
        or ref not in expected
        or main not in expected
        or ref == _default_branch_ref(source, expected)
    ):
        return False
    try:
        current = _refs(destination, remote=True).get(ref)
        if current == expected[ref]:
            return True
        history = _git(
            [
                "--git-dir",
                source,
                "log",
                "--first-parent",
                "--reverse",
                f"--max-count={MAX_SALVAGE_PARTITIONS + 1}",
                "--format=%H %P %s",
                expected[ref],
                "^" + expected[main],
                "--",
            ]
        ).splitlines()
        if not 2 <= len(history) <= MAX_SALVAGE_PARTITIONS:
            return False
        commits = []
        groups = {}
        previous_archive = None
        for line in history:
            # Match exactly one parent. A merge could introduce an entire
            # unpartitioned side history in a single step.
            match = re.fullmatch(
                r"([0-9a-f]{40}) ([0-9a-f]{40}) salvage partition "
                r"([1-9][0-9]{0,2})/([1-9][0-9]{0,2}) of ([0-9a-f]{40})",
                line,
            )
            if not match or (commits and commits[-1] != match[2]):
                return False
            ordinal, total, archive = int(match[3]), int(match[4]), match[5]
            if archive != previous_archive:
                # A source archive must have exactly one contiguous group.
                if archive in groups:
                    return False
                groups[archive] = []
                previous_archive = archive
            groups[archive].append((ordinal, total))
            commits.append(match[1])
        # The affected ref has 101 partitions of one source commit,
        # followed by a single partition of the cleanup commit. Validate
        # every complete group before publishing even the first chunk.
        for group in groups.values():
            for index, (ordinal, total) in enumerate(group, start=1):
                if ordinal != index or total != len(group):
                    return False
        if commits[-1] != expected[ref] or (current and current not in commits):
            return False
        start = commits.index(current) + 1 if current else 0
        for offset in range(start, len(commits), SALVAGE_BATCH_SIZE):
            end = min(offset + SALVAGE_BATCH_SIZE, len(commits))
            # Deliberately omit '+'. A concurrent unrelated ref update
            # must fail instead of being replaced by an intermediate tip.
            _push_once(source, destination, [f"{commits[end - 1]}:{ref}"])
            print(
                f"github-backup: {ref} transferred through partition {end}/{len(commits)}"
            )
        return _refs(destination, remote=True).get(ref) == expected[ref]
    except RuntimeError as exc:
        print(
            f"github-backup: archive transfer failed for {ref}: {exc}", file=sys.stderr
        )
        return False


def _push(source, destination, expected, *, prune=False):
    """Bulk-push all refs, with transient retry and per-ref isolation."""
    refspecs = ["+refs/heads/*:refs/heads/*", "+refs/tags/*:refs/tags/*"]
    last_exc = None
    for attempt in range(PUSH_ATTEMPTS):
        try:
            _push_once(source, destination, refspecs, prune=prune)
            return
        except RuntimeError as exc:
            last_exc = exc
            if not _push_error_is_transient(exc):
                raise
            if attempt + 1 < PUSH_ATTEMPTS:
                delay = PUSH_RETRY_DELAY_SECONDS[
                    min(attempt, len(PUSH_RETRY_DELAY_SECONDS) - 1)
                ]
                print(
                    f"github-backup: push to {destination} failed with a "
                    f"transient remote error (attempt {attempt + 1}/"
                    f"{PUSH_ATTEMPTS}); retrying in {delay}s: {exc}",
                    file=sys.stderr,
                )
                time.sleep(delay)
    failed = _push_ref_by_ref(source, destination, expected, prune=prune)
    failed = [
        ref for ref in failed if not _resume_salvage(source, destination, expected, ref)
    ]
    if failed:
        raise RuntimeError(
            f"push to {destination} failed for {len(failed)} ref(s) after "
            f"bulk retry and per-ref isolation: {', '.join(failed[:5])}"
            + ("…" if len(failed) > 5 else "")
            + f"; bulk error: {last_exc}"
        )
    print(
        f"github-backup: push to {destination} recovered by per-ref "
        "isolation after the bulk push failed transiently",
        file=sys.stderr,
    )


def _git(args, *, timeout=GIT_TIMEOUT_SECONDS):
    try:
        result = subprocess.run(
            ["git", *args], capture_output=True, text=True, timeout=timeout
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"git {' '.join(args[:3])} timed out") from exc
    if result.returncode:
        detail = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(f"git {' '.join(args[:3])} failed: {detail[:400]}")
    return result.stdout.strip()


def _refs(source, *, remote=False):
    if remote:
        output = _git(["ls-remote", "--refs", source])
        refs = output.splitlines()
        return {
            fields[1]: fields[0]
            for line in refs
            if len(fields := line.split()) == 2
            and fields[1].startswith(("refs/heads/", "refs/tags/"))
        }
    output = _git(
        [
            "--git-dir",
            source,
            "for-each-ref",
            "--format=%(objectname) %(refname)",
            "refs/heads",
            "refs/tags",
        ]
    )
    return {
        fields[1]: fields[0]
        for line in output.splitlines()
        if len(fields := line.split()) == 2
    }


def _github_repository(destination):
    parsed = urlparse(destination)
    if parsed.scheme != "https" or parsed.netloc != "github.com":
        return None
    parts = parsed.path.removesuffix(".git").strip("/").split("/")
    if len(parts) != 2 or not all(REPO_PART.fullmatch(part) for part in parts):
        return None
    return "/".join(parts)


def _gh(args):
    try:
        result = subprocess.run(
            ["gh", "api", *args], capture_output=True, text=True, timeout=60
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError("gh api timed out while preparing mirror push") from exc
    if result.returncode:
        detail = result.stderr.strip() or result.stdout.strip()
        raise RuntimeError(f"gh api failed while preparing mirror push: {detail[:400]}")
    return result.stdout.strip()


# The hosted publisher mints the Actions-policy guard its own App token
# (#15539 two-token split): the publish token is granted only contents +
# workflows, so the guard's Actions-permissions calls authenticate with
# GH_GUARD_TOKEN when the publisher provides one. Three states:
#   - variable unset (laptop/local runs): guard uses the ambient gh auth,
#     exactly as before the split;
#   - variable set and non-empty: guard calls run under that token;
#   - variable set but empty (the fault-isolated guard-token step failed
#     because the installation does not grant actions/administration):
#     the guard is skipped with a loud warning — the publish legs are not
#     held hostage to a permission the App does not have.
GUARD_TOKEN_ENV = "GH_GUARD_TOKEN"


def _guard_gh(args):
    """Run a guard `gh api` call under GH_GUARD_TOKEN instead of GH_TOKEN."""
    previous = os.environ.get("GH_TOKEN")
    os.environ["GH_TOKEN"] = os.environ[GUARD_TOKEN_ENV]
    try:
        return _gh(args)
    finally:
        if previous is None:
            del os.environ["GH_TOKEN"]
        else:
            os.environ["GH_TOKEN"] = previous


def _actions_enabled(repository, gh=_gh):
    raw = gh([f"repos/{repository}/actions/permissions", "--jq", ".enabled"])
    if raw == "true":
        return True
    if raw == "false":
        return False
    raise RuntimeError(
        f"unexpected Actions permissions answer for {repository}: {raw[:120]!r}"
    )


def ensure_actions_disabled(repository):
    """Assert a plain mirror never runs GitHub Actions (#18167).

    A mirror with Actions enabled runs the mirrored codebase's own
    scheduled workflows inside the mirror repo; their bot commits land
    on the mirror's main and the copy diverges from its source — the
    #17325 root cause, which stayed silent until a freshness alert
    noticed. So the publish step defends the invariant itself: read
    the Actions permissions, re-disable when they are found enabled,
    read back, and fail the sync loudly when the mirror does not read
    disabled afterwards. Returns True when a re-disable was needed.

    Guard-token states (#15539): with GH_GUARD_TOKEN set but empty the
    guard cannot run — the hosted publisher's guard-token step failed
    because the App installation does not grant the guard permissions —
    so the check is skipped with a loud warning and the publish proceeds;
    the freshness probe remains the backstop that notices a mirror whose
    Actions were in fact enabled. With a guard token present (or the
    variable unset, the laptop case) the loud-failure doctrine above is
    unchanged.
    """
    if GUARD_TOKEN_ENV in os.environ and not os.environ[GUARD_TOKEN_ENV]:
        print(
            f"github-backup: WARNING: {GUARD_TOKEN_ENV} is empty; skipping "
            f"the Actions-policy guard for {repository} — the guard token "
            "could not be created, so this publish is not verified "
            "Actions-disabled (#15539)",
            file=sys.stderr,
        )
        return False
    gh = _guard_gh if os.environ.get(GUARD_TOKEN_ENV) else _gh
    if not _actions_enabled(repository, gh):
        return False
    gh(
        [
            f"repos/{repository}/actions/permissions",
            "--method",
            "PUT",
            "-F",
            "enabled=false",
        ]
    )
    if _actions_enabled(repository, gh):
        raise RuntimeError(
            f"plain mirror {repository} still has GitHub Actions enabled "
            "after a re-disable attempt; refusing to publish a mirror "
            "that can commit back to itself"
        )
    return True


def sync_mirror(source, destination):
    """Push all source refs and verify the destination has the identical set."""
    if not valid_mirror(source):
        raise ValueError(f"source is not a valid mirror: {source}")
    expected = _refs(source)
    if not expected:
        raise ValueError(f"source mirror has no refs: {source}")
    # GitHub reserves refs/pull/* and rejects pushes to them. The durable Git
    # history contract for this plain mirror is the complete branch/tag set.
    # Push replacement refs before changing GitHub metadata or pruning: GitHub
    # refuses deletion of a repository's current default branch.
    repository = _github_repository(destination)
    if repository:
        # Before any ref is pushed: a push into an Actions-enabled
        # mirror can trigger the mirrored workflows immediately
        # (#18167, follow-on of #17325).
        ensure_actions_disabled(repository)
    default_branch = None
    if repository:
        default_branch = _gh([f"repos/{repository}", "--jq", ".default_branch"])
    if default_branch and f"refs/heads/{default_branch}" not in expected:
        source_default = _git(["--git-dir", source, "symbolic-ref", "HEAD"])
        if (
            not source_default.startswith("refs/heads/")
            or source_default not in expected
        ):
            raise RuntimeError(
                "source default branch is unavailable; refusing to prune the "
                "destination default branch"
            )
        # Without --prune this first push transfers the replacement branch but
        # leaves the old default branch available until GitHub accepts the
        # metadata change.
        _push(source, destination, expected)
        _gh(
            [
                f"repos/{repository}",
                "--method",
                "PATCH",
                "-f",
                f"default_branch={source_default.removeprefix('refs/heads/')}",
            ]
        )
    _push(source, destination, expected, prune=True)
    actual = _refs(destination, remote=True)
    if actual != expected:
        missing = sorted(set(expected) - set(actual))
        extra = sorted(set(actual) - set(expected))
        changed = sorted(
            ref for ref in set(actual) & set(expected) if actual[ref] != expected[ref]
        )
        raise RuntimeError(
            "destination refs differ after mirror push "
            f"(missing={missing[:5]}, extra={extra[:5]}, changed={changed[:5]})"
        )
    return {"status": "verified", "refs": len(expected)}


def destination_repo(repo):
    parts = repo.split("/")
    if len(parts) != 2 or not all(REPO_PART.fullmatch(part) for part in parts):
        raise ValueError("repo must be OWNER/REPO using safe path components")
    if repo not in FLEET_REPOS:
        raise ValueError(f"{repo} is not one of the four fleet repositories")
    return f"https://github.com/developing-today/{parts[1]}-mirror.git"


def mirror_repo(repo, root):
    destination = destination_repo(repo)
    plan, problems = load_plan(root)
    if problems or not plan:
        raise ValueError("backup plan is invalid or empty: " + "; ".join(problems))
    if not any(item["repo"] == repo for item in plan):
        raise ValueError(f"{repo} is not in the backup plan")
    return sync_mirror(mirror_path(root, repo), destination)


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--repo", required=True, help="planned repository as OWNER/REPO"
    )
    parser.add_argument(
        "--root", help="backup tree root (defaults to configured backup_root)"
    )
    return parser


def main(argv=None):
    args = _parser().parse_args(argv)
    root = (
        os.path.abspath(os.path.expanduser(args.root)) if args.root else backup_root()
    )
    try:
        result = mirror_repo(args.repo, root)
    except (OSError, RuntimeError, ValueError) as exc:
        print(f"github-backup: {args.repo}: {exc}", file=sys.stderr)
        return 1
    print(f"github-backup: {args.repo}: verified plain mirror ({result['refs']} refs)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
