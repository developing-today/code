#!/usr/bin/env python3
"""Fleet-CA operations/docs/test-evidence guard (#9165).

CLI help is API (--help --json, completions, manpages); docs
generated with requirement-ID traceability; runbooks named
(reconciliation, CRL republishing, custody drills); batch
plan contracts + typed idempotent receipts with redaction;
test matrix covers unit/property/fuzz/integration, independent
crypto validation, negative PQ-only, failure injection; every
doc claim traces to a test or explicit unsupported note.
"""

RUNBOOKS = ("reconciliation", "crl-republishing", "custody-drill")
SUITES = ("unit", "property", "fuzz", "integration")


def evaluate(s):
    f = []
    if not s.get("help_json_schema"):
        f.append("no-help-json-schema")
    for r in RUNBOOKS:
        if r not in (s.get("runbooks") or []):
            f.append("runbook-missing:" + r)
    for t in SUITES:
        if t not in (s.get("suites") or []):
            f.append("suite-missing:" + t)
    if not s.get("independent_crypto_validation"):
        f.append("no-independent-validation")
    if not s.get("negative_pq_tests"):
        f.append("no-negative-pq-tests")
    if not s.get("failure_injection_tests"):
        f.append("no-failure-injection")
    if not s.get("receipts_idempotent_redacted"):
        f.append("receipts-not-idempotent-redacted")
    if s.get("untraced_doc_claims"):
        f.append("untraced-doc-claims")
    if s.get("reference_artifacts_before_implementation"):
        f.append("reference-artifacts-too-early")
    return f


OK = {
    "help_json_schema": True,
    "runbooks": list(RUNBOOKS),
    "suites": list(SUITES),
    "independent_crypto_validation": True,
    "negative_pq_tests": True,
    "failure_injection_tests": True,
    "receipts_idempotent_redacted": True,
    "untraced_doc_claims": False,
    "reference_artifacts_before_implementation": False,
}


def _self_check():
    assert evaluate(OK) == []
    assert "untraced-doc-claims" in evaluate(dict(OK, untraced_doc_claims=True))
    print("fleet_ca_ops_evidence_guard self-check OK")


if __name__ == "__main__":
    _self_check()
