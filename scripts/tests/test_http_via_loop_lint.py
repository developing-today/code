import os, sys, unittest
sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from http_via_loop_lint import evaluate, parse_via

def codes(*a, **kw): return {f["code"] for f in evaluate(*a, **kw)}

class T(unittest.TestCase):
    def test_clean_append(self):
        self.assertEqual(evaluate(["1.1 edge-a"], "gw-7",
                                  received_protocol="1.1",
                                  appended="1.1 gw-7"), [])
    def test_parse_preserves_order_and_comments(self):
        entries, bad = parse_via(
            ["1.1 a (Apache/2.4), HTTP/1.0 b", "x c"])
        self.assertEqual([e["by"] for e in entries], ["a", "b"])
        self.assertEqual(bad, ["x c"])  # not a protocol version
    def test_own_pseudonym_loop(self):
        self.assertEqual(codes(["1.1 gw-7"], "gw-7"),
                         {"via-loop-own-pseudonym"})
    def test_duplicate_hop_loop(self):
        self.assertIn("via-loop-duplicate-hop",
                      codes(["1.1 a, 1.1 b, 1.1 a"], "gw-7"))
    def test_internal_host_leak_at_boundary(self):
        self.assertEqual(
            codes(["1.1 api.internal"], "gw-7", crosses_boundary=True),
            {"via-internal-host-leak"})
        self.assertEqual(
            evaluate(["1.1 api.internal"], "gw-7"), [])
    def test_private_ip_and_comment_leak(self):
        got = codes(["1.1 10.0.0.5 (db.local)"], "gw-7",
                    crosses_boundary=True)
        self.assertEqual(got, {"via-internal-host-leak",
                               "via-comment-host-leak"})
    def test_not_appended(self):
        self.assertEqual(codes([], "gw-7", received_protocol="2"),
                         {"via-not-appended"})
    def test_appended_protocol_and_pseudonym(self):
        self.assertEqual(
            codes([], "gw-7", received_protocol="2", appended="1.1 gw-7"),
            {"via-appended-protocol-mismatch"})
        self.assertEqual(
            codes([], "gw-7", received_protocol="2",
                  appended="2 realhost.internal"),
            {"via-appended-not-pseudonym"})

if __name__ == "__main__": unittest.main()
