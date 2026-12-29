#!/usr/bin/env python3
"""Apply a schedule change through the github-backup manager (#34346).

This is the SINGLE sanctioned way to change the cron of a hosted
github-backup archive caller. A caller's cron line lives between the
MANAGED SCHEDULE banners in the caller workflow file:

    # >>> MANAGED SCHEDULE — DO NOT EDIT DIRECTLY >>>
    ...

        - cron: "13 6 * * 0"

    # <<< MANAGED SCHEDULE — DO NOT EDIT DIRECTLY <<<

Given --owner and --cron, this tool:

1. reads the schedule store (infra/github-backup/schedules.json) and
   resolves the owner's home_repo + workflow_file (the owner must be
   enabled/installed — there is no caller to rewrite otherwise);
2. fetches the caller file from the home repo via the contents API
   (`gh api`);
3. replaces ONLY the cron line between the banners — failing loudly
   (exit 2) if the banners or the cron line are absent, ambiguous, or
   the requested cron is malformed;
4. commits the rewritten file back through the contents API with a
   message naming the manager as the author of the change;
5. updates schedules.json locally and prints the store diff — that
   store update lands through a normal PR against developing-today/
   code, never by this tool pushing it.

With --dry-run nothing is committed and nothing is written: both the
caller-file change and the store diff are printed for review.

Credentials arrive via gh's own environment only (GH_TOKEN, or the
per-owner override GHB_TOKEN_<OWNER>); this module never reads
credential files and never prints a credential.

Command line: --owner OWNER --cron "CRON" [--base-dir DIR]
[--dry-run]. Arguments are parsed strictly before any file or network
access; anything unaccounted for is a usage error (exit 2, #3352).
"""

import argparse
import base64
import difflib
import json
import os
import re
import subprocess
import sys
import tempfile

BANNER_TOP = "# >>> MANAGED SCHEDULE"
BANNER_BOTTOM = "# <<< MANAGED SCHEDULE"
CRON_LINE_RE = re.compile(
    r'^(?P<indent>\s*-\s*cron:\s*)(?P<quote>["\']?)(?P<cron>[^"\']+)(?P=quote)(?P<trail>\s*)$'
)
CRON_FIELD_RE = re.compile(r"^[0-9*/,\-]+$")


def token_env_name(owner):
    return "GHB_TOKEN_" + re.sub(r"[^A-Za-z0-9]", "_", owner).upper()


def gh_env(owner=None):
    env = dict(os.environ)
    if owner:
        override = env.get(token_env_name(owner))
        if override:
            env["GH_TOKEN"] = override
    return env


def _run(argv, owner=None):
    completed = subprocess.run(
        argv, capture_output=True, text=True, timeout=120, env=gh_env(owner)
    )
    if completed.returncode:
        detail = completed.stderr.strip() or completed.stdout.strip()
        raise RuntimeError(f"{' '.join(argv[:3])} failed: {detail[:400]}")
    return completed.stdout.strip()


def gh_json(argv, owner=None):
    return json.loads(_run(argv, owner=owner))


def validate_cron(cron):
    fields = cron.split()
    if len(fields) != 5 or any(not CRON_FIELD_RE.match(f) for f in fields):
        raise ValueError(
            f"malformed cron {cron!r}: expected 5 fields of digits and */,- characters"
        )
    return " ".join(fields)


def rewrite_cron(text, new_cron, path):
    """Return text with only the banner-guarded cron line replaced.

    Fails loudly when the banners are missing, inverted, or the block
    between them does not contain exactly one cron line.
    """
    lines = text.split("\n")
    top = bottom = None
    for idx, line in enumerate(lines):
        if line.startswith(BANNER_TOP):
            if top is not None:
                raise ValueError(f"{path}: multiple MANAGED SCHEDULE top banners")
            top = idx
        elif line.startswith(BANNER_BOTTOM):
            if bottom is not None:
                raise ValueError(f"{path}: multiple MANAGED SCHEDULE bottom banners")
            bottom = idx
    if top is None or bottom is None:
        raise ValueError(
            f"{path}: MANAGED SCHEDULE banners absent — refusing to edit an "
            "unguarded schedule. Add the banner block from #34346 first."
        )
    if bottom <= top:
        raise ValueError(f"{path}: MANAGED SCHEDULE banners inverted")
    cron_lines = [
        idx for idx in range(top + 1, bottom) if CRON_LINE_RE.match(lines[idx])
    ]
    if len(cron_lines) != 1:
        raise ValueError(
            f"{path}: expected exactly one cron line between the banners, "
            f"found {len(cron_lines)} — refusing to guess"
        )
    idx = cron_lines[0]
    match = CRON_LINE_RE.match(lines[idx])
    quote = match.group("quote") or '"'
    lines[idx] = (
        f"{match.group('indent')}{quote}{new_cron}{quote}{match.group('trail')}"
    )
    return "\n".join(lines)


def parse_args(argv):
    parser = argparse.ArgumentParser(
        prog="manager_apply.py",
        description="Apply a github-backup schedule change through the manager (#34346).",
    )
    parser.add_argument(
        "--owner", required=True, help="owner login from schedules.json"
    )
    parser.add_argument("--cron", required=True, help='new cron, e.g. "13 6 * * 0"')
    parser.add_argument(
        "--base-dir",
        default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
        help="infra/github-backup directory holding schedules.json",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print the caller-file and store diffs; commit and write nothing",
    )
    return parser.parse_args(argv)


def main(argv=None):
    args = parse_args(argv)
    try:
        new_cron = validate_cron(args.cron)
    except ValueError as exc:
        print(f"manager_apply: {exc}", file=sys.stderr)
        return 2
    store_path = os.path.join(args.base_dir, "schedules.json")
    try:
        with open(store_path, encoding="utf-8") as handle:
            store_text = handle.read()
        store = json.loads(store_text)
    except (OSError, json.JSONDecodeError) as exc:
        print(f"manager_apply: unusable schedules.json: {exc}", file=sys.stderr)
        return 2
    entry = next(
        (e for e in store.get("owners", []) if e.get("owner") == args.owner), None
    )
    if entry is None:
        print(
            f"manager_apply: owner {args.owner!r} not in schedules.json",
            file=sys.stderr,
        )
        return 2
    if (
        not entry.get("enabled")
        or not entry.get("home_repo")
        or not entry.get("workflow_file")
    ):
        print(
            f"manager_apply: owner {args.owner!r} is not installed "
            "(enabled=false or home_repo/workflow_file unset) — no caller to rewrite",
            file=sys.stderr,
        )
        return 2
    home_repo = entry["home_repo"]
    path = f".github/workflows/{entry['workflow_file']}"
    try:
        current = gh_json(
            ["gh", "api", f"repos/{home_repo}/contents/{path}"],
            owner=home_repo.split("/")[0],
        )
        old_text = base64.b64decode(current["content"]).decode("utf-8")
        new_text = rewrite_cron(old_text, new_cron, path)
    except (RuntimeError, ValueError, KeyError) as exc:
        print(f"manager_apply: {exc}", file=sys.stderr)
        return 2
    if new_text == old_text:
        print(
            f"manager_apply: {home_repo}/{path} already schedules {new_cron!r}; "
            "no caller change needed"
        )
    else:
        caller_diff = "\n".join(
            difflib.unified_diff(
                old_text.splitlines(),
                new_text.splitlines(),
                fromfile=f"{home_repo}/{path} (current)",
                tofile=f"{home_repo}/{path} (manager apply)",
                lineterm="",
            )
        )
        print(caller_diff)
        if not args.dry_run:
            message = (
                f"chore(github-backup): manager set {args.owner} archive "
                f'schedule to "{new_cron}"\n\n'
                "Applied by infra/github-backup/bin/manager_apply.py — the "
                "github-backup manager in developing-today/code (#34346), the "
                "single sanctioned schedule-change path. Only the cron line "
                "between the MANAGED SCHEDULE banners was rewritten. The "
                "matching schedules.json store update lands via a normal PR "
                "against developing-today/code."
            )
            payload = {
                "message": message,
                "content": base64.b64encode(new_text.encode("utf-8")).decode("ascii"),
                "sha": current["sha"],
            }
            with tempfile.NamedTemporaryFile(
                "w", suffix=".json", delete=False, encoding="utf-8"
            ) as handle:
                json.dump(payload, handle)
                payload_path = handle.name
            try:
                result = gh_json(
                    [
                        "gh",
                        "api",
                        f"repos/{home_repo}/contents/{path}",
                        "--method",
                        "PUT",
                        "--input",
                        payload_path,
                    ],
                    owner=home_repo.split("/")[0],
                )
            except RuntimeError as exc:
                print(f"manager_apply: commit failed: {exc}", file=sys.stderr)
                return 2
            finally:
                os.unlink(payload_path)
            print(
                f"manager_apply: committed {result['commit']['sha']} to "
                f"{home_repo}/{path}"
            )
    if entry.get("cron") == new_cron:
        print(f"manager_apply: schedules.json already records {new_cron!r}")
        return 0
    entry["cron"] = new_cron
    new_store_text = json.dumps(store, indent=2) + "\n"
    store_diff = "\n".join(
        difflib.unified_diff(
            store_text.splitlines(),
            new_store_text.splitlines(),
            fromfile="schedules.json (current)",
            tofile="schedules.json (apply via PR)",
            lineterm="",
        )
    )
    print(store_diff)
    if args.dry_run:
        print("manager_apply: --dry-run — schedules.json NOT written")
    else:
        with open(store_path, "w", encoding="utf-8") as handle:
            handle.write(new_store_text)
        print(
            "manager_apply: schedules.json updated locally — land it via a "
            "normal PR against developing-today/code"
        )
    return 0


if __name__ == "__main__":
    sys.exit(main())
