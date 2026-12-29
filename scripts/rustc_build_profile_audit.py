#!/usr/bin/env python3
"""Validate rustc build-profile flag combinations (#27449).

Rules, grounded in the no-redzone / soft-float / no-prepopulate-passes
research supplement (batch 21513-b315, cells I415-I417):

* Kernel / interrupt-context targets must set ``-C no-redzone=y``: the
  red zone is not preserved across interrupts, so code compiled for such
  a target that relies on it corrupts stack data. ``no-redzone=n`` on a
  kernel target is always an error, and omitting the flag is an error
  too (the target default is not a guarantee).
* ``-C soft-float`` must be ABI-consistent: it conflicts with a
  ``+hard-float`` target feature, and with an explicit hard-float ABI
  (``float-abi=hard`` / ``eabihf``). Mixing soft-float code with a
  hard-float ABI silently changes argument passing.
* ``-C no-prepopulate-passes`` disables LLVM pass pre-population and is
  a diagnostic-IR tool only; using it in a normal build silently ships
  unoptimised code. It is permitted only for ``diagnostic-ir`` builds.

The tree audit flags ``no-prepopulate-passes`` in build config unless
the line carries a ``build-profile-audit: allow diagnostic`` marker,
and flags same-line soft-float/hard-float contradictions. Research
notes under doc/ are skipped.
"""

import re
import sys
from pathlib import Path

KERNEL_MARKERS = ("kernel", "interrupt", "uefi", "none-eabi", "none-eabihf")
TRUTHY = {"y", "yes", "true", "on", "1"}
FALSY = {"n", "no", "false", "off", "0"}
SUFFIXES = {".toml", ".nix", ".yml", ".yaml", ".sh", ".json", ".mk"}
SKIP_DIRS = {".git", "doc", "target", "node_modules"}
SELF = {"rustc_build_profile_audit.py", "test_rustc_build_profile_audit.py"}


def _flag_value(flags, name):
    """Return the value of -C <name>[=<value>] from a flag list, or None."""
    for flag in flags:
        text = flag.strip()
        if text.startswith("-C"):
            text = text[2:].strip()
        if text == name:
            return "y"
        if text.startswith(name + "="):
            return text.split("=", 1)[1].strip().lower()
    return None


def is_kernel_target(target):
    lowered = (target or "").lower()
    return any(marker in lowered for marker in KERNEL_MARKERS)


def validate_profile(target, flags, purpose="build"):
    """Return a list of error strings for one build profile."""
    errors = []
    flags = list(flags or [])
    joined = " ".join(flags)

    redzone = _flag_value(flags, "no-redzone")
    if is_kernel_target(target):
        if redzone is None:
            errors.append(
                f"kernel target {target!r} must set -C no-redzone=y explicitly"
            )
        elif redzone in FALSY:
            errors.append(
                f"kernel target {target!r} sets no-redzone={redzone}: "
                "the red zone is not preserved across interrupts"
            )
        elif redzone not in TRUTHY:
            errors.append(f"unrecognised no-redzone value {redzone!r}")

    soft = _flag_value(flags, "soft-float")
    if soft is not None and soft in TRUTHY:
        if "+hard-float" in joined or "hard-float" in (
            _flag_value(flags, "target-feature") or ""
        ):
            errors.append("soft-float conflicts with +hard-float target feature")
        abi = _flag_value(flags, "float-abi") or ""
        if abi == "hard" or (target or "").lower().endswith("eabihf"):
            errors.append(
                "soft-float conflicts with hard-float ABI: argument "
                "passing would differ between objects"
            )
    if soft is not None and soft not in TRUTHY and soft not in FALSY:
        errors.append(f"unrecognised soft-float value {soft!r}")

    if _flag_value(flags, "no-prepopulate-passes") is not None:
        if purpose != "diagnostic-ir":
            errors.append(
                "no-prepopulate-passes is restricted to diagnostic IR "
                f"builds, not purpose={purpose!r}"
            )
    return errors


PREPOPULATE = re.compile(r"no-prepopulate-passes")
CONTRADICTION = re.compile(r"soft-float.*hard-float|hard-float.*soft-float")


def audit(root):
    findings = []
    for path in sorted(Path(root).rglob("*")):
        if not path.is_file() or path.suffix not in SUFFIXES:
            continue
        rel = path.relative_to(root)
        if path.name in SELF or SKIP_DIRS & set(rel.parts):
            continue
        try:
            lines = path.read_text(encoding="utf-8").splitlines()
        except (OSError, UnicodeDecodeError):
            continue
        for lineno, line in enumerate(lines, 1):
            if PREPOPULATE.search(line) and "build-profile-audit: allow" not in line:
                findings.append(
                    f"{rel}:{lineno}: no-prepopulate-passes outside a "
                    f"diagnostic build: {line.strip()}"
                )
            if CONTRADICTION.search(line) and "build-profile-audit: allow" not in line:
                findings.append(
                    f"{rel}:{lineno}: soft-float/hard-float contradiction: "
                    f"{line.strip()}"
                )
    return findings


def main(argv):
    root = Path(argv[1]) if len(argv) > 1 else Path.cwd()
    findings = audit(root)
    for finding in findings:
        print(finding)
    print(f"build-profile-audit: {len(findings)} finding(s) under {root}")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
