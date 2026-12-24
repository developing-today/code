#!/usr/bin/env python3
"""RFC 9711 Entity Attestation Token (EAT) verifier-profile checks.

An EAT is a CWT (CBOR Web Token, RFC 8392) carrying attestation claims.
The profile rules enforced here, each mapped to a test:

1. Claim keys are integers only (RFC 9711 section 4 / CWT claim keys).
   Text keys, float keys and -- the classic Python trap -- ``bool``
   keys (a subclass of ``int``) are rejected.
2. The COSE/JOSE envelope signature is verified *before* any claim is
   parsed or trusted.  A token with a bad signature and malformed
   claims reports the signature failure, never a claim error, so an
   attacker cannot use claim-parser behaviour as an oracle.
3. Known claims are type-checked against the EAT/CWT registries
   (nonce is a byte string of 8..64 octets, ``dbgstat`` is 0..4,
   ``intuse`` is a registered use, timestamps are integers, ...).
   Unknown integer keys are only accepted when the verifier profile
   explicitly allows extension claims.
4. Evidence and Attestation Results are kept separate: a profile for
   attester Evidence forbids the ``measres`` (measurement results)
   claim, which belongs to a verifier's Attestation Results token;
   a results profile requires it.  ``intuse`` must match the profile.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Callable

__all__ = [
    "EatError",
    "SignatureError",
    "VerifierProfile",
    "EVIDENCE_PROFILE",
    "RESULTS_PROFILE",
    "CLAIM_NAMES",
    "validate_claims",
    "verify_eat",
]


class EatError(ValueError):
    """Raised when an EAT or its claims violate the verifier profile."""


class SignatureError(EatError):
    """Raised when envelope verification fails (checked first)."""


# CWT claims (RFC 8392) and EAT claims (RFC 9711 section 4 registry).
CLAIM_NAMES = {
    1: "iss",
    2: "sub",
    3: "aud",
    4: "exp",
    5: "nbf",
    6: "iat",
    7: "cti",
    10: "nonce",
    11: "ueid",
    12: "sueids",
    13: "oemid",
    14: "hwmodel",
    15: "hwversion",
    16: "uptime",
    17: "oemboot",
    18: "dbgstat",
    19: "location",
    20: "eat_profile",
    21: "submods",
    22: "bootcount",
    23: "bootseed",
    24: "dloas",
    25: "swname",
    26: "swversion",
    27: "manifests",
    28: "measurements",
    29: "measres",
    30: "intuse",
}
_TEXT_CLAIMS = {1, 2, 3, 14, 15, 20, 25, 26}
_INT_CLAIMS = {4, 5, 6, 16, 18, 22, 30}
_BYTES_CLAIMS = {7, 10, 11, 23}
_BOOL_CLAIMS = {17}
# intuse registry (RFC 9711 section 4.3.1): generic, registration,
# provisioning, certificate issuance, proof of possession.
_INTUSE_VALUES = {1, 2, 3, 4, 5}
_DBGSTAT_VALUES = {0, 1, 2, 3, 4}  # enabled..disabled-permanently-and-fully


@dataclass(frozen=True)
class VerifierProfile:
    name: str
    required_claims: frozenset[int] = frozenset()
    forbidden_claims: frozenset[int] = frozenset()
    allowed_intuse: frozenset[int] | None = None
    allow_extension_claims: bool = False


# Attester Evidence: never carries measurement *results* (29 = measres).
EVIDENCE_PROFILE = VerifierProfile(
    name="evidence",
    required_claims=frozenset({10}),  # nonce binds evidence to the challenge
    forbidden_claims=frozenset({29}),
    allowed_intuse=frozenset({1, 2, 3, 4, 5}),
)
# Verifier Attestation Results: must state the measurement outcome.
RESULTS_PROFILE = VerifierProfile(
    name="attestation-results",
    required_claims=frozenset({29}),
    allowed_intuse=frozenset({1}),
)


def _check_claim_type(key: int, value: object) -> None:
    name = CLAIM_NAMES[key]
    if key in _TEXT_CLAIMS:
        if not isinstance(value, str) or not value:
            raise EatError(f"claim {name} ({key}) must be non-empty text")
    elif key in _INT_CLAIMS:
        if isinstance(value, bool) or not isinstance(value, int):
            raise EatError(f"claim {name} ({key}) must be an integer")
        if key in {4, 5, 6, 16, 22} and value < 0:
            raise EatError(f"claim {name} ({key}) must not be negative")
        if key == 18 and value not in _DBGSTAT_VALUES:
            raise EatError(f"dbgstat value {value} is not registered (0..4)")
        if key == 30 and value not in _INTUSE_VALUES:
            raise EatError(f"intuse value {value} is not registered (1..5)")
    elif key in _BYTES_CLAIMS:
        if not isinstance(value, (bytes, bytearray)):
            raise EatError(f"claim {name} ({key}) must be a byte string")
        if key == 10 and not 8 <= len(value) <= 64:
            raise EatError("nonce must be 8..64 octets (RFC 9711 section 4.1)")
        if key == 11 and not 7 <= len(value) <= 33:
            raise EatError("ueid must be 7..33 octets (RFC 9711 section 4.2.1)")
    elif key in _BOOL_CLAIMS:
        if not isinstance(value, bool):
            raise EatError(f"claim {name} ({key}) must be a boolean")
    elif key == 21:  # submods: map of submodule name -> nested EAT claims
        if not isinstance(value, dict) or not value:
            raise EatError("submods must be a non-empty map")
        for sub_name, sub_claims in value.items():
            if not isinstance(sub_name, str) or not isinstance(sub_claims, dict):
                raise EatError("submods entries map text names to claim maps")
            validate_claims(
                sub_claims,
                EVIDENCE_PROFILE.__class__(name="submod", allow_extension_claims=True),
            )
    elif key == 29:  # measres: array of [name, result, ...] entries
        if not isinstance(value, list) or not value:
            raise EatError("measres must be a non-empty array")
        for entry in value:
            if (
                not isinstance(entry, (list, tuple))
                or len(entry) < 2
                or not isinstance(entry[0], str)
                or not isinstance(entry[1], int)
                or isinstance(entry[1], bool)
            ):
                raise EatError("measres entries are [name, integer result, ...]")


def validate_claims(claims: dict, profile: VerifierProfile) -> dict:
    """Validate a decoded EAT claim map against ``profile``."""
    if not isinstance(claims, dict):
        raise EatError("EAT claims must be a CBOR map")
    for key in claims:
        # bool is a subclass of int: True would otherwise pass as key 1.
        if isinstance(key, bool) or not isinstance(key, int):
            raise EatError(f"EAT claim key {key!r} is not an integer")
        if key in profile.forbidden_claims:
            raise EatError(
                f"claim {CLAIM_NAMES.get(key, key)} ({key}) is forbidden "
                f"in the {profile.name} profile"
            )
        if key not in CLAIM_NAMES and not profile.allow_extension_claims:
            raise EatError(f"unknown EAT claim key {key} not allowed by profile")
    missing = profile.required_claims - set(claims)
    if missing:
        names = ", ".join(f"{CLAIM_NAMES.get(k, k)} ({k})" for k in sorted(missing))
        raise EatError(f"{profile.name} profile requires claim(s): {names}")
    if profile.allowed_intuse is not None and 30 in claims:
        if claims[30] not in profile.allowed_intuse:
            raise EatError(
                f"intuse {claims[30]} not allowed in the {profile.name} profile"
            )
    for key, value in claims.items():
        if key in CLAIM_NAMES:
            _check_claim_type(key, value)
    if 4 in claims and 6 in claims and claims[4] <= claims[6]:
        raise EatError("exp must be after iat")
    return claims


def verify_eat(
    envelope: dict,
    verify_signature: Callable[[bytes, bytes], bool],
    decode_claims: Callable[[bytes], dict],
    profile: VerifierProfile = EVIDENCE_PROFILE,
) -> dict:
    """Verify an EAT envelope, then (only then) its claims.

    ``envelope`` carries ``payload`` and ``signature`` byte strings (the
    COSE_Sign1 / JOSE shape reduced to what ordering needs).  The
    signature is checked over the payload before ``decode_claims`` is
    called at all.
    """
    payload = envelope.get("payload")
    signature = envelope.get("signature")
    if not isinstance(payload, (bytes, bytearray)) or not isinstance(
        signature, (bytes, bytearray)
    ):
        raise EatError("envelope requires payload and signature byte strings")
    if not verify_signature(bytes(payload), bytes(signature)):
        raise SignatureError("EAT envelope signature verification failed")
    claims = decode_claims(bytes(payload))
    return validate_claims(claims, profile)
