#!/usr/bin/env python3
"""Validate OTel Collector zpagesextension configuration (#27152).

Rules:
- zpages requires a real TracerProvider: combining the extension with
  service.telemetry.traces.level: none is an error (the extension
  renders tracez from the provider that level none disables).
- A support_bundle endpoint bound to a non-localhost address without
  an authenticator is a warning: the bundle exposes process/runtime
  internals to anyone who can reach the port.
- A zpages extension defined but not enabled in service.extensions is
  a warning (dead config that looks live).

Support bundle HTTP behaviours (documented contract):
- 400: malformed request (e.g. unknown bundle component / bad query);
  the body names the rejected parameter, no bundle is produced.
- 429: a bundle is already being generated; generation is
  single-flight, so concurrent requests are rejected rather than
  queued. Retry after the in-flight bundle completes; do not treat
  429 as a collector failure.
"""

from __future__ import annotations

import ipaddress
import sys

SUPPORT_BUNDLE_BEHAVIOURS = {
    400: "malformed request; body names the rejected parameter, no bundle produced",
    429: "bundle generation already in flight (single-flight); retry later",
}
DEFAULT_ENDPOINT = "localhost:55679"


def _is_localhost(host):
    if host in ("localhost", ""):
        return True
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


def _endpoint_host(endpoint):
    text = str(endpoint).strip()
    if text.startswith("["):  # [::1]:55679
        return text[1:].split("]", 1)[0]
    return text.rsplit(":", 1)[0] if ":" in text else text


def validate_config(config):
    """Return (errors, warnings) for a parsed collector config dict."""
    errors = []
    warnings = []
    if not isinstance(config, dict):
        return ["config is not a mapping"], warnings
    extensions = config.get("extensions") or {}
    service = config.get("service") or {}
    zpages = None
    zpages_name = None
    for name, body in extensions.items():
        if name == "zpages" or name.startswith("zpages/"):
            zpages_name = name
            zpages = body or {}
            break
    if zpages is None:
        return errors, warnings

    telemetry = service.get("telemetry") or {}
    traces = telemetry.get("traces") or {}
    if str(traces.get("level", "")).lower() == "none":
        errors.append(
            "zpagesextension is incompatible with "
            "service.telemetry.traces.level: none (no TracerProvider "
            "for tracez to render)"
        )

    enabled = service.get("extensions") or []
    if zpages_name not in enabled:
        warnings.append(
            "extension {} defined but not enabled in service.extensions".format(
                zpages_name
            )
        )

    support_bundle = zpages.get("support_bundle") or {}
    endpoint = support_bundle.get("endpoint", DEFAULT_ENDPOINT)
    host = _endpoint_host(endpoint)
    auth = support_bundle.get("auth") or {}
    if not _is_localhost(host) and not auth.get("authenticator"):
        warnings.append(
            "support_bundle endpoint {} is non-localhost without an "
            "authenticator; bundle exposes runtime internals".format(endpoint)
        )
    return errors, warnings


def _scalar(text):
    text = text.strip().strip("'\"")
    if text in ("true", "True"):
        return True
    if text in ("false", "False"):
        return False
    return text


def parse_yaml_subset(text):
    """Parse the mapping/scalar/list subset collector configs use here.

    Supports nested mappings by indentation, `- item` scalar lists and
    inline [a, b] lists. Not a general YAML parser; anchors, multiline
    strings and flow mappings are out of scope.
    """
    root = {}
    stack = [(-1, root)]
    for raw in text.splitlines():
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        stripped = raw.strip()
        while stack and indent <= stack[-1][0]:
            stack.pop()
        parent = stack[-1][1]
        if stripped.startswith("- "):
            if isinstance(parent, list):
                parent.append(_scalar(stripped[2:]))
            continue
        key, sep, value = stripped.partition(":")
        if not sep:
            continue
        key = key.strip()
        value = value.strip()
        if isinstance(parent, list):
            continue
        if value == "":
            child = {}
            parent[key] = child
            stack.append((indent, child))
        elif value.startswith("[") and value.endswith("]"):
            parent[key] = [
                _scalar(item) for item in value[1:-1].split(",") if item.strip()
            ]
        else:
            parent[key] = _scalar(value)
    # service.extensions as a block list: the subset parser stores the
    # key as an empty mapping; normalise empty mapping to empty list is
    # wrong for other keys, so only fix the known list key when its
    # items were dropped. Block-list items under a mapping key are
    # handled by re-scan below.
    return _fix_block_lists(text, root)


def _fix_block_lists(text, root):
    """Recover `- item` lists that follow a bare `key:` line."""
    lines = text.splitlines()
    for index, raw in enumerate(lines):
        stripped = raw.strip()
        if not stripped.endswith(":") or stripped.startswith("-"):
            continue
        key = stripped[:-1].strip()
        items = []
        for follow in lines[index + 1 :]:
            follow_stripped = follow.strip()
            if follow_stripped.startswith("- "):
                items.append(_scalar(follow_stripped[2:]))
            elif follow_stripped == "":
                continue
            else:
                break
        if items:
            _set_nested(root, key, items)
    return root


def _set_nested(node, key, value):
    if isinstance(node, dict):
        if key in node and isinstance(node[key], dict) and not node[key]:
            node[key] = value
            return True
        for child in node.values():
            if _set_nested(child, key, value):
                return True
    return False


def main(argv):
    if len(argv) < 2:
        print("usage: otel_zpages_validator.py <collector-config.yaml>")
        return 2
    with open(argv[1], encoding="utf-8") as handle:
        config = parse_yaml_subset(handle.read())
    errors, warnings = validate_config(config)
    for error in errors:
        print("ERROR: " + error)
    for warning in warnings:
        print("WARNING: " + warning)
    if not errors and not warnings:
        print("zpages config OK")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
