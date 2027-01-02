#!/usr/bin/env python3
"""Oracle: hand-labelled synthetic text -> expected canonical entities.

Covers the linking contract (#37138 lane 6): surface variants collapse
to one (type, normalized) identity, issue/repo/domain/model refs are
typed, sentence-start stopwords do not become entities, and the
eligible-sensitivity set excludes secret-tier labels.
"""

import importlib.util
import unittest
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
            "and claude-sonnet-4 on Turso.")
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

    def test_cap(self):
        text = " ".join(f"#{1000 + i}" for i in range(200))
        self.assertLessEqual(len(mod.extract(text)), mod.MAX_ENTITIES_PER_CHUNK)


if __name__ == "__main__":
    unittest.main()
