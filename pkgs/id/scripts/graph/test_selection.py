"""Scope of descriptor sharing, independently of pack and bucket transport."""
import random
import tempfile
import unittest
from unittest.mock import patch

from collection import Collection, cid
from selection import select


def closure(objects, roots, *, aliases=False, properties=False, keys=()):
    """Oracle: repeatedly scan the whole graph until no rule adds an ID."""
    chosen = set(roots)
    while True:
        more = set()
        hashes = {objects[i]["hash"] for i in chosen if objects[i]["kind"] == "file"}
        for i, obj in objects.items():
            if i in chosen:
                if obj["kind"] == "link":
                    more.update((obj["from"], obj["to"]))
                elif obj["kind"] == "property":
                    more.add(obj["subject"])
            if aliases and obj.get("hash") in hashes:
                more.add(i)
            if obj.get("subject") in chosen and (properties or obj["key"] in keys):
                more.add(i)
        if more <= chosen:
            return {i: objects[i] for i in chosen}
        chosen.update(more)


class SelectionTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.c = Collection(tmp.name)
        self.addCleanup(self.c.close)
        self.files = [self.c.reference(cid(bytes([i % 3])), 1, str(i), [f"source-{i}"], "bytes")
                      for i in range(6)]

    def test_generated_dependencies(self):
        # Oracle: compare exact descriptors to the least fixed point on
        # generated links, links to links, shared content and nested assertions.
        rng = random.Random(24320)
        ids = self.files.copy()
        for i in range(30):
            if i % 3:
                ids.append(self.c.link(rng.choice(ids), "r", rng.choice(ids),
                                       str(i), undirected=i % 2 == 0))
            else:
                ids.append(self.c.annotate(rng.choice(ids), rng.choice(["grade", "note"]), i))
        objects = self.c.objects()
        with patch.object(self.c, "objects", side_effect=AssertionError("full inventory")), \
                patch.object(self.c, "write_content", side_effect=AssertionError("content read")):
            for i in range(18):
                roots = rng.sample(ids, i % 3 + 1)
                for aliases in (False, True):
                    for policy in ({}, {"properties": True}, {"keys": ("grade",)}):
                        with self.subTest(i=i, aliases=aliases, policy=policy):
                            expected = closure(objects, roots, aliases=aliases, **policy)
                            self.assertEqual(select(self.c, roots, aliases=aliases, **policy),
                                             expected)

    def test_exact_keys_and_no_implicit_neighbors(self):
        # Oracle: only the selected link and its dependencies cross by
        # default. Similar names, neighboring links and their notes stay out.
        a, b, c, alias, other, _ = self.files
        link = self.c.link(a, "mentions", b)
        self.c.link(a, "mentions", c, "unrelated")
        self.c.link(c, "reviews", link)
        p = self.c.annotate(alias, "grade", 1)
        q = self.c.annotate(p, "grade", 2)
        extra = self.c.annotate(alias, "grade\0private", 3)
        self.c.annotate(alias, "Grade", 4)
        self.assertEqual(set(select(self.c, (link,))), {link, a, b})
        self.assertEqual(set(select(self.c, [extra])), {extra, alias})
        self.assertEqual(set(select(self.c, [link], aliases=True, keys=["grade"])),
                         {link, a, b, alias, other, p, q})

    def test_invalid_selection(self):
        # Oracle: malformed or unknown roots cannot turn into a broader share.
        a = self.files[0]
        for roots in (None, a, [], (), {a}, [a, None], [a, "bad"], [a, cid(b"absent")]):
            with self.subTest(roots=roots), self.assertRaises(ValueError):
                select(self.c, roots)
        for options in (dict(aliases=1), dict(properties=0), dict(keys=None),
                        dict(keys="key"), dict(keys=[123]), dict(keys=[" grade"]),
                        dict(keys=[""]), dict(keys=["x" * 129]),
                        dict(properties=True, keys=["grade"])):
            with self.subTest(options=options), self.assertRaises(ValueError):
                select(self.c, [a], **options)

    def test_broken_dependency(self):
        # Oracle: no partial graph when a transitive dependency disappears.
        a, b = self.files[:2]
        root = self.c.annotate(self.c.link(a, "r", b), "grade", True)
        with self.c.db:
            self.c.db.execute("DELETE FROM objects WHERE id=?", (a,))
        with self.assertRaises(ValueError):
            select(self.c, [root])
