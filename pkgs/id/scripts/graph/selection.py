"""Bounded exports of ID descriptors. Selection never follows source locators."""
from collections import deque

from collection import MAX_HEADER, cid, digest, encode, inventory, label, reference_pack
from patterns import DescriptorReader, match


def validate_roots(roots):
    if not isinstance(roots, (tuple, list)) or not 1 <= len(roots) <= 50000:
        raise ValueError("expected 1 to 50000 root IDs")
    for root in roots:
        digest(root)


def validate_expansion(aliases, properties, keys):
    if type(aliases) is not bool or type(properties) is not bool:
        raise ValueError("expected boolean selection flags")
    if not isinstance(keys, (tuple, list)) or len(keys) > 32 or (keys and properties):
        raise ValueError("choose all properties or up to 32 property keys")
    for key in keys:
        label(key, 128, exact=True)


def select(collection, roots, *, aliases=False, properties=False, keys=()):
    """Follow structural dependencies and opt-in aliases/assertions to a fixed point."""
    validate_roots(roots)
    validate_expansion(aliases, properties, keys)
    reader = DescriptorReader(collection)
    objects = {}
    pending = deque()
    hashes = set()
    remaining = MAX_HEADER
    names = set(keys)

    def include(key, obj=None):
        nonlocal remaining
        if key in objects:
            return
        if obj is None:
            obj = reader.get(key)
        # Bound working memory before constructing the canonical manifest.
        remaining -= len(encode(obj)) + len(key) + 4
        if remaining < 0:
            raise ValueError("selection exceeds pack header limit")
        objects[key] = obj
        pending.append(key)

    for root in roots:
        include(root)
    while pending:
        key = pending.popleft()
        obj = objects[key]
        if obj["kind"] == "link":
            include(obj["from"])
            include(obj["to"])
        elif obj["kind"] == "property":
            include(obj["subject"])
        elif aliases and obj["hash"] not in hashes:
            hashes.add(obj["hash"])
            for other, alias in reader.aliases(obj["hash"]):
                include(other, alias)
        if properties or names:
            # A single exact key can use both parts of graph_subject.
            name = next(iter(names)) if len(names) == 1 else None
            for prop in reader.properties(key, name):
                if properties or prop["key"] in names:
                    include(prop.pop("id"), prop)

    inventory(objects)
    return objects


def validate_projection(pattern):
    if any(field != "id" for _, field in pattern.returns):
        raise ValueError("share MATCH must RETURN variables or their .id fields")


def matched_roots(collection, pattern, *, seed=None, hits=None, via_property=None):
    """Only RETURNed IDs are roots. Returning a link also carries both endpoints."""
    validate_projection(pattern)
    rows = match(collection, pattern, seed=seed, hits=hits, via_property=via_property)
    if not rows:
        raise ValueError("no paths matched, nothing to share")
    roots = set()
    for row in rows:
        for variable, _ in pattern.returns:
            roots.add(row[variable + ".id"])
            if via_property is not None and variable == seed:
                roots.add(row["@search"]["id"])
    return sorted(roots)


def _files(objects, hashes):
    wanted = set(hashes)
    if not wanted.issubset(inventory(objects)):
        raise ValueError("out-of-scope hash")
    return {i: obj for i, obj in objects.items()
            if obj["kind"] == "file" and obj["hash"] in wanted}


def missing_request(collection, objects, pin):
    """The receiver commits to the exact response descriptors before sending."""
    hashes = collection.missing_from(objects)
    reply = _files(objects, hashes)
    return {"pin": pin, "hashes": hashes, "reply_pin": cid(reference_pack(reply))}


def validate_request(request):
    if not isinstance(request, dict) or set(request) != {"pin", "hashes", "reply_pin"}:
        raise ValueError("expected a scoped request from missing --pack")
    digest(request["pin"])
    digest(request["reply_pin"])
    hashes = request["hashes"]
    if not isinstance(hashes, list) or len(hashes) > 50000:
        raise ValueError("expected a list of requested hashes")
    for key in hashes:
        digest(key)
    if len(set(hashes)) != len(hashes):
        raise ValueError("duplicate requested hash")


def requested_files(objects, pin, request):
    """A reader can narrow a pinned selection to hashes, never expand it."""
    validate_request(request)
    if request["pin"] != pin:
        raise ValueError("request pin does not match this selection")
    reply = _files(objects, request["hashes"])
    if cid(reference_pack(reply)) != request["reply_pin"]:
        raise ValueError("requested response disagrees with selected file IDs")
    return reply
