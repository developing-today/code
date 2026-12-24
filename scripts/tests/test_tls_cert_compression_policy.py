"""RFC 8879 certificate-compression policy tests (#24854)."""
import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "tls_cert_compression_policy.py"
spec = importlib.util.spec_from_file_location("tls_cert_compression_policy", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)
E = mod.EndpointConfig


class TlsCertCompressionPolicyTest(unittest.TestCase):
    def test_large_chain_brotli_zstd_passes(self):
        cfg = E("edge", chain_bytes=8192, offered_algorithms=("brotli", "zstd"))
        self.assertEqual(mod.evaluate_endpoint(cfg), [])

    def test_not_offering_is_always_safe(self):
        self.assertEqual(mod.evaluate_endpoint(E("edge", chain_bytes=10)), [])

    def test_zlib_offer_flagged(self):
        cfg = E("edge", chain_bytes=8192, offered_algorithms=("zlib",))
        findings = mod.evaluate_endpoint(cfg)
        self.assertTrue(any("brotli (2)" in f for f in findings))

    def test_tls12_offer_flagged(self):
        cfg = E("edge", tls_version="1.2", chain_bytes=8192,
                offered_algorithms=("brotli",))
        self.assertTrue(any("TLS 1.3 only" in f
                            for f in mod.evaluate_endpoint(cfg)))

    def test_small_chain_not_justified(self):
        cfg = E("edge", chain_bytes=1024, offered_algorithms=("zstd",))
        self.assertTrue(any("not justified" in f
                            for f in mod.evaluate_endpoint(cfg)))

    def test_exact_length_decompress_passes(self):
        result = mod.simulate_decompress([b"x" * 4096, b"y" * 4096], 8192, 3000)
        self.assertTrue(result.ok)
        self.assertEqual(result.produced, 8192)

    def test_oversize_stream_aborts_mid_stream(self):
        result = mod.simulate_decompress(
            [b"x" * 6000, b"x" * 6000, b"x" * 6000], 8192, 3000)
        self.assertFalse(result.ok)
        self.assertIn("exceeded cap", result.reason)
        # Aborted on the second chunk, not after buffering all three.
        self.assertEqual(result.produced, 12000)

    def test_local_max_caps_below_advertised_length(self):
        result = mod.simulate_decompress(
            [b"x" * 9000], 16384, 3000, max_cert_bytes=8192)
        self.assertFalse(result.ok)
        self.assertIn("cap 8192", result.reason)

    def test_length_mismatch_and_non_shrinking_rejected(self):
        short = mod.simulate_decompress([b"x" * 100], 8192, 3000)
        self.assertFalse(short.ok)
        self.assertIn("!=", short.reason)
        fat = mod.simulate_decompress([b"x" * 8192], 8192, 8192)
        self.assertFalse(fat.ok)
        self.assertIn("not smaller", fat.reason)


if __name__ == "__main__":
    unittest.main()
