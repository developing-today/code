import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import rest_list_contract as rc  # noqa: E402

SECRET = b"lane-dy-test-secret"
ROWS = [{"key": (i,), "id": i} for i in range(5)]


class RestListContractTest(unittest.TestCase):
    def test_pagination_walks_all_rows_once(self):
        seen, cursor = [], None
        while True:
            page, cursor, more = rc.paginate(
                ROWS, "id", {}, SECRET, cursor=cursor, limit=2)
            seen.extend(r["id"] for r in page)
            if not more:
                break
        self.assertEqual(seen, [0, 1, 2, 3, 4])
        self.assertIsNone(cursor)

    def test_tampered_cursor_rejected(self):
        cursor = rc.encode_cursor((1,), "id", {}, SECRET)
        body, sig = cursor.split(".")
        with self.assertRaises(rc.CursorError):
            rc.decode_cursor(body + "." + sig[::-1], "id", {}, SECRET)
        with self.assertRaises(rc.CursorError):
            rc.decode_cursor("not-a-cursor", "id", {}, SECRET)

    def test_cursor_bound_to_query_fingerprint(self):
        cursor = rc.encode_cursor((1,), "id", {"tag": "a"}, SECRET)
        self.assertEqual(
            rc.decode_cursor(cursor, "id", {"tag": "a"}, SECRET), (1,))
        with self.assertRaises(rc.CursorError):
            rc.decode_cursor(cursor, "id", {"tag": "b"}, SECRET)
        with self.assertRaises(rc.CursorError):
            rc.decode_cursor(cursor, "name", {"tag": "a"}, SECRET)

    def test_limit_bounds(self):
        page, _, more = rc.paginate(ROWS, "id", {}, SECRET, limit=999)
        self.assertEqual(len(page), 5)
        self.assertFalse(more)
        with self.assertRaises(rc.CursorError):
            rc.paginate(ROWS, "id", {}, SECRET, limit=0)

    def test_link_header(self):
        header = rc.link_header("/api/files?tag=a", next_cursor="x.y",
                                prev_cursor="p.q")
        self.assertIn('</api/files?tag=a&cursor=x.y>; rel="next"', header)
        self.assertIn('rel="prev"', header)
        self.assertEqual(rc.link_header("/api/files"), "")

    def test_accept_negotiation_q_and_specificity(self):
        available = ["application/json", "text/html"]
        self.assertEqual(rc.negotiate_accept(
            "text/html, application/json;q=0.9", available), "text/html")
        self.assertEqual(rc.negotiate_accept(
            "application/*;q=0.5, text/html;q=0.5", available), "text/html")
        self.assertEqual(rc.negotiate_accept("", available),
                         "application/json")
        self.assertEqual(rc.negotiate_accept("*/*", available),
                         "application/json")

    def test_accept_q_zero_excludes(self):
        available = ["application/json", "text/html"]
        self.assertEqual(rc.negotiate_accept(
            "*/*, text/html;q=0", available), "application/json")
        self.assertIsNone(rc.negotiate_accept(
            "image/png", available))
        self.assertIsNone(rc.negotiate_accept(
            "application/json;q=0, text/html;q=0", available))


if __name__ == "__main__":
    unittest.main()
