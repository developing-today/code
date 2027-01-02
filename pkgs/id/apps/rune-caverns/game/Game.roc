import lib.RocNum
import roguelike.RunHistory
import roguelike.Progression
import graph.Graph
import lib.RocText
import json.JsonText
import kit.Tape
import primitives.Cohort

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

# Unlocks are mechanical, not cosmetic: each catalog item changes the
# run (starting kit, gold value, lantern, water, max HP). Heat is
# mechanical too: it shortens the lantern and widens foe vision.
has_unlock : Model, Str -> Bool
has_unlock = |m, id| Progression.is_unlocked(m.profile, Relic, id) or Progression.is_unlocked(m.profile, Perk, id) or Progression.is_unlocked(m.profile, Class, id)

max_hp_for : Progression.Profile, U64 -> U64
max_hp_for = |profile, level|
    vitality(level) + (if Progression.is_unlocked(profile, Class, "warden") { 3 } else { 0 })

max_hp : Model -> U64
max_hp = |m| max_hp_for(m.profile, m.difficulty)

start_tonics : Progression.Profile -> U64
start_tonics = |profile| if Progression.is_unlocked(profile, Relic, "iron-tonic") { 2 } else { 1 }

start_runes : Progression.Profile -> U64
start_runes = |profile| if Progression.is_unlocked(profile, Perk, "frost-sigil") { 2 } else { 1 }

lantern_limit : Model -> U64
lantern_limit = |m| {
    heat_cut = if m.heat >= 20 { 60 } else { 3 * m.heat }
    oil = if has_unlock(m, "lantern-oil") { 20 } else { 0 }
    120 - heat_cut + oil
}

gold_value : Model -> U64
gold_value = |m| if has_unlock(m, "gold-compass") { 30 } else { 25 }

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

# Foe posts rotate with the seed (seed 0 keeps the original posts, so
# legacy fixtures replay identically). Every post is a dry gallery cell
# clear of key/item/gold/stairs cells and their neighbours.
residents : U64, U64 -> List(Foe)
residents = |seed, depth| {
    posts =
        if seed % 4 == 1 { [67, 72, 99] }
        else if seed % 4 == 2 { [65, 71, 100] }
        else if seed % 4 == 3 { [69, 77, 99] }
        else { [66, 70, 94] }
    [
        { pos: List.get(posts, 0) ?? 66, hp: 1, ogre: Bool.False },
        { pos: List.get(posts, 1) ?? 70, hp: 2, ogre: Bool.True },
        { pos: List.get(posts, 2) ?? 94, hp: depth, ogre: depth == 2 },
    ]
}

init : U64 -> Model
init = |seed| {
    id = seed % 1000000
    {
        seed: id, difficulty: 2, depth: 1, tiles: generate(id, 1), pos: entry,
        hp: vitality(2), gold: 0, bounty: 0, key: Bool.False, foes: residents(id, 1),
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
        hp: max_hp_for(m.profile, difficulty), gold: 0, bounty: 0, key: Bool.False, foes: residents(seed, 1),
        tonics: start_tonics(m.profile), runes: start_runes(m.profile), freeze: 0, turns: 0,
        phase: "in_progress", notice: notice, path: "",
        ledger: m.ledger,
        profile: m.profile,
        heat: m.heat,
        inspect: "",
        last_cause: "",
    }
}

# Restart preserves the whole setup: seed, difficulty, Heat, ledger and
# profile. Abandoning a live run records it as a failed attempt (no
# shard reward), so reset/retry cannot dodge a loss or farm streaks;
# restarting a finished or unstarted run records nothing extra.
reset_run : Model -> Model
reset_run = |m| {
    base =
        if m.phase == "in_progress" and m.turns > 0 {
            finalize_run(m, "abandoned", Bool.False)
        } else {
            m
        }
    notice =
        if m.phase == "in_progress" and m.turns > 0 {
            "Run abandoned and recorded. Same seed on ${level_name(m.difficulty)}. Find k to open >."
        } else {
            "Same seed on ${level_name(m.difficulty)}. Find k to open >."
        }
    fresh_run(base, m.seed, m.difficulty, notice)
}

# After a finish: a new deterministic cave, keeping ledger/profile.
# A win escalates (one difficulty harder; on Hard, Heat +1 up to the
# unlocked cap instead of silently plateauing). A loss eases (one
# difficulty easier; on Easy, Heat -1), so `next` never punishes a
# struggling player — [retry] is the same-seed rematch. The seed step
# also mixes in the finished run's turns, so the next cave is not a
# memorisable constant, and has no fixed point modulo 1000000.
next_run : Model -> Model
next_run = |m| {
    seed = (m.seed * 31 + 17 + m.turns) % 1000000
    won = m.phase == "won"
    difficulty =
        if won and m.difficulty < 3 { m.difficulty + 1 }
        else if !won and m.difficulty > 1 { m.difficulty - 1 }
        else { m.difficulty }
    heat =
        if won and m.difficulty == 3 and m.heat < m.profile.max_ascension and m.heat < Progression.max_ascension_level {
            m.heat + 1
        } else if !won and m.difficulty == 1 and m.heat > 0 {
            m.heat - 1
        } else {
            m.heat
        }
    notice =
        if won and heat > m.heat {
            "New cave on Hard, Heat ${heat.to_str()} — escalated after the win. Find k to open >."
        } else if won {
            "New cave on ${level_name(difficulty)} — harder after the win. Find k to open >."
        } else if heat < m.heat {
            "New cave on Easy, Heat ${heat.to_str()} — eased after the loss. Find k to open >."
        } else {
            "New cave on ${level_name(difficulty)} — eased after the loss. Find k to open >."
        }
    { ..fresh_run(m, seed, difficulty, notice), heat: heat }
}

# Arrow, word and button aliases canonicalise to the single tape keys
# (w/a/s/d/x/z/f) before anything is recorded, so `path`, snapshots and
# replay are byte-identical however a move was entered. Bracketed button
# labels ([<], [Wait], ...) work whether or not the host strips the
# brackets, and [v] is always down. Bare "v" is left as-is: update reads
# it as the level key before the first turn and as down afterwards. The
# word "level" is its own token, never down, so asking for the level
# mid-run cannot walk the hero south. Verb phrases ("go left",
# "drink tonic") reduce to their object; other multi-word meta commands
# pass through lowercased and trimmed.
canonical : Str -> Str
canonical = |raw| {
    trimmed = RocText.lowercase(Str.trim(raw))
    parts = List.keep_if(Str.split_on(trimmed, " "), |p| p != "")
    verb = List.get(parts, 0) ?? ""
    key =
        if List.len(parts) == 2 and (verb == "go" or verb == "move" or verb == "walk" or verb == "step" or verb == "use" or verb == "drink") {
            List.get(parts, 1) ?? trimmed
        } else {
            trimmed
        }
    if key == "<" or key == "[<]" or key == "[left]" or key == "left" or key == "west" or key == "arrowleft" or key == "←" { "a" }
    else if key == ">" or key == "[>]" or key == "[right]" or key == "right" or key == "east" or key == "e" or key == "arrowright" or key == "→" { "d" }
    else if key == "^" or key == "[^]" or key == "[up]" or key == "up" or key == "north" or key == "n" or key == "arrowup" or key == "↑" { "w" }
    else if key == "[v]" or key == "[down]" or key == "down" or key == "south" or key == "arrowdown" or key == "↓" { "s" }
    else if key == "wait" or key == "[wait]" or key == "." { "x" }
    else if key == "tonic" or key == "[tonic]" or key == "heal" or key == "drink" { "z" }
    else if key == "frost" or key == "[frost]" or key == "freeze" { "f" }
    else if key == "[level]" or key == "level" or key == "difficulty" or key == "mode" { "level" }
    else if key == "help" or key == "hint" or key == "[hint]" or key == "guide" or key == "h" or key == "?" { "hint" }
    else if key == "next" or key == "[next]" or key == "continue" or key == "rematch" or key == "again" or key == "new" or key == "new game" { "next" }
    else if key == "[retry]" or key == "retry" or key == "replay" { "retry" }
    else if key == "reset" or key == "[reset]" or key == "restart" { "reset" }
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

distance : U64, U64 -> U64
distance = |a, b| RocNum.abs_diff(a % 13, b % 13) + RocNum.abs_diff(a / 13, b / 13)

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
        base_vision = if m.difficulty == 3 { 6 } else { m.difficulty + 1 }
        vision = base_vision + m.heat / 5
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
    notice = if down { "Foe down! +${gain.to_str()}" } else { "Foe wounded. Strike again!" }
    { ..m, foes: List.keep_if(foes, |f| f.hp > 0), bounty: m.bounty + gain, notice: notice }
}

descend : Model -> Model
descend = |m|
    if !m.key { m }
    else if m.depth == 2 {
        # Score as it will stand once update counts this turn, so the
        # win notice can quote the final total exactly.
        final_model = { ..m, phase: "won", turns: m.turns + 1 }
        { ..m, pos: stairs, phase: "won", notice: "You escaped both caves! Score ${score(final_model).to_str()}  Grade ${grade(final_model)}" }
    }
    else {
        {
            ..m, key: Bool.False, depth: 2, pos: entry, freeze: 0, tiles: generate(m.seed, 2),
            foes: residents(m.seed, 2), notice: "Deeper now. Find the second k.",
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
        if cell == "$" { { ..landed, gold: m.gold + 1, notice: "Found gold! +${gold_value(m).to_str()}" } }
        else if cell == "k" { { ..landed, key: Bool.True, notice: "Key found. Go to >." } }
        else if cell == "!" { { ..landed, tonics: m.tonics + 1, notice: "Tonic +1. Z restores 6 HP." } }
        else if cell == "*" { { ..landed, runes: m.runes + 1, notice: "Frost +1. F stops foes." } }
        else if cell == "~" and has_unlock(m, "spelunker") { { ..m, pos: pos, notice: "Spelunker boots — the water cannot bite." } }
        else if cell == "~" { { ..m, pos: pos, hp: m.hp - 1, last_cause: "water", notice: "Cold water! -1 HP" } }
        else {
            notice =
                if List.any(m.foes, |f| distance(f.pos, pos) <= 1) { "Foe beside you — bump it to strike!" }
                else if List.any(m.foes, |f| distance(f.pos, pos) <= 3) and m.key { "Something stirs nearby. Head to >." }
                else if List.any(m.foes, |f| distance(f.pos, pos) <= 3) { "Something stirs nearby. Find k, then >." }
                else if m.key { "Key in hand — head to >." }
                else { "Find k, then reach >." }
            { ..landed, notice: notice }
        }
    }
}

act : Model, Str -> Model
act = |m, key|
    if key == "a" or key == "s" or key == "d" or key == "w" { explore(m, target(m, key)) }
    else if key == "x" {
        if List.any(m.foes, |f| distance(f.pos, m.pos) <= 1) {
            { ..m, notice: "You wait — a foe is beside you!" }
        } else {
            { ..m, notice: "You wait. The lantern burns." }
        }
    }
    else if key == "f" and m.runes > 0 and m.freeze == 0 {
        { ..m, runes: m.runes - 1, freeze: 6, notice: "Foes frozen for 5 turns." }
    }
    else if key == "z" and m.tonics > 0 and m.hp < max_hp(m) {
        cap = max_hp(m)
        hp = if m.hp + 6 > cap { cap } else { m.hp + 6 }
        { ..m, tonics: m.tonics - 1, hp: hp, notice: "Tonic! +${(hp - m.hp).to_str()} HP" }
    } else { m }

# Known-but-invalid actions warn in the notice and change nothing else:
# no turn, no path entry, so snapshots stay byte-identical. Unknown keys
# (host ticks) stay silent no-ops.
warn : Model, Str -> Model
warn = |m, msg| { ..m, notice: "ERROR: ${msg}" }

invalid_warn : Model, Str -> Model
invalid_warn = |m, key|
    if key == "z" and m.tonics == 0 { warn(m, "No tonics left. Find ! to restock.") }
    else if key == "z" { warn(m, "HP already full — save the tonic.") }
    else if key == "f" and m.freeze > 0 { warn(m, "Foes are already frozen.") }
    else if key == "f" { warn(m, "No frost runes left. Find * to restock.") }
    else if key == "a" or key == "s" or key == "d" or key == "w" {
        if tile(m, target(m, key)) == ">" {
            warn(m, "Stairs locked — find k first.")
        } else {
            warn(m, "Wall — that way is blocked.")
        }
    }
    else { warn(m, "Unknown command '${key}' — use the Buttons row, or type hint / history.") }

loadout_tags : Model -> List(Str)
loadout_tags = |m| {
    base = if m.key { ["key"] } else { [] }
    with_items = List.concat(base, ["tonic:${m.tonics.to_str()}", "frost:${m.runes.to_str()}"])
    List.concat(with_items, m.profile.unlocked_relics)
}

# reward=False records an abandoned run without paying shards, so
# abandoning can never farm currency.
finalize_run : Model, Str, Bool -> Model
finalize_run = |m, cause, reward_paid| {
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
    earned = if reward_paid { Progression.earn_currency(m.profile, reward) } else { m.profile }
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
        # Only from a finished run; mid-run it warns instead of silently
        # doing nothing, so the [next] button can never abandon a live
        # cave — or look broken when pressed early.
        if m.phase == "in_progress" {
            Ok(warn(m, "Finish this cave first — [next] opens after a win (harder) or loss (easier). [reset] replays this seed."))
        } else {
            Ok(next_run(m))
        }
    } else if key == "hint" {
        Ok({ ..m, inspect: if m.inspect == "hint" { "" } else { "hint" } })
    } else if key == "history" or key == "[history]" {
        Ok({ ..m, inspect: if m.inspect == "history" { "" } else { "history" } })
    } else if key == "graph" or key == "[graph]" {
        Ok({ ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } })
    } else {
        parts = List.keep_if(Str.split_on(Str.trim(key), " "), |p| p != "")
        cmd = List.get(parts, 0) ?? ""
        if cmd == "heat" {
            if List.len(parts) != 2 {
                Ok(warn(m, "Usage: heat <0-20>, before the first turn."))
            } else if m.phase == "in_progress" and m.turns > 0 {
                Ok(warn(m, "Heat is locked mid-run — set it before the first turn."))
            } else {
                match U64.from_str(List.get(parts, 1) ?? "") {
                    Ok(lvl) =>
                        if lvl <= m.profile.max_ascension and lvl <= Progression.max_ascension_level {
                            Ok({ ..m, heat: lvl, notice: "Heat set to ${lvl.to_str()} — lantern ${lantern_limit({ ..m, heat: lvl }).to_str()} turns, foes see further." })
                        } else {
                            Ok(warn(m, "Heat ${lvl.to_str()} is locked — win to raise it (max ${m.profile.max_ascension.to_str()})."))
                        }
                    Err(_) => Ok(warn(m, "Usage: heat <0-20>, before the first turn."))
                }
            }
        } else if cmd == "unlock" {
            if m.phase == "in_progress" and m.turns > 0 {
                Ok(warn(m, "Unlocks are setup — buy before the first turn or after a finish, not mid-run."))
            } else if List.len(parts) != 3 {
                Ok(warn(m, "Usage: unlock <kind> <id>, e.g. unlock relic iron-tonic."))
            } else {
                kind_text = List.get(parts, 1) ?? ""
                id = List.get(parts, 2) ?? ""
                match catalog_unlock(kind_text, id) {
                    Ok(def) => match Progression.purchase_unlock(m.profile, def) {
                        Ok(next_profile) => Ok({ ..m, profile: next_profile, notice: "Unlocked ${kind_text} ${id}." })
                        Err(AlreadyUnlocked) => Ok({ ..m, notice: "NOTICE: Already unlocked ${id}." })
                        Err(InsufficientCurrency) => Ok(warn(m, "Need ${def.cost.to_str()} shards for ${id}."))
                        Err(EmptyUnlockId) => Ok(warn(m, "Unknown unlock — try unlock relic iron-tonic."))
                    }
                    Err(_) => Ok(warn(m, "Unknown unlock ${id} — history lists the catalog."))
                }
            }
        } else {
            Err(NotMeta)
        }
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    key = canonical(raw)
    # Restart preserves seed, difficulty, Heat, ledger and profile;
    # abandoning a live run is recorded (see reset_run).
    if key == "reset" { reset_run(m) }
    else {
        match try_meta_cmd(m, key) {
            Ok(meta_next) => meta_next
            Err(NotMeta) =>
                if m.phase != "in_progress" {
                    # Host ticks stay silent; known action keys explain
                    # the way on; anything else is loud junk. Every
                    # refusal changes only the notice.
                    if key == "tick" or key == "" {
                        m
                    } else if key == "a" or key == "s" or key == "d" or key == "w" or key == "x" or key == "z" or key == "f" or key == "v" or key == "level" {
                        warn(m, "Run over — [next] for a new cave, [retry]/[reset] to replay this seed.")
                    } else {
                        warn(m, "Unknown command '${key}' — use the Buttons row, or type hint / history.")
                    }
                }
                else if (key == "v" or key == "level") and m.turns == 0 {
                    level = m.difficulty % 3 + 1
                    { ..m, difficulty: level, hp: max_hp_for(m.profile, level), inspect: "", notice: "Find k to open >. Water costs 1 HP." }
                }
                else if key == "level" {
                    warn(m, "Level is locked once the run starts — V chooses before the first turn.")
                }
                else if key == "tick" or key == "" {
                    m
                }
                else {
                    # Past the first turn bare "v" is down; [v] already
                    # canonicalised to "s" and is down from the start.
                    step_key = if key == "v" { "s" } else { key }
                    step = act(m, step_key)
                    if step_key != "x" and step == m { invalid_warn(m, step_key) }
                    else {
                        advanced = { ..step, turns: m.turns + 1, path: "${m.path}${step_key}", inspect: "" }
                        next =
                            if advanced.phase == "won" or advanced.depth != m.depth or advanced.hp == 0 { advanced }
                            else { enemies(advanced) }
                        if next.phase == "won" { finalize_run(next, "", Bool.True) }
                        else if next.hp == 0 {
                            cause = if next.last_cause == "" { "foe" } else { next.last_cause }
                            finalize_run({ ..next, phase: "lost", notice: "You fell in the caves. Score ${score(next).to_str()}  Grade ${grade(next)}" }, cause, Bool.True)
                        }
                        else if next.turns >= lantern_limit(next) {
                            finalize_run({ ..next, phase: "lost", notice: "Your lantern went dark. Score ${score(next).to_str()}  Grade ${grade(next)}" }, "lantern_out", Bool.True)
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
    light_left = if lantern_limit(m) > m.turns { lantern_limit(m) - m.turns } else { 0 }
    escape = if m.phase == "won" { 200 + m.hp * 3 + light_left } else { 0 }
    m.gold * gold_value(m) + m.bounty + stairs_bonus + escape
}

grade : Model -> Str
grade = |m| {
    points = score(m)
    if points >= 550 { "S" }
    else if points >= 450 { "A" }
    else if points >= 350 { "B" }
    else if points >= 250 { "C" }
    else if points >= 120 { "D" }
    else { "F" }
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

# State-aware Buttons row: every label is a command exactly as typed
# (the host default-controls deck, text box and Quake terminal all
# drive the same words back through update/canonical). Only commands
# that do something right now are offered — no blocked directions, no
# [tonic] at full HP, no [next] mid-run, no [level] after turn one.
dir_button : Model, Str, Str -> List(Str)
dir_button = |m, key, label| {
    pos = target(m, key)
    cell = tile(m, pos)
    if occupied(m.foes, pos) or (cell != "#" and (cell != ">" or m.key)) {
        [label]
    } else {
        []
    }
}

buttons : Model -> Str
buttons = |m| {
    labels =
        if m.phase != "in_progress" {
            ["[next]", "[retry]", "[reset]", "[hint]", "[history]"]
        } else {
            dirs = List.concat(
                List.concat(dir_button(m, "a", "[left]"), dir_button(m, "w", "[up]")),
                List.concat(dir_button(m, "s", "[down]"), dir_button(m, "d", "[right]")),
            )
            tonic = if m.tonics > 0 and m.hp < max_hp(m) { ["[tonic]"] } else { [] }
            frost = if m.runes > 0 and m.freeze == 0 { ["[frost]"] } else { [] }
            level = if m.turns == 0 { ["[level]"] } else { [] }
            reset = if m.turns > 0 { ["[reset]"] } else { [] }
            List.concat(dirs, List.concat(["[wait]"], List.concat(tonic, List.concat(frost, List.concat(level, List.concat(["[hint]", "[history]"], reset))))))
        }
    with_graph = if m.inspect == "history" { List.append(labels, "[graph]") } else { labels }
    "Buttons: ${Str.join_with(with_graph, " ")}"
}

# One computed danger line, visible before the costly mistake and free
# of snapshot impact because it is derived, not stored.
danger : Model -> Str
danger = |m| {
    light = if lantern_limit(m) > m.turns { lantern_limit(m) - m.turns } else { 0 }
    lantern =
        if m.phase == "in_progress" and light <= 20 { " Lantern low: ${light.to_str()} turns left — hurry to >!" }
        else if m.phase == "in_progress" and light <= 40 { " Lantern fading: ${light.to_str()} turns left." }
        else { "" }
    base =
        if m.phase == "won" { "none — you escaped both caves." }
        else if m.phase != "in_progress" { "run over — [next] eases into a new cave, [retry] replays this seed." }
        else if m.freeze > 0 { "foes frozen (${m.freeze.to_str()} turns) — move freely." }
        else if List.any(m.foes, |f| f.ogre and distance(f.pos, m.pos) <= 1) { "ogre adjacent — it hits for 2; bump it to strike, freeze it, or move away." }
        else if List.any(m.foes, |f| distance(f.pos, m.pos) <= 1) { "foe adjacent — bump it to strike, or move away." }
        else if m.hp <= 4 and m.tonics > 0 { "HP low — [tonic] restores 6 HP." }
        else if m.hp <= 4 { "HP low and no tonics — find ! or avoid foes." }
        else if !m.key and distance(m.pos, stairs) == 1 { "stairs locked — need k before > will open." }
        else if List.any(m.foes, |f| distance(f.pos, m.pos) <= 3) { "something stirs within 3 steps — g hits 1, O hits 2 when adjacent." }
        else { "none in sight — g/O hit when adjacent, ~ water costs 1 HP." }
    "DANGER: ${base}${lantern}"
}

hint_text : Model -> Str
hint_text = |m| {
    light_left = if lantern_limit(m) > m.turns { lantern_limit(m) - m.turns } else { 0 }
    light = light_left.to_str()
    if m.phase == "won" {
        "Hint: [next] opens a new, harder cave. [retry]/[reset] replay this seed at ${level_name(m.difficulty)}. history shows ghosts and unlocks."
    } else if m.phase != "in_progress" {
        "Hint: [next] opens a new, easier cave. [retry]/[reset] replay this seed at ${level_name(m.difficulty)}. history shows ghosts and unlocks."
    } else if m.hp <= 4 and m.tonics > 0 {
        "Hint: HP is low — [tonic] restores 6 HP. Lantern: ${light} turns left."
    } else if m.key {
        "Hint: you have k — head to the > stairs to ${if m.depth == 1 { "descend" } else { "escape" }}. Lantern: ${light} turns left."
    } else if m.runes > 0 and List.any(m.foes, |f| distance(f.pos, m.pos) <= 3) {
        "Hint: foes are close — [frost] stops them for 5 turns, or bump g/O to strike. Still need k for >."
    } else {
        "Hint: find k, then reach > stairs. $ is +${gold_value(m).to_str()}, bump g/O to strike, ~ water costs 1 HP. Lantern: ${light} turns left."
    }
}

view : Model -> Str
view = |m| {
    if m.inspect == "history" {
        "${history_view(m)}\n${buttons(m)}"
    } else if m.inspect == "graph" {
        graph_jsonl(m)
    } else {
        heat_tag = if m.heat > 0 { "  Heat ${m.heat.to_str()}" } else { "" }
        title = "RUNE CAVERNS  ${m.depth.to_str()}/2  ${level_name(m.difficulty)}${heat_tag}"
        light = if lantern_limit(m) > m.turns { lantern_limit(m) - m.turns } else { 0 }
        stats = "HP ${m.hp.to_str()}/${max_hp(m).to_str()}  Light ${light.to_str()}"
        key = if m.key { "yes" } else { "no" }
        bag = "k ${key}  ! ${m.tonics.to_str()}  * ${m.runes.to_str()}  Ice ${m.freeze.to_str()}  $ ${m.gold.to_str()}  Foes ${List.len(m.foes).to_str()}"
        goal =
            if m.phase == "won" { "GOAL: escaped! [next] for a new, harder cave, [retry] to replay this seed." }
            else if m.phase != "in_progress" { "GOAL: [next] for a new, easier cave, or [retry] to replay this seed." }
            else if m.key { "GOAL: reach the > stairs${if m.depth == 1 { " to descend" } else { " to escape" }} before the lantern dies." }
            else { "GOAL: find k on floor ${m.depth.to_str()}, then reach the > stairs before the lantern dies." }
        grade_line =
            if m.phase == "in_progress" { "SCORE ${score(m).to_str()}  GRADE ${grade(m)} so far (escape pays 200 + 3/HP + light left)" }
            else { "SCORE ${score(m).to_str()}  GRADE ${grade(m)}" }
        board = Str.join_with(List.map([0, 1, 2, 3, 4, 5, 6, 7, 8], |y| row(m, y)), "\n")
        ghosts = RunHistory.ghosts_on_floor(m.ledger, m.depth)
        ghost_note = if List.is_empty(ghosts) { "" } else { "\nGhosts on floor: ${List.len(ghosts).to_str()} (history to inspect)" }
        hint =
            if m.inspect == "hint" { hint_text(m) }
            else if m.phase != "in_progress" { "${m.phase}  Score ${score(m).to_str()}  /  next, retry or reset  /  history  /  graph" }
            else if m.turns == 0 { "[level] first, then step/hit with the Buttons row (WASD/arrows/words also work)" }
            else { "Step/hit with the Buttons row (WASD/arrows/words also work). [reset] abandons and records the run." }
        "${title}\n${stats}\n${bag}\n${goal}\n${danger(m)}\n${grade_line}\n${board}\n${m.notice}${ghost_note}\n${hint}\n${buttons(m)}"
    }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    points = score(m).to_str()
    summary = "Rune Caverns ${m.phase}, floor ${m.depth.to_str()}, ${points} points"
    result = "{\"app_id\":\"rune-caverns\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${points},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    table = "\"humans\":1,\"seat\":1,\"cpu\":false,\"difficulty\":${m.difficulty.to_str()},\"p1\":${points}"
    ghosts_json = Str.join_with(List.map(RunHistory.ghosts_on_floor(m.ledger, m.depth), RunHistory.encode_ghost_json), ",")
    heat_json = match Progression.heat_modifiers(m.heat) {
        Ok(mods) => Progression.encode_heat_json(mods)
        Err(_) => "{}"
    }
    "{${table},\"score\":${points},\"grade\":${JsonText.quote(grade(m))},\"depth\":${m.depth.to_str()},\"turns\":${m.turns.to_str()},\"hp\":${m.hp.to_str()},\"gold\":${m.gold.to_str()},\"run_history\":${RunHistory.encode_ledger_json(m.ledger)},\"run_stats\":${RunHistory.encode_stats_json(RunHistory.compute_stats(m.ledger))},\"ghosts\":[${ghosts_json}],\"progression\":${Progression.encode_profile_json(m.profile)},\"heat\":${heat_json},\"graph_records\":${graph_plan_json(m)},\"app_result\":${result}}"
}

number : List(U8), U64, U64 -> U64
number = |bytes, start, len| match U64.from_str(RocText.text_of(List.sublist(bytes, { start: start, len: len }))) {
    Ok(n) => n
    Err(_) => 0
}

play : Model, Str -> Model
play = |start, tape| Tape.play(start, tape, |m, c| update(m, 1, c))

# Two-byte version, seven seed digits and one level digit, then the
# canonical path. Additive suffix, only when Heat needs it: "!" plus
# three Heat digits (100+heat). Heat-0 snapshots stay byte-identical
# legacy R1, and legacy snapshots restore unchanged. Unlocks are
# deliberately NOT encoded: bits anyone can append would be forgeable
# free unlocks, so a snapshot from an unlock-assisted run restores
# without the profile (and is rejected if the path needed the bonus).
# Restore replays the path under the encoded setup and accepts only an
# exact re-encode, so editing seed/level/Heat either replays a
# genuinely valid (for Heat, strictly harder) run or rejects to init(0).
snapshot : Model -> Str
snapshot = |m| {
    base = "R1${(1000000 + m.seed).to_str()}${m.difficulty.to_str()}${m.path}"
    if m.heat == 0 { base } else { "${base}!${(100 + m.heat).to_str()}" }
}

byte_is : List(U8), U64, U8 -> Bool
byte_is = |bytes, idx, val| match List.get(bytes, idx) {
    Ok(b) => b == val
    Err(_) => Bool.False
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    n = List.len(bytes)
    if n < 10 or n > 134 { init(0) }
    else {
        seed = number(bytes, 2, 7)
        level = number(bytes, 9, 1)
        suffixed = n >= 14 and byte_is(bytes, n - 4, 33)
        heat_code = if suffixed { number(bytes, n - 3, 3) } else { 100 }
        if level < 1 or level > 3 or heat_code < 100 or heat_code > 120 { init(0) }
        else {
            path_len = if suffixed { n - 14 } else { n - 10 }
            start = { ..init(seed), difficulty: level, hp: vitality(level), heat: heat_code - 100 }
            replay = play(start, RocText.text_of(List.sublist(bytes, { start: 10, len: path_len })))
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
expect {
    bumped = play(init(0), "dv")
    update(init(0), 1, "tick") == init(0) and bumped.turns == 1 and bumped.pos == 15 and
        bumped.path == "d" and Str.contains(bumped.notice, "Wall")
}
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
expect {
    after = play(escaped, "wasdxvzf")
    after.phase == "won" and after.turns == 32 and after.path == escaped.path and
        score(after) == 474 and Str.contains(after.notice, "[next]") and
        update(escaped, 1, "reset").turns == 0 and
        List.len(update(escaped, 1, "reset").ledger.attempts) == 1 and
        update(escaped, 1, "reset").profile.currency == 70
}
expect layout(escaped, 320, 640) == view(escaped) and Str.starts_with(wants(escaped), "{")
expect restore("${snapshot(escaped)}x") == init(0) and restore("garbage") == init(0)
expect restore("R110000010") == init(0) and restore("R110000012?") == init(0)
expect restore(snapshot(play(init(999999), "vvax"))) == play(init(999999), "vvax")
expect {
    dark = List.fold(List.repeat("x", 120), init(0), |m, key| update(m, 1, key))
    after = play(dark, "x")
    dark.phase == "lost" and dark.hp == 12 and List.len(Str.to_utf8(snapshot(dark))) == 130 and
        restore(snapshot(dark)) == dark and Str.contains(dark.notice, "Score 0") and
        after.phase == "lost" and after.turns == 120 and Str.contains(after.notice, "[next]")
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

# Reset/retry preserve seed/difficulty/Heat/ledger/profile; next
# escalates after a win and eases after a loss, only from a finish.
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
    early = update(init(0), 1, "next")
    nxt.phase == "in_progress" and nxt.seed == 49 and nxt.difficulty == 3 and nxt.hp == 9 and
        nxt.turns == 0 and nxt.path == "" and snapshot(nxt) == "R110000493" and
        List.len(nxt.ledger.attempts) == 1 and nxt.profile.currency == 70 and
        early.phase == "in_progress" and early.turns == 0 and early.path == "" and
        Str.contains(early.notice, "Finish this cave first") and
        update({ ..escaped, difficulty: 3 }, 1, "next").difficulty == 3 and
        after_loss.phase == "in_progress" and after_loss.seed == 137 and after_loss.difficulty == 1 and
        after_loss.hp == 15 and Str.contains(after_loss.notice, "eased after the loss")
}

# Live score, goal, lantern warning, declared buttons and contextual hint.
expect {
    start_view = view(init(0))
    hinted = update(init(0), 1, "hint")
    Str.contains(start_view, "Buttons: [right] [wait] [frost] [level] [hint] [history]") and
        Str.contains(start_view, "SCORE 0") and Str.contains(start_view, "GOAL: find k") and
        Str.contains(start_view, "DANGER:") and Str.contains(start_view, "GRADE F so far") and
        Str.contains(view(play(init(0), "dd")), "SCORE 25") and
        Str.contains(view({ ..init(0), key: Bool.True }), "GOAL: reach the > stairs") and
        Str.contains(view({ ..init(0), turns: 105 }), "Lantern low: 15 turns left") and
        Str.contains(view(escaped), "[next] for a new, harder cave") and
        Str.contains(view(escaped), "SCORE 474  GRADE A") and
        Str.contains(view(hinted), "Hint: find k") and update(hinted, 1, "hint") == init(0) and
        update(init(0), 1, "?") == hinted and
        Str.contains(view(update({ ..init(0), key: Bool.True }, 1, "hint")), "you have k") and
        Str.contains(view(update({ ..init(0), hp: 3 }, 1, "hint")), "[tonic] restores 6 HP")
}

# Bracketed button labels, verb phrases and rematch aliases canonicalise
# onto the same tape; [v] is down from the first press, and the word
# "level" never walks the hero south mid-run.
expect {
    labels = List.concat(
        List.concat(List.repeat("[>]", 10), List.repeat("[v]", 6)),
        List.concat(List.repeat("[<]", 10), List.repeat("[v]", 6)),
    )
    played = List.fold(labels, init(0), |m, c| update(m, 1, c))
    first_down = update(init(0), 1, "[v]")
    verbs = List.fold(["go right", "move east", "use frost"], init(0), |m, c| update(m, 1, c))
    level_mid = update(play(init(0), "d"), 1, "level")
    played == escaped and snapshot(played) == snapshot(escaped) and
        first_down.difficulty == 2 and first_down.turns == 0 and Str.contains(first_down.notice, "Wall") and
        verbs == play(init(0), "ddf") and update({ ..init(0), hp: 9 }, 1, "drink tonic").hp == 12 and
        level_mid.pos == 15 and level_mid.turns == 1 and level_mid.path == "d" and
        Str.contains(level_mid.notice, "Level is locked") and
        update(init(0), 1, "mode") == play(init(0), "v") and
        update(escaped, 1, "rematch") == update(escaped, 1, "next") and
        update(escaped, 1, "again") == update(escaped, 1, "next") and
        update(escaped, 1, "new game") == update(escaped, 1, "next") and
        update(escaped, 1, "replay") == update(escaped, 1, "retry")
}

# Invalid known actions warn and cost nothing: no turn, no path entry,
# snapshot byte-identical. Meta misuse warns instead of staying silent.
expect update(init(0), 1, "a").turns == 0
expect update(init(0), 1, "a").path == ""
expect snapshot(update(init(0), 1, "a")) == snapshot(init(0))
expect Str.contains(update(init(0), 1, "a").notice, "Wall")
expect update({ ..init(0), pos: 89 }, 1, "s").pos == 89
expect Str.contains(update({ ..init(0), pos: 89 }, 1, "s").notice, "Stairs locked")
expect Str.contains(update(init(0), 1, "z").notice, "HP already full")
expect Str.contains(update({ ..init(0), tonics: 0, hp: 5 }, 1, "z").notice, "No tonics left")
expect Str.contains(update({ ..init(0), runes: 0 }, 1, "f").notice, "No frost runes left")
expect update(play(init(0), "f"), 1, "f").turns == 1
expect Str.contains(update(play(init(0), "f"), 1, "f").notice, "already frozen")
expect Str.contains(update(init(0), 1, "heat 99").notice, "locked")
expect Str.contains(update(play(init(0), "d"), 1, "heat 0").notice, "locked mid-run")
expect Str.contains(update(init(0), 1, "unlock relic bogus").notice, "Unknown unlock")
expect Str.contains(update(init(0), 1, "unlock relic").notice, "Usage: unlock")

# State-derived DANGER line and contextual movement feedback.
expect {
    adjacent = { ..init(0), foes: [{ pos: 15, hp: 1, ogre: Bool.False }] }
    stepped = play({ ..init(0), foes: [{ pos: 16, hp: 1, ogre: Bool.False }] }, "d")
    Str.contains(view(init(0)), "Foes 3") and
        Str.contains(view({ ..init(0), hp: 3 }), "DANGER: HP low") and
        Str.contains(view({ ..init(0), hp: 3, tonics: 0 }), "no tonics") and
        Str.contains(view(adjacent), "foe adjacent") and
        Str.contains(view({ ..init(0), pos: 89 }), "DANGER: stairs locked") and
        Str.contains(view(play(init(0), "f")), "foes frozen") and
        Str.contains(play(init(0), "d").notice, "Find k") and
        Str.contains(play({ ..init(0), key: Bool.True }, "d").notice, "Key in hand") and
        Str.contains(stepped.notice, "Foe beside you") and stepped.hp == 11 and
        Str.contains(play(adjacent, "x").notice, "foe is beside you")
}

# Hard rematches escalate Heat up to the unlocked cap; the win notice
# quotes the exact final score.
expect {
    hard_next = update({ ..escaped, difficulty: 3 }, 1, "next")
    capped = update({ ..escaped, difficulty: 3, heat: 1 }, 1, "next")
    hard_next.difficulty == 3 and hard_next.heat == 1 and hard_next.seed == 49 and
        Str.contains(hard_next.notice, "Heat 1") and Str.contains(view(hard_next), "Heat 1") and
        capped.heat == 1 and Str.contains(escaped.notice, "Score 474") and Str.contains(escaped.notice, "Grade A")
}

# Second pass: button-only win and losses. Every label in the Buttons
# row is a command exactly as typed, bare or bracketed.
expect {
    labels = List.concat(
        List.concat(List.repeat("[right]", 10), List.repeat("[down]", 6)),
        List.concat(List.repeat("[left]", 10), List.repeat("[down]", 6)),
    )
    played = List.fold(labels, init(0), |m, c| update(m, 1, c))
    played == escaped and grade(played) == "A" and
        buttons(played) == "Buttons: [next] [retry] [reset] [hint] [history]" and
        update(escaped, 1, "next") == update(escaped, 1, "[next]") and
        update(init(0), 1, "right") == update(init(0), 1, "[right]")
}
expect {
    dark = List.fold(List.repeat("[wait]", 120), init(0), |m, c| update(m, 1, c))
    eased = update(dark, 1, "[next]")
    retried = update(dark, 1, "[retry]")
    dark.phase == "lost" and dark.turns == 120 and grade(dark) == "F" and
        Str.contains(dark.notice, "Grade F") and
        buttons(dark) == "Buttons: [next] [retry] [reset] [hint] [history]" and
        eased.difficulty == 1 and eased.hp == 15 and eased.seed == 137 and
        Str.contains(eased.notice, "eased after the loss") and
        retried.seed == 0 and retried.difficulty == 2 and List.len(retried.ledger.attempts) == 1
}
expect {
    ogre = { ..init(0), foes: [{ pos: 15, hp: 2, ogre: Bool.True }] }
    mauled = List.fold(List.repeat("[wait]", 6), ogre, |m, c| update(m, 1, c))
    mauled.phase == "lost" and mauled.hp == 0 and Str.contains(mauled.notice, "Grade")
}

# Buttons row is state-aware: only commands that work right now.
expect {
    start = buttons(init(0))
    mid = buttons(play(init(0), "d"))
    hurt = buttons({ ..init(0), hp: 5 })
    start == "Buttons: [right] [wait] [frost] [level] [hint] [history]" and
        !Str.contains(start, "[left]") and !Str.contains(start, "[tonic]") and
        !Str.contains(start, "[next]") and !Str.contains(start, "[reset]") and
        mid == "Buttons: [left] [right] [wait] [frost] [hint] [history] [reset]" and
        Str.contains(hurt, "[tonic]") and
        Str.contains(view(update(init(0), 1, "history")), "[graph]")
}

# Junk is loud and free: ERROR notice, zero gameplay state change,
# snapshot byte-identical. Host ticks and empty input stay silent.
expect {
    junk = List.map(["banana", "go banana", "123", "hint please", "next please"], |c| update(init(0), 1, c))
    List.all(junk, |m| Str.starts_with(m.notice, "ERROR: Unknown command") and
        m.turns == 0 and m.path == "" and m.pos == entry and m.hp == 12 and
        m.phase == "in_progress" and snapshot(m) == snapshot(init(0))) and
        update(init(0), 1, "tick") == init(0) and update(init(0), 1, "") == init(0) and
        Str.starts_with(update(escaped, 1, "banana").notice, "ERROR:") and
        snapshot(update(play(init(0), "dd"), 1, "banana")) == snapshot(play(init(0), "dd"))
}
expect Str.starts_with(update(init(0), 1, "a").notice, "ERROR:")
expect Str.starts_with(update(init(0), 1, "next").notice, "ERROR:")

# Abandoning a live run is recorded without shard pay; restarting a
# fresh or finished run records nothing extra. Setup is preserved.
expect {
    mid = play(init(0), "dd")
    abandoned = update(mid, 1, "reset")
    again = update(abandoned, 1, "reset")
    abandoned.turns == 0 and abandoned.gold == 0 and abandoned.seed == 0 and
        abandoned.difficulty == 2 and List.len(abandoned.ledger.attempts) == 1 and
        abandoned.profile.currency == 0 and Str.contains(abandoned.notice, "abandoned and recorded") and
        List.len(again.ledger.attempts) == 1 and
        List.len(update(mid, 1, "retry").ledger.attempts) == 1 and
        Str.starts_with(update(mid, 1, "unlock relic iron-tonic").notice, "ERROR:") and
        update(mid, 1, "unlock relic iron-tonic").profile.currency == 0
}

# Heat is mechanical and snapshot-carried; forged Heat beyond the cap
# rejects, legacy heat-0 snapshots carry no suffix.
expect {
    heated = { ..play(init(0), "d"), heat: 2 }
    lantern_limit(heated) == 114 and lantern_limit(init(0)) == 120 and
        Str.contains(snapshot(heated), "!102") and restore(snapshot(heated)) == heated and
        !Str.contains(snapshot(escaped), "!") and
        restore("${snapshot(escaped)}!199") == init(0) and
        update({ ..escaped, difficulty: 1, heat: 2, phase: "lost" }, 1, "next").heat == 1
}

# Unlocks change the run, not just the catalog listing.
expect {
    base = update(escaped, 1, "retry")
    iron = update(update(base, 1, "unlock relic iron-tonic"), 1, "reset")
    warden = update(update(base, 1, "unlock class warden"), 1, "reset")
    oil = update(base, 1, "unlock perk lantern-oil")
    compass = update(base, 1, "unlock relic gold-compass")
    spelunker = update(update(base, 1, "unlock class spelunker"), 1, "reset")
    iron.tonics == 2 and warden.hp == 15 and max_hp(warden) == 15 and
        lantern_limit(oil) == 140 and score({ ..compass, gold: 1 }) == 30 and
        explore({ ..spelunker, tiles: List.repeat("~", 117) }, 15).hp == spelunker.hp
}

# Seed rotates foe posts; grade bands are exact.
expect occupied(init(1).foes, 67) and occupied(init(2).foes, 65) and init(1).foes != init(0).foes
expect grade(init(0)) == "F" and grade(escaped) == "A" and grade({ ..escaped, gold: 6 }) == "S"

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}
