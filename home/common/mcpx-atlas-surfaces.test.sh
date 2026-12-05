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
import subprocess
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
    "mcpx-atlas-surface-settings.nix",
    "MCPX_PLUGIN_PINNED_ENDPOINT",
    'OPENCODE_BINARY = "${opencodeWrapped}/bin/opencode";',
    "OPENCODE_CONFIG = \"%h/.local/state/opencode/opencode-runtime.jsonc\";",
    "atlasSurfaceIsolationEnabled",
    "opencode.attach = false",
    "mcpxAtlasSurfaceBindings.opencode.endpoint",
    "mcpxAtlasSurfaceBindings.openchamber.endpoint",
    "mcpx-atlas-opencode",
    "mcpx-atlas-openchamber",
):
    if fragment not in config:
        raise SystemExit(f"home configuration is missing the surface binding: {fragment}")

for surface, binding in expected.items():
    expression = f'''let
      surfaces = builtins.fromJSON (builtins.readFile ./home/common/mcpx-atlas-surfaces.json);
      baseSettings = {{
        daemon.port = 34005;
        mcpServers.atlas.auth = {{ type = "bearer"; token = "shared-placeholder"; }};
        mcpServers.shared = {{ command = "mock"; }};
      }};
    in import ./home/common/mcpx-atlas-surface-settings.nix {{
      inherit baseSettings;
      binding = surfaces.{surface};
    }}'''
    result = subprocess.run(
        ["nix", "eval", "--impure", "--json", "--expr", expression],
        cwd=root,
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"Nix could not evaluate the {surface} config generator: {result.stderr}")
    generated = json.loads(result.stdout)
    if generated["daemon"]["port"] != binding["port"]:
        raise SystemExit(f"{surface} config generated the wrong daemon port")
    if generated["mcpServers"]["atlas"]["auth"]["token"] != "${" + binding["token_env"] + "}":
        raise SystemExit(f"{surface} config does not use its dedicated secret environment name")
    if generated["mcpServers"]["shared"]["command"] != "mock":
        raise SystemExit(f"{surface} config dropped the shared mcpx server catalog")
module_check = subprocess.run(
    [
        "nix",
        "eval",
        "--impure",
        "--json",
        "--extra-experimental-features",
        "nix-command flakes",
        '.#nixosConfigurations.amd.config.home-manager.users.user.systemd.user.services.opencode.Unit."X-RestartIfChanged"',
    ],
    cwd=root,
    check=False,
    capture_output=True,
    text=True,
)
if module_check.returncode != 0:
    raise SystemExit(f"NixOS module evaluation failed for the OpenCode unit: {module_check.stderr}")
print("ok - OpenCode and OpenChamber have distinct endpoint and secret-name bindings")
PY
