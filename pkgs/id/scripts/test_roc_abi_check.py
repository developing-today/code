"""Mutation controls for the source-level Roc ABI drift gate."""
from pathlib import Path
import json
import unittest

from roc_abi_check import compare

ROOT = Path(__file__).resolve().parents[1]


def abi(host):
    return (ROOT / f"examples/{host}/host/src/roc_platform_abi.zig").read_text(encoding="utf-8")


class AbiPolicy(unittest.TestCase):
    def setUp(self):
        self.world = abi("roc-world")
        self.web = abi("roc-web-wasm")
        self.stdio = abi("roc-stdio")
        self.allowed = json.loads((ROOT / "scripts/roc-abi-deltas.json").read_text(encoding="utf-8"))

    def test_current_hosts_and_documented_exceptions(self):
        self.assertEqual(compare(self.world, self.web, "roc-web-wasm", {}), [])
        self.assertEqual(compare(self.world, self.stdio, "roc-stdio", self.allowed["roc-stdio"]), [])

    def test_shared_app_declaration_removal_names_symbol(self):
        changed = "\n".join(line for line in self.web.splitlines()
                            if not line.startswith("pub extern fn roc_view("))
        errors = compare(self.world, changed, "roc-web-wasm", {})
        self.assertTrue(any("roc_view: unlisted delta" in error for error in errors), errors)

    def test_allowed_signature_is_not_a_wildcard(self):
        changed = self.stdio.replace("pub extern fn roc_update(arg0: RocBox, arg1: RocStr)",
                                     "pub extern fn roc_update(arg0: RocBox, arg1: u64)", 1)
        errors = compare(self.world, changed, "roc-stdio", self.allowed["roc-stdio"])
        self.assertTrue(any("roc_update: stale exception" in error for error in errors), errors)

    def test_shared_core_mutation_is_reported(self):
        changed = self.web.replace("pub fn makeRocHost(", "pub fn renamedRocHost(", 1)
        errors = compare(self.world, changed, "roc-web-wasm", {})
        self.assertTrue(any("makeRocHost" in error and "shared core" in error
                            for error in errors), errors)


if __name__ == "__main__":
    unittest.main()
