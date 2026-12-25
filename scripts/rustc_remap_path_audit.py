#!/usr/bin/env python3
"""Reproducible Rust release-build path-remap audit (#25649).

Shipped .rlib/.rmeta artifacts embed source paths.  Release builds
must pass --remap-path-prefix for both the workspace and $CARGO_HOME,
must not narrow -Zremap-path-scope below `all` (a narrower scope
leaves paths in some artifact kinds), and must scrub linker-recorded
paths too: -oso_prefix on Apple targets, /PDBALTPATH on Windows.
Finally the built binary itself is scanned for leaked host paths
(build.rs output and platform linkers bypass rustc remapping).
"""

from __future__ import annotations

import re

_HOST_PATH = re.compile(
    rb"(?:/home/[^/\x00]+|/Users/[^/\x00]+|/root|"
    rb"[A-Za-z]:\\Users\\[^\\\x00]+)"
)
_QUOTED = re.compile(r'"([^"]+)"|\'([^\']+)\'')


class AuditError(ValueError):
    pass


def extract_rustflags(config_text: str) -> list[str]:
    """Quoted strings from rustflags = [...] arrays in cargo config."""
    flags = []
    for match in re.finditer(r"rustflags\s*=\s*\[(.*?)\]", config_text, re.S):
        for quoted in _QUOTED.finditer(match.group(1)):
            flags.append(quoted.group(1) or quoted.group(2))
    return flags


def _remap_prefixes(flags) -> list[tuple[str, str]]:
    pairs = []
    i = 0
    while i < len(flags):
        flag = flags[i]
        value = None
        if flag.startswith("--remap-path-prefix="):
            value = flag.split("=", 1)[1]
        elif flag == "--remap-path-prefix" and i + 1 < len(flags):
            value = flags[i + 1]
            i += 1
        if value is not None:
            if "=" not in value:
                raise AuditError(f"--remap-path-prefix {value!r} is not FROM=TO")
            src, dst = value.split("=", 1)
            pairs.append((src, dst))
        i += 1
    return pairs


def _scope(flags):
    scope = None
    for i, flag in enumerate(flags):
        if flag.startswith("-Zremap-path-scope="):
            scope = flag.split("=", 1)[1]
        elif flag.startswith("--remap-path-scope="):
            scope = flag.split("=", 1)[1]
        elif flag in ("-Zremap-path-scope", "--remap-path-scope") and i + 1 < len(
            flags
        ):
            scope = flags[i + 1]
    return scope


def audit_flags(flags, *, workspace, cargo_home, shipped=True, target="") -> list[str]:
    """Findings for one release build's rustc/linker flag set."""
    findings = []
    pairs = _remap_prefixes(flags)
    sources = {src.rstrip("/") for src, _ in pairs}
    for label, path in (("workspace", workspace), ("$CARGO_HOME", cargo_home)):
        if path.rstrip("/") not in sources:
            findings.append(
                f"no --remap-path-prefix for {label} path {path!r}; "
                "host paths leak into shipped artifacts"
            )
    for src, dst in pairs:
        if src.rstrip("/") == dst.rstrip("/"):
            findings.append(
                f"--remap-path-prefix {src!r} maps to itself; that scrubs nothing"
            )
    scope = _scope(flags)
    if shipped and scope != "all":
        findings.append(
            f"remap-path-scope is {scope!r}, not 'all'; shipped "
            ".rlib/.rmeta artifacts keep unremapped paths in the "
            "excluded scopes"
        )
    joined = " ".join(flags)
    if "apple" in target and "-oso_prefix" not in joined:
        findings.append(
            "Apple target without linker -oso_prefix; debug info "
            "records absolute object paths"
        )
    if "windows" in target and "pdbaltpath" not in joined.lower():
        findings.append(
            "Windows target without /PDBALTPATH scrubbing; the PDB "
            "path embedded in the binary leaks the build directory"
        )
    return findings


def scan_binary(data: bytes, *, allowed=()) -> list[str]:
    """Leaked host paths in built bytes, with offsets.  `allowed`
    holds exact byte prefixes the caller has judged intentional."""
    findings = []
    for match in _HOST_PATH.finditer(data):
        hit = match.group(0)
        if any(hit.startswith(prefix) for prefix in allowed):
            continue
        findings.append(
            f"leaked host path {hit!r} at offset {match.start()}; "
            "build.rs or linker output bypassed path remapping"
        )
    return findings


def _self_check() -> None:
    good = [
        "--remap-path-prefix=/build/ws=/src",
        "--remap-path-prefix=/build/cargo=/cargo",
        "-Zremap-path-scope=all",
        "-C",
        "link-arg=-Wl,-oso_prefix,/build",
    ]
    assert (
        audit_flags(
            good,
            workspace="/build/ws",
            cargo_home="/build/cargo",
            target="aarch64-apple-darwin",
        )
        == []
    )
    bad = ["--remap-path-prefix=/build/ws=/build/ws", "-Zremap-path-scope=debuginfo"]
    assert (
        len(
            audit_flags(
                bad,
                workspace="/build/ws",
                cargo_home="/build/cargo",
                target="x86_64-pc-windows-msvc",
            )
        )
        == 4
    )
    assert scan_binary(b"xx/home/alice/proj\x00") != []
    assert scan_binary(b"xx/src/main.rs\x00") == []
    cfg = 'rustflags = ["-Zremap-path-scope=all", "--cfg", "x"]'
    assert extract_rustflags(cfg)[0] == "-Zremap-path-scope=all"
    print("rustc_remap_path_audit self-check ok")


if __name__ == "__main__":
    _self_check()
