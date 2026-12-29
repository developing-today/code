import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import card_shuffle_audit
import midway_tape_audit
import rocjson_helper_audit
import workspace_handler_audit


def make_tree(files):
    td = tempfile.TemporaryDirectory()
    root = Path(td.name)
    for rel, text in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
    return td, root


class CardShuffleTests(unittest.TestCase):
    def test_detects_private_definition(self):
        hits = card_shuffle_audit.scan_text(
            "shuffled : List(U8), U64 -> List(U8)\nshuffled = |cards, s| cards"
        )
        self.assertEqual([h[0] for h in hits], ["private_shuffle"] * 2)

    def test_detects_shuffle_name(self):
        hits = card_shuffle_audit.scan_text("shuffle = |deck| deck")
        self.assertEqual(len(hits), 1)

    def test_shared_use_is_clean(self):
        text = "import cards.Cards\ndeal = Cards.draw_shuffle(state)"
        self.assertEqual(card_shuffle_audit.scan_text(text), [])

    def test_call_site_is_not_a_definition(self):
        self.assertEqual(card_shuffle_audit.scan_text("x = shuffled(deck, 1)"), [])

    def test_scan_tree_counts(self):
        td, root = make_tree(
            {
                "a/Game.roc": "shuffled = |c, s| c\n",
                "b/Game.roc": "deal = Cards.draw_order(cards, s)\n",
                "b/notes.txt": "shuffled = ignored\n",
            }
        )
        with td:
            results, shared = card_shuffle_audit.scan_tree(root)
        self.assertEqual(len(results), 1)
        self.assertEqual(shared, 1)


class MidwayTapeTests(unittest.TestCase):
    def test_detects_hand_header(self):
        hits = midway_tape_audit.scan_text(
            'snapshot = |m| "ABC${(m.seed + 10).to_str()}${m.path}"'
        )
        self.assertEqual([h[0] for h in hits], ["hand_header"])

    def test_detects_unspaced_seed_offset(self):
        hits = midway_tape_audit.scan_text("n = seed+10")
        self.assertEqual(len(hits), 1)

    def test_shared_tape_is_clean(self):
        text = "snapshot = |m| Tape.write(TAG, m.seed, m.difficulty, m.path)"
        self.assertEqual(midway_tape_audit.scan_text(text), [])

    def test_other_seed_arithmetic_is_clean(self):
        self.assertEqual(midway_tape_audit.scan_text("n = seed + 100"), [])

    def test_scan_tree_counts(self):
        td, root = make_tree(
            {
                "a/Game.roc": "s = seed + 10\n",
                "b/Game.roc": "x = Tape.write(TAG, seed, 1, path)\n"
                "y = Tape.replay(text, TAG, opts, start, upd, snap)\n"
                "z = Record.completion(fields)\n",
            }
        )
        with td:
            results, shared = midway_tape_audit.scan_tree(root)
        self.assertEqual(len(results), 1)
        self.assertEqual(
            shared,
            {"tape_write": 1, "tape_replay": 1, "record_completion": 1},
        )

    def test_custom_inventory_is_not_limited_to_two_digit_headers(self):
        td, root = make_tree(
            {
                "gilded-draw/game/Game.roc": "seed = m.seed + 10000000000",
                "twelve-bridges/game/Game.roc": "seed = m.seed + 10",
            }
        )
        with td:
            layouts = midway_tape_audit.documented_layouts(root)
            self.assertEqual(len(layouts), 16)
            self.assertEqual(len({app for app, _, _ in layouts}), 16)
            self.assertIn(("gilded-draw", "seed11_pick_log", True), layouts)
            self.assertIn(("twelve-bridges", "replay_cursor", True), layouts)
            self.assertIn(("fleet-five", "custom", False), layouts)
            markers, _ = midway_tape_audit.scan_tree(root)
            self.assertEqual(
                [match[1] for match in markers], ["twelve-bridges/game/Game.roc"]
            )


class RocJsonHelperTests(unittest.TestCase):
    def test_detects_helper_definitions(self):
        hits = rocjson_helper_audit.scan_text(
            'json_bool_or = |v, k, fb| fb\nencode_json_safe = |v| "{}"'
        )
        self.assertEqual(
            [h[0] for h in hits],
            ["helper_json_bool_or", "helper_encode_json_safe"],
        )

    def test_detects_signature_line(self):
        hits = rocjson_helper_audit.scan_text("parse_u64_or : Str, U64 -> U64")
        self.assertEqual([h[0] for h in hits], ["helper_parse_u64_or"])

    def test_shared_reader_is_clean(self):
        text = 'name = RocJson.get_string_or(value, "name", "")'
        self.assertEqual(rocjson_helper_audit.scan_text(text), [])

    def test_call_site_is_not_a_definition(self):
        self.assertEqual(
            rocjson_helper_audit.scan_text('x = json_u64_or(v, "n", 0)'), []
        )

    def test_scan_tree_counts(self):
        td, root = make_tree(
            {
                "a/Game.roc": 'string_value = |v| ""\n',
                "b/Game.roc": 'x = RocJson.encode_or(value, "{}")\n',
            }
        )
        with td:
            results, shared = rocjson_helper_audit.scan_tree(root)
        self.assertEqual([r[0] for r in results], ["helper_string_value"])
        self.assertEqual(shared, 1)


class WorkspaceHandlerTests(unittest.TestCase):
    def test_detects_handler_definitions(self):
        hits = workspace_handler_audit.scan_text(
            "handle_export = |m, args| m\nhandle_undo = |m| m"
        )
        self.assertEqual(
            [h[0] for h in hits],
            ["handler_handle_export", "handler_handle_undo"],
        )

    def test_detects_is_empty_ws(self):
        hits = workspace_handler_audit.scan_text("is_empty_ws : State -> Bool")
        self.assertEqual([h[0] for h in hits], ["handler_is_empty_ws"])

    def test_shared_module_is_clean(self):
        text = "next = WorkspaceCommands.dispatch(state, args)"
        self.assertEqual(workspace_handler_audit.scan_text(text), [])

    def test_call_site_is_not_a_definition(self):
        self.assertEqual(
            workspace_handler_audit.scan_text("x = handle_history(model, [])"), []
        )

    def test_scan_tree_counts(self):
        td, root = make_tree(
            {
                "a/App.roc": "handle_presets = |m, args| m\n",
                "b/App.roc": "x = WorkspaceLine.dispatch(state, args)\n",
            }
        )
        with td:
            results, shared = workspace_handler_audit.scan_tree(root)
        self.assertEqual([r[0] for r in results], ["handler_handle_presets"])
        self.assertEqual(shared, 1)


if __name__ == "__main__":
    unittest.main()
