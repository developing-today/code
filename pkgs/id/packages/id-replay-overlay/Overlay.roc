## Pure simultaneous multi-attempt replay overlay timeline engine ("Super Meat Boy" style).
## Keeps bounded attempts with integer fixed-point playback control, ghost interpolation,
## failure marker projection, filtering, and canonical JSON encoding without dependencies.
Overlay := {}.{
    Frame : {
        tick : U64,
        x : I64,
        y : I64,
        state : Str,
    }

    FailureInfo : {
        tick : U64,
        x : I64,
        y : I64,
        cause : Str,
    }

    Outcome : [
        Cleared,
        Failed(FailureInfo),
    ]

    Attempt : {
        attempt_id : Str,
        player_id : Str,
        label : Str,
        seed : U64,
        frames : List(Frame),
        outcome : Outcome,
    }

    Filter : [
        All,
        LastN(U64),
        WinnersOnly,
        FailuresOnly,
        ByPlayer(Str),
    ]

    GhostStatus : [
        Waiting,
        Active,
        Cleared,
        Failed,
    ]

    GhostSample : {
        attempt_id : Str,
        player_id : Str,
        label : Str,
        seed : U64,
        tick : U64,
        x : I64,
        y : I64,
        state : Str,
        status : GhostStatus,
        cause : Str,
    }

    FailureMarker : {
        x : I64,
        y : I64,
        attempt_id : Str,
        label : Str,
        cause : Str,
        tick : U64,
    }

    Timeline : {
        max_attempts : U64,
        attempts : List(Attempt),
    }

    Control : {
        playing : Bool,
        speed_x100 : U64,
        loop : Bool,
        playhead_ticks_x100 : U64,
    }

    default_max_attempts : U64
    default_max_attempts = 64

    default_speed_x100 : U64
    default_speed_x100 = 100

    min_speed_x100 : U64
    min_speed_x100 = 25

    max_speed_x100 : U64
    max_speed_x100 = 1600

    ## Empty timeline with the default bounded capacity (64 attempts).
    empty : Timeline
    empty = { max_attempts: default_max_attempts, attempts: [] }

    ## Empty timeline with an explicit maximum attempt capacity.
    empty_with_cap : U64 -> Timeline
    empty_with_cap = |cap| { max_attempts: cap, attempts: [] }

    ## Append an attempt (with frames stably ordered by tick) and evict oldest attempts
    ## when the timeline exceeds its configured max_attempts cap.
    add_attempt : Timeline, Attempt -> Timeline
    add_attempt = |timeline, attempt| {
        if timeline.max_attempts == 0 {
            { ..timeline, attempts: [] }
        } else {
            normalized = { ..attempt, frames: ensure_sorted_frames(attempt.frames) }
            appended = List.append(timeline.attempts, normalized)
            len = List.len(appended)
            capped = if len > timeline.max_attempts {
                List.sublist(appended, { start: len - timeline.max_attempts, len: timeline.max_attempts })
            } else {
                appended
            }
            { ..timeline, attempts: capped }
        }
    }

    ## Maximum tick across all attempts' frames and failure ticks. Zero when empty.
    duration_ticks : Timeline -> U64
    duration_ticks = |timeline|
        List.fold(timeline.attempts, 0, |best, attempt| {
            dur = attempt_duration(attempt)
            if dur > best { dur } else { best }
        })

    ## Return a timeline containing only the attempts matching the given filter,
    ## preserving max_attempts and relative attempt ordering.
    filter_attempts : Timeline, Filter -> Timeline
    filter_attempts = |timeline, filter| {
        kept = match filter {
            All => timeline.attempts
            LastN(n) => {
                len = List.len(timeline.attempts)
                if n == 0 {
                    []
                } else if n >= len {
                    timeline.attempts
                } else {
                    List.sublist(timeline.attempts, { start: len - n, len: n })
                }
            }
            WinnersOnly =>
                List.keep_if(timeline.attempts, |attempt| match attempt.outcome {
                    Cleared => Bool.True
                    Failed(_) => Bool.False
                })
            FailuresOnly =>
                List.keep_if(timeline.attempts, |attempt| match attempt.outcome {
                    Failed(_) => Bool.True
                    Cleared => Bool.False
                })
            ByPlayer(player_id) =>
                List.keep_if(timeline.attempts, |attempt| attempt.player_id == player_id)
        }
        { ..timeline, attempts: kept }
    }

    ## Sample every attempt simultaneously at the given tick, returning each ghost's
    ## active (linearly interpolated or last-known) position and lifecycle status.
    sample_at : Timeline, U64 -> List(GhostSample)
    sample_at = |timeline, tick|
        List.map(timeline.attempts, |attempt| sample_attempt(attempt, tick))

    ## Return exact failure markers for every attempt that failed at or before up_to_tick,
    ## stably ordered by failure tick so earlier snapshots are prefixes of later ones.
    failure_markers : Timeline, U64 -> List(FailureMarker)
    failure_markers = |timeline, up_to_tick| {
        collected = List.fold(timeline.attempts, [], |acc, attempt| match attempt.outcome {
            Cleared => acc
            Failed(info) =>
                if info.tick <= up_to_tick {
                    List.append(acc, {
                        x: info.x,
                        y: info.y,
                        attempt_id: attempt.attempt_id,
                        label: attempt.label,
                        cause: info.cause,
                        tick: info.tick,
                    })
                } else {
                    acc
                }
        })
        sort_markers_by_tick(collected)
    }

    ## Initial paused playback controller at tick 0, 1.00x speed (100), non-looping.
    control_init : Control
    control_init = {
        playing: Bool.False,
        speed_x100: default_speed_x100,
        loop: Bool.False,
        playhead_ticks_x100: 0,
    }

    ## Start or resume playback.
    play : Control -> Control
    play = |ctrl| { ..ctrl, playing: Bool.True }

    ## Pause playback at the current playhead.
    pause : Control -> Control
    pause = |ctrl| { ..ctrl, playing: Bool.False }

    ## Toggle between playing and paused.
    toggle_play : Control -> Control
    toggle_play = |ctrl| { ..ctrl, playing: !ctrl.playing }

    ## Set playback speed in hundredths of real time (e.g. 25, 50, 100, 200, 400, 800, 1600).
    ## Clamps to [min_speed_x100, max_speed_x100].
    set_speed_x100 : Control, U64 -> Control
    set_speed_x100 = |ctrl, speed| {
        clamped = if speed < min_speed_x100 {
            min_speed_x100
        } else if speed > max_speed_x100 {
            max_speed_x100
        } else {
            speed
        }
        { ..ctrl, speed_x100: clamped }
    }

    ## Enable or disable looping when advance reaches the timeline duration.
    set_loop : Control, Bool -> Control
    set_loop = |ctrl, loop| { ..ctrl, loop }

    ## Current whole-tick playhead position derived from fixed-point hundredths.
    playhead_tick : Control -> U64
    playhead_tick = |ctrl| ctrl.playhead_ticks_x100 / 100

    ## Step the playhead by a signed number of whole ticks, saturating at 0 and U64 max.
    step_ticks : Control, I64 -> Control
    step_ticks = |ctrl, delta_ticks| {
        if delta_ticks >= 0 {
            delta_x100 = sat_mul_u64(I64.to_u64_wrap(delta_ticks), 100)
            { ..ctrl, playhead_ticks_x100: sat_add_u64(ctrl.playhead_ticks_x100, delta_x100) }
        } else {
            # Compute |delta_ticks| without overflowing I64 min.
            mag = U64.minus_wrap(0, I64.to_u64_wrap(delta_ticks))
            delta_x100 = sat_mul_u64(mag, 100)
            next = if delta_x100 >= ctrl.playhead_ticks_x100 {
                0
            } else {
                ctrl.playhead_ticks_x100 - delta_x100
            }
            { ..ctrl, playhead_ticks_x100: next }
        }
    }

    ## Jump directly to target_tick (stored in fixed-point hundredths).
    seek : Control, U64 -> Control
    seek = |ctrl, target_tick| { ..ctrl, playhead_ticks_x100: sat_mul_u64(target_tick, 100) }

    ## Jump directly to target_tick clamped to [0, duration].
    seek_clamped : Control, U64, U64 -> Control
    seek_clamped = |ctrl, duration, target_tick| {
        clamped = if target_tick > duration { duration } else { target_tick }
        { ..ctrl, playhead_ticks_x100: sat_mul_u64(clamped, 100) }
    }

    ## Advance the playhead using integer fixed-point math while playing.
    ## Scales dt_ticks_x100 by speed_x100 / 100. Wraps modulo duration when looping;
    ## clamps to duration and pauses when not looping.
    advance : Control, U64, U64 -> Control
    advance = |ctrl, duration, dt_ticks_x100| {
        if !ctrl.playing {
            ctrl
        } else {
            dur_x100 = sat_mul_u64(duration, 100)
            if dur_x100 == 0 {
                { ..ctrl, playhead_ticks_x100: 0 }
            } else {
                scaled_dt = mul_div_floor_u64(dt_ticks_x100, ctrl.speed_x100, 100)
                if ctrl.loop {
                    pos_mod = ctrl.playhead_ticks_x100 % dur_x100
                    dt_mod = scaled_dt % dur_x100
                    wrapped = if pos_mod >= dur_x100 - dt_mod {
                        pos_mod - (dur_x100 - dt_mod)
                    } else {
                        pos_mod + dt_mod
                    }
                    { ..ctrl, playhead_ticks_x100: wrapped }
                } else {
                    next_pos = sat_add_u64(ctrl.playhead_ticks_x100, scaled_dt)
                    if next_pos >= dur_x100 {
                        { ..ctrl, playhead_ticks_x100: dur_x100, playing: Bool.False }
                    } else {
                        { ..ctrl, playhead_ticks_x100: next_pos }
                    }
                }
            }
        }
    }

    ## Canonical lowercase string label for a GhostStatus.
    status_label : GhostStatus -> Str
    status_label = |status| match status {
        Waiting => "waiting"
        Active => "active"
        Cleared => "cleared"
        Failed => "failed"
    }

    ## Encode the full timeline as canonical compact JSON compatible with JS replay-overlay.mjs.
    encode_json : Timeline -> Str
    encode_json = |timeline| {
        attempts_json = Str.join_with(List.map(timeline.attempts, encode_attempt_json), ",")
        Str.join_with([
            "{\"schema\":\"id.replay-overlay/v1\"",
            "\"maxAttempts\":${U64.to_str(timeline.max_attempts)}",
            "\"durationTicks\":${U64.to_str(duration_ticks(timeline))}",
            "\"attempts\":[${attempts_json}]}",
        ], ",")
    }

    ## Number of attempts currently retained in the timeline.
    attempt_count : Timeline -> U64
    attempt_count = |timeline| List.len(timeline.attempts)

    ## Whether the timeline contains no attempts.
    is_empty : Timeline -> Bool
    is_empty = |timeline| List.is_empty(timeline.attempts)

    ## Remove all retained attempts while preserving max_attempts capacity.
    clear_attempts : Timeline -> Timeline
    clear_attempts = |timeline| { ..timeline, attempts: [] }

    ## Count of attempts with a Cleared outcome without allocating a filtered list.
    cleared_count : Timeline -> U64
    cleared_count = |timeline|
        List.fold(timeline.attempts, 0, |acc, attempt| match attempt.outcome {
            Cleared => acc + 1
            Failed(_) => acc
        })

    ## Count of attempts with a Failed outcome without allocating a filtered list.
    failed_count : Timeline -> U64
    failed_count = |timeline|
        List.fold(timeline.attempts, 0, |acc, attempt| match attempt.outcome {
            Cleared => acc
            Failed(_) => acc + 1
        })

    ## Whether the playhead has reached or passed the given timeline duration.
    is_at_end : Control, U64 -> Bool
    is_at_end = |ctrl, duration| ctrl.playhead_ticks_x100 >= sat_mul_u64(duration, 100)

    ## Rewind the playhead to tick 0 and pause playback.
    reset_playhead : Control -> Control
    reset_playhead = |ctrl| { ..ctrl, playhead_ticks_x100: 0, playing: Bool.False }

    ## Integer fixed-point playback progress in permille [0, 1000]. Returns 0 for zero duration.
    progress_permille : Control, U64 -> U64
    progress_permille = |ctrl, duration| {
        dur_x100 = sat_mul_u64(duration, 100)
        if dur_x100 == 0 {
            0
        } else if ctrl.playhead_ticks_x100 >= dur_x100 {
            1000
        } else {
            mul_div_floor_u64(ctrl.playhead_ticks_x100, 1000, dur_x100)
        }
    }
}

max_u64 : U64
max_u64 = 18446744073709551615

sat_add_u64 : U64, U64 -> U64
sat_add_u64 = |a, b| if a > max_u64 - b { max_u64 } else { a + b }

sat_mul_u64 : U64, U64 -> U64
sat_mul_u64 = |a, b| {
    if a == 0 or b == 0 {
        0
    } else if a > max_u64 / b {
        max_u64
    } else {
        a * b
    }
}

## Exact floor((a * b) / d) for any U64 values where the quotient fits in U64 (d > 0).
mul_div_floor_u64 : U64, U64, U64 -> U64
mul_div_floor_u64 = |a, b, d| {
    if d == 0 or a == 0 or b == 0 {
        0
    } else if a <= max_u64 / b {
        (a * b) / d
    } else {
        mul_div_loop(b, a / d, a % d, 0, 0, d)
    }
}

mul_div_loop : U64, U64, U64, U64, U64, U64 -> U64
mul_div_loop = |k, step_q, step_r, acc_q, acc_r, d| {
    if k == 0 {
        acc_q
    } else {
        odd = (k % 2) == 1
        next_acc = if odd {
            if acc_r >= d - step_r {
                { q: sat_add_u64(sat_add_u64(acc_q, step_q), 1), r: acc_r - (d - step_r) }
            } else {
                { q: sat_add_u64(acc_q, step_q), r: acc_r + step_r }
            }
        } else {
            { q: acc_q, r: acc_r }
        }
        next_k = k / 2
        if next_k == 0 {
            next_acc.q
        } else {
            next_step = if step_r >= d - step_r {
                { q: sat_add_u64(sat_mul_u64(step_q, 2), 1), r: step_r - (d - step_r) }
            } else {
                { q: sat_mul_u64(step_q, 2), r: step_r + step_r }
            }
            mul_div_loop(next_k, next_step.q, next_step.r, next_acc.q, next_acc.r, d)
        }
    }
}

## Overflow-safe linear interpolation between signed I64 endpoints a and b.
lerp_i64 : I64, I64, U64, U64 -> I64
lerp_i64 = |a, b, elapsed, span| {
    if span == 0 or elapsed == 0 or a == b {
        a
    } else if elapsed >= span {
        b
    } else if b > a {
        dist = U64.minus_wrap(I64.to_u64_wrap(b), I64.to_u64_wrap(a))
        step = mul_div_floor_u64(dist, elapsed, span)
        U64.to_i64_wrap(U64.plus_wrap(I64.to_u64_wrap(a), step))
    } else {
        dist = U64.minus_wrap(I64.to_u64_wrap(a), I64.to_u64_wrap(b))
        step = mul_div_floor_u64(dist, elapsed, span)
        U64.to_i64_wrap(U64.minus_wrap(I64.to_u64_wrap(a), step))
    }
}

is_frames_sorted : List(Overlay.Frame), U64, U64 -> Bool
is_frames_sorted = |frames, idx, prev_tick| {
    len = List.len(frames)
    if idx >= len {
        Bool.True
    } else {
        match List.get(frames, idx) {
            Err(_) => Bool.True
            Ok(f) =>
                if f.tick < prev_tick {
                    Bool.False
                } else {
                    is_frames_sorted(frames, idx + 1, f.tick)
                }
        }
    }
}

ensure_sorted_frames : List(Overlay.Frame) -> List(Overlay.Frame)
ensure_sorted_frames = |frames| {
    match List.get(frames, 0) {
        Err(_) => []
        Ok(first) =>
            if is_frames_sorted(frames, 1, first.tick) {
                frames
            } else {
                List.fold(frames, [], insert_frame_stable)
            }
    }
}

insert_frame_stable : List(Overlay.Frame), Overlay.Frame -> List(Overlay.Frame)
insert_frame_stable = |sorted, frame| {
    split = find_frame_insert_idx(sorted, frame.tick, 0)
    prefix = List.sublist(sorted, { start: 0, len: split })
    suffix = List.sublist(sorted, { start: split, len: List.len(sorted) - split })
    List.concat(List.append(prefix, frame), suffix)
}

find_frame_insert_idx : List(Overlay.Frame), U64, U64 -> U64
find_frame_insert_idx = |sorted, tick, idx| {
    match List.get(sorted, idx) {
        Err(_) => idx
        Ok(item) =>
            if item.tick > tick {
                idx
            } else {
                find_frame_insert_idx(sorted, tick, idx + 1)
            }
    }
}

sort_markers_by_tick : List(Overlay.FailureMarker) -> List(Overlay.FailureMarker)
sort_markers_by_tick = |markers|
    List.fold(markers, [], insert_marker_stable)

insert_marker_stable : List(Overlay.FailureMarker), Overlay.FailureMarker -> List(Overlay.FailureMarker)
insert_marker_stable = |sorted, marker| {
    split = find_marker_insert_idx(sorted, marker.tick, 0)
    prefix = List.sublist(sorted, { start: 0, len: split })
    suffix = List.sublist(sorted, { start: split, len: List.len(sorted) - split })
    List.concat(List.append(prefix, marker), suffix)
}

find_marker_insert_idx : List(Overlay.FailureMarker), U64, U64 -> U64
find_marker_insert_idx = |sorted, tick, idx| {
    match List.get(sorted, idx) {
        Err(_) => idx
        Ok(item) =>
            if item.tick > tick {
                idx
            } else {
                find_marker_insert_idx(sorted, tick, idx + 1)
            }
    }
}

attempt_duration : Overlay.Attempt -> U64
attempt_duration = |attempt| {
    frame_max = List.fold(attempt.frames, 0, |best, f| if f.tick > best { f.tick } else { best })
    match attempt.outcome {
        Cleared => frame_max
        Failed(info) => if info.tick > frame_max { info.tick } else { frame_max }
    }
}

sample_attempt : Overlay.Attempt, U64 -> Overlay.GhostSample
sample_attempt = |attempt, tick| {
    frames = ensure_sorted_frames(attempt.frames)
    base = {
        attempt_id: attempt.attempt_id,
        player_id: attempt.player_id,
        label: attempt.label,
        seed: attempt.seed,
        tick,
        x: 0.I64,
        y: 0.I64,
        state: "waiting",
        status: Waiting,
        cause: "",
    }
    match attempt.outcome {
        Failed(info) =>
            if tick >= info.tick {
                {
                    ..base,
                    tick: info.tick,
                    x: info.x,
                    y: info.y,
                    state: "failed",
                    status: Failed,
                    cause: info.cause,
                }
            } else {
                sample_frames_active(base, frames, tick, Bool.False)
            }
        Cleared =>
            sample_frames_active(base, frames, tick, Bool.True)
    }
}

sample_frames_active : Overlay.GhostSample, List(Overlay.Frame), U64, Bool -> Overlay.GhostSample
sample_frames_active = |base, frames, tick, is_cleared_outcome| {
    len = List.len(frames)
    if len == 0 {
        if is_cleared_outcome {
            { ..base, tick: 0, state: "cleared", status: Cleared }
        } else {
            base
        }
    } else {
        match (List.get(frames, 0), List.get(frames, len - 1)) {
            (Ok(first), Ok(last)) =>
                if tick < first.tick {
                    {
                        ..base,
                        tick: first.tick,
                        x: first.x,
                        y: first.y,
                        state: first.state,
                        status: Waiting,
                    }
                } else if tick >= last.tick {
                    if is_cleared_outcome {
                        {
                            ..base,
                            tick: last.tick,
                            x: last.x,
                            y: last.y,
                            state: last.state,
                            status: Cleared,
                        }
                    } else {
                        {
                            ..base,
                            tick,
                            x: last.x,
                            y: last.y,
                            state: last.state,
                            status: Active,
                        }
                    }
                } else {
                    bracket = find_bracket(frames, tick, 0, first)
                    x = lerp_i64(bracket.prev.x, bracket.next.x, tick - bracket.prev.tick, bracket.next.tick - bracket.prev.tick)
                    y = lerp_i64(bracket.prev.y, bracket.next.y, tick - bracket.prev.tick, bracket.next.tick - bracket.prev.tick)
                    {
                        ..base,
                        tick,
                        x,
                        y,
                        state: bracket.prev.state,
                        status: Active,
                    }
                }
            _ => base
        }
    }
}

find_bracket : List(Overlay.Frame), U64, U64, Overlay.Frame -> { prev : Overlay.Frame, next : Overlay.Frame }
find_bracket = |frames, tick, idx, prev| {
    match List.get(frames, idx) {
        Err(_) => { prev, next: prev }
        Ok(curr) =>
            if curr.tick > tick {
                { prev, next: curr }
            } else {
                find_bracket(frames, tick, idx + 1, curr)
            }
    }
}

encode_attempt_json : Overlay.Attempt -> Str
encode_attempt_json = |attempt| {
    frames_json = Str.join_with(List.map(attempt.frames, encode_frame_json), ",")
    outcome_json = match attempt.outcome {
        Cleared => "{\"kind\":\"cleared\"}"
        Failed(info) =>
            Str.join_with([
                "{\"kind\":\"failed\"",
                "\"tick\":${U64.to_str(info.tick)}",
                "\"x\":${I64.to_str(info.x)}",
                "\"y\":${I64.to_str(info.y)}",
                "\"cause\":${quote_json(info.cause)}}",
            ], ",")
    }
    Str.join_with([
        "{\"attemptId\":${quote_json(attempt.attempt_id)}",
        "\"playerId\":${quote_json(attempt.player_id)}",
        "\"label\":${quote_json(attempt.label)}",
        "\"seed\":${U64.to_str(attempt.seed)}",
        "\"frames\":[${frames_json}]",
        "\"outcome\":${outcome_json}}",
    ], ",")
}

encode_frame_json : Overlay.Frame -> Str
encode_frame_json = |frame|
    Str.join_with([
        "{\"tick\":${U64.to_str(frame.tick)}",
        "\"x\":${I64.to_str(frame.x)}",
        "\"y\":${I64.to_str(frame.y)}",
        "\"state\":${quote_json(frame.state)}}",
    ], ",")

quote_json : Str -> Str
quote_json = |text| {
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

expect Overlay.is_empty(Overlay.empty) == Bool.True
expect Overlay.attempt_count(Overlay.empty) == 0
expect Overlay.cleared_count(Overlay.empty) == 0
expect Overlay.failed_count(Overlay.empty) == 0

expect {
    t0 = Overlay.empty_with_cap(8)
    a1 = {
        attempt_id: "a1",
        player_id: "p1",
        label: "Run 1",
        seed: 1,
        frames: [{ tick: 0, x: 0, y: 0, state: "run" }, { tick: 10, x: 10, y: 0, state: "win" }],
        outcome: Cleared,
    }
    a2 = {
        attempt_id: "a2",
        player_id: "p1",
        label: "Run 2",
        seed: 2,
        frames: [{ tick: 0, x: 0, y: 0, state: "run" }],
        outcome: Failed({ tick: 6, x: 5, y: 0, cause: "spike" }),
    }
    t2 = Overlay.add_attempt(Overlay.add_attempt(t0, a1), a2)
    cleared = Overlay.clear_attempts(t2)
    !Overlay.is_empty(t2)
    and Overlay.attempt_count(t2) == 2
    and Overlay.cleared_count(t2) == 1
    and Overlay.failed_count(t2) == 1
    and Overlay.is_empty(cleared)
    and cleared.max_attempts == 8
}

expect {
    c0 = Overlay.control_init
    c_mid = Overlay.seek(Overlay.play(c0), 25)
    c_end = Overlay.seek(c_mid, 100)
    c_reset = Overlay.reset_playhead(c_end)
    Overlay.progress_permille(c_mid, 0) == 0
    and Overlay.progress_permille(c_mid, 100) == 250
    and Overlay.progress_permille(c_end, 100) == 1000
    and !Overlay.is_at_end(c_mid, 100)
    and Overlay.is_at_end(c_end, 100)
    and !c_reset.playing
    and Overlay.playhead_tick(c_reset) == 0
}
