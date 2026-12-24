#!/usr/bin/env python3
"""HTTP 405 / Allow header compliance model — issue #25744.

RFC 9110 section 15.5.6: a 405 response MUST carry Allow listing the
target resource's currently supported methods; OPTIONS responses carry
the same set. A method the server does not recognize at all is 501,
not 405. Allow must not drift from the route table.
"""

from __future__ import annotations

KNOWN_METHODS = (
    "GET",
    "HEAD",
    "POST",
    "PUT",
    "PATCH",
    "DELETE",
    "OPTIONS",
    "TRACE",
    "CONNECT",
)
_CANONICAL = {m: i for i, m in enumerate(KNOWN_METHODS)}


class AllowError(ValueError):
    pass


def supported_methods(declared) -> tuple[str, ...]:
    """Declared methods plus implied HEAD (from GET) and OPTIONS."""
    methods = {m.strip().upper() for m in declared}
    unknown = methods - set(KNOWN_METHODS)
    if unknown:
        raise AllowError(f"unknown methods declared: {sorted(unknown)}")
    if "GET" in methods:
        methods.add("HEAD")
    methods.add("OPTIONS")
    return tuple(sorted(methods, key=_CANONICAL.__getitem__))


def allow_header(declared) -> str:
    return ", ".join(supported_methods(declared))


def parse_allow(header: str | None) -> tuple[str, ...]:
    if header is None or not header.strip():
        raise AllowError("missing Allow header")
    methods = [m.strip().upper() for m in header.split(",")]
    if any(not m for m in methods):
        raise AllowError("empty entry in Allow header")
    if len(set(methods)) != len(methods):
        raise AllowError("duplicate method in Allow header")
    unknown = set(methods) - set(KNOWN_METHODS)
    if unknown:
        raise AllowError(f"unknown methods in Allow: {sorted(unknown)}")
    return tuple(sorted(methods, key=_CANONICAL.__getitem__))


def expected_status(method: str, declared) -> int:
    method = method.strip().upper()
    if method not in KNOWN_METHODS:
        return 501
    return 200 if method in supported_methods(declared) else 405


def audit_route(declared, observations) -> list[str]:
    """observations: iterable of (method, status, allow_header_or_None)."""
    errors: list[str] = []
    expected_allow = supported_methods(declared)
    for method, status, header in observations:
        want = expected_status(method, declared)
        if status != want:
            errors.append(f"{method}: status {status}, expected {want}")
            continue
        if status in (405,) or method.strip().upper() == "OPTIONS":
            try:
                got = parse_allow(header)
            except AllowError as exc:
                errors.append(f"{method}: {exc}")
                continue
            if got != expected_allow:
                errors.append(
                    f"{method}: Allow drift {got} != route table {expected_allow}"
                )
    return errors


def _self_check() -> None:
    assert allow_header(["GET", "POST"]) == "GET, HEAD, POST, OPTIONS"
    assert expected_status("DELETE", ["GET"]) == 405
    assert expected_status("BREW", ["GET"]) == 501
    print("http_allow_405 self-check ok")


if __name__ == "__main__":
    _self_check()
