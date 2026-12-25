import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from remote_proof_v2_binding import (
    BindingError,
    binding_digest,
    canonical_request,
    extract_proof_header,
    replay_key,
    scope_for_path,
    verify,
)


def proof_for(
    method="POST",
    path="/v1/runs",
    query="",
    host="h.example",
    body=b"{}",
    scope="runs",
    version=2,
):
    canon = canonical_request(method, path, query, host, body)
    return {
        "version": version,
        "scope": scope,
        "issued_at": 100,
        "expires_at": 200,
        "digest": binding_digest(canon),
    }


class T(unittest.TestCase):
    def test_exact_request_verifies(self):
        p = proof_for(query="b=2&a=1")
        out = verify(p, "POST", "/v1/runs", "a=1&b=2", "H.example", b"{}", 150)
        self.assertEqual(out["scope"], "runs")

    def test_different_body_refused(self):
        with self.assertRaises(BindingError):
            verify(proof_for(), "POST", "/v1/runs", "", "h.example", b'{"x":1}', 150)

    def test_different_method_and_host_refused(self):
        p = proof_for()
        with self.assertRaises(BindingError):
            verify(p, "GET", "/v1/runs", "", "h.example", b"{}", 150)
        with self.assertRaises(BindingError):
            verify(p, "POST", "/v1/runs", "", "evil.example", b"{}", 150)

    def test_v1_proof_no_downgrade(self):
        with self.assertRaises(BindingError):
            verify(
                proof_for(version=1), "POST", "/v1/runs", "", "h.example", b"{}", 150
            )

    def test_scope_separation_before_binding(self):
        p = proof_for(path="/v1/sessions/abc", scope="runs")
        with self.assertRaises(BindingError):
            verify(p, "POST", "/v1/sessions/abc", "", "h.example", b"{}", 150)
        self.assertEqual(scope_for_path("/v1/sessions/x"), "sessions")
        self.assertIsNone(scope_for_path("/v1/other"))

    def test_window_and_ttl_clamp(self):
        p = proof_for()
        p["expires_at"] = 100 + 3601
        with self.assertRaises(BindingError):
            verify(p, "POST", "/v1/runs", "", "h.example", b"{}", 150)
        p = proof_for()
        with self.assertRaises(BindingError):
            verify(p, "POST", "/v1/runs", "", "h.example", b"{}", 200)

    def test_duplicate_header_refused(self):
        self.assertEqual(extract_proof_header([("X-Id-Remote-Proof", "abc")]), "abc")
        with self.assertRaises(BindingError):
            extract_proof_header(
                [("x-id-remote-proof", "a"), ("X-Id-Remote-Proof", "b")]
            )
        with self.assertRaises(BindingError):
            extract_proof_header([])

    def test_ambiguous_request_and_replay_key(self):
        with self.assertRaises(BindingError):
            canonical_request("POST", "v1/runs", "", "h", b"")
        with self.assertRaises(BindingError):
            canonical_request("POST", "/v1/runs", "", "https://h", b"")
        self.assertNotEqual(replay_key("p1", "d1"), replay_key("p1", "d2"))


if __name__ == "__main__":
    unittest.main()
