import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from agents_prompt_fetch_integrity_guard import validate_prompt_fetch

SHA = "a" * 40


def rec(**kw):
    d = {
        "source_ref": SHA,
        "pinned_sha": SHA,
        "fetched_sha": SHA,
        "sha256": "b" * 64,
        "http_status": 200,
        "dispatched": True,
    }
    d.update(kw)
    return d


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate_prompt_fetch([rec()]), [])

    def test_unpinned(self):
        self.assertTrue(
            any(
                "unpinned" in x for x in validate_prompt_fetch([rec(source_ref="main")])
            )
        )

    def test_short_pin(self):
        self.assertTrue(
            any(
                "full commit sha" in x
                for x in validate_prompt_fetch(
                    [rec(pinned_sha="abc123", fetched_sha="")]
                )
            )
        )

    def test_fetched_mismatch(self):
        self.assertTrue(
            any(
                "does not match" in x
                for x in validate_prompt_fetch([rec(fetched_sha="c" * 40)])
            )
        )

    def test_no_digest(self):
        self.assertTrue(
            any("sha256" in x for x in validate_prompt_fetch([rec(sha256="")]))
        )

    def test_fetch_5xx_miscounted(self):
        self.assertTrue(
            any(
                "fetch_failure" in x
                for x in validate_prompt_fetch(
                    [
                        rec(
                            http_status=503,
                            dispatched=False,
                            counted_as="dispatch_failure",
                        )
                    ]
                )
            )
        )

    def test_dispatch_without_fetch(self):
        self.assertTrue(
            any(
                "without a successful" in x
                for x in validate_prompt_fetch([rec(http_status=503)])
            )
        )

    def test_empty(self):
        self.assertTrue(any("no prompt" in x for x in validate_prompt_fetch([])))


if __name__ == "__main__":
    unittest.main()
