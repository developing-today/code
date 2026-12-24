"""Rust #[link(...)] validation tests (#27149)."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rust_link_attr.py"
spec = importlib.util.spec_from_file_location("rust_link_attr", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class LinkAttrTest(unittest.TestCase):
    def test_structured_form_valid(self):
        self.assertEqual(
            mod.validate_link_attr('#[link(name = "foo", kind = "static")]'), []
        )
        self.assertEqual(mod.validate_link_attr('#[link(name = "foo")]'), [])

    def test_unknown_key_and_bad_kind(self):
        self.assertTrue(mod.validate_link_attr('#[link(name="x", bogus="y")]'))
        self.assertTrue(mod.validate_link_attr('#[link(name="x", kind="shared")]'))

    def test_whole_archive_requires_static(self):
        self.assertEqual(
            mod.validate_link_attr(
                '#[link(name="x", kind="static", modifiers="+whole-archive")]'
            ),
            [],
        )
        self.assertTrue(
            mod.validate_link_attr(
                '#[link(name="x", kind="dylib", modifiers="+whole-archive")]'
            )
        )
        self.assertTrue(
            mod.validate_link_attr('#[link(name="x", modifiers="whole-archive")]')
        )

    def test_verbatim_and_name_prefix(self):
        self.assertEqual(
            mod.validate_link_attr(
                '#[link(name="/opt/libx.a", kind="static", modifiers="+verbatim")]'
            ),
            [],
        )
        self.assertTrue(
            mod.validate_link_attr(
                '#[link(name="x", kind="static", modifiers="+verbatim")]'
            )
        )
        self.assertTrue(mod.validate_link_attr('#[link(name="+whole-archive")]'))

    def test_import_name_type_windows_only(self):
        attr = '#[link(name="x", import_name_type="undecorated")]'
        self.assertEqual(mod.validate_link_attr(attr, target_os="windows"), [])
        self.assertTrue(mod.validate_link_attr(attr, target_os="linux"))
        self.assertTrue(
            mod.validate_link_attr(
                '#[link(name="x", import_name_type="mangled")]',
                target_os="windows",
            )
        )

    def test_wasm_import_module_gated(self):
        attr = '#[link(wasm_import_module="env")]'
        self.assertEqual(mod.validate_link_attr(attr, target_family="wasm"), [])
        self.assertTrue(mod.validate_link_attr(attr, target_family="unix"))

    def test_duplicate_and_residue_rejected(self):
        self.assertTrue(mod.validate_link_attr('#[link(name="x", name="y")]'))
        self.assertTrue(mod.validate_link_attr("#[link(name)]"))


if __name__ == "__main__":
    unittest.main()
