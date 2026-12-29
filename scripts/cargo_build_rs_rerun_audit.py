#!/usr/bin/env python3
"""Cargo build.rs rerun-if-* invalidation audit (#26536).

Cargo's build-script invalidation contract:

* With no ``rerun-if-changed`` directive at all, Cargo reruns the
  script when any file in the package changes (safe, broad).
* Emitting even one ``rerun-if-changed`` disables that default: only
  the named paths (and ``rerun-if-env-changed`` variables) invalidate.
  A script that then reads a file or environment variable it did not
  declare goes stale silently -- the classic build.rs bug.
* Legacy ``cargo:rerun-if-*`` spelling still works but the namespaced
  ``cargo::rerun-if-*`` form is the documented one; mixing is flagged.
* ``rerun-if-changed`` on a directory watches it recursively; naming
  the crate root / ``.`` reintroduces the broad default by hand.

Also models rmeta-first pipelined compilation: a dependent unit may
start type-checking once its dependencies' metadata (rmeta) exists,
before their codegen (rlib) finishes, so the critical path is
metadata edges, not full artifact edges. Refs #21513.
"""

from __future__ import annotations

import re
import sys

_DIRECTIVE = re.compile(
    r"cargo(::|:)(rerun-if-changed|rerun-if-env-changed)=([^\s\"']+)"
)
_ENV_READ = re.compile(r"env::var(?:_os)?\(\s*\"([A-Z0-9_]+)\"")
_FILE_READ = re.compile(
    r"(?:include_str!|include_bytes!|fs::read(?:_to_string)?)\(\s*\"([^\"]+)\""
)


def audit_build_rs(source):
    """Return findings for one build.rs source text."""
    findings = []
    changed, env_changed, legacy = [], [], False
    for sep, kind, value in _DIRECTIVE.findall(source):
        if sep == ":":
            legacy = True
        (changed if kind == "rerun-if-changed" else env_changed).append(value)
    if legacy:
        findings.append(
            {
                "code": "legacy-directive",
                "message": "use cargo::rerun-if-* (namespaced), not cargo:rerun-if-*",
            }
        )
    if not changed and not env_changed:
        findings.append(
            {
                "code": "default-invalidation",
                "message": "no rerun-if-* directives: Cargo "
                "reruns on any package file change",
            }
        )
        return {
            "findings": findings,
            "changed": changed,
            "env_changed": env_changed,
            "default": True,
        }
    for path in changed:
        if path in (".", "./", "src", "src/"):
            findings.append(
                {
                    "code": "broad-watch",
                    "path": path,
                    "message": f"rerun-if-changed={path} watches "
                    "nearly the whole package",
                }
            )
    for var in sorted(set(_ENV_READ.findall(source))):
        if var not in env_changed:
            findings.append(
                {
                    "code": "undeclared-env",
                    "var": var,
                    "message": f"reads env {var} without "
                    "rerun-if-env-changed; emitting "
                    "rerun-if-changed disabled the "
                    "default, so this goes stale",
                }
            )
    for path in sorted(set(_FILE_READ.findall(source))):
        declared = any(
            path == c or path.startswith(c.rstrip("/") + "/") for c in changed
        )
        if not declared:
            findings.append(
                {
                    "code": "undeclared-file",
                    "path": path,
                    "message": f"reads {path} without a covering rerun-if-changed",
                }
            )
    return {
        "findings": findings,
        "changed": changed,
        "env_changed": env_changed,
        "default": False,
    }


def pipeline_schedule(units):
    """Earliest start times under rmeta-first pipelining.

    units: {name: {"deps": [...], "meta": t, "codegen": t}} where meta
    is time to produce rmeta and codegen the extra time to rlib.
    A unit starts when every dependency's rmeta is ready; its own
    rmeta is ready meta after start, its rlib codegen after that.
    Returns {name: {"start", "meta_ready", "done"}}.
    """
    result = {}

    def visit(name, stack):
        if name in result:
            return result[name]
        if name in stack:
            raise ValueError(f"dependency cycle at {name}")
        unit = units[name]
        start = 0
        for dep in unit.get("deps", []):
            start = max(start, visit(dep, stack + [name])["meta_ready"])
        entry = {
            "start": start,
            "meta_ready": start + unit.get("meta", 0),
            "done": start + unit.get("meta", 0) + unit.get("codegen", 0),
        }
        result[name] = entry
        return entry

    for name in units:
        visit(name, [])
    return result


def _self_check():
    good = audit_build_rs(
        'println!("cargo::rerun-if-changed=proto/api.proto");\n'
        'println!("cargo::rerun-if-env-changed=PROTOC");\n'
        'let p = std::env::var("PROTOC");\n'
    )
    assert not good["findings"], good
    sched = pipeline_schedule(
        {
            "a": {"deps": [], "meta": 2, "codegen": 10},
            "b": {"deps": ["a"], "meta": 1, "codegen": 1},
        }
    )
    assert sched["b"]["start"] == 2, sched  # waits for rmeta, not rlib
    print("cargo_build_rs_rerun_audit: self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
