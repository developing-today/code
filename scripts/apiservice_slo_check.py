#!/usr/bin/env python3
"""Extension APIService discovery latency SLO check (issue #25929).

Validates an aggregated APIService record against the Kubernetes
aggregation-layer budget: the Available condition must be True,
discovery round-trip latency must stay within 5 seconds, a caBundle
must be configured, and insecureSkipTLSVerify must remain false.
Findings are stable codes; an empty list means the SLO holds.
"""

from __future__ import annotations

DISCOVERY_BUDGET_SECONDS = 5.0


def check_apiservice(record):
    """Return a list of finding codes for one APIService record.

    Expected keys: name, group, version, available (bool),
    discovery_latency_seconds (float|None), ca_bundle (str|None),
    insecure_skip_tls_verify (bool), service_namespace, service_name.
    """
    findings = []
    if not record.get("name"):
        findings.append("missing-name")
    if not record.get("group") or not record.get("version"):
        findings.append("missing-group-version")
    if record.get("available") is not True:
        findings.append("not-available")
    latency = record.get("discovery_latency_seconds")
    if latency is None:
        findings.append("latency-unmeasured")
    elif latency < 0:
        findings.append("latency-negative")
    elif latency > DISCOVERY_BUDGET_SECONDS:
        findings.append("latency-over-budget")
    if record.get("insecure_skip_tls_verify"):
        findings.append("insecure-skip-tls-verify")
    elif not record.get("ca_bundle"):
        # caBundle is only meaningful when TLS verification is on;
        # flag its absence separately from the insecure flag above.
        findings.append("missing-ca-bundle")
    if not record.get("service_namespace") or not record.get("service_name"):
        findings.append("missing-service-ref")
    return findings


def check_fleet(records):
    """Aggregate: {name: findings} for records with findings only."""
    out = {}
    for record in records:
        findings = check_apiservice(record)
        if findings:
            out[record.get("name") or "<unnamed>"] = findings
    return out


def slo_holds(records):
    return not check_fleet(records)


def _good():
    return {
        "name": "v1alpha1.example.com",
        "group": "example.com",
        "version": "v1alpha1",
        "available": True,
        "discovery_latency_seconds": 0.4,
        "ca_bundle": "LS0t...",
        "insecure_skip_tls_verify": False,
        "service_namespace": "kube-system",
        "service_name": "example-api",
    }


def _self_check():
    assert check_apiservice(_good()) == []
    bad = dict(
        _good(),
        discovery_latency_seconds=9.0,
        insecure_skip_tls_verify=True,
        available=False,
    )
    codes = check_apiservice(bad)
    assert "latency-over-budget" in codes
    assert "insecure-skip-tls-verify" in codes
    assert "not-available" in codes
    print("apiservice_slo_check self-check ok")


if __name__ == "__main__":
    _self_check()
