"""Bounded local Web Annotation adapter; no authority or persistence of its own."""

from copy import deepcopy
import json
from urllib.parse import quote, unquote

import citation
from shelf import Shelf


CONTEXT = "http://www.w3.org/ns/anno.jsonld"
MAX_ITEMS = 100
MAX_TAGS = 1000
MAX_BYTES = 1024 * 1024


def local_iri(namespace, kind, *identifiers):
    """Map exact local IDs to IRIs, scoped to the caller's stable notebook ID.

    Components are UTF-8 percent-encoded independently (no normalization).
    These URNs identify local resources; they are not public retrieval URLs.
    """
    if kind not in {"collection", "citation", "publication"}:
        raise ValueError("unknown local resource kind")
    for value in (namespace, *identifiers):
        Shelf._name(value)
    return "urn:atlas-notes:local:" + ":".join(
        quote(value, safe="") for value in (namespace, kind, *identifiers)
    )


def export_collection(snapshot, collection_id, records, documents, *, namespace,
                      max_items=MAX_ITEMS, max_bytes=MAX_BYTES):
    """Export a validated Shelf._read() snapshot using ORIGINAL citation records.

    The caller must freshly obtain documents filtered by current reader/session
    authority immediately before this call. Prior resolution results are not
    accepted. This pure adapter cannot authenticate the caller or recall copies.
    Missing provenance, identity mismatch, or any non-matched resolution refuses
    the entire export. No source excerpts are written back to the shelf.
    """
    for value, ceiling in ((max_items, MAX_ITEMS), (max_bytes, MAX_BYTES)):
        if type(value) is not int or not 1 <= value <= ceiling:
            raise ValueError("invalid export limit")
    Shelf._name(collection_id)
    collection_iri = local_iri(namespace, "collection", collection_id)
    if collection_id not in snapshot["collections"]:
        raise ValueError("unknown collection")
    ids = sorted(saved for saved, collection in snapshot["memberships"]
                 if collection == collection_id)
    if len(ids) > max_items:
        raise ValueError("collection exceeds item limit")
    # Count incrementally before constructing any annotation/tag body objects.
    # Shelf snapshots may be caller-supplied and can have arbitrarily many tags.
    tag_count = 0
    member_ids = set(ids)
    for assigned in snapshot["tags"].values():
        tag_count += sum(saved in member_ids for saved in assigned)
        if tag_count > MAX_TAGS:
            raise ValueError("collection exceeds total tag limit")
    # Materialize once so all records see the same current authority snapshot.
    documents = tuple(documents)
    items = []
    for saved in ids:
        reference = snapshot["citations"][saved]
        Shelf._reference(reference)
        record = records.get(saved)
        if (not isinstance(record, dict) or "provenance_id" not in reference
                or record.get("source") != {
                    "source_id": reference["source_id"],
                    "revision_id": reference["revision_id"],
                }
                or record.get("provenance_id") != reference["provenance_id"]):
            raise ValueError("citation does not match shelf reference")
        resolved = citation.resolve(documents, record)
        if resolved["kind"] != "matched":
            raise ValueError("citation is not currently available and unique")
        target_iri = local_iri(namespace, "publication", reference["source_id"],
                               reference["revision_id"], reference["provenance_id"])
        tags = sorted(tag for tag, assigned in snapshot["tags"].items() if saved in assigned)
        items.append({
            "id": local_iri(namespace, "citation", saved),
            "type": "Annotation",
            "body": [{"type": "TextualBody", "purpose": "tagging", "value": tag}
                     for tag in tags],
            "target": {"type": "SpecificResource", "source": target_iri,
                       "selector": resolved["citation"]["selector"]},
        })
    collection = {
        "@context": CONTEXT, "id": collection_iri, "type": "AnnotationCollection",
        "label": snapshot["collections"][collection_id]["name"], "total": len(items),
        "first": {"id": collection_iri + ":page:1", "type": "AnnotationPage",
                  "partOf": collection_iri, "items": items},
    }
    chunks = []
    size = 0
    encoder = json.JSONEncoder(ensure_ascii=False, sort_keys=True, separators=(",", ":"),
                               allow_nan=False)
    for chunk in encoder.iterencode(collection):
        size += len(chunk.encode("utf-8"))
        if size > max_bytes:
            raise ValueError("collection exceeds UTF-8 byte limit")
        chunks.append(chunk)
    return "".join(chunks)


def _unique_keys(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate JSON object key")
        result[key] = value
    return result


def _reject_constant(value):
    raise ValueError("non-finite JSON constant")


def _local_id(iri, namespace, kind):
    """Decode only the canonical, single-ID IRIs emitted by this adapter."""
    if not isinstance(iri, str):
        raise ValueError("invalid local identity")
    parts = iri.split(":")
    if len(parts) != 6 or parts[:3] != ["urn", "atlas-notes", "local"]:
        raise ValueError("invalid local identity")
    try:
        scope, resource, identifier = [unquote(part, errors="strict") for part in parts[3:]]
    except UnicodeError as exc:
        raise ValueError("invalid local identity encoding") from exc
    if (scope != namespace or resource != kind
            or local_iri(scope, kind, identifier) != iri):
        raise ValueError("foreign or noncanonical local identity")
    return identifier


def import_collection(encoded, records, documents, *, namespace,
                      max_items=MAX_ITEMS, max_bytes=MAX_BYTES):
    """Return (new reference-only snapshot, copied original citation records).

    Accept ONLY this adapter's bounded single-page export subset, not arbitrary
    JSON-LD. The export omits the original digest, so original records are an
    explicit separate input, never reconstructed from imported text. The caller
    must freshly acquire permission-filtered documents as for export_collection.
    This pure function writes nothing, fetches nothing, grants nothing, and does
    not merge into an existing shelf. Quote selectors remain in ephemeral records
    and exchange JSON, never in the reference-only snapshot.
    """
    for value, ceiling in ((max_items, MAX_ITEMS), (max_bytes, MAX_BYTES)):
        if type(value) is not int or not 1 <= value <= ceiling:
            raise ValueError("invalid import limit")
    Shelf._name(namespace)
    if not isinstance(encoded, str):
        raise ValueError("expected UTF-8 JSON text")
    try:
        if len(encoded.encode("utf-8")) > max_bytes:
            raise ValueError("collection exceeds UTF-8 byte limit")
        collection = json.loads(encoded, object_pairs_hook=_unique_keys,
                                parse_constant=_reject_constant)
    except (UnicodeError, RecursionError) as exc:
        raise ValueError("invalid or excessively nested JSON") from exc
    if (not isinstance(collection, dict) or not isinstance(collection.get("first"), dict)
            or type(collection.get("total")) is not int):
        raise ValueError("invalid collection/page")
    collection_id = _local_id(collection.get("id"), namespace, "collection")
    label = Shelf._name(collection.get("label"))
    items = collection["first"].get("items")
    if not isinstance(items, list) or len(items) > max_items:
        raise ValueError("invalid or oversized annotation page")
    if not isinstance(records, dict):
        raise ValueError("expected original citation records")
    state = {"version": Shelf.VERSION,
             "collections": {collection_id: {"name": label}},
             "citations": {}, "memberships": [], "tags": {}}
    selected = {}
    tag_count = 0
    for item in items:
        if not isinstance(item, dict) or not isinstance(item.get("body"), list):
            raise ValueError("invalid annotation")
        saved = _local_id(item.get("id"), namespace, "citation")
        if saved in selected:
            raise ValueError("duplicate citation identity")
        record = records.get(saved)
        if (not isinstance(record, dict) or not isinstance(record.get("source"), dict)
                or set(record["source"]) != {"source_id", "revision_id"}
                or "provenance_id" not in record):
            raise ValueError("missing original citation record")
        reference = Shelf._reference({**record["source"],
                                      "provenance_id": record["provenance_id"]})
        state["citations"][saved] = reference
        state["memberships"].append([saved, collection_id])
        selected[saved] = deepcopy(record)
        tag_count += len(item["body"])
        if tag_count > MAX_TAGS:
            raise ValueError("collection exceeds total tag limit")
        seen_tags = set()
        for body in item["body"]:
            if not isinstance(body, dict):
                raise ValueError("invalid tag body")
            tag = Shelf._name(body.get("value"))
            if tag in seen_tags:
                raise ValueError("duplicate tag body")
            seen_tags.add(tag)
            state["tags"].setdefault(tag, []).append(saved)
    state["memberships"].sort()
    for assigned in state["tags"].values():
        assigned.sort()
    # Reuse the existing resolver and complete export mapping as the schema
    # oracle: all types, targets, selectors, page links and fields must match.
    # Comparing JSON text also distinguishes true from 1 and rejects NaN.
    canonical = export_collection(state, collection_id, selected, documents,
                                  namespace=namespace, max_items=max_items,
                                  max_bytes=max_bytes)
    supplied = json.dumps(collection, ensure_ascii=False, sort_keys=True,
                          separators=(",", ":"), allow_nan=False)
    if canonical != supplied:
        raise ValueError("unsupported or mismatched annotation collection")
    return state, selected
