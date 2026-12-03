"""Keep the ID Platform Development chapter aligned with WorldSurface.

The Rust `WorldSurface` enum is the oracle: its serde `kind` tags are the
shared presentation vocabulary that the book's web-shell tutorial must map.
"""

from __future__ import annotations

from pathlib import Path
import re
import unittest


_ROOT = Path(__file__).resolve().parents[3]
_WORLD_PRESENTATION = _ROOT / "pkgs/id/crates/id-core/src/world_presentation.rs"
_PLATFORM_CHAPTER = _ROOT / "pkgs/id/book/development/platform-development.md"


def _world_surface_kinds() -> set[str]:
    source = _WORLD_PRESENTATION.read_text(encoding="utf-8")
    enum_match = re.search(
        r'#\[serde\(tag = "kind", rename_all = "snake_case"\)\]\s*'
        r"pub enum WorldSurface\s*\{(?P<body>.*?)^\}",
        source,
        re.MULTILINE | re.DOTALL,
    )
    if enum_match is None:
        raise AssertionError("WorldSurface serde enum is the presentation-contract oracle")
    variants = re.findall(r"^\s*([A-Z][A-Za-z0-9]*)\(", enum_match.group("body"), re.MULTILINE)
    if not variants:
        raise AssertionError("WorldSurface oracle must expose at least one tagged variant")
    return {re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower() for name in variants}


class PlatformSurfaceContractTests(unittest.TestCase):
    def test_platform_chapter_maps_every_shared_surface_kind(self) -> None:
        chapter = _PLATFORM_CHAPTER.read_text(encoding="utf-8")
        section_match = re.search(
            r"^## Surface kinds shared with the web shell\s*$"
            r"(?P<body>.*?)(?=^## |\Z)",
            chapter,
            re.MULTILINE | re.DOTALL,
        )
        self.assertIsNotNone(
            section_match,
            "the chapter must explain the web shell's shared WorldSurface contract",
        )
        assert section_match is not None
        documented = set(
            re.findall(r"^\|\s*`([a-z][a-z0-9_]*)`\s*\|", section_match.group("body"), re.MULTILINE)
        )
        self.assertEqual(
            documented,
            _world_surface_kinds(),
            "every source-of-truth WorldSurface kind must appear once in the chapter matrix",
        )


if __name__ == "__main__":
    unittest.main()
