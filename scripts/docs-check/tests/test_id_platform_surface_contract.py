"""Keep the ID Platform Development chapter aligned with its source contracts.

The Rust `WorldSurface` enum is the vocabulary oracle; `id/web/src/world.ts`
is the renderer oracle for the browser's screen, form, and text behavior.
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
        raise AssertionError(
            "WorldSurface serde enum is the presentation-contract oracle"
        )
    variants = re.findall(
        r"^\s*([A-Z][A-Za-z0-9]*)\(", enum_match.group("body"), re.MULTILINE
    )
    if not variants:
        raise AssertionError(
            "WorldSurface oracle must expose at least one tagged variant"
        )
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
        section = section_match.group("body")
        rows = re.findall(
            r"^\|\s*`([a-z][a-z0-9_]*)`\s*\|([^\n]*)",
            section,
            re.MULTILINE,
        )
        documented = [kind for kind, _description in rows]
        self.assertEqual(
            len(documented), len(set(documented)), "each surface kind must have one row"
        )
        self.assertEqual(
            set(documented),
            _world_surface_kinds(),
            "every source-of-truth WorldSurface kind must appear in the chapter matrix",
        )
        descriptions = dict(rows)
        self.assertIn("world-surface.ts", descriptions["screen"])
        self.assertIn("world-form.ts", descriptions["form"])
        self.assertIn("world.ts", descriptions["text"])
        for kind in {"scene", "audio", "widget", "media", "semantic"}:
            self.assertIn("text projection", descriptions[kind])

        web_world = (_ROOT / "pkgs/id/web/src/world.ts").read_text(encoding="utf-8")
        self.assertIn('frame.surface && frame.surface.kind === "form"', web_world)
        self.assertIn('frame.surface?.kind === "screen"', web_world)
        self.assertIn("view.textContent = frame.data", web_world)


if __name__ == "__main__":
    unittest.main()
