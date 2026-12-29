#!/usr/bin/env python3
"""Cargo alternate-registry package.publish policy check (#27126).

Internal crates must never be publishable to crates.io by accident:
`publish` must be `false` or an explicit registry list
(`publish = ["<registry>"]`). A missing key or `publish = true` means
crates.io. Registry index URLs should use the sparse protocol
(`sparse+https://...`); a bare git index is slow and a finding.
"""

import re
import sys


def check_manifest(manifest, internal=True):
    """manifest: {package: {name, publish?}, registries: {name: {index}}}."""
    findings = []
    package = manifest.get("package") or {}
    name = package.get("name", "<unnamed>")
    publish = package.get("publish", None)

    if internal:
        if publish is None:
            findings.append(
                f"{name}: publish unset (defaults to crates.io); "
                'declare publish = false or publish = ["<registry>"]'
            )
        elif publish is True:
            findings.append(f"{name}: publish = true targets crates.io")
        elif publish is False:
            pass
        elif isinstance(publish, list):
            if not publish:
                findings.append(f"{name}: publish list is empty; use publish = false")
            registries = manifest.get("registries") or {}
            for registry in publish:
                if registry not in registries:
                    findings.append(
                        f"{name}: publish registry {registry!r} not declared in [registries]"
                    )
        else:
            findings.append(
                f"{name}: publish has invalid type {type(publish).__name__}"
            )

    for reg_name, reg in (manifest.get("registries") or {}).items():
        index = (reg or {}).get("index", "")
        if not index:
            findings.append(f"registry {reg_name}: index URL missing")
        elif index.startswith("sparse+"):
            if not index.startswith("sparse+https://"):
                findings.append(f"registry {reg_name}: sparse index must be https")
        elif index.startswith(("https://", "git://", "ssh://")):
            findings.append(
                f"registry {reg_name}: git index {index!r}; prefer sparse+https://"
            )
        else:
            findings.append(f"registry {reg_name}: unrecognized index URL {index!r}")
    return findings


def parse_publish_line(toml_text):
    """Extract package.publish from Cargo.toml text (bounded, no TOML dep).

    Returns (found, value) where value is False/True/list-of-str.
    Only the [package] table is consulted; publish.workspace = true is
    reported as the string "workspace" so callers can resolve inheritance.
    """
    in_package = False
    for raw in toml_text.splitlines():
        line = raw.strip()
        if line.startswith("["):
            in_package = line == "[package]"
            continue
        if not in_package:
            continue
        if re.match(r"publish\.workspace\s*=\s*true$", line):
            return True, "workspace"
        m = re.match(r"publish\s*=\s*(.+)$", line)
        if not m:
            continue
        value = m.group(1).strip()
        if value == "false":
            return True, False
        if value == "true":
            return True, True
        if value.startswith("["):
            return True, re.findall(r'"([^"]+)"', value)
        if value.startswith("{") and "workspace" in value:
            return True, "workspace"
        return True, value
    return False, None


def self_check():
    good = {
        "package": {"name": "x", "publish": ["internal"]},
        "registries": {"internal": {"index": "sparse+https://example.invalid/index/"}},
    }
    assert check_manifest(good) == []
    assert check_manifest({"package": {"name": "x"}})
    assert parse_publish_line('[package]\npublish = ["internal"]\n') == (
        True,
        ["internal"],
    )
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("cargo_publish_policy self-check ok")
