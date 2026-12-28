#!/usr/bin/env python3
"""Run the ID Meeting Planner from a terminal or a local browser."""

import argparse
from dataclasses import dataclass, field
from datetime import UTC, datetime, timedelta
from html import escape
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import random
import sqlite3
import sys
from urllib.parse import parse_qs, urlencode, urlsplit

from meeting import calendar, local_text, plan
from selection import (
    ACTION, CONTENT_TYPE, SELECTION_VERSION, DateSelection,
    LOCAL_DATE_DESTINATIONS, Handoffs, create_meeting_draft, resolve_handler,
)


ROUTE = "/meeting-planner"
PORTABLE = ROUTE + "/selection.json"
REVIEW = ROUTE + "/handoff"
DRAFT = ROUTE + "/draft"
SAVE = ROUTE + "/save"
REVOKE = ROUTE + "/revoke"
SELECTION_ROUTES = (PORTABLE, REVIEW, DRAFT)
MAX_SELECTION_FILE_BYTES = 4096


def unique_json_fields(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Date selection cannot contain duplicate JSON fields.")
        result[key] = value
    return result


def read_selection_file(path):
    """Read one UTF-8 date envelope, including at most 4 KiB of JSON and spacing."""
    with Path(path).open("rb") as stream:
        raw = stream.read(MAX_SELECTION_FILE_BYTES + 1)
    if len(raw) > MAX_SELECTION_FILE_BYTES:
        raise ValueError(f"Date selection file exceeds {MAX_SELECTION_FILE_BYTES} bytes")
    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=unique_json_fields)
    except RecursionError as exc:
        raise ValueError("Date selection is too deeply nested.") from exc


def defaults():
    return dict(at=datetime.now(UTC).strftime("%Y-%m-%dT%H:00"), origin="UTC",
                zones="America/Chicago, Europe/London", minutes="30", occurrence="ask", title="Team meeting")


def from_fields(fields):
    return plan(fields["at"], fields["origin"], fields["zones"], fields["minutes"],
                fields["occurrence"], fields["title"])


def offset_for(meeting, start):
    return int((start - meeting.start).total_seconds() // 60)


def chosen(meeting, offset):
    if offset == "0":
        return meeting.start
    for start in meeting.suggestions():
        if str(offset_for(meeting, start)) == offset:
            return start
    raise ValueError("Select one of the listed working-hour offsets, or 0 for the requested time.")


# --- Arcade Quarter -------------------------------------------------------
# A scheduling-puzzle mode built on the planner's own logic: the one correct
# start in each round is drawn from plan(...).suggestions() (shared Mon-Fri
# 09:00-17:00 working hours), and every distractor is a nearby start that
# plan(...).times(...) shows falling outside those hours in at least one
# zone. The prompt lists candidate local times only -- it never marks which
# candidate fits -- and a hint costs points (score may go negative, so a
# hint is never free), eliminates a seed-chosen wrong start (never simply
# the first wrong one, whose identity would leak the answer by elimination
# order), and refuses to narrow the field to a giveaway. Restarting keeps
# the seed and level setup but reshuffles every round, so a memorised or
# revealed answer cannot be farmed; restarting after a win raises the
# level (pricier hints). The Buttons row is state-aware and verbatim: it
# lists exactly the single-letter commands accepted in the current state.

# (requested local start, origin zone, other zones, minutes, choice count)
# Rounds escalate: more zones, longer meetings, more choices, DST-divergence
# and date-line-adjacent zone sets.
ARCADE_ROUND_SPECS = (
    ("2026-03-12T08:30", "America/Chicago", "Europe/London", "30", 4),
    ("2026-03-12T07:00", "America/New_York", "Europe/London,Europe/Berlin", "45", 4),
    ("2026-03-09T08:00", "America/Chicago", "Europe/London,Europe/Berlin", "60", 5),
    ("2026-01-15T07:30", "Europe/London", "Europe/Berlin,Asia/Dubai,Asia/Kolkata", "60", 5),
    ("2026-06-15T06:00", "Asia/Tokyo", "Australia/Sydney,Pacific/Auckland,Asia/Singapore", "75", 6),
)
ARCADE_STARTING_LIVES = 3
ARCADE_WRONG_PENALTY = 25
# Win grades by final score (a perfect run scores 100+150+200+250+300 =
# 1000; buying every hint costs 960 and two wrong picks 50 more, so every
# band down to F is reachable even on a win). A loss caps at D however
# many points were banked, and quitting an unfinished run grades F.
ARCADE_GRADE_BANDS = (("S", 950), ("A", 800), ("B", 600), ("C", 400), ("D", 0))


def _arcade_grade(score, won):
    if not won:
        return "D" if score >= 0 else "F"
    for grade, floor in ARCADE_GRADE_BANDS:
        if score >= floor:
            return grade
    return "F"


@dataclass(frozen=True)
class ArcadeChoice:
    """One button-equivalent candidate start. Carries no correctness flag."""

    label: str
    offset_minutes: int
    lines: tuple


@dataclass
class _ArcadeRound:
    number: int
    duration_minutes: int
    choices: tuple
    _answer_label: str = field(repr=False)


@dataclass(frozen=True)
class ArcadeResult:
    message: str
    score: int
    lives: int
    round_number: int
    status: str
    correct: bool | None = None
    grade: str = "F"
    level: int = 1


def _arcade_fits(meeting, start):
    """True when the full meeting fits Mon-Fri 09:00-17:00 in every zone."""
    for _zone, begins, ends in meeting.times(start):
        if begins.weekday() >= 5 or ends.date() != begins.date() or ends <= begins:
            return False
        if begins.hour * 60 + begins.minute < 9 * 60:
            return False
        if ends.hour * 60 + ends.minute > 17 * 60:
            return False
    return True


def _arcade_lines(meeting, start):
    lines = []
    for zone, begins, ends in meeting.times(start):
        end_text = ends.strftime("%H:%M") if ends.date() == begins.date() \
            else ends.strftime("%a %Y-%m-%d %H:%M")
        lines.append(f"{zone} {begins:%a %Y-%m-%d %H:%M}–{end_text}")
    return tuple(lines)


def _make_arcade_round(index, seed):
    at, origin, zones, minutes, choice_count = ARCADE_ROUND_SPECS[index]
    meeting = plan(at, origin, zones, minutes, "ask", f"Arcade round {index + 1}")
    suggestions = [start for start in meeting.suggestions() if _arcade_fits(meeting, start)]
    if not suggestions:
        raise RuntimeError(f"Arcade round {index + 1} has no shared working-hour start.")
    rng = random.Random(f"meeting-arcade:{seed}:{index}")
    answer = rng.choice(suggestions)
    distractors = []
    step = 30
    while len(distractors) < choice_count - 1 and step <= 2 * 24 * 60:
        for delta in (-step, step):
            candidate = answer + timedelta(minutes=delta)
            if len(distractors) < choice_count - 1 and not _arcade_fits(meeting, candidate):
                distractors.append(candidate)
        step += 30
    if len(distractors) < choice_count - 1:
        raise RuntimeError(f"Arcade round {index + 1} lacks enough invalid starts.")
    starts = [answer, *distractors]
    rng.shuffle(starts)
    choices = []
    answer_label = None
    for position, start in enumerate(starts):
        label = chr(ord("A") + position)
        if start == answer:
            answer_label = label
        choices.append(ArcadeChoice(label, offset_for(meeting, start),
                                    _arcade_lines(meeting, start)))
    return _ArcadeRound(index + 1, int(minutes), tuple(choices), answer_label)


class ArcadeGame:
    """Pure Arcade Quarter state machine; the CLI is a thin shell over act()."""

    def __init__(self, seed=None):
        # No seed means a fresh shuffle each launch, so answers cannot be
        # memorised across sessions; an explicit seed is deterministic.
        self.seed = random.randrange(1_000_000_000) if seed is None else int(seed)
        self.level = 1
        self._run = 0
        self._reset("New game. Find the one start that fits everywhere.")

    @property
    def total_rounds(self):
        return len(ARCADE_ROUND_SPECS)

    @property
    def round_number(self):
        return self.round_index + 1

    @property
    def choices(self):
        return self._round.choices

    @property
    def hint_cost(self):
        # Escalates by round, with each hint bought in the round, and level.
        return 30 + 10 * self.round_index + 15 * self.hints_used \
            + 10 * (self.level - 1)

    @property
    def grade(self):
        """Final grade once the run ends; F while it is still unfinished."""
        return self._final_grade if self._final_grade is not None else "F"

    def _round_seed(self):
        # Run 0 keeps the legacy layout for an explicit seed; every restart
        # reshuffles, so revealed/memorised answers cannot be replayed.
        return self.seed if self._run == 0 else f"{self.seed}:{self._run}"

    def _reset(self, message):
        self.score = 0
        self.lives = ARCADE_STARTING_LIVES
        self.round_index = 0
        self.status = "playing"
        self.eliminated = set()
        self.hints_used = 0
        self._final_grade = None
        self._won_run = False
        self._round = _make_arcade_round(0, self._round_seed())
        return self._result(message)

    def restart(self):
        """Fresh run on the same setup, reshuffled; a win raises the level."""
        if self._won_run:  # also when quitting first, then restarting
            self.level += 1
        self._run += 1
        return self._reset(
            f"New game — level {self.level}, reshuffled. "
            f"Find the one start that fits everywhere.")

    def buttons(self):
        """Exactly the commands accepted now, in Buttons-row order."""
        if self.status == "playing":
            remaining = [c.label for c in self.choices
                         if c.label not in self.eliminated]
            hint = ["H"] if len(remaining) > 2 else []
            return tuple(remaining + hint + ["R", "Q"])
        if self.status == "awaiting-next":
            return ("N", "R", "Q")
        if self.status in ("won", "lost"):
            return ("R", "Q")
        return ("R",)  # quit: only a reshuffled restart is accepted

    def prompt(self):
        bands = " ".join(f"{grade}≥{floor}" for grade, floor in ARCADE_GRADE_BANDS)
        if self.status == "playing":
            danger = (f"DANGER: a wrong start costs {ARCADE_WRONG_PENALTY} pts "
                      f"and 1 life; at 0 lives the game ends and a loss grades "
                      f"at best D. Hints cost points and stop at 2 starts left.")
        elif self.status == "awaiting-next":
            danger = ("DANGER: none — round solved. Advancing raises the "
                      "stakes; restarting forfeits this run's score.")
        elif self.status == "won":
            danger = (f"DANGER: none — you won, grade {self.grade}. Restarting "
                      f"starts level {self.level + 1} with pricier hints.")
        elif self.status == "lost":
            danger = (f"DANGER: out of lives — game over, grade {self.grade}. "
                      f"Restarting reshuffles every round.")
        else:
            danger = "DANGER: none — run abandoned, grade F. Restart reshuffles."
        lines = [
            f"Arcade Quarter — level {self.level} · "
            f"round {self.round_number}/{self.total_rounds} · "
            f"score {self.score} · lives {self.lives}",
            f"GOAL: solve all {self.total_rounds} rounds. Win grades: "
            f"{bands}, F below 0.",
            danger,
            f"Exactly one listed start fits Monday–Friday 09:00–17:00 in every "
            f"zone for the full {self._round.duration_minutes} minutes. Which one?",
        ]
        for choice in self.choices:
            suffix = " (eliminated)" if choice.label in self.eliminated else ""
            lines.append(f"[{choice.label}] " + " · ".join(choice.lines) + suffix)
        legend = {
            "H": f"H=hint (-{self.hint_cost} pts, eliminates one wrong start)",
            "N": "N=next round",
            "R": "R=restart (reshuffled)",
            "Q": "Q=quit",
        }
        parts = []
        if any(len(button) == 1 and button not in legend
               for button in self.buttons()):
            parts.append("letter=choose that start")
        parts.extend(legend[button] for button in self.buttons()
                     if button in legend)
        lines.append("Type one button: " + " · ".join(parts) + ".")
        lines.append("Buttons: " + " ".join(f"[{b}]" for b in self.buttons()))
        return "\n".join(lines)

    def _result(self, message, correct=None):
        return ArcadeResult(message, self.score, self.lives,
                            self.round_number, self.status, correct,
                            self.grade, self.level)

    def _invalid(self, message):
        row = " ".join(f"[{b}]" for b in self.buttons())
        return self._result(
            f"Invalid: {message} No points or lives lost. Buttons: {row}.")

    def act(self, action):
        if not isinstance(action, str) or not action.strip():
            return self._invalid("enter one of the listed buttons.")
        # Single letters only: the Buttons row is the whole command set,
        # with no hidden word aliases.
        move = action.strip().upper()
        if move == "R":
            return self.restart()
        if move == "Q":
            if self.status == "quit":
                return self._invalid("already quit; restart to play again.")
            if self._final_grade is None:
                self._final_grade = "F"  # abandoning a run never grades above F
            self.status = "quit"
            return self._result(
                f"Quit. Final score {self.score}, grade {self.grade}.")
        if self.status in ("won", "lost", "quit"):
            return self._invalid("the game is over.")
        if move == "N":
            if self.status != "awaiting-next":
                return self._invalid("solve this round before advancing.")
            self.round_index += 1
            self.status = "playing"
            self.eliminated = set()
            self.hints_used = 0
            self._round = _make_arcade_round(self.round_index, self._round_seed())
            return self._result(f"Round {self.round_number}. Harder zones, longer meeting.")
        if move == "H":
            return self._hint()
        labels = {choice.label for choice in self.choices}
        if move not in labels:
            return self._invalid(f"{move!r} is not a button here.")
        if self.status == "awaiting-next":
            return self._invalid("this round is solved; press N for the next round.")
        if move in self.eliminated:
            return self._invalid(f"start {move} is already eliminated.")
        if move == self._round._answer_label:
            points = 100 + 50 * self.round_index
            self.score += points
            if self.round_index == self.total_rounds - 1:
                self.status = "won"
                self._won_run = True
                self._final_grade = _arcade_grade(self.score, won=True)
                return self._result(
                    f"Correct (+{points}). You win Arcade Quarter level "
                    f"{self.level} with {self.score} points, "
                    f"{self.lives} lives left, grade {self.grade}.",
                    correct=True)
            self.status = "awaiting-next"
            return self._result(
                f"Correct (+{points}). Press N for round {self.round_number + 1}.",
                correct=True)
        self.lives -= 1
        self.score -= ARCADE_WRONG_PENALTY
        self.eliminated.add(move)
        if self.lives <= 0:
            self.status = "lost"
            self._final_grade = _arcade_grade(self.score, won=False)
            return self._result(
                f"Wrong (-{ARCADE_WRONG_PENALTY}). Out of lives — game over. "
                f"The fitting start was {self._round._answer_label}. "
                f"Final score {self.score}, grade {self.grade}.",
                correct=False)
        return self._result(
            f"Wrong (-{ARCADE_WRONG_PENALTY}). Start {move} is eliminated; "
            f"{self.lives} lives left.", correct=False)

    def _hint(self):
        if self.status == "awaiting-next":
            return self._invalid("this round is solved; press N instead of buying a hint.")
        remaining = [c for c in self.choices if c.label not in self.eliminated]
        if len(remaining) <= 2:
            return self._invalid(
                "hint refused at no charge: it would give the answer away.")
        wrong = [c for c in remaining if c.label != self._round._answer_label]
        # Seed-chosen, not first-in-list: eliminating the first wrong start
        # every time would reveal that any earlier surviving start fits.
        rng = random.Random(
            f"meeting-arcade-hint:{self._round_seed()}:{self.level}:"
            f"{self.round_index}:{self.hints_used}:"
            f"{','.join(sorted(self.eliminated))}")
        victim = rng.choice(wrong)
        cost = self.hint_cost
        self.score -= cost
        self.hints_used += 1
        self.eliminated.add(victim.label)
        return self._result(
            f"Hint (-{cost} pts): start {victim.label} does not fit everywhere "
            f"and is eliminated.")

    # Convenience wrappers over act(), for callers that prefer methods.
    def choose(self, label):
        return self.act(label)

    def hint(self):
        return self.act("H")

    def next_round(self):
        return self.act("N")


def run_arcade(seed=None, actions=None, input_fn=input, print_fn=print):
    """Play Arcade Quarter interactively, or from comma-separated actions.

    The loop runs until quit (or input runs out), so the R/Q buttons shown
    after a win or loss are live, not dead text.
    """
    game = ArcadeGame(seed)
    print_fn(game.prompt())
    scripted = None if actions is None else [a for a in actions.split(",") if a.strip()]
    while game.status != "quit":
        if scripted is not None:
            if not scripted:
                break
            move = scripted.pop(0)
        else:
            try:
                move = input_fn("> ")
            except EOFError:
                break
        result = game.act(move)
        print_fn(result.message)
        if game.status != "quit":
            print_fn(game.prompt())
    return game


def inputs(values):
    def field(name, label, kind="text", attrs=""):
        value = escape(values[name], quote=True)
        return f'<label>{label}<input type="{kind}" name="{name}" value="{value}" {attrs}></label>'
    fields = [
        field("title", "Meeting title", attrs='required maxlength="120"'),
        field("at", "Local start", "datetime-local", "required"),
        field("origin", "Starting time zone", attrs="required"),
        field("zones", "Other IANA zones, separated by commas"),
        field("minutes", "Duration in minutes", "number", 'required min="1" max="240"'),
    ]
    choices = [("ask", "Ask when needed"), ("earlier", "Earlier"), ("later", "Later")]
    options = "".join(f'<option value="{v}"{" selected" if values["occurrence"] == v else ""}>{name}</option>'
                      for v, name in choices)
    fields.append(f'<label>Repeated local time<select name="occurrence">{options}</select></label>')
    return f'<form action="{ROUTE}">{"".join(fields)}<button>Find meeting times</button></form>'


def results(meeting, values):
    def link(offset, label):
        query = escape(urlencode({**values, "offset": offset}), quote=True)
        return f'<a href="{ROUTE}/event.ics?{query}">{label}</a>'
    rows = "".join(f"<tr><th>{escape(z)}</th><td>{local_text(a)}</td><td>{local_text(b)}</td></tr>"
                   for z, a, b in meeting.times(meeting.start))
    suggestions = []
    for start in meeting.suggestions():
        label = " · ".join(f"{escape(z)} {local_text(a)}" for z, a, _ in meeting.times(start))
        suggestions.append(f"<li>{label} {link(offset_for(meeting, start), 'Download event')}</li>")
    choices = "<ul>" + "".join(suggestions) + "</ul>" if suggestions else "<p>No shared working hours in the next 24 hours.</p>"
    return (f"<h2>{escape(meeting.title)}</h2><table><thead><tr><th>Zone</th><th>Starts</th><th>Ends</th></tr></thead>"
            f"<tbody>{rows}</tbody></table><p>{link(0, 'Download requested time (.ics)')}</p>"
            "<h2>Shared working hours</h2><p>Monday–Friday, 09:00–17:00 in every zone. "
            f"Start times are 30 minutes apart from your requested time.</p>{choices}")


def page(values, content="", *, show_form=True):
    return ("""<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Meeting Planner</title><style>
*{box-sizing:border-box}body{margin:2rem auto;padding:0 1rem;max-width:58rem;font:1rem/1.5 system-ui,sans-serif;color:#172d35}
h1,h2{line-height:1.15}label{display:grid;gap:.25rem}form{display:grid;gap:1rem;grid-template-columns:repeat(auto-fit,minmax(min(100%,14rem),1fr))}
input,select,button{font:inherit;padding:.45rem;max-width:100%}button{color:white;background:#155766;border:0;border-radius:.25rem;align-self:end}
table{border-collapse:collapse;width:100%}td,th{padding:.4rem;text-align:left;border-bottom:1px solid #c8d3d6;overflow-wrap:anywhere}li{margin-bottom:.6rem}a{color:#135c70}
</style><main><h1>Meeting Planner</h1>""" + (inputs(values) if show_form else "") + content + "</main></html>").encode()


def portable_json(value):
    selection = DateSelection.parse(value)
    return json.dumps({
        "version": SELECTION_VERSION,
        "content_type": CONTENT_TYPE,
        "action": ACTION,
        "selection": {"date": selection.selected_date.isoformat()},
        "expires_at": selection.expires_at.astimezone(UTC).isoformat(),
    }, separators=(",", ":")) + "\n"


def handoff_fields(date, expiry, ticket):
    return {"ticket": ticket} if ticket else {"date": date, "expires_at": expiry}


def handoff_action(route, label, **params):
    fields = "".join(f'<input type="hidden" name="{key}" value="{escape(value, quote=True)}">'
                     for key, value in params.items())
    return f'<form method="post" action="{route}">{fields}<button>{label}</button></form>'


def selection_page(selection, resolution, draft, origin, ticket=None, saved=False):
    fields = handoff_fields(selection["selection"]["date"], selection["expires_at"], ticket)
    portable_query = escape(urlencode(fields), quote=True)
    values = defaults()
    download = f'<p><a download="calendar-date-selection.json" href="{PORTABLE}?{portable_query}">Download date selection (JSON)</a></p>'
    cancel = f'<p><a href="{ROUTE}">{"Close draft" if saved else "Cancel draft"}</a></p>'
    if resolution.status == "portable":
        content = "<p>No installed handler accepts this date.</p>"
    elif resolution.status == "choose-recipient":
        links = []
        for candidate in resolution.candidates:
            query = urlencode({**fields, "recipient": candidate.id, "origin": origin})
            links.append(f'<li><a href="{ROUTE}/draft?{escape(query, quote=True)}">{escape(candidate.id)}</a></li>')
        content = "<p>Choose a destination handler:</p><ul>" + "".join(links) + "</ul>"
    else:
        content = (f"<h2>Local meeting draft</h2><p>Date: {draft.selected_date.isoformat()}</p>"
                   f"<p>Destination: {escape(draft.recipient)}</p>"
                   f"<p>Local start: {local_text(draft.meeting.start.astimezone(draft.meeting.zones[0]))} "
                   f"({escape(str(draft.meeting.zones[0]))})</p>")
        meeting = draft.meeting
        origin = str(meeting.zones[0])
        values.update(at=meeting.start.astimezone(meeting.zones[0]).strftime("%Y-%m-%dT%H:%M"),
                      title=meeting.title, origin=origin, zones="",
                      minutes=str(int(meeting.duration.total_seconds() // 60)))
        if saved:
            content += '<p role="status">Initial draft saved. Edits in the planner stay separate.</p>'
        elif ticket:
            content += '<p>Save the initial time and destination. Edits above apply only to event export.</p>'
            content += handoff_action(SAVE, "Save initial draft", ticket=ticket,
                                      recipient=draft.recipient, origin=origin)
    return page(values, "<section>" + content + download + cancel + "</section>", show_form=draft is not None)


def handoff_review(selection, resolution, origin, ticket=None, saved=False):
    date = selection.selected_date.isoformat()
    expiry = selection.expires_at.astimezone(UTC).isoformat()
    fields = handoff_fields(date, expiry, ticket)
    portable_query = escape(urlencode(fields), quote=True)
    candidates = (resolution.recipient,) if resolution.recipient else resolution.candidates
    choices = []
    for candidate in candidates:
        draft_query = escape(urlencode({
            **fields, "origin": origin, "recipient": candidate.id,
        }), quote=True)
        zone = escape(candidate.fixed_origin or origin)
        choices.append(f'<li>Destination: {escape(candidate.id)} ({zone}). Team meeting at 09:00 for 30 minutes. '
                       f'<a href="{DRAFT}?{draft_query}">Open local draft</a></li>')
    recipients = "<ul>" + "".join(choices) + "</ul>" if choices else "<p>No installed handler.</p>"
    revoke = handoff_action(REVOKE, "Revoke handoff", ticket=ticket) if ticket and not saved else ""
    return page(defaults(), (
        '<section><h2>Review date handoff</h2>'
        f'<p>Selected date: {date}</p><p>Expires: {expiry}</p>'
        '<p>Only the selected calendar date will prefill the draft.</p>'
        + recipients
        + f'<p><a download="calendar-date-selection.json" href="{PORTABLE}?{portable_query}">Download date selection (JSON)</a></p>'
        + revoke + f'<p><a href="{ROUTE}">Decline handoff</a></p></section>'
    ), show_form=False)


class Handler(BaseHTTPRequestHandler):
    def log_request(self, code="-", size="-"):
        # Keep handoff links and selected dates out of ordinary HTTP access logs.
        self.log_message("%s %s %s", self.command, code, size)

    def do_POST(self):
        if self.path not in (SAVE, REVOKE):
            self.send_error(404)
            return
        status = 200
        try:
            address = f"127.0.0.1:{self.server.server_port}"
            if (self.headers.get("Host") != address or self.headers.get("Origin") != "http://" + address
                    or self.headers.get_content_type() != "application/x-www-form-urlencoded"):
                raise ValueError("Use the local planner form to change a handoff.")
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 4096:
                raise ValueError("Invalid form size.")
            data = self.rfile.read(length)
            query = parse_qs(data.decode(), keep_blank_values=True, strict_parsing=True, max_num_fields=3)
            expected = {"ticket"} if self.path == REVOKE else {"ticket", "recipient", "origin"}
            if (len(data) != length or set(query) != expected or
                    any(len(items) != 1 or not items[0] for items in query.values())):
                raise ValueError("Invalid handoff fields.")
            ticket = query["ticket"][0]
            journal = self.journal()
            if self.path == REVOKE:
                journal.revoke(ticket)
                body = page({}, "<p>Handoff revoked. Existing copies are unchanged.</p>", show_form=False)
            else:
                origin = query["origin"][0]
                handlers = getattr(self.server, "date_handlers", LOCAL_DATE_DESTINATIONS["local"])
                value, resolution, draft = journal.save(ticket, handlers, query["recipient"][0], origin)
                body = selection_page(value, resolution, draft, origin, ticket, True)
        except (ValueError, sqlite3.Error) as error:
            status, body = 400, page({}, f'<p role="alert">{escape(str(error))}</p>', show_form=False)
        self.respond(status, body, "text/html; charset=utf-8", None, True)

    def journal(self):
        if not getattr(self.server, "journal", None):
            raise ValueError("Ticket support requires a local journal.")
        return self.server.journal

    def do_GET(self):
        request = urlsplit(self.path)
        if request.path not in (ROUTE, ROUTE + "/event.ics", *SELECTION_ROUTES):
            self.send_error(404)
            return
        values = defaults()
        status, mime, attachment = 200, "text/html; charset=utf-8", None
        try:
            query = parse_qs(request.query, keep_blank_values=True, max_num_fields=8)
            if request.path == PORTABLE:
                allowed = {"date", "expires_at", "ticket"}
            elif request.path in (REVIEW, DRAFT):
                allowed = {"date", "expires_at", "ticket", "recipient", "origin"}
            else:
                allowed = {*values, "offset"}
            if any(len(items) != 1 or key not in allowed for key, items in query.items()):
                raise ValueError("Unrecognized or repeated meeting parameter.")
            if request.path in SELECTION_ROUTES:
                handlers = getattr(self.server, "date_handlers", LOCAL_DATE_DESTINATIONS["local"])
                recipient = query.get("recipient", [None])[0]
                origin = query.get("origin", [None])[0]
                ticket = query.get("ticket", [None])[0]
                saved = False
                if ticket is not None:
                    if "date" in query or "expires_at" in query:
                        raise ValueError("Choose a ticket or a portable date, never both.")
                    selection, recipient, origin, saved = self.journal().open(ticket, recipient, origin)
                else:
                    if "date" not in query or "expires_at" not in query:
                        raise ValueError("Choose a date selection first.")
                    selection = {
                        "version": SELECTION_VERSION,
                        "content_type": CONTENT_TYPE,
                        "action": ACTION,
                        "selection": {"date": query["date"][0]},
                        "expires_at": query["expires_at"][0],
                    }
                    origin = origin or "UTC"
                if request.path == PORTABLE:
                    body = portable_json(selection).encode("utf-8")
                    mime, attachment = "application/json; charset=utf-8", "calendar-date-selection.json"
                elif request.path == REVIEW:
                    parsed = DateSelection.parse(selection)
                    resolution = resolve_handler(parsed, handlers, recipient)
                    body = handoff_review(parsed, resolution, origin, ticket, saved)
                else:
                    resolution, draft = create_meeting_draft(
                        selection, handlers, recipient=recipient, origin=origin)
                    body = selection_page(selection, resolution, draft, origin, ticket, saved)
            else:
                values.update({k: v[0] for k, v in query.items() if k in values})
                if request.path.endswith(".ics"):
                    if "at" not in query:
                        raise ValueError("Choose a meeting time first.")
                    meeting = from_fields(values)
                    body = calendar(meeting, chosen(meeting, query.get("offset", ["0"])[0]))
                    mime, attachment = "text/calendar; charset=utf-8", "meeting.ics"
                else:
                    body = page(values, results(from_fields(values), values) if query else "")
        except (ValueError, sqlite3.Error) as error:
            status, body = 400, page(values, f'<p role="alert">{escape(str(error))}</p>')
        self.respond(status, body, mime, attachment, request.path in SELECTION_ROUTES)

    def respond(self, status, body, mime, attachment, private):
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        if private:
            self.send_header("Content-Security-Policy", "frame-ancestors 'none'; form-action 'self'")
            self.send_header("Cache-Control", "no-store")
            self.send_header("Referrer-Policy", "origin" if "ticket=" in self.path else "no-referrer")
        if attachment:
            self.send_header("Content-Disposition", f'attachment; filename="{attachment}"')
        self.end_headers()
        self.wfile.write(body)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    for name in ["plan", "calendar"]:
        command = modes.add_parser(name)
        command.add_argument("--at", required=True, help="local YYYY-MM-DDTHH:MM")
        command.add_argument("--from-zone", dest="origin", required=True)
        command.add_argument("--zones", default="", help="comma-separated IANA destinations")
        command.add_argument("--minutes", default="30")
        command.add_argument("--occurrence", default="ask", choices=["ask", "earlier", "later"])
        command.add_argument("--title", default="Team meeting")
        if name == "calendar":
            command.add_argument("--offset", default="0", help="minutes from requested start as listed by plan")
    draft = modes.add_parser("draft", help="open a versioned date selection as a local draft")
    draft.add_argument("--save", action="store_true", help="save the initial draft for a local ticket")
    portable = modes.add_parser("portable", help="write a validated date selection to standard output")
    portable.add_argument("--selection-file", required=True, help="UTF-8 JSON selection envelope, at most 4096 bytes")
    review = modes.add_parser("review", help="preview a date handoff without starting a draft")
    action = review.add_mutually_exclusive_group()
    action.add_argument("--issue", action="store_true", help="issue a local ticket from a file")
    action.add_argument("--revoke", action="store_true", help="withdraw an uncommitted ticket")
    prune = modes.add_parser("prune-expired", help="preview cleanup of expired local handoffs")
    prune.add_argument("--journal", required=True, help="existing local SQLite journal")
    prune.add_argument("--apply", action="store_true", help="delete the expired batch instead of previewing")
    serve = modes.add_parser("serve")
    serve.add_argument("--port", type=int, default=18691)
    arcade = modes.add_parser(
        "arcade", help="play Arcade Quarter, a scheduling-puzzle challenge mode")
    arcade.add_argument("--seed", type=int, default=None,
                        help="deterministic round shuffle seed "
                             "(default: a fresh shuffle each launch)")
    arcade.add_argument("--actions",
                        help="comma-separated button presses, e.g. 'A,H,N,R,Q' "
                             "(default: read buttons interactively)")
    for command in (serve, review, draft):
        command.add_argument("--date-destinations", choices=tuple(LOCAL_DATE_DESTINATIONS), default="local",
                             help="enabled built-in date draft destinations. Use none for JSON export only.")
        command.add_argument("--journal", help="local SQLite journal for revocable tickets")
    for command in (review, draft):
        source = command.add_mutually_exclusive_group(required=True)
        source.add_argument("--selection-file", help="UTF-8 JSON selection, at most 4096 bytes")
        source.add_argument("--ticket", help="local handoff from the same journal")
        command.add_argument("--recipient", help="explicit installed handler id")
        command.add_argument("--from-zone", dest="origin", help="time zone for the selected date (default UTC)")
    args = parser.parse_args()
    if args.mode == "arcade":
        run_arcade(args.seed, args.actions)
        return
    handlers = LOCAL_DATE_DESTINATIONS[getattr(args, "date_destinations", "local")]
    journal = Handoffs(args.journal) if getattr(args, "journal", None) else None
    if args.mode == "prune-expired":
        try:
            count = journal.prune_expired(apply=args.apply)
        except (OSError, ValueError, sqlite3.Error) as error:
            parser.exit(2, f"{error}\n")
        print(f"Removed expired handoffs: {count}" if args.apply
              else f"Expired handoffs in next batch: {count}. Nothing removed.")
        return
    if args.mode == "serve":
        if not 0 <= args.port <= 65535:
            parser.error("port must be 0 through 65535")
        with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
            server.date_handlers = handlers
            server.journal = journal
            print(f"http://127.0.0.1:{server.server_port}{ROUTE}", flush=True)
            server.serve_forever()
        return
    if args.mode == "portable":
        try:
            output = portable_json(read_selection_file(args.selection_file))
        except (OSError, ValueError) as error:
            parser.exit(2, f"{error}\n")
        sys.stdout.write(output)
        return
    if args.mode in ("review", "draft"):
        if args.ticket is not None and (not args.ticket or not journal):
            parser.error("A nonempty ticket and --journal are required.")
        if args.mode == "review" and args.issue and (
                not journal or not args.selection_file or args.recipient or args.origin):
            parser.error("Issue a date only with --selection-file and --journal. Choose a handler later.")
        if args.mode == "review" and args.revoke and not args.ticket:
            parser.error("Revocation requires a ticket.")
        if args.mode == "draft" and args.save and not args.ticket:
            parser.error("Saving requires a ticket.")
        try:
            if args.mode == "review" and args.revoke:
                journal.revoke(args.ticket)
                print("Handoff revoked. Existing copies are unchanged.")
                return
            saved = False
            if args.ticket:
                value, recipient, origin, saved = journal.open(args.ticket, args.recipient, args.origin)
            else:
                value = read_selection_file(args.selection_file)
                recipient, origin = args.recipient, args.origin or "UTC"
            if args.mode == "review":
                selection = DateSelection.parse(value)
                decision = resolve_handler(selection, handlers, recipient)
                if args.issue:
                    print("Ticket: " + journal.issue(value))
                print(f"Selected date: {selection.selected_date.isoformat()}")
                print(f"Expires: {selection.expires_at.astimezone(UTC).isoformat()}")
                if decision.recipient is not None:
                    print(f"Destination: {decision.recipient.id}")
                elif decision.candidates:
                    print("Choose one destination: " + ", ".join(item.id for item in decision.candidates))
                else:
                    print("No installed handler. Export the original file with the portable subcommand.")
                print("Only the selected date is used to prefill a draft. No draft was opened.")
                return
            if args.save:
                _, resolution, draft = journal.save(args.ticket, handlers, recipient, origin)
                saved = True
            else:
                resolution, draft = create_meeting_draft(
                    value, handlers, recipient=recipient, origin=origin)
        except (OSError, ValueError, sqlite3.Error) as error:
            parser.exit(2, f"{error}\n")
        if resolution.status == "portable":
            print("No installed handler accepts this selection. Use the portable subcommand to export it.")
        elif resolution.status == "choose-recipient":
            print("Choose a destination handler:")
            for handler in resolution.candidates:
                print(f"  {handler.id}")
        else:
            print(f"Local meeting draft for {draft.selected_date.isoformat()} ({draft.recipient})")
            start = local_text(draft.meeting.start.astimezone(draft.meeting.zones[0]))
            print(f"{start} ({draft.meeting.zones[0]}) — {draft.meeting.title}")
            print(f"Duration: {int(draft.meeting.duration.total_seconds() // 60)} minutes")
            print("Initial draft saved." if saved else "Close this preview to cancel. No draft was saved.")
        return
    try:
        meeting = from_fields(vars(args))
        if args.mode == "calendar":
            sys.stdout.buffer.write(calendar(meeting, chosen(meeting, args.offset)))
            return
        print(meeting.title)
        for name, a, b in meeting.times(meeting.start):
            print(f"{name}  {local_text(a)} — {local_text(b)}")
        print("Shared working hours (weekdays 09:00–17:00; next 24 hours)")
        slots = list(meeting.suggestions())
        for start in slots:
            clocks = " · ".join(f"{name} {local_text(a)}" for name, a, _ in meeting.times(start))
            print(f"+{offset_for(meeting, start)} min  {clocks}")
        if not slots:
            print("No shared working hours in the next 24 hours.")
    except ValueError as error:
        parser.exit(2, f"{error}\n")


if __name__ == "__main__":
    main()
