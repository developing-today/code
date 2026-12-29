"""Local namespace oracles for explicit fallback and date-based answers."""

import unittest
from datetime import date, datetime, timedelta
from itertools import product

from names import resolve

ALICE, BOB = "a" * 64, "b" * 64
FIRST, SECOND = ("content/raw-blake3-256." + c * 64 for c in "12")


def layer(label, **bindings):
    return {"layer": label, "bindings": bindings}


class NamespaceTests(unittest.TestCase):
    def test_owner_and_exact_spelling_are_part_of_the_key(self):
        policy = {ALICE: [layer("apps", chat=FIRST)], BOB: [layer("apps", chat=SECOND)]}
        visible = {FIRST, SECOND}
        self.assertEqual(resolve(policy, ALICE, "chat", visible), FIRST)
        self.assertEqual(resolve(policy, BOB, "chat", visible), SECOND)
        self.assertIsNone(resolve(policy, ALICE, "Chat", visible))
        self.assertIsNone(resolve(policy, "c" * 64, "chat", visible))

    def test_first_declared_answer_wins_even_when_invisible(self):
        # Exhaustive model over three layers with missing, hidden and visible slots.
        for slots in product([None, FIRST, SECOND], repeat=3):
            layers = [
                layer(str(i), **({"chat": value} if value else {}))
                for i, value in enumerate(slots)
            ]
            first = next(filter(None, slots), None)
            expected = SECOND if first == SECOND else None
            self.assertEqual(resolve({ALICE: layers}, ALICE, "chat", {SECOND}), expected)

    def test_daily_uses_utc_epoch_and_never_skips_hidden_days(self):
        name = "quote-of-the-day"
        app = {"app": "daily", "ids": [FIRST, SECOND]}
        policy = {ALICE: [layer("app", **{name: app}), layer("backup", **{name: SECOND})]}
        for offset, expected in enumerate([None, SECOND, None, SECOND]):
            day = date(1970, 1, 1) + timedelta(days=offset)
            self.assertEqual(resolve(policy, ALICE, name, {SECOND}, day=day), expected)

    def test_invalid_policies_are_refused_before_any_answer(self):
        valid = layer("apps", chat=FIRST)
        for invalid in [
            valid,  # duplicate layer name
            dict(valid, layer="extra", redirect=BOB),
            layer("extra", other={"app": "exec", "ids": [FIRST]}),
            layer("extra", other={"app": "daily", "ids": []}),
            layer("extra", other=FIRST + "0"),
            layer("extra", other=None),
        ]:
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                resolve({ALICE: [valid, invalid]}, ALICE, "chat", {FIRST})
        for owner in [ALICE.upper(), ALICE[:-1], ALICE + "\n"]:
            with self.assertRaises(ValueError):
                resolve({ALICE: [valid]}, owner, "chat", {FIRST})

    def test_malformed_visible_or_day_is_refused_before_any_answer(self):
        policy = {ALICE: [layer("apps", chat=FIRST)]}
        for visible in (None, 123, FIRST, [FIRST], {FIRST, 123}, {None}):
            with self.subTest(visible=visible), self.assertRaises(ValueError):
                resolve(policy, ALICE, "chat", visible)
            with self.subTest(visible=visible), self.assertRaises(ValueError):
                resolve({}, ALICE, "chat", visible)
        self.assertEqual(resolve(policy, ALICE, "chat", frozenset({FIRST})), FIRST)
        daily = {ALICE: [layer("app", **{"quote": {"app": "daily", "ids": [FIRST]}})]}
        for day in ("2026-01-01", 20260101, datetime(2026, 1, 1)):
            with self.subTest(day=day), self.assertRaises(ValueError):
                resolve(daily, ALICE, "quote", {FIRST}, day=day)

    def test_blank_labels_duplicate_daily_and_junk_visible_refused(self):
        # Oracle (#23503): labels are non-blank, daily ids distinct,
        # visible entries canonical object IDs.
        for policy, name, visible in (
                ({ALICE: [layer(" ", chat=FIRST)]}, "chat", {FIRST}),
                ({ALICE: [layer("apps", **{"  ": FIRST})]}, "  ", {FIRST}),
                ({ALICE: [layer("apps", chat=FIRST)]}, " ", {FIRST}),
                ({ALICE: [layer("app", quote={"app": "daily",
                                              "ids": [FIRST, FIRST]})]},
                 "quote", {FIRST}),
                ({ALICE: [layer("apps", chat=FIRST)]}, "chat", {"junk", FIRST})):
            with self.assertRaises(ValueError):
                resolve(policy, ALICE, name, visible)

    def test_unbounded_policy_and_visible_refused(self):
        # Boundary: owners/bindings/visible caps fail closed.
        owners = {f"{i:064x}": [] for i in range(1025)}
        with self.assertRaises(ValueError):
            resolve(owners, ALICE, "chat", {FIRST})
        bindings = {f"n{i}": FIRST for i in range(4097)}
        with self.assertRaises(ValueError):
            resolve({ALICE: [{"layer": "apps", "bindings": bindings}]},
                    ALICE, "chat", {FIRST})
        visible = {"content/raw-blake3-256." + f"{i:064x}"
                   for i in range(100001)}
        with self.assertRaises(ValueError):
            resolve({}, ALICE, "chat", visible)
class NamespaceBoundTests(unittest.TestCase):
    """Oracle (#23585): outer containers capped before iterating."""

    def test_owners_capped_at_1024(self):
        policy = {f"{i:064x}": [] for i in range(1023)}
        policy[ALICE] = [layer("apps", chat=FIRST)]
        self.assertEqual(resolve(policy, ALICE, "chat", {FIRST}), FIRST)
        policy[f"{1024:064x}"] = []
        self.assertEqual(len(policy), 1025)
        with self.assertRaises(ValueError):
            resolve(policy, ALICE, "chat", {FIRST})

    def test_bindings_per_layer_capped_at_4096(self):
        bindings = {f"name-{i}": FIRST for i in range(4096)}
        policy = {ALICE: [{"layer": "apps", "bindings": bindings}]}
        self.assertEqual(resolve(policy, ALICE, "name-0", {FIRST}), FIRST)
        bindings["name-4096"] = FIRST
        with self.assertRaises(ValueError):
            resolve(policy, ALICE, "name-0", {FIRST})

    def test_visible_capped_at_10000(self):
        policy = {ALICE: [layer("apps", chat=FIRST)]}
        visible = {"content/raw-blake3-256." + f"{i:064x}" for i in range(10000)}
        visible.add(FIRST)
        self.assertEqual(len(visible), 10001)
        with self.assertRaises(ValueError):
            resolve(policy, ALICE, "chat", visible)
        visible.discard(FIRST)
        self.assertIsNone(resolve(policy, ALICE, "chat", visible))


class PaddedLabelTests(unittest.TestCase):
    def test_padded_labels_are_refused(self):
        # Oracle (#23646): leading/trailing-space layer, binding and
        # lookup spellings fail closed, never resolve as distinct keys.
        for padded in (" chat", "chat ", " chat "):
            with self.subTest(padded=padded):
                with self.assertRaises(ValueError):
                    resolve({ALICE: [layer("apps", **{padded: FIRST})]},
                            ALICE, padded, {FIRST})
                with self.assertRaises(ValueError):
                    resolve({ALICE: [layer(padded, chat=FIRST)]},
                            ALICE, "chat", {FIRST})
                with self.assertRaises(ValueError):
                    resolve({ALICE: [layer("apps", chat=FIRST)]},
                            ALICE, padded, {FIRST})
