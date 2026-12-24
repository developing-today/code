#!/usr/bin/env python3
"""Five-stage deprecation lifecycle with RFC 9745/8594 signals (#22041).

Pure-core slice of IDEA-0650/IDEA-0633: experimental -> stable ->
deprecated(sunset, replacement) -> frozen-compat-shim -> retired (security
flaws only). Validates lifecycle records and transitions, derives the
effective stage at a date, renders Deprecation (RFC 9745) and Sunset
(RFC 8594) header values, and lists due reflection checkpoints
(3m/1y/2y/5y). Doctor lints and shim wiring are the umbrella's remainder.
"""

from __future__ import annotations

import datetime
import email.utils

STAGES = ("experimental", "stable", "deprecated", "frozen-compat-shim",
          "retired")
REFLECTION_DAYS = (90, 365, 730, 1825)


def _stage_index(stage):
    if stage not in STAGES:
        raise ValueError(f"unknown lifecycle stage: {stage!r}")
    return STAGES.index(stage)


def _parse_date(value, field, errors):
    if value is None:
        return None
    try:
        return datetime.date.fromisoformat(value)
    except (TypeError, ValueError):
        errors.append(f"{field} must be an ISO date")
        return None


def validate_record(record):
    """Return a list of validation errors (empty means valid)."""
    if not isinstance(record, dict):
        return ["record must be a mapping"]
    errors = []
    stage = record.get("stage")
    if stage not in STAGES:
        errors.append(f"stage must be one of {STAGES}")
        stage = None
    deprecated_since = _parse_date(
        record.get("deprecated_since"), "deprecated_since", errors)
    sunset = _parse_date(record.get("sunset"), "sunset", errors)
    if stage is not None and _stage_index(stage) >= _stage_index("deprecated"):
        if deprecated_since is None and "deprecated_since" not in str(errors):
            errors.append("deprecated stages require deprecated_since")
        if sunset is None and "sunset" not in str(errors):
            errors.append("deprecated stages require a sunset date")
        if not str(record.get("replacement") or "").strip():
            errors.append("deprecated stages require a replacement")
    if deprecated_since and sunset and sunset <= deprecated_since:
        errors.append("sunset must be after deprecated_since")
    if stage == "frozen-compat-shim" and not str(
            record.get("shim_id") or "").strip():
        errors.append("frozen-compat-shim requires a shim_id")
    if stage == "retired" and record.get("security_flaw") is not True:
        errors.append("retired is reserved for security flaws")
    return errors


def validate_transition(old_stage, new_stage, security_flaw=False):
    """Forward-only transitions; retired needs a security flaw."""
    if _stage_index(new_stage) <= _stage_index(old_stage):
        return [f"transition {old_stage} -> {new_stage} is not forward"]
    if new_stage == "retired" and not security_flaw:
        return ["retired is reserved for security flaws"]
    return []


def stage_at(record, today):
    """Effective stage: deprecated past sunset becomes frozen-compat-shim."""
    errors = validate_record(record)
    if errors:
        raise ValueError("; ".join(errors))
    if record["stage"] == "deprecated":
        sunset = datetime.date.fromisoformat(record["sunset"])
        if today >= sunset:
            return "frozen-compat-shim"
    return record["stage"]


def headers(record):
    """RFC 9745 Deprecation + RFC 8594 Sunset header values (deprecated+)."""
    errors = validate_record(record)
    if errors:
        raise ValueError("; ".join(errors))
    if _stage_index(record["stage"]) < _stage_index("deprecated"):
        return {}
    since = datetime.date.fromisoformat(record["deprecated_since"])
    sunset = datetime.date.fromisoformat(record["sunset"])
    since_dt = datetime.datetime(
        since.year, since.month, since.day, tzinfo=datetime.timezone.utc)
    sunset_dt = datetime.datetime(
        sunset.year, sunset.month, sunset.day, tzinfo=datetime.timezone.utc)
    return {
        "Deprecation": f"@{int(since_dt.timestamp())}",
        "Sunset": email.utils.format_datetime(sunset_dt, usegmt=True),
        "Link": f'<{record["replacement"]}>; rel="deprecation"',
    }


def reflection_due(record, today):
    """Reflection checkpoints (days after deprecation) due by today."""
    if record.get("stage") not in STAGES or _stage_index(
            record["stage"]) < _stage_index("deprecated"):
        return []
    since = datetime.date.fromisoformat(record["deprecated_since"])
    age = (today - since).days
    return [d for d in REFLECTION_DAYS if age >= d]
