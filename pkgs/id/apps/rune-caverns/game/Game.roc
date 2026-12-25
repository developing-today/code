import roguelike.RunHistory
import roguelike.Progression
import graph.Graph
import lib.RocText
import json.JsonText
import kit.Tape

# Two-floor dungeon. A deterministic seed chooses gates, wells, key rooms
# and orientation. All commands consume one lantern turn except invalid
# moves, setup and reset. No real-time clock or host randomness is needed.
Foe : { pos : U64, hp : U64, ogre : Bool }
Model : {
    seed : U64, difficulty : U64, depth : U64, tiles : List(Str), pos : U64,
    hp : U64, gold : U64, bounty : U64, key : Bool, foes : List(Foe),
    tonics : U64, runes : U64, freeze : U64, turns : U64,
    phase : Str, notice : Str, path : Str,
    ledger : RunHistory.Ledger,
    profile : Progression.Profile,
    heat : U64,
    inspect : Str,
    last_cause : Str,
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
}

entry : U64
entry = 14

stairs : U64
stairs = 102

vitality : U64 -> U64
vitality = |level| 18 - 3 * level

# Cells 1..11 x 1..7 have an unbroken outer wall. Odd rows form long
# galleries. Every pair of galleries has a guaranteed dry crossing.
gate : U64, U64, U64 -> U64
gate = |seed, depth, y| {
    if seed == 0 { 11 }
    else { 1 + 2 * (((seed * 48271 + 7919 * y + depth * 4421) % 65521) % 6) }
}

key_room : U64, U64 -> U64
key_room = |seed, depth| {
    room = (seed * depth + seed / 7) % 4
    if room == 0 { 24 } else if room == 1 { 44 } else if room == 2 { 68 } else { 98 }
}

terrain : U64, U64, U64 -> Str
terrain = |seed, depth, pos| {
    x = pos % 13
    y = pos / 13
    if y == 0 or y == 8 or x == 0 or x == 12 { "#" }
    else if pos == stairs { ">" }
    else if pos == key_room(seed, depth) { "k" }
    else if pos == 40 { "!" }
    else if pos == 74 { "*" }
    else if pos == 16 or pos == 48 or pos == 92 or pos == 96 { "$" }
    else if y % 2 == 1 or x == gate(seed, depth, y) { "." }
    else if x % 2 == 0 { "#" }
    else {
        pick = ((seed * 97 + pos * 71 + depth * 59) * 48271 % 65521) % 7
        if pick < 2 { "." } else if pick < 4 { "~" } else { "#" }
    }
}

generate : U64, U64 -> List(Str)
generate = |seed, depth| List.map_with_index(List.repeat("", 117), |_v, i| terrain(seed, depth, i))

residents : U64 -> List(Foe)
residents = |depth| [
    { pos: 66, hp: 1, ogre: Bool.False },
    { pos: 70, hp: 2, ogre: Bool.True },
    { pos: 94, hp: depth, ogre: depth == 2 },
]

init : U64 -> Model
init = |seed| {
    id = seed % 1000000
    {
        seed: id, difficulty: 2, depth: 1, tiles: generate(id, 1), pos: entry,
        hp: vitality(2), gold: 0, bounty: 0, key: Bool.False, foes: residents(1),
        tonics: 1, runes: 1, freeze: 0, turns: 0,
        phase: "in_progress", notice: "Find k to open >. Water costs 1 HP.", path: "",
        ledger: RunHistory.empty,
        profile: Progression.empty_profile,
        heat: 0,
        inspect: "",
        last_cause: "",
    }
}

level_name : U64 -> Str
level_name = |difficulty| if difficulty == 1 { "Easy" } else if difficulty == 2 { "Normal" } else { "Hard" }

# Fresh run keeping meta state (ledger, profile, heat). Difficulty is an
# explicit parameter so reset/retry preserve it instead of dropping to
# Normal, and `next` can raise it.
fresh_run : Model, U64, U64, Str -> Model
fresh_run = |m, seed, difficulty, notice| {
    {
        seed: seed, difficulty: difficulty, depth: 1, tiles: generate(seed, 1), pos: entry,
        hp: vitality(difficulty), gold: 0, bounty: 0, key: Bool.False, foes: residents(1),
        tonics: 1, runes: 1, freeze: 0, turns: 0,
        phase: "in_progress", notice: notice, path: "",
        ledger: m.ledger,
        profile: m.profile,
        heat: m.heat,
        inspect: "",
        last_cause: "",
    }
}

reset_run : Model -> Model
reset_run = |m| fresh_run(m, m.seed, m.difficulty, "Find k to open >. Water costs 1 HP.")

# After a win or loss: a new deterministic cave one difficulty harder
# (Hard stays Hard), keeping ledger/profile/heat. The seed step has no
# fixed point modulo 1000000, so the cave always changes.
next_run : Model -> Model
next_run = |m| {
    seed = (m.seed * 31 + 17) % 1000000
    difficulty = if m.difficulty < 3 { m.difficulty + 1 } else { 3 }
    fresh_run(m, seed, difficulty, "New cave on ${level_name(difficulty)}. Find k to open >.")
}

# Arrow, word and button aliases canonicalise to the single tape keys
# (w/a/s/d/x/z/f/v) before anything is recorded, so `path`, snapshots and
# replay are byte-identical however a move was entered. "v" is left as-is:
# update reads it as the level key before the first turn and as down
# (the [v] button) afterwards. Multi-word meta commands pass through
# lowercased and trimmed.
canonical : Str -> Str
canonical = |raw| {
    key = RocText.lowercase(Str.trim(raw))
    if key == "<" or key == "left" or key == "west" or key == "arrowleft" or key == "←" { "a" }
    else if key == ">" or key == "right" or key == "east" or key == "e" or key == "arrowright" or key == "→" { "d" }
    else if key == "^" or key == "up" or key == "north" or key == "n" or key == "arrowup" or key == "↑" { "w" }
    else if key == "down" or key == "south" or key == "arrowdown" or key == "↓" { "s" }
    else if key == "wait" or key == "." { "x" }
    else if key == "tonic" or key == "heal" or key == "drink" { "z" }
    else if key == "frost" or key == "freeze" { "f" }
    else if key == "level" or key == "difficulty" { "v" }
    else if key == "help" or key == "?" { "hint" }
    else if key == "continue" { "next" }
    else if key == "restart" { "reset" }
    else { key }
}

tile : Model, U64 -> Str
tile = |m, pos| match List.get(m.tiles, pos) {
    Ok(cell) => cell
    Err(_) => "#"
}

# Reflect display and input together. Enemies and inventory stay in
# logical map coordinates, and the second floor reverses the first.
mirrored : Model -> Bool
mirrored = |m| (m.seed + m.depth) % 2 == 0

display_index : Model, U64 -> U64
display_index = |m, pos| if mirrored(m) { pos / 13 * 13 + 12 - pos % 13 } else { pos }

target : Model, Str -> U64
target = |m, key|
    if key == "w" { m.pos - 13 }
    else if key == "s" { m.pos + 13 }
    else if (key == "a" and !mirrored(m)) or (key == "d" and mirrored(m)) { m.pos - 1 }
    else { m.pos + 1 }

occupied : List(Foe), U64 -> Bool
occupied = |foes, pos| List.any(foes, |f| f.pos == pos)

delta : U64, U64 -> U64
delta = |a, b| if a > b { a - b } else { b - a }

distance : U64, U64 -> U64
distance = |a, b| delta(a % 13, b % 13) + delta(a / 13, b / 13)

# Simultaneous patrols. Reject both original positions and new reservations,
# so two enemies can never share a cell or move through one another.
pursue : Model, List(Foe), Foe -> U64
pursue = |m, moved, f| {
    options = [f.pos - 13, f.pos + 13, f.pos - 1, f.pos + 1]
    List.fold(options, f.pos, |best, pos| {
        cell = tile(m, pos)
        if distance(pos, m.pos) >= distance(best, m.pos) { best }
        else if cell == "#" or cell == ">" or (cell == "~" and f.ogre) { best }
        else if occupied(m.foes, pos) or occupied(moved, pos) { best }
        else { pos }
    })
}

enemies : Model -> Model
enemies = |m|
    if m.freeze > 0 { { ..m, freeze: m.freeze - 1 } }
    else if m.difficulty == 1 and m.turns % 2 == 1 { m }
    else {
        vision = if m.difficulty == 3 { 6 } else { m.difficulty + 1 }
        batch = List.fold(m.foes, { moved: [], harm: 0, ogre_hit: Bool.False }, |acc, f| {
            d = distance(f.pos, m.pos)
            harm = if d != 1 { 0 } else if f.ogre { 2 } else { 1 }
            ogre_hit = acc.ogre_hit or (d == 1 and f.ogre)
            pos = if d > vision or d <= 1 { f.pos } else { pursue(m, acc.moved, f) }
            { moved: List.append(acc.moved, { ..f, pos: pos }), harm: acc.harm + harm, ogre_hit: ogre_hit }
        })
        hp = if batch.harm >= m.hp { 0 } else { m.hp - batch.harm }
        last_cause = if batch.harm == 0 { m.last_cause } else if batch.ogre_hit { "ogre" } else { "gremlin" }
        notice = if batch.harm == 0 { m.notice } else { "${m.notice} -${batch.harm.to_str()} HP" }
        { ..m, foes: batch.moved, hp: hp, notice: notice, last_cause: last_cause }
    }

strike : Model, U64 -> Model
strike = |m, pos| {
    foes = List.map(m.foes, |f| if f.pos == pos { { ..f, hp: f.hp - 1 } } else { f })
    ogre = List.any(foes, |f| f.pos == pos and f.ogre)
    down = List.any(foes, |f| f.hp == 0)
    gain = if !down { 0 } else if ogre { 30 } else { 15 }
    notice = if down { "Foe down! +${gain.to_str()}" } else { "Ogre wounded. Strike again!" }
    { ..m, foes: List.keep_if(foes, |f| f.hp > 0), bounty: m.bounty + gain, notice: notice }
}

descend : Model -> Model
descend = |m|
    if !m.key { m }
    else if m.depth == 2 { { ..m, pos: stairs, phase: "won", notice: "You escaped both caves!" } }
    else {
        {
            ..m, key: Bool.False, depth: 2, pos: entry, freeze: 0, tiles: generate(m.seed, 2),
            foes: residents(2), notice: "Deeper now. Find the second k.",
        }
    }

explore : Model, U64 -> Model
explore = |m, pos| {
    cell = tile(m, pos)
    if cell == "#" { m }
    else if occupied(m.foes, pos) { strike(m, pos) }
    else if cell == ">" { descend(m) }
    else {
        tiles = match List.set(m.tiles, pos, ".") {
            Ok(changed) => changed
            Err(_) => m.tiles
        }
        landed = { ..m, tiles: tiles, pos: pos }
        if cell == "$" { { ..landed, gold: m.gold + 1, notice: "Found gold! +25" } }
        else if cell == "k" { { ..landed, key: Bool.True, notice: "Key found. Go to >." } }
        else if cell == "!" { { ..landed, tonics: m.tonics + 1, notice: "Tonic +1. Z restores 6 HP." } }
        else if cell == "*" { { ..landed, runes: m.runes + 1, notice: "Frost +1. F stops foes." } }
        else if cell == "~" { { ..m, pos: pos, hp: m.hp - 1, last_cause: "water", notice: "Cold water! -1 HP" } }
        else { { ..landed, notice: "Bump g or O to strike." } }
    }
}

act : Model, Str -> Model
act = |m, key|
    if key == "a" or key == "s" or key == "d" or key == "w" { explore(m, target(m, key)) }
    else if key == "x" { { ..m, notice: "Waiting." } }
    else if key == "f" and m.runes > 0 and m.freeze == 0 {
        { ..m, runes: m.runes - 1, freeze: 6, notice: "Foes frozen for 5 turns." }
    }
    else if key == "z" and m.tonics > 0 and m.hp < vitality(m.difficulty) {
        cap = vitality(m.difficulty)
        hp = if m.hp + 6 > cap { cap } else { m.hp + 6 }
        { ..m, tonics: m.tonics - 1, hp: hp, notice: "Tonic! +${(hp - m.hp).to_str()} HP" }
    } else { m }

loadout_tags : Model -> List(Str)
loadout_tags = |m| {
    base = if m.key { ["key"] } else { [] }
    with_items = List.concat(base, ["tonic:${m.tonics.to_str()}", "frost:${m.runes.to_str()}"])
    List.concat(with_items, m.profile.unlocked_relics)
}

finalize_run : Model, Str -> Model
finalize_run = |m, cause| {
    outcome : RunHistory.Outcome
    outcome = if m.phase == "won" { Cleared } else { Failed }
    recorded = RunHistory.record(m.ledger, {
        player_id: "p1",
        seed: m.seed,
        depth_reached: m.depth,
        score: score(m),
        duration_ticks: m.turns,
        death_cause: cause,
        death_position: { floor: m.depth, x: U64.to_i64_wrap(m.pos % 13), y: U64.to_i64_wrap(m.pos / 13) },
        loadout: loadout_tags(m),
        outcome: outcome,
    })
    reward = match Progression.compute_meta_reward(m.depth, m.heat, m.phase == "won") {
        Ok(r) => r
        Err(_) => 0
    }
    earned = Progression.earn_currency(m.profile, reward)
    profile = if m.phase == "won" { Progression.advance_ascension(earned, m.heat) } else { earned }
    { ..m, ledger: recorded.ledger, profile: profile, last_cause: cause }
}

catalog_unlock : Str, Str -> Try(Progression.UnlockDef, [UnknownUnlock])
catalog_unlock = |kind_text, id| {
    if kind_text == "relic" and id == "iron-tonic" { Ok({ id: id, kind: Relic, cost: 20 }) }
    else if kind_text == "relic" and id == "gold-compass" { Ok({ id: id, kind: Relic, cost: 35 }) }
    else if kind_text == "perk" and id == "frost-sigil" { Ok({ id: id, kind: Perk, cost: 30 }) }
    else if kind_text == "perk" and id == "lantern-oil" { Ok({ id: id, kind: Perk, cost: 25 }) }
    else if kind_text == "class" and id == "spelunker" { Ok({ id: id, kind: Class, cost: 40 }) }
    else if kind_text == "class" and id == "warden" { Ok({ id: id, kind: Class, cost: 60 }) }
    else { Err(UnknownUnlock) }
}

try_meta_cmd : Model, Str -> Try(Model, [NotMeta])
try_meta_cmd = |m, key| {
    if key == "retry" {
        Ok(reset_run(m))
    } else if key == "next" {
        # Only from a finished run; mid-run it is a no-op so the [Next]
        # button can never abandon a live cave.
        if m.phase == "in_progress" { Ok(m) } else { Ok(next_run(m)) }
    } else if key == "hint" {
        Ok({ ..m, inspect: if m.inspect == "hint" { "" } else { "hint" } })
    } else if key == "history" {
        Ok({ ..m, inspect: if m.inspect == "history" { "" } else { "history" } })
    } else if key == "graph" {
        Ok({ ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } })
    } else {
        parts = List.keep_if(Str.split_on(Str.trim(key), " "), |p| p != "")
        cmd = List.get(parts, 0) ?? ""
        if cmd == "heat" and List.len(parts) == 2 and (m.phase != "in_progress" or m.turns == 0) {
            match U64.from_str(List.get(parts, 1) ?? "") {
                Ok(lvl) =>
                    if lvl <= m.profile.max_ascension and lvl <= Progression.max_ascension_level {
                        Ok({ ..m, heat: lvl, notice: "Heat set to ${lvl.to_str()}." })
                    } else {
                        Ok(m)
                    }
                Err(_) => Ok(m)
            }
        } else if cmd == "unlock" and List.len(parts) == 3 {
            kind_text = List.get(parts, 1) ?? ""
            id = List.get(parts, 2) ?? ""
            match catalog_unlock(kind_text, id) {
                Ok(def) => match Progression.purchase_unlock(m.profile, def) {
                    Ok(next_profile) => Ok({ ..m, profile: next_profile, notice: "Unlocked ${kind_text} ${id}." })
                    Err(AlreadyUnlocked) => Ok({ ..m, notice: "Already unlocked ${id}." })
                    Err(InsufficientCurrency) => Ok({ ..m, notice: "Need ${def.cost.to_str()} shards for ${id}." })
                    Err(EmptyUnlockId) => Ok(m)
                }
                Err(_) => Ok(m)
            }
        } else {
            Err(NotMeta)
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canonical(raw)
    # Clean reset of the same seed, but at the difficulty the player
    # chose, not silently back at Normal.
    if key == "reset" { { ..init(m.seed), difficulty: m.difficulty, hp: vitality(m.difficulty) } }
    else {
        match try_meta_cmd(m, key) {
            Ok(meta_next) => meta_next
            Err(NotMeta) =>
                if m.phase != "in_progress" { m }
                else if key == "v" and m.turns == 0 {
                    level = m.difficulty % 3 + 1
                    { ..m, difficulty: level, hp: vitality(level), inspect: "" }
                }
                else {
                    # Past the first turn "v" is the [v] down button.
                    step_key = if key == "v" { "s" } else { key }
                    step = act(m, step_key)
                    if step_key != "x" and step == m { m }
                    else {
                        advanced = { ..step, turns: m.turns + 1, path: "${m.path}${step_key}", inspect: "" }
                        next =
                            if advanced.phase == "won" or advanced.depth != m.depth or advanced.hp == 0 { advanced }
                            else { enemies(advanced) }
                        if next.phase == "won" { finalize_run(next, "") }
                        else if next.hp == 0 {
                            cause = if next.last_cause == "" { "foe" } else { next.last_cause }
                            finalize_run({ ..next, phase: "lost", notice: "You fell in the caves." }, cause)
                        }
                        else if next.turns == 120 {
                            finalize_run({ ..next, phase: "lost", notice: "Your lantern went dark." }, "lantern_out")
                        }
                        else { next }
                    }
                }
        }
    }
}

score : Model -> U64
score = |m| {
    stairs_bonus = if m.depth == 2 { 100 } else { 0 }
    escape = if m.phase == "won" { 200 + m.hp * 3 + 120 - m.turns } else { 0 }
    m.gold * 25 + m.bounty + stairs_bonus + escape
}

glyph : Model, U64 -> Str
glyph = |m, screen| {
    pos = display_index(m, screen)
    if m.pos == pos { "@" }
    else if List.any(m.foes, |f| f.pos == pos and f.ogre) { "O" }
    else if occupied(m.foes, pos) { "g" }
    else { tile(m, pos) }
}

row : Model, U64 -> Str
row = |m, y| {
    cells = List.map_with_index(List.repeat("", 13), |_v, x| glyph(m, y * 13 + x))
    Str.join_with(cells, "")
}

history_view : Model -> Str
history_view = |m| {
    stats = RunHistory.compute_stats(m.ledger)
    ghosts = RunHistory.ghosts_on_floor(m.ledger, m.depth)
    ghost_lines =
        if List.is_empty(ghosts) {
            ["Ghosts on floor ${m.depth.to_str()}: none"]
        } else {
            List.map(ghosts, |g| "  ghost #${g.attempt.to_str()} at (${I64.to_str(g.x)},${I64.to_str(g.y)}) cause=${g.death_cause}")
        }
    classes = if List.is_empty(m.profile.unlocked_classes) { "none" } else { Str.join_with(m.profile.unlocked_classes, ",") }
    relics = if List.is_empty(m.profile.unlocked_relics) { "none" } else { Str.join_with(m.profile.unlocked_relics, ",") }
    perks = if List.is_empty(m.profile.unlocked_perks) { "none" } else { Str.join_with(m.profile.unlocked_perks, ",") }
    nemesis = if stats.top_nemesis == "" { "none" } else { "${stats.top_nemesis} (${stats.top_nemesis_count.to_str()})" }
    header = [
        "RUNE CAVERNS HISTORY  runs=${stats.total_runs.to_str()} W=${stats.wins.to_str()} L=${stats.losses.to_str()} streak=${stats.current_streak.to_str()}/${stats.best_streak.to_str()}",
        "Best=${stats.best_score.to_str()}  Deepest=${stats.deepest_floor.to_str()}/2  WinRate=${stats.win_rate_bps.to_str()}bps  Nemesis=${nemesis}",
        "Shards=${m.profile.currency.to_str()} (earned ${m.profile.total_earned.to_str()})  Heat=${m.heat.to_str()}/${m.profile.max_ascension.to_str()}",
        "Unlocks  classes=[${classes}]  relics=[${relics}]  perks=[${perks}]",
        "Catalog: unlock relic iron-tonic (20) | perk frost-sigil (30) | class spelunker (40)",
    ]
    Str.join_with(List.concat(header, List.concat(ghost_lines, ["Commands: history | graph | retry | heat <0-20> | unlock <kind> <id>"])), "\n")
}

graph_ops : Model -> List(Graph.Operation)
graph_ops = |m| {
    profile_doc = Document("rune-caverns:profile:p1", Progression.encode_profile_json(m.profile))
    base_ops = [
        profile_doc,
        TextProperty("$0", "schema", "id.roguelike.profile/v1"),
        TextProperty("$0", "app_id", "rune-caverns"),
        IntProperty("$0", "currency", U64.to_i64_wrap(m.profile.currency)),
        IntProperty("$0", "max_ascension", U64.to_i64_wrap(m.profile.max_ascension)),
    ]
    attempt_ops = List.fold(m.ledger.attempts, base_ops, |acc, run| {
        idx = List.len(acc)
        ref = "$${idx.to_str()}"
        label = "id.roguelike.attempt/v1:rune-caverns:${run.attempt.to_str()}"
        outcome_op = TextProperty(ref, "outcome", RunHistory.outcome_label(run.outcome))
        link_op = Link(ref, "recorded_by", "$0", "run", Bool.False)
        List.concat(acc, [
            Document(label, RunHistory.encode_attempt_json(run)),
            outcome_op,
            link_op,
        ])
    })
    ghosts = RunHistory.ghosts_on_floor(m.ledger, m.depth)
    List.fold(ghosts, attempt_ops, |acc, marker| {
        idx = List.len(acc)
        ref = "$${idx.to_str()}"
        label = "id.roguelike.ghost/v1:rune-caverns:${marker.floor.to_str()}:${marker.attempt.to_str()}"
        List.concat(acc, [
            Document(label, RunHistory.encode_ghost_json(marker)),
            Link(ref, "ghost_on_floor", "$0", marker.death_cause, Bool.False),
        ])
    })
}

graph_plan_json : Model -> Str
graph_plan_json = |m| match Graph.plan(graph_ops(m)) {
    Ok(json) => json
    Err(_) => "{\"operations\":[]}"
}

graph_jsonl : Model -> Str
graph_jsonl = |m| {
    attempt_lines = RunHistory.encode_ledger_graph_lines("rune-caverns", m.ledger)
    ghost_lines = List.map(RunHistory.ghosts_on_floor(m.ledger, m.depth), |g| RunHistory.encode_ghost_graph_line("rune-caverns", g))
    all_lines = if attempt_lines == "" {
        ghost_lines
    } else {
        List.concat([attempt_lines], ghost_lines)
    }
    if List.is_empty(all_lines) {
        graph_plan_json(m)
    } else {
        Str.join_with(all_lines, "\n")
    }
}

# Declared buttons: the host default-controls deck, text box and Quake
# terminal drive these labels back through update, where canonical()
# maps them onto the tape keys.
buttons : Str
buttons = "[<][^][v][>] [Wait] [Tonic] [Frost] [Next] [Reset] [Hint]"

hint_text : Model -> Str
hint_text = |m| {
    light = (120 - m.turns).to_str()
    if m.phase != "in_progress" {
        "Hint: [Next] opens a new, harder cave. [Reset] replays this seed at ${level_name(m.difficulty)}. history shows ghosts and unlocks."
    } else if m.hp <= 4 and m.tonics > 0 {
        "Hint: HP is low — [Tonic] (Z) restores 6 HP. Lantern: ${light} turns left."
    } else if m.key {
        "Hint: you have k — head to the > stairs to ${if m.depth == 1 { "descend" } else { "escape" }}. Lantern: ${light} turns left."
    } else if m.runes > 0 and List.any(m.foes, |f| distance(f.pos, m.pos) <= 3) {
        "Hint: foes are close — [Frost] (F) stops them for 5 turns, or bump g/O to strike. Still need k for >."
    } else {
        "Hint: find k, then reach > stairs. $ is +25, bump g/O to strike, ~ water costs 1 HP. Lantern: ${light} turns left."
    }
}

view : Model -> Str
view = |m| {
    if m.inspect == "history" {
        "${history_view(m)}\n${buttons}"
    } else if m.inspect == "graph" {
        graph_jsonl(m)
    } else {
        title = "RUNE CAVERNS  ${m.depth.to_str()}/2  ${level_name(m.difficulty)}"
        light = 120 - m.turns
        stats = "HP ${m.hp.to_str()}/${vitality(m.difficulty).to_str()}  Light ${light.to_str()}  Score ${score(m).to_str()}"
        key = if m.key { "yes" } else { "no" }
        bag = "k ${key}  ! ${m.tonics.to_str()}  * ${m.runes.to_str()}  Ice ${m.freeze.to_str()}  $ ${m.gold.to_str()}"
        goal =
            if m.phase == "won" { "Goal: escaped! [Next] for a new, harder cave." }
            else if m.phase != "in_progress" { "Goal: [Next] for a new, harder cave, or [Reset] to replay this seed." }
            else if m.key { "Goal: reach the > stairs${if m.depth == 1 { " to descend" } else { " to escape" }}." }
            else { "Goal: find k, then reach the > stairs." }
        lantern =
            if m.phase == "in_progress" and light <= 20 { "\nLantern low: ${light.to_str()} turns left — hurry to >!" }
            else if m.phase == "in_progress" and light <= 40 { "\nLantern fading: ${light.to_str()} turns left." }
            else { "" }
        board = Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |y| row(m, y)), "\n")
        ghosts = RunHistory.ghosts_on_floor(m.ledger, m.depth)
        ghost_note = if List.is_empty(ghosts) { "" } else { "\nGhosts on floor: ${List.len(ghosts).to_str()} (history to inspect)" }
        hint =
            if m.inspect == "hint" { hint_text(m) }
            else if m.phase != "in_progress" { "${m.phase}  Score ${score(m).to_str()}  /  next, retry or reset  /  history  /  graph" }
            else if m.turns == 0 { "V level first (then [v] is down)   WASD/arrows/words step or hit\nX/Wait   Z/Tonic heal   F/Frost freeze   hint   history   graph" }
            else { "WASD/arrows/words step/hit   X/Wait\nZ/Tonic heal   F/Frost freeze   hint   history   graph" }
        "${title}\n${stats}\n${bag}\n${goal}${lantern}\n${board}\n${m.notice}${ghost_note}\n${hint}\n${buttons}"
    }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

records : Model -> Str
records = |m| {
    points = score(m).to_str()
    summary = "Rune Caverns ${m.phase}, floor ${m.depth.to_str()}, ${points} points"
    result = "{\"app_id\":\"rune-caverns\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    table = "\"humans\":1,\"seat\":1,\"cpu\":false,\"difficulty\":${m.difficulty.to_str()},\"p1\":${points}"
    ghosts_json = Str.join_with(List.map(RunHistory.ghosts_on_floor(m.ledger, m.depth), RunHistory.encode_ghost_json), ",")
    heat_json = match Progression.heat_modifiers(m.heat) {
        Ok(mods) => Progression.encode_heat_json(mods)
        Err(_) => "{}"
    }
    "{${table},\"score\":${points},\"depth\":${m.depth.to_str()},\"turns\":${m.turns.to_str()},\"hp\":${m.hp.to_str()},\"gold\":${m.gold.to_str()},\"run_history\":${RunHistory.encode_ledger_json(m.ledger)},\"run_stats\":${RunHistory.encode_stats_json(RunHistory.compute_stats(m.ledger))},\"ghosts\":[${ghosts_json}],\"progression\":${Progression.encode_profile_json(m.profile)},\"heat\":${heat_json},\"graph_records\":${graph_plan_json(m)},\"app_result\":${result}}"
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, c| update(m, 1, c))

# Two-byte version, seven seed digits and one level digit. Invalid inputs
# and events past the finish cannot become part of the canonical replay.
snapshot : Model -> Str
snapshot = |m| "R1${(1000000 + m.seed).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 10 or n > 130 { init(0) }
    else {
        seed = number(bytes, 2, 7)
        level = number(bytes, 9, 1)
        if level < 1 or level > 3 { init(0) }
        else {
            start = { ..init(seed), difficulty: level, hp: vitality(level) }
            replay = play(start, RocText.text_of(List.drop_first(bytes, 10)))
            if snapshot(replay) == s { replay } else { init(0) }
        }
    }
}

# Oracles: every gallery has a dry link, walls enclose the map, the key,
# stairs and entry are reachable on the same network of odd-row passages.
expect List.all([0, 1, 13, 71, 999999], |seed| List.all([1, 2], |depth| {
    key = key_room(seed, depth)
    terrain(seed, depth, key) == "k" and terrain(seed, depth, stairs) == ">" and
        terrain(seed, depth, entry) == "." and List.all([2, 4, 6], |y| {
            x = gate(seed, depth, y)
            x >= 1 and x <= 11 and terrain(seed, depth, y * 13 + x) == "."
        })
}))
expect generate(3, 1) != generate(4, 1) and tile(init(0), 500) == "#"
expect row(init(0), 0) == "#############" and row(init(0), 1) == "#@.$.......k#"
expect glyph(init(0), 66) == "g" and glyph(init(0), 70) == "O"
expect List.all([0, 14, 88, 102, 116], |i| display_index(init(1), display_index(init(1), i)) == i)
expect play(init(0), "awz?vvv") == init(0) and play(init(0), "vf").hp == 9
expect update(init(0), 1, "tick") == init(0) and play(init(0), "dv") == play(init(0), "d")
expect {
    gold = play(init(0), "ddad")
    with_key = play(gold, "dddddddd")
    gold.gold == 1 and score(gold) == 25 and with_key.key and tile(with_key, 24) == "." and
        explore(init(0), stairs) == init(0) and restore(snapshot(with_key)) == with_key
}

# Inventory caps, healing and frost timing.
expect {
    start = init(7)
    stash = explore(explore(start, 40), 74)
    hurt = { ..stash, hp: 9 }
    healed = play(hurt, "z")
    frozen = play(healed, "ff")
    stash.tonics == 2 and stash.runes == 2 and healed.hp == 12 and healed.tonics == 1 and
        frozen.freeze == 5 and frozen.runes == 1 and play(frozen, "xxxxx").freeze == 0
}
expect {
    water = { ..init(0), tiles: List.repeat("~", 117), hp: 1 }
    drowned = play(water, "d")
    drowned.hp == 0 and drowned.phase == "lost" and tile(drowned, 15) == "~"
}

# Enemy reach, reservation, damage and scoring.
expect {
    ogre = { pos: 15, hp: 2, ogre: Bool.True }
    start = { ..init(0), foes: [ogre] }
    hurt = play(start, "d")
    cleared = play(hurt, "d")
    hurt.hp == 10 and hurt.pos == entry and cleared.foes == [] and score(cleared) == 30 and
        play(start, "fdd").hp == 12 and play({ ..start, hp: 2 }, "x").phase == "lost"
}
expect {
    foe = { pos: 16, hp: 1, ogre: Bool.False }
    start = { ..init(0), foes: [foe] }
    next = enemies(start)
    distance(entry, 16) == 2 and occupied(next.foes, 15) and !occupied(next.foes, entry) and
        pursue(start, [{ ..foe, pos: 15 }], foe) == 16 and strike(next, 15).bounty == 15
}
expect {
    near = { ..init(0), foes: [{ pos: 18, hp: 1, ogre: Bool.False }] }
    enemies(near) == near and occupied(enemies({ ..near, difficulty: 3 }).foes, 17) and
        play({ ..near, difficulty: 1, pos: 17 }, "x").hp == near.hp
}

# End-to-end fixture, exact score, lantern timeout and canonical save.
lower = play(init(0), "ddddddddddssssss")
escaped = play(lower, "aaaaaaaaaassssss")
expect lower.depth == 2 and !lower.key and mirrored(lower) and lower.turns == 16 and lower.pos == entry
expect restore(snapshot(lower)) == lower and restore(snapshot(escaped)) == escaped
expect escaped.phase == "won" and escaped.turns == 32 and score(escaped) == 474 and escaped.gold == 2
expect Str.contains(records(escaped), "\"p1\":474") and Str.contains(records(escaped), "\"outcome\":\"won\"")
expect play(escaped, "wasdxvzf") == escaped and update(escaped, 1, "reset") == init(0)
expect layout(escaped, 320, 640) == view(escaped) and Str.contains(wants(escaped), "subscribe")
expect restore("${snapshot(escaped)}x") == init(0) and restore("garbage") == init(0)
expect restore("R110000010") == init(0) and restore("R110000012?") == init(0)
expect restore(snapshot(play(init(999999), "vvax"))) == play(init(999999), "vvax")
expect {
    dark = List.fold(List.repeat("x", 120), init(0), |m, key| update(m, 1, key))
    dark.phase == "lost" and dark.hp == 12 and List.len(Str.to_utf8(snapshot(dark))) == 130 and
        restore(snapshot(dark)) == dark and play(dark, "x") == dark
}

# Roguelike run history, death ghosts, meta-progression unlocks, and ID-graph export.
expect {
    win1 = escaped
    after_retry = update(win1, 1, "retry")
    unlocked = update(after_retry, 1, "unlock relic iron-tonic")
    heat_up = update(unlocked, 1, "heat 1")
    stats = RunHistory.compute_stats(win1.ledger)
    stats.total_runs == 1 and stats.wins == 1 and stats.best_score == 474 and
        win1.profile.max_ascension == 1 and win1.profile.currency == 70 and
        after_retry.phase == "in_progress" and after_retry.turns == 0 and
        List.len(after_retry.ledger.attempts) == 1 and
        Progression.is_unlocked(unlocked.profile, Relic, "iron-tonic") and
        unlocked.profile.currency == 50 and
        heat_up.heat == 1 and
        Str.contains(view(update(unlocked, 1, "history")), "iron-tonic")
}
expect {
    water = { ..init(0), tiles: List.repeat("~", 117), hp: 1 }
    drowned = play(water, "d")
    retried = update(drowned, 1, "retry")
    ghosts = RunHistory.ghosts_on_floor(retried.ledger, 1)
    gview = view(update(drowned, 1, "graph"))
    rec = records(drowned)
    List.len(ghosts) == 1 and
        (List.first(ghosts) ?? { attempt: 0, player_id: "", seed: 0, floor: 0, x: 0, y: 0, death_cause: "", outcome: Failed }).death_cause == "water" and
        Str.contains(view(retried), "Ghosts on floor: 1") and
        Str.contains(gview, "id.roguelike.attempt/v1:rune-caverns:1") and
        Str.contains(gview, "id.roguelike.ghost/v1:rune-caverns:1:1") and
        Str.contains(rec, "\"run_history\":") and
        Str.contains(rec, "\"graph_records\":") and
        Str.contains(rec, "\"progression\":") and
        Str.contains(rec, "\"ghosts\":[")
}
expect JsonText.quote("a\"b\\c\nd") == "\"a\\\"b\\\\c\\nd\""

# Arcade aliases: words and declared buttons play the whole game to the
# same win, canonicalised onto the identical tape/path/snapshot.
expect {
    words = List.concat(
        List.concat(List.repeat("right", 10), List.repeat("down", 6)),
        List.concat(List.repeat("left", 10), List.repeat("down", 6)),
    )
    played = List.fold(words, init(0), |m, c| update(m, 1, c))
    played == escaped and played.path == escaped.path and snapshot(played) == snapshot(escaped)
}
expect {
    labels = List.concat(
        List.concat(List.repeat(">", 10), List.repeat("v", 6)),
        List.concat(List.repeat("<", 10), List.repeat("v", 6)),
    )
    played = List.fold(labels, init(0), |m, c| update(m, 1, c))
    played == escaped and restore(snapshot(played)) == played
}
expect {
    alias = List.fold(["Right", "east", ">", "WAIT", "Frost"], init(0), |m, c| update(m, 1, c))
    alias == play(init(0), "dddxf") and alias.path == "dddxf" and restore(snapshot(alias)) == alias and
        update({ ..init(0), hp: 9 }, 1, "Tonic").hp == 12 and
        update(init(0), 1, "level") == play(init(0), "v")
}
expect {
    start = { ..init(0), pos: 24, turns: 1, path: "d" }
    update(start, 1, "v") == update(start, 1, "s") and update(start, 1, "v").path == "ds" and
        play(init(0), "v").difficulty == 3
}

# Reset/retry keep the chosen difficulty; next opens a new harder cave
# only from a finished run, keeping ledger and profile.
expect {
    hard = play(init(0), "v")
    reset = update(hard, 1, "reset")
    retried = update({ ..escaped, difficulty: 3 }, 1, "retry")
    reset.difficulty == 3 and reset.hp == 9 and reset.turns == 0 and reset.seed == 0 and
        List.len(reset.ledger.attempts) == 0 and update(hard, 1, "restart") == reset and
        retried.difficulty == 3 and retried.hp == 9 and List.len(retried.ledger.attempts) == 1
}
expect {
    nxt = update(escaped, 1, "next")
    dark = List.fold(List.repeat("x", 120), init(0), |m, key| update(m, 1, key))
    after_loss = update(dark, 1, "Next")
    nxt.phase == "in_progress" and nxt.seed == 17 and nxt.difficulty == 3 and nxt.hp == 9 and
        nxt.turns == 0 and nxt.path == "" and snapshot(nxt) == "R110000173" and
        List.len(nxt.ledger.attempts) == 1 and nxt.profile.currency == 70 and
        update(init(0), 1, "next") == init(0) and
        update({ ..escaped, difficulty: 3 }, 1, "next").difficulty == 3 and
        after_loss.phase == "in_progress" and after_loss.seed == 17 and after_loss.difficulty == 3
}

# Live score, goal, lantern warning, declared buttons and contextual hint.
expect {
    start_view = view(init(0))
    hinted = update(init(0), 1, "hint")
    Str.contains(start_view, "[<][^][v][>] [Wait] [Tonic] [Frost] [Next] [Reset]") and
        Str.contains(start_view, "Score 0") and Str.contains(start_view, "Goal: find k") and
        Str.contains(view(play(init(0), "dd")), "Score 25") and
        Str.contains(view({ ..init(0), key: Bool.True }), "Goal: reach the > stairs") and
        Str.contains(view({ ..init(0), turns: 105 }), "Lantern low: 15 turns left") and
        Str.contains(view(escaped), "[Next] for a new, harder cave") and
        Str.contains(view(hinted), "Hint: find k") and update(hinted, 1, "hint") == init(0) and
        update(init(0), 1, "?") == hinted and
        Str.contains(view(update({ ..init(0), key: Bool.True }, 1, "hint")), "you have k") and
        Str.contains(view(update({ ..init(0), hp: 3 }, 1, "hint")), "[Tonic] (Z) restores 6 HP")
}

