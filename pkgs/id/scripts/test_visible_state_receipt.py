"""Synthetic receipt-shape tests; none of these numbers are measurements."""
import importlib.util
import json
import os
from pathlib import Path
import tempfile
from unittest.mock import patch
import unittest

SPEC = importlib.util.spec_from_file_location(
    "visible_state_receipt", Path(__file__).with_name("visible_state_receipt.py")
)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


def fixture():
    cells = []
    for shape, digit in [("small", "1"), ("large", "2")]:
        for history, steps in [("short", 4), ("long", 12)]:
            cells.append({
                "shape": shape, "history": history, "history_steps": steps,
                "processes": [{
                    "id": f"{shape}:{history}:{process}", "guest_sha256": "0" * 64,
                    "samples": [{
                        "view_sha256": digit * 64, "layout_sha256": "3" * 64,
                        "view_fuel": 1, "layout_fuel": 1, "view_ns": 1, "layout_ns": 1,
                    } for _ in range(5)],
                } for process in range(3)],
            })
    return {"version": 1, "guest_sha256": "0" * 64, "host": "fixture-host", "cells": cells}


class ReceiptTests(unittest.TestCase):
    def test_accepts_exact_balanced_grid(self):
        self.assertEqual(MODULE.validate(fixture()), (12, 60))

    def test_rejects_changed_view_or_layout_within_a_shape(self):
        for key in ["view_sha256", "layout_sha256"]:
            data = fixture()
            data["cells"][1]["processes"][0]["samples"][0][key] = "a" * 64
            with self.subTest(field=key), self.assertRaisesRegex(ValueError, "diverged"):
                MODULE.validate(data)

    def test_rejects_changed_guest_or_reused_process(self):
        for field, value, problem in [
            ("guest_sha256", "a" * 64, "guest changed"),
            ("id", "small:short:0", "identifier reused"),
        ]:
            data = fixture()
            data["cells"][1]["processes"][0][field] = value
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, problem):
                MODULE.validate(data)

    def test_rejects_an_incomplete_or_mispaired_grid(self):
        data = fixture()
        data["cells"][0]["processes"][0]["samples"].pop()
        with self.assertRaisesRegex(ValueError, "five timed pairs"):
            MODULE.validate(data)
        data = fixture()
        data["cells"][2]["history_steps"] += 1
        with self.assertRaisesRegex(ValueError, "history length changed"):
            MODULE.validate(data)

    def test_loads_refuses_duplicate_keys_at_any_level(self):
        for encoded in (
            b'{"version": 999, "version": 1}',
            b'{"cells": [{"shape": "small", "shape": "large"}]}',
        ):
            with self.subTest(encoded=encoded), \
                    self.assertRaisesRegex(ValueError, "duplicate receipt key"):
                MODULE.loads(encoded)

    def test_validate_refuses_surrogate_host_and_process_id(self):
        for mutate in (
            lambda d: d.update(host="\ud800host"),
            lambda d: d["cells"][0]["processes"][0].update(id="\ud800"),
        ):
            data = fixture()
            mutate(data)
            with self.assertRaises(ValueError):
                MODULE.validate(data)

    def test_loads_refuses_surrogates_and_deep_nesting(self):
        for bad in (b'{"x":"\\ud800"}', b"[" * 10000 + b"]" * 10000):
            with self.assertRaises(ValueError):
                MODULE.loads(bad)

    def test_loads_accepts_a_valid_receipt(self):
        encoded = json.dumps(fixture()).encode()
        self.assertEqual(MODULE.validate(MODULE.loads(encoded)), (12, 60))

    def test_loads_refuses_malformed_input(self):
        # Oracle (#23513): loads itself enforces type, size cap, and
        # strict JSON constants with ValueError.
        for bad in (123, None, b'{"x": NaN}', b'{"x": Infinity}',
                    b'{"x": "' + b"a" * MODULE.MAX_BYTES + b'"}'):
            with self.assertRaises(ValueError):
                MODULE.loads(bad)


    def test_validate_refuses_overlong_labels_and_huge_counts(self):
        # Boundary: bounded host/id labels, safe-integer counts, and
        # invalid UTF-8 bytes fail with plain ValueError.
        with self.assertRaises(ValueError) as caught:
            MODULE.loads(b"\xff")
        self.assertIs(type(caught.exception), ValueError)
        for mutate in (
                lambda d: d.update(host="x" * 257),
                lambda d: d["cells"][0].update(history_steps=2**53),
                lambda d: d["cells"][0]["processes"][0]["samples"][0]
                .update(view_fuel=10**30)):
            data = fixture()
            mutate(data)
            with self.assertRaises(ValueError):
                MODULE.validate(data)

    def test_validate_refuses_control_and_padded_labels(self):
        # Boundary (#23833): newline/control characters in host or
        # process ids forge verdict text; padding is a second
        # spelling of the same identity. Both must refuse.
        for mutate in (
                lambda d: d.update(host="host\nValidated structure for 999 processes"),
                lambda d: d.update(host=" fixture-host "),
                lambda d: d["cells"][0]["processes"][0].update(id="a\tb"),
                lambda d: d["cells"][0]["processes"][0].update(id=" small:short:0")):
            data = fixture()
            mutate(data)
            with self.assertRaises(ValueError):
                MODULE.validate(data)

    def test_read_receipt_refuses_fifo_directory_and_bad_paths(self):
        # Boundary (#23833): a FIFO receipt must refuse promptly
        # (stat before open), never block; directories and malformed
        # paths fail closed with ValueError.
        with tempfile.TemporaryDirectory() as tmp:
            fifo = Path(tmp) / "receipt.fifo"
            os.mkfifo(fifo)
            for bad in (fifo, Path(tmp), Path(tmp) / "missing.json",
                        "", "x" * 5000, "\ud800receipt"):
                with self.subTest(path=repr(bad)[:40]), \
                        self.assertRaises(ValueError):
                    MODULE.read_receipt(bad)
            good = Path(tmp) / "receipt.json"
            good.write_bytes(json.dumps(fixture()).encode())
            self.assertEqual(
                MODULE.validate(MODULE.loads(MODULE.read_receipt(good))),
                (12, 60))

    def test_duplicate_key_error_cannot_forge_or_break_encoding(self):
        # Boundary (#23973): duplicate newline/surrogate keys must
        # produce a single-line, encodable diagnostic, and a receipt
        # that vanishes/is unreadable at open raises ValueError.
        for encoded in (b'{"a\\nforged ok": 1, "a\\nforged ok": 2}',
                        b'{"\\ud800": 1, "\\ud800": 2}'):
            with self.assertRaisesRegex(ValueError, "duplicate receipt key") as caught:
                MODULE.loads(encoded)
            self.assertNotIn("\n", str(caught.exception))
            str(caught.exception).encode("utf-8")
        with tempfile.TemporaryDirectory() as tmp:
            good = Path(tmp) / "receipt.json"
            good.write_bytes(b"{}")
            with patch.object(Path, "open", side_effect=PermissionError("denied")):
                with self.assertRaisesRegex(ValueError, "readable regular file"):
                    MODULE.read_receipt(good)


if __name__ == "__main__":
    unittest.main()
