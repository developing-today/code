import ember.Engine
import econ.Currency
import json.JsonText
import lib.RocText

## Ember Engine — an unfolding pure-Roc text incremental game inspired by
## A Dark Room, Candy Box, and Universal Paperclips.
##
## Wraps:
## - id-ember-engine (Engine.roc): kiln, fuel, bellows, ore, wood, ingots,
##   and portable EE1 engine snapshots.
## - id-economy (Currency.roc): conserved integer minor-unit ledger for SCR,
##   IRN, GLS, COL, and REL across treasury, hearth, and beacon escrow accounts.

Model : {
    seed : U64,
    rng : U64,
    eng : Engine.State,
    ingots_spent : U64,
    bank : Currency.Bank,
    phase : U64,
    warmth : U64,
    max_warmth : U64,
    embers : U64,
    traps : U64,
    huts : U64,
    smelters : U64,
    forges : U64,
    workers_total : U64,
    w_gather : U64,
    w_fuel : U64,
    w_smith : U64,
    w_scout : U64,
    expeditions : U64,
    relics_found : U64,
    beacon_frame : Bool,
    beacon_lens : Bool,
    beacon_core : Bool,
    beacon_lit : Bool,
    prestige : U64,
    victory_count : U64,
    # Prestige/victories carried in an EE2 snapshot header after a
    # full-tape reset cleared the tape that used to encode them.
    base_prestige : U64,
    base_victory : U64,
    # Assist debt: every `hint` adds 1 (cap max_hint_debt, -25 score
    # each). It survives reset/restart/quit/seed/prestige and is carried
    # in the EE3 snapshot header (base_hint_debt) once the tape clears,
    # so it cannot be laundered away. `relief` eases the run after a
    # loss (+10 warmth/+5 embers per level, cap 3, cleared by a win);
    # `losses` counts lost runs (-50 score each, penalty capped).
    hint_debt : U64,
    relief : U64,
    losses : U64,
    ended : Bool,
    base_hint_debt : U64,
    base_relief : U64,
    base_losses : U64,
    events : List(Str),
    command_log : List(Str),
    notice : Str,
    inspect : Str,
}

Game := {}.{
    State : Model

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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants & Safe Integer Helpers
# ---------------------------------------------------------------------------

max_seed : U64
max_seed = 1000000

treasury_reserve : U64
treasury_reserve = 1000000

resource_cap : U64
resource_cap = 9999

max_warmth_cap : U64
max_warmth_cap = 100

max_traps : U64
max_traps = 5

max_huts : U64
max_huts = 3

max_smelters : U64
max_smelters = 2

max_forges : U64
max_forges = 1

max_command_log : U64
max_command_log = 2000

max_event_log : U64
max_event_log = 16

max_hint_debt : U64
max_hint_debt = 20

max_relief : U64
max_relief = 3

max_losses : U64
max_losses = 20

currency_codes : List(Str)
currency_codes = ["SCR", "IRN", "GLS", "COL", "REL"]

add_cap : U64, U64, U64 -> U64
add_cap = |n, delta, cap| {
    if n >= cap or delta >= cap - n {
        cap
    } else {
        n + delta
    }
}

sub_clamp : U64, U64 -> U64
sub_clamp = |n, delta| {
    if delta >= n { 0 } else { n - delta }
}

step_rng : U64 -> U64
step_rng = |seed| {
    s = if seed == 0 { 2685821657736338717.U64 } else { seed }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

parse_canonical_u64 : Str -> Try(U64, [Invalid])
parse_canonical_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or List.len(bytes) > 20 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

# ---------------------------------------------------------------------------
# Conserved Economy Helpers (id-economy Currency.Bank)
# ---------------------------------------------------------------------------

register_and_mint : Currency.Bank, Str, Str -> Currency.Bank
register_and_mint = |bank, code, sym| {
    spec : Currency.CurrencySpec
    spec = { code, decimals: 0, symbol: sym }
    b1 = match Currency.register_currency(bank, spec) {
        Ok(nb) => nb
        Err(_) => bank
    }
    match Currency.mint(b1, code, "treasury", treasury_reserve, "init reserve") {
        Ok(nb) => nb
        Err(_) => b1
    }
}

init_bank : Currency.Bank
init_bank = {
    b0 = Currency.empty
    b1 = register_and_mint(b0, "SCR", "")
    b2 = register_and_mint(b1, "IRN", "")
    b3 = register_and_mint(b2, "GLS", "")
    b4 = register_and_mint(b3, "COL", "")
    register_and_mint(b4, "REL", "")
}

hearth_bal : Currency.Bank, Str -> U64
hearth_bal = |bank, code| Currency.balance_of(bank, "hearth", code)

beacon_bal : Currency.Bank, Str -> U64
beacon_bal = |bank, code| Currency.balance_of(bank, "beacon", code)

treasury_bal : Currency.Bank, Str -> U64
treasury_bal = |bank, code| Currency.balance_of(bank, "treasury", code)

grant_res : Currency.Bank, Str, U64, Str -> Currency.Bank
grant_res = |bank, code, amount, memo| {
    if amount == 0 {
        bank
    } else {
        cur = hearth_bal(bank, code)
        room = sub_clamp(resource_cap, cur)
        avail = treasury_bal(bank, code)
        give0 = if amount < room { amount } else { room }
        give = if give0 < avail { give0 } else { avail }
        if give == 0 {
            bank
        } else {
            match Currency.transfer(bank, code, "treasury", "hearth", give, memo) {
                Ok(nb) => nb
                Err(_) => bank
            }
        }
    }
}

spend_res : Currency.Bank, Str, U64, Str -> Try(Currency.Bank, [Insufficient])
spend_res = |bank, code, amount, memo| {
    if amount == 0 {
        Ok(bank)
    } else {
        match Currency.transfer(bank, code, "hearth", "treasury", amount, memo) {
            Ok(nb) => Ok(nb)
            Err(_) => Err(Insufficient)
        }
    }
}

escrow_res : Currency.Bank, Str, U64, Str -> Try(Currency.Bank, [Insufficient])
escrow_res = |bank, code, amount, memo| {
    if amount == 0 {
        Ok(bank)
    } else {
        match Currency.transfer(bank, code, "hearth", "beacon", amount, memo) {
            Ok(nb) => Ok(nb)
            Err(_) => Err(Insufficient)
        }
    }
}

avail_ingots : Model -> U64
avail_ingots = |m| sub_clamp(m.eng.ingots, m.ingots_spent)

workers_assigned : Model -> U64
workers_assigned = |m| {
    add_cap(
        add_cap(m.w_gather, m.w_fuel, resource_cap),
        add_cap(m.w_smith, m.w_scout, resource_cap),
        resource_cap,
    )
}

workers_idle : Model -> U64
workers_idle = |m| sub_clamp(m.workers_total, workers_assigned(m))

# Embers are the relight reserve: a cold hearth relights only by spending
# them (normal stoking banks more). Cold with too few embers loses the run.
relight_cost : Model -> U64
relight_cost = |m| 5 + (if m.prestige > 5 { 5 } else { m.prestige })

is_lost : Model -> Bool
is_lost = |m| !m.beacon_lit and m.warmth == 0 and m.embers < relight_cost(m)

# Prestige escalation: each prestige run needs a hotter Beacon ignition.
ignite_req_for : U64 -> U64
ignite_req_for = |prestige| 40 + (if prestige > 4 { 4 } else { prestige }) * 5

ignite_warmth_req : Model -> U64
ignite_warmth_req = |m| ignite_req_for(m.prestige)

phase_name : U64 -> Str
phase_name = |p| {
    if p <= 1 { "hearth" }
    else if p == 2 { "workshop" }
    else if p == 3 { "expeditions" }
    else { "beacon" }
}

phase_title : U64 -> Str
phase_title = |p| {
    if p <= 1 { "I. Hearth" }
    else if p == 2 { "II. Workshop & Gatherers" }
    else if p == 3 { "III. Expeditions" }
    else { "IV. Signal Beacon" }
}

# ---------------------------------------------------------------------------
# Initialization & Logging
# ---------------------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    clean_seed = seed % max_seed
    rng0 = if clean_seed == 0 { 2685821657736338717.U64 } else { step_rng(clean_seed) }
    {
        seed: clean_seed,
        rng: rng0,
        eng: Engine.start({}),
        ingots_spent: 0,
        bank: init_bank,
        phase: 1,
        warmth: 20,
        max_warmth: max_warmth_cap,
        embers: 10,
        traps: 0,
        huts: 0,
        smelters: 0,
        forges: 0,
        workers_total: 0,
        w_gather: 0,
        w_fuel: 0,
        w_smith: 0,
        w_scout: 0,
        expeditions: 0,
        relics_found: 0,
        beacon_frame: Bool.False,
        beacon_lens: Bool.False,
        beacon_core: Bool.False,
        beacon_lit: Bool.False,
        prestige: 0,
        victory_count: 0,
        base_prestige: 0,
        base_victory: 0,
        hint_debt: 0,
        relief: 0,
        losses: 0,
        ended: Bool.False,
        base_hint_debt: 0,
        base_relief: 0,
        base_losses: 0,
        events: ["A dim ember sleeps in the hearth. Stoke it to wake the dark."],
        command_log: [],
        notice: "Cold dim hearth. Type 'gather', then 'stoke'; 'hint' names the goal.",
        inspect: "",
    }
}

# A fresh run at a prestige level: bonus starting warmth/embers, with the
# colder-ash / hotter-ignite escalation carried by `prestige` itself.
# `relief` is the loss-easing level: each lost run restarted adds +10
# starting warmth and +5 embers (cap max_relief), cleared by a win.
fresh_run : U64, U64, U64, U64 -> Model
fresh_run = |seed, prestige, victory_count, relief| {
    {
        ..init(seed),
        prestige,
        victory_count,
        relief,
        warmth: add_cap(add_cap(20, prestige * 15, max_warmth_cap), relief * 10, max_warmth_cap),
        embers: add_cap(add_cap(10, prestige * 15, resource_cap), relief * 5, resource_cap),
    }
}

# Persistent carry-over after leaving a run: a lost run eases the next
# one (relief +1, losses +1); a won run clears relief (win escalates
# via prestige instead). Hint debt always carries.
relief_after : Model -> U64
relief_after = |m| {
    if is_lost(m) {
        if m.relief >= max_relief { max_relief } else { m.relief + 1 }
    } else if m.beacon_lit {
        0
    } else {
        m.relief
    }
}

losses_after : Model -> U64
losses_after = |m| {
    if is_lost(m) and m.losses < max_losses { m.losses + 1 } else { m.losses }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

push_event : Model, Str -> Model
push_event = |m, msg| {
    combined = List.append(m.events, msg)
    len = List.len(combined)
    trimmed = if len > max_event_log {
        List.drop_first(combined, len - max_event_log)
    } else {
        combined
    }
    { ..m, events: trimmed }
}

record_cmd : Model, Str -> Model
record_cmd = |m, cmd| {
    if List.len(m.command_log) >= max_command_log {
        m
    } else {
        # Sanitize delimiter bytes so snapshot tape never contains ':' or ';'
        clean = List.fold(Str.to_utf8(cmd), [], |acc, b| {
            if b == 58 or b == 59 or b < 32 or b > 126 { acc } else { List.append(acc, b) }
        })
        safe = match Str.from_utf8(clean) {
            Ok(s) => s
            Err(_) => ""
        }
        if safe == "" { m } else { { ..m, command_log: List.append(m.command_log, safe) } }
    }
}

sync_phase : Model -> Model
sync_phase = |m| {
    m1 = if m.phase < 2 and m.eng.kiln {
        push_event({ ..m, phase: 2 }, "Phase II unlocked: Workshop & Gatherers! 2 survivors arrived.")
    } else {
        m
    }
    m2 = if m1.phase < 3 and (m1.forges > 0 or Engine.milestone(m1.eng)) {
        push_event({ ..m1, phase: 3 }, "Phase III unlocked: Expeditions beyond the ridge!")
    } else {
        m1
    }
    if m2.phase < 4 and (m2.expeditions >= 2 or (hearth_bal(m2.bank, "REL") >= 2 and hearth_bal(m2.bank, "COL") >= 1) or m2.beacon_frame or m2.beacon_lens or m2.beacon_core) {
        push_event({ ..m2, phase: 4 }, "Phase IV unlocked: Assemble and ignite the Signal Beacon!")
    } else {
        m2
    }
}

# ---------------------------------------------------------------------------
# Entrypoints: update / stdio_update
# ---------------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    # Canonicalise word aliases / button labels / spacing BEFORE dispatch
    # and before recording, so every spelling of a command replays as the
    # one canonical tape entry (legacy alias tapes still restore: see
    # restore, which compares against the canonicalised tape).
    cmd = canonical_cmd(raw)
    parts = non_empty_parts(cmd)
    if cmd == "" {
        { ..m, notice: "ERROR: No command given. Type 'hint' for the goal, or 'help'." }
    } else if !valid_cmd(parts) {
        # Junk / wrong arity / out-of-range argument: ERROR with zero
        # state change (notice only; inspect and tape untouched), so
        # malformed input can neither mutate nor be replayed.
        { ..m, notice: error_text(cmd, parts) }
    } else if cmd == "reset" {
        # Reset restarts the run but preserves hint debt, losses, and
        # victories. A lost run eases the next (relief +1); resetting a
        # WON run escalates like `next` (prestige +1, offset scout RNG)
        # instead of replay-farming the identical board for victories.
        # The prior tape is kept and "reset" is appended so snapshot
        # replay reconstructs the carry-over. A full tape starts a fresh
        # log, but then carry-over moves into the EE2/EE3 snapshot header
        # (base_*) so restore still reconstructs it exactly.
        full = List.len(m.command_log) >= max_command_log
        log = if full { [] } else { List.append(m.command_log, "reset") }
        next_p = if m.beacon_lit { m.prestige + 1 } else { m.prestige }
        relief2 = relief_after(m)
        losses2 = losses_after(m)
        base = fresh_run(m.seed, next_p, m.victory_count, relief2)
        rng2 = if m.beacon_lit {
            List.fold(List.repeat(0.U8, next_p), base.rng, |r, _| step_rng(r))
        } else {
            base.rng
        }
        kept = if m.beacon_lit {
            ", prestige ${next_p.to_str()} (win escalates)"
        } else if m.prestige > 0 {
            ", prestige ${m.prestige.to_str()} kept"
        } else {
            ""
        }
        ease = if is_lost(m) { " Relief ${relief2.to_str()}: +${(relief2 * 10).to_str()} warmth, +${(relief2 * 5).to_str()} embers." } else { "" }
        debt = if m.hint_debt > 0 { " Hint debt ${m.hint_debt.to_str()} kept." } else { "" }
        {
            ..base,
            rng: rng2,
            hint_debt: m.hint_debt,
            losses: losses2,
            command_log: log,
            base_prestige: if full { next_p } else { m.base_prestige },
            base_victory: if full { m.victory_count } else { m.base_victory },
            base_hint_debt: if full { m.hint_debt } else { m.base_hint_debt },
            base_relief: if full { relief2 } else { m.base_relief },
            base_losses: if full { losses2 } else { m.base_losses },
            notice: "Hearth reset (seed ${m.seed.to_str()}${kept}).${ease}${debt} 'hint' names the goal.",
        }
    } else {
        match parts {
            ["seed", raw_seed] => match parse_canonical_u64(raw_seed) {
                Ok(n) => {
                    # A fresh seed clears prestige/victories, but hint
                    # debt (and loss relief/losses) carry over, so
                    # reseeding cannot launder assist debt. The cleared
                    # tape moves carry-over into the EE3 header (base_*).
                    relief2 = relief_after(m)
                    losses2 = losses_after(m)
                    fresh = fresh_run(n % max_seed, 0, 0, relief2)
                    debt = if m.hint_debt > 0 { " Hint debt ${m.hint_debt.to_str()} kept." } else { "" }
                    {
                        ..fresh,
                        hint_debt: m.hint_debt,
                        losses: losses2,
                        base_hint_debt: m.hint_debt,
                        base_relief: relief2,
                        base_losses: losses2,
                        notice: "Seed set to ${fresh.seed.to_str()}. New ember (prestige cleared).${debt}",
                    }
                }
                Err(_) => { ..m, notice: "ERROR: Usage: seed <non-negative integer>" }
            }
            _ =>
                if List.len(m.command_log) >= max_command_log {
                    { ..m, notice: "Command tape full (${max_command_log.to_str()}). Type 'reset' or 'seed <n>' for a new tape." }
                } else {
                    next = dispatch(m, cmd, parts)
                    record_cmd(sync_phase(next), cmd)
                }
        }
    }
}

# Same path as update, so stdio "records" toggles and is taped exactly
# like the text/terminal spelling (it used to stick open, untaped).
stdio_update : Model, Str -> Model
stdio_update = |m, line| update(m, 1, line)

non_empty_parts : Str -> List(Str)
non_empty_parts = |cmd| List.keep_if(Str.split_on(cmd, " "), |p| p != "")

toggle_inspect : Model, Str, Str -> Model
toggle_inspect = |m, target, open_msg| {
    if m.inspect == target {
        { ..m, inspect: "", notice: "Returned to hearth view." }
    } else {
        { ..m, inspect: target, notice: open_msg }
    }
}

# Canonical spelling for every alias, button label, and spacing variant.
# Applied in update before dispatch/recording and in restore before the
# tape comparison, so legacy tapes recorded with aliases ("s", "g", "inv",
# "wait", "b kiln") restore to the same state as canonical tapes.
canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    # A bracketed label ("[build kiln]", "[Gather]") is the same command
    # as its plain verbatim label; strip one bracket pair, then fold case.
    trimmed = Str.trim(raw)
    bytes = Str.to_utf8(trimmed)
    unbracketed = if List.len(bytes) >= 2 and List.first(bytes) == Ok(91.U8) and List.last(bytes) == Ok(93.U8) {
        match Str.from_utf8(List.drop_first(List.take_first(bytes, List.len(bytes) - 1), 1)) {
            Ok(inner) => inner
            Err(_) => trimmed
        }
    } else {
        trimmed
    }
    parts = non_empty_parts(RocText.lowercase(unbracketed))
    match parts {
        ["s"] | ["stoke"] | ["warm"] => "stoke"
        ["g"] | ["gather"] | ["collect"] => "gather"
        ["f"] | ["fuel"] | ["split"] => "fuel"
        ["w"] | ["t"] | ["wait"] | ["tick"] => "advance 1"
        ["advance"] => "advance 4"
        ["advance", n] | ["wait", n] | ["tick", n] => "advance ${n}"
        ["b", item] | ["build", item] => "build ${item}"
        ["c", "irn"] | ["craft", "irn"] => "craft iron"
        ["c", "gls"] | ["craft", "gls"] => "craft glass"
        ["c", "col"] | ["c", "coils"] | ["craft", "col"] | ["craft", "coils"] => "craft coil"
        ["c", item] | ["craft", item] => "craft ${item}"
        ["exp"] | ["expedition"] | ["scout"] => "scout short"
        ["exp", depth] | ["expedition", depth] | ["scout", depth] => "scout ${depth}"
        ["inv"] | ["status"] | ["ledger"] => "ledger"
        ["?"] | ["help"] => "help"
        ["h"] | ["hint"] => "hint"
        ["n"] | ["next"] => "next"
        ["p"] | ["prestige"] => "prestige"
        ["restart"] | ["reset"] => "reset"
        ["trade", "scrap"] => "trade relic"
        _ => Str.join_with(parts, " ")
    }
}

# Syntactic validity of a canonical command: exact arity, known argument
# words, and numeric arguments in range. State-dependent refusals
# (unaffordable, locked phase, capped) are NOT junk and keep their
# explanatory notices in dispatch; everything rejected here is an ERROR
# with zero state change and no tape entry.
valid_cmd : List(Str) -> Bool
valid_cmd = |parts| {
    match parts {
        ["stoke"] | ["gather"] | ["fuel"] | ["hint"] | ["next"] | ["prestige"]
        | ["ignite"] | ["quit"] | ["reset"] | ["help"] | ["legend"]
        | ["ledger"] | ["graph"] | ["records"] | ["beacon"] | ["salvage"] => Bool.True
        ["advance", n] => match parse_canonical_u64(n) {
            Ok(v) => v >= 1 and v <= 60
            Err(_) => Bool.False
        }
        ["salvage", n] => match parse_canonical_u64(n) {
            Ok(v) => v >= 1 and v <= 20
            Err(_) => Bool.False
        }
        ["seed", n] => match parse_canonical_u64(n) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        }
        ["build", item] => item == "kiln" or item == "bellows" or item == "trap" or item == "hut" or item == "smelter" or item == "forge"
        ["craft", item] => item == "iron" or item == "glass" or item == "coil"
        ["trade", item] => item == "relic" or item == "iron"
        ["scout", depth] => depth == "short" or depth == "deep"
        ["beacon", part] => part == "frame" or part == "lens" or part == "core"
        ["assign", role] => role == "gather" or role == "fuel" or role == "smith" or role == "scout" or role == "idle"
        ["assign", role, n] => {
            role_ok = role == "gather" or role == "fuel" or role == "smith" or role == "scout" or role == "idle"
            n_ok = match parse_canonical_u64(n) {
                Ok(v) => v >= 1 and v <= 8
                Err(_) => Bool.False
            }
            role_ok and n_ok
        }
        _ => Bool.False
    }
}

error_text : Str, List(Str) -> Str
error_text = |cmd, parts| {
    match parts {
        ["build"] | ["build", _] => "ERROR: Usage: build kiln|bellows|trap|hut|smelter|forge"
        ["craft"] | ["craft", _] => "ERROR: Usage: craft iron|glass|coil"
        ["trade"] | ["trade", _] => "ERROR: Usage: trade relic|iron"
        ["assign"] | ["assign", _] | ["assign", _, _] => "ERROR: Usage: assign <gather|fuel|smith|scout|idle> [1..8]"
        ["scout", _] => "ERROR: Usage: scout [short|deep]"
        ["beacon", _] => "ERROR: Usage: beacon frame|lens|core"
        ["advance", _] => "ERROR: Usage: advance <1..60>"
        ["salvage", _] => "ERROR: Usage: salvage [1..20]"
        ["seed"] | ["seed", _] => "ERROR: Usage: seed <non-negative integer>"
        _ => "ERROR: Unknown command '${cmd}'. Type 'help', or 'hint' for the next goal."
    }
}

# ---------------------------------------------------------------------------
# Command Dispatch
# ---------------------------------------------------------------------------

dispatch : Model, Str, List(Str) -> Model
dispatch = |m, cmd, parts| {
    if cmd == "help" or cmd == "?" {
        toggle_inspect(m, "help", "Command reference open. Type 'help' to close.")
    } else if cmd == "legend" {
        toggle_inspect(m, "legend", "Phase legend open. Type 'legend' to close.")
    } else if cmd == "ledger" or cmd == "inv" or cmd == "status" {
        toggle_inspect(m, "ledger", "Conserved ledger open. Type 'ledger' to close.")
    } else if cmd == "graph" {
        toggle_inspect(m, "graph", "Graph triples open. Type 'graph' to close.")
    } else if cmd == "records" {
        toggle_inspect(m, "records", "JSON records exported.")
    } else if cmd == "beacon" and m.inspect != "beacon" {
        { ..m, inspect: "beacon", notice: "Beacon blueprint open. Type 'beacon' to close." }
    } else if cmd == "beacon" {
        { ..m, inspect: "", notice: "Returned to hearth view." }
    } else if is_lost(m) and cmd != "hint" and cmd != "next" {
        # Lost run: only inspection, hint/next, reset, and seed still work.
        { ..m, inspect: "", notice: "ASH COLD - RUN LOST (grade F). 'reset' restarts eased (relief +1), hint debt kept; 'seed <n>' starts fresh." }
    } else if m.ended and cmd != "hint" and cmd != "next" {
        # Quit run: only inspection, hint/next, reset, and seed still work.
        { ..m, inspect: "", notice: "RUN ENDED by quit. 'reset' restarts, hint debt kept; 'seed <n>' starts fresh." }
    } else if m.warmth == 0 and cmd != "stoke" and cmd != "hint" and cmd != "next" and cmd != "quit" {
        # Cold hearth stops ALL active work, not just idle production:
        # building/crafting/trading cold used to progress the workshop
        # for free while gather/advance were blocked.
        { ..m, inspect: "", notice: "Hearth is cold - idle work stopped. 'stoke' relights for ${relight_cost(m).to_str()} embers (have ${m.embers.to_str()})." }
    } else {
        # Clear inspect screen on active commands
        active = if m.inspect != "" { { ..m, inspect: "" } } else { m }
        match parts {
            ["stoke"] | ["s"] => do_stoke(active)
            ["gather"] | ["g"] => do_gather(active)
            ["fuel"] | ["f"] => do_fuel(active)
            ["wait"] | ["w"] | ["tick"] | ["t"] => do_advance(active, 1)
            ["advance"] => do_advance(active, 4)
            ["advance", n_str] | ["wait", n_str] | ["tick", n_str] => {
                match parse_canonical_u64(n_str) {
                    Ok(n) => do_advance(active, n)
                    Err(_) => { ..active, notice: "Usage: advance <1..60>" }
                }
            }
            ["build", item] | ["b", item] => do_build(active, item)
            ["assign", role] => do_assign(active, role, 1)
            ["assign", role, n_str] => match parse_canonical_u64(n_str) {
                Ok(n) => do_assign(active, role, n)
                Err(_) => { ..active, notice: "Usage: assign <gather|fuel|smith|scout|idle> [n]" }
            }
            ["craft", item] | ["c", item] => do_craft(active, item)
            ["salvage"] => do_salvage(active, 1)
            ["salvage", n_str] => match parse_canonical_u64(n_str) {
                Ok(n) => do_salvage(active, n)
                Err(_) => { ..active, notice: "Usage: salvage [n]" }
            }
            ["trade", item] => do_trade(active, item)
            ["scout"] | ["exp"] | ["expedition"] => do_expedition(active, "short")
            ["scout", depth] | ["exp", depth] | ["expedition", depth] => do_expedition(active, depth)
            ["beacon", part] => do_beacon_part(active, part)
            ["ignite"] => do_ignite(active)
            ["prestige"] => do_prestige(active)
            ["hint"] => {
                # Assist debt: each hint costs 1 debt (-25 score), capped.
                # Debt survives reset/restart/quit/seed/prestige/restore.
                debt2 = if active.hint_debt >= max_hint_debt { max_hint_debt } else { active.hint_debt + 1 }
                {
                    ..active,
                    hint_debt: debt2,
                    notice: "${hint_text(active)} (hint debt ${debt2.to_str()}/${max_hint_debt.to_str()}, -${(debt2 * 25).to_str()} score)",
                }
            }
            ["next"] => do_next(active)
            ["quit"] => {
                fate = if active.beacon_lit { "Beacon already lit; 'next' prestiges, 'reset' escalates." } else { "Run forfeited (grade F)." }
                {
                    ..active,
                    ended: Bool.True,
                    notice: "QUIT. ${fate} Hint debt ${active.hint_debt.to_str()} kept; 'reset' restarts, 'seed <n>' starts fresh.",
                }
            }
            _ => { ..active, notice: "ERROR: Unknown command '${cmd}'. Type 'help', or 'hint' for the next goal." }
        }
    }
}

# ---------------------------------------------------------------------------
# Phase 1: Hearth Actions
# ---------------------------------------------------------------------------

do_stoke : Model -> Model
do_stoke = |m| {
    if m.warmth == 0 and m.embers < relight_cost(m) {
        # Reached post-victory (pre-victory this state is the lost run and
        # dispatch refuses first): never relight on partial payment.
        { ..m, notice: "Too few embers to relight (${m.embers.to_str()}/${relight_cost(m).to_str()}). 'next' or 'reset' restarts." }
    } else if m.warmth == 0 {
        # Cold relight spends the ember reserve; too few embers loses.
        cost = relight_cost(m)
        left = sub_clamp(m.embers, cost)
        {
            ..m,
            warmth: 10,
            embers: left,
            notice: "You fan the cold ash (-${cost.to_str()} embers, ${left.to_str()} left). Warmth 10/${m.max_warmth.to_str()}. Gather wood, then stoke to bank embers.",
        }
    } else if m.eng.fuel == 0 and m.eng.wood == 0 {
        { ..m, notice: "Nothing to burn! Gather wood (g), split fuel (f), then stoke." }
    } else {
        p_bonus = add_cap(m.prestige, 0, 10) * 2
        gain_w = 22 + p_bonus
        gain_e = 6 + m.prestige
        next_w = add_cap(m.warmth, gain_w, m.max_warmth)
        next_e = add_cap(m.embers, gain_e, resource_cap)
        eng2 = if m.eng.fuel > 0 {
            { ..m.eng, fuel: m.eng.fuel - 1 }
        } else {
            { ..m.eng, wood: m.eng.wood - 1 }
        }
        burned = if m.eng.fuel > 0 { "1 fuel" } else { "1 wood" }
        msg = "The hearth roars (-${burned})! Warmth ${next_w.to_str()}/${m.max_warmth.to_str()}, embers +${gain_e.to_str()} (now ${next_e.to_str()})."
        m1 = { ..m, eng: eng2, warmth: next_w, embers: next_e, notice: msg }
        if m.warmth < 40 and next_w >= 40 and !m.eng.kiln {
            push_event(m1, "Heat steadies. Gather 6 ore & 4 wood to build a kiln.")
        } else {
            m1
        }
    }
}

do_gather : Model -> Model
do_gather = |m| {
    if m.warmth == 0 {
        { ..m, notice: "Hearth is cold! 'stoke' relights for ${relight_cost(m).to_str()} embers (have ${m.embers.to_str()})." }
    } else {
        eng2 = Engine.gather(m.eng)
        scrap_gain = add_cap(2, m.prestige, 6)
        bank2 = grant_res(m.bank, "SCR", scrap_gain, "gather scrap")
        # Gathering costs a chill of warmth, buffered by huts. Prestige
        # runs are harder: colder ash adds up to +3 chill per gather,
        # offsetting the prestige warmth/gather bonuses.
        cold_ash = if m.prestige > 3 { 3 } else { m.prestige }
        chill = sub_clamp(4 + cold_ash, if m.huts > 0 { 1 } else { 0 })
        w2 = sub_clamp(m.warmth, chill)
        hint = if w2 == 0 and m.embers < relight_cost(m) {
            " Hearth went cold with too few embers - RUN LOST! 'reset'."
        } else if w2 == 0 {
            " Hearth went cold - 'stoke' relights for ${relight_cost(m).to_str()} embers!"
        } else if !eng2.kiln and eng2.ore >= 6 and eng2.wood >= 4 {
            " Ready: 'build kiln'!"
        } else {
            ""
        }
        {
            ..m,
            eng: eng2,
            bank: bank2,
            warmth: w2,
            notice: "Gathered +3 ore, +2 wood, +${scrap_gain.to_str()} SCR.${hint}",
        }
    }
}

do_fuel : Model -> Model
do_fuel = |m| {
    if m.warmth == 0 {
        { ..m, notice: "Hearth is cold! 'stoke' relights for ${relight_cost(m).to_str()} embers first." }
    } else {
        match Engine.fuel(m.eng) {
            Err(_) => { ..m, notice: "Need 1 wood to make fuel. Type 'gather' (g) first." }
            Ok(eng2) => {
                # Only +1 warmth: at +6, gather/fuel/fuel heated the hearth
                # forever without ever burning anything in a stoke.
                w2 = add_cap(m.warmth, 1, m.max_warmth)
                {
                    ..m,
                    eng: eng2,
                    warmth: w2,
                    notice: "Split 1 wood -> +4 fuel (now ${eng2.fuel.to_str()}), warmth ${w2.to_str()}.",
                }
            }
        }
    }
}

do_advance : Model, U64 -> Model
do_advance = |m, ticks| {
    if ticks == 0 or ticks > 60 {
        { ..m, notice: "Advance duration must be 1..60 ticks." }
    } else if m.warmth == 0 {
        # Idle production stops at a cold hearth; it used to run at full
        # rate (traps/workers/kiln) while the danger line said relight.
        { ..m, notice: "Hearth is cold - idle work stopped. 'stoke' relights for ${relight_cost(m).to_str()} embers." }
    } else {
        prev_ticks = m.eng.ticks
        match Engine.advance(m.eng, ticks) {
            Err(_) => { ..m, notice: "Could not advance ${ticks.to_str()} ticks." }
            Ok(eng_raw) => {
                next_ticks = eng_raw.ticks
                ingot_gain = sub_clamp(eng_raw.ingots, m.eng.ingots)

                # Traps yield conserved SCR on every 3rd tick crossing
                trap_cycles = sub_clamp(next_ticks / 3, prev_ticks / 3)
                trap_scrap = add_cap(0, m.traps * trap_cycles, resource_cap)
                bank1 = grant_res(m.bank, "SCR", trap_scrap, "trap yield")

                # Gather workers call Engine.gather on every 5th tick crossing (capped)
                gather_cycles = sub_clamp(next_ticks / 5, prev_ticks / 5)
                gather_runs = m.w_gather * gather_cycles
                eng1 = List.fold(List.repeat(0.U8, gather_runs), eng_raw, |e, _| Engine.gather(e))
                bank2 = grant_res(bank1, "SCR", gather_runs, "worker gather")

                # Fuel workers call Engine.fuel on every 6th tick crossing (capped)
                fuel_cycles = sub_clamp(next_ticks / 6, prev_ticks / 6)
                fuel_runs = m.w_fuel * fuel_cycles
                eng2 = List.fold(List.repeat(0.U8, fuel_runs), eng1, |e, _| {
                    match Engine.fuel(e) {
                        Ok(ne) => ne
                        Err(_) => e
                    }
                })

                # Scout workers yield passive SCR on every 4th tick crossing
                scout_cycles = sub_clamp(next_ticks / 4, prev_ticks / 4)
                scout_scrap = add_cap(0, m.w_scout * scout_cycles, resource_cap)
                bank3 = grant_res(bank2, "SCR", scout_scrap, "scout salvage")

                # Cooling minus buffers from smelters and fuel workers.
                # Buffers only slow cooling, never heat: excess buffer used
                # to warm the hearth for free, making stoke dead late-game.
                # Prestige ash also chills advance (crossing-based, so
                # advance 20 == twenty advance 1).
                cold_ash = if m.prestige > 3 { 3 } else { m.prestige }
                cool_raw = ticks + cold_ash * sub_clamp(next_ticks / 4, prev_ticks / 4)
                buffer = m.smelters * sub_clamp(next_ticks / 2, prev_ticks / 2) + m.w_fuel * fuel_cycles * 4
                net_cool = sub_clamp(cool_raw, buffer)
                w2 = sub_clamp(m.warmth, net_cool)

                # Smelters and smith workers refine 1 IRN per 4-tick crossing
                # from 2 available ingots + 2 SCR (strictly conserved)
                smith_cycles = sub_clamp(next_ticks / 4, prev_ticks / 4)
                smith_cap = (m.w_smith + m.smelters) * smith_cycles
                smith_runs = smith_cap
                refined = List.fold(
                    List.repeat(0.U8, smith_runs),
                    { bank: bank3, spent: m.ingots_spent, made: 0.U64 },
                    |acc, _| {
                        avail = sub_clamp(eng2.ingots, acc.spent)
                        if avail >= 2 and hearth_bal(acc.bank, "SCR") >= 2 {
                            match spend_res(acc.bank, "SCR", 2, "auto refine iron") {
                                Ok(nb) => {
                                    nb2 = grant_res(nb, "IRN", 1, "auto refine iron")
                                    { bank: nb2, spent: acc.spent + 2, made: acc.made + 1 }
                                }
                                Err(_) => acc
                            }
                        } else {
                            acc
                        }
                    },
                )

                total_scrap = add_cap(trap_scrap, add_cap(gather_runs, scout_scrap, resource_cap), resource_cap)
                parts = List.concat(
                    ["+${ticks.to_str()}t"],
                    if ingot_gain > 0 { ["+${ingot_gain.to_str()} ingot"] } else { [] },
                )
                parts2 = if total_scrap > 0 { List.append(parts, "+${total_scrap.to_str()} SCR") } else { parts }
                parts3 = if refined.made > 0 { List.append(parts2, "+${refined.made.to_str()} IRN") } else { parts2 }
                fuel_warn = if w2 == 0 and m.embers < relight_cost(m) {
                    " (hearth cold, too few embers - RUN LOST! 'reset')"
                } else if w2 == 0 {
                    " (hearth cold! 'stoke' relights for ${relight_cost(m).to_str()} embers)"
                } else if eng2.kiln and eng2.fuel == 0 {
                    " (fuel empty!)"
                } else {
                    ""
                }
                {
                    ..m,
                    eng: eng2,
                    bank: refined.bank,
                    ingots_spent: refined.spent,
                    warmth: w2,
                    notice: "Advanced ${Str.join_with(parts3, ", ")}.${fuel_warn}",
                }
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Phase 2: Workshop, Workers & Crafting
# ---------------------------------------------------------------------------

do_build : Model, Str -> Model
do_build = |m, item| {
    if item == "kiln" {
        match Engine.build_kiln(m.eng) {
            Err(AlreadyBuilt) => { ..m, notice: "Kiln is already built." }
            Err(InsufficientOre) => { ..m, notice: "Kiln needs 6 ore and 4 wood (have ${m.eng.ore.to_str()}o/${m.eng.wood.to_str()}w)." }
            Err(InsufficientWood) => { ..m, notice: "Kiln needs 6 ore and 4 wood (have ${m.eng.ore.to_str()}o/${m.eng.wood.to_str()}w)." }
            Err(_) => { ..m, notice: "Cannot build kiln right now." }
            Ok(eng2) => {
                # First kiln warms the clearing and attracts 2 wandering survivors
                new_workers = if m.workers_total == 0 { 2 } else { m.workers_total }
                m1 = {
                    ..m,
                    eng: eng2,
                    workers_total: new_workers,
                    warmth: if m.warmth == 0 { 0 } else { add_cap(m.warmth, 10, m.max_warmth) },
                    notice: "Kiln lit! Phase II unfolds; 2 survivors joined the hearth.",
                }
                push_event(m1, "Built the kiln. Smelt ingots with 'fuel' and 'advance'.")
            }
        }
    } else if item == "bellows" {
        if avail_ingots(m) < 4 {
            { ..m, notice: "Bellows need 4 available ingots (have ${avail_ingots(m).to_str()})." }
        } else {
            match Engine.build_bellows(m.eng) {
                Err(NeedKiln) => { ..m, notice: "Build the kiln first ('build kiln')." }
                Err(AlreadyBuilt) => { ..m, notice: "Bellows are already installed." }
                Err(NeedIngots) => { ..m, notice: "Bellows need 4 ingots." }
                Err(_) => { ..m, notice: "Cannot build bellows right now." }
                Ok(eng2) => {
                    m1 = { ..m, eng: eng2, notice: "Bellows fitted! Kiln now smelts 2 ingots per tick." }
                    push_event(m1, "Fitted bellows: kiln output doubled.")
                }
            }
        }
    } else if item == "trap" {
        if !m.eng.kiln {
            { ..m, notice: "Build the kiln first to unlock workshop traps." }
        } else if m.traps >= max_traps {
            { ..m, notice: "Maximum ${max_traps.to_str()} traps already built." }
        } else {
            match spend_res(m.bank, "SCR", 3, "build trap") {
                Err(_) => { ..m, notice: "Trap needs 3 SCR (have ${hearth_bal(m.bank, "SCR").to_str()})." }
                Ok(bank2) => {
                    t2 = m.traps + 1
                    { ..m, bank: bank2, traps: t2, notice: "Built trap #${t2.to_str()} (+SCR every 3 ticks)." }
                }
            }
        }
    } else if item == "hut" {
        if !m.eng.kiln {
            { ..m, notice: "Build the kiln first to shelter survivors." }
        } else if m.huts >= max_huts {
            { ..m, notice: "Maximum ${max_huts.to_str()} huts already built." }
        } else if hearth_bal(m.bank, "SCR") < 5 or hearth_bal(m.bank, "IRN") < 1 {
            { ..m, notice: "Hut needs 5 SCR and 1 IRN." }
        } else {
            match spend_res(m.bank, "SCR", 5, "build hut") {
                Err(_) => { ..m, notice: "Need 5 SCR." }
                Ok(b1) => match spend_res(b1, "IRN", 1, "build hut") {
                    Err(_) => { ..m, notice: "Need 1 IRN." }
                    Ok(b2) => {
                        h2 = m.huts + 1
                        w2 = add_cap(m.workers_total, 2, 8)
                        m1 = { ..m, bank: b2, huts: h2, workers_total: w2, notice: "Built hut #${h2.to_str()}! +2 workers (${w2.to_str()} total)." }
                        push_event(m1, "Hut #${h2.to_str()} raised; hearth shelters ${w2.to_str()} workers.")
                    }
                }
            }
        }
    } else if item == "smelter" {
        if !m.eng.kiln {
            { ..m, notice: "Build the kiln first." }
        } else if m.smelters >= max_smelters {
            { ..m, notice: "Maximum ${max_smelters.to_str()} smelters already built." }
        } else if avail_ingots(m) < 4 or hearth_bal(m.bank, "SCR") < 4 {
            { ..m, notice: "Smelter needs 4 available ingots and 4 SCR." }
        } else {
            match spend_res(m.bank, "SCR", 4, "build smelter") {
                Err(_) => { ..m, notice: "Need 4 SCR." }
                Ok(b1) => {
                    s2 = m.smelters + 1
                    m1 = {
                        ..m,
                        bank: b1,
                        smelters: s2,
                        ingots_spent: m.ingots_spent + 4,
                        notice: "Built smelter #${s2.to_str()}! Auto-refines IRN and buffers warmth.",
                    }
                    push_event(m1, "Smelter #${s2.to_str()} online.")
                }
            }
        }
    } else if item == "forge" {
        if !m.eng.kiln {
            { ..m, notice: "Build the kiln first." }
        } else if m.forges >= max_forges {
            { ..m, notice: "Forge is already built." }
        } else if hearth_bal(m.bank, "IRN") < 4 or hearth_bal(m.bank, "SCR") < 6 {
            { ..m, notice: "Forge needs 4 IRN and 6 SCR." }
        } else {
            match spend_res(m.bank, "IRN", 4, "build forge") {
                Err(_) => { ..m, notice: "Need 4 IRN." }
                Ok(b1) => match spend_res(b1, "SCR", 6, "build forge") {
                    Err(_) => { ..m, notice: "Need 6 SCR." }
                    Ok(b2) => {
                        m1 = {
                            ..m,
                            bank: b2,
                            forges: 1,
                            notice: "Forge lit! Glass/coil crafting & Expeditions unlocked.",
                        }
                        push_event(m1, "Completed the Forge: precision crafts & scouting open.")
                    }
                }
            }
        }
    } else {
        { ..m, notice: "Build: kiln | bellows | trap | hut | smelter | forge" }
    }
}

do_assign : Model, Str, U64 -> Model
do_assign = |m, role, n| {
    if m.workers_total == 0 {
        { ..m, notice: "No workers yet. Build a kiln to attract survivors." }
    } else if n == 0 {
        { ..m, notice: "Worker count must be at least 1." }
    } else if role == "idle" {
        {
            ..m,
            w_gather: 0,
            w_fuel: 0,
            w_smith: 0,
            w_scout: 0,
            notice: "All ${m.workers_total.to_str()} workers returned to idle.",
        }
    } else if role != "gather" and role != "fuel" and role != "smith" and role != "scout" {
        { ..m, notice: "Roles: gather | fuel | smith | scout | idle" }
    } else {
        idle = workers_idle(m)
        if idle == 0 {
            { ..m, notice: "No idle workers. Use 'assign idle' to reassign." }
        } else {
            move = if n < idle { n } else { idle }
            m1 = if role == "gather" {
                { ..m, w_gather: m.w_gather + move }
            } else if role == "fuel" {
                { ..m, w_fuel: m.w_fuel + move }
            } else if role == "smith" {
                { ..m, w_smith: m.w_smith + move }
            } else {
                { ..m, w_scout: m.w_scout + move }
            }
            { ..m1, notice: "Assigned ${move.to_str()} to ${role} (${workers_idle(m1).to_str()} idle)." }
        }
    }
}

do_craft : Model, Str -> Model
do_craft = |m, item| {
    if item == "iron" or item == "irn" {
        if !m.eng.kiln {
            { ..m, notice: "Build the kiln first to refine iron." }
        } else if avail_ingots(m) < 2 or hearth_bal(m.bank, "SCR") < 2 {
            { ..m, notice: "Iron needs 2 available ingots and 2 SCR." }
        } else {
            match spend_res(m.bank, "SCR", 2, "craft iron") {
                Err(_) => { ..m, notice: "Need 2 SCR." }
                Ok(b1) => {
                    b2 = grant_res(b1, "IRN", 1, "craft iron")
                    {
                        ..m,
                        bank: b2,
                        ingots_spent: m.ingots_spent + 2,
                        notice: "Refined 1 IRN (now ${hearth_bal(b2, "IRN").to_str()}).",
                    }
                }
            }
        }
    } else if item == "glass" or item == "gls" {
        if m.forges == 0 {
            { ..m, notice: "Build the forge first to blow glass." }
        } else if hearth_bal(m.bank, "IRN") < 1 or hearth_bal(m.bank, "SCR") < 2 {
            { ..m, notice: "Glass needs 1 IRN and 2 SCR." }
        } else {
            match spend_res(m.bank, "IRN", 1, "craft glass") {
                Err(_) => { ..m, notice: "Need 1 IRN." }
                Ok(b1) => match spend_res(b1, "SCR", 2, "craft glass") {
                    Err(_) => { ..m, notice: "Need 2 SCR." }
                    Ok(b2) => {
                        b3 = grant_res(b2, "GLS", 1, "craft glass")
                        { ..m, bank: b3, notice: "Blown 1 GLS (now ${hearth_bal(b3, "GLS").to_str()})." }
                    }
                }
            }
        }
    } else if item == "coil" or item == "coils" or item == "col" {
        if m.forges == 0 {
            { ..m, notice: "Build the forge first to wind coils." }
        } else if hearth_bal(m.bank, "IRN") < 2 or hearth_bal(m.bank, "GLS") < 2 {
            { ..m, notice: "Coil needs 2 IRN and 2 GLS." }
        } else {
            match spend_res(m.bank, "IRN", 2, "craft coil") {
                Err(_) => { ..m, notice: "Need 2 IRN." }
                Ok(b1) => match spend_res(b1, "GLS", 2, "craft coil") {
                    Err(_) => { ..m, notice: "Need 2 GLS." }
                    Ok(b2) => {
                        b3 = grant_res(b2, "COL", 1, "craft coil")
                        { ..m, bank: b3, notice: "Wound 1 COL (now ${hearth_bal(b3, "COL").to_str()})." }
                    }
                }
            }
        }
    } else {
        { ..m, notice: "Craft: iron (2 ing+2 SCR) | glass (1 IRN+2 SCR) | coil (2 IRN+2 GLS)" }
    }
}

do_salvage : Model, U64 -> Model
do_salvage = |m, n| {
    if n == 0 or n > 20 {
        { ..m, notice: "Salvage count must be 1..20 ingots." }
    } else if avail_ingots(m) < n {
        { ..m, notice: "Need ${n.to_str()} available ingots (have ${avail_ingots(m).to_str()})." }
    } else {
        gain = n * 3
        b2 = grant_res(m.bank, "SCR", gain, "salvage ingots")
        {
            ..m,
            bank: b2,
            ingots_spent: m.ingots_spent + n,
            notice: "Salvaged ${n.to_str()} ingot(s) -> +${gain.to_str()} SCR.",
        }
    }
}

do_trade : Model, Str -> Model
do_trade = |m, item| {
    if item == "scrap" or item == "relic" {
        match spend_res(m.bank, "REL", 1, "trade relic") {
            Err(_) => { ..m, notice: "Need 1 REL to trade for 4 SCR + 1 GLS." }
            Ok(b1) => {
                b2 = grant_res(b1, "SCR", 4, "trade relic")
                b3 = grant_res(b2, "GLS", 1, "trade relic")
                { ..m, bank: b3, notice: "Traded 1 REL -> +4 SCR, +1 GLS." }
            }
        }
    } else if item == "iron" {
        match spend_res(m.bank, "SCR", 4, "trade iron") {
            Err(_) => { ..m, notice: "Need 4 SCR to trade for 1 IRN." }
            Ok(b1) => {
                b2 = grant_res(b1, "IRN", 1, "trade iron")
                { ..m, bank: b2, notice: "Traded 4 SCR -> +1 IRN." }
            }
        }
    } else {
        { ..m, notice: "Trade: relic (1 REL->4 SCR+1 GLS) | iron (4 SCR->1 IRN)" }
    }
}

# ---------------------------------------------------------------------------
# Phase 3: Seeded Expeditions
# ---------------------------------------------------------------------------

site_name : U64 -> Str
site_name = |roll| {
    idx = roll % 4
    if idx == 0 { "Ash Quarry" }
    else if idx == 1 { "Glass Dunes" }
    else if idx == 2 { "Sunken Relay" }
    else { "Timber Ruin" }
}

do_expedition : Model, Str -> Model
do_expedition = |m, depth| {
    if m.phase < 3 {
        { ..m, notice: "Expeditions unlock in Phase III (build a forge or smelt 20 ingots)." }
    } else if depth == "short" {
        if m.warmth < 12 {
            { ..m, notice: "Short scout needs at least 12 warmth (stoke first)." }
        } else if hearth_bal(m.bank, "IRN") < 1 {
            { ..m, notice: "Short scout needs 1 IRN for supplies." }
        } else {
            match spend_res(m.bank, "IRN", 1, "scout short") {
                Err(_) => { ..m, notice: "Need 1 IRN." }
                Ok(b0) => {
                    r1 = step_rng(m.rng)
                    r2 = step_rng(r1)
                    site = site_name(r1)
                    driven_home = (r2 % 4) == 0
                    rel_gain = if driven_home { 0 } else { 1 + (if (r2 % 5) == 0 { 1 } else { 0 }) }
                    scr_gain = 3 + (r1 % 3) + m.w_scout
                    gls_gain = if driven_home { 0 } else { 1 + (if (r2 % 3) == 0 { 1 } else { 0 }) }
                    chill = if (r2 % 4) == 0 { 16 } else { 12 }
                    w2 = sub_clamp(m.warmth, chill)
                    b1 = grant_res(b0, "REL", rel_gain, "scout relic")
                    b2 = grant_res(b1, "SCR", scr_gain, "scout scrap")
                    b3 = grant_res(b2, "GLS", gls_gain, "scout glass")
                    exp2 = m.expeditions + 1
                    rf2 = add_cap(m.relics_found, rel_gain, resource_cap)
                    hazard0 = if driven_home { " Ash squall drove the crew home empty!" } else { "" }
                    hazard = if w2 == 0 and m.embers < relight_cost(m) {
                        "${hazard0} Hearth cold, too few embers - RUN LOST!"
                    } else if w2 == 0 {
                        "${hazard0} Hearth went cold - relight for ${relight_cost(m).to_str()} embers!"
                    } else {
                        hazard0
                    }
                    m1 = {
                        ..m,
                        rng: r2,
                        bank: b3,
                        warmth: w2,
                        expeditions: exp2,
                        relics_found: rf2,
                        notice: "${site}: +${rel_gain.to_str()} REL, +${scr_gain.to_str()} SCR, +${gls_gain.to_str()} GLS.${hazard}",
                    }
                    if exp2 == 1 {
                        push_event(m1, "First expedition returned from ${site} with relics.")
                    } else {
                        m1
                    }
                }
            }
        }
    } else if depth == "deep" {
        if m.warmth < 20 {
            { ..m, notice: "Deep expedition needs at least 20 warmth (stoke first)." }
        } else if hearth_bal(m.bank, "IRN") < 2 or hearth_bal(m.bank, "SCR") < 2 {
            { ..m, notice: "Deep expedition needs 2 IRN and 2 SCR." }
        } else {
            match spend_res(m.bank, "IRN", 2, "scout deep") {
                Err(_) => { ..m, notice: "Need 2 IRN." }
                Ok(b0) => match spend_res(b0, "SCR", 2, "scout deep") {
                    Err(_) => { ..m, notice: "Need 2 SCR." }
                    Ok(b1) => {
                        r1 = step_rng(m.rng)
                        r2 = step_rng(r1)
                        site = site_name(r1)
                        rel_gain = 2 + (if (r2 % 3) == 0 { 1 } else { 0 })
                        col_gain = 1 + (if (r1 % 4) == 0 { 1 } else { 0 })
                        gls_gain = 2 + (r2 % 2)
                        chill = if (r2 % 3) == 0 { 26 } else { 20 }
                        w2 = sub_clamp(m.warmth, chill)
                        b2 = grant_res(b1, "REL", rel_gain, "deep relic")
                        b3 = grant_res(b2, "COL", col_gain, "deep coil")
                        b4 = grant_res(b3, "GLS", gls_gain, "deep glass")
                        exp2 = m.expeditions + 1
                        rf2 = add_cap(m.relics_found, rel_gain, resource_cap)
                        hazard0 = if chill > 20 { " Ember storm hit hard!" } else { "" }
                        hazard = if w2 == 0 and m.embers < relight_cost(m) {
                            "${hazard0} Hearth cold, too few embers - RUN LOST!"
                        } else if w2 == 0 {
                            "${hazard0} Hearth went cold - relight for ${relight_cost(m).to_str()} embers!"
                        } else {
                            hazard0
                        }
                        m1 = {
                            ..m,
                            rng: r2,
                            bank: b4,
                            warmth: w2,
                            expeditions: exp2,
                            relics_found: rf2,
                            notice: "Deep ${site}: +${rel_gain.to_str()} REL, +${col_gain.to_str()} COL, +${gls_gain.to_str()} GLS.${hazard}",
                        }
                        push_event(m1, "Deep scout of ${site} recovered ${rel_gain.to_str()} REL & ${col_gain.to_str()} COL.")
                    }
                }
            }
        }
    } else {
        { ..m, notice: "Usage: scout [short|deep]" }
    }
}

# ---------------------------------------------------------------------------
# Phase 4: Signal Beacon Victory & Prestige
# ---------------------------------------------------------------------------

do_beacon_part : Model, Str -> Model
do_beacon_part = |m, part| {
    if m.phase < 4 {
        { ..m, notice: "Beacon unlocks in Phase IV (complete 2 expeditions or gather 2 REL+1 COL)." }
    } else if part == "frame" {
        if m.beacon_frame {
            { ..m, notice: "Beacon Frame is already installed." }
        } else if hearth_bal(m.bank, "IRN") < 5 or hearth_bal(m.bank, "SCR") < 6 {
            { ..m, notice: "Beacon Frame needs 5 IRN and 6 SCR." }
        } else {
            match escrow_res(m.bank, "IRN", 5, "beacon frame") {
                Err(_) => { ..m, notice: "Need 5 IRN." }
                Ok(b1) => match escrow_res(b1, "SCR", 6, "beacon frame") {
                    Err(_) => { ..m, notice: "Need 6 SCR." }
                    Ok(b2) => {
                        m1 = { ..m, bank: b2, beacon_frame: Bool.True, notice: "Beacon Frame escrowed and bolted onto the ridge!" }
                        push_event(m1, "Assembled Beacon Frame (5 IRN, 6 SCR escrowed).")
                    }
                }
            }
        }
    } else if part == "lens" {
        if m.beacon_lens {
            { ..m, notice: "Beacon Lens is already mounted." }
        } else if hearth_bal(m.bank, "GLS") < 3 or hearth_bal(m.bank, "REL") < 2 {
            { ..m, notice: "Beacon Lens needs 3 GLS and 2 REL." }
        } else {
            match escrow_res(m.bank, "GLS", 3, "beacon lens") {
                Err(_) => { ..m, notice: "Need 3 GLS." }
                Ok(b1) => match escrow_res(b1, "REL", 2, "beacon lens") {
                    Err(_) => { ..m, notice: "Need 2 REL." }
                    Ok(b2) => {
                        m1 = { ..m, bank: b2, beacon_lens: Bool.True, notice: "Beacon Lens escrowed and aligned to the sky!" }
                        push_event(m1, "Assembled Beacon Lens (3 GLS, 2 REL escrowed).")
                    }
                }
            }
        }
    } else if part == "core" {
        if m.beacon_core {
            { ..m, notice: "Beacon Core is already seated." }
        } else if hearth_bal(m.bank, "COL") < 2 or hearth_bal(m.bank, "REL") < 2 {
            { ..m, notice: "Beacon Core needs 2 COL and 2 REL." }
        } else {
            match escrow_res(m.bank, "COL", 2, "beacon core") {
                Err(_) => { ..m, notice: "Need 2 COL." }
                Ok(b1) => match escrow_res(b1, "REL", 2, "beacon core") {
                    Err(_) => { ..m, notice: "Need 2 REL." }
                    Ok(b2) => {
                        m1 = { ..m, bank: b2, beacon_core: Bool.True, notice: "Beacon Core escrowed! Ready to ignite at >=${ignite_warmth_req(m).to_str()} warmth." }
                        push_event(m1, "Assembled Beacon Core (2 COL, 2 REL escrowed).")
                    }
                }
            }
        }
    } else {
        { ..m, notice: "Beacon parts: beacon frame | beacon lens | beacon core | ignite" }
    }
}

do_ignite : Model -> Model
do_ignite = |m| {
    if m.beacon_lit {
        { ..m, notice: "The Signal Beacon already burns bright! 'next' starts a prestige run." }
    } else if !m.beacon_frame or !m.beacon_lens or !m.beacon_core {
        { ..m, notice: "Install frame, lens, and core before igniting the Beacon." }
    } else if m.warmth < ignite_warmth_req(m) {
        { ..m, notice: "Igniting requires ${ignite_warmth_req(m).to_str()} warmth at prestige ${m.prestige.to_str()} (have ${m.warmth.to_str()}; stoke first)." }
    } else if m.eng.fuel < 2 {
        { ..m, notice: "Igniting the Beacon needs at least 2 fuel (type 'fuel')." }
    } else {
        vc = m.victory_count + 1
        m1 = {
            ..m,
            beacon_lit: Bool.True,
            victory_count: vc,
            embers: add_cap(m.embers, 100, resource_cap),
            notice: "VICTORY!",
        }
        m2 = {
            ..m1,
            notice: "VICTORY! Grade ${grade_of(m1)}, score ${score_of(m1).to_str()}, ticks ${m.eng.ticks.to_str()}. 'next' = prestige ${(m.prestige + 1).to_str()}: colder ash, ignite at ${ignite_req_for(m.prestige + 1).to_str()} warmth. Or keep playing.",
        }
        push_event(m2, "SIGNAL BEACON LIT! Victory #${vc.to_str()} recorded.")
    }
}

do_prestige : Model -> Model
do_prestige = |m| {
    if !m.beacon_lit {
        { ..m, notice: "Prestige unlocks after 'ignite'. ${hint_text(m)}" }
    } else {
        next_p = m.prestige + 1
        base = fresh_run(m.seed, next_p, m.victory_count, 0)
        # Offset the expedition RNG per prestige level, so the same seed
        # does not replay the identical scout sequence every run.
        rng2 = List.fold(List.repeat(0.U8, next_p), base.rng, |r, _| step_rng(r))
        {
            ..base,
            rng: rng2,
            hint_debt: m.hint_debt,
            losses: m.losses,
            command_log: m.command_log,
            base_prestige: m.base_prestige,
            base_victory: m.base_victory,
            base_hint_debt: m.base_hint_debt,
            base_relief: m.base_relief,
            base_losses: m.base_losses,
            events: ["Prestige ${next_p.to_str()}: A stronger ember endures in the dark."],
            notice: "Prestige ${next_p.to_str()} begun! Warmth ${base.warmth.to_str()}, colder ash, relight ${relight_cost(base).to_str()} embers, ignite at ${ignite_warmth_req(base).to_str()} warmth. 'hint' for goal.",
        }
    }
}

# `next` is the post-win continuation (prestige run: bonus warmth/gather,
# colder ash); before the win it names the remaining goal instead of
# dead-ending.
do_next : Model -> Model
do_next = |m| {
    if m.beacon_lit {
        do_prestige(m)
    } else if m.ended {
        { ..m, notice: "Run ended by quit. 'reset' restarts, hint debt kept; 'seed <n>' starts fresh." }
    } else {
        { ..m, notice: "Next run unlocks after igniting the Beacon. ${hint_text(m)}" }
    }
}

# Short live goal for the score line in the main view.
goal_text : Model -> Str
goal_text = |m| {
    if is_lost(m) {
        "RUN LOST - 'reset' (eased, debt kept) or 'seed <n>'"
    } else if m.ended and !m.beacon_lit {
        "RUN ENDED - 'reset' (debt kept) or 'seed <n>'"
    } else if m.beacon_lit {
        "'next' prestige run, or raise score"
    } else if !m.eng.kiln {
        "build kiln (ore ${m.eng.ore.to_str()}/6 wood ${m.eng.wood.to_str()}/4)"
    } else if m.forges == 0 {
        "build forge (IRN ${hearth_bal(m.bank, "IRN").to_str()}/4 SCR ${hearth_bal(m.bank, "SCR").to_str()}/6)"
    } else if m.phase < 4 {
        "scout expeditions (${m.expeditions.to_str()}/2)"
    } else if !m.beacon_frame or !m.beacon_lens or !m.beacon_core {
        parts = (if m.beacon_frame { 1 } else { 0 }) + (if m.beacon_lens { 1 } else { 0 }) + (if m.beacon_core { 1 } else { 0 })
        "beacon parts (${parts.to_str()}/3): frame|lens|core"
    } else {
        "ignite beacon (warmth ${m.warmth.to_str()}/${ignite_warmth_req(m).to_str()} fuel ${m.eng.fuel.to_str()}/2)"
    }
}

# Hint naming the exact next objective command, with have/need counts.
hint_text : Model -> Str
hint_text = |m| {
    irn = hearth_bal(m.bank, "IRN")
    scr = hearth_bal(m.bank, "SCR")
    if is_lost(m) {
        "Hint: RUN LOST (grade F) - cold hearth, embers ${m.embers.to_str()}/${relight_cost(m).to_str()}. 'reset' restarts eased (relief +1), hint debt kept; 'seed <n>' starts fresh."
    } else if m.ended and !m.beacon_lit {
        "Hint: run ended by quit (grade F). 'reset' restarts with hint debt kept; 'seed <n>' starts fresh."
    } else if m.beacon_lit {
        "Hint: Beacon lit! 'next' starts prestige ${(m.prestige + 1).to_str()} (colder ash, ignite at ${ignite_req_for(m.prestige + 1).to_str()} warmth); or keep playing for score."
    } else if m.warmth == 0 {
        "Hint: hearth cold - 'stoke' relights to 10 for ${relight_cost(m).to_str()} embers (have ${m.embers.to_str()}), then 'gather' wood and 'stoke' to bank embers."
    } else if m.embers < relight_cost(m) and m.warmth <= 12 {
        "Hint: embers ${m.embers.to_str()}/${relight_cost(m).to_str()} and warmth ${m.warmth.to_str()} - 'stoke' now to bank embers; a cold hearth now loses the run."
    } else if !m.eng.kiln and m.eng.ore >= 6 and m.eng.wood >= 4 {
        "Hint: 'build kiln' now (6 ore + 4 wood ready) to unlock the workshop."
    } else if m.warmth <= 12 and (m.eng.fuel > 0 or m.eng.wood > 0) {
        "Hint: warmth ${m.warmth.to_str()} is low - 'stoke' now; gather/scout chill further."
    } else if !m.eng.kiln {
        if m.eng.ore >= 6 and m.eng.wood >= 4 {
            "Hint: 'build kiln' now (6 ore + 4 wood ready) to unlock the workshop."
        } else {
            "Hint: 'gather' toward the kiln: ore ${m.eng.ore.to_str()}/6, wood ${m.eng.wood.to_str()}/4. 'fuel' then 'stoke' if warmth drops."
        }
    } else if m.forges == 0 {
        if irn >= 4 and scr >= 6 {
            "Hint: 'build forge' now (4 IRN + 6 SCR ready) to unlock expeditions."
        } else if irn < 4 and avail_ingots(m) >= 2 and scr >= 2 {
            "Hint: 'craft iron' toward the forge: IRN ${irn.to_str()}/4, SCR ${scr.to_str()}/6."
        } else if avail_ingots(m) < 2 {
            "Hint: 'fuel' then 'advance 4' to smelt ingots, then 'craft iron' (IRN ${irn.to_str()}/4 for the forge)."
        } else {
            "Hint: forge needs SCR ${scr.to_str()}/6 - 'gather', 'salvage 1', or 'build trap' for scrap."
        }
    } else if m.phase < 4 {
        if m.warmth < 12 {
            "Hint: 'gather' wood, 'fuel', 'stoke' - scouting needs 12+ warmth (have ${m.warmth.to_str()})."
        } else if irn < 1 {
            "Hint: scout supplies need 1 IRN - 'craft iron' or 'trade iron' (4 SCR)."
        } else {
            "Hint: 'scout short' (expeditions ${m.expeditions.to_str()}/2 unlock the Beacon; 'scout deep' finds coils)."
        }
    } else if !m.beacon_frame {
        if irn >= 5 and scr >= 6 {
            "Hint: 'beacon frame' now (5 IRN + 6 SCR ready)."
        } else {
            "Hint: Beacon frame needs 5 IRN + 6 SCR (have ${irn.to_str()} IRN, ${scr.to_str()} SCR): 'craft iron', 'salvage', 'scout'."
        }
    } else if !m.beacon_lens {
        gls = hearth_bal(m.bank, "GLS")
        rel = hearth_bal(m.bank, "REL")
        if gls >= 3 and rel >= 2 {
            "Hint: 'beacon lens' now (3 GLS + 2 REL ready)."
        } else {
            "Hint: Beacon lens needs 3 GLS + 2 REL (have ${gls.to_str()} GLS, ${rel.to_str()} REL): 'craft glass', 'scout short'."
        }
    } else if !m.beacon_core {
        col = hearth_bal(m.bank, "COL")
        rel = hearth_bal(m.bank, "REL")
        if col >= 2 and rel >= 2 {
            "Hint: 'beacon core' now (2 COL + 2 REL ready)."
        } else {
            "Hint: Beacon core needs 2 COL + 2 REL (have ${col.to_str()} COL, ${rel.to_str()} REL): 'craft coil', 'scout deep'."
        }
    } else if m.warmth < ignite_warmth_req(m) {
        "Hint: all Beacon parts in - 'stoke' to ${ignite_warmth_req(m).to_str()}+ warmth (have ${m.warmth.to_str()}), then 'ignite'."
    } else if m.eng.fuel < 2 {
        "Hint: all Beacon parts in - 'fuel' to 2+ fuel (have ${m.eng.fuel.to_str()}), then 'ignite'."
    } else {
        "Hint: 'ignite' now - warmth and fuel are ready. Victory, then 'next'."
    }
}

# Live danger warning for the main view; "" when nothing is urgent.
danger_text : Model -> Str
danger_text = |m| {
    if is_lost(m) {
        "! DANGER: ASH COLD - RUN LOST. 'reset' (eased, debt kept) or 'seed <n>'."
    } else if m.ended and !m.beacon_lit {
        "! DANGER: run ended by quit (grade F). 'reset' or 'seed <n>'."
    } else if m.ended {
        ""
    } else if m.warmth == 0 {
        "! DANGER: hearth cold - 'stoke' relights for ${relight_cost(m).to_str()} embers (have ${m.embers.to_str()})."
    } else if m.warmth <= 12 and m.embers < relight_cost(m) {
        "! DANGER: warmth low (${m.warmth.to_str()}), embers ${m.embers.to_str()}/${relight_cost(m).to_str()} - cold loses."
    } else if m.warmth <= 12 {
        "! DANGER: warmth low (${m.warmth.to_str()}/${m.max_warmth.to_str()}) - stoke soon; gather/scout chill."
    } else if m.eng.kiln and m.eng.fuel == 0 and m.eng.wood == 0 {
        "! DANGER: no fuel or wood - kiln idle; 'gather' then 'fuel'."
    } else if m.eng.kiln and m.eng.fuel == 0 {
        "! DANGER: fuel empty - kiln idle; 'fuel' (1 wood -> 4 fuel)."
    } else {
        ""
    }
}

# Declared button row for host default-controls decks, the text box, and
# Quake-style terminals: each label is the verbatim plain command to send
# (no brackets/capitals), state-aware with no dead buttons: unaffordable,
# capped, locked, or cold-blocked actions are omitted. Bracketed and
# capitalised spellings are still accepted as input aliases.
button_candidates : Model -> List(Str)
button_candidates = |m| {
    scr = hearth_bal(m.bank, "SCR")
    irn = hearth_bal(m.bank, "IRN")
    gls = hearth_bal(m.bank, "GLS")
    col = hearth_bal(m.bank, "COL")
    rel = hearth_bal(m.bank, "REL")
    if m.ended and m.beacon_lit {
        ["next", "reset", "hint", "help"]
    } else if is_lost(m) or m.ended {
        ["reset", "hint", "help"]
    } else if m.warmth == 0 {
        # Cold: only relight (when affordable), prestige, and meta work.
        List.concat(
            List.concat(
                if m.beacon_lit { ["next"] } else { [] },
                if m.embers >= relight_cost(m) { ["stoke"] } else { [] },
            ),
            ["hint", "reset", "help"],
        )
    } else {
        primary = List.concat(
            List.concat(
                List.concat(
                    if m.beacon_lit { ["next"] } else { [] },
                    if !m.beacon_lit and m.beacon_frame and m.beacon_lens and m.beacon_core and m.warmth >= ignite_warmth_req(m) and m.eng.fuel >= 2 { ["ignite"] } else { [] },
                ),
                List.concat(
                    List.concat(
                        if m.phase >= 4 and !m.beacon_frame and irn >= 5 and scr >= 6 { ["beacon frame"] } else { [] },
                        if m.phase >= 4 and !m.beacon_lens and gls >= 3 and rel >= 2 { ["beacon lens"] } else { [] },
                    ),
                    if m.phase >= 4 and !m.beacon_core and col >= 2 and rel >= 2 { ["beacon core"] } else { [] },
                ),
            ),
            List.concat(
                List.concat(
                    List.concat(
                        if !m.eng.kiln and m.eng.ore >= 6 and m.eng.wood >= 4 { ["build kiln"] } else { [] },
                        if m.eng.kiln and m.forges == 0 and irn >= 4 and scr >= 6 { ["build forge"] } else { [] },
                    ),
                    List.concat(
                        if m.eng.kiln and !m.eng.bellows and avail_ingots(m) >= 4 { ["build bellows"] } else { [] },
                        if m.eng.kiln and m.huts < max_huts and scr >= 5 and irn >= 1 { ["build hut"] } else { [] },
                    ),
                ),
                List.concat(
                    List.concat(
                        if m.eng.kiln and m.smelters < max_smelters and avail_ingots(m) >= 4 and scr >= 4 { ["build smelter"] } else { [] },
                        if m.eng.kiln and m.traps < max_traps and scr >= 3 { ["build trap"] } else { [] },
                    ),
                    List.concat(
                        if m.phase >= 3 and m.warmth >= 20 and irn >= 2 and scr >= 2 { ["scout deep"] } else { [] },
                        if m.phase >= 3 and m.warmth >= 12 and irn >= 1 { ["scout short"] } else { [] },
                    ),
                ),
            ),
        )
        crafts = List.concat(
            List.concat(
                if m.forges > 0 and irn >= 2 and gls >= 2 { ["craft coil"] } else { [] },
                if m.forges > 0 and irn >= 1 and scr >= 2 { ["craft glass"] } else { [] },
            ),
            if m.eng.kiln and avail_ingots(m) >= 2 and scr >= 2 { ["craft iron"] } else { [] },
        )
        core = List.concat(
            List.concat(
                ["gather"],
                if m.eng.fuel > 0 or m.eng.wood > 0 { ["stoke"] } else { [] },
            ),
            List.concat(
                List.concat(
                    if m.eng.wood > 0 { ["fuel"] } else { [] },
                    if m.phase >= 2 { ["advance 4"] } else { [] },
                ),
                ["hint", "reset"],
            ),
        )
        extras = List.concat(
            List.concat(
                if workers_idle(m) > 0 { ["assign gather 1"] } else { [] },
                if rel >= 1 { ["trade relic"] } else { [] },
            ),
            List.concat(
                List.concat(
                    if scr >= 4 { ["trade iron"] } else { [] },
                    if avail_ingots(m) >= 1 { ["salvage 1"] } else { [] },
                ),
                ["help"],
            ),
        )
        List.concat(List.concat(primary, crafts), List.concat(core, extras))
    }
}

button_row : Model -> Str
button_row = |m| {
    # Greedily keep priority candidates while the row fits 78 cols.
    chosen = List.fold(button_candidates(m), [], |acc, cand| {
        trial = List.append(acc, cand)
        if List.len(Str.to_utf8("Buttons: ${Str.join_with(trial, " | ")}")) <= 78 {
            trial
        } else {
            acc
        }
    })
    "Buttons: ${Str.join_with(chosen, " | ")}"
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII Views (0x1B-free, every line <= 78 cols)
# ---------------------------------------------------------------------------

wrap_line : Str, U64 -> List(Str)
wrap_line = |text, width| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    if List.len(words) == 0 {
        [""]
    } else {
        folded = List.fold(words, { lines: [], cur: "" }, |acc, word| {
            if acc.cur == "" {
                { lines: acc.lines, cur: clip_ascii(word, width) }
            } else {
                cand = "${acc.cur} ${word}"
                if List.len(Str.to_utf8(cand)) <= width {
                    { lines: acc.lines, cur: cand }
                } else {
                    { lines: List.append(acc.lines, acc.cur), cur: clip_ascii(word, width) }
                }
            }
        })
        List.append(folded.lines, folded.cur)
    }
}

clip_ascii : Str, U64 -> Str
clip_ascii = |text, max_len| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= max_len {
        text
    } else {
        match Str.from_utf8(List.take_first(bytes, max_len)) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

warmth_bar : U64, U64 -> Str
warmth_bar = |val, max_v| {
    filled = if max_v == 0 { 0 } else { (val * 10) / max_v }
    f = if filled > 10 { 10 } else { filled }
    e = sub_clamp(10, f)
    bar_f = Str.join_with(List.repeat("#", f), "")
    bar_e = Str.join_with(List.repeat(".", e), "")
    "[${bar_f}${bar_e}]"
}

check_mark : Bool -> Str
check_mark = |done| if done { "[X]" } else { "[ ]" }

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        "${view_help(m)}\n${button_row(m)}"
    } else if m.inspect == "legend" {
        "${view_legend(m)}\n${button_row(m)}"
    } else if m.inspect == "ledger" {
        "${view_ledger(m)}\n${button_row(m)}"
    } else if m.inspect == "beacon" {
        "${view_beacon(m)}\n${button_row(m)}"
    } else if m.inspect == "graph" {
        "${view_graph(m)}\n${button_row(m)}"
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

header_lines : Model -> List(Str)
header_lines = |m| {
    ok = if Currency.conserved(m.bank) { "OK" } else { "ERR" }
    pt = if m.prestige > 0 { " P${m.prestige.to_str()}" } else { "" }
    danger = if danger_text(m) == "" { "DANGER: none" } else { danger_text(m) }
    [
        "=== EMBER ENGINE ===  Phase ${phase_title(m.phase)}${pt}  [seed ${m.seed.to_str()}]",
        "Warmth ${warmth_bar(m.warmth, m.max_warmth)} ${m.warmth.to_str()}/${m.max_warmth.to_str()} | Embers ${m.embers.to_str()} | Ticks ${m.eng.ticks.to_str()} | Ledger ${ok}",
        clip_ascii("SCORE: ${score_of(m).to_str()} GRADE: ${grade_of(m)} HINT-DEBT: ${m.hint_debt.to_str()}/${max_hint_debt.to_str()}", 78),
        clip_ascii("GOAL: ${goal_text(m)}", 78),
        clip_ascii(danger, 78),
    ]
}

hearth_art : Model -> List(Str)
hearth_art = |m| {
    if m.beacon_lit {
        [
            "       *  \\  |  /  *     SIGNAL BEACON BLAZES",
            "      ---  ( @ )  ---    Sky answers across the ash.",
            "           /| |\\         Victory #${m.victory_count.to_str()} | Prestige ${m.prestige.to_str()}",
        ]
    } else if m.warmth >= 70 {
        [
            "          (  )  ( )      A fierce hearth lights the ridge.",
            "         ( ) () (  )     Sparks rise into the cold night.",
        ]
    } else if m.warmth >= 30 {
        [
            "            (  )         Steady flame warms the workshop.",
            "           (____)        Ash glows dull orange beneath.",
        ]
    } else if m.warmth > 0 {
        [
            "            .  .         A dim ember pulses in the ash.",
            "           (____)        Stoke soon or the dark returns.",
        ]
    } else {
        [
            "           ______        Cold grey ash. No flame remains.",
            "           (____)        Type 'stoke' (s) to relight.",
        ]
    }
}

view_main : Model -> Str
view_main = |m| {
    base = List.concat(header_lines(m), hearth_art(m))
    r_line = "Ore ${m.eng.ore.to_str()} | Wood ${m.eng.wood.to_str()} | Fuel ${m.eng.fuel.to_str()} | Ingots ${avail_ingots(m).to_str()} (life ${m.eng.total.to_str()}/20)"
    b1 = List.concat(base, ["", r_line])

    b2 = if m.phase >= 2 {
        kiln_s = if m.eng.kiln { "Y" } else { "N" }
        bel_s = if m.eng.bellows { "Y" } else { "N" }
        w_line = "SCR ${hearth_bal(m.bank, "SCR").to_str()} | IRN ${hearth_bal(m.bank, "IRN").to_str()} | GLS ${hearth_bal(m.bank, "GLS").to_str()} | COL ${hearth_bal(m.bank, "COL").to_str()} | REL ${hearth_bal(m.bank, "REL").to_str()}"
        wk_line = "Workshop: kiln=${kiln_s} bel=${bel_s} trap=${m.traps.to_str()} hut=${m.huts.to_str()} sm=${m.smelters.to_str()} fg=${m.forges.to_str()}"
        as_line = "Workers ${m.workers_total.to_str()}: gather=${m.w_gather.to_str()} fuel=${m.w_fuel.to_str()} smith=${m.w_smith.to_str()} scout=${m.w_scout.to_str()} idle=${workers_idle(m).to_str()}"
        List.concat(b1, [w_line, wk_line, as_line])
    } else {
        List.append(b1, "SCR ${hearth_bal(m.bank, "SCR").to_str()} | Goal: gather 6 ore & 4 wood, then 'build kiln'.")
    }

    b3 = if m.phase >= 3 {
        List.append(b2, "Expeditions: ${m.expeditions.to_str()} done | Relics found: ${m.relics_found.to_str()} | scout short|deep")
    } else {
        b2
    }

    b4 = if m.phase >= 4 {
        lit_s = if m.beacon_lit { "LIT!" } else { "dark" }
        List.append(
            b3,
            "Beacon: ${check_mark(m.beacon_frame)} frame ${check_mark(m.beacon_lens)} lens ${check_mark(m.beacon_core)} core -> ${lit_s}",
        )
    } else {
        b3
    }

    b5 = b4
    notice_lines = wrap_line("> ${m.notice}", 76)
    hint = if is_lost(m) or (m.ended and !m.beacon_lit) {
        "Cmd: reset (eased, debt kept) | seed <n> | hint | help"
    } else if m.beacon_lit {
        "Cmd: next (prestige run) | keep playing | hint | reset | help"
    } else if m.phase == 1 {
        "Cmd: stoke(s) | gather(g) | fuel(f) | build kiln | advance <n> | hint"
    } else if m.phase == 2 {
        "Cmd: stoke|gather|fuel|advance|build|assign|craft|salvage|hint|help"
    } else if m.phase == 3 {
        "Cmd: scout short|deep | trade relic|iron | craft | build | hint | help"
    } else {
        "Cmd: beacon frame|lens|core | ignite | next | scout | hint | help"
    }
    tail = List.concat(notice_lines, [hint, button_row(m)])
    Str.join_with(List.concat(List.append(b5, ""), tail), "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = List.concat(
        header_lines(m),
        [
            "--- COMMANDS ---",
            "  stoke (s)               Warm hearth & build embers",
            "  gather (g)              +3 ore, +2 wood, +SCR (chills slightly)",
            "  fuel (f)                Convert 1 wood -> +4 fuel, +1 warmth",
            "  advance (w/t) [1..60]   Run kiln, traps, workers & cooling",
            "  build kiln|bellows      6o+4w kiln / 4 ingots bellows (2x rate)",
            "  build trap|hut          3 SCR trap / 5 SCR+1 IRN hut (+2 workers)",
            "  build smelter|forge     4 ing+4 SCR / 4 IRN+6 SCR (Phase III)",
            "  assign <role> [n]       gather|fuel|smith|scout|idle",
            "  craft iron|glass|coil   Refine IRN, blow GLS, wind COL",
            "  salvage [n]             Melt ingots -> +3 SCR each",
            "  scout [short|deep]      Seeded expedition for REL/GLS/COL",
            "  trade relic|iron        1 REL->4 SCR+1 GLS | 4 SCR->1 IRN",
            "  beacon frame|lens|core  Escrow Signal Beacon parts (Phase IV)",
            "  ignite | next           Light Beacon to win; next = prestige run",
            "  cold hearth             All work stops; 'stoke' relights for",
            "                          embers (5+prestige); too few = LOST (F)",
            "  hint (h)                Next objective (+1 hint debt, -25 score;",
            "                          debt survives reset/quit/seed/restore)",
            "  quit                    Forfeit run (grade F unless Beacon lit)",
            "  reset                   Restart: loss eases (relief+1), win",
            "                          escalates (prestige+1), debt kept",
            "  seed <n>                Fresh seed (prestige cleared, debt kept)",
            "  ledger | beacon | graph | legend | records | help",
        ],
    )
    Str.join_with(lines, "\n")
}

view_ledger : Model -> Str
view_ledger = |m| {
    ok = if Currency.conserved(m.bank) { "CONSERVED" } else { "BROKEN" }
    rows = List.map(currency_codes, |code| {
        h = hearth_bal(m.bank, code).to_str()
        b = beacon_bal(m.bank, code).to_str()
        t = treasury_bal(m.bank, code).to_str()
        "  ${code}: hearth=${h} | beacon=${b} | treasury=${t}"
    })
    lines = List.concat(
        List.concat(header_lines(m), ["--- CONSERVED LEDGER (${ok}) ---"]),
        List.concat(rows, [
            "Engine EE1: ${engine_snapshot_str(m)}",
            "Ledger entries: ${List.len(m.bank.ledger).to_str()} | Spent ingots: ${m.ingots_spent.to_str()}",
            "Type 'ledger' to close.",
        ]),
    )
    Str.join_with(lines, "\n")
}

view_beacon : Model -> Str
view_beacon = |m| {
    lit_s = if m.beacon_lit { "LIT - VICTORY!" } else { "DARK - READY WHEN ALL PARTS INSTALLED" }
    lines = List.concat(
        header_lines(m),
        [
            "--- SIGNAL BEACON (${lit_s}) ---",
            "  ${check_mark(m.beacon_frame)} frame : 5 IRN + 6 SCR  (escrowed IRN=${beacon_bal(m.bank, "IRN").to_str()})",
            "  ${check_mark(m.beacon_lens)} lens  : 3 GLS + 2 REL  (escrowed GLS=${beacon_bal(m.bank, "GLS").to_str()})",
            "  ${check_mark(m.beacon_core)} core  : 2 COL + 2 REL  (escrowed COL=${beacon_bal(m.bank, "COL").to_str()})",
            "  Ignite  : requires warmth >= ${ignite_warmth_req(m).to_str()} and fuel >= 2",
            "  Relics in beacon escrow: ${beacon_bal(m.bank, "REL").to_str()} | Prestige: ${m.prestige.to_str()}",
            "Type 'beacon' to close, or 'beacon frame|lens|core' / 'ignite'.",
        ],
    )
    Str.join_with(lines, "\n")
}

view_graph : Model -> Str
view_graph = |m| {
    t_lines = List.map(graph_triples(m), |t| clip_ascii("  ${t.s} ${t.p} ${t.o}", 78))
    lines = List.concat(
        List.concat(header_lines(m), ["--- GRAPH TRIPLES (id.ember-engine-idle/v1) ---"]),
        List.append(t_lines, "Type 'graph' to close."),
    )
    Str.join_with(lines, "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    lines = List.concat(
        header_lines(m),
        [
            "--- UNFOLDING PHASES ---",
            "  I.   Hearth      : Stoke flame, gather ore/wood, build kiln.",
            "  II.  Workshop    : Bellows, traps, huts, smelters, workers, forge.",
            "  III. Expeditions : Seeded scouting for relics, glass, and coils.",
            "  IV.  Beacon      : Escrow frame, lens, core; ignite for victory.",
            "  After ignite, 'next' prestiges: colder ash, hotter ignite.",
            "  Lose: hearth cold with embers below the relight cost.",
            "Type 'legend' to close.",
        ],
    )
    Str.join_with(lines, "\n")
}

# ---------------------------------------------------------------------------
# Graph Records & JSON Export
# ---------------------------------------------------------------------------

Triple : { s : Str, p : Str, o : Str }

engine_snapshot_str : Model -> Str
engine_snapshot_str = |m| match Engine.snapshot(m.eng) {
    Ok(tok) => tok
    Err(_) => ""
}

score_of : Model -> U64
score_of = |m| {
    base = m.eng.total * 10 + m.expeditions * 50 + m.relics_found * 40
    parts = (if m.beacon_frame { 150 } else { 0 }) + (if m.beacon_lens { 150 } else { 0 }) + (if m.beacon_core { 150 } else { 0 })
    win_bonus = (if m.beacon_lit { 1000 } else { 0 }) + m.victory_count * 500 + m.prestige * 250
    # Assist/loss debt is priced into score: -25 per hint (cap 20),
    # -50 per lost run (penalty capped at 4 losses).
    penalty = m.hint_debt * 25 + (if m.losses > 4 { 4 } else { m.losses }) * 50
    sub_clamp(base + parts + win_bonus, penalty)
}

# Grade from this run's score (prestige/victory carry-over excluded, so a
# fresh prestige run starts ungraded again; hint/loss debt included).
# A lost or quit-forfeited run grades F. Bands: D 100 (early workshop),
# C 550, B 1100, A 1800 (typical win), S 2400 (strong win).
grade_of : Model -> Str
grade_of = |m| {
    if is_lost(m) or (m.ended and !m.beacon_lit) {
        "F"
    } else {
        pts = sub_clamp(score_of(m), m.prestige * 250 + m.victory_count * 500)
        if pts >= 2400 { "S" }
        else if pts >= 1800 { "A" }
        else if pts >= 1100 { "B" }
        else if pts >= 550 { "C" }
        else if pts >= 100 { "D" }
        else { "-" }
    }
}

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    conserved_s = if Currency.conserved(m.bank) { "true" } else { "false" }
    lit_s = if m.beacon_lit { "true" } else { "false" }
    core_t = [
        { s: "id.ember-engine-idle/v1:hearth", p: "phase", o: phase_name(m.phase) },
        { s: "id.ember-engine-idle/v1:hearth", p: "seed", o: m.seed.to_str() },
        { s: "id.ember-engine-idle/v1:hearth", p: "warmth", o: m.warmth.to_str() },
        { s: "id.ember-engine-idle/v1:hearth", p: "ticks", o: m.eng.ticks.to_str() },
        { s: "id.ember-engine-idle/v1:hearth", p: "conserved", o: conserved_s },
        { s: "id.ember-engine-idle/v1:hearth", p: "beacon_lit", o: lit_s },
        { s: "id.ember-engine-idle/v1:hearth", p: "prestige", o: m.prestige.to_str() },
        { s: "id.ember-engine-idle/v1:hearth", p: "score", o: score_of(m).to_str() },
    ]
    milestones_t = [
        { s: "id.ember-engine-idle/v1:milestone:kiln", p: "reached", o: if m.eng.kiln { "true" } else { "false" } },
        { s: "id.ember-engine-idle/v1:milestone:bellows", p: "reached", o: if m.eng.bellows { "true" } else { "false" } },
        { s: "id.ember-engine-idle/v1:milestone:twenty_ingots", p: "reached", o: if Engine.milestone(m.eng) { "true" } else { "false" } },
        { s: "id.ember-engine-idle/v1:milestone:forge", p: "reached", o: if m.forges > 0 { "true" } else { "false" } },
        { s: "id.ember-engine-idle/v1:milestone:expedition", p: "reached", o: if m.expeditions > 0 { "true" } else { "false" } },
        { s: "id.ember-engine-idle/v1:milestone:beacon_lit", p: "reached", o: lit_s },
    ]
    res_t = List.map(currency_codes, |code| {
        { s: "id.ember-engine-idle/v1:resource:${RocText.lowercase(code)}", p: "hearth_balance", o: hearth_bal(m.bank, code).to_str() }
    })
    List.concat(List.concat(core_t, milestones_t), res_t)
}

bool_json : Bool -> Str
bool_json = |b| if b { "true" } else { "false" }

records : Model -> Str
records = |m| {
    pts = score_of(m)
    conserved = Currency.conserved(m.bank)
    outcome = if m.beacon_lit { "won" } else if is_lost(m) or m.ended { "lost" } else { "in_progress" }
    eng_tok = engine_snapshot_str(m)
    summary = "Ember Engine phase ${m.phase.to_str()} (${phase_name(m.phase)}), ingots ${m.eng.total.to_str()}, expeditions ${m.expeditions.to_str()}, beacon_lit=${bool_json(m.beacon_lit)}, score ${pts.to_str()}, grade ${grade_of(m)}, outcome ${outcome}"
    app_result = Str.join_with([
        "{\"app_id\":\"ember-engine-idle\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"outcome\":${JsonText.quote(outcome)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${JsonText.quote(t.s)},\"predicate\":${JsonText.quote(t.p)},\"object\":${JsonText.quote(t.o)}}"),
        ",",
    )
    Str.join_with([
        "{\"app_id\":\"ember-engine-idle\"",
        "\"seed\":${m.seed.to_str()}",
        "\"phase\":${m.phase.to_str()}",
        "\"phase_name\":${JsonText.quote(phase_name(m.phase))}",
        "\"warmth\":${m.warmth.to_str()}",
        "\"max_warmth\":${m.max_warmth.to_str()}",
        "\"embers\":${m.embers.to_str()}",
        "\"ore\":${m.eng.ore.to_str()}",
        "\"wood\":${m.eng.wood.to_str()}",
        "\"fuel\":${m.eng.fuel.to_str()}",
        "\"ingots\":${avail_ingots(m).to_str()}",
        "\"total_ingots\":${m.eng.total.to_str()}",
        "\"ticks\":${m.eng.ticks.to_str()}",
        "\"scrap\":${hearth_bal(m.bank, "SCR").to_str()}",
        "\"iron\":${hearth_bal(m.bank, "IRN").to_str()}",
        "\"glass\":${hearth_bal(m.bank, "GLS").to_str()}",
        "\"coils\":${hearth_bal(m.bank, "COL").to_str()}",
        "\"relics\":${hearth_bal(m.bank, "REL").to_str()}",
        "\"workers_total\":${m.workers_total.to_str()}",
        "\"traps\":${m.traps.to_str()}",
        "\"huts\":${m.huts.to_str()}",
        "\"smelters\":${m.smelters.to_str()}",
        "\"forges\":${m.forges.to_str()}",
        "\"kiln\":${bool_json(m.eng.kiln)}",
        "\"bellows\":${bool_json(m.eng.bellows)}",
        "\"expeditions\":${m.expeditions.to_str()}",
        "\"beacon_frame\":${bool_json(m.beacon_frame)}",
        "\"beacon_lens\":${bool_json(m.beacon_lens)}",
        "\"beacon_core\":${bool_json(m.beacon_core)}",
        "\"beacon_lit\":${bool_json(m.beacon_lit)}",
        "\"prestige\":${m.prestige.to_str()}",
        "\"victory_count\":${m.victory_count.to_str()}",
        "\"score\":${pts.to_str()}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"lost\":${bool_json(is_lost(m) or (m.ended and !m.beacon_lit))}",
        "\"hint_debt\":${m.hint_debt.to_str()}",
        "\"relief\":${m.relief.to_str()}",
        "\"losses\":${m.losses.to_str()}",
        "\"ended\":${bool_json(m.ended)}",
        "\"relight_cost\":${relight_cost(m).to_str()}",
        "\"conserved\":${bool_json(conserved)}",
        "\"engine_snapshot\":${JsonText.quote(eng_tok)}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore
# EE1:<seed>:<count>:<tape> normally (fresh/legacy snapshots byte-identical);
# EE2:<seed>:<base_prestige>:<base_victory>:<count>:<tape> after a full-tape
# reset moved prestige/victories into the header; EE3 adds
# <base_hint_debt>:<base_relief>:<base_losses> when assist/loss carry-over
# must survive a cleared tape (seed/full reset). Legacy EE1/EE2 tapes
# (including alias spellings) restore exactly as before. Header carry-over
# is tightly bounded (prestige/victory <= 100, debt <= 20, relief <= 3,
# losses <= 20) and the replayed snapshot must match the canonicalised
# tape, so tampered headers/tapes fall back to init(0).
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    if m.base_hint_debt > 0 or m.base_relief > 0 or m.base_losses > 0 {
        "EE3:${m.seed.to_str()}:${m.base_prestige.to_str()}:${m.base_victory.to_str()}:${m.base_hint_debt.to_str()}:${m.base_relief.to_str()}:${m.base_losses.to_str()}:${count.to_str()}:${tape}"
    } else if m.base_prestige > 0 or m.base_victory > 0 {
        "EE2:${m.seed.to_str()}:${m.base_prestige.to_str()}:${m.base_victory.to_str()}:${count.to_str()}:${tape}"
    } else {
        "EE1:${m.seed.to_str()}:${count.to_str()}:${tape}"
    }
}

# Replay a validated tape from a base model; the result is accepted only
# if its snapshot reproduces the canonicalised tape under the same header.
replay_tape : Model, Str, U64, Str -> Model
replay_tape = |start, header, count, tape| {
    if count == 0 {
        if tape == "" and snapshot(start) == "${header}0:" { start } else { init(0) }
    } else {
        cmds = Str.split_on(tape, ";")
        if List.len(cmds) != count or List.any(cmds, |c| c == "" or List.len(Str.to_utf8(c)) > 40) {
            init(0)
        } else {
            replayed = List.fold(cmds, start, |acc, cmd| update(acc, 1, cmd))
            # Legacy tapes recorded aliases verbatim ("s", "inv", "wait");
            # replay now records canonical spellings, so compare against
            # the canonicalised tape. Tampered/junk tapes still mismatch
            # (junk is an unrecorded ERROR, so its replay log is shorter).
            canonical_tape = Str.join_with(List.map(cmds, canonical_cmd), ";")
            if snapshot(replayed) == "${header}${count.to_str()}:${canonical_tape}" { replayed } else { init(0) }
        }
    }
}

base_model : U64, U64, U64, U64, U64, U64 -> Model
base_model = |seed, base_p, base_v, base_debt, base_relief, base_losses| {
    {
        ..fresh_run(seed, base_p, base_v, base_relief),
        hint_debt: base_debt,
        losses: base_losses,
        base_prestige: base_p,
        base_victory: base_v,
        base_hint_debt: base_debt,
        base_relief,
        base_losses,
    }
}

restore : Str -> Model
restore = |raw| {
    match Str.split_on(raw, ":") {
        ["EE1", seed_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) =>
                    if seed >= max_seed or count > max_command_log {
                        init(0)
                    } else {
                        replay_tape(init(seed), "EE1:${seed_str}:", count, tape)
                    }
                _ => init(0)
            }
        }
        ["EE2", seed_str, prestige_str, victory_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(prestige_str), parse_canonical_u64(victory_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(base_p), Ok(base_v), Ok(count)) =>
                    if seed >= max_seed or base_p > 100 or base_v > 100 or count > max_command_log {
                        init(0)
                    } else if count == 0 and tape == "" {
                        # Preserve the legacy full-tape-reset notice.
                        kept = if base_p > 0 { ", prestige ${base_p.to_str()} kept" } else { "" }
                        start = {
                            ..base_model(seed, base_p, base_v, 0, 0, 0),
                            notice: "Hearth reset (seed ${seed.to_str()}${kept}). 'hint' names the goal.",
                        }
                        if snapshot(start) == raw { start } else { init(0) }
                    } else {
                        replay_tape(base_model(seed, base_p, base_v, 0, 0, 0), "EE2:${seed_str}:${prestige_str}:${victory_str}:", count, tape)
                    }
                _ => init(0)
            }
        }
        ["EE3", seed_str, prestige_str, victory_str, debt_str, relief_str, losses_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(prestige_str), parse_canonical_u64(victory_str), parse_canonical_u64(debt_str), parse_canonical_u64(relief_str), parse_canonical_u64(losses_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(base_p), Ok(base_v), Ok(base_debt), Ok(base_relief), Ok(base_losses), Ok(count)) =>
                    if seed >= max_seed or base_p > 100 or base_v > 100 or base_debt > max_hint_debt or base_relief > max_relief or base_losses > max_losses or count > max_command_log {
                        init(0)
                    } else if count == 0 and tape == "" {
                        kept = if base_p > 0 { ", prestige ${base_p.to_str()} kept" } else { "" }
                        debt = if base_debt > 0 { " Hint debt ${base_debt.to_str()} kept." } else { "" }
                        start = {
                            ..base_model(seed, base_p, base_v, base_debt, base_relief, base_losses),
                            notice: "Hearth reset (seed ${seed.to_str()}${kept}).${debt} 'hint' names the goal.",
                        }
                        if snapshot(start) == raw { start } else { init(0) }
                    } else {
                        replay_tape(base_model(seed, base_p, base_v, base_debt, base_relief, base_losses), "EE3:${seed_str}:${prestige_str}:${victory_str}:${debt_str}:${relief_str}:${losses_str}:", count, tape)
                    }
                _ => init(0)
            }
        }
        _ => init(0)
    }
}

# ---------------------------------------------------------------------------
# Test Helpers
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.rng == b.rng and
        a.phase == b.phase and
        a.warmth == b.warmth and
        a.embers == b.embers and
        a.beacon_lit == b.beacon_lit and
        a.prestige == b.prestige and
        a.hint_debt == b.hint_debt and
        a.relief == b.relief and
        a.losses == b.losses and
        a.ended == b.ended
}

escape_free_and_narrow : Str -> Bool
escape_free_and_narrow = |text| {
    bytes = Str.to_utf8(text)
    no_esc = List.all(bytes, |b| b != 27 and (b == 10 or (b >= 32 and b <= 126)))
    lines_ok = List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= 78)
    no_esc and lines_ok
}

# ---------------------------------------------------------------------------
# Expect Tests (61 expect blocks)
# ---------------------------------------------------------------------------

# 1. Init invariants: phase 1, warmth > 0, conserved bank, valid EE1 engine snapshot.
expect {
    s = init(0)
    s.phase == 1 and s.warmth == 20 and s.embers == 10 and !s.beacon_lit and
        Currency.conserved(s.bank) and Str.starts_with(engine_snapshot_str(s), "EE1:")
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect init(1000042).seed == 42 and same_model(init(77), init(77)) and init(1).rng != init(2).rng

# 3. `seed <n>` command restarts deterministically with new seed.
expect {
    s = play(init(0), ["stoke", "gather", "seed 123"])
    s.seed == 123 and s.phase == 1 and s.eng.ore == 0 and snapshot(s) == "EE1:123:0:"
}

# 4. Invalid `seed` leaves state untouched with usage message.
expect {
    s = update(init(5), 1, "seed nope")
    s.seed == 5 and Str.contains(s.notice, "Usage:")
}

# 5. Stoking burns 1 wood/fuel for warmth+embers; with nothing to burn it
# is refused, and cold ash relights to exactly 10 for 5 embers.
expect {
    refused = update(init(0), 1, "stoke")
    s1 = play(init(0), ["gather", "stoke"])
    cold = play(init(0), ["gather", "gather", "gather", "gather", "gather"])
    relit = update(cold, 1, "stoke")
    Str.contains(refused.notice, "Nothing to burn") and
        s1.warmth == 38 and s1.embers == 16 and s1.eng.wood == 1 and
        relit.warmth == 10 and relit.embers == cold.embers - 5
}

# 6. Gathering calls Engine.gather, transfers conserved SCR, and chills warmth.
expect {
    s = update(init(0), 1, "gather")
    s.eng.ore == 3 and s.eng.wood == 2 and hearth_bal(s.bank, "SCR") == 2 and
        s.warmth == 16 and Currency.conserved(s.bank)
}

# 7. Gathering is refused when warmth reaches 0 until player stokes.
expect {
    cold = play(init(0), ["gather", "gather", "gather", "gather", "gather"])
    blocked = update(cold, 1, "gather")
    relit = update(blocked, 1, "stoke")
    cold.warmth == 0 and blocked.eng.ore == cold.eng.ore and
        Str.contains(blocked.notice, "cold") and relit.warmth > 0
}

# 8. Fuel splits 1 wood into 4 fuel and adds warmth.
expect {
    s = play(init(0), ["g", "f"])
    s.eng.wood == 1 and s.eng.fuel == 4 and s.warmth == 17
}

# 9. Fuel fails cleanly with 0 wood.
expect {
    s = update(init(0), 1, "fuel")
    s.eng.fuel == 0 and Str.contains(s.notice, "Need 1 wood")
}

# 10. Building kiln consumes 6 ore + 4 wood, unlocks Phase II, and brings 2 survivors.
expect {
    s = play(init(0), ["g", "g", "build kiln"])
    s.eng.kiln and s.eng.ore == 0 and s.eng.wood == 0 and s.phase == 2 and s.workers_total == 2
}

# 11. Building kiln twice or without resources fails cleanly.
expect {
    s_no = update(init(0), 1, "build kiln")
    s_dup = play(init(0), ["g", "g", "build kiln", "build kiln"])
    Str.contains(s_no.notice, "6 ore") and Str.contains(s_dup.notice, "already")
}

# 12. Advance validates 1..60 tick bounds.
expect {
    s0 = update(init(0), 1, "advance 0")
    s61 = update(init(0), 1, "advance 61")
    s0.eng.ticks == 0 and s61.eng.ticks == 0 and Str.contains(s0.notice, "1..60")
}

# 13. Kiln smelting via advance produces ingots and preserves Engine.snapshot validity.
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "fuel", "advance 4"])
    s.eng.ingots == 4 and s.eng.total == 4 and s.eng.ticks == 4 and
        Str.starts_with(engine_snapshot_str(s), "EE1:")
}

# 14. Bellows require 4 ingots and double kiln output per tick.
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "fuel", "advance 4", "build bellows", "g", "g", "fuel", "advance 2"])
    s.eng.bellows and s.eng.total == 8 and avail_ingots(s) == 4
}

# 15. Building trap consumes conserved SCR and yields passive SCR on advance.
expect {
    s = play(init(0), ["g", "g", "build kiln", "build trap"])
    s_after = update(s, 1, "advance 6")
    s.traps == 1 and hearth_bal(s.bank, "SCR") == 1 and hearth_bal(s_after.bank, "SCR") == 3 and
        Currency.conserved(s_after.bank)
}

# 16. Trap cap enforced at max_traps (5).
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "g", "g", "g", "g", "s", "g", "g", "build trap", "build trap", "build trap", "build trap", "build trap", "build trap"])
    s.traps == 5 and Str.contains(s.notice, "Maximum")
}

# 17. Worker assignment distributes idle workers and `assign idle` resets them.
expect {
    s1 = play(init(0), ["g", "g", "build kiln", "assign gather 1", "assign smith 1"])
    s_blocked = update(s1, 1, "assign fuel 1")
    s_reset = update(s1, 1, "assign idle")
    s1.w_gather == 1 and s1.w_smith == 1 and workers_idle(s1) == 0 and
        Str.contains(s_blocked.notice, "No idle") and workers_idle(s_reset) == 2
}

# 18. Crafting iron consumes 2 available ingots + 2 SCR, grants 1 IRN, keeps conservation.
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "fuel", "advance 4", "craft iron"])
    hearth_bal(s.bank, "IRN") == 1 and avail_ingots(s) == 2 and s.ingots_spent == 2 and
        Currency.conserved(s.bank) and Str.starts_with(engine_snapshot_str(s), "EE1:")
}

# 19. Salvage converts available ingots to conserved SCR without touching Engine invariants.
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "fuel", "advance 4", "salvage 2"])
    avail_ingots(s) == 2 and hearth_bal(s.bank, "SCR") == 14 and
        Currency.conserved(s.bank) and Str.starts_with(engine_snapshot_str(s), "EE1:")
}

# 20. Building bellows respects `ingots_spent` (cannot spend already-allocated ingots).
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "fuel", "advance 4", "salvage 1", "build bellows"])
    !s.eng.bellows and avail_ingots(s) == 3 and Str.contains(s.notice, "4 available ingots")
}

# 21. Hut requires 5 SCR + 1 IRN and adds +2 workers.
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "fuel", "advance 4", "craft iron", "build hut"])
    s.huts == 1 and s.workers_total == 4 and Currency.conserved(s.bank)
}

# 22. Smelter auto-refines IRN during advance when ingots & SCR are available.
expect {
    s = play(init(0), [
        "g", "g", "build kiln",
        "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "build smelter",
        "s", "g", "g", "fuel", "advance 4",
    ])
    s.smelters == 1 and hearth_bal(s.bank, "IRN") >= 1 and Currency.conserved(s.bank)
}

# 23. Building forge unlocks Phase III and precision glass/coil crafting.
expect {
    s_forge = play(init(0), [
        "g", "g", "build kiln",
        "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "craft iron", "craft iron", "craft iron", "craft iron",
        "build forge",
    ])
    s_forge.forges == 1 and s_forge.phase == 3 and Currency.conserved(s_forge.bank)
}

# 24. Expeditions are blocked in Phase 1/2.
expect {
    s = update(init(0), 1, "scout short")
    s.expeditions == 0 and Str.contains(s.notice, "Phase III")
}

# 25. Crafting glass and coils works once forge is built.
expect {
    s = play(init(0), [
        "g", "g", "build kiln",
        "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "craft iron", "craft iron", "craft iron", "craft iron",
        "build forge",
        "s", "g", "g", "fuel", "advance 4",
        "craft iron", "craft iron", "craft iron", "craft iron",
        "craft glass", "craft glass", "craft coil",
    ])
    hearth_bal(s.bank, "COL") >= 1 and Currency.conserved(s.bank)
}

# 26. Reaching 20 lifetime ingots triggers Engine.milestone and unlocks Phase III.
expect {
    s = play(init(0), [
        "g", "g", "build kiln",
        "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "fuel", "advance 4",
    ])
    Engine.milestone(s.eng) and s.phase >= 3 and Str.contains(records(s), "milestone:twenty_ingots\",\"predicate\":\"reached\",\"object\":\"true\"")
}

# 27. Seeded expeditions yield relics and unlock Phase IV after 2 trips.
expect {
    s = play(init(0), [
        "g", "g", "build kiln",
        "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "craft iron", "craft iron", "craft iron", "craft iron",
        "build forge",
        "g", "g", "fuel", "s", "advance 4",
        "g", "g", "fuel", "s", "advance 4",
        "craft iron", "craft iron", "craft iron",
        "g", "fuel", "s", "scout short",
        "g", "fuel", "s", "scout short",
        "g", "fuel", "s", "scout short",
    ])
    s.expeditions >= 2 and s.relics_found >= 2 and s.phase == 4 and Currency.conserved(s.bank)
}

# 28. Different seeds produce deterministic yet distinct expedition outcomes.
expect {
    run_seed = |sd| play(init(sd), [
        "g", "g", "build kiln",
        "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "craft iron", "craft iron", "craft iron", "craft iron",
        "build forge",
        "s", "g", "g", "fuel", "advance 4",
        "craft iron",
        "s", "scout short",
    ])
    a1 = run_seed(11)
    a2 = run_seed(11)
    b = run_seed(29)
    same_model(a1, a2) and a1.rng != b.rng
}

# 29. Full Signal Beacon assembly + ignition achieves victory and prestige works cleanly.
expect {
    base = play(init(0), [
        "g", "g", "build kiln",
        "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "craft iron", "craft iron", "craft iron", "craft iron",
        "build forge",
        "s", "g", "g", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "g", "g", "fuel", "advance 4",
        "salvage 6", "salvage 6",
        "craft iron", "craft iron", "craft iron", "craft iron", "craft iron",
        "craft iron", "craft iron", "craft iron", "craft iron", "craft iron",
        "craft iron", "craft iron", "craft iron", "craft iron",
        "s", "s", "scout short",
        "s", "s", "scout deep",
        "s", "s", "scout deep",
        "craft glass",
        "s", "g", "fuel",
        "beacon frame",
        "beacon lens",
        "beacon core",
        "s", "s", "ignite",
    ])
    after_p = update(base, 1, "prestige")
    base.beacon_lit and base.victory_count == 1 and
        Str.contains(records(base), "\"beacon_lit\":true") and
        Str.contains(records(base), "\"outcome\":\"won\"") and
        Str.contains(base.notice, "VICTORY! Grade ") and
        Str.contains(records(base), "\"grade\":\"") and
        Str.contains(view(base), "GRADE: ${grade_of(base)}") and
        Currency.conserved(base.bank) and
        after_p.prestige == 1 and after_p.victory_count == 1 and after_p.phase == 1 and
        !after_p.beacon_lit and Currency.conserved(after_p.bank)
}

# 30. Ignite refused if missing beacon parts or insufficient warmth/fuel.
expect {
    s = update(init(0), 1, "ignite")
    !s.beacon_lit and Str.contains(s.notice, "frame")
}

# 31. Trade relic -> SCR+GLS and SCR -> IRN preserve conservation.
expect {
    s = play(init(0), ["g", "g", "build kiln", "trade iron"])
    hearth_bal(s.bank, "IRN") == 1 and hearth_bal(s.bank, "SCR") == 0 and Currency.conserved(s.bank)
}

# 32. Canonical snapshot/restore round-trips multi-phase state exactly.
expect {
    s = play(init(42), ["stoke", "gather", "gather", "build kiln", "assign gather 1", "g", "g", "fuel", "advance 4", "craft iron"])
    tok = snapshot(s)
    restored = restore(tok)
    Str.starts_with(tok, "EE1:42:") and same_model(s, restored)
}

# 33. Malformed, tampered, and out-of-range restore inputs fall back to init(0).
expect {
    bad1 = restore("garbage")
    bad2 = restore("EE1:0:1:nonempty;extra")
    bad3 = restore("EE1:00:0:")
    bad4 = restore("EE1:9999999:0:")
    bad5 = restore("EE1:0:0:leftover")
    bad6 = restore("EE1:0:1:")
    bad7 = restore("EE2:0:0:")
    zero = init(0)
    same_model(bad1, zero) and same_model(bad2, zero) and same_model(bad3, zero) and
        same_model(bad4, zero) and same_model(bad5, zero) and same_model(bad6, zero) and
        same_model(bad7, zero)
}

# 34. `records` JSON includes app_result (completion), conserved, phase, beacon_lit, graph_records.
expect {
    s = play(init(7), ["stoke", "g", "g", "build kiln"])
    r = records(s)
    Str.contains(r, "\"app_id\":\"ember-engine-idle\"") and
        Str.contains(r, "\"app_result\":") and
        Str.contains(r, "\"result_kind\":\"completion\"") and
        Str.contains(r, "\"conserved\":true") and
        Str.contains(r, "\"phase\":2") and
        Str.contains(r, "\"beacon_lit\":false") and
        Str.contains(r, "\"graph_records\":[") and
        Str.contains(r, "id.ember-engine-idle/v1:milestone:kiln") and
        Str.contains(r, "\"engine_snapshot\":\"EE1:")
}

# 35. Escape-free ASCII (0x1B-free) and <= 78 cols across ALL views and phases; stdio records toggle works.
expect {
    s1 = init(0)
    s2 = play(init(0), ["g", "g", "build kiln", "assign gather 1"])
    s3 = play(init(0), [
        "g", "g", "build kiln", "g", "g", "fuel", "advance 4", "build bellows",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "s", "g", "g", "g", "g", "fuel", "advance 4",
        "craft iron", "craft iron", "craft iron", "craft iron", "build forge",
    ])
    sr = stdio_update(s2, "records")
    sr_off = stdio_update(sr, "records")
    escape_free_and_narrow(view(s1)) and
        escape_free_and_narrow(view(s2)) and
        escape_free_and_narrow(view(s3)) and
        escape_free_and_narrow(view(update(s2, 1, "help"))) and
        escape_free_and_narrow(view(update(s2, 1, "ledger"))) and
        escape_free_and_narrow(view(update(s2, 1, "beacon"))) and
        escape_free_and_narrow(view(update(s2, 1, "graph"))) and
        escape_free_and_narrow(view(update(s2, 1, "legend"))) and
        escape_free_and_narrow(layout(s2, 80, 24)) and
        stdio_view(sr) == records(s2) and sr_off.inspect == "" and
        same_model(sr, restore(snapshot(sr)))
}

# 36. Quarter-test regressions: stoke spam cannot farm warmth/embers/score,
# and advance chunking does not change worker output.
expect {
    s = play(init(0), List.repeat("stoke", 20))
    s.warmth == 20 and s.embers == 10 and score_of(s) == score_of(init(0))
}
expect {
    base = play(init(0), ["g", "g", "build kiln", "assign gather 1", "fuel", "fuel"])
    bulk = update(base, 1, "advance 20")
    drip = play(base, List.repeat("advance 1", 20))
    bulk.eng.ore == drip.eng.ore and bulk.eng.wood == drip.eng.wood and
        hearth_bal(bulk.bank, "SCR") == hearth_bal(drip.bank, "SCR")
}

# 37. Button row + live score/goal are declared in the main and help views.
expect {
    v = view(init(0))
    Str.contains(v, "Buttons: gather | hint | reset | help") and
        Str.contains(v, "SCORE: 0 GRADE: - HINT-DEBT: 0/20") and
        Str.contains(v, "GOAL: build kiln (ore 0/6 wood 0/4)") and
        Str.contains(v, "DANGER: none") and
        Str.contains(view(update(init(0), 1, "help")), "Buttons: gather | hint | reset | help") and
        escape_free_and_narrow(v)
}

# 38. Danger warnings: cold hearth, low warmth, and idle kiln; none at init.
expect {
    cold = play(init(0), ["gather", "gather", "gather", "gather", "gather"])
    low = play(init(0), ["gather", "gather"])
    idle = play(init(0), ["g", "g", "build kiln"])
    Str.contains(view(cold), "! DANGER: hearth cold") and
        Str.contains(view(low), "! DANGER: warmth low (12/100)") and
        Str.contains(view(idle), "! DANGER: no fuel or wood") and
        Str.contains(view(init(0)), "DANGER: none") and
        !Str.contains(view(init(0)), "! DANGER") and
        escape_free_and_narrow(view(cold))
}

# 39. Hint names the exact next objective with have/need counts, changes nothing.
expect {
    h0 = update(init(0), 1, "hint")
    ready = play(init(0), ["g", "g"])
    h1 = update(ready, 1, "h")
    base = play(init(0), ["g", "g", "build kiln"])
    h2 = update({ ..base, phase: 4, forges: 1 }, 1, "hint")
    h3 = update({ ..base, phase: 4, forges: 1, beacon_frame: Bool.True, beacon_lens: Bool.True, beacon_core: Bool.True }, 1, "hint")
    Str.contains(h0.notice, "'gather' toward the kiln: ore 0/6, wood 0/4") and
        Str.contains(h1.notice, "'build kiln' now") and
        h1.eng.ore == ready.eng.ore and h1.warmth == ready.warmth and
        h0.hint_debt == 1 and h1.hint_debt == 1 and
        Str.contains(h0.notice, "hint debt 1/20, -25 score") and
        Str.contains(h2.notice, "Beacon frame needs 5 IRN + 6 SCR") and
        Str.contains(h3.notice, "'stoke' to 40+ warmth")
}

# 40. Word aliases and button labels canonicalise before recording, so every
# spelling produces the identical tape and state.
expect {
    a = play(init(0), ["collect", "collect", "b kiln", "inv", "wait"])
    b = play(init(0), ["gather", "gather", "build kiln", "ledger", "advance 1"])
    labels = play(init(0), ["Gather", "Fuel", "Hint"])
    same_model(a, b) and
        snapshot(a) == "EE1:0:5:gather;gather;build kiln;ledger;advance 1" and
        snapshot(labels) == "EE1:0:3:gather;fuel;hint"
}

# 41. Legacy snapshot tapes recorded with aliases still restore exactly.
expect {
    r1 = restore("EE1:0:3:g;g;build kiln")
    r2 = restore("EE1:0:2:g;f")
    r3 = restore("EE1:0:1:wait")
    r1.eng.kiln and r1.phase == 2 and
        snapshot(r1) == "EE1:0:3:gather;gather;build kiln" and
        r2.warmth == 17 and r2.eng.fuel == 4 and
        r3.eng.ticks == 1 and snapshot(r3) == "EE1:0:1:advance 1"
}

# 42. `next` before the win names the remaining goal; after the win it starts
# the harder prestige run (bonus warmth/embers, victories kept).
expect {
    early = update(init(0), 1, "next")
    lit = { ..init(0), beacon_lit: Bool.True, victory_count: 1 }
    after = update(lit, 1, "next")
    Str.contains(early.notice, "Next run unlocks after igniting") and
        early.prestige == 0 and early.eng.ore == 0 and
        after.prestige == 1 and after.phase == 1 and !after.beacon_lit and
        after.warmth == 35 and after.embers == 25 and after.victory_count == 1
}

# 43. Reset preserves prestige difficulty/bonuses and victories, clears the
# run, and snapshot replay through a reset round-trips exactly.
expect {
    base = play(init(0), ["gather", "gather"])
    reset = update({ ..base, prestige: 2, victory_count: 1 }, 1, "reset")
    s = play(init(0), ["gather", "gather", "reset", "gather"])
    reset.prestige == 2 and reset.victory_count == 1 and reset.eng.ore == 0 and
        reset.warmth == 50 and reset.embers == 40 and reset.phase == 1 and
        Str.contains(reset.notice, "prestige 2 kept") and
        same_model(s, restore(snapshot(s)))
}

# 44. Prestige runs are harder: colder ash chills each gather further.
expect {
    normal = update(init(0), 1, "gather")
    hard = update({ ..init(0), prestige: 2 }, 1, "gather")
    normal.warmth == 16 and hard.warmth == 14 and hearth_bal(hard.bank, "SCR") == 4
}

# 45. Live score/goal line tracks progress into Phase II.
expect {
    s = play(init(0), ["g", "g", "build kiln", "g", "g", "fuel", "advance 4"])
    Str.contains(view(s), "SCORE: 40 GRADE: -") and Str.contains(view(s), "GOAL: build forge (IRN 0/4 SCR 8/6)") and
        escape_free_and_narrow(view(s))
}

# 46. LOSE to completion: repeated cold relights drain the ember reserve;
# the third cold hearth loses (grade F, outcome lost), active commands are
# refused with feedback, and reset restarts the run.
expect {
    lost = play(init(0), [
        "gather", "gather", "gather", "gather", "gather", "stoke",
        "gather", "gather", "gather", "stoke",
        "gather", "gather", "gather", "stoke",
    ])
    blocked = update(lost, 1, "gather")
    blocked_adv = update(lost, 1, "advance 4")
    back = update(lost, 1, "reset")
    is_lost(lost) and lost.warmth == 0 and lost.embers == 0 and
        Str.contains(lost.notice, "RUN LOST") and
        Str.contains(view(lost), "! DANGER: ASH COLD - RUN LOST") and
        Str.contains(view(lost), "GRADE: F") and
        Str.contains(records(lost), "\"outcome\":\"lost\"") and
        Str.contains(records(lost), "\"lost\":true") and
        blocked.eng.ore == lost.eng.ore and
        blocked_adv.eng.ticks == lost.eng.ticks and
        Str.contains(update(lost, 1, "hint").notice, "RUN LOST (grade F)") and
        back.warmth == 30 and back.embers == 15 and back.relief == 1 and
        back.losses == 1 and !is_lost(back) and
        same_model(lost, restore(snapshot(lost))) and
        escape_free_and_narrow(view(lost))
}

# 47. Declared Buttons row verbatim: bracketed/capitalised labels take the
# same canonical path as typing; empty and bare commands get feedback.
expect {
    labels = play(init(0), ["[Gather]", "[FUEL]", "[Hint]", "[Next]"])
    typed = play(init(0), ["gather", "fuel", "hint", "next"])
    empty = update(typed, 1, "   ")
    bare = play(init(0), ["build"])
    same_model(labels, typed) and
        snapshot(labels) == "EE1:0:4:gather;fuel;hint;next" and
        update(labels, 1, "[Reset]").eng.ore == 0 and
        Str.contains(empty.notice, "No command given") and
        empty.eng.ore == typed.eng.ore and
        Str.contains(bare.notice, "Usage: build") and
        Str.contains(update(init(0), 1, "craft").notice, "Usage: craft")
}

# 48. Cold hearth stops idle work and fuel-splitting (no free resurrection),
# and advance buffers never heat the hearth above its starting warmth.
expect {
    cold = play(init(0), ["gather", "gather", "gather", "gather", "gather"])
    cold_fuel = update(cold, 1, "fuel")
    cold_adv = update(cold, 1, "advance 4")
    base = play(init(0), ["g", "g", "build kiln", "assign fuel 2"])
    warm = { ..base, warmth: 50, eng: { ..base.eng, wood: 20 } }
    adv = update(warm, 1, "advance 60")
    cold_fuel.eng.fuel == cold.eng.fuel and Str.contains(cold_fuel.notice, "cold") and
        cold_adv.eng.ticks == cold.eng.ticks and Str.contains(cold_adv.notice, "idle work stopped") and
        adv.warmth <= 50 and adv.eng.ticks == 60
}

# 49. Full-tape reset keeps prestige/victories through snapshot/restore via
# the EE2 header, and play after it still round-trips; tampered EE2 fails.
expect {
    full = { ..init(3), prestige: 2, victory_count: 1, command_log: List.repeat("hint", 2000) }
    reset = update(full, 1, "reset")
    after = update(reset, 1, "gather")
    snapshot(reset) == "EE2:3:2:1:0:" and
        reset.prestige == 2 and reset.warmth == 50 and
        same_model(reset, restore(snapshot(reset))) and
        snapshot(after) == "EE2:3:2:1:1:gather" and
        same_model(after, restore(snapshot(after))) and
        same_model(restore("EE2:3:2:1:1:stoke;gather"), init(0)) and
        same_model(restore("EE2:3:0:0:0:"), init(0))
}

# 50. Prestige escalation: hotter ignite requirement, pricier relight, and
# an offset expedition RNG so the same seed scouts differently.
expect {
    base = init(0)
    ready = {
        ..base,
        prestige: 1,
        beacon_frame: Bool.True,
        beacon_lens: Bool.True,
        beacon_core: Bool.True,
        warmth: 42,
        eng: { ..base.eng, fuel: 2 },
    }
    refused = update(ready, 1, "ignite")
    lit = update({ ..ready, warmth: 45 }, 1, "ignite")
    after = update(lit, 1, "next")
    !refused.beacon_lit and Str.contains(refused.notice, "45 warmth") and
        lit.beacon_lit and after.prestige == 2 and
        relight_cost(after) == 7 and ignite_warmth_req(after) == 50 and
        after.rng != init(0).rng
}

# 51. Gather/fuel loop no longer heats for free: each gather+fuel+fuel
# cycle nets colder, so stoking (burning) stays the warmth source.
expect {
    s = play(init(0), ["gather", "fuel", "fuel", "gather", "fuel", "fuel"])
    s.warmth == 16 and s.eng.fuel == 16
}

# 52. Danger/hint warn before the losing cold hearth when embers are short.
expect {
    low = { ..init(0), warmth: 8, embers: 3 }
    Str.contains(view(low), "cold loses") and
        Str.contains(update(low, 1, "hint").notice, "loses the run") and
        escape_free_and_narrow(view(low))
}

# 53. Junk / wrong arity / out-of-range input is an ERROR with zero state
# change: snapshot, records, and the open inspection view are untouched.
expect {
    base = play(init(0), ["gather", "help"])
    junk_ok = |c| {
        j = update(base, 1, c)
        snapshot(j) == snapshot(base) and records(j) == records(base) and
            j.inspect == "help" and Str.starts_with(j.notice, "ERROR:")
    }
    List.all(
        ["gather junk", "build kiln extra", "advance 61", "advance x", "assign gather 99", "seed nope", "seed", "frobnicate", "reset now", "hint please", "quit now", "build rocket", "scout sideways", "beacon roof", "salvage 21", ""],
        junk_ok,
    )
}

# 54. Hint debt accumulates (capped), is priced into score, and survives
# reset, quit+reset, seed, prestige, and snapshot/restore.
expect {
    h = play(init(0), ["hint", "hint"])
    reset = update(h, 1, "reset")
    quit = update(h, 1, "quit")
    qreset = update(quit, 1, "reset")
    seeded = update(h, 1, "seed 7")
    capped = play(init(0), List.repeat("hint", 25))
    lit = { ..h, beacon_lit: Bool.True, victory_count: 1 }
    after_next = update(lit, 1, "next")
    h.hint_debt == 2 and reset.hint_debt == 2 and
        same_model(reset, restore(snapshot(reset))) and
        quit.ended and grade_of(quit) == "F" and
        Str.contains(records(quit), "\"outcome\":\"lost\"") and
        update(quit, 1, "gather").eng.ore == 0 and
        qreset.hint_debt == 2 and !qreset.ended and
        seeded.hint_debt == 2 and snapshot(seeded) == "EE3:7:0:0:2:0:0:0:" and
        restore(snapshot(seeded)).hint_debt == 2 and
        snapshot(restore(snapshot(seeded))) == snapshot(seeded) and
        capped.hint_debt == 20 and
        after_next.hint_debt == 2 and after_next.prestige == 1
}

# 55. Buttons row is state-aware verbatim plain commands: no dead,
# unaffordable, or locked labels; bracketed multiword labels canonicalise.
expect {
    ready = play(init(0), ["gather", "gather"])
    cold = play(init(0), ["gather", "gather", "gather", "gather", "gather"])
    lost = play(init(0), [
        "gather", "gather", "gather", "gather", "gather", "stoke",
        "gather", "gather", "gather", "stoke",
        "gather", "gather", "gather", "stoke",
    ])
    lit = { ..init(0), beacon_lit: Bool.True, victory_count: 1 }
    bracketed = update(ready, 1, "[Build Kiln]")
    button_row(init(0)) == "Buttons: gather | hint | reset | help" and
        button_row(ready) == "Buttons: build kiln | gather | stoke | fuel | hint | reset | trade iron | help" and
        button_row(cold) == "Buttons: stoke | hint | reset | help" and
        button_row(lost) == "Buttons: reset | hint | help" and
        button_row(lit) == "Buttons: next | gather | hint | reset | help" and
        bracketed.eng.kiln and
        snapshot(bracketed) == "EE1:0:3:gather;gather;build kiln" and
        escape_free_and_narrow(view(ready))
}

# 56. GOAL/DANGER/SCORE/GRADE are labelled in every view; records stays
# pure JSON (no Buttons line) with the new carry-over fields.
expect {
    labelled = |v| Str.contains(v, "GOAL:") and Str.contains(v, "DANGER:") and
        Str.contains(v, "SCORE:") and Str.contains(v, "GRADE:")
    views = [
        view(init(0)),
        view(update(init(0), 1, "help")),
        view(update(init(0), 1, "ledger")),
        view(update(init(0), 1, "beacon")),
        view(update(init(0), 1, "graph")),
        view(update(init(0), 1, "legend")),
    ]
    List.all(views, labelled) and
        Str.contains(records(init(0)), "\"hint_debt\":0") and
        Str.contains(records(init(0)), "\"relief\":0") and
        !Str.contains(records(init(0)), "Buttons:")
}

# 57. Loss eases (relief, capped) and win escalates on reset, so neither
# identical-board victory farming nor repeated identical losses occur.
expect {
    lost = play(init(0), [
        "gather", "gather", "gather", "gather", "gather", "stoke",
        "gather", "gather", "gather", "stoke",
        "gather", "gather", "gather", "stoke",
    ])
    back = update(lost, 1, "reset")
    seeded = update(lost, 1, "seed 9")
    capped = update({ ..lost, relief: 3 }, 1, "reset")
    lit = { ..init(0), beacon_lit: Bool.True, victory_count: 1 }
    escalated = update(lit, 1, "reset")
    back.relief == 1 and back.losses == 1 and back.warmth == 30 and back.embers == 15 and
        same_model(back, restore(snapshot(back))) and
        seeded.relief == 1 and seeded.losses == 1 and seeded.warmth == 30 and
        snapshot(seeded) == "EE3:9:0:0:0:1:1:0:" and
        restore(snapshot(seeded)).relief == 1 and
        capped.relief == 3 and capped.warmth == 50 and capped.embers == 25 and
        escalated.prestige == 1 and escalated.warmth == 35 and escalated.embers == 25 and
        escalated.rng != init(0).rng and Str.contains(escalated.notice, "win escalates")
}

# 58. Snapshot forgery bounds: out-of-range EE2/EE3 headers, non-canonical
# EE3, and junk tapes fall back to init(0); fresh EE1 is byte-identical
# and a legitimate EE3 debt tape restores exactly.
expect {
    zero = init(0)
    legit = restore("EE3:0:0:0:2:0:0:1:hint")
    snapshot(init(5)) == "EE1:5:0:" and same_model(restore("EE1:5:0:"), init(5)) and
        legit.hint_debt == 3 and snapshot(legit) == "EE3:0:0:0:2:0:0:1:hint" and
        same_model(restore("EE3:0:0:0:21:0:0:0:"), zero) and
        same_model(restore("EE3:0:0:0:0:4:0:0:"), zero) and
        same_model(restore("EE3:0:0:0:0:0:21:0:"), zero) and
        same_model(restore("EE2:0:101:0:0:"), zero) and
        same_model(restore("EE3:0:101:0:1:0:0:0:"), zero) and
        same_model(restore("EE3:0:0:0:0:0:0:0:"), zero) and
        same_model(restore("EE1:0:1:frobnicate"), zero)
}

# 59. Cold hearth blocks workshop work too (build/trade/assign), not just
# gather/advance; stoke relights and work resumes.
expect {
    base = play(init(0), ["g", "g", "build kiln"])
    cold = { ..base, warmth: 0 }
    trap = update(cold, 1, "build trap")
    trade = update(cold, 1, "trade iron")
    assign = update(cold, 1, "assign gather 1")
    relit = update(cold, 1, "stoke")
    trap.traps == 0 and Str.contains(trap.notice, "cold") and
        hearth_bal(trade.bank, "SCR") == hearth_bal(cold.bank, "SCR") and
        assign.w_gather == 0 and relit.warmth == 10
}

# 60. Grade bands are reachable and hint debt moves the grade; D at 100.
expect {
    base = init(0)
    strong = { ..base, beacon_lit: Bool.True, victory_count: 1, eng: { ..base.eng, total: 100 } }
    indebted = { ..strong, hint_debt: 20 }
    early = { ..base, eng: { ..base.eng, total: 10 } }
    score_of(strong) == 2500 and grade_of(strong) == "A" and
        score_of(indebted) == 2000 and grade_of(indebted) == "B" and
        score_of(early) == 100 and grade_of(early) == "D"
}
