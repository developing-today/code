#!/usr/bin/env python3
"""Stamp-coverage guard for installed Roc modules (#26108).

Lane GA made `roc_wasm_provenance check --source` verify the schema-2
source receipt. The umbrella remainder is wiring stamps into every
build path; until then coverage must be measured, not assumed. This
core judges an install set: every module needs a schema-2 receipt
(compiler version + digest + source sha256), schema-1 receipts are
counted migration debt (named, not passed), missing receipts are
violations, and one install set built by two compiler digests is a
finding. Pure stdlib; the caller supplies receipts.
"""

from __future__ import annotations

import re
from dataclasses import dataclass

_SHA256 = re.compile(r"^[0-9a-f]{64}$")


@dataclass(frozen=True)
class Receipt:
    module: str
    schema: int
    compiler_version: str = ""
    compiler_digest: str = ""
    source_sha256: str = ""


def check_coverage(modules, receipts):
    """Return (violations, debt); both sorted lists of named findings."""
    by_module = {}
    for receipt in receipts:
        if receipt.module in by_module:
            raise ValueError(f"duplicate receipt for {receipt.module!r}")
        by_module[receipt.module] = receipt
    violations, debt = [], []
    digests = set()
    for module in sorted(set(modules)):
        receipt = by_module.get(module)
        if receipt is None:
            violations.append(f"unstamped:{module}")
            continue
        if receipt.schema == 1:
            debt.append(f"schema1-debt:{module}")
            continue
        if receipt.schema != 2:
            violations.append(f"unknown-schema:{module}:{receipt.schema}")
            continue
        if not receipt.compiler_version:
            violations.append(f"no-compiler-version:{module}")
        if not _SHA256.match(receipt.compiler_digest):
            violations.append(f"bad-compiler-digest:{module}")
        else:
            digests.add(receipt.compiler_digest)
        if not _SHA256.match(receipt.source_sha256):
            violations.append(f"bad-source-sha256:{module}")
    for module in sorted(set(by_module) - set(modules)):
        violations.append(f"orphan-receipt:{module}")
    if len(digests) > 1:
        violations.append(f"mixed-compiler-digests:{len(digests)}")
    return sorted(violations), sorted(debt)


def _self_check():
    digest = "a" * 64
    good = Receipt("m", 2, "0.0.1", digest, "b" * 64)
    assert check_coverage(["m"], [good]) == ([], [])
    violations, debt = check_coverage(["m", "n"], [Receipt("n", 1)])
    assert violations == ["unstamped:m"] and debt == ["schema1-debt:n"]
    print("roc_provenance_coverage self-check ok")


if __name__ == "__main__":
    _self_check()
