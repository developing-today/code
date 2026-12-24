"""RFC 1982 serial number arithmetic (issue #27486).

Serial numbers are unsigned values modulo 2**SERIAL_BITS. Comparison is
only defined within half the modulus: antipodal pairs, whose difference is
exactly 2**(SERIAL_BITS - 1), are explicitly undefined and are never
silently ordered here. Addition is only defined for increments in
[0, 2**(SERIAL_BITS - 1) - 1].

Grounded in doc/20261217220204_research_supplement-rfc1982-dns-serial-number-arithmetic-wraparound/README.md
(batch 21513-b318 Track E, cells E421-E423). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations


class UndefinedSerialComparison(ValueError):
    """Raised when an antipodal pair is ordered instead of left undefined."""


def _check(value: int, bits: int) -> None:
    if bits < 1:
        raise ValueError("SERIAL_BITS must be >= 1")
    if not 0 <= value < (1 << bits):
        raise ValueError(f"serial {value} outside [0, 2**{bits})")


def compare(a: int, b: int, bits: int = 32) -> int | None:
    """Return -1/0/1 for a<b/a==b/a>b, or None for antipodal (undefined)."""
    _check(a, bits)
    _check(b, bits)
    if a == b:
        return 0
    half = 1 << (bits - 1)
    diff = (a - b) % (1 << bits)
    if diff == half:
        return None
    return 1 if diff < half else -1


def less_than(a: int, b: int, bits: int = 32) -> bool:
    result = compare(a, b, bits)
    if result is None:
        raise UndefinedSerialComparison(f"antipodal pair {a}, {b} is undefined")
    return result < 0


def add(a: int, increment: int, bits: int = 32) -> int:
    """Add increment modulo 2**bits; reject increments beyond the bound."""
    _check(a, bits)
    bound = (1 << (bits - 1)) - 1
    if not 0 <= increment <= bound:
        raise ValueError(
            f"increment {increment} undefined: RFC 1982 allows [0, {bound}]"
        )
    return (a + increment) % (1 << bits)
