"""Small metadata checks for the checked-in shell fixture generator."""

import importlib.util
from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
from subprocess import CompletedProcess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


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
                    "type": "u64",
                    "min": 10,
                    "max": 9,
                }
                with self.assertRaisesRegex(
                    ValueError, f"{side} {frame}\\.fixture_value"
                ):
                    fixture.validate_contract(contract)

    def test_singleton_bound_and_open_ended_bounds_are_allowed(self):
        fields = self.contract["client_frames"]["join"]["fields"]
        for bounds in ({"min": 10, "max": 10}, {"min": 10}, {"max": 10}):
            with self.subTest(bounds=bounds):
                fields["fixture_value"] = {"type": "u64", **bounds}
                fixture.validate_contract(self.contract)

    def test_non_object_root_reports_error_without_invoking_checker(self):
        for source in ("[]", "null", '"contract"', "1", "true"):
            with self.subTest(source=source), TemporaryDirectory() as directory:
                contract = Path(directory) / "shell-contract.v1.json"
                contract.write_text(source, encoding="utf-8")
                stderr = StringIO()
                with (
                    patch.object(fixture, "CONTRACT", contract),
                    patch.object(
                        sys, "argv", [str(SCRIPT), "--check", "--id", sys.executable]
                    ),
                    patch.object(fixture.subprocess, "run") as run,
                    redirect_stderr(stderr),
                ):
                    self.assertEqual(fixture.main(), 1)
                run.assert_not_called()
                self.assertEqual(
                    stderr.getvalue(),
                    "public-shell fixtures: shell contract root must be a JSON object\n",
                )

    def test_nonfinite_tokens_are_not_json_numbers(self):
        for token in ("NaN", "Infinity", "-Infinity"):
            with self.subTest(token=token):
                with self.assertRaisesRegex(
                    ValueError, f"invalid JSON numeric token: {token}"
                ):
                    fixture.decode('{"value":' + token + "}")
        self.assertEqual(fixture.decode('{"value":1.25}'), {"value": 1.25})

    def test_decoder_refuses_float_overflow_and_preserves_supported_numbers(self):
        for token in ("1e999", "-1e999"):
            with self.subTest(token=token):
                with self.assertRaisesRegex(
                    ValueError, "exceeds the finite float range"
                ):
                    fixture.decode('{"value":' + token + "}")
        self.assertEqual(fixture.decode('{"value":1.25e2}'), {"value": 125.0})
        self.assertEqual(
            fixture.decode('{"value":18446744073709551615}'),
            {"value": 18446744073709551615},
        )

    def test_encoder_refuses_nonfinite_values(self):
        for value in (float("nan"), float("inf"), float("-inf")):
            with self.subTest(value=value), self.assertRaises(ValueError):
                fixture.encode({"value": value})
        self.assertEqual(
            fixture.decode(fixture.encode({"value": 1.25})), {"value": 1.25}
        )

    def test_write_mode_leaves_existing_fixtures_untouched_on_float_overflow(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            contract = root / "shell-contract.v1.json"
            original = fixture.CONTRACT.read_text(encoding="utf-8").rstrip()
            contract.write_text(
                original[:-1] + ', "fixture_value": 1e999}', encoding="utf-8"
            )
            examples = root / "examples"
            examples.mkdir()
            suite = examples / "suite.json"
            before = b'{"already":"present"}\n'
            suite.write_bytes(before)
            stderr = StringIO()
            with (
                patch.object(fixture, "CONTRACT", contract),
                patch.object(fixture, "FIXTURE", examples),
                patch.object(
                    sys, "argv", [str(SCRIPT), "--write", "--id", sys.executable]
                ),
                patch.object(fixture.subprocess, "run") as run,
                redirect_stderr(stderr),
            ):
                self.assertEqual(fixture.main(), 1)
            run.assert_not_called()
            self.assertEqual(suite.read_bytes(), before)
            self.assertEqual(list(examples.iterdir()), [suite])
            self.assertEqual(
                stderr.getvalue(),
                "public-shell fixtures: JSON number exceeds the finite float range\n",
            )

    def test_non_object_checker_report_does_not_rewrite_fixtures(self):
        for payload in (b"[]", b"null", b'"report"'):
            with self.subTest(payload=payload), TemporaryDirectory() as directory:
                examples = Path(directory)
                before = {
                    "suite.json": b'{"workflow_evidence":"workflow.json","shells":[]}',
                    "workflow.json": b"{}",
                    "runner.lock.json": b"{}",
                    "listing/listing.json": b"{}",
                    "listing/report.json": b'{"already":"present"}',
                }
                for name, data in before.items():
                    path = examples / name
                    path.parent.mkdir(exist_ok=True, parents=True)
                    path.write_bytes(data)

                stderr = StringIO()
                with (
                    patch.object(fixture, "FIXTURE", examples),
                    patch.object(
                        sys, "argv", [str(SCRIPT), "--write", "--id", sys.executable]
                    ),
                    patch.object(fixture, "digest", return_value="a" * 64),
                    patch.object(
                        fixture.subprocess,
                        "run",
                        return_value=CompletedProcess(
                            args=[],
                            returncode=0,
                            stdout=payload,
                            stderr=b"",
                        ),
                    ) as run,
                    redirect_stderr(stderr),
                ):
                    self.assertEqual(fixture.main(), 1)

                run.assert_called_once()
                self.assertEqual(
                    stderr.getvalue(),
                    "public-shell fixtures: checker report must be a JSON object\n",
                )
                self.assertEqual(
                    {
                        str(path.relative_to(examples)): path.read_bytes()
                        for path in examples.rglob("*")
                        if path.is_file()
                    },
                    before,
                )

    def test_pin_type_changes_force_a_fixture_rewrite(self):
        correct = {"contract": {"version": 1, "revision": 1, "digest": "pin"}}
        for version, revision in (("true", "1"), ("1", "true"), ("1.0", "1")):
            with self.subTest(version=version, revision=revision):
                original = (
                    '{"contract":{"version":'
                    + version
                    + ',"revision":'
                    + revision
                    + ',"digest":"pin"}}'
                ).encode()
                self.assertEqual(
                    fixture.encode_changed(original, correct), fixture.encode(correct)
                )

    def test_pin_noop_preserves_original_bytes_and_object_key_order(self):
        original = b'{ "contract" : { "version": 1, "digest": "pin", "revision": 1 } }'
        reordered = {"contract": {"digest": "pin", "revision": 1, "version": 1}}
        self.assertEqual(fixture.encode_changed(original, reordered), original)

    def test_duplicate_frame_key_is_rejected_by_loader(self):
        with self.assertRaisesRegex(ValueError, "duplicate JSON key: inspection"):
            fixture.decode('{"client_frames":{"inspection":{},"inspection":{}}}')


if __name__ == "__main__":
    unittest.main()
