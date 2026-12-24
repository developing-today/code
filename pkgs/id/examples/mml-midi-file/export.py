"""Convert a small MML text file to a Standard MIDI File using the native player."""
# Drives the native x64musl `mml-midi` binary built on the 3-callback
# stdio ABI (`roc_init`, `roc_update`, `roc_view`) in `../roc-stdio/platform.roc`
# (distinct from the 16-export wasm32 `plaza_*` ABI in `../roc-world/ABI.md`
# and the 14-export wasm32 `web_*` ABI in `../roc-web-wasm/ABI.md`).

import argparse
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--bpm", type=int, default=120)
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--gap-ticks", type=int, default=0)
    parser.add_argument("--transpose", type=int, default=0, help="shift pitch by signed semitones")
    parser.add_argument("--binary", type=Path, default=Path(__file__).with_name("mml-midi"))
    args = parser.parse_args()
    if not 20 <= args.bpm <= 400:
        parser.error("tempo must be between 20 and 400 BPM")
    if not 1 <= args.repeat <= 128 or not 0 <= args.gap_ticks <= 12288:
        parser.error("repeat must be 1-128 and gap must be 0-12288 ticks")
    if not -127 <= args.transpose <= 127:
        parser.error("pitch shift must be between -127 and 127 semitones")
    if args.repeat == 1 and args.gap_ticks:
        parser.error("a gap requires at least two copies")
    try:
        with args.source.open("rb") as source:
            raw = source.read(513)
        if len(raw) > 512:
            parser.error("source exceeds 512 bytes")
        score = raw.decode("utf-8").replace("\r", " ").replace("\n", " ")
        prefix = str(args.bpm) if args.repeat == 1 else f"{args.bpm}:{args.repeat}:{args.gap_ticks}"
        if args.transpose:
            prefix = f"{args.bpm}:{args.repeat}:{args.gap_ticks}:{args.transpose}"
        run = subprocess.run(
            [str(args.binary.resolve(strict=True))], input=f"{prefix}:{score}\n",
            check=True, capture_output=True, text=True, timeout=15,
        )
        lines = run.stdout.splitlines()
        if len(lines) != 2 or lines[0] != "READY mml-midi":
            parser.error("the native exporter returned an unexpected response")
        if not lines[1].startswith("MIDI "):
            parser.error(lines[1].removeprefix("ERROR "))
        data = bytes.fromhex(lines[1].removeprefix("MIDI "))
        if len(data) < 22 or data[:14] != b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x00\x10":
            parser.error("the native exporter returned an invalid MIDI header")
        if data[14:18] != b"MTrk" or int.from_bytes(data[18:22], "big") != len(data) - 22:
            parser.error("the native exporter returned an invalid MIDI track")
        with args.destination.open("xb") as destination:
            destination.write(data)
    except (OSError, UnicodeError, ValueError, subprocess.SubprocessError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
