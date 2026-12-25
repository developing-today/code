"""RFC 9457 problem+json template tests (#26483). Oracle: RFC 9457."""

import importlib.util
import json
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc9457_problem.py"
spec = importlib.util.spec_from_file_location("rfc9457_problem", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class ProblemTest(unittest.TestCase):
    def test_shape_and_content_type(self):
        status, content_type, body = mod.to_response(
            422,
            "Validation failed",
            type_uri="https://example.com/problems/validation",
            errors=[{"pointer": "/name", "detail": "is required"}],
        )
        self.assertEqual((status, content_type), (422, "application/problem+json"))
        parsed = json.loads(body)
        self.assertEqual(
            parsed["errors"], [{"pointer": "/name", "detail": "is required"}]
        )
        self.assertEqual(parsed["type"], "https://example.com/problems/validation")

    def test_no_stack_leak(self):
        problem = mod.make_problem(
            500,
            "Internal error",
            detail='boom\nTraceback (most recent call last):\n  File "x.py"',
        )
        self.assertNotIn("Traceback", problem["detail"])
        with self.assertRaises(ValueError):
            mod.make_problem(500, "Internal error", traceback="secret")

    def test_rejects_non_error_and_bad_pointer(self):
        with self.assertRaises(ValueError):
            mod.make_problem(200, "OK")
        with self.assertRaises(ValueError):
            mod.make_problem(
                400, "Bad", errors=[{"pointer": "name", "detail": "bad pointer"}]
            )


if __name__ == "__main__":
    unittest.main()
