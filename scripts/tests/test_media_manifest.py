import copy
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import media_manifest as mm  # noqa: E402


def segment(char, start, size, duration=4.0):
    return {
        "bao_root": char * 64,
        "byte_start": start,
        "byte_end": start + size,
        "duration_s": duration,
    }


MANIFEST = {
    "type": "media.manifest/1",
    "signer": "did:key:zExample",
    "signature": "sig",
    "renditions": [
        {
            "name": "360p",
            "bitrate_bps": 800_000,
            "segments": [
                segment("a", 0, 1_000_000),
                segment("b", 1_000_000, 1_000_000),
            ],
        },
        {
            "name": "720p",
            "bitrate_bps": 2_500_000,
            "segments": [
                segment("c", 0, 3_000_000),
                segment("b", 3_000_000, 1_000_000),
            ],
        },
    ],
    "captions": [
        {"language": "en-GB", "cap_scope": "world.read", "bao_root": "d" * 64}
    ],
}


class MediaManifestTest(unittest.TestCase):
    def test_valid_manifest_dedupes_shared_segments(self):
        summary = mm.validate_manifest(copy.deepcopy(MANIFEST))
        self.assertEqual(summary["renditions"], 2)
        self.assertEqual(summary["duration_s"], 8.0)
        self.assertEqual(summary["unique_segments"], 3)
        self.assertEqual(summary["stored_bytes"], 5_000_000)
        self.assertEqual(summary["findings"], [])

    def test_unsigned_or_wrong_type_refused(self):
        for patch in (
            {"type": "media.manifest/2"},
            {"signer": ""},
            {"signature": None},
        ):
            bad = {**copy.deepcopy(MANIFEST), **patch}
            with self.assertRaises(mm.ManifestRefusal, msg=str(patch)):
                mm.validate_manifest(bad)

    def test_bitrate_ladder_must_ascend(self):
        bad = copy.deepcopy(MANIFEST)
        bad["renditions"].reverse()
        with self.assertRaises(mm.ManifestRefusal):
            mm.validate_manifest(bad)

    def test_segment_over_blob_ceiling_must_chunk(self):
        bad = copy.deepcopy(MANIFEST)
        bad["renditions"][0]["segments"][0] = segment(
            "a", 0, mm.SINGLE_BLOB_CEILING + 1
        )
        with self.assertRaises(mm.ManifestRefusal):
            mm.validate_manifest(bad)

    def test_byte_ranges_must_be_contiguous(self):
        bad = copy.deepcopy(MANIFEST)
        bad["renditions"][0]["segments"][1]["byte_start"] += 1
        bad["renditions"][0]["segments"][1]["byte_end"] += 1
        with self.assertRaises(mm.ManifestRefusal):
            mm.validate_manifest(bad)

    def test_rendition_duration_disagreement_refused(self):
        bad = copy.deepcopy(MANIFEST)
        bad["renditions"][1]["segments"][0]["duration_s"] = 9.0
        with self.assertRaises(mm.ManifestRefusal):
            mm.validate_manifest(bad)

    def test_caption_tracks_need_language_and_scope(self):
        for patch in (
            {"language": "not a tag!"},
            {"cap_scope": ""},
            {"bao_root": "xyz"},
        ):
            bad = copy.deepcopy(MANIFEST)
            bad["captions"][0].update(patch)
            with self.assertRaises(mm.ManifestRefusal, msg=str(patch)):
                mm.validate_manifest(bad)


if __name__ == "__main__":
    unittest.main()
