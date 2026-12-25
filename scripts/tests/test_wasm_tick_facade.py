import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from wasm_tick_facade import (
    FacadeError,
    compare,
    decide,
    reopen_core,
    validate_plan,
    validate_result,
)


def plan(**kw):
    base = {
        "ticks": 64,
        "entities": 4,
        "ownership": "host",
        "trap": "trap",
        "imports": [],
    }
    base.update(kw)
    return validate_plan(base)


class T(unittest.TestCase):
    def test_bulk_one_host_call(self):
        p = plan(ticks=256)
        self.assertEqual(p["host_calls"], 1)
        self.assertEqual(p["transfer_bytes"], 256 * 4 * 4)

    def test_tick_bounds(self):
        for bad in (0, 257, 1.5, True):
            with self.assertRaises(FacadeError):
                plan(ticks=bad)
        plan(ticks=1)

    def test_ambient_imports_refused(self):
        with self.assertRaises(FacadeError):
            plan(imports=["wasi:filesystem/types"])
        plan(imports=["id:tick/policy"])

    def test_ownership_and_trap_declared(self):
        with self.assertRaises(FacadeError):
            plan(ownership=None)
        with self.assertRaises(FacadeError):
            plan(trap=None)

    def test_result_exact_and_bounded(self):
        p = plan(ticks=2, entities=3)
        self.assertEqual(len(validate_result(p, [0] * 6)), 6)
        with self.assertRaises(FacadeError):
            validate_result(p, [0] * 5)
        with self.assertRaises(FacadeError):
            validate_result(p, [10**9] * 6)

    def test_compare_canonical(self):
        p = plan(ticks=1, entities=2)
        self.assertTrue(compare([1, -2], [1, -2], p)["canonical_equal"])
        self.assertFalse(compare([1, -2], [1, 2], p)["canonical_equal"])

    def test_decide_and_reopen_core(self):
        self.assertEqual(
            decide(canonical_equal=True, ambient_io=False, second_host=True),
            "facade-ok",
        )
        self.assertTrue(
            decide(
                canonical_equal=False, ambient_io=False, second_host=True
            ).startswith("keep-core")
        )
        self.assertTrue(
            decide(canonical_equal=True, ambient_io=True, second_host=True).startswith(
                "keep-core"
            )
        )
        self.assertTrue(
            decide(
                canonical_equal=True, ambient_io=False, second_host=False
            ).startswith("keep-core")
        )
        core = reopen_core(
            {"ticks": 8, "entities": 2, "ownership": "guest", "trap": "error-value"}
        )
        self.assertFalse(core["component_feature"])


if __name__ == "__main__":
    unittest.main()
