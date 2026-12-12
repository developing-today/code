"""Synthetic adapter oracle; command line: no arguments.

Oracle: W3C collection/page/annotation shape, exact local identity round trip,
selector and tag preservation, fresh citation.resolve outcomes, no shelf writes,
and UTF-8/item bounds. Generated identities check injective local IRI mapping.
No browser, ID authority service or cross-host behavior is exercised here.
"""

from copy import deepcopy
import json
from pathlib import Path
import sys
import tempfile
from urllib.parse import unquote

sys.path.insert(0, str(Path(__file__).resolve().parent))
import citation
from shelf import Shelf
import web_annotation as wa


def refused(call):
    try:
        call()
    except ValueError:
        return
    raise AssertionError("expected fail-closed refusal")


def main():
    if len(sys.argv) != 1:
        raise SystemExit("usage: verify_web_annotation.py")
    with tempfile.TemporaryDirectory(prefix="atlas-notes-web-annotation-") as directory:
        shelf = Shelf(Path(directory) / "shelf.json")
        shelf.create_collection("reading", "Reading 🍎")
        reference = {"source_id": "note:a", "revision_id": "rev-1", "provenance_id": "pub:a1"}
        shelf.save_citation("cite:a", reference)
        shelf.add_to_collection("cite:a", "reading")
        for tag in ("field notes", "reviewed", "café 🍎"):
            shelf.add_tag("cite:a", tag)
        document = {
            "source": {"source_id": "note:a", "revision_id": "rev-1"},
            "provenance_id": "pub:a1", "current": True,
            "text": "A safe passage from the orchard.",
        }
        selector = {"type": "TextQuoteSelector", "exact": "passage", "prefix": "safe "}
        record = citation.create(document, selector)
        snapshot = shelf._read()
        before = shelf.path.read_bytes()
        originals = deepcopy((snapshot, record, document))

        def export(*, state=snapshot, records=None, documents=None, **limits):
            return wa.export_collection(
                state, "reading", {"cite:a": record} if records is None else records,
                [document] if documents is None else documents,
                namespace="notebook:practice", **limits,
            )

        encoded = export()
        collection = json.loads(encoded)
        assert collection["@context"] == wa.CONTEXT
        assert collection["type"] == "AnnotationCollection"
        assert collection["label"] == "Reading 🍎" and collection["total"] == 1
        assert "items" not in collection
        page = collection["first"]
        assert page["type"] == "AnnotationPage" and page["partOf"] == collection["id"]
        annotation, = page["items"]
        assert annotation["type"] == "Annotation"
        assert annotation["id"] == wa.local_iri("notebook:practice", "citation", "cite:a")
        assert annotation["target"] == {
            "type": "SpecificResource",
            "source": wa.local_iri("notebook:practice", "publication", "note:a", "rev-1", "pub:a1"),
            "selector": selector,
        }
        assert annotation["body"] == [
            {"type": "TextualBody", "purpose": "tagging", "value": tag}
            for tag in sorted(snapshot["tags"])
        ]
        assert encoded == export(max_bytes=len(encoded.encode("utf-8")), max_items=1)
        refused(lambda: export(max_bytes=len(encoded.encode("utf-8")) - 1))
        refused(lambda: export(max_bytes=len(encoded)))  # Unicode byte, not character bound.
        for key, cap in (("max_items", wa.MAX_ITEMS), ("max_bytes", wa.MAX_BYTES)):
            for value in (0, -1, True, 1.5, cap + 1):
                refused(lambda key=key, value=value: export(**{key: value}))
        refused(lambda: export(records={}))
        refused(lambda: export(records={"cite:a": citation.resolve([document], record)}))
        # A prior successful result is irrelevant once current authority supplies no document.
        assert citation.resolve([document], record)["kind"] == "matched"
        refused(lambda: export(documents=[]))
        for change in ({"current": False}, {"provenance_id": "pub:other"}, {"text": "changed"}):
            refused(lambda change=change: export(documents=[{**document, **change}]))
        refused(lambda: export(documents=[document, document]))
        for key in reference:
            changed = deepcopy(snapshot)
            changed["citations"]["cite:a"][key] += "-false"
            refused(lambda changed=changed: export(state=changed))
        changed = deepcopy(snapshot)
        del changed["citations"]["cite:a"]["provenance_id"]
        refused(lambda: export(state=changed))
        for text, exact in (("passage passage", "passage"), ("nothing", "passage")):
            doc = {**document, "text": text}
            rec = citation.create(doc, {"type": "TextQuoteSelector", "exact": exact})
            refused(lambda doc=doc, rec=rec: export(records={"cite:a": rec}, documents=[doc]))
        two = deepcopy(snapshot)
        two["citations"]["cite:b"] = dict(reference)
        two["memberships"].append(["cite:b", "reading"])
        refused(lambda: export(state=two, records={"cite:a": record, "cite:b": record}, max_items=1))
        # Behavioral boundary oracle: all 100 members survive export, but the
        # 101st refuses the entire collection rather than truncating it.
        many = deepcopy(snapshot)
        many["citations"] = {
            f"cite:{index:03d}": dict(reference) for index in range(wa.MAX_ITEMS)
        }
        many["memberships"] = [[saved, "reading"] for saved in many["citations"]]
        many["tags"] = {}
        many_records = {saved: record for saved in many["citations"]}
        full_page = json.loads(export(state=many, records=many_records))
        assert full_page["total"] == wa.MAX_ITEMS
        assert {item["id"] for item in full_page["first"]["items"]} == {
            wa.local_iri("notebook:practice", "citation", saved) for saved in many_records
        }
        many["citations"]["cite:overflow"] = dict(reference)
        many["memberships"].append(["cite:overflow", "reading"])
        many_records["cite:overflow"] = record
        refused(lambda: export(state=many, records=many_records))
        # Tag bodies count per annotation, not just distinct tag names. Neither
        # member individually exceeds the cap in this distributed fixture.
        distributed = deepcopy(two)
        distributed["tags"] = {
            f"shared-tag-{index:04d}": ["cite:a", "cite:b"]
            for index in range(wa.MAX_TAGS // 2)
        }
        two_records = {"cite:a": record, "cite:b": record}
        distributed_page = json.loads(export(state=distributed, records=two_records))
        assert [len(item["body"]) for item in distributed_page["first"]["items"]] == [500, 500]
        distributed["tags"]["one-extra"] = ["cite:b"]
        refused(lambda: export(state=distributed, records=two_records))
        # The cap applies across the entire collection and is checked before
        # building tag-body objects. The inclusive boundary remains exportable.
        tagged = deepcopy(snapshot)
        for index in range(wa.MAX_TAGS - 3):
            tagged["tags"][f"bounded-tag-{index:04d}"] = ["cite:a"]
        at_tag_limit = json.loads(export(state=tagged))
        assert len(at_tag_limit["first"]["items"][0]["body"]) == wa.MAX_TAGS
        tagged["tags"][f"bounded-tag-{wa.MAX_TAGS:04d}"] = ["cite:a"]
        refused(lambda: export(state=tagged))

        empty = deepcopy(snapshot)
        empty["memberships"] = []
        assert json.loads(export(state=empty))["first"]["items"] == []
        assert shelf.path.read_bytes() == before
        assert (snapshot, record, document) == originals
        assert "passage" not in before.decode("utf-8")

    # Property oracle: independently encoded identity components are reversible
    # and distinct, including delimiter-looking, Unicode and normalization pairs.
    identities = ["a", "a:b", "a%3Ab", "a/b", "a?b", "🍎", "é", "e\u0301"]
    iris = set()
    for source in identities:
        for revision in identities:
            iri = wa.local_iri("scope", "publication", source, revision, "pub")
            assert [unquote(part) for part in iri.split(":")[3:]] == [
                "scope", "publication", source, revision, "pub",
            ]
            assert iri not in iris
            iris.add(iri)
    assert wa.local_iri("other", "citation", "a") != wa.local_iri("scope", "citation", "a")
    print("atlas notes Web Annotation adapter oracle: passed")


if __name__ == "__main__":
    main()
