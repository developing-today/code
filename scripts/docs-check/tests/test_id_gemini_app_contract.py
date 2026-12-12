"""Keep the App Development chapter tied to the runnable Gemini guest example.

The two Roc platform contracts and the demo's program record are the ABI oracle;
the demo's update/view assertions are the behavior oracle for this slice.
"""

from __future__ import annotations

from pathlib import Path
import re
import unittest


_ROOT = Path(__file__).resolve().parents[3]
_CHAPTER = _ROOT / "pkgs/id/book/development/app-development.md"
_GEMINI_PLATFORM = _ROOT / "pkgs/id/examples/roc-gemini/platform.roc"
_WORLD_PLATFORM = _ROOT / "pkgs/id/examples/roc-world/platform.roc"
_GEMINI_DEMO = _ROOT / "pkgs/id/examples/roc-gemini/demo.roc"


def _program_fields(source: str) -> set[str]:
    match = re.search(
        r"for program\s*:\s*\{(?P<body>.*?)\n\s*\}",
        source,
        re.DOTALL,
    )
    if match is None:
        raise AssertionError("platform contract must declare its program fields")
    return set(
        re.findall(r"^\s*([a-z][a-z0-9_]*)\s*:", match.group("body"), re.MULTILINE)
    )


def _demo_record_fields(source: str) -> set[str]:
    match = re.search(r"^program\s*=\s*\{(?P<body>[^}]+)\}", source, re.MULTILINE)
    if match is None:
        raise AssertionError("Gemini demo must expose its program record")
    return {field.strip() for field in match.group("body").split(",") if field.strip()}


class GeminiAppContractTests(unittest.TestCase):
    def test_gemini_demo_matches_the_shared_guest_abi_and_is_interactive(self) -> None:
        gemini_contract = _program_fields(_GEMINI_PLATFORM.read_text(encoding="utf-8"))
        world_contract = _program_fields(_WORLD_PLATFORM.read_text(encoding="utf-8"))
        demo = _GEMINI_DEMO.read_text(encoding="utf-8")
        self.assertEqual(gemini_contract, world_contract)
        self.assertEqual(_demo_record_fields(demo), gemini_contract)
        self.assertIn('"inc"', demo)
        self.assertIn('Ui.action("inc", "inc", "Increment")', demo)
        self.assertRegex(
            demo, r"expect\s+update\(init\(0\),\s*1,\s*\"inc\"\)\.count\s*==\s*1"
        )
        self.assertRegex(
            demo,
            r"expect\s+Str\.contains\(view\(init\(0\)\),\s*\"\\\"kind\\\":\\\"semantic\\\"\"\)",
        )

    def test_app_chapter_records_the_gemini_contract_and_its_limit(self) -> None:
        chapter = _CHAPTER.read_text(encoding="utf-8")
        section = re.search(
            r"^## Gemini guest contract witness\s*$\n(?P<body>.*?)(?=^## |\Z)",
            chapter,
            re.MULTILINE | re.DOTALL,
        )
        self.assertIsNotNone(
            section, "the chapter must record the Gemini guest witness"
        )
        assert section is not None
        body = section.group("body")
        self.assertIn("roc-gemini/demo.roc", body)
        self.assertIn("roc test pkgs/id/examples/roc-gemini/demo.roc", body)
        self.assertIn("same eight-function program contract", body)
        for field in (
            "init",
            "update",
            "view",
            "layout",
            "records",
            "wants",
            "snapshot",
            "restore",
        ):
            self.assertIn(f"`{field}`", body)
        self.assertIn("semantic page", body)
        self.assertIn("`inc` action", body)
        self.assertIn(
            "does not establish the unchanged four-surface counter walkthrough", body
        )


if __name__ == "__main__":
    unittest.main()
