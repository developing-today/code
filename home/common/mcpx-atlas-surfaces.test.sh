#!/usr/bin/env bash
# CLI contract: no arguments; any argument is a usage error.
# Oracle: the declared endpoints, token environment names, and Fleet secret
# names form four unique, loopback-only surface bindings.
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
openclaw_path = root / "home/openclaw/default.nix"
user_profile_path = root / "home/user/default.nix"
surfaces = json.loads(manifest_path.read_text())
enabled = surfaces.pop("enabled", None)
if enabled is not False:
    raise SystemExit("four-surface isolation must remain disabled until credentials and policies exist")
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
    "openclaw": {
        "port": 34008,
        "endpoint": "http://127.0.0.1:34008",
        "token_env": "ATLAS_SEARCH_OPENCLAW_TOKEN",
        "secret_name": "atlas.mcp.openclaw-token",
    },
    "muse": {
        "port": 34009,
        "endpoint": "http://127.0.0.1:34009",
        "token_env": "ATLAS_SEARCH_MUSE_LANE_TOKEN",
        "secret_name": "atlas.mcp.muse-lane-token",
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
openclaw = openclaw_path.read_text()
user_profile = user_profile_path.read_text()
for fragment in (
    "mcpx-atlas-surfaces.json",
    "mcpx-atlas-surface-settings.nix",
    "mcpx-atlas-muse-server.nix",
    "MCPX_PLUGIN_PINNED_ENDPOINT",
    'OPENCODE_BINARY = "${opencodeWrapped}/bin/opencode";',
    "OPENCODE_CONFIG = \"%h/.local/state/opencode/opencode-runtime.jsonc\";",
    "atlasSurfaceIsolationEnabled",
    "atlas-surface-isolation-enabled.nix",
    "opencode.attach = false",
    "mcpxAtlasSurfaceBindings.opencode.endpoint",
    "mcpxAtlasSurfaceBindings.openchamber.endpoint",
    "mcpx-atlas-opencode",
    "mcpx-atlas-openchamber",
    "mcpxAtlasSurfaceBindings.muse.endpoint",
    "mcpx-atlas-openclaw",
    "mcpx-atlas-muse",
    "MUSE_MCPX_DAEMON_ENDPOINT",
    "mcpxAtlasMuseServer",
    "doc/agents/atlas-mcp-surface-isolation.md",
):
    if fragment not in config:
        raise SystemExit(f"home configuration is missing the surface binding: {fragment}")
if "hostName = config.networking.hostName;" not in user_profile:
    raise SystemExit("the user profile must pass the NixOS host name to the surface isolation gate")
if "atlas-surface-isolation-enabled.nix" not in openclaw:
    raise SystemExit("OpenClaw must use the same host-scoped surface isolation gate")
if config.count("systemd.user.services.opencode.Unit =") != 1:
    raise SystemExit("OpenCode unit settings must be merged through exactly one Unit definition")
for fragment in (
    "mcpxAtlasSurfaceBindings.openclaw.endpoint",
    "MCPX_PLUGIN_PINNED_ENDPOINT=1",
    "MCPX_SURFACE_BINDING = \"openclaw\"",
    "systemd.user.services.openclaw-gateway = {",
    "Service.Environment = lib.mkIf atlasSurfaceIsolationEnabled",
    "mcpx-atlas-openclaw.service",
):
    if fragment not in openclaw:
        raise SystemExit(f"OpenClaw is missing its isolated Atlas binding: {fragment}")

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
muse_expression = """import ./home/common/mcpx-atlas-muse-server.nix {
  command = "/nix/store/mock-mcpx/bin/mcpx";
  config = "/nix/store/mock-mcpx-atlas-muse-config.json";
}"""
result = subprocess.run(
    ["nix", "eval", "--impure", "--json", "--expr", muse_expression],
    cwd=root,
    check=False,
    capture_output=True,
    text=True,
)
if result.returncode != 0:
    raise SystemExit(f"Nix could not evaluate the Muse client binding: {result.stderr}")
muse_server = json.loads(result.stdout)
if muse_server["env"] != {
    "MCPX_CONFIG": "/nix/store/mock-mcpx-atlas-muse-config.json",
    "MCPX_DAEMON_ENDPOINT": "$" + "{MCPX_DAEMON_ENDPOINT}",
    "MCPX_PLUGIN_PINNED_ENDPOINT": "1",
    "MCPX_SURFACE_BINDING": "muse",
}:
    raise SystemExit(f"Muse client is not pinned to the Muse endpoint and config: {muse_server!r}")
if any(binding["endpoint"] in muse_server["env"].values() for binding in expected.values()):
    raise SystemExit("Muse client must resolve its endpoint from its own process environment")

gate_expression = """let
  enabled = import ./home/common/atlas-surface-isolation-enabled.nix;
in {
  amd = enabled { enabled = true; hostName = "amd"; };
  nixos = enabled { enabled = true; hostName = "nixos"; };
  disabled = enabled { enabled = false; hostName = "amd"; };
}"""
result = subprocess.run(
    ["nix", "eval", "--impure", "--json", "--expr", gate_expression],
    cwd=root,
    check=False,
    capture_output=True,
    text=True,
)
if result.returncode != 0:
    raise SystemExit(f"Nix could not evaluate the host isolation gate: {result.stderr}")
gate = json.loads(result.stdout)
if gate != {"amd": True, "nixos": False, "disabled": False}:
    raise SystemExit(f"surface isolation is not restricted to the enabled AMD laptop: {gate!r}")

print("ok - four Atlas surfaces have distinct endpoint and secret-name bindings")
PY
