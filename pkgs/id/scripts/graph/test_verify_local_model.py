"""Boundary tests for verify_local_model.verify (#23469). No model required."""
import unittest

from verify_local_model import verify


class VerifyCommandBoundaryTest(unittest.TestCase):
    def test_malformed_commands_raise_value_error(self):
        for command in (
            "helper model ort", b"helper", None, 123, [], ["helper"],
            ["helper", "model"], ["helper", "model", "ort", "extra"],
            ["helper", "", "ort"], ["helper", None, "ort"],
            ["helper", "model", b"ort"],
        ):
            with self.subTest(command=command):
                with self.assertRaises(ValueError):
                    verify(command)


if __name__ == "__main__":
    unittest.main()
