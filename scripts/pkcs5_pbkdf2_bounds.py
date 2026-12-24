"""PKCS #5 v2.1 (RFC 8018) PBKDF2 parameter-bounds validator (#27429).

Policy, recorded here rather than only in constants:
- New writes never use PBKDF1 or PBES1 (legacy, weak by construction).
- Encoder floor: 600,000 iterations, the OWASP recommendation for
  PBKDF2-HMAC-SHA256. Anything below is refused on the write path.
- Untrusted-decoder ceiling: 10,000,000 iterations. Stored parameters
  come from the file, so an attacker-chosen count is a CPU DoS; counts
  above the ceiling are refused before any derivation runs.
- Read compatibility: decoding legacy PBKDF1/PBES1 material is not
  silently broken; it is allowed but reported as a warning so callers
  can re-wrap on next write. The ceiling still applies.

Legacy rejection and iteration-bound violations are distinguishable
error types. Grounded in
doc/20261217194803_research_supplement-rfc8018-pkcs5-pbkdf2-pbes2-pbmac1/README.md
(batch 21513-b313 Track B, cells B415-B417). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import hashlib

ITERATION_FLOOR = 600_000
ITERATION_CEILING = 10_000_000
LEGACY_ALGORITHMS = frozenset({"pbkdf1", "pbes1"})
SUPPORTED_WRITE_ALGORITHMS = frozenset({"pbkdf2", "pbes2", "pbmac1"})


class LegacyAlgorithmRejected(ValueError):
    """PBKDF1/PBES1 offered on a new-write path."""


class IterationBoundViolation(ValueError):
    """Iteration count below the encoder floor or above the ceiling."""


def _normalize(algorithm: str) -> str:
    return algorithm.strip().lower().replace("-", "").replace("_", "")


def validate_new_write(algorithm: str, iterations: int) -> None:
    """Refuse legacy algorithms and sub-floor counts on new writes."""
    name = _normalize(algorithm)
    if name in LEGACY_ALGORITHMS:
        raise LegacyAlgorithmRejected(
            f"{algorithm} is legacy and must not be used for new writes"
        )
    if name not in SUPPORTED_WRITE_ALGORITHMS:
        raise ValueError(f"unsupported algorithm {algorithm!r}")
    if iterations < ITERATION_FLOOR:
        raise IterationBoundViolation(
            f"iterations {iterations} below encoder floor {ITERATION_FLOOR}"
        )
    if iterations > ITERATION_CEILING:
        raise IterationBoundViolation(
            f"iterations {iterations} above ceiling {ITERATION_CEILING}"
        )


def validate_untrusted_decode(algorithm: str, iterations: int) -> tuple[str, ...]:
    """Validate stored parameters before deriving; return warnings.

    Legacy algorithms decode with a warning (read compatibility); the
    iteration ceiling applies to every algorithm, legacy included.
    """
    name = _normalize(algorithm)
    if iterations <= 0:
        raise IterationBoundViolation(f"iterations {iterations} must be positive")
    if iterations > ITERATION_CEILING:
        raise IterationBoundViolation(
            f"iterations {iterations} above untrusted ceiling {ITERATION_CEILING}"
        )
    if name in LEGACY_ALGORITHMS:
        return (f"legacy algorithm {algorithm}: re-wrap on next write",)
    if name not in SUPPORTED_WRITE_ALGORITHMS:
        raise ValueError(f"unsupported algorithm {algorithm!r}")
    if iterations < ITERATION_FLOOR:
        return (
            f"iterations {iterations} below current floor "
            f"{ITERATION_FLOOR}: re-wrap on next write",
        )
    return ()


def derive_new(password: bytes, salt: bytes, iterations: int, dklen: int = 32) -> bytes:
    """PBKDF2-HMAC-SHA256 for new writes, bounds enforced first."""
    validate_new_write("pbkdf2", iterations)
    if not salt:
        raise ValueError("salt must not be empty")
    return hashlib.pbkdf2_hmac("sha256", password, salt, iterations, dklen)
