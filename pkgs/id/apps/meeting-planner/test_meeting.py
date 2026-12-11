import unittest

from meeting import calendar, plan


class MeetingTests(unittest.TestCase):
    def test_full_slot_must_fit_before_closing_time(self):
        meeting = plan("2026-03-13T16:30", "UTC", "Europe/London", "60", "ask", "Work")
        self.assertEqual(list(meeting.suggestions()), [])

    def test_calendar_folds_utf8_and_escapes_text(self):
        title = "Budget, review; " + "界" * 30
        meeting = plan("2026-03-12T09:00", "America/Chicago", "Europe/London", "30", "ask", title)
        data = calendar(meeting, meeting.start)
        for line in data.split(b"\r\n"):
            self.assertLessEqual(len(line), 75)
            line.decode("utf-8")
        unfolded = data.replace(b"\r\n ", b"").decode("utf-8")
        self.assertIn("SUMMARY:Budget\\, review\\; " + "界" * 30 + "\r\n", unfolded)
        self.assertIn("DTSTART:20260312T140000Z", unfolded)

    def test_rejects_bad_zone_duration_and_control_characters(self):
        args = ["2026-03-12T09:00", "UTC", "Europe/London", "30", "ask", "Work"]
        for i, value in [(2, "../etc/passwd"), (3, "0"), (3, "241"), (5, "x\r\ny")]:
            with self.subTest(value=value), self.assertRaises(ValueError):
                plan(*(args[:i] + [value] + args[i + 1:]))


if __name__ == "__main__":
    unittest.main()
