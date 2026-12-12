"""Validate the four-cell visible-state experiment receipt, not the experiment."""
import argparse
import json
from pathlib import Path
import re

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


def label(value):
    # Boundary: host/process ids were unbounded and could carry lone
    # surrogates that no UTF-8 consumer can encode.
    if not isinstance(value, str) or not value.strip() or len(value) > 256:
        return False
    try:
        value.encode("utf-8")
    except UnicodeEncodeError:
        return False
    return True


def digest(value):
    return isinstance(value, str) and HEX256.fullmatch(value) is not None


def _object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate receipt key: {key}")
        result[key] = value
    return result


def _constant(name):
    raise ValueError(f"invalid receipt constant: {name}")


def loads(encoded):
    """Parse receipt JSON, refusing ambiguous duplicate keys at any level."""
    require(isinstance(encoded, (str, bytes, bytearray)), "expected receipt JSON")
    require(len(encoded) <= MAX_BYTES, "receipt is too large")
    try:
        parsed = json.loads(encoded, object_pairs_hook=_object,
                            parse_constant=_constant)
    except (UnicodeDecodeError, UnicodeEncodeError):
        raise ValueError("receipt is not valid UTF-8 JSON") from None
    # A JSON \ud800 escape (or a str input) parses to a lone surrogate
    # that no UTF-8 consumer can encode; refuse it at this boundary.
    stack = [parsed]
    while stack:
        value = stack.pop()
        if isinstance(value, str):
            try:
                value.encode("utf-8")
            except UnicodeEncodeError:
                raise ValueError("receipt is not valid UTF-8 JSON") from None
        elif isinstance(value, dict):
            stack.extend(value)
            stack.extend(value.values())
        elif isinstance(value, list):
            stack.extend(value)
    return parsed


def validate(receipt):
    obj(receipt, ("version", "guest_sha256", "host", "cells"), "invalid receipt fields")
    require(type(receipt["version"]) is int and receipt["version"] == 1, "unsupported version")
    require(digest(receipt["guest_sha256"]), "guest digest must name the pinned artifact")
    require(label(receipt["host"]), "host is missing")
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
            require(label(identity), "process identifier is missing")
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    args = parser.parse_args()
    try:
        with args.receipt.open("rb") as stream:
            encoded = stream.read(MAX_BYTES + 1)
        require(len(encoded) <= MAX_BYTES, "receipt is too large")
        processes, pairs = validate(loads(encoded))
    except (OSError, ValueError, RecursionError) as error:
        parser.exit(2, f"invalid experiment receipt: {error}\n")
    print(f"Validated structure for {processes} processes and {pairs} timed view/layout pairs")


if __name__ == "__main__":
    main()
