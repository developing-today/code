import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import hidden_info_reveal_audit_guard as g


class T(unittest.TestCase):
    def base(self):
        return copy.deepcopy(g.GOOD)

    def test_good(self):
        self.assertEqual(g.validate(self.base()), [])

    def test_reveal_first(self):
        r = self.base()
        r["commit_before_reveal"] = False
        self.assertTrue(any("commitment" in x for x in g.validate(r)), g.validate(r))

    def test_mutable_journal(self):
        r = self.base()
        r["journal_append_only"] = False
        self.assertTrue(any("append-only" in x for x in g.validate(r)), g.validate(r))

    def test_unscanned(self):
        r = self.base()
        r["projection_leak_scanned"] = False
        self.assertTrue(any("leak-scanned" in x for x in g.validate(r)), g.validate(r))

    def test_seed_exposed(self):
        r = self.base()
        r["shuffle_seed_host_gated"] = False
        self.assertTrue(any("host-gated" in x for x in g.validate(r)), g.validate(r))

    def test_too_many_seats(self):
        r = self.base()
        r["seats"] = 12
        self.assertTrue(any("seat count" in x for x in g.validate(r)), g.validate(r))

    def test_partial_reveal(self):
        r = self.base()
        r["reveal_complete"] = False
        self.assertTrue(
            any("reveal must cover" in x for x in g.validate(r)), g.validate(r)
        )

    def test_labels_leak(self):
        r = self.base()
        r["labels_leak_hidden"] = True
        self.assertTrue(any("labels" in x for x in g.validate(r)), g.validate(r))


if __name__ == "__main__":
    unittest.main()
