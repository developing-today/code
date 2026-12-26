#!/usr/bin/env python3
"""Atlas MCP query surface over unified index (mcpx namespace) (#8625). Bounded guard slice, Lane KW."""


def audit(s):
    f = []
    if s.get("namespace") != "mcpx":
        f.append("query surface not in mcpx namespace")
    if not s.get("auth_required"):
        f.append("MCP query surface without auth")
    if s.get("write_tools_exposed"):
        f.append("write tools exposed on query surface")
    if not s.get("result_limit") or s.get("result_limit", 0) > 200:
        f.append("result limit missing or >200")
    if s.get("secret_chunks_returned"):
        f.append("secret-bearing chunks returned")
    if not s.get("provenance_in_results"):
        f.append("results without provenance")
    if s.get("index_stale_s", 0) > 3600 and not s.get("staleness_labelled"):
        f.append("stale index unlabelled")
    if s.get("negative_tests_passed") is not True:
        f.append("negative auth tests not passed")
    return f


def self_check():
    ok = {
        "namespace": "mcpx",
        "auth_required": True,
        "result_limit": 50,
        "provenance_in_results": True,
        "negative_tests_passed": True,
    }
    assert audit(ok) == []
    assert any("namespace" in x for x in audit(dict(ok, namespace="x")))
    assert any("without auth" in x for x in audit(dict(ok, auth_required=False)))
    assert any("write tools" in x for x in audit(dict(ok, write_tools_exposed=True)))
    assert any("result limit" in x for x in audit(dict(ok, result_limit=201)))
    assert any(
        "secret-bearing" in x for x in audit(dict(ok, secret_chunks_returned=True))
    )
    assert any("provenance" in x for x in audit(dict(ok, provenance_in_results=False)))
    assert any("negative" in x for x in audit(dict(ok, negative_tests_passed=False)))
    return True


if __name__ == "__main__":
    self_check()
    print("atlas_mcp_query_surface_guard self-check OK")
