"""Bounded local Web Annotation adapter; no authority or persistence of its own."""

import json
from urllib.parse import quote

import citation
from shelf import Shelf


CONTEXT = "http://www.w3.org/ns/anno.jsonld"
MAX_ITEMS = 100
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
    raise ValueError("export not implemented")
