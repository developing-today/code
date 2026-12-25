#!/usr/bin/env python3
"""Build the GitHub create-webhook JSON payload, reading the webhook
secret from its 600 temp file so the value never appears in argv or
command text. Output: ~/workspace/.secrets-tmp/wg-hook-payload.json (600).
"""

import json
import pathlib

secret = (
    pathlib.Path.home()
    .joinpath("workspace/.secrets-tmp/wg-github-secret.txt")
    .read_bytes()
    .decode()
)
payload = {
    "name": "web",
    "active": True,
    "events": ["issues"],
    "config": {
        "url": "https://webhook-gateway.developing-today.workers.dev/webhooks/github",
        "content_type": "json",
        "secret": secret,
        "insecure_ssl": "0",
    },
}
out = pathlib.Path.home() / "workspace/.secrets-tmp/wg-hook-payload.json"
out.write_text(json.dumps(payload))
out.chmod(0o600)
print("payload written:", out, out.stat().st_size, "bytes")
