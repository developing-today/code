#!/usr/bin/env python3
"""Expects for the Atlas Notes arcade challenge (run: python3 verify_challenge.py)."""
import json

import challenge as c

ANSWERS = ["orchard", "note-a", "r2", "no", "TextQuoteSelector",
           "access", "no", "unavailable"]

# Win path: play all eight rounds to completion.
state = c.new_game()
assert state["lives"] == 3 and state["phase"] == "playing"
assert "Round 1" in c.prompt(state)
for i, text in enumerate(ANSWERS):
    state, msg = c.answer(state, text)
    assert "Correct!" in msg, msg
    state, msg = c.next_round(state)
assert state["phase"] == "won" and state["correct"] == 8
assert state["score"] == c.max_score() and c.grade(state) == "S"
assert "You win! Grade S" in c.prompt(state)
assert state["best_streak"] == 8

# Hint halves a round; answering/next out of turn are refused, not crashes.
state = c.new_game()
state, msg = c.next_round(state)
assert "Answer the current round first" in msg
state, msg = c.hint(state)
assert "Hint" in msg and state["hint_used"] is True
state, msg = c.answer(state, "  ORCHARD ")
assert state["score"] == 50 and state["streak"] == 1

# Lose path: three wrong answers end the game with a grade.
state = c.new_game()
for _ in range(3):
    state, msg = c.answer(state, "quasarzz")
    if state["phase"] == "feedback":
        state, _ = c.next_round(state)
assert state["phase"] == "lost" and state["lives"] == 0 and state["streak"] == 0
assert "you lose" in c.prompt(state) and c.grade(state) == "F"
state, msg = c.answer(state, "orchard")  # finished games stay finished
assert state["phase"] == "lost"

# DANGER is shown on the last life and in the final rounds' text.
state = c.restore({"round": 6, "lives": 1, "score": 10})
assert "DANGER" in c.prompt(state)

# Snapshot round-trip (through real JSON) preserves a mid-game state.
state = c.new_game()
state, _ = c.answer(state, "orchard")
state, _ = c.next_round(state)
state, _ = c.hint(state)
snap = json.loads(json.dumps(c.snapshot(state)))
assert snap["format"] == "id.atlas-challenge.v2"
assert c.restore(snap) == state

# Legacy snapshots restore: v1 dict, bare score, empty, and clamped junk.
legacy = c.restore({"score": 250, "round": 2})
assert legacy["score"] == 250 and legacy["round"] == 2 and legacy["lives"] == 3
assert c.restore({"score": 100})["phase"] == "playing"
assert c.restore({}) == c.new_game()
clamped = c.restore({"round": 99, "lives": -5, "score": "lots", "phase": "bogus"})
assert clamped["round"] == c.TOTAL - 1 and clamped["lives"] == 0
assert clamped["score"] == 0 and clamped["phase"] == "lost"
try:
    c.restore([1, 2])
    raise AssertionError("non-object snapshot accepted")
except ValueError:
    pass

print("verify_challenge: all expects passed")
