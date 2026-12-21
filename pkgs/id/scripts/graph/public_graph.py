#!/usr/bin/env python3
"""Read ID's public graph. Parse every argument strictly before network or file I/O.

The caller selects one transport for the whole operation. An explicit peer stays
with its native resolver. HTTPS reads never follow redirects or descriptor hints.
The pack pin always names the metadata, regardless of the requested placement.
"""
import argparse
from contextlib import closing
from http.client import HTTPException
import json
import os
from pathlib import Path
import re
import sqlite3
import tempfile
from urllib.parse import urlencode, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

from collection import Collection, cid, decode, digest, exclusive_output, label, validate

PUBLIC = "https://id-launchpad.developing-today.workers.dev/try/graph/api"
MAX_RESPONSE = 16 << 20  # Connections browser pack limit
# Request bounds (#23633): real callers send a room (<=48 chars), a
# safe-integer cursor, a digest, or full=0/1, so these caps are generous.
# Lengths are checked before encoding/scanning so validation work itself
# stays bounded for direct fetch() callers and --endpoint values.
MAX_ENDPOINT = 2048
MAX_PARAMS = 16
MAX_PARAM_KEY = 64
MAX_PARAM_VALUE = 1024
MAX_PARAM_INT = 2**53 - 1


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def _encodable(text):
    try:
        text.encode("utf-8")
        return True
    except UnicodeEncodeError:
        return False


def _valid_endpoint(endpoint):
    if not isinstance(endpoint, str) or len(endpoint) > MAX_ENDPOINT \
            or not _encodable(endpoint):
        return False
    try:
        url = urlsplit(endpoint)
        return (url.scheme == "https" and bool(url.hostname) and url.username is None
                and url.port != 0
                and not re.search(r"[?#\\\s\x00-\x1f]", endpoint))
    except ValueError:
        return False


def cursor(raw):
    if not re.fullmatch(r"[1-9][0-9]{0,15}", raw) or int(raw) > MAX_PARAM_INT:
        raise argparse.ArgumentTypeError("expected a positive safe integer cursor")
    return int(raw)


def arguments(argv=None):
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--endpoint", default=os.environ.get("ID_GRAPH_ENDPOINT", PUBLIC),
                   help="trusted HTTPS graph API URL (default ID_GRAPH_ENDPOINT or Launchpad)")
    for flag, env in (("peer", "ID_PEER"), ("iroh", "ID_IROH_ID"), ("dns", "ID_DNS")):
        p.add_argument("--" + flag, default=os.environ.get(env),
                       help=f"native destination ({env}) disables HTTP lookup")
    commands = p.add_subparsers(dest="action", required=True)
    room = commands.add_parser("room", allow_abbrev=False, help="read one page, newest first by default")
    room.add_argument("name", help="chat, forum or another room")
    view = room.add_mutually_exclusive_group()
    view.add_argument("--topics", action="store_true", help="top-level posts only")
    view.add_argument("--thread", metavar="ID", help="parent post and its direct replies")
    feed = commands.add_parser("feed", allow_abbrev=False, help="read public activity previews")
    feed.add_argument("name", choices=["recent", "forum", "chat", "links", "connections", "room"])
    feed.add_argument("--room", help="required for feed room")
    feed.add_argument("--limit", type=cursor, default=10, help="1 to 50 events")
    for parser in (room, feed):
        direction = parser.add_mutually_exclusive_group()
        direction.add_argument("--before", type=cursor, help="older posts, newest first")
        direction.add_argument("--after", type=cursor, help="newer posts, oldest first")
    commands.add_parser("get", allow_abbrev=False, help="read one descriptor").add_argument("id")
    blob = commands.add_parser("blob", allow_abbrev=False, help="verify and save one file")
    blob.add_argument("id", help="file descriptor ID")
    blob.add_argument("output", type=Path)
    pack = commands.add_parser("pack", allow_abbrev=False, help="verify and save a new .idpack")
    pack.add_argument("pin")
    pack.add_argument("output", type=Path)
    pack.add_argument("--full", action="store_true", help="require and verify source bytes")
    if argv is not None and (not isinstance(argv, (list, tuple))
                              or not all(isinstance(arg, str) for arg in argv)):
        p.error("expected a list of string arguments")
    a = p.parse_args(argv)
    if any(x is not None for x in (a.peer, a.iroh, a.dns)):
        p.error("explicit peer, iroh or DNS destination requires the native host, HTTP disabled")
    try:
        if not _valid_endpoint(a.endpoint):
            p.error("expected a trusted HTTPS graph API URL without credentials or query")
        if a.action == "feed":
            if (a.name == "room") != (a.room is not None) or (
                    a.room is not None and not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,47}", a.room)):
                p.error("use feed room --room NAME for a public room")
            if a.limit > 50:
                p.error("expected a limit of 1..50")
        elif a.action == "room":
            if not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,47}", a.name):
                p.error("invalid room")
            if a.thread is not None:
                digest(a.thread)
        else:
            digest(a.pin if a.action == "pack" else a.id)
    except ValueError as error:
        p.error(str(error))
    return a


def fetch(endpoint, params):
    if not _valid_endpoint(endpoint):
        raise ValueError("expected a trusted HTTPS graph API URL without credentials or query")
    if not isinstance(params, dict) or len(params) > MAX_PARAMS or not all(
            isinstance(key, str) and len(key) <= MAX_PARAM_KEY
            # Exact spelling (#23714): padded/internal-space/control
            # keys are silently ignored server-side, never sent.
            and key and all(not char.isspace() and char.isprintable()
                            for char in key)
            and _encodable(key)
            and ((isinstance(value, str) and len(value) <= MAX_PARAM_VALUE
                  and _encodable(value))
                 or (type(value) is int and -MAX_PARAM_INT <= value <= MAX_PARAM_INT))
            for key, value in params.items()):
        raise ValueError("expected graph query parameters")
    request = Request(endpoint + "?" + urlencode(params), headers={
        "User-Agent": "ID-Public-Graph/1.0 (+https://github.com/developing-today/code)",
        "Accept": "application/octet-stream" if "blob" in params or "pack" in params else "application/json",
    })
    with build_opener(NoRedirect()).open(request, timeout=20) as response:
        if response.status != 200:
            raise ValueError(f"unexpected graph HTTP status {response.status}")
        data = response.read(MAX_RESPONSE + 1)
    if len(data) > MAX_RESPONSE:
        raise ValueError("graph response exceeds 16 MiB")
    return data


def save_pack(data, pin, full, output):
    """Use an isolated collection so unverified objects cannot change local state."""
    if not isinstance(data, bytes) or type(full) is not bool:
        raise ValueError("expected pack bytes and an exact full flag")
    digest(pin)
    if not isinstance(output, (str, os.PathLike)):
        raise ValueError("expected an output path")
    output = os.fspath(output)
    if not isinstance(output, str) or not output or "\x00" in output \
            or not _encodable(output):
        raise ValueError("expected a non-empty output path")
    with tempfile.TemporaryDirectory() as tmp:
        received = Path(tmp) / "received"
        refs = Path(tmp) / "refs"
        received.write_bytes(data)
        with closing(Collection(Path(tmp) / "check")) as c:
            c.unpack(received)
            c.pack(refs)
            if cid(refs.read_bytes()) != pin:
                raise ValueError("wrong graph pack pin")
            expected = refs
            if full:
                expected = Path(tmp) / "complete"
                c.pack(expected, full=True)
            if expected.read_bytes() != data:
                raise ValueError("unexpected graph pack mode")
    with exclusive_output(output) as out:
        out.write(data)


def check_item(item):
    if not isinstance(item, dict) or not isinstance(item.get("object"), dict):
        raise ValueError("invalid graph item")
    # Event metadata is a server claim, separate from the hashed descriptor.
    fields = {"object", "id", "text", "seq", "actor", "created", "replyTo", "hasReplies"}
    if not {"object", "id"} <= set(item) <= fields:
        raise ValueError("invalid graph item")
    if "actor" in item and (not isinstance(item["actor"], str)
                            or not re.fullmatch(r"u-[0-9a-f]{64}", item["actor"])):
        raise ValueError("invalid publisher ID")
    if "created" in item and (type(item["created"]) is not int
                              or not 0 <= item["created"] <= MAX_PARAM_INT):
        raise ValueError("invalid timestamp")
    if "replyTo" in item:
        digest(item["replyTo"])
    if "hasReplies" in item and type(item["hasReplies"]) is not bool:
        raise ValueError("invalid reply flag")
    if "seq" in item and (type(item["seq"]) is not int
                          or not 1 <= item["seq"] <= 2**53 - 1):
        raise ValueError("invalid graph item sequence")
    if item["object"].get("kind") == "pack":
        card = item["object"]
        if card != {"kind": "pack"}:
            if set(card) != {"kind", "label", "size"} or type(card["size"]) is not int \
                    or not 0 <= card["size"] <= MAX_RESPONSE:
                raise ValueError("invalid pack card")
            label(card["label"])
        # Cards are discovery hints. Only a verified pack proves the pin.
        digest(item.get("id"))
        if "text" in item:
            raise ValueError("unexpected text on pack card")
        return
    if validate(item["object"]) != item.get("id"):
        raise ValueError("descriptor digest mismatch")
    if "text" in item:
        obj = item["object"]
        if obj["kind"] != "file" or not isinstance(item["text"], str):
            raise ValueError("unexpected inline text")
        if not _encodable(item["text"]):
            raise ValueError("unexpected inline text")
        data = item["text"].encode()
        if len(data) != obj["size"] or cid(data) != obj["hash"]:
            raise ValueError("text digest mismatch")


def activity(a):
    """Validate server-supplied preview hints without importing any objects."""
    params = {"feed": a.name, "limit": a.limit}
    for key in ("before", "after", "room"):
        if getattr(a, key) is not None:
            params[key] = getattr(a, key)
    page = decode(fetch(a.endpoint, params))
    if (not isinstance(page, dict) or set(page) != {"items", "next"}
            or not isinstance(page["items"], list) or len(page["items"]) > a.limit):
        raise ValueError("invalid feed page")
    newer = a.after is not None
    boundary = a.after if newer else a.before
    expected = a.room or (None if a.name == "recent" else a.name)
    required = {"seq", "room", "actor", "created", "id"}
    fields = required | {"text", "label", "replyTo", "target", "quote", "image", "category"}
    for card in page["items"]:
        if not isinstance(card, dict) or not required <= set(card) <= fields:
            raise ValueError("invalid public preview")
        for key in ("id", "replyTo", "quote", "image"):
            if key in card:
                digest(card[key])
        for key, length in (("text", 321), ("label", 1024), ("target", 1024), ("category", 32)):
            if key in card and (not isinstance(card[key], str) or len(card[key]) > length
                                or not _encodable(card[key])):
                raise ValueError("invalid preview text")
        name = card["room"]
        if (not isinstance(name, str) or not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,47}", name)
                or (expected and name != expected) or not isinstance(card["actor"], str)
                or not re.fullmatch(r"u-[0-9a-f]{64}", card["actor"])
                or type(card["created"]) is not int or not 0 <= card["created"] <= MAX_PARAM_INT):
            raise ValueError("invalid feed metadata")
        seq = card["seq"]
        if (type(seq) is not int or not 1 <= seq <= MAX_PARAM_INT
                or (boundary is not None and (seq <= boundary if newer else seq >= boundary))):
            raise ValueError("invalid feed order")
        boundary = seq
    # Sparse feeds can advance beyond the last item or an empty window.
    more = page["next"]
    if more is not None:
        last = a.after if newer else a.before
        if (type(more) is not int or not 1 <= more <= MAX_PARAM_INT
                or (last is not None and (more <= last if newer else more >= last))
                or (boundary is not None and (more < boundary if newer else more > boundary))):
            raise ValueError("invalid feed cursor")
    return page


def main(argv=None):
    a = arguments(argv)
    if a.action == "feed":
        print(json.dumps(activity(a), allow_nan=False))
        return
    if a.action == "pack":
        data = fetch(a.endpoint, {"pack": a.pin, "full": int(a.full)})
        save_pack(data, a.pin, a.full, a.output)
        return
    if a.action in ("get", "blob"):
        result = decode(fetch(a.endpoint, {"id": a.id}))
        check_item(result)
        if result["id"] != a.id:
            raise ValueError("wrong object")
        if a.action == "blob":
            obj = result["object"]
            if obj["kind"] != "file" or obj["size"] > MAX_RESPONSE:
                raise ValueError("expected a file no larger than 16 MiB")
            data = fetch(a.endpoint, {"blob": a.id})
            if len(data) != obj["size"] or cid(data) != obj["hash"]:
                raise ValueError("content digest mismatch")
            with exclusive_output(a.output) as out:
                out.write(data)
            return
    else:
        params = {"room": a.name}
        for key in ("before", "after", "thread"):
            if getattr(a, key) is not None:
                params[key] = getattr(a, key)
        if a.topics:
            params["topics"] = 1
        result = decode(fetch(a.endpoint, params))
        if not isinstance(result, dict) or not isinstance(result.get("items"), list):
            raise ValueError("invalid room page")
        if a.thread is not None:
            parent = result.get("parent")
            check_item(parent)
            if parent["id"] != a.thread:
                raise ValueError("wrong thread parent")
        elif "parent" in result:
            raise ValueError("unexpected thread parent")
        previous = a.after if a.after is not None else a.before
        for item in result["items"]:
            check_item(item)
            if a.topics and "replyTo" in item:
                raise ValueError("unexpected reply in topics")
            if a.thread is not None and item.get("replyTo") != a.thread:
                raise ValueError("wrong reply target")
            if previous is not None:
                if "seq" not in item or (item["seq"] <= previous if a.after is not None
                                         else item["seq"] >= previous):
                    raise ValueError("invalid room cursor order")
                previous = item["seq"]
    print(json.dumps(result, allow_nan=False))


if __name__ == "__main__":
    try:
        main()
    except (OSError, HTTPException, ValueError, RecursionError, sqlite3.Error) as error:
        raise SystemExit(f"graph read failed: {error}") from error
