import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rfc7464_json_seq as seq  # noqa: E402


class JsonSeqTest(unittest.TestCase):
    def test_roundtrip_framing(self):
        values = [{"a": 1}, [1, 2], "text", 42, None, True]
        data = seq.encode_stream(values)
        self.assertTrue(data.startswith(b"\x1e"))
        self.assertEqual(data.count(b"\x1e"), len(values))
        records, errors = seq.parse_stream(data)
        self.assertEqual(records, values)
        self.assertEqual(errors, [])
        self.assertEqual(seq.MEDIA_TYPE, "application/json-seq")

    def test_truncated_final_frame_attempted(self):
        data = seq.encode_stream([{"a": 1}]) + b'\x1e{"b": 2}'
        records, errors = seq.parse_stream(data)
        self.assertEqual(records, [{"a": 1}, {"b": 2}])
        self.assertEqual(errors, [])

    def test_corrupt_middle_isolated_and_resyncs(self):
        frames = [
            seq.encode_record({"n": 1}),
            b"\x1e{bad json\n",
            seq.encode_record({"n": 3}),
        ]
        records, errors = seq.parse_stream(b"".join(frames))
        self.assertEqual(records, [{"n": 1}, {"n": 3}])
        self.assertEqual(len(errors), 1)

    def test_garbage_before_first_rs(self):
        records, errors = seq.parse_stream(b"junk" + seq.encode_record(7))
        self.assertEqual(records, [7])
        self.assertEqual(len(errors), 1)
        records, errors = seq.parse_stream(b"no separators at all")
        self.assertEqual(records, [])
        self.assertEqual(len(errors), 1)
        self.assertEqual(seq.parse_stream(b""), ([], []))

    def test_truncation_isolation_vs_ndjson(self):
        values = [{"n": i} for i in range(5)]
        result = seq.truncation_isolation(values, corrupt_index=2)
        self.assertTrue(result["json_seq_isolated"])
        self.assertEqual(result["json_seq_errors"], 1)
        self.assertEqual(
            result["json_seq_recovered"], [{"n": 0}, {"n": 1}, {"n": 3}, {"n": 4}]
        )
        # NDJSON also isolates a cleanly truncated line; the framing
        # advantage shows when sync is lost (next test).
        self.assertTrue(result["ndjson_isolated"])

    def test_embedded_newline_resync(self):
        values = [{"n": 1}, {"n": 2}, {"n": 3}]
        result = seq.embedded_newline_isolation(values, index=1)
        self.assertTrue(result["json_seq_resynced"])
        self.assertEqual(result["json_seq_recovered"], [{"n": 1}, {"n": 3}])
        self.assertEqual(result["json_seq_errors"], 1)

    def test_unicode_and_scalars(self):
        values = [{"emoji": "🦉"}, 3.5, "café"]
        records, errors = seq.parse_stream(seq.encode_stream(values))
        self.assertEqual(records, values)
        self.assertEqual(errors, [])


if __name__ == "__main__":
    unittest.main()
