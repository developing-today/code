#!/usr/bin/env python3
"""Set a Worker secret on webhook-gateway without the value ever touching
argv, shell history, or a trailing newline.

Command line (declared in full, #3352):
  set-secret.py <secret-name> <value-file>
Anything else is a usage error (exit 2) before any file is read or any
subprocess runs.

Reads the Cloudflare API token from ~/workspace/.secrets-tmp/cf-day-token.txt
and passes <value-file> to `cf workers secrets update --text @<value-file>`
(cf reads the value from the file byte-exactly; nothing is added or
stripped). The Worker is named explicitly (--worker webhook-gateway,
the name in wrangler.toml) instead of inherited from a project cwd.
Modeled on pkgs/cf/cf-secret.py, the generic bridge helper.

The cf binary resolves as $CF_BIN when set, else ~/tools/bin/cf when
executable, else `cf` on PATH.
"""

import os
import pathlib
import shutil
import subprocess
import sys

USAGE = "Usage: set-secret.py <secret-name> <value-file>"
WORKER = "webhook-gateway"
TOKEN_FILE = pathlib.Path.home() / "workspace/.secrets-tmp/cf-day-token.txt"
ACCOUNT_ID = "234b866b99ce2b142d7963d8d139cbfa"


def cf_binary() -> str:
    env_bin = os.environ.get("CF_BIN")
    if env_bin:
        return env_bin
    seat_bin = pathlib.Path.home() / "tools" / "bin" / "cf"
    if os.access(seat_bin, os.X_OK):
        return str(seat_bin)
    on_path = shutil.which("cf")
    if on_path:
        return on_path
    print(
        "set-secret: no cf binary found ($CF_BIN unset, ~/tools/bin/cf "
        "absent, no cf on PATH)",
        file=sys.stderr,
    )
    sys.exit(2)


def main() -> int:
    if len(sys.argv) != 3:
        print(USAGE, file=sys.stderr)
        return 2
    name, value_file = sys.argv[1], sys.argv[2]
    if not pathlib.Path(value_file).is_file():
        print(f"set-secret: value file not found: {value_file}", file=sys.stderr)
        return 2
    token = TOKEN_FILE.read_bytes().decode().strip()

    env = dict(os.environ)
    env["CLOUDFLARE_API_TOKEN"] = token
    env["CLOUDFLARE_ACCOUNT_ID"] = ACCOUNT_ID
    r = subprocess.run(
        [
            cf_binary(),
            "workers",
            "secrets",
            "update",
            name,
            "--worker",
            WORKER,
            "--text",
            f"@{value_file}",
        ],
        env=env,
        capture_output=True,
        text=True,
        timeout=180,
    )
    print(r.stdout[-300:])
    print(r.stderr[-300:], file=sys.stderr)
    return r.returncode


if __name__ == "__main__":
    sys.exit(main())
