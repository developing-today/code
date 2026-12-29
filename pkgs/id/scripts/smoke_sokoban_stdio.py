"""Check the existing native Sokoban adapter on the Loading Dock episode."""

from pathlib import Path
import re
import subprocess
import sys


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    commands = ("new 0", "lu", "l", "undo", "lll", "r", "restart")
    run = subprocess.run(
        [str(binary)], input="\n".join(commands) + "\n", text=True,
        capture_output=True, check=True, timeout=20,
    )
    frames = [part.splitlines() for part in
              re.split(r"(?m)(?=^SOKOBAN episode )", run.stdout)
              if part.startswith("SOKOBAN episode ")]
    assert len(frames) == len(commands) + 1, frames
    _, fresh, refused, pushed, undone, solved, after_win, restarted = frames
    assert fresh[0] == "SOKOBAN episode 1/7 Loading Dock seed=0", fresh
    assert fresh[1:4] == ["########", "#.  $@ #", "########"], fresh
    assert "Moves 0 - pushes 0 - crates on goals 0/1" in fresh, fresh
    # The first step in lu can push; the second hits a wall. Nothing
    # from the rejected batch may appear in the next public frame.
    assert refused == fresh, refused
    assert pushed[2] == "#. $@  #", pushed
    assert "Moves 1 - pushes 1 - crates on goals 0/1" in pushed, pushed
    assert undone == fresh, undone
    assert solved[2] == "#*@    #", solved
    assert "Moves 3 - pushes 3 - crates on goals 1/1" in solved, solved
    assert "EPISODE CLEARED in 3 moves. Type episode 2 for the next one." in solved, solved
    assert any(line.startswith("Best moves: 1:3 ") for line in solved), solved
    assert after_win == solved, after_win
    assert restarted[1:5] == fresh[1:5], restarted
    assert any(line.startswith("Best moves: 1:3 ") for line in restarted), restarted
    print("ID_SOKOBAN_STDIO_REFERENCE_OK")


if __name__ == "__main__":
    main()
