"""Check the real two-day restoration and cellar outcome."""
from pathlib import Path
import re
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
commands = ("cellar", "repair", "tomorrow", "forage", "repair", "repair", "story",
            "forage", "tomorrow", "batch", "forage", "repair", "cellar", "restart", "quit")
def play(commands):
    run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     text=True, check=True, capture_output=True, timeout=20)
    frames = [block.splitlines() for block in re.split(r"(?m)(?=^DRAGON INN )", run.stdout)
              if block.startswith("DRAGON INN ")]
    assert len(frames) == len(commands) + 1 and all(len(f) == 4 for f in frames), frames
    return frames

frames = play(commands)
assert frames[0][:3] == ["DRAGON INN day=1 turns=3 cellar=locked",
                         "coins=3 wood=0 herbs=0 renown=0", "repair=ready story=ready"], frames
assert all(f[:3] == frames[0][:3] for f in frames[1:4]), frames
assert frames[1][-1].startswith("CELLAR LOCKED") and frames[2][-1] == "Repair needs two wood.", frames
assert frames[3][-1] == "Use your remaining turns first.", frames
assert frames[5][:3] == ["DRAGON INN day=1 turns=1 cellar=locked",
                         "coins=6 wood=0 herbs=1 renown=2", "repair=used story=ready"], frames
assert frames[6][:-1] == frames[5][:-1] and frames[6][-1] == "Already done today.", frames
assert frames[8][:-1] == frames[7][:-1] and frames[8][-1] == "No turns left. Type tomorrow.", frames
assert frames[9][:3] == ["DRAGON INN day=2 turns=3 cellar=locked",
                         "coins=4 wood=0 herbs=1 renown=3", "repair=ready story=ready"], frames
assert frames[12][:2] == ["DRAGON INN day=2 turns=0 cellar=open", "coins=11 wood=0 herbs=1 renown=5"], frames
assert frames[13][:3] == frames[12][:3] and frames[13][-1].startswith("CELLAR OPEN."), frames
assert frames[14] == frames[0] and frames[15][-1] == "BYE dragon-inn", frames
print("ID_DRAGON_INN_NATIVE_OK")

resume = play(("forage", "repair", "save", "restart", "load DI1:1:1:6:0:1:2:1",
               "repair", "load DI1:1:3:6:0:1:2:1", "load DI2:1:1:6:0:1:2:1",
               "story", "save", "restart", "load DI1:1:0:4:0:1:3:3",
               "tomorrow", "batch", "forage", "repair", "save",
               "restart", "load DI1:2:0:11:0:1:5:1", "cellar", "quit"))
assert resume[3][-1] == "DI1:1:1:6:0:1:2:1", resume
assert resume[4] == frames[0] and resume[5][:-1] == frames[5][:-1], resume
assert resume[6][:-1] == resume[5][:-1] and resume[6][-1] == "Already done today.", resume
assert all(f[:-1] == resume[5][:-1] and f[-1] == "ERROR invalid DI1 checkpoint."
           for f in resume[7:9]), resume
assert resume[10][-1] == "DI1:1:0:4:0:1:3:3" and resume[12][:-1] == frames[7][:-1], resume
assert resume[13:17] == frames[9:13], resume
assert resume[17][-1] == "DI1:2:0:11:0:1:5:1" and resume[18] == frames[0], resume
assert resume[19][:-1] == frames[12][:-1] and resume[20] == frames[13], resume
assert resume[21][-1] == "BYE dragon-inn", resume
print("ID_DRAGON_INN_CHECKPOINT_OK")

orders = play(("orders", "dispatch provisions") + commands[:12] +
              ("tomorrow", "orders", "dispatch crates", "forage", "forage",
               "dispatch provisions", "dispatch preserves", "save", "quit"))
assert orders[1][:-1] == orders[0][:-1] and orders[1][-1].startswith("CELLAR LOCKED."), orders
assert orders[2][:-1] == orders[0][:-1] and orders[2][-1].startswith("CELLAR LOCKED."), orders
assert orders[15][0] == "DRAGON INN day=3 turns=3 cellar=open", orders
assert orders[16][:-1] == orders[15][:-1], orders
assert orders[16][-1] == ("ORDERS (one turn each): provisions 2 wood + 1 herbs -> 7 coins. "
                          "preserves 0 wood + 2 herbs -> 9 coins. crates 3 wood + 0 herbs -> 6 coins."), orders
assert orders[17][:-1] == orders[15][:-1] and orders[17][-1] == "Not enough supplies for that order.", orders
assert orders[20][:3] == ["DRAGON INN day=3 turns=0 cellar=open",
                          "coins=18 wood=2 herbs=2 renown=5", "repair=ready story=ready"], orders
assert orders[20][-1] == "ORDER SENT." and orders[21][:-1] == orders[20][:-1], orders
assert orders[21][-1] == "No turns left. Type tomorrow.", orders
assert orders[22][-1] == "DI1:3:0:18:2:2:5:0" and orders[23][-1] == "BYE dragon-inn", orders
print("ID_DRAGON_INN_CELLAR_NATIVE_OK")

journal = play(("journal", "save", "forage", "journal", "repair", "journal",
                "load DI1:2:0:11:0:1:5:1", "journal", "tomorrow", "forage", "journal",
                "dispatch provisions", "journal", "save", "quit"))
assert journal[1][-1] == "JOURNAL: Cellar renown 0/4 active; Repair today 0/1 active; Story tonight 0/1 ready", journal
assert journal[1][:-1] == journal[0][:-1] and journal[2][-1] == "DI1:1:3:3:0:0:0:0", journal
assert journal[4][-1].startswith("JOURNAL: Cellar renown 0/4 active; Repair today 0/1 ready"), journal
assert "Cellar renown 2/4 active; Repair today 1/1 done" in journal[6][-1], journal
assert journal[8][-1].startswith("JOURNAL: Cellar renown 4/4 done") and journal[8][-1].endswith("Fillable commissions 0/3 active"), journal
assert journal[11][:-1] == journal[10][:-1] and journal[11][-1].endswith("Fillable commissions 2/3 ready"), journal
assert journal[12][-1] == "ORDER SENT." and journal[13][-1].endswith("Fillable commissions 0/3 active"), journal
assert journal[13][:-1] == journal[12][:-1] and journal[14][-1] == "DI1:3:1:18:0:1:5:0", journal
print("ID_DRAGON_INN_JOURNAL_NATIVE_OK")
