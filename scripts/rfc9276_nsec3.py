"""RFC 9276 NSEC3 parameter checks (issue #27150).

Zone publishers: iterations MUST be 0, salt SHOULD be empty -- the
compliant form is "1 0 0 -" -- and Opt-Out is for large delegation-heavy
zones, not small/static ones (RFC 9276 section 3.1). Validating
resolvers MAY answer insecure or SERVFAIL above an iteration threshold,
MUST still validate the NSEC3 RRSIG before answering insecure, SHOULD
send EDE 27, and SHOULD use the same threshold for insecure and
SERVFAIL (section 3.2). Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

EDE_UNSUPPORTED_NSEC3_ITERATIONS = 27


def check_zone_params(
    iterations: int,
    salt: str = "-",
    *,
    opt_out: bool = False,
    delegation_heavy: bool = False,
) -> list[str]:
    """Findings for an NSEC3PARAM configuration; empty means compliant."""
    if iterations < 0:
        raise ValueError("iterations cannot be negative")
    findings = []
    if iterations > 0:
        findings.append(
            f"iterations={iterations}: RFC 9276 section 3.1 requires 0 "
            "(NSEC3PARAM 1 0 0 -)"
        )
    if salt not in ("-", ""):
        findings.append(
            "non-empty salt: RFC 9276 section 3.1 says salt SHOULD be empty"
        )
    if opt_out and not delegation_heavy:
        findings.append(
            "Opt-Out on a small/static zone: RFC 9276 reserves Opt-Out "
            "for large zones with many delegations"
        )
    return findings


def check_resolver_thresholds(
    insecure_above: int | None,
    servfail_above: int | None,
) -> list[str]:
    """Insecure and SERVFAIL thresholds SHOULD be the same value."""
    for name, value in (("insecure", insecure_above), ("servfail", servfail_above)):
        if value is not None and value < 0:
            raise ValueError(f"{name} threshold cannot be negative")
    if (
        insecure_above is not None
        and servfail_above is not None
        and insecure_above != servfail_above
    ):
        return [
            f"insecure threshold {insecure_above} != SERVFAIL threshold "
            f"{servfail_above}: RFC 9276 section 3.2 says they SHOULD match"
        ]
    return []


def classify_resolver_response(
    iterations: int,
    *,
    insecure_above: int | None = None,
    servfail_above: int | None = None,
    rrsig_validated: bool = True,
) -> dict:
    """Classify one NSEC3 response under a resolver's thresholds.

    Returns disposition ("validate", "insecure", or "servfail"), whether
    EDE 27 should be sent, and any conformance findings. Answering
    insecure without validating the NSEC3 signature is a finding: the
    iteration count itself must be authenticated (RFC 9276 section 3.2).
    """
    if iterations < 0:
        raise ValueError("iterations cannot be negative")
    findings = check_resolver_thresholds(insecure_above, servfail_above)
    disposition = "validate"
    if servfail_above is not None and iterations > servfail_above:
        disposition = "servfail"
    elif insecure_above is not None and iterations > insecure_above:
        disposition = "insecure"
    if disposition == "insecure" and not rrsig_validated:
        findings.append(
            "insecure answer without validating the NSEC3 RRSIG: "
            "RFC 9276 section 3.2 requires validating it first"
        )
    return {
        "disposition": disposition,
        "ede": EDE_UNSUPPORTED_NSEC3_ITERATIONS if disposition != "validate" else None,
        "findings": findings,
    }
