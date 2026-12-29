#!/usr/bin/env python3
"""cf-secret — set one Worker secret via `cf workers secrets update`
without the value ever touching argv, a shell, or a trailing newline.

Command line (declared in full, #3352):
  cf-secret.py --worker <name> [--dry-run]
  --worker <name>   Worker script name (required — cf takes it
                    explicitly; the wrangler-era helper inherited it
                    from a hard-coded project cwd, a wart not repeated
                    here). `--worker=<name>` works identically.
  --dry-run         Forward cf's --dry-run: validate and print the
                    request (cf redacts the value) without executing.
Anything else — unknown flag, stray positional, valueless --worker,
missing --worker — is a usage error (exit 2) before stdin is read or
any subprocess runs.

Stdin: one JSON object {"token": ..., "name": ..., "value": ...}.
  token — Cloudflare API token; reaches the child only as the
          CLOUDFLARE_API_TOKEN environment variable.
  name  — the secret's name.
  value — the secret value, used byte-exactly: nothing is added,
          stripped, or appended (a stray trailing newline breaks
          timingSafeEqual checks and SigV4 signatures — the failure
          this helper exists to prevent).

cf has no stdin route for secret values, but `cf workers secrets
update --text @<file>` reads the value from a file (verified against
cf 1.0.0-beta.20 by dry-run + ENOENT probe, 2026-12-29, #35124): the
value is written to a 0600 temp file, passed by @file reference, and
the file is removed on every exit path. The value never appears in
argv. The cf binary resolves as in cf-authed.py ($CF_BIN, then
~/tools/bin/cf, then PATH).

Replaces wrangler-secret.py (wrangler ban, #35124 cluster C).
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

USAGE = "Usage: cf-secret.py --worker <name> [--dry-run]"


def cf_binary() -> str:
    env_bin = os.environ.get("CF_BIN")
    if env_bin:
        return env_bin
    seat_bin = Path.home() / "tools" / "bin" / "cf"
    if os.access(seat_bin, os.X_OK):
        return str(seat_bin)
    on_path = shutil.which("cf")
    if on_path:
        return on_path
    print(
        "cf-secret: no cf binary found ($CF_BIN unset, ~/tools/bin/cf "
        "absent, no cf on PATH)",
        file=sys.stderr,
    )
    sys.exit(2)


def parse_args(argv: list[str]) -> tuple[str, bool]:
    worker = None
    dry_run = False
    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg == "--worker":
            if i + 1 >= len(argv):
                print(f"cf-secret: --worker needs a value\n{USAGE}", file=sys.stderr)
                sys.exit(2)
            worker = argv[i + 1]
            i += 2
        elif arg.startswith("--worker="):
            worker = arg[len("--worker=") :]
            if not worker:
                print(f"cf-secret: --worker needs a value\n{USAGE}", file=sys.stderr)
                sys.exit(2)
            i += 1
        elif arg == "--dry-run":
            dry_run = True
            i += 1
        else:
            print(f"cf-secret: unaccounted argument: {arg}\n{USAGE}", file=sys.stderr)
            sys.exit(2)
    if not worker:
        print(f"cf-secret: --worker is required\n{USAGE}", file=sys.stderr)
        sys.exit(2)
    return worker, dry_run


def main() -> int:
    worker, dry_run = parse_args(sys.argv[1:])
    try:
        cfg = json.load(sys.stdin)
        token, name, value = cfg["token"], cfg["name"], cfg["value"]
    except (ValueError, KeyError, TypeError) as e:
        print(
            f"cf-secret: stdin must be one JSON object with token, name, "
            f"value ({e})\n{USAGE}",
            file=sys.stderr,
        )
        return 2
    env = dict(os.environ)
    env["CLOUDFLARE_API_TOKEN"] = token
    fd, tmp = tempfile.mkstemp(prefix="cf-secret-")
    try:
        os.write(fd, value.encode())
        os.close(fd)
        fd = -1
        args = [
            cf_binary(),
            "workers",
            "secrets",
            "update",
            name,
            "--worker",
            worker,
            "--text",
            f"@{tmp}",
        ]
        if dry_run:
            args.append("--dry-run")
        r = subprocess.run(
            args, env=env, capture_output=True, text=True, timeout=180
        )
        print(r.stdout[-400:])
        print(r.stderr[-400:], file=sys.stderr)
        return r.returncode
    finally:
        if fd >= 0:
            os.close(fd)
        os.unlink(tmp)


if __name__ == "__main__":
    sys.exit(main())
