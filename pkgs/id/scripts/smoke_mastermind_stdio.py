"""Check the native Mastermind line host without reading its model state."""

from pathlib import Path
import re
import subprocess
import sys


def main():
    executable = Path(sys.argv[1]).resolve(strict=True)
    moves = ("new 3", "guess RGB", "guess RRRR", "g g 1 y y",
             "guess PGGY", "guess RRRR", "restart")
    console = subprocess.run(
        [str(executable)], input="\n".join(moves) + "\n", text=True,
        capture_output=True, check=True, timeout=20,
    )
    frames = [part.splitlines() for part in
              re.split(r"(?m)(?=^MASTERMIND code=)", console.stdout)
              if part.startswith("MASTERMIND code=")]
    assert len(frames) == 1 + len(moves), frames
    _, fresh, invalid, first, second, won, refused, restarted = frames
    for frame, count in ((fresh, 0), (invalid, 0), (first, 1), (second, 2), (restarted, 0)):
        assert frame[0] == f"MASTERMIND code=3 guesses={count}/10 in_progress", frame
        assert any(line.strip() == "secret: ????" for line in frame), frame
        assert not any("PGGY" in line for line in frame), frame
    assert "ERROR: wrong_length 3 need 4" in invalid, invalid
    assert "GUESS 1 RRRR: 0 black 0 white" in first, first
    assert "1 black 1 white" in second[-1], second
    assert won[0] == refused[0] == "MASTERMIND code=3 guesses=3/10 won", (won, refused)
    assert any(line.strip() == "secret: PGGY" for line in won), won
    assert "WON in 3 guesses: PGGY" in won, won
    assert "ERROR: game_over won" in refused, refused
    assert refused[:-1] == won[:-1], (won, refused)
    print("ID_MASTERMIND_STDIO_REFERENCE_OK")


if __name__ == "__main__":
    main()
