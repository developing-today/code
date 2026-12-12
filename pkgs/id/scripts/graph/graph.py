#!/usr/bin/env python3
"""Manage one local graph collection. Parse all arguments strictly before I/O."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import stat
import subprocess
import sys

from pyoxigraph import DefaultGraph, QueryBoolean, QuerySolutions, QueryResultsFormat, RdfFormat

import atlas_graph
import cypher_export
import exchange
import local_vectors
import match_syntax
import patterns
import selection
import signed_names
import tigergraph
from collection import Collection, cid, decode, digest, exclusive_output, inventory, reference_pack
from names import resolve
from projection import add_hits, project, query, searchable


def parser():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--store", type=Path, required=True, help="private collection directory")
    p.add_argument("--inline", type=int, default=4096, help="inline up to this many bytes on write")
    sub = p.add_subparsers(dest="action", required=True)

    def command(name, help_text, *args):
        cmd = sub.add_parser(name, help=help_text, allow_abbrev=False)
        for arg in args:
            cmd.add_argument(arg)
        return cmd

    add = command("add", "attach a local file", "path")
    add.add_argument("--label")
    ref = command("ref", "register a hash without its bytes", "hash", "label")
    ref.add_argument("--size", type=int, required=True)
    for cmd in (add, ref):
        cmd.add_argument("--source", action="append", default=[], help="shareable locator, repeatable")
        cmd.add_argument("--format", choices=["bytes", "text", "json", "record"], default="bytes")
    command("hydrate", "fill all references to a hash", "hash", "path")
    command("get", "copy verified bytes to a new file", "id", "path")
    command("list", "show object IDs and cache placement")
    link = command("link", "annotate a relationship", "subject", "relation", "target")
    link.add_argument("--note", default="")
    link.add_argument("--undirected", action="store_true", help="one symmetric fact")
    command("property", "attach a JSON string, boolean or safe integer", "subject", "key", "value")
    command("show", "inspect a descriptor and its direct properties", "id")
    path = command("match", "follow up to six indexed relationship patterns", "pattern")
    share = command("share", "preview or export selected IDs and their dependencies")
    source = share.add_mutually_exclusive_group(required=True)
    source.add_argument("--root", action="append", help="select a descriptor ID (repeatable)")
    source.add_argument("--match", dest="pattern", help="select IDs returned by MATCH")
    share.add_argument("--aliases", action="store_true", help="include all same-hash file IDs")
    annotations = share.add_mutually_exclusive_group()
    annotations.add_argument("--properties", action="store_true", help="include all assertions")
    annotations.add_argument("--key", action="append", default=[], help="include this property key")
    output = share.add_mutually_exclusive_group()
    output.add_argument("--pack", help="write a new portable pack")
    output.add_argument("--publish", help="publish to a directory or private S3 bucket")
    share.add_argument("--endpoint", help="HTTPS endpoint for an S3-compatible bucket")
    share.add_argument("--full", action="store_true", help="include source bytes")
    share.add_argument("--expect-pin", help="refuse a changed reference selection")
    share.add_argument("--requested", help="fulfil missing --pack JSON within the selection")
    for target in (path, share):
        target.add_argument("--search", help="rank starting IDs using the collection search")
        target.add_argument("--seed", help="bind a ranked ID to this variable (default first node)")
        target.add_argument("--via-property", help="rank this key's assertions and bind their subjects")
    path.add_argument("--explain", action="store_true", help="show join order and SQLite access paths")
    command("cypher", "export an offline Neo4j Cypher bundle into a new directory", "path")
    command("tigergraph", "export an offline GSQL bundle into a new directory", "path")
    pack = command("pack", "write a new reference pack", "path")
    pack.add_argument("--full", action="store_true", help="require and include all selected payloads")
    missing = command("missing", "print the hashes of missing or corrupt payloads as JSON")
    missing.add_argument("--pack", help="scope the request to this reference pack")
    subset = pack.add_mutually_exclusive_group()
    subset.add_argument("--requested", help="only references to hashes in a missing list")
    subset.add_argument("--hash", help="only file references to this exact content ID")
    unpack = command("unpack", "verify and merge a pack", "path")
    check = unpack.add_mutually_exclusive_group()
    check.add_argument("--expect-pin", help="check the canonical reference pin before import")
    check.add_argument("--requested", help="require the exact full response to missing --pack")
    publish = command("publish", "publish a snapshot and print its pin", "bucket")
    pull = command("pull", "merge a pinned snapshot", "bucket", "pin")
    for cmd in (publish, pull):
        cmd.add_argument("--endpoint", help="HTTPS endpoint for an S3-compatible bucket")
        cmd.add_argument("--full", action="store_true", help="include source bytes")
    sign = command("sign-names", "sign one owner's JSON descriptor", "policy_id", "owner")
    sign.add_argument("--signer", required=True, help="trusted path to id-graph-sign-names")
    sign.add_argument("--key-file", required=True, help="explicit private signing key file")
    sign.add_argument("--expires", required=True, help="expiry in Unix seconds")
    lookup = command("resolve-signed", "resolve under one pinned owner record", "owner", "pin", "name")
    lookup.add_argument("--verifier", required=True, help="trusted path to id-graph-export")
    command("resolve", "look up a local per-owner name", "policy", "owner", "name")
    search = command("search", "rank local text and annotations", "query")

    sparql = command("query", "run a local SPARQL query", "sparql")
    for cmd in (command("triples", "export N-Triples to stdout"), sparql):
        cmd.add_argument("--json-fields", action="store_true", help="include local JSON values")
        cmd.add_argument("--verifier", help="path to trusted id-graph-export for native records")
    sparql.add_argument("--search", help="join temporary search ranks to this SPARQL query")
    for target in (search, sparql, path, share):
        target.add_argument("--atlas-binary")
        mode = target.add_mutually_exclusive_group()
        mode.add_argument("--vectors", help="trusted local embedding JSON")
        mode.add_argument("--embed-local", nargs=3, metavar=("HELPER", "MODEL_DIR", "ORT_LIB"),
                          help="embed locally with atlas-graph-embed and cache document vectors")
    return p


def load(path, limit):
    if type(limit) is not int or not 0 <= limit <= 1 << 30:
        raise ValueError("expected a non-negative integer limit")
    if not isinstance(path, (str, os.PathLike)):
        raise ValueError("expected a file path")
    path = os.fspath(path)
    # Boundary: surrogate/overlong paths leaked UnicodeEncodeError or
    # OSError from open instead of failing closed. The cap is on UTF-8
    # bytes, not characters, so a 4096-character multibyte path cannot
    # pass validation and then leak ENAMETOOLONG from open (#23659).
    if not isinstance(path, str) or not path or "\x00" in path:
        raise ValueError("expected a non-empty file path")
    try:
        size = len(path.encode("utf-8"))
    except UnicodeEncodeError:
        raise ValueError("expected a non-empty file path") from None
    if size > 4096:
        raise ValueError("expected a non-empty file path")
    # Stat before opening (#23659): opening a FIFO blocks until a writer
    # appears, and missing/directory/file-parent paths must fail closed
    # with ValueError, never leak an OSError subclass. Mirrors
    # collection._require_regular_file (#23639).
    try:
        mode = Path(path).stat().st_mode
    except OSError:
        raise ValueError("expected a non-empty file path") from None
    if not stat.S_ISREG(mode):
        raise ValueError("expected a non-empty file path")
    try:
        with Path(path).open("rb") as src:
            data = src.read(limit + 1)
    except OSError:
        raise ValueError("expected a non-empty file path") from None
    if len(data) > limit:
        raise ValueError("file too large")
    return decode(data)


def ranked(c, a, text):
    if not callable(getattr(c, "objects", None)) or not hasattr(c, "db"):
        raise ValueError("expected a collection")
    if not all(hasattr(a, name) for name in ("vectors", "embed_local", "atlas_binary")):
        raise ValueError("expected search arguments")
    if a.embed_local is not None and (
            not isinstance(a.embed_local, (list, tuple)) or len(a.embed_local) != 3
            or not all(isinstance(part, str) and part and "\x00" not in part
                       for part in a.embed_local)):
        raise ValueError("expected --embed-local HELPER MODEL_DIR ORT_LIB")
    if a.vectors is not None and a.embed_local is not None:
        raise ValueError("choose either generated or precomputed embeddings")
    vectors = load(a.vectors, 96 << 20) if a.vectors is not None else None
    def embed(texts, query_text):
        return local_vectors.generate(c.db, a.embed_local, texts, query_text)

    docs = searchable(c, property_key=getattr(a, "via_property", None))
    return atlas_graph.search(docs, text, binary=a.atlas_binary, vectors=vectors,
                              embed=embed if a.embed_local else None)


def share_selection(c, a):
    roots = a.root
    if a.pattern is not None:
        hits = ranked(c, a, a.search) if a.search is not None else None
        roots = selection.matched_roots(c, a.pattern, hits=hits, seed=a.seed,
                                        via_property=a.via_property)
    objects = selection.select(c, roots, aliases=a.aliases, properties=a.properties, keys=a.key)
    pin = cid(reference_pack(objects))
    if a.expect_pin is not None and pin != a.expect_pin:
        raise ValueError("selection changed since preview")
    if a.requested is not None:
        objects = selection.requested_files(objects, pin, load(a.requested, 8 << 20))
    sizes = inventory(objects)
    report = {"pin": pin, "descriptors": len(objects), "unique_hashes": len(sizes),
              "source_bytes": sum(sizes.values()), "included_bytes": 0}
    if a.pack is not None:
        c.pack_selected(a.pack, objects, a.full)
    elif a.publish is not None:
        bucket = exchange.open_bucket(a.publish, a.endpoint)
        exchange.publish_selected(c, bucket, objects, a.full)
    else:
        # Review every descriptor, including source labels and annotation text.
        report["objects"] = objects
    if a.full:
        report["included_bytes"] = report["source_bytes"]
    return report


def run(c, a):
    match a.action:
        case "add":
            print(c.add(a.path, a.label, a.source, a.format))
        case "ref":
            print(c.reference(a.hash, a.size, a.label, a.source, a.format))
        case "hydrate":
            print(c.add(a.path, expected=a.hash))
        case "get":
            obj = c.objects().get(a.id)
            if not obj or obj["kind"] != "file":
                raise ValueError("expected a file object ID")
            with exclusive_output(a.path) as out:
                c.write_content(obj, out)
        case "list":
            for key, obj in c.objects().items():
                row = {"id": key, **obj}
                if obj["kind"] == "file":
                    row["placement"] = c.placement(obj["hash"])
                print(json.dumps(row))
        case "link":
            print(c.link(a.subject, a.relation, a.target, a.note, undirected=a.undirected))
        case "property":
            print(c.annotate(a.subject, a.key, a.value))
        case "show":
            print(json.dumps(patterns.show(c, a.id)))
        case "match":
            if a.explain:
                result = patterns.explain(c, a.pattern, seed=a.seed)
            else:
                hits = ranked(c, a, a.search) if a.search is not None else None
                result = patterns.match(c, a.pattern, seed=a.seed, hits=hits,
                                        via_property=a.via_property)
            print(json.dumps(result, ensure_ascii=False, separators=(",", ":")))
        case "cypher":
            print(cypher_export.export(c, a.path))
        case "tigergraph":
            print(tigergraph.export(c, a.path))
        case "pack":
            requested = load(a.requested, 8 << 20) if a.requested else None
            if a.requested is not None and not isinstance(requested, list):
                raise ValueError("expected requested hashes")
            print(c.pack(a.path, a.full, a.hash, requested))
        case "share":
            print(json.dumps(share_selection(c, a), sort_keys=True))
        case "missing":
            if a.pack is None:
                print(json.dumps(c.missing()))
            else:
                if not Path(a.pack).is_file():
                    raise ValueError("expected a reference pack file")
                with Path(a.pack).open("rb") as src:
                    pin, objects = exchange.read_reference(src)
                print(json.dumps(selection.missing_request(c, objects, pin)))
        case "unpack":
            expected = a.expect_pin
            if a.requested is not None:
                request = load(a.requested, 8 << 20)
                selection.validate_request(request)
                expected = request["reply_pin"]
            print(c.unpack(a.path, expect_pin=expected, require_full=a.requested is not None))
        case "publish":
            print(exchange.publish(c, exchange.open_bucket(a.bucket, a.endpoint), a.full))
        case "pull":
            print(exchange.pull(c, exchange.open_bucket(a.bucket, a.endpoint), a.pin, a.full))
        case "sign-names":
            print(signed_names.sign(c, a.policy_id, a.owner, a.expires, a.signer, a.key_file))
        case "resolve-signed":
            answer = signed_names.lookup(c, a.owner, a.pin, a.name, a.verifier)
            if answer is None:
                raise ValueError("no available answer")
            print(answer)
        case "resolve":
            answer = resolve(load(a.policy, 1 << 20), a.owner, a.name, set(c.objects()))
            if answer is None:
                raise ValueError("no available answer")
            print(answer)
        case "search":
            print(json.dumps(ranked(c, a, a.query)))
        case "query" | "triples":
            store = project(c, expand=a.json_fields, verifier=a.verifier)
            if a.action == "triples":
                data = store.dump(format=RdfFormat.N_TRIPLES, from_graph=DefaultGraph())
            else:
                if a.search is not None:
                    add_hits(store, ranked(c, a, a.search))
                result = query(store, a.sparql)
                fmt = (QueryResultsFormat.JSON if isinstance(result, (QuerySolutions, QueryBoolean))
                       else RdfFormat.N_TRIPLES)
                data = result.serialize(format=fmt)
            sys.stdout.buffer.write(data)


def main():
    p = parser()
    args = p.parse_args()
    if args.action in ("query", "match", "share") and args.search is None and (
        args.vectors is not None or args.atlas_binary is not None or args.embed_local is not None
    ):
        p.error("--vectors, --embed-local and --atlas-binary require --search")
    try:
        if args.action == "unpack" and args.expect_pin is not None:
            digest(args.expect_pin)
        if args.action == "share":
            selection.validate_expansion(args.aliases, args.properties, args.key)
            if args.root is not None:
                selection.validate_roots(args.root)
                if any(x is not None for x in (args.seed, args.search, args.via_property)):
                    p.error("search options require --match")
            if args.expect_pin is not None:
                digest(args.expect_pin)
            if args.endpoint is not None and args.publish is None:
                p.error("--endpoint requires --publish")
            if args.full and args.pack is None and args.publish is None:
                p.error("--full requires --pack or --publish")
            if args.requested is not None and (args.pack is None or not args.full):
                p.error("--requested requires --pack and --full")
            for value in (args.pack, args.publish, args.requested):
                if value is not None and not value.strip():
                    p.error("expected a nonempty share destination or request path")
        if args.action in ("match", "share") and args.pattern is not None:
            args.pattern = match_syntax.parse(args.pattern)
            if args.action == "share":
                selection.validate_projection(args.pattern)
            if args.search is None:
                if args.seed is not None or args.via_property is not None:
                    p.error("--seed and --via-property require --search")
            else:
                if not args.search.strip() or len(args.search.encode()) > 4096 \
                        or len(set(args.search.casefold().split())) > 32:
                    p.error("--search requires 1 to 32 terms and at most 4096 UTF-8 bytes")
                if args.seed is None:
                    args.seed = args.pattern.left
                patterns.validate_search(args.pattern, args.seed, args.via_property)
        if args.action == "property":
            args.value = decode(args.value.encode())
        with closing(Collection(args.store, args.inline)) as collection:
            run(collection, args)
    except (OSError, ValueError, KeyError, RuntimeError, SyntaxError, RecursionError,
            sqlite3.Error, subprocess.SubprocessError) as error:
        p.exit(1, f"{p.prog}: {error}\n")


if __name__ == "__main__":
    main()
