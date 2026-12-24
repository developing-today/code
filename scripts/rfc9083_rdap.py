"""RFC 9083 RDAP JSON response validation (#27157).

Oracle: RFC 9083 (JSON responses for RDAP).  Member names are
case-sensitive; required members are enforced per structure while
optional members (including a "self" link) may be omitted.
"""

_KNOWN = {
    "objectClassName",
    "rdapConformance",
    "links",
    "events",
    "publicIds",
    "handle",
    "status",
    "remarks",
    "notices",
    "lang",
    "entities",
    "nameservers",
    "secureDNS",
    "variants",
    "port43",
    "network",
    "autnums",
    "ipVersion",
    "startAddress",
    "endAddress",
    "name",
    "type",
    "country",
    "parentHandle",
    "ldhName",
    "unicodeName",
    "roles",
    "vcardArray",
    "asEventActor",
    "startAutnum",
    "endAutnum",
}
_LOWER = {k.lower(): k for k in _KNOWN}


def _check_members(obj, required, where, errors):
    if not isinstance(obj, dict):
        errors.append(f"{where}: must be an object")
        return False
    for key in obj:
        canonical = _LOWER.get(key.lower())
        if canonical is not None and canonical != key:
            errors.append(
                f"{where}: member {key!r} has wrong case; "
                f"RFC 9083 names are case-sensitive, use {canonical!r}"
            )
    for key in required:
        if key not in obj:
            errors.append(f"{where}: required member {key!r} missing")
        elif not isinstance(obj[key], str) or not obj[key]:
            errors.append(f"{where}: member {key!r} must be a non-empty string")
    return True


def validate_response(obj):
    """Return a list of validation errors (empty means conforming)."""
    errors = []
    if not _check_members(obj, ["objectClassName"], "response", errors):
        return errors
    conformance = obj.get("rdapConformance")
    if conformance is not None:
        if (
            not isinstance(conformance, list)
            or not conformance
            or not all(isinstance(c, str) and c for c in conformance)
        ):
            errors.append(
                "response: rdapConformance must be a non-empty array of strings"
            )
    for i, link in enumerate(obj.get("links", [])):
        _check_members(link, ["value", "rel", "href"], f"links[{i}]", errors)
    for i, event in enumerate(obj.get("events", [])):
        _check_members(event, ["eventAction", "eventDate"], f"events[{i}]", errors)
    for i, pid in enumerate(obj.get("publicIds", [])):
        _check_members(pid, ["type", "identifier"], f"publicIds[{i}]", errors)
    for key in ("links", "events", "publicIds"):
        if key in obj and not isinstance(obj[key], list):
            errors.append(f"response: {key} must be an array")
    return errors


def has_self_link(obj):
    """A self link is optional in RFC 9083; absence is not an error."""
    return any(
        isinstance(link, dict) and link.get("rel") == "self"
        for link in obj.get("links", [])
    )
