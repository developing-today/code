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
from urllib.request import HTTPRedirectHandler, build_opener

from collection import Collection, cid, decode, digest, exclusive_output, validate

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


def arguments(argv=None):
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--endpoint", default=os.environ.get("ID_GRAPH_ENDPOINT", PUBLIC),
                   help="trusted HTTPS graph API URL (default ID_GRAPH_ENDPOINT or Launchpad)")
    for flag, env in (("peer", "ID_PEER"), ("iroh", "ID_IROH_ID"), ("dns", "ID_DNS")):
        p.add_argument("--" + flag, default=os.environ.get(env),
                       help=f"native destination ({env}) disables HTTP lookup")
    commands = p.add_subparsers(dest="action", required=True)
    room = commands.add_parser("room", allow_abbrev=False, help="read one page, newest first")
    room.add_argument("name", help="chat, forum or another room")
    room.add_argument("--before", type=int, help="next cursor from a previous page")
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
        if a.action == "room":
            if not re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,47}", a.name):
                p.error("invalid room")
            if a.before is not None and not 0 < a.before <= 2**53 - 1:
                p.error("invalid cursor")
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
    with build_opener(NoRedirect()).open(endpoint + "?" + urlencode(params), timeout=20) as response:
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
    if not {"object", "id"} <= set(item) <= {"object", "id", "text", "seq"}:
        raise ValueError("invalid graph item")
    if "seq" in item and (type(item["seq"]) is not int
                          or not 1 <= item["seq"] <= 2**53 - 1):
        raise ValueError("invalid graph item sequence")
    if item["object"].get("kind") == "pack":
        if item["object"] != {"kind": "pack"}:
            raise ValueError("invalid pack card")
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


def main(argv=None):
    a = arguments(argv)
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
        if a.before is not None:
            params["before"] = a.before
        result = decode(fetch(a.endpoint, params))
        if not isinstance(result, dict) or not isinstance(result.get("items"), list):
            raise ValueError("invalid room page")
        for item in result["items"]:
            check_item(item)
    print(json.dumps(result, allow_nan=False))


if __name__ == "__main__":
    try:
        main()
    except (OSError, HTTPException, ValueError, RecursionError, sqlite3.Error) as error:
        raise SystemExit(f"graph read failed: {error}") from error
