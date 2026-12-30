import sys, unittest

sys.path.insert(0, "scripts")
from embed_storage_economics_guard import (
    EmbedStorageEconomicsGuardSlice,
    validate,
    _sound,
)


class T(unittest.TestCase):
    def test_sound(self):
        self.assertEqual(validate([_sound()]), [])

    def test_missing_vectors_in_turso(self):
        self.assertTrue(
            any(
                "embeddings, content hash and per" in x
                for x in validate(
                    [
                        EmbedStorageEconomicsGuardSlice(
                            "x",
                            vectors_in_turso=False,
                            raw_content_addressed=True,
                            fraction_accounted=True,
                            saving_measured=True,
                            r2_cost_compared=True,
                            latency_measured=True,
                            hard_cap_respected=True,
                            feeds_program=True,
                        )
                    ]
                )
            )
        )

    def test_missing_raw_content_addressed(self):
        self.assertTrue(
            any(
                "raw content lives in content-add" in x
                for x in validate(
                    [
                        EmbedStorageEconomicsGuardSlice(
                            "x",
                            vectors_in_turso=True,
                            raw_content_addressed=False,
                            fraction_accounted=True,
                            saving_measured=True,
                            r2_cost_compared=True,
                            latency_measured=True,
                            hard_cap_respected=True,
                            feeds_program=True,
                        )
                    ]
                )
            )
        )

    def test_missing_fraction_accounted(self):
        self.assertTrue(
            any(
                "vector vs raw vs metadata fracti" in x
                for x in validate(
                    [
                        EmbedStorageEconomicsGuardSlice(
                            "x",
                            vectors_in_turso=True,
                            raw_content_addressed=True,
                            fraction_accounted=False,
                            saving_measured=True,
                            r2_cost_compared=True,
                            latency_measured=True,
                            hard_cap_respected=True,
                            feeds_program=True,
                        )
                    ]
                )
            )
        )

    def test_missing_saving_measured(self):
        self.assertTrue(
            any(
                "Turso space saving measured, not" in x
                for x in validate(
                    [
                        EmbedStorageEconomicsGuardSlice(
                            "x",
                            vectors_in_turso=True,
                            raw_content_addressed=True,
                            fraction_accounted=True,
                            saving_measured=False,
                            r2_cost_compared=True,
                            latency_measured=True,
                            hard_cap_respected=True,
                            feeds_program=True,
                        )
                    ]
                )
            )
        )

    def test_missing_r2_cost_compared(self):
        self.assertTrue(
            any(
                "R2 cost compared against the sav" in x
                for x in validate(
                    [
                        EmbedStorageEconomicsGuardSlice(
                            "x",
                            vectors_in_turso=True,
                            raw_content_addressed=True,
                            fraction_accounted=True,
                            saving_measured=True,
                            r2_cost_compared=False,
                            latency_measured=True,
                            hard_cap_respected=True,
                            feeds_program=True,
                        )
                    ]
                )
            )
        )

    def test_missing_latency_measured(self):
        self.assertTrue(
            any(
                "retrieval latency impact measure" in x
                for x in validate(
                    [
                        EmbedStorageEconomicsGuardSlice(
                            "x",
                            vectors_in_turso=True,
                            raw_content_addressed=True,
                            fraction_accounted=True,
                            saving_measured=True,
                            r2_cost_compared=True,
                            latency_measured=False,
                            hard_cap_respected=True,
                            feeds_program=True,
                        )
                    ]
                )
            )
        )

    def test_duplicate(self):
        self.assertTrue(validate([_sound(), _sound()]))


if __name__ == "__main__":
    unittest.main()
