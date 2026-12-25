#!/usr/bin/env python3
"""RFC 7595 URI scheme conformance lint (#27211).

Custom URI schemes in docs/tests must not squat on names that could
later be registered to someone else: RFC 7595 Section 8 reserves the
``example:`` scheme for exactly that use. Production schemes must
follow the Section 3.2 syntax (``ALPHA *( ALPHA / DIGIT / "+" / "-" /
"." )``, case-insensitive, canonical lowercase) and the Section 3.8
collision-avoidance guidance (no ``x-`` experimental prefix, no
near-duplicates of registered schemes, descriptive names).
"""

import re
import sys

_SCHEME_RE = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*$")

# Well-known registered schemes a custom name must not collide with
# or shadow. Not exhaustive; callers may extend via ``registered``.
REGISTERED = frozenset(
    {
        "http",
        "https",
        "ftp",
        "file",
        "data",
        "mailto",
        "tel",
        "sms",
        "urn",
        "ws",
        "wss",
        "ssh",
        "git",
        "dns",
        "doi",
        "mid",
        "cid",
        "example",
        "about",
        "blob",
        "view-source",
    }
)

# Names reserved for documentation/example use (RFC 7595 Section 8).
EXAMPLE_SCHEMES = frozenset({"example"})


def validate_scheme(scheme):
    """Return a list of RFC 7595 syntax/hygiene errors for a scheme."""
    errors = []
    if not isinstance(scheme, str) or not scheme:
        return ["scheme must be a non-empty string"]
    if not _SCHEME_RE.match(scheme):
        errors.append(
            f"scheme must match ALPHA *( ALPHA / DIGIT / '+' / '-' / '.' ): {scheme!r}"
        )
    if scheme != scheme.lower():
        errors.append(f"scheme canonical form is lowercase: {scheme!r}")
    if len(scheme) == 1:
        errors.append("single-letter schemes are reserved; do not use")
    if scheme.lower().startswith("x-"):
        errors.append(
            "the 'x-' experimental prefix is discouraged (RFC 7595 "
            "Section 3.8); pick a descriptive name instead"
        )
    if scheme.lower().endswith(("-", ".", "+")):
        errors.append(f"scheme must not end with a separator: {scheme!r}")
    if ".." in scheme or "--" in scheme:
        errors.append(f"scheme must not contain doubled separators: {scheme!r}")
    return errors


def classify(scheme, registered=REGISTERED):
    """Classify a scheme: example / registered / custom / invalid."""
    if validate_scheme(scheme):
        # A syntax-valid but non-canonical (uppercase) scheme is still
        # classifiable; only hard syntax failures are invalid.
        if not isinstance(scheme, str) or not _SCHEME_RE.match(scheme or ""):
            return "invalid"
    lowered = scheme.lower()
    if lowered in EXAMPLE_SCHEMES:
        return "example"
    if lowered in registered:
        return "registered"
    return "custom"


def _skeleton(scheme):
    """Separator-insensitive skeleton for near-duplicate detection."""
    return re.sub(r"[+.-]", "", scheme.lower())


def lint_scheme(
    scheme, context="prod", registered=REGISTERED, allowed_custom=frozenset()
):
    """Lint one scheme for a context: 'docs', 'test', or 'prod'.

    Docs/tests may use registered schemes and ``example:`` freely;
    a custom scheme there squats on an unregistered name and must be
    rewritten to ``example:`` (or registered and added to the set).
    Production custom schemes must be explicitly allowed (i.e.
    registered or deliberately owned) and must not near-duplicate a
    registered scheme once separators are removed.
    """
    if context not in ("docs", "test", "prod"):
        raise ValueError(f"unknown context: {context!r}")
    errors = validate_scheme(scheme)
    if errors:
        return errors
    kind = classify(scheme, registered)
    lowered = scheme.lower()
    if context in ("docs", "test"):
        if kind == "custom" and lowered not in allowed_custom:
            errors.append(
                f"custom scheme {lowered!r} in {context}: use the "
                "RFC 7595 Section 8 'example:' scheme, or register it"
            )
    else:
        if kind == "example":
            errors.append("'example:' must not be used in production")
        elif kind == "custom" and lowered not in allowed_custom:
            errors.append(
                f"custom scheme {lowered!r} is not registered/allowed; "
                "register it (RFC 7595 Section 3) or rename"
            )
        skeleton = _skeleton(lowered)
        for known in registered:
            if known != lowered and _skeleton(known) == skeleton:
                errors.append(
                    f"scheme {lowered!r} near-duplicates registered "
                    f"{known!r} (separator-insensitive collision)"
                )
                break
    return errors


def lint_uri(uri, context="docs", registered=REGISTERED, allowed_custom=frozenset()):
    """Lint the scheme of a full URI reference."""
    if not isinstance(uri, str) or ":" not in uri:
        return [f"not an absolute URI reference: {uri!r}"]
    scheme = uri.split(":", 1)[0]
    if "/" in scheme or "?" in scheme or "#" in scheme:
        return [f"no scheme present in URI reference: {uri!r}"]
    return lint_scheme(scheme, context, registered, allowed_custom)


def audit(entries, registered=REGISTERED, allowed_custom=frozenset()):
    """Audit [{'scheme'|'uri': ..., 'context': ...}] -> {index: errors}."""
    findings = {}
    seen = {}
    for i, entry in enumerate(entries):
        context = entry.get("context", "prod")
        if "uri" in entry:
            errors = lint_uri(entry["uri"], context, registered, allowed_custom)
            scheme = entry["uri"].split(":", 1)[0].lower()
        else:
            errors = lint_scheme(entry["scheme"], context, registered, allowed_custom)
            scheme = entry["scheme"].lower()
        # Two spellings of one scheme (case/separator variants) in a
        # single corpus are a collision waiting to happen.
        skeleton = _skeleton(scheme)
        if skeleton in seen and seen[skeleton] != scheme:
            errors = errors + [
                f"scheme {scheme!r} collides with {seen[skeleton]!r} "
                "in the same corpus (separator-insensitive)"
            ]
        seen.setdefault(skeleton, scheme)
        if errors:
            findings[i] = errors
    return findings


def _self_check():
    assert lint_uri("example:widget/1", "docs") == []
    assert lint_uri("https://example.com/", "docs") == []
    assert lint_uri("myapp://open", "test")
    assert lint_scheme("my-app", "prod", allowed_custom={"my-app"}) == []
    assert lint_scheme("view.source", "prod", allowed_custom={"view.source"})
    assert classify("EXAMPLE") == "example"
    assert validate_scheme("1http")
    assert validate_scheme("x-foo")
    print("uri_scheme_rfc7595_lint: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
