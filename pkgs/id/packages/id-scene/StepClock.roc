## Split elapsed time into a bounded batch of simulation ticks and a fractional remainder.
StepClock := {}.{
    Batch := { steps : U64, dropped : U64, carry : U64 }.{}
    StepMode : [Play, NextTick]
    ClockState : {
        cursor : Cursor,
        period : U64,
        budget : U64,
        paused : Bool,
        ticks : U64,
        next_tick_count : U64,
        last_mode : StepMode,
    }

    ## Use one integer time unit throughout. Start with carry 0.
    advance : U64, U64, U64, U64 -> Try(Batch, [ZeroPeriod, InvalidCarry])
    advance = |period, budget, carry, elapsed| {
        if period == 0 {
            Err(ZeroPeriod)
        } else if carry >= period {
            Err(InvalidCarry)
        } else {
            # Avoid overflowing carry + elapsed, even for full-range timestamps.
            whole = elapsed / period
            part = elapsed % period
            gap = period - carry
            due = if part >= gap { whole + 1 } else { whole }
            rest = if part >= gap { part - gap } else { carry + part }
            steps = if due > budget { budget } else { due }
            Ok({ steps, dropped: due - steps, carry: rest })
        }
    }

    Cursor := { sampled_at : U64, carry : U64 }.{}
    Observation := { cursor : Cursor, batch : Batch }.{}

    ## Anchor the first sample from a caller's monotonic clock.
    start_at : U64 -> Cursor
    start_at = |sampled_at| { sampled_at, carry: 0 }

    ## Use samples from one clock and unit. Refuse a sample older than the
    ## previous one rather than treating a clock reset as a huge time step.
    observe : U64, U64, Cursor, U64 -> Try(Observation, [ZeroPeriod, InvalidCarry, TimeWentBackwards])
    observe = |period, budget, cursor, sampled_at| {
        if sampled_at < cursor.sampled_at {
            Err(TimeWentBackwards)
        } else match advance(period, budget, cursor.carry, sampled_at - cursor.sampled_at) {
            Err(ZeroPeriod) => Err(ZeroPeriod)
            Err(InvalidCarry) => Err(InvalidCarry)
            Ok(batch) => Ok({ cursor: { sampled_at, carry: batch.carry }, batch })
        }
    }

    ## Create a pause-aware clock tracking continuous play vs single-step next_tick.
    create : U64, U64, U64 -> Try(ClockState, [ZeroPeriod])
    create = |sampled_at, period, budget| {
        if period == 0 {
            Err(ZeroPeriod)
        } else {
            Ok({
                cursor: start_at(sampled_at),
                period,
                budget,
                paused: Bool.False,
                ticks: 0,
                next_tick_count: 0,
                last_mode: Play,
            })
        }
    }

    ## Whether the clock is currently paused.
    is_paused : ClockState -> Bool
    is_paused = |state| state.paused

    ## Total simulation ticks executed across both Play and NextTick modes.
    total_ticks : ClockState -> U64
    total_ticks = |state| state.ticks

    ## Continuous play ticks executed (excluding single-step NextTick advances).
    play_ticks : ClockState -> U64
    play_ticks = |state| {
        if state.ticks >= state.next_tick_count {
            state.ticks - state.next_tick_count
        } else {
            0
        }
    }

    ## Remaining time units until the next simulation tick fires under the current carry.
    time_until_next_tick : ClockState -> U64
    time_until_next_tick = |state| {
        if state.period > state.cursor.carry {
            state.period - state.cursor.carry
        } else {
            0
        }
    }

    ## Update the per-observation tick budget without altering cursor, carry, or tick history.
    with_budget : ClockState, U64 -> ClockState
    with_budget = |state, budget| { ..state, budget }

    ## Whether the clock is actively playing (not paused).
    is_playing : ClockState -> Bool
    is_playing = |state| !state.paused

    ## Whether any single-step NextTick debugging advance has occurred on this clock.
    next_tick_assisted : ClockState -> Bool
    next_tick_assisted = |state| state.next_tick_count > 0

    ## Canonical lowercase wire label for a step mode, matching encode_json.
    last_mode_label : StepMode -> Str
    last_mode_label = |mode| match mode {
        Play => "play"
        NextTick => "next_tick"
    }

    ## Reconfigure the step period while preserving the carry < period invariant.
    with_period : ClockState, U64 -> Try(ClockState, [ZeroPeriod])
    with_period = |state, period| {
        if period == 0 {
            Err(ZeroPeriod)
        } else {
            next_carry = if state.cursor.carry < period { state.cursor.carry } else { 0 }
            Ok({ ..state, period, cursor: { ..state.cursor, carry: next_carry } })
        }
    }

    ## Monotonic elapsed units since the last sampled timestamp without advancing state.
    elapsed_since : ClockState, U64 -> Try(U64, [TimeWentBackwards])
    elapsed_since = |state, now| {
        if now < state.cursor.sampled_at {
            Err(TimeWentBackwards)
        } else {
            Ok(now - state.cursor.sampled_at)
        }
    }

    ## Whether a batch hit its step budget and dropped catch-up ticks.
    has_dropped : Batch -> Bool
    has_dropped = |batch| batch.dropped > 0

    ## Total ticks that became due in this batch (executed steps plus dropped ticks).
    due_ticks : Batch -> U64
    due_ticks = |batch| batch.steps + batch.dropped

    ## Pause clock advancement without discarding accumulated tick history.
    pause : ClockState -> ClockState
    pause = |state| { ..state, paused: Bool.True }

    ## Resume from a new monotonic clock reading without paying suspended time.
    resume : ClockState, U64 -> Try(ClockState, [TimeWentBackwards])
    resume = |state, now| {
        if now < state.cursor.sampled_at {
            Err(TimeWentBackwards)
        } else {
            Ok({ ..state, paused: Bool.False, cursor: { sampled_at: now, carry: 0 } })
        }
    }

    ## Advance exactly one tick while paused, staying paused and recording NextTick.
    step_next_tick : ClockState -> Try(ClockState, [NotPaused])
    step_next_tick = |state| {
        if !state.paused {
            Err(NotPaused)
        } else {
            Ok({
                ..state,
                ticks: state.ticks + 1,
                next_tick_count: state.next_tick_count + 1,
                last_mode: NextTick,
            })
        }
    }

    ## Advance continuous play ticks from a monotonic timestamp. Refuses while paused.
    advance_play : ClockState, U64 -> Try({ state : ClockState, batch : Batch }, [Paused, ZeroPeriod, InvalidCarry, TimeWentBackwards])
    advance_play = |state, sampled_at| {
        if state.paused {
            Err(Paused)
        } else {
            match observe(state.period, state.budget, state.cursor, sampled_at) {
                Err(ZeroPeriod) => Err(ZeroPeriod)
                Err(InvalidCarry) => Err(InvalidCarry)
                Err(TimeWentBackwards) => Err(TimeWentBackwards)
                Ok(obs) => Ok({
                    state: {
                        ..state,
                        cursor: obs.cursor,
                        ticks: state.ticks + obs.batch.steps,
                        last_mode: Play,
                    },
                    batch: obs.batch,
                })
            }
        }
    }

    ## Encode ClockState as canonical JSON without external imports.
    encode_json : ClockState -> Str
    encode_json = |state| {
        paused_s = if state.paused { "true" } else { "false" }
        mode_s = match state.last_mode {
            Play => "play"
            NextTick => "next_tick"
        }
        Str.join_with([
            "{\"sampled_at\":${U64.to_str(state.cursor.sampled_at)}",
            "\"carry\":${U64.to_str(state.cursor.carry)}",
            "\"period\":${U64.to_str(state.period)}",
            "\"budget\":${U64.to_str(state.budget)}",
            "\"paused\":${paused_s}",
            "\"ticks\":${U64.to_str(state.ticks)}",
            "\"next_tick_count\":${U64.to_str(state.next_tick_count)}",
            "\"last_mode\":\"${mode_s}\"}",
        ], ",")
    }

    ## Total JSON decoder for ClockState. Never crashes on malformed input.
    decode_json : Str -> Try(ClockState, [InvalidStepClock])
    decode_json = |raw| {
        if Str.count_utf8_bytes(raw) > 1024 {
            Err(InvalidStepClock)
        } else {
            bytes = Str.to_utf8(raw)
            match parse_clock_object(bytes) {
                Err(_) => Err(InvalidStepClock)
                Ok(fields) => build_clock_state(fields)
            }
        }
    }

    ## Whether the clock is currently paused.
    is_paused : ClockState -> Bool
    is_paused = |state| state.paused

    ## Count of ticks advanced in normal Play mode (excluding NextTick steps).
    play_ticks : ClockState -> U64
    play_ticks = |state|
        if state.ticks >= state.next_tick_count {
            state.ticks - state.next_tick_count
        } else {
            0
        }

    ## Whether any NextTick assist steps have been taken on this clock.
    is_assisted : ClockState -> Bool
    is_assisted = |state| state.next_tick_count > 0

    ## Remaining time units until the next simulation tick fires.
    remaining_to_next_tick : ClockState -> U64
    remaining_to_next_tick = |state|
        if state.cursor.carry < state.period {
            state.period - state.cursor.carry
        } else {
            0
        }
}

JsonAtom : [UintAtom(U64), BoolAtom(Bool), StrAtom(Str)]

build_clock_state : List({ key : Str, val : JsonAtom }) -> Try(StepClock.ClockState, [InvalidStepClock])
build_clock_state = |fields| {
    acc0 = {
        sampled_at: 0.U64,
        carry: 0.U64,
        period: 0.U64,
        budget: 0.U64,
        paused: Bool.False,
        ticks: 0.U64,
        next_tick_count: 0.U64,
        last_mode: Play,
        mask: 0.U64,
        ok: Bool.True,
    }
    res = List.fold(fields, acc0, |acc, item| {
        if !acc.ok {
            acc
        } else if item.key == "sampled_at" and (acc.mask / 1) % 2 == 0 {
            match item.val {
                UintAtom(v) => { ..acc, sampled_at: v, mask: acc.mask + 1 }
                _ => { ..acc, ok: Bool.False }
            }
        } else if item.key == "carry" and (acc.mask / 2) % 2 == 0 {
            match item.val {
                UintAtom(v) => { ..acc, carry: v, mask: acc.mask + 2 }
                _ => { ..acc, ok: Bool.False }
            }
        } else if item.key == "period" and (acc.mask / 4) % 2 == 0 {
            match item.val {
                UintAtom(v) => { ..acc, period: v, mask: acc.mask + 4 }
                _ => { ..acc, ok: Bool.False }
            }
        } else if item.key == "budget" and (acc.mask / 8) % 2 == 0 {
            match item.val {
                UintAtom(v) => { ..acc, budget: v, mask: acc.mask + 8 }
                _ => { ..acc, ok: Bool.False }
            }
        } else if item.key == "paused" and (acc.mask / 16) % 2 == 0 {
            match item.val {
                BoolAtom(b) => { ..acc, paused: b, mask: acc.mask + 16 }
                _ => { ..acc, ok: Bool.False }
            }
        } else if item.key == "ticks" and (acc.mask / 32) % 2 == 0 {
            match item.val {
                UintAtom(v) => { ..acc, ticks: v, mask: acc.mask + 32 }
                _ => { ..acc, ok: Bool.False }
            }
        } else if item.key == "next_tick_count" and (acc.mask / 64) % 2 == 0 {
            match item.val {
                UintAtom(v) => { ..acc, next_tick_count: v, mask: acc.mask + 64 }
                _ => { ..acc, ok: Bool.False }
            }
        } else if item.key == "last_mode" and (acc.mask / 128) % 2 == 0 {
            match item.val {
                StrAtom("play") => { ..acc, last_mode: Play, mask: acc.mask + 128 }
                StrAtom("next_tick") => { ..acc, last_mode: NextTick, mask: acc.mask + 128 }
                _ => { ..acc, ok: Bool.False }
            }
        } else {
            { ..acc, ok: Bool.False }
        }
    })
    if res.ok and res.mask == 255 and res.period > 0 and res.carry < res.period {
        Ok({
            cursor: { sampled_at: res.sampled_at, carry: res.carry },
            period: res.period,
            budget: res.budget,
            paused: res.paused,
            ticks: res.ticks,
            next_tick_count: res.next_tick_count,
            last_mode: res.last_mode,
        })
    } else {
        Err(InvalidStepClock)
    }
}

parse_clock_object : List(U8) -> Try(List({ key : Str, val : JsonAtom }), [InvalidJson])
parse_clock_object = |bytes| {
    n = List.len(bytes)
    p0 = skip_ws(bytes, 0, n)
    if byte_at(bytes, p0) != 123 {
        Err(InvalidJson)
    } else {
        p1 = skip_ws(bytes, p0 + 1, n)
        if byte_at(bytes, p1) == 125 {
            if skip_ws(bytes, p1 + 1, n) == n { Ok([]) } else { Err(InvalidJson) }
        } else {
            parse_members(bytes, p1, n, [])
        }
    }
}

parse_members : List(U8), U64, U64, List({ key : Str, val : JsonAtom }) -> Try(List({ key : Str, val : JsonAtom }), [InvalidJson])
parse_members = |bytes, pos, n, acc| {
    if List.len(acc) >= 16 {
        Err(InvalidJson)
    } else {
        match parse_ascii_str(bytes, pos, n) {
            Err(_) => Err(InvalidJson)
            Ok(key_res) => {
                colon = skip_ws(bytes, key_res.next, n)
                if byte_at(bytes, colon) != 58 {
                    Err(InvalidJson)
                } else {
                    val_at = skip_ws(bytes, colon + 1, n)
                    match parse_atom(bytes, val_at, n) {
                        Err(_) => Err(InvalidJson)
                        Ok(val_res) => {
                            next_acc = List.append(acc, { key: key_res.text, val: val_res.val })
                            after = skip_ws(bytes, val_res.next, n)
                            c = byte_at(bytes, after)
                            if c == 44 {
                                parse_members(bytes, skip_ws(bytes, after + 1, n), n, next_acc)
                            } else if c == 125 and skip_ws(bytes, after + 1, n) == n {
                                Ok(next_acc)
                            } else {
                                Err(InvalidJson)
                            }
                        }
                    }
                }
            }
        }
    }
}

parse_atom : List(U8), U64, U64 -> Try({ val : JsonAtom, next : U64 }, [InvalidAtom])
parse_atom = |bytes, pos, n| {
    c = byte_at(bytes, pos)
    if c == 34 {
        match parse_ascii_str(bytes, pos, n) {
            Ok(s) => Ok({ val: StrAtom(s.text), next: s.next })
            Err(_) => Err(InvalidAtom)
        }
    } else if has_prefix_at(bytes, pos, [116, 114, 117, 101]) {
        Ok({ val: BoolAtom(Bool.True), next: pos + 4 })
    } else if has_prefix_at(bytes, pos, [102, 97, 108, 115, 101]) {
        Ok({ val: BoolAtom(Bool.False), next: pos + 5 })
    } else {
        match parse_uint_token(bytes, pos, n) {
            Ok(u) => Ok({ val: UintAtom(u.val), next: u.next })
            Err(_) => Err(InvalidAtom)
        }
    }
}

parse_ascii_str : List(U8), U64, U64 -> Try({ text : Str, next : U64 }, [InvalidStr])
parse_ascii_str = |bytes, pos, n| {
    if byte_at(bytes, pos) != 34 {
        Err(InvalidStr)
    } else {
        scan_ascii_str(bytes, pos + 1, n, [])
    }
}

scan_ascii_str : List(U8), U64, U64, List(U8) -> Try({ text : Str, next : U64 }, [InvalidStr])
scan_ascii_str = |bytes, pos, n, out| {
    if pos >= n or List.len(out) > 32 {
        Err(InvalidStr)
    } else {
        b = byte_at(bytes, pos)
        if b == 34 {
            match Str.from_utf8(out) {
                Ok(text) => Ok({ text, next: pos + 1 })
                Err(_) => Err(InvalidStr)
            }
        } else if (b >= 97 and b <= 122) or b == 95 {
            scan_ascii_str(bytes, pos + 1, n, List.append(out, b))
        } else {
            Err(InvalidStr)
        }
    }
}

parse_uint_token : List(U8), U64, U64 -> Try({ val : U64, next : U64 }, [InvalidUint])
parse_uint_token = |bytes, pos, n| {
    end = scan_digits(bytes, pos, n)
    count = end - pos
    if count == 0 or count > 20 {
        Err(InvalidUint)
    } else if count > 1 and byte_at(bytes, pos) == 48 {
        Err(InvalidUint)
    } else {
        slice = List.sublist(bytes, { start: pos, len: count })
        parsed = List.fold_until(slice, Ok(0), |acc, b| match acc {
            Err(e) => Break(Err(e))
            Ok(v) => {
                digit = U8.to_u64(b - 48)
                if v > (18446744073709551615 - digit) / 10 {
                    Break(Err(InvalidUint))
                } else {
                    Continue(Ok(v * 10 + digit))
                }
            }
        })
        match parsed {
            Ok(val) => Ok({ val, next: end })
            Err(_) => Err(InvalidUint)
        }
    }
}

has_prefix_at : List(U8), U64, List(U8) -> Bool
has_prefix_at = |bytes, pos, prefix| {
    k = List.len(prefix)
    pos + k <= List.len(bytes) and List.sublist(bytes, { start: pos, len: k }) == prefix
}

scan_digits : List(U8), U64, U64 -> U64
scan_digits = |bytes, pos, n| {
    if pos >= n {
        pos
    } else {
        b = byte_at(bytes, pos)
        if b >= 48 and b <= 57 { scan_digits(bytes, pos + 1, n) } else { pos }
    }
}

skip_ws : List(U8), U64, U64 -> U64
skip_ws = |bytes, pos, n| {
    if pos >= n {
        pos
    } else {
        b = byte_at(bytes, pos)
        if b == 32 or b == 9 or b == 10 or b == 13 { skip_ws(bytes, pos + 1, n) } else { pos }
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

expect {
    c0 = StepClock.create(100, 16, 4) ?? crash "valid clock"
    step1 = StepClock.advance_play(c0, 140) ?? crash "advance play"
    paused = StepClock.pause(step1.state)
    stepped = StepClock.step_next_tick(paused) ?? crash "single step"
    resumed = StepClock.resume(stepped, 200) ?? crash "resume"
    tuned = StepClock.with_budget(resumed, 2)
    step2 = StepClock.advance_play(tuned, 264) ?? crash "capped advance"
    roundtrip = StepClock.decode_json(StepClock.encode_json(step2.state))
    !StepClock.is_paused(c0)
        and StepClock.is_paused(paused)
        and step1.batch.steps == 2
        and !StepClock.has_dropped(step1.batch)
        and StepClock.due_ticks(step1.batch) == 2
        and StepClock.time_until_next_tick(step1.state) == 8
        and StepClock.total_ticks(stepped) == 3
        and StepClock.play_ticks(stepped) == 2
        and StepClock.has_dropped(step2.batch)
        and StepClock.due_ticks(step2.batch) == 4
        and step2.batch.steps == 2
        and step2.batch.dropped == 2
        and match roundtrip {
            Ok(rt) =>
                rt.budget == step2.state.budget
                    and rt.next_tick_count == step2.state.next_tick_count
                    and rt.paused == step2.state.paused
                    and rt.period == step2.state.period
                    and rt.ticks == step2.state.ticks
                    and rt.cursor.sampled_at == step2.state.cursor.sampled_at
                    and rt.cursor.carry == step2.state.cursor.carry
                    and rt.last_mode == step2.state.last_mode
            Err(_) => Bool.False
        }
}

expect {
    c0 = StepClock.create(100, 16, 4) ?? crash "valid clock"
    step1 = StepClock.advance_play(c0, 140) ?? crash "advance play"
    paused = StepClock.pause(step1.state)
    stepped = StepClock.step_next_tick(paused) ?? crash "single step"
    reconfigured = StepClock.with_period(step1.state, 6) ?? crash "shrink period"
    kept_carry = StepClock.with_period(step1.state, 12) ?? crash "keep carry"
    StepClock.is_playing(c0)
        and !StepClock.is_playing(paused)
        and !StepClock.next_tick_assisted(c0)
        and StepClock.next_tick_assisted(stepped)
        and StepClock.last_mode_label(Play) == "play"
        and StepClock.last_mode_label(NextTick) == "next_tick"
        and reconfigured.period == 6
        and reconfigured.cursor.carry == 0
        and kept_carry.period == 12
        and kept_carry.cursor.carry == 8
        and match StepClock.with_period(c0, 0) {
            Err(ZeroPeriod) => Bool.True
            _ => Bool.False
        }
        and match (StepClock.elapsed_since(step1.state, 165), StepClock.elapsed_since(step1.state, 139)) {
            (Ok(25), Err(TimeWentBackwards)) => Bool.True
            _ => Bool.False
        }
}
