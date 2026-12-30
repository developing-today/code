#!/usr/bin/env python3
"""Guard for developing-today/code#22354: floating-point determinism.

Authoritative payloads either run under a declared float policy (NaN
canonicalization, signed-zero, SIMD) inventoried against the actual
Wasmtime configuration, or are constrained to canonical
integer/fixed-point. Cross-architecture byte-equality fixtures prove it.
"""


def evaluate(plan):
    findings = []
    if not plan.get("reachable_wasm_operators_inventoried"):
        findings.append("reachable Wasm float operators must be inventoried")
    if not plan.get("wasmtime_config_inspected_at_pin"):
        findings.append("actual Wasmtime configuration must be inspected at its pin")
    constrained = plan.get("authoritative_payloads_integer_or_fixed_point")
    if not constrained:
        if not plan.get("nan_canonicalization_declared"):
            findings.append("NaN canonicalization policy must be declared")
        if not plan.get("signed_zero_policy_declared"):
            findings.append("signed-zero policy must be declared")
        if not plan.get("simd_policy_declared"):
            findings.append("SIMD float policy must be declared")
    if plan.get("host_float_behavior_assumed"):
        findings.append("host float behavior must not be assumed")
    if not plan.get("cross_arch_byte_equality_fixtures"):
        findings.append("cross-architecture byte-equality fixtures required")
    if plan.get("replay_claim_without_fixtures"):
        findings.append("no replay claim without byte-equality fixtures")
    return findings


GOOD_PLAN = {
    "reachable_wasm_operators_inventoried": True,
    "wasmtime_config_inspected_at_pin": True,
    "authoritative_payloads_integer_or_fixed_point": False,
    "nan_canonicalization_declared": True,
    "signed_zero_policy_declared": True,
    "simd_policy_declared": True,
    "host_float_behavior_assumed": False,
    "cross_arch_byte_equality_fixtures": True,
    "replay_claim_without_fixtures": False,
}


def main():
    findings = evaluate(GOOD_PLAN)
    assert not findings, findings
    print("float_determinism_guard self-check PASS")


if __name__ == "__main__":
    main()
