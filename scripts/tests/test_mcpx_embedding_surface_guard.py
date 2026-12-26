import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import copy, unittest
from mcpx_embedding_surface_guard import audit_embedding

GOOD = {
    "surfaces": {"go_api": {"planned": True, "shipped": True, "callers": ["fleet"]}},
    "public_packages": ["example.com/mcpx"],
    "self_upstream": {
        "enabled": True,
        "loop_guard": True,
        "identity": "self",
        "max_depth": 2,
    },
    "dynamic_add": {"enabled": True, "authenticated": True},
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(audit_embedding(copy.deepcopy(GOOD)), [])

    def test_ordering(self):
        g = copy.deepcopy(GOOD)
        g["surfaces"]["go_api"]["shipped"] = False
        g["surfaces"]["wasm"] = {"planned": True, "callers": ["x"]}
        self.assertTrue(any("ordering" in f for f in audit_embedding(g)))

    def test_caller_required(self):
        g = copy.deepcopy(GOOD)
        g["surfaces"]["go_api"]["callers"] = []
        self.assertTrue(any("no named caller" in f for f in audit_embedding(g)))

    def test_internal(self):
        g = copy.deepcopy(GOOD)
        g["public_packages"] = ["example.com/mcpx/internal/cli"]
        self.assertTrue(any("internal/" in f for f in audit_embedding(g)))

    def test_cabi_mode(self):
        g = copy.deepcopy(GOOD)
        g["surfaces"]["c_abi"] = {
            "planned": True,
            "callers": ["c"],
            "memory_ownership": "caller frees",
        }
        self.assertTrue(any("build_mode" in f for f in audit_embedding(g)))

    def test_cabi_ownership(self):
        g = copy.deepcopy(GOOD)
        g["surfaces"]["c_abi"] = {
            "planned": True,
            "callers": ["c"],
            "build_mode": "c-shared",
        }
        self.assertTrue(any("frees" in f for f in audit_embedding(g)))

    def test_loop_guard(self):
        g = copy.deepcopy(GOOD)
        g["self_upstream"]["loop_guard"] = False
        self.assertTrue(any("loop guard" in f for f in audit_embedding(g)))

    def test_dynamic_auth(self):
        g = copy.deepcopy(GOOD)
        g["dynamic_add"]["authenticated"] = False
        self.assertTrue(any("authenticated" in f for f in audit_embedding(g)))


if __name__ == "__main__":
    unittest.main()
