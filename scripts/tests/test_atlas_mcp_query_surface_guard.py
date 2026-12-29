import importlib.util, pathlib, unittest

spec = importlib.util.spec_from_file_location(
    "atlas_mcp_query_surface_guard",
    pathlib.Path(__file__).parent.parent.joinpath("atlas_mcp_query_surface_guard.py"),
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)


class T(unittest.TestCase):
    def test_0(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert m.audit(ok) == []

    def test_1(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert any("namespace" in x for x in m.audit(dict(ok, namespace="x")))

    def test_2(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert any("without auth" in x for x in m.audit(dict(ok, auth_required=False)))

    def test_3(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert any(
            "write tools" in x for x in m.audit(dict(ok, write_tools_exposed=True))
        )

    def test_4(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert any("result limit" in x for x in m.audit(dict(ok, result_limit=201)))

    def test_5(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert any(
            "secret-bearing" in x
            for x in m.audit(dict(ok, secret_chunks_returned=True))
        )

    def test_6(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert any(
            "provenance" in x for x in m.audit(dict(ok, provenance_in_results=False))
        )

    def test_7(self):
        ok = {
            "namespace": "mcpx",
            "auth_required": True,
            "result_limit": 50,
            "provenance_in_results": True,
            "negative_tests_passed": True,
        }
        assert any(
            "negative" in x for x in m.audit(dict(ok, negative_tests_passed=False))
        )


if __name__ == "__main__":
    unittest.main()
