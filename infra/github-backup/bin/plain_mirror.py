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
        _git(
            [
                "--git-dir",
                source,
                "push",
                destination,
                "+refs/heads/*:refs/heads/*",
                "+refs/tags/*:refs/tags/*",
            ]
        )
        _gh(
            [
                f"repos/{repository}",
                "--method",
                "PATCH",
                "-f",
                f"default_branch={source_default.removeprefix('refs/heads/')}",
            ]
        )
    _git(
        [
            "--git-dir",
            source,
            "push",
            "--prune",
            destination,
            "+refs/heads/*:refs/heads/*",
            "+refs/tags/*:refs/tags/*",
        ]
    )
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
