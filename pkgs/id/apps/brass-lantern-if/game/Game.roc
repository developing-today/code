import brass.Episode
import brass.Checkpoint
import brass.Floodgate
import brass.FloodgateCheckpoint
import brass.Harbor
import lib.RocText

## Brass Lantern IF — 3-episode Zork-inspired interactive fiction anthology.
## Integrates all 5 modules of id-brass-lantern:
##   Episode 1: Signal Bell  (Episode + Checkpoint, inner save BL1:...)
##   Episode 2: Floodgate    (Floodgate + FloodgateCheckpoint, inner save BL3:...)
##   Episode 3: Harbor       (Harbor, inner save BL2:...)
## Pure, deterministic, escape-free (0x1B-free, <= 78 cols) across all 8 platforms.

UndoFrame : {
    active_ep : U64,
    ep1 : Episode.State,
    ep2 : Floodgate.State,
    ep3 : Harbor.State,
    oil : U64,
    turns : U64,
    disc_mask : U64,
    last_cmd : Str,
    notice : Str,
    inspect : Str,
}

Model : {
    seed : U64,
    active_ep : U64,
    ep1 : Episode.State,
    ep2 : Floodgate.State,
    ep3 : Harbor.State,
    oil : U64,
    turns : U64,
    disc_mask : U64,
    undo_stack : List(UndoFrame),
    hints : U64,
    undos : U64,
    debt : U64,
    bank : U64,
    round : U64,
    wins : U64,
    losses : U64,
    ease : U64,
    banked_seed1 : U64,
    banked_round : U64,
    flags : U64,
    last_cmd : Str,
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
# Constants
# ---------------------------------------------------------------------------

app_id : Str
app_id = "brass-lantern-if"

max_oil : U64
max_oil = 60

max_turns : U64
max_turns = 100000

max_seed : U64
max_seed = 1000000

max_undo : U64
max_undo = 32

max_disc : U64
max_disc = 12

max_disc_mask : U64
max_disc_mask = 4095

max_score : U64
max_score = 400

box_inner : U64
box_inner = 72

# Discovery bit positions (12 unique clues, +5 pts each = 60 pts max)
disc_ep1_lantern : U64
disc_ep1_lantern = 1

disc_ep1_oil : U64
disc_ep1_oil = 2

disc_ep1_stair : U64
disc_ep1_stair = 4

disc_ep1_bell : U64
disc_ep1_bell = 8

disc_ep2_note : U64
disc_ep2_note = 16

disc_ep2_wheel : U64
disc_ep2_wheel = 32

disc_ep2_pump : U64
disc_ep2_pump = 64

disc_ep2_gate : U64
disc_ep2_gate = 128

disc_ep3_log : U64
disc_ep3_log = 256

disc_ep3_line : U64
disc_ep3_line = 512

disc_ep3_beacon : U64
disc_ep3_beacon = 1024

disc_ep3_boat : U64
disc_ep3_boat = 2048

# ---------------------------------------------------------------------------
# Initialization & Deterministic Seed Weather
# ---------------------------------------------------------------------------

weather_of : U64 -> Str
weather_of = |seed| {
    s = seed % max_seed
    sky = match s % 4 {
        0 => "Cold sea mist"
        1 => "Low salt fog"
        2 => "Sharp gale drizzle"
        _ => "Still silver haze"
    }
    tide = match (s // 4) % 4 {
        0 => "at slack tide"
        1 => "on a rising flood"
        2 => "above the ebb rocks"
        _ => "along the harbor wall"
    }
    tone = match (s // 16) % 3 {
        0 => "distant buoys toll."
        1 => "the breakwater hums."
        _ => "gulls cry overhead."
    }
    "${sky} drifts ${tide}; ${tone}"
}

# Seed sets the oil budget: a clean anthology clear takes ~23 moves, so
# 40/34/28 oil makes wandering cost something on every seed.
oil_budget : U64 -> U64
oil_budget = |seed| match seed % 3 {
    0 => 40
    1 => 34
    _ => 28
}

# Campaign escalation: each won round trims the oil budget by 2
# (floor 24, exactly a clean clear's 24 moves: perfect play only);
# a loss eases the retry by +4 oil.
budget_at : U64, U64, U64 -> U64
budget_at = |seed, round, ease| {
    base = oil_budget(seed)
    trimmed = if base > round * 2 + 24 { base - round * 2 } else { 24 }
    trimmed + ease
}

# Seed varies the solution, not just the weather: even seeds put the
# rescue channel east (legacy), odd seeds put it west. The harbor log,
# objective, and hint all state the channel for the current seed, so a
# memorised "aim east" fails on odd seeds.
beam_dir : U64 -> Str
beam_dir = |seed| if seed % 2 == 0 { "east" } else { "west" }

init : U64 -> Model
init = |seed| {
    clean_seed = seed % max_seed
    {
        seed: clean_seed,
        active_ep: 1,
        ep1: Episode.start,
        ep2: Floodgate.start,
        ep3: Harbor.start,
        oil: oil_budget(clean_seed),
        turns: 0,
        disc_mask: 0,
        undo_stack: [],
        hints: 0,
        undos: 0,
        debt: 0,
        bank: 0,
        round: 0,
        wins: 0,
        losses: 0,
        ease: 0,
        banked_seed1: 0,
        banked_round: 0,
        flags: 0,
        last_cmd: "",
        notice: "A brass lantern hangs in the entry. A workshop lies east; an unlit stair leads north.",
        inspect: "play",
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Bitmask & Scoring Helpers (100% derived, overflow-free)
# ---------------------------------------------------------------------------

has_bit : U64, U64 -> Bool
has_bit = |mask, bit| (mask // bit) % 2 == 1

add_bit : U64, U64 -> U64
add_bit = |mask, bit| if bit == 0 or has_bit(mask, bit) { mask } else { mask + bit }

count_discoveries : U64 -> U64
count_discoveries = |mask| {
    bits = [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048]
    List.fold(bits, 0, |acc, b| if has_bit(mask, b) { acc + 1 } else { acc })
}

episode_name : U64 -> Str
episode_name = |ep| match ep {
    1 => "Signal Bell"
    2 => "Floodgate"
    3 => "Harbor"
    _ => "Signal Bell"
}

ep1_score : Episode.State -> U64
ep1_score = |s| {
    p1 = if s.lantern { 15 } else { 0 }
    p2 = if s.oil or s.lit { 20 } else { 0 }
    p3 = if s.lit { 25 } else { 0 }
    p4 = if s.won { 40 } else { 0 }
    p1 + p2 + p3 + p4
}

ep2_score : Floodgate.State -> U64
ep2_score = |s| {
    p1 = if s.wheel or s.running { 20 } else { 0 }
    p2 = if s.running { 25 } else { 0 }
    p3 = if s.drained { 25 } else { 0 }
    p4 = if s.open { 25 } else { 0 }
    p5 = if s.won { 25 } else { 0 }
    p1 + p2 + p3 + p4 + p5
}

ep3_score : Harbor.State -> U64
ep3_score = |s| {
    p1 = if s.rope { 25 } else { 0 }
    p2 = if s.beam { 30 } else { 0 }
    p3 = if s.won { 45 } else { 0 }
    p1 + p2 + p3
}

episodes_cleared : Model -> U64
episodes_cleared = |m| {
    c1 = if m.ep1.won { 1 } else { 0 }
    c2 = if m.ep2.won { 1 } else { 0 }
    c3 = if m.ep3.won { 1 } else { 0 }
    c1 + c2 + c3
}

all_cleared : Model -> Bool
all_cleared = |m| m.ep1.won and m.ep2.won and m.ep3.won

# The run is lost the moment the lantern dies with episodes uncleared;
# undo/reset/new are the ways back (see update). Winning on the last
# drop of oil still counts: all_cleared is checked first.
is_lost : Model -> Bool
is_lost = |m| m.oil == 0 and !all_cleared(m)

outcome_of : Model -> Str
outcome_of = |m|
    if all_cleared(m) { "won" }
    else if is_lost(m) { "lost" }
    else { "playing" }

rank_of : U64 -> Str
rank_of = |pts|
    if pts >= 400 { "Harbor Legend" }
    else if pts >= 340 { "Keeper of the Light" }
    else if pts >= 240 { "Lantern Keeper" }
    else if pts >= 120 { "Apprentice Keeper" }
    else if pts > 0 { "Deckhand" }
    else { "New Arrival" }

# Human-facing oil denominator: the seed budget (40/34/28), not the
# snapshot-schema ceiling max_oil. A restored legacy save may hold
# more oil than its seed budget; then show what it actually holds.
oil_cap : Model -> U64
oil_cap = |m| {
    budget = budget_at(m.seed, m.round, m.ease)
    if m.oil > budget { m.oil } else { budget }
}

raw_score_of : Model -> U64
raw_score_of = |m| {
    base = ep1_score(m.ep1) + ep2_score(m.ep2) + ep3_score(m.ep3)
    disc_pts = count_discoveries(m.disc_mask) * 5
    bonus = if all_cleared(m) { 20 } else { 0 }
    base + disc_pts + bonus
}

# Hint/undo/abandon debt is deducted from the run score. Debt is paid
# (cleared) only by banking a win; reset/new/seed/quit/restore of a
# current snapshot never erase it.
score_of : Model -> U64
score_of = |m| {
    raw = raw_score_of(m)
    if raw > m.debt { raw - m.debt } else { 0 }
}

# S-F grade on the net score; a lost run is capped at D however many
# points were gathered before the lantern died.
grade_of : Model -> Str
grade_of = |m| {
    pts = score_of(m)
    if is_lost(m) {
        if pts >= 200 { "D" }
        else if pts >= 100 { "E" }
        else { "F" }
    } else if pts >= 380 { "S" }
    else if pts >= 340 { "A" }
    else if pts >= 300 { "B" }
    else if pts >= 240 { "C" }
    else if pts >= 180 { "D" }
    else if pts >= 100 { "E" }
    else { "F" }
}

max_hints : U64
max_hints = 6

# Hint n costs 5*n pts of debt (5,10,15,...); undo #1 is free, later
# undos cost 2,4,6,... These totals are the snapshot forgery floor.
hint_debt_total : U64 -> U64
hint_debt_total = |h| (5 * h * (h + 1)) // 2

undo_debt_total : U64 -> U64
undo_debt_total = |u| u * (if u > 0 { u - 1 } else { 0 })

# Campaign counters saturate at their snapshot bounds so a long
# campaign always restores instead of falling back to a fresh run.
cap_add : U64, U64, U64 -> U64
cap_add = |value, amount, cap| if value + amount > cap { cap } else { value + amount }

# ---------------------------------------------------------------------------
# Engine Checkpoint Token Helpers
# ---------------------------------------------------------------------------

ep1_token : Episode.State -> Str
ep1_token = |s| match Checkpoint.snapshot(s) {
    Ok(tok) => tok
    Err(_) => "BL1:E0000"
}

ep2_token : Floodgate.State -> Str
ep2_token = |s| match FloodgateCheckpoint.snapshot(s) {
    Ok(tok) => tok
    Err(_) => "BL3:Q00000"
}

ep3_token : Harbor.State -> Str
ep3_token = |s| match Harbor.snapshot(s) {
    Ok(tok) => tok
    Err(_) => "BL2:P000"
}

ep1_room_is : Episode.Room, Episode.Room -> Bool
ep1_room_is = |a, b| match (a, b) {
    (Episode.Room.Entry, Episode.Room.Entry) => Bool.True
    (Episode.Room.Workshop, Episode.Room.Workshop) => Bool.True
    (Episode.Room.BellVault, Episode.Room.BellVault) => Bool.True
    _ => Bool.False
}

ep2_room_is : Floodgate.Room, Floodgate.Room -> Bool
ep2_room_is = |a, b| match (a, b) {
    (Floodgate.Room.Quay, Floodgate.Room.Quay) => Bool.True
    (Floodgate.Room.Store, Floodgate.Room.Store) => Bool.True
    (Floodgate.Room.Pump, Floodgate.Room.Pump) => Bool.True
    (Floodgate.Room.Gate, Floodgate.Room.Gate) => Bool.True
    _ => Bool.False
}

ep3_room_is : Harbor.Room, Harbor.Room -> Bool
ep3_room_is = |a, b| match (a, b) {
    (Harbor.Room.Pier, Harbor.Room.Pier) => Bool.True
    (Harbor.Room.Shed, Harbor.Room.Shed) => Bool.True
    (Harbor.Room.Tower, Harbor.Room.Tower) => Bool.True
    _ => Bool.False
}

strip_prefix : Str, Str -> Str
strip_prefix = |s, prefix| {
    sb = Str.to_utf8(s)
    pb = Str.to_utf8(prefix)
    plen = List.len(pb)
    if List.len(sb) >= plen and List.take_first(sb, plen) == pb {
        Str.from_utf8_lossy(List.drop_first(sb, plen))
    } else {
        ""
    }
}

# ---------------------------------------------------------------------------
# Text Normalization & ASCII Utilities
# ---------------------------------------------------------------------------

ascii_lower : Str -> Str
ascii_lower = |s| {
    bytes = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8_lossy(bytes)
}

normalize_cmd : Str -> Str
normalize_cmd = |raw| {
    lower = ascii_lower(Str.trim(raw))
    # Replace tabs/CR/LF with spaces then collapse runs
    cleaned = List.map(Str.to_utf8(lower), |b| if b == 9 or b == 10 or b == 13 { 32 } else { b })
    spaced = Str.from_utf8_lossy(cleaned)
    words = List.keep_if(Str.split_on(spaced, " "), |w| w != "" and w != "the" and w != "a" and w != "an")
    Str.join_with(words, " ")
}

# ---------------------------------------------------------------------------
# Undo Stack Helpers
# ---------------------------------------------------------------------------

capture_frame : Model -> UndoFrame
capture_frame = |m| {
    active_ep: m.active_ep,
    ep1: m.ep1,
    ep2: m.ep2,
    ep3: m.ep3,
    oil: m.oil,
    turns: m.turns,
    disc_mask: m.disc_mask,
    last_cmd: m.last_cmd,
    notice: m.notice,
    inspect: m.inspect,
}

push_undo : Model, UndoFrame -> List(UndoFrame)
push_undo = |m, frame| {
    appended = List.append(m.undo_stack, frame)
    if List.len(appended) > max_undo {
        List.drop_first(appended, List.len(appended) - max_undo)
    } else {
        appended
    }
}

do_undo : Model -> Model
do_undo = |m| match List.last(m.undo_stack) {
    Err(_) => { ..m, notice: "Nothing to undo.", inspect: "play" }
    Ok(frame) => {
        undone_what = if m.last_cmd == "" { "last action" } else { m.last_cmd }
        # Meta (hints/debt/bank/round) is not in the frame, so undo
        # steps the story back without erasing what help cost. The
        # first undo is free; later undos add escalating debt.
        cost = if m.undos == 0 { 0 } else { 2 * m.undos }
        cost_tag = if cost > 0 { " (+${cost.to_str()} debt)" } else { "" }
        {
            ..m,
            active_ep: frame.active_ep,
            ep1: frame.ep1,
            ep2: frame.ep2,
            ep3: frame.ep3,
            oil: frame.oil,
            turns: frame.turns,
            disc_mask: frame.disc_mask,
            undo_stack: List.drop_last(m.undo_stack, 1),
            undos: cap_add(m.undos, 1, 999),
            debt: cap_add(m.debt, cost, 999),
            last_cmd: "undo",
            notice: "Undone: ${undone_what}.${cost_tag}",
            inspect: "play",
        }
    }
}

# ---------------------------------------------------------------------------
# Room / Pack / Exit Helpers
# ---------------------------------------------------------------------------

current_room_name : Model -> Str
current_room_name = |m| match m.active_ep {
    1 => match m.ep1.room {
        Episode.Room.Entry => "Entry"
        Episode.Room.Workshop => "Workshop"
        Episode.Room.BellVault => "Bell Vault"
    }
    2 => match m.ep2.room {
        Floodgate.Room.Quay => "Quay"
        Floodgate.Room.Store => "Store"
        Floodgate.Room.Pump => "Pump Room"
        Floodgate.Room.Gate => "Floodgate"
    }
    _ => match m.ep3.room {
        Harbor.Room.Pier => "Pier"
        Harbor.Room.Shed => "Line Shed"
        Harbor.Room.Tower => "Beacon Tower"
    }
}

current_exits : Model -> Str
current_exits = |m| match m.active_ep {
    1 => match m.ep1.room {
        Episode.Room.Entry =>
            if m.ep1.lit { "east (Workshop), north/up (Bell Vault)" }
            else { "east (Workshop), north/up (dark stair)" }
        Episode.Room.Workshop => "west (Entry)"
        Episode.Room.BellVault => "south/down (Entry)"
    }
    2 => match m.ep2.room {
        Floodgate.Room.Quay => "north (Pump Room), east (Store), west (Floodgate)"
        Floodgate.Room.Store => "west (Quay)"
        Floodgate.Room.Pump => "south (Quay)"
        Floodgate.Room.Gate => "east (Quay)"
    }
    _ => match m.ep3.room {
        Harbor.Room.Pier => "east (Line Shed), north/up (Beacon Tower)"
        Harbor.Room.Shed => "west (Pier)"
        Harbor.Room.Tower => "south/down (Pier)"
    }
}

current_look : Model -> Str
current_look = |m| match m.active_ep {
    1 => Episode.command(m.ep1, "look").text
    2 => Floodgate.command(m.ep2, "look").text
    _ => Harbor.command(m.ep3, "look").text
}

current_pack : Model -> Str
current_pack = |m| match m.active_ep {
    1 => Episode.command(m.ep1, "inventory").text
    2 => Floodgate.command(m.ep2, "inventory").text
    _ => Harbor.command(m.ep3, "inventory").text
}

current_hint : Model -> Str
current_hint = |m| {
    if is_lost(m) {
        "HINT: GAME OVER - the lantern is out of oil. [undo] steps back (debt), [reset]/[new] retry eased on the next seed, debt kept."
    } else {
        hint_for_episode(m)
    }
}

hint_for_episode : Model -> Str
hint_for_episode = |m| match m.active_ep {
    1 =>
        if m.ep1.won {
            "HINT: Signal Bell cleared! Use 'next' for Episode 2: Floodgate."
        } else {
            Episode.command(m.ep1, "hint").text
        }
    2 =>
        if m.ep2.won {
            "HINT: Floodgate cleared! Use 'next' for Episode 3: Harbor."
        } else {
            Floodgate.command(m.ep2, "hint").text
        }
    _ =>
        if m.ep3.won {
            if all_cleared(m) {
                "HINT: All 3 episodes cleared! [score] for grade/rank, [new]/[reset] for a harder next round."
            } else {
                "HINT: Harbor cleared! Switch with 'episode 1' or 'episode 2'."
            }
        } else {
            "${Harbor.command(m.ep3, "hint").text} Seed channel: aim ${beam_dir(m.seed)}."
        }
}

current_engine_help : Model -> Str
current_engine_help = |m| match m.active_ep {
    1 => "Ep1 verbs: look, inv, n/s/e/w/u/d, take lantern, take oil, light lantern, ring bell"
    2 => "Ep2 verbs: look, inv, n/s/e/w, read note, take wheel, fit wheel, drain, raise gate, escort keeper"
    _ => "Ep3 verbs: look, inv, n/s/e/w/u/d, read log, take line, aim east, aim west, throw line"
}

# The one-line goal shown in every view, derived from live state so it
# always names the next milestone (the full spoiler stays behind hint).
current_objective : Model -> Str
current_objective = |m| {
    if all_cleared(m) {
        "All 3 episodes cleared - [new]/[reset] next round (less oil)."
    } else if is_lost(m) {
        "GAME OVER: lantern out of oil - [undo], [reset], or [new]."
    } else {
        match m.active_ep {
            1 =>
                if m.ep1.won { "Ep1 cleared - [next] to Floodgate; clear all 3 to win." }
                else if !m.ep1.lantern { "Ep1: take the brass lantern, then find oil east." }
                else if m.ep1.lit { "Ep1: climb north and ring the signal bell." }
                else if !m.ep1.oil { "Ep1: fetch lamp oil from the workshop (east)." }
                else { "Ep1: light the lantern, then climb north." }
            2 =>
                if m.ep2.won { "Ep2 cleared - [next] to Harbor; clear all 3 to win." }
                else if m.ep2.open { "Ep2: escort the keeper across the drained race." }
                else if m.ep2.drained { "Ep2: raise the floodgate (west)." }
                else if m.ep2.running { "Ep2: drain the race with the fitted pump." }
                else if m.ep2.wheel { "Ep2: fit the valve wheel on the pump (north)." }
                else { "Ep2: take the valve wheel from the store (east)." }
            _ =>
                if m.ep3.won { "Ep3 cleared - finish the other episodes to win." }
                else if m.ep3.beam and m.ep3.rope { "Ep3: throw the rescue line to the pilot (pier)." }
                else if m.ep3.beam { "Ep3: fetch the rescue line from the shed (east)." }
                else if m.ep3.rope { "Ep3: aim the beacon ${beam_dir(m.seed)} from the tower (north)." }
                else { "Ep3: take the rescue line from the shed (east)." }
        }
    }
}

# ---------------------------------------------------------------------------
# Episode Switching
# ---------------------------------------------------------------------------

parse_episode_target : Str -> Try(U64, [Unknown])
parse_episode_target = |arg| match arg {
    "1" | "bell" | "signal" | "signal bell" | "ep1" => Ok(1)
    "2" | "floodgate" | "gate" | "watch" | "ep2" => Ok(2)
    "3" | "harbor" | "port" | "rescue" | "ep3" => Ok(3)
    _ => Err(Unknown)
}

next_ep_of : Model -> U64
next_ep_of = |m| if m.active_ep < 3 { m.active_ep + 1 } else { 1 }

prev_ep_of : Model -> U64
prev_ep_of = |m| if m.active_ep > 1 { m.active_ep - 1 } else { 3 }

switch_episode : Model, U64, Str -> Model
switch_episode = |m, target, raw_cmd| {
    if target == m.active_ep {
        { ..m, last_cmd: raw_cmd, notice: "Already in Episode ${target.to_str()}: ${episode_name(target)}.", inspect: "play" }
    } else {
        frame = capture_frame(m)
        moved = { ..m, active_ep: target, last_cmd: raw_cmd, inspect: "play" }
        status = match target {
            1 => if moved.ep1.won { " [CLEARED]" } else { "" }
            2 => if moved.ep2.won { " [CLEARED]" } else { "" }
            _ => if moved.ep3.won { " [CLEARED]" } else { "" }
        }
        {
            ..moved,
            undo_stack: push_undo(m, frame),
            notice: "Episode ${target.to_str()}/3: ${episode_name(target)}${status}. ${current_look(moved)}",
        }
    }
}

# ---------------------------------------------------------------------------
# Examine / Discoveries & Drop
# ---------------------------------------------------------------------------

ExamineResult : { text : Str, bit : U64 }

examine_ep1 : Episode.State, Str -> ExamineResult
examine_ep1 = |s, target| match target {
    "lantern" | "brass lantern" | "lamp" =>
        if s.lit { { text: "The brass lantern burns steadily, keeping the sea fog at bay.", bit: disc_ep1_lantern } }
        else if s.lantern { { text: "Heavy riveted brass with a glass chimney. It needs oil to light.", bit: disc_ep1_lantern } }
        else if ep1_room_is(s.room, Episode.Room.Entry) { { text: "A sturdy brass lantern hangs on an iron peg by the door.", bit: disc_ep1_lantern } }
        else { { text: "You do not see a lantern here.", bit: 0 } }
    "oil" | "oil flask" | "flask" | "fuel" =>
        if s.oil { { text: "A stoppered tin flask sloshing with lamp oil.", bit: disc_ep1_oil } }
        else if ep1_room_is(s.room, Episode.Room.Workshop) and !s.lit { { text: "A tin flask of clear lamp oil rests on the dusty bench.", bit: disc_ep1_oil } }
        else if s.lit { { text: "The flask is empty; its oil fuels your lit lantern.", bit: disc_ep1_oil } }
        else { { text: "You do not see an oil flask here.", bit: 0 } }
    "stair" | "stairs" | "north" | "passage" =>
        if s.lit { { text: "Worn stone steps climb north into the Bell Vault.", bit: disc_ep1_stair } }
        else { { text: "Cold stone steps vanish into total darkness heading north.", bit: disc_ep1_stair } }
    "bell" | "signal bell" =>
        if ep1_room_is(s.room, Episode.Room.BellVault) {
            if s.won { { text: "The bronze signal bell still hums above the fog-wrapped harbor.", bit: disc_ep1_bell } }
            else { { text: "A massive bronze signal bell hangs ready with a braided rope.", bit: disc_ep1_bell } }
        } else { { text: "You cannot see the signal bell from here.", bit: 0 } }
    "bench" | "workshop" =>
        if ep1_room_is(s.room, Episode.Room.Workshop) { { text: "Salt-crusted carpentry tools line the old repair bench.", bit: 0 } }
        else { { text: "There is no bench here.", bit: 0 } }
    "room" | "here" => { text: Episode.command(s, "look").text, bit: 0 }
    _ => { text: "You notice nothing unusual about '${target}'.", bit: 0 }
}

examine_ep2 : Floodgate.State, Str -> ExamineResult
examine_ep2 = |s, target| match target {
    "note" | "maintenance note" =>
        if ep2_room_is(s.room, Floodgate.Room.Store) {
            { text: "Ink-smudged note: 'Lower the water before raising the floodgate.'", bit: disc_ep2_note }
        } else { { text: "There is no note here.", bit: 0 } }
    "wheel" | "valve wheel" | "valve" | "hook" =>
        if s.wheel { { text: "A heavy spoked iron valve wheel, greased and ready to fit.", bit: disc_ep2_wheel } }
        else if s.running { { text: "The valve wheel is bolted securely onto the pump shaft.", bit: disc_ep2_wheel } }
        else if ep2_room_is(s.room, Floodgate.Room.Store) { { text: "A cast-iron valve wheel hangs on the spare gear hook.", bit: disc_ep2_wheel } }
        else { { text: "You do not see a valve wheel here.", bit: 0 } }
    "pump" | "race" | "water" =>
        if ep2_room_is(s.room, Floodgate.Room.Pump) {
            if s.drained { { text: "The pump hums softly; the race below the gate is drained low.", bit: disc_ep2_pump } }
            else if s.running { { text: "The pump is fitted and primed, waiting to drain the flooded race.", bit: disc_ep2_pump } }
            else { { text: "A squat iron drainage pump missing its valve wheel.", bit: disc_ep2_pump } }
        } else { { text: "You cannot see the pump from here.", bit: 0 } }
    "gate" | "floodgate" | "keeper" =>
        if ep2_room_is(s.room, Floodgate.Room.Gate) {
            if s.won { { text: "The raised gate frames the grateful keeper standing safe beside you.", bit: disc_ep2_gate } }
            else if s.open { { text: "The sluice gate stands open above the drained crossing.", bit: disc_ep2_gate } }
            else { { text: "Timber floodgate timbers groan under dark water; a keeper waits west.", bit: disc_ep2_gate } }
        } else { { text: "You cannot see the floodgate from here.", bit: 0 } }
    "room" | "here" => { text: Floodgate.command(s, "look").text, bit: 0 }
    _ => { text: "You notice nothing unusual about '${target}'.", bit: 0 }
}

examine_ep3 : Harbor.State, Str, Str -> ExamineResult
examine_ep3 = |s, target, dir| match target {
    "log" | "harbor log" | "book" =>
        if ep3_room_is(s.room, Harbor.Room.Shed) {
            { text: "Water-stained harbor log: 'Rescue channel lies ${dir} of the tower.'", bit: disc_ep3_log }
        } else { { text: "There is no harbor log here.", bit: 0 } }
    "line" | "rope" | "rescue line" | "floating line" =>
        if s.rope { { text: "Coiled yellow hemp woven with cork floats for harbor rescues.", bit: disc_ep3_line } }
        else if ep3_room_is(s.room, Harbor.Room.Shed) { { text: "A coiled floating rescue line rests on a dry wooden shelf.", bit: disc_ep3_line } }
        else { { text: "You do not see a rescue line here.", bit: 0 } }
    "beacon" | "tower" | "lamp" | "light" =>
        if ep3_room_is(s.room, Harbor.Room.Tower) {
            if s.beam { { text: "The swivel lens cuts a bright gold path ${dir} across the channel.", bit: disc_ep3_beacon } }
            else { { text: "A Fresnel beacon mounted on brass rails. The log says aim ${dir}.", bit: disc_ep3_beacon } }
        } else { { text: "You can only see the beacon tower rising north of the pier.", bit: 0 } }
    "boat" | "pilot" | "pilot boat" | "channel" | "fog" =>
        if ep3_room_is(s.room, Harbor.Room.Pier) {
            if s.won { { text: "The pilot boat rides tethered beside the pier; the pilot is safe.", bit: disc_ep3_boat } }
            else if s.beam { { text: "Caught in the ${dir} beam, the pilot boat bobs close enough for a line.", bit: disc_ep3_boat } }
            else { { text: "A fogbound pilot boat drifts blindly beyond the end of the pier.", bit: disc_ep3_boat } }
        } else { { text: "The fogbound channel lies back at the pier.", bit: 0 } }
    "room" | "here" => { text: Harbor.command(s, "look").text, bit: 0 }
    _ => { text: "You notice nothing unusual about '${target}'.", bit: 0 }
}

known_noun : Str -> Bool
known_noun = |target| {
    nouns = [
        "lantern", "brass lantern", "lamp", "oil", "oil flask", "flask",
        "fuel", "stair", "stairs", "north", "passage", "bell", "signal bell",
        "bench", "workshop", "note", "maintenance note", "wheel",
        "valve wheel", "valve", "hook", "pump", "race", "water", "gate",
        "floodgate", "keeper", "log", "harbor log", "book", "line", "rope",
        "rescue line", "floating line", "beacon", "tower", "light", "boat",
        "pilot", "pilot boat", "channel", "fog", "room", "here",
    ]
    List.any(nouns, |n| n == target)
}

do_examine : Model, Str, Str -> Model
do_examine = |m, target, raw_cmd| {
    if target == "" {
        { ..m, last_cmd: raw_cmd, notice: current_look(m), inspect: "play" }
    } else if !known_noun(target) {
        { ..m, last_cmd: raw_cmd, notice: "ERROR: no '${target}' here to examine. Nothing changed; try [look].", inspect: "play" }
    } else {
        res = match m.active_ep {
            1 => examine_ep1(m.ep1, target)
            2 => examine_ep2(m.ep2, target)
            _ => examine_ep3(m.ep3, target, beam_dir(m.seed))
        }
        already = res.bit == 0 or has_bit(m.disc_mask, res.bit)
        if !already and is_lost(m) {
            { ..m, last_cmd: raw_cmd, notice: "${res.text} (No discovery scored: GAME OVER, lantern out of oil. [undo] [reset] [new])", inspect: "play" }
        } else if already {
            { ..m, last_cmd: raw_cmd, notice: res.text, inspect: "play" }
        } else {
            frame = capture_frame(m)
            {
                ..m,
                disc_mask: add_bit(m.disc_mask, res.bit),
                undo_stack: push_undo(m, frame),
                last_cmd: raw_cmd,
                notice: "${res.text} (+5 discovery!)",
                inspect: "play",
            }
        }
    }
}

do_drop : Model, Str, Str -> Model
do_drop = |m, target, raw_cmd| {
    msg = if target == "" {
        "ERROR: drop what? Nothing changed."
    } else {
        match m.active_ep {
            1 => match target {
                "lantern" | "brass lantern" | "lamp" =>
                    if m.ep1.lantern { "The brass lantern is too precious to leave behind in the fog." }
                    else { "ERROR: you are not carrying a lantern." }
                "oil" | "oil flask" | "flask" =>
                    if m.ep1.oil { "Better keep the oil flask until the lantern is lit." }
                    else { "ERROR: you are not carrying an oil flask." }
                _ => "ERROR: you are not carrying '${target}'."
            }
            2 => match target {
                "wheel" | "valve wheel" | "valve" =>
                    if m.ep2.wheel { "Keep the valve wheel close; the pump north of the quay needs it." }
                    else { "ERROR: you are not carrying a valve wheel." }
                _ => "ERROR: you are not carrying '${target}'."
            }
            _ => match target {
                "line" | "rope" | "rescue line" | "floating line" =>
                    if m.ep3.rope { "Keep the rescue line coiled; the pilot boat needs it." }
                    else { "ERROR: you are not carrying a rescue line." }
                _ => "ERROR: you are not carrying '${target}'."
            }
        }
    }
    { ..m, last_cmd: raw_cmd, notice: msg, inspect: "play" }
}

# ---------------------------------------------------------------------------
# Natural Command Translator -> id-brass-lantern Engine Verbs
# ---------------------------------------------------------------------------

translate_verb : Model, Str -> Try(Str, [Message(Str)])
translate_verb = |m, cmd| {
    # Strip leading "go " for movement commands
    stripped = if List.take_first(Str.to_utf8(cmd), 3) == Str.to_utf8("go ") {
        strip_prefix(cmd, "go ")
    } else {
        cmd
    }
    match stripped {
        "north" | "n" => Ok("north")
        "south" | "s" => Ok("south")
        "east" | "e" => Ok("east")
        "west" | "w" => Ok("west")
        "up" | "u" =>
            match m.active_ep {
                1 => match m.ep1.room {
                    Episode.Room.Entry => Ok("north")
                    _ => Err(Message("There is no stair leading up here."))
                }
                3 => match m.ep3.room {
                    Harbor.Room.Pier => Ok("north")
                    _ => Err(Message("There is no stair leading up here."))
                }
                _ => Err(Message("There is no stair leading up here."))
            }
        "down" | "d" =>
            match m.active_ep {
                1 => match m.ep1.room {
                    Episode.Room.BellVault => Ok("south")
                    _ => Err(Message("There is no stair leading down here."))
                }
                3 => match m.ep3.room {
                    Harbor.Room.Tower => Ok("south")
                    _ => Err(Message("There is no stair leading down here."))
                }
                _ => Err(Message("There is no stair leading down here."))
            }
        "use lantern" | "use lamp" | "use oil" | "use flask" | "light" | "light lamp" | "light lantern" =>
            Ok("light lantern")
        "use bell" | "ring" | "ring bell" | "ring signal bell" =>
            Ok("ring bell")
        "take lantern" | "get lantern" | "take brass lantern" | "get brass lantern" | "take lamp" | "get lamp" =>
            Ok("take lantern")
        "take oil" | "get oil" | "take oil flask" | "get oil flask" | "take flask" | "get flask" =>
            Ok("take oil")
        "use note" | "read note" | "read maintenance note" =>
            Ok("read note")
        "take wheel" | "get wheel" | "take valve wheel" | "get valve wheel" | "take valve" | "get valve" =>
            Ok("take wheel")
        "fit wheel" | "fit valve" | "fit valve wheel" | "attach wheel" | "install wheel" | "put wheel on pump" | "fit wheel on pump" | "attach wheel to pump" | "install wheel on pump" | "put valve wheel on pump" =>
            Ok("fit wheel")
        "use wheel" | "use pump" =>
            match m.active_ep {
                2 =>
                    if ep2_room_is(m.ep2.room, Floodgate.Room.Pump) {
                        if m.ep2.wheel and !m.ep2.running { Ok("fit wheel") }
                        else { Ok("drain") }
                    } else {
                        Err(Message("Bring the wheel north to the pump room first."))
                    }
                _ => Err(Message("You cannot use that in this episode."))
            }
        "drain" | "drain water" | "drain race" | "pump" | "pump water" =>
            Ok("drain")
        "use gate" | "raise" | "raise gate" | "raise floodgate" | "open gate" | "open floodgate" =>
            Ok("raise gate")
        "use keeper" | "escort" | "escort keeper" | "rescue keeper" =>
            Ok("escort keeper")
        "use log" | "read log" | "read harbor log" =>
            Ok("read log")
        "take line" | "get line" | "take rope" | "get rope" | "take rescue line" | "get rescue line" | "take floating line" =>
            Ok("take line")
        "use beacon" =>
            match m.active_ep {
                3 =>
                    if ep3_room_is(m.ep3.room, Harbor.Room.Tower) {
                        Err(Message("Specify a direction: aim east or aim west."))
                    } else {
                        Err(Message("Go north to the beacon tower first."))
                    }
                _ => Err(Message("You cannot use that in this episode."))
            }
        # The engine's beam bit means "aimed at the rescue channel";
        # which compass point that is depends on the seed (see log).
        "aim east" | "turn east" | "point east" | "aim beacon east" | "turn beacon east" | "point beacon east" =>
            Ok(if beam_dir(m.seed) == "east" { "aim east" } else { "aim west" })
        "aim west" | "turn west" | "point west" | "aim beacon west" | "turn beacon west" | "point beacon west" =>
            Ok(if beam_dir(m.seed) == "west" { "aim east" } else { "aim west" })
        "use line" | "use rope" | "throw" | "throw line" | "throw rope" | "toss line" | "throw line to pilot" | "throw rope to pilot" | "toss line to pilot" | "throw line to boat" =>
            Ok("throw line")
        "read" =>
            match m.active_ep {
                2 => Ok("read note")
                3 => Ok("read log")
                _ => Err(Message("Read what?"))
            }
        "take" | "get" => Err(Message("Take what? Try look to see nearby items."))
        "use" => Err(Message("Use what? Try look or help."))
        "aim" => Err(Message("Aim which way? Try aim east or aim west."))
        "go" => Err(Message("Go where? Try n, s, e, w, u, or d."))
        _ => Ok(cmd)
    }
}

# ---------------------------------------------------------------------------
# Canonical History Keys & Invalid-Command Feedback
# Every alias (l, get lantern, go e, x lamp, ep bell, use bell, ...)
# is recorded in last_cmd under one canonical key, so the prompt line,
# undo notices, and any history replay all speak the same language.
# Snapshot bytes are unaffected (they never encoded last_cmd), so old
# BL1:... saves restore exactly as before.
# ---------------------------------------------------------------------------

has_prefix : Str, Str -> Bool
has_prefix = |s, prefix|
    List.take_first(Str.to_utf8(s), List.len(Str.to_utf8(prefix))) == Str.to_utf8(prefix)

canonical_examine_target : Str -> Str
canonical_examine_target = |target| match target {
    "lamp" | "brass lantern" => "lantern"
    "flask" | "oil flask" | "fuel" => "oil"
    "stairs" | "passage" => "stair"
    "signal bell" => "bell"
    "maintenance note" => "note"
    "valve" | "valve wheel" | "hook" => "wheel"
    "race" | "water" => "pump"
    "floodgate" => "gate"
    "harbor log" | "book" => "log"
    "rope" | "rescue line" | "floating line" => "line"
    "tower" | "light" => "beacon"
    "pilot" | "pilot boat" | "channel" | "fog" => "boat"
    _ => target
}

canonical_key : Model, Str -> Str
canonical_key = |m, cmd| match cmd {
    "l" => "look"
    "i" | "inv" => "inventory"
    "?" | "commands" => "help"
    "map" => "legend"
    "checkpoint" | "checkpoints" => "saves"
    "status" => "score"
    "restart" | "again" => "reset"
    "new seed" | "next seed" => "new"
    "objective" => "goal"
    "hints" => "hint"
    "exit" | "q" => "quit"
    "lantern" => "oil"
    "n" => "north"
    "s" => "south"
    "e" => "east"
    "w" => "west"
    "u" => "up"
    "d" => "down"
    "next" => "episode ${next_ep_of(m).to_str()}"
    "prev" | "previous" => "episode ${prev_ep_of(m).to_str()}"
    "x" | "inspect" => "examine"
    "aim east" | "turn east" | "point east" => "aim east"
    "aim west" | "turn west" | "point west" => "aim west"
    _ =>
        if has_prefix(cmd, "help ") {
            "help"
        } else if has_prefix(cmd, "hint ") {
            "hint"
        } else if has_prefix(cmd, "episode ") {
            match parse_episode_target(strip_prefix(cmd, "episode ")) {
                Ok(ep) => "episode ${ep.to_str()}"
                Err(_) => cmd
            }
        } else if has_prefix(cmd, "ep ") {
            match parse_episode_target(strip_prefix(cmd, "ep ")) {
                Ok(ep) => "episode ${ep.to_str()}"
                Err(_) => cmd
            }
        } else if has_prefix(cmd, "seed ") {
            match RocText.canonical_u64(strip_prefix(cmd, "seed ")) {
                Ok(n) => if n < max_seed { "seed ${n.to_str()}" } else { cmd }
                Err(_) => cmd
            }
        } else if has_prefix(cmd, "look at ") {
            "examine ${canonical_examine_target(strip_prefix(cmd, "look at "))}"
        } else if has_prefix(cmd, "look ") {
            "examine ${canonical_examine_target(strip_prefix(cmd, "look "))}"
        } else if has_prefix(cmd, "examine ") {
            "examine ${canonical_examine_target(strip_prefix(cmd, "examine "))}"
        } else if has_prefix(cmd, "x ") {
            "examine ${canonical_examine_target(strip_prefix(cmd, "x "))}"
        } else if has_prefix(cmd, "inspect ") {
            "examine ${canonical_examine_target(strip_prefix(cmd, "inspect "))}"
        } else if has_prefix(cmd, "drop ") {
            "drop ${canonical_examine_target(strip_prefix(cmd, "drop "))}"
        } else {
            # Engine verbs canonicalize through the translator itself:
            # get lantern -> take lantern, use bell -> ring bell,
            # read -> read note/log for the active episode, etc.
            match translate_verb(m, cmd) {
                Ok(engine_cmd) => engine_cmd
                Err(_) => cmd
            }
        }
}

first_word : Str -> Str
first_word = |cmd| match Str.split_on(cmd, " ") {
    [w, ..] => w
    [] => ""
}

is_direction : Str -> Bool
is_direction = |w| match w {
    "north" | "south" | "east" | "west" | "up" | "down" | "n" | "s" | "e" | "w" | "u" | "d" => Bool.True
    _ => Bool.False
}

# Verbs this anthology or an episode engine may understand. Anything
# else is answered here with guidance instead of a silent engine shrug.
known_verb : Str -> Bool
known_verb = |cmd| {
    verbs = [
        "look", "l", "inv", "i", "inventory", "hint", "hints", "oil", "lantern",
        "seed", "episode", "ep", "next", "prev", "previous", "examine", "x",
        "inspect", "drop", "take", "get", "use", "light", "ring", "read",
        "fit", "attach", "install", "put", "drain", "pump", "raise", "open",
        "escort", "rescue", "aim", "turn", "point", "throw", "toss", "go",
        "north", "south", "east", "west", "up", "down", "n", "s", "e", "w",
        "u", "d", "undo", "reset", "restart", "again", "new", "help", "?",
        "legend", "map", "saves", "checkpoint", "checkpoints", "score",
        "status", "records", "goal", "objective", "commands", "quit", "exit",
        "q", "wait", "z", "search", "listen", "smell", "xyzzy", "plugh",
        "hello", "wave", "jump", "sing", "sleep", "eat", "drink", "knock",
        "unlock", "lock", "push", "pull", "move", "enter", "leave", "climb",
        "swim", "talk", "ask", "show", "give", "wear", "remove", "close",
        "shut", "break", "cut", "burn", "fill", "empty", "pour", "tie",
        "untie", "follow",
    ]
    List.any(verbs, |v| v == first_word(cmd))
}

spend_oil : U64 -> U64
spend_oil = |oil| if oil > 0 { oil - 1 } else { 0 }

oil_suffix : U64 -> Str
oil_suffix = |oil|
    if oil == 0 { " [Lantern sputtering low!]" }
    else if oil <= 10 { " [Oil low: ${oil.to_str()} left]" }
    else { "" }

# Bank a win / count a loss exactly once per run (flags bit 1/2).
# Undo does not clear flags or bank, so undo-and-rewin cannot bank
# twice; banking the last-banked seed again pays 0,
# so replaying a memorised seed cannot farm the bank.
settle_terminal : Model -> Model
settle_terminal = |m| {
    if all_cleared(m) and !has_bit(m.flags, 1) {
        gain = if m.banked_seed1 == m.seed + 1 {
            0
        } else {
            score_of(m)
        }
        {
            ..m,
            bank: cap_add(m.bank, gain, 999999),
            wins: cap_add(m.wins, 1, 9999),
            banked_seed1: m.seed + 1,
            banked_round: m.round,
            flags: m.flags + 1,
        }
    } else if is_lost(m) and !has_bit(m.flags, 2) {
        { ..m, losses: cap_add(m.losses, 1, 9999), flags: m.flags + 2 }
    } else {
        m
    }
}

# Only the active episode's real verbs reach its engine. Cross-episode
# verbs and known-but-nonsense verbs (jump, xyzzy, ...) are a loud
# ERROR with zero game-state change, never an engine shrug.
engine_allowed : Model, Str -> Bool
engine_allowed = |m, engine_cmd| {
    verbs = match m.active_ep {
        1 => ["north", "south", "east", "west", "take lantern", "take oil", "light lantern", "ring bell"]
        2 => ["north", "south", "east", "west", "read note", "take wheel", "fit wheel", "drain", "raise gate", "escort keeper"]
        _ => ["north", "south", "east", "west", "read log", "take line", "aim east", "aim west", "throw line"]
    }
    List.any(verbs, |v| v == engine_cmd)
}

run_engine_inner : Model, Str, Str -> Model
run_engine_inner = |m, raw_cmd, engine_cmd| {
    frame = capture_frame(m)
    match m.active_ep {
        1 => {
            rep = Episode.command(m.ep1, engine_cmd)
            changed = ep1_token(rep.state) != ep1_token(m.ep1)
            if changed and m.oil == 0 {
                { ..m, last_cmd: raw_cmd, notice: "GAME OVER: the lantern is out of oil. [undo] steps back (debt), [reset]/[new] retry eased on the next seed, debt kept.", inspect: "play" }
            } else if !changed {
                { ..m, last_cmd: raw_cmd, notice: rep.text, inspect: "play" }
            } else {
                next_oil = spend_oil(m.oil)
                next_turns = if m.turns < max_turns { m.turns + 1 } else { m.turns }
                won_now = !m.ep1.won and rep.state.won
                raw_base = {
                    ..m,
                    ep1: rep.state,
                    oil: next_oil,
                    turns: next_turns,
                    undo_stack: push_undo(m, frame),
                    last_cmd: raw_cmd,
                    inspect: "play",
                }
                base = settle_terminal(raw_base)
                suffix = if won_now and all_cleared(base) {
                    " ALL 3 EPISODES CLEARED! Final score: ${score_of(base).to_str()}/${max_score.to_str()} - grade ${grade_of(base)}, rank: ${rank_of(score_of(base))}, bank ${base.bank.to_str()}. [new]/[reset]: next round, less oil."
                } else if next_oil == 0 and !all_cleared(base) {
                    "${if won_now { " EPISODE 1 CLEARED, but" } else { "" }} GAME OVER: lantern out of oil, grade ${grade_of(base)} (loss capped at D). [undo] [reset] [new]"
                } else if won_now {
                    " EPISODE 1 CLEARED! Type 'next' for Episode 2: Floodgate."
                } else {
                    oil_suffix(next_oil)
                }
                { ..base, notice: "${rep.text}${suffix}" }
            }
        }
        2 => {
            rep = Floodgate.command(m.ep2, engine_cmd)
            read_note_hit = ep2_room_is(m.ep2.room, Floodgate.Room.Store) and engine_cmd == "read note"
            new_disc = read_note_hit and !has_bit(m.disc_mask, disc_ep2_note)
            next_mask = if new_disc { add_bit(m.disc_mask, disc_ep2_note) } else { m.disc_mask }
            changed = ep2_token(rep.state) != ep2_token(m.ep2) or new_disc
            if changed and m.oil == 0 {
                { ..m, last_cmd: raw_cmd, notice: "GAME OVER: the lantern is out of oil. [undo] steps back (debt), [reset]/[new] retry eased on the next seed, debt kept.", inspect: "play" }
            } else if !changed {
                { ..m, last_cmd: raw_cmd, notice: rep.text, inspect: "play" }
            } else {
                next_oil = spend_oil(m.oil)
                next_turns = if m.turns < max_turns { m.turns + 1 } else { m.turns }
                won_now = !m.ep2.won and rep.state.won
                raw_base = {
                    ..m,
                    ep2: rep.state,
                    oil: next_oil,
                    turns: next_turns,
                    disc_mask: next_mask,
                    undo_stack: push_undo(m, frame),
                    last_cmd: raw_cmd,
                    inspect: "play",
                }
                base = settle_terminal(raw_base)
                disc_tag = if new_disc { " (+5 discovery!)" } else { "" }
                suffix = if won_now and all_cleared(base) {
                    " ALL 3 EPISODES CLEARED! Final score: ${score_of(base).to_str()}/${max_score.to_str()} - grade ${grade_of(base)}, rank: ${rank_of(score_of(base))}, bank ${base.bank.to_str()}. [new]/[reset]: next round, less oil."
                } else if next_oil == 0 and !all_cleared(base) {
                    "${if won_now { " EPISODE 2 CLEARED, but" } else { "" }} GAME OVER: lantern out of oil, grade ${grade_of(base)} (loss capped at D). [undo] [reset] [new]"
                } else if won_now {
                    " EPISODE 2 CLEARED! Type 'next' for Episode 3: Harbor."
                } else {
                    oil_suffix(next_oil)
                }
                { ..base, notice: "${rep.text}${disc_tag}${suffix}" }
            }
        }
        _ => {
            rep = Harbor.command(m.ep3, engine_cmd)
            read_log_hit = ep3_room_is(m.ep3.room, Harbor.Room.Shed) and (engine_cmd == "read log" or engine_cmd == "read harbor log")
            new_disc = read_log_hit and !has_bit(m.disc_mask, disc_ep3_log)
            next_mask = if new_disc { add_bit(m.disc_mask, disc_ep3_log) } else { m.disc_mask }
            changed = ep3_token(rep.state) != ep3_token(m.ep3) or new_disc
            if changed and m.oil == 0 {
                { ..m, last_cmd: raw_cmd, notice: "GAME OVER: the lantern is out of oil. [undo] steps back (debt), [reset]/[new] retry eased on the next seed, debt kept.", inspect: "play" }
            } else if !changed {
                { ..m, last_cmd: raw_cmd, notice: rep.text, inspect: "play" }
            } else {
                next_oil = spend_oil(m.oil)
                next_turns = if m.turns < max_turns { m.turns + 1 } else { m.turns }
                won_now = !m.ep3.won and rep.state.won
                raw_base = {
                    ..m,
                    ep3: rep.state,
                    oil: next_oil,
                    turns: next_turns,
                    disc_mask: next_mask,
                    undo_stack: push_undo(m, frame),
                    last_cmd: raw_cmd,
                    inspect: "play",
                }
                base = settle_terminal(raw_base)
                disc_tag = if new_disc { " (+5 discovery!)" } else { "" }
                channel_tag = if read_log_hit { " Channel this seed: ${beam_dir(m.seed)}." } else { "" }
                suffix = if won_now and all_cleared(base) {
                    " ALL 3 EPISODES CLEARED! Final score: ${score_of(base).to_str()}/${max_score.to_str()} - grade ${grade_of(base)}, rank: ${rank_of(score_of(base))}, bank ${base.bank.to_str()}. [new]/[reset]: next round, less oil."
                } else if next_oil == 0 and !all_cleared(base) {
                    "${if won_now { " EPISODE 3 CLEARED, but" } else { "" }} GAME OVER: lantern out of oil, grade ${grade_of(base)} (loss capped at D). [undo] [reset] [new]"
                } else if won_now {
                    " EPISODE 3 CLEARED! Switch with 'episode 1' or 'episode 2'."
                } else {
                    oil_suffix(next_oil)
                }
                { ..base, notice: "${rep.text}${disc_tag}${channel_tag}${suffix}" }
            }
        }
    }
}

run_engine_cmd : Model, Str, Str -> Model
run_engine_cmd = |m, raw_cmd, engine_cmd| {
    if engine_allowed(m, engine_cmd) {
        run_engine_inner(m, raw_cmd, engine_cmd)
    } else {
        { ..m, last_cmd: raw_cmd, notice: "ERROR: '${raw_cmd}' does nothing in Episode ${m.active_ep.to_str()} (${episode_name(m.active_ep)}). Nothing changed; goal: ${current_objective(m)}", inspect: "play" }
    }
}

# ---------------------------------------------------------------------------
# Command Dispatch
# ---------------------------------------------------------------------------

next_seed_of : U64 -> U64
next_seed_of = |seed| if seed + 1 < max_seed { seed + 1 } else { 0 }

# Start the next run on target seed, carrying campaign meta:
# - after a WIN: bank the net score (once), round+1 (less oil), debt
#   paid off and hint/undo counters reset;
# - after a LOSS: round eases down, +4 ease oil, but debt and hint/
#   undo counters are KEPT (retry never erases debt);
# - mid-run abandon (reset/new/seed with progress): +10 abandon debt,
#   everything else kept. Bank/wins/losses always carry.
start_run : Model, U64, Str -> Model
start_run = |m, target, last| {
    if all_cleared(m) {
        s = settle_terminal(m)
        {
            ..init(target),
            oil: budget_at(target, cap_add(s.round, 1, 99), 0),
            round: cap_add(s.round, 1, 99),
            bank: s.bank,
            wins: s.wins,
            losses: s.losses,
            banked_seed1: s.banked_seed1,
            banked_round: s.banked_round,
            last_cmd: last,
        }
    } else if is_lost(m) {
        s = settle_terminal(m)
        eased_round = if s.round > 0 { s.round - 1 } else { 0 }
        {
            ..init(target),
            oil: budget_at(target, eased_round, 4),
            ease: 4,
            hints: s.hints,
            undos: s.undos,
            debt: s.debt,
            round: eased_round,
            bank: s.bank,
            wins: s.wins,
            losses: s.losses,
            banked_seed1: s.banked_seed1,
            banked_round: s.banked_round,
            last_cmd: last,
        }
    } else {
        fee = if m.turns > 0 or m.disc_mask > 0 or raw_score_of(m) > 0 { 10 } else { 0 }
        {
            ..init(target),
            oil: budget_at(target, m.round, m.ease),
            ease: m.ease,
            hints: m.hints,
            undos: m.undos,
            debt: cap_add(m.debt, fee, 999),
            round: m.round,
            bank: m.bank,
            wins: m.wins,
            losses: m.losses,
            banked_seed1: m.banked_seed1,
            banked_round: m.banked_round,
            last_cmd: last,
        }
    }
}

update_inner : Model, U64, Str -> Model
update_inner = |m, _pid, raw| {
    cmd = normalize_cmd(raw)
    if cmd == "tick" {
        m
    } else if cmd == "" {
        { ..m, notice: "ERROR: empty command, nothing changed. Type a command or tap a button below - try [look], [hint], or [help].", inspect: "play" }
    } else if cmd == "reset" or cmd == "restart" or cmd == "again" {
        # Terminal reset advances the seed (no replaying a revealed
        # layout); mid-run reset replays the seed at an abandon fee.
        target = if all_cleared(m) or is_lost(m) { next_seed_of(m.seed) } else { m.seed }
        fresh = start_run(m, target, "reset")
        note = if all_cleared(m) {
            "Round ${(fresh.round + 1).to_str()} started (seed ${fresh.seed.to_str()}, oil ${fresh.oil.to_str()}, channel ${beam_dir(fresh.seed)}). Bank ${fresh.bank.to_str()}; debt paid. ${current_look(fresh)}"
        } else if is_lost(m) {
            "Retry eased (+4 oil) on seed ${fresh.seed.to_str()} (oil ${fresh.oil.to_str()}, channel ${beam_dir(fresh.seed)}). Debt ${fresh.debt.to_str()} kept; bank ${fresh.bank.to_str()}. ${current_look(fresh)}"
        } else {
            "Fresh run started (seed ${fresh.seed.to_str()}). Debt ${fresh.debt.to_str()} kept; bank ${fresh.bank.to_str()}. ${current_look(fresh)}"
        }
        { ..fresh, notice: note }
    } else if cmd == "new" or cmd == "new seed" or cmd == "next seed" {
        fresh = start_run(m, next_seed_of(m.seed), "new")
        { ..fresh, notice: "New run started (seed ${fresh.seed.to_str()}, oil ${fresh.oil.to_str()}). Round ${(fresh.round + 1).to_str()}, channel ${beam_dir(fresh.seed)}, bank ${fresh.bank.to_str()}, debt ${fresh.debt.to_str()}. Goal: clear all 3 episodes before the oil runs out. ${current_look(fresh)}" }
    } else if cmd == "goal" or cmd == "objective" {
        {
            ..m,
            last_cmd: cmd,
            notice: "Goal: ${current_objective(m)} Score: ${score_of(m).to_str()}/${max_score.to_str()} grade ${grade_of(m)} (${rank_of(score_of(m))}), debt -${m.debt.to_str()}, bank ${m.bank.to_str()}, round ${(m.round + 1).to_str()}. Oil: ${m.oil.to_str()}/${oil_cap(m).to_str()}. Cleared: ${episodes_cleared(m).to_str()}/3.",
            inspect: "play",
        }
    } else if cmd == "quit" or cmd == "exit" or cmd == "q" {
        { ..m, last_cmd: cmd, notice: "The lantern stays lit - quitting erases nothing: debt ${m.debt.to_str()} and bank ${m.bank.to_str()} stay. [reset] replays/abandons, [new] next seed, or keep playing: [look] [hint].", inspect: "play" }
    } else if cmd == "records" {
        { ..m, last_cmd: "records", inspect: if m.inspect == "records" { "play" } else { "records" } }
    } else if cmd == "help" or cmd == "?" or cmd == "commands" or has_prefix(cmd, "help ") {
        { ..m, last_cmd: cmd, inspect: "help" }
    } else if cmd == "legend" or cmd == "map" {
        { ..m, last_cmd: cmd, inspect: "legend" }
    } else if cmd == "saves" or cmd == "checkpoints" or cmd == "checkpoint" {
        { ..m, last_cmd: cmd, inspect: "saves" }
    } else if cmd == "score" or cmd == "status" {
        { ..m, last_cmd: cmd, inspect: "score" }
    } else if cmd == "undo" {
        do_undo(m)
    } else if cmd == "look" or cmd == "l" {
        { ..m, last_cmd: cmd, notice: current_look(m), inspect: "play" }
    } else if cmd == "inv" or cmd == "i" or cmd == "inventory" {
        note = "${current_pack(m)} Oil: ${m.oil.to_str()}/${oil_cap(m).to_str()}. Cleared: ${episodes_cleared(m).to_str()}/3."
        { ..m, last_cmd: cmd, notice: note, inspect: "play" }
    } else if cmd == "hint" or cmd == "hints" or has_prefix(cmd, "hint ") {
        if all_cleared(m) or is_lost(m) {
            { ..m, last_cmd: "hint", notice: current_hint(m), inspect: "play" }
        } else if m.hints >= max_hints {
            { ..m, last_cmd: "hint", notice: "ERROR: hint cap reached (${max_hints.to_str()}/${max_hints.to_str()} this run), nothing changed. Goal: ${current_objective(m)}", inspect: "play" }
        } else {
            cost = 5 * (m.hints + 1)
            {
                ..m,
                hints: m.hints + 1,
                debt: cap_add(m.debt, cost, 999),
                last_cmd: "hint",
                notice: "${current_hint(m)} (Hint ${(m.hints + 1).to_str()}/${max_hints.to_str()}, -${cost.to_str()} debt; total debt ${cap_add(m.debt, cost, 999).to_str()}.)",
                inspect: "play",
            }
        }
    } else if cmd == "oil" or cmd == "lantern" {
        {
            ..m,
            last_cmd: cmd,
            notice: "Brass lantern oil: ${m.oil.to_str()}/${oil_cap(m).to_str()} turns remaining (${m.turns.to_str()} turns spent).",
            inspect: "play",
        }
    } else if cmd == "seed" {
        { ..m, last_cmd: cmd, notice: "Current seed: ${m.seed.to_str()}. ${weather_of(m.seed)}", inspect: "play" }
    } else if List.take_first(Str.to_utf8(cmd), 5) == Str.to_utf8("seed ") {
        arg = strip_prefix(cmd, "seed ")
        match RocText.canonical_u64(arg) {
            Ok(n) =>
                if n < max_seed {
                    fresh = start_run(m, n, cmd)
                    { ..fresh, notice: "Seed set to ${n.to_str()}. ${weather_of(n)} Channel ${beam_dir(n)}, oil ${fresh.oil.to_str()}, bank ${fresh.bank.to_str()}, debt ${fresh.debt.to_str()} kept. ${current_look(fresh)}" }
                } else {
                    { ..m, last_cmd: cmd, notice: "ERROR: seed must be a number from 0 to 999999. Nothing changed.", inspect: "play" }
                }
            Err(_) => { ..m, last_cmd: cmd, notice: "ERROR: usage: seed <0..999999>. Nothing changed.", inspect: "play" }
        }
    } else if cmd == "next" {
        switch_episode(m, next_ep_of(m), cmd)
    } else if cmd == "prev" or cmd == "previous" {
        switch_episode(m, prev_ep_of(m), cmd)
    } else if List.take_first(Str.to_utf8(cmd), 8) == Str.to_utf8("episode ") {
        arg = strip_prefix(cmd, "episode ")
        match parse_episode_target(arg) {
            Ok(ep) => switch_episode(m, ep, cmd)
            Err(_) => { ..m, last_cmd: cmd, notice: "ERROR: choose episode 1 (bell), 2 (floodgate), or 3 (harbor). Nothing changed.", inspect: "play" }
        }
    } else if List.take_first(Str.to_utf8(cmd), 3) == Str.to_utf8("ep ") {
        arg = strip_prefix(cmd, "ep ")
        match parse_episode_target(arg) {
            Ok(ep) => switch_episode(m, ep, cmd)
            Err(_) => { ..m, last_cmd: cmd, notice: "ERROR: choose ep 1 (bell), 2 (floodgate), or 3 (harbor). Nothing changed.", inspect: "play" }
        }
    } else if List.take_first(Str.to_utf8(cmd), 8) == Str.to_utf8("look at ") {
        do_examine(m, strip_prefix(cmd, "look at "), cmd)
    } else if cmd == "examine" or cmd == "x" or cmd == "inspect" {
        do_examine(m, "", cmd)
    } else if List.take_first(Str.to_utf8(cmd), 8) == Str.to_utf8("examine ") {
        do_examine(m, strip_prefix(cmd, "examine "), cmd)
    } else if List.take_first(Str.to_utf8(cmd), 2) == Str.to_utf8("x ") {
        do_examine(m, strip_prefix(cmd, "x "), cmd)
    } else if List.take_first(Str.to_utf8(cmd), 8) == Str.to_utf8("inspect ") {
        do_examine(m, strip_prefix(cmd, "inspect "), cmd)
    } else if cmd == "drop" {
        do_drop(m, "", cmd)
    } else if List.take_first(Str.to_utf8(cmd), 5) == Str.to_utf8("drop ") {
        do_drop(m, strip_prefix(cmd, "drop "), cmd)
    } else if cmd == "episode" or cmd == "ep" {
        { ..m, last_cmd: cmd, notice: "ERROR: choose [episode 1] Signal Bell, [episode 2] Floodgate, or [episode 3] Harbor. Nothing changed.", inspect: "play" }
    } else if has_prefix(cmd, "go ") and !is_direction(strip_prefix(cmd, "go ")) {
        { ..m, last_cmd: cmd, notice: "ERROR: go where? Nothing changed. Exits here: ${current_exits(m)}.", inspect: "play" }
    } else if has_prefix(cmd, "look ") {
        do_examine(m, strip_prefix(cmd, "look "), cmd)
    } else if !known_verb(cmd) {
        {
            ..m,
            last_cmd: cmd,
            notice: "ERROR: I don't know '${first_word(cmd)}'. Nothing changed. Goal: ${current_objective(m)} Try a button below, [hint], or [help].",
            inspect: "play",
        }
    } else {
        match translate_verb(m, cmd) {
            Err(Message(msg)) => { ..m, last_cmd: cmd, notice: "ERROR: ${msg} Nothing changed.", inspect: "play" }
            Ok(engine_cmd) => run_engine_cmd(m, cmd, engine_cmd)
        }
    }
}

# Public update: dispatch, then record the command under its canonical
# history key (aliases collapse: l/get lantern/go e/ep bell -> one key).
# "tick" is the host heartbeat and stays a silent no-op; every player
# command, valid or not, leaves visible feedback in the notice.
update : Model, U64, Str -> Model
update = |m, pid, raw| {
    cmd = normalize_cmd(raw)
    if cmd == "tick" {
        m
    } else if cmd == "" {
        update_inner(m, pid, raw)
    } else {
        result = update_inner(m, pid, raw)
        { ..result, last_cmd: canonical_key(m, cmd) }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = normalize_cmd(line)
    if cmd == "records" {
        { ..m, last_cmd: "records", inspect: if m.inspect == "records" { "play" } else { "records" } }
    } else {
        update(m, 1, line)
    }
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII Box Rendering (strictly <= 78 columns, 0x1B-free)
# ---------------------------------------------------------------------------

sanitize_ascii : Str -> Str
sanitize_ascii = |s| {
    bytes = List.map(Str.to_utf8(s), |b| if b >= 32 and b <= 126 { b } else { 32 })
    Str.from_utf8_lossy(bytes)
}

repeat_byte : U8, U64 -> Str
repeat_byte = |b, n| Str.from_utf8_lossy(List.repeat(b, n))

border_line : Str
border_line = "+${repeat_byte(45, box_inner + 2)}+"

box_line : Str -> Str
box_line = |raw| {
    clean = sanitize_ascii(raw)
    bytes = Str.to_utf8(clean)
    clipped = if List.len(bytes) > box_inner {
        Str.from_utf8_lossy(List.take_first(bytes, box_inner))
    } else {
        clean
    }
    pad = box_inner - List.len(Str.to_utf8(clipped))
    "| ${clipped}${repeat_byte(32, pad)} |"
}

wrap_words : List(Str), Str, List(Str), U64 -> List(Str)
wrap_words = |words, cur, acc, width| match words {
    [] => if cur == "" { acc } else { List.append(acc, cur) }
    [w, .. as rest] => {
        wlen = List.len(Str.to_utf8(w))
        if cur == "" {
            if wlen > width {
                clipped = Str.from_utf8_lossy(List.take_first(Str.to_utf8(w), width))
                wrap_words(rest, "", List.append(acc, clipped), width)
            } else {
                wrap_words(rest, w, acc, width)
            }
        } else {
            candidate = "${cur} ${w}"
            if List.len(Str.to_utf8(candidate)) <= width {
                wrap_words(rest, candidate, acc, width)
            } else {
                wrap_words(rest, w, List.append(acc, cur), width)
            }
        }
    }
}

box_wrapped : Str -> List(Str)
box_wrapped = |text| {
    words = List.keep_if(Str.split_on(sanitize_ascii(text), " "), |w| w != "")
    wrapped = wrap_words(words, "", [], box_inner)
    if List.len(wrapped) == 0 {
        [box_line("")]
    } else {
        List.map(wrapped, box_line)
    }
}

map_lines : Model -> List(Str)
map_lines = |m| match m.active_ep {
    1 => {
        e = if ep1_room_is(m.ep1.room, Episode.Room.Entry) { "[Entry]*" } else { "[Entry] " }
        w = if ep1_room_is(m.ep1.room, Episode.Room.Workshop) { "[Shop]*" } else { "[Shop] " }
        v = if ep1_room_is(m.ep1.room, Episode.Room.BellVault) { "[BellVault]*" } else { "[BellVault] " }
        [
            box_line("MAP (Ep1 Signal Bell):    ${v}"),
            box_line("                              |"),
            box_line("                          ${e}--${w}"),
        ]
    }
    2 => {
        q = if ep2_room_is(m.ep2.room, Floodgate.Room.Quay) { "[Quay]*" } else { "[Quay] " }
        s = if ep2_room_is(m.ep2.room, Floodgate.Room.Store) { "[Store]*" } else { "[Store] " }
        p = if ep2_room_is(m.ep2.room, Floodgate.Room.Pump) { "[Pump]*" } else { "[Pump] " }
        g = if ep2_room_is(m.ep2.room, Floodgate.Room.Gate) { "[Gate]*" } else { "[Gate] " }
        [
            box_line("MAP (Ep2 Floodgate):            ${p}"),
            box_line("                                   |"),
            box_line("                     ${g}--${q}--${s}"),
        ]
    }
    _ => {
        p = if ep3_room_is(m.ep3.room, Harbor.Room.Pier) { "[Pier]*" } else { "[Pier] " }
        s = if ep3_room_is(m.ep3.room, Harbor.Room.Shed) { "[Shed]*" } else { "[Shed] " }
        t = if ep3_room_is(m.ep3.room, Harbor.Room.Tower) { "[Tower]*" } else { "[Tower] " }
        [
            box_line("MAP (Ep3 Harbor):         ${t}"),
            box_line("                              |"),
            box_line("                          ${p}--${s}"),
        ]
    }
}

ep_tabs : Model -> Str
ep_tabs = |m| {
    t1 = if m.active_ep == 1 { "[1:Bell]" } else if m.ep1.won { " 1:Bell!" } else { " 1:Bell " }
    t2 = if m.active_ep == 2 { "[2:Gate]" } else if m.ep2.won { " 2:Gate!" } else { " 2:Gate " }
    t3 = if m.active_ep == 3 { "[3:Port]" } else if m.ep3.won { " 3:Port!" } else { " 3:Port " }
    "${t1} ${t2} ${t3}"
}

panel_body : Model -> List(Str)
panel_body = |m| match m.inspect {
    "help" =>
        List.concat(
            [
                box_line("HELP - Anthology Commands"),
                box_line("  look / l               Describe current room"),
                box_line("  go <dir> | n/s/e/w/u/d Move between rooms"),
                box_line("  take/use/x <item> Interact with objects (x = examine)"),
                box_line("  inv / i | oil | hint   Pack, lantern oil, and context hint"),
                box_line("  episode 1|2|3 | next   Switch episode (ep 1|2|3, prev)"),
                box_line("  undo | reset | new     Step back, replay seed, next seed"),
                box_line("  goal | seed N          Current objective, or set seed"),
                box_line("  saves | score | legend Checkpoints, score, and map legend"),
                box_line("  records                View run record JSON (raw in stdio)"),
                box_line("  hint costs debt 5,10,15.. (max 6/run); undo #2+ costs 2,4,6.."),
                box_line("  Win banks net score, next round has less oil; loss retries"),
                box_line("  eased on a new seed but keeps debt. Grade S-F; loss caps at D."),
                box_line(""),
            ],
            box_wrapped(current_engine_help(m)),
        )
    "legend" => [
        box_line("LEGEND - Brass Lantern IF Anthology (3 Episodes)"),
        box_line("  * = current room    ! = episode cleared    [] = active episode"),
        box_line("  Ep1 Signal Bell (BL1): Entry -> Workshop (oil) -> Bell Vault"),
        box_line("  Ep2 Floodgate   (BL3): Quay -> Store (wheel) -> Pump -> Gate"),
        box_line("  Ep3 Harbor      (BL2): Pier -> Shed (line) -> Tower -> Pier"),
        box_line("  Discoveries: examine items and read logs for +5 pts each (12 max)"),
        box_line("  Completion bonus: +20 pts when all 3 episodes are cleared."),
        box_line("  Oil burns on every state-changing move; at 0 the run is lost"),
        box_line("  Seed sets oil + rescue channel (even=east, odd=west; read log)"),
        box_line("  Type 'look' to return to play."),
    ]
    "saves" => [
        box_line("CHECKPOINTS - Engine Tokens & Outer Snapshot"),
        box_line("  Ep1 (Signal Bell): ${ep1_token(m.ep1)}"),
        box_line("  Ep2 (Floodgate):   ${ep2_token(m.ep2)}"),
        box_line("  Ep3 (Harbor):      ${ep3_token(m.ep3)}"),
        box_line("  Outer Save:"),
        box_line("    ${snapshot(m)}"),
        box_line("  Type 'look' to return to play."),
    ]
    "score" => {
        s1 = ep1_score(m.ep1)
        s2 = ep2_score(m.ep2)
        s3 = ep3_score(m.ep3)
        dc = count_discoveries(m.disc_mask)
        dp = dc * 5
        bn = if all_cleared(m) { 20 } else { 0 }
        [
            box_line("SCORE BREAKDOWN - ${score_of(m).to_str()}/${max_score.to_str()} pts (${outcome_of(m)})"),
            box_line("  Ep1 Signal Bell:   ${s1.to_str()}/100  (${if m.ep1.won { "CLEARED" } else { "in progress" }})"),
            box_line("  Ep2 Floodgate:     ${s2.to_str()}/120  (${if m.ep2.won { "CLEARED" } else { "in progress" }})"),
            box_line("  Ep3 Harbor:        ${s3.to_str()}/100  (${if m.ep3.won { "CLEARED" } else { "in progress" }})"),
            box_line("  Discoveries:       ${dp.to_str()}/60   (${dc.to_str()}/${max_disc.to_str()} found)"),
            box_line("  All-Clear Bonus:   ${bn.to_str()}/20"),
            box_line("  Rank: ${rank_of(score_of(m))}   Oil: ${m.oil.to_str()}/${oil_cap(m).to_str()}  Turns: ${m.turns.to_str()}  Seed: ${m.seed.to_str()}"),
            box_line("  Grade: ${grade_of(m)}  Bank: ${m.bank.to_str()}  Round: ${(m.round + 1).to_str()}  Debt: -${m.debt.to_str()}  Hints: ${m.hints.to_str()}/${max_hints.to_str()}  W/L: ${m.wins.to_str()}/${m.losses.to_str()}"),
            box_line("  Type 'look' to return to play."),
        ]
    }
    "records" => [
        box_line("RECORDS SUMMARY (use roc-stdio 'records' for raw JSON)"),
        box_line("  app_id: ${app_id}   outcome: ${outcome_of(m)}"),
        box_line("  episode: ${m.active_ep.to_str()} (${episode_name(m.active_ep)})   cleared: ${episodes_cleared(m).to_str()}/3"),
        box_line("  score: ${score_of(m).to_str()}/${max_score.to_str()}   oil: ${m.oil.to_str()}/${oil_cap(m).to_str()}   turns: ${m.turns.to_str()}"),
        box_line("  discoveries: ${count_discoveries(m.disc_mask).to_str()}/${max_disc.to_str()}   seed: ${m.seed.to_str()}   grade: ${grade_of(m)}   bank: ${m.bank.to_str()}   debt: -${m.debt.to_str()}"),
        box_line("  ep1: ${ep1_token(m.ep1)}  ep2: ${ep2_token(m.ep2)}  ep3: ${ep3_token(m.ep3)}"),
        box_line("  Type 'look' to return to play."),
    ]
    _ => {
        head = [
            box_line("ROOM: ${current_room_name(m)}    ${ep_tabs(m)}"),
            box_line("Exits: ${current_exits(m)}"),
            box_line(""),
        ]
        desc = box_wrapped(current_look(m))
        mid = [
            box_line(""),
            box_line("Weather: ${weather_of(m.seed)}"),
            box_line("Pack: ${current_pack(m)}"),
        ]
        List.concat(List.concat(head, desc), mid)
    }
}

# Button row declared in view text: hosts that render buttons can lift
# the [verb] tokens verbatim; line-mode hosts just read them. The text
# box stays live either way - buttons are shortcuts, not a replacement.
button_lines : Model -> List(Str)
button_lines = |m| {
    # Every row starts "Buttons:" and lists exact accepted command
    # strings for the CURRENT room/state only: no [north] into the
    # dark stair, no [fit wheel] away from the pump, no [hint] past
    # the hint cap. Typed commands stay live alongside the buttons.
    core = if m.hints >= max_hints and !all_cleared(m) and !is_lost(m) {
        box_line("Buttons: [look] [inv] [score] [undo] [goal] [help]")
    } else {
        box_line("Buttons: [look] [hint] [inv] [score] [undo] [goal] [help]")
    }
    meta = box_line("Buttons: [episode 1] [episode 2] [episode 3] [next] [reset] [new]")
    if is_lost(m) {
        [
            box_line("GAME OVER - Buttons: [undo] [reset] [new] [score] [records]"),
            core,
            meta,
        ]
    } else if all_cleared(m) {
        [
            box_line("YOU WIN - Buttons: [new] [reset] [score] [records] [look]"),
            core,
            meta,
        ]
    } else {
        moves = match m.active_ep {
            1 => match m.ep1.room {
                Episode.Room.Entry => if m.ep1.lit { "[east] [north] [up]" } else { "[east]" }
                Episode.Room.Workshop => "[west]"
                Episode.Room.BellVault => "[south] [down]"
            }
            2 => match m.ep2.room {
                Floodgate.Room.Quay => "[north] [east] [west]"
                Floodgate.Room.Store => "[west]"
                Floodgate.Room.Pump => "[south]"
                Floodgate.Room.Gate => "[east]"
            }
            _ => match m.ep3.room {
                Harbor.Room.Pier => "[east] [north] [up]"
                Harbor.Room.Shed => "[west]"
                Harbor.Room.Tower => "[south] [down]"
            }
        }
        actions = match m.active_ep {
            1 => match m.ep1.room {
                Episode.Room.Entry =>
                    if m.ep1.lantern { "[examine lantern] [examine stair]" }
                    else { "[take lantern] [examine lantern] [examine stair]" }
                Episode.Room.Workshop =>
                    if m.ep1.lantern and m.ep1.oil and !m.ep1.lit { "[light lantern] [examine oil]" }
                    else if m.ep1.oil or m.ep1.lit { "[examine oil] [examine bench]" }
                    else { "[take oil] [examine oil] [examine bench]" }
                Episode.Room.BellVault =>
                    if m.ep1.won { "[examine bell]" } else { "[ring bell] [examine bell]" }
            }
            2 => match m.ep2.room {
                Floodgate.Room.Quay => "[examine room]"
                Floodgate.Room.Store =>
                    if m.ep2.wheel or m.ep2.running { "[read note] [examine note]" }
                    else { "[read note] [take wheel] [examine wheel]" }
                Floodgate.Room.Pump =>
                    if m.ep2.wheel and !m.ep2.running { "[fit wheel] [examine pump]" }
                    else if m.ep2.running and !m.ep2.drained { "[drain] [examine pump]" }
                    else { "[examine pump]" }
                Floodgate.Room.Gate =>
                    if m.ep2.won { "[examine gate]" }
                    else if m.ep2.open { "[escort keeper] [examine gate]" }
                    else { "[raise gate] [examine gate]" }
            }
            _ => match m.ep3.room {
                Harbor.Room.Pier => "[throw line] [examine boat]"
                Harbor.Room.Shed =>
                    if m.ep3.rope { "[read log] [examine log]" }
                    else { "[read log] [take line] [examine line]" }
                Harbor.Room.Tower => "[aim east] [aim west] [examine beacon]"
            }
        }
        [core, box_line("Buttons: ${moves}"), box_line("Buttons: ${actions}"), meta]
    }
}

danger_line : Model -> Str
danger_line = |m| {
    if all_cleared(m) {
        "Danger: none - anthology cleared; [new]/[reset] starts a harder round."
    } else if is_lost(m) {
        "DANGER: lantern out - run LOST, grade capped at D; retry keeps debt."
    } else if m.oil <= 5 {
        "DANGER: oil critical (${m.oil.to_str()}) - at 0 the run is LOST."
    } else if m.oil <= 10 {
        "Danger: oil low (${m.oil.to_str()}); every move burns 1, 0 = LOST."
    } else {
        "Danger: oil burns 1 per move; at 0 with episodes open the run is LOST."
    }
}

view : Model -> Str
view = |m| {
    ep_hdr = "Ep ${m.active_ep.to_str()}/3: ${episode_name(m.active_ep)}"
    top = [
        border_line,
        box_line("BRASS LANTERN IF      ${ep_hdr}      Score: ${score_of(m).to_str()}/${max_score.to_str()}"),
        box_line("Oil: ${m.oil.to_str()}/${oil_cap(m).to_str()}  Turns: ${m.turns.to_str()}  Cleared: ${episodes_cleared(m).to_str()}/3  Disc: ${count_discoveries(m.disc_mask).to_str()}/${max_disc.to_str()}  Seed: ${m.seed.to_str()}"),
        box_line("Goal: ${current_objective(m)}"),
        box_line(danger_line(m)),
        box_line("Score: ${score_of(m).to_str()}/${max_score.to_str()} Grade: ${grade_of(m)} Bank: ${m.bank.to_str()} Round: ${(m.round + 1).to_str()} Debt: -${m.debt.to_str()} Hints: ${m.hints.to_str()}/${max_hints.to_str()}"),
        border_line,
    ]
    prompt_line = if m.last_cmd == "" { "> (type a command, tap a button, or 'help')" } else { "> ${m.last_cmd}" }
    notice_lines = List.concat([border_line, box_line(prompt_line)], box_wrapped(m.notice))
    footer = List.concat(
        List.concat([border_line], button_lines(m)),
        [border_line],
    )
    all_lines = List.concat(
        List.concat(List.concat(top, panel_body(m)), notice_lines),
        List.concat(List.concat([border_line], map_lines(m)), footer),
    )
    Str.join_with(all_lines, "\n")
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

# ---------------------------------------------------------------------------
# Records JSON Export
# ---------------------------------------------------------------------------

json_quote : Str -> Str
json_quote = |s| {
    escaped = List.fold(Str.to_utf8(s), [34], |acc, b| {
        if b == 34 { List.concat(acc, [92, 34]) }
        else if b == 92 { List.concat(acc, [92, 92]) }
        else if b == 10 { List.concat(acc, [92, 110]) }
        else if b == 13 { List.concat(acc, [92, 114]) }
        else if b == 9 { List.concat(acc, [92, 116]) }
        else if b >= 32 and b <= 126 { List.append(acc, b) }
        else { List.append(acc, 32) }
    })
    Str.from_utf8_lossy(List.append(escaped, 34))
}

bool_json : Bool -> Str
bool_json = |b| if b { "true" } else { "false" }

records : Model -> Str
records = |m| {
    pts = score_of(m)
    cleared = episodes_cleared(m)
    outcome = outcome_of(m)
    disc = count_discoveries(m.disc_mask)
    ep1_t = ep1_token(m.ep1)
    ep2_t = ep2_token(m.ep2)
    ep3_t = ep3_token(m.ep3)
    snap = snapshot(m)
    summary = "Brass Lantern IF ${outcome}, episode ${m.active_ep.to_str()} (${episode_name(m.active_ep)}), cleared ${cleared.to_str()}/3, score ${pts.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":${json_quote(app_id)}",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"outcome\":${json_quote(outcome)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    ckpts = Str.join_with([
        "{\"ep1\":${json_quote(ep1_t)}",
        "\"ep2\":${json_quote(ep2_t)}",
        "\"ep3\":${json_quote(ep3_t)}}",
    ], ",")
    Str.join_with([
        "{\"app_id\":${json_quote(app_id)}",
        "\"seed\":${m.seed.to_str()}",
        "\"episode\":${m.active_ep.to_str()}",
        "\"episode_name\":${json_quote(episode_name(m.active_ep))}",
        "\"episodes_cleared\":${cleared.to_str()}",
        "\"ep1_cleared\":${bool_json(m.ep1.won)}",
        "\"ep2_cleared\":${bool_json(m.ep2.won)}",
        "\"ep3_cleared\":${bool_json(m.ep3.won)}",
        "\"oil\":${m.oil.to_str()}",
        "\"max_oil\":${max_oil.to_str()}",
        "\"turns\":${m.turns.to_str()}",
        "\"discoveries\":${disc.to_str()}",
        "\"max_discoveries\":${max_disc.to_str()}",
        "\"score\":${pts.to_str()}",
        "\"max_score\":${max_score.to_str()}",
        "\"grade\":${json_quote(grade_of(m))}",
        "\"bank\":${m.bank.to_str()}",
        "\"round\":${(m.round + 1).to_str()}",
        "\"debt\":${m.debt.to_str()}",
        "\"hints\":${m.hints.to_str()}",
        "\"undos\":${m.undos.to_str()}",
        "\"wins\":${m.wins.to_str()}",
        "\"losses\":${m.losses.to_str()}",
        "\"beam_dir\":${json_quote(beam_dir(m.seed))}",
        "\"outcome\":${json_quote(outcome)}",
        "\"checkpoints\":${ckpts}",
        "\"snapshot\":${json_quote(snap)}",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore
# Format: BL1:<seed>:<ep>:<ep1_body>:<ep2_body>:<ep3_body>:<oil>:<turns>:<disc_mask>
# plus, only when campaign meta is nonzero, an additive suffix
# :<hints>:<undos>:<debt>:<bank>:<round>:<wins>:<losses>:<ease>
# :<banked_seed+1>:<banked_round>:<flags>. Legacy saves restore as-is.
# Every episode body is strictly validated through its id-brass-lantern parser.
# Malformed, padded, unknown-version, or unreachable input falls back to init(0).
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    b1 = strip_prefix(ep1_token(m.ep1), "BL1:")
    b2 = strip_prefix(ep2_token(m.ep2), "BL3:")
    b3 = strip_prefix(ep3_token(m.ep3), "BL2:")
    legacy = Str.join_with([
        "BL1",
        m.seed.to_str(),
        m.active_ep.to_str(),
        b1,
        b2,
        b3,
        m.oil.to_str(),
        m.turns.to_str(),
        m.disc_mask.to_str(),
    ], ":")
    meta = [m.hints, m.undos, m.debt, m.bank, m.round, m.wins, m.losses, m.ease, m.banked_seed1, m.banked_round, m.flags]
    # Additive suffix only: a run with no campaign meta encodes
    # byte-identically to the legacy format.
    if List.all(meta, |v| v == 0) {
        legacy
    } else {
        "${legacy}:${Str.join_with(List.map(meta, |v| v.to_str()), ":")}"
    }
}

# Minimum state-changing moves each cleared episode requires; a save
# claiming a clear in fewer turns is forged.
min_win_turns : Model -> U64
min_win_turns = |m| {
    t1 = if m.ep1.won { 7 } else { 0 }
    t2 = if m.ep2.won { 10 } else { 0 }
    t3 = if m.ep3.won { 7 } else { 0 }
    t1 + t2 + t3
}

restore_checked : Str, U64, U64, Str, Str, Str, U64, U64, U64, List(U64) -> Model
restore_checked = |raw, seed, ep, b1, b2, b3, oil, turns, disc, meta| {
    match meta {
        [hints, undos, debt, bank, round, wins, losses, ease, banked_seed1, banked_round, flags] => {
            meta_ok =
                hints <= max_hints and undos <= 999 and debt <= 999 and
                bank <= 999999 and round <= 99 and wins <= 9999 and
                losses <= 9999 and ease <= 4 and banked_seed1 <= max_seed and
                banked_round <= 99 and flags <= 3 and
                debt >= hint_debt_total(hints) + undo_debt_total(undos)
            # Every turn burns 1 oil from a start of at most 60 (legacy
            # ceiling), so oil + turns can never exceed 60 in real play.
            bounds_ok =
                seed < max_seed and ep >= 1 and ep <= 3 and oil <= max_oil and
                turns <= max_turns and disc <= max_disc_mask and
                oil + turns <= max_oil and meta_ok
            if !bounds_ok {
                init(0)
            } else {
                match (
                    Checkpoint.restore("BL1:${b1}"),
                    FloodgateCheckpoint.restore("BL3:${b2}"),
                    Harbor.restore("BL2:${b3}"),
                ) {
                    (Ok(ep1), Ok(ep2), Ok(ep3)) => {
                        base : Model
                        base = {
                            seed,
                            active_ep: ep,
                            ep1,
                            ep2,
                            ep3,
                            oil,
                            turns,
                            disc_mask: disc,
                            undo_stack: [],
                            hints,
                            undos,
                            debt,
                            bank,
                            round,
                            wins,
                            losses,
                            ease,
                            banked_seed1,
                            banked_round,
                            flags,
                            last_cmd: "",
                            notice: "",
                            inspect: "play",
                        }
                        progressed =
                            ep1_token(ep1) != "BL1:E0000" or
                            ep2_token(ep2) != "BL3:Q00000" or
                            ep3_token(ep3) != "BL2:P000"
                        travel_disc =
                            has_bit(disc, disc_ep1_bell) or has_bit(disc, disc_ep2_note) or
                            has_bit(disc, disc_ep2_wheel) or has_bit(disc, disc_ep2_pump) or
                            has_bit(disc, disc_ep2_gate) or has_bit(disc, disc_ep3_log) or
                            has_bit(disc, disc_ep3_line) or has_bit(disc, disc_ep3_beacon)
                        plausible =
                            turns >= min_win_turns(base) and
                            (turns > 0 or (!progressed and !travel_disc)) and
                            (!has_bit(disc, disc_ep1_bell) or ep1.lit)
                        if plausible and snapshot(base) == raw {
                            { ..base, notice: current_look(base) }
                        } else {
                            init(0)
                        }
                    }
                    _ => init(0)
                }
            }
        }
        _ => init(0)
    }
}

restore : Str -> Model
restore = |raw| match Str.split_on(raw, ":") {
    ["BL1", seed_s, ep_s, b1, b2, b3, oil_s, turns_s, disc_s] =>
        match (
            RocText.canonical_u64(seed_s),
            RocText.canonical_u64(ep_s),
            RocText.canonical_u64(oil_s),
            RocText.canonical_u64(turns_s),
            RocText.canonical_u64(disc_s),
        ) {
            (Ok(seed), Ok(ep), Ok(oil), Ok(turns), Ok(disc)) =>
                restore_checked(raw, seed, ep, b1, b2, b3, oil, turns, disc, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])
            _ => init(0)
        }
    ["BL1", seed_s, ep_s, b1, b2, b3, oil_s, turns_s, disc_s, h_s, u_s, d_s, bk_s, r_s, w_s, l_s, e_s, bs_s, br_s, f_s] =>
        match (
            RocText.canonical_u64(seed_s),
            RocText.canonical_u64(ep_s),
            RocText.canonical_u64(oil_s),
            RocText.canonical_u64(turns_s),
            RocText.canonical_u64(disc_s),
            RocText.canonical_u64(h_s),
            RocText.canonical_u64(u_s),
            RocText.canonical_u64(d_s),
            RocText.canonical_u64(bk_s),
            RocText.canonical_u64(r_s),
            RocText.canonical_u64(w_s),
            RocText.canonical_u64(l_s),
            RocText.canonical_u64(e_s),
            RocText.canonical_u64(bs_s),
            RocText.canonical_u64(br_s),
            RocText.canonical_u64(f_s),
        ) {
            (Ok(seed), Ok(ep), Ok(oil), Ok(turns), Ok(disc), Ok(h), Ok(u), Ok(d), Ok(bk), Ok(r), Ok(w), Ok(l), Ok(e), Ok(bs), Ok(br), Ok(f)) =>
                restore_checked(raw, seed, ep, b1, b2, b3, oil, turns, disc, [h, u, d, bk, r, w, l, e, bs, br, f])
            _ => init(0)
        }
    _ => init(0)
}

# ---------------------------------------------------------------------------
# Test Helpers & Authored Expect Tests (35+ tests)
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

has_substr : Str, Str -> Bool
has_substr = |hay, needle| {
    hb = Str.to_utf8(hay)
    nb = Str.to_utf8(needle)
    nlen = List.len(nb)
    if nlen == 0 {
        Bool.True
    } else if nlen > List.len(hb) {
        Bool.False
    } else {
        limit = List.len(hb) - nlen
        check_at(hb, nb, 0, limit, nlen)
    }
}

check_at : List(U8), List(U8), U64, U64, U64 -> Bool
check_at = |hb, nb, idx, limit, nlen|
    if idx > limit {
        Bool.False
    } else if List.sublist(hb, { start: idx, len: nlen }) == nb {
        Bool.True
    } else {
        check_at(hb, nb, idx + 1, limit, nlen)
    }

view_is_clean : Str -> Bool
view_is_clean = |rendered| {
    bytes = Str.to_utf8(rendered)
    no_esc = !List.any(bytes, |b| b == 27)
    lines = Str.split_on(rendered, "\n")
    all_fit = List.all(lines, |ln| List.len(Str.to_utf8(ln)) <= 78)
    no_esc and all_fit
}

# 1. Fresh init state defaults
expect {
    m = init(0)
    m.active_ep == 1 and
        m.seed == 0 and
        m.oil == oil_budget(0) and
        m.turns == 0 and
        score_of(m) == 0 and
        episodes_cleared(m) == 0 and
        !m.ep1.won and
        !m.ep2.won and
        !m.ep3.won
}

# 2. Deterministic seed initialization & wrap
expect {
    a = init(42)
    b = init(42)
    c = init(1000042)
    a.seed == 42 and a.seed == b.seed and a.seed == c.seed and weather_of(42) == weather_of(1000042)
}

# 3. Seed command changes seed and weather deterministically
expect {
    m = play(init(0), ["seed 77"])
    m.seed == 77 and has_substr(m.notice, "Seed set to 77") and has_substr(view(m), "Seed: 77")
}

# 4. Invalid seed command refused without mutating state
expect {
    m = play(init(12), ["seed abc", "seed 1000000", "seed -5"])
    m.seed == 12 and m.turns == 0 and m.oil == oil_budget(12)
}

# 5. Ep1 dark stair blocks unlit ascent
expect {
    m = play(init(0), ["north"])
    ep1_room_is(m.ep1.room, Episode.Room.Entry) and
        has_substr(m.notice, "too dark") and
        m.turns == 0 and
        m.oil == oil_budget(0)
}

# 6. Ep1 full walkthrough win (Signal Bell)
expect {
    m = play(init(0), ["take lantern", "east", "take oil", "west", "light lantern", "north", "ring bell"])
    m.ep1.won and
        episodes_cleared(m) == 1 and
        ep1_score(m.ep1) == 100 and
        m.turns == 7 and
        m.oil == oil_budget(0) - 7 and
        has_substr(m.notice, "EPISODE 1 CLEARED")
}

# 7. Ep1 supports go/u/d/use/get aliases and mixed case/whitespace
expect {
    m = play(init(0), ["  GET  Lantern  ", "go e", "TAKE   oil", "USE lamp", "go w", "u", "USE bell"])
    m.ep1.won and m.ep1.lit and ep1_room_is(m.ep1.room, Episode.Room.BellVault)
}

# 8. Ep1 checkpoint token matches id-brass-lantern format
expect {
    m0 = init(0)
    m1 = play(m0, ["take lantern", "e", "take oil", "light lantern", "w", "n", "ring bell"])
    ep1_token(m0.ep1) == "BL1:E0000" and ep1_token(m1.ep1) == "BL1:V1011"
}

# 9. Ep1 post-win hint points to Episode 2: Floodgate
expect {
    m = play(init(0), ["take lantern", "e", "take oil", "light lantern", "w", "n", "ring bell", "hint"])
    has_substr(m.notice, "Episode 2: Floodgate")
}

# 10. Ep1 down from BellVault returns to Entry
expect {
    m = play(init(0), ["take lantern", "e", "take oil", "light lantern", "w", "n", "d"])
    ep1_room_is(m.ep1.room, Episode.Room.Entry) and !m.ep1.won
}

# 11. Ep2 Floodgate guards prerequisites
expect {
    m = play(init(0), ["episode 2", "n", "drain", "s", "w", "raise gate", "escort keeper"])
    m.active_ep == 2 and
        !m.ep2.running and
        !m.ep2.drained and
        !m.ep2.open and
        !m.ep2.won and
        ep2_room_is(m.ep2.room, Floodgate.Room.Gate)
}

# 12. Ep2 full walkthrough win (Floodgate) including read note discovery
expect {
    m = play(init(0), [
        "episode 2",
        "east",
        "read note",
        "take wheel",
        "west",
        "north",
        "fit wheel",
        "drain",
        "south",
        "west",
        "raise gate",
        "escort keeper",
    ])
    m.ep2.won and
        ep2_score(m.ep2) == 120 and
        has_bit(m.disc_mask, disc_ep2_note) and
        ep2_token(m.ep2) == "BL3:G01111" and
        has_substr(m.notice, "EPISODE 2 CLEARED")
}

# 13. Ep2 repeat take wheel refused cleanly
expect {
    m = play(init(0), ["ep 2", "e", "take wheel", "take wheel", "w", "n", "fit wheel", "s", "e", "take wheel"])
    !m.ep2.wheel and m.ep2.running and !m.ep2.won
}

# 14. Ep2 smart 'use wheel' / 'use pump' aliases work
expect {
    m = play(init(0), ["ep floodgate", "e", "take wheel", "w", "n", "use wheel", "use pump"])
    m.ep2.running and m.ep2.drained
}

# 15. Ep2 checkpoint token fresh state
expect {
    ep2_token(init(0).ep2) == "BL3:Q00000"
}

# 16. Ep3 Harbor guards missing rope & unlit beam
expect {
    m1 = play(init(0), ["episode 3", "throw line"])
    m2 = play(init(0), ["episode 3", "e", "take line", "w", "throw line"])
    m3 = play(init(0), ["episode 3", "e", "take rope", "w", "n", "aim east", "aim west", "s", "throw line"])
    !m1.ep3.won and m2.ep3.rope and !m2.ep3.won and !m3.ep3.beam and !m3.ep3.won
}

# 17. Ep3 full walkthrough win (Harbor) including read log discovery
expect {
    m = play(init(0), [
        "episode 3",
        "east",
        "read log",
        "take line",
        "west",
        "north",
        "aim east",
        "south",
        "throw line",
    ])
    m.ep3.won and
        ep3_score(m.ep3) == 100 and
        has_bit(m.disc_mask, disc_ep3_log) and
        ep3_token(m.ep3) == "BL2:P111"
}

# 18. Ep3 supports u/d and read harbor log aliases
expect {
    m = play(init(0), ["ep harbor", "e", "read harbor log", "take rope", "w", "u", "aim east", "d", "use rope"])
    m.ep3.won and has_bit(m.disc_mask, disc_ep3_log)
}

# 19. Ep3 checkpoint token fresh state
expect {
    ep3_token(init(0).ep3) == "BL2:P000"
}

# 20. Full 3-episode anthology completion & all-clear bonus
expect {
    m = play(init(0), [
        # Ep1
        "take lantern", "e", "take oil", "w", "light lantern", "n", "ring bell",
        # Ep2
        "next", "e", "take wheel", "w", "n", "fit wheel", "drain", "s", "w", "raise gate", "escort keeper",
        # Ep3
        "next", "e", "take line", "w", "n", "aim east", "s", "throw line",
    ])
    all_cleared(m) and
        episodes_cleared(m) == 3 and
        outcome_of(m) == "won" and
        score_of(m) == 340 and
        has_substr(m.notice, "ALL 3 EPISODES CLEARED")
}

# 21. All 12 examine/read discoveries sum to maximum 400 score when cleared
expect {
    m = play(init(0), [
        "x lantern", "take lantern", "x stair", "e", "x oil", "take oil",
        "w", "light lantern", "n", "x bell", "ring bell",
        "next", "e", "read note", "x wheel", "take wheel",
        "w", "n", "x pump", "fit wheel", "drain",
        "s", "w", "x gate", "raise gate", "escort keeper",
        "next", "e", "read log", "x line", "take line",
        "w", "x boat", "n", "x beacon", "aim east", "s", "throw line",
    ])
    count_discoveries(m.disc_mask) == 12 and
        m.disc_mask == max_disc_mask and
        score_of(m) == max_score and
        all_cleared(m)
}

# 22. Drop command preserves invariants without corrupting state
expect {
    m = play(init(0), ["take lantern", "drop lantern", "drop sword", "ep 2", "e", "take wheel", "drop wheel"])
    m.ep1.lantern and m.ep2.wheel and has_substr(m.notice, "Keep the valve wheel")
}

# 23. Switching episodes preserves progress across all 3 episodes
expect {
    m = play(init(0), ["take lantern", "next", "e", "take wheel", "next", "e", "take line", "prev", "prev"])
    m.active_ep == 1 and m.ep1.lantern and m.ep2.wheel and m.ep3.rope
}

# 24. Invalid commands leave state, oil, turns, and undo untouched
expect {
    m0 = play(init(0), ["take lantern"])
    m1 = play(m0, ["frobnicate", "jump over moon", "ring bell", "take oil", "use"])
    m1.turns == m0.turns and
        m1.oil == m0.oil and
        ep1_token(m1.ep1) == ep1_token(m0.ep1) and
        List.len(m1.undo_stack) == List.len(m0.undo_stack)
}

# 25. Undo restores previous episode state, oil, turns, and discoveries
expect {
    m0 = play(init(0), ["x lantern", "take lantern"])
    m1 = update(m0, 1, "e")
    m2 = update(m1, 1, "undo")
    m3 = update(m2, 1, "undo")
    m4 = update(m3, 1, "undo")
    ep1_room_is(m2.ep1.room, Episode.Room.Entry) and
        m2.turns == m0.turns and
        m2.oil == m0.oil and
        !m3.ep1.lantern and
        m3.disc_mask == disc_ep1_lantern and
        m4.disc_mask == 0
}

# 26. Undo on empty stack is harmless
expect {
    m = update(init(0), 1, "undo")
    m.turns == 0 and has_substr(m.notice, "Nothing to undo")
}

# 27. Hint & look & inv never burn oil or increment turns
expect {
    m0 = init(0)
    m1 = play(m0, ["look", "l", "inv", "i", "inventory", "hint", "oil", "seed"])
    m1.oil == m0.oil and m1.turns == 0
}

# 28. Oil is real: at 0 the lantern dies and state-changing moves are
# refused until undo/reset (no winning in the dark).
expect {
    m0 = { ..init(0), oil: 1 }
    m1 = play(m0, ["take lantern", "e"])
    m2 = update(m1, 1, "undo")
    m1.oil == 0 and Str.contains(m1.notice, "out of oil") and !m1.ep1.won and
        m2.oil == 1
}

# 29. Canonical snapshot format starts with BL1: and encodes fresh state
expect {
    snapshot(init(0)) == "BL1:0:1:E0000:Q00000:P000:40:0:0"
}

# 30. Snapshot/restore exact round-trip across mid-game multi-episode state
expect {
    orig = play(init(99), [
        "x lantern", "take lantern", "e", "take oil", "light lantern",
        "next", "e", "read note", "take wheel",
        "next", "e", "read log", "take line",
    ])
    tok = snapshot(orig)
    rest = restore(tok)
    snapshot(rest) == tok and
        rest.seed == 99 and
        rest.active_ep == 3 and
        ep1_token(rest.ep1) == ep1_token(orig.ep1) and
        ep2_token(rest.ep2) == ep2_token(orig.ep2) and
        ep3_token(rest.ep3) == ep3_token(orig.ep3) and
        rest.oil == orig.oil and
        rest.turns == orig.turns and
        rest.disc_mask == orig.disc_mask and
        score_of(rest) == score_of(orig)
}

# 31. Malformed snapshots fall back cleanly to init(0)
expect {
    bad = [
        "",
        "garbage",
        "BL2:0:1:E0000:Q00000:P000:60:0:0",
        "BL1:00:1:E0000:Q00000:P000:60:0:0",
        "BL1:1000000:1:E0000:Q00000:P000:60:0:0",
        "BL1:0:4:E0000:Q00000:P000:60:0:0",
        "BL1:0:1:E0000:Q00000:P000:61:0:0",
        "BL1:0:1:E0000:Q00000:P000:60:0:4096",
        "BL1:0:1:E0000:Q00000:P000:60:0:0 ",
        "BL1:0:1:E0010:Q00000:P000:60:0:0", # unreachable Ep1 (lit w/o lantern)
        "BL1:0:2:E0000:Q11000:P000:60:0:0", # unreachable Ep2 (wheel & running)
        "BL1:0:3:E0000:Q00000:T111:60:0:0", # unreachable Ep3 (won away from pier)
    ]
    fresh_tok = snapshot(init(0))
    List.all(bad, |s| snapshot(restore(s)) == fresh_tok)
}

# 32. Records JSON contains required app_result, episode, episodes_cleared, score, checkpoints
expect {
    m = play(init(5), ["take lantern", "e", "take oil", "w", "light lantern", "n", "ring bell"])
    r = records(m)
    has_substr(r, "\"app_id\":\"brass-lantern-if\"") and
        has_substr(r, "\"app_result\":{") and
        has_substr(r, "\"result_kind\":\"completion\"") and
        has_substr(r, "\"episode\":1") and
        has_substr(r, "\"episodes_cleared\":1") and
        has_substr(r, "\"score\":100") and
        has_substr(r, "\"ep1\":\"BL1:V1011\"") and
        has_substr(r, "\"ep2\":\"BL3:Q00000\"") and
        has_substr(r, "\"ep3\":\"BL2:P000\"") and
        has_substr(r, "\"seed\":5")
}

# 33. stdio_program toggles raw JSON on "records" and back on "look"
expect {
    s0 = stdio_init(3)
    s1 = stdio_update(s0, "records")
    s2 = stdio_update(s1, "look")
    raw = stdio_view(s1)
    normal = stdio_view(s2)
    has_substr(raw, "\"app_result\":") and view_is_clean(normal) and has_substr(normal, "BRASS LANTERN IF")
}

# 34. All view modes & layouts are escape-free (no 0x1B) and <= 78 columns
expect {
    m = play(init(17), ["take lantern", "e", "take oil", "w", "light lantern"])
    modes = ["look", "help", "legend", "saves", "score", "records"]
    List.all(modes, |cmd| view_is_clean(view(update(m, 1, cmd)))) and
        view_is_clean(layout(m, 80, 24)) and
        view_is_clean(view(update(m, 1, "ep 2"))) and
        view_is_clean(view(update(m, 1, "ep 3")))
}

# 35. Reset clears progress but preserves current seed
expect {
    m = play(init(55), ["take lantern", "ep 2", "e", "take wheel", "reset"])
    m.seed == 55 and m.active_ep == 1 and !m.ep1.lantern and !m.ep2.wheel and m.oil == oil_budget(55) and m.turns == 0
}

# 36. wants returns empty valid v1 subscription envelope
expect {
    wants(init(0)) == "{}"
}

# 37. Quarter-test regressions: natural phrasing parses, seed sets oil
# budget, records toggles back to play.
expect {
    m = play(init(0), ["take the lantern", "look at lantern"])
    m.ep1.lantern and Str.contains(m.notice, "brass")
}
expect {
    init(0).oil == 40 and init(1).oil == 34 and init(2).oil == 28 and
        play(init(0), ["records", "records"]).inspect == "play"
}

# 38. Aliases collapse to canonical history keys; alias and canonical
# play produce identical snapshots (history keys never enter the save).
expect {
    a = play(init(0), ["get lantern", "go e", "x oil flask"])
    b = play(init(0), ["take lantern", "east", "examine oil"])
    snapshot(a) == snapshot(b) and
        a.last_cmd == "examine oil" and
        b.last_cmd == "examine oil" and
        update(init(0), 1, "l").last_cmd == "look" and
        update(init(0), 1, "i").last_cmd == "inventory" and
        update(init(0), 1, "?").last_cmd == "help" and
        update(init(0), 1, "ep bell").last_cmd == "episode 1" and
        update(init(0), 1, "next").last_cmd == "episode 2" and
        update(init(0), 1, "prev").last_cmd == "episode 3" and
        update(init(0), 1, "use bell").last_cmd == "ring bell" and
        update(init(0), 1, "look at lamp").last_cmd == "examine lantern" and
        update(init(0), 1, "restart").last_cmd == "reset"
}

# 39. View declares the goal and a [button] row for core verbs in every
# episode, and the typed-command prompt stays live alongside buttons.
expect {
    fresh = view(init(0))
    ep2 = view(update(init(0), 1, "episode 2"))
    ep2_pump = view(play(init(0), ["episode 2", "east", "take wheel", "west", "north"]))
    ep3 = view(update(init(0), 1, "episode 3"))
    ep3_tower = view(play(init(0), ["episode 3", "north"]))
    typed = view(update(init(0), 1, "look"))
    has_substr(fresh, "Goal: Ep1: take the brass lantern") and
        has_substr(fresh, "Buttons: [look] [hint] [inv] [score] [undo]") and
        has_substr(fresh, "[take lantern]") and
        has_substr(fresh, "Buttons: [east]") and
        !has_substr(fresh, "[north]") and
        !has_substr(fresh, "[ring bell]") and
        has_substr(fresh, "Danger: oil burns 1 per move") and
        has_substr(fresh, "Score: 0/400 Grade: F Bank: 0 Round: 1 Debt: -0") and
        has_substr(fresh, "[episode 1]") and
        has_substr(fresh, "[reset] [new]") and
        has_substr(fresh, "> (type a command, tap a button") and
        !has_substr(ep2, "[fit wheel]") and
        has_substr(ep2_pump, "[fit wheel]") and
        has_substr(ep3, "[throw line]") and
        has_substr(ep3_tower, "[aim east] [aim west]") and
        has_substr(typed, "> look") and
        has_substr(typed, "Buttons:") and
        view_is_clean(fresh) and
        view_is_clean(ep2) and
        view_is_clean(ep3)
}

# 40. Lose ending is terminal and reported: oil 0 with episodes open is
# GAME OVER / outcome "lost", discoveries and moves stop scoring, and
# undo steps back into a live run.
expect {
    m1 = play({ ..init(0), oil: 1 }, ["take lantern"])
    m2 = update(m1, 1, "x stair")
    m3 = update(m2, 1, "east")
    m4 = update(m3, 1, "undo")
    m1.oil == 0 and
        outcome_of(m1) == "lost" and
        is_lost(m1) and
        has_substr(m1.notice, "GAME OVER") and
        has_substr(view(m1), "GAME OVER - Buttons: [undo] [reset] [new]") and
        has_substr(records(m1), "\"outcome\":\"lost\"") and
        has_substr(update(m1, 1, "hint").notice, "GAME OVER") and
        m2.disc_mask == 0 and
        has_substr(m2.notice, "No discovery scored") and
        ep1_room_is(m3.ep1.room, Episode.Room.Entry) and
        outcome_of(m3) == "lost" and
        m4.oil == 1 and
        outcome_of(m4) == "playing" and
        !m4.ep1.lantern
}

# 41. Full playthrough to the win ending using button-label commands,
# winning on the very last drop of oil still wins, then [new] starts
# the next seed and [restart] replays the same seed.
expect {
    cmds = [
        "take lantern", "east", "take oil", "west", "light lantern", "north", "ring bell",
        "episode 2", "east", "take wheel", "west", "north", "fit wheel", "drain",
        "south", "west", "raise gate", "escort keeper",
        "episode 3", "east", "take line", "west", "north", "aim east", "south", "throw line",
    ]
    won = play(init(0), cmds)
    last_drop = play({ ..init(0), oil: 24 }, cmds)
    fresh = update(won, 1, "new")
    replay = update(won, 1, "restart")
    all_cleared(won) and
        outcome_of(won) == "won" and
        score_of(won) == 340 and
        has_substr(view(won), "YOU WIN - Buttons: [new] [reset]") and
        has_substr(won.notice, "rank: Keeper of the Light") and
        last_drop.oil == 0 and
        outcome_of(last_drop) == "won" and
        fresh.seed == 1 and
        fresh.oil == budget_at(1, 1, 0) and
        fresh.round == 1 and
        fresh.bank == 340 and
        score_of(fresh) == 0 and
        fresh.last_cmd == "new" and
        has_substr(fresh.notice, "New run started (seed 1") and
        replay.seed == 1 and
        replay.round == 1 and
        replay.bank == 340 and
        score_of(replay) == 0 and
        replay.last_cmd == "reset"
}

# 42. Invalid commands always answer (never a silent no-op) and never
# mutate state; only the host "tick" heartbeat stays silent.
expect {
    m0 = play(init(0), ["take lantern"])
    gibberish = update(m0, 1, "frobnicate")
    bare_ep = update(m0, 1, "episode")
    bad_go = update(m0, 1, "go nowhere")
    empty = update(m0, 1, "")
    tick = update(m0, 1, "tick")
    has_substr(gibberish.notice, "I don't know 'frobnicate'") and
        has_substr(gibberish.notice, "[help]") and
        has_substr(bare_ep.notice, "[episode 1]") and
        has_substr(bad_go.notice, "Exits here:") and
        has_substr(empty.notice, "tap a button") and
        gibberish.turns == m0.turns and
        gibberish.oil == m0.oil and
        ep1_token(gibberish.ep1) == ep1_token(m0.ep1) and
        empty.turns == m0.turns and
        tick.notice == m0.notice and
        tick.last_cmd == m0.last_cmd
}

# 43. Old saves still restore byte-for-byte (legacy 60-oil snapshot),
# and alias-played and lost states round-trip through snapshot/restore.
expect {
    legacy = "BL1:0:1:E0000:Q00000:P000:60:0:0"
    old = restore(legacy)
    orig = play(init(7), ["get lantern", "go e", "x oil", "ep gate", "e", "read note"])
    rest = restore(snapshot(orig))
    lost = play({ ..init(0), oil: 1 }, ["take lantern"])
    lost_rest = restore(snapshot(lost))
    snapshot(old) == legacy and
        old.oil == 60 and
        has_substr(view(old), "Oil: 60/60") and
        snapshot(rest) == snapshot(orig) and
        score_of(rest) == score_of(orig) and
        snapshot(lost_rest) == snapshot(lost) and
        outcome_of(lost_rest) == "lost"
}

# 44. Goal/quit/rank/new-seed wrap: meta verbs answer without mutating
# the run, ranks follow the score, and [new] wraps past the top seed.
expect {
    m0 = play(init(0), ["take lantern"])
    goal = update(m0, 1, "goal")
    quit = update(m0, 1, "quit")
    has_substr(goal.notice, "Goal: Ep1:") and
        has_substr(goal.notice, "Score: 15/400") and
        has_substr(quit.notice, "[reset]") and
        quit.turns == m0.turns and
        rank_of(0) == "New Arrival" and
        rank_of(120) == "Apprentice Keeper" and
        rank_of(340) == "Keeper of the Light" and
        rank_of(400) == "Harbor Legend" and
        has_substr(view(update(init(0), 1, "score")), "Rank: New Arrival") and
        play(init(999999), ["new"]).seed == 0
}

# 45. Hints are capped with escalating debt (5,10,15,...) that undo,
# reset, and snapshot/restore cannot erase.
expect {
    m = play(init(0), ["hint", "hint", "hint"])
    capped = play(init(0), ["hint", "hint", "hint", "hint", "hint", "hint", "hint"])
    reset = play(init(0), ["take lantern", "hint", "reset"])
    undone = play(init(0), ["hint", "take lantern", "undo"])
    rest = restore(snapshot(m))
    m.hints == 3 and m.debt == 30 and
        capped.hints == max_hints and capped.debt == 105 and
        has_substr(capped.notice, "ERROR: hint cap") and
        !has_substr(view(capped), "[hint]") and
        reset.debt == 15 and reset.hints == 1 and reset.seed == 0 and
        undone.debt == 5 and undone.hints == 1 and !undone.ep1.lantern and
        rest.debt == 30 and rest.hints == 3 and snapshot(rest) == snapshot(m)
}

# 46. Undo debt escalates after the first free undo; a win banks the
# net score once (undo-and-rewin cannot bank twice) and [new]
# escalates to a tighter-oil next round with debt paid.
expect {
    undos = play(init(0), ["take lantern", "east", "undo", "undo"])
    cmds = [
        "take lantern", "east", "take oil", "west", "light lantern", "north", "ring bell",
        "episode 2", "east", "take wheel", "west", "north", "fit wheel", "drain",
        "south", "west", "raise gate", "escort keeper",
        "episode 3", "east", "take line", "west", "north", "aim east", "south", "throw line",
    ]
    won = play(init(0), cmds)
    rewon = play(won, ["undo", "throw line"])
    next = update(won, 1, "new")
    undos.undos == 2 and undos.debt == 2 and !undos.ep1.lantern and
        won.bank == 340 and won.wins == 1 and grade_of(won) == "A" and
        rewon.bank == 340 and rewon.wins == 1 and all_cleared(rewon) and
        next.seed == 1 and next.round == 1 and next.oil == 32 and
        next.bank == 340 and next.debt == 0 and next.hints == 0
}

# 47. Loss is capped at grade D, counted once, and retry advances the
# seed (new layout), eases oil, and keeps debt/hints.
expect {
    lost = play({ ..init(0), oil: 2 }, ["hint", "take lantern", "east"])
    retry = update(lost, 1, "reset")
    rich_lost = play({ ..init(0), oil: 18 }, [
        "x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w",
        "light lantern", "n", "x bell", "ring bell",
        "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel",
        "drain", "s", "w", "x gate", "raise gate", "escort keeper", "east",
    ])
    outcome_of(lost) == "lost" and lost.losses == 1 and lost.debt == 5 and
        grade_of(lost) == "F" and
        retry.seed == 1 and retry.ease == 4 and retry.oil == 38 and
        retry.debt == 5 and retry.hints == 1 and retry.losses == 1 and
        beam_dir(retry.seed) == "west" and
        outcome_of(rich_lost) == "lost" and score_of(rich_lost) == 255 and
        grade_of(rich_lost) == "D"
}

# 48. Seed flips the rescue channel: odd seeds need aim west (the log,
# objective, and hint say so); a memorised aim east fails there.
expect {
    ep3 = ["episode 3", "east", "read log", "take line", "west", "north"]
    wrong = play(init(1), List.concat(ep3, ["aim east", "south", "throw line"]))
    right = play(init(1), List.concat(ep3, ["aim west", "south", "throw line"]))
    logged = play(init(1), ["episode 3", "east", "read log"])
    objective = view(play(init(1), ["episode 3", "east", "take line", "west"]))
    beam_dir(0) == "east" and beam_dir(1) == "west" and
        !wrong.ep3.won and !wrong.ep3.beam and
        right.ep3.won and right.ep3.beam and
        has_substr(logged.notice, "Channel this seed: west") and
        has_substr(objective, "aim the beacon west")
}

# 49. Junk, cross-episode, and malformed input are loud ERRORs with
# zero game-state change (snapshot-identical).
expect {
    m0 = play(init(0), ["take lantern"])
    junk = ["frobnicate", "jump", "drain", "examine sword", "seed abc", "go nowhere", "", "xyzzy"]
    List.all(junk, |c| {
        r = update(m0, 1, c)
        has_substr(r.notice, "ERROR:") and snapshot(r) == snapshot(m0) and
            r.turns == m0.turns and r.oil == m0.oil and r.debt == m0.debt
    })
}

# 50. Snapshot suffix round-trips campaign meta; forged debt below
# the hint/undo floor, oil+turns over the legacy ceiling, and clears
# in too few turns are rejected to a fresh run.
expect {
    m = play(init(0), ["hint", "take lantern"])
    fresh_tok = snapshot(init(0))
    forged = [
        "BL1:0:1:E0000:Q00000:P000:40:0:0:3:0:0:0:0:0:0:0:0:0:0",
        "BL1:0:1:V1011:Q00000:P000:60:7:0",
        "BL1:0:1:V1011:Q00000:P000:34:6:0",
        "BL1:0:1:E0000:Q00000:P000:40:0:8",
    ]
    has_substr(snapshot(m), ":1:0:5:0:0:0:0:0:0:0:0") and
        restore(snapshot(m)).debt == 5 and
        List.all(forged, |t| snapshot(restore(t)) == fresh_tok)
}

# 51. Abandoning mid-run (reset/seed) costs debt and preserves bank;
# quit preserves everything; re-winning the last-banked seed via a
# seed jump pays no second bank.
expect {
    cmds = [
        "take lantern", "east", "take oil", "west", "light lantern", "north", "ring bell",
        "episode 2", "east", "take wheel", "west", "north", "fit wheel", "drain",
        "south", "west", "raise gate", "escort keeper",
        "episode 3", "east", "take line", "west", "north", "aim east", "south", "throw line",
    ]
    won = play(init(0), cmds)
    rewon = play(play(won, ["seed 0"]), cmds)
    play(init(0), ["take lantern", "reset"]).debt == 10 and
        play(init(0), ["reset"]).debt == 0 and
        play(init(0), ["take lantern", "seed 5"]).debt == 10 and
        play(init(0), ["take lantern", "seed 5"]).seed == 5 and
        play(init(0), ["hint", "quit"]).debt == 5 and
        rewon.bank == 340 and all_cleared(rewon)
}

# 52. Grade ladder, danger tiers, and records carry grade/bank/channel.
expect {
    cmds = [
        "take lantern", "east", "take oil", "west", "light lantern", "north", "ring bell",
        "episode 2", "east", "take wheel", "west", "north", "fit wheel", "drain",
        "south", "west", "raise gate", "escort keeper",
        "episode 3", "east", "take line", "west", "north", "aim east", "south", "throw line",
    ]
    won = play(init(0), cmds)
    perfect = { ..won, disc_mask: max_disc_mask }
    low = view({ ..init(0), oil: 3 })
    grade_of(init(0)) == "F" and grade_of(won) == "A" and
        grade_of(perfect) == "S" and score_of(perfect) == 400 and
        has_substr(low, "DANGER: oil critical (3)") and
        has_substr(records(won), "\"grade\":\"A\"") and
        has_substr(records(won), "\"bank\":340") and
        has_substr(records(won), "\"beam_dir\":\"east\"") and
        view_is_clean(low) and view_is_clean(view(won))
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next"])
    rich.oil == 100 + 12
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e"])
    rich.oil == 100 + 13
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel"])
    rich.oil == 100 + 14
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel"])
    rich.oil == 100 + 15
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w"])
    rich.oil == 100 + 16
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n"])
    rich.oil == 100 + 17
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump"])
    rich.oil == 100 + 18
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel"])
    rich.oil == 100 + 19
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel", "drain"])
    rich.oil == 100 + 20
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel", "drain", "s"])
    rich.oil == 100 + 21
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel", "drain", "s", "w"])
    rich.oil == 100 + 22
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel", "drain", "s", "w", "x gate"])
    rich.oil == 100 + 23
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel", "drain", "s", "w", "x gate", "raise gate"])
    rich.oil == 100 + 24
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel", "drain", "s", "w", "x gate", "raise gate", "escort keeper"])
    rich.oil == 100 + 25
}

expect {
    rich = play({ ..init(0), oil: 18 }, ["x lantern", "x stair", "take lantern", "e", "x oil", "take oil", "w", "light lantern", "n", "x bell", "ring bell", "next", "e", "x wheel", "take wheel", "w", "n", "x pump", "fit wheel", "drain", "s", "w", "x gate", "raise gate", "escort keeper", "east"])
    rich.oil == 100 + 26
}