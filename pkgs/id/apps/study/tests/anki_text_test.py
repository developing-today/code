"""Oracle: Anki Basic text import's declared delimiter and first-field identity."""
import csv
import io
import json
import subprocess
import sys
import unittest
from pathlib import Path

CONVERTER = Path(__file__).resolve().parents[1] / "tools" / "anki_text.py"


def convert(cards):
    return subprocess.run(
        [sys.executable, str(CONVERTER)],
        input=json.dumps({"v": 1, "cards": cards}).encode(),
        capture_output=True,
        check=False,
    )


class AnkiTextTest(unittest.TestCase):
    def test_literals_and_quoting(self):
        front = '#Literal "quote"\tµ'
        back = "first\nsecond <b>literal</b>"
        result = convert([{"id": "card-1", "front": front, "back": back}])
        self.assertEqual(result.returncode, 0, result.stderr)
        lines = io.StringIO(result.stdout.decode(), newline="")
        self.assertEqual(lines.readline(), "#separator:Tab\n")
        self.assertEqual(lines.readline(), "#html:false\n")
        self.assertEqual(list(csv.reader(lines, delimiter="\t")), [[front, back]])

    def test_invalid_final_card_writes_nothing(self):
        good = {"id": "1", "front": "Question", "back": "Answer"}
        for bad in [dict(good, id="2"), dict(good, front="B", due_day=1)]:
            with self.subTest(bad=bad):
                result = convert([good, bad])
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, b"")


if __name__ == "__main__":
    unittest.main()
