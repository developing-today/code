"""Run the starter voyage through the real terminal binary."""
# Subprocess stdin/stdout smoke harness for the native `roc-stdio` binary;
# invokes no `roc_init`/`roc_update`/`roc_view` callbacks or Wasm32 guest ABI
# exports directly (see `../roc-stdio/platform.roc`, `../roc-stdio/README.md`,
# and `../roc-world/ABI.md`).
from pathlib import Path
import re
import subprocess
import sys

binary = Path(sys.argv[1]).resolve(strict=True)
commands = ("buy ore 6", "go mine", "buy ore 6", "buy food 1", "go garden",
            "sell ore 6", "buy food 6", "go hub", "go mine", "sell food 6",
            "fuel 9", "fuel 8", "sell food 1", "restart", "quit")
def play(commands):
    run = subprocess.run([str(binary)], input="\n".join(commands) + "\n",
                     text=True, check=True, capture_output=True, timeout=20)
    frames = [block.splitlines() for block in re.split(r"(?m)(?=^STAR SECTOR )", run.stdout)
              if block.startswith("STAR SECTOR ")]
    assert len(frames) == len(commands) + 1 and all(len(f) == 5 for f in frames), frames
    return frames

frames = play(commands)
assert frames[0][:4] == ["STAR SECTOR hub milestone=open", "credits=30 fuel=8/9 ore=0 food=0 hold=0/6",
                          "MARKET ore=6/5 food=7/6 fuel=1", "ROUTES hub=0 mine=2 garden=2"], frames
assert frames[1][:-1] == frames[0][:-1] and frames[1][-1] == "Not enough credits.", frames
assert frames[2][2:4] == ["MARKET ore=3/2 food=9/8 fuel=3", "ROUTES hub=2 mine=0 garden=3"], frames
assert frames[3][1] == "credits=12 fuel=6/9 ore=6 food=0 hold=6/6", frames
assert frames[4][:-1] == frames[3][:-1] and frames[4][-1] == "Cargo hold is full.", frames
assert frames[5][2] == "MARKET ore=10/8 food=2/1 fuel=2", frames
assert frames[6][1] == "credits=60 fuel=3/9 ore=0 food=0 hold=0/6", frames
assert frames[9][:-1] == frames[8][:-1] and frames[9][-1] == "Not enough fuel.", frames
assert frames[10][:2] == ["STAR SECTOR hub milestone=complete", "credits=84 fuel=1/9 ore=0 food=0 hold=0/6"], frames
assert frames[11][:-1] == frames[10][:-1] and frames[11][-1] == "Fuel would exceed tank capacity.", frames
assert frames[12][0] == "STAR SECTOR hub milestone=complete" and frames[12][1] == "credits=76 fuel=9/9 ore=0 food=0 hold=0/6", frames
assert frames[13][:-1] == frames[12][:-1] and frames[13][-1] == "Not enough cargo aboard.", frames
assert frames[14] == frames[0] and frames[15][-1] == "BYE star-sector", frames
print("ID_STAR_SECTOR_NATIVE_OK")

token = "SS1|j:mine,b:ore:6,j:garden,s:ore:6,b:food:6,j:hub,s:food:6"
saves = play(("undo", "save") + commands[:10] + (
    "save", "fuel 8", "save", "restart", "load " + token,
    "load SS1|b:ore:6", "load SS1|j:hub", "load SS1|j:mine,b:ore:06",
    "load SS1|j:mine,", "load SS2|-", "load " + token + ",r:8",
    "undo", "undo", "sell food 6", "quit"))
assert saves[1][-1] == "No action to undo." and saves[2][-1] == "SS1|-", saves
assert saves[13][-1] == token, saves
assert saves[15][-1] == token + ",r:8", saves
assert saves[16] == frames[0] and saves[17][:-1] == frames[10][:-1], saves
assert all(f[:-1] == saves[17][:-1] and f[-1] == "ERROR invalid SS1 checkpoint."
           for f in saves[18:23]), saves
assert saves[23][:-1] == frames[12][:-1] and saves[23][-1] == "LOADED SS1", saves
assert saves[24][:-1] == frames[10][:-1] and saves[24][-1] == "UNDONE", saves
assert saves[25][:-1] == frames[8][:-1] and saves[25][-1] == "UNDONE", saves
assert saves[26] == frames[10] and saves[27][-1] == "BYE star-sector", saves
print("ID_STAR_SECTOR_CHECKPOINT_OK")

quoted = play(("go mine", "save", "quote garden ore 6", "quote hub ore 3",
               "quote hub food 7", "save", "undo", "quit"))
assert quoted[3][-1] == "QUOTE buy=18 sale=48 fuel-used=3 replacement=9 margin=+21 projected-credits=60 projected-fuel=3", quoted
assert quoted[4][-1] == "QUOTE buy=9 sale=15 fuel-used=2 replacement=6 margin=0 projected-credits=36 projected-fuel=4", quoted
assert quoted[5][-1] == "ERROR units outside bounds.", quoted
assert all(f[:-1] == quoted[1][:-1] for f in quoted[2:7]), quoted
assert quoted[2][-1] == quoted[6][-1] == "SS1|j:mine", quoted
assert quoted[7][:-1] == frames[0][:-1] and quoted[7][-1] == "UNDONE", quoted
assert quoted[8][-1] == "BYE star-sector", quoted
print("ID_STAR_SECTOR_PREVIEW_NATIVE_OK")

deals = play(("deals", "save", "go mine", "deals", "save", "buy ore 6",
              "deals", "save", "undo", "deals", "save", "quit"))
assert deals[1][-1] == "DEALS: mine food x4 margin=+2 fuel=2; garden ore x5 margin=+8 fuel=2", deals
assert deals[1][:-1] == deals[0][:-1] and deals[2][-1] == "SS1|-", deals
assert deals[4][-1] == "DEALS: hub ore x6 margin=+6 fuel=2; garden ore x6 margin=+21 fuel=3", deals
assert deals[4][:-1] == deals[3][:-1] and deals[5][-1] == "SS1|j:mine", deals
assert deals[7][:-1] == deals[6][:-1] and deals[7][-1] == "No profitable trades from this ship.", deals
assert deals[8][-1] == "SS1|j:mine,b:ore:6" and deals[9][-1] == "UNDONE", deals
assert deals[10] == deals[4] and deals[11][-1] == deals[5][-1], deals
print("ID_STAR_SECTOR_DEALS_NATIVE_OK")

ledger = play(("ledger", "audit " + token + ",r:8", "audit SS1|j:hub", "save",
               "load " + token + ",r:8", "ledger", "audit SS1|-", "save", "undo", "ledger", "quit"))
empty = ("moves=0 jumps=0 purchases=0 sales=0 goods-spent=0 goods-earned=0 "
         "fuel-spent=0 fuel-bought=0 fuel-burned=0 credits=30 fuel=8")
completed = ("moves=8 jumps=3 purchases=2 sales=2 goods-spent=30 goods-earned=84 "
             "fuel-spent=8 fuel-bought=8 fuel-burned=7 credits=76 fuel=9")
assert ledger[1][-1] == "LEDGER " + empty and ledger[2][-1] == "AUDIT " + completed, ledger
assert ledger[3][-1] == "ERROR invalid SS1 checkpoint." and ledger[4][-1] == "SS1|-", ledger
assert all(frame[:-1] == ledger[0][:-1] for frame in ledger[1:5]), ledger
assert ledger[6][-1] == "LEDGER " + completed and ledger[7][-1] == "AUDIT " + empty, ledger
assert ledger[8][-1] == token + ",r:8" and ledger[8][:-1] == ledger[6][:-1], ledger
assert ledger[10][-1].endswith("fuel-spent=0 fuel-bought=0 fuel-burned=7 credits=84 fuel=1"), ledger
print("ID_STAR_SECTOR_LEDGER_NATIVE_OK")

gauges = play(("gauges", "save", "go mine", "buy ore 6", "gauges", "undo", "gauges",
               "load " + token, "gauges", "fuel 8", "gauges", "save", "quit"))
assert gauges[1][-1] == "GAUGES fuel [########.] 8/9 normal; free hold [######] 6/6 full", gauges
assert gauges[1][:-1] == gauges[0][:-1] and gauges[2][-1] == "SS1|-", gauges
assert gauges[5][-1] == "GAUGES fuel [######...] 6/9 normal; free hold [......] 0/6 empty", gauges
assert gauges[7][-1].endswith("free hold [######] 6/6 full"), gauges
assert gauges[9][-1] == "GAUGES fuel [#........] 1/9 critical; free hold [######] 6/6 full", gauges
assert gauges[11][-1].startswith("GAUGES fuel [#########] 9/9 full"), gauges
assert gauges[12][-1] == token + ",r:8", gauges
print("ID_STAR_SECTOR_GAUGES_NATIVE_OK")

route = play(("go mine", "trade mine ore 1", "save", "trade garden ore 7", "save",
              "trade garden ore 6", "save", "ledger", "trade hub food 6", "save",
              "trade mine ore 1", "save", "undo", "save", "load " + token,
              "ledger", "quit"))
half = "SS1|j:mine,b:ore:6,j:garden,s:ore:6"
assert route[2][:-1] == route[1][:-1] and route[2][-1] == "Already docked there.", route
assert route[3][-1] == route[5][-1] == "SS1|j:mine" and route[4][-1] == "ERROR units outside bounds.", route
assert route[6][:-1] == frames[6][:-1] and route[6][-1] == "TRADED: " + quoted[3][-1], route
assert route[7][-1] == half and route[8][-1].startswith("LEDGER moves=4 jumps=2 purchases=1 sales=1"), route
assert route[9][:-1] == frames[10][:-1] and route[10][-1] == token, route
assert route[11][:-1] == route[9][:-1] and route[11][-1] == "Not enough fuel." and route[12][-1] == token, route
assert route[13][:-1] == frames[8][:-1] and route[14][-1] == token.rsplit(",", 1)[0], route
assert route[15][:-1] == frames[10][:-1] and "moves=7 jumps=3 purchases=2 sales=2" in route[16][-1], route
print("ID_STAR_SECTOR_TRADE_NATIVE_OK")

review = play(("go mine", "review garden ore 6", "save", "fuel 1", "confirm", "undo",
               "review garden ore 6", "confirm", "confirm", "save", "review hub food 6",
               "cancel", "confirm", "review hub food 6", "load " + half, "confirm",
               "trade hub food 6", "save", "quit"))
assert review[2][-1] == "REVIEW 6 ore to garden: " + quoted[3][-1] + "; type confirm or cancel.", review
assert review[2][:-1] == review[1][:-1] and review[3][-1] == "SS1|j:mine", review
assert review[5][-1] == "No reviewed trade to confirm." and review[5][:-1] == review[4][:-1], review
assert review[7] == review[2] and review[8][:-1] == frames[6][:-1], review
assert review[9][-1] == "No reviewed trade to confirm." and review[10][-1] == half, review
assert review[12][-1] == "Trade review cleared." and review[13][-1] == review[9][-1], review
assert review[15][-1] == "LOADED SS1" and review[16][-1] == review[9][-1], review
assert review[17][:-1] == frames[10][:-1] and review[18][-1] == token, review
print("ID_STAR_SECTOR_REVIEW_NATIVE_OK")
