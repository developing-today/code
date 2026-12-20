"""Drive the native Go adapter through a known line-mode game.

Pass an already built apps/go/stdio/go-stdio binary. This is a local
protocol fixture run on Fleet, not a probe of a live host.
"""

import json
from pathlib import Path
import subprocess
import sys


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    commands = ("01", "00", "10", "records", "00", "01", "records", "pass",
                "pass", "records", "reset", "records", "quit")
    run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                         text=True, capture_output=True, check=True, timeout=20)
    lines = run.stdout.splitlines()
    assert len(lines) == len(commands) + 1, lines
    assert lines[:4] == [
        "READY go turn=X plays=0",
        "OK go move=01 turn=O plays=1",
        "OK go move=00 turn=X plays=2",
        "OK go move=10 turn=O plays=3",
    ], lines[:4]
    capture = json.loads(lines[4])
    assert capture["board"] == "-X-------X" + "-" * 71, capture
    assert (capture["turn"], capture["passes"], capture["plays"]) == ("O", 0, 3), capture
    assert lines[5:7] == [
        "ERR: move refused 00 turn=O plays=3",
        "ERR: move refused 01 turn=O plays=3",
    ], lines[5:7]
    assert json.loads(lines[7]) == capture, lines[7]
    assert lines[8:10] == [
        "OK go move=pass turn=X plays=4",
        "OK go move=pass turn=- plays=5",
    ], lines[8:10]
    result = json.loads(lines[10])
    assert result["board"] == capture["board"], result
    assert (result["turn"], result["passes"], result["plays"], result["winner"]) == ("-", 2, 5, "X"), result
    assert result["app_result"]["outcome"] == "X", result
    assert lines[11] == "RESET go turn=X plays=0", lines[11]
    reset = json.loads(lines[12])
    assert reset["board"] == "-" * 81, reset
    assert (reset["turn"], reset["passes"], reset["plays"], reset["winner"]) == ("X", 0, 0, ""), reset
    assert lines[13] == "BYE go turn=X plays=0", lines[13]
    print("ID_GO_STDIO_REFERENCE_OK")


if __name__ == "__main__":
    main()
