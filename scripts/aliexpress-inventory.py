#!/usr/bin/env python3
"""Normalize lab-purchase-v1 JSONL records into a stable offline snapshot.

This accepts the explicitly normalized contract documented in the lab book;
no AliExpress export format is claimed or parsed. All command-line arguments
are parsed before file access or output writes; unknown arguments are usage errors.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from datetime import date
from pathlib import Path
from typing import Any

REQUIRED = {
    "order_id",
    "line_id",
    "order_date",
    "item",
    "quantity",
    "unit_price",
    "currency",
    "lab_use",
}
OPTIONAL = {"variant"}
USES = {"cluster", "microcontrollers", "networking", "spares", "unknown"}
PRICE = re.compile(r"(?:0|[1-9][0-9]*)(?:\.[0-9]+)?\Z")
DATE = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}\Z")


def normalize_lines(lines: list[str]) -> list[dict[str, Any]]:
    """Validate records and return canonical rows sorted by order identity."""
    rows: list[dict[str, Any]] = []
    seen: set[tuple[str, str]] = set()
    for number, text in enumerate(lines, 1):
        if not text.strip():
            continue
        try:
            row = json.loads(text)
        except json.JSONDecodeError as exc:
            raise ValueError(f"line {number}: invalid JSON: {exc.msg}") from exc
        if not isinstance(row, dict):
            raise ValueError(f"line {number}: record must be a JSON object")
        missing = REQUIRED - row.keys()
        extra = row.keys() - REQUIRED - OPTIONAL
        if missing or extra:
            details = []
            if missing:
                details.append("missing fields: " + ", ".join(sorted(missing)))
            if extra:
                details.append("unknown fields: " + ", ".join(sorted(extra)))
            raise ValueError(f"line {number}: " + "; ".join(details))
        for field in ("order_id", "line_id", "item", "currency", "lab_use"):
            if not isinstance(row[field], str) or not row[field].strip():
                raise ValueError(f"line {number}: {field} must be a non-empty string")
        order_date = row["order_date"]
        if not isinstance(order_date, str) or not DATE.fullmatch(order_date):
            raise ValueError(f"line {number}: order_date must be YYYY-MM-DD")
        try:
            date.fromisoformat(order_date)
        except ValueError as exc:
            raise ValueError(f"line {number}: order_date must be YYYY-MM-DD") from exc
        if (
            not isinstance(row["quantity"], int)
            or isinstance(row["quantity"], bool)
            or row["quantity"] <= 0
        ):
            raise ValueError(f"line {number}: quantity must be a positive integer")
        if not isinstance(row["unit_price"], str) or not PRICE.fullmatch(
            row["unit_price"]
        ):
            raise ValueError(f"line {number}: unit_price must be a decimal string")
        if not re.fullmatch(r"[A-Z]{3}", row["currency"]):
            raise ValueError(
                f"line {number}: currency must be a three-letter uppercase code"
            )
        if row["lab_use"] not in USES:
            raise ValueError(
                f"line {number}: lab_use must be one of {', '.join(sorted(USES))}"
            )
        variant = row.get("variant", "")
        if not isinstance(variant, str):
            raise ValueError(f"line {number}: variant must be a string")
        key = (row["order_id"], row["line_id"])
        if key in seen:
            raise ValueError(f"line {number}: duplicate order_id/line_id {key!r}")
        seen.add(key)
        rows.append(
            {
                "order_id": row["order_id"],
                "line_id": row["line_id"],
                "order_date": row["order_date"],
                "item": row["item"],
                "variant": variant,
                "quantity": row["quantity"],
                "unit_price": row["unit_price"],
                "currency": row["currency"],
                "lab_use": row["lab_use"],
            }
        )
    return sorted(
        rows, key=lambda item: (item["order_date"], item["order_id"], item["line_id"])
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--input", required=True, help="normalized lab-purchase-v1 JSONL input"
    )
    parser.add_argument(
        "--output", required=True, help="canonical JSONL destination, or - for stdout"
    )
    args = parser.parse_args(argv)
    try:
        rows = normalize_lines(
            Path(args.input).read_text(encoding="utf-8").splitlines()
        )
    except (OSError, UnicodeError, ValueError) as exc:
        parser.error(str(exc))
    rendered = "".join(
        json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n"
        for row in rows
    )
    if args.output == "-":
        sys.stdout.write(rendered)
    else:
        Path(args.output).write_text(rendered, encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
