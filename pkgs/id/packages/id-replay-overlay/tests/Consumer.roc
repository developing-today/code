import replay.Overlay

Consumer := {}.{}

sample_attempt_a : Overlay.Attempt
sample_attempt_a = {
    attempt_id: "a1",
    player_id: "alice",
    label: "Alice #1",
    seed: 101,
    frames: [
        { tick: 20, x: 100, y: 20, state: "jump" },
        { tick: 0, x: 0, y: 0, state: "idle" },
        { tick: 10, x: 40, y: 10, state: "run" },
    ],
    outcome: Failed({ tick: 25, x: 120, y: -5, cause: "spike" }),
}

sample_attempt_b : Overlay.Attempt
sample_attempt_b = {
    attempt_id: "a2",
    player_id: "bob",
    label: "Bob \"Speed\"",
    seed: 202,
    frames: [
        { tick: 10, x: 10, y: 0, state: "idle" },
        { tick: 30, x: 110, y: 50, state: "dash" },
        { tick: 50, x: 210, y: 50, state: "goal" },
    ],
    outcome: Cleared,
}

sample_attempt_c : Overlay.Attempt
sample_attempt_c = {
    attempt_id: "a3",
    player_id: "alice",
    label: "Alice #2\nline",
    seed: 303,
    frames: [
        { tick: 0, x: -20, y: -10, state: "start" },
        { tick: 15, x: 55, y: 35, state: "fall" },
    ],
    outcome: Failed({ tick: 15, x: 55, y: 35, cause: "pit\\edge" }),
}

sample_timeline : Overlay.Timeline
sample_timeline =
    Overlay.empty
        |> Overlay.add_attempt(sample_attempt_a)
        |> Overlay.add_attempt(sample_attempt_b)
        |> Overlay.add_attempt(sample_attempt_c)

# Oracle: empty timeline has zero duration, no ghosts, and no failure markers.
expect {
    tl = Overlay.empty
    Overlay.duration_ticks(tl) == 0 and
        List.len(tl.attempts) == 0 and
        tl.max_attempts == 64 and
        List.len(Overlay.sample_at(tl, 0)) == 0 and
        List.len(Overlay.failure_markers(tl, 100)) == 0
}

# Oracle: capping evicts oldest attempts FIFO and max_attempts == 0 keeps the timeline empty.
expect {
    zero_tl = Overlay.empty_with_cap(0)
        |> Overlay.add_attempt(sample_attempt_a)
    capped = Overlay.empty_with_cap(2)
        |> Overlay.add_attempt(sample_attempt_a)
        |> Overlay.add_attempt(sample_attempt_b)
        |> Overlay.add_attempt(sample_attempt_c)
    ids = List.map(capped.attempts, |a| a.attempt_id)
    List.len(zero_tl.attempts) == 0 and
        capped.max_attempts == 2 and
        ids == ["a2", "a3"]
}

# Oracle: add_attempt sorts frames ascending by tick and duration_ticks reflects max frame or failure tick.
expect {
    tl = Overlay.empty |> Overlay.add_attempt(sample_attempt_a)
    first_ticks = match List.get(tl.attempts, 0) {
        Ok(a) => List.map(a.frames, |f| f.tick)
        Err(_) => []
    }
    first_ticks == [0, 10, 20] and
        Overlay.duration_ticks(tl) == 25 and
        Overlay.duration_ticks(sample_timeline) == 50
}

# Oracle: simultaneous sampling reports Waiting, Active (linearly interpolated), Failed, and Cleared accurately.
expect {
    at_5 = Overlay.sample_at(sample_timeline, 5)
    at_20 = Overlay.sample_at(sample_timeline, 20)
    at_50 = Overlay.sample_at(sample_timeline, 50)

    ok_5 = match (List.get(at_5, 0), List.get(at_5, 1), List.get(at_5, 2)) {
        (Ok(ga), Ok(gb), Ok(gc)) =>
            ga.status == Active and ga.x == 20 and ga.y == 5 and ga.state == "idle" and
                gb.status == Waiting and gb.x == 10 and gb.y == 0 and
                gc.status == Active and gc.x == 5 and gc.y == 5 and gc.state == "start"
        _ => Bool.False
    }

    ok_20 = match (List.get(at_20, 0), List.get(at_20, 1), List.get(at_20, 2)) {
        (Ok(ga), Ok(gb), Ok(gc)) =>
            ga.status == Active and ga.x == 100 and ga.y == 20 and ga.state == "jump" and
                gb.status == Active and gb.x == 60 and gb.y == 25 and gb.state == "idle" and
                gc.status == Failed and gc.x == 55 and gc.y == 35 and gc.cause == "pit\\edge"
        _ => Bool.False
    }

    ok_50 = match (List.get(at_50, 0), List.get(at_50, 1), List.get(at_50, 2)) {
        (Ok(ga), Ok(gb), Ok(gc)) =>
            ga.status == Failed and ga.x == 120 and ga.y == -5 and ga.cause == "spike" and
                gb.status == Cleared and gb.x == 210 and gb.y == 50 and gb.state == "goal" and
                gc.status == Failed and gc.x == 55 and gc.y == 35
        _ => Bool.False
    }

    ok_5 and ok_20 and ok_50
}

# Oracle: active ghost between last frame (tick 20) and later failure (tick 25) holds last known position.
expect {
    at_23 = Overlay.sample_at(sample_timeline, 23)
    match List.get(at_23, 0) {
        Ok(ga) => ga.status == Active and ga.x == 100 and ga.y == 20 and ga.tick == 23 and ga.cause == ""
        Err(_) => Bool.False
    }
}

# Oracle: failure markers are emitted exactly once per failed attempt up to tick, ordered by failure tick.
expect {
    m14 = Overlay.failure_markers(sample_timeline, 14)
    m15 = Overlay.failure_markers(sample_timeline, 15)
    m25 = Overlay.failure_markers(sample_timeline, 25)
    m99 = Overlay.failure_markers(sample_timeline, 99)

    List.len(m14) == 0 and
        List.map(m15, |m| m.attempt_id) == ["a3"] and
        List.map(m25, |m| m.attempt_id) == ["a3", "a1"] and
        List.map(m25, |m| m.tick) == [15, 25] and
        m25 == m99 and
        match List.get(m25, 1) {
            Ok(m) => m.x == 120 and m.y == -5 and m.cause == "spike" and m.label == "Alice #1"
            Err(_) => Bool.False
        }
}

# Oracle (PBT): failure marker list is monotonically prefix-preserving across ticks 0..60.
check_markers_monotone : Overlay.Timeline, U64, List(Overlay.FailureMarker) -> Bool
check_markers_monotone = |tl, tick, prev| {
    if tick > 60 {
        Bool.True
    } else {
        curr = Overlay.failure_markers(tl, tick)
        prefix = List.sublist(curr, { start: 0, len: List.len(prev) })
        all_in_range = List.all(curr, |m| m.tick <= tick)
        if List.len(curr) >= List.len(prev) and prefix == prev and all_in_range {
            check_markers_monotone(tl, tick + 1, curr)
        } else {
            Bool.False
        }
    }
}
expect check_markers_monotone(sample_timeline, 0, [])

# Oracle (PBT): every ghost sampled at every tick preserves attempt count and transitions monotonically.
status_rank : Overlay.GhostStatus -> U64
status_rank = |s| match s {
    Waiting => 0
    Active => 1
    Cleared => 2
    Failed => 2
}

ranks_non_decreasing : List(U64), List(U64), U64 -> Bool
ranks_non_decreasing = |prev_ranks, ranks, idx| {
    if idx >= List.len(ranks) {
        Bool.True
    } else {
        match (List.get(prev_ranks, idx), List.get(ranks, idx)) {
            (Ok(pr), Ok(cr)) =>
                if cr >= pr {
                    ranks_non_decreasing(prev_ranks, ranks, idx + 1)
                } else {
                    Bool.False
                }
            _ => Bool.False
        }
    }
}

check_ghost_lifecycle : Overlay.Timeline, U64, List(U64) -> Bool
check_ghost_lifecycle = |tl, tick, prev_ranks| {
    if tick > 60 {
        Bool.True
    } else {
        samples = Overlay.sample_at(tl, tick)
        ranks = List.map(samples, |s| status_rank(s.status))
        count_ok = List.len(samples) == List.len(tl.attempts)
        mono_ok = if List.len(prev_ranks) == 0 {
            Bool.True
        } else {
            ranks_non_decreasing(prev_ranks, ranks, 0)
        }
        if count_ok and mono_ok {
            check_ghost_lifecycle(tl, tick + 1, ranks)
        } else {
            Bool.False
        }
    }
}
expect check_ghost_lifecycle(sample_timeline, 0, [])

# Oracle: filter_attempts matches All, LastN, WinnersOnly, FailuresOnly, and ByPlayer while preserving cap.
expect {
    f_all = Overlay.filter_attempts(sample_timeline, All)
    f_last0 = Overlay.filter_attempts(sample_timeline, LastN(0))
    f_last2 = Overlay.filter_attempts(sample_timeline, LastN(2))
    f_last99 = Overlay.filter_attempts(sample_timeline, LastN(99))
    f_win = Overlay.filter_attempts(sample_timeline, WinnersOnly)
    f_fail = Overlay.filter_attempts(sample_timeline, FailuresOnly)
    f_alice = Overlay.filter_attempts(sample_timeline, ByPlayer("alice"))
    f_none = Overlay.filter_attempts(sample_timeline, ByPlayer("nobody"))

    List.map(f_all.attempts, |a| a.attempt_id) == ["a1", "a2", "a3"] and
        List.len(f_last0.attempts) == 0 and
        List.map(f_last2.attempts, |a| a.attempt_id) == ["a2", "a3"] and
        List.map(f_last99.attempts, |a| a.attempt_id) == ["a1", "a2", "a3"] and
        List.map(f_win.attempts, |a| a.attempt_id) == ["a2"] and
        List.map(f_fail.attempts, |a| a.attempt_id) == ["a1", "a3"] and
        List.map(f_alice.attempts, |a| a.attempt_id) == ["a1", "a3"] and
        List.len(f_none.attempts) == 0 and
        f_win.max_attempts == sample_timeline.max_attempts
}

# Oracle: playback controls toggle, step, seek, and clamp speed multiplier to [25, 1600].
expect {
    c0 = Overlay.control_init
    c1 = Overlay.play(c0)
    c2 = Overlay.toggle_play(c1)
    c3 = Overlay.toggle_play(c2)
    c4 = Overlay.pause(c3)
    s_low = Overlay.set_speed_x100(c0, 1)
    s_mid = Overlay.set_speed_x100(c0, 400)
    s_high = Overlay.set_speed_x100(c0, 9999)
    stepped = Overlay.step_ticks(Overlay.seek(c0, 10), 5)
    floored = Overlay.step_ticks(stepped, -50)
    clamped_seek = Overlay.seek_clamped(c0, 50, 120)

    !c0.playing and c0.speed_x100 == 100 and !c0.loop and c0.playhead_ticks_x100 == 0 and
        c1.playing and !c2.playing and c3.playing and !c4.playing and
        s_low.speed_x100 == 25 and s_mid.speed_x100 == 400 and s_high.speed_x100 == 1600 and
        Overlay.playhead_tick(stepped) == 15 and
        floored.playhead_ticks_x100 == 0 and
        Overlay.playhead_tick(clamped_seek) == 50
}

# Oracle (PBT): advance scales dt_ticks_x100 accurately across all standard speeds (25..1600).
expect {
    speeds = [25.U64, 50.U64, 100.U64, 200.U64, 400.U64, 800.U64, 1600.U64]
    dt = 100.U64
    List.all(speeds, |sp| {
        ctrl = Overlay.control_init |> Overlay.set_speed_x100(sp) |> Overlay.play
        next = Overlay.advance(ctrl, 1000, dt)
        next.playhead_ticks_x100 == sp and next.playing
    })
}

# Oracle: paused advance is a no-op; non-looping clamps at duration and pauses; looping wraps modulo duration.
expect {
    paused = Overlay.control_init |> Overlay.seek(10)
    paused_after = Overlay.advance(paused, 50, 500)

    clamp_ctrl = Overlay.control_init |> Overlay.seek(45) |> Overlay.play
    clamped_after = Overlay.advance(clamp_ctrl, 50, 1000)

    loop_ctrl = Overlay.control_init |> Overlay.seek(45) |> Overlay.set_loop(Bool.True) |> Overlay.play
    looped_after = Overlay.advance(loop_ctrl, 50, 1250)
    big_loop = Overlay.advance(loop_ctrl, 50, 10350)

    zero_dur = Overlay.advance(loop_ctrl, 0, 500)

    paused_after.playhead_ticks_x100 == 1000 and !paused_after.playing and
        clamped_after.playhead_ticks_x100 == 5000 and !clamped_after.playing and
        looped_after.playhead_ticks_x100 == 750 and looped_after.playing and
        big_loop.playhead_ticks_x100 == 4850 and big_loop.playing and
        zero_dur.playhead_ticks_x100 == 0
}

# Oracle: encode_json emits canonical compact JSON with proper string escaping and both outcome variants.
expect {
    raw = Overlay.encode_json(sample_timeline)
    Str.contains(raw, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(raw, "\"maxAttempts\":64") and
        Str.contains(raw, "\"durationTicks\":50") and
        Str.contains(raw, "\"attemptId\":\"a1\"") and
        Str.contains(raw, "\"playerId\":\"alice\"") and
        Str.contains(raw, "\"label\":\"Bob \\\"Speed\\\"\"") and
        Str.contains(raw, "\"label\":\"Alice #2\\nline\"") and
        Str.contains(raw, "\"cause\":\"pit\\\\edge\"") and
        Str.contains(raw, "\"outcome\":{\"kind\":\"cleared\"}") and
        Str.contains(raw, "\"outcome\":{\"kind\":\"failed\",\"tick\":25,\"x\":120,\"y\":-5,\"cause\":\"spike\"}")
}

# Oracle: status_label maps every GhostStatus variant to its canonical lowercase token.
expect {
    Overlay.status_label(Waiting) == "waiting" and
        Overlay.status_label(Active) == "active" and
        Overlay.status_label(Cleared) == "cleared" and
        Overlay.status_label(Failed) == "failed"
}

# Oracle: empty-frame attempts handle Waiting, Cleared, and Failed cleanly without panics.
expect {
    empty_clear : Overlay.Attempt
    empty_clear = { attempt_id: "ec", player_id: "p", label: "EC", seed: 1, frames: [], outcome: Cleared }
    empty_fail : Overlay.Attempt
    empty_fail = { attempt_id: "ef", player_id: "p", label: "EF", seed: 2, frames: [], outcome: Failed({ tick: 10, x: -3, y: 7, cause: "timeout" }) }
    tl = Overlay.empty |> Overlay.add_attempt(empty_clear) |> Overlay.add_attempt(empty_fail)
    at_0 = Overlay.sample_at(tl, 0)
    at_10 = Overlay.sample_at(tl, 10)
    ok_0 = match (List.get(at_0, 0), List.get(at_0, 1)) {
        (Ok(gc), Ok(gf)) => gc.status == Cleared and gf.status == Waiting
        _ => Bool.False
    }
    ok_10 = match (List.get(at_10, 0), List.get(at_10, 1)) {
        (Ok(gc), Ok(gf)) => gc.status == Cleared and gf.status == Failed and gf.x == -3 and gf.y == 7 and gf.cause == "timeout"
        _ => Bool.False
    }
    Overlay.duration_ticks(tl) == 10 and ok_0 and ok_10
}

# Oracle (PBT): downward and extreme signed I64 interpolation stays bounded without overflow.
expect {
    extreme : Overlay.Attempt
    extreme = {
        attempt_id: "ext",
        player_id: "p",
        label: "EXT",
        seed: 7,
        frames: [
            { tick: 0, x: 50, y: -9000000000000000000, state: "a" },
            { tick: 1000, x: -50, y: 9000000000000000000, state: "b" },
        ],
        outcome: Cleared,
    }
    tl = Overlay.empty |> Overlay.add_attempt(extreme)
    at_250 = Overlay.sample_at(tl, 250)
    at_500 = Overlay.sample_at(tl, 500)
    mid_ok = match (List.get(at_250, 0), List.get(at_500, 0)) {
        (Ok(q), Ok(m)) =>
            q.x == 25 and q.y == -4500000000000000000 and
                m.x == 0 and m.y == 0
        _ => Bool.False
    }
    mid_ok
}

# Oracle: 4 advances at 0.25x speed (25) with dt=100 ticks_x100 equals exactly 1 whole tick,
# and step_ticks with extreme negative delta saturates safely at 0.
expect {
    c0 = Overlay.control_init |> Overlay.set_speed_x100(25) |> Overlay.play
    c1 = Overlay.advance(c0, 100, 100)
    c2 = Overlay.advance(c1, 100, 100)
    c3 = Overlay.advance(c2, 100, 100)
    c4 = Overlay.advance(c3, 100, 100)
    min_i64_step = Overlay.step_ticks(Overlay.seek(c0, 20), -9223372036854775808)
    c1.playhead_ticks_x100 == 25 and
        c4.playhead_ticks_x100 == 100 and
        Overlay.playhead_tick(c4) == 1 and
        min_i64_step.playhead_ticks_x100 == 0
}

