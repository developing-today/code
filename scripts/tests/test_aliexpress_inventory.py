#!/usr/bin/env python3
"""Golden-corpus oracle for the normalized lab-purchase-v1 JSONL contract."""

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "aliexpress-inventory.py"
SPEC = importlib.util.spec_from_file_location("aliexpress_inventory", SCRIPT)
module = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(module)


class NormalizedInputGoldenCorpusTests(unittest.TestCase):
    def test_normalizes_and_sorts_synthetic_records(self):
        source = [
            '{"order_id":"O-2","line_id":"2","order_date":"2026-02-03","item":"USB-C cable","variant":"1m","quantity":2,"unit_price":"1.20","currency":"USD","lab_use":"unknown"}',
            '{"order_id":"O-1","line_id":"1","order_date":"2026-01-02","item":"ESP32 dev board","variant":"C6","quantity":1,"unit_price":"7.00","currency":"USD","lab_use":"microcontrollers"}',
        ]
        expected = [
            {
                "order_id": "O-1",
                "line_id": "1",
                "order_date": "2026-01-02",
                "item": "ESP32 dev board",
                "variant": "C6",
                "quantity": 1,
                "unit_price": "7.00",
                "currency": "USD",
                "lab_use": "microcontrollers",
            },
            {
                "order_id": "O-2",
                "line_id": "2",
                "order_date": "2026-02-03",
                "item": "USB-C cable",
                "variant": "1m",
                "quantity": 2,
                "unit_price": "1.20",
                "currency": "USD",
                "lab_use": "unknown",
            },
        ]
        self.assertEqual(module.normalize_lines(source), expected)

    def test_cli_refuses_unknown_arguments_before_output_creation(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "input.jsonl"
            output = Path(directory) / "output.jsonl"
            source.write_text("", encoding="utf-8")
            with self.assertRaises(SystemExit) as error:
                module.main(
                    ["--input", str(source), "--output", str(output), "--surprise"]
                )
            self.assertEqual(error.exception.code, 2)
            self.assertFalse(output.exists())

    def test_rejects_duplicate_order_line_identity(self):
        row = '{"order_id":"O-1","line_id":"1","order_date":"2026-01-02","item":"Board","quantity":1,"unit_price":"7.00","currency":"USD","lab_use":"unknown"}'
        with self.assertRaisesRegex(ValueError, "duplicate order_id/line_id"):
            module.normalize_lines([row, row])

    def test_rejects_noncanonical_or_invalid_calendar_dates(self):
        base = '{"order_id":"O-1","line_id":"1","order_date":"DATE","item":"Board","quantity":1,"unit_price":"7.00","currency":"USD","lab_use":"unknown"}'
        for noncanonical in ("20260102", "2026-W01-1", "2026-2-03", "2026-02-30"):
            with self.subTest(order_date=noncanonical):
                with self.assertRaisesRegex(
                    ValueError, "order_date must be YYYY-MM-DD"
                ):
                    module.normalize_lines([base.replace("DATE", noncanonical)])

    def test_rejects_untrusted_or_malformed_values(self):
        row = '{"order_id":"O-1","line_id":"1","order_date":"2026-01-02","item":"Board","quantity":1,"unit_price":7.0,"currency":"USD","lab_use":"unknown"}'
        with self.assertRaisesRegex(ValueError, "unit_price must be a decimal string"):
            module.normalize_lines([row])


if __name__ == "__main__":
    unittest.main()
