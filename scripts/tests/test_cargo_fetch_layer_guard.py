import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from cargo_fetch_layer_guard import audit_plan

GOOD = {
    "steps": [
        "cargo fetch --locked --target x86_64-unknown-linux-gnu",
        "cargo build --frozen --target x86_64-unknown-linux-gnu",
    ],
    "cache_key_inputs": ["Cargo.lock"],
    "cargo_home": "/usr/local/cargo",
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_plan(GOOD), [])

    def test_no_fetch(self):
        p = dict(GOOD, steps=["cargo build --frozen"])
        self.assertTrue(any("no cargo fetch" in f for f in audit_plan(p)))

    def test_fetch_unlocked(self):
        p = dict(GOOD, steps=["cargo fetch", "cargo build --frozen"])
        self.assertTrue(any("--locked" in f for f in audit_plan(p)))

    def test_build_not_frozen(self):
        p = dict(GOOD, steps=["cargo fetch --locked", "cargo build"])
        self.assertTrue(any("--frozen" in f for f in audit_plan(p)))

    def test_fetch_after_build(self):
        p = dict(GOOD, steps=["cargo build --frozen", "cargo fetch --locked"])
        self.assertTrue(any("after the build" in f for f in audit_plan(p)))

    def test_target_mismatch(self):
        p = dict(
            GOOD,
            steps=[
                "cargo fetch --locked --target aarch64-unknown-linux-gnu",
                "cargo build --frozen --target x86_64-unknown-linux-gnu",
            ],
        )
        self.assertTrue(any("no matching" in f for f in audit_plan(p)))

    def test_cache_key_without_lock(self):
        p = dict(GOOD, cache_key_inputs=["Dockerfile"])
        self.assertTrue(any("Cargo.lock" in f for f in audit_plan(p)))

    def test_cargo_update_and_missing_home(self):
        p = dict(GOOD, steps=["cargo update"] + GOOD["steps"], cargo_home=None)
        f = audit_plan(p)
        self.assertTrue(any("cargo update" in x for x in f))
        self.assertTrue(any("cargo_home" in x for x in f))


if __name__ == "__main__":
    unittest.main()
