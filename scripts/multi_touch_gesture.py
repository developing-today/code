#!/usr/bin/env python3
"""Multi-touch input in the world-session gesture subset (#22321).

IDEA-0263: the v1 gesture subset admits one contact.  A second
simultaneous contact is refused producer-side as
``multi_touch_deferred``; pinch and stylus hover are likewise
excluded by name rather than silently dropped.  A delayed lift whose
pointer id was reused by a newer press must not end the new contact.
Pure state machine so shells share one refusal vocabulary.
Refs #18437, #2056.
"""

from __future__ import annotations

import sys

REFUSALS = {
    "multi_touch_deferred": "second simultaneous contact in v1 subset",
    "pinch_deferred": "pinch gesture not in v1 subset",
    "stylus_hover_excluded": "stylus hover not in v1 subset",
}


class GestureSubset:
    """One-contact gesture state machine (v1 subset)."""

    def __init__(self):
        self.active = None  # {pointer_id, kind, pressed_at}

    def press(self, pointer_id, kind="touch", at=0):
        """Admit or refuse a press; returns (accepted, refusal|None)."""
        if kind == "stylus_hover":
            return False, "stylus_hover_excluded"
        if kind == "pinch":
            return False, "pinch_deferred"
        if kind not in ("touch", "stylus", "mouse"):
            raise ValueError(f"unknown pointer kind {kind!r}")
        if self.active is not None:
            if self.active["pointer_id"] == pointer_id:
                return False, "multi_touch_deferred"
            return False, "multi_touch_deferred"
        self.active = {"pointer_id": pointer_id, "kind": kind,
                       "pressed_at": at}
        return True, None

    def lift(self, pointer_id, at=0):
        """Release the active contact.

        A lift for a reused pointer id timestamped before the current
        press is a delayed lift from the previous contact and is
        ignored; a genuine lift at/after the press releases.
        Returns (released, reason).
        """
        if self.active is None:
            return False, "no-active-contact"
        if self.active["pointer_id"] != pointer_id:
            return False, "unknown-pointer"
        if at < self.active["pressed_at"]:
            return False, "stale-lift-reused-id"
        self.active = None
        return True, "released"

    def cancel(self):
        was = self.active is not None
        self.active = None
        return was


def refusal_detail(code):
    if code not in REFUSALS:
        raise ValueError(f"unknown refusal {code!r}")
    return REFUSALS[code]


def main(argv=None):
    gesture = GestureSubset()
    assert gesture.press(1, at=10) == (True, None)
    assert gesture.press(2, at=11) == (False, "multi_touch_deferred")
    assert gesture.lift(1, at=5) == (False, "stale-lift-reused-id")
    assert gesture.lift(1, at=12) == (True, "released")
    print("gesture subset: one contact, named refusals, stale lift held")
    return 0


if __name__ == "__main__":
    sys.exit(main())
