#!/usr/bin/env python3
"""Set a Worker secret on webhook-gateway without the value ever touching
argv, shell history, or a trailing newline.

Usage: set-secret.py <secret-name> <value-file>

Reads the Cloudflare API token from ~/workspace/.secrets-tmp/cf-day-token.txt
and the secret value from <value-file> (exact bytes, no newline added),
then runs `wrangler secret put` with cwd = this script's directory.
Modeled on ~/tools/cloudflare/wrangler-secret.py, which hardcodes the
nix-cache project dir and so cannot be reused here.
"""

import pathlib
import subprocess
import sys

HERE = pathlib.Path(__file__).resolve().parent
TOKEN_FILE = pathlib.Path.home() / "workspace/.secrets-tmp/cf-day-token.txt"

name = sys.argv[1]
value = pathlib.Path(sys.argv[2]).read_bytes().decode()
token = TOKEN_FILE.read_bytes().decode().strip()

import os

env = dict(os.environ)
env["CLOUDFLARE_API_TOKEN"] = token
env["CLOUDFLARE_ACCOUNT_ID"] = "234b866b99ce2b142d7963d8d139cbfa"
r = subprocess.run(
    ["wrangler", "secret", "put", name],
    env=env,
    input=value,  # exact bytes; wrangler stores stdin verbatim
    capture_output=True,
    text=True,
    timeout=180,
    cwd=str(HERE),
)
print(r.stdout[-300:])
print(r.stderr[-300:], file=sys.stderr)
sys.exit(r.returncode)
