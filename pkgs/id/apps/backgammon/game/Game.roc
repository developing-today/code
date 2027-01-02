import lib.RocJson
import rng.Rng
import lib.RocText
import lib.RocList
import primitives.Cohort

# A two-player game of Backgammon with seeded dice.
#
# X moves its fifteen checkers from point 24 down towards point 1 and bears
# them off past point 1; O moves the other way, from point 1 up to 24 and
# off past 24. Each turn starts with a roll of two dice, and each die moves
# one checker that many points; doubles give four moves. A checker cannot
# land on a point held by two or more of the other side's checkers, and
# landing on a lone one (a blot) hits it to the bar. A side with a checker
# on the bar has to bring it back in first: X enters on points 25 minus the
# die, O on the point of the die. Once all of a side's checkers are in its
# home board (points 1-6 for X, 19-24 for O) it may bear off with the exact
# die, or with a higher die when no checker sits further from home. When
# no move is left the turn passes on its own, and the first side to bear
# off all fifteen wins: a gammon if the other side has borne off none, a
# backgammon if it also still has a checker on the bar or in the winner's
# home board. The dice come from a xorshift generator seeded by the host,
# so a game replays the same rolls on every peer. There is no doubling cube,
# and a player is not made to use both dice when only one can be.
#
# Inputs: "roll", a move written as from/to ("24/18", "bar/22", "3/off"),
# clicks (on [roll]; on a point or the bar to pick a checker, then on a
# point or "off" to move it there), "cpu", and "reset". "cpu" toggles a
# solo mode in which the CPU plays O: whenever O is to move it rolls and
# plays its whole turn inside that same update (greedily and
# deterministically: bear off first, then hit a blot, then make a point,
# then move the furthest checker), so at rest it is always X to move or
# the game is over. Toggling cpu on during O's turn hands that turn to
# the CPU at once; "reset" keeps the cpu setting for the rematch.
#
# Arcade-quarter pass: "hint" names the greedy best move (or "roll")
# without playing it, "undo" takes back to the start of the current
# turn (the checkpoint taken when the turn was rolled, so the same dice
# come up again; against the CPU it takes back the whole round), and
# "next"/"rematch" after a win starts the next game of the match with
# a fresh seed drawn from the generator, keeping the match points
# (single 1, gammon 2, backgammon 3) and the cpu setting; "reset"
# starts a fresh match and clears the points (fresh seed, below).
# Illegal or mistimed inputs no longer vanish silently: they set a
# notice line saying what was wrong, leaving the board untouched. The
# view also carries a GOAL/leader line (pip counts, who leads, match
# points, first to 5 wins the match, and a DANGER flag for each side
# within three checkers of bearing off) and, at a win, a grade for the
# winner. Row 6 keeps the click buttons [roll] [cpu] [reset] [hint]
# [undo] [next], and the last line declares the state-aware deck row,
# e.g. Buttons: [roll] [hint] [auto] [cpu] [reset] [help] before a roll, the
# legal moves while moving, and [next] [rematch] after a win; every
# label works exactly as typed. Typed commands are case-insensitive
# and ignore spaces around a move's slash ("BAR / 22"); extra words
# ("reset junk") are rejected with a notice, never acted on. "help"
# lists the commands. Hints are limited to three per game and undo
# never refunds them; a finished game cannot be undone. "reset" asks
# for confirmation (type it twice) before clearing the match; any
# other input cancels. After a match win (5+ points) "next" starts a
# fresh match instead of carrying the points over.
#
# Second arcade pass: "auto" plays the side to move's whole turn
# greedily, sharing the three-per-game hint budget, and undo is capped
# at three per game so seeing the dice (or the CPU reply) cannot be
# peeked at for free forever. Hint/auto and undo debt and the CPU tier
# survive "reset" and snapshot restore, and "reset" draws a fresh seed
# from the generator instead of replaying the original dice sequence.
# The CPU has tiers 0 (first legal move), 1 (greedy, the starting
# tier) and 2 (greedy plus prime/safety judgement): in cpu mode an X
# win escalates the tier and an O win eases it, capped at both ends.
# Junk input is an ERROR notice with zero gameplay change, the winner
# grade runs S/A/B/C/D/E/F, and a restored cpu-mode O-to-move state
# offers no hint/auto/roll deck buttons to peek or play O with.

Model : {
    seed : U64,
    rng : U64,
    x : List(U64),
    o : List(U64),
    x_bar : U64,
    o_bar : U64,
    x_off : U64,
    o_off : U64,
    turn : Str,
    phase : Str,
    dice : List(U64),
    winner : Str,
    blocked : Str,
    selected : U64,
    cpu : Bool,
    x_points : U64,
    o_points : U64,
    notice : U64,
    undo_to : Str,
    hints : U64,
    cpu_tier : U64,
    undos : U64,
    difficulty : Str,
}

## One move: `src` is a point (1-24) or 25 for the bar; `dst` is a point or
## 0 for bearing off.
Move : { src : U64, dst : U64 }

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

## The bar, as a move's `from`.
bar_code : U64
bar_code = 25

## Bearing off, as a move's `to`.
off_code : U64
off_code = 0

## No such point.
none_code : U64
none_code = 99

points_asc : List(U64)
points_asc = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24]

points_desc : List(U64)
points_desc = [24, 23, 22, 21, 20, 19, 18, 17, 16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1]

faces : List(U64)
faces = [1, 2, 3, 4, 5, 6]

## X starts with two on 24, five on 13, three on 8 and five on 6; O mirrors
## it on 1, 12, 17 and 19. Index 0 is unused.
start_x : List(U64)
start_x = [0, 0, 0, 0, 0, 0, 5, 0, 3, 0, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]

start_o : List(U64)
start_o = [0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0, 0, 3, 0, 5, 0, 0, 0, 0, 0]

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    { seed: seed, rng: rng, x: start_x, o: start_o, x_bar: 0, o_bar: 0, x_off: 0, o_off: 0, turn: "X", phase: "roll", dice: [], winner: "", blocked: "", selected: 0, cpu: Bool.False, x_points: 0, o_points: 0, notice: 0, undo_to: "", hints: 0, cpu_tier: 1, undos: 0, difficulty: "normal" }
}

## Wrapper: after a board-changing action that starts a turn (a roll,
## or the first move from a restored mid-turn state with no checkpoint
## yet), remember the pre-action state as the undo checkpoint. Hint,
## invalid inputs, selection clicks, cpu toggles, reset and next never
## move the checkpoint.
update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |model, pid, ev| {
    after = update_inner(model, pid, ev)
    trimmed = canonical_input(ev)
    typed_plain = trimmed != "cpu" and trimmed != "reset" and trimmed != "next" and trimmed != "rematch" and trimmed != "undo" and trimmed != "u" and trimmed != "hint" and trimmed != "h" and trimmed != "help" and trimmed != "?" and trimmed != "commands"
    click_plain = match RocJson.decode(trimmed) {
        Ok(doc) => {
            target = click_target(doc)
            target != "cpu" and target != "reset" and target != "next" and target != "undo" and target != "hint" and target != "help"
        }
        Err(_) => Bool.True
    }
    plain = typed_plain and click_plain
    changed = after.x != model.x or after.o != model.o or after.x_bar != model.x_bar or after.o_bar != model.o_bar or after.x_off != model.x_off or after.o_off != model.o_off or after.dice != model.dice or after.turn != model.turn or after.phase != model.phase or after.winner != model.winner
    if plain and changed and (model.phase == "roll" or model.undo_to == "") and after.undo_to == model.undo_to {
        { ..after, undo_to: snapshot({ ..model, undo_to: "", notice: 0 }) }
    } else {
        after
    }
}

## Typed input canonicalised: trimmed, lower-cased, spaces dropped, so
## " Roll ", "BAR / 22" and "3/OFF" mean the same as their button
## labels, while "reset junk" becomes the unknown "resetjunk" and is
## rejected instead of wiping the match. Click JSON is left verbatim.
canonical_input : Str -> Str
canonical_input = |ev| {
    trimmed = RocText.trim(ev)
    if Str.starts_with(trimmed, "{") {
        trimmed
    } else {
        lowered = List.map(Str.to_utf8(trimmed), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
        RocText.text_of(List.keep_if(lowered, |b| b != 32 and b != 9))
    }
}

update_inner : Model, U64, Str -> Model
update_inner = |model, _pid, ev| {
    trimmed = canonical_input(ev)
    if trimmed == "reset" {
        if model.notice == 8 {
            { ..init(model.rng), cpu: model.cpu, hints: model.hints, undos: model.undos, cpu_tier: model.cpu_tier, notice: 15 }
        } else {
            { ..model, notice: 8 }
        }
    } else if trimmed == "undo" or trimmed == "u" {
        if model.winner != "" {
            { ..model, notice: 11 }
        } else if model.undo_to == "" {
            { ..model, notice: 5 }
        } else if model.undos >= 3 {
            { ..model, notice: 18 }
        } else {
            restored = restore(model.undo_to)
            kept_hints = if model.hints > restored.hints { model.hints } else { restored.hints }
            { ..restored, cpu: model.cpu, hints: kept_hints, undos: model.undos + 1, cpu_tier: model.cpu_tier, notice: 7, undo_to: "" }
        }
    } else if trimmed == "next" or trimmed == "rematch" {
        if model.winner == "" {
            { ..model, notice: 6 }
        } else if match_winner(model) != "" {
            { ..init(model.rng), cpu: model.cpu, cpu_tier: model.cpu_tier, notice: 13 }
        } else {
            { ..init(model.rng), cpu: model.cpu, cpu_tier: model.cpu_tier, x_points: model.x_points, o_points: model.o_points }
        }
    } else if trimmed == "help" or trimmed == "?" or trimmed == "commands" {
        { ..model, notice: 12 }
    } else if trimmed == "hint" or trimmed == "h" {
        if model.cpu and model.turn == "O" and model.winner == "" {
            { ..model, notice: 17 }
        } else if model.winner != "" {
            { ..model, notice: 4 }
        } else if model.phase == "move" and model.hints >= 3 {
            { ..model, notice: 10 }
        } else if model.phase == "move" {
            { ..model, hints: model.hints + 1, notice: 2 }
        } else {
            { ..model, notice: 2 }
        }
    } else if trimmed == "auto" {
        if model.cpu and model.turn == "O" and model.winner == "" {
            { ..model, notice: 17 }
        } else if model.winner != "" {
            { ..model, notice: 4 }
        } else if model.hints >= 3 {
            { ..model, notice: 10 }
        } else {
            { ..auto_turn({ ..model, hints: model.hints + 1 }), notice: 16 }
        }
    } else if trimmed == "cpu" {
        cpu_turn({ ..model, cpu: !model.cpu })
    } else if model.cpu and model.turn == "O" and model.winner == "" {
        # Only reachable from a restored snapshot: click commands still
        # work, a roll or a move hands the turn to the CPU, and unknown
        # typed input is explained instead of silently spending it.
        match RocJson.decode(trimmed) {
            Ok(doc) => {
                target = click_target(doc)
                if target == "cpu" or target == "reset" or target == "hint" or target == "undo" or target == "help" or target == "next" {
                    update_inner(model, 1, target)
                } else if target == "" {
                    model
                } else {
                    cpu_turn(model)
                }
            }
            Err(_) => if trimmed == "roll" or trimmed == "r" or Str.contains(trimmed, "/") { cpu_turn(model) } else { { ..model, notice: 9 } }
        }
    } else if model.winner != "" {
        match RocJson.decode(trimmed) {
            Ok(doc) => {
                target = click_target(doc)
                if target == "next" or target == "reset" or target == "undo" or target == "cpu" or target == "hint" or target == "help" {
                    update_inner(model, 1, target)
                } else if target == "" {
                    model
                } else {
                    { ..model, notice: 4 }
                }
            }
            Err(_) => if trimmed == "roll" or trimmed == "r" or Str.contains(trimmed, "/") { { ..model, notice: 4 } } else { { ..model, notice: 9 } }
        }
    } else if trimmed == "roll" or trimmed == "r" {
        if model.phase == "roll" { cpu_turn(roll(model)) } else { { ..model, notice: 14 } }
    } else if model.phase != "move" {
        match RocJson.decode(trimmed) {
            Ok(doc) => {
                target = click_target(doc)
                if target == "roll" {
                    cpu_turn(roll(model))
                } else if target == "cpu" or target == "reset" or target == "hint" or target == "undo" or target == "help" {
                    update_inner(model, 1, target)
                } else if target == "next" {
                    { ..model, notice: 6 }
                } else if target == "" {
                    model
                } else {
                    { ..model, notice: 3 }
                }
            }
            Err(_) => if Str.contains(trimmed, "/") { { ..model, notice: 3 } } else { { ..model, notice: 9 } }
        }
    } else {
        match RocJson.decode(trimmed) {
            Ok(doc) => {
                target = click_target(doc)
                if target == "cpu" or target == "reset" or target == "hint" or target == "undo" or target == "help" {
                    update_inner(model, 1, target)
                } else if target == "next" {
                    { ..model, notice: 6 }
                } else if target == "roll" {
                    { ..model, notice: 14 }
                } else {
                    cpu_turn(click(model, target))
                }
            }
            Err(_) => if Str.contains(trimmed, "/") { cpu_turn(typed_move(model, trimmed)) } else { { ..model, notice: 9 } }
        }
    }
}

## Roll both dice; doubles give four moves. A roll with no legal move passes
## the turn at once and is noted.
roll : Model -> Model
roll = |model| {
    first = Rng.step(model.rng)
    second = Rng.step(first)
    a = 1 + first % 6
    b = 1 + second % 6
    dice = if a == b { [a, a, a, a] } else { [a, b] }
    rolled = { ..model, rng: second, dice: dice, phase: "move", selected: 0, notice: 0 }
    stuck = List.is_empty(legal(rolled))
    note = if stuck { model.turn } else { "" }
    settle({ ..rolled, blocked: note })
}

## A move typed as from/to; anything that is not a legal move is ignored.
typed_move : Model, Str -> Model
typed_move = |model, text| {
    parts = Str.split_on(text, "/")
    from_text = match List.get(parts, 0) {
        Ok(t) => t
        Err(_) => ""
    }
    to_text = match List.get(parts, 1) {
        Ok(t) => t
        Err(_) => ""
    }
    source = if from_text == "bar" { bar_code } else { point_of(from_text) }
    target = if to_text == "off" { off_code } else { point_of(to_text) }
    if List.len(parts) == 2 and is_legal(model, source, target) {
        play(model, source, target)
    } else if text == "" {
        model
    } else {
        { ..model, notice: 1 }
    }
}

## A point number 1-24 written in decimal; `none_code` otherwise.
point_of : Str -> U64
point_of = |text|
    match U64.from_str(text) {
        Ok(n) => if n >= 1 and n <= 24 { n } else { none_code }
        Err(_) => none_code
    }

## A click on the board: with a checker picked, a point or "off" it can
## legally go to moves it; otherwise a point or the bar with a legal move
## picks that checker, and anything else drops the pick.
click : Model, Str -> Model
click = |model, target| {
    source = source_of(target)
    landing = landing_of(target)
    if target == "" {
        model
    } else if model.selected != 0 and is_legal(model, model.selected, landing) {
        play(model, model.selected, landing)
    } else if List.any(legal(model), |m| m.src == source) {
        { ..model, selected: source, notice: 0 }
    } else {
        { ..model, selected: 0, notice: 1 }
    }
}

source_of : Str -> U64
source_of = |target| if target == "bar" { bar_code } else { point_of(target) }

landing_of : Str -> U64
landing_of = |target| if target == "off" { off_code } else { point_of(target) }

is_legal : Model, U64, U64 -> Bool
is_legal = |model, source, target| List.any(legal(model), |m| m.src == source and m.dst == target)

## Play a legal move with the smallest die that makes it, hitting a blot,
## then pass the turn when the dice are used up or nothing is left to play.
play : Model, U64, U64 -> Model
play = |model, source, target| {
    used = match List.first(List.keep_if(faces, |d| List.any(model.dice, |e| e == d) and dest(model, model.turn, source, d) == target)) {
        Ok(d) => d
        Err(_) => 0
    }
    left = remove_one(model.dice, used)
    mine = board(model, model.turn)
    theirs = board(model, other(model.turn))
    lifted = if source == bar_code { mine } else { RocList.replace_at(mine, source, at(mine, source) - 1) }
    landed = if target == off_code { lifted } else { RocList.replace_at(lifted, target, at(lifted, target) + 1) }
    hit = target != off_code and at(theirs, target) == 1
    cleared = if hit { RocList.replace_at(theirs, target, 0) } else { theirs }
    from_bar = if source == bar_code { 1 } else { 0 }
    borne = if target == off_code { 1 } else { 0 }
    sent = if hit { 1 } else { 0 }
    moved = if model.turn == "X" {
        { ..model, x: landed, o: cleared, x_bar: model.x_bar - from_bar, o_bar: model.o_bar + sent, x_off: model.x_off + borne }
    } else {
        { ..model, o: landed, x: cleared, o_bar: model.o_bar - from_bar, x_bar: model.x_bar + sent, o_off: model.o_off + borne }
    }
    settle({ ..moved, dice: left, selected: 0, notice: 0 })
}

## The side to move wins on its fifteenth checker off; otherwise the turn
## passes once the dice are used up or none of them can be played.
settle : Model -> Model
settle = |model|
    if off_of(model, model.turn) == 15 {
        tier = if !model.cpu {
            model.cpu_tier
        } else if model.turn == "X" and model.cpu_tier < 2 {
            model.cpu_tier + 1
        } else if model.turn == "O" and model.cpu_tier > 0 {
            model.cpu_tier - 1
        } else {
            model.cpu_tier
        }
        won = { ..model, winner: model.turn, phase: "over", dice: [], selected: 0, cpu_tier: tier }
        points = win_points(won)
        if model.turn == "X" {
            { ..won, x_points: capped(model.x_points + points) }
        } else {
            { ..won, o_points: capped(model.o_points + points) }
        }
    } else if List.is_empty(model.dice) or List.is_empty(legal(model)) {
        { ..model, dice: [], turn: other(model.turn), phase: "roll", selected: 0 }
    } else {
        model
    }

## Solo mode: play O's whole turn now -- roll if needed, then one greedy
## move per remaining die -- so the model handed back is X to move or the
## game is over. A turn needs at most a roll plus four moves; the extra
## steps are no-ops once the turn has passed. A no-op unless cpu is on,
## O is to move, and the game is still running.
cpu_turn : Model -> Model
cpu_turn = |model| List.fold([1, 2, 3, 4, 5, 6, 7, 8], model, |m, _step| cpu_step(m))

cpu_step : Model -> Model
cpu_step = |model|
    if !model.cpu or model.winner != "" or model.turn != "O" {
        model
    } else if model.phase == "roll" {
        roll(model)
    } else if model.phase == "move" {
        choice = cpu_pick(model)
        if choice.src == 0 { model } else { play(model, choice.src, choice.dst) }
    } else {
        model
    }

## The CPU's move: the highest-scoring legal move, earliest in `legal`
## order on a tie, so the choice is deterministic. `src` 0 when there is
## no legal move (which `settle` normally prevents while moving).
cpu_choice : Model -> Move
cpu_choice = |model|
    List.fold(
        legal(model),
        { src: 0, dst: 0 },
        |best, mv| if best.src == 0 or cpu_score(model, mv) > cpu_score(model, best) { mv } else { best },
    )

## The CPU's pick by tier: 0 plays the first legal move, 1 the greedy
## `cpu_choice`, 2 the greedy ranking refined by `hard_score`.
cpu_pick : Model -> Move
cpu_pick = |model|
    if model.cpu_tier == 0 {
        match List.first(legal(model)) {
            Ok(mv) => mv
            Err(_) => { src: 0, dst: 0 }
        }
    } else if model.cpu_tier >= 2 {
        List.fold(
            legal(model),
            { src: 0, dst: 0 },
            |best, mv| if best.src == 0 or hard_score(model, mv) > hard_score(model, best) { mv } else { best },
        )
    } else {
        cpu_choice(model)
    }

## Tier-2 judgement on top of the greedy score: a bonus for making a
## point next to one already held (building a prime), a penalty for
## leaving a blot behind or landing a new blot where the other side
## can hit it next roll (from the bar counts too). The offset keeps
## the U64 arithmetic positive.
hard_score : Model, Move -> U64
hard_score = |model, mv| {
    mine = board(model, model.turn)
    theirs = board(model, other(model.turn))
    prime = if mv.dst != off_code and at(mine, mv.dst) == 1 {
        left = if mv.dst > 1 and at(mine, mv.dst - 1) >= 2 { 4000 } else { 0 }
        right = if mv.dst < 24 and at(mine, mv.dst + 1) >= 2 { 4000 } else { 0 }
        left + right
    } else {
        0
    }
    leaves_blot = if mv.src != bar_code and at(mine, mv.src) == 2 { 7000 } else { 0 }
    exposed = if mv.dst == off_code or at(mine, mv.dst) > 0 {
        0
    } else {
        behind = List.any(points_asc, |p| at(theirs, p) > 0 and ((model.turn == "O" and p > mv.dst and p <= mv.dst + 6) or (model.turn == "X" and p < mv.dst and p >= mv.dst - 6)))
        from_bar = bar_of(model, other(model.turn)) > 0 and ((model.turn == "O" and mv.dst >= 19) or (model.turn == "X" and mv.dst <= 6))
        if behind or from_bar { 5000 } else { 0 }
    }
    100000 + cpu_score(model, mv) + prime - leaves_blot - exposed
}

## "auto": roll if needed, then play the starting side's whole turn
## with the greedy pick, and the CPU reply too in cpu mode. Ten steps
## cover a roll plus four moves for each side. The fold stops as soon
## as the turn (and, in cpu mode, the CPU reply) is over: once play
## comes back to X to roll, leftover steps would otherwise start
## auto-playing X's next turn as well. The caller charges the shared
## hint/auto budget; starting on the CPU's O turn is refused there,
## so an O turn reached here is always the CPU reply.
auto_turn : Model -> Model
auto_turn = |model| {
    result = List.fold(
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        { state: model, done: Bool.False },
        |acc, _step|
            if acc.done {
                acc
            } else {
                next = auto_step(acc.state, model.turn)
                finished = next.winner != "" or (model.cpu and model.turn == "X" and acc.state.turn == "O" and next.turn == "X") or (!model.cpu and next.turn != model.turn)
                { state: next, done: finished }
            },
    )
    result.state
}

auto_step : Model, Str -> Model
auto_step = |model, side|
    if model.winner != "" {
        model
    } else if model.cpu and model.turn == "O" {
        cpu_step(model)
    } else if model.turn != side {
        model
    } else if model.phase == "roll" {
        roll(model)
    } else if model.phase == "move" {
        choice = cpu_choice(model)
        if choice.src == 0 { model } else { play(model, choice.src, choice.dst) }
    } else {
        model
    }

## Greedy ranking, best first: bear off, hit a blot, make a point (land
## on a lone checker of its own), stack on a point it already holds, then
## anything else; within a class the furthest checker from home (the bar
## counts as furthest), preferring not to leave a blot behind, then the
## furthest landing.
cpu_score : Model, Move -> U64
cpu_score = |model, mv| {
    mine = board(model, model.turn)
    theirs = board(model, other(model.turn))
    rank = if mv.dst == off_code {
        4
    } else if at(theirs, mv.dst) == 1 {
        3
    } else if at(mine, mv.dst) == 1 {
        2
    } else if at(mine, mv.dst) >= 2 {
        1
    } else {
        0
    }
    furthest = if model.turn == "X" {
        if mv.src == bar_code { 25 } else { mv.src }
    } else if mv.src == bar_code {
        24
    } else {
        24 - mv.src
    }
    safe = if mv.src != bar_code and at(mine, mv.src) == 2 { 0 } else { 1 }
    landing = if model.turn == "X" { 24 - mv.dst } else { mv.dst }
    rank * 100000 + furthest * 1000 + safe * 100 + landing
}

## Every legal move for the side to move: from the bar first, else from each
## of its points (furthest from home first), once per distinct die.
legal : Model -> List(Move)
legal = |model| {
    turn = model.turn
    mine = board(model, turn)
    theirs = board(model, other(turn))
    distinct = List.fold(model.dice, [], |acc, d| if List.any(acc, |e| e == d) { acc } else { List.append(acc, d) })
    order = if turn == "X" { points_desc } else { points_asc }
    sources = if bar_of(model, turn) > 0 { [bar_code] } else { List.keep_if(order, |p| at(mine, p) > 0) }
    List.fold(
        sources,
        [],
        |acc, source|
            List.fold(
                distinct,
                acc,
                |inner, d| {
                    target = dest(model, turn, source, d)
                    open = target == off_code or at(theirs, target) < 2
                    if target != none_code and open {
                        List.append(inner, { src: source, dst: target })
                    } else {
                        inner
                    }
                },
            ),
    )
}

## Where die `d` takes a checker of `turn` from `source`: a point, `off_code`
## to bear off, or `none_code`.
dest : Model, Str, U64, U64 -> U64
dest = |model, turn, source, d|
    if source == bar_code {
        if turn == "X" { 25 - d } else { d }
    } else if turn == "X" {
        if source > d {
            source - d
        } else if !all_home(model, turn) {
            none_code
        } else if d == source {
            off_code
        } else if List.all(points_asc, |p| p <= source or p > 6 or at(model.x, p) == 0) {
            off_code
        } else {
            none_code
        }
    } else {
        distance = 25 - source
        if source + d <= 24 {
            source + d
        } else if !all_home(model, turn) {
            none_code
        } else if d == distance {
            off_code
        } else if List.all(points_asc, |p| p >= source or p < 19 or at(model.o, p) == 0) {
            off_code
        } else {
            none_code
        }
    }

## No checker on the bar or outside the home board.
all_home : Model, Str -> Bool
all_home = |model, turn|
    if turn == "X" {
        model.x_bar == 0 and List.all(points_asc, |p| p <= 6 or at(model.x, p) == 0)
    } else {
        model.o_bar == 0 and List.all(points_asc, |p| p >= 19 or at(model.o, p) == 0)
    }

board : Model, Str -> List(U64)
board = |model, turn| if turn == "X" { model.x } else { model.o }

bar_of : Model, Str -> U64
bar_of = |model, turn| if turn == "X" { model.x_bar } else { model.o_bar }

off_of : Model, Str -> U64
off_of = |model, turn| if turn == "X" { model.x_off } else { model.o_off }

other : Str -> Str
other = |turn| if turn == "X" { "O" } else { "X" }

at : List(U64), U64 -> U64
at = |counts, index|
    match List.get(counts, index) {
        Ok(n) => n
        Err(_) => 0
    }

## `dice` without its first `d`.
remove_one : List(U64), U64 -> List(U64)
remove_one = |dice, d| {
    result = List.fold(
        dice,
        { kept: [], gone: Bool.False },
        |acc, e|
            if !acc.gone and e == d {
                { kept: acc.kept, gone: Bool.True }
            } else {
                { kept: List.append(acc.kept, e), gone: acc.gone }
            },
    )
    result.kept
}

## How the game ended for the winner: "single", "gammon" or "backgammon".
win_kind : Model -> Str
win_kind = |model| {
    loser = other(model.winner)
    home_held = if model.winner == "X" {
        List.any(points_asc, |p| p <= 6 and at(model.o, p) > 0)
    } else {
        List.any(points_asc, |p| p >= 19 and at(model.x, p) > 0)
    }
    if model.winner == "" {
        ""
    } else if off_of(model, loser) > 0 {
        "single"
    } else if bar_of(model, loser) > 0 or home_held {
        "backgammon"
    } else {
        "gammon"
    }
}

## Match points for the win in `model`: single 1, gammon 2, backgammon 3.
win_points : Model -> U64
win_points = |model|
    if win_kind(model) == "backgammon" {
        3
    } else if win_kind(model) == "gammon" {
        2
    } else if model.winner != "" {
        1
    } else {
        0
    }

## Points are stored in two snapshot digits.
capped : U64 -> U64
capped = |n| if n > 99 { 99 } else { n }

## Pip count: distance every checker still has to travel (bar counts
## 25); lower is ahead. Both sides start on 167.
pip : Model, Str -> U64
pip = |model, turn|
    if turn == "X" {
        List.fold(points_asc, 25 * model.x_bar, |acc, p| acc + p * at(model.x, p))
    } else {
        List.fold(points_asc, 25 * model.o_bar, |acc, p| acc + (25 - p) * at(model.o, p))
    }

## Who is ahead on pips (or the winner, once there is one).
leader : Model -> Str
leader = |model|
    if model.winner != "" {
        model.winner
    } else if pip(model, "X") < pip(model, "O") {
        "X"
    } else if pip(model, "O") < pip(model, "X") {
        "O"
    } else {
        "tied"
    }

## Each side within three checkers of bearing off, if any (both are
## flagged when both are close).
danger : Model -> Str
danger = |model| {
    x_part = if model.winner == "" and model.x_off >= 12 { " | DANGER X ${model.x_off.to_str()}/15 off" } else { "" }
    o_part = if model.winner == "" and model.o_off >= 12 { " | DANGER O ${model.o_off.to_str()}/15 off" } else { "" }
    "${x_part}${o_part}"
}

## First to five match points wins the match; "" while it is live.
match_winner : Model -> Str
match_winner = |model|
    if model.x_points >= 5 {
        "X"
    } else if model.o_points >= 5 {
        "O"
    } else {
        ""
    }

## The declared deck buttons for this state; every label is a command
## that works exactly as typed. While moving, the legal moves lead.
buttons : Model -> List(Str)
buttons = |model|
    if model.winner != "" {
        ["next", "rematch", "cpu", "reset", "help"]
    } else if model.cpu and model.turn == "O" {
        ["cpu", "reset", "help"]
    } else if model.phase == "move" {
        hint_part = if model.hints < 3 { ["hint", "auto"] } else { [] }
        undo_part = if model.undo_to != "" and model.undos < 3 { ["undo"] } else { [] }
        List.concat(List.map(legal(model), move_text), List.concat(hint_part, List.concat(undo_part, ["cpu", "reset", "help"])))
    } else {
        auto_part = if model.hints < 3 { ["auto"] } else { [] }
        undo_part = if model.undo_to != "" and model.undos < 3 { ["undo"] } else { [] }
        List.concat(["roll", "hint"], List.concat(auto_part, List.concat(undo_part, ["cpu", "reset", "help"])))
    }

## Winner's grade, S to F: S backgammon, A gammon, then a single win
## graded by how much the loser bore off (less is more dominant, so a
## loser who bore off fourteen earns the winner only an F).
grade : Model -> Str
grade = |model| {
    loser_off = off_of(model, other(model.winner))
    if model.winner == "" {
        ""
    } else if win_kind(model) == "backgammon" {
        "S"
    } else if win_kind(model) == "gammon" {
        "A"
    } else if loser_off <= 3 {
        "B"
    } else if loser_off <= 7 {
        "C"
    } else if loser_off <= 11 {
        "D"
    } else if loser_off <= 13 {
        "E"
    } else {
        "F"
    }
}

## Why the hinted move is the greedy pick, in one word.
hint_reason : Model, Move -> Str
hint_reason = |model, mv| {
    mine = board(model, model.turn)
    theirs = board(model, other(model.turn))
    if mv.dst == off_code {
        "bear off"
    } else if at(theirs, mv.dst) == 1 {
        "hit the blot"
    } else if at(mine, mv.dst) == 1 {
        "make a point"
    } else if at(mine, mv.dst) >= 2 {
        "stack safely"
    } else {
        "advance the furthest checker"
    }
}

## The notice line for `model.notice` ("" when there is none). Code 2
## is the hint, worked out from the current position so it can never
## name a move that is no longer legal.
notice_text : Model -> Str
notice_text = |model|
    if model.notice == 1 {
        "\nERROR not a legal move here - pick from the moves list"
    } else if model.notice == 2 {
        left = if model.hints >= 3 { 0 } else { 3 - model.hints }
        if model.phase == "roll" {
            "\nhint: roll (free; hint/auto left ${left.to_str()})"
        } else if model.phase == "move" {
            choice = cpu_choice(model)
            "\nhint: ${move_text(choice)} (${hint_reason(model, choice)}; hint/auto left ${left.to_str()})"
        } else {
            "\nhint: next for a rematch"
        }
    } else if model.notice == 3 {
        "\nERROR roll first - type roll or click [roll]"
    } else if model.notice == 4 {
        "\nERROR game over - next for a rematch, reset for a fresh match"
    } else if model.notice == 5 {
        "\nERROR nothing to undo"
    } else if model.notice == 6 {
        "\nERROR next is for after a win - finish this game or reset"
    } else if model.notice == 7 {
        "\nundone to the start of the turn"
    } else if model.notice == 8 {
        "\n! reset again to confirm - clears the match points, restarts at a fresh seed, keeps hint/auto and undo debt and the cpu tier (any other input cancels)"
    } else if model.notice == 9 {
        "\nERROR unknown command - try roll, a move like 24/20, hint, auto, undo, cpu, next, reset, help"
    } else if model.notice == 10 {
        "\nERROR no hints/auto left this game (3 used) - pick from the moves list"
    } else if model.notice == 11 {
        "\nERROR game over - a finished game cannot be undone; next for a rematch, reset for a fresh match"
    } else if model.notice == 12 {
        "\nhelp: roll, then move like 24/20 (bar/22, 3/off); hint/auto share 3 per game, undo 3 per game, cpu (tiers 0-2: win escalates, loss eases), next after a win, reset twice for a fresh seed (hint/auto, undo debt and cpu tier carry). GOAL bear off 15; first to 5 match points wins the match"
    } else if model.notice == 13 {
        "\nnew match - first to 5 match points"
    } else if model.notice == 14 {
        "\nERROR already rolled - pick a move from the moves list"
    } else if model.notice == 15 {
        "\nnew match at a fresh seed - hint/auto and undo debt and the cpu tier carry over"
    } else if model.notice == 16 {
        left = if model.hints >= 3 { 0 } else { 3 - model.hints }
        "\nauto played the turn (hint/auto left ${left.to_str()})"
    } else if model.notice == 17 {
        "\nERROR cpu to move - cpu off to play O yourself, or cpu off then on to hand the turn over"
    } else if model.notice == 18 {
        "\nERROR no undos left this game (3 used)"
    } else {
        ""
    }

move_text : Move -> Str
move_text = |m| {
    source = if m.src == bar_code { "bar" } else { m.src.to_str() }
    target = if m.dst == off_code { "off" } else { m.dst.to_str() }
    "${source}/${target}"
}

## One point's cell, four columns wide: "." when empty, else the side and
## how many checkers it has there.
cell : Model, U64 -> Str
cell = |model, p| {
    xs = at(model.x, p)
    os = at(model.o, p)
    text = if xs > 0 {
        "X${xs.to_str()}"
    } else if os > 0 {
        "O${os.to_str()}"
    } else {
        "."
    }
    left_pad(text)
}

## `text` padded with spaces to four columns.
left_pad : Str -> Str
left_pad = |text| {
    short = 4 - List.len(Str.to_utf8(text))
    spaces = RocText.text_of(List.drop_last(four_spaces, 4 - short))
    "${text}${spaces}"
}

four_spaces : List(U8)
four_spaces = Str.to_utf8("    ")

## The board as points 13-24 along the top and 12-1 along the bottom (four
## columns a point), the bar and borne-off counts, the dice, the roll
## button, whose turn it is, and the legal moves while there are dice.
view : Model -> Str
view = |model| {
    top = List.fold(List.drop_first(points_asc, 12), "", |acc, p| "${acc}${left_pad(p.to_str())}")
    upper = List.fold(List.drop_first(points_asc, 12), "", |acc, p| "${acc}${cell(model, p)}")
    lower = List.fold(List.drop_first(points_desc, 12), "", |acc, p| "${acc}${cell(model, p)}")
    bottom = List.fold(List.drop_first(points_desc, 12), "", |acc, p| "${acc}${left_pad(p.to_str())}")
    counts = "bar X${model.x_bar.to_str()} O${model.o_bar.to_str()}  off X${model.x_off.to_str()} O${model.o_off.to_str()}"
    dice = if List.is_empty(model.dice) {
        "dice -"
    } else {
        rolled = Str.join_with(List.map(model.dice, |d| d.to_str()), " ")
        "dice ${rolled}"
    }
    picked = if model.selected == bar_code {
        " from bar"
    } else if model.selected != 0 {
        " from ${model.selected.to_str()}"
    } else {
        ""
    }
    cpu_text = if model.cpu { "on tier=${model.cpu_tier.to_str()}" } else { "off" }
    match_part = if model.winner != "" and match_winner(model) == model.winner { " match-winner=${model.winner}" } else { "" }
    status = if model.winner != "" {
        "winner=${model.winner} ${win_kind(model)}${match_part}"
    } else if model.phase == "roll" {
        "turn ${model.turn} next=roll"
    } else {
        "turn ${model.turn} next=move${picked}"
    }
    note = if model.blocked != "" { " (${model.blocked} could not move)" } else { "" }
    moves = if model.phase == "move" {
        shown = Str.join_with(List.map(legal(model), move_text), " ")
        "\nmoves ${shown}"
    } else {
        ""
    }
    graded = if model.winner != "" { " grade=${grade(model)}" } else { "" }
    lead = leader(model)
    pip_x = pip(model, "X")
    pip_o = pip(model, "O")
    goal = "GOAL bear off 15, first to 5 | leader ${lead} pip X${pip_x.to_str()} O${pip_o.to_str()} | score X${model.x_points.to_str()} O${model.o_points.to_str()}${graded}${danger(model)}"
    deck = Str.join_with(List.map(buttons(model), |b| "[${b}]"), " ")
    "${top}\n${upper}\n${lower}\n${bottom}\n${counts}\n${dice}\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=${cpu_text}\n${status}${note}${moves}\n${goal}${notice_text(model)}\nButtons: ${deck}"
}

## This program wants nothing from the host.
wants : Model -> Str
wants = |_model| "{}"

## This program renders the same layout at any viewport.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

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
id_raw_records = |model| {
    outcome = if model.winner != "" { model.winner } else { "in_progress" }
    how = win_kind(model)
    summary = if model.winner != "" {
        "${model.winner} wins (${how})"
    } else {
        "In progress (off X ${model.x_off.to_str()}, O ${model.o_off.to_str()})"
    }
    encode_or_crash(
        RocJson.Object([
            { key: "dice", value: RocJson.Array(List.map(model.dice, |d| RocJson.Number(d.to_str()))) },
            { key: "turn", value: RocJson.String(model.turn) },
            { key: "phase", value: RocJson.String(model.phase) },
            { key: "moves", value: RocJson.Array(List.map(legal(model), |m| RocJson.String(move_text(m)))) },
            { key: "bar", value: RocJson.Object([{ key: "X", value: RocJson.Number(model.x_bar.to_str()) }, { key: "O", value: RocJson.Number(model.o_bar.to_str()) }]) },
            { key: "off", value: RocJson.Object([{ key: "X", value: RocJson.Number(model.x_off.to_str()) }, { key: "O", value: RocJson.Number(model.o_off.to_str()) }]) },
            { key: "winner", value: RocJson.String(model.winner) },
            { key: "cpu", value: RocJson.String(if model.cpu { "on" } else { "off" }) },
            { key: "win_kind", value: RocJson.String(how) },
            { key: "pip", value: RocJson.Object([{ key: "X", value: RocJson.Number(pip(model, "X").to_str()) }, { key: "O", value: RocJson.Number(pip(model, "O").to_str()) }]) },
            { key: "leader", value: RocJson.String(leader(model)) },
            { key: "score", value: RocJson.Object([{ key: "X", value: RocJson.Number(model.x_points.to_str()) }, { key: "O", value: RocJson.Number(model.o_points.to_str()) }]) },
            { key: "grade", value: RocJson.String(grade(model)) },
            { key: "notice", value: RocJson.Number(model.notice.to_str()) },
            { key: "hints_left", value: RocJson.Number((3 - model.hints).to_str()) },
            { key: "cpu_tier", value: RocJson.Number(model.cpu_tier.to_str()) },
            { key: "undos_left", value: RocJson.Number((3 - model.undos).to_str()) },
            { key: "match_winner", value: RocJson.String(match_winner(model)) },
            { key: "buttons", value: RocJson.Array(List.map(buttons(model), |b| RocJson.String(b))) },
            {
                key: "app_result",
                value: RocJson.Object([
                    { key: "app_id", value: RocJson.String("backgammon") },
                    { key: "result_kind", value: RocJson.String("match") },
                    { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
                    { key: "outcome", value: RocJson.String(outcome) },
                    { key: "summary", value: RocJson.String(summary) },
                ]),
            },
        ]),
    )
}

## A snapshot is fixed width: the side to move, the phase (r, m or o), who
## could not move last (or -), how many dice are left and the dice (padded
## with 0 to four), X's and then O's checkers on points 1-24 as two digits
## each, the bars and the borne-off counts as two digits each, the picked
## checker (00 for none, 25 for the bar), then the generator state and the
## seed as twenty digits each. Solo mode appends one trailing digit, 1,
## when cpu is on; with cpu off the snapshot is exactly the legacy
## 154-digit form, and a legacy snapshot restores with cpu off. Match
## points, a notice, hints used, or an undo checkpoint append an
## additive suffix: the cpu digit (0 or 1), ";", both point totals as
## two digits, the notice digit, ";", then the checkpoint snapshot
## verbatim (itself checkpoint-free, so suffixes never nest). When
## hints were used or the notice needs two digits the suffix instead
## carries the notice as two digits and the hint count before the
## second ";"; older suffix snapshots still restore. When undo debt is
## owed or the cpu tier is not the starting 1 the suffix instead
## carries notice (two digits), hints, tier and undos before the
## second ";", and both older suffix forms still restore with tier 1
## and no undo debt. A snapshot with none of those extras stays in
## the legacy form byte for byte.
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
id_raw_snapshot = |model| {
    phase = if model.phase == "move" {
        "m"
    } else if model.phase == "over" {
        "o"
    } else {
        "r"
    }
    blocked = if model.blocked == "" { "-" } else { model.blocked }
    dice = List.fold(model.dice, "", |acc, d| "${acc}${d.to_str()}")
    padding = RocText.text_of(List.drop_last(twenty_zeros, 16 + List.len(model.dice)))
    extras = model.x_points > 0 or model.o_points > 0 or model.notice > 0 or model.undo_to != "" or model.hints > 0 or model.undos > 0 or model.cpu_tier != 1
    cpu = if extras and (model.hints > 0 or model.notice > 9 or model.undos > 0 or model.cpu_tier != 1) {
        cpu_digit = if model.cpu { "1" } else { "0" }
        "${cpu_digit};${RocText.zero_pad(model.x_points, 2)}${RocText.zero_pad(model.o_points, 2)}${RocText.zero_pad(model.notice, 2)}${model.hints.to_str()}${model.cpu_tier.to_str()}${model.undos.to_str()};${model.undo_to}"
    } else if extras {
        cpu_digit = if model.cpu { "1" } else { "0" }
        "${cpu_digit};${RocText.zero_pad(model.x_points, 2)}${RocText.zero_pad(model.o_points, 2)}${model.notice.to_str()};${model.undo_to}"
    } else if model.cpu {
        "1"
    } else {
        ""
    }
    xs = List.fold(points_asc, "", |acc, p| "${acc}${RocText.zero_pad(at(model.x, p), 2)}")
    os = List.fold(points_asc, "", |acc, p| "${acc}${RocText.zero_pad(at(model.o, p), 2)}")
    "${model.turn}${phase}${blocked}${List.len(model.dice).to_str()}${dice}${padding}${xs}${os}${RocText.zero_pad(model.x_bar, 2)}${RocText.zero_pad(model.o_bar, 2)}${RocText.zero_pad(model.x_off, 2)}${RocText.zero_pad(model.o_off, 2)}${RocText.zero_pad(model.selected, 2)}${RocText.zero_pad(model.rng, 20)}${RocText.zero_pad(model.seed, 20)}${cpu}"
}

## A snapshot is only taken back if play could leave it: fifteen checkers a
## side, no point shared, dice only while moving (and all alike past two),
## a move left to play while moving, a pick only of a checker that can
## move, a winner only with all fifteen off, at most three hints or undos used, a cpu tier of at most 2,
## and an undo checkpoint play could have taken from this game (same
## seed, not itself finished or checkpointed, no notice, no more hints
## than now, and the same match points -- or the pre-win points at a
## win). Anything else restores a new game.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    bytes = Str.to_utf8(text)
    turn = byte_str(bytes, 0)
    phase_code = byte_str(bytes, 1)
    blocked_code = byte_str(bytes, 2)
    count = digit_at(bytes, 3)
    slots = List.map([4, 5, 6, 7], |i| digit_at(bytes, i))
    taken = if count <= 4 { count } else { 4 }
    shown = List.drop_last(slots, 4 - taken)
    rest = List.drop_first(slots, taken)
    xs = List.concat([0], List.map(points_asc, |p| number_at(bytes, 6 + 2 * p, 2)))
    os = List.concat([0], List.map(points_asc, |p| number_at(bytes, 54 + 2 * p, 2)))
    x_bar = number_at(bytes, 104, 2)
    o_bar = number_at(bytes, 106, 2)
    x_off = number_at(bytes, 108, 2)
    o_off = number_at(bytes, 110, 2)
    selected = number_at(bytes, 112, 2)
    rng = number_at(bytes, 114, 20)
    seed = number_at(bytes, 134, 20)
    cpu_digit = digit_at(bytes, 154)
    has_old_suffix = List.len(bytes) >= 162 and byte_str(bytes, 155) == ";" and byte_str(bytes, 161) == ";"
    has_new_suffix = List.len(bytes) >= 164 and byte_str(bytes, 155) == ";" and byte_str(bytes, 163) == ";"
    has_wide_suffix = List.len(bytes) >= 166 and byte_str(bytes, 155) == ";" and byte_str(bytes, 165) == ";"
    has_suffix = has_old_suffix or has_new_suffix or has_wide_suffix
    x_points = if has_suffix { number_at(bytes, 156, 2) } else { 0 }
    o_points = if has_suffix { number_at(bytes, 158, 2) } else { 0 }
    notice = if has_new_suffix or has_wide_suffix { number_at(bytes, 160, 2) } else if has_old_suffix { digit_at(bytes, 160) } else { 0 }
    hints = if has_new_suffix or has_wide_suffix { digit_at(bytes, 162) } else { 0 }
    cpu_tier = if has_wide_suffix { digit_at(bytes, 163) } else { 1 }
    undos = if has_wide_suffix { digit_at(bytes, 164) } else { 0 }
    undo_to = if has_wide_suffix { RocText.text_of(List.drop_first(bytes, 166)) } else if has_new_suffix { RocText.text_of(List.drop_first(bytes, 164)) } else if has_old_suffix { RocText.text_of(List.drop_first(bytes, 162)) } else { "" }
    phase = if phase_code == "m" {
        "move"
    } else if phase_code == "o" {
        "over"
    } else if phase_code == "r" {
        "roll"
    } else {
        ""
    }
    blocked = if blocked_code == "-" { "" } else { blocked_code }
    cpu = (List.len(bytes) == 155 or has_suffix) and cpu_digit == 1
    candidate = { seed: seed, rng: rng, x: xs, o: os, x_bar: x_bar, o_bar: o_bar, x_off: x_off, o_off: o_off, turn: turn, phase: phase, dice: shown, winner: "", blocked: blocked, selected: selected, cpu: cpu, x_points: x_points, o_points: o_points, notice: notice, undo_to: undo_to, hints: hints, cpu_tier: cpu_tier, undos: undos, difficulty: "normal" }
    digits_ok = List.all(List.take_first(List.drop_first(bytes, 4), 150), |b| b >= 48 and b <= 57)
    checkpoint_ok = if undo_to == "" {
        Bool.True
    } else {
        cp = restore(undo_to)
        won_points = win_points({ ..candidate, winner: turn })
        points_ok = (cp.x_points == x_points and cp.o_points == o_points) or (phase == "over" and turn == "X" and cp.x_points + won_points == x_points and cp.o_points == o_points) or (phase == "over" and turn == "O" and cp.o_points + won_points == o_points and cp.x_points == x_points)
        tier_ok = cp.cpu_tier == cpu_tier or (phase == "over" and cpu and turn == "X" and cp.cpu_tier + 1 == cpu_tier) or (phase == "over" and cpu and turn == "O" and cpu_tier + 1 == cp.cpu_tier)
        snapshot(cp) == undo_to and cp.seed == seed and cp.phase != "over" and cp.undo_to == "" and cp.notice == 0 and cp.hints <= hints and cp.undos <= undos and points_ok and tier_ok
    }
    suffix_ok = if has_suffix {
        digit_slots = if has_wide_suffix { [156, 157, 158, 159, 160, 161, 162, 163, 164] } else if has_new_suffix { [156, 157, 158, 159, 160, 161, 162] } else { [156, 157, 158, 159, 160] }
        cpu_digit <= 1 and notice <= 18 and hints <= 3 and cpu_tier <= 2 and undos <= 3 and List.all(digit_slots, |i| digit_at(bytes, i) <= 9) and checkpoint_ok
    } else {
        List.len(bytes) == 154 or (List.len(bytes) == 155 and cpu_digit <= 1)
    }
    shape_ok = suffix_ok and (turn == "X" or turn == "O") and phase != "" and count <= 4 and digits_ok and rng != 0
    dice_ok = List.all(shown, |d| d >= 1 and d <= 6) and List.all(rest, |d| d == 0)
    lead = match List.first(shown) {
        Ok(d) => d
        Err(_) => 0
    }
    doubles_ok = count <= 2 or List.all(shown, |d| d == lead)
    x_total = List.fold(xs, 0, |acc, n| acc + n) + x_bar + x_off
    o_total = List.fold(os, 0, |acc, n| acc + n) + o_bar + o_off
    apart = List.all(points_asc, |p| at(xs, p) == 0 or at(os, p) == 0)
    counts_ok = x_total == 15 and o_total == 15 and apart
    blocked_ok = if phase == "roll" {
        blocked == "" or blocked == other(turn)
    } else {
        blocked == ""
    }
    phase_ok = if phase == "roll" {
        count == 0 and selected == 0 and x_off < 15 and o_off < 15
    } else if phase == "move" {
        moves = legal(candidate)
        pick_ok = selected == 0 or List.any(moves, |m| m.src == selected)
        count >= 1 and doubles_ok and !List.is_empty(moves) and pick_ok and x_off < 15 and o_off < 15
    } else {
        count == 0 and selected == 0 and off_of(candidate, turn) == 15 and off_of(candidate, other(turn)) < 15
    }
    if !shape_ok or !dice_ok or !counts_ok or !blocked_ok or !phase_ok {
        init(0)
    } else {
        winner = if phase == "over" { turn } else { "" }
        { ..candidate, winner: winner }
    }
}

# --- helpers ---------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "backgammon attempted to encode an invalid or oversized JSON value"
}

## A non-negative integer field; 255 when absent or not a U64.

byte_str : List(U8), U64 -> Str
byte_str = |bytes, index|
    match List.get(bytes, index) {
        Ok(b) => RocText.text_of([b])
        Err(_) => ""
    }

## What a primary click hits: "roll", "cpu", "reset", "hint", "undo"
## or "next" on the buttons (row 6, columns 0-5, 7-11, 13-19, 21-26,
## 28-33 and 35-40),
## "13" and so on for a point (rows 0-1 are points 13-24 and rows 2-3 are
## points 12-1, four columns a point), "bar" or "off" on row 4, or "".
## Only the click-classified primary `release` counts.
click_target : RocJson -> Str
click_target = |doc| {
    is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
    is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
    x = RocJson.get_number_u64_or(doc, "x", 255)
    y = RocJson.get_number_u64_or(doc, "y", 255)
    column = x / 4
    upper = 13 + column
    lower = if column < 12 { 12 - column } else { 0 }
    if !is_click {
        ""
    } else if y <= 1 and column < 12 {
        upper.to_str()
    } else if (y == 2 or y == 3) and column < 12 {
        lower.to_str()
    } else if y == 4 and x <= 9 {
        "bar"
    } else if y == 4 and x >= 11 and x <= 30 {
        "off"
    } else if y == 6 and x <= 5 {
        "roll"
    } else if y == 6 and x >= 7 and x <= 11 {
        "cpu"
    } else if y == 6 and x >= 13 and x <= 19 {
        "reset"
    } else if y == 6 and x >= 21 and x <= 26 {
        "hint"
    } else if y == 6 and x >= 28 and x <= 33 {
        "undo"
    } else if y == 6 and x >= 35 and x <= 40 {
        "next"
    } else {
        "nowhere"
    }
}

## A decimal digit at `index`; 99 when it is not a digit.
digit_at : List(U8), U64 -> U64
digit_at = |bytes, index|
    match List.get(bytes, index) {
        Ok(d) => if d >= 48 and d <= 57 { d.to_u64() - 48 } else { 99 }
        Err(_) => 99
    }

twenty_zeros : List(U8)
twenty_zeros = Str.to_utf8("00000000000000000000")

## The `count`-digit number at `start`; 0 when any of it is not a digit.
number_at : List(U8), U64, U64 -> U64
number_at = |bytes, start, count| {
    offsets = List.map_with_index(List.drop_last(twenty_zeros, 20 - count), |_z, i| i)
    digits = List.map(offsets, |i| digit_at(bytes, start + i))
    if List.all(digits, |d| d <= 9) {
        List.fold(digits, 0, |acc, d| acc * 10 + d)
    } else {
        0
    }
}

## `n` in decimal, padded with zeros to `count` digits.

# --- expects ---------------------------------------------------------------
run : U64, List(Str) -> Model
run = |seed, inputs| List.fold(inputs, init(seed), |m, ev| update(m, 1, ev))

expect init(3).phase == "roll" and init(3).dice == [] and init(3).x_off == 0 and init(3).o_bar == 0
expect view(init(3)) == "13  14  15  16  17  18  19  20  21  22  23  24  \nX5  .   .   .   O3  .   O5  .   .   .   .   X2  \nO5  .   .   .   X3  .   X5  .   .   .   .   O2  \n12  11  10  9   8   7   6   5   4   3   2   1   \nbar X0 O0  off X0 O0\ndice -\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=off\nturn X next=roll\nGOAL bear off 15, first to 5 | leader tied pip X167 O167 | score X0 O0\nButtons: [roll] [hint] [auto] [cpu] [reset] [help]"

# A roll shows the dice and the legal moves; anything else is ignored.
expect view(run(3, ["roll"])) == "13  14  15  16  17  18  19  20  21  22  23  24  \nX5  .   .   .   O3  .   O5  .   .   .   .   X2  \nO5  .   .   .   X3  .   X5  .   .   .   .   O2  \n12  11  10  9   8   7   6   5   4   3   2   1   \nbar X0 O0  off X0 O0\ndice 4 1\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=off\nturn X next=move\nmoves 24/20 24/23 13/9 8/4 8/7 6/2 6/5\nGOAL bear off 15, first to 5 | leader tied pip X167 O167 | score X0 O0\nButtons: [24/20] [24/23] [13/9] [8/4] [8/7] [6/2] [6/5] [hint] [auto] [undo] [cpu] [reset] [help]"
expect run(3, ["roll", "1/off"]).notice == 1 and run(3, ["roll", "1/off"]).x == start_x and run(3, ["roll", "bar/22"]).notice == 1
expect run(3, ["roll", "roll"]).notice == 14 and run(3, ["roll", "24/"]).notice == 1 and run(3, ["roll", "25/20"]).dice == [4, 1]
expect run(3, ["24/18"]).notice == 3 and run(3, ["bar/22"]).x == start_x and Str.contains(view(run(3, ["24/18"])), "ERROR roll first")
expect view(run(3, ["roll", "24/20"])) == "13  14  15  16  17  18  19  20  21  22  23  24  \nX5  .   .   .   O3  .   O5  X1  .   .   .   X1  \nO5  .   .   .   X3  .   X5  .   .   .   .   O2  \n12  11  10  9   8   7   6   5   4   3   2   1   \nbar X0 O0  off X0 O0\ndice 1\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=off\nturn X next=move\nmoves 24/23 8/7 6/5\nGOAL bear off 15, first to 5 | leader X pip X163 O167 | score X0 O0\nButtons: [24/23] [8/7] [6/5] [hint] [auto] [undo] [cpu] [reset] [help]"

# Seed 118 played by always taking the first legal move: a blot is hit to
# the bar, which has to come back in before anything else moves.
game : List(Str)
game = ["roll", "24/23", "24/20", "roll", "1/4", "1/7", "roll", "23/22", "13/10", "roll", "4/10", "10/16", "12/18", "12/18", "roll", "bar/22", "22/20", "roll", "7/12", "12/17", "12/17", "12/17", "roll", "22/20", "20/16", "roll", "bar/1", "1/2", "2/3", "3/4", "roll", "16/15", "15/13", "roll", "4/9", "9/11", "roll", "20/16", "20/14", "roll", "11/14", "12/15", "14/17", "15/18", "roll", "bar/22", "16/13", "13/10", "13/10", "roll", "17/20", "17/21", "roll", "22/16", "16/11", "roll", "17/22", "17/23", "roll", "13/8", "13/7", "roll", "17/23", "17/18", "roll", "13/12", "13/12", "12/11", "12/11", "roll", "17/23", "18/19", "roll", "11/8", "11/10", "roll", "18/20", "18/23", "roll", "11/9", "10/9", "roll", "18/22", "19/21", "roll", "10/5", "10/4", "roll", "19/off", "19/off", "19/off", "19/off", "roll", "9/4", "9/4", "8/3", "8/3", "roll", "19/23", "20/23", "roll", "8/5", "8/4", "roll", "20/23", "21/off", "roll", "8/6", "7/1", "roll", "21/off", "22/off", "roll", "6/2", "6/1", "roll", "22/23", "23/off", "roll", "6/3", "6/4", "roll", "23/off", "23/off", "roll", "6/2", "6/1", "roll", "23/off", "23/24", "roll", "5/3", "5/1", "roll", "23/off", "23/off", "roll", "4/3", "4/3", "4/3", "4/3", "roll", "23/off", "24/off"]

played : U64 -> Model
played = |n| run(118, List.take_first(game, n))

expect played(11).x_bar + played(11).o_bar == 1 and played(10).x_bar + played(10).o_bar == 0
expect view(played(15)) == "13  14  15  16  17  18  19  20  21  22  23  24  \nX4  .   .   O1  O3  O2  O5  X1  .   X1  .   .   \nO3  .   .   .   X3  O1  X5  .   .   .   .   .   \n12  11  10  9   8   7   6   5   4   3   2   1   \nbar X1 O0  off X0 O0\ndice 3 2\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=off\nturn X next=move\nmoves bar/22 bar/23\nGOAL bear off 15, first to 5 | leader O pip X173 O134 | score X0 O0\nButtons: [bar/22] [bar/23] [hint] [auto] [undo] [cpu] [reset] [help]"
expect played(16).x_bar + played(16).o_bar == 0

# A higher die bears off the furthest checker when none sits further out.
expect view(played(105)) == "13  14  15  16  17  18  19  20  21  22  23  24  \n.   .   .   .   .   .   .   .   O2  O2  O7  .   \n.   .   .   .   X1  X1  X5  X2  X4  X2  .   .   \n12  11  10  9   8   7   6   5   4   3   2   1   \nbar X0 O0  off X0 O4\ndice 6\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=off\nturn O next=move\nmoves 21/off\nGOAL bear off 15, first to 5 | leader O pip X77 O28 | score X0 O0\nButtons: [21/off] [hint] [auto] [undo] [cpu] [reset] [help]"
expect Str.starts_with(snapshot(played(106)), "Xr-0000000000204020501010000000000000000000000000000000000000000000000000000000000000000000000000102070000000005000773206528348832701700000000000000000118") and restore(snapshot(played(106))) == played(106)

# A roll with no legal move passes the turn and says so.
expect view(run(81, ["roll", "24/18", "24/18", "13/7", "13/7", "roll", "1/5", "1/2", "roll", "18/15", "15/14", "roll", "2/3", "5/9", "roll", "18/15", "15/10", "roll", "3/4", "4/5", "9/10", "10/11", "roll"])) == "13  14  15  16  17  18  19  20  21  22  23  24  \nX3  X1  .   .   O3  .   O5  .   .   .   .   .   \nO5  O1  .   .   X3  X2  X5  O1  .   .   .   .   \n12  11  10  9   8   7   6   5   4   3   2   1   \nbar X1 O0  off X0 O0\ndice -\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=off\nturn O next=roll (X could not move)\nGOAL bear off 15, first to 5 | leader X pip X146 O153 | score X0 O0\nButtons: [roll] [hint] [auto] [undo] [cpu] [reset] [help]"

# The whole game: O bears off all fifteen before X bears off any.
whole : Model
whole = run(118, game)

expect whole.winner == "O" and whole.phase == "over" and whole.o_off == 15 and whole.x_off == 0
expect view(whole) == "13  14  15  16  17  18  19  20  21  22  23  24  \n.   .   .   .   .   .   .   .   .   .   .   .   \n.   .   .   .   .   .   .   .   X1  X8  X2  X4  \n12  11  10  9   8   7   6   5   4   3   2   1   \nbar X0 O0  off X0 O15\ndice -\n[roll] [cpu] [reset] [hint] [undo] [next] cpu=off\nwinner=O gammon\nGOAL bear off 15, first to 5 | leader O pip X36 O0 | score X0 O2 grade=A\nButtons: [next] [rematch] [cpu] [reset] [help]"
expect update(whole, 1, "roll").notice == 4 and update(whole, 1, "roll").winner == "O" and update(update(whole, 1, "reset"), 1, "reset").winner == "" and update(update(whole, 1, "reset"), 1, "reset").o_points == 0 and update(update(whole, 1, "reset"), 1, "reset").seed != 118 and update(update(whole, 1, "reset"), 1, "reset").notice == 15 and update(whole, 1, "reset").notice == 8 and update(whole, 1, "reset").winner == "O"
expect Str.contains(records(whole), "\"summary\":\"O wins (gammon)\"") and Str.contains(records(whole), "\"outcome\":\"O\"")
expect Str.contains(records(run(3, ["roll"])), "\"summary\":\"In progress (off X 0, O 0)\"")

# Snapshots round-trip, and states play could not leave restore a new game.
expect Str.starts_with(snapshot(run(3, ["roll"])), "Xm-2410000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003")
expect restore(snapshot(init(3))) == init(3) and restore(snapshot(run(3, ["roll"]))) == run(3, ["roll"])
expect restore(snapshot(played(11))) == played(11) and restore(snapshot(played(15))) == played(15)
expect restore(snapshot(run(81, ["roll", "24/18", "24/18", "13/7", "13/7", "roll", "1/5", "1/2", "roll", "18/15", "15/14", "roll", "2/3", "5/9", "roll", "18/15", "15/10", "roll", "3/4", "4/5", "9/10", "10/11", "roll"]))) == run(81, ["roll", "24/18", "24/18", "13/7", "13/7", "roll", "1/5", "1/2", "roll", "18/15", "15/14", "roll", "2/3", "5/9", "roll", "18/15", "15/10", "roll", "3/4", "4/5", "9/10", "10/11", "roll"])
expect restore(snapshot(whole)) == whole
expect restore("<<<malformed-not-json-snapshot>>>") == init(0)
expect List.all(["Xz-2410000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003", "Zm-2410000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003", "XmX2410000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003", "Xm-0410000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003", "Xm-2417000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003", "Xm-2410001000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003", "Xm-2410001000000000400030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000345897896187325561800000000000000000003", "Xm-2410000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000010345897896187325561800000000000000000003", "Xo-0000000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000000000000000000000500000000000000000005", "Xr-2340000000000000500030000000005000000000000000000000202000000000000000000000500000000030005000000000000000000000000000000000000000500000000000000000005"], |text| restore(text) == init(0))

## Pointer clicks: [roll] rolls; a point picks a checker and a second click
## moves it; a point with no move drops the pick.
click_release = |x, y| "{\"button\":\"primary\",\"environment\":\"android\",\"event\":\"release\",\"held_duration_ms\":100,\"is_click\":true,\"pointer_id\":0,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
press_at = "{\"environment\":\"android\",\"event\":\"press\",\"pointer_id\":0,\"type\":\"pointer\",\"x\":2,\"y\":6}"

expect update(init(3), 1, click_release("2", "6")) == run(3, ["roll"]) and update(init(3), 1, press_at) == init(3)
expect update(run(3, ["roll"]), 1, click_release("45", "1")).selected == 24
expect Str.contains(view(update(run(3, ["roll"]), 1, click_release("45", "1"))), "next=move from 24")
expect List.fold([click_release("45", "1"), click_release("29", "1")], run(3, ["roll"]), |m, ev| update(m, 1, ev)) == run(3, ["roll", "24/20"])
expect List.fold([click_release("45", "1"), click_release("41", "2")], run(3, ["roll"]), |m, ev| update(m, 1, ev)).selected == 0 and List.fold([click_release("45", "1"), click_release("41", "2")], run(3, ["roll"]), |m, ev| update(m, 1, ev)).notice == 1
expect restore(snapshot(update(run(3, ["roll"]), 1, click_release("45", "1")))) == update(run(3, ["roll"]), 1, click_release("45", "1"))
expect List.fold([click_release("2", "4"), click_release("37", "1")], played(15), |m, ev| update(m, 1, ev)) == played(16)

# Solo CPU mode: "cpu" toggles O over to the CPU, which rolls and plays
# its whole turn inside the update that hands the turn over, so play
# comes straight back to X. Reset keeps the setting.
expect run(3, ["cpu"]).cpu and !run(3, ["cpu", "cpu"]).cpu and run(3, ["cpu", "cpu"]) == init(3)
expect Str.contains(view(run(3, ["cpu"])), "[roll] [cpu] [reset] [hint] [undo] [next] cpu=on") and Str.contains(view(init(3)), "[roll] [cpu] [reset] [hint] [undo] [next] cpu=off")
expect run(3, ["cpu", "roll"]).turn == "X" and run(3, ["cpu", "roll"]).dice == [4, 1]
expect {
    replied = run(3, ["cpu", "roll", "24/20", "6/5"])
    replied.cpu and replied.turn == "X" and replied.phase == "roll" and replied.dice == [] and replied.o != start_o
}
expect {
    handed_over = run(3, ["roll", "24/20", "6/5", "cpu"])
    handed_over.cpu and handed_over.turn == "X" and handed_over.phase == "roll"
}
expect run(3, ["cpu", "roll", "reset", "reset"]).cpu and run(3, ["cpu", "roll", "reset", "reset"]).x == start_x and run(3, ["cpu", "roll", "reset", "reset"]).seed != 3 and run(3, ["cpu", "roll", "reset"]).notice == 8
expect update(init(3), 1, click_release("9", "6")) == run(3, ["cpu"])
expect List.fold([click_release("16", "6"), click_release("16", "6")], run(3, ["cpu", "roll"]), |m, ev| update(m, 1, ev)).cpu and List.fold([click_release("16", "6"), click_release("16", "6")], run(3, ["cpu", "roll"]), |m, ev| update(m, 1, ev)).seed != 3 and update(run(3, ["cpu", "roll"]), 1, click_release("16", "6")).notice == 8
expect Str.contains(records(run(3, ["cpu"])), "\"cpu\":\"on\"") and Str.contains(records(init(3)), "\"cpu\":\"off\"")
expect restore(snapshot(run(3, ["cpu"]))) == run(3, ["cpu"])
expect List.len(Str.to_utf8(snapshot(run(3, ["cpu"])))) == 155 and List.len(Str.to_utf8(snapshot(init(3)))) == 154

## A scripted X (always the first legal move) against the CPU plays a
## whole game to a winner; the CPU's replies happen inside `update`, so
## each step here is one X roll or move.
auto_play : Model, U64 -> Model
auto_play = |model, fuel|
    if fuel == 0 or model.winner != "" {
        model
    } else {
        next = if model.phase == "roll" {
            update(model, 1, "roll")
        } else {
            match List.first(legal(model)) {
                Ok(mv) => update(model, 1, move_text(mv))
                Err(_) => update(model, 1, "roll")
            }
        }
        auto_play(next, fuel - 1)
    }

expect {
    done = auto_play(run(118, ["cpu"]), 2000)
    done.winner != "" and done.phase == "over" and off_of(done, done.winner) == 15
}

# Resume from a mid-game checkpoint: the rest of the game rolls the same
# dice as the game played straight through.
expect {
    restored = restore(snapshot(played(70)))
    finished = List.fold(List.drop_first(game, 70), restored, |m, ev| update(m, 1, ev))
    restored == played(70) and finished == whole and records(finished) == records(whole)
}

# Arcade-quarter pass: hint, undo, next/rematch, score/grade, danger.
expect Str.contains(view(run(3, ["hint"])), "hint: roll") and run(3, ["hint"]).x == start_x
expect Str.contains(view(run(3, ["roll", "hint"])), "hint: 24/20 (advance the furthest checker; hint/auto left 2)") and run(3, ["roll", "hint"]).dice == [4, 1]
expect {
    undone = run(3, ["roll", "24/20", "undo"])
    undone.phase == "roll" and undone.dice == [] and undone.x == start_x and undone.notice == 7 and update(undone, 1, "roll").dice == [4, 1]
}
expect run(3, ["undo"]).notice == 5 and Str.contains(view(run(3, ["undo"])), "ERROR nothing to undo")
expect {
    undone_round = run(3, ["cpu", "roll", "24/20", "6/5", "undo"])
    undone_round.cpu and undone_round.turn == "X" and undone_round.phase == "roll" and undone_round.o == start_o and undone_round.x == start_x
}
expect whole.o_points == 2 and whole.x_points == 0 and grade(whole) == "A" and Str.contains(records(whole), "\"grade\":\"A\"")
expect {
    rematch = update(whole, 1, "next")
    rematch.winner == "" and rematch.phase == "roll" and rematch.o_points == 2 and rematch.x == start_x and rematch.seed != 118 and rematch.undo_to == ""
}
expect run(3, ["next"]).notice == 6 and update(whole, 1, "rematch").o_points == 2
expect Str.contains(view({ ..whole, winner: "", phase: "roll", o_off: 12 }), "DANGER O 12/15 off")
expect pip(init(3), "X") == 167 and pip(init(3), "O") == 167 and leader(init(3)) == "tied"
expect update(run(3, ["roll"]), 1, click_release("23", "6")).notice == 2
expect update(run(3, ["roll", "24/20"]), 1, click_release("30", "6")).phase == "roll"
expect update(whole, 1, click_release("37", "6")).o_points == 2 and update(whole, 1, click_release("37", "6")).phase == "roll"
expect restore(snapshot(run(3, ["roll", "hint"]))) == run(3, ["roll", "hint"]) and restore(snapshot(whole)) == whole
expect restore(snapshot(update(whole, 1, "next"))) == update(whole, 1, "next")

# Lane XJ pass: canonical commands, extra-word rejection, help, deck
# buttons, hint limit, reset confirmation, final endings, match end.
expect run(3, [" Roll "]).dice == [4, 1] and run(3, ["roll", "24 / 20"]) == run(3, ["roll", "24/20"])
expect List.fold(["BAR / 22"], played(15), |m, ev| update(m, 1, ev)) == played(16)
expect run(3, ["reset junk"]).notice == 9 and run(3, ["reset junk"]).x == start_x and run(3, ["roll", "hint junk"]).notice == 9 and run(3, ["roll", "hint junk"]).hints == 0
expect run(3, ["xyz"]).notice == 9 and Str.contains(view(run(3, ["xyz"])), "ERROR unknown command") and run(3, [""]).notice == 9
expect run(3, ["help"]).notice == 12 and Str.contains(view(run(3, ["help"])), "help: roll") and Str.contains(view(init(3)), "Buttons: [roll] [hint] [auto] [cpu] [reset] [help]")
expect Str.contains(view(run(3, ["roll"])), "Buttons: [24/20]") and Str.contains(view(whole), "Buttons: [next] [rematch] [cpu] [reset] [help]") and Str.contains(records(whole), "\"buttons\":[\"next\",\"rematch\"")
expect {
    hinted_out = run(3, ["roll", "hint", "hint", "hint", "hint"])
    hinted_out.hints == 3 and hinted_out.notice == 10 and Str.contains(view(hinted_out), "ERROR no hints/auto left") and List.all(buttons(hinted_out), |b| b != "hint" and b != "auto")
}
expect run(3, ["roll", "24/20", "hint", "undo"]).hints == 1 and run(3, ["hint"]).hints == 0
expect run(3, ["roll", "reset"]).dice == [4, 1] and run(3, ["roll", "reset", "reset"]).x == start_x and run(3, ["roll", "reset", "reset"]).seed != 3 and run(3, ["roll", "reset", "reset"]).notice == 15
expect run(3, ["reset", "hint", "reset"]).notice == 8 and run(3, ["reset", "hint", "reset"]).x == start_x
expect update(whole, 1, "undo").notice == 11 and update(whole, 1, "undo").winner == "O" and update(whole, 1, "undo").o_points == 2
expect update(init(3), 1, click_release("2", "5")).notice == 3 and update(run(3, ["roll"]), 1, click_release("2", "5")).notice == 1
expect Str.contains(view({ ..whole, winner: "", phase: "roll", x_off: 12, o_off: 13 }), "DANGER X 12/15 off | DANGER O 13/15 off")
expect {
    x_end = { ..init(3), phase: "move", dice: [1], x: [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], o: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], x_off: 14 }
    x_won = update(x_end, 1, "1/OFF")
    x_won.winner == "X" and x_won.x_off == 15 and x_won.x_points == 2 and grade(x_won) == "A" and update(x_won, 1, "next").x_points == 2 and update(x_won, 1, "next").winner == ""
}
expect {
    o_end = { ..init(3), turn: "O", phase: "move", dice: [1], x: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], o: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], o_off: 14 }
    o_won = update(o_end, 1, "24/off")
    o_won.winner == "O" and o_won.o_off == 15 and o_won.o_points == 2 and Str.contains(view(o_won), "winner=O gammon")
}
expect {
    match_done = { ..whole, o_points: 5 }
    fresh = update(match_done, 1, "next")
    Str.contains(view(match_done), "match-winner=O") and match_winner(match_done) == "O" and fresh.o_points == 0 and fresh.x_points == 0 and fresh.notice == 13 and fresh.winner == ""
}
expect restore(snapshot(run(3, ["roll", "hint"]))).hints == 1 and Str.contains(records(run(3, ["roll", "hint"])), "\"hints_left\":2")
expect {
    base = snapshot({ ..run(3, ["roll"]), undo_to: "" })
    forged = "${base}0;00000;${snapshot(init(999))}"
    honest = "${base}0;00000;${snapshot(init(3))}"
    restore(forged) == init(0) and restore(honest).undo_to == snapshot(init(3))
}

# Second arcade pass: auto shares the hint budget, undo is capped,
# debt and tier survive reset/restore, reset draws a fresh seed,
# cpu tiers escalate/ease, grade runs to F, junk is ERROR zero-change.
expect run(3, ["auto"]).turn == "O" and run(3, ["auto"]).phase == "roll" and run(3, ["auto"]).hints == 1 and run(3, ["auto"]).notice == 16 and run(3, ["auto"]).dice == []
expect run(3, ["cpu", "auto"]).cpu and run(3, ["cpu", "auto"]).turn == "X" and run(3, ["cpu", "auto"]).phase == "roll" and run(3, ["cpu", "auto"]).hints == 1 and run(3, ["cpu", "auto"]).o != start_o
expect run(3, ["roll", "hint", "hint", "hint", "auto"]).notice == 10 and run(3, ["roll", "hint", "hint", "hint", "auto"]).dice == [4, 1] and run(3, ["auto junk"]).notice == 9 and run(3, ["auto junk"]).hints == 0
expect run(3, ["auto", "undo"]).hints == 1 and run(3, ["auto", "undo"]).undos == 1 and run(3, ["auto", "undo"]).x == start_x and run(3, ["auto", "undo"]).phase == "roll"
expect {
    undo_capped = run(3, ["roll", "24/20", "undo", "roll", "24/20", "undo", "roll", "24/20", "undo", "roll", "24/20", "undo"])
    undo_capped.undos == 3 and undo_capped.notice == 18 and undo_capped.dice == [1] and Str.contains(view(undo_capped), "ERROR no undos left")
}
expect {
    farmed = run(3, ["roll", "hint", "hint", "hint", "reset", "reset"])
    farmed.hints == 3 and farmed.seed != 3 and farmed.notice == 15 and update(farmed, 1, "roll").hints == 3 and List.all(buttons(update(farmed, 1, "roll")), |b| b != "hint" and b != "auto")
}
expect update(run(3, ["roll"]), 1, "xyz junk") == { ..run(3, ["roll"]), notice: 9 } and Str.contains(view(update(run(3, ["roll"]), 1, "xyz junk")), "ERROR unknown command")
expect grade({ ..whole, x_off: 2 }) == "B" and grade({ ..whole, x_off: 5 }) == "C" and grade({ ..whole, x_off: 9 }) == "D" and grade({ ..whole, x_off: 12 }) == "E" and grade({ ..whole, x_off: 14 }) == "F"
expect {
    x_end = { ..init(3), cpu: Bool.True, phase: "move", dice: [1], x: [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], o: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], x_off: 14 }
    x_won = update(x_end, 1, "1/off")
    x_won.winner == "X" and x_won.cpu_tier == 2 and update(x_won, 1, "next").cpu_tier == 2 and restore(snapshot(x_won)) == x_won and Str.contains(view(x_won), "cpu=on tier=2")
}
expect {
    o_end = { ..init(3), cpu: Bool.True, turn: "O", phase: "move", dice: [1], x: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], o: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], o_off: 14 }
    o_won = update(o_end, 1, "24/off")
    o_won.winner == "O" and o_won.cpu_tier == 0 and update(o_won, 1, "next").cpu_tier == 0 and restore(snapshot(o_won)) == o_won
}
expect {
    easy_board = { ..init(3), cpu: Bool.True, cpu_tier: 0, turn: "O", phase: "move", dice: [3], x: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], o: [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] }
    cpu_pick(easy_board) == { src: 8, dst: 11 } and cpu_pick({ ..easy_board, cpu_tier: 1 }) == { src: 10, dst: 13 }
}
expect {
    hard_board = { ..init(3), cpu: Bool.True, cpu_tier: 2, turn: "O", phase: "move", dice: [3], x: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], o: [0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] }
    cpu_pick({ ..hard_board, cpu_tier: 1 }) == { src: 8, dst: 11 } and cpu_pick(hard_board) == { src: 9, dst: 12 }
}
expect {
    cpu_rest = { ..run(3, ["roll", "24/20", "6/5"]), cpu: Bool.True }
    buttons(cpu_rest) == ["cpu", "reset", "help"] and update(cpu_rest, 1, "hint").notice == 17 and update(cpu_rest, 1, "hint").hints == 0 and update(cpu_rest, 1, "auto").notice == 17 and update(cpu_rest, 1, "auto").hints == 0
}
expect {
    debt = { ..run(3, ["roll", "hint"]), cpu_tier: 2, undos: 2, undo_to: snapshot({ ..init(3), cpu_tier: 2 }) }
    reset_debt = List.fold(["reset", "reset"], debt, |m, ev| update(m, 1, ev))
    restore(snapshot(debt)) == debt and reset_debt.hints == 1 and reset_debt.undos == 2 and reset_debt.cpu_tier == 2 and Str.contains(records(debt), "\"cpu_tier\":2") and Str.contains(records(debt), "\"undos_left\":1")
}
expect {
    base = snapshot({ ..run(3, ["roll"]), undo_to: "" })
    mid_suffix = "${base}0;0000021;${snapshot(init(3))}"
    restore(mid_suffix).hints == 1 and restore(mid_suffix).cpu_tier == 1 and restore(mid_suffix).undos == 0 and restore(mid_suffix).undo_to == snapshot(init(3))
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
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
