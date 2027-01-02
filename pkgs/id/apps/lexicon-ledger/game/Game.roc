import ledger.Ledger
import lib.RocText
import primitives.Cohort

## Chants of Sennaar-style multi-chapter conlang glyph-decoding adventure.
## Chapter 1 wraps id-lexicon-ledger (Ledger.roc, Garden & Observatory editions).
## Chapters 2 and 3 expand the progression with 5- and 6-glyph dialects,
## tablet/inscription/witness observations, hypothesis journal notes,
## batch confirmation waves, undo, hints, deterministic seeds, and LL1 saves.
## Arcade-quarter pass: state-aware Buttons rows in every view, GOAL /
## DANGER / SCORE / GRADE labels, seed-variant glyph permutations (variant
## 0 is the legacy key), hint debt and rank that survive restarts (a win
## escalates, a loss eases), loud ERRORs with zero state change for junk
## input, and additive snapshot extras so legacy LL1 tapes restore as-is.

GlyphDef : {
    code : Str,
    art : Str,
}

Clue : {
    kind : Str,
    glyphs : List(U8),
    text : Str,
}

ChapterSpec : {
    num : U64,
    title : Str,
    dialect : Str,
    glyphs : List(GlyphDef),
    meanings : List(Str),
    clues : List(Clue),
    solution : List(U8),
}

ChapterState : {
    drafts : List(U8),
    confirmed : List(Bool),
    notes : List(Str),
    solved : Bool,
}

UndoFrame : {
    active_chapter : U64,
    ch1_ledger : Ledger.State,
    ch1_notes : List(Str),
    ch2_drafts : List(U8),
    ch2_notes : List(Str),
    ch3_drafts : List(U8),
    ch3_notes : List(Str),
}

Model : {
    difficulty : Str,
    seed : U64,
    edition : Ledger.Edition,
    active_chapter : U64,
    ch1_ledger : Ledger.State,
    ch1_notes : List(Str),
    ch2 : ChapterState,
    ch3 : ChapterState,
    undo_stack : List(UndoFrame),
    waves_passed : U64,
    wrong_waves : U64,
    hints_used : U64,
    undo_count : U64,
    inspect : Str,
    notice : Str,
    variant : U64,
    rank : I64,
    hint_debt : U64,
    command_log : List(Str),
    events : List(Str),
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

max_seed : U64
max_seed = 1000000

max_command_log : U64
max_command_log = 2000

max_undo : U64
max_undo = 64

max_events : U64
max_events = 20

max_note_len : U64
max_note_len = 44

max_line_width : U64
max_line_width = 76

unassigned_slot : U8
unassigned_slot = 255

# Arcade stakes at rank 0: this many rejected waves seal the ledger (a
# loss). Rank moves the allowance: a banked win escalates (fewer strikes,
# fewer hints), a banked loss eases (more of both). See strikes_allowed.
base_wrong_waves : U64
base_wrong_waves = 6

max_variant : U64
max_variant = 1000000

max_hint_debt : U64
max_hint_debt = 5

# ---------------------------------------------------------------------------
# Chapter Definitions (Ch 1 wraps Ledger.roc; Ch 2 & Ch 3 extend the arc)
# ---------------------------------------------------------------------------

ch1_glyphs : List(GlyphDef)
ch1_glyphs = [
    { code: "aln", art: "/\\/" },
    { code: "brk", art: "(+)" },
    { code: "cyr", art: "^|^" },
    { code: "drn", art: "<o>" },
]

ch2_glyphs : List(GlyphDef)
ch2_glyphs = [
    { code: "kai", art: "|-|" },
    { code: "mor", art: "/-\\" },
    { code: "ven", art: "<#>" },
    { code: "tar", art: "~=~" },
    { code: "lir", art: ">>>" },
]

ch3_glyphs : List(GlyphDef)
ch3_glyphs = [
    { code: "ash", art: "(=)" },
    { code: "ren", art: "(#)" },
    { code: "dol", art: ")))" },
    { code: "vex", art: "***" },
    { code: "cor", art: "|_|" },
    { code: "zin", art: "/^\\" },
]

ch2_meanings : List(Str)
ch2_meanings = ["anchor", "harbor", "tide", "beacon", "voyage"]

ch3_meanings : List(Str)
ch3_meanings = ["ember", "anvil", "bell", "echo", "iron", "forge"]

edition_for_seed : U64 -> Ledger.Edition
edition_for_seed = |seed| if seed % 2 == 0 { Ledger.Edition.Garden } else { Ledger.Edition.Observatory }

edition_slug : Ledger.Edition -> Str
edition_slug = |edition| match edition {
    Ledger.Edition.Garden => "garden"
    Ledger.Edition.Observatory => "observatory"
}

edition_title : Ledger.Edition -> Str
edition_title = |edition| match edition {
    Ledger.Edition.Garden => "Garden"
    Ledger.Edition.Observatory => "Observatory"
}

ch1_spec : Ledger.Edition -> ChapterSpec
ch1_spec = |edition| {
    base_clues = List.map(Ledger.journal_for(edition), |entry| {
        kind: if List.len(entry.glyphs) == 1 { "tablet" } else { "inscr" },
        glyphs: entry.glyphs,
        text: entry.note,
    })
    witness = match edition {
        Ledger.Edition.Garden => {
            kind: "witness",
            glyphs: [0, 3],
            text: "Caretaker: Cistern marks match the well bucket; east lintel marks the sky disk.",
        }
        Ledger.Edition.Observatory => {
            kind: "witness",
            glyphs: [2, 1],
            text: "Archivist: Paired plates read left to right: kernel first, rising stem second.",
        }
    }
    sol = match edition {
        Ledger.Edition.Garden => [2, 0, 3, 1]
        Ledger.Edition.Observatory => [1, 3, 0, 2]
    }
    {
        num: 1,
        title: "Cloister of ${edition_title(edition)}",
        dialect: "Keeper",
        glyphs: ch1_glyphs,
        meanings: Ledger.meanings,
        clues: List.append(base_clues, witness),
        solution: sol,
    }
}

ch2_spec : Ledger.Edition -> ChapterSpec
ch2_spec = |edition| match edition {
    Ledger.Edition.Garden => {
        num: 2,
        title: "The Tide Arch",
        dialect: "Harbor",
        glyphs: ch2_glyphs,
        meanings: ch2_meanings,
        clues: [
            { kind: "tablet", glyphs: [0], text: "Chiseled on waterline steps where rising and falling sea levels are logged." },
            { kind: "tablet", glyphs: [1], text: "Painted on the brass shutter of the cliff tower lamp that guides night ships." },
            { kind: "inscr", glyphs: [2, 3], text: "Heavy iron hook beside the sheltered stone quay where boats wait for dawn." },
            { kind: "inscr", glyphs: [0, 4], text: "Departure pier: wait for the flood to lift, then begin the open-sea crossing." },
            { kind: "witness", glyphs: [3, 1], text: "Harbor Master: Our sheltered port answers the cliffside lamp with a bell." },
            { kind: "witness", glyphs: [4, 2], text: "Ferryman: No long journey ends cleanly until iron bites the seabed." },
        ],
        solution: [2, 3, 0, 1, 4],
    }
    Ledger.Edition.Observatory => {
        num: 2,
        title: "The Tide Arch",
        dialect: "Lighthouse",
        glyphs: ch2_glyphs,
        meanings: ch2_meanings,
        clues: [
            { kind: "tablet", glyphs: [0], text: "Stamped on stone bollards along the sheltered bay wall where ships moor." },
            { kind: "tablet", glyphs: [2], text: "Inlaid in polished bronze beneath the revolving cliffside lantern." },
            { kind: "inscr", glyphs: [3, 1], text: "Tidal gate: ride the outgoing swell toward the open sea journey." },
            { kind: "inscr", glyphs: [4, 0], text: "Iron chain coils beside the quay where returning crews secure their hulls." },
            { kind: "witness", glyphs: [2, 3], text: "Keeper: When fog falls, the high lamp sweeps across the rising water." },
            { kind: "witness", glyphs: [1, 4], text: "Pilot: Every crossing concludes the moment our iron claw finds sand." },
        ],
        solution: [1, 4, 3, 2, 0],
    }
}

ch3_spec : Ledger.Edition -> ChapterSpec
ch3_spec = |edition| match edition {
    Ledger.Edition.Garden => {
        num: 3,
        title: "The Foundry Choir",
        dialect: "Smelter",
        glyphs: ch3_glyphs,
        meanings: ch3_meanings,
        clues: [
            { kind: "tablet", glyphs: [0, 2], text: "Bronze lip: the hanging vessel rings, and its fading answer fills the vault." },
            { kind: "tablet", glyphs: [3, 5], text: "Bellows door: a bright red coal wakes the roaring brick hearth." },
            { kind: "inscr", glyphs: [1, 4], text: "Guild seal: raw dark metal rests upon the heavy horned block." },
            { kind: "witness", glyphs: [5, 1], text: "Smith: Heat the kiln first, then draw the ore bar soft enough to bend." },
            { kind: "witness", glyphs: [4, 0], text: "Founder: Hammer the block true before tuning the dome that sings at dusk." },
            { kind: "witness", glyphs: [3, 2], text: "Apprentice: Last spark fades; last faint sound dies against the arches." },
        ],
        solution: [2, 4, 3, 0, 1, 5],
    }
    Ledger.Edition.Observatory => {
        num: 3,
        title: "The Foundry Choir",
        dialect: "Belfry",
        glyphs: ch3_glyphs,
        meanings: ch3_meanings,
        clues: [
            { kind: "tablet", glyphs: [1, 0], text: "Intake flue: feed glowing coals to keep the roaring brick hearth alive." },
            { kind: "tablet", glyphs: [5, 2], text: "Master apron: beat dark ore flat upon the heavy horned block." },
            { kind: "inscr", glyphs: [3, 4], text: "Tower arch: strike the hanging bronze so its voice rebounds through stone." },
            { kind: "witness", glyphs: [0, 5], text: "Smith: Without the roaring furnace, raw metal stays brittle and cold." },
            { kind: "witness", glyphs: [2, 3], text: "Tuner: We test each curved chime against the corner block until it rings." },
            { kind: "witness", glyphs: [1, 4], text: "Watchman: At midnight only a red cinder and a distant dying ring remain." },
        ],
        solution: [5, 0, 1, 2, 3, 4],
    }
}

# Seed-variant permutation. Variant 0 is the legacy key (identity).
# Other variants rotate (and, on alternate cycles, reflect) which legacy
# glyph sits behind each board position: the solution and every clue's
# glyph references move together, so the puzzle stays exactly as
# solvable from its clues while the memorised code->word key changes.
perm_index : U64, U64, U64 -> U64
perm_index = |n, variant, idx| {
    rotated = (idx + variant % n) % n
    if (variant / n) % 2 == 0 { rotated } else { (n - 1) - rotated }
}

player_pos : U64, U64, U64, U64 -> U64
player_pos = |n, variant, orig, idx| {
    if idx >= n { idx }
    else if perm_index(n, variant, idx) == orig { idx }
    else { player_pos(n, variant, orig, idx + 1) }
}

permute_spec : ChapterSpec, U64 -> ChapterSpec
permute_spec = |spec, variant| {
    n = List.len(spec.glyphs)
    {
        ..spec,
        solution: List.map_with_index(spec.solution, |_v, i| List.get(spec.solution, perm_index(n, variant, i)) ?? 255),
        clues: List.map(spec.clues, |cl| {
            ..cl,
            glyphs: List.map(cl.glyphs, |g| (player_pos(n, variant, g.to_u64(), 0)).to_u8_wrap()),
        }),
    }
}

chapter_spec : Model, U64 -> ChapterSpec
chapter_spec = |m, num| {
    base = match num {
        1 => ch1_spec(m.edition)
        2 => ch2_spec(m.edition)
        _ => ch3_spec(m.edition)
    }
    permute_spec(base, m.variant)
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

empty_chapter : U64 -> ChapterState
empty_chapter = |n| {
    drafts: List.repeat(unassigned_slot, n),
    confirmed: List.repeat(Bool.False, n),
    notes: List.repeat("", n),
    solved: Bool.False,
}

# Fresh seeds 0 and 1 keep the legacy variant-0 key; every other seed
# deals its own glyph permutation, so the key is not memorisable.
seed_variant : U64 -> U64
seed_variant = |seed| if seed < 2 { 0 } else { seed }

init : U64 -> Model
init = |seed| init_with(seed, seed_variant(seed % max_seed), 0, 0)

init_with : U64, U64, I64, U64 -> Model
init_with = |seed, variant, rank, hint_debt| {
    norm_seed = seed % max_seed
    ed = edition_for_seed(norm_seed)
    {
        difficulty: "normal",
        seed: norm_seed,
        edition: ed,
        active_chapter: 1,
        ch1_ledger: Ledger.start({}),
        ch1_notes: List.repeat("", 4),
        ch2: empty_chapter(5),
        ch3: empty_chapter(6),
        undo_stack: [],
        waves_passed: 0,
        wrong_waves: 0,
        hints_used: 0,
        undo_count: 0,
        inspect: "",
        notice: "Welcome! GOAL: decode 15 glyphs across 3 chapters. DANGER: wrong waves seal the ledger. Try 'clues'.",
        variant: variant % max_variant,
        rank: rank,
        hint_debt: hint_debt,
        command_log: [],
        events: ["Opened ledger (${edition_slug(ed)}, seed ${norm_seed.to_str()})."],
    }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# ---------------------------------------------------------------------------
# Small Pure Helpers
# ---------------------------------------------------------------------------

ascii_lower : Str -> Str
ascii_lower = |s| {
    bytes = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    Str.from_utf8(bytes) ?? s
}

sanitize_text : Str -> Str
sanitize_text = |s| {
    bytes = List.map(Str.to_utf8(s), |b| {
        if b == 58 or b == 59 { 32 }
        else if b >= 32 and b <= 126 { b }
        else { 32 }
    })
    cleaned = Str.trim(Str.from_utf8(bytes) ?? "")
    trimmed_bytes = List.take_first(Str.to_utf8(cleaned), max_note_len)
    Str.trim(Str.from_utf8(trimmed_bytes) ?? "")
}

sanitize_cmd : Str -> Str
sanitize_cmd = |raw| {
    bytes = List.map(Str.to_utf8(raw), |b| {
        if b == 58 or b == 59 { 32 }
        else if b >= 32 and b <= 126 { b }
        else { 32 }
    })
    parts = List.keep_if(Str.split_on(Str.from_utf8(bytes) ?? "", " "), |p| p != "")
    Str.join_with(parts, " ")
}

# Display-only: user note text must not mint fake Buttons labels.
bracket_safe : Str -> Str
bracket_safe = |text| {
    bytes = List.map(Str.to_utf8(text), |b| {
        if b == 91 { 40 }
        else if b == 93 { 41 }
        else { b }
    })
    Str.from_utf8(bytes) ?? text
}

set_u8 : List(U8), U64, U8 -> List(U8)
set_u8 = |items, idx, val| List.map_with_index(items, |cur, i| if i == idx { val } else { cur })

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |items, idx, val| List.map_with_index(items, |cur, i| if i == idx { val } else { cur })

set_str : List(Str), U64, Str -> List(Str)
set_str = |items, idx, val| List.map_with_index(items, |cur, i| if i == idx { val } else { cur })

append_event : List(Str), Str -> List(Str)
append_event = |events, msg| {
    next = List.append(events, sanitize_text(msg))
    if List.len(next) > max_events { List.drop_first(next, List.len(next) - max_events) } else { next }
}

push_undo : Model -> List(UndoFrame)
push_undo = |m| {
    frame : UndoFrame
    frame = {
        active_chapter: m.active_chapter,
        ch1_ledger: m.ch1_ledger,
        ch1_notes: m.ch1_notes,
        ch2_drafts: m.ch2.drafts,
        ch2_notes: m.ch2.notes,
        ch3_drafts: m.ch3.drafts,
        ch3_notes: m.ch3.notes,
    }
    next = List.append(m.undo_stack, frame)
    if List.len(next) > max_undo { List.drop_first(next, List.len(next) - max_undo) } else { next }
}

record_cmd : Model, Str -> Model
record_cmd = |m, cmd| {
    if List.len(m.command_log) >= max_command_log { m }
    else { ..m, command_log: List.append(m.command_log, cmd) }
}

parse_glyph_index : ChapterSpec, Str -> Try(U64, [Invalid])
parse_glyph_index = |spec, raw_token| {
    tok = ascii_lower(Str.trim(raw_token))
    stripped = if Str.starts_with(tok, "g") {
        Str.drop_prefix(tok, "g")
    } else {
        tok
    }
    match RocText.canonical_u64(stripped) {
        Ok(idx) => if idx < List.len(spec.glyphs) { Ok(idx) } else { Err(Invalid) }
        Err(_) => find_glyph_code(spec.glyphs, tok, 0)
    }
}

find_glyph_code : List(GlyphDef), Str, U64 -> Try(U64, [Invalid])
find_glyph_code = |glyphs, tok, idx| {
    match List.get(glyphs, idx) {
        Err(_) => Err(Invalid)
        Ok(g) => if ascii_lower(g.code) == tok { Ok(idx) } else { find_glyph_code(glyphs, tok, idx + 1) }
    }
}

parse_meaning_index : ChapterSpec, Str -> Try(U8, [Invalid])
parse_meaning_index = |spec, raw_token| {
    tok = ascii_lower(Str.trim(raw_token))
    match RocText.canonical_u64(tok) {
        Ok(idx) => if idx < List.len(spec.meanings) { Ok(idx.to_u8_wrap()) } else { Err(Invalid) }
        Err(_) => find_meaning_idx(spec.meanings, tok, 0)
    }
}

find_meaning_idx : List(Str), Str, U64 -> Try(U8, [Invalid])
find_meaning_idx = |meanings, tok, idx| {
    match List.get(meanings, idx) {
        Err(_) => Err(Invalid)
        Ok(word) => if ascii_lower(word) == tok { Ok(idx.to_u8_wrap()) } else { find_meaning_idx(meanings, tok, idx + 1) }
    }
}

# ---------------------------------------------------------------------------
# State Queries & Scoring
# ---------------------------------------------------------------------------

ch1_confirmed_count : Model -> U64
ch1_confirmed_count = |m| if m.ch1_ledger.solved { 4 } else { 0 }

ch_confirmed_count : ChapterState -> U64
ch_confirmed_count = |ch| List.len(List.keep_if(ch.confirmed, |c| c))

chapters_solved : Model -> U64
chapters_solved = |m| {
    c1 : U64
    c1 = if m.ch1_ledger.solved { 1 } else { 0 }
    c2 : U64
    c2 = if m.ch2.solved { 1 } else { 0 }
    c3 : U64
    c3 = if m.ch3.solved { 1 } else { 0 }
    c1 + c2 + c3
}

total_confirmed_glyphs : Model -> U64
total_confirmed_glyphs = |m| ch1_confirmed_count(m) + ch_confirmed_count(m.ch2) + ch_confirmed_count(m.ch3)

total_glyphs : U64
total_glyphs = 15

is_all_solved : Model -> Bool
is_all_solved = |m| m.ch1_ledger.solved and m.ch2.solved and m.ch3.solved

chapter_solved : Model, U64 -> Bool
chapter_solved = |m, num| match num {
    1 => m.ch1_ledger.solved
    2 => m.ch2.solved
    _ => m.ch3.solved
}

# Rank ladder: banked wins escalate (rank up to 5: 3 strikes, 1 hint),
# banked losses ease (rank down to -2: 8 strikes, 5 hints). Rank 0 is
# the legacy game: 6 strikes, 3 hints.
strikes_allowed : Model -> U64
strikes_allowed = |m| {
    if m.rank <= -2 { 8 }
    else if m.rank == -1 { 7 }
    else if m.rank == 0 { base_wrong_waves }
    else if m.rank == 1 { 5 }
    else if m.rank == 2 { 4 }
    else { 3 }
}

hint_cap : Model -> U64
hint_cap = |m| {
    if m.rank <= -2 { 5 }
    else if m.rank == -1 { 4 }
    else if m.rank <= 1 { 3 }
    else if m.rank <= 3 { 2 }
    else { 1 }
}

# Hints are capped across restarts: hint_debt is what earlier ledgers in
# this campaign already spent, so reset/again/new/seed cannot refill it.
hints_spent : Model -> U64
hints_spent = |m| m.hint_debt + m.hints_used

hints_left : Model -> U64
hints_left = |m| if hints_spent(m) >= hint_cap(m) { 0 } else { hint_cap(m) - hints_spent(m) }

strikes_left : Model -> U64
strikes_left = |m| if m.wrong_waves >= strikes_allowed(m) { 0 } else { strikes_allowed(m) - m.wrong_waves }

is_lost : Model -> Bool
is_lost = |m| !is_all_solved(m) and m.wrong_waves >= strikes_allowed(m)

outcome_of : Model -> Str
outcome_of = |m| if is_all_solved(m) { "won" } else if is_lost(m) { "lost" } else { "in_progress" }

glyph_points : Model -> U64
glyph_points = |m| total_confirmed_glyphs(m) * 50

chapter_bonus_points : Model -> U64
chapter_bonus_points = |m| {
    ch1_pts : U64
    ch1_pts = if m.ch1_ledger.solved { 200 } else { 0 }
    ch2_pts : U64
    ch2_pts = if m.ch2.solved { 250 } else { 0 }
    ch3_pts : U64
    ch3_pts = if m.ch3.solved { 300 } else { 0 }
    ch1_pts + ch2_pts + ch3_pts
}

perfect_points : Model -> U64
perfect_points = |m| if is_all_solved(m) and perfect_alive(m) { 250 } else { 0 }

# Hint debt from earlier ledgers also kills the perfect bonus: a hint
# cannot be laundered into a perfect run by restarting.
perfect_alive : Model -> Bool
perfect_alive = |m| m.wrong_waves == 0 and m.hints_used == 0 and m.hint_debt == 0

penalty_points : Model -> U64
penalty_points = |m| m.wrong_waves * m.wrong_waves * 15 + m.hints_used * 40

# Marginal cost of the next rejected wave: 15*((w+1)^2 - w^2).
next_wrong_wave_cost : Model -> U64
next_wrong_wave_cost = |m| 15 * (2 * m.wrong_waves + 1)

score_of : Model -> U64
score_of = |m| {
    gross = glyph_points(m) + chapter_bonus_points(m) + perfect_points(m)
    penalty = penalty_points(m)
    if gross > penalty { gross - penalty } else { 0 }
}

# S-F grade. Final on a win (by score) or a loss (by glyphs confirmed,
# so a sealed ledger still grades D/E/F); projected from penalties
# while the ledger is open.
grade_of : Model -> Str
grade_of = |m| {
    if is_lost(m) {
        if total_confirmed_glyphs(m) >= 12 { "D" }
        else if total_confirmed_glyphs(m) >= 7 { "E" }
        else { "F" }
    } else if is_all_solved(m) {
        pts = score_of(m)
        if pts >= 1750 { "S" }
        else if pts >= 1600 { "A" }
        else if pts >= 1400 { "B" }
        else if pts >= 1200 { "C" }
        else if pts >= 1000 { "D" }
        else if pts >= 800 { "E" }
        else { "F" }
    } else {
        pen = penalty_points(m) + m.hint_debt * 40
        if pen == 0 { "S" }
        else if pen <= 40 { "A" }
        else if pen <= 100 { "B" }
        else if pen <= 200 { "C" }
        else if pen <= 350 { "D" }
        else if pen <= 550 { "E" }
        else { "F" }
    }
}

draft_at : Model, U64, U64 -> U8
draft_at = |m, ch_num, idx| match ch_num {
    1 => List.get(m.ch1_ledger.guesses, perm_index(4, m.variant, idx)) ?? 4
    2 => List.get(m.ch2.drafts, idx) ?? unassigned_slot
    _ => List.get(m.ch3.drafts, idx) ?? unassigned_slot
}

is_unassigned : U64, U8 -> Bool
is_unassigned = |ch_num, slot| if ch_num == 1 { slot >= 4 } else { slot == unassigned_slot }

is_confirmed_at : Model, U64, U64 -> Bool
is_confirmed_at = |m, ch_num, idx| match ch_num {
    1 => m.ch1_ledger.solved
    2 => List.get(m.ch2.confirmed, idx) ?? Bool.False
    _ => List.get(m.ch3.confirmed, idx) ?? Bool.False
}

note_at : Model, U64, U64 -> Str
note_at = |m, ch_num, idx| match ch_num {
    1 => List.get(m.ch1_notes, idx) ?? ""
    2 => List.get(m.ch2.notes, idx) ?? ""
    _ => List.get(m.ch3.notes, idx) ?? ""
}

meaning_label : ChapterSpec, U64, U8 -> Str
meaning_label = |spec, ch_num, slot| {
    if is_unassigned(ch_num, slot) { "____" }
    else { List.get(spec.meanings, slot.to_u64()) ?? "____" }
}

WaveStatus : {
    drafted : U64,
    needed : U64,
    remaining : U64,
    ready : Bool,
}

# How close the active chapter is to a legal confirmation wave.
wave_status : Model -> WaveStatus
wave_status = |m| {
    spec = chapter_spec(m, m.active_chapter)
    indices = List.map_with_index(spec.glyphs, |_g, i| i)
    remaining = List.len(List.keep_if(indices, |i| !is_confirmed_at(m, m.active_chapter, i)))
    drafted = List.len(List.keep_if(indices, |i| {
        !is_confirmed_at(m, m.active_chapter, i) and
            !is_unassigned(m.active_chapter, draft_at(m, m.active_chapter, i))
    }))
    needed = if m.active_chapter == 1 { remaining }
        else if remaining < 3 { remaining }
        else { 3 }
    {
        drafted: drafted,
        needed: needed,
        remaining: remaining,
        ready: remaining > 0 and drafted >= needed,
    }
}

strike_tail : Model, U64 -> Str
strike_tail = |m, wrong_after| {
    allowed = strikes_allowed(m)
    if wrong_after >= allowed { " LEDGER SEALED: type 'again' or 'new'." }
    else if wrong_after + 2 >= allowed { " WARNING: ${(allowed - wrong_after).to_str()} strike(s) left!" }
    else { " (${(allowed - wrong_after).to_str()} strikes left.)" }
}

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

# Word aliases are welcome at the text box / button row, but history and
# snapshot tapes store only canonical commands: canonical verb, glyph by
# index, word by text. Old alias tapes still restore (see `restore`).
canon_verb : Str -> Str
canon_verb = |verb| match verb {
    "g" => "guess"
    "assign" => "guess"
    "draft" => "guess"
    "c" => "clear"
    "submit" => "wave"
    "confirm" => "wave"
    "verify" => "wave"
    "u" => "undo"
    "h" => "hint"
    "tablets" => "clues"
    "witness" => "clues"
    "journal" => "notes"
    "ch" => "chapter"
    "?" => "help"
    "l" => "look"
    "status" => "look"
    _ => verb
}

canon_glyph : ChapterSpec, Str -> Str
canon_glyph = |spec, arg| match parse_glyph_index(spec, arg) {
    Ok(idx) => idx.to_str()
    Err(_) => arg
}

canon_word : ChapterSpec, Str -> Str
canon_word = |spec, arg| match parse_meaning_index(spec, arg) {
    Ok(idx) => List.get(spec.meanings, idx.to_u64()) ?? arg
    Err(_) => arg
}

canonical_cmd : Model, Str -> Str
canonical_cmd = |m, cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
    verb = canon_verb(List.first(parts) ?? "")
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    spec = chapter_spec(m, m.active_chapter)
    # Arity is part of the command: extra or missing arguments are junk,
    # never silently dropped ("wave junk" must not become "wave").
    if verb == "guess" and List.len(parts) == 3 {
        "guess ${canon_glyph(spec, arg1)} ${canon_word(spec, arg2)}"
    } else if verb == "clear" and List.len(parts) == 2 {
        "clear ${canon_glyph(spec, arg1)}"
    } else if verb == "note" and List.len(parts) >= 3 {
        text = Str.join_with(List.drop_first(parts, 2), " ")
        "note ${canon_glyph(spec, arg1)} ${text}"
    } else if verb == "chapter" and List.len(parts) == 2 {
        "chapter ${arg1}"
    } else if List.len(parts) == 1 and List.any(["help", "clues", "notes", "graph", "records", "look", "next", "wave", "undo", "hint"], |v| v == verb) {
        verb
    } else {
        cmd
    }
}

# Junk input is a loud ERROR and changes nothing but the notice line:
# no command-log step, no inspect change, no counters. `update` only
# records commands whose notice does not start with "ERROR:".
error_model : Model, Str -> Model
error_model = |m, msg| { ..m, notice: "ERROR: ${msg}" }

is_error : Model -> Bool
is_error = |m| Str.starts_with(m.notice, "ERROR:")

# Every restart (again/reset/new/seed) shuffles the variant so answers
# revealed by hints or wave-oracle probing do not transfer, carries the
# hint debt forward, and banks a terminal result into rank exactly
# once: a win escalates, a loss eases, a mid-ledger restart does
# neither. Repeated restarts cannot farm rank or refill hints.
restart_model : Model, U64 -> Model
restart_model = |m, new_seed| {
    next_rank = if is_all_solved(m) {
        if m.rank < 5 { m.rank + 1 } else { m.rank }
    } else if is_lost(m) {
        if m.rank > -2 { m.rank - 1 } else { m.rank }
    } else {
        m.rank
    }
    debt_sum = m.hint_debt + m.hints_used
    next_debt = if debt_sum > max_hint_debt { max_hint_debt } else { debt_sum }
    fresh = init_with(new_seed, (m.variant + 1) % max_variant, next_rank, next_debt)
    banked = if is_all_solved(m) {
        " Win banked: rank ${next_rank.to_str()} (harder)."
    } else if is_lost(m) {
        " Loss banked: rank ${next_rank.to_str()} (easier)."
    } else {
        " Variant shuffled; hint debt kept."
    }
    {
        ..fresh,
        notice: "New ledger: seed ${fresh.seed.to_str()} (${edition_title(fresh.edition)}), variant ${fresh.variant.to_str()}, rank ${next_rank.to_str()}, ${strikes_allowed(fresh).to_str()} strikes, hint debt ${next_debt.to_str()}/${hint_cap(fresh).to_str()}.${banked}",
    }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(id_diff_parts) =>
            if id_diff_parts.before == "difficulty" or id_diff_parts.before == "DIFFICULTY" or id_diff_parts.before == "Difficulty" {
                match Cohort.parse_difficulty(id_diff_parts.after) {
                    Ok(id_diff_d) => if id_diff_d == "easy" or id_diff_d == "normal" or id_diff_d == "hard" { Ok(id_diff_d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    match id_parse_diff_cmd(ev) {
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d, notice: "Difficulty: ${id_diff_d}" }
        Err(_) => {
            id_diff_next = { ..id_raw_update(m, pid, ev), difficulty: m.difficulty }
            if m.difficulty != "normal" and id_diff_next.difficulty == "normal" {
                { ..id_diff_next, difficulty: m.difficulty }
            } else {
                id_diff_next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw| {
    sanitized = sanitize_cmd(raw)
    lower = ascii_lower(sanitized)
    lower_parts = List.keep_if(Str.split_on(lower, " "), |p| p != "")
    first_word = List.first(lower_parts) ?? ""
    if lower == "tick" {
        m
    } else if lower == "" {
        error_model(m, "empty command. Type 'help'.")
    } else if lower == "reset" or lower == "again" or lower == "retry" or lower == "restart" {
        restart_model(m, m.seed)
    } else if lower == "new" {
        restart_model(m, m.seed + 1)
    } else if List.any(["reset", "again", "retry", "restart", "new"], |v| v == first_word) {
        error_model(m, "'${first_word}' takes no arguments. Type 'help'.")
    } else if first_word == "seed" {
        arg = List.get(lower_parts, 1) ?? ""
        if List.len(lower_parts) != 2 {
            error_model(m, "Usage: seed <non-negative integer>")
        } else {
            match RocText.canonical_u64(arg) {
                Ok(new_seed) => restart_model(m, new_seed)
                Err(_) => error_model(m, "Usage: seed <non-negative integer>")
            }
        }
    } else {
        # Preserve sanitized case only for note payloads; lowercase verbs/args.
        parts = List.keep_if(Str.split_on(sanitized, " "), |p| p != "")
        verb = ascii_lower(List.first(parts) ?? "")
        norm_cmd = if verb == "note" {
            arg1 = ascii_lower(List.get(parts, 1) ?? "")
            rest = sanitize_text(Str.join_with(List.drop_first(parts, 2), " "))
            if arg1 == "" or rest == "" { lower } else { "note ${arg1} ${rest}" }
        } else {
            lower
        }
        if List.len(m.command_log) >= max_command_log {
            error_model(m, "command tape full (${max_command_log.to_str()}). Type 'again' or 'new' for a new tape.")
        } else {
            canon_cmd = canonical_cmd(m, norm_cmd)
            next = dispatch(m, canon_cmd)
            if is_error(next) { next } else { record_cmd(next, canon_cmd) }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| update(m, 1, line)

dispatch : Model, Str -> Model
dispatch = |m, cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
    verb = canon_verb(List.first(parts) ?? "")
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    arity = List.len(parts)
    play_verb = List.any(["guess", "clear", "note", "wave", "undo", "hint"], |v| v == verb)
    # A sealed or decoded ledger only allows viewing and restarting.
    if play_verb and is_lost(m) {
        error_model(m, "ledger sealed (${strikes_allowed(m).to_str()} wrong waves). Type 'again' (same seed) or 'new'.")
    } else if play_verb and is_all_solved(m) {
        error_model(m, "all chapters decoded and locked. Type 'again' or 'new'.")
    } else if arity == 1 and verb == "help" {
        toggle_inspect(m, "help")
    } else if arity == 1 and verb == "clues" {
        toggle_inspect(m, "clues")
    } else if arity == 1 and verb == "notes" {
        toggle_inspect(m, "notes")
    } else if arity == 1 and verb == "graph" {
        toggle_inspect(m, "graph")
    } else if arity == 1 and verb == "records" {
        toggle_inspect(m, "records")
    } else if arity == 1 and verb == "look" {
        if m.inspect == "" {
            error_model(m, "already viewing the glyph board.")
        } else {
            { ..m, inspect: "", notice: "Viewing Chapter ${m.active_chapter.to_str()}." }
        }
    } else if arity == 2 and verb == "chapter" {
        cmd_chapter(m, arg1)
    } else if arity == 1 and verb == "next" {
        cmd_next(m)
    } else if arity == 3 and verb == "guess" {
        cmd_guess(m, arg1, arg2)
    } else if arity == 2 and verb == "clear" {
        cmd_clear(m, arg1)
    } else if arity >= 3 and verb == "note" {
        cmd_note(m, arg1, Str.join_with(List.drop_first(parts, 2), " "))
    } else if arity == 1 and verb == "wave" {
        cmd_wave(m)
    } else if arity == 1 and verb == "undo" {
        cmd_undo(m)
    } else if arity == 1 and verb == "hint" {
        cmd_hint(m)
    } else if List.any(["help", "clues", "notes", "graph", "records", "look", "next", "wave", "undo", "hint", "chapter", "guess", "clear", "note", "seed"], |v| v == verb) {
        error_model(m, "wrong arguments for '${verb}'. Type 'help'.")
    } else {
        error_model(m, "unknown command '${bracket_safe(sanitize_text(cmd))}'. Type 'help'.")
    }
}

toggle_inspect : Model, Str -> Model
toggle_inspect = |m, panel| { ..m, inspect: if m.inspect == panel { "" } else { panel } }

cmd_chapter : Model, Str -> Model
cmd_chapter = |m, arg| {
    target = match arg {
        "1" => 1
        "2" => 2
        "3" => 3
        _ => 0
    }
    if target == 0 {
        error_model(m, "Usage: chapter <1|2|3>")
    } else if target == m.active_chapter {
        error_model(m, "already viewing Chapter ${arg}.")
    } else {
        spec = chapter_spec(m, target)
        { ..m, inspect: "", active_chapter: target, notice: "Chapter ${arg}: ${spec.title} (${spec.dialect} dialect)." }
    }
}

next_unsolved_after : Model, U64, U64 -> U64
next_unsolved_after = |m, candidate, tries| {
    if tries == 0 or !chapter_solved(m, candidate) { candidate }
    else {
        wrapped = if candidate == 3 { 1 } else { candidate + 1 }
        next_unsolved_after(m, wrapped, tries - 1)
    }
}

cmd_next : Model -> Model
cmd_next = |m| {
    if is_all_solved(m) {
        error_model(m, "all chapters decoded. Type 'again' or 'new' for another ledger.")
    } else {
        stepped = if m.active_chapter == 3 { 1 } else { m.active_chapter + 1 }
        # From a finished chapter, jump to the next unsolved one; while
        # exploring an open chapter, `next` simply cycles 1 -> 2 -> 3.
        next_ch = if chapter_solved(m, m.active_chapter) {
            next_unsolved_after(m, stepped, 3)
        } else {
            stepped
        }
        spec = chapter_spec(m, next_ch)
        { ..m, inspect: "", active_chapter: next_ch, notice: "Chapter ${next_ch.to_str()}: ${spec.title} (${spec.dialect} dialect)." }
    }
}

cmd_guess : Model, Str, Str -> Model
cmd_guess = |m, glyph_arg, meaning_arg| {
    spec = chapter_spec(m, m.active_chapter)
    match (parse_glyph_index(spec, glyph_arg), parse_meaning_index(spec, meaning_arg)) {
        (Ok(g_idx), Ok(m_idx)) => apply_guess(m, spec, g_idx, m_idx)
        (Err(_), _) => error_model(m, "unknown glyph '${glyph_arg}'. Use 0..${(List.len(spec.glyphs) - 1).to_str()} or code.")
        (_, Err(_)) => error_model(m, "unknown word '${meaning_arg}'. Words: ${Str.join_with(spec.meanings, ", ")}.")
    }
}

draft_tail : Model -> Str
draft_tail = |m| {
    status = wave_status(m)
    if status.ready {
        " Wave READY (${status.drafted.to_str()}/${status.needed.to_str()}): 'wave' locks it; wrong costs -${next_wrong_wave_cost(m).to_str()} pts + 1 strike."
    } else {
        " Drafted ${status.drafted.to_str()}/${status.needed.to_str()} for a wave."
    }
}

apply_guess : Model, ChapterSpec, U64, U8 -> Model
apply_guess = |m, spec, g_idx, m_idx| {
    g_code = match List.get(spec.glyphs, g_idx) {
        Ok(g) => g.code
        Err(_) => g_idx.to_str()
    }
    word = List.get(spec.meanings, m_idx.to_u64()) ?? m_idx.to_str()
    if draft_at(m, m.active_chapter, g_idx) == m_idx and !is_confirmed_at(m, m.active_chapter, g_idx) {
        error_model(m, "(${g_code}) is already drafted as '${word}'.")
    } else if m.active_chapter == 1 {
        # Board position g_idx sits over legacy ledger glyph
        # perm_index(4, variant, g_idx); variant 0 is the identity.
        match Ledger.assign(m.ch1_ledger, perm_index(4, m.variant, g_idx), m_idx) {
            Ok(next_ledger) => {
                updated = { ..m, inspect: "", ch1_ledger: next_ledger, undo_stack: push_undo(m) }
                { ..updated, notice: "Drafted (${g_code}) = ${word} (Ch 1).${draft_tail(updated)}" }
            }
            Err(Ledger.Failure.Finished) => error_model(m, "Chapter 1 is already confirmed and locked.")
            Err(Ledger.Failure.UsedMeaning) => error_model(m, "word '${word}' is already assigned to another glyph.")
            Err(_) => error_model(m, "cannot assign (${g_code}) = ${word} right now.")
        }
    } else {
        ch = if m.active_chapter == 2 { m.ch2 } else { m.ch3 }
        if ch.solved {
            error_model(m, "Chapter ${m.active_chapter.to_str()} is already confirmed and locked.")
        } else if (List.get(ch.confirmed, g_idx) ?? Bool.False) {
            error_model(m, "glyph (${g_code}) is already confirmed and locked.")
        } else if is_meaning_used_elsewhere(ch.drafts, g_idx, m_idx) {
            error_model(m, "word '${word}' is already assigned to another glyph.")
        } else {
            next_ch = { ..ch, drafts: set_u8(ch.drafts, g_idx, m_idx) }
            base = if m.active_chapter == 2 { { ..m, inspect: "", ch2: next_ch } } else { { ..m, inspect: "", ch3: next_ch } }
            updated = { ..base, undo_stack: push_undo(m) }
            { ..updated, notice: "Drafted (${g_code}) = ${word} (Ch ${m.active_chapter.to_str()}).${draft_tail(updated)}" }
        }
    }
}

is_meaning_used_elsewhere : List(U8), U64, U8 -> Bool
is_meaning_used_elsewhere = |drafts, target_glyph, meaning| {
    List.any(
        List.map_with_index(drafts, |val, i| (i, val)),
        |(i, val)| i != target_glyph and val == meaning,
    )
}

cmd_clear : Model, Str -> Model
cmd_clear = |m, glyph_arg| {
    spec = chapter_spec(m, m.active_chapter)
    match parse_glyph_index(spec, glyph_arg) {
        Err(_) => error_model(m, "Usage: clear <glyph> (0..${(List.len(spec.glyphs) - 1).to_str()} or code).")
        Ok(g_idx) => {
            g_code = match List.get(spec.glyphs, g_idx) {
                Ok(g) => g.code
                Err(_) => g_idx.to_str()
            }
            if is_confirmed_at(m, m.active_chapter, g_idx) {
                error_model(m, "glyph (${g_code}) is confirmed and cannot be cleared.")
            } else if is_unassigned(m.active_chapter, draft_at(m, m.active_chapter, g_idx)) {
                error_model(m, "glyph (${g_code}) has no draft to clear.")
            } else if m.active_chapter == 1 {
                match Ledger.clear(m.ch1_ledger, perm_index(4, m.variant, g_idx)) {
                    Ok(next_ledger) => {
                        {
                            ..m,
                            inspect: "",
                            ch1_ledger: next_ledger,
                            undo_stack: push_undo(m),
                            notice: "Cleared draft for (${g_code}).",
                        }
                    }
                    Err(Ledger.Failure.Finished) => error_model(m, "Chapter 1 is already confirmed and locked.")
                    Err(_) => error_model(m, "cannot clear (${g_code}).")
                }
            } else {
                ch = if m.active_chapter == 2 { m.ch2 } else { m.ch3 }
                next_ch = { ..ch, drafts: set_u8(ch.drafts, g_idx, unassigned_slot) }
                updated = if m.active_chapter == 2 { { ..m, inspect: "", ch2: next_ch } } else { { ..m, inspect: "", ch3: next_ch } }
                {
                    ..updated,
                    undo_stack: push_undo(m),
                    notice: "Cleared draft for (${g_code}).",
                }
            }
        }
    }
}

cmd_note : Model, Str, Str -> Model
cmd_note = |m, glyph_arg, raw_text| {
    spec = chapter_spec(m, m.active_chapter)
    text = sanitize_text(raw_text)
    if text == "" {
        error_model(m, "Usage: note <glyph> <observation>")
    } else {
        match parse_glyph_index(spec, glyph_arg) {
            Err(_) => error_model(m, "unknown glyph '${glyph_arg}'.")
            Ok(g_idx) => {
                g_code = match List.get(spec.glyphs, g_idx) {
                    Ok(g) => g.code
                    Err(_) => g_idx.to_str()
                }
                if note_at(m, m.active_chapter, g_idx) == text {
                    error_model(m, "that note is already saved on (${g_code}).")
                } else {
                    updated = match m.active_chapter {
                        1 => { ..m, inspect: "", ch1_notes: set_str(m.ch1_notes, g_idx, text) }
                        2 => { ..m, inspect: "", ch2: { ..m.ch2, notes: set_str(m.ch2.notes, g_idx, text) } }
                        _ => { ..m, inspect: "", ch3: { ..m.ch3, notes: set_str(m.ch3.notes, g_idx, text) } }
                    }
                    {
                        ..updated,
                        undo_stack: push_undo(m),
                        notice: "Noted on (${g_code}): ${bracket_safe(text)}",
                    }
                }
            }
        }
    }
}

cmd_wave : Model -> Model
cmd_wave = |m| {
    if chapter_solved(m, m.active_chapter) {
        error_model(m, "Chapter ${m.active_chapter.to_str()} is already confirmed. Type 'next' to continue.")
    } else if m.active_chapter == 1 {
        match Ledger.submit_for(m.edition, m.ch1_ledger) {
            Ok(solved_ledger) => {
                updated = {
                    ..m,
                    inspect: "",
                    ch1_ledger: solved_ledger,
                    waves_passed: m.waves_passed + 1,
                    events: append_event(m.events, "Confirmed Chapter 1 (${edition_title(m.edition)})."),
                }
                tail = if is_all_solved(updated) {
                    " ALL CHAPTERS DECODED! GRADE: ${grade_of(updated)}. Type 'again' or 'new'."
                } else {
                    " Type 'next' for the next unsolved chapter."
                }
                { ..updated, notice: "WAVE CONFIRMED! All 4 Ch 1 glyphs locked. Score ${score_of(updated).to_str()}.${tail}" }
            }
            Err(Ledger.Failure.Finished) => error_model(m, "Chapter 1 is already confirmed. Type 'next' for the next unsolved chapter.")
            Err(Ledger.Failure.Incomplete) => error_model(m, "Ch 1 wave needs all 4 glyphs drafted (${(wave_status(m)).drafted.to_str()}/4 so far; no strike charged).")
            Err(Ledger.Failure.Wrong) => {
                {
                    ..m,
                    inspect: "",
                    wrong_waves: m.wrong_waves + 1,
                    events: append_event(m.events, "Rejected wave on Chapter 1."),
                    notice: "Wave rejected! At least one Ch 1 hypothesis is wrong (no leak). -${next_wrong_wave_cost(m).to_str()} pts.${strike_tail(m, m.wrong_waves + 1)}",
                }
            }
            Err(_) => error_model(m, "Ch 1 ledger state invalid.")
        }
    } else {
        spec = chapter_spec(m, m.active_chapter)
        ch = if m.active_chapter == 2 { m.ch2 } else { m.ch3 }
        unconfirmed_indices = List.keep_if(
            List.map_with_index(ch.confirmed, |c, i| (i, c)),
            |(_, c)| !c,
        )
        wave_indices = List.keep_if(
            List.map(unconfirmed_indices, |(i, _)| i),
            |i| (List.get(ch.drafts, i) ?? unassigned_slot) != unassigned_slot,
        )
        wave_len = List.len(wave_indices)
        rem_len = List.len(unconfirmed_indices)
        if wave_len == 0 or (wave_len < 3 and wave_len < rem_len) {
            needed = if rem_len < 3 { rem_len } else { 3 }
            error_model(m, "draft at least ${needed.to_str()} unconfirmed glyphs for a wave (${wave_len.to_str()} drafted; no strike charged).")
        } else {
            all_match = List.all(wave_indices, |i| {
                (List.get(ch.drafts, i) ?? unassigned_slot) == (List.get(spec.solution, i) ?? 254)
            })
            if all_match {
                next_confirmed = List.fold(wave_indices, ch.confirmed, |acc, i| set_bool(acc, i, Bool.True))
                all_now = List.all(next_confirmed, |c| c)
                next_ch = { ..ch, confirmed: next_confirmed, solved: all_now }
                updated = if m.active_chapter == 2 { { ..m, inspect: "", ch2: next_ch } } else { { ..m, inspect: "", ch3: next_ch } }
                win_tail = if is_all_solved(updated) {
                    " ALL CHAPTERS DECODED! GRADE: ${grade_of(updated)}. Type 'again' or 'new'."
                } else if all_now {
                    " Chapter ${m.active_chapter.to_str()} complete! Type 'next' to continue."
                } else {
                    " Remaining: ${(rem_len - wave_len).to_str()} glyph(s) in this chapter."
                }
                ev_msg = if all_now {
                    "Confirmed Chapter ${m.active_chapter.to_str()} (${wave_len.to_str()} glyphs)."
                } else {
                    "Wave confirmed ${wave_len.to_str()} glyphs in Ch ${m.active_chapter.to_str()}."
                }
                scored = {
                    ..updated,
                    waves_passed: m.waves_passed + 1,
                    events: append_event(m.events, ev_msg),
                }
                { ..scored, notice: "WAVE CONFIRMED! Locked ${wave_len.to_str()} glyph(s). Score ${score_of(scored).to_str()}.${win_tail}" }
            } else {
                {
                    ..m,
                    inspect: "",
                    wrong_waves: m.wrong_waves + 1,
                    events: append_event(m.events, "Rejected ${wave_len.to_str()}-glyph wave in Ch ${m.active_chapter.to_str()}."),
                    notice: "Wave rejected! Revise your ${wave_len.to_str()} drafted glyph(s) (no leak). -${next_wrong_wave_cost(m).to_str()} pts.${strike_tail(m, m.wrong_waves + 1)}",
                }
            }
        }
    }
}

cmd_undo : Model -> Model
cmd_undo = |m| {
    match List.last(m.undo_stack) {
        Err(_) => error_model(m, "nothing to undo.")
        Ok(frame) => {
            rest = List.take_first(m.undo_stack, List.len(m.undo_stack) - 1)
            next_ch1_ledger = if m.ch1_ledger.solved { m.ch1_ledger } else { frame.ch1_ledger }
            next_ch2_drafts = restore_unconfirmed(m.ch2.drafts, m.ch2.confirmed, frame.ch2_drafts)
            next_ch3_drafts = restore_unconfirmed(m.ch3.drafts, m.ch3.confirmed, frame.ch3_drafts)
            {
                ..m,
                inspect: "",
                active_chapter: frame.active_chapter,
                ch1_ledger: next_ch1_ledger,
                ch1_notes: frame.ch1_notes,
                ch2: { ..m.ch2, drafts: next_ch2_drafts, notes: frame.ch2_notes },
                ch3: { ..m.ch3, drafts: next_ch3_drafts, notes: frame.ch3_notes },
                undo_stack: rest,
                undo_count: m.undo_count + 1,
                notice: "Undid last edit (undo depth: ${List.len(rest).to_str()}).",
            }
        }
    }
}

restore_unconfirmed : List(U8), List(Bool), List(U8) -> List(U8)
restore_unconfirmed = |current, confirmed, previous| {
    List.map_with_index(current, |cur, i| {
        if (List.get(confirmed, i) ?? Bool.False) { cur }
        else { List.get(previous, i) ?? cur }
    })
}

meaning_holder_code : Model, ChapterSpec, U8, U64, U64 -> Str
meaning_holder_code = |m, spec, meaning, target_idx, idx| {
    match List.get(spec.glyphs, idx) {
        Err(_) => ""
        Ok(g) => {
            if idx != target_idx and draft_at(m, m.active_chapter, idx) == meaning { g.code }
            else { meaning_holder_code(m, spec, meaning, target_idx, idx + 1) }
        }
    }
}

# Hint target rotates through the chapter's unconfirmed glyphs by total
# hints spent, independent of whether current drafts are right: there
# is no free "all already right" oracle, every hint is charged, and the
# cap counts hint debt carried across restarts.
hint_available : Model -> Bool
hint_available = |m| {
    spec = chapter_spec(m, m.active_chapter)
    hints_left(m) > 0 and
        List.any(List.map_with_index(spec.glyphs, |_g, i| i), |i| !is_confirmed_at(m, m.active_chapter, i))
}

cmd_hint : Model -> Model
cmd_hint = |m| {
    spec = chapter_spec(m, m.active_chapter)
    unconfirmed = List.keep_if(
        List.map_with_index(spec.glyphs, |_g, i| i),
        |i| !is_confirmed_at(m, m.active_chapter, i),
    )
    if hints_left(m) == 0 {
        error_model(m, "No hints left (cap ${hint_cap(m).to_str()}, debt ${m.hint_debt.to_str()}). Trust the tablets.")
    } else if List.len(unconfirmed) == 0 {
        error_model(m, "Chapter ${m.active_chapter.to_str()} is already confirmed. Type 'next' to continue.")
    } else {
        g_idx = List.get(unconfirmed, hints_spent(m) % List.len(unconfirmed)) ?? 0
        right_m = List.get(spec.solution, g_idx) ?? 255
        g_code = match List.get(spec.glyphs, g_idx) {
            Ok(g) => g.code
            Err(_) => g_idx.to_str()
        }
        word = List.get(spec.meanings, right_m.to_u64()) ?? right_m.to_str()
        holder = meaning_holder_code(m, spec, right_m, g_idx, 0)
        holder_tail = if holder == "" { "" } else { " Clear (${holder}) first - it currently holds that word." }
        # Reveal only: the player still drafts it themselves, so a
        # hint is information, not an auto-solve button.
        {
            ..m,
            inspect: "",
            hints_used: m.hints_used + 1,
            events: append_event(m.events, "Hint used on Ch ${m.active_chapter.to_str()} (${g_code}) -> ${word}."),
            notice: "HINT (-40 pts, ${(hints_left(m) - 1).to_str()} left): (${g_code}) means '${word}'. Draft it with 'guess ${g_code} ${word}'.${holder_tail}",
        }
    }
}

# ---------------------------------------------------------------------------
# Escape-Free ASCII View (<= 78 cols on every line)
# ---------------------------------------------------------------------------

wrap_words : Str, Str, U64 -> List(Str)
wrap_words = |prefix, text, limit| {
    cont_indent = Str.repeat(" ", List.len(Str.to_utf8(prefix)))
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    if List.len(words) == 0 {
        [prefix]
    } else {
        acc = List.fold(words, { lines: [], cur: prefix, first: Bool.True }, |st, w| {
            candidate = if st.first { "${st.cur}${w}" } else { "${st.cur} ${w}" }
            if st.first or List.len(Str.to_utf8(candidate)) <= limit {
                { lines: st.lines, cur: candidate, first: Bool.False }
            } else {
                { lines: List.append(st.lines, st.cur), cur: "${cont_indent}${w}", first: Bool.False }
            }
        })
        List.append(acc.lines, acc.cur)
    }
}

# Bracketed text is reserved for Buttons rows: every [label] anywhere
# in a view is an exactly-accepted command in that state. Glyph badges
# and clue references therefore use parentheses.
format_glyph_refs : ChapterSpec, List(U8) -> Str
format_glyph_refs = |spec, idxs| {
    parts = List.map(idxs, |i| {
        match List.get(spec.glyphs, i.to_u64()) {
            Ok(g) => "(${i.to_str()}:${g.code})"
            Err(_) => "(${i.to_str()})"
        }
    })
    Str.join_with(parts, " ")
}

view_header : Model -> List(Str)
view_header = |m| {
    spec = chapter_spec(m, m.active_chapter)
    c1 = if m.ch1_ledger.solved { "OK" } else { ".." }
    c2 = if m.ch2.solved { "OK" } else { "${ch_confirmed_count(m.ch2).to_str()}/5" }
    c3 = if m.ch3.solved { "OK" } else { "${ch_confirmed_count(m.ch3).to_str()}/6" }
    danger = if is_all_solved(m) {
        "DANGER: none - ledger decoded, GRADE: ${grade_of(m)} final."
    } else if is_lost(m) {
        "DANGER: sealed at ${m.wrong_waves.to_str()}/${strikes_allowed(m).to_str()} wrong waves, GRADE: ${grade_of(m)} final."
    } else {
        "DANGER: strikes left ${strikes_left(m).to_str()}/${strikes_allowed(m).to_str()}; next wrong wave -${next_wrong_wave_cost(m).to_str()} pts."
    }
    [
        "=== LEXICON LEDGER === seed ${m.seed.to_str()} (${edition_slug(m.edition)}) variant ${m.variant.to_str()} rank ${m.rank.to_str()}",
        "Ch ${spec.num.to_str()}/3: ${spec.title} (${spec.dialect}) | chapters (1:${c1}) (2:${c2}) (3:${c3})",
        "GOAL: decode all 15 glyphs in 3 chapters (${total_confirmed_glyphs(m).to_str()}/15 confirmed)",
        danger,
        "SCORE: ${score_of(m).to_str()} GRADE: ${grade_of(m)} | waves +${m.waves_passed.to_str()}/-${m.wrong_waves.to_str()} | hints ${hints_spent(m).to_str()}/${hint_cap(m).to_str()} (debt ${m.hint_debt.to_str()})",
    ]
}

chapter_button_labels : Model -> List(Str)
chapter_button_labels = |m| {
    List.keep_if(["chapter 1", "chapter 2", "chapter 3"], |label| label != "chapter ${m.active_chapter.to_str()}")
}

# Every legal draft/clear on the active board as its own button, so the
# game is fully playable from the Buttons rows alone: unconfirmed glyph
# x word not held elsewhere and not already drafted there, plus clear
# for drafted glyphs. No label encodes correctness.
draft_button_labels : Model -> List(Str)
draft_button_labels = |m| {
    spec = chapter_spec(m, m.active_chapter)
    List.fold(List.map_with_index(spec.glyphs, |_g, i| i), [], |acc, i| {
        if is_confirmed_at(m, m.active_chapter, i) {
            acc
        } else {
            slot = draft_at(m, m.active_chapter, i)
            clear_label = if is_unassigned(m.active_chapter, slot) { [] } else { ["clear ${i.to_str()}"] }
            guess_labels = List.fold(List.map_with_index(spec.meanings, |w, wi| (wi, w)), [], |gacc, (wi, w)| {
                held_elsewhere = List.any(
                    List.map_with_index(spec.glyphs, |_g2, j| j),
                    |j| j != i and draft_at(m, m.active_chapter, j) == wi.to_u8_wrap(),
                )
                if held_elsewhere or slot == wi.to_u8_wrap() {
                    gacc
                } else {
                    List.append(gacc, "guess ${i.to_str()} ${w}")
                }
            })
            List.concat(acc, List.concat(clear_label, guess_labels))
        }
    })
}

# State-aware Buttons for the glyph board: a label appears only when
# pressing it right now is a valid, state-changing command.
board_button_labels : Model -> List(Str)
board_button_labels = |m| {
    if List.len(m.command_log) >= max_command_log {
        ["again", "new"]
    } else if is_all_solved(m) {
        List.concat(["again", "new", "clues", "notes", "help", "graph", "records"], chapter_button_labels(m))
    } else if is_lost(m) {
        List.concat(["again", "new", "clues", "notes", "help", "graph", "records", "next"], chapter_button_labels(m))
    } else {
        wave_label = if (wave_status(m)).ready { ["wave"] } else { [] }
        hint_label = if hint_available(m) { ["hint"] } else { [] }
        undo_label = if List.len(m.undo_stack) > 0 { ["undo"] } else { [] }
        List.concat(
            List.concat(["clues", "notes", "help", "graph", "records"], List.concat(wave_label, List.concat(hint_label, undo_label))),
            List.concat(List.append(chapter_button_labels(m), "next"), draft_button_labels(m)),
        )
    }
}

# Buttons for inspect panels (clues/notes/help/graph/records): back to
# the board, switch panels, and any play/navigation command that is
# valid from here. Draft buttons live on the board itself.
panel_button_labels : Model -> List(Str)
panel_button_labels = |m| {
    if List.len(m.command_log) >= max_command_log {
        ["again", "new"]
    } else {
        panels = List.keep_if(["clues", "notes", "help", "graph", "records"], |panel| panel != m.inspect)
        play_labels = if is_all_solved(m) {
            ["again", "new"]
        } else if is_lost(m) {
            ["again", "new", "next"]
        } else {
            wave_label = if (wave_status(m)).ready { ["wave"] } else { [] }
            hint_label = if hint_available(m) { ["hint"] } else { [] }
            undo_label = if List.len(m.undo_stack) > 0 { ["undo"] } else { [] }
            List.concat(wave_label, List.concat(hint_label, List.append(undo_label, "next")))
        }
        List.concat(List.append(panels, "look"), List.concat(play_labels, chapter_button_labels(m)))
    }
}

button_rows : List(Str) -> List(Str)
button_rows = |labels| {
    acc = List.fold(labels, { lines: [], cur: "Buttons:" }, |st, label| {
        candidate = "${st.cur} [${label}]"
        if List.len(Str.to_utf8(candidate)) <= max_line_width {
            { lines: st.lines, cur: candidate }
        } else {
            { lines: List.append(st.lines, st.cur), cur: "Buttons: [${label}]" }
        }
    })
    List.append(acc.lines, acc.cur)
}

view_main : Model -> Str
view_main = |m| {
    spec = chapter_spec(m, m.active_chapter)
    ch_num = m.active_chapter
    glyph_rows = List.map_with_index(spec.glyphs, |g, i| {
        slot = draft_at(m, ch_num, i)
        word = meaning_label(spec, ch_num, slot)
        badge = if is_confirmed_at(m, ch_num, i) { "(OK)" }
            else if is_unassigned(ch_num, slot) { "(  )" }
            else { "(??)" }
        note = note_at(m, ch_num, i)
        note_tag = if note == "" { "" } else { "  # ${bracket_safe(note)}" }
        raw = "  ${badge} ${i.to_str()}:${g.code} ${g.art} -> ${word}${note_tag}"
        if List.len(Str.to_utf8(raw)) <= 78 { raw }
        else { Str.from_utf8(List.take_first(Str.to_utf8(raw), 75)) ?? raw }
    })
    vocab_line = wrap_words("Words: ", Str.join_with(spec.meanings, ", "), max_line_width)
    clue_preview = List.concat(
        ["--- CLUES (${List.len(spec.clues).to_str()}, type 'clues' for full) ---"],
        List.fold(List.take_first(spec.clues, 3), [], |acc, cl| {
            refs = format_glyph_refs(spec, cl.glyphs)
            List.concat(acc, wrap_words("  ${cl.kind} ${refs}: ", cl.text, max_line_width))
        }),
    )
    footer = [
        "--------------------------------------------------------------------------",
    ]
    notice_lines = wrap_words("> ", m.notice, max_line_width)
    status = wave_status(m)
    status_text = if is_all_solved(m) {
        "All chapters decoded - press [again] or [new] for another ledger."
    } else if is_lost(m) {
        "Ledger sealed - press [again] (same seed) or [new] (next seed)."
    } else if chapter_solved(m, ch_num) {
        "Chapter complete - press [next] for the next unsolved chapter."
    } else if status.ready {
        "Wave READY (${status.drafted.to_str()}/${status.needed.to_str()} drafted). Wrong wave: -${next_wrong_wave_cost(m).to_str()} pts + 1 strike."
    } else {
        "Wave not ready: ${status.drafted.to_str()}/${status.needed.to_str()} drafted - draft ${(status.needed - status.drafted).to_str()} more, then wave."
    }
    perfect_tag = if perfect_points(m) > 0 { "+250 earned" }
        else if perfect_alive(m) { "+250 alive" }
        else { "perfect lost" }
    score_text = "Score breakdown: glyphs ${glyph_points(m).to_str()} + chapters ${chapter_bonus_points(m).to_str()} + perfect ${perfect_points(m).to_str()} - penalties ${penalty_points(m).to_str()} (${perfect_tag})"
    warning_lines = if is_all_solved(m) {
        ["*** ALL CHAPTERS DECODED - GRADE: ${grade_of(m)}. Type 'again' or 'new'. ***"]
    } else if is_lost(m) {
        ["*** LEDGER SEALED - GRADE: ${grade_of(m)}. Type 'again' or 'new'. ***"]
    } else if strikes_left(m) <= 2 {
        ["*** WARNING: ${strikes_left(m).to_str()} strike(s) left - wrong waves seal the ledger at 0 ***"]
    } else {
        []
    }
    text_line = ["Text box: guess <g> <word> | clear <g> | note <g> <txt> | seed <n>"]
    status_lines = List.concat(wrap_words("", status_text, max_line_width), wrap_words("", score_text, max_line_width))
    all_lines = List.concat(
        List.concat(view_header(m), List.concat(["--- GLYPH BOARD (${spec.dialect}) ---"], glyph_rows)),
        List.concat(
            vocab_line,
            List.concat(
                clue_preview,
                List.concat(footer, List.concat(status_lines, List.concat(warning_lines, List.concat(notice_lines, List.concat(button_rows(board_button_labels(m)), text_line))))),
            ),
        ),
    )
    Str.join_with(all_lines, "\n")
}

view_clues : Model -> Str
view_clues = |m| {
    spec = chapter_spec(m, m.active_chapter)
    body = List.fold(spec.clues, [], |acc, cl| {
        refs = format_glyph_refs(spec, cl.glyphs)
        List.concat(acc, wrap_words("  (${cl.kind}) ${refs}: ", cl.text, max_line_width))
    })
    lines = List.concat(
        List.concat(view_header(m), ["--- ALL OBSERVATIONS (${spec.title}) ---"]),
        List.concat(body, button_rows(panel_button_labels(m))),
    )
    Str.join_with(lines, "\n")
}

view_notes : Model -> Str
view_notes = |m| {
    spec = chapter_spec(m, m.active_chapter)
    ch_num = m.active_chapter
    rows = List.fold(
        List.map_with_index(spec.glyphs, |g, i| (i, g)),
        [],
        |acc, (i, g)| {
            slot = draft_at(m, ch_num, i)
            word = meaning_label(spec, ch_num, slot)
            st = if is_confirmed_at(m, ch_num, i) { "CONFIRMED" } else { "DRAFT" }
            note = note_at(m, ch_num, i)
            text = if note == "" { "(no note yet)" } else { bracket_safe(note) }
            List.concat(acc, wrap_words("  ${i.to_str()}:${g.code} (${st} -> ${word}): ", text, max_line_width))
        },
    )
    lines = List.concat(
        List.concat(view_header(m), ["--- HYPOTHESIS JOURNAL ---"]),
        List.concat(List.append(rows, "Use 'note <g> <text>' on the board to record clues."), button_rows(panel_button_labels(m))),
    )
    Str.join_with(lines, "\n")
}

view_graph : Model -> Str
view_graph = |m| {
    triples = graph_triples(m)
    t_lines = List.fold(triples, [], |acc, t| {
        List.concat(acc, wrap_words("  ", "(${t.s}, ${t.p}, ${t.o})", max_line_width))
    })
    lines = List.concat(
        List.concat(view_header(m), ["--- ID-GRAPH TRIPLES (id.lexicon-ledger/v1) ---"]),
        List.concat(t_lines, button_rows(panel_button_labels(m))),
    )
    Str.join_with(lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    body = [
        "--- COMMANDS ---",
        "  guess <g> <word>   Draft glyph meaning (alias: g, assign, draft)",
        "  clear <g>          Clear unconfirmed draft (alias: c)",
        "  note <g> <text>    Save hypothesis journal note for glyph",
        "  wave               Verify batch of hypotheses (alias: submit, confirm)",
        "  undo               Revert last draft/clear/note (alias: u)",
        "  hint               Reveal one glyph (-40 pts, alias: h)",
        "  clues              View all tablets & witness statements",
        "  notes              View hypothesis journal notes (alias: journal)",
        "  chapter <1|2|3>    Switch chapter (alias: ch); next = next chapter",
        "  seed <n>           Restart at seed n (shuffles variant, keeps debt)",
        "  again | new        Restart same seed | next seed (shuffles variant)",
        "  graph | records    Toggle graph triples or JSON export",
        "  look | reset       Return to board or restart current seed",
        "  Buttons rows list only commands valid right now, including",
        "  every legal guess/clear; the text box takes the same commands",
        "  plus note/seed and word aliases. Junk input is an ERROR and",
        "  changes nothing, not even the command count.",
        "--- WAVES, STRIKES, RANK, HINTS ---",
        "  GOAL: decode all 15 glyphs. Ch 1 needs all 4 drafted; Ch 2/3",
        "  draft 3+ unconfirmed (or all remaining), then wave. A wrong",
        "  wave costs points and a strike; 0 strikes seals the ledger.",
        "  Win and restart to escalate rank (fewer strikes/hints); lose",
        "  and restart to ease rank (more). Hints are capped across",
        "  restarts: spent hints stay as debt, and every restart",
        "  shuffles the glyph variant so revealed answers do not carry.",
        "  SCORE and GRADE (S-F) are in the header; loss grades D/E/F.",
    ]
    lines = List.concat(List.concat(view_header(m), body), button_rows(panel_button_labels(m)))
    Str.join_with(lines, "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        # records() itself stays pure JSON; the program view adds the
        # Buttons rows so no view is a dead end.
        Str.join_with(List.append([records(m)], Str.join_with(button_rows(panel_button_labels(m)), "\n")), "\n")
    } else if m.inspect == "help" { view_help(m) }
    else if m.inspect == "clues" { view_clues(m) }
    else if m.inspect == "notes" { view_notes(m) }
    else if m.inspect == "graph" { view_graph(m) }
    else { view_main(m) }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

# ---------------------------------------------------------------------------
# Graph Records & JSON Export
# ---------------------------------------------------------------------------

Triple : { s : Str, p : Str, o : Str }

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    head = [
        { s: "id.lexicon-ledger/v1:ledger", p: "seed", o: m.seed.to_str() },
        { s: "id.lexicon-ledger/v1:ledger", p: "edition", o: edition_slug(m.edition) },
        { s: "id.lexicon-ledger/v1:ledger", p: "chapters_solved", o: chapters_solved(m).to_str() },
        { s: "id.lexicon-ledger/v1:ledger", p: "confirmed_glyphs", o: total_confirmed_glyphs(m).to_str() },
        { s: "id.lexicon-ledger/v1:ledger", p: "score", o: score_of(m).to_str() },
        { s: "id.lexicon-ledger/v1:ledger", p: "grade", o: grade_of(m) },
        { s: "id.lexicon-ledger/v1:ledger", p: "variant", o: m.variant.to_str() },
        { s: "id.lexicon-ledger/v1:ledger", p: "rank", o: m.rank.to_str() },
        { s: "id.lexicon-ledger/v1:ledger", p: "outcome", o: outcome_of(m) },
    ]
    ch_triples = [
        { s: "id.lexicon-ledger/v1:chapter:1", p: "status", o: if m.ch1_ledger.solved { "solved" } else { "open" } },
        { s: "id.lexicon-ledger/v1:chapter:2", p: "status", o: if m.ch2.solved { "solved" } else { "open" } },
        { s: "id.lexicon-ledger/v1:chapter:3", p: "status", o: if m.ch3.solved { "solved" } else { "open" } },
    ]
    g1 = chapter_glyph_triples(m, 1)
    g2 = chapter_glyph_triples(m, 2)
    g3 = chapter_glyph_triples(m, 3)
    List.concat(List.concat(head, ch_triples), List.concat(g1, List.concat(g2, g3)))
}

chapter_glyph_triples : Model, U64 -> List(Triple)
chapter_glyph_triples = |m, ch_num| {
    spec = chapter_spec(m, ch_num)
    List.fold(
        List.map_with_index(spec.glyphs, |g, i| (i, g)),
        [],
        |acc, (i, g)| {
            slot = draft_at(m, ch_num, i)
            word = meaning_label(spec, ch_num, slot)
            subj = "id.lexicon-ledger/v1:glyph:ch${ch_num.to_str()}:${g.code}"
            if is_confirmed_at(m, ch_num, i) {
                List.append(acc, { s: subj, p: "translation", o: word })
            } else if !is_unassigned(ch_num, slot) {
                List.append(acc, { s: subj, p: "draft", o: word })
            } else {
                List.append(acc, { s: subj, p: "status", o: "unknown" })
            }
        },
    )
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
            List.concat(out, [92, 117, 48, 48, if hi < 10 { 48 + hi } else { 87 + hi }, if lo < 10 { 48 + lo } else { 87 + lo }])
        } else {
            List.append(out, b)
        }
    })
    Str.from_utf8(List.append(escaped, 34)) ?? "\"\""
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = score_of(m)
    solved = chapters_solved(m)
    confirmed = total_confirmed_glyphs(m)
    out = outcome_of(m)
    ledger_tok = Ledger.snapshot(m.edition, m.ch1_ledger) ?? ""
    summary = "Lexicon Ledger ${out}, chapters ${solved.to_str()}/3, glyphs ${confirmed.to_str()}/15, score ${pts.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"lexicon-ledger\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"outcome\":${json_quote(out)}",
        "\"summary\":${json_quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${json_quote(t.s)},\"predicate\":${json_quote(t.p)},\"object\":${json_quote(t.o)}}"),
        ",",
    )
    Str.join_with([
        "{\"app_id\":\"lexicon-ledger\"",
        "\"seed\":${m.seed.to_str()}",
        "\"edition\":${json_quote(edition_slug(m.edition))}",
        "\"active_chapter\":${m.active_chapter.to_str()}",
        "\"chapters_solved\":${solved.to_str()}",
        "\"confirmed_glyphs\":${confirmed.to_str()}",
        "\"total_glyphs\":${total_glyphs.to_str()}",
        "\"waves_passed\":${m.waves_passed.to_str()}",
        "\"wrong_waves\":${m.wrong_waves.to_str()}",
        "\"strikes_left\":${strikes_left(m).to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"hint_debt\":${m.hint_debt.to_str()}",
        "\"hints_left\":${hints_left(m).to_str()}",
        "\"variant\":${m.variant.to_str()}",
        "\"rank\":${m.rank.to_str()}",
        "\"strikes_allowed\":${strikes_allowed(m).to_str()}",
        "\"grade\":${json_quote(grade_of(m))}",
        "\"undo_count\":${m.undo_count.to_str()}",
        "\"score\":${pts.to_str()}",
        "\"ledger_snapshot\":${json_quote(ledger_tok)}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore
# Legacy:  LL1:<seed>:<count>:<tape>            (variant 0, rank 0, debt 0)
# Current: LL1:<seed>:<count>:v<variant>.r<rank>.d<debt>:<tape>
# The extras field is additive: default states encode byte-identically
# to the legacy form, legacy tapes restore with legacy defaults, and
# extras are range-bound to reachable campaign states (variant <
# 1_000_000, rank -2..5, debt <= 5, never all-default).
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    if m.variant == 0 and m.rank == 0 and m.hint_debt == 0 {
        "LL1:${m.seed.to_str()}:${count.to_str()}:${tape}"
    } else {
        "LL1:${m.seed.to_str()}:${count.to_str()}:v${m.variant.to_str()}.r${m.rank.to_str()}.d${m.hint_debt.to_str()}:${tape}"
    }
}

parse_extras : Str -> Try((U64, I64, U64), [Invalid])
parse_extras = |extras| {
    match Str.split_on(extras, ".") {
        [v_part, r_part, d_part] => {
            rank = match r_part {
                "r-2" => Ok(-2)
                "r-1" => Ok(-1)
                "r0" => Ok(0)
                "r1" => Ok(1)
                "r2" => Ok(2)
                "r3" => Ok(3)
                "r4" => Ok(4)
                "r5" => Ok(5)
                _ => Err(Invalid)
            }
            match (RocText.canonical_u64(Str.drop_prefix(v_part, "v")), rank, RocText.canonical_u64(Str.drop_prefix(d_part, "d"))) {
                (Ok(variant), Ok(rank_val), Ok(debt)) => {
                    if Str.starts_with(v_part, "v") and Str.starts_with(d_part, "d") and
                        variant < max_variant and debt <= max_hint_debt and
                        !(variant == 0 and rank_val == 0 and debt == 0) {
                        Ok((variant, rank_val, debt))
                    } else {
                        Err(Invalid)
                    }
                }
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    match Str.split_on(raw, ":") {
        ["LL1", seed_str, count_str, tape] => restore_tape(seed_str, count_str, tape, 0, 0, 0)
        ["LL1", seed_str, count_str, extras, tape] => {
            match parse_extras(extras) {
                Ok((variant, rank, debt)) => restore_tape(seed_str, count_str, tape, variant, rank, debt)
                Err(_) => init(0)
            }
        }
        _ => init(0)
    }
}

restore_tape : Str, Str, Str, U64, I64, U64 -> Model
restore_tape = |seed_str, count_str, tape, variant, rank, debt| {
    match (RocText.canonical_u64(seed_str), RocText.canonical_u64(count_str)) {
        (Ok(seed), Ok(count)) => {
            start = init_with(seed, variant, rank, debt)
            if seed >= max_seed or count > max_command_log {
                init(0)
            } else if count == 0 {
                if tape == "" { start } else { init(0) }
            } else {
                cmds = Str.split_on(tape, ";")
                if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                    init(0)
                } else {
                    match replay_cmds(start, cmds, 0) {
                        Ok(replayed) => replayed
                        Err(_) => init(0)
                    }
                }
            }
        }
        _ => init(0)
    }
}

# Replay a tape step by step. New tapes are canonical, but tapes written
# before canonicalization may carry word aliases (`g aln 2`, `submit`,
# `ch 2`): accept a step when the command it records is exactly the
# canonical form of the taped command in that state. Legacy tapes may
# also contain steps that were recorded no-ops then and are loud
# ERRORs now (unknown verbs, a wave that was not ready, ...): accept
# those as log-only steps so legacy snapshots restore byte-identically,
# while seed/reset/again/new/empty/tick inside a tape stay rejected.
replay_cmds : Model, List(Str), U64 -> Try(Model, [Invalid])
replay_cmds = |m, cmds, idx| {
    match List.get(cmds, idx) {
        Err(_) => Ok(m)
        Ok(cmd) => {
            next = update(m, 1, cmd)
            recorded = List.last(next.command_log) ?? ""
            first_word = List.first(List.keep_if(Str.split_on(cmd, " "), |p| p != "")) ?? ""
            restart_word = List.any(["seed", "reset", "again", "retry", "restart", "new", "tick"], |v| v == first_word)
            if List.len(next.command_log) == List.len(m.command_log) + 1 and recorded == canonical_cmd(m, cmd) {
                replay_cmds(next, cmds, idx + 1)
            } else if is_error(next) and !restart_word and cmd == canonical_cmd(m, cmd) and
                List.len(next.command_log) == List.len(m.command_log) {
                replay_cmds({ ..next, command_log: List.append(m.command_log, cmd) }, cmds, idx + 1)
            } else {
                Err(Invalid)
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Test Helpers
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

# Press only labels actually present in the current view's Buttons
# rows; the Bool is False if any step was not offered as a button.
play_buttons : Model, List(Str) -> (Model, Bool)
play_buttons = |start, cmds| {
    List.fold(cmds, (start, Bool.True), |(acc, ok), c| {
        offered = Str.contains(view(acc), "[${c}]")
        (update(acc, 1, c), ok and offered)
    })
}

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        chapters_solved(a) == chapters_solved(b) and
        total_confirmed_glyphs(a) == total_confirmed_glyphs(b) and
        score_of(a) == score_of(b) and
        a.wrong_waves == b.wrong_waves and
        a.hints_used == b.hints_used and
        a.variant == b.variant and
        a.rank == b.rank and
        a.hint_debt == b.hint_debt and
        a.undo_count == b.undo_count
}

all_lines_fit : Str, U64 -> Bool
all_lines_fit = |text, max_cols| {
    List.all(Str.split_on(text, "\n"), |line| List.len(Str.to_utf8(line)) <= max_cols)
}

has_no_escape : Str -> Bool
has_no_escape = |text| !List.any(Str.to_utf8(text), |b| b == 27)

solve_ch1_garden : Model -> Model
solve_ch1_garden = |m| play(m, ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun", "wave"])

solve_ch1_observatory : Model -> Model
solve_ch1_observatory = |m| play(m, ["guess 0 sun", "guess 1 grow", "guess 2 seed", "guess 3 water", "wave"])

solve_ch2_garden : Model -> Model
solve_ch2_garden = |m| play(m, ["ch 2", "guess 0 tide", "guess 1 beacon", "guess 2 anchor", "wave", "guess 3 harbor", "guess 4 voyage", "wave"])

solve_ch2_observatory : Model -> Model
solve_ch2_observatory = |m| play(m, ["ch 2", "guess 0 harbor", "guess 1 voyage", "guess 2 beacon", "wave", "guess 3 tide", "guess 4 anchor", "wave"])

solve_ch3_garden : Model -> Model
solve_ch3_garden = |m| play(m, ["ch 3", "guess 0 bell", "guess 1 iron", "guess 2 echo", "wave", "guess 3 ember", "guess 4 anvil", "guess 5 forge", "wave"])

solve_ch3_observatory : Model -> Model
solve_ch3_observatory = |m| play(m, ["ch 3", "guess 0 forge", "guess 1 ember", "guess 2 anvil", "wave", "guess 3 bell", "guess 4 echo", "guess 5 iron", "wave"])

# ---------------------------------------------------------------------------
# Authored Expect Tests (52 tests)
# ---------------------------------------------------------------------------

# 1. Init state invariants for seed 0 (Garden edition).
expect {
    s = init(0)
    s.seed == 0 and edition_slug(s.edition) == "garden" and s.active_chapter == 1 and
        chapters_solved(s) == 0 and total_confirmed_glyphs(s) == 0 and score_of(s) == 0 and
        !s.ch1_ledger.solved and !s.ch2.solved and !s.ch3.solved
}

# 2. Seed parity selects Observatory edition for odd seeds and normalizes mod 1_000_000.
expect {
    s1 = init(1)
    s2 = init(1000007)
    edition_slug(s1.edition) == "observatory" and s2.seed == 7 and edition_slug(s2.edition) == "observatory" and
        same_model(init(42), init(42))
}

# 3. `seed <n>` command switches seed deterministically and resets command log.
expect {
    s0 = play(init(0), ["guess 0 water", "seed 9"])
    s0.seed == 9 and edition_slug(s0.edition) == "observatory" and
        List.len(s0.command_log) == 0 and s0.variant == 1 and
        snapshot(s0) == "LL1:9:0:v1.r0.d0:"
}

# 4. Invalid `seed` command is a loud ERROR with zero state change.
expect {
    before = play(init(4), ["guess 0 water"])
    s = update(before, 1, "seed abc")
    s.seed == 4 and Str.starts_with(s.notice, "ERROR:") and
        snapshot(s) == snapshot(before) and records(s) == records(before) and
        List.len(s.command_log) == List.len(before.command_log)
}

# 5. Chapter 1 Garden full solve via id-lexicon-ledger wrapper.
expect {
    s = solve_ch1_garden(init(0))
    s.ch1_ledger.solved and chapters_solved(s) == 1 and total_confirmed_glyphs(s) == 4 and
        s.waves_passed == 1 and score_of(s) == 400 and
        (Ledger.snapshot(s.edition, s.ch1_ledger) ?? "") == "LL1:G:2031:1"
}

# 6. Chapter 1 Observatory full solve via id-lexicon-ledger wrapper.
expect {
    s = solve_ch1_observatory(init(1))
    s.ch1_ledger.solved and chapters_solved(s) == 1 and total_confirmed_glyphs(s) == 4 and
        (Ledger.snapshot(s.edition, s.ch1_ledger) ?? "") == "LL1:O:1302:1"
}

# 7. Chapter 1 wave rejects incomplete drafts without penalty.
expect {
    s = play(init(0), ["guess 0 water", "guess 1 seed", "wave"])
    !s.ch1_ledger.solved and s.wrong_waves == 0 and Str.contains(s.notice, "all 4")
}

# 8. Chapter 1 wave rejects wrong complete mapping without leaking individual marks.
expect {
    s = play(init(0), ["guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun", "wave"])
    !s.ch1_ledger.solved and s.wrong_waves == 1 and Str.contains(s.notice, "no leak")
}

# 9. Chapter 1 enforces one-to-one mapping via Ledger.UsedMeaning.
expect {
    s = play(init(0), ["guess 0 water", "guess 1 water"])
    draft_at(s, 1, 0) == 2 and draft_at(s, 1, 1) == 4 and Str.contains(s.notice, "already assigned")
}

# 10. Glyph code aliases (`aln`, `g0`) and numeric word indices both work.
expect {
    s = play(init(0), ["guess aln 2", "guess g1 seed", "guess cyr 3", "guess drn sun", "wave"])
    s.ch1_ledger.solved
}

# 11. Clearing a draft frees its word for reassignment on Chapter 1.
expect {
    s = play(init(0), ["guess 0 water", "clear 0", "guess 1 water"])
    draft_at(s, 1, 0) == 4 and draft_at(s, 1, 1) == 2
}

# 12. Cannot modify or clear Chapter 1 glyphs after confirmation.
expect {
    s0 = solve_ch1_garden(init(0))
    s1 = update(s0, 1, "guess 0 seed")
    s2 = update(s0, 1, "clear 0")
    s1.ch1_ledger.guesses == s0.ch1_ledger.guesses and
        s2.ch1_ledger.guesses == s0.ch1_ledger.guesses and
        Str.starts_with(s1.notice, "ERROR:") and
        List.len(s1.command_log) == List.len(s0.command_log)
}

# 13. Chapter 2 Garden full solve via two confirmation waves (3 then 2).
expect {
    s = solve_ch2_garden(init(0))
    s.ch2.solved and ch_confirmed_count(s.ch2) == 5 and s.waves_passed == 2 and
        score_of(s) == 500
}

# 14. Chapter 2 Observatory full solve via two confirmation waves.
expect {
    s = solve_ch2_observatory(init(1))
    s.ch2.solved and ch_confirmed_count(s.ch2) == 5 and s.waves_passed == 2
}

# 15. Chapter 2 rejects wave with fewer than 3 unconfirmed drafts when >2 remain.
expect {
    s = play(init(0), ["ch 2", "guess 0 tide", "guess 1 beacon", "wave"])
    ch_confirmed_count(s.ch2) == 0 and s.wrong_waves == 0 and Str.contains(s.notice, "at least 3")
}

# 16. Chapter 2 rejects wrong wave without confirming partial matches.
expect {
    s = play(init(0), ["ch 2", "guess 0 tide", "guess 1 beacon", "guess 2 harbor", "wave"])
    ch_confirmed_count(s.ch2) == 0 and s.wrong_waves == 1 and Str.contains(s.notice, "no leak")
}

# 17. Chapter 2 supports single-wave full 5-glyph confirmation.
expect {
    s = play(init(0), ["ch 2", "guess 0 tide", "guess 1 beacon", "guess 2 anchor", "guess 3 harbor", "guess 4 voyage", "wave"])
    s.ch2.solved and s.waves_passed == 1 and ch_confirmed_count(s.ch2) == 5
}

# 18. Chapter 2 prevents overwriting confirmed glyphs after a partial wave.
expect {
    s0 = play(init(0), ["ch 2", "guess 0 tide", "guess 1 beacon", "guess 2 anchor", "wave"])
    s1 = update(s0, 1, "guess 0 harbor")
    s2 = update(s0, 1, "clear 0")
    draft_at(s1, 2, 0) == 2 and draft_at(s2, 2, 0) == 2 and Str.starts_with(s1.notice, "ERROR:")
}

# 19. Chapter 3 Garden full solve via two 3-glyph confirmation waves.
expect {
    s = solve_ch3_garden(init(0))
    s.ch3.solved and ch_confirmed_count(s.ch3) == 6 and s.waves_passed == 2 and
        score_of(s) == 600
}

# 20. Chapter 3 Observatory full solve via two 3-glyph confirmation waves.
expect {
    s = solve_ch3_observatory(init(1))
    s.ch3.solved and ch_confirmed_count(s.ch3) == 6 and s.waves_passed == 2
}

# 21. Full 3-chapter perfect campaign awards perfect bonus (15*50 + 200+250+300 + 250 = 1750).
expect {
    s = solve_ch3_garden(solve_ch2_garden(solve_ch1_garden(init(0))))
    is_all_solved(s) and chapters_solved(s) == 3 and total_confirmed_glyphs(s) == 15 and
        score_of(s) == 1750 and outcome_of(s) == "won" and Str.contains(records(s), "\"outcome\":\"won\"")
}

# 22. Full 3-chapter Observatory campaign wins cleanly too.
expect {
    s = solve_ch3_observatory(solve_ch2_observatory(solve_ch1_observatory(init(1))))
    is_all_solved(s) and chapters_solved(s) == 3 and total_confirmed_glyphs(s) == 15 and
        score_of(s) == 1750
}

# 23. Hypothesis journal note saving, sanitization, and display.
expect {
    s = play(init(0), ["note aln painted:on;cistern", "notes"])
    Str.contains(note_at(s, 1, 0), "painted on cistern") and
        Str.contains(view(s), "HYPOTHESIS JOURNAL") and
        Str.contains(view(s), "painted on cistern")
}

# 24. Undo reverts guess, clear, and note edits cleanly.
expect {
    s = play(init(0), ["guess 0 water", "note 0 well mark", "clear 0", "undo", "undo", "undo"])
    draft_at(s, 1, 0) == 4 and note_at(s, 1, 0) == "" and s.undo_count == 3
}

# 25. Undo never erases already-confirmed Chapter 2 glyphs.
expect {
    s = play(init(0), ["ch 2", "guess 0 tide", "guess 1 beacon", "guess 2 anchor", "wave", "undo"])
    draft_at(s, 2, 0) == 2 and is_confirmed_at(s, 2, 0)
}

# 26. Hint reveals (never drafts) the next unsolved glyph, costs a hint.
expect {
    s = play(init(0), ["guess 1 water", "hint"])
    draft_at(s, 1, 0) == 4 and draft_at(s, 1, 1) == 2 and s.hints_used == 1 and
        Str.contains(s.notice, "water")
}

# 27. Hints are capped at 3 and cannot auto-solve a chapter.
expect {
    s = play(init(0), ["hint", "hint", "hint", "hint", "wave"])
    !s.ch1_ledger.solved and s.hints_used == 3 and
        Str.contains(play(init(0), ["hint", "hint", "hint", "hint"]).notice, "No hints left")
}

# 28. Navigation via `chapter` and `next` covers all 3 chapters and rejects invalid args.
expect {
    s1 = update(init(0), 1, "next")
    s2 = update(s1, 1, "next")
    s3 = update(s2, 1, "chapter 1")
    bad = update(s3, 1, "chapter 9")
    s1.active_chapter == 2 and s2.active_chapter == 3 and s3.active_chapter == 1 and
        bad.active_chapter == 1 and Str.contains(bad.notice, "Usage:")
}

# 29. Canonical LL1: snapshot/restore round-trips initial and multi-chapter mid-game states.
expect {
    s0 = init(0)
    s1 = play(init(42), ["guess 0 water", "note 0 well", "ch 2", "guess 0 tide", "guess 1 beacon", "guess 2 anchor", "wave", "hint"])
    Str.starts_with(snapshot(s0), "LL1:0:0:") and
        Str.starts_with(snapshot(s1), "LL1:42:") and Str.contains(snapshot(s1), ":v42.r0.d0:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 30. Malformed LL1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("LL2:0:0:"), init(0)) and
        same_model(restore("LL1:01:0:"), init(0)) and
        same_model(restore("LL1:0:2:wave"), init(0)) and
        same_model(restore("LL1:0:0:extra"), init(0)) and
        same_model(restore("LL1:1000000:0:"), init(0)) and
        same_model(restore("LL1:G:2031:1"), init(0))
}

# 31. `records` JSON contains app_result (completion), counters, ledger_snapshot, and graph_records.
expect {
    s = solve_ch1_garden(init(0))
    rec = records(s)
    Str.contains(rec, "\"app_id\":\"lexicon-ledger\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"chapters_solved\":1") and
        Str.contains(rec, "\"confirmed_glyphs\":4") and
        Str.contains(rec, "\"ledger_snapshot\":\"LL1:G:2031:1\"") and
        Str.contains(rec, "\"graph_records\":[") and
        Str.contains(rec, "id.lexicon-ledger/v1:glyph:ch1:aln") and
        Str.contains(rec, "\"predicate\":\"translation\",\"object\":\"water\"")
}

# 32. `stdio_program` toggles raw JSON on `"records"` and restores view on next command.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS")
}

# 33. Escape-free ASCII (no 0x1B) and <= 78 columns across all chapters and inspect views.
expect {
    base = play(init(0), ["note 0 this is a deliberately long journal observation text"])
    views = [
        view(base),
        view(update(base, 1, "clues")),
        view(update(base, 1, "notes")),
        view(update(base, 1, "graph")),
        view(update(base, 1, "help")),
        view(update(base, 1, "ch 2")),
        view(play(base, ["ch 2", "clues"])),
        view(update(base, 1, "ch 3")),
        view(play(base, ["ch 3", "clues"])),
        layout(base, 80, 24),
    ]
    List.all(views, |v| has_no_escape(v) and all_lines_fit(v, 78))
}

# 34. `layout` matches `view`, `wants` declares v1 schema, and `reset` preserves seed.
expect {
    s = play(init(12), ["guess 0 water", "reset"])
    s.seed == 12 and draft_at(s, 1, 0) == 4 and List.len(s.command_log) == 0 and
        s.variant == 13 and layout(s, 80, 24) == view(s) and
        Str.contains(wants(s), "\"v\":1")
}

# 35. Quarter-test regression: wrong waves cost quadratically, next wraps.
expect {
    s = play(init(0), ["next", "next", "next"])
    wrong = play(init(0), ["guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun", "wave", "wave"])
    s.active_chapter == 1 and wrong.wrong_waves == 2 and
        penalty_points(wrong) == 60 and next_wrong_wave_cost(wrong) == 75 and
        strikes_left(wrong) == 4
}

# 36. Word aliases normalize to canonical history/tape keys; old alias
# snapshots still restore to the same model as the canonical tape.
expect {
    s = play(init(0), ["g aln 2", "assign g1 seed", "draft cyr grow", "guess drn 1", "submit"])
    old = restore("LL1:0:5:g aln 2;assign g1 seed;draft cyr grow;guess drn 1;submit")
    noted = restore("LL1:0:2:note aln Painted mark;h")
    s.ch1_ledger.solved and
        snapshot(s) == "LL1:0:5:guess 0 water;guess 1 seed;guess 2 grow;guess 3 sun;wave" and
        same_model(old, s) and
        note_at(noted, 1, 0) == "Painted mark" and noted.hints_used == 1 and
        snapshot(noted) == "LL1:0:2:note 0 Painted mark;hint"
}

# 37. Six wrong waves seal the ledger (lose); play locks, again/new restart.
expect {
    wrong_drafts = ["guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun"]
    lost = play(play(init(0), wrong_drafts), ["wave", "wave", "wave", "wave", "wave", "wave"])
    blocked = update(lost, 1, "guess 0 water")
    again = update(lost, 1, "again")
    fresh = update(lost, 1, "new")
    outcome_of(lost) == "lost" and strikes_left(lost) == 0 and
        Str.contains(lost.notice, "LEDGER SEALED") and
        Str.contains(view(lost), "Buttons: [again] [new]") and
        Str.contains(records(lost), "\"outcome\":\"lost\"") and
        draft_at(blocked, 1, 0) == draft_at(lost, 1, 0) and
        Str.contains(blocked.notice, "sealed") and
        again.seed == 0 and again.wrong_waves == 0 and List.len(again.command_log) == 0 and
        again.rank == -1 and strikes_allowed(again) == 7 and again.variant == 1 and
        fresh.seed == 1 and edition_slug(fresh.edition) == "observatory" and fresh.rank == -1
}

# 38. Full playthrough to completion via next buttons; snapshot round-trips.
expect {
    s = play(init(0), [
        "guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun", "wave", "next",
        "guess 0 tide", "guess 1 beacon", "guess 2 anchor", "wave",
        "guess 3 harbor", "guess 4 voyage", "wave", "next",
        "guess 0 bell", "guess 1 iron", "guess 2 echo", "wave",
        "guess 3 ember", "guess 4 anvil", "guess 5 forge", "wave",
    ])
    is_all_solved(s) and outcome_of(s) == "won" and score_of(s) == 1750 and
        Str.contains(view(s), "ALL CHAPTERS DECODED") and
        Str.contains(view(s), "Buttons: [again] [new]") and
        same_model(restore(snapshot(s)), s)
}

# 39. Board declares goal, button row, wave readiness/cost, score breakdown.
expect {
    start = view(init(0))
    ready = play(init(0), ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun"])
    warned = play(init(0), ["guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun", "wave", "wave", "wave", "wave"])
    Str.contains(start, "GOAL: decode all 15 glyphs") and
        Str.contains(start, "DANGER: strikes left 6/6") and
        Str.contains(start, "SCORE: 0 GRADE: S") and
        Str.contains(start, "Buttons: [clues] [notes] [help] [graph] [records] [hint]") and
        !Str.contains(start, "[wave]") and !Str.contains(start, "[undo]") and
        Str.contains(start, "[guess 0 water]") and Str.contains(start, "[chapter 2]") and
        Str.contains(start, "Text box: guess <g> <word>") and
        Str.contains(start, "Wave not ready: 0/4") and
        Str.contains(view(ready), "Wave READY (4/4 drafted). Wrong wave: -15 pts") and
        Str.contains(view(ready), "+250") and
        Str.contains(warned.notice, "WARNING: 2 strike(s) left") and
        Str.contains(view(warned), "*** WARNING: 2 strike(s) left")
}

# 40. `next` from a finished chapter jumps to the next unsolved chapter.
expect {
    s = solve_ch3_garden(solve_ch1_garden(init(0)))
    jumped = update(s, 1, "next")
    done = solve_ch2_garden(s)
    stayed = update(done, 1, "next")
    s.active_chapter == 3 and jumped.active_chapter == 2 and
        stayed.active_chapter == done.active_chapter and
        Str.contains(stayed.notice, "again")
}

# 41. Hint warns when another glyph currently holds the revealed word.
expect {
    s = play(init(0), ["guess 1 water", "hint"])
    Str.contains(s.notice, "Clear (brk) first")
}

# 42. Junk/invalid input is a loud ERROR with zero state change,
# including the command-log step count and the inspect panel.
expect {
    board = play(init(0), ["guess 0 water"])
    bads = ["frobnicate", "wave junk", "guess 9 water", "guess 0 bogus", "guess 0 water", "clear 1", "chapter 1", "look", "undo junk", "hint extra", "again junk", "seed", "seed 1 2", ""]
    panel = update(board, 1, "clues")
    bad_panel = update(panel, 1, "guess 9 water")
    List.all(bads, |c| {
        s = update(board, 1, c)
        is_error(s) and snapshot(s) == snapshot(board) and records(s) == records(board) and
            s.inspect == board.inspect and List.len(s.command_log) == List.len(board.command_log)
    }) and
        is_error(bad_panel) and bad_panel.inspect == "clues" and snapshot(bad_panel) == snapshot(panel) and
        update(board, 1, "tick").notice == board.notice
}

# 43. Buttons rows are state-aware in every view; bracketed labels are
# only ever valid commands (no dead or capitalised buttons).
expect {
    clues_view = view(update(init(0), 1, "clues"))
    help_view = view(update(init(0), 1, "help"))
    notes_view = view(update(init(0), 1, "notes"))
    graph_view = view(update(init(0), 1, "graph"))
    records_model = update(init(0), 1, "records")
    ready = play(init(0), ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun"])
    chapter_done = solve_ch1_garden(init(0))
    won = solve_ch3_garden(solve_ch2_garden(chapter_done))
    List.all([clues_view, help_view, notes_view, graph_view], |v| {
        Str.contains(v, "GOAL:") and Str.contains(v, "DANGER:") and
            Str.contains(v, "SCORE:") and Str.contains(v, "GRADE:") and
            Str.contains(v, "Buttons:") and Str.contains(v, "[look]") and
            !Str.contains(v, "[OK]") and !Str.contains(v, "[??]")
    }) and
        !Str.contains(clues_view, "[clues]") and
        Str.contains(view(records_model), "Buttons:") and Str.contains(view(records_model), "[look]") and
        Str.starts_with(records(records_model), "{") and !Str.contains(records(records_model), "Buttons:") and
        Str.contains(view(ready), "[wave]") and Str.contains(view(ready), "[undo]") and
        Str.contains(view(chapter_done), "[next]") and !Str.contains(view(chapter_done), "[wave]") and
        !Str.contains(view(chapter_done), "[hint]") and
        Str.contains(view(won), "[again]") and !Str.contains(view(won), "[next]") and
        !Str.contains(view(won), "[wave]") and !Str.contains(view(won), "[hint]")
}

# 44. Hints charge even when drafts are already right (no free oracle),
# rotate targets, and their debt survives restarts until the cap.
expect {
    correct = play(init(0), ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun"])
    hinted = update(correct, 1, "hint")
    second = play(init(0), ["hint", "hint"])
    farmed = play(init(0), ["hint", "again", "hint", "again", "hint", "again", "guess 0 water"])
    blocked = update(farmed, 1, "hint")
    hinted.hints_used == 1 and Str.contains(hinted.notice, "(aln) means 'water'") and
        !Str.contains(hinted.notice, "already right") and
        Str.contains(second.notice, "(brk) means 'seed'") and
        farmed.hint_debt == 3 and farmed.hints_used == 0 and hints_left(farmed) == 0 and
        farmed.variant == 3 and !perfect_alive(farmed) and
        is_error(blocked) and Str.contains(blocked.notice, "No hints left") and
        same_model(restore(snapshot(farmed)), farmed)
}

# 45. Seed variance: seeds 0/1 keep the legacy key, other seeds deal a
# different glyph permutation; seed-picking cannot restore the key or
# erase hint debt.
expect {
    legacy_drafts = ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun", "wave"]
    dealt = play(init(2), legacy_drafts)
    picked = play(init(0), ["hint", "seed 0"])
    init(0).variant == 0 and init(1).variant == 0 and init(2).variant == 2 and
        (chapter_spec(init(2), 1)).solution != (chapter_spec(init(0), 1)).solution and
        (chapter_spec(init(2), 2)).solution != (chapter_spec(init(0), 2)).solution and
        !dealt.ch1_ledger.solved and dealt.wrong_waves == 1 and
        picked.seed == 0 and picked.variant == 1 and picked.hint_debt == 1 and picked.rank == 0
}

# 46. A banked win escalates rank, a banked loss eases it, and neither
# mid-ledger restarts nor repeated restarts can farm rank.
expect {
    won = solve_ch3_garden(solve_ch2_garden(solve_ch1_garden(init(0))))
    escalated = update(won, 1, "again")
    escalated_twice = update(escalated, 1, "again")
    lost = play(play(init(0), ["guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun"]), ["wave", "wave", "wave", "wave", "wave", "wave"])
    eased = update(lost, 1, "new")
    mid = play(init(0), ["guess 0 seed", "reset"])
    escalated.rank == 1 and strikes_allowed(escalated) == 5 and escalated.variant == 1 and
        escalated_twice.rank == 1 and escalated_twice.variant == 2 and
        eased.rank == -1 and strikes_allowed(eased) == 7 and hint_cap(eased) == 4 and
        mid.rank == 0 and mid.variant == 1
}

# 47. S-F grades: perfect win grades S, losses grade by progress
# (D/E/F), and the projected grade tracks penalties mid-ledger.
expect {
    won = solve_ch3_garden(solve_ch2_garden(solve_ch1_garden(init(0))))
    lost = play(play(init(0), ["guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun"]), ["wave", "wave", "wave", "wave", "wave", "wave"])
    partial = play(solve_ch2_garden(solve_ch1_garden(init(0))), ["ch 3", "guess 0 ember", "guess 1 bell", "guess 2 anvil", "wave", "wave", "wave", "wave", "wave", "wave"])
    dented = play(init(0), ["guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun", "wave"])
    grade_of(won) == "S" and Str.contains(view(won), "GRADE: S") and
        Str.contains(records(won), "\"grade\":\"S\"") and
        grade_of(lost) == "F" and Str.contains(view(lost), "GRADE: F") and
        Str.contains(records(lost), "\"grade\":\"F\"") and
        outcome_of(partial) == "lost" and total_confirmed_glyphs(partial) == 9 and grade_of(partial) == "E" and
        grade_of(dented) == "A" and Str.contains(view(dented), "GRADE: A")
}

# 48. Snapshot extras are additive and range-bound; legacy snapshots
# (including recorded no-op steps) restore byte-identically.
expect {
    s = play(init(0), ["hint", "again", "guess 0 water"])
    legacy42 = restore("LL1:42:0:")
    legacy_junk = restore("LL1:0:2:guess 0 water;frobnicate")
    snapshot(s) == "LL1:0:1:v1.r0.d1:guess 0 water" and
        same_model(restore(snapshot(s)), s) and snapshot(restore(snapshot(s))) == snapshot(s) and
        legacy42.seed == 42 and legacy42.variant == 0 and snapshot(legacy42) == "LL1:42:0:" and
        snapshot(legacy_junk) == "LL1:0:2:guess 0 water;frobnicate" and draft_at(legacy_junk, 1, 0) == 2 and
        same_model(restore("LL1:0:0:v0.r0.d0:"), init(0)) and
        same_model(restore("LL1:0:0:v1.r9.d0:"), init(0)) and
        same_model(restore("LL1:0:0:v1.r0.d9:"), init(0)) and
        same_model(restore("LL1:0:0:v1000000.r0.d0:"), init(0)) and
        same_model(restore("LL1:0:1:again"), init(0))
}

# 49. Full win played by pressing only offered Buttons labels.
expect {
    match play_buttons(init(0), [
        "guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun", "wave", "next",
        "guess 0 tide", "guess 1 beacon", "guess 2 anchor", "wave",
        "guess 3 harbor", "guess 4 voyage", "wave", "next",
        "guess 0 bell", "guess 1 iron", "guess 2 echo", "wave",
        "guess 3 ember", "guess 4 anvil", "guess 5 forge", "wave",
    ]) {
        (s, ok) => ok and is_all_solved(s) and outcome_of(s) == "won" and score_of(s) == 1750 and grade_of(s) == "S"
    }
}

# 50. Full loss played by pressing only offered Buttons labels.
expect {
    match play_buttons(init(0), [
        "guess 0 seed", "guess 1 water", "guess 2 grow", "guess 3 sun",
        "wave", "wave", "wave", "wave", "wave", "wave",
    ]) {
        (s, ok) => ok and outcome_of(s) == "lost" and strikes_left(s) == 0 and grade_of(s) == "F" and
            Str.contains(view(s), "Buttons: [again] [new]")
    }
}

# 51. A full command tape offers only restart buttons; other commands
# ERROR without a step, and restarting still works.
expect {
    full = play(init(0), List.repeat("clues", 2000))
    blocked = update(full, 1, "clues")
    restarted = update(full, 1, "again")
    List.len(full.command_log) == 2000 and
        Str.contains(view(full), "Buttons: [again] [new]") and
        !Str.contains(view(full), "[clues]") and !Str.contains(view(full), "[guess") and
        is_error(blocked) and List.len(blocked.command_log) == 2000 and
        List.len(restarted.command_log) == 0 and restarted.variant == 1
}

# 52. Aliases and case still work at the text box, extra arguments do
# not, and stdio records stays pure JSON while toggling cleanly.
expect {
    aliased = play(init(0), ["g aln water", "submit junk"])
    shouted = play(init(0), ["guess 0 water", "guess 1 seed", "guess 2 grow", "guess 3 sun", "WAVE"])
    rec = stdio_update(stdio_init(0), "records")
    back = stdio_update(rec, "records")
    List.len(aliased.command_log) == 1 and is_error(aliased) and
        shouted.ch1_ledger.solved and
        Str.starts_with(stdio_view(rec), "{") and !Str.contains(stdio_view(rec), "Buttons:") and
        Str.contains(stdio_view(back), "Buttons:")
}

# Oracle (R4.16): selectable difficulty updates emitted Cohort fields in records().
expect {
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
