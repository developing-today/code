import copy, sys, unittest

sys.path.insert(0, "scripts")
from atlas_mcp_query_authz_guard import check_query, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_query(_good()), [])

    def test_ns(self):
        r = copy.deepcopy(_good())
        r["namespace"] = "other"
        self.assertTrue(check_query(r))

    def test_scope(self):
        r = copy.deepcopy(_good())
        r["caller_scopes"] = []
        self.assertTrue(check_query(r))

    def test_tenant(self):
        r = copy.deepcopy(_good())
        r["tenant"] = None
        self.assertTrue(check_query(r))

    def test_limit(self):
        r = copy.deepcopy(_good())
        r["limit"] = 10000
        self.assertTrue(check_query(r))

    def test_secretflag(self):
        r = copy.deepcopy(_good())
        r["include_secret_rows"] = True
        self.assertTrue(check_query(r))

    def test_secretrow(self):
        r = copy.deepcopy(_good())
        r["results"][0]["secret"] = True
        self.assertTrue(check_query(r))

    def test_crosstenant(self):
        r = copy.deepcopy(_good())
        r["results"][0]["tenant"] = "other"
        self.assertTrue(check_query(r))


if __name__ == "__main__":
    unittest.main()
