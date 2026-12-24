#!/usr/bin/env python3
"""Rust source-based coverage pipeline guard (#27199).

The standardized pipeline is ``-C instrument-coverage`` +
``LLVM_PROFILE_FILE`` isolation + ``llvm-profdata merge -sparse`` +
``llvm-cov`` with registry filtering.  The recurring breakages:

* a shared ``default.profraw`` (no ``%m``/``%p`` in the pattern) --
  parallel test binaries overwrite each other's profiles and the
  report silently under-counts;
* ``llvm-profdata``/``llvm-cov`` from a different LLVM than rustc's
  -- profraw format version skew fails the merge or, worse, drops
  files;
* no ``-ignore-filename-regex`` for ``/.cargo/registry`` -- coverage
  percentages drown in dependency code;
* merging after reporting, or never cleaning stale ``.profraw``
  between runs -- last run's profiles leak into this run's numbers;
* ``#[coverage(off)]`` on test harnesses needs the unstable
  ``coverage_attribute`` feature gate declared, or it is inert.
"""
from __future__ import annotations

import re


class CoverageError(ValueError):
    pass


def audit_pipeline(text, rustc_llvm=None, tools_llvm=None):
    """Audit a CI script/workflow text for the coverage pipeline."""
    findings = []
    if "instrument-coverage" not in text:
        findings.append("coverage-not-instrumented")
    m = re.search(r"LLVM_PROFILE_FILE[= ]['\"]?([^\s\"']+)", text)
    if not m:
        findings.append("coverage-profile-file-unset")
    else:
        pattern = m.group(1)
        if "%m" not in pattern:
            findings.append("coverage-profile-file-no-module-id")
        if "%p" not in pattern:
            findings.append("coverage-profile-file-no-pid")
        if not pattern.endswith(".profraw"):
            findings.append("coverage-profile-file-not-profraw")
    merge_at = text.find("llvm-profdata merge")
    if merge_at < 0:
        findings.append("coverage-profdata-merge-missing")
    elif "-sparse" not in text[merge_at:merge_at + 200]:
        findings.append("coverage-profdata-merge-not-sparse")
    cov_at = max(text.find("llvm-cov report"), text.find("llvm-cov export"))
    if cov_at < 0:
        findings.append("coverage-llvm-cov-missing")
    else:
        if merge_at >= 0 and cov_at < merge_at:
            findings.append("coverage-report-before-merge")
        window = text[cov_at:cov_at + 400]
        if "ignore-filename-regex" not in window or \
                ".cargo/registry" not in window:
            findings.append("coverage-registry-not-filtered")
    if "*.profraw" not in text and "profraw" not in text.split(
            "llvm-profdata")[0]:
        findings.append("coverage-stale-profraw-not-cleaned")
    if rustc_llvm and tools_llvm and rustc_llvm != tools_llvm:
        findings.append("coverage-llvm-version-skew")
    if "#[coverage(off)]" in text and \
            "coverage_attribute" not in text:
        findings.append("coverage-off-without-feature-gate")
    return list(dict.fromkeys(findings))


def _self_check():
    good = (
        "rm -f *.profraw\n"
        "RUSTFLAGS='-C instrument-coverage' "
        "LLVM_PROFILE_FILE='cov/default_%m_%p.profraw' cargo test\n"
        "llvm-profdata merge -sparse cov/*.profraw -o cov.profdata\n"
        "llvm-cov report --instr-profile=cov.profdata "
        "--ignore-filename-regex='/.cargo/registry/'\n")
    assert audit_pipeline(good, rustc_llvm="19", tools_llvm="19") == []
    bad = audit_pipeline(
        "LLVM_PROFILE_FILE=default.profraw cargo test\n"
        "llvm-cov report\nllvm-profdata merge x.profraw\n",
        rustc_llvm="19", tools_llvm="18")
    assert "coverage-not-instrumented" in bad
    assert "coverage-profile-file-no-module-id" in bad
    assert "coverage-report-before-merge" in bad
    assert "coverage-llvm-version-skew" in bad
    print("rust_coverage_pipeline_guard self-check ok")


if __name__ == "__main__":
    _self_check()
