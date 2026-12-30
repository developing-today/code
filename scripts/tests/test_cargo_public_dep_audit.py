import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_public_dep_audit import parse_dependencies, leaked_dependencies, readiness

M = '[dependencies]\nserde = { version = "1", public = true }\nanyhow = "1"\n'


class T(unittest.TestCase):
    def test_parse_public(self):
        d = parse_dependencies(M)
        self.assertTrue(d["serde"]["public"])
        self.assertFalse(d["anyhow"]["public"])

    def test_leaked(self):
        self.assertEqual(
            leaked_dependencies(M, "pub fn f() -> anyhow::Result<()> { todo!() }"),
            ["anyhow"],
        )

    def test_public_not_leaked(self):
        self.assertEqual(leaked_dependencies(M, "pub fn f(x: serde::Value) {}"), [])

    def test_private_use_ok(self):
        self.assertEqual(
            leaked_dependencies(M, "fn f() -> anyhow::Result<()> { todo!() }"), []
        )

    def test_readiness(self):
        r = readiness(
            M + '[lints.rust]\nexported_private_dependencies = "warn"\n',
            "pub struct S;",
        )
        self.assertTrue(r["ready"])
        self.assertTrue(r["lint_configured"])

    def test_hyphen_normalised(self):
        m = '[dependencies]\nmy-crate = "1"\n'
        self.assertEqual(
            leaked_dependencies(m, "pub fn f(x: my_crate::T) {}"), ["my_crate"]
        )


if __name__ == "__main__":
    unittest.main()
