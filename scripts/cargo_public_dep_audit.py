#!/usr/bin/env python3
"""Cargo public-dependency (RFC 3516) readiness audit (#26575).

Flags: dependencies annotated public=true, library crates whose public
signatures name a dependency crate (leaked type -> that dep must become
public), and whether exported_private_dependencies lint is configured.
Pure text analysis; no cargo invocation.
"""

import re

DEP_RE = re.compile(r"^\s*([A-Za-z0-9_-]+)\s*=\s*\{([^}]*)\}", re.M)
PUB_RE = re.compile(
    r"^\s*pub\s+(?:fn|struct|enum|trait|type|const|static)\b[^;{]*", re.M
)


def parse_dependencies(manifest: str) -> dict:
    deps = {}
    in_deps = False
    for line in manifest.splitlines():
        s = line.strip()
        if s.startswith("["):
            in_deps = s in (
                "[dependencies]",
                "[dev-dependencies]",
                "[build-dependencies]",
            )
            continue
        if in_deps:
            m = DEP_RE.match(line)
            if m:
                deps[m.group(1).replace("-", "_")] = {
                    "public": bool(re.search(r"public\s*=\s*true", m.group(2))),
                    "raw": m.group(2).strip(),
                }
            else:
                m2 = re.match(r"^\s*([A-Za-z0-9_-]+)\s*=", line)
                if m2:
                    deps[m2.group(1).replace("-", "_")] = {"public": False, "raw": ""}
    return deps


def leaked_dependencies(manifest: str, source: str) -> list:
    deps = parse_dependencies(manifest)
    leaked = []
    for sig in PUB_RE.findall(source):
        for name, info in deps.items():
            if re.search(rf"\b{re.escape(name)}::", sig) and not info["public"]:
                leaked.append(name)
    return sorted(set(leaked))


def lint_configured(manifest: str) -> bool:
    return "exported_private_dependencies" in manifest


def readiness(manifest: str, source: str) -> dict:
    deps = parse_dependencies(manifest)
    leaked = leaked_dependencies(manifest, source)
    return {
        "dependencies": sorted(deps),
        "public": sorted(n for n, i in deps.items() if i["public"]),
        "leaked_unannotated": leaked,
        "lint_configured": lint_configured(manifest),
        "ready": not leaked,
    }
