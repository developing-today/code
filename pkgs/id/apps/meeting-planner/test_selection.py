import json
from datetime import UTC, datetime
from http.server import ThreadingHTTPServer
from html import unescape
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Thread
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import urlopen
import unittest
from unittest.mock import patch

from planner import (
    ARCADE_ROUND_SPECS, ArcadeGame, Handler as PlannerHttpHandler,
    MAX_SELECTION_FILE_BYTES, PORTABLE, REVIEW, run_arcade, selection_page,
)
from selection import (
    ACTION,
    CONTENT_TYPE,
    DateSelection,
    Handler,
    MEETING_PLANNER_HANDLER,
    create_meeting_draft,
    resolve_handler,
)


NOW = datetime(2026, 3, 8, 12, 0, tzinfo=UTC)
FIXTURE = Path(__file__).parents[2] / "contract" / "examples" / "calendar-date-selection.v1.json"


def fixture():
    return json.loads(FIXTURE.read_text())


class SelectionTests(unittest.TestCase):
    def test_fixture_is_minimal_and_resolves_into_dst_day_local_draft(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        resolution, draft = create_meeting_draft(
            value, [MEETING_PLANNER_HANDLER], origin="America/Chicago", now=NOW)

        self.assertEqual(resolution.status, "ready")
        self.assertEqual(draft.selected_date.isoformat(), "2026-03-08")
        self.assertEqual(draft.meeting.start.astimezone(draft.meeting.zones[0]).date().isoformat(), "2026-03-08")
        self.assertEqual(value, original)
        self.assertEqual(set(value), {"version", "content_type", "action", "selection", "expires_at"})
        self.assertEqual(value["selection"], {"date": "2026-03-08"})

    def test_no_handler_offers_portable_selection_without_draft(self):
        resolution, draft = create_meeting_draft(fixture(), [], now=NOW)
        self.assertEqual(resolution.status, "portable")
        self.assertIsNone(draft)

    def test_one_handler_is_selected_and_two_require_explicit_recipient(self):
        one = [MEETING_PLANNER_HANDLER]
        two = one + [Handler("calendar-copy", (CONTENT_TYPE,), (ACTION,))]
        selection = DateSelection.parse(fixture(), now=NOW)

        self.assertEqual(resolve_handler(selection, one).recipient, MEETING_PLANNER_HANDLER)
        unresolved = resolve_handler(selection, two)
        self.assertEqual(unresolved.status, "choose-recipient")
        self.assertIsNone(unresolved.recipient)
        chosen = resolve_handler(selection, two, "calendar-copy")
        self.assertEqual(chosen.recipient.id, "calendar-copy")

    def test_removed_recipient_does_not_fall_back_to_a_different_handler(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        alternative = Handler("calendar-copy", (CONTENT_TYPE,), (ACTION,))
        both = [MEETING_PLANNER_HANDLER, alternative]
        selection = DateSelection.parse(value, now=NOW)
        preview = resolve_handler(selection, both, recipient=MEETING_PLANNER_HANDLER.id)
        self.assertEqual(preview.recipient, MEETING_PLANNER_HANDLER)

        with self.assertRaisesRegex(ValueError, "Choose one of the listed handlers"):
            create_meeting_draft(value, [alternative], recipient=preview.recipient.id, now=NOW)
        self.assertEqual(value, original)

        resolution, draft = create_meeting_draft(
            value, [alternative], recipient=alternative.id, now=NOW)
        self.assertEqual(resolution.recipient, alternative)
        self.assertEqual(draft.recipient, alternative.id)
        self.assertEqual(draft.selected_date, selection.selected_date)
        self.assertEqual(value, original)

    def test_cancel_closes_only_local_draft_and_keeps_source_selection(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        _, draft = create_meeting_draft(value, [MEETING_PLANNER_HANDLER], now=NOW)
        cancelled = draft.cancel()

        self.assertEqual(cancelled.status, "cancelled")
        self.assertEqual(draft.status, "draft")
        self.assertEqual(value, original)

    def test_ready_preview_cannot_create_a_draft_at_expiry(self):
        value = fixture()
        original = json.loads(json.dumps(value))
        selection = DateSelection.parse(value, now=NOW)
        handlers = [MEETING_PLANNER_HANDLER]
        preview = resolve_handler(selection, handlers)
        self.assertEqual(preview.status, "ready")

        with patch("selection.plan") as planner:
            with self.assertRaisesRegex(ValueError, "Selection has expired"):
                create_meeting_draft(
                    value, handlers, recipient=preview.recipient.id, now=selection.expires_at)
            planner.assert_not_called()
        self.assertEqual(value, original)

    def test_unknown_version_extra_source_data_and_expiry_cannot_create_draft(self):
        for mutate in (
            lambda value: value.update(version=2),
            lambda value: value.update(note_body="private source text"),
            lambda value: value["selection"].update(note_body="nested private text"),
            lambda value: value.update(expires_at="2026-03-08T12:00:00Z"),
        ):
            value = fixture()
            mutate(value)
            original = json.loads(json.dumps(value))
            with self.subTest(value=value), patch("selection.plan") as planner:
                with self.assertRaises(ValueError):
                    create_meeting_draft(value, [MEETING_PLANNER_HANDLER], now=NOW)
                planner.assert_not_called()
                self.assertEqual(value, original)

    def test_terminal_portable_export_contains_only_the_date_envelope(self):
        value = fixture()
        value["expires_at"] = "2099-03-08T08:00:00-04:00"
        result = self.run_portable(value)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stderr, "")
        value["expires_at"] = "2099-03-08T12:00:00+00:00"
        self.assertEqual(json.loads(result.stdout), value)
        self.assertEqual(DateSelection.parse(json.loads(result.stdout)).selected_date.isoformat(),
                         "2026-03-08")

    def test_terminal_portable_refuses_expired_or_nonminimal_input(self):
        extra = fixture()
        extra["expires_at"] = "2099-03-08T12:00:00Z"
        extra["selection"]["note_body"] = "not part of the portable format"
        expired = fixture()
        expired["expires_at"] = "2000-01-01T00:00:00Z"
        for value in (expired, extra):
            with self.subTest(value=value):
                result = self.run_portable(value)
                self.assertEqual(result.returncode, 2)
                self.assertEqual(result.stdout, "")

    def test_terminal_selection_file_limit_applies_to_both_entry_points(self):
        value = fixture()
        value["expires_at"] = "2099-03-08T12:00:00Z"
        plain = json.dumps(value).encode("utf-8")
        self.assertLess(len(plain), MAX_SELECTION_FILE_BYTES)
        boundary = plain.ljust(MAX_SELECTION_FILE_BYTES, b" ")
        with TemporaryDirectory() as directory:
            path = Path(directory) / "date.json"
            for mode in ("portable", "draft"):
                for data, expected_status in ((boundary, 0), (boundary + b" ", 2)):
                    with self.subTest(mode=mode, size=len(data)):
                        path.write_bytes(data)
                        result = subprocess.run(
                            [sys.executable, str(Path(__file__).with_name("planner.py")),
                             mode, "--selection-file", str(path)],
                            capture_output=True, text=True, check=False, timeout=10,
                        )
                        self.assertEqual(result.returncode, expected_status, result.stderr)
                        if expected_status == 2:
                            self.assertIn("exceeds 4096 bytes", result.stderr)
                            self.assertEqual(result.stdout, "")
                        else:
                            self.assertTrue(result.stdout)
                        self.assertEqual(path.read_bytes(), data)

    def run_portable(self, value):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "date.json"
            original = json.dumps(value, indent=2)
            path.write_text(original, encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("planner.py")),
                 "portable", "--selection-file", str(path)],
                capture_output=True, text=True, check=False, timeout=10,
            )
            self.assertEqual(path.read_text(encoding="utf-8"), original)
            return result

    def test_terminal_review_shows_date_destination_and_utc_expiry(self):
        value = fixture()
        value["expires_at"] = "2099-03-08T08:00:00-04:00"
        with TemporaryDirectory() as directory:
            path = Path(directory) / "date.json"
            original = json.dumps(value)
            path.write_text(original, encoding="utf-8")
            result = subprocess.run(
                [sys.executable, str(Path(__file__).with_name("planner.py")),
                 "review", "--selection-file", str(path)],
                capture_output=True, text=True, check=False, timeout=10,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("Selected date: 2026-03-08", result.stdout)
            self.assertIn("Expires: 2099-03-08T12:00:00+00:00", result.stdout)
            self.assertIn("Destination: meeting-planner", result.stdout)
            self.assertIn("No draft was opened.", result.stdout)
            self.assertNotIn("Local meeting draft", result.stdout)
            self.assertEqual(path.read_text(encoding="utf-8"), original)

    def test_all_terminal_handoff_modes_refuse_duplicate_json_fields(self):
        value = fixture()
        value["expires_at"] = "2099-03-08T12:00:00Z"
        original = json.dumps(value)
        malformed = (
            original.replace('"version": 1', '"version": 2, "version": 1'),
            original.replace('"date": "2026-03-08"', '"date": "2000-01-01", "date": "2026-03-08"'),
        )
        self.assertTrue(all(text != original for text in malformed))
        with TemporaryDirectory() as directory:
            path = Path(directory) / "date.json"
            for body in malformed:
                path.write_text(body, encoding="utf-8")
                for mode in ("review", "draft", "portable"):
                    with self.subTest(mode=mode, body=body):
                        result = subprocess.run(
                            [sys.executable, str(Path(__file__).with_name("planner.py")),
                             mode, "--selection-file", str(path)],
                            capture_output=True, text=True, check=False, timeout=10,
                        )
                        self.assertEqual(result.returncode, 2)
                        self.assertEqual(result.stdout, "")
                        self.assertIn("duplicate JSON fields", result.stderr)
                        self.assertEqual(path.read_text(encoding="utf-8"), body)

    def test_expiry_requires_timezone(self):
        value = fixture()
        value["expires_at"] = "2026-03-08T18:00:00"
        with self.assertRaisesRegex(ValueError, "time zone"):
            DateSelection.parse(value, now=NOW)


    def test_terminal_resolves_configured_local_destinations(self):
        value = fixture()
        value["expires_at"] = "2099-03-08T12:00:00Z"
        with TemporaryDirectory() as directory:
            path = Path(directory) / "date.json"
            original = json.dumps(value)
            path.write_text(original, encoding="utf-8")

            def run(mode, destinations, *args):
                result = subprocess.run(
                    [sys.executable, str(Path(__file__).with_name("planner.py")),
                     mode, "--selection-file", str(path), "--date-destinations", destinations, *args],
                    capture_output=True, text=True, check=False, timeout=10,
                )
                self.assertEqual(path.read_text(encoding="utf-8"), original)
                return result

            for mode in ("draft", "review"):
                result = run(mode, "none")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("No installed handler", result.stdout)
                result = run(mode, "both")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("Choose", result.stdout)
                self.assertIn("meeting-planner-utc", result.stdout)
                self.assertNotIn("Local meeting draft", result.stdout)
            utc = run("draft", "both", "--recipient", "meeting-planner-utc",
                      "--from-zone", "America/Chicago")
            self.assertEqual(utc.returncode, 0, utc.stderr)
            self.assertIn("2026-03-08 (meeting-planner-utc)", utc.stdout)
            self.assertIn("(UTC)", utc.stdout)
            local = run("draft", "local", "--from-zone", "America/Chicago")
            self.assertEqual(local.returncode, 0, local.stderr)
            self.assertIn("(America/Chicago)", local.stdout)
            disabled = run("draft", "local", "--recipient", "meeting-planner-utc")
            self.assertEqual(disabled.returncode, 2)
            self.assertFalse(disabled.stdout)


class PortableDownloadTests(unittest.TestCase):
    def request(self, route=PORTABLE, *, destinations="local", **parameters):
        from selection import LOCAL_DATE_DESTINATIONS

        with ThreadingHTTPServer(("127.0.0.1", 0), PlannerHttpHandler) as server:
            server.date_handlers = LOCAL_DATE_DESTINATIONS[destinations]
            thread = Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05})
            thread.start()
            try:
                url = f"http://127.0.0.1:{server.server_port}{route}"
                if parameters:
                    url += f"?{urlencode(parameters)}"
                try:
                    response = urlopen(url, timeout=5)
                except HTTPError as error:
                    response = error
                with response:
                    return response.code, response.headers, response.read()
            finally:
                server.shutdown()
                thread.join(timeout=5)

    def test_download_matches_terminal_export_without_opening_a_draft(self):
        with patch("planner.create_meeting_draft") as draft:
            code, headers, body = self.request(
                date="2026-03-08", expires_at="2099-03-08T08:00:00-04:00")
            draft.assert_not_called()
        self.assertEqual(code, 200)
        self.assertEqual(headers.get_content_type(), "application/json")
        self.assertEqual(headers["Cache-Control"], "no-store")
        self.assertEqual(headers["Content-Disposition"],
                         'attachment; filename="calendar-date-selection.json"')
        value = fixture()
        value["expires_at"] = "2099-03-08T08:00:00-04:00"
        terminal = SelectionTests().run_portable(value)
        self.assertEqual(terminal.returncode, 0, terminal.stderr)
        self.assertEqual(body.decode("utf-8"), terminal.stdout)

    def test_download_refuses_expired_and_unexpected_source_fields(self):
        for fields in (
            {"date": "2026-03-08", "expires_at": "2000-01-01T00:00:00Z"},
            {"date": "2026-03-08", "expires_at": "2099-03-08T12:00:00Z", "note_body": "extra"},
        ):
            with self.subTest(fields=fields), patch("planner.create_meeting_draft") as draft:
                code, headers, _ = self.request(**fields)
                self.assertEqual(code, 400)
                self.assertEqual(headers["Cache-Control"], "no-store")
                self.assertIsNone(headers["Content-Disposition"])
                draft.assert_not_called()

    def test_review_names_destination_and_expiry_before_opening_local_draft(self):
        with patch("planner.create_meeting_draft") as draft:
            code, headers, body = self.request(
                REVIEW, date="2026-03-08", expires_at="2099-03-08T08:00:00-04:00")
            draft.assert_not_called()
        self.assertEqual(code, 200)
        self.assertEqual(headers["Cache-Control"], "no-store")
        self.assertEqual(headers["Referrer-Policy"], "no-referrer")
        html = body.decode()
        self.assertIn("Selected date: 2026-03-08", html)
        self.assertIn("Expires: 2099-03-08T12:00:00+00:00", html)
        self.assertIn("Destination: meeting-planner", html)
        self.assertIn("Decline handoff", html)
        link = re.search(r'href="([^"]+)">Open local draft</a>', html)
        self.assertIsNotNone(link)
        code, headers, body = self.request(unescape(link.group(1)))
        self.assertEqual(code, 200)
        self.assertEqual(headers["Cache-Control"], "no-store")
        self.assertIn(b"Local meeting draft", body)

    def test_review_offers_only_enabled_destinations_and_keeps_portable_fallback(self):
        parameters = {"date": "2026-03-08", "expires_at": "2099-03-08T12:00:00Z"}
        code, _, body = self.request(REVIEW, destinations="none", **parameters)
        self.assertEqual(code, 200)
        self.assertNotIn(b"Open local draft", body)
        self.assertIn(b"Download date selection (JSON)", body)
        code, _, body = self.request(REVIEW, destinations="both", origin="America/Chicago", **parameters)
        self.assertEqual(code, 200)
        links = [unescape(link) for link in re.findall(r'href="([^"]+)">Open local draft</a>', body.decode())]
        self.assertEqual(len(links), 2)
        code, _, body = self.request(links[1], destinations="both")
        self.assertEqual(code, 200)
        self.assertIn(b"Destination: meeting-planner-utc", body)
        self.assertIn(b"(UTC)", body)
        code, _, body = self.request(links[1], destinations="local")
        self.assertEqual(code, 400)
        self.assertNotIn(b"Local meeting draft", body)
        code, _, body = self.request(PORTABLE, destinations="none", **parameters)
        self.assertEqual(code, 200)
        self.assertEqual(json.loads(body)["selection"], {"date": "2026-03-08"})

    def test_review_refuses_expired_envelope_without_a_draft_link(self):
        code, headers, body = self.request(
            REVIEW, date="2026-03-08", expires_at="2000-01-01T00:00:00Z")
        self.assertEqual(code, 400)
        self.assertEqual(headers["Cache-Control"], "no-store")
        self.assertNotIn(b"Open local draft", body)

    def test_missing_handler_page_offers_a_download(self):
        value = fixture()
        resolution, draft = create_meeting_draft(value, [], now=NOW)
        rendered = selection_page(value, resolution, draft, "UTC").decode("utf-8")
        self.assertIn(f'href="{PORTABLE}?date=2026-03-08&amp;expires_at=', rendered)
        self.assertIn("Download date selection (JSON)", rendered)


class ArcadeQuarterTests(unittest.TestCase):
    """Arcade Quarter: rounds come from the planner's working-hours logic."""

    def fitting_labels(self, game):
        # Independently re-check every listed local time against the stated
        # rule, parsing only what the prompt shows the player.
        fitting = []
        for choice in game.choices:
            ok = True
            for line in choice.lines:
                match = re.search(
                    r"(Mon|Tue|Wed|Thu|Fri|Sat|Sun) \d{4}-\d{2}-\d{2} "
                    r"(\d{2}):(\d{2})–(?:\w{3} \d{4}-\d{2}-\d{2} )?(\d{2}):(\d{2})$",
                    line)
                self.assertIsNotNone(match, line)
                weekday, start_h, start_m, end_h, end_m = match.groups()
                if (weekday in ("Sat", "Sun")
                        or int(start_h) * 60 + int(start_m) < 9 * 60
                        or int(end_h) * 60 + int(end_m) > 17 * 60
                        or "–" in line and re.search(r"–\w{3} ", line)):
                    ok = False
            if ok:
                fitting.append(choice.label)
        return fitting

    def buttons_of(self, game):
        row = game.prompt().splitlines()[-1]
        self.assertTrue(row.startswith("Buttons: "), row)
        return re.findall(r"\[([A-Z])\]", row)

    def wrong_label(self, game):
        fitting = self.fitting_labels(game)[0]
        return next(c.label for c in game.choices
                    if c.label != fitting and c.label not in game.eliminated)

    def play_to_win(self, game):
        while game.status != "won":
            if game.status == "awaiting-next":
                game.act("N")
            else:
                result = game.act(self.fitting_labels(game)[0])
                self.assertTrue(result.correct, result.message)
        return game

    def test_each_round_has_exactly_one_fitting_start_and_prompt_hides_it(self):
        game = ArcadeGame(seed=7)
        seen_choice_counts = []
        while True:
            fitting = self.fitting_labels(game)
            self.assertEqual(len(fitting), 1, game.prompt())
            prompt = game.prompt()
            for choice in game.choices:
                self.assertIn(f"[{choice.label}]", prompt)
            # No marker singles out the fitting start in the prompt.
            self.assertNotIn("correct", prompt.lower())
            self.assertNotIn("answer", prompt.lower())
            self.assertIn("GOAL:", prompt)
            self.assertIn("DANGER:", prompt)
            # State-aware verbatim row: live starts + H/R/Q, no dead N yet.
            self.assertEqual(
                self.buttons_of(game),
                [c.label for c in game.choices] + ["H", "R", "Q"])
            self.assertEqual(tuple(self.buttons_of(game)), game.buttons())
            seen_choice_counts.append(len(game.choices))
            result = game.act(fitting[0])
            self.assertTrue(result.correct, result.message)
            if game.status == "won":
                break
            self.assertEqual(game.status, "awaiting-next")
            game.act("N")
        self.assertEqual(seen_choice_counts,
                         [spec[4] for spec in ARCADE_ROUND_SPECS])
        # Escalation: later rounds are at least as wide/long as earlier ones.
        zone_counts = [spec[2].count(",") + 2 for spec in ARCADE_ROUND_SPECS]
        durations = [int(spec[3]) for spec in ARCADE_ROUND_SPECS]
        self.assertEqual(zone_counts, sorted(zone_counts))
        self.assertEqual(durations, sorted(durations))

    def test_playing_correctly_wins_with_escalating_score(self):
        game = ArcadeGame(seed=3)
        scores = []
        while game.status != "won":
            if game.status == "awaiting-next":
                game.next_round()
                continue
            result = game.choose(self.fitting_labels(game)[0])
            self.assertTrue(result.correct, result.message)
            scores.append(game.score)
        self.assertEqual(game.status, "won")
        self.assertEqual(len(scores), game.total_rounds)
        gains = [scores[0]] + [b - a for a, b in zip(scores, scores[1:])]
        self.assertEqual(gains, sorted(gains))
        self.assertGreater(gains[-1], gains[0])
        self.assertEqual(game.lives, 3)
        # Further picks after winning are invalid, restart resets cleanly.
        self.assertIn("Invalid", game.act("A").message)
        game.act("R")
        self.assertEqual((game.score, game.lives, game.round_number, game.status),
                         (0, 3, 1, "playing"))

    def test_playing_wrong_loses_all_lives_and_ends_game(self):
        game = ArcadeGame(seed=3)
        while game.status == "playing":
            fitting = self.fitting_labels(game)[0]
            wrong = next(c.label for c in game.choices
                         if c.label != fitting and c.label not in game.eliminated)
            result = game.act(wrong)
            self.assertFalse(result.correct, result.message)
        self.assertEqual(game.status, "lost")
        self.assertEqual(game.lives, 0)
        self.assertLess(game.score, 0)
        score = game.score
        self.assertIn("Invalid", game.act("A").message)
        self.assertEqual(game.score, score)
        game.act("R")
        self.assertEqual((game.score, game.lives, game.status), (0, 3, "playing"))

    def test_hint_costs_points_escalates_and_never_gives_answer_away(self):
        game = ArcadeGame(seed=1)
        first_cost = game.hint_cost
        result = game.hint()
        self.assertEqual(game.score, -first_cost)
        self.assertIn(f"-{first_cost} pts", result.message)
        self.assertEqual(len(game.eliminated), 1)
        self.assertNotIn(self.fitting_labels(game)[0], game.eliminated)
        self.assertGreater(game.hint_cost, first_cost)
        # Buy hints until two starts remain; the next is refused, uncharged.
        while len(game.choices) - len(game.eliminated) > 2:
            game.hint()
        score = game.score
        refused = game.hint()
        self.assertIn("refused", refused.message)
        self.assertEqual(game.score, score)
        self.assertEqual(len(game.choices) - len(game.eliminated), 2)

    def test_invalid_buttons_cost_nothing(self):
        game = ArcadeGame(seed=1)
        # No hidden word aliases: the Buttons row is the whole command set.
        for move in ("", "Z", "N", "next", "hint", "restart", "quit", "maybe"):
            result = game.act(move)
            self.assertIn("Invalid", result.message)
            self.assertEqual((game.score, game.lives, game.status), (0, 3, "playing"))
        wrong = next(c.label for c in game.choices
                     if c.label != self.fitting_labels(game)[0])
        game.act(wrong)
        score, lives = game.score, game.lives
        self.assertIn("already eliminated", game.act(wrong).message)
        self.assertEqual((game.score, game.lives), (score, lives))

    def test_buttons_row_exactly_matches_accepted_commands_each_state(self):
        # Playing: every listed button works on a fresh copy; N does not.
        for button in ArcadeGame(seed=2).buttons():
            game = ArcadeGame(seed=2)
            self.assertNotIn("Invalid", game.act(button).message, button)
        self.assertIn("Invalid", ArcadeGame(seed=2).act("N").message)
        # Awaiting-next: only N/R/Q, and each works.
        for button in ("N", "R", "Q"):
            game = ArcadeGame(seed=2)
            game.act(self.fitting_labels(game)[0])
            self.assertEqual(self.buttons_of(game), ["N", "R", "Q"])
            self.assertNotIn("Invalid", game.act(button).message, button)
        game = ArcadeGame(seed=2)
        game.act(self.fitting_labels(game)[0])
        self.assertIn("Invalid", game.act("H").message)
        # Hint disappears from the row once only two starts remain.
        game = ArcadeGame(seed=2)
        while len(game.choices) - len(game.eliminated) > 2:
            game.hint()
        self.assertNotIn("H", self.buttons_of(game))
        self.assertIn("Invalid", game.act("H").message)
        # Won and lost: only R/Q, both live; picks and hints are dead.
        for make in (lambda: self.play_to_win(ArcadeGame(seed=2)),
                     lambda: self._lose_immediately()):
            for button in ("R", "Q"):
                game = make()
                self.assertEqual(self.buttons_of(game), ["R", "Q"])
                self.assertNotIn("Invalid", game.act(button).message, button)
            game = make()
            for dead in ("A", "H", "N"):
                self.assertIn("Invalid", game.act(dead).message, dead)
        # Quit: only R.
        game = ArcadeGame(seed=2)
        game.act("Q")
        self.assertEqual(self.buttons_of(game), ["R"])
        self.assertIn("Invalid", game.act("Q").message)
        self.assertNotIn("Invalid", game.act("R").message)

    def _lose_immediately(self):
        game = ArcadeGame(seed=2)
        while game.status == "playing":
            game.act(self.wrong_label(game))
        self.assertEqual(game.status, "lost")
        return game

    def test_every_grade_s_to_f_is_reachable_on_a_win(self):
        # Perfect run: 100+150+200+250+300 = 1000. Buying every hint in a
        # round costs 75/95/195/225/370 by round; a wrong pick costs 25.
        scenarios = [
            # (rounds where every hint is bought, wrong picks after hints
            #  in the first that many hinted rounds, score, grade)
            (0, 0, 1000, "S"),
            (1, 0, 925, "A"),    # -75
            (3, 0, 635, "B"),    # -(75+95+195)
            (4, 0, 410, "C"),    # -(75+95+195+225)
            (5, 0, 40, "D"),     # -960
            (5, 2, -10, "F"),    # -960 - 2*25, one life to spare
        ]
        for hinted_rounds, wrongs, score, grade in scenarios:
            game = ArcadeGame(seed=4)
            while game.status != "won":
                if game.status == "awaiting-next":
                    game.act("N")
                    continue
                if game.round_index < hinted_rounds:
                    while len(game.choices) - len(game.eliminated) > 2:
                        self.assertNotIn("Invalid", game.hint().message)
                    if game.round_index < wrongs:
                        result = game.act(self.wrong_label(game))
                        self.assertFalse(result.correct, result.message)
                result = game.act(self.fitting_labels(game)[0])
                self.assertTrue(result.correct, result.message)
            self.assertEqual((game.score, game.grade, result.grade),
                             (score, grade, grade), (hinted_rounds, wrongs))
            self.assertIn(f"grade {grade}", result.message)

    def test_loss_caps_at_d_and_quit_grades_f_but_keeps_a_win_grade(self):
        # Bank 100+150+200+250 = 700, then lose round 5: 700-75 = 625,
        # which would be a B on a win but caps at D on a loss.
        game = ArcadeGame(seed=3)
        while game.round_index < game.total_rounds - 1:
            if game.status == "awaiting-next":
                game.act("N")
            else:
                game.act(self.fitting_labels(game)[0])
        if game.status == "awaiting-next":
            game.act("N")
        while game.status == "playing":
            game.act(self.wrong_label(game))
        self.assertEqual((game.status, game.score, game.grade),
                         ("lost", 625, "D"))
        # Immediate loss: 3 wrong picks, -75, grade F.
        game = self._lose_immediately()
        self.assertEqual((game.score, game.grade), (-75, "F"))
        # Quitting mid-run grades F; quitting after a win keeps the grade.
        game = ArcadeGame(seed=3)
        result = game.act("Q")
        self.assertEqual((game.status, game.grade, result.grade),
                         ("quit", "F", "F"))
        game = self.play_to_win(ArcadeGame(seed=3))
        result = game.act("Q")
        self.assertEqual((game.status, game.score, game.grade),
                         ("quit", 1000, "S"))
        self.assertIn("grade S", result.message)
        game.act("R")  # the win still raises the level after quitting
        self.assertEqual(game.level, 2)

    def test_restart_reshuffles_preserves_setup_and_win_raises_level(self):
        game = ArcadeGame(seed=9)
        layouts = {tuple((c.label, c.offset_minutes) for c in game.choices)}
        for _ in range(12):
            game.act("R")
            self.assertEqual((game.score, game.lives, game.round_number,
                              game.status, game.seed, game.level),
                             (0, 3, 1, "playing", 9, 1))
            layouts.add(tuple((c.label, c.offset_minutes)
                              for c in game.choices))
        # Same setup, but the answer cannot be replayed from memory.
        self.assertGreater(len(layouts), 1)
        # Restarting after a win starts the next level: pricier hints,
        # same points, so a perfect level-2 run still grades S.
        game = self.play_to_win(ArcadeGame(seed=9))
        result = game.act("R")
        self.assertEqual((game.level, result.level, game.hint_cost), (2, 2, 40))
        self.assertIn("level 2", game.prompt())
        self.play_to_win(game)
        self.assertEqual((game.score, game.grade), (1000, "S"))
        # Restarting after a loss keeps the level.
        game = self._lose_immediately()
        game.act("R")
        self.assertEqual(game.level, 1)

    def test_hint_victim_is_not_always_first_wrong_start(self):
        # Eliminating the first wrong start every time would prove any
        # earlier surviving start fits; the victim must vary by seed.
        first_wrong_eliminated = 0
        for seed in range(40):
            game = ArcadeGame(seed=seed)
            fitting = self.fitting_labels(game)[0]
            first_wrong = next(c.label for c in game.choices
                               if c.label != fitting)
            game.hint()
            self.assertNotIn(fitting, game.eliminated)
            self.assertEqual(len(game.eliminated), 1)
            if game.eliminated == {first_wrong}:
                first_wrong_eliminated += 1
        self.assertLess(first_wrong_eliminated, 40)
        # Same seed, same hint (deterministic setup).
        one, two = ArcadeGame(seed=5), ArcadeGame(seed=5)
        one.hint()
        two.hint()
        self.assertEqual(one.eliminated, two.eliminated)

    def test_explicit_seed_is_deterministic_and_default_seed_is_chosen(self):
        one, two = ArcadeGame(seed=5), ArcadeGame(seed=5)
        self.assertEqual(
            [(c.label, c.offset_minutes, c.lines) for c in one.choices],
            [(c.label, c.offset_minutes, c.lines) for c in two.choices])
        self.assertIsInstance(ArcadeGame().seed, int)

    def test_scripted_arcade_can_restart_or_quit_after_win_and_loss(self):
        # Build a winning script from the fitting labels, then R (level 2)
        # and Q: both end-state buttons must be live in the CLI loop.
        probe = ArcadeGame(seed=6)
        actions = []
        while probe.status != "won":
            if probe.status == "awaiting-next":
                actions.append("N")
                probe.act("N")
            else:
                label = self.fitting_labels(probe)[0]
                actions.append(label)
                probe.act(label)
        output = []
        game = run_arcade(6, ",".join(actions + ["R", "Q"]),
                          print_fn=output.append)
        text = "\n".join(output)
        self.assertEqual((game.status, game.level), ("quit", 2))
        self.assertIn("grade S", text)
        self.assertIn("Buttons: [R] [Q]", text)
        # Losing script: three wrong starts, then R and Q.
        probe = ArcadeGame(seed=6)
        actions = []
        while probe.status == "playing":
            label = self.wrong_label(probe)
            actions.append(label)
            probe.act(label)
        output = []
        game = run_arcade(6, ",".join(actions + ["R", "Q"]),
                          print_fn=output.append)
        text = "\n".join(output)
        self.assertEqual((game.status, game.level, game.score), ("quit", 1, 0))
        self.assertIn("game over", text)
        self.assertIn("Buttons: [R] [Q]", text)

    def test_terminal_arcade_lists_buttons_and_handles_scripted_play(self):
        result = subprocess.run(
            [sys.executable, str(Path(__file__).with_name("planner.py")),
             "arcade", "--seed", "1", "--actions", "Z,H,R,Q"],
            capture_output=True, text=True, check=False, timeout=10,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Arcade Quarter — level 1 · round 1/", result.stdout)
        self.assertIn("GOAL:", result.stdout)
        self.assertIn("DANGER:", result.stdout)
        self.assertIn("[A]", result.stdout)
        self.assertIn("Buttons: [A] [B] [C] [D] [H] [R] [Q]", result.stdout)
        self.assertIn("Invalid:", result.stdout)
        self.assertIn("Hint (-30 pts)", result.stdout)
        self.assertIn("New game — level 1, reshuffled.", result.stdout)
        self.assertIn("Quit.", result.stdout)


if __name__ == "__main__":
    unittest.main()
