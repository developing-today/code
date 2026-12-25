#!/usr/bin/env python3
"""Enforce a TLS 1.3 floor for new network protocols (#26581).

RFC 9852 / BCP 195: new protocols require TLS 1.3; TLS 1.2 and below
are for legacy interop only, with the exception documented. Rules:

* A config's minimum version must be TLS 1.3 unless an explicit,
  justified legacy exception is recorded (``legacy_exception`` with a
  non-empty reason). An undocumented downgrade is an error, never a
  silent default.
* The maximum version must not cap below the minimum, and must not
  pin exactly TLS 1.3 in a way that blocks a future version unless
  that pin is itself documented (``pin_reason``).
* Key exchange must not be hard-coded classical-only: an explicit
  group list with no hybrid/post-quantum group (ML-KEM hybrids such
  as X25519MLKEM768) blocks the PQ migration BCP 195 anticipates.
  Leaving groups unset (library defaults) is fine.

The tree audit scans build/service config for explicit sub-1.3
minimums (``min_tls_version``/``tls_min_version``/``minimum_version``
set to 1.0-1.2 or TLSv1_2-style spellings) unless the line carries
``tls13-floor: allow <reason>``. Research notes under doc/ are
skipped; source-code lint fixtures are out of scope for the scan.
"""

import re
import sys
from pathlib import Path

VERSIONS = {
    "1.0": (1, 0),
    "1.1": (1, 1),
    "1.2": (1, 2),
    "1.3": (1, 3),
    "tls1.0": (1, 0),
    "tls1.1": (1, 1),
    "tls1.2": (1, 2),
    "tls1.3": (1, 3),
    "tlsv1": (1, 0),
    "tlsv1_1": (1, 1),
    "tlsv1_2": (1, 2),
    "tlsv1_3": (1, 3),
    "tlsv1.2": (1, 2),
    "tlsv1.3": (1, 3),
}
PQ_MARKERS = ("mlkem", "kyber", "sntrup", "hqc", "bikel", "frodo")
SUFFIXES = {".toml", ".nix", ".yml", ".yaml", ".json"}
SKIP_DIRS = {".git", "doc", "target", "node_modules"}
SELF = {"tls13_floor_audit.py", "test_tls13_floor_audit.py"}


def parse_version(value):
    if value is None:
        return None
    return VERSIONS.get(str(value).strip().lower().replace(" ", ""))


def validate_tls_config(config):
    """Return error strings for one TLS config mapping."""
    errors = []
    config = dict(config or {})
    minimum = parse_version(config.get("min_version", "1.3"))
    maximum = parse_version(config.get("max_version"))
    if config.get("min_version") is not None and minimum is None:
        errors.append(f"unrecognised min_version {config['min_version']!r}")
    if config.get("max_version") is not None and maximum is None:
        errors.append(f"unrecognised max_version {config['max_version']!r}")
    if minimum is not None and minimum < (1, 3):
        reason = str(config.get("legacy_exception") or "").strip()
        if not reason:
            errors.append(
                f"min_version {config.get('min_version')!r} is below the "
                "TLS 1.3 floor (RFC 9852) without a documented "
                "legacy_exception"
            )
    if minimum is not None and maximum is not None and maximum < minimum:
        errors.append("max_version is below min_version: no version can negotiate")
    if maximum == (1, 3) and minimum == (1, 3):
        if not str(config.get("pin_reason") or "").strip():
            errors.append(
                "pinning exactly TLS 1.3 (min=max=1.3) needs a pin_reason; "
                "otherwise leave max_version unset for future versions"
            )
    groups = config.get("key_exchange_groups") or config.get("groups")
    if groups:
        lowered = [str(g).lower() for g in groups]
        if not any(marker in g for g in lowered for marker in PQ_MARKERS):
            errors.append(
                "explicit key_exchange_groups are classical-only; include "
                "a hybrid PQ group (e.g. X25519MLKEM768) or leave groups "
                "unset so library defaults can migrate"
            )
    return errors


SUB_FLOOR = re.compile(
    r"(?:min_tls_version|tls_min_version|minimum_version|min_version)"
    r"\s*[:=]\s*[\"']?(?:tlsv?1[._][0-2]|1\.[0-2])\b",
    re.IGNORECASE,
)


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
            if SUB_FLOOR.search(line) and "tls13-floor: allow" not in line:
                findings.append(
                    f"{rel}:{lineno}: sub-TLS-1.3 minimum in config: {line.strip()}"
                )
    return findings


def main(argv):
    root = Path(argv[1]) if len(argv) > 1 else Path.cwd()
    findings = audit(root)
    for finding in findings:
        print(finding)
    print(f"tls13-floor-audit: {len(findings)} finding(s) under {root}")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
