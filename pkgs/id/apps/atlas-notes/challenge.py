#!/usr/bin/env python3
"""Arcade challenge for Atlas Notes: escalating access-model quiz.

Pure and local: no server, session, grant, or note text is touched, so the
publishing/search/study tool is preserved exactly. Questions use only the
public sample-note facts documented in README.md. Both hosts (terminal and
web, which mirrors this logic) drive the same state machine:

    challenge -> answer TEXT -> next -> answer TEXT -> ... -> won | lost
                     hint (halves that round's points)

Eight rounds, three lives. Points escalate per round plus a streak bonus.
Lives reaching zero loses at once; surviving all eight rounds wins. Either
ending reports a letter grade. Snapshots are plain JSON dicts; legacy v1
snapshots ({"score": ..., "round": ...} or a bare {"score": ...}) restore
with defaults for the newer fields.
"""

ROUNDS = [
    ("Round 1: Which word finds both sample notes when you search?",
     ("orchard",), "It is in both sample sentences."),
    ("Round 2: Which note can Reader A grant to Reader B? (note-a or note-b)",
     ("note-a", "a"), "Note B stays with Reader A."),
    ("Round 3: After the grant, which revision of note-a can Reader B open? (like r2)",
     ("r2", "note-a@r2", "note-a r2"), "The current spring-grafts revision."),
    ("Round 4: Reader B downloaded a copy, then Reader A revoked. "
     "Can revocation recall that copy? (yes or no)",
     ("no", "cannot", "can't", "never"), "Downloaded snapshots stay with recipients."),
    ("Round 5: What selector type does a citation use to quote a passage?",
     ("textquoteselector", "text quote selector"), "From the Web Annotation model."),
    ("Round 6: Revealing a Study Card rechecks what before showing the answer?",
     ("access", "current access", "permission", "grant"),
     "The reader, publication, revision, digest and selector are checked again."),
    ("Round 7 DANGER: A copy-answer file holds the answer in plaintext. "
     "Does revoking the source remove that copy? (yes or no)",
     ("no", "cannot", "can't", "never"), "Anyone with the file can still read it."),
    ("Round 8 DANGER: A note is replaced with identical words. "
     "Is an earlier card reference still available? (available or unavailable)",
     ("unavailable", "no", "not available"),
     "Replacement makes the earlier reference unavailable, even with identical words."),
]
TOTAL = len(ROUNDS)
START_LIVES = 3


def _norm(text):
    return " ".join(str(text).strip().lower().replace("@", " @ ").split()).replace(" @ ", "@")


def new_game():
    return {"round": 0, "score": 0, "streak": 0, "best_streak": 0,
            "lives": START_LIVES, "correct": 0, "phase": "playing",
            "hint_used": False, "last": ""}


def max_score():
    return sum(100 + 50 * i + 25 * i for i in range(TOTAL))


def grade(state):
    ratio = state["score"] / max_score() if max_score() else 0
    for cut, letter in ((0.9, "S"), (0.75, "A"), (0.55, "B"), (0.35, "C"), (0.15, "D")):
        if ratio >= cut:
            return letter
    return "F"


def prompt(state):
    head = (f"Score {state['score']} · Streak {state['streak']} · "
            f"Lives {state['lives']} · Round {min(state['round'] + 1, TOTAL)}/{TOTAL}")
    if state["phase"] == "won":
        return f"{head}\nYou win! Grade {grade(state)}. Type challenge to play again."
    if state["phase"] == "lost":
        return f"{head}\nOut of lives — you lose. Grade {grade(state)}. Type challenge to retry."
    danger = " DANGER: one life left!" if state["lives"] == 1 else ""
    if state["phase"] == "feedback":
        return f"{head}{danger}\n{state['last']}\nType next to continue."
    return f"{head}{danger}\n{ROUNDS[state['round']][0]}\nAnswer with: answer TEXT (or hint)"


def hint(state):
    if state["phase"] != "playing":
        return state, "No hint now: " + prompt(state)
    state = dict(state, hint_used=True)
    return state, "Hint (this round is worth half): " + ROUNDS[state["round"]][2]


def answer(state, text):
    if state["phase"] != "playing":
        return state, prompt(state)
    state = dict(state)
    accepted = {_norm(a) for a in ROUNDS[state["round"]][1]}
    if _norm(text) in accepted:
        points = 100 + 50 * state["round"] + 25 * state["streak"]
        if state["hint_used"]:
            points //= 2
        state["score"] += points
        state["streak"] += 1
        state["best_streak"] = max(state["best_streak"], state["streak"])
        state["correct"] += 1
        state["last"] = f"Correct! +{points} points."
    else:
        state["lives"] -= 1
        state["streak"] = 0
        state["last"] = ("Wrong — that costs a life. Accepted: "
                         + ROUNDS[state["round"]][1][0] + ".")
    state["hint_used"] = False
    if state["lives"] <= 0:
        state["phase"] = "lost"
        state["last"] += " No lives remain."
    else:
        state["phase"] = "feedback"
    return state, prompt(state)


def next_round(state):
    if state["phase"] in ("won", "lost"):
        return state, prompt(state)
    if state["phase"] != "feedback":
        return state, "Answer the current round first.\n" + prompt(state)
    state = dict(state, round=state["round"] + 1, last="")
    state["phase"] = "won" if state["round"] >= TOTAL else "playing"
    if state["phase"] == "won":
        state["round"] = TOTAL - 1
    return state, prompt(state)


def snapshot(state):
    return {"format": "id.atlas-challenge.v2", **{k: state[k] for k in
            ("round", "score", "streak", "best_streak", "lives",
             "correct", "phase", "hint_used", "last")}}


def _int(value, default, low, high):
    try:
        return max(low, min(high, int(value)))
    except (TypeError, ValueError):
        return default


def restore(data):
    """Restore a v2 snapshot, or a legacy v1/bare dict, clamping every field."""
    if not isinstance(data, dict):
        raise ValueError("challenge snapshot must be a JSON object")
    state = new_game()
    state["round"] = _int(data.get("round", 0), 0, 0, TOTAL - 1)
    state["score"] = _int(data.get("score", 0), 0, 0, max_score())
    state["streak"] = _int(data.get("streak", 0), 0, 0, TOTAL)
    state["best_streak"] = _int(data.get("best_streak", state["streak"]), 0, 0, TOTAL)
    state["lives"] = _int(data.get("lives", START_LIVES), START_LIVES, 0, START_LIVES)
    state["correct"] = _int(data.get("correct", 0), 0, 0, TOTAL)
    phase = data.get("phase", "playing")
    state["phase"] = phase if phase in ("playing", "feedback", "won", "lost") else "playing"
    state["hint_used"] = data.get("hint_used") is True
    state["last"] = data["last"] if isinstance(data.get("last"), str) else ""
    if state["lives"] == 0 and state["phase"] in ("playing", "feedback"):
        state["phase"] = "lost"
    return state
