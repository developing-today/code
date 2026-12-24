#!/usr/bin/env python3
"""CI linkage verification for +crt-static builds (#25274).

A ``-C target-feature=+crt-static`` build that silently links the dynamic
C runtime is worse than no static build at all: the artifact looks
portable and then fails on hosts without a matching glibc/MSVC runtime.
This checker inspects the linkage evidence a CI step can actually
collect -- ``ldd`` output, ``readelf -d`` NEEDED entries, or
``dumpbin /dependents`` output -- and fails, naming the artifact, when
a dynamic C-runtime dependency is present in an artifact that was
supposed to be crt-static.

It also audits ``build.rs`` scripts that compile bundled C/C++ through
the ``cc`` crate: when the Rust side is built with ``+crt-static`` (or
any target feature the C code must match, e.g. ``+avx2``), the build
script has to read ``CARGO_CFG_TARGET_FEATURE`` and propagate it to the
C compilation.  A ``cc::Build`` with no such propagation is flagged.
"""

from __future__ import annotations

import re
import sys
from dataclasses import dataclass, field

# Dynamic C/C++ runtime libraries, by platform family.  Matching is on
# the library basename, case-insensitively, ignoring version suffixes.
_DYNAMIC_CRT = (
    # glibc / libstdc++ (Linux)
    "libc.so",
    "libstdc++.so",
    "libgcc_s.so",
    "libm.so",
    "libpthread.so",
    "libdl.so",
    "ld-linux",
    # musl dynamic loader (a crt-static musl build has no interpreter)
    "ld-musl",
    # MSVC / Universal CRT (Windows)
    "msvcrt.dll",
    "ucrtbase.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "msvcp140.dll",
    "api-ms-win-crt-",
    "concrt140.dll",
)

_STATIC_MARKERS = (
    "statically linked",
    "not a dynamic executable",
    "not a dynamic program",
)


def _basename(name: str) -> str:
    return name.strip().strip('"').replace("\\", "/").rsplit("/", 1)[-1].lower()


def _is_dynamic_crt(name: str) -> bool:
    base = _basename(name)
    return any(base.startswith(prefix) for prefix in _DYNAMIC_CRT)


def parse_ldd(output: str) -> list[str]:
    """Library names from ``ldd <artifact>`` output."""
    libs: list[str] = []
    for line in output.splitlines():
        line = line.strip()
        if not line:
            continue
        # "libc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x00007f...)"
        # "/lib64/ld-linux-x86-64.so.2 (0x00007f...)"
        # "linux-vdso.so.1 (0x00007ffd...)"
        head = line.split("=>", 1)[0].strip()
        head = head.split("(", 1)[0].strip()
        if head:
            libs.append(_basename(head))
    return libs


def parse_readelf_needed(output: str) -> list[str]:
    """NEEDED library names from ``readelf -d <artifact>`` output."""
    return [
        _basename(m.group(1))
        for m in re.finditer(r"\(NEEDED\)\s+Shared library:\s*\[([^\]]+)\]", output)
    ]


def parse_dumpbin_dependents(output: str) -> list[str]:
    """DLL names from ``dumpbin /dependents <artifact>`` output."""
    libs: list[str] = []
    in_section = False
    for line in output.splitlines():
        stripped = line.strip()
        if "image has the following dependencies" in stripped.lower():
            in_section = True
            continue
        if in_section:
            if not stripped:
                if libs:
                    break
                continue
            if stripped.lower().endswith((".dll", ".exe")):
                libs.append(_basename(stripped))
    return libs


_PARSERS = {
    "ldd": parse_ldd,
    "readelf": parse_readelf_needed,
    "dumpbin": parse_dumpbin_dependents,
}


@dataclass
class ArtifactReport:
    artifact: str
    tool: str  # "ldd" | "readelf" | "dumpbin"
    output: str
    crt_static: bool = True


def check_artifact(report: ArtifactReport) -> list[str]:
    """Findings for one artifact; empty means the linkage is as claimed."""
    findings: list[str] = []
    parser = _PARSERS.get(report.tool)
    if parser is None:
        return [f"{report.artifact}: unknown linkage tool {report.tool!r}"]
    lowered = report.output.lower()
    if report.crt_static and any(marker in lowered for marker in _STATIC_MARKERS):
        return []
    libs = parser(report.output)
    if report.crt_static and not libs:
        # No evidence either way is not a pass: the CI step collected
        # nothing inspectable, so the static claim is unverified.
        findings.append(
            f"{report.artifact}: no linkage evidence in {report.tool} output; "
            "+crt-static claim is unverified"
        )
        return findings
    if report.crt_static:
        for lib in libs:
            if _is_dynamic_crt(lib):
                findings.append(
                    f"{report.artifact}: dynamic C runtime dependency {lib} "
                    "in a +crt-static build"
                )
    return findings


@dataclass
class BuildScriptReport:
    path: str
    source: str
    crt_static: bool = True
    extra_features: tuple[str, ...] = field(default_factory=tuple)


def check_build_script(report: BuildScriptReport) -> list[str]:
    """Flag bundled C/C++ compilation that ignores target features."""
    findings: list[str] = []
    src = report.source
    compiles_c = "cc::Build" in src or "cc::build" in src
    if not compiles_c:
        return findings
    reads_features = "CARGO_CFG_TARGET_FEATURE" in src
    if not reads_features:
        findings.append(
            f"{report.path}: compiles bundled C/C++ via cc::Build but never "
            "reads CARGO_CFG_TARGET_FEATURE; +crt-static and other target "
            "features are not propagated to the C compilation"
        )
        return findings
    if report.crt_static and "crt-static" not in src:
        findings.append(
            f"{report.path}: reads CARGO_CFG_TARGET_FEATURE but never checks "
            "crt-static; the C runtime linkage may not match the Rust side"
        )
    for feature in report.extra_features:
        if feature not in src:
            findings.append(
                f"{report.path}: target feature {feature!r} is not propagated "
                "to the bundled C/C++ compilation"
            )
    return findings


def check_all(
    artifacts: list[ArtifactReport],
    build_scripts: list[BuildScriptReport] | None = None,
) -> list[str]:
    findings: list[str] = []
    for artifact in artifacts:
        findings.extend(check_artifact(artifact))
    for script in build_scripts or []:
        findings.extend(check_build_script(script))
    return findings


def _self_check() -> int:
    clean = ArtifactReport(
        "fleet", "ldd", "\tstatically linked\n"
    )
    dirty = ArtifactReport(
        "fleet",
        "ldd",
        "\tlinux-vdso.so.1 (0x00007ffd00000000)\n"
        "\tlibc.so.6 => /lib/x86_64-linux-gnu/libc.so.6 (0x00007f0000000000)\n",
    )
    assert check_artifact(clean) == []
    assert any("libc.so.6" in f for f in check_artifact(dirty))
    print("crt_static_linkage_check: ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
