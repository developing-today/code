"""RFC 9110 trailer-field merging tests (#25654)."""

import importlib.util
import sys
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "http_trailer_fields.py"
spec = importlib.util.spec_from_file_location("http_trailer_fields", SCRIPT)
mod = importlib.util.module_from_spec(spec)
sys.modules[spec.name] = mod
spec.loader.exec_module(mod)


class TrailerFieldsTest(unittest.TestCase):
    def test_allowed_trailer_merges(self):
        result = mod.merge_trailers({}, [("grpc-status", "0")])
        self.assertEqual(result.headers, {"grpc-status": ["0"]})
        self.assertEqual(result.merged, ["grpc-status"])

    def test_framing_trailers_rejected(self):
        result = mod.merge_trailers(
            {"content-length": ["5"]},
            [("Content-Length", "999"), ("Transfer-Encoding", "chunked")],
        )
        self.assertEqual(result.headers["content-length"], ["5"])
        self.assertEqual(result.rejected, ["content-length", "transfer-encoding"])

    def test_auth_and_cookie_trailers_rejected(self):
        result = mod.merge_trailers(
            {},
            [
                ("Authorization", "Bearer x"),
                ("Set-Cookie", "a=b"),
                ("Host", "evil.example"),
            ],
        )
        self.assertEqual(result.headers, {})
        self.assertEqual(len(result.rejected), 3)

    def test_cache_control_and_vary_rejected(self):
        result = mod.merge_trailers(
            {}, [("Cache-Control", "no-store"), ("Vary", "Accept")]
        )
        self.assertEqual(result.rejected, ["cache-control", "vary"])

    def test_undeclared_trailer_rejected(self):
        result = mod.merge_trailers(
            {}, [("x-checksum", "abc")], declared=["grpc-status"]
        )
        self.assertEqual(result.rejected, ["x-checksum"])

    def test_case_insensitive_names(self):
        result = mod.merge_trailers({}, [("AUTHORIZATION", "Bearer x")])
        self.assertEqual(result.rejected, ["authorization"])

    def test_te_trailers_preserved(self):
        self.assertEqual(
            mod.preserve_te_trailers({"TE": ["gzip, trailers"]}), {"te": ["trailers"]}
        )

    def test_te_without_trailers_dropped(self):
        self.assertEqual(mod.preserve_te_trailers({"TE": ["gzip"]}), {})


if __name__ == "__main__":
    unittest.main()
