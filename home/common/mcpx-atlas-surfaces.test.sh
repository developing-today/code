#!/usr/bin/env bash
# CLI contract: no arguments; any argument is a usage error.
# Oracle: the declared OpenCode/OpenChamber endpoints, token environment names,
# and Fleet secret names form two unique, loopback-only surface bindings.
set -euo pipefail

usage() {
  echo "Usage: $0" >&2
  exit 2
}
(( $# == 0 )) || usage

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
python3 - "$repo_root" <<'PY'
import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
manifest_path = root / "home/common/mcpx-atlas-surfaces.json"
config_path = root / "home/common/default.nix"
surfaces = json.loads(manifest_path.read_text())
expected = {
    "opencode": {
        "port": 34006,
        "endpoint": "http://127.0.0.1:34006",
        "token_env": "ATLAS_SEARCH_OPENCODE_TOKEN",
        "secret_name": "atlas.mcp.opencode-token",
    },
    "openchamber": {
        "port": 34007,
        "endpoint": "http://127.0.0.1:34007",
        "token_env": "ATLAS_SEARCH_OPENCHAMBER_TOKEN",
        "secret_name": "atlas.mcp.openchamber-token",
    },
}
if surfaces != expected:
    raise SystemExit(f"surface mapping does not match the reviewed contract: {surfaces!r}")
if len({item["port"] for item in surfaces.values()}) != len(surfaces):
    raise SystemExit("surface daemon ports must be unique")
if len({item["token_env"] for item in surfaces.values()}) != len(surfaces):
    raise SystemExit("surface token environment names must be unique")
if len({item["secret_name"] for item in surfaces.values()}) != len(surfaces):
    raise SystemExit("surface Fleet secret names must be unique")
config = config_path.read_text()
for fragment in (
    "mcpx-atlas-surfaces.json",
    "MCPX_PLUGIN_PINNED_ENDPOINT",
    "atlasSurfaceIsolationEnabled",
    "opencode.attach = false",
):
    if fragment not in config:
        raise SystemExit(f"home configuration is missing the surface binding: {fragment}")
print("ok - OpenCode and OpenChamber have distinct endpoint and secret-name bindings")
PY
