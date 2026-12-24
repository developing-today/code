#!/usr/bin/env python3
"""Capture public REST audit evidence. Contract: collect.py OUT ENDPOINT...;
argparse validates all arguments before writes or subprocesses. Read-only calls
use fleet gh exclusively. OUT is a new or existing evidence directory. Endpoint
names map deterministically to JSON filenames; all raw response bytes are kept.
"""

import argparse
import concurrent.futures
import pathlib
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=pathlib.Path)
    parser.add_argument("endpoints", nargs="*")
    parser.add_argument("--args-endpoint", action="append", default=[])
    args = parser.parse_args()
    args.endpoints.extend(args.args_endpoint)
    args.out.mkdir(parents=True, exist_ok=True)

    def capture(endpoint):
        name = (
            endpoint.replace("/", "_")
            .replace("?", "_")
            .replace("&", "_")
            .replace("=", "-")
            + ".json"
        )
        result = subprocess.run(
            ["fleet", "gh", "api", endpoint], capture_output=True, timeout=90
        )
        (args.out / name).write_bytes(result.stdout)
        if result.returncode:
            (args.out / (name + ".stderr")).write_bytes(result.stderr)
            return {
                "endpoint": endpoint,
                "exit": result.returncode,
                "error": result.stderr.decode(),
            }
        return {"endpoint": endpoint, "bytes": len(result.stdout)}

    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as executor:
        for row in executor.map(capture, args.endpoints):
            print(row, flush=True)


if __name__ == "__main__":
    main()
