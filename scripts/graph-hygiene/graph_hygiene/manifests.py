"""Declarative manifest and Class [C] ledger loaders."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

PACKAGE_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFESTS_PATH = PACKAGE_ROOT / "manifests" / "p0_p3_manifests.json"
DEFAULT_CLASS_C_PATH = PACKAGE_ROOT / "class_c_ledger.json"


def load_p0_p3_manifests(path: str | Path | None = None) -> dict[str, Any]:
    """Load the declarative P0-P3 remediation manifests JSON."""
    target = Path(path) if path is not None else DEFAULT_MANIFESTS_PATH
    data = json.loads(target.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected JSON object in manifest file {target}")  # noqa: TRY004
    return data


def load_class_c_ledger(path: str | Path | None = None) -> dict[str, Any]:
    """Load the Class [C] safety-stop & external blocker ledger JSON."""
    target = Path(path) if path is not None else DEFAULT_CLASS_C_PATH
    data = json.loads(target.read_text(encoding="utf-8"))
    if not isinstance(data, dict):
        raise ValueError(f"Expected JSON object in Class [C] ledger {target}")  # noqa: TRY004
    return data


def class_c_protected_issue_numbers(ledger: dict[str, Any]) -> frozenset[int]:
    """Return all issue numbers covered by the Class [C] non-mutating ledger."""
    nums: set[int] = set()
    for entry in ledger.get("d5_a_gates") or []:
        if "issue" in entry:
            nums.add(int(entry["issue"]))
    for num in ledger.get("shipped_tracking_homes") or []:
        nums.add(int(num))
    for entry in ledger.get("external_boundaries") or []:
        if "issue" in entry:
            nums.add(int(entry["issue"]))
    return frozenset(nums)
