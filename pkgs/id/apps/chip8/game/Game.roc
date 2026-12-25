import lib.RocJson
import lib.Screen
import rng.Rng

# CHIP-8 Bytecode VM & Debugger (pure Roc, zero floats, zero traps).
#
# - 4096-byte RAM with standard 5-byte hex fontset at 0x050..0x09F
# - 16 x 8-bit registers V0..VF, 12-bit index register I, PC starting at 0x200
# - 16-entry call stack with clean overflow/underflow halt diagnostics
# - 64x32 monochrome framebuffer rendered as Screen JSON v1 (64x32)
# - JSON commands: LoadHex, Step, KeyDown, KeyUp, Reset

Model : {
    mem : List(U8),
    v : List(U8),
    i : U64,
    pc : U64,
    stack : List(U64),
    dt : U8,
    st : U8,
    keys : List(U8),
    fb : List(U8),
    cycles : U64,
    halted : Bool,
    error : Str,
    rng : U64,
    demo : U64,
    chal_phase : U64,
    chal_round : U64,
    chal_score : U64,
    chal_lives : U64,
    chal_streak : U64,
    chal_cleared : U64,
    chal_run : U64,
    chal_used : U64,
    chal_budget : U64,
    chal_hint_used : Bool,
    chal_msg : Str,
    chal_result : Str,
}

Game := {}.{
    State : Model

    help_text : Str
    help_text = help_guide

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

help_guide : Str
help_guide = "Help (?/help): demo [1|2|3] load built-in ROM | next cycle demo (mid-challenge: skip for a life; after challenge over: bank a harder run) | run (60 steps + 1 tick) | step (1 instr) | tick (timers) | key <0-f> / keyup <0-f> | load <hex> | reset | challenge start 6-round score-attack | answer check target now | hint (-25, once per round) | quit / challenge off exit challenge | JSON: LoadHex, Step, Tick, KeyDown, KeyUp, Reset, Help, Challenge, Answer, Hint, Quit, Next"

mem_size : U64
mem_size = 4096

rom_base : U64
rom_base = 512 # 0x200

font_base : U64
font_base = 80 # 0x050

fb_w : U64
fb_w = 64

fb_h : U64
fb_h = 32

fb_len : U64
fb_len = 2048

max_stack : U64
max_stack = 16

fontset : List(U8)
fontset = [
    0xF0, 0x90, 0x90, 0x90, 0xF0, # 0
    0x20, 0x60, 0x20, 0x20, 0x70, # 1
    0xF0, 0x10, 0xF0, 0x80, 0xF0, # 2
    0xF0, 0x10, 0xF0, 0x10, 0xF0, # 3
    0x90, 0x90, 0xF0, 0x10, 0x10, # 4
    0xF0, 0x80, 0xF0, 0x10, 0xF0, # 5
    0xF0, 0x80, 0xF0, 0x90, 0xF0, # 6
    0xF0, 0x10, 0x20, 0x40, 0x40, # 7
    0xF0, 0x90, 0xF0, 0x90, 0xF0, # 8
    0xF0, 0x90, 0xF0, 0x10, 0xF0, # 9
    0xF0, 0x90, 0xF0, 0x90, 0x90, # A
    0xE0, 0x90, 0xE0, 0x90, 0xE0, # B
    0xF0, 0x80, 0x80, 0x80, 0xF0, # C
    0xE0, 0x90, 0x90, 0x90, 0xE0, # D
    0xF0, 0x80, 0xF0, 0x80, 0xF0, # E
    0xF0, 0x80, 0xF0, 0x80, 0x80, # F
]

blank_mem : List(U8)
blank_mem = write_bytes(List.repeat(0, mem_size), font_base, fontset)

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    {
        mem: blank_mem,
        v: List.repeat(0, 16),
        i: 0,
        pc: rom_base,
        stack: [],
        dt: 0,
        st: 0,
        keys: List.repeat(0, 16),
        fb: List.repeat(0, fb_len),
        cycles: 0,
        halted: Bool.False,
        error: "",
        rng: rng,
        demo: 0,
        chal_phase: 0,
        chal_round: 0,
        chal_score: 0,
        chal_lives: 0,
        chal_streak: 0,
        chal_cleared: 0,
        chal_run: 0,
        chal_used: 0,
        chal_budget: 0,
        chal_hint_used: Bool.False,
        chal_msg: "",
        chal_result: "",
    }
}

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(ev) {
            Ok(cmd) => apply_json(model, cmd)
            Err(_) => apply_text(model, ev)
        }
    }

apply_json : Model, RocJson -> Model
apply_json = |model, cmd| {
    kind = RocJson.get_string_or(cmd, "kind", "")
    if kind == "LoadHex" {
        if model.chal_phase == 1 {
            chal_blocked(model)
        } else {
            load_hex_rom(model, RocJson.get_string_or(cmd, "hex", ""))
        }
    } else if kind == "Step" {
        raw_count = u64_field(cmd, "count", 1)
        count = if raw_count > 10000 { 10000 } else { raw_count }
        chal_after(step_n(model, count), model.cycles)
    } else if kind == "Tick" {
        tick_timers(model, u64_field(cmd, "count", 1))
    } else if kind == "KeyDown" {
        k = u64_field(cmd, "key", 16)
        if k < 16 { { ..model, keys: set_u8(model.keys, k, 1) } } else { model }
    } else if kind == "KeyUp" {
        k = u64_field(cmd, "key", 16)
        if k < 16 { { ..model, keys: set_u8(model.keys, k, 0) } } else { model }
    } else if kind == "Reset" {
        if model.chal_phase == 1 { chal_blocked(model) } else { init(model.rng) }
    } else if kind == "Challenge" {
        chal_start_fresh(model)
    } else if kind == "Answer" {
        chal_answer(model)
    } else if kind == "Hint" {
        chal_hint(model)
    } else if kind == "Quit" {
        chal_quit(model)
    } else if kind == "Next" {
        chal_next(model)
    } else if kind == "Help" {
        model
    } else {
        model
    }
}

# Built-in cartridges, so the cabinet plays with no ROM file to hand.
# 1 keypad digit (press a hex key), 2 counting digit, 3 bouncing block.
demo_hex : U64 -> Str
demo_hex = |n|
    if n == 1 { "F00AF029620A630A00E0D2351200" }
    else if n == 2 { "6000620A630A640F00E0F029D2357001804270001208" }
    else { "60006110643F00E0A212D015700280421206F0909090F0" }

demo_name : U64 -> Str
demo_name = |n|
    if n == 1 { "keypad-digit" }
    else if n == 2 { "counting-digit" }
    else if n == 3 { "bouncing-block" }
    else { "none" }

load_demo : Model, U64 -> Model
load_demo = |model, n| {
    # load_hex_rom resets through init; carry the challenge state across it
    # so round loads and retries keep score, lives, budget and progress.
    loaded = load_hex_rom(model, demo_hex(n))
    {
        ..loaded,
        demo: n,
        chal_phase: model.chal_phase,
        chal_round: model.chal_round,
        chal_score: model.chal_score,
        chal_lives: model.chal_lives,
        chal_streak: model.chal_streak,
        chal_cleared: model.chal_cleared,
        chal_run: model.chal_run,
        chal_used: model.chal_used,
        chal_budget: model.chal_budget,
        chal_hint_used: model.chal_hint_used,
        chal_msg: model.chal_msg,
        chal_result: model.chal_result,
    }
}

# --- score-attack challenge -------------------------------------------------
#
# Six escalating rounds across the three cartridges. Targets are checked
# only at step / run / JSON Step / answer boundaries, never mid-burst, so a
# 60-step run can sail straight past a target window. Steps spent in the
# round count against its budget; timeout or a VM halt costs a life and
# retries the round. Clearing scores (100*round + budget-left + streak*25)
# times the run number, where streak counts consecutive clears before this
# one. Three lives; win by clearing at least 4 of 6 rounds.

chal_clear : Model -> Model
chal_clear = |model| {
    ..model,
    chal_phase: 0,
    chal_round: 0,
    chal_score: 0,
    chal_lives: 0,
    chal_streak: 0,
    chal_cleared: 0,
    chal_run: 0,
    chal_used: 0,
    chal_budget: 0,
    chal_hint_used: Bool.False,
    chal_msg: "",
    chal_result: "",
}

chal_demo_for : U64 -> U64
chal_demo_for = |round|
    if round == 1 or round == 4 {
        1
    } else if round == 2 or round == 5 {
        2
    } else {
        3
    }

chal_budget_for : U64, U64 -> U64
chal_budget_for = |round, run| {
    base =
        if round == 1 { 180 }
        else if round == 2 { 180 }
        else if round == 3 { 240 }
        else if round == 4 { 120 }
        else if round == 5 { 90 }
        else { 420 }
    # Banked harder runs shrink every budget by 30 steps.
    if run >= 2 { base - 30 } else { base }
}

chal_target_text : U64 -> Str
chal_target_text = |round|
    if round == 1 {
        "keypad-digit: V0=10 and lit>=14"
    } else if round == 2 {
        "counting-digit: at least 100 steps, V0=1 and lit>=14"
    } else if round == 3 {
        "bouncing-block: at least 150 steps, V0>=50 and lit>=14"
    } else if round == 4 {
        "keypad-digit: V0=15 and lit>=11"
    } else if round == 5 {
        "counting-digit: at least 40 steps and lit>=15"
    } else if round == 6 {
        "bouncing-block: at least 300 steps, exactly V0=54 and lit>=14"
    } else {
        ""
    }

chal_hint_text : U64 -> Str
chal_hint_text = |round|
    if round == 1 {
        "Hint: key a, then run."
    } else if round == 2 {
        "Hint: run twice; the counter wraps back to V0=1 over a fully lit 0."
    } else if round == 3 {
        "Hint: run three times; the block lands at V0=58."
    } else if round == 4 {
        "Hint: key f, then run; the F glyph lights exactly 11 pixels."
    } else if round == 5 {
        "Hint: single-step 49 times; a run burst overshoots the lit>=15 window."
    } else if round == 6 {
        "Hint: run six times; the block wraps to exactly V0=54."
    } else {
        ""
    }

chal_left : Model -> U64
chal_left = |model|
    if model.chal_budget > model.chal_used { model.chal_budget - model.chal_used } else { 0 }

chal_danger : Model -> Bool
chal_danger = |model| model.chal_phase == 1 and chal_left(model) <= 30

chal_grade : Model -> Str
chal_grade = |model|
    if model.chal_result == "WIN" {
        if model.chal_cleared >= 6 { "S" } else if model.chal_cleared == 5 { "A" } else { "B" }
    } else if model.chal_result == "LOSE" {
        "F"
    } else {
        ""
    }

chal_target_met : Model -> Bool
chal_target_met = |model| {
    v0 = get_u8(model.v, 0).to_u64()
    lit = lit_pixels_count(model.fb)
    used = model.chal_used
    if model.chal_round == 1 {
        v0 == 10 and lit >= 14
    } else if model.chal_round == 2 {
        used >= 100 and v0 == 1 and lit >= 14
    } else if model.chal_round == 3 {
        used >= 150 and v0 >= 50 and lit >= 14
    } else if model.chal_round == 4 {
        v0 == 15 and lit >= 11
    } else if model.chal_round == 5 {
        used >= 40 and lit >= 15
    } else if model.chal_round == 6 {
        used >= 300 and v0 == 54 and lit >= 14
    } else {
        Bool.False
    }
}

chal_start : Model, U64, U64, U64 -> Model
chal_start = |model, run, lives, score| {
    target = chal_target_text(1)
    budget = chal_budget_for(1, run)
    armed = {
        ..model,
        chal_phase: 1,
        chal_round: 1,
        chal_score: score,
        chal_lives: lives,
        chal_streak: 0,
        chal_cleared: 0,
        chal_run: run,
        chal_used: 0,
        chal_budget: budget,
        chal_hint_used: Bool.False,
        chal_msg: "Challenge run ${run.to_str()} round 1/6: ${target} within ${budget.to_str()} steps.",
        chal_result: "",
    }
    load_demo(armed, chal_demo_for(1))
}

chal_start_fresh : Model -> Model
chal_start_fresh = |model|
    if model.chal_phase == 1 { model } else { chal_start(model, 1, 3, 0) }

chal_quit : Model -> Model
chal_quit = |model|
    if model.chal_phase == 0 { model } else { chal_clear(model) }

chal_blocked : Model -> Model
chal_blocked = |model| {
    ..model,
    chal_msg: "Blocked: demo/load/reset are locked mid-challenge; quit or finish the run first.",
}

chal_hint : Model -> Model
chal_hint = |model|
    if model.chal_phase != 1 {
        model
    } else if model.chal_hint_used {
        { ..model, chal_msg: "Hint already used this round." }
    } else {
        score = if model.chal_score >= 25 { model.chal_score - 25 } else { 0 }
        { ..model, chal_score: score, chal_hint_used: Bool.True, chal_msg: chal_hint_text(model.chal_round) }
    }

chal_over : Model, Str -> Model
chal_over = |model, reason| {
    result = if model.chal_cleared >= 4 and model.chal_lives > 0 { "WIN" } else { "LOSE" }
    graded = { ..model, chal_phase: 2, chal_result: result }
    grade = chal_grade(graded)
    {
        ..graded,
        chal_msg: "${reason} ${result} grade ${grade}: cleared ${model.chal_cleared.to_str()}/6, score ${model.chal_score.to_str()}. next banks a harder run; quit exits.",
    }
}

chal_load_round : Model -> Model
chal_load_round = |model| load_demo(model, chal_demo_for(model.chal_round))

chal_clear_round : Model -> Model
chal_clear_round = |model| {
    gained = (100 * model.chal_round + chal_left(model) + model.chal_streak * 25) * model.chal_run
    scored = {
        ..model,
        chal_score: model.chal_score + gained,
        chal_cleared: model.chal_cleared + 1,
        chal_streak: model.chal_streak + 1,
    }
    if model.chal_round >= 6 {
        chal_over(scored, "Final round cleared for ${gained.to_str()} points.")
    } else {
        next_round = model.chal_round + 1
        target = chal_target_text(next_round)
        budget = chal_budget_for(next_round, model.chal_run)
        chal_load_round({
            ..scored,
            chal_round: next_round,
            chal_used: 0,
            chal_budget: budget,
            chal_hint_used: Bool.False,
            chal_msg: "Cleared round ${model.chal_round.to_str()} for ${gained.to_str()} points. Round ${next_round.to_str()}/6: ${target} within ${budget.to_str()} steps.",
        })
    }
}

chal_fail_retry : Model, Str -> Model
chal_fail_retry = |model, reason| {
    lives = if model.chal_lives > 0 { model.chal_lives - 1 } else { 0 }
    hurt = { ..model, chal_lives: lives, chal_streak: 0 }
    if lives == 0 {
        chal_over(hurt, "${reason} No lives left.")
    } else {
        target = chal_target_text(model.chal_round)
        chal_load_round({
            ..hurt,
            chal_used: 0,
            chal_msg: "${reason} Life lost, ${lives.to_str()} left; retry round ${model.chal_round.to_str()}/6: ${target} within ${model.chal_budget.to_str()} steps.",
        })
    }
}

chal_skip : Model -> Model
chal_skip = |model| {
    lives = if model.chal_lives > 0 { model.chal_lives - 1 } else { 0 }
    hurt = { ..model, chal_lives: lives, chal_streak: 0 }
    if lives == 0 {
        chal_over(hurt, "Skipped round ${model.chal_round.to_str()} for the last life.")
    } else if model.chal_round >= 6 {
        chal_over(hurt, "Skipped the final round for a life.")
    } else {
        next_round = model.chal_round + 1
        target = chal_target_text(next_round)
        budget = chal_budget_for(next_round, model.chal_run)
        chal_load_round({
            ..hurt,
            chal_round: next_round,
            chal_used: 0,
            chal_budget: budget,
            chal_hint_used: Bool.False,
            chal_msg: "Skipped round ${model.chal_round.to_str()} for a life, ${lives.to_str()} left. Round ${next_round.to_str()}/6: ${target} within ${budget.to_str()} steps.",
        })
    }
}

# next: idle cycles cartridges, mid-challenge skips for a life, and after
# the run is over it banks the score into a harder run (2 lives, budgets
# shrunk by 30, scoring multiplied by the new run number).
chal_next : Model -> Model
chal_next = |model|
    if model.chal_phase == 1 {
        chal_skip(model)
    } else if model.chal_phase == 2 {
        run = model.chal_run + 1
        banked = chal_start(model, run, 2, model.chal_score)
        target = chal_target_text(1)
        budget = chal_budget_for(1, run)
        {
            ..banked,
            chal_msg: "Banked ${model.chal_score.to_str()} points into harder run ${run.to_str()}: 2 lives, budgets shrunk. Round 1/6: ${target} within ${budget.to_str()} steps.",
        }
    } else {
        load_demo(model, model.demo % 3 + 1)
    }

chal_check : Model, Bool -> Model
chal_check = |model, is_answer|
    if model.chal_phase != 1 {
        model
    } else if model.halted {
        chal_fail_retry(model, "VM halted (${model.error}).")
    } else if model.chal_used > model.chal_budget {
        chal_fail_retry(model, "Timeout: budget exceeded.")
    } else if chal_target_met(model) {
        chal_clear_round(model)
    } else if model.chal_used >= model.chal_budget {
        chal_fail_retry(model, "Timeout: budget spent.")
    } else if is_answer {
        target = chal_target_text(model.chal_round)
        left = chal_left(model)
        { ..model, chal_msg: "Not yet: ${target}; ${left.to_str()} steps left." }
    } else if chal_danger(model) {
        left = chal_left(model)
        target = chal_target_text(model.chal_round)
        { ..model, chal_msg: "DANGER: ${left.to_str()} steps left. ${target}." }
    } else {
        model
    }

# Boundary check after step / run / JSON Step: charge the cycles actually
# executed against the round budget, then judge the target.
chal_after : Model, U64 -> Model
chal_after = |model, cycles_before|
    if model.chal_phase != 1 {
        model
    } else {
        spent = if model.cycles > cycles_before { model.cycles - cycles_before } else { 0 }
        chal_check({ ..model, chal_used: model.chal_used + spent }, Bool.False)
    }

chal_answer : Model -> Model
chal_answer = |model| chal_check(model, Bool.True)

apply_text : Model, Str -> Model
apply_text = |model, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "help" or trimmed == "?" {
        model
    } else if trimmed == "challenge" {
        chal_start_fresh(model)
    } else if trimmed == "challenge off" or trimmed == "quit" {
        chal_quit(model)
    } else if trimmed == "answer" {
        chal_answer(model)
    } else if trimmed == "hint" {
        chal_hint(model)
    } else if trimmed == "step" {
        chal_after(step_one(model), model.cycles)
    } else if trimmed == "run" {
        # One arcade frame burst: 60 instructions and one 60 Hz tick.
        chal_after(tick_timers(step_n(model, 60), 1), model.cycles)
    } else if trimmed == "demo" {
        if model.chal_phase == 1 { chal_blocked(model) } else { load_demo(chal_clear(model), 1) }
    } else if trimmed == "demo 1" or trimmed == "demo 2" or trimmed == "demo 3" {
        if model.chal_phase == 1 {
            chal_blocked(model)
        } else {
            load_demo(chal_clear(model), if trimmed == "demo 1" { 1 } else if trimmed == "demo 2" { 2 } else { 3 })
        }
    } else if trimmed == "next" {
        chal_next(model)
    } else if Str.starts_with(trimmed, "key ") and List.len(Str.to_utf8(trimmed)) == 5 {
        match hex_val(get_u8(Str.to_utf8(trimmed), 4)) {
            Ok(k) => { ..model, keys: set_u8(model.keys, k.to_u64(), 1) }
            Err(_) => model
        }
    } else if Str.starts_with(trimmed, "keyup ") and List.len(Str.to_utf8(trimmed)) == 7 {
        match hex_val(get_u8(Str.to_utf8(trimmed), 6)) {
            Ok(k) => { ..model, keys: set_u8(model.keys, k.to_u64(), 0) }
            Err(_) => model
        }
    } else if trimmed == "tick" {
        tick_timers(model, 1)
    } else if trimmed == "reset" {
        if model.chal_phase == 1 { chal_blocked(model) } else { init(model.rng) }
    } else if trimmed == "load" {
        if model.chal_phase == 1 { chal_blocked(model) } else { load_hex_rom(model, "") }
    } else if Str.starts_with(trimmed, "load ") {
        if model.chal_phase == 1 {
            chal_blocked(model)
        } else {
            hex_bytes = List.drop_first(Str.to_utf8(trimmed), 5)
            load_hex_rom(model, bytes_to_str(hex_bytes))
        }
    } else {
        model
    }
}

# Timer ticks are explicit so world, web and stdio replay have the same clock.
tick_timers : Model, U64 -> Model
tick_timers = |model, elapsed|
    { ..model, dt: countdown(model.dt, elapsed), st: countdown(model.st, elapsed) }

countdown : U8, U64 -> U8
countdown = |remaining, elapsed|
    if elapsed >= remaining.to_u64() { 0 } else { remaining - elapsed.to_u8_wrap() }

load_hex_rom : Model, Str -> Model
load_hex_rom = |model, text|
    match decode_rom_hex(text) {
        Err(InvalidHex) => { ..model, error: "invalid_rom_hex" }
        Err(TooLarge) => { ..model, error: "rom_too_large" }
        Ok(rom) => {
            base = init(model.rng)
            { ..base, mem: write_bytes(base.mem, rom_base, rom) }
        }
    }

# Interactive imports must not discard or truncate mistyped bytes.
# Keep the historical snapshot decoder separate.
decode_rom_hex : Str -> Try(List(U8), [InvalidHex, TooLarge])
decode_rom_hex = |text| {
    result = List.fold(Str.to_utf8(text), Ok({ bytes: [], waiting: Bool.False, hi: 0.U8 }), |state, byte|
        match state {
            Err(err) => Err(err)
            Ok(acc) =>
                if byte == 32 or byte == 9 or byte == 10 or byte == 13 {
                    Ok(acc)
                } else match hex_val(byte) {
                    Err(_) => Err(InvalidHex)
                    Ok(nib) =>
                        if !acc.waiting {
                            Ok({ ..acc, waiting: Bool.True, hi: nib })
                        } else if List.len(acc.bytes) >= mem_size - rom_base {
                            Err(TooLarge)
                        } else {
                            Ok({ bytes: List.append(acc.bytes, acc.hi * 16 + nib), waiting: Bool.False, hi: 0.U8 })
                        }
                }
        })
    match result {
        Err(err) => Err(err)
        Ok(acc) =>
            if acc.waiting or List.is_empty(acc.bytes) { Err(InvalidHex) } else { Ok(acc.bytes) }
    }
}

step_n : Model, U64 -> Model
step_n = |model, remaining|
    if remaining == 0 or model.halted {
        model
    } else {
        step_n(step_one(model), remaining - 1)
    }

halt_with : Model, Str -> Model
halt_with = |model, err| { ..model, halted: Bool.True, error: err }

step_one : Model -> Model
step_one = |model|
    if model.halted {
        model
    } else if model.pc + 1 >= mem_size {
        halt_with(model, "pc_out_of_bounds")
    } else {
        hi = get_u8(model.mem, model.pc).to_u64()
        lo = get_u8(model.mem, model.pc + 1).to_u64()
        opcode = hi * 256 + lo
        next_pc = model.pc + 2
        m = { ..model, pc: next_pc, cycles: model.cycles + 1 }
        exec_opcode(m, opcode)
    }

exec_opcode : Model, U64 -> Model
exec_opcode = |m, op| {
    top = op / 4096
    nnn = op % 4096
    nn = op % 256
    x = (op / 256) % 16
    y = (op / 16) % 16
    n = op % 16
    vx = get_u8(m.v, x).to_u64()
    vy = get_u8(m.v, y).to_u64()

    if op == 0x00E0 {
        # CLS
        { ..m, fb: List.repeat(0, fb_len) }
    } else if op == 0x00EE {
        # RET
        match List.last(m.stack) {
            Ok(ret_pc) => { ..m, pc: ret_pc, stack: List.drop_last(m.stack, 1) }
            Err(_) => halt_with(m, "stack_underflow")
        }
    } else if top == 0x1 {
        # 1NNN: JP addr
        { ..m, pc: nnn }
    } else if top == 0x2 {
        # 2NNN: CALL addr
        if List.len(m.stack) >= max_stack {
            halt_with(m, "stack_overflow")
        } else {
            { ..m, stack: List.append(m.stack, m.pc), pc: nnn }
        }
    } else if top == 0x3 {
        # 3XNN: SE Vx, byte
        if vx == nn { { ..m, pc: m.pc + 2 } } else { m }
    } else if top == 0x4 {
        # 4XNN: SNE Vx, byte
        if vx != nn { { ..m, pc: m.pc + 2 } } else { m }
    } else if top == 0x5 {
        if n == 0 {
            if vx == vy { { ..m, pc: m.pc + 2 } } else { m }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if top == 0x6 {
        # 6XNN: LD Vx, byte
        { ..m, v: set_u8(m.v, x, nn.to_u8_wrap()) }
    } else if top == 0x7 {
        # 7XNN: ADD Vx, byte (wrapping)
        sum = (vx + nn) % 256
        { ..m, v: set_u8(m.v, x, sum.to_u8_wrap()) }
    } else if top == 0x8 {
        exec_alu(m, x, vx, vy, n)
    } else if top == 0x9 {
        if n == 0 {
            if vx != vy { { ..m, pc: m.pc + 2 } } else { m }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if top == 0xA {
        # ANNN: LD I, addr
        { ..m, i: nnn }
    } else if top == 0xB {
        # BNNN: JP V0, addr
        v0 = get_u8(m.v, 0).to_u64()
        { ..m, pc: (nnn + v0) % mem_size }
    } else if top == 0xC {
        # CXNN: RND Vx, byte
        r = Rng.step(m.rng)
        val = U64.bitwise_and(r % 256, nn).to_u8_wrap()
        { ..m, rng: r, v: set_u8(m.v, x, val) }
    } else if top == 0xD {
        # DXYN: DRW Vx, Vy, nibble
        draw_sprite(m, vx, vy, n)
    } else if top == 0xE {
        key_idx = vx % 16
        pressed = get_u8(m.keys, key_idx) != 0
        if nn == 0x9E {
            if pressed { { ..m, pc: m.pc + 2 } } else { m }
        } else if nn == 0xA1 {
            if !pressed { { ..m, pc: m.pc + 2 } } else { m }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if top == 0xF {
        exec_misc(m, x, vx, nn)
    } else {
        halt_with(m, "invalid_opcode")
    }
}

exec_alu : Model, U64, U64, U64, U64 -> Model
exec_alu = |m, x, vx, vy, n|
    if n == 0x0 {
        { ..m, v: set_u8(m.v, x, vy.to_u8_wrap()) }
    } else if n == 0x1 {
        { ..m, v: set_u8(m.v, x, U64.bitwise_or(vx, vy).to_u8_wrap()) }
    } else if n == 0x2 {
        { ..m, v: set_u8(m.v, x, U64.bitwise_and(vx, vy).to_u8_wrap()) }
    } else if n == 0x3 {
        { ..m, v: set_u8(m.v, x, U64.bitwise_xor(vx, vy).to_u8_wrap()) }
    } else if n == 0x4 {
        sum = vx + vy
        carry = if sum > 255 { 1 } else { 0 }
        v1 = set_u8(m.v, x, (sum % 256).to_u8_wrap())
        { ..m, v: set_u8(v1, 15, carry) }
    } else if n == 0x5 {
        not_borrow = if vx >= vy { 1 } else { 0 }
        diff = (vx + 256 - vy) % 256
        v1 = set_u8(m.v, x, diff.to_u8_wrap())
        { ..m, v: set_u8(v1, 15, not_borrow) }
    } else if n == 0x6 {
        lsb = (vx % 2).to_u8_wrap()
        v1 = set_u8(m.v, x, (vx / 2).to_u8_wrap())
        { ..m, v: set_u8(v1, 15, lsb) }
    } else if n == 0x7 {
        not_borrow = if vy >= vx { 1 } else { 0 }
        diff = (vy + 256 - vx) % 256
        v1 = set_u8(m.v, x, diff.to_u8_wrap())
        { ..m, v: set_u8(v1, 15, not_borrow) }
    } else if n == 0xE {
        msb = ((vx / 128) % 2).to_u8_wrap()
        v1 = set_u8(m.v, x, ((vx * 2) % 256).to_u8_wrap())
        { ..m, v: set_u8(v1, 15, msb) }
    } else {
        halt_with(m, "invalid_opcode")
    }

exec_misc : Model, U64, U64, U64 -> Model
exec_misc = |m, x, vx, nn|
    if nn == 0x07 {
        { ..m, v: set_u8(m.v, x, m.dt) }
    } else if nn == 0x0A {
        match first_pressed_key(m.keys) {
            Ok(k) => { ..m, v: set_u8(m.v, x, k.to_u8_wrap()) }
            Err(_) => { ..m, pc: m.pc - 2 }
        }
    } else if nn == 0x15 {
        { ..m, dt: vx.to_u8_wrap() }
    } else if nn == 0x18 {
        { ..m, st: vx.to_u8_wrap() }
    } else if nn == 0x1E {
        { ..m, i: (m.i + vx) % mem_size }
    } else if nn == 0x29 {
        { ..m, i: font_base + (vx % 16) * 5 }
    } else if nn == 0x33 {
        h = (vx / 100).to_u8_wrap()
        t = ((vx / 10) % 10).to_u8_wrap()
        o = (vx % 10).to_u8_wrap()
        m1 = set_u8(m.mem, m.i % mem_size, h)
        m2 = set_u8(m1, (m.i + 1) % mem_size, t)
        m3 = set_u8(m2, (m.i + 2) % mem_size, o)
        { ..m, mem: m3 }
    } else if nn == 0x55 {
        next_mem = List.fold(range(0, x + 1), m.mem, |acc, idx|
            set_u8(acc, (m.i + idx) % mem_size, get_u8(m.v, idx)))
        { ..m, mem: next_mem }
    } else if nn == 0x65 {
        next_v = List.fold(range(0, x + 1), m.v, |acc, idx|
            set_u8(acc, idx, get_u8(m.mem, (m.i + idx) % mem_size)))
        { ..m, v: next_v }
    } else {
        halt_with(m, "invalid_opcode")
    }

draw_sprite : Model, U64, U64, U64 -> Model
draw_sprite = |m, vx, vy, height| {
    x0 = vx % fb_w
    y0 = vy % fb_h
    drawn = List.fold(
        range(0, height),
        { fb: m.fb, collision: 0 },
        |acc, row| {
            sprite = get_u8(m.mem, (m.i + row) % mem_size).to_u64()
            py = (y0 + row) % fb_h
            List.fold(
                [0, 1, 2, 3, 4, 5, 6, 7],
                acc,
                |inner, bit| {
                    mask = pow2(7 - bit)
                    if U64.bitwise_and(sprite, mask) != 0 {
                        px = (x0 + bit) % fb_w
                        idx = py * fb_w + px
                        old = get_u8(inner.fb, idx)
                        next_pix = if old == 1 { 0 } else { 1 }
                        coll = if old == 1 { 1 } else { inner.collision }
                        { fb: set_u8(inner.fb, idx, next_pix), collision: coll }
                    } else {
                        inner
                    }
                },
            )
        },
    )
    { ..m, fb: drawn.fb, v: set_u8(m.v, 15, drawn.collision) }
}

pow2 : U64 -> U64
pow2 = |k|
    match k {
        0 => 1
        1 => 2
        2 => 4
        3 => 8
        4 => 16
        5 => 32
        6 => 64
        _ => 128
    }

first_pressed_key : List(U8) -> Try(U64, {})
first_pressed_key = |keys|
    List.fold_with_index(keys, Err({}), |acc, state, idx|
        match acc {
            Ok(_) => acc
            Err(_) => if state != 0 { Ok(idx) } else { Err({}) }
        })

# --- rendering (exact 64x32 Screen JSON v1) --------------------------------

lit_style : { fg : U8, bg : U8, bold : Bool }
lit_style = { fg: 46, bg: 0, bold: Bool.True }

dark_style : { fg : U8, bg : U8, bold : Bool }
dark_style = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| {
    rows = List.map(range(0, fb_h), |y| fb_row_pieces(model.fb, y))
    Screen.render_rows_json(fb_w, fb_h, rows)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

fb_row_pieces : List(U8), U64 -> List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } })
fb_row_pieces = |fb, y| {
    slice = List.sublist(fb, { start: y * fb_w, len: fb_w })
    start = { runs: [], cur: [], cur_lit: Bool.False }
    done = List.fold(slice, start, |acc, pix| {
        is_lit = pix != 0
        ch = if is_lit { 35 } else { 32 } # '#' or ' '
        if List.is_empty(acc.cur) or acc.cur_lit == is_lit {
            { runs: acc.runs, cur: List.append(acc.cur, ch), cur_lit: is_lit }
        } else {
            st = if acc.cur_lit { lit_style } else { dark_style }
            { runs: List.append(acc.runs, { text: bytes_to_str(acc.cur), style: st }), cur: [ch], cur_lit: is_lit }
        }
    })
    if List.is_empty(done.cur) {
        done.runs
    } else {
        st = if done.cur_lit { lit_style } else { dark_style }
        List.append(done.runs, { text: bytes_to_str(done.cur), style: st })
    }
}

# --- records, wants, snapshot ----------------------------------------------

lit_pixels_count : List(U8) -> U64
lit_pixels_count = |fb| List.count_if(fb, |p| p != 0)

records : Model -> Str
records = |model| {
    lit = lit_pixels_count(model.fb)
    err_json = if model.error == "" { RocJson.Null } else { RocJson.String(model.error) }
    outcome =
        if model.chal_phase == 1 {
            "challenge_playing"
        } else if model.chal_phase == 2 and model.chal_result == "WIN" {
            "challenge_win"
        } else if model.chal_phase == 2 {
            "challenge_lose"
        } else if model.halted and model.error != "" {
            "halted_${model.error}"
        } else if model.halted {
            "halted"
        } else {
            "running"
        }
    chal_phase_name =
        if model.chal_phase == 1 { "playing" } else if model.chal_phase == 2 { "over" } else { "idle" }
    chal_score_shown = if model.chal_phase == 0 { model.cycles } else { model.chal_score }
    chal_target_shown = if model.chal_phase == 0 { "" } else { chal_target_text(model.chal_round) }
    chal_hint_shown = if model.chal_hint_used { chal_hint_text(model.chal_round) } else { "" }
    encode_or_crash(
        RocJson.Object([
            { key: "halted", value: RocJson.Bool(model.halted) },
            { key: "error", value: err_json },
            { key: "v", value: RocJson.Array(List.map(model.v, |reg| RocJson.Number(reg.to_str()))) },
            { key: "i", value: RocJson.Number(model.i.to_str()) },
            { key: "pc", value: RocJson.Number(model.pc.to_str()) },
            { key: "sp", value: RocJson.Number(List.len(model.stack).to_str()) },
            { key: "dt", value: RocJson.Number(model.dt.to_str()) },
            { key: "st", value: RocJson.Number(model.st.to_str()) },
            { key: "lit_pixels", value: RocJson.Number(lit.to_str()) },
            { key: "cycles", value: RocJson.Number(model.cycles.to_str()) },
            { key: "demo", value: RocJson.Number(model.demo.to_str()) },
            { key: "demo_name", value: RocJson.String(demo_name(model.demo)) },
            { key: "arcade_score", value: RocJson.Number((lit * 10 + model.cycles).to_str()) },
            { key: "challenge_phase", value: RocJson.String(chal_phase_name) },
            { key: "challenge_round", value: RocJson.Number(model.chal_round.to_str()) },
            { key: "challenge_score", value: RocJson.Number(model.chal_score.to_str()) },
            { key: "challenge_lives", value: RocJson.Number(model.chal_lives.to_str()) },
            { key: "challenge_streak", value: RocJson.Number(model.chal_streak.to_str()) },
            { key: "challenge_cleared", value: RocJson.Number(model.chal_cleared.to_str()) },
            { key: "challenge_run", value: RocJson.Number(model.chal_run.to_str()) },
            { key: "challenge_used", value: RocJson.Number(model.chal_used.to_str()) },
            { key: "challenge_budget", value: RocJson.Number(model.chal_budget.to_str()) },
            { key: "challenge_left", value: RocJson.Number(chal_left(model).to_str()) },
            { key: "challenge_danger", value: RocJson.Bool(chal_danger(model)) },
            { key: "challenge_hint_used", value: RocJson.Bool(model.chal_hint_used) },
            { key: "challenge_target", value: RocJson.String(chal_target_shown) },
            { key: "challenge_hint", value: RocJson.String(chal_hint_shown) },
            { key: "challenge_msg", value: RocJson.String(model.chal_msg) },
            { key: "challenge_result", value: RocJson.String(model.chal_result) },
            { key: "challenge_grade", value: RocJson.String(chal_grade(model)) },
            { key: "goal", value: RocJson.String("challenge for the 6-round score-attack, or demo 1|2|3 / next, run frames, key <hex> on the keypad, load <hex> for your own ROM") },
            { key: "commands", value: RocJson.String("[Challenge challenge] [Answer answer] [Hint hint] [Quit quit] [Demo demo] [Next next] [Run run] [Step step] [Tick tick] [Reset reset] [Help help/?] key <0-f> keyup <0-f> challenge off") },
            { key: "help", value: RocJson.String(help_guide) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("chip8") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("vm")]) },
                    { key: "score", value: RocJson.Number(chal_score_shown.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String("CHIP-8 pc=${model.pc.to_str()} cycles=${model.cycles.to_str()} lit=${lit.to_str()} challenge=${chal_phase_name} round=${model.chal_round.to_str()} score=${model.chal_score.to_str()} lives=${model.chal_lives.to_str()}") },
                ]),
            },
        ]),
    )
}

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "v_ver", value: RocJson.Number("1") },
        { key: "mem", value: RocJson.String(encode_hex(trim_trailing_zeros(model.mem))) },
        { key: "v", value: RocJson.Array(List.map(model.v, |reg| RocJson.Number(reg.to_str()))) },
        { key: "i", value: RocJson.Number(model.i.to_str()) },
        { key: "pc", value: RocJson.Number(model.pc.to_str()) },
        { key: "stack", value: RocJson.Array(List.map(model.stack, |addr| RocJson.Number(addr.to_str()))) },
        { key: "dt", value: RocJson.Number(model.dt.to_str()) },
        { key: "st", value: RocJson.Number(model.st.to_str()) },
        { key: "keys", value: RocJson.String(encode_hex(model.keys)) },
        { key: "fb", value: RocJson.String(encode_hex(pack_fb(model.fb))) },
        { key: "cycles", value: RocJson.Number(model.cycles.to_str()) },
        { key: "halted", value: RocJson.Bool(model.halted) },
        { key: "error", value: RocJson.String(model.error) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "demo", value: RocJson.Number(model.demo.to_str()) },
    ]
    # chal_* keys appear only inside a challenge, so idle snapshots stay
    # byte-identical to the pre-challenge format.
    entries =
        if model.chal_phase == 0 {
            base
        } else {
            List.concat(base, [
                { key: "chal_phase", value: RocJson.Number(model.chal_phase.to_str()) },
                { key: "chal_round", value: RocJson.Number(model.chal_round.to_str()) },
                { key: "chal_score", value: RocJson.Number(model.chal_score.to_str()) },
                { key: "chal_lives", value: RocJson.Number(model.chal_lives.to_str()) },
                { key: "chal_streak", value: RocJson.Number(model.chal_streak.to_str()) },
                { key: "chal_cleared", value: RocJson.Number(model.chal_cleared.to_str()) },
                { key: "chal_run", value: RocJson.Number(model.chal_run.to_str()) },
                { key: "chal_used", value: RocJson.Number(model.chal_used.to_str()) },
                { key: "chal_budget", value: RocJson.Number(model.chal_budget.to_str()) },
                { key: "chal_hint_used", value: RocJson.Bool(model.chal_hint_used) },
                { key: "chal_msg", value: RocJson.String(model.chal_msg) },
                { key: "chal_result", value: RocJson.String(model.chal_result) },
            ])
        }
    encode_or_crash(RocJson.Object(entries))
}

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(doc) =>
            if u64_field(doc, "v_ver", 0) != 1 {
                init(0)
            } else {
                raw_mem = decode_hex(RocJson.get_string_or(doc, "mem", ""))
                padded_mem = pad_or_trim_u8(raw_mem, mem_size, 0)
                raw_v = List.map(RocJson.get_array_or(doc, "v", []), |item| (parse_u64(item, 0) % 256).to_u8_wrap())
                v_regs = pad_or_trim_u8(raw_v, 16, 0)
                raw_stack = List.take_first(
                    List.map(RocJson.get_array_or(doc, "stack", []), |item| parse_u64(item, rom_base) % mem_size),
                    max_stack,
                )
                raw_keys = pad_or_trim_u8(decode_hex(RocJson.get_string_or(doc, "keys", "")), 16, 0)
                raw_fb = unpack_fb(pad_or_trim_u8(decode_hex(RocJson.get_string_or(doc, "fb", "")), 256, 0))
                # Legacy snapshots carry no chal_* keys and restore idle.
                raw_chal_phase = u64_field(doc, "chal_phase", 0)
                raw_chal_round = u64_field(doc, "chal_round", 0)
                chal_phase =
                    if raw_chal_phase > 2 {
                        0
                    } else if raw_chal_phase == 1 and (raw_chal_round == 0 or raw_chal_round > 6) {
                        0
                    } else {
                        raw_chal_phase
                    }
                chal_round = if chal_phase == 0 { 0 } else { raw_chal_round }
                chal_score = if chal_phase == 0 { 0 } else { u64_field(doc, "chal_score", 0) }
                chal_lives = if chal_phase == 0 { 0 } else { u64_field(doc, "chal_lives", 0) }
                chal_streak = if chal_phase == 0 { 0 } else { u64_field(doc, "chal_streak", 0) }
                chal_cleared = if chal_phase == 0 { 0 } else { u64_field(doc, "chal_cleared", 0) }
                chal_run = if chal_phase == 0 { 0 } else { u64_field(doc, "chal_run", 0) }
                chal_used = if chal_phase == 0 { 0 } else { u64_field(doc, "chal_used", 0) }
                chal_budget = if chal_phase == 0 { 0 } else { u64_field(doc, "chal_budget", 0) }
                chal_hint_used = if chal_phase == 0 { Bool.False } else { RocJson.get_bool_or(doc, "chal_hint_used", Bool.False) }
                chal_msg = if chal_phase == 0 { "" } else { RocJson.get_string_or(doc, "chal_msg", "") }
                chal_result = if chal_phase == 0 { "" } else { RocJson.get_string_or(doc, "chal_result", "") }
                {
                    mem: padded_mem,
                    v: v_regs,
                    i: u64_field(doc, "i", 0) % mem_size,
                    pc: u64_field(doc, "pc", rom_base) % mem_size,
                    stack: raw_stack,
                    dt: (u64_field(doc, "dt", 0) % 256).to_u8_wrap(),
                    st: (u64_field(doc, "st", 0) % 256).to_u8_wrap(),
                    keys: raw_keys,
                    fb: raw_fb,
                    cycles: u64_field(doc, "cycles", 0),
                    halted: RocJson.get_bool_or(doc, "halted", Bool.False),
                    error: RocJson.get_string_or(doc, "error", ""),
                    rng: u64_field(doc, "rng", 2685821657736338717),
                    demo: u64_field(doc, "demo", 0) % 4,
                    chal_phase: chal_phase,
                    chal_round: chal_round,
                    chal_score: chal_score,
                    chal_lives: chal_lives,
                    chal_streak: chal_streak,
                    chal_cleared: chal_cleared,
                    chal_run: chal_run,
                    chal_used: chal_used,
                    chal_budget: chal_budget,
                    chal_hint_used: chal_hint_used,
                    chal_msg: chal_msg,
                    chal_result: chal_result,
                }
            }
    }

# --- hex & bitpack helpers -------------------------------------------------

trim_trailing_zeros : List(U8) -> List(U8)
trim_trailing_zeros = |bytes| {
    last_nz = List.fold_with_index(bytes, 0, |acc, b, idx| if b != 0 { idx + 1 } else { acc })
    List.take_first(bytes, last_nz)
}

pad_or_trim_u8 : List(U8), U64, U8 -> List(U8)
pad_or_trim_u8 = |items, target_len, fill| {
    n = List.len(items)
    if n >= target_len {
        List.take_first(items, target_len)
    } else {
        List.concat(items, List.repeat(fill, target_len - n))
    }
}

pack_fb : List(U8) -> List(U8)
pack_fb = |fb|
    List.map(range(0, 256), |byte_idx| {
        base = byte_idx * 8
        val : U64
        val = List.fold([0, 1, 2, 3, 4, 5, 6, 7], 0, |acc, bit|
            if get_u8(fb, base + bit) != 0 { acc + pow2(7 - bit) } else { acc })
        val.to_u8_wrap()
    })

unpack_fb : List(U8) -> List(U8)
unpack_fb = |packed|
    List.fold(packed, [], |acc, byte| {
        b = byte.to_u64()
        List.fold([0, 1, 2, 3, 4, 5, 6, 7], acc, |inner, bit|
            List.append(inner, if U64.bitwise_and(b, pow2(7 - bit)) != 0 { 1 } else { 0 }))
    })

hex_char : U8 -> U8
hex_char = |nibble| if nibble < 10 { 48 + nibble } else { 55 + nibble }

encode_hex : List(U8) -> Str
encode_hex = |bytes| {
    out = List.fold(bytes, [], |acc, b|
        List.append(List.append(acc, hex_char(b / 16)), hex_char(b % 16)))
    bytes_to_str(out)
}

hex_val : U8 -> Try(U8, {})
hex_val = |b|
    if b >= 48 and b <= 57 {
        Ok(b - 48)
    } else if b >= 65 and b <= 70 {
        Ok(b - 55)
    } else if b >= 97 and b <= 102 {
        Ok(b - 87)
    } else {
        Err({})
    }

decode_hex : Str -> List(U8)
decode_hex = |text| {
    nibbles = List.fold(Str.to_utf8(text), [], |acc, b|
        match hex_val(b) {
            Ok(v) => List.append(acc, v)
            Err(_) => acc
        })
    pair_nibbles(nibbles)
}

pair_nibbles : List(U8) -> List(U8)
pair_nibbles = |nibbles| {
    done = List.fold(nibbles, { out: [], has_hi: Bool.False, hi: 0 }, |acc, n|
        if acc.has_hi {
            { out: List.append(acc.out, acc.hi * 16 + n), has_hi: Bool.False, hi: 0 }
        } else {
            { out: acc.out, has_hi: Bool.True, hi: n }
        })
    done.out
}

# --- generic helpers -------------------------------------------------------

range : U64, U64 -> List(U64)
range = |start, end|
    if end <= start {
        []
    } else {
        List.map_with_index(List.repeat(0, end - start), |_, idx| start + idx)
    }

get_u8 : List(U8), U64 -> U8
get_u8 = |items, idx|
    match List.get(items, idx) {
        Ok(v) => v
        Err(_) => 0
    }

set_u8 : List(U8), U64, U8 -> List(U8)
set_u8 = |items, idx, val|
    match List.set(items, idx, val) {
        Ok(updated) => updated
        Err(_) => items
    }

write_bytes : List(U8), U64, List(U8) -> List(U8)
write_bytes = |mem, offset, data|
    List.fold_with_index(data, mem, |acc, byte, idx|
        if offset + idx < List.len(acc) {
            set_u8(acc, offset + idx, byte)
        } else {
            acc
        })

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes|
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }

encode_or_crash = |value|
    match RocJson.encode(value) {
        Ok(text) => text
        Err(_) => crash "chip8 attempted to encode an invalid JSON value"
    }

parse_u64 : RocJson, U64 -> U64
parse_u64 = |val, fallback|
    match RocJson.as_number(val) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(n) => n
                Err(_) => fallback
            }

        Err(_) => fallback
    }

u64_field : RocJson, Str, U64 -> U64
u64_field = |doc, key, fallback| parse_u64(RocJson.get_or_null(doc, key), fallback)

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    bytes_to_str(trimmed)
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}

# --- tests -----------------------------------------------------------------

# T1 sprite ROM oracle
c8_loaded = update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"00E0600570036102A20ED011120CF000\"}")
c8_ran = update(c8_loaded, 1, "{\"kind\":\"Step\",\"count\":6}")

expect c8_ran.halted == Bool.False and c8_ran.error == ""
expect get_u8(c8_ran.v, 0) == 8 and get_u8(c8_ran.v, 1) == 2
expect lit_pixels_count(c8_ran.fb) == 4 and c8_ran.cycles == 6
expect restore(snapshot(c8_ran)) == c8_ran
expect restore("<<<malformed>>>").halted == Bool.False

# T2 invalid opcode, stack overflow, stack underflow diagnostics
c8_bad = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"F0FF\"}"), 1, "{\"kind\":\"Step\",\"count\":1}")
c8_ovf = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"2200\"}"), 1, "{\"kind\":\"Step\",\"count\":20}")
c8_udf = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"00EE\"}"), 1, "{\"kind\":\"Step\",\"count\":1}")

expect c8_bad.halted == Bool.True and c8_bad.error == "invalid_opcode"
expect c8_ovf.halted == Bool.True and c8_ovf.error == "stack_overflow" and List.len(c8_ovf.stack) <= 16
expect c8_udf.halted == Bool.True and c8_udf.error == "stack_underflow"

expect {
    loaded = update(init(1), 1, "load 60 07")
    stepped = update(loaded, 1, "step")
    bad_json = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"60 GG 10\"}")
    odd_text = update(stepped, 1, "load 6")
    empty_text = update(stepped, 1, "load")
    capacity = mem_size - rom_base
    full = Str.join_with(List.repeat("00", capacity), "")
    unused = update(stepped, 1, "load ${full}00")
    reloaded = update(odd_text, 1, "{\"kind\":\"LoadHex\",\"hex\":\"60 03\"}")
    get_u8(stepped.v, 0) == 7
    and bad_json == { ..stepped, error: "invalid_rom_hex" }
    and odd_text == { ..stepped, error: "invalid_rom_hex" }
    and empty_text == { ..stepped, error: "invalid_rom_hex" }
    and unused == { ..stepped, error: "rom_too_large" }
    and decode_rom_hex(full) == Ok(List.repeat(0.U8, capacity))
    and reloaded.error == ""
    and reloaded.pc == rom_base
    and get_u8(update(reloaded, 1, "step").v, 0) == 3
}

expect {
    loaded = update(init(1), 1, "load 6003F0156001F018F107")
    armed = update(loaded, 1, "{\"kind\":\"Step\",\"count\":4}")
    unchanged = update(armed, 1, "{\"kind\":\"Tick\",\"count\":0}")
    ticked = update(unchanged, 1, "tick")
    resumed = restore(snapshot(ticked))
    read_delay = update(resumed, 1, "step")
    expired = update(read_delay, 1, "{\"kind\":\"Tick\",\"count\":300}")
    default_tick = update(armed, 1, "{\"kind\":\"Tick\"}")
    armed.dt == 3 and armed.st == 1
    and unchanged == armed
    and ticked == { ..armed, dt: 2, st: 0 }
    and default_tick == ticked
    and resumed == ticked
    and get_u8(read_delay.v, 1) == 2
    and expired == { ..read_delay, dt: 0, st: 0 }
}

# Arcade pass: built-in cartridges play end to end with text only.
expect {
    keypad = update(init(1), 1, "demo 1")
    pressed = update(update(keypad, 1, "key a"), 1, "run")
    counting = update(update(init(1), 1, "demo 2"), 1, "run")
    block = update(update(init(1), 1, "next"), 1, "run")
    cycled = update(update(block, 1, "next"), 1, "next")
    keypad.demo == 1 and pressed.halted == Bool.False
    and get_u8(pressed.v, 0) == 10 and lit_pixels_count(pressed.fb) > 0
    and counting.demo == 2 and counting.cycles == 60 and lit_pixels_count(counting.fb) > 0
    and block.demo == 1 and cycled.demo == 3
    and restore(snapshot(counting)) == counting
    and Str.contains(records(counting), "counting-digit")
    and update(counting, 1, "keyup a").keys == counting.keys
}

# Oracle: help, ?, and JSON Help are non-mutating (including while halted)
# and records exposes accurate guidance alongside the untouched 64x32 view.
expect {
    fresh = init(1)
    running = update(update(fresh, 1, "demo 2"), 1, "step")
    update(fresh, 1, "help") == fresh
    and update(fresh, 1, "?") == fresh
    and update(fresh, 1, "{\"kind\":\"Help\"}") == fresh
    and update(running, 1, "help") == running
    and update(running, 1, "?") == running
    and update(c8_bad, 1, "help") == c8_bad
    and snapshot(update(running, 1, "help")) == snapshot(running)
    and Str.contains(records(fresh), "[Help help/?]")
    and Str.contains(records(fresh), "Help (?/help):")
    and Str.contains(records(fresh), "load <hex>")
}

# Score-attack: full win playthrough across all six rounds. Targets are
# judged at run/step boundaries: key a + run, run x2, run x3, key f + run,
# 49 single steps (a run burst overshoots round 5), then run x6.
expect {
    start = update(init(1), 1, "challenge")
    r2 = update(update(start, 1, "key a"), 1, "run")
    r3 = update(update(r2, 1, "run"), 1, "run")
    r4 = update(update(update(r3, 1, "run"), 1, "run"), 1, "run")
    r5 = update(update(r4, 1, "key f"), 1, "run")
    r6 = List.fold(List.repeat(0, 49), r5, |acc, _| update(acc, 1, "step"))
    done = update(update(update(update(update(update(r6, 1, "run"), 1, "run"), 1, "run"), 1, "run"), 1, "run"), 1, "run")
    start.chal_phase == 1 and start.chal_round == 1 and start.demo == 1
    and start.chal_lives == 3 and start.chal_budget == 180 and start.chal_run == 1
    and r2.chal_round == 2 and r2.demo == 2 and r2.chal_score == 220 and r2.chal_used == 0
    and r3.chal_round == 3 and r3.demo == 3 and r3.chal_score == 505
    and r4.chal_round == 4 and r4.demo == 1 and r4.chal_score == 915 and r4.chal_budget == 120
    and r5.chal_round == 5 and r5.demo == 2 and r5.chal_score == 1450 and r5.chal_budget == 90
    and r6.chal_round == 6 and r6.demo == 3 and r6.chal_score == 2091 and r6.chal_budget == 420
    and done.chal_phase == 2 and done.chal_result == "WIN" and chal_grade(done) == "S"
    and done.chal_cleared == 6 and done.chal_lives == 3 and done.chal_score == 2876
    and Str.contains(records(done), "[Challenge challenge]")
    and Str.contains(records(done), "challenge_result")
    and Str.contains(snapshot(done), "chal_phase")
    and restore(snapshot(done)) == done
}

# Score-attack: lose by timeout. Waiting on the keypad burns the budget;
# DANGER at 30 steps left, overshooting the budget costs a life and
# retries the round, and spending the budget exactly does the same.
expect {
    start = update(init(1), 1, "challenge")
    danger = List.fold(List.repeat(0, 30), update(update(start, 1, "run"), 1, "run"), |acc, _| update(acc, 1, "step"))
    retry = update(danger, 1, "run")
    retry2 = update(update(update(retry, 1, "run"), 1, "run"), 1, "run")
    done = update(update(update(retry2, 1, "run"), 1, "run"), 1, "run")
    danger.chal_used == 150 and chal_left(danger) == 30 and chal_danger(danger)
    and Str.contains(records(danger), "DANGER")
    and Str.contains(records(danger), "challenge_danger")
    and retry.chal_phase == 1 and retry.chal_round == 1 and retry.demo == 1
    and retry.chal_lives == 2 and retry.chal_used == 0 and retry.chal_streak == 0
    and retry2.chal_lives == 1 and retry2.chal_round == 1 and retry2.chal_used == 0
    and done.chal_phase == 2 and done.chal_result == "LOSE" and chal_grade(done) == "F"
    and done.chal_lives == 0 and done.chal_cleared == 0 and done.chal_score == 0
    and Str.contains(records(done), "LOSE")
    and restore(snapshot(done)) == done
}

# Score-attack: hint costs 25 once per round, demo/load/reset are blocked
# mid-challenge, next skips for a life and banks a harder run after the
# run is over, quit exits, and legacy idle snapshots carry no chal_* keys.
expect {
    start = update(init(1), 1, "challenge")
    not_yet = update(start, 1, "answer")
    r2 = update(update(start, 1, "key a"), 1, "run")
    hinted = update(r2, 1, "hint")
    hinted_again = update(hinted, 1, "hint")
    blocked_demo = update(hinted_again, 1, "demo 3")
    blocked_load = update(hinted_again, 1, "load 6001")
    blocked_reset = update(hinted_again, 1, "reset")
    blocked_json_load = update(hinted_again, 1, "{\"kind\":\"LoadHex\",\"hex\":\"6001\"}")
    blocked_json_reset = update(hinted_again, 1, "{\"kind\":\"Reset\"}")
    skip1 = update(hinted_again, 1, "next")
    skip2 = update(skip1, 1, "next")
    over = update(skip2, 1, "next")
    banked = update(over, 1, "next")
    banked_r2 = update(update(banked, 1, "key a"), 1, "{\"kind\":\"Step\",\"count\":60}")
    quit = update(banked_r2, 1, "challenge off")
    idle_run = update(update(init(1), 1, "demo 2"), 1, "run")
    not_yet.chal_round == 1 and Str.contains(not_yet.chal_msg, "Not yet")
    and r2.chal_score == 220
    and hinted.chal_score == 195 and hinted.chal_hint_used
    and Str.contains(hinted.chal_msg, "run twice")
    and hinted_again.chal_score == 195
    and blocked_demo.demo == 2 and blocked_demo.chal_round == 2
    and Str.contains(blocked_demo.chal_msg, "Blocked")
    and blocked_load.chal_round == 2 and blocked_load.chal_score == 195
    and blocked_reset.chal_round == 2 and blocked_reset.demo == 2
    and blocked_json_load.chal_round == 2 and blocked_json_reset.chal_round == 2
    and skip1.chal_round == 3 and skip1.demo == 3 and skip1.chal_lives == 2
    and skip1.chal_streak == 0 and skip1.chal_cleared == 1 and skip1.chal_score == 195
    and skip2.chal_round == 4 and skip2.chal_lives == 1
    and over.chal_phase == 2 and over.chal_result == "LOSE" and over.chal_lives == 0
    and banked.chal_phase == 1 and banked.chal_run == 2 and banked.chal_lives == 2
    and banked.chal_round == 1 and banked.demo == 1 and banked.chal_budget == 150
    and banked.chal_score == 195 and banked.chal_cleared == 0
    and Str.contains(banked.chal_msg, "Banked")
    and Str.contains(snapshot(banked), "chal_phase")
    and restore(snapshot(banked)) == banked
    and banked_r2.chal_round == 2 and banked_r2.chal_score == 575 and banked_r2.chal_budget == 150
    and quit.chal_phase == 0 and !Str.contains(snapshot(quit), "chal_")
    and update(quit, 1, "quit") == quit
    and idle_run.chal_phase == 0 and !Str.contains(snapshot(idle_run), "chal_")
    and restore(snapshot(idle_run)) == idle_run
}
