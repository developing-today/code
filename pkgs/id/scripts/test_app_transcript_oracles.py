"""Check the hand-authored ID research oracles, not a guest implementation."""
import json
import unittest
from pathlib import Path

EVIDENCE = Path(__file__).resolve().parents[1] / "book/research/evidence"
COUNTS = {
    "colony/two-deliveries": 8,
    "orbit-arcade/edge-descent": 5,
    "burrow/detour-to-exit": 5,
    "cells/translated-glider": 5,
    "sketch/redo-as-new-stroke": 6,
    "mind-map/same-label-distinct-nodes": 4,
}
UNCHANGED = {
    ("colony/two-deliveries", 2): "pack-full",
    ("orbit-arcade/edge-descent", 2): "already-folded",
    ("orbit-arcade/edge-descent", 4): "presentation-only",
    ("burrow/detour-to-exit", 3): "blocked-rock",
    ("cells/translated-glider", 3): "recovered",
    ("sketch/redo-as-new-stroke", 1): "preview-only",
    ("sketch/redo-as-new-stroke", 2): "preview-only",
    ("sketch/redo-as-new-stroke", 6): "already-folded",
    ("mind-map/same-label-distinct-nodes", 4): "refused-cycle",
}


class TranscriptOracleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.vectors = json.loads((EVIDENCE / "app-vectors.json").read_text(encoding="utf-8"))
        cls.prior = json.loads((EVIDENCE / "app-fixtures.json").read_text(encoding="utf-8"))

    def test_six_scenarios_and_thirty_three_ordered_steps(self):
        vectors = self.vectors
        self.assertEqual(vectors["format"], "id-program-proposed-play-transcripts")
        self.assertEqual(vectors["version"], 1)
        counts = {}
        for case in vectors["scenarios"]:
            self.assertNotIn(case["id"], counts)
            steps = case["steps"]
            counts[case["id"]] = len(steps)
            self.assertEqual([step["n"] for step in steps], list(range(1, len(steps) + 1)))
        self.assertEqual(counts, COUNTS)
        self.assertEqual(sum(counts.values()), 33)

    def test_prior_cases_and_complete_projections(self):
        earlier_ids = [fixture["id"] for fixture in self.prior["fixtures"]]
        self.assertEqual(len(earlier_ids), len(set(earlier_ids)))
        for case in self.vectors["scenarios"]:
            with self.subTest(case=case["id"]):
                self.assertIn(case["prior_fixture"], earlier_ids)
                self.assertEqual(case["id"].split("/")[0], case["prior_fixture"])
                shape = {key: type(value) for key, value in case["initial"].items()}
                self.assertTrue(shape)
                for step in case["steps"]:
                    self.assertEqual({key: type(value) for key, value in step["after"].items()}, shape)
                    self.assertIsInstance(step["outcome"], str)
                    self.assertTrue(step["outcome"].strip())
                    self.assertTrue(step["input"]["kind"].strip())

    def test_refusals_replay_presentation_and_restore_leave_records_unchanged(self):
        checked = set()
        for case in self.vectors["scenarios"]:
            previous = case["initial"]
            for step in case["steps"]:
                key = case["id"], step["n"]
                if key in UNCHANGED:
                    with self.subTest(case=key[0], step=key[1]):
                        self.assertEqual(step["outcome"], UNCHANGED[key])
                        self.assertEqual(step["after"], previous)
                    checked.add(key)
                previous = step["after"]
        self.assertEqual(checked, UNCHANGED.keys())

    def test_cells_glider_replays_independently_after_checkpoint(self):
        case = next(case for case in self.vectors["scenarios"] if case["id"] == "cells/translated-glider")
        setup = case["setup"]
        self.assertEqual((setup["rule"], setup["neighborhood"], setup["boundary"], setup["clock"]),
                         ("B3/S23", "Moore-8", "dead-exterior", "manual"))
        width, height = setup["board"]
        board = {(x, y) for y in range(height) for x in range(width)}
        initial = {tuple(cell) for cell in case["initial"]["live"]}
        self.assertLessEqual(initial, board)
        self.assertEqual(len(initial), len(case["initial"]["live"]))
        live = initial.copy()
        generation = case["initial"]["generation"]
        receipts = {}

        for step in case["steps"]:
            with self.subTest(step=step["n"]):
                action = step["input"]
                if action["kind"] == "Step":
                    next_live = set()
                    for x, y in board:
                        neighbors = sum(
                            (x + dx, y + dy) in live
                            for dx in (-1, 0, 1)
                            for dy in (-1, 0, 1)
                            if (dx, dy) != (0, 0)
                        )
                        if neighbors == 3 or (neighbors == 2 and (x, y) in live):
                            next_live.add((x, y))
                    live = next_live
                    generation += 1
                    receipts[action["event"]] = (generation, frozenset(live))
                else:
                    self.assertEqual(action["kind"], "CheckpointAndReopen")
                    generation, saved = receipts[action["at"]]
                    live = set(saved)
                expected = step["after"]
                self.assertEqual(generation, expected["generation"])
                self.assertEqual(
                    [[x, y] for x, y in sorted(live, key=lambda cell: (cell[1], cell[0]))],
                    expected["live"],
                )
        self.assertEqual(generation, 4)
        self.assertEqual(live, {(x + 1, y + 1) for x, y in initial})

    def test_burrow_detour_replays_digs_and_exit_independently(self):
        case = next(case for case in self.vectors["scenarios"] if case["id"] == "burrow/detour-to-exit")
        setup, initial = case["setup"], case["initial"]
        width, height = setup["board"]
        rocks = {tuple(cell) for cell in setup["rocks"]}
        exit_cell = tuple(setup["exit"])
        position = tuple(initial["digger"])
        soil = {tuple(cell) for cell in initial["soil"]}
        directions = {"N": (0, -1), "E": (1, 0), "S": (0, 1), "W": (-1, 0)}
        cleared = initial["cleared_count"]
        phase = initial["phase"]

        for step in case["steps"]:
            with self.subTest(step=step["n"]):
                event = step["input"]
                dx, dy = directions[event["direction"]]
                candidate = (position[0] + dx, position[1] + dy)
                self.assertTrue(0 <= candidate[0] < width and 0 <= candidate[1] < height)
                self.assertEqual(phase, "digging")
                if candidate in rocks:
                    self.assertEqual(event["kind"], "Dig")
                    outcome = "blocked-rock"
                elif event["kind"] == "Dig":
                    self.assertIn(candidate, soil)
                    soil.remove(candidate)
                    position = candidate
                    cleared += 1
                    outcome = "cleared"
                else:
                    self.assertEqual(event["kind"], "Walk")
                    self.assertEqual(candidate, exit_cell)
                    self.assertGreaterEqual(cleared, setup["required_clears"])
                    position, phase, outcome = candidate, "escaped", "escaped"

                self.assertEqual(step["outcome"], outcome)
                self.assertEqual(step["after"], {
                    "digger": list(position),
                    "soil": [list(cell) for cell in sorted(soil, key=lambda cell: (cell[1], cell[0]))],
                    "cleared_count": cleared,
                    "phase": phase,
                })
        self.assertEqual((position, cleared, phase), (exit_cell, setup["required_clears"], "escaped"))

    def test_sketch_redo_keeps_original_tombstone_and_uses_fresh_id(self):
        case = next(case for case in self.vectors["scenarios"] if case["id"] == "sketch/redo-as-new-stroke")
        actor = case["setup"]["actor"]
        self.assertEqual(case["initial"], {"visible_strokes": [], "tombstones": []})
        draft = []
        retained = {}
        tombstones = set()
        applied = set()
        for step in case["steps"]:
            with self.subTest(step=step["n"]):
                event = step["input"]
                kind = event["kind"]
                if kind == "BeginDraft":
                    self.assertFalse(draft)
                    draft = [list(event["at"])]
                    outcome = "preview-only"
                elif kind == "AppendDraftVertices":
                    self.assertTrue(draft)
                    draft.extend(list(vertex) for vertex in event["points"])
                    outcome = "preview-only"
                elif kind == "ConfirmStroke":
                    self.assertTrue(draft)
                    self.assertNotIn(event["id"], retained)
                    retained[event["id"]] = {
                        "id": event["id"], "author": actor, "points": draft, "copy_of": None,
                    }
                    draft = []
                    outcome = "added"
                elif kind == "UndoOwnStroke":
                    identifier = event["id"]
                    self.assertEqual(retained[identifier]["author"], actor)
                    self.assertNotIn(identifier, tombstones)
                    tombstones.add(identifier)
                    outcome = "tombstoned"
                elif kind == "CopyOwnStroke":
                    source = event["copy_of"]
                    self.assertIn(source, tombstones)
                    self.assertEqual(retained[source]["author"], actor)
                    self.assertNotIn(event["id"], retained)
                    retained[event["id"]] = {
                        "id": event["id"], "author": actor,
                        "points": [list(vertex) for vertex in retained[source]["points"]],
                        "copy_of": source,
                    }
                    outcome = "added-with-fresh-id"
                else:
                    self.assertEqual(kind, "Redeliver")
                    self.assertIn(event["ref"], applied)
                    outcome = "already-folded"

                if "event" in event:
                    self.assertNotIn(event["event"], applied)
                    applied.add(event["event"])
                self.assertEqual(step["outcome"], outcome)
                self.assertEqual(step["after"], {
                    "visible_strokes": [row for key, row in retained.items() if key not in tombstones],
                    "tombstones": sorted(tombstones),
                })

    def test_orbit_replays_edge_descent_without_advancing_presentation_frames(self):
        case = next(case for case in self.vectors["scenarios"] if case["id"] == "orbit-arcade/edge-descent")
        initial, setup = case["initial"], case["setup"]
        width, _ = setup["board"]
        tick, score, phase = initial["tick"], initial["score"], initial["phase"]
        cannon = list(initial["cannon"])
        east = initial["formation_direction"] == "E"
        targets = {row["id"]: tuple(row["at"]) for row in initial["targets"]}
        shots = {row["id"]: tuple(row["at"]) for row in initial["shots"]}
        pending = list(initial["pending"])
        seen = set()

        for step in case["steps"]:
            with self.subTest(step=step["n"]):
                event = step["input"]
                kind = event["kind"]
                if kind == "QueueControls":
                    self.assertNotIn(event["id"], seen)
                    seen.add(event["id"])
                    pending.append({key: event[key] for key in ("id", "for_tick", "steer", "fire")})
                    outcome = "queued"
                elif kind == "Redeliver":
                    self.assertIn(event["ref"], seen)
                    outcome = "already-folded"
                elif kind == "RenderFrames":
                    self.assertGreater(event["count"], 0)
                    outcome = "presentation-only"
                else:
                    self.assertEqual(kind, "Tick")
                    self.assertEqual(event["number"], tick + 1)
                    tick += 1
                    for command in pending:
                        if command["for_tick"] == tick:
                            cannon[0] = min(width - 1, max(0, cannon[0] + command["steer"]))
                            if command["fire"]:
                                shots[command["id"]] = tuple(cannon)
                    pending = [command for command in pending if command["for_tick"] > tick]

                    descended = False
                    if tick % setup["formation_move_every"] == 0:
                        delta = 1 if east else -1
                        descended = any(not 0 <= x + delta < width for x, _ in targets.values())
                        if descended:
                            east = not east
                            targets = {key: (x, y + 1) for key, (x, y) in targets.items()}
                        else:
                            targets = {key: (x + delta, y) for key, (x, y) in targets.items()}
                    shots = {key: (x, y - 1) for key, (x, y) in shots.items() if y > 0}
                    hits = []
                    for shot, point in list(shots.items()):
                        target = next((key for key, at in targets.items() if at == point), None)
                        if target is not None:
                            hits.append(target)
                            del targets[target]
                            del shots[shot]
                            score += setup["score_per_hit"]
                    if not targets:
                        phase = "wave-clear"
                        self.assertEqual(len(hits), 1)
                        outcome = f"hit-{hits[0]}-and-clear"
                    else:
                        self.assertTrue(descended)
                        outcome = "steer-fire-and-descend"

                self.assertEqual(step["outcome"], outcome)
                self.assertEqual(step["after"], {
                    "tick": tick, "cannon": cannon,
                    "targets": [{"id": key, "at": list(at)} for key, at in targets.items()],
                    "formation_direction": "E" if east else "W",
                    "shots": [{"id": key, "at": list(at)} for key, at in shots.items()],
                    "pending": pending, "score": score, "phase": phase,
                })

    def test_colony_replays_capacity_and_exactly_two_deliveries(self):
        case = next(case for case in self.vectors["scenarios"] if case["id"] == "colony/two-deliveries")
        initial, setup = case["initial"], case["setup"]
        width, height = setup["board"]
        stockpile = tuple(setup["stockpile"])
        worker = tuple(initial["worker"])
        ores = {tuple(cell) for cell in initial["ore_cells"]}
        pack, stored, phase = initial["pack_ore"], initial["stored_ore"], initial["phase"]
        directions = {"N": (0, -1), "E": (1, 0), "S": (0, 1), "W": (-1, 0)}

        for step in case["steps"]:
            with self.subTest(step=step["n"]):
                action = step["input"]
                self.assertEqual(phase, "working")
                if action["kind"] == "Deposit":
                    self.assertEqual(worker, stockpile)
                    self.assertGreater(pack, 0)
                    stored, pack = stored + pack, 0
                    if stored >= setup["delivery_goal"]:
                        phase, outcome = "supplied", "supply-goal-met"
                    else:
                        outcome = "stored"
                else:
                    dx, dy = directions[action["direction"]]
                    destination = (worker[0] + dx, worker[1] + dy)
                    self.assertTrue(0 <= destination[0] < width and 0 <= destination[1] < height)
                    if action["kind"] == "Walk":
                        worker, outcome = destination, "moved"
                    else:
                        self.assertEqual(action["kind"], "Mine")
                        self.assertIn(destination, ores)
                        if pack >= setup["pack_capacity"]:
                            outcome = "pack-full"
                        else:
                            ores.remove(destination)
                            pack += 1
                            outcome = "extracted"
                self.assertEqual(step["outcome"], outcome)
                self.assertEqual(step["after"], {
                    "worker": list(worker),
                    "ore_cells": [list(cell) for cell in sorted(ores, key=lambda cell: (cell[1], cell[0]))],
                    "pack_ore": pack,
                    "stored_ore": stored,
                    "phase": phase,
                })
        self.assertEqual((stored, pack, phase), (setup["delivery_goal"], 0, "supplied"))

    def test_mind_map_preserves_identity_and_refuses_a_sequential_cycle(self):
        case = next(case for case in self.vectors["scenarios"] if case["id"] == "mind-map/same-label-distinct-nodes")
        initial = case["initial"]
        root = initial["root"]
        nodes = {node["id"]: dict(node) for node in initial["nodes"]}
        links = {(edge["from"], edge["to"]) for edge in initial["cross_links"]}
        self.assertEqual(len(nodes), len(initial["nodes"]))
        self.assertEqual(nodes["U"]["name"], nodes["V"]["name"])
        for step in case["steps"]:
            with self.subTest(step=step["n"]):
                event = step["input"]
                match event["kind"]:
                    case "AddCrossLink":
                        source, target = event["source"], event["target"]
                        self.assertIn(source, nodes)
                        self.assertIn(target, nodes)
                        self.assertNotEqual(source, target)
                        links.add((source, target))
                        outcome = "linked"
                    case "Rename":
                        nodes[event["id"]]["name"] = event["name"]
                        outcome = "renamed"
                    case "Reparent":
                        identifier, cursor = event["id"], event["new_parent"]
                        traversed = set()
                        while cursor is not None and cursor != identifier:
                            self.assertNotIn(cursor, traversed, "initial parent chain must be acyclic")
                            traversed.add(cursor)
                            cursor = nodes[cursor]["parent"]
                        if cursor == identifier:
                            outcome = "refused-cycle"
                        else:
                            nodes[identifier]["parent"] = event["new_parent"]
                            outcome = "moved"
                    case other:
                        self.fail(f"unexpected Mind Map input: {other}")
                self.assertIsNone(nodes[root]["parent"])
                self.assertEqual(step["outcome"], outcome)
                self.assertEqual(step["after"], {
                    "root": root,
                    "nodes": [nodes[key] for key in sorted(nodes)],
                    "cross_links": [{"from": source, "to": target} for source, target in sorted(links)],
                })

    def test_replay_and_reopen_point_to_earlier_commits(self):
        for case in self.vectors["scenarios"]:
            seen = set()
            for step in case["steps"]:
                with self.subTest(case=case["id"], step=step["n"]):
                    action = step["input"]
                    kind = action["kind"]
                    if kind == "Redeliver":
                        self.assertIn(action["ref"], seen)
                    elif kind == "CheckpointAndReopen":
                        self.assertIn(action["at"], seen)
                    name = "id" if kind == "QueueControls" else "event"
                    if name in action:
                        event = action[name]
                        self.assertNotIn(event, seen)
                        seen.add(event)


if __name__ == "__main__":
    unittest.main()
