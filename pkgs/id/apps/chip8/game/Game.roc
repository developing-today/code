import lib.RocText
import lib.RocJson
import lib.Screen
import rng.Rng

# CHIP-8 / Super-CHIP / XO-CHIP Bytecode VM & Debugger (pure Roc, zero floats, zero traps).
#
# - Immutable explicit profiles in one VM (no silent fallback between profiles):
#   - "chip8" (base): 4096-byte RAM, 64x32 1-plane display, 34 base opcodes & quirks
#   - "superchip" (SCHIP 1.1): 4096-byte RAM, 64x32 / 128x64 1-plane, big hex font, RPL[0..7], clip draw
#   - "xochip" (XO-CHIP): 65536-byte RAM, 64x32 / 128x64 2-plane, F000 NNNN, 5XY2/5XY3, 00DN, audio pattern/pitch, RPL[0..15], wrap draw
# - Standard 5-byte hex fontset at 0x050..0x09F; 10-byte 8x10 fontset at 0x0A0..0x13F (superchip/xochip)
# - SCHIP 1.1 collision/scroll convention: DXYN/DXY0 set VF=1 on any pixel collision; 00CN/00FB/00FC scroll in active fb_w x fb_h grid
# - 16 x 8-bit registers V0..VF, index register I, PC starting at 0x200
# - 16-entry call stack with clean overflow/underflow halt diagnostics
# - JSON commands: LoadHex, Step, Tick, RunFrame, KeyDown, KeyUp, Pause, Resume, Reset, Restart, Eject, Help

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
    cart_id : Str,
    cart_digest : Str,
    cart_profile : Str,
    cart_rom : List(U8),
    cart_seed : U64,
    running : Bool,
    tickrate : U64,
    hires : Bool,
    fb2 : List(U8),
    planes : U8,
    rpl : List(U8),
    audio_pattern : List(U8),
    pitch : U8,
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

    restore_into : Model, Str -> Model
    restore_into = restore_into_impl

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
help_guide = "Help (?/help): demo [1|2|3] load built-in ROM | next cycle demo | run (60 steps + 1 tick) | runframe (bounded tickrate) | step (1 instr) | tick (timers) | pause/stop | resume/play | key <0-f> / keyup <0-f> | load <hex> | reset/restart (same ROM) | eject | challenge (score attack), answer, hint, next, quit | JSON: LoadHex, Step, Tick, RunFrame, KeyDown, KeyUp, Pause, Resume, Reset, Restart, Eject, Help, Challenge, Answer, Hint, Next, Quit"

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

xochip_mem_size : U64
xochip_mem_size = 65536

hires_w : U64
hires_w = 128

hires_h : U64
hires_h = 64

hires_len : U64
hires_len = 8192

bigfont_base : U64
bigfont_base = 160 # 0x0A0..0x13F (16 * 10 = 160 bytes)

rpl_len : U64
rpl_len = 16

audio_pattern_len : U64
audio_pattern_len = 16

default_pitch : U8
default_pitch = 64

default_tickrate : U64
default_tickrate = 10

max_tickrate : U64
max_tickrate = 1000

max_step_burst : U64
max_step_burst = 10000

max_tick_burst : U64
max_tick_burst = 600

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

# Original 8x10 hex fontset (digits 0-F, 10 bytes each = 160 bytes) for superchip/xochip FX30.
bigfontset : List(U8)
bigfontset = [
    0x3C, 0x7E, 0xE7, 0xC3, 0xC3, 0xC3, 0xC3, 0xE7, 0x7E, 0x3C, # 0
    0x18, 0x38, 0x78, 0x18, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x7E, # 1
    0x3C, 0x7E, 0xC3, 0x03, 0x0E, 0x1C, 0x38, 0x70, 0xFF, 0xFF, # 2
    0x7E, 0xFF, 0x03, 0x03, 0x3E, 0x3E, 0x03, 0x03, 0xFF, 0x7E, # 3
    0x06, 0x0E, 0x1E, 0x36, 0x66, 0xC6, 0xFF, 0xFF, 0x06, 0x06, # 4
    0xFF, 0xFF, 0xC0, 0xC0, 0xFE, 0x03, 0x03, 0xC3, 0x7E, 0x3C, # 5
    0x3C, 0x7E, 0xC0, 0xC0, 0xFE, 0xFF, 0xC3, 0xC3, 0x7E, 0x3C, # 6
    0xFF, 0xFF, 0x03, 0x06, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x30, # 7
    0x3C, 0x7E, 0xC3, 0xC3, 0x7E, 0x7E, 0xC3, 0xC3, 0x7E, 0x3C, # 8
    0x3C, 0x7E, 0xC3, 0xC3, 0x7F, 0x3F, 0x03, 0x03, 0x7E, 0x3C, # 9
    0x18, 0x3C, 0x66, 0xC3, 0xC3, 0xFF, 0xFF, 0xC3, 0xC3, 0xC3, # A
    0xFC, 0xFE, 0xC3, 0xC3, 0xFE, 0xFE, 0xC3, 0xC3, 0xFE, 0xFC, # B
    0x3C, 0x7E, 0xC3, 0xC0, 0xC0, 0xC0, 0xC0, 0xC3, 0x7E, 0x3C, # C
    0xFC, 0xFE, 0xC7, 0xC3, 0xC3, 0xC3, 0xC3, 0xC7, 0xFE, 0xFC, # D
    0xFF, 0xFF, 0xC0, 0xC0, 0xFC, 0xFC, 0xC0, 0xC0, 0xFF, 0xFF, # E
    0xFF, 0xFF, 0xC0, 0xC0, 0xFC, 0xFC, 0xC0, 0xC0, 0xC0, 0xC0, # F
]

max_json_bytes : U64
max_json_bytes = 524288

is_valid_profile : Str -> Bool
is_valid_profile = |p| p == "chip8" or p == "superchip" or p == "xochip"

profile_mem_size : Str -> U64
profile_mem_size = |p| if p == "xochip" { xochip_mem_size } else { mem_size }

profile_max_rom : Str -> U64
profile_max_rom = |p| profile_mem_size(p) - rom_base

disp_w : Model -> U64
disp_w = |m| if m.hires { hires_w } else { fb_w }

disp_h : Model -> U64
disp_h = |m| if m.hires { hires_h } else { fb_h }

disp_len : Model -> U64
disp_len = |m| if m.hires { hires_len } else { fb_len }

blank_mem : List(U8)
blank_mem = write_bytes(List.repeat(0, mem_size), font_base, fontset)

blank_mem_for : Str -> List(U8)
blank_mem_for = |profile|
    if profile == "chip8" {
        blank_mem
    } else {
        base = write_bytes(List.repeat(0, profile_mem_size(profile)), font_base, fontset)
        write_bytes(base, bigfont_base, bigfontset)
    }

init_profile : U64, Str -> Model
init_profile = |seed, profile| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    fb2_init = if profile == "xochip" { List.repeat(0, fb_len) } else { [] }
    {
        mem: blank_mem_for(profile),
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
        cart_id: "",
        cart_digest: "",
        cart_profile: profile,
        cart_rom: [],
        cart_seed: rng,
        running: Bool.False,
        tickrate: default_tickrate,
        hires: Bool.False,
        fb2: fb2_init,
        planes: 1,
        rpl: List.repeat(0, rpl_len),
        audio_pattern: List.repeat(0, audio_pattern_len),
        pitch: default_pitch,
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

init : U64 -> Model
init = |seed| init_profile(seed, "chip8")

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        trimmed = trim_ascii(ev)
        match RocJson.decode_bounded(ev, max_json_bytes) {
            Ok(cmd) => apply_json(model, cmd)
            Err(_) =>
                if Str.starts_with(trimmed, "{") {
                    { ..model, error: "invalid_command_json" }
                } else {
                    apply_text(model, ev)
                }
        }
    }

apply_json : Model, RocJson -> Model
apply_json = |model, cmd| {
    kind = RocJson.get_string_or(cmd, "kind", "")
    if model.chal_phase == 1 and (kind == "LoadHex" or kind == "Reset" or kind == "Restart" or kind == "Eject") {
        chal_blocked(model)
    } else if kind == "LoadHex" {
        load_hex_rom_meta(
            model,
            RocJson.get_string_or(cmd, "hex", ""),
            RocJson.get_string_or(cmd, "id", ""),
            RocJson.get_string_or(cmd, "digest", ""),
            RocJson.get_string_or(cmd, "profile", ""),
            u64_field(cmd, "tickrate", default_tickrate),
        )
    } else if kind == "Step" {
        raw_count = count_field(cmd, "count", 1)
        count = if raw_count > max_step_burst { max_step_burst } else { raw_count }
        chal_after(step_n(model, count), model.cycles)
    } else if kind == "Tick" {
        raw_count = count_field(cmd, "count", 1)
        count = if raw_count > max_tick_burst { max_tick_burst } else { raw_count }
        tick_timers(model, count)
    } else if kind == "RunFrame" {
        challenge_frame(model, RocJson.get_bool_or(cmd, "force", Bool.False))
    } else if kind == "KeyDown" {
        k = u64_field(cmd, "key", 16)
        if k < 16 { { ..model, keys: set_u8(model.keys, k, 1) } } else { model }
    } else if kind == "KeyUp" {
        k = u64_field(cmd, "key", 16)
        if k < 16 { { ..model, keys: set_u8(model.keys, k, 0) } } else { model }
    } else if kind == "Pause" {
        { ..model, running: Bool.False }
    } else if kind == "Resume" {
        resume_vm(model)
    } else if kind == "Reset" or kind == "Restart" {
        reset_same_rom(model)
    } else if kind == "Eject" {
        eject_cart(model)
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
    loaded = load_hex_rom_meta(model, demo_hex(n), "demo/${n.to_str()}", "", "chip8", default_tickrate)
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

challenge_frame = |model, force|
    if model.running or force { chal_after(run_frame(model, force), model.cycles) } else { model }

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
    } else if trimmed == "runframe" {
        challenge_frame(model, Bool.False)
    } else if trimmed == "pause" or trimmed == "stop" {
        { ..model, running: Bool.False }
    } else if trimmed == "resume" or trimmed == "play" {
        resume_vm(model)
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
    } else if model.chal_phase == 1 and (trimmed == "reset" or trimmed == "restart" or trimmed == "eject") {
        chal_blocked(model)
    } else if trimmed == "reset" or trimmed == "restart" {
        reset_same_rom(model)
    } else if trimmed == "eject" {
        eject_cart(model)
    } else if trimmed == "load" {
        if model.chal_phase == 1 { chal_blocked(model) } else { load_hex_rom(model, "") }
    } else if Str.starts_with(trimmed, "load ") {
        if model.chal_phase == 1 {
            chal_blocked(model)
        } else {
            hex_bytes = List.drop_first(Str.to_utf8(trimmed), 5)
            load_hex_rom(model, RocText.text_of(hex_bytes))
        }
    } else {
        model
    }
}

clamp_tickrate : U64 -> U64
clamp_tickrate = |rate|
    if rate == 0 {
        default_tickrate
    } else if rate > max_tickrate {
        max_tickrate
    } else {
        rate
    }

resume_vm : Model -> Model
resume_vm = |model|
    if List.is_empty(model.cart_rom) {
        { ..model, error: "no_cartridge", running: Bool.False }
    } else if model.halted {
        { ..model, running: Bool.False }
    } else {
        { ..model, running: Bool.True, error: "" }
    }

run_frame : Model, Bool -> Model
run_frame = |model, force|
    if List.is_empty(model.cart_rom) or model.halted {
        model
    } else if model.running or force {
        stepped = tick_timers(step_n(model, model.tickrate), 1)
        if stepped.halted { { ..stepped, running: Bool.False } } else { stepped }
    } else {
        model
    }

reset_same_rom : Model -> Model
reset_same_rom = |model|
    if List.is_empty(model.cart_rom) {
        init(model.rng)
    } else {
        base = init_profile(model.cart_seed, model.cart_profile)
        {
            ..base,
            mem: write_bytes(base.mem, rom_base, model.cart_rom),
            demo: model.demo,
            cart_id: model.cart_id,
            cart_digest: model.cart_digest,
            cart_profile: model.cart_profile,
            cart_rom: model.cart_rom,
            cart_seed: model.cart_seed,
            running: Bool.False,
            tickrate: model.tickrate,
        }
    }

eject_cart : Model -> Model
eject_cart = |model| init(model.rng)

# Timer ticks are explicit so world, web and stdio replay have the same clock.
tick_timers : Model, U64 -> Model
tick_timers = |model, elapsed|
    if elapsed == 0 {
        model
    } else {
        next_err = if model.halted { model.error } else { "" }
        { ..model, dt: countdown(model.dt, elapsed), st: countdown(model.st, elapsed), error: next_err }
    }

countdown : U8, U64 -> U8
countdown = |remaining, elapsed|
    if elapsed >= remaining.to_u64() { 0 } else { remaining - elapsed.to_u8_wrap() }

load_hex_rom : Model, Str -> Model
load_hex_rom = |model, text| load_hex_rom_meta(model, text, "", "", "chip8", default_tickrate)

load_hex_rom_meta : Model, Str, Str, Str, Str, U64 -> Model
load_hex_rom_meta = |model, text, cart_id, cart_digest, profile, tickrate| {
    resolved = if profile == "" { "chip8" } else { profile }
    if !is_valid_profile(resolved) {
        { ..model, error: "unsupported_profile" }
    } else {
        match decode_rom_hex_max(text, profile_max_rom(resolved)) {
            Err(InvalidHex) => { ..model, error: "invalid_rom_hex" }
            Err(TooLarge) => { ..model, error: "rom_too_large" }
            Ok(rom) => {
                base = init_profile(model.rng, resolved)
                {
                    ..base,
                    mem: write_bytes(base.mem, rom_base, rom),
                    cart_id: cart_id,
                    cart_digest: cart_digest,
                    cart_profile: resolved,
                    cart_rom: rom,
                    cart_seed: base.rng,
                    running: Bool.False,
                    tickrate: clamp_tickrate(tickrate),
                }
            }
        }
    }
}

# Interactive imports must not discard or truncate mistyped bytes.
# Keep the historical snapshot decoder separate.
decode_rom_hex : Str -> Try(List(U8), [InvalidHex, TooLarge])
decode_rom_hex = |text| decode_rom_hex_max(text, mem_size - rom_base)

decode_rom_hex_max : Str, U64 -> Try(List(U8), [InvalidHex, TooLarge])
decode_rom_hex_max = |text, max_len| {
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
                        } else if List.len(acc.bytes) >= max_len {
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
halt_with = |model, err| { ..model, halted: Bool.True, running: Bool.False, error: err }

step_one : Model -> Model
step_one = |model|
    if model.halted {
        model
    } else {
        cleared = if model.error == "" { model } else { { ..model, error: "" } }
        ms = profile_mem_size(cleared.cart_profile)
        if cleared.pc + 1 >= ms {
            halt_with(cleared, "pc_out_of_bounds")
        } else {
            hi = get_u8(cleared.mem, cleared.pc).to_u64()
            lo = get_u8(cleared.mem, cleared.pc + 1).to_u64()
            opcode = hi * 256 + lo
            next_pc = cleared.pc + 2
            m = { ..cleared, pc: next_pc, cycles: cleared.cycles + 1 }
            exec_opcode(m, opcode)
        }
    }

# XO-CHIP F000 NNNN is a 4-byte instruction; all skip instructions must jump 4 bytes over it.
skip_next : Model -> Model
skip_next = |m|
    if m.cart_profile == "xochip" and m.pc + 1 < xochip_mem_size {
        hi = get_u8(m.mem, m.pc)
        lo = get_u8(m.mem, m.pc + 1)
        if hi == 0xF0 and lo == 0x00 {
            { ..m, pc: m.pc + 4 }
        } else {
            { ..m, pc: m.pc + 2 }
        }
    } else {
        { ..m, pc: m.pc + 2 }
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
    ms = profile_mem_size(m.cart_profile)
    is_schip = m.cart_profile == "superchip"
    is_xochip = m.cart_profile == "xochip"

    if op == 0x00E0 {
        # CLS (plane-scoped on xochip)
        clear_display(m)
    } else if op == 0x00EE {
        # RET
        match List.last(m.stack) {
            Ok(ret_pc) => { ..m, pc: ret_pc, stack: List.drop_last(m.stack, 1) }
            Err(_) => halt_with(m, "stack_underflow")
        }
    } else if top == 0 and (op / 16) == 0x00C {
        # 00CN: Scroll display down N pixels (superchip/xochip)
        if is_schip or is_xochip {
            scroll_display_down(m, n)
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if top == 0 and (op / 16) == 0x00D {
        # 00DN: Scroll display up N pixels (xochip only)
        if is_xochip {
            scroll_display_up(m, n)
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if op == 0x00FB {
        # 00FB: Scroll display right 4 pixels (superchip/xochip)
        if is_schip or is_xochip {
            scroll_display_right(m, 4)
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if op == 0x00FC {
        # 00FC: Scroll display left 4 pixels (superchip/xochip)
        if is_schip or is_xochip {
            scroll_display_left(m, 4)
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if op == 0x00FD {
        # 00FD: Exit interpreter (superchip/xochip)
        if is_schip or is_xochip {
            halt_with(m, "exit")
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if op == 0x00FE {
        # 00FE: Disable high-res mode (64x32, clear display)
        if is_schip or is_xochip {
            next_fb2 = if is_xochip { List.repeat(0, fb_len) } else { [] }
            { ..m, hires: Bool.False, fb: List.repeat(0, fb_len), fb2: next_fb2 }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if op == 0x00FF {
        # 00FF: Enable high-res mode (128x64, clear display)
        if is_schip or is_xochip {
            next_fb2 = if is_xochip { List.repeat(0, hires_len) } else { [] }
            { ..m, hires: Bool.True, fb: List.repeat(0, hires_len), fb2: next_fb2 }
        } else {
            halt_with(m, "invalid_opcode")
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
        if vx == nn { skip_next(m) } else { m }
    } else if top == 0x4 {
        # 4XNN: SNE Vx, byte
        if vx != nn { skip_next(m) } else { m }
    } else if top == 0x5 {
        if n == 0 {
            if vx == vy { skip_next(m) } else { m }
        } else if n == 2 and is_xochip {
            # 5XY2: Save Vx..Vy inclusive (ascending or descending) to mem[I..] without modifying I
            save_reg_range(m, x, y)
        } else if n == 3 and is_xochip {
            # 5XY3: Load Vx..Vy inclusive (ascending or descending) from mem[I..] without modifying I
            load_reg_range(m, x, y)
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
            if vx != vy { skip_next(m) } else { m }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if top == 0xA {
        # ANNN: LD I, addr
        { ..m, i: nnn }
    } else if top == 0xB {
        # BNNN: JP V0, addr (chip8/xochip) or JP Vx, addr (superchip quirk)
        offset = if is_schip { vx } else { get_u8(m.v, 0).to_u64() }
        { ..m, pc: (nnn + offset) % ms }
    } else if top == 0xC {
        # CXNN: RND Vx, byte
        r = Rng.step(m.rng)
        val = U64.bitwise_and(r % 256, nn).to_u8_wrap()
        { ..m, rng: r, v: set_u8(m.v, x, val) }
    } else if top == 0xD {
        # DXYN: DRW Vx, Vy, nibble (profile-dispatched)
        if is_xochip {
            draw_sprite_xochip(m, vx, vy, n)
        } else if is_schip {
            draw_sprite_schip(m, vx, vy, n)
        } else {
            draw_sprite(m, vx, vy, n)
        }
    } else if top == 0xE {
        key_idx = vx % 16
        pressed = get_u8(m.keys, key_idx) != 0
        if nn == 0x9E {
            if pressed { skip_next(m) } else { m }
        } else if nn == 0xA1 {
            if !pressed { skip_next(m) } else { m }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if top == 0xF {
        exec_misc(m, op, x, vx, nn)
    } else {
        halt_with(m, "invalid_opcode")
    }
}

clear_display : Model -> Model
clear_display = |m| {
    len = disp_len(m)
    if m.cart_profile == "xochip" {
        p = m.planes.to_u64()
        next_fb = if U64.bitwise_and(p, 1) != 0 { List.repeat(0, len) } else { m.fb }
        next_fb2 = if U64.bitwise_and(p, 2) != 0 { List.repeat(0, len) } else { m.fb2 }
        { ..m, fb: next_fb, fb2: next_fb2 }
    } else {
        { ..m, fb: List.repeat(0, len) }
    }
}

scroll_plane_down : List(U8), U64, U64, U64 -> List(U8)
scroll_plane_down = |fb, w, h, n|
    if n == 0 {
        fb
    } else if n >= h {
        List.repeat(0, w * h)
    } else {
        keep = (h - n) * w
        List.concat(List.repeat(0, n * w), List.take_first(fb, keep))
    }

scroll_plane_up : List(U8), U64, U64, U64 -> List(U8)
scroll_plane_up = |fb, w, h, n|
    if n == 0 {
        fb
    } else if n >= h {
        List.repeat(0, w * h)
    } else {
        drop = n * w
        List.concat(List.drop_first(fb, drop), List.repeat(0, drop))
    }

scroll_plane_right : List(U8), U64, U64, U64 -> List(U8)
scroll_plane_right = |fb, w, h, n|
    if n == 0 {
        fb
    } else if n >= w {
        List.repeat(0, w * h)
    } else {
        pad = List.repeat(0, n)
        List.fold(range(0, h), [], |acc, y| {
            row = List.sublist(fb, { start: y * w, len: w })
            List.concat(acc, List.concat(pad, List.take_first(row, w - n)))
        })
    }

scroll_plane_left : List(U8), U64, U64, U64 -> List(U8)
scroll_plane_left = |fb, w, h, n|
    if n == 0 {
        fb
    } else if n >= w {
        List.repeat(0, w * h)
    } else {
        pad = List.repeat(0, n)
        List.fold(range(0, h), [], |acc, y| {
            row = List.sublist(fb, { start: y * w, len: w })
            List.concat(acc, List.concat(List.drop_first(row, n), pad))
        })
    }

scroll_display_down : Model, U64 -> Model
scroll_display_down = |m, n| {
    w = disp_w(m)
    h = disp_h(m)
    if m.cart_profile == "xochip" {
        p = m.planes.to_u64()
        next_fb = if U64.bitwise_and(p, 1) != 0 { scroll_plane_down(m.fb, w, h, n) } else { m.fb }
        next_fb2 = if U64.bitwise_and(p, 2) != 0 { scroll_plane_down(m.fb2, w, h, n) } else { m.fb2 }
        { ..m, fb: next_fb, fb2: next_fb2 }
    } else {
        { ..m, fb: scroll_plane_down(m.fb, w, h, n) }
    }
}

scroll_display_up : Model, U64 -> Model
scroll_display_up = |m, n| {
    w = disp_w(m)
    h = disp_h(m)
    p = m.planes.to_u64()
    next_fb = if U64.bitwise_and(p, 1) != 0 { scroll_plane_up(m.fb, w, h, n) } else { m.fb }
    next_fb2 = if U64.bitwise_and(p, 2) != 0 { scroll_plane_up(m.fb2, w, h, n) } else { m.fb2 }
    { ..m, fb: next_fb, fb2: next_fb2 }
}

scroll_display_right : Model, U64 -> Model
scroll_display_right = |m, n| {
    w = disp_w(m)
    h = disp_h(m)
    if m.cart_profile == "xochip" {
        p = m.planes.to_u64()
        next_fb = if U64.bitwise_and(p, 1) != 0 { scroll_plane_right(m.fb, w, h, n) } else { m.fb }
        next_fb2 = if U64.bitwise_and(p, 2) != 0 { scroll_plane_right(m.fb2, w, h, n) } else { m.fb2 }
        { ..m, fb: next_fb, fb2: next_fb2 }
    } else {
        { ..m, fb: scroll_plane_right(m.fb, w, h, n) }
    }
}

scroll_display_left : Model, U64 -> Model
scroll_display_left = |m, n| {
    w = disp_w(m)
    h = disp_h(m)
    if m.cart_profile == "xochip" {
        p = m.planes.to_u64()
        next_fb = if U64.bitwise_and(p, 1) != 0 { scroll_plane_left(m.fb, w, h, n) } else { m.fb }
        next_fb2 = if U64.bitwise_and(p, 2) != 0 { scroll_plane_left(m.fb2, w, h, n) } else { m.fb2 }
        { ..m, fb: next_fb, fb2: next_fb2 }
    } else {
        { ..m, fb: scroll_plane_left(m.fb, w, h, n) }
    }
}

reg_range_indices : U64, U64 -> List(U64)
reg_range_indices = |x, y|
    if x <= y {
        range(x, y + 1)
    } else {
        List.map(range(0, x - y + 1), |offset| x - offset)
    }

save_reg_range : Model, U64, U64 -> Model
save_reg_range = |m, x, y| {
    indices = reg_range_indices(x, y)
    count = List.len(indices)
    if m.i + count > xochip_mem_size {
        halt_with(m, "mem_out_of_bounds")
    } else {
        next_mem = List.fold_with_index(indices, m.mem, |acc, reg_idx, offset|
            set_u8(acc, m.i + offset, get_u8(m.v, reg_idx)))
        { ..m, mem: next_mem }
    }
}

load_reg_range : Model, U64, U64 -> Model
load_reg_range = |m, x, y| {
    indices = reg_range_indices(x, y)
    count = List.len(indices)
    if m.i + count > xochip_mem_size {
        halt_with(m, "mem_out_of_bounds")
    } else {
        next_v = List.fold_with_index(indices, m.v, |acc, reg_idx, offset|
            set_u8(acc, reg_idx, get_u8(m.mem, m.i + offset)))
        { ..m, v: next_v }
    }
}

exec_alu : Model, U64, U64, U64, U64 -> Model
exec_alu = |m, x, vx, vy, n|
    if n == 0x0 {
        { ..m, v: set_u8(m.v, x, vy.to_u8_wrap()) }
    } else if n == 0x1 {
        # Base chip8 and superchip/xochip: do not clear VF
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
        # chip8/superchip shift Vx in place; xochip shifts Vy into Vx
        src = if m.cart_profile == "xochip" { vy } else { vx }
        lsb = (src % 2).to_u8_wrap()
        v1 = set_u8(m.v, x, (src / 2).to_u8_wrap())
        { ..m, v: set_u8(v1, 15, lsb) }
    } else if n == 0x7 {
        not_borrow = if vy >= vx { 1 } else { 0 }
        diff = (vy + 256 - vx) % 256
        v1 = set_u8(m.v, x, diff.to_u8_wrap())
        { ..m, v: set_u8(v1, 15, not_borrow) }
    } else if n == 0xE {
        # chip8/superchip shift Vx in place; xochip shifts Vy into Vx
        src = if m.cart_profile == "xochip" { vy } else { vx }
        msb = ((src / 128) % 2).to_u8_wrap()
        v1 = set_u8(m.v, x, ((src * 2) % 256).to_u8_wrap())
        { ..m, v: set_u8(v1, 15, msb) }
    } else {
        halt_with(m, "invalid_opcode")
    }

exec_misc : Model, U64, U64, U64, U64 -> Model
exec_misc = |m, op, x, vx, nn| {
    ms = profile_mem_size(m.cart_profile)
    is_schip = m.cart_profile == "superchip"
    is_xochip = m.cart_profile == "xochip"

    if op == 0xF000 {
        # F000 NNNN: Load 16-bit address into I (xochip only)
        if is_xochip {
            if m.pc + 1 >= xochip_mem_size {
                halt_with(m, "pc_out_of_bounds")
            } else {
                hi = get_u8(m.mem, m.pc).to_u64()
                lo = get_u8(m.mem, m.pc + 1).to_u64()
                { ..m, i: hi * 256 + lo, pc: m.pc + 2 }
            }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if nn == 0x01 {
        # FN01: Select drawing plane bitmask (xochip only)
        if is_xochip {
            { ..m, planes: (x % 4).to_u8_wrap() }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if op == 0xF002 {
        # F002: Load 16-byte audio pattern from mem[I..I+15] (xochip only)
        if is_xochip {
            if m.i + audio_pattern_len > xochip_mem_size {
                halt_with(m, "mem_out_of_bounds")
            } else {
                pat = List.sublist(m.mem, { start: m.i, len: audio_pattern_len })
                { ..m, audio_pattern: pat }
            }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if nn == 0x07 {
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
        { ..m, i: (m.i + vx) % ms }
    } else if nn == 0x29 {
        { ..m, i: font_base + (vx % 16) * 5 }
    } else if nn == 0x30 {
        # FX30: Point I to 10-byte large hex font digit (superchip/xochip)
        if is_schip or is_xochip {
            { ..m, i: bigfont_base + (vx % 16) * 10 }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if nn == 0x33 {
        h = (vx / 100).to_u8_wrap()
        t = ((vx / 10) % 10).to_u8_wrap()
        o = (vx % 10).to_u8_wrap()
        m1 = set_u8(m.mem, m.i % ms, h)
        m2 = set_u8(m1, (m.i + 1) % ms, t)
        m3 = set_u8(m2, (m.i + 2) % ms, o)
        { ..m, mem: m3 }
    } else if nn == 0x3A {
        # FX3A: Set audio pitch register (xochip only)
        if is_xochip {
            { ..m, pitch: vx.to_u8_wrap() }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if nn == 0x55 {
        next_mem = List.fold(range(0, x + 1), m.mem, |acc, idx|
            set_u8(acc, (m.i + idx) % ms, get_u8(m.v, idx)))
        next_i = if is_xochip { (m.i + x + 1) % ms } else { m.i }
        { ..m, mem: next_mem, i: next_i }
    } else if nn == 0x65 {
        next_v = List.fold(range(0, x + 1), m.v, |acc, idx|
            set_u8(acc, idx, get_u8(m.mem, (m.i + idx) % ms)))
        next_i = if is_xochip { (m.i + x + 1) % ms } else { m.i }
        { ..m, v: next_v, i: next_i }
    } else if nn == 0x75 {
        # FX75: Store V0..V(limit) into RPL flags (superchip: <=7, xochip: <=15)
        if is_schip or is_xochip {
            limit = if is_xochip { x } else if x > 7 { 7 } else { x }
            next_rpl = List.fold(range(0, limit + 1), m.rpl, |acc, idx|
                set_u8(acc, idx, get_u8(m.v, idx)))
            { ..m, rpl: next_rpl }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else if nn == 0x85 {
        # FX85: Load V0..V(limit) from RPL flags (superchip: <=7, xochip: <=15)
        if is_schip or is_xochip {
            limit = if is_xochip { x } else if x > 7 { 7 } else { x }
            next_v = List.fold(range(0, limit + 1), m.v, |acc, idx|
                set_u8(acc, idx, get_u8(m.rpl, idx)))
            { ..m, v: next_v }
        } else {
            halt_with(m, "invalid_opcode")
        }
    } else {
        halt_with(m, "invalid_opcode")
    }
}

# Base CHIP-8 DXYN: 8xN sprite, wraps at 64x32, N=0 is a 0-row no-op, VF=1 on collision.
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

# Generic single-plane XOR sprite drawer for SCHIP (clip=True) and XO-CHIP (clip=False).
draw_plane : List(U8), List(U8), U64, U64, U64, U64, U64, U64, U64, U64, Bool -> { fb : List(U8), collision : U8 }
draw_plane = |fb, mem, ms, base_addr, vx, vy, w, h, sprite_w, sprite_h, clip| {
    x0 = vx % w
    y0 = vy % h
    bytes_per_row = sprite_w / 8
    List.fold(
        range(0, sprite_h),
        { fb: fb, collision: 0 },
        |acc, row| {
            py_raw = y0 + row
            if clip and py_raw >= h {
                acc
            } else {
                py = py_raw % h
                List.fold(
                    range(0, bytes_per_row),
                    acc,
                    |row_acc, byte_col| {
                        sprite = get_u8(mem, (base_addr + row * bytes_per_row + byte_col) % ms).to_u64()
                        List.fold(
                            [0, 1, 2, 3, 4, 5, 6, 7],
                            row_acc,
                            |inner, bit| {
                                mask = pow2(7 - bit)
                                if U64.bitwise_and(sprite, mask) != 0 {
                                    px_raw = x0 + byte_col * 8 + bit
                                    if clip and px_raw >= w {
                                        inner
                                    } else {
                                        px = px_raw % w
                                        idx = py * w + px
                                        old = get_u8(inner.fb, idx)
                                        next_pix = if old == 1 { 0 } else { 1 }
                                        coll = if old == 1 { 1 } else { inner.collision }
                                        { fb: set_u8(inner.fb, idx, next_pix), collision: coll }
                                    }
                                } else {
                                    inner
                                }
                            },
                        )
                    },
                )
            }
        },
    )
}

# Super-CHIP 1.1 DXYN/DXY0: clips at edges, N=0 draws 16x16 (32 bytes), VF=1 on any collision.
draw_sprite_schip : Model, U64, U64, U64 -> Model
draw_sprite_schip = |m, vx, vy, n| {
    w = disp_w(m)
    h = disp_h(m)
    sprite_w = if n == 0 { 16 } else { 8 }
    sprite_h = if n == 0 { 16 } else { n }
    drawn = draw_plane(m.fb, m.mem, mem_size, m.i, vx, vy, w, h, sprite_w, sprite_h, Bool.True)
    { ..m, fb: drawn.fb, v: set_u8(m.v, 15, drawn.collision) }
}

# XO-CHIP DXYN/DXY0: wraps modulo (w, h), N=0 draws 16x16, respects planes bitmask (plane 0 bytes precede plane 1).
draw_sprite_xochip : Model, U64, U64, U64 -> Model
draw_sprite_xochip = |m, vx, vy, n| {
    w = disp_w(m)
    h = disp_h(m)
    sprite_w = if n == 0 { 16 } else { 8 }
    sprite_h = if n == 0 { 16 } else { n }
    bytes_per_plane = if n == 0 { 32 } else { n }
    p = m.planes.to_u64()
    draw0 = U64.bitwise_and(p, 1) != 0
    draw1 = U64.bitwise_and(p, 2) != 0
    after0 =
        if draw0 {
            draw_plane(m.fb, m.mem, xochip_mem_size, m.i, vx, vy, w, h, sprite_w, sprite_h, Bool.False)
        } else {
            { fb: m.fb, collision: 0 }
        }
    p1_addr = if draw0 { (m.i + bytes_per_plane) % xochip_mem_size } else { m.i }
    after1 =
        if draw1 {
            draw_plane(m.fb2, m.mem, xochip_mem_size, p1_addr, vx, vy, w, h, sprite_w, sprite_h, Bool.False)
        } else {
            { fb: m.fb2, collision: 0 }
        }
    coll = if after0.collision != 0 or after1.collision != 0 { 1 } else { 0 }
    { ..m, fb: after0.fb, fb2: after1.fb, v: set_u8(m.v, 15, coll) }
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

# --- rendering (active 64x32 or 128x64 Screen JSON v1, 1- or 2-plane) ----

lit_style : { fg : U8, bg : U8, bold : Bool }
lit_style = { fg: 46, bg: 0, bold: Bool.True }

plane2_style : { fg : U8, bg : U8, bold : Bool }
plane2_style = { fg: 226, bg: 0, bold: Bool.True }

both_style : { fg : U8, bg : U8, bold : Bool }
both_style = { fg: 15, bg: 0, bold: Bool.True }

dark_style : { fg : U8, bg : U8, bold : Bool }
dark_style = { fg: 0, bg: 0, bold: Bool.False }

color_style : U8 -> { fg : U8, bg : U8, bold : Bool }
color_style = |code|
    if code == 1 { lit_style } else if code == 2 { plane2_style } else if code == 3 { both_style } else { dark_style }

color_char : U8 -> U8
color_char = |code|
    if code == 1 { 35 } else if code == 2 { 43 } else if code == 3 { 64 } else { 32 } # '#', '+', '@', ' '

view : Model -> Str
view = |model| {
    w = disp_w(model)
    h = disp_h(model)
    rows = List.map(range(0, h), |y| fb_row_pieces(model.fb, model.fb2, w, y))
    Screen.render_rows_json(w, h, rows)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

fb_row_pieces : List(U8), List(U8), U64, U64 -> List({ text : Str, style : { fg : U8, bg : U8, bold : Bool } })
fb_row_pieces = |fb, fb2, w, y| {
    start_idx = y * w
    has_p2 = !List.is_empty(fb2)
    start = { runs: [], cur: [], cur_code: 0.U8 }
    done = List.fold(range(0, w), start, |acc, col| {
        idx = start_idx + col
        p0 = if get_u8(fb, idx) != 0 { 1.U8 } else { 0.U8 }
        p1 = if has_p2 and get_u8(fb2, idx) != 0 { 2.U8 } else { 0.U8 }
        code = p0 + p1
        ch = color_char(code)
        if List.is_empty(acc.cur) or acc.cur_code == code {
            { runs: acc.runs, cur: List.append(acc.cur, ch), cur_code: code }
        } else {
            { runs: List.append(acc.runs, { text: RocText.text_of(acc.cur), style: color_style(acc.cur_code) }), cur: [ch], cur_code: code }
        }
    })
    if List.is_empty(done.cur) {
        done.runs
    } else {
        List.append(done.runs, { text: RocText.text_of(done.cur), style: color_style(done.cur_code) })
    }
}

# --- records, wants, snapshot ----------------------------------------------

lit_pixels_count : List(U8) -> U64
lit_pixels_count = |fb| List.count_if(fb, |p| p != 0)

lit_pixels_dual : List(U8), List(U8) -> U64
lit_pixels_dual = |fb, fb2|
    if List.is_empty(fb2) {
        lit_pixels_count(fb)
    } else {
        List.count_if(range(0, List.len(fb)), |idx| get_u8(fb, idx) != 0 or get_u8(fb2, idx) != 0)
    }

records : Model -> Str
records = |model| {
    lit = lit_pixels_dual(model.fb, model.fb2)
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
    w = disp_w(model)
    h = disp_h(model)
    ms = profile_mem_size(model.cart_profile)
    max_rom = profile_max_rom(model.cart_profile)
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
            { key: "cart_id", value: RocJson.String(model.cart_id) },
            { key: "cart_digest", value: RocJson.String(model.cart_digest) },
            { key: "cart_profile", value: RocJson.String(model.cart_profile) },
            { key: "running", value: RocJson.Bool(model.running) },
            { key: "tickrate", value: RocJson.Number(model.tickrate.to_str()) },
            { key: "has_cart", value: RocJson.Bool(!List.is_empty(model.cart_rom)) },
            { key: "supported_profiles", value: RocJson.Array([RocJson.String("chip8"), RocJson.String("superchip"), RocJson.String("xochip")]) },
            { key: "hires", value: RocJson.Bool(model.hires) },
            { key: "fb_w", value: RocJson.Number(w.to_str()) },
            { key: "fb_h", value: RocJson.Number(h.to_str()) },
            { key: "mem_size", value: RocJson.Number(ms.to_str()) },
            { key: "max_rom_bytes", value: RocJson.Number(max_rom.to_str()) },
            { key: "planes", value: RocJson.Number(model.planes.to_str()) },
            { key: "pitch", value: RocJson.Number(model.pitch.to_str()) },
            { key: "audio_pattern", value: RocJson.String(encode_hex(model.audio_pattern)) },
            { key: "rpl", value: RocJson.Array(List.map(model.rpl, |flag| RocJson.Number(flag.to_str()))) },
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
            { key: "goal", value: RocJson.String("demo 1|2|3 or next, run frames, key <hex> on the keypad, load <hex> for your own ROM") },
            { key: "commands", value: RocJson.String("[Challenge challenge] [Answer answer] [Hint hint] [Quit quit] [Demo demo] [Next next] [Run run] [Step step] [Tick tick] [Pause pause] [Resume resume] [Reset reset] [Eject eject] [Help help/?] key <0-f> keyup <0-f>") },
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

# Pure VM: timer ticks and execution bursts are driven explicitly by the host.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    base_fields = [
        { key: "v_ver", value: RocJson.Number(if model.cart_profile == "chip8" { "2" } else { "3" }) },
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
        { key: "cart_id", value: RocJson.String(model.cart_id) },
        { key: "cart_digest", value: RocJson.String(model.cart_digest) },
        { key: "cart_profile", value: RocJson.String(model.cart_profile) },
        { key: "cart_rom", value: RocJson.String(encode_hex(model.cart_rom)) },
        { key: "cart_seed", value: RocJson.Number(model.cart_seed.to_str()) },
        { key: "running", value: RocJson.Bool(model.running) },
        { key: "tickrate", value: RocJson.Number(model.tickrate.to_str()) },
    ]
    fields =
        if model.cart_profile == "chip8" {
            base_fields
        } else {
            fb2_hex = if List.is_empty(model.fb2) { "" } else { encode_hex(pack_fb(model.fb2)) }
            List.concat(base_fields, [
                { key: "hires", value: RocJson.Bool(model.hires) },
                { key: "planes", value: RocJson.Number(model.planes.to_str()) },
                { key: "fb2", value: RocJson.String(fb2_hex) },
                { key: "rpl", value: RocJson.String(encode_hex(model.rpl)) },
                { key: "audio_pattern", value: RocJson.String(encode_hex(model.audio_pattern)) },
                { key: "pitch", value: RocJson.Number(model.pitch.to_str()) },
            ])
        }
    # chal_* keys appear only inside a challenge, so idle snapshots stay
    # byte-identical to the pre-challenge format.
    entries =
        if model.chal_phase == 0 {
            fields
        } else {
            List.concat(fields, [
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
is_snapshot_refusal_err : Str -> Bool
is_snapshot_refusal_err = |err|
    err == "unsupported_profile"
    or err == "profile_mismatch"
    or err == "invalid_rom_hex"
    or err == "rom_too_large"
    or err == "invalid_snapshot"
    or err == "unsupported_snapshot_version"

restore_into_impl : Model, Str -> Model
restore_into_impl = |current, text| {
    restored = restore(text)
    if is_snapshot_refusal_err(restored.error) {
        { ..current, error: restored.error }
    } else if !List.is_empty(current.cart_rom) and restored.cart_profile != current.cart_profile {
        { ..current, error: "profile_mismatch" }
    } else {
        restored
    }
}

decode_strict_hex_exact : Str, U64 -> Try(List(U8), {})
decode_strict_hex_exact = |text, expected_len| {
    raw = Str.to_utf8(text)
    if List.len(raw) != expected_len * 2 {
        Err({})
    } else {
        res = List.fold(raw, Ok({ bytes: [], waiting: Bool.False, hi: 0.U8 }), |state, byte|
            match state {
                Err(_) => Err({})
                Ok(acc) =>
                    match hex_val(byte) {
                        Err(_) => Err({})
                        Ok(nib) =>
                            if acc.waiting {
                                Ok({ bytes: List.append(acc.bytes, acc.hi * 16 + nib), waiting: Bool.False, hi: 0.U8 })
                            } else {
                                Ok({ ..acc, waiting: Bool.True, hi: nib })
                            }
                    }
            })
        match res {
            Ok(acc) => if acc.waiting or List.len(acc.bytes) != expected_len { Err({}) } else { Ok(acc.bytes) }
            Err(_) => Err({})
        }
    }
}

parse_strict_u64_range : RocJson, U64 -> Try(U64, {})
parse_strict_u64_range = |val, max_val|
    match RocJson.as_number(val) {
        Err(_) => Err({})
        Ok(text) => {
            bytes = Str.to_utf8(text)
            all_digits = !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57)
            if !all_digits {
                Err({})
            } else {
                match U64.from_str(text) {
                    Ok(n) => if n <= max_val { Ok(n) } else { Err({}) }
                    Err(_) => Err({})
                }
            }
        }
    }

validate_v3_bool : RocJson, Str, Bool -> Try(Bool, {})
validate_v3_bool = |doc, key, fallback|
    if !RocJson.has_key(doc, key) {
        Ok(fallback)
    } else {
        match RocJson.get_bool(doc, key) {
            Ok(b) => Ok(b)
            Err(_) => Err({})
        }
    }

validate_v3_u8_range : RocJson, Str, U64, U8 -> Try(U8, {})
validate_v3_u8_range = |doc, key, max_val, fallback|
    if !RocJson.has_key(doc, key) {
        Ok(fallback)
    } else {
        match parse_strict_u64_range(RocJson.get_or_null(doc, key), max_val) {
            Ok(n) => Ok(n.to_u8_wrap())
            Err(_) => Err({})
        }
    }

validate_v3_hex_exact : RocJson, Str, U64 -> Try(List(U8), {})
validate_v3_hex_exact = |doc, key, expected_len|
    if !RocJson.has_key(doc, key) {
        Ok(List.repeat(0, expected_len))
    } else {
        match RocJson.get_string(doc, key) {
            Ok(s) => decode_strict_hex_exact(s, expected_len)
            Err(_) => Err({})
        }
    }

validate_v3_fb2 : RocJson, Str, U64 -> Try(List(U8), {})
validate_v3_fb2 = |doc, profile, packed_fb_len|
    if !RocJson.has_key(doc, "fb2") {
        if profile == "xochip" { Ok(List.repeat(0, packed_fb_len * 8)) } else { Ok([]) }
    } else {
        match RocJson.get_string(doc, "fb2") {
            Err(_) => Err({})
            Ok(s) =>
                if profile == "xochip" {
                    match decode_strict_hex_exact(s, packed_fb_len) {
                        Ok(bytes) => Ok(unpack_fb(bytes))
                        Err(_) => Err({})
                    }
                } else if s == "" {
                    Ok([])
                } else {
                    Err({})
                }
        }
    }

restore : Str -> Model
restore = |text|
    match RocJson.decode_bounded(text, max_json_bytes) {
        Err(_) => { ..init(0), error: "invalid_snapshot" }
        Ok(doc) => {
            ver = u64_field(doc, "v_ver", 0)
            if ver != 1 and ver != 2 and ver != 3 {
                { ..init(0), error: "unsupported_snapshot_version" }
            } else {
                # Legacy snapshots carry no chal_* keys and restore idle.
                raw_chal_phase = u64_field(doc, "chal_phase", 0)
                raw_chal_round = u64_field(doc, "chal_round", 0)
                chal_phase =
                    if raw_chal_phase > 2 or raw_chal_round > 6
                        or u64_field(doc, "chal_streak", 0) > 6 or u64_field(doc, "chal_cleared", 0) > 6
                        or u64_field(doc, "chal_used", 0) > 420 or u64_field(doc, "chal_budget", 0) > 420
                        or u64_field(doc, "chal_run", 0) > 1000000000 or u64_field(doc, "chal_score", 0) > 9000000000000000000 {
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
                raw_profile = if ver >= 2 { RocJson.get_string_or(doc, "cart_profile", "chip8") } else { "chip8" }
                resolved_profile = if raw_profile == "" { "chip8" } else { raw_profile }
                if !is_valid_profile(resolved_profile) {
                    { ..init(0), error: "unsupported_profile" }
                } else {
                    max_rom = profile_max_rom(resolved_profile)
                    ms = profile_mem_size(resolved_profile)
                    raw_cart_rom_hex = if ver >= 2 { RocJson.get_string_or(doc, "cart_rom", "") } else { "" }
                    cart_rom_res = if raw_cart_rom_hex == "" { Ok([]) } else { decode_rom_hex_max(raw_cart_rom_hex, max_rom) }
                    match cart_rom_res {
                        Err(TooLarge) => { ..init(0), error: "rom_too_large" }
                        Err(InvalidHex) => { ..init(0), error: "invalid_rom_hex" }
                        Ok(cart_rom) => {
                            hires_res =
                                if ver == 3 {
                                    validate_v3_bool(doc, "hires", Bool.False)
                                } else {
                                    Ok(Bool.False)
                                }
                            planes_res =
                                if ver == 3 {
                                    validate_v3_u8_range(doc, "planes", 3, 1)
                                } else {
                                    Ok(1)
                                }
                            pitch_res =
                                if ver == 3 {
                                    validate_v3_u8_range(doc, "pitch", 255, default_pitch)
                                } else {
                                    Ok(default_pitch)
                                }
                            rpl_res =
                                if ver == 3 {
                                    validate_v3_hex_exact(doc, "rpl", rpl_len)
                                } else {
                                    Ok(List.repeat(0, rpl_len))
                                }
                            audio_res =
                                if ver == 3 {
                                    validate_v3_hex_exact(doc, "audio_pattern", audio_pattern_len)
                                } else {
                                    Ok(List.repeat(0, audio_pattern_len))
                                }
                            match (hires_res, planes_res, pitch_res, rpl_res, audio_res) {
                                (Ok(raw_hires), Ok(raw_planes), Ok(raw_pitch), Ok(raw_rpl), Ok(raw_audio)) => {
                                    hires =
                                        if ver == 3 and (resolved_profile == "superchip" or resolved_profile == "xochip") {
                                            raw_hires
                                        } else {
                                            Bool.False
                                        }
                                    target_fb_len = if hires { hires_len } else { fb_len }
                                    packed_fb_len = target_fb_len / 8
                                    fb2_res =
                                        if ver == 3 {
                                            validate_v3_fb2(doc, resolved_profile, packed_fb_len)
                                        } else if resolved_profile == "xochip" {
                                            Ok(List.repeat(0, target_fb_len))
                                        } else {
                                            Ok([])
                                        }
                                    match fb2_res {
                                        Err(_) => { ..init(0), error: "invalid_snapshot" }
                                        Ok(raw_fb2) => {
                                            raw_mem = decode_hex(RocJson.get_string_or(doc, "mem", ""))
                                            padded_mem = pad_or_trim_u8(raw_mem, ms, 0)
                                            raw_v = List.map(RocJson.get_array_or(doc, "v", []), |item| (parse_u64(item, 0) % 256).to_u8_wrap())
                                            v_regs = pad_or_trim_u8(raw_v, 16, 0)
                                            raw_stack = List.take_first(
                                                List.map(RocJson.get_array_or(doc, "stack", []), |item| parse_u64(item, rom_base) % ms),
                                                max_stack,
                                            )
                                            raw_keys = pad_or_trim_u8(decode_hex(RocJson.get_string_or(doc, "keys", "")), 16, 0)
                                            raw_fb = unpack_fb(pad_or_trim_u8(decode_hex(RocJson.get_string_or(doc, "fb", "")), packed_fb_len, 0))
                                            planes = if ver == 3 and resolved_profile == "xochip" { raw_planes } else { 1 }
                                            pitch = if ver == 3 and resolved_profile == "xochip" { raw_pitch } else { default_pitch }
                                            halted = RocJson.get_bool_or(doc, "halted", Bool.False)
                                            raw_running = if ver >= 2 { RocJson.get_bool_or(doc, "running", Bool.False) } else { Bool.False }
                                            running = raw_running and !halted and !List.is_empty(cart_rom)
                                            {
                                                mem: padded_mem,
                                                v: v_regs,
                                                i: u64_field(doc, "i", 0) % ms,
                                                pc: u64_field(doc, "pc", rom_base) % ms,
                                                stack: raw_stack,
                                                dt: (u64_field(doc, "dt", 0) % 256).to_u8_wrap(),
                                                st: (u64_field(doc, "st", 0) % 256).to_u8_wrap(),
                                                keys: raw_keys,
                                                fb: raw_fb,
                                                cycles: u64_field(doc, "cycles", 0),
                                                halted: halted,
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
                                                cart_id: if ver >= 2 { RocJson.get_string_or(doc, "cart_id", "") } else { "" },
                                                cart_digest: if ver >= 2 { RocJson.get_string_or(doc, "cart_digest", "") } else { "" },
                                                cart_profile: resolved_profile,
                                                cart_rom: cart_rom,
                                                cart_seed: if ver >= 2 { u64_field(doc, "cart_seed", u64_field(doc, "rng", 2685821657736338717)) } else { u64_field(doc, "rng", 2685821657736338717) },
                                                running: running,
                                                tickrate: clamp_tickrate(if ver >= 2 { u64_field(doc, "tickrate", default_tickrate) } else { default_tickrate }),
                                                hires: hires,
                                                fb2: raw_fb2,
                                                planes: planes,
                                                rpl: raw_rpl,
                                                audio_pattern: raw_audio,
                                                pitch: pitch,
                                            }
                                        }
                                    }
                                }

                                _ => { ..init(0), error: "invalid_snapshot" }
                            }
                        }
                    }
                }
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
    List.map(range(0, List.len(fb) / 8), |byte_idx| {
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
    RocText.text_of(out)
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

encode_or_crash = |value|
    match RocJson.encode_document(value) {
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

count_field : RocJson, Str, U64 -> U64
count_field = |doc, key, fallback|
    match RocJson.as_number(RocJson.get_or_null(doc, key)) {
        Ok(text) =>
            if Str.starts_with(text, "-") {
                0
            } else {
                match U64.from_str(text) {
                    Ok(n) => n
                    Err(_) => fallback
                }
            }

        Err(_) => fallback
    }

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    RocText.text_of(trimmed)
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

# Oracle (M3-B1 #31684): Reset/Restart reboots the exact pinned cart_rom bytes
# (preserving metadata and tickrate), while Eject is separate and clears the cart.
expect {
    hex = "600A70051204"
    digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    loaded = update(init(7), 1, "{\"kind\":\"LoadHex\",\"hex\":\"${hex}\",\"id\":\"chip8/sample\",\"digest\":\"${digest}\",\"profile\":\"chip8\",\"tickrate\":12}")
    ran = update(loaded, 1, "{\"kind\":\"Step\",\"count\":4}")
    reset_json = update(ran, 1, "{\"kind\":\"Reset\"}")
    restart_text = update(ran, 1, "restart")
    ejected = update(ran, 1, "eject")
    ejected_json = update(ran, 1, "{\"kind\":\"Eject\"}")
    re_stepped = update(reset_json, 1, "{\"kind\":\"Step\",\"count\":4}")
    loaded.cart_id == "chip8/sample"
    and loaded.cart_digest == digest
    and loaded.cart_profile == "chip8"
    and loaded.tickrate == 12
    and loaded.running == Bool.False
    and get_u8(ran.v, 0) == 15
    and reset_json.pc == rom_base
    and reset_json.cycles == 0
    and get_u8(reset_json.v, 0) == 0
    and reset_json.cart_id == "chip8/sample"
    and reset_json.cart_digest == digest
    and reset_json.cart_rom == loaded.cart_rom
    and reset_json.tickrate == 12
    and reset_json.running == Bool.False
    and restart_text == reset_json
    and re_stepped == ran
    and ejected.cart_id == ""
    and ejected.cart_digest == ""
    and ejected.cart_profile == "chip8"
    and List.is_empty(ejected.cart_rom)
    and ejected.running == Bool.False
    and ejected.pc == rom_base
    and ejected == init(7)
    and ejected_json == ejected
}

# Oracle (M3-B1 #31684): Pause/Resume toggles running without altering PC, regs,
# timers, or framebuffer; Resume on empty console refuses non-destructively;
# RunFrame is a strict no-op while paused and executes bounded tickrate burst when running.
expect {
    empty_resume = update(init(3), 1, "resume")
    loaded = update(init(3), 1, "{\"kind\":\"LoadHex\",\"hex\":\"600170011202\",\"id\":\"chip8/counter\",\"tickrate\":4}")
    paused_frame = update(loaded, 1, "{\"kind\":\"RunFrame\"}")
    resumed = update(loaded, 1, "resume")
    after_frame = update(resumed, 1, "{\"kind\":\"RunFrame\"}")
    paused = update(after_frame, 1, "pause")
    stopped = update(after_frame, 1, "stop")
    after_pause_frame = update(paused, 1, "{\"kind\":\"RunFrame\"}")
    forced_frame = update(paused, 1, "{\"kind\":\"RunFrame\",\"force\":true}")
    empty_resume.running == Bool.False
    and empty_resume.error == "no_cartridge"
    and paused_frame == loaded
    and resumed.running == Bool.True
    and after_frame.cycles == 4
    and get_u8(after_frame.v, 0) == 3
    and paused.running == Bool.False
    and paused.pc == after_frame.pc
    and paused.v == after_frame.v
    and paused.fb == after_frame.fb
    and paused.cycles == after_frame.cycles
    and stopped == paused
    and after_pause_frame == paused
    and forced_frame.cycles == 8
    and forced_frame.running == Bool.False
}

# Oracle (M3-B1 #31684): Step and Tick are strictly independent (Step never decrements
# timers; Tick never advances PC or cycles).
expect {
    loaded = update(init(5), 1, "load 6005F0156002F01861017101120A")
    armed = update(loaded, 1, "{\"kind\":\"Step\",\"count\":4}")
    stepped = update(armed, 1, "step")
    ticked = update(stepped, 1, "tick")
    armed.dt == 5 and armed.st == 2
    and stepped.dt == 5 and stepped.st == 2
    and stepped.pc == armed.pc + 2
    and stepped.cycles == armed.cycles + 1
    and ticked.dt == 4 and ticked.st == 1
    and ticked.pc == stepped.pc
    and ticked.cycles == stepped.cycles
}

# Oracle (M3-B1 #31684 / M3-B2 #31680): Unknown profiles ("unknown", "chip16"),
# invalid hex, and oversized ROMs (>3584B on chip8) fail closed non-destructively.
expect {
    loaded = update(init(9), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6042\",\"id\":\"chip8/base\"}")
    stepped = update(loaded, 1, "step")
    refused_unknown = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FF\",\"profile\":\"unknown\"}")
    refused_chip16 = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"5AB2\",\"profile\":\"chip16\"}")
    refused_hex = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"ZZZZ\"}")
    big_hex = Str.join_with(List.repeat("00", mem_size - rom_base + 1), "")
    refused_big = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"${big_hex}\"}")
    refused_unknown == { ..stepped, error: "unsupported_profile" }
    and refused_chip16 == { ..stepped, error: "unsupported_profile" }
    and refused_hex == { ..stepped, error: "invalid_rom_hex" }
    and refused_big == { ..stepped, error: "rom_too_large" }
    and get_u8(refused_unknown.v, 0) == 0x42
    and refused_unknown.cart_id == "chip8/base"
    and refused_unknown.cart_profile == "chip8"
}

# Oracle (M3-B1 #31684 / M3-B2 #31680): v_ver 2 snapshot round-trips base chip8
# metadata + cart_rom, v_ver 1 restores backward-compatibly, and unknown profile
# snapshots are refused without running.
expect {
    loaded = update(init(11), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60090000\",\"id\":\"chip8/zpad\",\"digest\":\"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789\",\"tickrate\":15}")
    running = update(update(loaded, 1, "resume"), 1, "step")
    snap_v2 = snapshot(running)
    restored_v2 = restore(snap_v2)
    v1_doc = "{\"v_ver\":1,\"mem\":\"\",\"v\":[7],\"i\":16,\"pc\":512,\"stack\":[],\"dt\":2,\"st\":1,\"keys\":\"\",\"fb\":\"\",\"cycles\":3,\"halted\":false,\"error\":\"\",\"rng\":42,\"demo\":0}"
    restored_v1 = restore(v1_doc)
    bad_prof = restore("{\"v_ver\":2,\"cart_profile\":\"unknown\"}")
    bad_chip16 = restore("{\"v_ver\":3,\"cart_profile\":\"chip16\"}")
    Str.contains(snap_v2, "\"v_ver\":2")
    and restored_v2 == running
    and List.len(restored_v2.cart_rom) == 4
    and restored_v2.running == Bool.True
    and restored_v2.tickrate == 15
    and get_u8(restored_v1.v, 0) == 7
    and restored_v1.cart_id == ""
    and restored_v1.cart_digest == ""
    and restored_v1.cart_profile == "chip8"
    and List.is_empty(restored_v1.cart_rom)
    and restored_v1.running == Bool.False
    and restored_v1.tickrate == default_tickrate
    and bad_prof.error == "unsupported_profile"
    and bad_chip16.error == "unsupported_profile"
    and Str.contains(records(running), "\"cart_id\":\"chip8/zpad\"")
    and Str.contains(records(running), "\"supported_profiles\":[\"chip8\",\"superchip\",\"xochip\"]")
}

# Oracle (M3-B1 #31684): Reset after demo 2 reboots demo 2 bytes cleanly (not empty console).
expect {
    d2 = update(init(1), 1, "demo 2")
    ran = update(d2, 1, "run")
    rebooted = update(ran, 1, "reset")
    d2.cart_id == "demo/2"
    and d2.cart_profile == "chip8"
    and !List.is_empty(d2.cart_rom)
    and rebooted.demo == 2
    and rebooted.cart_id == "demo/2"
    and rebooted.cart_rom == d2.cart_rom
    and rebooted.pc == rom_base
    and rebooted.cycles == 0
    and update(rebooted, 1, "run") == ran
}

# Oracle (M3-B1 #31684): Reset after executing CXNN (RND) reboots deterministically
# using the pinned cart_seed rather than the mutated post-execution rng state.
expect {
    loaded = update(init(12345), 1, "{\"kind\":\"LoadHex\",\"hex\":\"C0FFC1FF1200\",\"id\":\"chip8/rnd\"}")
    run1 = update(loaded, 1, "{\"kind\":\"Step\",\"count\":6}")
    rebooted = update(run1, 1, "{\"kind\":\"Reset\"}")
    run2 = update(rebooted, 1, "{\"kind\":\"Step\",\"count\":6}")
    run1.rng != loaded.rng
    and rebooted.rng == loaded.cart_seed
    and run2 == run1
}

# Oracle (M3-B1 fix-up): explicit restore error codes, negative Step/Tick
# counts treated as 0 (no-op), non-halting stale error cleared on next valid
# Step/Tick, and halted VM errors preserved.
expect {
    bad_snap = restore("<<<malformed>>>")
    bad_ver = restore("{\"v_ver\":99}")
    zero_ver = restore("{\"v_ver\":0}")
    loaded = update(init(17), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6005F015600170011206\",\"id\":\"chip8/fixup\"}")
    armed = update(loaded, 1, "{\"kind\":\"Step\",\"count\":2}")
    neg_step = update(armed, 1, "{\"kind\":\"Step\",\"count\":-1}")
    zero_step = update(armed, 1, "{\"kind\":\"Step\",\"count\":0}")
    neg_tick = update(armed, 1, "{\"kind\":\"Tick\",\"count\":-5}")
    zero_tick = update(armed, 1, "{\"kind\":\"Tick\",\"count\":0}")
    default_step = update(armed, 1, "{\"kind\":\"Step\"}")
    default_tick = update(armed, 1, "{\"kind\":\"Tick\"}")
    refused = update(armed, 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FF\",\"profile\":\"unknown\"}")
    refused_neg_step = update(refused, 1, "{\"kind\":\"Step\",\"count\":-1}")
    refused_neg_tick = update(refused, 1, "{\"kind\":\"Tick\",\"count\":-1}")
    cleared_by_step = update(refused, 1, "{\"kind\":\"Step\",\"count\":1}")
    cleared_by_tick = update(refused, 1, "{\"kind\":\"Tick\",\"count\":1}")
    halted_after_step = update(c8_bad, 1, "{\"kind\":\"Step\",\"count\":1}")
    halted_after_tick = update(c8_bad, 1, "{\"kind\":\"Tick\",\"count\":1}")
    bad_snap.halted == Bool.False
    and bad_snap.error == "invalid_snapshot"
    and bad_ver.halted == Bool.False
    and bad_ver.error == "unsupported_snapshot_version"
    and zero_ver.halted == Bool.False
    and zero_ver.error == "unsupported_snapshot_version"
    and neg_step == armed
    and zero_step == armed
    and neg_tick == armed
    and zero_tick == armed
    and default_step.cycles == armed.cycles + 1
    and default_tick.dt == armed.dt - 1
    and refused.error == "unsupported_profile"
    and refused_neg_step == refused
    and refused_neg_tick == refused
    and cleared_by_step.error == ""
    and cleared_by_step.cycles == armed.cycles + 1
    and cleared_by_tick.error == ""
    and cleared_by_tick.dt == armed.dt - 1
    and halted_after_step.error == "invalid_opcode"
    and halted_after_tick.error == "invalid_opcode"
}

# Oracle (M3-B1 fix-up): tickrate 0 maps to default_tickrate (10).
expect {
    loaded_zero = update(init(19), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6001\",\"tickrate\":0}")
    loaded_zero.tickrate == default_tickrate
}

# --- M3-B2 (#31680) Super-CHIP & XO-CHIP conformance tests -----------------

# Oracle (M3-B2 #31680): base "chip8" strictly refuses every SCHIP-only and XO-CHIP-only
# opcode with halted=true error="invalid_opcode" (no silent fallback), while DXY0 remains 0-row no-op.
expect {
    refused_all = List.all(
        [
            "00C2", "00D2", "00FB", "00FC", "00FD", "00FE", "00FF",
            "5122", "5123", "F000", "F101", "F002", "F030", "F03A", "F075", "F085",
        ],
        |op_hex| {
            m = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"${op_hex}\",\"profile\":\"chip8\"}"), 1, "{\"kind\":\"Step\",\"count\":1}")
            m.halted == Bool.True and m.error == "invalid_opcode"
        },
    )
    dxy0_base = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"D010\",\"profile\":\"chip8\"}"), 1, "{\"kind\":\"Step\",\"count\":1}")
    refused_all
    and dxy0_base.halted == Bool.False
    and lit_pixels_count(dxy0_base.fb) == 0
    and get_u8(dxy0_base.v, 15) == 0
}

# Oracle (M3-B2 #31680): SCHIP 1.1 hires (00FF/00FE), bigfont (FX30), 16x16 draw (DXY0),
# edge clipping (no wrap), scroll down/right/left (00CN/00FB/00FC), RPL clamped to V0..V7,
# BNNN uses Vx, 8XY6/8XYE shift Vx in place, FX55/FX65 leave I unchanged, 00FD exits cleanly,
# and XO-CHIP-only opcodes halt with invalid_opcode.
expect {
    # 00FF hires -> 600A (V0=10) -> F030 (I=160+100=260) -> D120 (16x16 at 0,0) -> 00C2 (scroll down 2)
    # -> 00FB (scroll right 4) -> 00FC (scroll left 4) -> 00FE (lores clear) -> 00FD (exit)
    schip_prog = "00FF600AF03061006200A220D12000C200FB00FC630000FE00FD"
    # Sprite at 0x220 = 16 rows of 0xFFFF (32 bytes = 256 lit pixels)
    sprite16 = Str.join_with(List.repeat("FF", 32), "")
    # Pad program to 32 bytes (0x200..0x21F): schip_prog is 26 bytes -> 6 zero bytes
    s_load = update(init(7), 1, "{\"kind\":\"LoadHex\",\"hex\":\"${schip_prog}000000000000${sprite16}\",\"id\":\"schip/test\",\"profile\":\"superchip\"}")
    s_hires = update(s_load, 1, "{\"kind\":\"Step\",\"count\":1}")
    s_bigfont = update(s_hires, 1, "{\"kind\":\"Step\",\"count\":2}")
    s_drawn = update(s_bigfont, 1, "{\"kind\":\"Step\",\"count\":4}")
    s_down = update(s_drawn, 1, "{\"kind\":\"Step\",\"count\":1}")
    s_right = update(s_down, 1, "{\"kind\":\"Step\",\"count\":1}")
    s_left = update(s_right, 1, "{\"kind\":\"Step\",\"count\":1}")
    s_lores = update(s_left, 1, "{\"kind\":\"Step\",\"count\":2}")
    s_exit = update(s_lores, 1, "{\"kind\":\"Step\",\"count\":1}")
    s_snap = snapshot(s_drawn)
    s_restored = restore(s_snap)
    s_refused_xo = List.all(
        ["00D1", "5012", "5013", "F000", "F301", "F002", "F03A"],
        |op_hex| {
            m = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"${op_hex}\",\"profile\":\"superchip\"}"), 1, "{\"kind\":\"Step\",\"count\":1}")
            m.halted == Bool.True and m.error == "invalid_opcode"
        },
    )
    # Clipping check: draw 8x1 sprite 0xFF at x=124, y=0 in hires -> only 4 pixels lit (clipped, not wrapped!)
    s_clip = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FF607C6100A20CD0111208FF\",\"profile\":\"superchip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":5}",
    )
    # SCHIP quirks: RPL clamped to 8 flags (V0..V7), BNNN uses Vx, 8XY6 shifts Vx, FX55 leaves I unchanged
    # 6001..690A sets V0..V9; FA75 stores V0..V7 only; 6000..6900 zeroes V0..V9; FA85 reloads V0..V7 only
    s_rpl = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6001610267086809690AFA7560006100670068006900FA85\",\"profile\":\"superchip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":12}",
    )
    # B210 with V2=0x04 -> PC = 0x210 + 0x04 = 0x214
    s_bnnn = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60016204B210\",\"profile\":\"superchip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":3}",
    )
    # 8016 with V0=0x06, V1=0xFF -> shifts V0 in place (V0=3, VF=0)
    s_shr = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"600661FF8016\",\"profile\":\"superchip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":3}",
    )
    # FX55 leaves I=0x300
    s_fx55 = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"600A610BA300F155\",\"profile\":\"superchip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":4}",
    )
    # Collision check on 16x16 draw twice at same coords -> VF=1, 0 pixels left
    s_coll = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FF60006100A20CD010D010FFFF0000\",\"profile\":\"superchip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":6}",
    )
    # Oversized ROM (>3584B) rejected on superchip
    s_big = update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"${Str.join_with(List.repeat("00", 3585), "")}\",\"profile\":\"superchip\"}")
    s_hires.hires == Bool.True and disp_w(s_hires) == 128 and disp_h(s_hires) == 64
    and s_bigfont.i == bigfont_base + 100
    and lit_pixels_count(s_drawn.fb) == 256
    and get_u8(s_down.fb, 0) == 0 and get_u8(s_down.fb, 2 * 128) == 1
    and get_u8(s_right.fb, 2 * 128 + 3) == 0 and get_u8(s_right.fb, 2 * 128 + 4) == 1
    and get_u8(s_left.fb, 2 * 128) == 1
    and s_lores.hires == Bool.False and lit_pixels_count(s_lores.fb) == 0
    and s_exit.halted == Bool.True and s_exit.error == "exit"
    and Str.contains(s_snap, "\"v_ver\":3")
    and s_restored == s_drawn
    and s_refused_xo
    and lit_pixels_count(s_clip.fb) == 4 and get_u8(s_clip.fb, 0) == 0
    and get_u8(s_rpl.v, 0) == 1 and get_u8(s_rpl.v, 7) == 8 and get_u8(s_rpl.v, 8) == 0 and get_u8(s_rpl.v, 9) == 0
    and s_bnnn.pc == 0x214
    and get_u8(s_shr.v, 0) == 3 and get_u8(s_shr.v, 15) == 0
    and s_fx55.i == 0x300
    and get_u8(s_coll.v, 15) == 1 and lit_pixels_count(s_coll.fb) == 0
    and s_big.error == "rom_too_large"
    and Str.contains(view(s_hires), "\"width\":128,\"height\":64")
}

# Oracle (M3-B2 #31680): XO-CHIP 64 KiB RAM via F000 NNNN, 4-byte skip over F000,
# 5XY2/5XY3 ascending & descending, dual-plane 00E0/00CN/00DN/00FB/00FC/DXYN/DXY0,
# F002 audio pattern, FX3A pitch, RPL V0..V15, XO-CHIP quirks (FX55/FX65 inc I, 8XY6/8XYE
# shift Vy into Vx, BNNN uses V0, sprite wrap), v_ver 3 round-trip, and bounds halts.
expect {
    # F000 1234 -> I=0x1234; 600A -> 610B -> 5012 (save V0,V1 to 0x1234..0x1235) -> 6000 -> 6100
    # -> 5103 (load desc V1=0x0A, V0=0x0B!) -> F002 (load 16-byte audio pattern from I) -> 6244 -> F23A (pitch=0x44)
    # -> F301 (planes=3) -> 6300 -> 6400 -> D341 (draw plane 0 byte 0x0A then plane 1 byte 0x0B at 0,0)
    xo_prog = "F0001234600A610B5012600061005103F0026244F23AF30163006400D341"
    xo_load = update(init(13), 1, "{\"kind\":\"LoadHex\",\"hex\":\"${xo_prog}\",\"id\":\"xo/test\",\"profile\":\"xochip\"}")
    xo_ran = update(xo_load, 1, "{\"kind\":\"Step\",\"count\":14}")
    # Check 4-byte skip over F000 NNNN: 6005 (V0=5) 3005 (SE skips next!) F000 9999 (skipped all 4 bytes!) 6177 (V1=0x77)
    xo_skip = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60053005F00099996177\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":3}",
    )
    # Dual-plane scroll: draw 0xFF on both planes at row 2, scroll plane 1 up 1 (row 1), scroll plane 0 down 1 (row 3)
    xo_dp = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"F30160006102A212D011F20100D1F10100C1FFFF\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":9}",
    )
    # Dual-plane 00E0 clears ONLY active plane
    xo_cls_p1 = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"F30160006100A20ED011F20100E0FFFF\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":7}",
    )
    # XO-CHIP quirks: 8XY6 shifts Vy into Vx; FX55 increments I; sprite wraps mod (64,32)
    xo_fx55 = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6000610A8016A300F155\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":5}",
    )
    xo_wrap = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"623F6300A20AD2311208FF\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":4}",
    )
    # 5XY2 bounds check at 0xFFFF halts mem_out_of_bounds
    xo_oob = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"F000FFFF5012\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":2}",
    )
    # F002 bounds check at 0xFFF8 halts mem_out_of_bounds
    xo_f002_oob = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"F000FFF8F002\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":2}",
    )
    # RPL allows all 16 flags V0..V15 on xochip
    xo_rpl = update(
        update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"69426F99FF7569006F00FF85\",\"profile\":\"xochip\"}"),
        1,
        "{\"kind\":\"Step\",\"count\":6}",
    )
    # ROM >3584B (e.g. 4000B) accepted on xochip!
    xo_big_ok = update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"${Str.join_with(List.repeat("00", 4000), "")}\",\"profile\":\"xochip\"}")
    # v_ver 3 round-trip preserves 64 KiB mem, fb2, planes, audio_pattern, pitch, rpl
    xo_snap = snapshot(xo_ran)
    xo_restored = restore(xo_snap)
    # View encodes plane 0='#', plane 1='+', both='@'
    xo_dp_view = view(xo_dp)
    xo_ran_view = view(xo_ran)
    xo_ran.i == 0x1234
    and get_u8(xo_ran.mem, 0x1234) == 0x0A and get_u8(xo_ran.mem, 0x1235) == 0x0B
    and get_u8(xo_ran.v, 0) == 0x0B and get_u8(xo_ran.v, 1) == 0x0A
    and get_u8(xo_ran.audio_pattern, 0) == 0x0A and get_u8(xo_ran.audio_pattern, 1) == 0x0B
    and xo_ran.pitch == 0x44
    and xo_ran.planes == 3
    and List.len(xo_ran.mem) == 65536
    and get_u8(xo_skip.v, 1) == 0x77 and xo_skip.i == 0
    and get_u8(xo_dp.fb2, 1 * 64) == 1 and get_u8(xo_dp.fb2, 2 * 64) == 0
    and get_u8(xo_dp.fb, 3 * 64) == 1 and get_u8(xo_dp.fb, 2 * 64) == 0
    and lit_pixels_count(xo_cls_p1.fb) == 8 and lit_pixels_count(xo_cls_p1.fb2) == 0
    and get_u8(xo_fx55.v, 0) == 5 and get_u8(xo_fx55.v, 15) == 0
    and xo_fx55.i == 0x302
    and get_u8(xo_wrap.fb, 0) == 1 and get_u8(xo_wrap.fb, 63) == 1
    and xo_oob.halted == Bool.True and xo_oob.error == "mem_out_of_bounds"
    and xo_f002_oob.halted == Bool.True and xo_f002_oob.error == "mem_out_of_bounds"
    and get_u8(xo_rpl.v, 9) == 0x42 and get_u8(xo_rpl.v, 15) == 0x99
    and xo_big_ok.error == "" and List.len(xo_big_ok.cart_rom) == 4000
    and Str.contains(xo_snap, "\"v_ver\":3")
    and xo_restored == xo_ran
    and Str.contains(xo_dp_view, "+") and Str.contains(xo_dp_view, "#")
    and Str.contains(xo_ran_view, "@") and Str.contains(xo_ran_view, "+")
    and Str.contains(records(xo_ran), "\"mem_size\":65536")
    and Str.contains(records(xo_ran), "\"max_rom_bytes\":65024")
}

# Oracle (M3-B2 #31680): Reset preserves immutable profile & reloads bigfont;
# cross-profile restore_into refuses with profile_mismatch without losing active state.
expect {
    base_m = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6042\",\"id\":\"c8/a\",\"profile\":\"chip8\"}"), 1, "step")
    schip_m = update(update(init(2), 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FF600AF030\",\"id\":\"sc/a\",\"profile\":\"superchip\"}"), 1, "{\"kind\":\"Step\",\"count\":3}")
    xo_m = update(update(init(3), 1, "{\"kind\":\"LoadHex\",\"hex\":\"F0002345\",\"id\":\"xo/a\",\"profile\":\"xochip\"}"), 1, "step")
    refused_sc_into_c8 = restore_into_impl(base_m, snapshot(schip_m))
    refused_xo_into_sc = restore_into_impl(schip_m, snapshot(xo_m))
    refused_c8_into_xo = restore_into_impl(xo_m, snapshot(base_m))
    schip_reset = update(schip_m, 1, "reset")
    xo_reset = update(xo_m, 1, "reset")
    refused_sc_into_c8 == { ..base_m, error: "profile_mismatch" }
    and refused_xo_into_sc == { ..schip_m, error: "profile_mismatch" }
    and refused_c8_into_xo == { ..xo_m, error: "profile_mismatch" }
    and schip_reset.cart_profile == "superchip" and schip_reset.hires == Bool.False and get_u8(schip_reset.mem, bigfont_base) == 0x3C
    and xo_reset.cart_profile == "xochip" and xo_reset.hires == Bool.False and xo_reset.planes == 1 and xo_reset.pitch == 64
    and List.len(xo_reset.mem) == 65536 and get_u8(xo_reset.mem, bigfont_base) == 0x3C
}

# Oracle (M3-B2 #31680): remaining quirk parity (8XYE SHL, FX65 I-inc, XO-CHIP BNNN=V0,
# dual-plane 00FB/00FC horizontal scroll, dual-plane DXY0 64-byte sprite, and 4XNN/5XY0/9XY0 4-byte skip).
expect {
    # 801E: V0=0x40, V1=0x81 -> superchip shifts V0 (0x80, VF=0); xochip shifts V1 into V0 (0x02, VF=1)
    shl_sc = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60406181801E\",\"profile\":\"superchip\"}"), 1, "{\"kind\":\"Step\",\"count\":3}")
    shl_xo = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60406181801E\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":3}")
    # FX65: superchip leaves I=0x300; xochip increments I to 0x303 (x=2 -> +3)
    fx65_sc = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"A300F265\",\"profile\":\"superchip\"}"), 1, "{\"kind\":\"Step\",\"count\":2}")
    fx65_xo = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"A300F265\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":2}")
    # XO-CHIP B210 uses V0 (0x02) not V2 (0x08) -> PC = 0x212
    bnnn_xo = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60026208B210\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":3}")
    # Dual-plane 00FB/00FC: draw 0x80 at col 4 on both planes, scroll p0 right 4 (col 8), p1 left 4 (col 0)
    dp_h = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"F30160046100A212D011F10100FBF20100FC8080\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":9}")
    # Dual-plane DXY0 16x16 (planes=3): 32 bytes plane 0 (0xFF..), 32 bytes plane 1 (0x00..) -> fb=256 lit, fb2=0 lit
    p0_32 = Str.join_with(List.repeat("FF", 32), "")
    p1_32 = Str.join_with(List.repeat("00", 32), "")
    dp_dxy0 = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FFF30160006100A20ED0100000${p0_32}${p1_32}\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":6}")
    # 4-byte skip over F000 via 4XNN, 5XY0, 9XY0
    sk_4 = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60014002F00099996155\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":3}")
    sk_5 = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"600761075010F00099996266\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":4}")
    sk_9 = update(update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"600161029010F00099996277\",\"profile\":\"xochip\"}"), 1, "{\"kind\":\"Step\",\"count\":4}")
    get_u8(shl_sc.v, 0) == 0x80 and get_u8(shl_sc.v, 15) == 0
    and get_u8(shl_xo.v, 0) == 0x02 and get_u8(shl_xo.v, 15) == 1
    and fx65_sc.i == 0x300
    and fx65_xo.i == 0x303
    and bnnn_xo.pc == 0x212
    and get_u8(dp_h.fb, 8) == 1 and get_u8(dp_h.fb, 4) == 0
    and get_u8(dp_h.fb2, 0) == 1 and get_u8(dp_h.fb2, 4) == 0
    and lit_pixels_count(dp_dxy0.fb) == 256 and lit_pixels_count(dp_dxy0.fb2) == 0
    and get_u8(sk_4.v, 1) == 0x55 and sk_4.i == 0
    and get_u8(sk_5.v, 2) == 0x66 and sk_5.i == 0
    and get_u8(sk_9.v, 2) == 0x77 and sk_9.i == 0
}

# Oracle (M3-B2 fix-up): malformed JSON command fails closed without running apply_text;
# tampered v_ver 3 fields fail closed with invalid_snapshot.
expect {
    base = update(init(1), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6042\",\"profile\":\"chip8\"}")
    bad_cmd = update(base, 1, "{not json")
    bad_hires = restore("{\"v_ver\":3,\"cart_profile\":\"superchip\",\"hires\":\"yes\"}")
    bad_planes = restore("{\"v_ver\":3,\"cart_profile\":\"xochip\",\"planes\":4}")
    bad_pitch = restore("{\"v_ver\":3,\"cart_profile\":\"xochip\",\"pitch\":256}")
    bad_rpl = restore("{\"v_ver\":3,\"cart_profile\":\"xochip\",\"rpl\":\"ZZ\"}")
    bad_audio = restore("{\"v_ver\":3,\"cart_profile\":\"xochip\",\"audio_pattern\":\"00\"}")
    bad_fb2_hex = restore("{\"v_ver\":3,\"cart_profile\":\"xochip\",\"hires\":false,\"fb2\":\"ZZZZ\"}")
    bad_fb2_len = restore("{\"v_ver\":3,\"cart_profile\":\"xochip\",\"hires\":false,\"fb2\":\"00\"}")
    bad_fb2_schip = restore("{\"v_ver\":3,\"cart_profile\":\"superchip\",\"fb2\":\"00\"}")
    bad_cmd.error == "invalid_command_json"
    and bad_cmd.cart_rom == base.cart_rom
    and bad_hires.error == "invalid_snapshot"
    and bad_planes.error == "invalid_snapshot"
    and bad_pitch.error == "invalid_snapshot"
    and bad_rpl.error == "invalid_snapshot"
    and bad_audio.error == "invalid_snapshot"
    and bad_fb2_hex.error == "invalid_snapshot"
    and bad_fb2_len.error == "invalid_snapshot"
    and bad_fb2_schip.error == "invalid_snapshot"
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

expect {
    start = update(init(1), 1, "challenge")
    paused = update(start, 1, "pause")
    forced = update(paused, 1, "{\"kind\":\"RunFrame\",\"force\":true}")
    playing = update(update(forced, 1, "resume"), 1, "runframe")
    update(paused, 1, "runframe") == paused
    and forced.chal_used == default_tickrate
    and playing.chal_used == default_tickrate * 2
    and update(playing, 1, "restart").cycles == playing.cycles
    and update(playing, 1, "{\"kind\":\"Eject\"}").cart_id == playing.cart_id
    and restore(snapshot(playing)) == playing
}
