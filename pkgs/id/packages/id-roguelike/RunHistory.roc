## Persistent roguelike run attempt ledger, aggregate stats, ghost markers,
## and canonical JSON / ID-graph record line export.
RunHistory := {}.{
    Outcome : [Cleared, Failed, Abandoned]

    Position : { floor : U64, x : I64, y : I64 }

    AttemptInput : {
        player_id : Str,
        seed : U64,
        depth_reached : U64,
        score : U64,
        duration_ticks : U64,
        death_cause : Str,
        death_position : Position,
        loadout : List(Str),
        outcome : Outcome,
    }

    Attempt : {
        attempt : U64,
        player_id : Str,
        seed : U64,
        depth_reached : U64,
        score : U64,
        duration_ticks : U64,
        death_cause : Str,
        death_position : Position,
        loadout : List(Str),
        outcome : Outcome,
    }

    Ledger : {
        next_attempt : U64,
        attempts : List(Attempt),
    }

    Stats : {
        total_runs : U64,
        wins : U64,
        losses : U64,
        abandoned : U64,
        win_rate_bps : U64,
        current_streak : U64,
        best_streak : U64,
        deepest_floor : U64,
        best_score : U64,
        total_ticks : U64,
        top_nemesis : Str,
        top_nemesis_count : U64,
    }

    GhostMarker : {
        attempt : U64,
        player_id : Str,
        seed : U64,
        floor : U64,
        x : I64,
        y : I64,
        death_cause : Str,
        outcome : Outcome,
    }

    ## Empty ledger whose first recorded attempt receives attempt number 1.
    empty : Ledger
    empty = { next_attempt: 1, attempts: [] }

    ## Record a new run attempt with the next sequential attempt number.
    record : Ledger, AttemptInput -> { ledger : Ledger, attempt : Attempt }
    record = |ledger, input| {
        entry : Attempt
        entry = {
            attempt: ledger.next_attempt,
            player_id: input.player_id,
            seed: input.seed,
            depth_reached: input.depth_reached,
            score: input.score,
            duration_ticks: input.duration_ticks,
            death_cause: input.death_cause,
            death_position: input.death_position,
            loadout: input.loadout,
            outcome: input.outcome,
        }
        next_num = sat_add_u64(ledger.next_attempt, 1)
        {
            ledger: { next_attempt: next_num, attempts: List.append(ledger.attempts, entry) },
            attempt: entry,
        }
    }

    ## Append an attempt with an explicit attempt number, rejecting 0 or duplicates.
    append : Ledger, Attempt -> Try(Ledger, [InvalidAttemptNumber, DuplicateAttemptNumber])
    append = |ledger, entry| {
        if entry.attempt == 0 {
            Err(InvalidAttemptNumber)
        } else if List.any(ledger.attempts, |existing| existing.attempt == entry.attempt) {
            Err(DuplicateAttemptNumber)
        } else {
            next_num = if entry.attempt >= ledger.next_attempt {
                sat_add_u64(entry.attempt, 1)
            } else {
                ledger.next_attempt
            }
            Ok({ next_attempt: next_num, attempts: List.append(ledger.attempts, entry) })
        }
    }

    ## Canonical lowercase label for a run outcome.
    outcome_label : Outcome -> Str
    outcome_label = |outcome| match outcome {
        Cleared => "cleared"
        Failed => "failed"
        Abandoned => "abandoned"
    }

    ## Compute aggregate statistics across every attempt in the ledger.
    ## Streaks follow the ledger's recorded order; Abandoned and Failed break streaks.
    ## Nemesis ties break deterministically by lexicographically smaller cause string.
    compute_stats : Ledger -> Stats
    compute_stats = |ledger| stats_from_attempts(ledger.attempts)

    ## Compute aggregate statistics filtered to a single player id.
    stats_for_player : Ledger, Str -> Stats
    stats_for_player = |ledger, player_id| {
        matching = List.keep_if(ledger.attempts, |entry| entry.player_id == player_id)
        stats_from_attempts(matching)
    }

    ## Return ghost markers for failed runs whose death position lies on target_floor.
    ghosts_on_floor : Ledger, U64 -> List(GhostMarker)
    ghosts_on_floor = |ledger, target_floor|
        List.fold(ledger.attempts, [], |acc, entry|
            match entry.outcome {
                Failed =>
                    if entry.death_position.floor == target_floor {
                        List.append(acc, to_ghost(entry))
                    } else {
                        acc
                    }
                _ => acc
            }
        )

    ## Return ghost markers for failed runs matching both target_floor and seed.
    ghosts_on_floor_for_seed : Ledger, U64, U64 -> List(GhostMarker)
    ghosts_on_floor_for_seed = |ledger, target_floor, seed|
        List.keep_if(ghosts_on_floor(ledger, target_floor), |marker| marker.seed == seed)

    ## Encode a single Attempt as canonical JSON without external dependencies.
    encode_attempt_json : Attempt -> Str
    encode_attempt_json = |entry| {
        tags_json = Str.join_with(List.map(entry.loadout, json_quote), ",")
        pos_json = "{\"floor\":${U64.to_str(entry.death_position.floor)},\"x\":${I64.to_str(entry.death_position.x)},\"y\":${I64.to_str(entry.death_position.y)}}"
        Str.join_with([
            "{\"schema\":\"id.roguelike.attempt/v1\"",
            "\"attempt\":${U64.to_str(entry.attempt)}",
            "\"player_id\":${json_quote(entry.player_id)}",
            "\"seed\":${U64.to_str(entry.seed)}",
            "\"depth_reached\":${U64.to_str(entry.depth_reached)}",
            "\"score\":${U64.to_str(entry.score)}",
            "\"duration_ticks\":${U64.to_str(entry.duration_ticks)}",
            "\"death_cause\":${json_quote(entry.death_cause)}",
            "\"death_position\":${pos_json}",
            "\"loadout\":[${tags_json}]",
            "\"outcome\":\"${outcome_label(entry.outcome)}\"}",
        ], ",")
    }

    ## Encode aggregate Stats as canonical JSON.
    encode_stats_json : Stats -> Str
    encode_stats_json = |stats|
        Str.join_with([
            "{\"schema\":\"id.roguelike.stats/v1\"",
            "\"total_runs\":${U64.to_str(stats.total_runs)}",
            "\"wins\":${U64.to_str(stats.wins)}",
            "\"losses\":${U64.to_str(stats.losses)}",
            "\"abandoned\":${U64.to_str(stats.abandoned)}",
            "\"win_rate_bps\":${U64.to_str(stats.win_rate_bps)}",
            "\"current_streak\":${U64.to_str(stats.current_streak)}",
            "\"best_streak\":${U64.to_str(stats.best_streak)}",
            "\"deepest_floor\":${U64.to_str(stats.deepest_floor)}",
            "\"best_score\":${U64.to_str(stats.best_score)}",
            "\"total_ticks\":${U64.to_str(stats.total_ticks)}",
            "\"top_nemesis\":${json_quote(stats.top_nemesis)}",
            "\"top_nemesis_count\":${U64.to_str(stats.top_nemesis_count)}}",
        ], ",")

    ## Encode a GhostMarker as canonical JSON.
    encode_ghost_json : GhostMarker -> Str
    encode_ghost_json = |marker|
        Str.join_with([
            "{\"schema\":\"id.roguelike.ghost/v1\"",
            "\"attempt\":${U64.to_str(marker.attempt)}",
            "\"player_id\":${json_quote(marker.player_id)}",
            "\"seed\":${U64.to_str(marker.seed)}",
            "\"floor\":${U64.to_str(marker.floor)}",
            "\"x\":${I64.to_str(marker.x)}",
            "\"y\":${I64.to_str(marker.y)}",
            "\"death_cause\":${json_quote(marker.death_cause)}",
            "\"outcome\":\"${outcome_label(marker.outcome)}\"}",
        ], ",")

    ## Encode the full Ledger as canonical JSON.
    encode_ledger_json : Ledger -> Str
    encode_ledger_json = |ledger| {
        items = Str.join_with(List.map(ledger.attempts, encode_attempt_json), ",")
        "{\"schema\":\"id.roguelike.ledger/v1\",\"next_attempt\":${U64.to_str(ledger.next_attempt)},\"attempts\":[${items}]}"
    }

    ## Export a single Attempt as one ID-graph document operation JSON line
    ## matching the id-graph Graph.encode_operation wire shape.
    encode_attempt_graph_line : Str, Attempt -> Str
    encode_attempt_graph_line = |app_id, entry| {
        label = "id.roguelike.attempt/v1:${app_id}:${U64.to_str(entry.attempt)}"
        body = encode_attempt_json(entry)
        "{\"op\":\"document\",\"format\":\"text\",\"label\":${json_quote(label)},\"text\":${json_quote(body)}}"
    }

    ## Export a single GhostMarker as one ID-graph document operation JSON line.
    encode_ghost_graph_line : Str, GhostMarker -> Str
    encode_ghost_graph_line = |app_id, marker| {
        label = "id.roguelike.ghost/v1:${app_id}:${U64.to_str(marker.floor)}:${U64.to_str(marker.attempt)}"
        body = encode_ghost_json(marker)
        "{\"op\":\"document\",\"format\":\"text\",\"label\":${json_quote(label)},\"text\":${json_quote(body)}}"
    }

    ## Export all attempts in the ledger as newline-separated ID-graph JSON lines.
    encode_ledger_graph_lines : Str, Ledger -> Str
    encode_ledger_graph_lines = |app_id, ledger|
        Str.join_with(List.map(ledger.attempts, |entry| encode_attempt_graph_line(app_id, entry)), "\n")
}

to_ghost : RunHistory.Attempt -> RunHistory.GhostMarker
to_ghost = |entry| {
    attempt: entry.attempt,
    player_id: entry.player_id,
    seed: entry.seed,
    floor: entry.death_position.floor,
    x: entry.death_position.x,
    y: entry.death_position.y,
    death_cause: entry.death_cause,
    outcome: entry.outcome,
}

CauseCount : { cause : Str, count : U64 }

stats_from_attempts : List(RunHistory.Attempt) -> RunHistory.Stats
stats_from_attempts = |attempts| {
    acc0 = {
        total_runs: 0.U64,
        wins: 0.U64,
        losses: 0.U64,
        abandoned: 0.U64,
        current_streak: 0.U64,
        best_streak: 0.U64,
        deepest_floor: 0.U64,
        best_score: 0.U64,
        total_ticks: 0.U64,
        causes: [],
    }
    res = List.fold(attempts, acc0, |acc, entry| {
        next_streak = match entry.outcome {
            Cleared => sat_add_u64(acc.current_streak, 1)
            Failed => 0
            Abandoned => 0
        }
        next_best_streak = if next_streak > acc.best_streak { next_streak } else { acc.best_streak }
        next_wins = match entry.outcome {
            Cleared => sat_add_u64(acc.wins, 1)
            _ => acc.wins
        }
        next_losses = match entry.outcome {
            Failed => sat_add_u64(acc.losses, 1)
            _ => acc.losses
        }
        next_abandoned = match entry.outcome {
            Abandoned => sat_add_u64(acc.abandoned, 1)
            _ => acc.abandoned
        }
        next_causes = match entry.outcome {
            Failed =>
                if Str.is_empty(entry.death_cause) {
                    acc.causes
                } else {
                    bump_cause(acc.causes, entry.death_cause)
                }
            _ => acc.causes
        }
        {
            total_runs: sat_add_u64(acc.total_runs, 1),
            wins: next_wins,
            losses: next_losses,
            abandoned: next_abandoned,
            current_streak: next_streak,
            best_streak: next_best_streak,
            deepest_floor: if entry.depth_reached > acc.deepest_floor { entry.depth_reached } else { acc.deepest_floor },
            best_score: if entry.score > acc.best_score { entry.score } else { acc.best_score },
            total_ticks: sat_add_u64(acc.total_ticks, entry.duration_ticks),
            causes: next_causes,
        }
    })
    nemesis = pick_top_nemesis(res.causes)
    {
        total_runs: res.total_runs,
        wins: res.wins,
        losses: res.losses,
        abandoned: res.abandoned,
        win_rate_bps: calc_bps(res.wins, res.total_runs),
        current_streak: res.current_streak,
        best_streak: res.best_streak,
        deepest_floor: res.deepest_floor,
        best_score: res.best_score,
        total_ticks: res.total_ticks,
        top_nemesis: nemesis.cause,
        top_nemesis_count: nemesis.count,
    }
}

bump_cause : List(CauseCount), Str -> List(CauseCount)
bump_cause = |causes, target| {
    found = List.any(causes, |item| item.cause == target)
    if found {
        List.map(causes, |item|
            if item.cause == target {
                { ..item, count: sat_add_u64(item.count, 1) }
            } else {
                item
            }
        )
    } else {
        List.append(causes, { cause: target, count: 1 })
    }
}

pick_top_nemesis : List(CauseCount) -> CauseCount
pick_top_nemesis = |causes|
    List.fold(causes, { cause: "", count: 0 }, |best, item|
        if item.count > best.count {
            item
        } else if item.count == best.count and best.count > 0 and str_lt(item.cause, best.cause) {
            item
        } else {
            best
        }
    )

calc_bps : U64, U64 -> U64
calc_bps = |num, den| {
    if den == 0 {
        0
    } else {
        max_u64 = 18446744073709551615.U64
        if num <= max_u64 / 10000 {
            (num * 10000) / den
        } else {
            # Avoid U64 overflow for extreme counters: num <= den implies bps <= 10000.
            q = num / den
            if q >= 1 { 10000 } else { (num / (den / 10000)) }
        }
    }
}

sat_add_u64 : U64, U64 -> U64
sat_add_u64 = |a, b| {
    max_u64 = 18446744073709551615.U64
    if a > max_u64 - b { max_u64 } else { a + b }
}

str_lt : Str, Str -> Bool
str_lt = |a, b| bytes_lt(Str.to_utf8(a), Str.to_utf8(b), 0)

bytes_lt : List(U8), List(U8), U64 -> Bool
bytes_lt = |a, b, idx| {
    la = List.len(a)
    lb = List.len(b)
    if idx >= la and idx >= lb {
        Bool.False
    } else if idx >= la {
        Bool.True
    } else if idx >= lb {
        Bool.False
    } else {
        ba = List.get(a, idx) ?? 0
        bb = List.get(b, idx) ?? 0
        if ba < bb {
            Bool.True
        } else if ba > bb {
            Bool.False
        } else {
            bytes_lt(a, b, idx + 1)
        }
    }
}

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }
