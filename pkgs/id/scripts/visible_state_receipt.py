"""Validate the four-cell visible-state experiment receipt, not the experiment."""
import argparse
import json
import os
from pathlib import Path
import re
import stat

SHAPES = ("small", "large")
HISTORIES = ("short", "long")
MAX_BYTES = 256 * 1024
HEX256 = re.compile("[0-9a-f]{64}")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def obj(value, keys, message):
    require(isinstance(value, dict) and set(value) == set(keys), message)


def uint(value):
    return type(value) is int and 0 <= value <= 2**53 - 1


def digest(value):
    return isinstance(value, str) and HEX256.fullmatch(value) is not None


def _object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            # Boundary (#23973): never interpolate the raw key -- a
            # newline-bearing key forges a verdict line and a
            # surrogate key breaks encoding of the diagnostic.
            raise ValueError("duplicate receipt key")
        result[key] = value
    return result


def _constant(name):
    raise ValueError(f"invalid receipt constant: {name}")


def _text(value):
    # Boundary: host/process ids were also unbounded in length, and
    # accepted embedded control characters / padding (#23833) — an id
    # carrying a newline can forge verdict lines, and a padded id is
    # a second spelling of the same identity.
    return (isinstance(value, str) and bool(value) and value == value.strip()
            and len(value) <= 256
            and not any(ord(ch) < 0x20 or ord(ch) == 0x7F
                        or 0xD800 <= ord(ch) <= 0xDFFF for ch in value))


def _refuse_surrogates(value):
    if isinstance(value, str):
        require(not any(0xD800 <= ord(ch) <= 0xDFFF for ch in value),
                "receipt text contains a lone surrogate")
    elif isinstance(value, list):
        for item in value:
            _refuse_surrogates(item)
    elif isinstance(value, dict):
        for key, item in value.items():
            _refuse_surrogates(key)
            _refuse_surrogates(item)


def loads(encoded):
    """Parse receipt JSON, refusing ambiguous duplicate keys at any level."""
    require(isinstance(encoded, (str, bytes, bytearray)), "expected receipt JSON")
    require(len(encoded) <= MAX_BYTES, "receipt is too large")
    try:
        parsed = json.loads(encoded, object_pairs_hook=_object,
                            parse_constant=_constant)
        _refuse_surrogates(parsed)
    except RecursionError:
        raise ValueError("receipt JSON is nested too deeply") from None
    except (UnicodeDecodeError, UnicodeEncodeError):
        raise ValueError("receipt is not valid UTF-8 JSON") from None
    return parsed


def validate(receipt):
    obj(receipt, ("version", "guest_sha256", "host", "cells"), "invalid receipt fields")
    require(type(receipt["version"]) is int and receipt["version"] == 1, "unsupported version")
    require(digest(receipt["guest_sha256"]), "guest digest must name the pinned artifact")
    require(_text(receipt["host"]), "host is missing")
    cells = receipt["cells"]
    require(isinstance(cells, list) and len(cells) == 4, "expected four experiment cells")

    coordinates, processes, history_steps, outputs = set(), set(), {}, {}
    for cell in cells:
        obj(cell, ("shape", "history", "history_steps", "processes"), "invalid cell fields")
        shape, history = cell["shape"], cell["history"]
        require(shape in SHAPES and history in HISTORIES, "unknown experiment cell")
        require((shape, history) not in coordinates, "duplicate experiment cell")
        coordinates.add((shape, history))
        steps = cell["history_steps"]
        require(uint(steps), "invalid history length")
        require(history_steps.setdefault(history, steps) == steps, "history length changed across shapes")
        runs = cell["processes"]
        require(isinstance(runs, list) and len(runs) == 3, "expected three fresh processes per cell")
        for run in runs:
            obj(run, ("id", "guest_sha256", "samples"), "invalid process fields")
            identity = run["id"]
            require(_text(identity), "process identifier is missing")
            require(identity not in processes, "process identifier reused")
            processes.add(identity)
            require(run["guest_sha256"] == receipt["guest_sha256"], "guest changed between processes")
            samples = run["samples"]
            require(isinstance(samples, list) and len(samples) == 5, "expected five timed pairs per process")
            for sample in samples:
                fields = ("view_sha256", "layout_sha256", "view_fuel", "layout_fuel", "view_ns", "layout_ns")
                obj(sample, fields, "invalid sample fields")
                view, layout = sample["view_sha256"], sample["layout_sha256"]
                require(digest(view) and digest(layout), "sample output digests are missing")
                require(all(uint(sample[field]) for field in fields[2:]), "invalid fuel or elapsed time")
                require(outputs.setdefault(shape, (view, layout)) == (view, layout),
                        "rendered output diverged within a shape")
    require(history_steps["short"] < history_steps["long"], "history lengths must differ")
    require(outputs["small"] != outputs["large"], "both shapes produced the same outputs")
    return len(processes), 5 * len(processes)


def read_receipt(path):
    """Read the receipt bytes, refusing non-regular files (#23833).

    Stat before opening, like the sibling validators: opening a FIFO
    blocks forever, and a directory or device must fail closed with
    a diagnostic instead of a hang or a leaked OSError shape.
    """
    if not isinstance(path, (str, os.PathLike)):
        raise ValueError("receipt path must be a filesystem path")
    text = os.fspath(path)
    if not isinstance(text, str) or not text or "\x00" in text:
        raise ValueError("receipt path must be a non-empty filesystem path")
    try:
        size = len(text.encode("utf-8"))
    except UnicodeEncodeError:
        raise ValueError("receipt path must be a non-empty filesystem path") from None
    if size > 4096:
        raise ValueError("receipt path must be at most 4096 bytes")
    try:
        mode = Path(text).stat().st_mode
    except OSError:
        raise ValueError("receipt path must be a regular file") from None
    if not stat.S_ISREG(mode):
        raise ValueError("receipt path must be a regular file")
    try:
        with Path(text).open("rb") as stream:
            return stream.read(MAX_BYTES + 1)
    except OSError:
        raise ValueError("receipt path must be a readable regular file") from None


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("receipt", type=Path)
    args = parser.parse_args()
    try:
        encoded = read_receipt(args.receipt)
        require(len(encoded) <= MAX_BYTES, "receipt is too large")
        processes, pairs = validate(loads(encoded))
    except (OSError, ValueError, RecursionError) as error:
        parser.exit(2, f"invalid experiment receipt: {error}\n")
    print(f"Validated structure for {processes} processes and {pairs} timed view/layout pairs")


if __name__ == "__main__":
    main()
