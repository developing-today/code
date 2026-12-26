#!/usr/bin/env python3
"""Guard for #24568: OpenMetrics 1.0 exposition conformance.

Metrics endpoints must emit application/openmetrics-text; version=1.0.0;
charset=utf-8 with LF-only line endings, a terminating # EOF, no
colliding _total/_created suffixes across metric families, and exemplar
values of at most 128 UTF-8 code points.
"""

import sys

EXPECTED_CONTENT_TYPE = "application/openmetrics-text; version=1.0.0; charset=utf-8"
MAX_EXEMPLAR_CODEPOINTS = 128


def validate(record):
    findings = []
    if record.get("content_type") != EXPECTED_CONTENT_TYPE:
        findings.append("content type is not OpenMetrics 1.0.0 utf-8")
    if record.get("line_endings") != "LF":
        findings.append("line endings are not LF-only")
    if not record.get("ends_with_eof"):
        findings.append("exposition missing terminating # EOF")
    families = record.get("metric_families") or []
    if len(set(families)) != len(families):
        findings.append("duplicate metric family declared")
    names = set(families)
    for fam in families:
        if fam.endswith("_total") and fam[: -len("_total")] in names:
            findings.append(f"_total suffix collides with family {fam}")
        if fam.endswith("_created") and fam[: -len("_created")] in names:
            findings.append(f"_created suffix collides with family {fam}")
    exemplar = record.get("max_exemplar_codepoints")
    if exemplar is not None and exemplar > MAX_EXEMPLAR_CODEPOINTS:
        findings.append("exemplar exceeds 128 UTF-8 code points")
    if record.get("families_without_type"):
        findings.append("metric family emitted without # TYPE")
    return findings


def _good():
    return {
        "content_type": EXPECTED_CONTENT_TYPE,
        "line_endings": "LF",
        "ends_with_eof": True,
        "metric_families": ["http_requests", "queue_depth"],
        "max_exemplar_codepoints": 32,
        "families_without_type": 0,
    }


def main():
    assert validate(_good()) == []
    bad = dict(_good(), ends_with_eof=False)
    assert validate(bad), "missing # EOF must be flagged"
    print("openmetrics_exposition_guard self-check OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
