#!/usr/bin/env python3
"""Atlas query-as-data record core (#9099).

Pure, host-independent policy for ingesting every query into the
corpus as an embed-attached record: verbatim query text, every
flag/parameter, disclosure context, and the hash + version of
every tool involved (search tool, embedder model revision, corpus
watermark, schema version). Partial provenance is refused, never
archived. Archive growth is modeled, not hand-waved; "forever"
retention requires a recorded decision; deploy/schema versions
come from a monotonic registry an answer can cite.
"""

from __future__ import annotations

SCHEMA = "atlas-query-record/v1"
PROVENANCE_FIELDS = (
    "search_tool_hash",
    "search_tool_version",
    "embedder_model_revision",
    "corpus_watermark",
    "schema_version",
)


class QueryRecordError(ValueError):
    pass


def validate_record(record, registered_schema_versions=None):
    if not isinstance(record, dict):
        raise QueryRecordError("record must be an object")
    if record.get("schema") != SCHEMA:
        raise QueryRecordError(f"schema must be {SCHEMA}")
    if (
        not isinstance(record.get("query_text"), str)
        or not record["query_text"].strip()
    ):
        raise QueryRecordError("verbatim query_text required")
    if not isinstance(record.get("parameters"), dict):
        raise QueryRecordError(
            "parameters object required (every flag/parameter, verbatim)"
        )
    if not record.get("disclosure_context"):
        raise QueryRecordError("disclosure_context required")
    provenance = record.get("provenance")
    if not isinstance(provenance, dict):
        raise QueryRecordError("provenance object required")
    missing = [f for f in PROVENANCE_FIELDS if not provenance.get(f)]
    if missing:
        raise QueryRecordError(f"partial provenance refused; missing {missing}")
    if (
        registered_schema_versions is not None
        and provenance["schema_version"] not in registered_schema_versions
    ):
        raise QueryRecordError(
            f"schema version {provenance['schema_version']!r} not in the registry"
        )
    return {
        "schema": SCHEMA,
        "query_text": record["query_text"],
        "parameters": dict(record["parameters"]),
        "disclosure_context": record["disclosure_context"],
        "provenance": {f: provenance[f] for f in PROVENANCE_FIELDS},
    }


def archive_growth(
    queries_per_day,
    record_bytes,
    result_bytes,
    retention_days=None,
    ceiling_bytes=None,
    forever_decision_recorded=False,
):
    """Model the archive: bytes/day and the retained total. Forever
    is a decision, not a default; a ceiling breach is named."""
    for name, value in (
        ("queries_per_day", queries_per_day),
        ("record_bytes", record_bytes),
        ("result_bytes", result_bytes),
    ):
        if (
            not isinstance(value, (int, float))
            or isinstance(value, bool)
            or value < 0
            or value != value
            or value == float("inf")
        ):
            raise QueryRecordError(f"{name} must be a finite number >= 0")
    per_day = queries_per_day * (record_bytes + result_bytes)
    if retention_days is None:
        if not forever_decision_recorded:
            raise QueryRecordError("forever retention requires a recorded decision")
        return {
            "bytes_per_day": per_day,
            "retained_bytes": None,
            "retention": "forever",
            "bytes_per_year": per_day * 365,
        }
    if retention_days <= 0:
        raise QueryRecordError("retention_days must be positive")
    retained = per_day * retention_days
    out = {
        "bytes_per_day": per_day,
        "retained_bytes": retained,
        "retention_days": retention_days,
    }
    if ceiling_bytes is not None and retained > ceiling_bytes:
        out["ceiling_breach"] = retained - ceiling_bytes
    return out


def register_version(registry, kind, version):
    """Deploy/schema versions are monotonic; re-registering or going
    backwards is refused so an answer's citation stays unambiguous."""
    if kind not in ("deploy", "schema"):
        raise QueryRecordError(f"unknown registry kind {kind!r}")
    if not isinstance(version, int) or isinstance(version, bool) or version <= 0:
        raise QueryRecordError("version must be a positive integer")
    current = registry.get(kind, [])
    if current and version <= current[-1]:
        raise QueryRecordError(f"{kind} version {version} not after {current[-1]}")
    return {**registry, kind: [*current, version]}


def cite_versions(record, deploy_version):
    clean = validate_record(record)
    return {
        "schema_version": clean["provenance"]["schema_version"],
        "deploy_version": deploy_version,
        "embedder_model_revision": clean["provenance"]["embedder_model_revision"],
        "corpus_watermark": clean["provenance"]["corpus_watermark"],
    }


def _self_check():
    rec = {
        "schema": SCHEMA,
        "query_text": "atlas",
        "parameters": {"k": 10},
        "disclosure_context": "owner",
        "provenance": {f: "x" for f in PROVENANCE_FIELDS},
    }
    assert validate_record(rec)["query_text"] == "atlas"
    assert (
        archive_growth(100, 1000, 9000, retention_days=30)["retained_bytes"]
        == 30_000_000
    )
    print("atlas_query_record self-check ok")


if __name__ == "__main__":
    _self_check()
