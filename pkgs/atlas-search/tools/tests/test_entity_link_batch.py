#!/usr/bin/env python3
"""Oracle: hand-labelled synthetic text -> expected canonical entities.

Covers the linking contract (#37138 lane 6): surface variants collapse
to one (type, normalized) identity, issue/repo/domain/model refs are
typed, sentence-start stopwords do not become entities, and the
eligible-sensitivity set excludes secret-tier labels.
"""

import importlib.util
import os
import unittest
from unittest import mock
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "entity_link_batch.py"
spec = importlib.util.spec_from_file_location("entity_link_batch", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class ExtractTest(unittest.TestCase):
    def keys(self, text):
        return set(mod.extract(text))

    def test_typed_refs(self):
        got = self.keys(
            "Fix developing-today/code#37138, see https://github.com/x "
            "and claude-sonnet-4 on Turso."
        )
        self.assertIn(("repo", "developing-today/code"), got)
        self.assertIn(("issue", "#37138"), got)
        self.assertIn(("domain", "github.com"), got)
        self.assertIn(("model", "claude-sonnet-4"), got)
        self.assertIn(("named", "turso"), got)
        self.assertIn(("named", "github"), got)  # dictionary alias github.com

    def test_surface_variants_link_to_one_entity(self):
        ents = mod.extract("GitHub and github.com and GitHub again")
        self.assertEqual(ents[("named", "github")]["mentions"], 3)
        self.assertEqual(ents[("named", "github")]["canonical"], "GitHub")

    def test_stopword_phrases_are_not_entities(self):
        got = self.keys("The Quick Brown Fox. This Result Shows Nothing.")
        self.assertNotIn(("named", "the quick brown"), got)
        self.assertFalse(any(k[1].startswith("this ") for k in got))

    def test_proper_and_camel_names(self):
        got = self.keys("Desktop Commander talks to OpenChamber daily.")
        self.assertIn(("named", "desktop commander"), got)
        self.assertIn(("named", "openchamber"), got)

    def test_eligible_excludes_secret_tiers(self):
        for tier in ("secret", "secret-bearing", "sensitive", "local-only"):
            self.assertNotIn(tier, mod.ELIGIBLE)
        self.assertIn("personal", mod.ELIGIBLE)

    def test_cycle6_quality_tightening(self):
        # Oracle: hand-labelled junk vs real refs (cycle 6, #37138).
        got = self.keys(
            "colour #123456 and #000000, issue #37138, clone "
            "developing-today/code.git via https://www.example.com/x"
        )
        self.assertNotIn(("issue", "#123456"), got)
        self.assertIn(("issue", "#37138"), got)
        self.assertIn(("repo", "developing-today/code"), got)
        self.assertNotIn(("repo", "developing-today/code.git"), got)
        self.assertIn(("domain", "example.com"), got)
        junk = self.keys(
            "GitHub Cloudflare OpenCode Sessions Desktop Commander "
            "Sessions GitHub And Turso"
        )
        self.assertNotIn(("named", "github cloudflare"), junk)
        self.assertNotIn(("named", "opencode sessions"), junk)
        self.assertNotIn(("named", "desktop commander sessions"), junk)
        self.assertFalse(any(" and " in k[1] for k in junk))
        self.assertIn(("named", "github"), junk)
        self.assertIn(("named", "desktop commander"), junk)
        real = self.keys("GitHub Actions on Google Cloud with Neovim")
        self.assertIn(("named", "github actions"), real)
        self.assertIn(("named", "google cloud"), real)
        self.assertIn(("named", "neovim"), real)

    def test_cap(self):
        text = " ".join(f"#{1000 + i}" for i in range(200))
        self.assertLessEqual(len(mod.extract(text)), mod.MAX_ENTITIES_PER_CHUNK)


class HostedLoopTest(unittest.TestCase):
    """Oracle: hosted contract -- env token wins over the local
    fleet route; a caught-up batch starts after the stamped prefix
    and reports scanned/entities/linked/new/remaining totals."""

    def test_env_token_wins(self):
        with (
            mock.patch.dict(os.environ, {"ATLAS_TURSO_TOKEN": "t-env"}),
            mock.patch.object(
                mod.subprocess,
                "check_output",
                side_effect=AssertionError("fleet route"),
            ),
        ):
            self.assertEqual(mod.Store().token, "t-env")

    def test_caught_up_batch_scans_nothing(self):
        class FakeStore:
            def q(self, sql, args=()):
                if "sqlite_master" in sql:
                    return [
                        {"name": n}
                        for n in (
                            "entities",
                            "chunk_entity_links",
                            "entity_link_state",
                            "idx_cel_entity",
                        )
                    ]
                if "entity_link_state" in sql and "chunk_id" in sql:
                    return [{"chunk_id": 10}, {"chunk_id": 42}]
                if "FROM chunks" in sql and "SUM" not in sql:
                    # cursor must start at max stamped id (42)
                    assert args == (42,), args
                    return []
                if "SUM(sensitivity" in sql:
                    return [{"eligible": 2, "excluded": 1}]
                return [{"n": 2 if "entity_link_state" in sql else 5}]

            def txn(self, stmts):
                assert not stmts or all("INSERT" in s for s, _ in stmts)

            bulk_stmts = staticmethod(mod.Store.bulk_stmts)

        out = mod.run_batch(FakeStore(), 50000)
        self.assertEqual(out["cursor_start"], 42)
        self.assertEqual(
            (
                out["scanned"],
                out["entities_found"],
                out["linked"],
                out["new_entities"],
                out["remaining"],
            ),
            (0, 0, 0, 0, 0),
        )
        self.assertEqual(out["spend_usd"], 0.0)


if __name__ == "__main__":
    unittest.main()
