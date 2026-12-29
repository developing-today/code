#!/usr/bin/env python3
"""cf-authed — run the Cloudflare `cf` CLI with an API token that never
touches disk, argv, files, or this wrapper's output.

Command line (declared in full, #3352): cf-authed.py <cf args...>
This wrapper declares no options of its own: every argument after the
program name is passed verbatim to cf (passthrough is the contract —
the caller owns the cf command line).

Stdin: the API token, surrounding whitespace stripped. Empty stdin is
a usage error (exit 2) before any subprocess runs.

The token reaches the child only as the CLOUDFLARE_API_TOKEN
environment variable. The cf binary resolves as $CF_BIN when set, else
~/tools/bin/cf when executable, else `cf` on PATH.

Replaces wrangler-authed.py (wrangler ban, #35124 cluster C): same
stdin-token contract, cf instead of wrangler.
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path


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
        "cf-authed: no cf binary found ($CF_BIN unset, ~/tools/bin/cf "
        "absent, no cf on PATH)",
        file=sys.stderr,
    )
    sys.exit(2)


def main() -> int:
    token = sys.stdin.read().strip()
    if not token:
        print("cf-authed: no token received on stdin", file=sys.stderr)
        return 2
    env = dict(os.environ)
    env["CLOUDFLARE_API_TOKEN"] = token
    r = subprocess.run([cf_binary()] + sys.argv[1:], env=env, timeout=300)
    return r.returncode


if __name__ == "__main__":
    sys.exit(main())
