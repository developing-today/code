"""Portable selectors for a single permitted Atlas Notes publication."""

import hashlib
import re
import unicodedata


FORMAT = "id.atlas-quote.v1"
SELECTOR = "TextQuoteSelector"


def _text(value):
    if not isinstance(value, str) or not 0 < len(value.encode("utf-8")) <= 1024:
        raise ValueError("expected bounded nonempty text")
    return unicodedata.normalize("NFC", value)


def _selector(fields):
    if (not isinstance(fields, dict) or fields.get("type") != SELECTOR
            or "exact" not in fields or fields.keys() - {"type", "exact", "prefix", "suffix"}):
        raise ValueError("invalid quotation selector")
    return {key: _text(value) for key, value in fields.items()}


def _digest(document):
    return hashlib.sha256(document["text"].encode("utf-8")).hexdigest()


def create(opened, fields):
    """The caller has just checked the receipt and reopened this revision."""
    return {
        "format": FORMAT,
        "source": opened["source"],
        "provenance_id": opened["provenance_id"],
        "sha256": _digest(opened),
        "selector": _selector(fields),
    }


def _locate(text, selector):
    text = unicodedata.normalize("NFC", text)
    exact = selector["exact"]
    prefix = selector.get("prefix", "")
    suffix = selector.get("suffix", "")
    match = None
    start = text.find(exact)
    while start != -1:
        end = start + len(exact)
        if text.endswith(prefix, 0, start) and text.startswith(suffix, end):
            if match is not None:
                return {"kind": "ambiguous"}
            match = {"kind": "matched", "start": start, "end": end, "text": text[start:end]}
        # Overlapping occurrences also count.
        start = text.find(exact, start + 1)
    return match or {"kind": "missing"}


def resolve(documents, record):
    """Only pass documents filtered through the current session and grants."""
    if (not isinstance(record, dict)
            or set(record) != {"format", "source", "provenance_id", "sha256", "selector"}
            or record["format"] != FORMAT or not isinstance(record["source"], dict)
            or set(record["source"]) != {"source_id", "revision_id"}
            or not isinstance(record["sha256"], str)
            or not re.fullmatch("[0-9a-f]{64}", record["sha256"])):
        raise ValueError("invalid citation")
    for value in (*record["source"].values(), record["provenance_id"]):
        _text(value)  # Validate only. Identity comparison uses unmodified strings.
    selector = _selector(record["selector"])
    found = [doc for doc in documents if doc["source"] == record["source"] and doc["current"]]
    if (len(found) != 1 or found[0]["provenance_id"] != record["provenance_id"]
            or _digest(found[0]) != record["sha256"]):
        return {"kind": "unavailable"}
    result = _locate(found[0]["text"], selector)
    if result["kind"] == "matched":
        result["citation"] = {**record, "selector": selector}
    return result
