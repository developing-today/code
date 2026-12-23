#!/usr/bin/env python3
"""Tests for app genres, primaryGenre metadata, and cabinet fallback SVGs."""

from __future__ import annotations

import importlib.util
import json
import re
import subprocess
import sys
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[3]
SCRIPTS_DIR = REPO_ROOT / "pkgs" / "id" / "scripts"
EXPLORER_DIR = REPO_ROOT / "pkgs" / "id-explorer"
APP_METADATA_JSON = EXPLORER_DIR / "src" / "app-metadata.json"
PACKAGED_JSON = EXPLORER_DIR / "src" / "packaged.json"
ICONS_DIR = EXPLORER_DIR / "store" / "cabinet-icons"
GENRES_DIR = ICONS_DIR / "genres"

GENRE_SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")


def load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec and spec.loader
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


enrich = load_module("enrich_app_metadata", SCRIPTS_DIR / "enrich_app_metadata.py")
icons = load_module("generate_cabinet_icons", SCRIPTS_DIR / "generate_cabinet_icons.py")
catalog = load_module("id_explorer_catalog", EXPLORER_DIR / "catalog.py")


class AppGenresAndIconsTest(unittest.TestCase):
    def test_oracle_all_metadata_and_packaged_entries_have_valid_genres_and_primary(self) -> None:
        meta = json.loads(APP_METADATA_JSON.read_text(encoding="utf-8"))
        packaged = json.loads(PACKAGED_JSON.read_text(encoding="utf-8"))
        self.assertGreater(len(meta), 300)
        self.assertGreater(len(packaged), 300)

        for app_id, row in meta.items():
            genres = row.get("genres")
            primary = row.get("primaryGenre")
            self.assertIsInstance(genres, list, f"{app_id}: genres must be a list")
            self.assertGreaterEqual(len(genres), 1, f"{app_id}: genres must be non-empty")
            self.assertEqual(len(genres), len(set(genres)), f"{app_id}: duplicate genres")
            for slug in genres:
                self.assertRegex(slug, GENRE_SLUG_RE, f"{app_id}: invalid slug {slug!r}")
            self.assertEqual(primary, genres[0], f"{app_id}: primaryGenre mismatch")

        for row in packaged:
            app_id = row["id"]
            genres = row.get("genres")
            primary = row.get("primaryGenre")
            self.assertIsInstance(genres, list, f"packaged {app_id}: genres must be a list")
            self.assertGreaterEqual(len(genres), 1, f"packaged {app_id}: genres must be non-empty")
            self.assertEqual(len(genres), len(set(genres)), f"packaged {app_id}: duplicate genres")
            for slug in genres:
                self.assertRegex(slug, GENRE_SLUG_RE, f"packaged {app_id}: invalid slug {slug!r}")
            self.assertEqual(primary, genres[0], f"packaged {app_id}: primaryGenre mismatch")

    def test_oracle_previously_empty_25_apps_are_accurately_classified(self) -> None:
        meta = json.loads(APP_METADATA_JSON.read_text(encoding="utf-8"))
        expected = {
            "aurora-reach": ["arcade", "adventure"],
            "koi-koi": ["card", "tabletop"],
            "mexican-train": ["board", "tabletop"],
            "notion": ["productivity", "collaboration"],
            "notes-wall": ["productivity", "collaboration"],
            "recommendations": ["productivity", "collaboration"],
            "sticky-didit": ["productivity", "utility"],
            "layout": ["productivity", "utility"],
            "lending": ["utility", "everyday-tool"],
            "chord-scale-finder": ["music", "utility"],
            "color-contrast-palette": ["dev-tool", "productivity"],
            "data-schema-format": ["dev-tool", "productivity"],
            "env-config-audit": ["dev-tool", "productivity"],
            "http-request-craft": ["dev-tool", "productivity"],
            "log-trace-slicer": ["dev-tool", "productivity"],
            "password-entropy": ["dev-tool", "productivity"],
            "screen-dpi-aspect": ["dev-tool", "productivity"],
            "date-business-days": ["calculator", "everyday-tool"],
            "drive-time": ["calculator", "everyday-tool"],
            "lora-link-budget": ["calculator", "everyday-tool"],
            "moving-load-estimator": ["calculator", "everyday-tool"],
            "paycheck-estimator": ["calculator", "everyday-tool"],
            "recipe-scaler": ["calculator", "everyday-tool"],
            "stitch-row-counter": ["calculator", "everyday-tool"],
            "yarn-yardage-scaler": ["calculator", "everyday-tool"],
        }
        for app_id, expected_genres in expected.items():
            self.assertIn(app_id, meta, f"missing {app_id}")
            self.assertEqual(meta[app_id]["genres"], expected_genres, app_id)
            self.assertEqual(meta[app_id]["primaryGenre"], expected_genres[0], app_id)

    def test_oracle_classify_app_honors_manifest_overrides_and_dedupes(self) -> None:
        manifest = {
            "app": {
                "name": "Custom App",
                "description": "Unclassified text",
                "primary_genre": "music",
                "genres": ["arcade", "music", "arcade", "puzzle"],
            },
            "platforms": {"default_surface": "semantic", "supported": ["roc-web-wasm"], "permissions": []},
        }
        entry = enrich.classify_app("zzz-custom-test-app", manifest, None)
        self.assertEqual(entry["primaryGenre"], "music")
        self.assertEqual(entry["genres"], ["music", "arcade", "puzzle"])

        only_primary = {
            "app": {
                "name": "Only Primary",
                "description": "Unclassified text",
                "primary_genre": "platform",
            },
            "platforms": {"default_surface": "screen", "supported": [], "permissions": []},
        }
        entry2 = enrich.classify_app("zzz-primary-only", only_primary, None)
        self.assertEqual(entry2["primaryGenre"], "platform")
        self.assertEqual(entry2["genres"], ["platform"])

    def test_oracle_classify_app_rejects_invalid_manifest_genre_slugs(self) -> None:
        for bad_app in (
            {"name": "Bad1", "primary_genre": "Bad_Slug"},
            {"name": "Bad2", "genres": ["valid", "NOT-VALID"]},
            {"name": "Bad3", "genres": ["has space"]},
            {"name": "Bad4", "genres": ["-leading"]},
            {"name": "Bad5", "genres": []},
            {"name": "Bad6", "genres": "arcade"},
        ):
            manifest = {"app": bad_app, "platforms": {}}
            with self.assertRaises(ValueError, msg=f"expected ValueError for {bad_app}"):
                enrich.classify_app("zzz-bad-slug", manifest, None)

    def test_oracle_classify_app_never_yields_empty_genres(self) -> None:
        manifest = {
            "app": {"name": "Mystery Box", "description": "Something utterly unknown"},
            "platforms": {"default_surface": "text", "supported": [], "permissions": []},
        }
        entry = enrich.classify_app("zzz-mystery-box", manifest, None)
        self.assertEqual(entry["genres"], ["utility"])
        self.assertEqual(entry["primaryGenre"], "utility")

    def test_oracle_pick_motif_prefers_primary_genre_and_covers_all_canonical(self) -> None:
        self.assertEqual(
            icons.pick_motif({"primaryGenre": "music", "genres": ["music", "arcade"], "category": "game"}),
            "music",
        )
        self.assertEqual(
            icons.pick_motif({"primaryGenre": "dev-tool", "genres": ["dev-tool", "productivity"], "category": "tool"}),
            "dev-tool",
        )
        for genre in icons.CANONICAL_GENRES:
            motif = icons.pick_motif({"primaryGenre": genre, "genres": [genre], "category": "game"})
            self.assertIn(motif, icons.MOTIFS, f"genre {genre} mapped to unknown motif {motif}")

    def test_oracle_all_app_builtin_and_genre_svgs_exist_and_parse(self) -> None:
        meta = json.loads(APP_METADATA_JSON.read_text(encoding="utf-8"))
        builtin_ids = [row["id"] for row in icons.BUILTIN_APPS]
        expected_app_ids = set(meta.keys()) | set(builtin_ids)
        self.assertEqual(len(builtin_ids), 15)

        for app_id in sorted(expected_app_ids):
            svg_path = ICONS_DIR / f"{app_id}.svg"
            self.assertTrue(svg_path.is_file(), f"missing app SVG: {svg_path}")
            content = svg_path.read_text(encoding="utf-8").strip()
            self.assertTrue(content, f"empty SVG: {svg_path}")
            root = ET.fromstring(content)
            self.assertTrue(root.tag.endswith("svg"), f"invalid root tag in {svg_path}: {root.tag}")

        expected_genres = set(icons.CANONICAL_GENRES)
        for row in meta.values():
            expected_genres.update(row["genres"])
        for genre in sorted(expected_genres):
            svg_path = GENRES_DIR / f"{genre}.svg"
            self.assertTrue(svg_path.is_file(), f"missing genre SVG: {svg_path}")
            content = svg_path.read_text(encoding="utf-8").strip()
            self.assertTrue(content, f"empty genre SVG: {svg_path}")
            root = ET.fromstring(content)
            self.assertTrue(root.tag.endswith("svg"), f"invalid root tag in {svg_path}: {root.tag}")

    def test_oracle_catalog_validation_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            icon_dir = Path(tmp) / "cabinet-icons"
            (icon_dir / "genres").mkdir(parents=True)
            (icon_dir / "demo.svg").write_text("<svg/>", encoding="utf-8")
            (icon_dir / "genres" / "arcade.svg").write_text("<svg/>", encoding="utf-8")

            # Valid baseline passes.
            catalog.validate_catalog_metadata(
                "demo", {"primaryGenre": "arcade", "genres": ["arcade", "action"]}, icon_dir
            )

            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("demo", None, icon_dir)
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("demo", {"primaryGenre": "arcade", "genres": []}, icon_dir)
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("demo", {"primaryGenre": "action", "genres": ["arcade", "action"]}, icon_dir)
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("demo", {"genres": ["arcade"]}, icon_dir)
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("demo", {"primaryGenre": "arcade", "genres": ["arcade", "arcade"]}, icon_dir)
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("demo", {"primaryGenre": "Bad", "genres": ["Bad"]}, icon_dir)
            with self.assertRaises(ValueError):
                (icon_dir / "genres" / "puzzle.svg").unlink(missing_ok=True)
                catalog.validate_catalog_metadata("demo", {"primaryGenre": "puzzle", "genres": ["puzzle"]}, icon_dir)
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("missing-icon", {"primaryGenre": "arcade", "genres": ["arcade"]}, icon_dir)

    def test_oracle_check_commands_and_strict_args(self) -> None:
        for script in (
            SCRIPTS_DIR / "enrich_app_metadata.py",
            SCRIPTS_DIR / "generate_cabinet_icons.py",
            EXPLORER_DIR / "catalog.py",
        ):
            ok = subprocess.run([sys.executable, str(script), "--check"], cwd=REPO_ROOT, capture_output=True, text=True)
            self.assertEqual(ok.returncode, 0, f"{script} --check failed: {ok.stderr}")
            bad = subprocess.run([sys.executable, str(script), "--bogus"], cwd=REPO_ROOT, capture_output=True, text=True)
            self.assertEqual(bad.returncode, 2, f"{script} should reject unknown flag with exit 2")


if __name__ == "__main__":
    unittest.main()
