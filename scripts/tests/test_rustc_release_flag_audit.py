import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rustc_release_flag_audit import audit


class AuditTest(unittest.TestCase):
    def run_audit(self, files):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, text in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
            return audit(root)

    def test_clean_tree_passes(self):
        self.assertEqual(
            [], self.run_audit({"config.toml": 'rustflags = ["-C", "opt-level=3"]\n'})
        )

    def test_native_cpu_flagged_with_location(self):
        findings = self.run_audit(
            {".cargo/config.toml": 'rustflags = ["-Ctarget-cpu=native"]\n'}
        )
        self.assertEqual(1, len(findings))
        self.assertIn("target-cpu=native", findings[0])

    def test_each_flag_family_flagged(self):
        findings = self.run_audit(
            {
                "a.nix": 'RUSTFLAGS = "-C embed-bitcode=yes";\n',
                "b.yml": "run: cargo rustc -- -C prefer-dynamic\n",
                "c.sh": "RUSTFLAGS=-Zsave-temps cargo build\n",
            }
        )
        self.assertEqual(3, len(findings))

    def test_doc_notes_and_allow_marker_exempt(self):
        findings = self.run_audit(
            {
                "doc/note.md": "target-cpu=native discussed\n",
                "doc/x.toml": "target-cpu=native\n",
                "ok.toml": 'rustflags = ["-Ctarget-cpu=native"] # rustc-flag-audit: allow bench host only\n',
            }
        )
        self.assertEqual([], findings)

    def test_embed_bitcode_no_is_fine(self):
        self.assertEqual(
            [], self.run_audit({"a.toml": 'rustflags = ["-Cembed-bitcode=no"]\n'})
        )


if __name__ == "__main__":
    unittest.main()
