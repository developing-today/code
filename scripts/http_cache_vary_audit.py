#!/usr/bin/env python3
"""HTTP caching / Vary conformance audit (#26509).

API-gateway response checks grounded in RFC 9111:

* Authenticated endpoints must emit ``Cache-Control: no-store``;
  a missing header, ``public``, or a bare ``private`` (which still
  permits a private cache to store the response) is an error.
* Content-negotiated endpoints must name every negotiated request
  field in ``Vary`` -- on the default variant as well as each
  negotiated variant, or a cache can serve one variant for
  another's request.  ``Vary: *`` is conformant but defeats
  caching, so it is a warning, and it must stand alone.
* Across the variants of one endpoint the ``Vary`` field set must
  be identical; a variant that drops a field the default sends
  (or vice versa) is an error.

``audit_response`` / ``audit_variants`` return ``(errors,
warnings)``; headers may be a mapping or a list of (name, value)
pairs, names are case-insensitive, repeated fields combine.
"""


def _header_values(headers, name):
    values = []
    items = headers.items() if hasattr(headers, "items") else headers
    for key, value in items:
        if str(key).strip().lower() == name:
            if isinstance(value, (list, tuple)):
                values.extend(str(v) for v in value)
            else:
                values.append(str(value))
    return values


def parse_cache_control(headers):
    """Return {directive: value-or-True} from Cache-Control."""
    directives = {}
    for value in _header_values(headers, "cache-control"):
        for part in value.split(","):
            part = part.strip()
            if not part:
                continue
            name, sep, raw = part.partition("=")
            directives[name.strip().lower()] = (
                raw.strip().strip('"') if sep else True
            )
    return directives


def parse_vary(headers):
    """Return the normalized Vary field set (lower-cased names)."""
    fields = set()
    for value in _header_values(headers, "vary"):
        for part in value.split(","):
            part = part.strip().lower()
            if part:
                fields.add(part)
    return fields


def audit_response(headers, authenticated=False, negotiated_fields=()):
    errors = []
    warnings = []
    cache_control = parse_cache_control(headers)
    vary = parse_vary(headers)

    if authenticated:
        if "no-store" not in cache_control:
            errors.append(
                "authenticated response lacks Cache-Control: no-store"
            )
        if "public" in cache_control:
            errors.append("authenticated response is Cache-Control: public")
    if _header_values(headers, "set-cookie") and "public" in cache_control:
        errors.append("response with Set-Cookie is Cache-Control: public")

    negotiated = {str(f).strip().lower() for f in negotiated_fields}
    if "*" in vary:
        if len(vary) > 1:
            errors.append("Vary: * must stand alone, other fields are ignored")
        elif negotiated:
            warnings.append(
                "Vary: * on a negotiated endpoint defeats cache reuse"
            )
    else:
        missing = sorted(negotiated - vary)
        if missing:
            errors.append(
                "negotiated field(s) missing from Vary: " + ", ".join(missing)
            )
    return errors, warnings


def audit_variants(variants, authenticated=False, negotiated_fields=()):
    """Audit every variant of one endpoint, incl. Vary consistency.

    *variants* is a list of header mappings/pair-lists, the first
    being the default variant.
    """
    errors = []
    warnings = []
    vary_sets = []
    for index, headers in enumerate(variants):
        label = "default variant" if index == 0 else f"variant {index}"
        found_errors, found_warnings = audit_response(
            headers,
            authenticated=authenticated,
            negotiated_fields=negotiated_fields,
        )
        errors.extend(f"{label}: {e}" for e in found_errors)
        warnings.extend(f"{label}: {w}" for w in found_warnings)
        vary_sets.append(parse_vary(headers))
    if vary_sets and any(s != vary_sets[0] for s in vary_sets[1:]):
        rendered = ["{" + ",".join(sorted(s)) + "}" for s in vary_sets]
        errors.append(
            "Vary differs across variants: " + " vs ".join(rendered)
        )
    return errors, warnings
