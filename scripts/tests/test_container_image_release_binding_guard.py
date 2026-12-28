import sys, unittest

sys.path.insert(0, "scripts")
import container_image_release_binding_guard as g


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(g.validate({**g.GOOD, **{}}), [])

    def test_tag_only(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"release_ref": "tag", "mutable_tag_only": True}}),
            ["release-not-digest-bound", "mutable-tag-only"],
        )

    def test_stale_allowed(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"stale_publish": "allow"}}),
            ["stale-publish-allowed"],
        )

    def test_finish_order(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"ordering_basis": "finish-time"}}),
            ["ordering-basis-untrusted"],
        )

    def test_no_census(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"post_publish_census": False}}),
            ["no-post-publish-census"],
        )

    def test_census_tag(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"census_compares": "tag-exists"}}),
            ["census-not-digest-equality"],
        )

    def test_auto_rollback(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"rollback": "automatic"}}),
            ["rollback-not-explicit"],
        )

    def test_retention_live(self):
        self.assertEqual(
            g.validate({**g.GOOD, **{"retention_deletes_live": True}}),
            ["retention-may-delete-live"],
        )


if __name__ == "__main__":
    unittest.main()
