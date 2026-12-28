#!/usr/bin/env python3
"""Expects for the Atlas Notes arcade challenge (run: python3 verify_challenge.py)."""
import json

import challenge as c

ANSWERS = ["orchard", "note-a", "r2", "no", "TextQuoteSelector",
           "access", "no", "unavailable"]


def button_labels(state):
    row = [ln for ln in c.prompt(state).splitlines() if ln.startswith("Buttons: ")]
    assert len(row) == 1, c.prompt(state)
    return [label.strip() for label in row[0][len("Buttons: "):].split("|")]


# Win path via typed commands, with case/whitespace canonicalisation.
state, msg = c.dispatch(None, "  CHALLENGE ")
assert state["lives"] == 3 and state["phase"] == "playing" and state["level"] == 1
assert "GOAL:" in msg and "Round 1" in msg
for text in ANSWERS:
    state, msg = c.dispatch(state, f"  Answer   {text}  ")
    assert "Correct!" in msg, msg
    state, msg = c.dispatch(state, "next")
assert state["phase"] == "won" and state["correct"] == 8
assert state["score"] == c.max_score() and c.grade(state) == "S"
assert "You win! Grade S" in c.prompt(state)
assert state["best_streak"] == 8

# Rematch escalates: challenge after a win starts level 2 (2 lives, x2).
state, msg = c.dispatch(state, "challenge")
assert state["level"] == 2 and state["lives"] == 2 and state["score"] == 0
assert "level 2" in msg

# Every Buttons: label works typed bare, in each phase.
for setup in ("playing", "feedback", "won", "lost"):
    probe = c.new_game()
    if setup == "feedback":
        probe, _ = c.answer(probe, ANSWERS[0])
    elif setup == "won":
        for text in ANSWERS:
            probe, _ = c.answer(probe, text)
            probe, _ = c.next_round(probe)
    elif setup == "lost":
        for _ in range(3):
            probe, _ = c.answer(probe, "quasarzz")
            if probe["phase"] == "feedback":
                probe, _ = c.next_round(probe)
    assert probe["phase"] == setup
    for label in button_labels(probe):
        assert label == label.lower() and " " not in label, label
        after, msg = c.dispatch(probe, label)
        assert msg and "Unknown" not in msg, (setup, label, msg)

# Invalid input: extra words/junk get a notice and change nothing.
state = c.new_game()
state, _ = c.answer(state, ANSWERS[0])
before = dict(state)
for junk in ("restart junk", "reset junk", "next please", "hint now",
             "challenge extra", "challenge-snapshot x", "bogus", ""):
    after, msg = c.dispatch(state, junk)
    assert after == before, junk
    assert msg, junk
state, msg = c.dispatch(c.new_game(), "answer")  # bare answer: no life lost
assert state["lives"] == 3 and "No life lost" in msg

# Hints capped and costed, debt at score 0, no refund via restart.
state = c.new_game()
state, msg = c.hint(state)
assert state["score"] == -c.HINT_COST and state["hint_debt"] == c.HINT_COST
state, msg = c.hint(state)  # repeat same round: not charged again
assert state["score"] == -c.HINT_COST and "not charged again" in msg
state, _ = c.answer(state, ANSWERS[0])
assert state["score"] == -c.HINT_COST + 50
for round_no in range(1, 4):
    state, _ = c.next_round(state)
    state, msg = c.hint(state)
    if round_no < 3:
        assert state["hints_used"] == round_no + 1, msg
    else:
        assert "No hints left" in msg and state["hints_used"] == c.HINT_LIMIT
    state, _ = c.answer(state, ANSWERS[round_no])
debt = state["hint_debt"]
assert debt == c.HINT_LIMIT * c.HINT_COST
state, _ = c.dispatch(state, "restart")  # preserves level and debt
assert state["level"] == 1 and state["score"] == -debt and state["hint_debt"] == debt
assert state["round"] == 0 and state["lives"] == 3

# Lose path; wrong guesses never reveal the accepted answer.
state = c.new_game()
for _ in range(3):
    state, msg = c.answer(state, "quasarzz")
    assert "Accepted:" not in msg and ANSWERS[state["round"]] not in msg
    if state["phase"] == "feedback":
        state, _ = c.next_round(state)
assert state["phase"] == "lost" and state["lives"] == 0 and state["streak"] == 0
assert "you lose" in c.prompt(state) and c.grade(state) == "F"
state, msg = c.answer(state, ANSWERS[0])
assert state["phase"] == "lost" and "No round is open" in msg
state, _ = c.dispatch(state, "challenge")  # retry keeps same level
assert state["level"] == 1 and state["phase"] == "playing"

# DANGER on the last life.
state = c.restore({"round": 6, "correct": 4, "score": 10})
assert state["lives"] == 1 and "DANGER" in c.prompt(state)

# Snapshot round-trip; idle snapshot identical to previous format.
idle = c.snapshot(c.new_game())
assert idle == {"format": "id.atlas-challenge.v2", "round": 0, "score": 0,
                "streak": 0, "best_streak": 0, "lives": 3, "correct": 0,
                "phase": "playing", "hint_used": False, "last": ""}
state = c.new_game()
state, _ = c.answer(state, ANSWERS[0])
state, _ = c.next_round(state)
state, _ = c.hint(state)
snap = json.loads(json.dumps(c.snapshot(state)))
assert snap["format"] == "id.atlas-challenge.v2"
assert c.restore(snap) == state

# Legacy snapshots restore.
legacy = c.restore({"score": 250, "round": 2})
assert legacy["score"] == 250 and legacy["round"] == 2 and legacy["lives"] == 3
assert c.restore({"score": 100})["phase"] == "playing"
assert c.restore({}) == c.new_game()
clamped = c.restore({"round": 99, "lives": -5, "score": "lots", "phase": "bogus"})
assert clamped["round"] == c.TOTAL - 1 and clamped["score"] == 0
assert clamped["phase"] == "playing" and clamped["lives"] == 3
try:
    c.restore([1, 2])
    raise AssertionError("non-object snapshot accepted")
except ValueError:
    pass

# Forgery bounded to reachable states; no view injection via `last`.
forged = c.restore({"score": c.max_score(), "round": 0, "phase": "playing",
                    "correct": 8, "lives": 3, "streak": 8})
assert forged["correct"] == 0 and forged["score"] == 0 and forged["streak"] == 0
forged = c.restore({"score": c.max_score(), "round": 2, "phase": "won",
                    "correct": 8, "lives": 3, "last": "You win! Grade S"})
assert forged["phase"] != "won" and forged["score"] <= 100 + 175 + 250
assert "Grade S" not in c.prompt(forged)
forged = c.restore({"score": 500, "round": 1, "correct": 0, "lives": 3})
assert forged["lives"] == 2 and forged["score"] == 0
state, msg = c.dispatch(c.new_game(), "challenge-restore {not json")
assert state["round"] == 0 and "nothing changed" in msg

print("verify_challenge: all expects passed")
