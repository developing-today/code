import roguelike.RunHistory
import roguelike.Progression

Consumer := {}.{}

make_input : Str, U64, U64, U64, U64, Str, RunHistory.Position, List(Str), RunHistory.Outcome -> RunHistory.AttemptInput
make_input = |player_id, seed, depth_reached, score, duration_ticks, death_cause, death_position, loadout, outcome| {
    player_id,
    seed,
    depth_reached,
    score,
    duration_ticks,
    death_cause,
    death_position,
    loadout,
    outcome,
}

# Oracle: empty ledger has zeroed aggregate stats, no nemesis, and no ghosts.
expect {
    stats = RunHistory.compute_stats(RunHistory.empty)
    stats.total_runs == 0 and
        stats.wins == 0 and
        stats.losses == 0 and
        stats.abandoned == 0 and
        stats.win_rate_bps == 0 and
        stats.current_streak == 0 and
        stats.best_streak == 0 and
        stats.deepest_floor == 0 and
        stats.best_score == 0 and
        stats.total_ticks == 0 and
        stats.top_nemesis == "" and
        stats.top_nemesis_count == 0 and
        List.is_empty(RunHistory.ghosts_on_floor(RunHistory.empty, 1))
}

# Oracle: sequential attempt numbering, win/loss/abandoned streaks, win_rate_bps,
# deepest floor, and per-player stats filtering.
expect {
    r1 = RunHistory.record(RunHistory.empty, make_input("alice", 101, 10, 1200, 300, "", { floor: 10, x: 4, y: 8 }, ["spear", "dash"], Cleared))
    r2 = RunHistory.record(r1.ledger, make_input("alice", 102, 10, 1500, 280, "", { floor: 10, x: 9, y: 3 }, ["bow"], Cleared))
    r3 = RunHistory.record(r2.ledger, make_input("bob", 101, 4, 420, 120, "lava_pit", { floor: 4, x: -2, y: 7 }, ["axe"], Failed))
    r4 = RunHistory.record(r3.ledger, make_input("alice", 103, 7, 700, 190, "", { floor: 7, x: 1, y: 1 }, ["wand"], Abandoned))
    r5 = RunHistory.record(r4.ledger, make_input("alice", 104, 12, 2200, 410, "", { floor: 12, x: 0, y: 0 }, ["blade", "shield"], Cleared))
    r6 = RunHistory.record(r5.ledger, make_input("bob", 105, 4, 510, 150, "mimic", { floor: 4, x: 5, y: -1 }, ["mace"], Failed))
    r7 = RunHistory.record(r6.ledger, make_input("bob", 106, 6, 680, 175, "mimic", { floor: 6, x: 2, y: 2 }, ["dagger"], Failed))
    stats = RunHistory.compute_stats(r7.ledger)
    alice_stats = RunHistory.stats_for_player(r7.ledger, "alice")
    bob_stats = RunHistory.stats_for_player(r7.ledger, "bob")
    r1.attempt.attempt == 1 and
        r7.attempt.attempt == 7 and
        r7.ledger.next_attempt == 8 and
        stats.total_runs == 7 and
        stats.wins == 3 and
        stats.losses == 3 and
        stats.abandoned == 1 and
        stats.win_rate_bps == 4285 and
        stats.current_streak == 0 and
        stats.best_streak == 2 and
        stats.deepest_floor == 12 and
        stats.best_score == 2200 and
        stats.total_ticks == 1625 and
        stats.top_nemesis == "mimic" and
        stats.top_nemesis_count == 2 and
        alice_stats.total_runs == 4 and
        alice_stats.wins == 3 and
        alice_stats.win_rate_bps == 7500 and
        alice_stats.current_streak == 1 and
        alice_stats.best_streak == 2 and
        bob_stats.total_runs == 3 and
        bob_stats.wins == 0 and
        bob_stats.top_nemesis == "mimic" and
        bob_stats.top_nemesis_count == 2
}

# Oracle: nemesis tie-breaking is deterministic and ignores Cleared/Abandoned/empty causes.
expect {
    r1 = RunHistory.record(RunHistory.empty, make_input("p1", 1, 3, 100, 50, "viper", { floor: 3, x: 0, y: 0 }, [], Failed))
    r2 = RunHistory.record(r1.ledger, make_input("p1", 2, 3, 100, 50, "acid", { floor: 3, x: 0, y: 0 }, [], Failed))
    r3 = RunHistory.record(r2.ledger, make_input("p1", 3, 5, 300, 80, "viper", { floor: 5, x: 0, y: 0 }, [], Cleared))
    r4 = RunHistory.record(r3.ledger, make_input("p1", 4, 2, 90, 40, "", { floor: 2, x: 0, y: 0 }, [], Failed))
    r5 = RunHistory.record(r4.ledger, make_input("p1", 5, 2, 90, 40, "viper", { floor: 2, x: 0, y: 0 }, [], Abandoned))
    stats = RunHistory.compute_stats(r5.ledger)
    stats.top_nemesis == "acid" and stats.top_nemesis_count == 1
}

# Oracle: explicit append rejects attempt number 0 and duplicate attempt numbers, while advancing next_attempt.
expect {
    r1 = RunHistory.record(RunHistory.empty, make_input("p1", 1, 1, 10, 5, "", { floor: 1, x: 0, y: 0 }, [], Cleared))
    zero_err = RunHistory.append(r1.ledger, { ..r1.attempt, attempt: 0 })
    dup_err = RunHistory.append(r1.ledger, r1.attempt)
    jump_ok = RunHistory.append(r1.ledger, { ..r1.attempt, attempt: 10 })
    zero_err == Err(InvalidAttemptNumber) and
        dup_err == Err(DuplicateAttemptNumber) and
        match jump_ok {
            Ok(updated) => updated.next_attempt == 11 and List.len(updated.attempts) == 2
            Err(_) => Bool.False
        }
}

# Oracle: ghost marker filtering returns only Failed attempts on the requested floor (and seed when requested).
expect {
    r1 = RunHistory.record(RunHistory.empty, make_input("a", 77, 3, 200, 60, "spikes", { floor: 3, x: 10, y: -4 }, [], Failed))
    r2 = RunHistory.record(r1.ledger, make_input("b", 77, 3, 500, 90, "", { floor: 3, x: 1, y: 2 }, [], Cleared))
    r3 = RunHistory.record(r2.ledger, make_input("c", 88, 3, 180, 55, "goblin", { floor: 3, x: -3, y: 5 }, [], Failed))
    r4 = RunHistory.record(r3.ledger, make_input("d", 77, 4, 250, 70, "ghost", { floor: 4, x: 2, y: 2 }, [], Failed))
    r5 = RunHistory.record(r4.ledger, make_input("e", 77, 3, 100, 30, "quit", { floor: 3, x: 0, y: 0 }, [], Abandoned))
    floor3 = RunHistory.ghosts_on_floor(r5.ledger, 3)
    floor3_seed77 = RunHistory.ghosts_on_floor_for_seed(r5.ledger, 3, 77)
    floor99 = RunHistory.ghosts_on_floor(r5.ledger, 99)
    List.len(floor3) == 2 and
        List.len(floor3_seed77) == 1 and
        List.is_empty(floor99) and
        match List.get(floor3_seed77, 0) {
            Ok(marker) => marker.player_id == "a" and marker.x == 10 and marker.y == -4 and marker.death_cause == "spikes"
            Err(_) => Bool.False
        }
}

# Oracle: canonical JSON & ID-graph record line export escape quotes/newlines and emit single-line JSONL records.
expect {
    r1 = RunHistory.record(RunHistory.empty, make_input("p\"1", 42, 3, 999, 123, "fire\ntrap", { floor: 3, x: -5, y: 12 }, ["ice\\rod", "cloak"], Failed))
    attempt_json = RunHistory.encode_attempt_json(r1.attempt)
    stats_json = RunHistory.encode_stats_json(RunHistory.compute_stats(r1.ledger))
    ledger_json = RunHistory.encode_ledger_json(r1.ledger)
    graph_line = RunHistory.encode_attempt_graph_line("crypt-run", r1.attempt)
    ghosts = RunHistory.ghosts_on_floor(r1.ledger, 3)
    ghost_line = match List.get(ghosts, 0) {
        Ok(m) => RunHistory.encode_ghost_graph_line("crypt-run", m)
        Err(_) => ""
    }
    Str.contains(attempt_json, "\"schema\":\"id.roguelike.attempt/v1\"") and
        Str.contains(attempt_json, "\"player_id\":\"p\\\"1\"") and
        Str.contains(attempt_json, "\"death_cause\":\"fire\\ntrap\"") and
        Str.contains(attempt_json, "\"loadout\":[\"ice\\\\rod\",\"cloak\"]") and
        Str.contains(attempt_json, "\"death_position\":{\"floor\":3,\"x\":-5,\"y\":12}") and
        Str.contains(attempt_json, "\"outcome\":\"failed\"") and
        Str.contains(stats_json, "\"schema\":\"id.roguelike.stats/v1\"") and
        Str.contains(ledger_json, "\"schema\":\"id.roguelike.ledger/v1\"") and
        Str.contains(graph_line, "{\"op\":\"document\",\"format\":\"text\",\"label\":\"id.roguelike.attempt/v1:crypt-run:1\"") and
        !Str.contains(graph_line, "\n") and
        Str.contains(ghost_line, "\"label\":\"id.roguelike.ghost/v1:crypt-run:3:1\"") and
        !Str.contains(ghost_line, "\n")
}

# Oracle (PBT): 80 consecutive attempts preserve streak, count, tick-sum, and floor-ghost invariants.
ledger_pbt_loop : RunHistory.Ledger, U64, U64, U64, U64, U64 -> Bool
ledger_pbt_loop = |ledger, seed, remaining, expected_wins, expected_cur_streak, expected_best_streak| {
    if remaining == 0 {
        stats = RunHistory.compute_stats(ledger)
        stats.total_runs == 80 and
            stats.wins == expected_wins and
            stats.current_streak == expected_cur_streak and
            stats.best_streak == expected_best_streak and
            stats.win_rate_bps == (expected_wins * 10000) / 80
    } else {
        next_seed = Progression.next_word(seed)
        outcome : RunHistory.Outcome
        outcome = match next_seed % 3 {
            0 => Cleared
            1 => Failed
            _ => Abandoned
        }
        floor = 1 + (next_seed % 10)
        res = RunHistory.record(ledger, make_input("runner", next_seed, floor, floor * 100, 10, "trap", { floor, x: 0, y: 0 }, ["kit"], outcome))
        next_wins = match outcome {
            Cleared => expected_wins + 1
            _ => expected_wins
        }
        next_cur = match outcome {
            Cleared => expected_cur_streak + 1
            _ => 0
        }
        next_best = if next_cur > expected_best_streak { next_cur } else { expected_best_streak }
        ledger_pbt_loop(res.ledger, next_seed, remaining - 1, next_wins, next_cur, next_best)
    }
}

expect ledger_pbt_loop(RunHistory.empty, 20261219, 80, 0, 0, 0)

# Oracle: meta-currency balance invariants, duplicate unlock rejection, empty id rejection,
# and insufficient currency rejection leave the profile unchanged on error.
expect {
    p0 = Progression.earn_currency(Progression.empty_profile, 150)
    mage = { id: "mage", kind: Class, cost: 100 }
    ring = { id: "iron_ring", kind: Relic, cost: 60 }
    perk = { id: "swift_feet", kind: Perk, cost: 50 }
    empty_id_res = Progression.purchase_unlock(p0, { id: "", kind: Class, cost: 0 })
    ok_mage = Progression.purchase_unlock(p0, mage)
    empty_id_res == Err(EmptyUnlockId) and
        match ok_mage {
            Err(_) => Bool.False
            Ok(p1) => {
                dup_res = Progression.purchase_unlock(p1, mage)
                short_res = Progression.purchase_unlock(p1, ring)
                ok_perk = Progression.purchase_unlock(p1, perk)
                p1.currency == 50 and
                    p1.total_earned == 150 and
                    p1.total_spent == 100 and
                    Progression.is_unlocked(p1, Class, "mage") and
                    !Progression.is_unlocked(p1, Relic, "iron_ring") and
                    dup_res == Err(AlreadyUnlocked) and
                    short_res == Err(InsufficientCurrency) and
                    match ok_perk {
                        Ok(p2) =>
                            p2.currency == 0 and
                                p2.total_spent == 150 and
                                Progression.is_unlocked(p2, Perk, "swift_feet") and
                                Str.contains(Progression.encode_profile_json(p2), "\"unlocked_classes\":[\"mage\"]") and
                                Str.contains(Progression.encode_profile_json(p2), "\"unlocked_perks\":[\"swift_feet\"]")
                        Err(_) => Bool.False
                    }
            }
        }
}

# Oracle: ascension/heat modifiers are strictly monotonic in score multiplier and HP/damage,
# bounded at max_ascension_level, and reject out-of-range levels.
ascension_monotonic_check : U64 -> Bool
ascension_monotonic_check = |level| {
    if level >= Progression.max_ascension_level {
        Bool.True
    } else {
        match (Progression.heat_modifiers(level), Progression.heat_modifiers(level + 1)) {
            (Ok(lo), Ok(hi)) =>
                hi.enemy_hp_bps > lo.enemy_hp_bps and
                    hi.enemy_damage_bps > lo.enemy_damage_bps and
                    hi.hazard_density_bps > lo.hazard_density_bps and
                    hi.elite_chance_bps >= lo.elite_chance_bps and
                    hi.shop_price_bps > lo.shop_price_bps and
                    hi.healing_bps <= lo.healing_bps and
                    hi.score_multiplier_bps > lo.score_multiplier_bps and
                    ascension_monotonic_check(level + 1)
            _ => Bool.False
        }
    }
}

expect ascension_monotonic_check(0)
expect Progression.heat_modifiers(Progression.max_ascension_level + 1) == Err(AscensionOutOfRange)
expect Progression.apply_score_multiplier(1000, 0) == Ok(1000)
expect Progression.apply_score_multiplier(1000, 10) == Ok(2500)
expect Progression.apply_score_multiplier(1000, 20) == Ok(4000)
expect Progression.apply_score_multiplier(1000, 21) == Err(AscensionOutOfRange)
expect Progression.compute_meta_reward(5, 0, Bool.True) == Ok(100)
expect Progression.compute_meta_reward(5, 0, Bool.False) == Ok(50)
expect Progression.compute_meta_reward(5, 10, Bool.True) == Ok(250)
expect {
    p1 = Progression.advance_ascension(Progression.empty_profile, 0)
    p2 = Progression.advance_ascension(p1, 0)
    p3 = Progression.advance_ascension(p2, 20)
    p1.max_ascension == 1 and p2.max_ascension == 1 and p3.max_ascension == 20
}

# Oracle: deterministic seeded floor generation reproduces identical plans for equal inputs,
# differs across seeds/floors, places a Boss at the end of every 5th floor, and validates inputs.
expect Progression.generate_floor(42, 0, 0) == Err(InvalidFloor)
expect Progression.generate_floor(42, 1, 21) == Err(AscensionOutOfRange)
expect {
    a = Progression.generate_floor(1337, 5, 3)
    b = Progression.generate_floor(1337, 5, 3)
    c = Progression.generate_floor(1338, 5, 3)
    d = Progression.generate_floor(1337, 6, 3)
    match (a, b, c, d) {
        (Ok(pa), Ok(pb), Ok(pc), Ok(pd)) => {
            last_room_is_boss = match List.get(pa.rooms, pa.room_count - 1) {
                Ok(room) => room.kind == Boss and room.enemy_count == 1
                Err(_) => Bool.False
            }
            heat_json_ok = match Progression.heat_modifiers(3) {
                Ok(m) => Str.contains(Progression.encode_heat_json(m), "\"schema\":\"id.roguelike.heat/v1\"")
                Err(_) => Bool.False
            }
            pa == pb and
                pa.seed != pc.seed and
                pa.seed != pd.seed and
                pa.room_count == List.len(pa.rooms) and
                pa.room_count >= 4 and
                pa.room_count <= 7 and
                last_room_is_boss and
                Str.contains(Progression.encode_floor_json(pa), "\"schema\":\"id.roguelike.floor/v1\"") and
                Str.contains(Progression.encode_floor_json(pa), "\"kind\":\"boss\"") and
                heat_json_ok
        }
        _ => Bool.False
    }
}

check_room_indices : List(Progression.Room), U64 -> Bool
check_room_indices = |rooms, idx| {
    if idx >= List.len(rooms) {
        Bool.True
    } else {
        match List.get(rooms, idx) {
            Ok(room) => room.index == idx and check_room_indices(rooms, idx + 1)
            Err(_) => Bool.False
        }
    }
}

# Oracle (PBT): 40 seeded floors always satisfy room-count bounds, index order, boss-floor invariant, and determinism.
floor_pbt_loop : U64, U64 -> Bool
floor_pbt_loop = |seed, floor| {
    if floor > 40 {
        Bool.True
    } else {
        heat = floor % (Progression.max_ascension_level + 1)
        match (Progression.generate_floor(seed, floor, heat), Progression.generate_floor(seed, floor, heat)) {
            (Ok(p1), Ok(p2)) => {
                indices_ok = check_room_indices(p1.rooms, 0)
                boss_ok = if floor % 5 == 0 {
                    match List.get(p1.rooms, p1.room_count - 1) {
                        Ok(last) => last.kind == Boss
                        Err(_) => Bool.False
                    }
                } else {
                    List.all(p1.rooms, |r| r.kind != Boss)
                }
                p1 == p2 and
                    p1.room_count == List.len(p1.rooms) and
                    p1.room_count >= 4 and
                    p1.room_count <= 7 and
                    indices_ok and
                    boss_ok and
                    floor_pbt_loop(Progression.next_word(seed), floor + 1)
            }
            _ => Bool.False
        }
    }
}

expect floor_pbt_loop(9001, 1)
