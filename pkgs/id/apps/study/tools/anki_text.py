"""Convert one public Study Cards deck on stdin to UTF-8 Anki Basic notes on stdout.

Usage: python3 anki_text.py < deck.json > study-notes.txt
Only the two public note fields are written. The app's card IDs, study days,
and schedules are outside Anki's two-field Basic note type.
"""

import argparse
import csv
import io
import json
import sys


def anki_notes(deck):
    if not isinstance(deck, dict) or not isinstance(deck.get("cards"), list):
        raise ValueError("Expected a public deck with a cards array")
    if set(deck) != {"v", "cards"} or type(deck["v"]) is not int or deck["v"] != 1:
        raise ValueError("Expected an ID public deck v1 containing only its version and cards")
    if not deck["cards"]:
        raise ValueError("The deck has no cards")
    output = io.StringIO(newline="")
    output.write("#separator:Tab\n#html:false\n")
    writer = csv.writer(output, delimiter="\t", lineterminator="\n", quoting=csv.QUOTE_ALL)
    fronts = set()
    for number, card in enumerate(deck["cards"], start=1):
        if not isinstance(card, dict) or set(card) != {"id", "front", "back"}:
            raise ValueError(f"Card {number} is missing a public card field or contains private data")
        front, back = card["front"], card["back"]
        if not all(isinstance(field, str) and field.strip() for field in (front, back)):
            raise ValueError(f"Card {number} must have nonempty front and back text")
        # Anki Basic uses the first field to identify notes on import.
        if front in fronts:
            raise ValueError(f"Cards share the same front at card {number}; make prompts distinct before export")
        fronts.add(front)
        writer.writerow((front, back))
    return output.getvalue()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    raw = sys.stdin.buffer.read(1048577)
    if len(raw) > 1048576:
        parser.error("Deck exceeds one MiB")
    try:
        text = anki_notes(json.loads(raw.decode("utf-8")))
    except (ValueError, RecursionError) as exc:
        parser.error(str(exc))
    sys.stdout.buffer.write(text.encode("utf-8"))


if __name__ == "__main__":
    main()
