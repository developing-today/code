"""Run the bounded, fresh-process Territory guest cost comparison."""
import argparse
import json
import os
from pathlib import Path
from statistics import median
import subprocess

from visible_state_receipt import validate

PREFIX = "ID_VISIBLE_PROCESS "
ROOT = Path(__file__).resolve().parents[1]
COMMAND = [
    "cargo", "test", "--locked", "--manifest-path", str(ROOT / "Cargo.toml"),
    "-p", "id-worlds", "--features", "sandbox", "--lib", "visible_state_pilot_one_process",
    "--", "--ignored", "--nocapture",
]
CELLS = [("small", "short"), ("large", "long"), ("small", "long"), ("large", "short")]
STEPS = {"short": 2, "long": 128}


def run_cell(shape, history):
    env = os.environ | {"ID_VISIBLE_SHAPE": shape, "ID_VISIBLE_HISTORY": history}
    result = subprocess.run(COMMAND, env=env, stdout=subprocess.PIPE, text=True, check=True)
    lines = [line.split(PREFIX, 1)[1] for line in result.stdout.splitlines() if PREFIX in line]
    if len(lines) != 1:
        raise ValueError(f"{shape}/{history} did not produce exactly one process receipt")
    return json.loads(lines[0])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    by_cell = {key: [] for key in CELLS}
    # Alternate the traversal order; process start and compilation time
    # are outside Rust's timed calls.
    for repeat in range(3):
        order = CELLS if repeat % 2 == 0 else list(reversed(CELLS))
        for shape, history in order:
            by_cell[shape, history].append(run_cell(shape, history))
    guest = by_cell[CELLS[0]][0]["guest_sha256"]
    receipt = {
        "version": 1,
        "guest_sha256": guest,
        "host": args.host,
        "cells": [
            {"shape": shape, "history": history, "history_steps": STEPS[history],
             "processes": results}
            for (shape, history), results in by_cell.items()
        ],
    }
    processes, samples = validate(receipt)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(receipt, output, indent=2)
        output.write("\n")
    print(f"ID_VISIBLE_STATE_PILOT_OK processes={processes} sample_pairs={samples} guest={guest}")
    for (shape, history), results in by_cell.items():
        for process in results:
            pairs = process["samples"]
            print(json.dumps({
                "shape": shape,
                "history": history,
                "process": process["id"],
                "view_fuel": [sample["view_fuel"] for sample in pairs],
                "layout_fuel": [sample["layout_fuel"] for sample in pairs],
                "view_median_ns": median(sample["view_ns"] for sample in pairs),
                "layout_median_ns": median(sample["layout_ns"] for sample in pairs),
            }, sort_keys=True))


if __name__ == "__main__":
    main()
