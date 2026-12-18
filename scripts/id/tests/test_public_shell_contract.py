"""Small metadata checks for the checked-in shell fixture generator."""

import importlib.util
from pathlib import Path
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "sync-public-shell-fixture.py"
spec = importlib.util.spec_from_file_location("sync_public_shell_fixture", SCRIPT)
assert spec and spec.loader
fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixture)


class ContractMetadataTest(unittest.TestCase):
    def setUp(self):
        self.contract = fixture.decode(fixture.CONTRACT.read_bytes())

    def test_checked_in_contract_has_valid_client_class_and_phase_references(self):
        fixture.validate_contract(self.contract)

    def test_client_class_requires_a_matching_declaration(self):
        del self.contract["classes"]["blob"]
        with self.assertRaisesRegex(ValueError, "blob_put: unknown class"):
            fixture.validate_contract(self.contract)

    def test_frame_phase_lists_are_known_and_unique(self):
        for phases, reason in (
            (["opening", "opening"], "duplicate phase"),
            (["missing-phase"], "unknown phase"),
        ):
            with self.subTest(phases=phases):
                self.contract["client_frames"]["preflight_query"]["phases"] = phases
                with self.assertRaisesRegex(ValueError, reason):
                    fixture.validate_contract(self.contract)

    def test_closed_destination_is_not_an_input_phase(self):
        frame = self.contract["client_frames"]["download_module_admin"]
        self.assertEqual(frame["opens"], "closed")
        fixture.validate_contract(self.contract)
        frame["phases"] = ["closed"]
        with self.assertRaisesRegex(ValueError, "download_module_admin: unknown phase"):
            fixture.validate_contract(self.contract)

    def test_transition_requires_a_declared_phase(self):
        self.contract["client_frames"]["preflight_query"]["opens"] = "missing-phase"
        with self.assertRaisesRegex(ValueError, "unknown destination phase"):
            fixture.validate_contract(self.contract)

    def test_inverted_bounds_are_rejected_on_both_frame_directions(self):
        for side, frame in (("client_frames", "join"), ("server_frames", "snapshot")):
            with self.subTest(side=side):
                contract = fixture.decode(fixture.CONTRACT.read_bytes())
                contract[side][frame]["fields"]["fixture_value"] = {
                    "type": "u64", "min": 10, "max": 9,
                }
                with self.assertRaisesRegex(ValueError, f"{side} {frame}\\.fixture_value"):
                    fixture.validate_contract(contract)

    def test_singleton_bound_and_open_ended_bounds_are_allowed(self):
        fields = self.contract["client_frames"]["join"]["fields"]
        for bounds in ({"min": 10, "max": 10}, {"min": 10}, {"max": 10}):
            with self.subTest(bounds=bounds):
                fields["fixture_value"] = {"type": "u64", **bounds}
                fixture.validate_contract(self.contract)

    def test_duplicate_frame_key_is_rejected_by_loader(self):
        with self.assertRaisesRegex(ValueError, "duplicate JSON key: inspection"):
            fixture.decode('{"client_frames":{"inspection":{},"inspection":{}}}')


if __name__ == "__main__":
    unittest.main()
