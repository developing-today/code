#!/usr/bin/env python3
"""Rust release-profile ISA compatibility check (#27411).

Audits RUSTFLAGS (or .cargo/config.toml rustflags text) for flags that
make a *portable* release binary crash with SIGILL on machines older
than the build host:

* ``-C target-cpu=native`` -- the classic footgun: the binary inherits
  whatever ISA the builder happened to have. Error for portable builds;
  suggest ``-C tune-cpu=<arch>`` (scheduling only, no new instructions)
  plus a pinned baseline ``-C target-cpu``.
* ``-C target-cpu=<specific high-end cpu>`` -- warning for portable
  builds unless the cpu is a known portable baseline.
* ``-C target-feature=+avx512...`` / other ``+`` features above the
  baseline -- warning; feature enables are ISA commitments too.
* ``-C tune-cpu=native`` -- allowed (tuning does not emit new
  instructions) but noted: builds stop being reproducible across hosts.

Non-portable builds (``portable=False``, e.g. a binary built for the
machine it runs on) get no findings for native/high-end CPUs.
"""

from __future__ import annotations

import re
import shlex
import sys

# Baselines that are safe to ship to general-purpose fleets.
PORTABLE_BASELINES = {
    "x86_64": {"x86-64", "x86-64-v2", "generic"},
    "aarch64": {"generic", "neoverse-n1"},
}
DEFAULT_BASELINE = {"x86_64": "x86-64-v2", "aarch64": "generic"}

# target-feature enables that raise the ISA floor above x86-64-v2.
HIGH_FEATURES = ("avx512", "avx10", "amx", "bmi2", "fma", "avx2", "sha", "sve2")


def _flags(flags) -> list[str]:
    if isinstance(flags, str):
        return shlex.split(flags)
    return list(flags)


def _codegen_options(flags) -> list[tuple[str, str]]:
    """Normalise `-Copt=val`, `-C opt=val`, `opt=val` spellings."""
    toks = _flags(flags)
    out: list[tuple[str, str]] = []
    i = 0
    while i < len(toks):
        tok = toks[i]
        body = None
        if tok == "-C" and i + 1 < len(toks):
            body = toks[i + 1]
            i += 1
        elif tok.startswith("-C") and len(tok) > 2:
            body = tok[2:]
        elif "=" in tok and not tok.startswith("-"):
            body = tok
        if body and "=" in body:
            key, _, value = body.partition("=")
            out.append((key.strip(), value.strip()))
        i += 1
    return out


def audit_rustflags(flags, portable: bool = True, arch: str = "x86_64") -> list[dict]:
    findings: list[dict] = []
    baselines = PORTABLE_BASELINES.get(arch, {"generic"})
    baseline = DEFAULT_BASELINE.get(arch, "generic")
    for key, value in _codegen_options(flags):
        if key == "target-cpu":
            if value == "native":
                if portable:
                    findings.append(
                        {
                            "severity": "error",
                            "rule": "target-cpu-native",
                            "message": (
                                "-C target-cpu=native in a portable release build "
                                "bakes the build host's ISA into the binary (SIGILL "
                                f"on older machines); use -C target-cpu={baseline} "
                                "-C tune-cpu=<arch> instead"
                            ),
                            "suggestion": f"-C target-cpu={baseline} -C tune-cpu=generic",
                        }
                    )
            elif portable and value not in baselines:
                findings.append(
                    {
                        "severity": "warning",
                        "rule": "target-cpu-above-baseline",
                        "message": (
                            f"-C target-cpu={value} raises the ISA floor above the "
                            f"portable baseline {sorted(baselines)}; confirm every "
                            "target machine supports it or pin the baseline and "
                            "move scheduling to -C tune-cpu"
                        ),
                        "suggestion": f"-C target-cpu={baseline} -C tune-cpu={value}",
                    }
                )
        elif key == "tune-cpu" and value == "native":
            findings.append(
                {
                    "severity": "note",
                    "rule": "tune-cpu-native",
                    "message": (
                        "-C tune-cpu=native only affects scheduling, not the ISA, "
                        "so it is portable; it does make builds host-dependent"
                    ),
                }
            )
        elif key == "target-feature" and portable:
            for feat in value.split(","):
                feat = feat.strip()
                if feat.startswith("+") and any(
                    feat[1:].startswith(h) for h in HIGH_FEATURES
                ):
                    findings.append(
                        {
                            "severity": "warning",
                            "rule": "target-feature-above-baseline",
                            "message": (
                                f"-C target-feature={feat} enables instructions above "
                                "the portable baseline; gate it behind runtime "
                                "feature detection or drop it from release flags"
                            ),
                        }
                    )
    return findings


def audit_cargo_config(
    text: str, portable: bool = True, arch: str = "x86_64"
) -> list[dict]:
    """Audit rustflags arrays inside .cargo/config.toml text."""
    findings: list[dict] = []
    for m in re.finditer(r"rustflags\s*=\s*\[(.*?)\]", text, re.S):
        flags = re.findall(r'"([^"]*)"|\'([^\']*)\'', m.group(1))
        flat = [a or b for a, b in flags]
        findings.extend(audit_rustflags(flat, portable=portable, arch=arch))
    return findings


def _self_check() -> int:
    bad = audit_rustflags("-C target-cpu=native -C opt-level=3")
    assert any(
        f["rule"] == "target-cpu-native" and f["severity"] == "error" for f in bad
    ), bad
    ok = audit_rustflags("-C target-cpu=x86-64-v2 -C tune-cpu=znver4")
    assert ok == [], ok
    local = audit_rustflags("-C target-cpu=native", portable=False)
    assert local == [], local
    print("rust_isa_compat_check self-check ok")
    return 0


def main(argv: list[str]) -> int:
    if not argv:
        return _self_check()
    portable = "--non-portable" not in argv
    flags = [a for a in argv if a != "--non-portable"]
    status = 0
    for f in audit_rustflags(" ".join(flags), portable=portable):
        print(f"{f['severity']}: {f['rule']}: {f['message']}")
        if f["severity"] == "error":
            status = 1
    return status


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
