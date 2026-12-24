"""RFC 9457 application/problem+json error-mapper template (issue #26483).

Every 4xx/5xx endpoint emits Problem Details with a stable type URI,
structured validation errors as JSON Pointer entries, and no internal
stack traces. Copy make_problem() as the single error serializer.
Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import json
import re

CONTENT_TYPE = "application/problem+json"
_FORBIDDEN_KEYS = {"stack", "stacktrace", "traceback", "exception"}
_TRACE_LINE = re.compile(r'^\s*(File "|Traceback|at [\w.$]+\()', re.M)


def _clean_detail(detail: str | None) -> str | None:
    if detail is None:
        return None
    kept = [line for line in detail.splitlines() if not _TRACE_LINE.match(line)]
    return "\n".join(kept).strip() or None


def make_problem(
    status: int,
    title: str,
    *,
    detail: str | None = None,
    type_uri: str = "about:blank",
    instance: str | None = None,
    errors: list[dict] | None = None,
    **extensions,
) -> dict:
    if not 400 <= status <= 599:
        raise ValueError("Problem Details here cover 4xx/5xx only")
    if not title:
        raise ValueError("title is required and must stay stable per type")
    if type_uri != "about:blank" and not re.match(r"^[a-z][a-z0-9+.-]*:", type_uri):
        raise ValueError("type must be a stable absolute URI (or about:blank)")
    problem: dict = {"type": type_uri, "title": title, "status": status}
    cleaned = _clean_detail(detail)
    if cleaned:
        problem["detail"] = cleaned
    if instance:
        problem["instance"] = instance
    if errors:
        checked = []
        for error in errors:
            pointer = error.get("pointer", "")
            if pointer and not pointer.startswith(("/", "#")):
                raise ValueError(f"error pointer must be a JSON Pointer: {pointer!r}")
            checked.append({"pointer": pointer, "detail": error["detail"]})
        problem["errors"] = checked
    for key, value in extensions.items():
        if key.lower() in _FORBIDDEN_KEYS:
            raise ValueError(f"extension {key!r} would leak internals")
        problem[key] = value
    return problem


def to_response(status: int, title: str, **kwargs) -> tuple[int, str, str]:
    """Return (status, content_type, body) ready for any HTTP framework."""
    return (
        status,
        CONTENT_TYPE,
        json.dumps(make_problem(status, title, **kwargs), separators=(",", ":")),
    )
