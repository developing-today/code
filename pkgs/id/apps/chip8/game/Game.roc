import lib.RocText
import lib.RocJson
import lib.Screen
import rng.Rng

# CHIP-8 Bytecode VM & Debugger (pure Roc, zero floats, zero traps).
#
# - 4096-byte RAM with standard 5-byte hex fontset at 0x050..0x09F
# - 16 x 8-bit registers V0..VF, 12-bit index register I, PC starting at 0x200
# - 16-entry call stack with clean overflow/underflow halt diagnostics
# - 64x32 monochrome framebuffer rendered as Screen JSON v1 (64x32)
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
help_guide = "Help (?/help): demo [1|2|3] load built-in ROM | next cycle demo | run (60 steps + 1 tick) | runframe (bounded tickrate) | step (1 instr) | tick (timers) | pause/stop | resume/play | key <0-f> / keyup <0-f> | load <hex> | reset/restart (same ROM) | eject | JSON: LoadHex, Step, Tick, RunFrame, KeyDown, KeyUp, Pause, Resume, Reset, Restart, Eject, Help"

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
        cart_id: "",
        cart_digest: "",
        cart_profile: "chip8",
        cart_rom: [],
        cart_seed: rng,
        running: Bool.False,
        tickrate: default_tickrate,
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
        step_n(model, count)
    } else if kind == "Tick" {
        raw_count = count_field(cmd, "count", 1)
        count = if raw_count > max_tick_burst { max_tick_burst } else { raw_count }
        tick_timers(model, count)
    } else if kind == "RunFrame" {
        run_frame(model, RocJson.get_bool_or(cmd, "force", Bool.False))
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
    { ..loaded, demo: n }
}

apply_text : Model, Str -> Model
apply_text = |model, ev| {
    trimmed = trim_ascii(ev)
    if trimmed == "help" or trimmed == "?" {
        model
    } else if trimmed == "step" {
        step_one(model)
    } else if trimmed == "run" {
        # One legacy arcade frame burst: 60 instructions and one 60 Hz tick.
        tick_timers(step_n(model, 60), 1)
    } else if trimmed == "runframe" {
        run_frame(model, Bool.False)
    } else if trimmed == "pause" or trimmed == "stop" {
        { ..model, running: Bool.False }
    } else if trimmed == "resume" or trimmed == "play" {
        resume_vm(model)
    } else if trimmed == "demo" {
        load_demo(model, 1)
    } else if trimmed == "demo 1" or trimmed == "demo 2" or trimmed == "demo 3" {
        load_demo(model, if trimmed == "demo 1" { 1 } else if trimmed == "demo 2" { 2 } else { 3 })
    } else if trimmed == "next" {
        load_demo(model, model.demo % 3 + 1)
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
    } else if trimmed == "reset" or trimmed == "restart" {
        reset_same_rom(model)
    } else if trimmed == "eject" {
        eject_cart(model)
    } else if trimmed == "load" {
        load_hex_rom(model, "")
    } else if Str.starts_with(trimmed, "load ") {
        hex_bytes = List.drop_first(Str.to_utf8(trimmed), 5)
        load_hex_rom(model, RocText.text_of(hex_bytes))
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
        base = init(model.cart_seed)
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
load_hex_rom_meta = |model, text, cart_id, cart_digest, profile, tickrate|
    if profile != "" and profile != "chip8" {
        { ..model, error: "unsupported_profile" }
    } else {
        match decode_rom_hex(text) {
            Err(InvalidHex) => { ..model, error: "invalid_rom_hex" }
            Err(TooLarge) => { ..model, error: "rom_too_large" }
            Ok(rom) => {
                base = init(model.rng)
                {
                    ..base,
                    mem: write_bytes(base.mem, rom_base, rom),
                    cart_id: cart_id,
                    cart_digest: cart_digest,
                    cart_profile: "chip8",
                    cart_rom: rom,
                    cart_seed: base.rng,
                    running: Bool.False,
                    tickrate: clamp_tickrate(tickrate),
                }
            }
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
halt_with = |model, err| { ..model, halted: Bool.True, running: Bool.False, error: err }

step_one : Model -> Model
step_one = |model|
    if model.halted {
        model
    } else {
        cleared = if model.error == "" { model } else { { ..model, error: "" } }
        if cleared.pc + 1 >= mem_size {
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
            { runs: List.append(acc.runs, { text: RocText.text_of(acc.cur), style: st }), cur: [ch], cur_lit: is_lit }
        }
    })
    if List.is_empty(done.cur) {
        done.runs
    } else {
        st = if done.cur_lit { lit_style } else { dark_style }
        List.append(done.runs, { text: RocText.text_of(done.cur), style: st })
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
        if model.halted and model.error != "" {
            "halted_${model.error}"
        } else if model.halted {
            "halted"
        } else {
            "running"
        }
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
            { key: "supported_profiles", value: RocJson.Array([RocJson.String("chip8")]) },
            { key: "arcade_score", value: RocJson.Number((lit * 10 + model.cycles).to_str()) },
            { key: "goal", value: RocJson.String("demo 1|2|3 or next, run frames, key <hex> on the keypad, load <hex> for your own ROM") },
            { key: "commands", value: RocJson.String("[Demo demo] [Next next] [Run run] [Step step] [Tick tick] [Pause pause] [Resume resume] [Reset reset] [Eject eject] [Help help/?] key <0-f> keyup <0-f>") },
            { key: "help", value: RocJson.String(help_guide) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("chip8") },
                    { key: "result_kind", value: RocJson.String("completion") },
                    { key: "players", value: RocJson.Array([RocJson.String("vm")]) },
                    { key: "score", value: RocJson.Number(model.cycles.to_str()) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String("CHIP-8 pc=${model.pc.to_str()} cycles=${model.cycles.to_str()} lit=${lit.to_str()}") },
                ]),
            },
        ]),
    )
}

# Pure VM: timer ticks and execution bursts are driven explicitly by the host.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "v_ver", value: RocJson.Number("2") },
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
    ]),
)

restore : Str -> Model
restore = |text|
    match RocJson.decode(text) {
        Err(_) => { ..init(0), error: "invalid_snapshot" }
        Ok(doc) => {
            ver = u64_field(doc, "v_ver", 0)
            if ver != 1 and ver != 2 {
                { ..init(0), error: "unsupported_snapshot_version" }
            } else {
                raw_profile = if ver == 2 { RocJson.get_string_or(doc, "cart_profile", "chip8") } else { "chip8" }
                if raw_profile != "" and raw_profile != "chip8" {
                    { ..init(0), error: "unsupported_profile" }
                } else {
                    raw_cart_rom_hex = if ver == 2 { RocJson.get_string_or(doc, "cart_rom", "") } else { "" }
                    cart_rom_res = if raw_cart_rom_hex == "" { Ok([]) } else { decode_rom_hex(raw_cart_rom_hex) }
                    match cart_rom_res {
                        Err(TooLarge) => { ..init(0), error: "rom_too_large" }
                        Err(InvalidHex) => { ..init(0), error: "invalid_rom_hex" }
                        Ok(cart_rom) => {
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
                            halted = RocJson.get_bool_or(doc, "halted", Bool.False)
                            raw_running = if ver == 2 { RocJson.get_bool_or(doc, "running", Bool.False) } else { Bool.False }
                            running = raw_running and !halted and !List.is_empty(cart_rom)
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
                                halted: halted,
                                error: RocJson.get_string_or(doc, "error", ""),
                                rng: u64_field(doc, "rng", 2685821657736338717),
                                demo: u64_field(doc, "demo", 0) % 4,
                                cart_id: if ver == 2 { RocJson.get_string_or(doc, "cart_id", "") } else { "" },
                                cart_digest: if ver == 2 { RocJson.get_string_or(doc, "cart_digest", "") } else { "" },
                                cart_profile: "chip8",
                                cart_rom: cart_rom,
                                cart_seed: if ver == 2 { u64_field(doc, "cart_seed", u64_field(doc, "rng", 2685821657736338717)) } else { u64_field(doc, "rng", 2685821657736338717) },
                                running: running,
                                tickrate: clamp_tickrate(if ver == 2 { u64_field(doc, "tickrate", default_tickrate) } else { default_tickrate }),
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

# Oracle (M3-B1 #31684): Unsupported profiles ("superchip", "xochip"), invalid hex,
# and oversized ROMs (>3584B) fail closed non-destructively without mutating VM state.
expect {
    loaded = update(init(9), 1, "{\"kind\":\"LoadHex\",\"hex\":\"6042\",\"id\":\"chip8/base\"}")
    stepped = update(loaded, 1, "step")
    refused_schip = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FF\",\"profile\":\"superchip\"}")
    refused_xochip = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"5AB2\",\"profile\":\"xochip\"}")
    refused_hex = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"ZZZZ\"}")
    big_hex = Str.join_with(List.repeat("00", mem_size - rom_base + 1), "")
    refused_big = update(stepped, 1, "{\"kind\":\"LoadHex\",\"hex\":\"${big_hex}\"}")
    refused_schip == { ..stepped, error: "unsupported_profile" }
    and refused_xochip == { ..stepped, error: "unsupported_profile" }
    and refused_hex == { ..stepped, error: "invalid_rom_hex" }
    and refused_big == { ..stepped, error: "rom_too_large" }
    and get_u8(refused_schip.v, 0) == 0x42
    and refused_schip.cart_id == "chip8/base"
    and refused_schip.cart_profile == "chip8"
}

# Oracle (M3-B1 #31684): v_ver 2 snapshot round-trips lifecycle metadata + cart_rom,
# v_ver 1 snapshots restore backward-compatibly with safe defaults, and unsupported
# profile snapshots are refused without running.
expect {
    loaded = update(init(11), 1, "{\"kind\":\"LoadHex\",\"hex\":\"60090000\",\"id\":\"chip8/zpad\",\"digest\":\"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789\",\"tickrate\":15}")
    running = update(update(loaded, 1, "resume"), 1, "step")
    snap_v2 = snapshot(running)
    restored_v2 = restore(snap_v2)
    v1_doc = "{\"v_ver\":1,\"mem\":\"\",\"v\":[7],\"i\":16,\"pc\":512,\"stack\":[],\"dt\":2,\"st\":1,\"keys\":\"\",\"fb\":\"\",\"cycles\":3,\"halted\":false,\"error\":\"\",\"rng\":42,\"demo\":0}"
    restored_v1 = restore(v1_doc)
    bad_prof = restore("{\"v_ver\":2,\"cart_profile\":\"superchip\"}")
    bad_xochip = restore("{\"v_ver\":2,\"cart_profile\":\"xochip\"}")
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
    and bad_xochip.error == "unsupported_profile"
    and Str.contains(records(running), "\"cart_id\":\"chip8/zpad\"")
    and Str.contains(records(running), "\"supported_profiles\":[\"chip8\"]")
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
    refused = update(armed, 1, "{\"kind\":\"LoadHex\",\"hex\":\"00FF\",\"profile\":\"superchip\"}")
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

