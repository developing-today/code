#!/usr/bin/env python3
"""Usage: fetch_signing_secrets.py --out-dir DIR

Actions publish job only. Fetches the four android-signing.* entries
from the Fleet Secrets Door over GitHub Actions OIDC (the grant in
pkgs/fleet/hosted-worker/src/secrets-door.ts) and writes one 0600
file per entry into DIR for sign-apk.sh. Values are masked in the
job log and never printed; the key is never staged as a GitHub
secret. Requires ACTIONS_ID_TOKEN_REQUEST_URL and
ACTIONS_ID_TOKEN_REQUEST_TOKEN (the job's id-token: write grant).
"""

import json
import os
from pathlib import Path
import sys
import urllib.error
import urllib.request

NAMES = (
    "android-signing.key-alias",
    "android-signing.keystore-base64",
    "android-signing.keystore-password",
    "android-signing.key-password",
)
AUDIENCE = "fleet-secrets-turso-admin"
LOOKUP = "https://fleet-hosted.developing-today.workers.dev/v1/secrets/actions/lookup"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def get_json(url, token):
    # An explicit User-Agent: the default Python-urllib agent is
    # refused at the Cloudflare edge in front of the door (run
    # 52898386829 got a bare 403 before the Worker ran), while the
    # curl-based door clients pass.
    request = urllib.request.Request(url, headers={
        "Authorization": f"Bearer {token}",
        "User-Agent": "id-launchpad-publish (GitHub Actions)",
        "Accept": "application/json",
    })
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.loads(response.read())
    except urllib.error.HTTPError as error:
        # Surface the door's error code (never a value) so a grant
        # denial is distinguishable from an edge refusal.
        detail = ""
        try:
            payload = json.loads(error.read())
            if isinstance(payload, dict) and isinstance(payload.get("error"), str):
                detail = f": {payload['error']}"
        except (ValueError, OSError):
            pass
        raise ValueError(f"Secrets Door request failed with HTTP {error.code}{detail}") from error


def parse_entries(payload):
    """Return {name: value} for exactly the granted signing entries."""
    require(isinstance(payload, dict) and isinstance(payload.get("entries"), list),
            "Secrets Door answer carried no entries list")
    entries = {}
    for entry in payload["entries"]:
        require(isinstance(entry, dict), "Malformed Secrets Door entry")
        name = entry.get("name")
        require(name in NAMES and name not in entries, "Unexpected Secrets Door entry")
        require(entry.get("found") is True, f"Secrets Door has no {name}")
        value = entry.get("value")
        require(isinstance(value, str) and value, f"Secrets Door value for {name} is empty")
        entries[name] = value
    require(set(entries) == set(NAMES), "Secrets Door answer is missing signing entries")
    return entries


def write_entries(out_dir, entries):
    out_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
    os.chmod(out_dir, 0o700)
    for name in NAMES:
        value = entries[name]
        # Mask before anything else can echo the value; mask per line
        # because the log masker matches whole lines.
        for line in value.splitlines() or [value]:
            if line:
                print(f"::add-mask::{line}")
        path = out_dir / name
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as stream:
            stream.write(value)
        os.chmod(path, 0o600)


def main(argv):
    if len(argv) != 3 or argv[1] != "--out-dir" or not argv[2] or argv[2].startswith("-"):
        sys.exit("Usage: fetch_signing_secrets.py --out-dir DIR")
    request_url = os.environ.get("ACTIONS_ID_TOKEN_REQUEST_URL", "")
    request_token = os.environ.get("ACTIONS_ID_TOKEN_REQUEST_TOKEN", "")
    require(request_url and request_token,
            "ACTIONS_ID_TOKEN_REQUEST_URL/TOKEN missing; the job needs id-token: write")
    separator = "&" if "?" in request_url else "?"
    oidc = get_json(f"{request_url}{separator}audience={AUDIENCE}", request_token)
    token = oidc.get("value") if isinstance(oidc, dict) else None
    require(isinstance(token, str) and token, "OIDC token request returned no token")
    query = "&".join(f"name={name}" for name in NAMES)
    entries = parse_entries(get_json(f"{LOOKUP}?{query}", token))
    write_entries(Path(argv[2]), entries)
    print(f"Fetched {len(entries)} signing entries from the Secrets Door")


if __name__ == "__main__":
    main(sys.argv)
