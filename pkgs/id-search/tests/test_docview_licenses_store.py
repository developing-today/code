import sys

sys.path.insert(0, "src")
from id_search.licenses import *
from id_search.docview import *
from id_search.classify_store import *


def test_license_sidebar():
    e = AND(lic("x"), OR(lic("y"), lic("z")))
    assert render(e) == "x AND (y OR z)"
    assert sidebar(e) == "• x\n• y, z"


def test_blueoak_root_not_excluded():
    root = OR(lic("Apache-2.0"), lic("MIT"))
    rules = [LicenseRule("apps/foo/**", lic("BlueOak-1.0.0"), "apps/foo/LICENSE.BOML")]
    s = structured("apps/foo/main.roc", rules, root)
    assert s["expr"] == "BlueOak-1.0.0 AND (Apache-2.0 OR MIT)" and s["root_inherited"]
    rules[0].note = "only this license applies"
    assert structured("apps/foo/main.roc", rules, root)["expr"] == "BlueOak-1.0.0"


def test_nuance_bitmaps():
    rules = [LicenseRule("**/*.png", lic("CC-BY-SA-4.0"), "README", kind="nuance")]
    e, _ = resolve("a/b.png", rules, lic("MIT"))
    assert render(e) == "MIT AND CC-BY-SA-4.0"


def test_findings_headers():
    f = collect_findings(
        {
            "LICENSE.MIT": "MIT License",
            "src/a.py": "# SPDX-License-Identifier: Apache-2.0",
        }
    )
    assert {x.where for x in f} == {"license-file", "header"}


def test_docview():
    r = parse("/doc/developing-today/code/main/abc1234/docs/a.md")
    assert r.permalink.endswith("/main/abc1234/docs/a.md") and r.dynamic_main.endswith(
        "/main/docs/a.md"
    )
    assert resolve_relative(r, "b.md").endswith("/docs/b.md")
    v = view_model(r, "[x](b.md)")
    assert v["default_view"] == "render" and "compare/main" in v["github_diff_main"]
    d = dir_view("o/r", "main", "docs", ["docs/README.md", "docs/a.md"], sha="abc1234")
    assert d["readme"] and d["entries"][0] == "docs/README.md"
    assert atlas_public_filter({"sensitivity": "public"}) and not atlas_public_filter(
        {"sensitivity": "private"}
    )


def test_store_dedup_merge_reuse():
    s = Store()
    v1, new1 = s.put("a.txt", b"hello world " * 20, summary="s")
    v2, new2 = s.put("b.txt", b"hello world " * 20)
    assert new1 and not new2 and v1 is v2 and len(s.graph_edges()) == 2
    s.move("a.txt", "c.txt")
    assert "c.txt" in s.paths
    plan = s.plan_update("b.txt", b"hello world " * 20, b"hello world " * 20 + b"x")
    assert plan["action"] == "reuse" and plan["stale"]
    base = Version("h", props={"a": 1}, classification={"topic": "x"})
    a = Version("h", props={"a": 1, "b": 2})
    b = Version("h", props={"a": 1, "c": 3})
    m, conf = s.merge(base, a, b)
    assert not conf and m.props == {"a": 1, "b": 2, "c": 3}
    a2 = Version("h", props={"a": 9})
    b2 = Version("h", props={"a": 8})
    m, conf = s.merge(base, a2, b2)
    assert m is None and conf == ["a"]
    assert s.resolve_conflict(conf) == "reclassify"
    assert s.storage_plan(10**7)["bytes"] == "r2"


def test_outbox():
    s = Store()
    s.file_finding({"path": "x"})
    assert len(s.validation_pass(lambda f: True)) == 1 and not s.outbox
