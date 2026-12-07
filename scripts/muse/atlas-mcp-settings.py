#!/usr/bin/env python3
"""Merge or remove the managed Atlas MCP entry in Muse settings.

CLI contract: --settings PATH --server-json PATH --mode {enable,disable};
unknown or missing arguments are usage errors before any file access.
"""

import argparse
import json
import os
from pathlib import Path
import stat
import tempfile


SERVER_KEY = "mcpx-atlas"
MANAGED_MARKER = "muse"


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--settings", required=True, type=Path)
    parser.add_argument("--server-json", required=True, type=Path)
    parser.add_argument("--mode", required=True, choices=("enable", "disable"))
    return parser.parse_args(argv)


def load_json(path, description):
    try:
        return json.loads(path.read_text())
    except (OSError, json.JSONDecodeError) as exc:
        raise SystemExit(
            f"atlas-mcp-settings: cannot read {description}: {exc}"
        ) from exc


def managed_entry(value):
    return (
        isinstance(value, dict)
        and isinstance(value.get("env"), dict)
        and value["env"].get("MCPX_SURFACE_BINDING") == MANAGED_MARKER
    )


def write_atomic(path, document):
    path.parent.mkdir(parents=True, exist_ok=True)
    old_mode = stat.S_IMODE(path.stat().st_mode) if path.exists() else 0o600
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w") as stream:
            json.dump(document, stream, indent=2)
            stream.write("\n")
            stream.flush()
            os.fsync(stream.fileno())
        os.chmod(temporary, old_mode)
        os.replace(temporary, path)
    finally:
        try:
            os.unlink(temporary)
        except FileNotFoundError:
            pass


def apply(settings_path, server_path, mode):
    server = load_json(server_path, "server definition")
    if not isinstance(server, dict) or not managed_entry(server):
        raise SystemExit(
            "atlas-mcp-settings: server definition lacks the Muse ownership marker"
        )

    if settings_path.is_symlink():
        raise SystemExit("atlas-mcp-settings: refusing symlinked Muse settings")
    if settings_path.exists():
        settings = load_json(settings_path, "Muse settings")
    else:
        settings = {}
    if not isinstance(settings, dict):
        raise SystemExit("atlas-mcp-settings: Muse settings must be a JSON object")

    servers = settings.get("mcpServers", {})
    if not isinstance(servers, dict):
        raise SystemExit("atlas-mcp-settings: mcpServers must be a JSON object")

    current = servers.get(SERVER_KEY)
    if mode == "enable":
        if current is not None and not managed_entry(current):
            raise SystemExit(
                "atlas-mcp-settings: refusing to replace an unmanaged mcpx-atlas server"
            )
        servers[SERVER_KEY] = server
        settings["mcpServers"] = servers
        write_atomic(settings_path, settings)
    elif current is not None:
        if not managed_entry(current):
            raise SystemExit(
                "atlas-mcp-settings: refusing to remove an unmanaged mcpx-atlas server"
            )
        del servers[SERVER_KEY]
        if servers:
            settings["mcpServers"] = servers
        else:
            settings.pop("mcpServers", None)
        write_atomic(settings_path, settings)


def main(argv=None):
    args = parse_args(argv)
    apply(args.settings, args.server_json, args.mode)


if __name__ == "__main__":
    main()
