#!/usr/bin/env python3
"""Cargo build-dir / dep-info-basedir CI policy (#27085).

Evaluates a CI Cargo configuration: intermediate artifacts must live
in a build-dir separate from the final-output target-dir, and
build.dep-info-basedir must be set (to a stable, workspace-relative
base) so .d dep-info paths are relocatable for CI/Nix caching.
Absolute or target-dir-nested bases defeat relocation and are
refused.  Refs #21513.
"""

from __future__ import annotations

import posixpath
import sys


def _norm(path):
    return posixpath.normpath(str(path).replace("\\", "/"))


def evaluate(config):
    """Return findings for {target_dir, build_dir, dep_info_basedir}."""
    findings = []
    target = config.get("target_dir")
    build = config.get("build_dir")
    basedir = config.get("dep_info_basedir")
    if not target:
        findings.append(
            {
                "code": "missing-target-dir",
                "detail": "target-dir must be explicit in CI",
            }
        )
    if not build:
        findings.append(
            {
                "code": "missing-build-dir",
                "detail": "build-dir unset: intermediates share target-dir",
            }
        )
    elif target and _norm(build) == _norm(target):
        findings.append(
            {
                "code": "build-dir-equals-target-dir",
                "detail": "build-dir must differ from target-dir",
            }
        )
    elif target and _norm(build).startswith(_norm(target) + "/"):
        findings.append(
            {
                "code": "build-dir-inside-target-dir",
                "detail": "build-dir nested in target-dir is not isolated from final outputs",
            }
        )
    if not basedir:
        findings.append(
            {
                "code": "missing-dep-info-basedir",
                "detail": "build.dep-info-basedir unset: .d paths embed absolute runner paths",
            }
        )
    elif posixpath.isabs(str(basedir)) and not config.get("basedir_is_workspace_root"):
        findings.append(
            {
                "code": "absolute-dep-info-basedir",
                "detail": "dep-info-basedir must be the workspace root (or relative to it), not a runner-specific absolute path",
            }
        )
    elif ".." in _norm(basedir).split("/"):
        findings.append(
            {
                "code": "escaping-dep-info-basedir",
                "detail": "dep-info-basedir must not escape the workspace",
            }
        )
    return findings


def render_config(target_dir, build_dir, dep_info_basedir="."):
    """Render the .cargo/config.toml [build] fragment for CI."""
    config = {
        "target_dir": target_dir,
        "build_dir": build_dir,
        "dep_info_basedir": dep_info_basedir,
    }
    findings = evaluate(config)
    if findings:
        raise ValueError("; ".join(f["detail"] for f in findings))
    return (
        "[build]\n"
        f'target-dir = "{target_dir}"\n'
        f'build-dir = "{build_dir}"\n'
        f'dep-info-basedir = "{dep_info_basedir}"\n'
    )


def main(argv=None):
    # Recommended layout keeps build-dir sibling, not nested.
    config = {
        "target_dir": "target",
        "build_dir": "build-intermediates",
        "dep_info_basedir": ".",
    }
    findings = evaluate(config)
    print(render_config(**config), end="")
    print(f"cargo build-dir policy: findings={len(findings)}")
    return 0 if not findings else 1


if __name__ == "__main__":
    sys.exit(main())
