#!/usr/bin/env python3
"""Tests for app genres, primaryGenre metadata, and cabinet fallback SVGs."""

from __future__ import annotations

import importlib.util
import json
import re
import subprocess
import sys
import tempfile
import tomllib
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
            "workspace-pages": ["productivity", "collaboration"],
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
        platform_ids = [row["id"] for row in icons.BUILTIN_PLATFORMS]
        profile_ids = icons.load_platform_profile_ids()
        self.assertEqual(set(platform_ids), set(profile_ids), "BUILTIN_PLATFORMS must match platforms/profiles.mjs")
        expected_app_ids = (
            set(meta.keys())
            | set(builtin_ids)
            | set(platform_ids)
            | set(icons.HANDCRAFTED_BUILTIN_IDS)
        )
        self.assertEqual(len(builtin_ids), 16)
        self.assertEqual(len(platform_ids), 15)
        self.assertEqual(len(icons.HANDCRAFTED_BUILTIN_IDS), 4)

        for app_id in sorted(expected_app_ids):
            svg_path = ICONS_DIR / f"{app_id}.svg"
            self.assertTrue(svg_path.is_file(), f"missing app SVG: {svg_path}")
            content = svg_path.read_text(encoding="utf-8").strip()
            self.assertTrue(content, f"empty SVG: {svg_path}")
            root = ET.fromstring(content)
            self.assertTrue(root.tag.endswith("svg"), f"invalid root tag in {svg_path}: {root.tag}")
            self.assertTrue((root.attrib.get("aria-label") or "").strip(), f"missing aria-label in {svg_path}")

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

    def test_oracle_bespoke_game_icons_preserved_and_validated(self) -> None:
        meta = json.loads(APP_METADATA_JSON.read_text(encoding="utf-8"))
        self.assertEqual(
            icons.BESPOKE_GAME_ICON_IDS,
            frozenset({"bubble-keep", "ember-quest", "girder-climb", "star-swarm"}),
        )
        self.assertTrue(
            icons.BESPOKE_GAME_ICON_IDS.isdisjoint(icons.HANDCRAFTED_BUILTIN_IDS),
            "BESPOKE_GAME_ICON_IDS must remain separate from HANDCRAFTED_BUILTIN_IDS",
        )
        self.assertEqual(
            icons.pick_motif({"primaryGenre": "platformer", "genres": ["platformer"], "category": "game"}),
            "platform",
        )
        for app_id in sorted(icons.BESPOKE_GAME_ICON_IDS):
            self.assertIn(app_id, meta, f"{app_id} must be registered in app-metadata.json")
            svg_path = ICONS_DIR / f"{app_id}.svg"
            self.assertIsNone(icons.validate_handcrafted_svg(svg_path, app_id))
            actual = svg_path.read_text(encoding="utf-8")
            self.assertNotEqual(
                actual,
                icons.render_svg(meta[app_id]),
                f"{app_id}.svg should remain bespoke, not overwritten by render_svg()",
            )
        for genre in ("platformer", "shooter"):
            svg_path = GENRES_DIR / f"{genre}.svg"
            self.assertTrue(svg_path.is_file(), f"missing genre SVG: {svg_path}")
            self.assertTrue(ET.fromstring(svg_path.read_text(encoding="utf-8")).tag.endswith("svg"))

        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            self.assertIsNotNone(icons.validate_handcrafted_svg(tmp_dir / "missing.svg", "missing"))
            empty = tmp_dir / "empty.svg"
            empty.write_text("  \n", encoding="utf-8")
            self.assertIsNotNone(icons.validate_handcrafted_svg(empty, "empty"))
            bad_xml = tmp_dir / "bad.svg"
            bad_xml.write_text("<svg", encoding="utf-8")
            self.assertIsNotNone(icons.validate_handcrafted_svg(bad_xml, "bad"))
            wrong_root = tmp_dir / "root.svg"
            wrong_root.write_text('<div aria-label="Not SVG"/>', encoding="utf-8")
            self.assertIsNotNone(icons.validate_handcrafted_svg(wrong_root, "root"))
            no_label = tmp_dir / "nolabel.svg"
            no_label.write_text('<svg xmlns="http://www.w3.org/2000/svg"/>', encoding="utf-8")
            self.assertIsNotNone(icons.validate_handcrafted_svg(no_label, "nolabel"))

    def test_oracle_enrich_screenshot_gating_and_asset_validation(self) -> None:
        manifest = {
            "app": {"name": "Shot Test", "description": "Arcade test game"},
            "platforms": {"default_surface": "screen", "supported": ["roc-web-wasm"], "permissions": []},
        }
        with tempfile.TemporaryDirectory() as tmp:
            store_dir = Path(tmp) / "store"
            shots_dir = store_dir / "screenshots"
            icons_dir = store_dir / "cabinet-icons"
            icons_dir.mkdir(parents=True)
            (icons_dir / "zzz-shot-test.svg").write_text("<svg aria-label='Shot Test'/>", encoding="utf-8")
            orig_shots = enrich.SCREENSHOTS_DIR
            orig_store = enrich.STORE_DIR
            try:
                enrich.STORE_DIR = store_dir
                enrich.SCREENSHOTS_DIR = shots_dir
                entry_absent = enrich.classify_app("zzz-shot-test", manifest, None)
                self.assertNotIn("screenshot", entry_absent)
                enrich.validate_entry_assets("zzz-shot-test", entry_absent, store_dir)

                shots_dir.mkdir(parents=True)
                (shots_dir / "zzz-shot-test.png").write_bytes(b"\x89PNG\r\n\x1a\nfake")
                entry_present = enrich.classify_app("zzz-shot-test", manifest, None)
                self.assertEqual(entry_present["screenshot"], "/try/store/screenshots/zzz-shot-test.png")
                enrich.validate_entry_assets("zzz-shot-test", entry_present, store_dir)

                for bad_url in (
                    "/try/store/screenshots/missing.png",
                    "/try/store/../secret.png",
                    "https://evil.example/shot.png",
                    "/try/store/screenshots/zzz-shot-test.png?v=1",
                ):
                    with self.assertRaises(ValueError, msg=f"expected ValueError for {bad_url}"):
                        enrich.validate_entry_assets("zzz-shot-test", {**entry_absent, "screenshot": bad_url}, store_dir)
            finally:
                enrich.STORE_DIR = orig_store
                enrich.SCREENSHOTS_DIR = orig_shots

    def test_oracle_catalog_validation_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            icon_dir = Path(tmp) / "cabinet-icons"
            (icon_dir / "genres").mkdir(parents=True)
            (icon_dir / "demo.svg").write_text("<svg/>", encoding="utf-8")
            (icon_dir / "genres" / "arcade.svg").write_text("<svg/>", encoding="utf-8")

            # Valid baseline passes.
            catalog.validate_catalog_metadata(
                "demo",
                {
                    "primaryGenre": "arcade",
                    "genres": ["arcade", "action"],
                    "cabinetIcon": "/try/store/cabinet-icons/demo.svg",
                },
                icon_dir,
            )

            for bad_meta in (
                None,
                {"primaryGenre": "arcade", "genres": []},
                {"primaryGenre": "action", "genres": ["arcade", "action"]},
                {"genres": ["arcade"]},
                {"primaryGenre": "arcade", "genres": ["arcade", "arcade"]},
                {"primaryGenre": "Bad", "genres": ["Bad"]},
                {"primaryGenre": "puzzle", "genres": ["puzzle"]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "screenshot": "/try/store/screenshots/demo.png"},
                {"primaryGenre": "arcade", "genres": ["arcade"], "cabinetIcon": "/try/store/../evil.svg"},
                {"primaryGenre": "arcade", "genres": ["arcade"], "image": "/try/store/screenshots/missing.png"},
            ):
                with self.assertRaises(ValueError, msg=f"expected ValueError for {bad_meta}"):
                    catalog.validate_catalog_metadata("demo", bad_meta, icon_dir)
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata("missing-icon", {"primaryGenre": "arcade", "genres": ["arcade"]}, icon_dir)

    def test_oracle_all_app_toml_manifests_match_metadata_and_packaged(self) -> None:
        meta = json.loads(APP_METADATA_JSON.read_text(encoding="utf-8"))
        packaged = json.loads(PACKAGED_JSON.read_text(encoding="utf-8"))
        packaged_by_id = {row["id"]: row for row in packaged}
        manifest_paths = enrich.iter_manifest_paths()
        self.assertGreater(len(manifest_paths), 300)

        seen_ids: set[str] = set()
        for toml_path in manifest_paths:
            app_id = toml_path.parent.name
            seen_ids.add(app_id)
            self.assertIn(app_id, meta, f"{app_id}: missing from app-metadata.json")
            manifest = tomllib.loads(toml_path.read_text(encoding="utf-8"))
            app = manifest.get("app", {})
            primary = app.get("primary_genre")
            genres = app.get("genres")
            self.assertIsInstance(primary, str, f"{app_id}: missing app.primary_genre")
            self.assertRegex(primary, GENRE_SLUG_RE, f"{app_id}: invalid app.primary_genre {primary!r}")
            self.assertLessEqual(len(primary), enrich.MAX_GENRE_SLUG_LEN, f"{app_id}: app.primary_genre > 32 chars")
            self.assertIsInstance(genres, list, f"{app_id}: missing app.genres")
            self.assertGreaterEqual(len(genres), 1, f"{app_id}: app.genres must be non-empty")
            self.assertLessEqual(len(genres), enrich.MAX_APP_GENRES, f"{app_id}: app.genres > 8 entries")
            self.assertEqual(len(genres), len(set(genres)), f"{app_id}: duplicate app.genres")
            for slug in genres:
                self.assertRegex(slug, GENRE_SLUG_RE, f"{app_id}: invalid app.genres slug {slug!r}")
                self.assertLessEqual(len(slug), enrich.MAX_GENRE_SLUG_LEN, f"{app_id}: app.genres slug > 32 chars")
            self.assertEqual(primary, genres[0], f"{app_id}: app.primary_genre != app.genres[0]")
            self.assertEqual(primary, meta[app_id]["primaryGenre"], f"{app_id}: primary_genre != app-metadata.json")
            self.assertEqual(genres, meta[app_id]["genres"], f"{app_id}: genres != app-metadata.json")
            if app_id in packaged_by_id:
                self.assertEqual(primary, packaged_by_id[app_id]["primaryGenre"], f"{app_id}: primary_genre != packaged.json")
                self.assertEqual(genres, packaged_by_id[app_id]["genres"], f"{app_id}: genres != packaged.json")

        self.assertEqual(seen_ids, set(meta.keys()), "manifest IDs must match app-metadata.json keys")

    def test_oracle_update_app_toml_genres_preserves_multiline_comments_and_is_idempotent(self) -> None:
        sample = (
            "# top comment\n"
            "[app]\n"
            'id = "demo"\n'
            'name = "Demo"\n'
            'description = """\n'
            "[program]\n"
            'not_a_header = \\"""quoted\\"""\n'
            '"""\n'
            "note = '''\n"
            "[other]\n"
            "'''\n"
            'primary_genre = "old-genre" # trailing comment\n'
            "genres = [\n"
            '  "old-genre",\n'
            '  "stale",\n'
            "]\n"
            "\n"
            "# comment before program\n"
            "[program]\n"
            'kind = "roc-world"\n'
            'source = "program/"\n'
        )
        updated = enrich.update_app_toml_genres(sample, "demo", "arcade", ["arcade", "puzzle"])
        parsed = tomllib.loads(updated)
        self.assertEqual(parsed["app"]["primary_genre"], "arcade")
        self.assertEqual(parsed["app"]["genres"], ["arcade", "puzzle"])
        self.assertIn("# top comment\n", updated)
        self.assertIn("# comment before program\n[program]\n", updated)
        self.assertIn('description = """\n[program]\nnot_a_header = \\"""quoted\\"""\n"""\n', updated)
        self.assertIn("note = '''\n[other]\n'''\n", updated)
        self.assertEqual(
            updated,
            enrich.update_app_toml_genres(updated, "demo", "arcade", ["arcade", "puzzle"]),
            "update_app_toml_genres must be idempotent",
        )
        # Ensure validate_manifest_genres rejects invalid or mismatched manifests.
        meta_row = {"primaryGenre": "arcade", "genres": ["arcade", "puzzle"]}
        enrich.validate_manifest_genres("demo", parsed, meta_row)
        for bad_app in (
            {},
            {"primary_genre": "arcade"},
            {"genres": ["arcade", "puzzle"]},
            {"primary_genre": "puzzle", "genres": ["arcade", "puzzle"]},
            {"primary_genre": "arcade", "genres": ["arcade", "arcade"]},
            {"primary_genre": "arcade", "genres": ["arcade", "g2", "g3", "g4", "g5", "g6", "g7", "g8", "g9"]},
            {"primary_genre": "other", "genres": ["other"]},
        ):
            with self.assertRaises(ValueError, msg=f"expected ValueError for {bad_app}"):
                enrich.validate_manifest_genres("demo", {"app": bad_app}, meta_row)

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

        for combo in (["--write", "--sync-manifests"], ["--check", "--sync-manifests"]):
            bad = subprocess.run(
                [sys.executable, str(SCRIPTS_DIR / "enrich_app_metadata.py"), *combo],
                cwd=REPO_ROOT,
                capture_output=True,
                text=True,
            )
            self.assertEqual(bad.returncode, 2, f"enrich_app_metadata.py {combo} must exit 2")

    def test_oracle_manifest_first_tags_topics_and_host_noise_separation(self) -> None:
        manifest = {
            "app": {
                "name": "Brew Lab",
                "description": "Custom coffee brew calculator",
                "primary_genre": "calculator",
                "genres": ["calculator", "everyday-tool"],
                "topics": ["cooking", "science"],
                "tags": ["pour-over", "barista"],
                "mechanics": ["brew-timer"],
            },
            "platforms": {
                "default_surface": "semantic",
                "supported": ["roc-web-wasm", "roc-stdio", "roc-world"],
                "permissions": [],
            },
        }
        entry = enrich.classify_app("zzz-brew-lab", manifest, None)
        self.assertEqual(entry["topics"], ["cooking", "science"])
        self.assertIn("pour-over", entry["tags"])
        self.assertIn("barista", entry["tags"])
        self.assertIn("brew-timer", entry["mechanics"])
        self.assertEqual(entry["hosts"], ["cli", "semantic-ui", "wasm", "world"])
        self.assertTrue(set(entry["tags"]).isdisjoint(enrich.HOST_NOISE_TAGS))

        # Invalid or host-noise manifest tags/topics fail closed.
        for bad_app in (
            {"name": "BadT1", "topics": []},
            {"name": "BadT2", "topics": ["NOT_VALID"]},
            {"name": "BadT3", "tags": ["cli"]},
            {"name": "BadT4", "tags": ["wasm"]},
            {"name": "BadT5", "tags": ["world"]},
            {"name": "BadT6", "tags": ["semantic-ui"]},
            {"name": "BadT7", "tags": ["valid", "BAD"]},
        ):
            with self.assertRaises(ValueError, msg=f"expected ValueError for {bad_app}"):
                enrich.classify_app("zzz-bad-tax", {"app": bad_app, "platforms": {}}, None)

    def test_oracle_all_metadata_has_clean_tags_hosts_and_utility_topics(self) -> None:
        meta = json.loads(APP_METADATA_JSON.read_text(encoding="utf-8"))
        packaged = json.loads(PACKAGED_JSON.read_text(encoding="utf-8"))
        utility_topics: set[str] = set()
        for app_id, row in meta.items():
            self.assertIsInstance(row.get("topics"), list, f"{app_id}: missing topics")
            self.assertIsInstance(row.get("hosts"), list, f"{app_id}: missing hosts")
            self.assertTrue(row["hosts"], f"{app_id}: empty hosts")
            self.assertTrue(
                set(row["tags"]).isdisjoint(enrich.HOST_NOISE_TAGS),
                f"{app_id}: host noise leaked into tags: {set(row['tags']) & enrich.HOST_NOISE_TAGS}",
            )
            if row["category"] in ("utility", "tool"):
                self.assertGreaterEqual(len(row["topics"]), 1, f"{app_id}: utility/tool missing topics")
                utility_topics.update(row["topics"])
        self.assertGreaterEqual(len(utility_topics), 12)
        for row in packaged:
            self.assertTrue(set(row["tags"]).isdisjoint(catalog.HOST_NOISE_TAGS), row["id"])
            self.assertIsInstance(row.get("topics"), list, row["id"])
            self.assertIsInstance(row.get("hosts"), list, row["id"])

        with tempfile.TemporaryDirectory() as tmp:
            icon_dir = Path(tmp) / "cabinet-icons"
            (icon_dir / "genres").mkdir(parents=True)
            (icon_dir / "demo.svg").write_text("<svg/>", encoding="utf-8")
            (icon_dir / "genres" / "arcade.svg").write_text("<svg/>", encoding="utf-8")
            with self.assertRaises(ValueError):
                catalog.validate_catalog_metadata(
                    "demo",
                    {"primaryGenre": "arcade", "genres": ["arcade"], "tags": ["cli"]},
                    icon_dir,
                )

    def test_oracle_boundary_manifest_never_crashes_or_overflows_caps(self) -> None:
        max_genres = [f"g{i}" for i in range(1, enrich.MAX_APP_GENRES + 1)]
        max_topics = [f"t{i}" for i in range(1, enrich.MAX_APP_TOPICS + 1)]
        max_tags = [f"tag-{i}" for i in range(1, enrich.MAX_APP_TAGS + 1)]
        max_mechs = [f"mech-{i}" for i in range(1, enrich.MAX_APP_MECHANICS + 1)]
        manifest = {
            "app": {
                "name": "Boundary App",
                "description": "Tests max manifest limits",
                "primary_genre": max_genres[0],
                "genres": max_genres,
                "topics": max_topics,
                "tags": max_tags,
                "mechanics": max_mechs,
            },
            "platforms": {
                "default_surface": "screen",
                "supported": ["roc-stdio", "roc-web-wasm", "roc-world"],
                "permissions": ["players", "time.tick", "graph.read"],
            },
        }
        entry = enrich.classify_app("zzz-boundary-app", manifest, {"has_seed": True})
        self.assertLessEqual(len(entry["tags"]), enrich.MAX_MERGED_TAGS)
        self.assertLessEqual(len(entry["mechanics"]), enrich.MAX_APP_MECHANICS)
        for tag in max_tags:
            self.assertIn(tag, entry["tags"])
        for mech in max_mechs:
            self.assertIn(mech, entry["mechanics"])

        # Boundary manifest on a UTILITY_KIT_IDS app must also cap mechanics <= 16 and tags <= 32.
        kit_entry = enrich.classify_app("bill-split", manifest, {"has_seed": True})
        enrich.apply_utility_kit_enrichment("bill-split", kit_entry, manifest)
        self.assertLessEqual(len(kit_entry["mechanics"]), enrich.MAX_APP_MECHANICS)
        self.assertLessEqual(len(kit_entry["tags"]), enrich.MAX_MERGED_TAGS)
        for tag in max_tags:
            self.assertIn(tag, kit_entry["tags"])
        for mech in max_mechs:
            self.assertIn(mech, kit_entry["mechanics"])
        enrich.validate_manifest_genres("bill-split", manifest, kit_entry)

        # validate_entry_taxonomy rejects mechanics overflow and host noise in mechanics.
        with self.assertRaises(ValueError):
            enrich.validate_entry_taxonomy(
                "bill-split",
                {**kit_entry, "mechanics": [f"m{i}" for i in range(enrich.MAX_APP_MECHANICS + 1)]},
            )
        with self.assertRaises(ValueError):
            enrich.validate_entry_taxonomy(
                "bill-split",
                {**kit_entry, "mechanics": ["cli"]},
            )

    def test_oracle_cross_layer_validation_parity_proto_duplicates_host_noise_and_length(self) -> None:
        self.assertEqual(enrich.HOST_NOISE_TAGS, catalog.HOST_NOISE_TAGS)
        self.assertEqual(len(enrich.HOST_NOISE_TAGS), 19)
        for roc_noise in ("roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"):
            self.assertIn(roc_noise, catalog.HOST_NOISE_TAGS)

        # Reserved JS prototype keys rejected in Python enrich + catalog.
        for proto_slug in ("__proto__", "constructor", "prototype", "toString", "tostring", "valueOf", "valueof", "hasOwnProperty", "hasownproperty"):
            with self.assertRaises(ValueError, msg=f"enrich should reject proto slug {proto_slug!r}"):
                enrich.validate_genre_slug(proto_slug, "demo", "tags")
            for field in ("topics", "tags", "mechanics"):
                with self.assertRaises(ValueError, msg=f"classify_app should reject {field}=[{proto_slug!r}]"):
                    enrich.classify_app("zzz-proto", {"app": {"name": "P", field: [proto_slug]}, "platforms": {}}, None)

        # Duplicate manifest slugs fail closed for topics, tags, and mechanics.
        for field in ("topics", "tags", "mechanics"):
            dup_manifest = {
                "app": {"name": "Dup", "primary_genre": "utility", "genres": ["utility"], field: ["finance", "finance"]},
                "platforms": {},
            }
            with self.assertRaises(ValueError, msg=f"classify_app should reject duplicate {field}"):
                enrich.classify_app("zzz-dup", dup_manifest, None)
            with self.assertRaises(ValueError, msg=f"validate_manifest_genres should reject duplicate {field}"):
                enrich.validate_manifest_genres(
                    "zzz-dup",
                    dup_manifest,
                    {"primaryGenre": "utility", "genres": ["utility"], "topics": ["finance"], "tags": ["finance"], "mechanics": ["finance"]},
                )

        # catalog.py parity: rejects >32 char slugs, proto slugs, all 19 host noise slugs, mechanics overflow, and empty utility/tool topics.
        with tempfile.TemporaryDirectory() as tmp:
            icon_dir = Path(tmp) / "cabinet-icons"
            (icon_dir / "genres").mkdir(parents=True)
            (icon_dir / "demo.svg").write_text("<svg/>", encoding="utf-8")
            (icon_dir / "genres" / "arcade.svg").write_text("<svg/>", encoding="utf-8")
            for bad_meta in (
                {"primaryGenre": "arcade", "genres": ["arcade"], "tags": ["a" * 33]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "tags": ["a" * 40]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "topics": ["constructor"]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "tags": ["prototype"]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "mechanics": ["tostring"]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "tags": ["roc-html"]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "tags": ["roc-ssh"]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "mechanics": ["roc-gopher"]},
                {"primaryGenre": "arcade", "genres": ["arcade"], "mechanics": [f"m{i}" for i in range(17)]},
                {"category": "utility", "primaryGenre": "arcade", "genres": ["arcade"], "topics": []},
                {"category": "tool", "primaryGenre": "arcade", "genres": ["arcade"]},
            ):
                with self.assertRaises(ValueError, msg=f"catalog should reject {bad_meta}"):
                    catalog.validate_catalog_metadata("demo", bad_meta, icon_dir)

    def test_oracle_derive_topics_uses_word_boundaries_without_substring_false_positives(self) -> None:
        self.assertEqual(
            enrich.derive_topics("new-clip-tool", "tool", ["productivity"], "new-clip-tool clipboard manager for daily descriptions"),
            ["productivity"],
        )
        self.assertEqual(
            enrich.derive_topics("syntax-highlighter", "tool", ["dev-tool"], "syntax-highlighter highlights tiled code blocks with backups"),
            ["dev"],
        )
        self.assertEqual(
            enrich.derive_topics("carpet-runner", "utility", ["everyday-tool"], "carpet-runner calculates rolled fabric and preference units"),
            ["reference"],
        )
        self.assertEqual(
            enrich.derive_topics("train-schedule-viewer", "tool", ["productivity"], "train-schedule-viewer updates transit departures"),
            ["time", "reference"],
        )
        self.assertEqual(
            enrich.derive_topics("unicode-encoder", "tool", ["dev-tool"], "unicode-encoder encodes and decodes feedback strings"),
            ["dev"],
        )
        # Positive token matches still work on word/hyphen boundaries.
        self.assertIn(
            "networking",
            enrich.derive_topics("zzz-ip-helper", "tool", ["dev-tool"], "zzz-ip-helper ipv4 ip subnet calculator"),
        )
        self.assertIn(
            "electronics",
            enrich.derive_topics("zzz-led-helper", "utility", ["calculator"], "zzz-led-helper led resistor divider"),
        )

    def test_oracle_local_service_hosts_match_web_and_cli_interfaces(self) -> None:
        meta = json.loads(APP_METADATA_JSON.read_text(encoding="utf-8"))
        packaged = {row["id"]: row for row in json.loads(PACKAGED_JSON.read_text(encoding="utf-8"))}
        for app_id in ("atlas-notes", "meeting-planner"):
            self.assertEqual(meta[app_id]["hosts"], ["cli", "html"], f"{app_id} hosts in app-metadata.json")
            self.assertEqual(packaged[app_id]["hosts"], ["cli", "html"], f"{app_id} hosts in packaged.json")
            self.assertEqual(packaged[app_id]["surface"], "html", f"{app_id} surface in packaged.json")

        web_only_service = {
            "app": {"name": "Web Service", "description": "Local web service", "primary_genre": "utility", "genres": ["utility"]},
            "program": {"kind": "local-service", "source": "serve.py"},
            "interfaces": {"web": {"mode": "direct", "route": "/web-service"}},
            "platforms": {"supported": []},
        }
        entry = enrich.classify_app("zzz-web-service", web_only_service, None)
        self.assertEqual(entry["hosts"], ["html"])


if __name__ == "__main__":
    unittest.main()


