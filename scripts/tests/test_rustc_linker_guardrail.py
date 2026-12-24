import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rustc_linker_guardrail import audit, check_config_text, is_wrapper


class GuardrailTest(unittest.TestCase):
    def test_link_dead_code_in_release_section_flagged(self):
        findings = check_config_text(
            '[profile.release]\nrustflags = ["-Clink-dead-code"]\n'
        )
        self.assertEqual(1, len(findings))

    def test_link_dead_code_outside_release_allowed(self):
        self.assertEqual(
            [],
            check_config_text(
                '[profile.dev]\nrustflags = ["-Clink-dead-code"] # coverage\n'
            ),
        )

    def test_release_word_and_allow_marker(self):
        self.assertEqual(
            1,
            len(
                check_config_text(
                    'RUSTFLAGS="-Clink-dead-code" cargo build --release\n'
                )
            ),
        )
        self.assertEqual(
            [],
            check_config_text(
                'RUSTFLAGS="-Clink-dead-code" cargo build --release '
                "# linker-guardrail: allow coverage of release binary\n"
            ),
        )

    def test_wrapper_without_flavor_flagged(self):
        findings = check_config_text(
            '[target.x86_64-unknown-linux-gnu]\nlinker = "tools/wrap-link.sh"\n'
        )
        self.assertEqual(1, len(findings))
        self.assertIn("linker-flavor", findings[0])

    def test_wrapper_with_flavor_ok(self):
        self.assertEqual(
            [],
            check_config_text(
                'rustflags = ["-Clinker=tools/wrap-link.sh", '
                '"-Clinker-flavor=gnu-lld"]\n'
            ),
        )

    def test_known_drivers_are_not_wrappers(self):
        for driver in ("cc", "clang", "/usr/bin/ld.lld", "mold"):
            self.assertFalse(is_wrapper(driver), driver)
            self.assertEqual([], check_config_text(f'linker = "{driver}"\n'))
        self.assertTrue(is_wrapper("scripts/ld-wrapper.py"))

    def test_audit_skips_doc(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "doc").mkdir()
            (root / "doc" / "x.toml").write_text(
                '[profile.release]\nrustflags = ["-Clink-dead-code"]\n'
            )
            (root / "config.toml").write_text('rustflags = ["-Copt-level=3"]\n')
            self.assertEqual([], audit(root))


if __name__ == "__main__":
    unittest.main()
