#!/usr/bin/env python3
"""Reconstruct the four hosted-publisher inputs directly from GitHub.

Operator CLI contract (#3352): all flags are parsed strictly before creating
the root directory, validating env var names, or starting any subprocess.
Unknown, abbreviated, missing-value, or invalid arguments exit with code 2.

Command line:
    --root PATH [--repo OWNER/REPO] [--include-pull-refs]
    [--token-env ENV_VAR_NAME]

Each source is fetched into an ephemeral bare mirror from GitHub, then
validated; a complete plan.json is written atomically only after every
required mirror is valid. Optional authentication is read from the named
environment variable (default: GITHUB_SOURCE_TOKEN, then GH_TOKEN) and passed
strictly via GIT_CONFIG_COUNT/KEY/VALUE HTTP Authorization header — never in
URLs, argv, logs, stderr, or .git/config on disk. Public repos fall back
safely to unauthenticated HTTPS when no token env var is set.
This deliberately does not read laptop mirrors or reuse local alternates.
"""

import argparse
import base64
import os
import re
import subprocess
import sys

import bundle_cold
from ghb_common import mirror_path, save_json, valid_mirror
from plain_mirror import FLEET_REPOS

GIT_TIMEOUT_SECONDS = 1800
ENV_VAR_NAME_RE = re.compile(r"^[A-Z_][A-Z0-9_]*$")
DEFAULT_TOKEN_ENVS = ("GITHUB_SOURCE_TOKEN", "GH_TOKEN")


def _resolve_token(base_env, token_env=None):
    if token_env is not None:
        value = base_env.get(token_env, "")
        return value.strip() if isinstance(value, str) else ""
    for name in DEFAULT_TOKEN_ENVS:
        value = base_env.get(name, "")
        if isinstance(value, str) and value.strip():
            return value.strip()
    return ""


def _build_git_auth_env(base_env, token_env=None):
    """Return a child env for git with optional GitHub HTTPS auth header.

    Uses GIT_CONFIG_COUNT/KEY/VALUE so tokens never appear in URLs, argv,
    or .git/config on disk. Returns (env, secrets_to_redact).
    """
    env = dict(base_env, GIT_TERMINAL_PROMPT="0")
    token = _resolve_token(base_env, token_env=token_env)
    if not token:
        return env, ()
    raw = f"x-access-token:{token}".encode("utf-8")
    b64 = base64.b64encode(raw).decode("ascii")
    raw_count = env.get("GIT_CONFIG_COUNT", "0")
    if raw_count == "":
        idx = 0
    elif re.fullmatch(r"[0-9]+", raw_count):
        idx = int(raw_count)
    else:
        raise ValueError(f"invalid GIT_CONFIG_COUNT: {raw_count!r}")
    env[f"GIT_CONFIG_KEY_{idx}"] = "http.https://github.com/.extraheader"
    env[f"GIT_CONFIG_VALUE_{idx}"] = f"AUTHORIZATION: basic {b64}"
    env["GIT_CONFIG_COUNT"] = str(idx + 1)
    return env, (token, b64)


def _redact(text, secrets):
    if not text or not secrets:
        return text
    out = text
    for secret in secrets:
        if secret:
            out = out.replace(secret, "[REDACTED]")
    return out


def _git(args, *, token_env=None, return_stdout=False):
    env, secrets = _build_git_auth_env(os.environ, token_env=token_env)
    try:
        result = subprocess.run(
            ["git", *args],
            capture_output=True,
            text=True,
            timeout=GIT_TIMEOUT_SECONDS,
            stdin=subprocess.DEVNULL,
            env=env,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(f"git {' '.join(args[:3])} timed out") from exc
    if result.returncode:
        detail = _redact(result.stderr.strip() or result.stdout.strip(), secrets)
        raise RuntimeError(f"git {' '.join(args[:3])} failed: {detail[:400]}")
    if return_stdout:
        return _redact(result.stdout.strip(), secrets)
    return None


def _validate_repo_name(repo):
    parts = repo.split("/")
    if len(parts) != 2 or not all(
        bundle_cold.REPO_PART.fullmatch(part) for part in parts
    ):
        raise ValueError(
            f"repo must be OWNER/REPO using safe path components: {repo!r}"
        )


def _fetch_pull_refs(destination, repo, *, token_env=None):
    """Fetch refs/pull/*/head into destination if any PR refs exist upstream."""
    # Check ls-remote first so repos with zero open/historical PRs do not fail
    # on a non-matching fetch refspec.
    ls_args = [
        "ls-remote",
        "--refs",
        "--",
        f"https://github.com/{repo}.git",
        "refs/pull/*/head",
    ]
    if token_env is None:
        listing = _git(ls_args, return_stdout=True)
    else:
        listing = _git(ls_args, token_env=token_env, return_stdout=True)
    if not listing:
        return
    fetch_args = [
        "--git-dir",
        destination,
        "fetch",
        "--no-tags",
        "--",
        f"https://github.com/{repo}.git",
        "+refs/pull/*/head:refs/pull/*/head",
    ]
    if token_env is None:
        _git(fetch_args)
    else:
        _git(fetch_args, token_env=token_env)


def run_all(root, *, repos=None, include_pull_refs=False, token_env=None):
    """Fetch every required input; return nonzero without a partial plan."""
    target_repos = list(FLEET_REPOS) if repos is None else list(repos)
    if not target_repos:
        print("github-backup: no repositories specified", file=sys.stderr)
        return 1
    for repo in target_repos:
        _validate_repo_name(repo)

    os.makedirs(root, exist_ok=True)
    failures = []
    verified = []
    for repo in target_repos:
        destination = mirror_path(root, repo)
        try:
            os.makedirs(os.path.dirname(destination), exist_ok=True)
            clone_args = [
                "clone",
                "--mirror",
                "--",
                f"https://github.com/{repo}.git",
                destination,
            ]
            if token_env is None:
                _git(clone_args)
            else:
                _git(clone_args, token_env=token_env)
            if not valid_mirror(destination):
                raise RuntimeError("fresh GitHub mirror failed bare/HEAD validation")
            if include_pull_refs:
                _fetch_pull_refs(destination, repo, token_env=token_env)
                if not valid_mirror(destination):
                    raise RuntimeError(
                        "mirror failed bare/HEAD validation after PR ref fetch"
                    )
        except (OSError, RuntimeError, ValueError) as exc:
            print(f"github-backup: hosted source {repo}: {exc}", file=sys.stderr)
            failures.append(repo)
            continue
        print(f"github-backup: hosted source {repo}: fetched and verified")
        verified.append(repo)

    if failures:
        print(
            "github-backup: hosted source failures: " + ", ".join(failures),
            file=sys.stderr,
        )
        return 1

    try:
        save_json(
            os.path.join(root, "plan.json"), [{"repo": repo} for repo in verified]
        )
    except OSError as exc:
        print(
            f"github-backup: could not write hosted source plan: {exc}", file=sys.stderr
        )
        return 1
    return 0


def _parser():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--root", required=True, help="ephemeral hosted backup tree root"
    )
    parser.add_argument(
        "--repo",
        help="optional single OWNER/REPO to fetch instead of all FLEET_REPOS",
    )
    parser.add_argument(
        "--include-pull-refs",
        action="store_true",
        help="fetch +refs/pull/*/head:refs/pull/*/head into each mirror",
    )
    parser.add_argument(
        "--token-env",
        help="name of environment variable holding an optional GitHub HTTPS token",
    )
    return parser


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    try:
        args = _parser().parse_args(argv)
    except SystemExit as exc:
        # argparse exits 2 on unaccounted input and 0 on --help.
        return int(exc.code or 0)
    if args.token_env is not None and not ENV_VAR_NAME_RE.fullmatch(args.token_env):
        print(
            f"github-backup: invalid --token-env variable name: {args.token_env!r}",
            file=sys.stderr,
        )
        return 2
    repos = None
    if args.repo is not None:
        try:
            _validate_repo_name(args.repo)
        except ValueError as exc:
            print(f"github-backup: {exc}", file=sys.stderr)
            return 2
        repos = [args.repo]
    root = os.path.abspath(os.path.expanduser(args.root))
    return run_all(
        root,
        repos=repos,
        include_pull_refs=args.include_pull_refs,
        token_env=args.token_env,
    )


if __name__ == "__main__":
    raise SystemExit(main())
