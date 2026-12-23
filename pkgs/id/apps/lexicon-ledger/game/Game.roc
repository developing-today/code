import ledger.Ledger

## Chants of Sennaar-style multi-chapter conlang glyph-decoding adventure.
## Chapter 1 wraps id-lexicon-ledger (Ledger.roc, Garden & Observatory editions).
## Chapters 2 and 3 expand the progression with 5- and 6-glyph dialects,
## tablet/inscription/witness observations, hypothesis journal notes,
## batch confirmation waves, undo, hints, deterministic seeds, and LL1 saves.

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
max_command_log = 240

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

# ---------------------------------------------------------------------------
# Chapter Definitions (Ch 1 wraps Ledger.roc; Ch 2 & Ch 3 extend the arc)
# ---------------------------------------------------------------------------

ch1_glyphs : List(GlyphDef)
ch1_glyphs = [
    { code: "aln", art: "/\\/" },
    { code: "brk", art: "[+]" },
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
    { code: "ren", art: "[#]" },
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

chapter_spec : Model, U64 -> ChapterSpec
chapter_spec = |m, num| match num {
    1 => ch1_spec(m.edition)
    2 => ch2_spec(m.edition)
    _ => ch3_spec(m.edition)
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

init : U64 -> Model
init = |seed| {
    norm_seed = seed % max_seed
    ed = edition_for_seed(norm_seed)
    {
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
        notice: "Welcome! Ch 1 (${edition_title(ed)}) loaded. Try 'clues', 'guess <g> <word>', 'wave'.",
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

parse_canonical_u64 : Str -> Try(U64, [Invalid])
parse_canonical_u64 = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) == 0 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        match U64.from_str(raw) {
            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
    }
}

parse_glyph_index : ChapterSpec, Str -> Try(U64, [Invalid])
parse_glyph_index = |spec, raw_token| {
    tok = ascii_lower(Str.trim(raw_token))
    stripped = if Str.starts_with(tok, "g") {
        Str.drop_prefix(tok, "g")
    } else {
        tok
    }
    match parse_canonical_u64(stripped) {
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
    match parse_canonical_u64(tok) {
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

outcome_of : Model -> Str
outcome_of = |m| if is_all_solved(m) { "won" } else { "in_progress" }

score_of : Model -> U64
score_of = |m| {
    glyph_pts = total_confirmed_glyphs(m) * 50
    ch1_pts : U64
    ch1_pts = if m.ch1_ledger.solved { 200 } else { 0 }
    ch2_pts : U64
    ch2_pts = if m.ch2.solved { 250 } else { 0 }
    ch3_pts : U64
    ch3_pts = if m.ch3.solved { 300 } else { 0 }
    perfect_pts : U64
    perfect_pts = if is_all_solved(m) and m.wrong_waves == 0 and m.hints_used == 0 { 250 } else { 0 }
    gross = glyph_pts + ch1_pts + ch2_pts + ch3_pts + perfect_pts
    penalty = m.wrong_waves * 15 + m.hints_used * 40
    if gross > penalty { gross - penalty } else { 0 }
}

draft_at : Model, U64, U64 -> U8
draft_at = |m, ch_num, idx| match ch_num {
    1 => List.get(m.ch1_ledger.guesses, idx) ?? 4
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

# ---------------------------------------------------------------------------
# Command Execution
# ---------------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    sanitized = sanitize_cmd(raw)
    lower = ascii_lower(sanitized)
    if lower == "" or lower == "tick" {
        m
    } else if lower == "reset" {
        fresh = init(m.seed)
        { ..fresh, notice: "Ledger reset (seed ${m.seed.to_str()}, ${edition_title(fresh.edition)} edition)." }
    } else if Str.starts_with(lower, "seed ") {
        arg = Str.trim(Str.drop_prefix(lower, "seed "))
        match parse_canonical_u64(arg) {
            Ok(new_seed) => {
                fresh = init(new_seed)
                { ..fresh, notice: "Switched to seed ${fresh.seed.to_str()} (${edition_title(fresh.edition)} edition)." }
            }
            Err(_) => { ..m, notice: "Usage: seed <non-negative integer>" }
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
        next = dispatch(m, norm_cmd)
        record_cmd(next, norm_cmd)
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    cmd = ascii_lower(Str.trim(line))
    if cmd == "records" {
        { ..m, inspect: "records" }
    } else {
        update(m, 1, line)
    }
}

dispatch : Model, Str -> Model
dispatch = |m, cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    match verb {
        "help" => toggle_inspect(m, "help")
        "?" => toggle_inspect(m, "help")
        "clues" => toggle_inspect(m, "clues")
        "tablets" => toggle_inspect(m, "clues")
        "witness" => toggle_inspect(m, "clues")
        "notes" => toggle_inspect(m, "notes")
        "journal" => toggle_inspect(m, "notes")
        "graph" => toggle_inspect(m, "graph")
        "records" => toggle_inspect(m, "records")
        "status" => { ..m, inspect: "", notice: "Viewing Chapter ${m.active_chapter.to_str()}." }
        "look" => { ..m, inspect: "", notice: "Viewing Chapter ${m.active_chapter.to_str()}." }
        "l" => { ..m, inspect: "", notice: "Viewing Chapter ${m.active_chapter.to_str()}." }
        "chapter" => cmd_chapter({ ..m, inspect: "" }, arg1)
        "ch" => cmd_chapter({ ..m, inspect: "" }, arg1)
        "next" => cmd_next({ ..m, inspect: "" })
        "guess" => cmd_guess({ ..m, inspect: "" }, arg1, arg2)
        "assign" => cmd_guess({ ..m, inspect: "" }, arg1, arg2)
        "draft" => cmd_guess({ ..m, inspect: "" }, arg1, arg2)
        "g" => cmd_guess({ ..m, inspect: "" }, arg1, arg2)
        "clear" => cmd_clear({ ..m, inspect: "" }, arg1)
        "c" => cmd_clear({ ..m, inspect: "" }, arg1)
        "note" => cmd_note({ ..m, inspect: "" }, arg1, Str.join_with(List.drop_first(parts, 2), " "))
        "wave" => cmd_wave({ ..m, inspect: "" })
        "submit" => cmd_wave({ ..m, inspect: "" })
        "confirm" => cmd_wave({ ..m, inspect: "" })
        "verify" => cmd_wave({ ..m, inspect: "" })
        "undo" => cmd_undo({ ..m, inspect: "" })
        "u" => cmd_undo({ ..m, inspect: "" })
        "hint" => cmd_hint({ ..m, inspect: "" })
        "h" => cmd_hint({ ..m, inspect: "" })
        _ => { ..m, notice: "Unknown command '${sanitize_text(cmd)}'. Type 'help'." }
    }
}

toggle_inspect : Model, Str -> Model
toggle_inspect = |m, panel| { ..m, inspect: if m.inspect == panel { "" } else { panel } }

cmd_chapter : Model, Str -> Model
cmd_chapter = |m, arg| {
    match arg {
        "1" => { ..m, active_chapter: 1, notice: "Chapter 1: ${(ch1_spec(m.edition)).title}." }
        "2" => { ..m, active_chapter: 2, notice: "Chapter 2: ${(ch2_spec(m.edition)).title}." }
        "3" => { ..m, active_chapter: 3, notice: "Chapter 3: ${(ch3_spec(m.edition)).title}." }
        _ => { ..m, notice: "Usage: chapter <1|2|3>" }
    }
}

cmd_next : Model -> Model
cmd_next = |m| {
    next_ch = if m.active_chapter == 1 { 2 } else { 3 }
    spec = chapter_spec(m, next_ch)
    { ..m, active_chapter: next_ch, notice: "Chapter ${next_ch.to_str()}: ${spec.title} (${spec.dialect} dialect)." }
}

cmd_guess : Model, Str, Str -> Model
cmd_guess = |m, glyph_arg, meaning_arg| {
    spec = chapter_spec(m, m.active_chapter)
    match (parse_glyph_index(spec, glyph_arg), parse_meaning_index(spec, meaning_arg)) {
        (Ok(g_idx), Ok(m_idx)) => apply_guess(m, spec, g_idx, m_idx)
        (Err(_), _) => { ..m, notice: "Unknown glyph '${glyph_arg}'. Use 0..${(List.len(spec.glyphs) - 1).to_str()} or code." }
        (_, Err(_)) => { ..m, notice: "Unknown word '${meaning_arg}'. Words: ${Str.join_with(spec.meanings, ", ")}." }
    }
}

apply_guess : Model, ChapterSpec, U64, U8 -> Model
apply_guess = |m, spec, g_idx, m_idx| {
    g_code = match List.get(spec.glyphs, g_idx) {
        Ok(g) => g.code
        Err(_) => g_idx.to_str()
    }
    word = List.get(spec.meanings, m_idx.to_u64()) ?? m_idx.to_str()
    if m.active_chapter == 1 {
        match Ledger.assign(m.ch1_ledger, g_idx, m_idx) {
            Ok(next_ledger) => {
                {
                    ..m,
                    ch1_ledger: next_ledger,
                    undo_stack: push_undo(m),
                    notice: "Drafted [${g_code}] = ${word} (Ch 1). Draft all 4 and run 'wave'.",
                }
            }
            Err(Ledger.Failure.Finished) => { ..m, notice: "Chapter 1 is already confirmed and locked." }
            Err(Ledger.Failure.UsedMeaning) => { ..m, notice: "Word '${word}' is already assigned to another glyph." }
            Err(_) => { ..m, notice: "Cannot assign [${g_code}] = ${word} right now." }
        }
    } else {
        ch = if m.active_chapter == 2 { m.ch2 } else { m.ch3 }
        if ch.solved {
            { ..m, notice: "Chapter ${m.active_chapter.to_str()} is already confirmed and locked." }
        } else if (List.get(ch.confirmed, g_idx) ?? Bool.False) {
            { ..m, notice: "Glyph [${g_code}] is already confirmed and locked." }
        } else if is_meaning_used_elsewhere(ch.drafts, g_idx, m_idx) {
            { ..m, notice: "Word '${word}' is already assigned to another glyph." }
        } else {
            next_ch = { ..ch, drafts: set_u8(ch.drafts, g_idx, m_idx) }
            updated = if m.active_chapter == 2 { { ..m, ch2: next_ch } } else { { ..m, ch3: next_ch } }
            {
                ..updated,
                undo_stack: push_undo(m),
                notice: "Drafted [${g_code}] = ${word} (Ch ${m.active_chapter.to_str()}). Use 'wave' to verify.",
            }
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
        Err(_) => { ..m, notice: "Usage: clear <glyph> (0..${(List.len(spec.glyphs) - 1).to_str()} or code)." }
        Ok(g_idx) => {
            g_code = match List.get(spec.glyphs, g_idx) {
                Ok(g) => g.code
                Err(_) => g_idx.to_str()
            }
            if m.active_chapter == 1 {
                match Ledger.clear(m.ch1_ledger, g_idx) {
                    Ok(next_ledger) => {
                        {
                            ..m,
                            ch1_ledger: next_ledger,
                            undo_stack: push_undo(m),
                            notice: "Cleared draft for [${g_code}].",
                        }
                    }
                    Err(Ledger.Failure.Finished) => { ..m, notice: "Chapter 1 is already confirmed and locked." }
                    Err(_) => { ..m, notice: "Cannot clear [${g_code}]." }
                }
            } else {
                ch = if m.active_chapter == 2 { m.ch2 } else { m.ch3 }
                if ch.solved {
                    { ..m, notice: "Chapter ${m.active_chapter.to_str()} is already confirmed." }
                } else if (List.get(ch.confirmed, g_idx) ?? Bool.False) {
                    { ..m, notice: "Glyph [${g_code}] is confirmed and cannot be cleared." }
                } else {
                    next_ch = { ..ch, drafts: set_u8(ch.drafts, g_idx, unassigned_slot) }
                    updated = if m.active_chapter == 2 { { ..m, ch2: next_ch } } else { { ..m, ch3: next_ch } }
                    {
                        ..updated,
                        undo_stack: push_undo(m),
                        notice: "Cleared draft for [${g_code}].",
                    }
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
        { ..m, notice: "Usage: note <glyph> <observation>" }
    } else {
        match parse_glyph_index(spec, glyph_arg) {
            Err(_) => { ..m, notice: "Unknown glyph '${glyph_arg}'." }
            Ok(g_idx) => {
                g_code = match List.get(spec.glyphs, g_idx) {
                    Ok(g) => g.code
                    Err(_) => g_idx.to_str()
                }
                updated = match m.active_chapter {
                    1 => { ..m, ch1_notes: set_str(m.ch1_notes, g_idx, text) }
                    2 => { ..m, ch2: { ..m.ch2, notes: set_str(m.ch2.notes, g_idx, text) } }
                    _ => { ..m, ch3: { ..m.ch3, notes: set_str(m.ch3.notes, g_idx, text) } }
                }
                {
                    ..updated,
                    undo_stack: push_undo(m),
                    notice: "Noted on [${g_code}]: ${text}",
                }
            }
        }
    }
}

cmd_wave : Model -> Model
cmd_wave = |m| {
    if m.active_chapter == 1 {
        match Ledger.submit_for(m.edition, m.ch1_ledger) {
            Ok(solved_ledger) => {
                {
                    ..m,
                    ch1_ledger: solved_ledger,
                    waves_passed: m.waves_passed + 1,
                    events: append_event(m.events, "Confirmed Chapter 1 (${edition_title(m.edition)})."),
                    notice: "WAVE CONFIRMED! All 4 Ch 1 glyphs locked. Type 'next' for Chapter 2!",
                }
            }
            Err(Ledger.Failure.Finished) => { ..m, notice: "Chapter 1 is already confirmed! Type 'next' for Chapter 2." }
            Err(Ledger.Failure.Incomplete) => { ..m, notice: "Ch 1 wave needs all 4 glyphs drafted before verifying." }
            Err(Ledger.Failure.Wrong) => {
                {
                    ..m,
                    wrong_waves: m.wrong_waves + 1,
                    events: append_event(m.events, "Rejected wave on Chapter 1."),
                    notice: "Wave rejected! At least one Ch 1 hypothesis is wrong (no leak).",
                }
            }
            Err(_) => { ..m, notice: "Ch 1 ledger state invalid." }
        }
    } else {
        spec = chapter_spec(m, m.active_chapter)
        ch = if m.active_chapter == 2 { m.ch2 } else { m.ch3 }
        if ch.solved {
            { ..m, notice: "Chapter ${m.active_chapter.to_str()} is already confirmed!" }
        } else {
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
                { ..m, notice: "Draft at least ${needed.to_str()} unconfirmed glyphs for a confirmation wave." }
            } else {
                all_match = List.all(wave_indices, |i| {
                    (List.get(ch.drafts, i) ?? unassigned_slot) == (List.get(spec.solution, i) ?? 254)
                })
                if all_match {
                    next_confirmed = List.fold(wave_indices, ch.confirmed, |acc, i| set_bool(acc, i, Bool.True))
                    all_now = List.all(next_confirmed, |c| c)
                    next_ch = { ..ch, confirmed: next_confirmed, solved: all_now }
                    updated = if m.active_chapter == 2 { { ..m, ch2: next_ch } } else { { ..m, ch3: next_ch } }
                    win_tail = if is_all_solved(updated) {
                        " ALL CHAPTERS DECODED! You mastered the Ledger!"
                    } else if all_now {
                        " Chapter ${m.active_chapter.to_str()} complete! Type 'next' to continue."
                    } else {
                        " Remaining: ${(rem_len - wave_len).to_str()} glyph(s)."
                    }
                    ev_msg = if all_now {
                        "Confirmed Chapter ${m.active_chapter.to_str()} (${wave_len.to_str()} glyphs)."
                    } else {
                        "Wave confirmed ${wave_len.to_str()} glyphs in Ch ${m.active_chapter.to_str()}."
                    }
                    {
                        ..updated,
                        waves_passed: m.waves_passed + 1,
                        events: append_event(m.events, ev_msg),
                        notice: "WAVE CONFIRMED! Locked ${wave_len.to_str()} glyph(s).${win_tail}",
                    }
                } else {
                    {
                        ..m,
                        wrong_waves: m.wrong_waves + 1,
                        events: append_event(m.events, "Rejected ${wave_len.to_str()}-glyph wave in Ch ${m.active_chapter.to_str()}."),
                        notice: "Wave rejected! Revise your ${wave_len.to_str()} drafted glyph(s) (no leak).",
                    }
                }
            }
        }
    }
}

cmd_undo : Model -> Model
cmd_undo = |m| {
    match List.last(m.undo_stack) {
        Err(_) => { ..m, notice: "Nothing to undo." }
        Ok(frame) => {
            rest = List.take_first(m.undo_stack, List.len(m.undo_stack) - 1)
            next_ch1_ledger = if m.ch1_ledger.solved { m.ch1_ledger } else { frame.ch1_ledger }
            next_ch2_drafts = restore_unconfirmed(m.ch2.drafts, m.ch2.confirmed, frame.ch2_drafts)
            next_ch3_drafts = restore_unconfirmed(m.ch3.drafts, m.ch3.confirmed, frame.ch3_drafts)
            {
                ..m,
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

cmd_hint : Model -> Model
cmd_hint = |m| {
    spec = chapter_spec(m, m.active_chapter)
    target = find_hint_glyph(m, spec, 0)
    match target {
        Err(_) => { ..m, notice: "All glyphs in Chapter ${m.active_chapter.to_str()} are already right!" }
        Ok((g_idx, right_m)) => {
            g_code = match List.get(spec.glyphs, g_idx) {
                Ok(g) => g.code
                Err(_) => g_idx.to_str()
            }
            word = List.get(spec.meanings, right_m.to_u64()) ?? right_m.to_str()
            updated = if m.active_chapter == 1 {
                cleared = free_meaning_ch1(m.ch1_ledger, right_m, 0)
                assigned = Ledger.assign(cleared, g_idx, right_m) ?? cleared
                { ..m, ch1_ledger: assigned }
            } else {
                ch = if m.active_chapter == 2 { m.ch2 } else { m.ch3 }
                cleared_drafts = List.map_with_index(ch.drafts, |val, i| {
                    if i == g_idx { right_m }
                    else if val == right_m and !(List.get(ch.confirmed, i) ?? Bool.False) { unassigned_slot }
                    else { val }
                })
                next_ch = { ..ch, drafts: cleared_drafts }
                if m.active_chapter == 2 { { ..m, ch2: next_ch } } else { { ..m, ch3: next_ch } }
            }
            {
                ..updated,
                hints_used: m.hints_used + 1,
                events: append_event(m.events, "Hint used on Ch ${m.active_chapter.to_str()} [${g_code}] -> ${word}."),
                notice: "HINT (-40 pts): [${g_code}] means '${word}'. Run 'wave' to lock it in.",
            }
        }
    }
}

find_hint_glyph : Model, ChapterSpec, U64 -> Try((U64, U8), [None])
find_hint_glyph = |m, spec, idx| {
    match List.get(spec.solution, idx) {
        Err(_) => Err(None)
        Ok(right_m) => {
            conf = is_confirmed_at(m, m.active_chapter, idx)
            cur = draft_at(m, m.active_chapter, idx)
            if !conf and cur != right_m { Ok((idx, right_m)) }
            else { find_hint_glyph(m, spec, idx + 1) }
        }
    }
}

free_meaning_ch1 : Ledger.State, U8, U64 -> Ledger.State
free_meaning_ch1 = |st, meaning, idx| {
    if idx >= 4 { st }
    else {
        next = match List.get(st.guesses, idx) {
            Ok(v) => if v == meaning { Ledger.clear(st, idx) ?? st } else { st }
            Err(_) => st
        }
        free_meaning_ch1(next, meaning, idx + 1)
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

format_glyph_refs : ChapterSpec, List(U8) -> Str
format_glyph_refs = |spec, idxs| {
    parts = List.map(idxs, |i| {
        match List.get(spec.glyphs, i.to_u64()) {
            Ok(g) => "[${i.to_str()}:${g.code}]"
            Err(_) => "[${i.to_str()}]"
        }
    })
    Str.join_with(parts, " ")
}

view_header : Model -> List(Str)
view_header = |m| {
    spec = chapter_spec(m, m.active_chapter)
    solved_tag = if is_all_solved(m) { "ALL SOLVED" } else { "${chapters_solved(m).to_str()}/3 solved" }
    c1 = if m.ch1_ledger.solved { "OK" } else { ".." }
    c2 = if m.ch2.solved { "OK" } else { "${ch_confirmed_count(m.ch2).to_str()}/5" }
    c3 = if m.ch3.solved { "OK" } else { "${ch_confirmed_count(m.ch3).to_str()}/6" }
    [
        "=== LEXICON LEDGER ===  seed ${m.seed.to_str()} (${edition_slug(m.edition)}) | ${solved_tag}",
        "Ch ${spec.num.to_str()}/3: ${spec.title} | Score ${score_of(m).to_str()} | Glyphs ${total_confirmed_glyphs(m).to_str()}/15",
        "Chapters: [1:${c1}] [2:${c2}] [3:${c3}] | Waves +${m.waves_passed.to_str()}/-${m.wrong_waves.to_str()} | Hints ${m.hints_used.to_str()}",
    ]
}

view_main : Model -> Str
view_main = |m| {
    spec = chapter_spec(m, m.active_chapter)
    ch_num = m.active_chapter
    glyph_rows = List.map_with_index(spec.glyphs, |g, i| {
        slot = draft_at(m, ch_num, i)
        word = meaning_label(spec, ch_num, slot)
        badge = if is_confirmed_at(m, ch_num, i) { "[OK]" }
            else if is_unassigned(ch_num, slot) { "[  ]" }
            else { "[??]" }
        note = note_at(m, ch_num, i)
        note_tag = if note == "" { "" } else { "  # ${note}" }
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
    hint_line = ["Cmd: guess <g> <word> | clear <g> | note <g> <txt> | wave | undo | hint"]
    hint_line2 = ["View: clues | notes | chapter <1|2|3> | next | graph | records | help"]
    all_lines = List.concat(
        List.concat(view_header(m), List.concat(["--- GLYPH BOARD (${spec.dialect}) ---"], glyph_rows)),
        List.concat(vocab_line, List.concat(clue_preview, List.concat(footer, List.concat(notice_lines, List.concat(hint_line, hint_line2))))),
    )
    Str.join_with(all_lines, "\n")
}

view_clues : Model -> Str
view_clues = |m| {
    spec = chapter_spec(m, m.active_chapter)
    body = List.fold(spec.clues, [], |acc, cl| {
        refs = format_glyph_refs(spec, cl.glyphs)
        List.concat(acc, wrap_words("  [${cl.kind}] ${refs}: ", cl.text, max_line_width))
    })
    lines = List.concat(
        List.concat(view_header(m), ["--- ALL OBSERVATIONS (${spec.title}) ---"]),
        List.append(body, "Type 'clues' or 'look' to return to the glyph board."),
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
            text = if note == "" { "(no note yet)" } else { note }
            List.concat(acc, wrap_words("  ${i.to_str()}:${g.code} [${st} -> ${word}]: ", text, max_line_width))
        },
    )
    lines = List.concat(
        List.concat(view_header(m), ["--- HYPOTHESIS JOURNAL ---"]),
        List.append(rows, "Use 'note <g> <text>' to record clues. Type 'notes' to close."),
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
        List.append(t_lines, "Type 'graph' to close."),
    )
    Str.join_with(lines, "\n")
}

view_help : Model -> Str
view_help = |m| {
    lines = List.concat(
        view_header(m),
        [
            "--- COMMANDS ---",
            "  guess <g> <word>   Draft glyph meaning (alias: g, assign, draft)",
            "  clear <g>          Clear unconfirmed draft (alias: c)",
            "  note <g> <text>    Save hypothesis journal note for glyph",
            "  wave               Verify batch of hypotheses (alias: submit, confirm)",
            "  undo               Revert last draft/clear/note (alias: u)",
            "  hint               Reveal one glyph (-40 pts, alias: h)",
            "  clues              View all tablets & witness statements",
            "  notes              View hypothesis journal notes (alias: journal)",
            "  chapter <1|2|3>    Switch chapter (alias: ch, next)",
            "  seed <n>           Restart with deterministic seed n",
            "  graph | records    Toggle graph triples or JSON export",
            "  look | reset       Return to board or reset current seed",
            "--- CONFIRMATION WAVES ---",
            "  Ch 1 (4 glyphs): requires all 4 drafted (via id-lexicon-ledger).",
            "  Ch 2 (5) & Ch 3 (6): draft 3+ unconfirmed (or all remaining) & 'wave'.",
        ],
    )
    Str.join_with(lines, "\n")
}

view : Model -> Str
view = |m| {
    if m.inspect == "records" { records(m) }
    else if m.inspect == "help" { view_help(m) }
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
records = |m| {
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
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"undo_count\":${m.undo_count.to_str()}",
        "\"score\":${pts.to_str()}",
        "\"ledger_snapshot\":${json_quote(ledger_tok)}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Versioned Snapshot / Restore (LL1:<seed>:<count>:<tape>)
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| {
    count = List.len(m.command_log)
    tape = Str.join_with(m.command_log, ";")
    "LL1:${m.seed.to_str()}:${count.to_str()}:${tape}"
}

restore : Str -> Model
restore = |raw| {
    match Str.split_on(raw, ":") {
        ["LL1", seed_str, count_str, tape] => {
            match (parse_canonical_u64(seed_str), parse_canonical_u64(count_str)) {
                (Ok(seed), Ok(count)) => {
                    if seed >= max_seed or count > max_command_log {
                        init(0)
                    } else if count == 0 {
                        if tape == "" { init(seed) } else { init(0) }
                    } else {
                        cmds = Str.split_on(tape, ";")
                        if List.len(cmds) != count or List.any(cmds, |c| c == "") {
                            init(0)
                        } else {
                            replayed = List.fold(cmds, init(seed), |acc, cmd| update(acc, 1, cmd))
                            if snapshot(replayed) == raw { replayed } else { init(0) }
                        }
                    }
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
        chapters_solved(a) == chapters_solved(b) and
        total_confirmed_glyphs(a) == total_confirmed_glyphs(b) and
        score_of(a) == score_of(b) and
        a.wrong_waves == b.wrong_waves and
        a.hints_used == b.hints_used and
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
# Authored Expect Tests (34 tests)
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
        List.len(s0.command_log) == 0 and snapshot(s0) == "LL1:9:0:"
}

# 4. Invalid `seed` command keeps prior state intact with usage notice.
expect {
    s = update(init(4), 1, "seed abc")
    s.seed == 4 and Str.contains(s.notice, "Usage:")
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
        Str.contains(s1.notice, "locked")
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
    draft_at(s1, 2, 0) == 2 and draft_at(s2, 2, 0) == 2 and Str.contains(s1.notice, "locked")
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
    s = solve_ch3_observatory(solve_ch2_observatory(solve_ch1_observatory(init(3))))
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

# 26. Hint fills next unsolved glyph, increments hints_used, and frees conflicting draft.
expect {
    s = play(init(0), ["guess 1 water", "hint"])
    draft_at(s, 1, 0) == 2 and draft_at(s, 1, 1) == 4 and s.hints_used == 1 and
        Str.contains(s.notice, "water")
}

# 27. Hint can solve an entire Chapter 1 puzzle step-by-step and apply penalty accurately.
expect {
    s = play(init(0), ["hint", "hint", "hint", "hint", "wave"])
    s.ch1_ledger.solved and s.hints_used == 4 and score_of(s) == 240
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
        Str.starts_with(snapshot(s1), "LL1:42:") and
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
        layout(s, 80, 24) == view(s) and Str.contains(wants(s), "\"v\":1")
}
