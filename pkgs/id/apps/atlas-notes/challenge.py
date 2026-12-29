#!/usr/bin/env python3
"""Arcade challenge for Atlas Notes: escalating access-model quiz.

Pure and local: no server, session, grant, or note text is touched, so the
publishing/search/study tool is preserved exactly. Both hosts (terminal and
web, which mirrors this logic) drive the same state machine through
``dispatch`` (typed commands) or the individual functions:

    challenge -> answer TEXT -> next -> answer TEXT -> ... -> won | lost
                     hint (capped, costed)   restart (same level)

Eight rounds; lives shrink and points multiply as the level rises after a
win. A hint costs points immediately (score may go into debt) and halves
that round; the debt is carried across restart/retry/rematch, so a hint is
never refunded. Wrong answers do not reveal the accepted answer. Either
ending reports a letter grade.

Snapshots are plain JSON dicts. Newer fields (level, hints_used, hint_debt)
are only written when non-default, so an idle snapshot is byte-identical to
the previous format, and legacy snapshots ({"score": ..., "round": ...} or
a bare {"score": ...}) still restore. Restore repairs every field into the
reachable-state envelope (answered/correct/lives/score must agree), which
bounds snapshot forgery to states a real game could have reached.
"""
import json
import re

ROUNDS = [
    ("Round 1: Which word finds both sample notes when you search?",
     ("orchard",), "It appears in both sample sentences."),
    ("Round 2: Which note can Reader A grant to Reader B? (note-a or note-b)",
     ("note-a", "a"), "One note always stays with Reader A."),
    ("Round 3: After the grant, which revision of note-a can Reader B open? (like r2)",
     ("r2", "note-a@r2", "note-a r2"), "Think of the current, granted revision."),
    ("Round 4: Reader B downloaded a copy, then Reader A revoked. "
     "Can revocation recall that copy? (yes or no)",
     ("no", "cannot", "can't", "never"), "Copies and grants have different lifetimes."),
    ("Round 5: What selector type does a citation use to quote a passage?",
     ("textquoteselector", "text quote selector"), "From the Web Annotation model."),
    ("Round 6: Revealing a Study Card rechecks what before showing the answer?",
     ("access", "current access", "permission", "grant"),
     "Several identifiers are checked again at reveal time."),
    ("Round 7 DANGER: A copy-answer file holds the answer in plaintext. "
     "Does revoking the source remove that copy? (yes or no)",
     ("no", "cannot", "can't", "never"), "Plaintext files answer to whoever holds them."),
    ("Round 8 DANGER: A note is replaced with identical words. "
     "Is an earlier card reference still available? (available or unavailable)",
     ("unavailable", "no", "not available"),
     "Identity is more than the words on the page."),
]
TOTAL = len(ROUNDS)
START_LIVES = 3
HINT_LIMIT = 3
HINT_COST = 25
MAX_LEVEL = 9
MAX_DEBT = HINT_COST * HINT_LIMIT * 10

ALIASES = {"start": "challenge", "reset": "restart", "retry": "restart",
           "snapshot": "challenge-snapshot", "restore": "challenge-restore"}
NO_ARG = ("challenge", "hint", "next", "restart", "challenge-snapshot")


def _norm(text):
    text = str(text).strip().lower().replace("’", "'").replace("@", " @ ")
    return " ".join(text.split()).replace(" @ ", "@").strip(" .!?")


def lives_for_level(level):
    return max(1, START_LIVES - (level - 1))


def new_game(level=1, hint_debt=0):
    level = max(1, min(MAX_LEVEL, int(level)))
    hint_debt = max(0, min(MAX_DEBT, int(hint_debt)))
    return {"round": 0, "score": -hint_debt, "streak": 0, "best_streak": 0,
            "lives": lives_for_level(level), "correct": 0, "phase": "playing",
            "hint_used": False, "last": "", "level": level,
            "hints_used": 0, "hint_debt": hint_debt}


def restart(state):
    """Restart the same level; hint debt is preserved, never refunded."""
    return new_game(level=state["level"], hint_debt=state["hint_debt"])


def rematch(state):
    """After a win the next game escalates a level; after a loss it retries
    the same level. Hint debt carries over either way."""
    level = state["level"] + 1 if state["phase"] == "won" else state["level"]
    return new_game(level=level, hint_debt=state["hint_debt"])


def max_score(level=1):
    return level * sum(100 + 75 * i for i in range(TOTAL))


def grade(state):
    ratio = state["score"] / max_score(state["level"])
    for cut, letter in ((0.9, "S"), (0.75, "A"), (0.55, "B"), (0.35, "C"), (0.15, "D")):
        if ratio >= cut:
            return letter
    return "F"


def buttons(state):
    """Verbatim typed commands for the current phase (the Buttons: row)."""
    if state["phase"] == "playing":
        return ("answer", "hint", "challenge-snapshot", "restart")
    if state["phase"] == "feedback":
        return ("next", "challenge-snapshot", "restart")
    return ("challenge", "restart", "challenge-snapshot")


def prompt(state):
    head = (f"GOAL: survive all {TOTAL} rounds at level {state['level']} "
            f"({lives_for_level(state['level'])} lives, points x{state['level']}); "
            f"a wrong answer costs a life.\n"
            f"Score {state['score']} · Streak {state['streak']} · "
            f"Lives {state['lives']} · Round {min(state['round'] + 1, TOTAL)}/{TOTAL}"
            f" · Hints {state['hints_used']}/{HINT_LIMIT}")
    if state["hint_debt"]:
        head += f" · Hint debt {state['hint_debt']}"
    danger = " DANGER: one life left — one more wrong answer loses!" \
        if state["lives"] == 1 and state["phase"] in ("playing", "feedback") else ""
    if state["phase"] == "won":
        body = (f"You win! Grade {grade(state)}. Type challenge for level "
                f"{min(state['level'] + 1, MAX_LEVEL)}, or restart to replay this level.")
    elif state["phase"] == "lost":
        body = f"Out of lives — you lose. Grade {grade(state)}. Type challenge or restart to retry this level."
    elif state["phase"] == "feedback":
        body = f"{state['last']}\nType next to continue."
    else:
        body = f"{ROUNDS[state['round']][0]}\nAnswer with: answer TEXT"
    return f"{head}{danger}\n{body}\nButtons: {' | '.join(buttons(state))}"


def hint(state):
    if state["phase"] != "playing":
        return state, "No hint now — hints only work while a round is open.\n" + prompt(state)
    if state["hint_used"]:
        return state, "Hint already shown for this round (not charged again).\n" + prompt(state)
    if state["hints_used"] >= HINT_LIMIT:
        return state, f"No hints left: the limit is {HINT_LIMIT} per game.\n" + prompt(state)
    state = dict(state, hint_used=True, hints_used=state["hints_used"] + 1,
                 hint_debt=state["hint_debt"] + HINT_COST,
                 score=state["score"] - HINT_COST)
    return state, (f"Hint (-{HINT_COST} points, this round is worth half; "
                   f"{HINT_LIMIT - state['hints_used']} left): "
                   + ROUNDS[state["round"]][2] + "\n" + prompt(state))


def answer(state, text):
    if state["phase"] != "playing":
        return state, "No round is open — nothing was answered.\n" + prompt(state)
    if not _norm(text):
        return state, "Type an answer after the command, e.g. answer TEXT. No life lost.\n" + prompt(state)
    state = dict(state)
    accepted = {_norm(a) for a in ROUNDS[state["round"]][1]}
    if _norm(text) in accepted:
        points = state["level"] * (100 + 50 * state["round"] + 25 * state["streak"])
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
        state["last"] = "Wrong — that costs a life."
    state["hint_used"] = False
    if state["lives"] <= 0:
        state["phase"] = "lost"
        state["last"] += " No lives remain."
    else:
        state["phase"] = "feedback"
    return state, prompt(state)


def next_round(state):
    if state["phase"] in ("won", "lost"):
        return state, "The game is finished — type challenge or restart.\n" + prompt(state)
    if state["phase"] != "feedback":
        return state, "Answer the current round first.\n" + prompt(state)
    state = dict(state, round=state["round"] + 1, last="")
    if state["round"] >= TOTAL:
        state["round"] = TOTAL - 1
        state["phase"] = "won"
    else:
        state["phase"] = "playing"
    return state, prompt(state)


def snapshot(state):
    snap = {"format": "id.atlas-challenge.v2", **{k: state[k] for k in
            ("round", "score", "streak", "best_streak", "lives",
             "correct", "phase", "hint_used", "last")}}
    # Additive fields only when non-default: idle snapshots stay identical
    # to the previous format, and legacy readers ignore the extras.
    if state["level"] != 1:
        snap["level"] = state["level"]
    if state["hints_used"]:
        snap["hints_used"] = state["hints_used"]
    if state["hint_debt"]:
        snap["hint_debt"] = state["hint_debt"]
    return snap


def _int(value, default, low, high):
    if isinstance(value, bool) or not isinstance(value, int):
        return default
    return max(low, min(high, value))


_LAST_OK = re.compile(r"^(Correct! \+\d+ points\.|Wrong — that costs a life\.( No lives remain\.)?)$")


def restore(data):
    """Restore a snapshot, repairing it into the reachable-state envelope.

    Legacy dicts (missing newer fields) restore with defaults; any field
    combination no real game could reach is clamped to one it could.
    """
    if not isinstance(data, dict):
        raise ValueError("challenge snapshot must be a JSON object")
    state = new_game(level=_int(data.get("level", 1), 1, 1, MAX_LEVEL))
    start_lives = lives_for_level(state["level"])
    state["round"] = _int(data.get("round", 0), 0, 0, TOTAL - 1)
    phase = data.get("phase", "playing")
    state["phase"] = phase if phase in ("playing", "feedback", "won", "lost") else "playing"
    if state["phase"] == "won" and state["round"] != TOTAL - 1:
        state["phase"] = "feedback"  # a win is only reachable in the last round
    answered = state["round"] if state["phase"] == "playing" else state["round"] + 1
    # Legacy snapshots carry no correct/lives: assume the rounds so far
    # were survived, then let the score cap below bound the claim.
    state["correct"] = _int(data.get("correct", answered), answered, 0, answered)
    wrong = answered - state["correct"]
    if wrong >= start_lives:  # would already have lost earlier
        state["correct"] = answered - start_lives
        wrong = start_lives
        if state["phase"] in ("playing", "feedback", "won"):
            state["phase"] = "lost"
    state["lives"] = start_lives - wrong
    if state["phase"] == "lost" and state["lives"] > 0:
        # A loss needs every life spent; otherwise it is just feedback.
        state["phase"] = "feedback" if answered else "playing"
    if state["phase"] == "won" and (answered < TOTAL or state["lives"] <= 0):
        state["phase"] = "feedback"
    state["hints_used"] = _int(data.get("hints_used", 0), 0, 0, HINT_LIMIT)
    state["hint_used"] = data.get("hint_used") is True and state["phase"] == "playing"
    if state["hint_used"]:
        state["hints_used"] = max(1, state["hints_used"])
    debt = _int(data.get("hint_debt", HINT_COST * state["hints_used"]),
                HINT_COST * state["hints_used"], 0, MAX_DEBT)
    debt = max(debt, HINT_COST * state["hints_used"])
    debt = -(-debt // HINT_COST) * HINT_COST  # debt only ever grows by HINT_COST
    state["hint_debt"] = debt
    # Score cap: the best `correct` rounds among those answered, less debt.
    best = sorted((100 + 75 * i for i in range(answered)), reverse=True)
    cap = state["level"] * sum(best[:state["correct"]]) - debt
    state["score"] = _int(data.get("score", -debt), -debt, -debt, cap)
    state["streak"] = _int(data.get("streak", 0), 0, 0, state["correct"])
    state["best_streak"] = _int(data.get("best_streak", state["streak"]),
                                state["streak"], state["streak"], state["correct"])
    last = data.get("last")
    state["last"] = last if isinstance(last, str) and _LAST_OK.match(last) else ""
    return state


def dispatch(state, line):
    """Run one typed command line; return (state, message).

    Canonicalises case/whitespace/aliases before anything else. Invalid
    input and extra words get an explanatory notice and never change state
    (``restart junk`` does not restart). ``state`` may be None.
    """
    parts = str(line).strip().split(None, 1)
    if not parts:
        return state, "Type a command: challenge starts the arcade game."
    command = ALIASES.get(parts[0].lower(), parts[0].lower())
    argument = parts[1].strip() if len(parts) > 1 else ""
    if command not in NO_ARG + ("answer", "challenge-restore"):
        return state, (f"Unknown arcade command '{parts[0]}'. "
                       "Try: challenge | answer TEXT | hint | next | restart | "
                       "challenge-snapshot | challenge-restore JSON")
    if command in NO_ARG and argument:
        return state, f"'{command}' takes no extra words — nothing changed. Type just: {command}"
    if command == "challenge-restore":
        if not argument:
            return state, "Type challenge-restore followed by snapshot JSON — nothing changed."
        try:
            restored = restore(json.loads(argument))
        except (ValueError, RecursionError):
            return state, "That snapshot is not valid challenge JSON — nothing changed."
        return restored, "Snapshot restored.\n" + prompt(restored)
    if command == "challenge":
        if state is None:
            state = new_game()
        elif state["phase"] in ("won", "lost"):
            state = rematch(state)
        else:
            return state, "A game is already running (restart replays this level).\n" + prompt(state)
        return state, prompt(state)
    if state is None:
        return None, "Start with: challenge"
    if command == "restart":
        state = restart(state)
        return state, prompt(state)
    if command == "answer":
        return answer(state, argument)
    if command == "hint":
        return hint(state)
    if command == "next":
        return next_round(state)
    return state, "Challenge snapshot: " + json.dumps(snapshot(state))
