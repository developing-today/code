import sys, pathlib, struct, unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))
from arrow_ipc_eos_guard import *


class T(unittest.TestCase):
    def test_append_eos_idempotent(self):
        self.assertEqual(append_eos(b"abc"), b"abc" + EOS)
        self.assertEqual(append_eos(b"abc" + EOS), b"abc" + EOS)

    def test_persistent_requires_eos(self):
        self.assertEqual(check_stream_tail(b"abc" + EOS), [])
        self.assertTrue(check_stream_tail(b"abc", persistent_transport=True))

    def test_clean_eof_tolerance_opt_in_only(self):
        self.assertEqual(
            check_stream_tail(
                b"abc", persistent_transport=False, tolerate_eos_at_clean_eof=True
            ),
            [],
        )
        self.assertTrue(check_stream_tail(b"abc", persistent_transport=False))

    def test_double_eos_flagged(self):
        self.assertTrue(check_stream_tail(b"abc" + EOS + EOS))

    def test_truncated_eos_flagged(self):
        findings = check_stream_tail(b"abc" + CONTINUATION + b"\x00\x00")
        self.assertTrue(any("truncated EOS" in f for f in findings))

    def test_frame_header_valid(self):
        data = CONTINUATION + struct.pack("<i", 4) + b"12345678"
        self.assertEqual(validate_frame_header(data), [])
        self.assertEqual(validate_frame_header(EOS), [])

    def test_frame_header_rejects_legacy_and_oversize(self):
        self.assertTrue(validate_frame_header(b"\x04\x00\x00\x00abcd"))
        big = CONTINUATION + struct.pack("<i", MAX_METADATA_BYTES + 8)
        self.assertTrue(validate_frame_header(big))
        truncated = CONTINUATION + struct.pack("<i", 64) + b"short"
        self.assertTrue(validate_frame_header(truncated))

    def test_split_multiplexed(self):
        streams, findings = split_multiplexed(b"a" + EOS + b"bb" + EOS)
        self.assertEqual(streams, [b"a", b"bb"])
        self.assertEqual(findings, [])
        streams, findings = split_multiplexed(b"a" + EOS + b"tail")
        self.assertEqual(streams, [b"a"])
        self.assertTrue(findings)


if __name__ == "__main__":
    unittest.main()
