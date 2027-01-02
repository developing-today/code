import lib.Ui
import lib.Line
import lib.RocJson
import rng.Rng
import lib.RocList
import lib.RocText
import kit.Panel
import primitives.Cohort

## mexican-train: Mexican Train dominoes with a double-twelve set for two to
## four seats, personal trains, the Mexican train, train markers, doubles
## that must be covered and pip scores where the lowest total wins.
##
## Pure and deterministic: each round's boneyard is shuffled from the match
## seed and the round number, never from a clock, so the same commands give
## the same game on every platform.
##
## - A double-twelve set has 91 tiles. Round one starts from the 12-12 in
##   the centre, round two from the 11-11, and so on down to the 0-0 in
##   round thirteen. A match has thirteen rounds unless `new` asks for fewer.
## - Each seat draws fifteen tiles; the rest is the boneyard. The first seat
##   to play moves on by one each round.
## - Every seat owns a train that starts at the centre double, and there is
##   one Mexican train (`mex`) that anyone may play on. A seat may always
##   play on its own train, on the Mexican train, and on any other seat's
##   train that carries a marker.
## - A turn plays one tile whose end matches the end of a train. A double
##   must be covered before any other tile is played anywhere, and the seat
##   that played it plays again to cover it.
## - A seat with no play draws one tile; if it still cannot play it passes
##   and puts a marker on its own train, which stays open until that seat
##   plays on it again. With an empty boneyard a seat with no play passes
##   at once.
## - The round ends when a seat plays its last tile, or when the boneyard
##   is empty and no seat can play. Every seat adds the pips left in its
##   hand to its score. After the last round the lowest total wins; equal
##   lowest totals tie.
## - Every view is a projection for one viewer, picked with `as`. A seat
##   sees only its own hand; a spectator sees no hand. The trains, markers
##   and tile counts are public. Records carry no hidden tile.
## - `solo` (or `cpu`) makes every seat after `p1` a computer seat and puts
##   the viewer on `p1`; `solo` again returns to hotseat. A computer seat
##   chooses from its own hand and the public trains only, and its moves go
##   through the same move list as a human seat's, so snapshots replay a
##   solo match exactly. `hint` names the viewer's best play, `auto` makes
##   it (or draws, or passes), and `next` starts another match once one
##   is done. `rematch` (or `again`) instead escalates the table: two more
##   rounds up to thirteen, then another seat up to four, and the cpu
##   level rises every rematch (level 1 sheds pips greedily, level 2
##   also keeps continuations and clears its marker, level 3 also
##   avoids a double it cannot cover; every level reads only its own
##   hand and the public trains). A p1 win streak carries across `next`
##   and `rematch`, but `reset` abandons the match and breaks it, so a
##   losing table or an unloved deal cannot be redealt for the streak.
##   `solo` locks once a move is made or another seat's hand has been
##   viewed, so a cpu hand cannot be peeked at first. Hints are capped
##   at three a seat a round,
##   hint text is redacted from records and snapshots, and hint/auto
##   help lowers the p1 grade (S/A/B/C win, C/D tie, D/F loss). The
##   view carries GOAL and DANGER lines and a state-aware
##   `Buttons: [...]` row whose labels work typed verbatim in any
##   case; extra words and every other rejection explain themselves.
##   Word aliases (`put`, `skip`, `mexican`, `watch`, `?`, tiles like
##   `12/5`) are canonicalised before they reach the move list, so
##   snapshots only ever hold canonical moves, and forged snapshot
##   counters (streak, steps, hints, autos, message) are bounded.

Model : {
    difficulty : Str,
    seed : U64,
    players : U64,
    rounds : U64,
    round : U64,
    boneyard : List(U64),
    hands : List(List(U64)),
    trains : List(List(Str)),
    ends : List(U64),
    open : List(Bool),
    pending : U64,
    drew : Bool,
    phase : Str,
    turn : U64,
    scores : List(U64),
    winner : U64,
    viewer : Str,
    moves : List(Str),
    journal : List(Str),
    steps : U64,
    last_msg : Str,
    cpu : Bool,
    cpu_level : U64,
    peeked : Bool,
    streak : U64,
    hint_pack : U64,
    hint_total : U64,
    autos : U64,
}

App := {}.{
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

seat_names : List(Str)
seat_names = ["p1", "p2", "p3", "p4"]

max_seats : U64
max_seats = 4

max_rounds : U64
max_rounds = 13

hand_size : U64
hand_size = 15

max_journal : U64
max_journal = 200

max_moves : U64
max_moves = 20000

## No tile, no train.
none : U64
none = 999

init : U64 -> Model
init = |seed| {
    r = seed % 1000000007
    new_match(if r == 0 { 1 } else { r }, 2, max_rounds, "p1")
}

new_match : U64, U64, U64, Str -> Model
new_match = |seed, players, rounds, viewer| {
    blank = {
        difficulty: "normal",
        seed: seed,
        players: players,
        rounds: rounds,
        round: 0,
        boneyard: [],
        hands: [],
        trains: [],
        ends: [],
        open: [],
        pending: none,
        drew: Bool.False,
        phase: "play",
        turn: 0,
        scores: List.repeat(0, players),
        winner: none,
        viewer: viewer,
        moves: [],
        journal: [],
        steps: 0,
        last_msg: "",
        cpu: Bool.False,
        cpu_level: 1,
        peeked: viewer != "p1" and viewer != "spectator",
        streak: 0,
        hint_pack: 0,
        hint_total: 0,
        autos: 0,
    }
    deal(blank)
}

wants : Model -> Str
wants = |_model| "{}"

# --- Tiles -------------------------------------------------------------------

## A tile is `high * 13 + low` with `high >= low`.
high : U64 -> U64
high = |tile| tile / 13

low : U64 -> U64
low = |tile| tile % 13

pips : U64 -> U64
pips = |tile| high(tile) + low(tile)

is_double : U64 -> Bool
is_double = |tile| high(tile) == low(tile)

make_tile : U64, U64 -> U64
make_tile = |a, b| if a >= b { a * 13 + b } else { b * 13 + a }

## The 91 tiles of a double-twelve set.
all_tiles : List(U64)
all_tiles = List.fold(RocList.indices(13), [], |acc, h| List.concat(acc, List.map(RocList.indices(h + 1), |l| h * 13 + l)))

tile_name : U64 -> Str
tile_name = |tile| "${U64.to_str(high(tile))}-${U64.to_str(low(tile))}"

## `12-5` or `5-12`. `none` when it is not a tile.
parse_tile : Str -> U64
parse_tile = |text| {
    dashed = List.fold(["/", ".", ",", "x", ":"], text, |acc, sep| Str.join_with(Str.split_on(acc, sep), "-"))
    parts = Str.split_on(dashed, "-")
    if List.len(parts) != 2 {
        none
    } else {
        a = RocText.digits_u64_or(arg(parts, 0), 12, none)
        b = RocText.digits_u64_or(arg(parts, 1), 12, none)
        if a <= 12 and b <= 12 { make_tile(a, b) } else { none }
    }
}

sort_tiles : List(U64) -> List(U64)
sort_tiles = |hand| List.keep_if(all_tiles, |t| List.contains(hand, t))

hand_pips : List(U64) -> U64
hand_pips = |hand| List.fold(hand, 0.U64, |acc, t| acc + pips(t))

## Does `tile` match a train that ends in `end`?
fits : U64, U64 -> Bool
fits = |tile, end| high(tile) == end or low(tile) == end

other_end : U64, U64 -> U64
other_end = |tile, end| if high(tile) == end { low(tile) } else { high(tile) }

## The tiles in the seeded order for one round, without the centre double.
shuffled : U64, U64, U64 -> List(U64)
shuffled = |seed, round, centre| {
    pool = List.keep_if(all_tiles, |t| t != centre)
    start = { left: pool, out: [], rng: Rng.step(seed * 2654435761 + round * 40503 + 707) }
    done_shuffle = List.fold(pool, start, |acc, _| {
        next = Rng.step(acc.rng)
        n = List.len(acc.left)
        pick = (next / 1024) % n
        tile = List.get(acc.left, pick) ?? 0
        rest = List.concat(List.take_first(acc.left, pick), List.drop_first(acc.left, pick + 1))
        { left: rest, out: List.append(acc.out, tile), rng: next }
    })
    done_shuffle.out
}

## The pip of the centre double in `round`: 12 in round one, down to 0.
centre_pip : U64 -> U64
centre_pip = |round| if round >= max_rounds { 0 } else { max_rounds - round }

## The seat that plays first in `round`.
leader_of : U64, U64 -> U64
leader_of = |players, round| if round == 0 { 0 } else { (round - 1) % players }

## Deal the next round: fifteen tiles to each seat from the shuffled set,
## the centre double in the middle and every train starting at its pip.
## The journal drops the lines that name a tile (a play, or the centre a
## round started from): the set is redealt, so a tile that was public
## last round may be hidden in a hand or the boneyard now, and neither
## the view nor the records may name a hidden tile. Draws, passes and
## round scores name no tile and stay as the match history. The round's
## hint allowance is refreshed.
deal : Model -> Model
deal = |model| {
    round = model.round + 1
    c = centre_pip(round)
    deck = shuffled(model.seed, round, make_tile(c, c))
    n = model.players
    lead = leader_of(n, round)
    hands = List.map(RocList.indices(n), |s| sort_tiles(List.sublist(deck, { start: s * hand_size, len: hand_size })))
    base = {
        ..model,
        journal: List.keep_if(model.journal, |line| !(Str.contains(line, " plays ")) and !(Str.contains(line, "starts from the"))),
        round: round,
        boneyard: List.drop_first(deck, n * hand_size),
        hands: hands,
        trains: List.repeat([], n + 1),
        ends: List.repeat(c, n + 1),
        open: List.repeat(Bool.False, n),
        pending: none,
        drew: Bool.False,
        hint_pack: 0,
        phase: "play",
        turn: lead,
    }
    logged = log(base, "round ${U64.to_str(round)} starts from the ${tile_name(make_tile(c, c))}")
    { ..logged, last_msg: "DEAL round ${U64.to_str(round)} centre ${tile_name(make_tile(c, c))} TURN ${seat_name(lead)}" }
}

# --- Command dispatch --------------------------------------------------------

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
        Ok(id_diff_d) => { ..m, difficulty: id_diff_d }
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
id_raw_update = |model, _pid, raw| {
    parsed = Line.parse_line(lower_ascii(raw))
    verb = canonical_verb(parsed.command)
    watching = parsed.command == "watch" or parsed.command == "spectate"
    args = if watching { ["spectator"] } else { parsed.args }
    acted = if verb == "" {
        fail(model, "empty_command")
    } else if extra_args(verb, args) or (watching and !(List.is_empty(parsed.args))) {
        fail(model, "extra_args")
    } else {
        match verb {
            "as" => handle_as(model, arg(args, 0))
            "play" => act(model, acting_seat(model), Str.join_with(List.prepend(args, "play"), " "))
            "draw" => act(model, acting_seat(model), "draw")
            "pass" => act(model, acting_seat(model), "pass")
            "solo" => handle_solo(model)
            "cpu" => handle_solo(model)
            "hint" => handle_hint(model)
            "auto" => handle_auto(model)
            "next" => handle_next(model)
            "rematch" => handle_rematch(model)
            "reset" => handle_reset(model)
            "new" => handle_new(model, args)
            "help" => { ..model, last_msg: help_text }
            "quit" => { ..model, last_msg: "BYE mexican-train" }
            _ => { ..model, last_msg: "ERROR: unknown_command ${Line.format_line(parsed.command)} - type help for the commands that work now" }
        }
    }
    next = maybe_drive(acted, verb)
    if verb == "" or Str.starts_with(next.last_msg, "ERROR") { next } else { { ..next, steps: next.steps + 1 } }
}

## Commands are case-insensitive: canonicalise before dispatch so the
## button labels, the text box and the terminal all drive the same tape
## typed exactly, in any case (`SOLO`, `Play 12-3 MEX`, `Hint`).
lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) ?? text

## Words a command does not take are a rejection with a reason, never
## silently ignored (`draw now`, `play 12-3 mex please`).
extra_args : Str, List(Str) -> Bool
extra_args = |verb, args| {
    n = List.len(args)
    if verb == "play" {
        n > 2
    } else if verb == "as" {
        n > 1
    } else if verb == "new" {
        n > 3
    } else if List.any(["draw", "pass", "solo", "cpu", "hint", "auto", "next", "rematch", "reset", "help", "quit"], |c| c == verb) {
        n > 0
    } else {
        Bool.False
    }
}

## Word aliases for the canonical commands, so a typed `put`, `skip` or
## `again` lands in the move list and the journal as `play`, `pass` or
## `rematch` and snapshots never have to know the aliases existed.
canonical_verb : Str -> Str
canonical_verb = |word| {
    if word == "put" or word == "place" or word == "lay" or word == "drop" {
        "play"
    } else if word == "d" {
        "draw"
    } else if word == "skip" {
        "pass"
    } else if word == "suggest" {
        "hint"
    } else if word == "autopilot" {
        "auto"
    } else if word == "again" or word == "replay" {
        "rematch"
    } else if word == "restart" {
        "reset"
    } else if word == "single" {
        "solo"
    } else if word == "computer" {
        "cpu"
    } else if word == "watch" or word == "spectate" {
        "as"
    } else if word == "h" or word == "?" or word == "commands" {
        "help"
    } else {
        word
    }
}

help_text : Str
help_text = "COMMANDS: solo (before the first move and before viewing another hand) | as p1|p2|p3|p4|spectator (watch) | play <tile> [mine|mex|mexican|p1..p4] (put) | draw (d) | pass (skip) | hint (3 per seat per round) | auto (lowers the grade) | rematch (again, escalates table and cpu level) | next | reset (restart: same table and cpu level, seed+1, streak broken) | new <seed> [players 2-4] [rounds 1-13] | help (?) | quit. Buttons row labels work typed exactly, any case. Tiles are two pips: 12-5 or 12/5; lowest total wins"

## After a move that can hand the table to a computer seat, let the
## computer seats play until the human is needed again. A command that
## only set the table up keeps its own message in front.
maybe_drive : Model, Str -> Model
maybe_drive = |model, command| {
    drives = List.any(["play", "draw", "pass", "auto", "solo", "cpu", "new", "next", "rematch", "reset"], |c| c == command)
    if drives and model.cpu and !(Str.starts_with(model.last_msg, "ERROR")) {
        driven = drive_cpu(model, 500)
        setup = List.any(["solo", "cpu", "new", "next", "rematch", "reset"], |c| c == command)
        if setup and driven.last_msg != model.last_msg {
            { ..driven, last_msg: "${model.last_msg}; ${driven.last_msg}" }
        } else {
            driven
        }
    } else {
        model
    }
}

## Solo is a setup choice, locked once a move is made or another
## seat's hand has been viewed (`peeked`): toggling it mid-match
## would let a viewer turn the cpu off and then look at a computer
## hand, and turning it on after reading the hotseat hands would
## deal the cpu a known hand. A fresh deal as p1 clears the lock.
handle_solo : Model -> Model
handle_solo = |model| {
    if !(List.is_empty(model.moves)) {
        fail(model, "solo_locked")
    } else if model.cpu {
        { ..model, cpu: Bool.False, last_msg: "SOLO cpu off: hotseat, every seat is human" }
    } else if model.peeked {
        fail(model, "solo_peeked")
    } else {
        { ..model, cpu: Bool.True, viewer: "p1", last_msg: "SOLO cpu on: you are p1, every other seat is cpu (level ${U64.to_str(model.cpu_level)})" }
    }
}

## Redeal at the same table at any time: players, rounds, cpu mode
## and level and the viewer are kept, the seed moves on by one so a
## known deal cannot be replayed, and hint/auto counts start again.
## Resetting abandons the match, so the p1 streak breaks: neither a
## losing table nor an unloved deal can be redealt until it suits
## while keeping a streak alive.
handle_reset : Model -> Model
handle_reset = |model| {
    seed = if model.seed + 1 >= 1000000007 { 1 } else { model.seed + 1 }
    fresh = new_match(seed, model.players, model.rounds, model.viewer)
    { ..fresh, cpu: model.cpu, cpu_level: model.cpu_level, last_msg: "RESET same table (${U64.to_str(model.players)} seats, ${U64.to_str(model.rounds)} rounds, cpu level ${U64.to_str(model.cpu_level)}, streak broken); ${fresh.last_msg}" }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.phase != "done" {
        fail(model, "match_not_over")
    } else {
        seed = if model.seed + 1 >= 1000000007 { 1 } else { model.seed + 1 }
        fresh = new_match(seed, model.players, model.rounds, model.viewer)
        { ..fresh, cpu: model.cpu, cpu_level: model.cpu_level, streak: model.streak, last_msg: "NEXT match (cpu level ${U64.to_str(model.cpu_level)}) ${fresh.last_msg}" }
    }
}

## Another match at a bigger table: two more rounds until the full
## thirteen, then one more seat until four, and the cpu level rises
## every rematch (strategy saturates at level 3, the level itself
## keeps counting), so even the full table escalates. Seed, cpu mode,
## viewer and the p1 win streak carry over.
handle_rematch : Model -> Model
handle_rematch = |model| {
    if model.phase != "done" {
        fail(model, "match_not_over")
    } else {
        seed = if model.seed + 1 >= 1000000007 { 1 } else { model.seed + 1 }
        rounds2 = if model.rounds + 2 > max_rounds { max_rounds } else { model.rounds + 2 }
        players2 = if model.rounds >= max_rounds and model.players < max_seats { model.players + 1 } else { model.players }
        fresh = new_match(seed, players2, rounds2, model.viewer)
        level2 = if model.cpu_level >= 99 { 99 } else { model.cpu_level + 1 }
        escalated = rounds2 > model.rounds or players2 > model.players
        note = if escalated { "REMATCH escalated to ${U64.to_str(players2)} seats and ${U64.to_str(rounds2)} rounds, cpu level ${U64.to_str(level2)}" } else { "REMATCH full table: ${U64.to_str(players2)} seats and ${U64.to_str(rounds2)} rounds, cpu level ${U64.to_str(level2)}" }
        { ..fresh, cpu: model.cpu, cpu_level: level2, streak: model.streak, last_msg: "${note}; ${fresh.last_msg}" }
    }
}

handle_as : Model, Str -> Model
handle_as = |model, who_raw| {
    who = if who_raw == "spec" or who_raw == "observer" { "spectator" } else { who_raw }
    if model.cpu and who != "p1" and who != "spectator" {
        fail(model, "cpu_seat_hidden")
    } else if seat_index(who) < model.players or who == "spectator" {
        { ..model, viewer: who, peeked: model.peeked or (who != "p1" and who != "spectator"), last_msg: "VIEWER ${who}" }
    } else {
        fail(model, "invalid_viewer")
    }
}

handle_new : Model, List(Str) -> Model
handle_new = |model, args| {
    seed = RocText.digits_u64_or(arg(args, 0), 12, 0)
    players = if arg(args, 1) == "" { 2 } else { RocText.digits_u64_or(arg(args, 1), 12, 0) }
    rounds = if arg(args, 2) == "" { max_rounds } else { RocText.digits_u64_or(arg(args, 2), 12, 0) }
    if seed == 0 or seed >= 1000000007 {
        fail(model, "invalid_seed")
    } else if players < 2 or players > max_seats {
        fail(model, "invalid_players")
    } else if rounds < 1 or rounds > max_rounds {
        fail(model, "invalid_rounds")
    } else {
        viewer = if model.cpu and model.viewer != "spectator" { "p1" } else if seat_index(model.viewer) < players { model.viewer } else { "p1" }
        fresh = new_match(seed, players, rounds, viewer)
        { ..fresh, cpu: model.cpu, cpu_level: model.cpu_level, last_msg: "NEW match ${fresh.last_msg}" }
    }
}

acting_seat : Model -> U64
acting_seat = |model| seat_index(model.viewer)

## Every rejection keeps its stable code and says what to do instead.
fail : Model, Str -> Model
fail = |model, why| { ..model, last_msg: "ERROR: ${why} - ${explain(why)}" }

explain : Str -> Str
explain = |why| {
    if why == "empty_command" {
        "type help, or a label from the Buttons row"
    } else if why == "extra_args" {
        "that command takes fewer words; type help for its form"
    } else if why == "spectators_cannot_play" {
        "spectators watch only; as p1 (or your seat) to play"
    } else if why == "game_over" {
        "the match is done; rematch escalates, next repeats, reset redeals this table"
    } else if why == "not_your_turn" {
        "another seat is to move; hint says who you are waiting for"
    } else if why == "match_too_long" {
        "the move list is full; reset redeals this table"
    } else if why == "unknown_move" {
        "moves are play <tile> [train], draw and pass"
    } else if why == "unknown_tile" {
        "tiles are two pips 0-12 like 12-5 or 12/5"
    } else if why == "not_in_hand" {
        "that tile is not in your hand; your hand is listed in the view"
    } else if why == "unknown_train" {
        "trains are mine, mex and p1..p4 for seats at this table"
    } else if why == "double_must_be_covered" {
        "a double is waiting; only a tile matching it on that train may be played"
    } else if why == "train_closed" {
        "that train has no marker; play on mine, mex, or an open train"
    } else if why == "does_not_match" {
        "the tile must match the open end shown for that train"
    } else if why == "already_drew" {
        "one draw a turn; play the tile if it fits, otherwise pass"
    } else if why == "has_a_play" {
        "you have a legal play, so draw and pass are closed; hint names it"
    } else if why == "boneyard_empty" {
        "no tiles to draw; pass instead"
    } else if why == "draw_first" {
        "draw once before passing while the boneyard has tiles"
    } else if why == "match_not_over" {
        "next and rematch wait for the last round; reset redeals this table now"
    } else if why == "cpu_seat_hidden" {
        "computer hands stay hidden; view as p1 or spectator"
    } else if why == "invalid_viewer" {
        "viewers are p1..p4 for seats at this table, or spectator"
    } else if why == "invalid_seed" {
        "seed is a whole number from 1 to 1000000006"
    } else if why == "invalid_players" {
        "players is 2, 3 or 4"
    } else if why == "invalid_rounds" {
        "rounds is 1 to 13"
    } else if why == "hint_exhausted" {
        "3 hints a seat a round; the playable line still lists your legal plays"
    } else if why == "solo_peeked" {
        "another hand has been viewed on this deal; as p1, reset for a fresh deal, then solo"
    } else if why == "solo_locked" {
        "solo is set before the first move, so no hand can be peeked at; reset, then solo"
    } else {
        "type help for the commands that work now"
    }
}

## One move by `seat`, written the way it is kept in the move list. An
## accepted move is appended to the list, so a snapshot can replay it.
act : Model, U64, Str -> Model
act = |model, seat, text| {
    words = List.keep_if(Str.split_on(text, " "), |w| w != "")
    verb = arg(words, 0)
    if seat >= model.players {
        fail(model, "spectators_cannot_play")
    } else if model.phase == "done" {
        fail(model, "game_over")
    } else if model.turn != seat {
        fail(model, "not_your_turn")
    } else if List.len(model.moves) >= max_moves {
        fail(model, "match_too_long")
    } else {
        moved = match verb {
            "play" => do_play(model, seat, arg(words, 1), arg(words, 2))
            "draw" => do_draw(model, seat)
            "pass" => do_pass(model, seat)
            _ => fail(model, "unknown_move")
        }
        if Str.starts_with(moved.last_msg, "ERROR") {
            moved
        } else {
            { ..moved, moves: List.append(model.moves, "${seat_name(seat)} ${canonical_move(model, seat, words)}") }
        }
    }
}

## A move as it is kept: canonical tile and train names, so an alias
## typed at the table (`put 12/3 mexican`) replays as `play 12-3 mex`.
canonical_move : Model, U64, List(Str) -> Str
canonical_move = |model, seat, words| {
    tile = parse_tile(arg(words, 1))
    idx = train_index(model, seat, arg(words, 2))
    if arg(words, 0) == "play" and tile < none and arg(words, 2) != "" and idx < none {
        "play ${tile_name(tile)} ${train_name(model, idx)}"
    } else if arg(words, 0) == "play" and tile < none {
        "play ${tile_name(tile)}"
    } else {
        Str.join_with(words, " ")
    }
}

# --- Rules -------------------------------------------------------------------

## The train a name points at: a seat's own, `mex`, or `mine` for the
## seat's own. `none` when there is no such train.
train_index : Model, U64, Str -> U64
train_index = |model, seat, name| {
    if name == "mine" or name == "me" or name == "my" or name == "own" or name == "self" {
        seat
    } else if name == "mex" or name == "mexican" or name == "mexico" or name == "centre" or name == "center" or name == "middle" {
        model.players
    } else if seat_index(name) < model.players {
        seat_index(name)
    } else {
        none
    }
}

train_name : Model, U64 -> Str
train_name = |model, idx| if idx == model.players { "mex" } else { seat_name(idx) }

## May `seat` put a tile on train `idx` now? While a double waits to be
## covered only its train is playable.
may_use : Model, U64, U64 -> Bool
may_use = |model, seat, idx| {
    if model.pending < none {
        idx == model.pending
    } else {
        idx == seat or idx == model.players or bool_at(model.open, idx)
    }
}

legal : Model, U64, U64, U64 -> Bool
legal = |model, seat, tile, idx| idx <= model.players and may_use(model, seat, idx) and fits(tile, at(model.ends, idx))

has_play : Model, U64 -> Bool
has_play = |model, seat| List.any(hand_of(model, seat), |t| List.any(RocList.indices(model.players + 1), |idx| legal(model, seat, t, idx)))

next_seat : Model, U64 -> U64
next_seat = |model, seat| (seat + 1) % model.players

# --- Solo computer seats, hint and auto --------------------------------------

## The best play for `seat` as a command, or "" when it has none.
## Level 1 sheds the most pips, with a small bonus for its own train
## and for a double, neither enough to outweigh a pip. Level 2 also
## values continuations (tiles left that would fit the new end, capped
## so they cannot outweigh a pip) and clearing its own marker. Level
## 3 also refuses a double it cannot cover from its own hand, which
## would force a draw or pass and open its train. Every level reads
## only that seat's hand and the public trains, markers and double:
## no other hand and no boneyard tile is ever consulted. Hint and
## `auto` advise at level 3; a computer seat plays at the match's
## cpu level, which `rematch` raises.
best_play : Model, U64 -> Str
best_play = |model, seat| best_play_level(model, seat, 3)

cpu_best_play : Model, U64 -> Str
cpu_best_play = |model, seat| best_play_level(model, seat, if model.cpu_level >= 3 { 3 } else { model.cpu_level })

best_play_level : Model, U64, U64 -> Str
best_play_level = |model, seat, level| {
    hand = hand_of(model, seat)
    best = List.fold(hand, { score: 0.U64, text: "" }, |acc, tile| {
        List.fold(RocList.indices(model.players + 1), acc, |inner, idx| {
            own_bonus = if idx == seat { 5.U64 } else { 0.U64 }
            continuations = List.fold(hand, 0.U64, |c, t| if t != tile and fits(t, other_end(tile, at(model.ends, idx))) { c + 1 } else { c })
            continuation_bonus = if level >= 2 { (if continuations > 4 { 4.U64 } else { continuations }) * 2 } else { 0.U64 }
            marker_bonus = if level >= 2 and idx == seat and bool_at(model.open, seat) { 6.U64 } else { 0.U64 }
            can_cover = List.any(hand, |t| t != tile and fits(t, high(tile)))
            double_term = if !(is_double(tile)) {
                0.U64
            } else if level >= 3 and can_cover {
                6.U64
            } else if level >= 3 {
                0.U64
            } else {
                3.U64
            }
            double_penalty = if level >= 3 and is_double(tile) and !(can_cover) { 12.U64 } else { 0.U64 }
            score = 100 + pips(tile) * 10 + own_bonus + continuation_bonus + marker_bonus + double_term - double_penalty
            if legal(model, seat, tile, idx) and score > inner.score {
                { score: score, text: "play ${tile_name(tile)} ${train_name(model, idx)}" }
            } else {
                inner
            }
        })
    })
    best.text
}

## How many legal tile-and-train plays `seat` has right now.
legal_count : Model, U64 -> U64
legal_count = |model, seat| List.fold(hand_of(model, seat), 0, |acc, tile| acc + List.fold(RocList.indices(model.players + 1), 0, |inner, idx| if legal(model, seat, tile, idx) { inner + 1 } else { inner }))

## Hints are capped at three a seat a round (packed base-4 in
## `hint_pack`, reset each deal), counted in `hint_total` for the
## grade, and private: records and snapshots redact the hint text.
hint_pow : U64 -> U64
hint_pow = |seat| List.get([1, 4, 16, 64], seat) ?? 1

hints_used_by : Model, U64 -> U64
hints_used_by = |model, seat| (model.hint_pack / hint_pow(seat)) % 4

## What the viewer should do now. Advice on your own turn spends one
## of the round's hints; waiting and match-done notices are free.
handle_hint : Model -> Model
handle_hint = |model| {
    seat = acting_seat(model)
    if model.phase == "done" {
        { ..model, last_msg: "HINT match done; rematch escalates the table, next repeats it, reset redeals it" }
    } else if seat >= model.players or model.turn != seat {
        { ..model, last_msg: "HINT waiting for ${seat_name(model.turn)}" }
    } else if hints_used_by(model, seat) >= 3 {
        fail(model, "hint_exhausted")
    } else {
        used = hints_used_by(model, seat) + 1
        spent = { ..model, hint_pack: model.hint_pack + hint_pow(seat), hint_total: model.hint_total + 1 }
        note = " (hint ${U64.to_str(used)}/3 this round)"
        best = best_play(model, seat)
        if best != "" {
            shed = pips(parse_tile(arg(Str.split_on(best, " "), 1)))
            { ..spent, last_msg: "HINT best play: ${best} (sheds ${U64.to_str(shed)} pips, ${U64.to_str(legal_count(model, seat))} legal plays)${note}" }
        } else if !(model.drew) and !(List.is_empty(model.boneyard)) {
            { ..spent, last_msg: "HINT no play: draw (boneyard ${U64.to_str(List.len(model.boneyard))})${note}" }
        } else {
            { ..spent, last_msg: "HINT no play: pass (your train opens)${note}" }
        }
    }
}

## The viewer makes its best play, or draws, or passes. In cpu mode with
## a computer seat to act, it simply lets the drive below take that turn.
handle_auto : Model -> Model
handle_auto = |model| {
    seat = acting_seat(model)
    if model.phase == "done" {
        fail(model, "game_over")
    } else if model.turn != seat {
        if model.cpu and model.turn != 0 {
            { ..model, last_msg: "AUTO waiting for ${seat_name(model.turn)}" }
        } else if seat >= model.players {
            fail(model, "spectators_cannot_play")
        } else {
            fail(model, "not_your_turn")
        }
    } else {
        best = best_play(model, seat)
        acted = if best != "" {
            act(model, seat, best)
        } else if !(model.drew) and !(List.is_empty(model.boneyard)) {
            act(model, seat, "draw")
        } else {
            act(model, seat, "pass")
        }
        if Str.starts_with(acted.last_msg, "ERROR") {
            acted
        } else {
            { ..acted, autos: acted.autos + 1, last_msg: "AUTO ${acted.last_msg}" }
        }
    }
}

## Let computer seats play until the human seat is needed, the match is
## done, or the fuel runs out. Every computer move goes through `act`, so
## it lands in the move list and a snapshot replays it like any other.
drive_cpu : Model, U64 -> Model
drive_cpu = |model, fuel| {
    if !(model.cpu) or fuel == 0 or model.phase != "play" or model.turn == 0 {
        model
    } else {
        seat = model.turn
        best = cpu_best_play(model, seat)
        move = if best != "" { best } else if !(model.drew) and !(List.is_empty(model.boneyard)) { "draw" } else { "pass" }
        acted = act(model, seat, move)
        if Str.starts_with(acted.last_msg, "ERROR") {
            { ..model, last_msg: acted.last_msg }
        } else {
            drive_cpu(acted, fuel - 1)
        }
    }
}

do_play : Model, U64, Str, Str -> Model
do_play = |model, seat, tile_text, train_text| {
    tile = parse_tile(tile_text)
    hand = hand_of(model, seat)
    idx = if train_text == "" { if model.pending < none { model.pending } else { seat } } else { train_index(model, seat, train_text) }
    if tile == none {
        fail(model, "unknown_tile")
    } else if !(List.contains(hand, tile)) {
        fail(model, "not_in_hand")
    } else if idx == none {
        fail(model, "unknown_train")
    } else if !(may_use(model, seat, idx)) {
        if model.pending < none { fail(model, "double_must_be_covered") } else { fail(model, "train_closed") }
    } else if !(fits(tile, at(model.ends, idx))) {
        fail(model, "does_not_match")
    } else {
        end = at(model.ends, idx)
        out = other_end(tile, end)
        left = List.keep_if(hand, |t| t != tile)
        opened = if idx == seat { RocList.replace_at(model.open, seat, Bool.False) } else { model.open }
        waiting = if is_double(tile) { idx } else { none }
        placed = {
            ..model,
            hands: RocList.replace_at(model.hands, seat, left),
            trains: RocList.replace_at(model.trains, idx, List.append(train_at(model.trains, idx), "${U64.to_str(end)}-${U64.to_str(out)}")),
            ends: RocList.replace_at(model.ends, idx, out),
            open: opened,
            pending: waiting,
            drew: Bool.False,
        }
        said = "${seat_name(seat)} plays ${tile_name(tile)} on ${train_name(model, idx)}"
        logged = log(placed, said)
        left_count = List.len(left)
        note = if left_count == 1 { " WARNING one tile left" } else if left_count == 0 { "" } else { " (${U64.to_str(left_count)} tiles left)" }
        if List.is_empty(left) {
            end_round(logged, "${seat_name(seat)} went out")
        } else if is_double(tile) {
            { ..logged, last_msg: "PLAY ${said} DOUBLE ${seat_name(seat)} covers it${note}" }
        } else {
            nxt = next_seat(model, seat)
            { ..logged, turn: nxt, last_msg: "PLAY ${said}${note} TURN ${seat_name(nxt)}" }
        }
    }
}

do_draw : Model, U64 -> Model
do_draw = |model, seat| {
    if model.drew {
        fail(model, "already_drew")
    } else if has_play(model, seat) {
        fail(model, "has_a_play")
    } else {
        match List.first(model.boneyard) {
            Err(_) => fail(model, "boneyard_empty")
            Ok(tile) => {
                drawn = {
                    ..model,
                    boneyard: List.drop_first(model.boneyard, 1),
                    hands: RocList.replace_at(model.hands, seat, sort_tiles(List.append(hand_of(model, seat), tile))),
                    drew: Bool.True,
                }
                logged = log(drawn, "${seat_name(seat)} draws")
                note = if has_play(drawn, seat) { "a play is open" } else { "still no play: pass" }
                { ..logged, last_msg: "DRAW ${seat_name(seat)} drew a tile; ${note}" }
            }
        }
    }
}

do_pass : Model, U64 -> Model
do_pass = |model, seat| {
    if has_play(model, seat) {
        fail(model, "has_a_play")
    } else if !(model.drew) and !(List.is_empty(model.boneyard)) {
        fail(model, "draw_first")
    } else {
        nxt = next_seat(model, seat)
        passed = { ..model, open: RocList.replace_at(model.open, seat, Bool.True), drew: Bool.False, turn: nxt }
        logged = log(passed, "${seat_name(seat)} passes and opens its train")
        stuck = List.is_empty(model.boneyard) and List.all(RocList.indices(model.players), |s| !(has_play(logged, s)))
        if stuck {
            end_round(logged, "nobody can play")
        } else {
            { ..logged, last_msg: "PASS ${seat_name(seat)} opens its train TURN ${seat_name(nxt)}" }
        }
    }
}

## Score the round: every seat adds the pips left in its hand. Then deal
## the next round or, after the last one, name the lowest total.
end_round : Model, Str -> Model
end_round = |model, why| {
    scores = List.map_with_index(model.scores, |s, i| s + hand_pips(hand_of(model, i)))
    shown = List.map(RocList.indices(model.players), |s| "${seat_name(s)}+${U64.to_str(hand_pips(hand_of(model, s)))}")
    scored = log({ ..model, scores: scores }, "round ${U64.to_str(model.round)}: ${why}, ${Str.join_with(shown, " ")}")
    if model.round >= model.rounds {
        best = List.fold(scores, none, |b, s| if s < b { s } else { b })
        lowest = List.keep_if(RocList.indices(model.players), |s| at(scores, s) == best)
        winner = if List.len(lowest) == 1 { List.first(lowest) ?? none } else { none }
        streak = if winner == 0 { model.streak + 1 } else { 0 }
        result = if winner < none { "${seat_name(winner)} wins by ${U64.to_str(win_margin(scores, winner))}" } else { "tie between ${Str.join_with(List.map(lowest, seat_name), " ")}" }
        done = log({ ..scored, phase: "done", winner: winner, pending: none, streak: streak }, "game over: ${result}")
        { ..done, last_msg: "GAME ${result} ${scores_text(scores)} p1 streak ${U64.to_str(streak)} grade ${grade_letter(done)}; rematch escalates, next repeats, reset redeals" }
    } else {
        dealt = deal(scored)
        { ..dealt, last_msg: "ROUND ${U64.to_str(model.round)} ${why} ${scores_text(scores)} (${leader_line(scored)}) ${dealt.last_msg}" }
    }
}

## How far the winner finished ahead of the next-lowest total.
win_margin : List(U64), U64 -> U64
win_margin = |scores, winner| {
    if winner >= none {
        0
    } else {
        others = List.fold(RocList.indices(List.len(scores)), none, |b, i| if i == winner { b } else if at(scores, i) < b { at(scores, i) } else { b })
        if others >= none or others <= at(scores, winner) { 0 } else { others - at(scores, winner) }
    }
}

scores_text : List(U64) -> Str
scores_text = |scores| Str.join_with(List.map_with_index(scores, |s, i| "${seat_name(i)}=${U64.to_str(s)}"), " ")

# --- Projection ----------------------------------------------------------------

## A train as it stands, its last eight tiles at most.
train_line : Model, U64 -> Str
train_line = |model, idx| {
    train_tiles = train_at(model.trains, idx)
    n = List.len(train_tiles)
    shown = if n > 8 { List.drop_first(train_tiles, n - 8) } else { train_tiles }
    start = if n > 8 { "... ${U64.to_str(n - 8)} more" } else { U64.to_str(centre_pip(model.round)) }
    open_mark = if idx < model.players and bool_at(model.open, idx) { ["open"] } else { [] }
    double_mark = if model.pending == idx { ["double to cover"] } else { [] }
    marks = List.concat(open_mark, double_mark)
    tail = if List.is_empty(marks) { "" } else { " (${Str.join_with(marks, ", ")})" }
    body = if List.is_empty(shown) { "" } else { " ${Str.join_with(shown, " ")}" }
    "${train_name(model, idx)}: ${start} |${body} -> ${U64.to_str(at(model.ends, idx))}${tail}"
}

held_text : Model -> Str
held_text = |model| Str.join_with(List.map(RocList.indices(model.players), |s| "${seat_name(s)}=${U64.to_str(List.len(hand_of(model, s)))}"), " ")

## Who is ahead: the seat or seats on the lowest score.
leader_line : Model -> Str
leader_line = |model| {
    best = List.fold(model.scores, none, |b, s| if s < b { s } else { b })
    lowest = List.keep_if(RocList.indices(model.players), |s| at(model.scores, s) == best)
    names = Str.join_with(List.map(lowest, seat_name), " ")
    if List.len(lowest) == 1 {
        "leader: ${names} (lowest score ${U64.to_str(best)})"
    } else {
        "leaders: ${names} (lowest score ${U64.to_str(best)})"
    }
}

## The finished match as one line, with the way onward.
result_line : Model -> Str
result_line = |model| {
    grade = "grade ${grade_letter(model)} (hints ${U64.to_str(model.hint_total)}, autos ${U64.to_str(model.autos)})"
    if model.winner < none {
        "result: ${seat_name(model.winner)} wins by ${U64.to_str(win_margin(model.scores, model.winner))} (${scores_text(model.scores)}); ${grade}; rematch escalates the table, next repeats it"
    } else {
        "result: tie (${scores_text(model.scores)}); ${grade}; rematch escalates the table, next repeats it"
    }
}

## Grade for p1, the solo seat: a win is graded by margin a round
## (S/A/B/C), dropped a band for any hint or auto help and another
## for heavy help, so farming a result with `auto` cannot grade top;
## a tie is C (D with help), a loss D when close and F when not.
grade_letter : Model -> Str
grade_letter = |model| {
    assist = model.hint_total + model.autos
    if model.phase != "done" {
        "-"
    } else if model.winner == 0 {
        per = win_margin(model.scores, 0) / model.rounds
        base = if per >= 30 { 0 } else if per >= 18 { 1 } else if per >= 8 { 2 } else { 3 }
        penalty = if assist == 0 { 0 } else if assist <= 3 { 1 } else { 2 }
        List.get(["S", "A", "B", "C", "D", "F"], if base + penalty > 5 { 5 } else { base + penalty }) ?? "F"
    } else if model.winner < none {
        deficit = at(model.scores, 0) - at(model.scores, model.winner)
        if deficit / model.rounds <= 8 { "D" } else { "F" }
    } else if assist == 0 {
        "C"
    } else {
        "D"
    }
}

## Where the viewer stands: gap to the leader and the pips its own hand
## would add if the round ended now. Only ever shown to that seat.
standing_line : Model, U64 -> Str
standing_line = |model, idx| {
    best = List.fold(model.scores, none, |b, s| if s < b { s } else { b })
    own = at(model.scores, idx)
    risks = hand_pips(hand_of(model, idx))
    if own > best {
        "standing: you trail the leader by ${U64.to_str(own - best)}; your hand risks ${U64.to_str(risks)} pips"
    } else if List.len(List.keep_if(model.scores, |s| s == best)) > 1 {
        "standing: tied for the lead; your hand risks ${U64.to_str(risks)} pips"
    } else {
        others = List.fold(RocList.indices(model.players), none, |b, i| if i == idx { b } else if at(model.scores, i) < b { at(model.scores, i) } else { b })
        "standing: you lead by ${U64.to_str(if others >= none { 0 } else { others - own })}; your hand risks ${U64.to_str(risks)} pips"
    }
}

## Every legal play the viewer has, capped so a wide-open table stays
## one line. Only ever built from the viewer's own hand.
legal_plays : Model, U64 -> List(Str)
legal_plays = |model, seat| {
    if model.phase != "play" or seat >= model.players or model.turn != seat {
        []
    } else {
    plays = List.fold(hand_of(model, seat), [], |acc, tile| List.fold(RocList.indices(model.players + 1), acc, |inner, idx| if legal(model, seat, tile, idx) { List.append(inner, "${tile_name(tile)} ${train_name(model, idx)}") } else { inner }))
        plays
    }
}

playable_line : Model, U64 -> Str
playable_line = |model, seat| {
    plays = legal_plays(model, seat)
    n = List.len(plays)
    if n == 0 {
        "playable: none"
    } else if n > 8 {
        "playable: ${Str.join_with(List.take_first(plays, 8), ", ")} +${U64.to_str(n - 8)} more"
    } else {
        "playable: ${Str.join_with(plays, ", ")}"
    }
}

## The pressing threats, from public facts plus (for a seat viewer)
## only that seat's own standing. A spectator's danger line names no
## hand and no hand pips.
danger_line : Model, U64 -> Str
danger_line = |model, idx| {
    if model.phase == "done" {
        "DANGER: none - match done; rematch escalates, next repeats, reset redeals this table"
    } else {
        double_part = if model.pending < none { ["double on ${train_name(model, model.pending)} must be covered by ${seat_name(model.turn)}"] } else { [] }
        one_part = List.map(List.keep_if(RocList.indices(model.players), |t| List.len(hand_of(model, t)) == 1), |t| "${seat_name(t)} holds one tile and may go out")
        bone_part = if List.len(model.boneyard) <= 5 { ["boneyard low (${U64.to_str(List.len(model.boneyard))} tiles), a stuck table ends the round"] } else { [] }
        final_part = if model.round >= model.rounds { ["final round, every pip left counts"] } else { [] }
        own_part = if idx < model.players and at(model.scores, idx) > List.fold(model.scores, none, |b, t| if t < b { t } else { b }) {
            ["you trail the leader by ${U64.to_str(at(model.scores, idx) - List.fold(model.scores, none, |b, t| if t < b { t } else { b }))}"]
        } else if idx < model.players and hand_pips(hand_of(model, idx)) >= 40 {
            ["your hand risks ${U64.to_str(hand_pips(hand_of(model, idx)))} pips if the round ends now"]
        } else {
            []
        }
        parts = List.concat(double_part, List.concat(one_part, List.concat(bone_part, List.concat(final_part, own_part))))
        if List.is_empty(parts) {
            "DANGER: none pressing; pass and your train opens to everyone until you play on it"
        } else {
            "DANGER: ${Str.join_with(parts, "; ")}"
        }
    }
}

## Declared controls for this exact state: every label works typed
## verbatim (any case) in the text box or terminal, the deck controls
## are built from this same label list so the two can never drift,
## and no label is offered whose command would only be refused right
## now. `solo` appears only before the first move and only while
## it would be accepted, `hint` only while
## hints last (or free while waiting), draw/pass only when they are
## the move, and after a win `rematch` (the escalating table and cpu
## level) leads while after a loss `next` does.
button_labels : Model, U64 -> List(Str)
button_labels = |model, seat| {
    solo_btn = if List.is_empty(model.moves) and (model.cpu or !(model.peeked)) { ["solo"] } else { [] }
    if model.phase == "done" {
        if model.winner == 0 {
            ["rematch", "next", "reset", "help"]
        } else {
            ["next", "rematch", "reset", "help"]
        }
    } else if seat < model.players and model.turn == seat {
        hint_btn = if hints_used_by(model, seat) < 3 { ["hint"] } else { [] }
        if has_play(model, seat) {
            List.concat(["auto"], List.concat(hint_btn, List.concat(solo_btn, ["reset", "help"])))
        } else if !(model.drew) and !(List.is_empty(model.boneyard)) {
            List.concat(["draw", "auto"], List.concat(hint_btn, List.concat(solo_btn, ["reset", "help"])))
        } else {
            List.concat(["pass", "auto"], List.concat(hint_btn, List.concat(solo_btn, ["reset", "help"])))
        }
    } else if model.cpu and model.turn != 0 {
        List.concat(["auto"], List.concat(solo_btn, ["reset", "help"]))
    } else {
        List.concat(["hint"], List.concat(solo_btn, ["reset", "help"]))
    }
}

button_row : Model, U64 -> Str
button_row = |model, seat| "Buttons: ${Str.join_with(List.map(button_labels(model, seat), |label| "[${label}]"), " ")}"

## The lines one viewer may see: only that seat's hand.
projection : Model, Str -> List(Str)
projection = |model, viewer| {
    idx = seat_index(viewer)
    one_tile = List.map(List.keep_if(RocList.indices(model.players), |s| List.len(hand_of(model, s)) == 1), |s| "warning: ${seat_name(s)} holds one tile")
    double_warn = if model.phase == "play" and model.pending < none { ["warning: double on ${train_name(model, model.pending)} must be covered by ${seat_name(model.turn)}"] } else { [] }
    bone_warn = if model.phase == "play" and List.len(model.boneyard) <= 5 { ["warning: boneyard low (${U64.to_str(List.len(model.boneyard))} tiles)"] } else { [] }
    final_warn = if model.phase == "play" and model.round >= model.rounds { ["warning: final round"] } else { [] }
    warnings = List.concat(one_tile, List.concat(double_warn, List.concat(bone_warn, final_warn)))
    cpu_lines = if model.cpu { ["cpu: level ${U64.to_str(model.cpu_level)}, every seat after p1 is computer"] } else { [] }
    result_lines = if model.phase == "done" { [result_line(model)] } else { [] }
    streak_lines = if model.streak > 0 { ["p1 win streak: ${U64.to_str(model.streak)}"] } else { [] }
    public = List.concat(
        [
            "SCORE: ${scores_text(model.scores)} (lowest wins)",
            leader_line(model),
            "GOAL: lowest total after round ${U64.to_str(model.rounds)} wins; ${U64.to_str(if model.round >= model.rounds { 0 } else { model.rounds - model.round })} rounds after this one; shed high pips, cover doubles, keep your marker off",
            danger_line(model, idx),
            "round ${U64.to_str(model.round)} of ${U64.to_str(model.rounds)}, centre ${tile_name(make_tile(centre_pip(model.round), centre_pip(model.round)))}",
            "boneyard: ${U64.to_str(List.len(model.boneyard))} tiles",
            "tiles held: ${held_text(model)}",
        ],
        List.concat(cpu_lines, List.concat(result_lines, List.concat(streak_lines, List.concat(warnings, List.concat(List.map(RocList.indices(model.players + 1), |t| train_line(model, t)), [button_row(model, idx)]))))),
    )
    if idx >= model.players {
        public
    } else {
        hand = hand_of(model, idx)
        prompt = if model.phase == "done" {
            ["match done: rematch escalates the table, next repeats it"]
        } else if model.turn != idx {
            ["waiting for ${seat_name(model.turn)}"]
        } else if model.pending < none {
            ["your turn: cover the double on ${train_name(model, model.pending)}"]
        } else if has_play(model, idx) {
            ["your turn: play <tile> [mine|mex|p1..p4]"]
        } else if !(model.drew) and !(List.is_empty(model.boneyard)) {
            ["your turn: no play, draw"]
        } else {
            ["your turn: no play, pass"]
        }
        hand_text = if List.is_empty(hand) { "(empty)" } else { Str.join_with(List.map(hand, tile_name), " ") }
        playable_lines = if model.phase == "play" and model.turn == idx { [playable_line(model, idx)] } else { [] }
        standing_lines = if model.phase == "play" { [standing_line(model, idx)] } else { [] }
        List.concat(List.concat(List.concat(["your hand: ${hand_text}"], prompt), List.concat(playable_lines, standing_lines)), public)
    }
}

status_line : Model -> Str
status_line = |model| {
    state = if model.phase != "done" { "turn=${seat_name(model.turn)}" } else if model.winner < none { "winner=${seat_name(model.winner)}" } else { "winner=tie" }
    "MEXTRAIN viewer=${model.viewer} round=${U64.to_str(model.round)}/${U64.to_str(model.rounds)} phase=${model.phase} ${state} ${scores_text(model.scores)} streak=${U64.to_str(model.streak)} cpu=${if model.cpu { "L${U64.to_str(model.cpu_level)}" } else { "off" }}"
}

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w = if width == 0 { 80 } else { width }
    h = if height == 0 { 24 } else { height }
    n = List.len(model.journal)
    journal = List.map(List.drop_first(model.journal, if n > 12 { n - 12 } else { 0 }), Ui.item_text)
    seat = acting_seat(model)
    commands = legal_plays(model, seat)
    turn_buttons = if model.phase != "play" or seat >= model.players or model.turn != seat {
        []
    } else if !(List.is_empty(commands)) {
        List.map(commands, |move| Ui.button("play ${move}", "Play ${move}"))
    } else if !(model.drew) and !(List.is_empty(model.boneyard)) {
        [Ui.button("draw", "Draw a tile")]
    } else {
        [Ui.button("pass", "Pass turn")]
    }
    turn_panel = if List.is_empty(turn_buttons) { [] } else { [Ui.panel("Your turn", turn_buttons)] }
    root = Ui.document([
        Ui.page("Mexican Train", List.concat([
            Ui.heading(1, "Mexican Train as seen by ${model.viewer}"),
            Ui.alert("info", model.last_msg),
            Ui.panel("Table", [Ui.list("unordered", List.map(projection(model, model.viewer), Ui.item_text))]),
        ], List.concat(turn_panel, [
            Ui.panel("Journal", [Ui.list("ordered", journal)]),
            Ui.status_bar_text("mexican-train", "${status_line(model)} vp=${U64.to_str(w)}x${U64.to_str(h)}"),
        ]))),
    ])
    Ui.render_json(Ui.doc("Mexican Train", root, deck_actions(model)))
}

## Deck controls are the Buttons row itself, built from the same
## label list in the same order, so no deck button is dead, none is
## capitalised differently from the command it sends, and none wipes
## the table setup.
deck_actions = |model| List.map(button_labels(model, acting_seat(model)), |label| Ui.action(label, label, deck_description(label)))

deck_description : Str -> Str
deck_description = |label| match label {
    "solo" => "Solo against the cpu"
    "hint" => "Hint"
    "auto" => "Play for me"
    "draw" => "Draw"
    "pass" => "Pass"
    "rematch" => "Rematch, escalated table and cpu level"
    "next" => "Next match"
    "reset" => "Reset, same table, streak broken"
    "help" => "Help"
    _ => label
}

stdio_view : Model -> Str
stdio_view = |model| Panel.table_text(status_line(model), projection(model, model.viewer), model.last_msg)

# --- Records, snapshot, restore ------------------------------------------------

## A hint names a tile still in a hand, so it never leaves the
## viewer's own screen: records and snapshots carry this redaction.
## The `AUTO` prefix is dropped too, so a snapshot's message is the
## one replaying its moves produces, whoever made the last move.
public_msg : Model -> Str
public_msg = |model| {
    if Str.starts_with(model.last_msg, "HINT") {
        "HINT private advice given (not recorded)"
    } else if Str.starts_with(model.last_msg, "AUTO ") {
        Str.join_with(List.drop_first(Str.split_on(model.last_msg, " "), 1), " ")
    } else {
        model.last_msg
    }
}

## Records carry only public facts: the trains, markers, counts, scores and
## the journal. No hand and no boneyard tile appears.
records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"scores\":[", d, "")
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
id_raw_records = |model| RocJson.encode_or(RocJson.Object([
    { key: "app_id", value: RocJson.String("mexican-train") },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "players", value: num(model.players) },
    { key: "round", value: num(model.round) },
    { key: "rounds", value: num(model.rounds) },
    { key: "phase", value: RocJson.String(model.phase) },
    { key: "turn", value: RocJson.String(seat_name(model.turn)) },
    { key: "boneyard_size", value: num(List.len(model.boneyard)) },
    { key: "trains", value: RocJson.Array(List.map(RocList.indices(model.players + 1), |t| RocJson.String(train_line(model, t)))) },
    { key: "tiles_held", value: RocJson.Array(List.map(RocList.indices(model.players), |s| num(List.len(hand_of(model, s))))) },
    { key: "scores", value: RocJson.Array(List.map(model.scores, num)) },
    { key: "journal", value: RocJson.from_strings(model.journal) },
    { key: "steps", value: num(model.steps) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "cpu_level", value: num(model.cpu_level) },
    { key: "peeked", value: RocJson.Bool(model.peeked) },
    { key: "streak", value: num(model.streak) },
    { key: "grade", value: RocJson.String(grade_letter(model)) },
    { key: "hint_total", value: num(model.hint_total) },
    { key: "autos", value: num(model.autos) },
    { key: "last_msg", value: RocJson.String(public_msg(model)) },
    {
        key: "app_result",
        value: RocJson.Object([
            { key: "app_id", value: RocJson.String("mexican-train") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array(List.map(RocList.indices(model.players), |s| RocJson.String(seat_name(s)))) },
            { key: "outcome", value: RocJson.String(outcome(model)) },
        ]),
    },
]), "{}")

outcome : Model -> Str
outcome = |model| if model.phase != "done" { "in_progress" } else if model.winner < none { seat_name(model.winner) } else { "tie" }

num : U64 -> RocJson
num = |n| RocJson.Number(U64.to_str(n))

## A snapshot is the seed, the table size and the accepted moves; restore
## replays them, so every hand is always the one the seed dealt and no
## snapshot can move a tile. A move list that does not replay is refused.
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
id_raw_snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "v", value: RocJson.String("MEXTRAIN-1") },
    { key: "seed", value: num(model.seed) },
    { key: "players", value: num(model.players) },
    { key: "rounds", value: num(model.rounds) },
    { key: "moves", value: RocJson.from_strings(model.moves) },
    { key: "viewer", value: RocJson.String(model.viewer) },
    { key: "cpu", value: RocJson.Bool(model.cpu) },
    { key: "cpu_level", value: num(model.cpu_level) },
    { key: "peeked", value: RocJson.Bool(model.peeked) },
    { key: "streak", value: num(model.streak) },
    { key: "hint_pack", value: num(model.hint_pack) },
    { key: "hint_total", value: num(model.hint_total) },
    { key: "autos", value: num(model.autos) },
    { key: "steps", value: num(model.steps) },
    { key: "last_msg", value: RocJson.String(public_msg(model)) },
]), "{}")

## Hints spent this round, summed over the packed base-4 digits: it
## can never exceed the match's total hint count in a real snapshot.
hint_pack_digits : U64 -> U64
hint_pack_digits = |pack| pack % 4 + (pack / 4) % 4 + (pack / 16) % 4 + (pack / 64) % 4

## A saved message is only ever one the app itself writes: a raw hint
## (which names a tile in a hand) or any other free text is refused,
## so a forged snapshot cannot smuggle a tile name into the records.
saved_msg_ok : Str -> Bool
saved_msg_ok = |msg| msg == "" or List.any(["DEAL ", "PLAY ", "DRAW ", "PASS ", "ROUND ", "GAME ", "AUTO ", "SOLO ", "RESET ", "NEXT ", "REMATCH ", "NEW ", "VIEWER ", "COMMANDS:", "BYE ", "ERROR: ", "HINT private"], |prefix| Str.starts_with(msg, prefix))

replay : Model, Str -> Model
replay = |model, line| {
    if Str.starts_with(model.last_msg, "ERROR") {
        model
    } else {
        words = Str.split_on(line, " ")
        seat = seat_index(arg(words, 0))
        act(model, seat, Str.join_with(List.drop_first(words, 1), " "))
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "MEXTRAIN-1" {
            init(0)
        } else {
            seed = RocJson.get_u64_or(obj, "seed", 0)
            players = RocJson.get_u64_or(obj, "players", 0)
            rounds = RocJson.get_u64_or(obj, "rounds", 0)
            viewer = RocJson.get_string_or(obj, "viewer", "p1")
            cpu = RocJson.get_bool_or(obj, "cpu", Bool.False)
            cpu_level = RocJson.get_u64_or(obj, "cpu_level", 1)
            peeked = RocJson.get_bool_or(obj, "peeked", Bool.False) or (viewer != "p1" and viewer != "spectator")
            streak = RocJson.get_u64_or(obj, "streak", 0)
            moves = RocJson.get_strings_or(obj, "moves", [])
            steps = RocJson.get_u64_or(obj, "steps", 0)
            hint_pack = RocJson.get_u64_or(obj, "hint_pack", 0)
            hint_total = RocJson.get_u64_or(obj, "hint_total", 0)
            autos = RocJson.get_u64_or(obj, "autos", 0)
            saved_msg = RocJson.get_string_or(obj, "last_msg", "")
            if seed == 0 or seed >= 1000000007 or players < 2 or players > max_seats or rounds < 1 or rounds > max_rounds or List.len(moves) > max_moves or !(seat_index(viewer) < players or viewer == "spectator") or streak > 999 or steps > 1000000 or hint_pack >= 256 or hint_total > 3 * players * rounds or hint_pack_digits(hint_pack) > hint_total or autos > List.len(moves) or cpu_level < 1 or cpu_level > 99 or (cpu and peeked) or !(saved_msg_ok(saved_msg)) or List.len(Str.to_utf8(saved_msg)) > 600 or List.any(moves, |mv| List.len(Str.to_utf8(mv)) > 32) {
                init(0)
            } else {
                played = List.fold(moves, new_match(seed, players, rounds, "p1"), replay)
                streak_bad = played.phase == "done" and ((played.winner == 0 and streak == 0) or (played.winner != 0 and streak > 0))
                if Str.starts_with(played.last_msg, "ERROR") or List.len(played.moves) != List.len(moves) or streak_bad {
                    init(0)
                } else {
                    shown = if cpu and viewer != "spectator" { "p1" } else { viewer }
                    { ..played, viewer: shown, cpu: cpu, cpu_level: cpu_level, peeked: peeked, streak: streak, hint_pack: hint_pack, hint_total: hint_total, autos: autos, steps: steps, last_msg: saved_msg }
                }
            }
        }
}

# --- Seats and small helpers ---------------------------------------------------

seat_index : Str -> U64
seat_index = |name| List.fold(RocList.indices(max_seats), max_seats, |found, i| if (List.get(seat_names, i) ?? "") == name { i } else { found })

seat_name : U64 -> Str
seat_name = |idx| List.get(seat_names, idx) ?? "?"

hand_of : Model, U64 -> List(U64)
hand_of = |model, seat| List.get(model.hands, seat) ?? []

train_at : List(List(Str)), U64 -> List(Str)
train_at = |trains, idx| List.get(trains, idx) ?? []

## The list with the item at `idx` replaced.

at : List(U64), U64 -> U64
at = |list, idx| List.get(list, idx) ?? 0

bool_at : List(Bool), U64 -> Bool
bool_at = |list, idx| List.get(list, idx) ?? Bool.False


log : Model, Str -> Model
log = |model, line| { ..model, journal: Panel.journal_append(model.journal, line, max_journal) }

arg : List(Str), U64 -> Str
arg = |args, idx| List.get(args, idx) ?? ""

# --- Tests ---------------------------------------------------------------------

run : Model, List(Str) -> Model
run = |model, lines| List.fold(lines, model, |m, line| update(m, 1, line))

tiles : Str -> List(U64)
tiles = |text| {
    parts = if text == "" { [] } else { Str.split_on(text, " ") }
    List.keep_if(List.map(parts, parse_tile), |t| t < none)
}

## A two-seat table at a chosen moment: hands, train ends and boneyard.
table : List(Str), List(U64), Str -> Model
table = |hand_texts, ends, bone| {
    m = init(7)
    { ..m, hands: List.map(hand_texts, |h| sort_tiles(tiles(h))), ends: ends, boneyard: tiles(bone), turn: 0, pending: none, drew: Bool.False, open: List.repeat(Bool.False, 2) }
}

## The first legal play for the seat on turn, as a command.
first_play : Model -> Str
first_play = |m| {
    s = m.turn
    found = List.fold(hand_of(m, s), "", |acc, t| {
        if acc != "" {
            acc
        } else {
            List.fold(RocList.indices(m.players + 1), "", |inner, idx| if inner == "" and legal(m, s, t, idx) { "play ${tile_name(t)} ${train_name(m, idx)}" } else { inner })
        }
    })
    found
}

## One move by the seat on turn: its first legal tile, else a draw, else a
## pass.
bot_step : Model -> Model
bot_step = |m| {
    who = seat_name(m.turn)
    if m.phase == "done" {
        m
    } else {
        p = first_play(m)
        if p != "" {
            run(m, ["as ${who}", p])
        } else if !(m.drew) and !(List.is_empty(m.boneyard)) {
            run(m, ["as ${who}", "draw"])
        } else {
            run(m, ["as ${who}", "pass"])
        }
    }
}

bot_steps : Model, U64 -> Model
bot_steps = |model, count| List.fold(RocList.indices(count), model, |m, _| bot_step(m))

## A tile name standing alone in a text, either way round.
names_tile : Str, U64 -> Bool
names_tile = |text, tile| {
    forms = ["${U64.to_str(high(tile))}-${U64.to_str(low(tile))}", "${U64.to_str(low(tile))}-${U64.to_str(high(tile))}"]
    List.any(forms, |f| List.any([" ${f} ", " ${f}\"", "\"${f} ", "\"${f}\""], |p| Str.contains(text, p)))
}

## Hidden tiles: no tile of any hand or of the boneyard is in the records.
hides_hands : Model -> Bool
hides_hands = |model| {
    text = records(model)
    hidden = List.concat(model.boneyard, List.fold(model.hands, [], |acc, h| List.concat(acc, h)))
    List.all(hidden, |t| !(names_tile(text, t)))
}

# Tiles: a double-twelve set has 91 tiles, names round-trip either way round.
expect List.len(all_tiles) == 91 and List.all(all_tiles, |t| parse_tile(tile_name(t)) == t)
expect parse_tile("5-12") == parse_tile("12-5") and parse_tile("13-1") == none and parse_tile("12") == none and parse_tile("a-b") == none
expect hand_pips(tiles("12-12 0-0 6-3")) == 33 and is_double(parse_tile("4-4")) and !(is_double(parse_tile("4-3")))

# A deal: fifteen tiles each, the centre double set aside, every tile once,
# and the same seed deals the same tiles.
expect {
    m = init(42)
    every = List.concat(List.fold(m.hands, [], |acc, h| List.concat(acc, h)), m.boneyard)
    List.all(m.hands, |h| List.len(h) == 15) and List.len(m.boneyard) == 60
    and sort_tiles(every) == List.keep_if(all_tiles, |t| t != make_tile(12, 12))
    and List.len(every) == 90
    and m.ends == [12, 12, 12] and m.round == 1 and m.turn == 0
    and snapshot(init(42)) == snapshot(m) and init(42).hands == m.hands and init(43).hands != m.hands
}

# Four seats deal sixty tiles and leave thirty in the boneyard.
expect {
    m = run(init(1), ["new 9 4"])
    m.players == 4 and List.len(m.hands) == 4 and List.len(m.boneyard) == 30 and List.len(m.ends) == 5
    and Str.starts_with(run(init(1), ["new 9 5"]).last_msg, "ERROR: invalid_players")
    and Str.starts_with(run(init(1), ["new 9 3 14"]).last_msg, "ERROR: invalid_rounds")
    and run(init(1), ["new 9 3 2"]).rounds == 2
}

# Illegal moves change nothing.
expect {
    m = table(["12-3 4-4 5-1", "3-3 6-2"], [12, 12, 12], "9-9 8-1")
    bad = [
        run(m, ["as spectator", "play 12-3"]),
        run(m, ["as p2", "play 3-3"]),
        run(m, ["play 6-2"]),
        run(m, ["play 5-1"]),
        run(m, ["play 12-3 p2"]),
        run(m, ["play 12-3 p9"]),
        run(m, ["play 99"]),
        run(m, ["draw"]),
        run(m, ["pass"]),
    ]
    List.all(List.map_with_index(bad, |b, i| Str.starts_with(b.last_msg, List.get(["ERROR: spectators_cannot_play", "ERROR: not_your_turn", "ERROR: not_in_hand", "ERROR: does_not_match", "ERROR: train_closed", "ERROR: unknown_train", "ERROR: unknown_tile", "ERROR: has_a_play", "ERROR: has_a_play"], i) ?? "?")), |ok| ok)
    and List.all(bad, |b| Str.contains(b.last_msg, " - "))
    and List.all(bad, |b| b.hands == m.hands and b.ends == m.ends and b.moves == m.moves and b.turn == m.turn)
}

# A tile goes on the seat's own train by default and passes the turn.
expect {
    m = table(["12-3 4-4 5-1", "3-3 6-2"], [12, 12, 12], "9-9 8-1")
    played = run(m, ["play 12-3"])
    mex = run(m, ["play 3-12 mex"])
    played.ends == [3, 12, 12] and played.turn == 1 and played.hands == [tiles("4-4 5-1"), tiles("3-3 6-2")]
    and played.trains == [["12-3"], [], []] and played.moves == ["p1 play 12-3"]
    and mex.ends == [12, 12, 3] and mex.trains == [[], [], ["12-3"]]
}

# A double must be covered: its player goes again, and nothing else may be
# played until it is.
expect {
    m = table(["4-4 4-2 7-7", "3-3 6-2"], [4, 12, 7], "9-9 8-1")
    doubled = run(m, ["play 4-4"])
    blocked = run(doubled, ["play 7-7 mex"])
    covered = run(doubled, ["play 4-2"])
    doubled.pending == 0 and doubled.turn == 0
    and Str.starts_with(blocked.last_msg, "ERROR: double_must_be_covered")
    and covered.pending == none and covered.turn == 1 and covered.ends == [2, 12, 7]
}

# A seat that cannot cover a double draws, passes and opens its train, and
# the next seat must cover it.
expect {
    m = table(["4-4 9-1", "4-0 6-2"], [4, 12, 7], "11-11 8-8")
    passed = run(m, ["play 4-4", "draw", "pass"])
    passed.turn == 1 and passed.open == [Bool.True, Bool.False] and passed.pending == 0
    and Str.starts_with(run(passed, ["as p2", "play 6-2 mex"]).last_msg, "ERROR: double_must_be_covered")
    and run(passed, ["as p2", "play 4-0"]).ends == [0, 12, 7]
}

# No play: draw first, once, then pass; the marker lets others in and goes
# when the seat plays on its own train again.
expect {
    m = table(["1-0", "12-2 2-1"], [12, 12, 12], "9-9 8-1")
    first = run(m, ["pass"])
    drew = run(m, ["draw"])
    twice = run(drew, ["draw"])
    passed = run(drew, ["pass"])
    onto = run(passed, ["as p2", "play 12-2 p1"])
    Str.starts_with(first.last_msg, "ERROR: draw_first") and List.len(hand_of(drew, 0)) == 2 and List.len(drew.boneyard) == 1
    and !(Str.contains(drew.last_msg, "9-9")) and Str.starts_with(twice.last_msg, "ERROR: already_drew")
    and passed.open == [Bool.True, Bool.False] and passed.turn == 1
    and onto.ends == [2, 12, 12] and onto.open == [Bool.True, Bool.False]
}

expect {
    m = table(["2-1 9-9", "5-5 6-2"], [2, 12, 12], "")
    marked = { ..m, open: [Bool.True, Bool.False] }
    run(marked, ["play 2-1"]).open == [Bool.False, Bool.False]
}

# Going out ends the round: every seat adds its pips and the next round
# starts from the next double down.
expect {
    m = table(["12-3", "6-2 5-5"], [12, 12, 12], "9-9")
    next = run(m, ["play 12-3"])
    next.scores == [0, 18] and next.round == 2 and next.ends == [11, 11, 11] and next.turn == 1
    and List.all(next.hands, |h| List.len(h) == 15) and Str.starts_with(next.last_msg, "ROUND 1 p1 went out")
}

# An empty boneyard and no play anywhere ends the round.
expect {
    m = table(["1-0", "2-0 3-1"], [12, 12, 12], "")
    next = run(m, ["pass"])
    next.scores == [1, 6] and next.round == 2 and Str.contains(next.last_msg, "nobody can play")
}

# The last round ends the match: the lowest total wins, equal totals tie.
expect {
    m = table(["12-3", "6-2 5-5"], [12, 12, 12], "9-9")
    last = { ..m, rounds: 1, scores: [40, 30] }
    won = run(last, ["play 12-3"])
    tied = run({ ..last, scores: [48, 30] }, ["play 12-3"])
    won.phase == "done" and won.winner == 0 and won.scores == [40, 48] and Str.starts_with(won.last_msg, "GAME p1 wins")
    and Str.starts_with(run(won, ["play 6-2"]).last_msg, "ERROR: game_over")
    and tied.phase == "done" and tied.winner == none and Str.contains(tied.last_msg, "tie between p1 p2")
    and outcome(tied) == "tie" and outcome(won) == "p1"
}

# Whole matches between simple players finish, the hands never show up in
# the records, and snapshot and restore keep the game at every step.
expect {
    start = run(init(1), ["new 42 3 2"])
    first = List.fold(RocList.indices(60), [start], |acc, _| List.append(acc, bot_step(List.last(acc) ?? start)))
    last = bot_steps(start, 3000)
    List.all(first, |s| snapshot(restore(snapshot(s))) == snapshot(s) and records(restore(snapshot(s))) == records(s))
    and List.all(first, hides_hands)
    and last.phase == "done" and last.round == 2
    and snapshot(restore(snapshot(last))) == snapshot(last)
    and records(restore(snapshot(last))) == records(last)
}

expect {
    last = bot_steps(run(init(1), ["new 5 4 1"]), 3000)
    last.phase == "done" and List.len(last.scores) == 4 and hides_hands(last)
}

# Restore refuses a move list that does not replay and anything else.
expect {
    m = bot_steps(init(42), 6)
    forged = snapshot({ ..m, moves: RocList.replace_at(m.moves, 0, "p2 pass") })
    snapshot(restore(forged)) == snapshot(init(0))
    and snapshot(restore("nope")) == snapshot(init(0))
    and snapshot(restore(snapshot(m))) == snapshot(m)
}

# Commands: help, viewers, new matches and unknown words.
expect {
    m = init(42)
    Str.starts_with(run(m, ["help"]).last_msg, "COMMANDS:")
    and Str.starts_with(run(m, ["as p3"]).last_msg, "ERROR: invalid_viewer")
    and Str.starts_with(run(m, ["new 0"]).last_msg, "ERROR: invalid_seed")
    and Str.starts_with(run(m, ["new 5"]).last_msg, "NEW match DEAL round 1")
    and Str.starts_with(run(m, ["fly"]).last_msg, "ERROR: unknown_command fly - ")
    and Str.contains(stdio_view(m), "your hand: ")
    and !(Str.contains(stdio_view(run(m, ["as spectator"])), "your hand"))
    and Str.contains(view(m), "Mexican Train")
}

# Best play is the highest-pip legal tile, on the seat's own train when
# that train ties; hint names it and auto makes it. With no play, hint
# and auto draw.
expect {
    m = table(["12-3 12-11 5-5", "3-3"], [12, 12, 12], "")
    played = run(m, ["auto"])
    stuck = table(["1-0", "3-3"], [12, 12, 12], "9-9 8-1")
    best_play(m, 0) == "play 12-11 p1"
    and run(m, ["hint"]).last_msg == "HINT best play: play 12-11 p1 (sheds 23 pips, 4 legal plays) (hint 1/3 this round)"
    and run(m, ["hint"]).hands == m.hands
    and played.ends == [11, 12, 12] and played.turn == 1 and played.moves == ["p1 play 12-11 p1"]
    and best_play(stuck, 0) == ""
    and run(stuck, ["hint"]).last_msg == "HINT no play: draw (boneyard 2) (hint 1/3 this round)"
    and List.len(hand_of(run(stuck, ["auto"]), 0)) == 2
}

# The projection names the leader, warns about a seat down to one tile,
# and carries the button row.
expect {
    m = { ..table(["12-3 4-4", "3-3"], [12, 12, 12], "9-9"), scores: [10, 3] }
    lines = projection(m, "p1")
    List.any(lines, |l| l == "leader: p2 (lowest score 3)")
    and List.any(lines, |l| l == "warning: p2 holds one tile")
    and List.any(lines, |l| l == "Buttons: [auto] [hint] [solo] [reset] [help]")
    and List.any(projection(table(["12-3", "3-3"], [12, 12, 12], ""), "spectator"), |l| Str.starts_with(l, "leaders: p1 p2"))
}

## A whole solo match from p1's side: `auto` makes p1's move and the cpu
## answers, until the match is done.
auto_until_done : Model, U64 -> Model
auto_until_done = |model, fuel| {
    if fuel == 0 or model.phase == "done" {
        model
    } else {
        auto_until_done(run(model, ["auto"]), fuel - 1)
    }
}

# Solo: cpu mode keeps the viewer on p1, cpu hands stay out of the
# records, a snapshot replays the cpu moves it contains, and a full
# one-round match played with `auto` finishes. `next` then deals another
# match with the next seed, cpu mode and viewer kept.
expect {
    start = run(init(1), ["new 42 2 1", "solo"])
    stepped = run(start, ["auto"])
    done = auto_until_done(start, 1000)
    again = run(done, ["next"])
    legacy = restore("{\"v\":\"MEXTRAIN-1\",\"seed\":42,\"players\":2,\"rounds\":1,\"moves\":[],\"viewer\":\"p1\",\"steps\":0,\"last_msg\":\"\"}")
    start.cpu and start.viewer == "p1" and start.turn == 0 and hides_hands(start)
    and Str.starts_with(run(start, ["as p2"]).last_msg, "ERROR: cpu_seat_hidden")
    and Str.starts_with(run(start, ["next"]).last_msg, "ERROR: match_not_over")
    and run(start, ["new 7 2 1"]).cpu
    and !(run(start, ["solo"]).cpu)
    and restore(snapshot(stepped)).cpu
    and snapshot(restore(snapshot(stepped))) == snapshot(stepped)
    and records(restore(snapshot(stepped))) == records(stepped)
    and hides_hands(stepped)
    and done.phase == "done" and done.cpu and done.viewer == "p1" and hides_hands(done)
    and snapshot(restore(snapshot(done))) == snapshot(done)
    and again.cpu and again.phase == "play" and again.round == 1 and again.seed == 43
    and again.players == 2 and again.rounds == 1 and again.viewer == "p1"
    and !(legacy.cpu) and legacy.phase == "play" and legacy.seed == 42 and legacy.streak == 0 and legacy.cpu_level == 1 and !(legacy.peeked)
}

# Aliases are canonicalised: `put 12/3 mexican` is kept as
# `play 12-3 mex`, `watch` spectates, `?` helps, `suggest` hints with
# the pips shed, and `d` then `skip` draw and pass. A draw says whether
# a play opened without ever naming the drawn tile.
expect {
    m = table(["12-3 4-4", "3-3"], [12, 12, 12], "9-9")
    put = run(m, ["put 12/3 mexican"])
    opens = run(table(["1-0", "3-3"], [12, 12, 12], "12-1 8-8"), ["d"])
    stuck = run(table(["1-0", "3-3"], [12, 12, 12], "9-9 8-8"), ["d"])
    skipped = run(stuck, ["skip"])
    put.ends == [12, 12, 3] and put.moves == ["p1 play 12-3 mex"]
    and run(m, ["watch"]).viewer == "spectator"
    and Str.starts_with(run(m, ["?"]).last_msg, "COMMANDS:")
    and Str.contains(run(m, ["suggest"]).last_msg, "HINT best play: play 12-3 p1 (sheds 15 pips, 2 legal plays)")
    and Str.contains(opens.last_msg, "a play is open") and !(Str.contains(opens.last_msg, "12-1"))
    and Str.contains(stuck.last_msg, "still no play: pass")
    and skipped.turn == 1 and skipped.open == [Bool.True, Bool.False]
    and Str.contains(skipped.last_msg, "opens its train")
}

# The projection carries the goal, the viewer's standing and playable
# plays, and warns about the final round and a low boneyard. A
# spectator gets the goal but no standing or playable line.
expect {
    m = { ..table(["12-3 4-4", "3-3"], [12, 12, 12], "9-9"), scores: [10, 3] }
    lines = projection(m, "p1")
    last_round = projection({ ..m, rounds: 1 }, "p1")
    watching = projection(m, "spectator")
    List.any(lines, |l| Str.starts_with(l, "GOAL: lowest total after round 13 wins"))
    and List.any(lines, |l| l == "standing: you trail the leader by 7; your hand risks 23 pips")
    and List.any(lines, |l| l == "playable: 12-3 p1, 12-3 mex")
    and List.any(last_round, |l| l == "warning: final round")
    and List.any(last_round, |l| Str.starts_with(l, "warning: boneyard low"))
    and List.any(watching, |l| Str.starts_with(l, "GOAL:")) and List.any(watching, |l| Str.starts_with(l, "DANGER:"))
    and !(List.any(watching, |l| Str.starts_with(l, "standing:")))
    and !(List.any(watching, |l| Str.starts_with(l, "playable:")))
}

# Winning names the margin and grows the p1 streak; `again` rematches
# at an escalated table (more rounds, then more seats, then the full
# table), keeping seed+1 and the streak. Rematch before the end fails.
expect {
    m = table(["12-3", "6-2 5-5"], [12, 12, 12], "9-9")
    won = run({ ..m, rounds: 1, scores: [40, 30], streak: 2 }, ["play 12-3"])
    rematch = run(won, ["again"])
    bigger = run({ ..won, rounds: 13 }, ["rematch"])
    full = run({ ..won, rounds: 13, players: 4 }, ["rematch"])
    won.streak == 3 and Str.contains(won.last_msg, "p1 wins by 8")
    and Str.contains(won.last_msg, "p1 streak 3")
    and List.any(projection(won, "p1"), |l| Str.starts_with(l, "result: p1 wins by 8"))
    and List.any(projection(won, "spectator"), |l| l == "p1 win streak: 3")
    and rematch.phase == "play" and rematch.rounds == 3 and rematch.players == 2
    and rematch.seed == 8 and rematch.streak == 3
    and Str.starts_with(rematch.last_msg, "REMATCH escalated to 2 seats and 3 rounds")
    and bigger.players == 3 and bigger.rounds == 13
    and Str.starts_with(full.last_msg, "REMATCH full table: 4 seats and 13 rounds")
    and Str.starts_with(run(init(1), ["rematch"]).last_msg, "ERROR: match_not_over")
}

# A solo match played to completion with `auto`, then an escalated
# rematch also played to completion; snapshots replay both exactly.
expect {
    start = run(init(1), ["new 42 2 1", "solo"])
    done = auto_until_done(start, 1000)
    rematch = run(done, ["rematch"])
    done2 = auto_until_done(rematch, 1000)
    done.phase == "done" and rematch.cpu and rematch.viewer == "p1"
    and rematch.rounds == 3 and rematch.streak == done.streak
    and done2.phase == "done" and done2.round == 3 and hides_hands(done2)
    and snapshot(restore(snapshot(done2))) == snapshot(done2)
    and records(restore(snapshot(done2))) == records(done2)
}

# Verbatim state-aware buttons, case-insensitive commands, explanatory
# rejections for empty/extra/unknown input, and a setup-preserving
# reset. Button labels typed exactly (any case) do what they say.
expect {
    m = table(["12-3 12-11 5-5", "3-3"], [12, 12, 12], "9-9")
    stuck = table(["1-0", "3-3"], [12, 12, 12], "9-9 8-1")
    button_row(m, 0) == "Buttons: [auto] [hint] [solo] [reset] [help]"
    and button_row(stuck, 0) == "Buttons: [draw] [auto] [hint] [solo] [reset] [help]"
    and button_row(run(stuck, ["draw"]), 0) == "Buttons: [pass] [auto] [hint] [reset] [help]"
    and Str.starts_with(run(m, ["AUTO"]).last_msg, "AUTO PLAY")
    and Str.starts_with(run(m, ["Hint"]).last_msg, "HINT best play:")
    and Str.starts_with(run(m, ["Help"]).last_msg, "COMMANDS:")
    and run(m, ["Play 12-3 MEX"]).ends == [12, 12, 3]
    and Str.starts_with(run(m, [""]).last_msg, "ERROR: empty_command - ")
    and Str.starts_with(run(m, ["draw now"]).last_msg, "ERROR: extra_args - ")
    and Str.starts_with(run(m, ["play 12-3 mex please"]).last_msg, "ERROR: extra_args - ")
    and Str.contains(run(m, ["fly"]).last_msg, "type help")
    and run(m, ["as SPEC"]).viewer == "spectator"
}

# Hints are capped at three a seat a round, counted for the grade, and
# the hinted tile never reaches records or a snapshot.
expect {
    m = table(["12-3 12-11 5-5", "3-3"], [12, 12, 12], "9-9")
    hinted = run(m, ["hint", "hint", "hint"])
    fourth = run(hinted, ["hint"])
    hinted.hint_total == 3 and hints_used_by(hinted, 0) == 3
    and Str.starts_with(fourth.last_msg, "ERROR: hint_exhausted - ")
    and button_row(hinted, 0) == "Buttons: [auto] [solo] [reset] [help]"
    and !(Str.contains(records(run(m, ["hint"])), "12-11"))
    and !(Str.contains(snapshot(run(m, ["hint"])), "12-11"))
    and snapshot(restore(snapshot(hinted))) == snapshot(hinted)
}

# Solo locks once a move is made, so a cpu hand can never be peeked at
# by toggling cpu off and switching viewer; reset keeps the table,
# cpu mode and viewer, moves the seed on, and breaks the streak, so
# abandoning a match cannot farm it.
expect {
    start = run(init(1), ["new 42 2 1", "solo"])
    moved = run(start, ["auto"])
    locked = run(moved, ["solo"])
    reset = run({ ..moved, streak: 2 }, ["restart"])
    Str.starts_with(locked.last_msg, "ERROR: solo_locked - ") and locked.cpu
    and Str.starts_with(run(locked, ["as p2"]).last_msg, "ERROR: cpu_seat_hidden - ")
    and reset.phase == "play" and reset.players == 2 and reset.rounds == 1
    and reset.cpu and reset.viewer == "p1" and reset.streak == 0 and reset.seed == 43
    and reset.hint_total == 0 and reset.autos == 0 and List.is_empty(reset.moves)
}

# WIN to completion: grade, rematch-first buttons, escalated rematch.
# LOSE to completion: grade, next-first buttons, next and reset both
# deal onward, so neither ending is a dead end.
expect {
    m = table(["12-3", "6-2 5-5"], [12, 12, 12], "9-9")
    won = run({ ..m, rounds: 1, scores: [0, 30] }, ["play 12-3"])
    lost = run({ ..m, rounds: 1, scores: [40, 0] }, ["play 12-3"])
    won.phase == "done" and won.winner == 0 and Str.contains(won.last_msg, "grade")
    and grade_letter(won) == "S"
    and button_row(won, 0) == "Buttons: [rematch] [next] [reset] [help]"
    and run(won, ["rematch"]).rounds == 3
    and List.any(projection(won, "p1"), |l| Str.starts_with(l, "DANGER: none - match done"))
    and lost.phase == "done" and lost.winner == 1 and grade_letter(lost) == "F"
    and button_row(lost, 0) == "Buttons: [next] [rematch] [reset] [help]"
    and run(lost, ["next"]).phase == "play" and run(lost, ["next"]).rounds == 1
    and run(lost, ["reset"]).phase == "play"
    and Str.contains(records(lost), "\"grade\"")
}

# Forged snapshots are bounded: an inflated streak, step count, hint
# pack, auto count or message is refused, as is an out-of-range seed;
# the seed boundary itself deals and restores cleanly.
expect {
    m = bot_steps(init(42), 6)
    snapshot(restore(snapshot({ ..m, streak: 100000 }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, steps: 99999999 }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, hint_pack: 999 }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, autos: 999 }))) == snapshot(init(0))
    and Str.starts_with(run(init(1), ["new 1000000007"]).last_msg, "ERROR: invalid_seed - ")
    and init(1000000007).seed == 1
    and snapshot(restore(snapshot(init(1000000007)))) == snapshot(init(1000000007))
}

# Peeking first locks solo: viewing another seat's hand in hotseat,
# then switching back, cannot turn that known hand into a cpu hand.
# A fresh deal as p1 (reset, streak broken) clears the lock, and
# switching viewer after a hint clears the hinted tile from view.
expect {
    peeked = run(init(42), ["as p2", "as p1"])
    refused = run(peeked, ["solo"])
    fresh = run(peeked, ["reset", "solo"])
    t = table(["12-3 12-11 5-5", "3-3"], [12, 12, 12], "9-9")
    switched = run(run(t, ["hint"]), ["as spectator"])
    peeked.peeked and Str.starts_with(refused.last_msg, "ERROR: solo_peeked - ") and !(refused.cpu)
    and !(List.contains(button_labels(peeked, 0), "solo"))
    and fresh.cpu and fresh.seed == 43 and fresh.streak == 0 and !(fresh.peeked)
    and switched.last_msg == "VIEWER spectator" and !(Str.contains(stdio_view(switched), "12-11"))
    and snapshot(restore(snapshot(peeked))) == snapshot(peeked)
}

# CPU levels are fair and escalate: level 1 sheds the double, level 3
# (and hint/auto advice) keeps the higher tile instead of a double it
# cannot cover, reading only its own hand and the public ends.
# Rematch raises the level even at the full table; next and reset
# preserve it, and the view names the level and the SCORE.
expect {
    t = table(["8-8 12-4", "3-3"], [8, 12, 12], "9-9")
    m = table(["12-3", "6-2 5-5"], [12, 12, 12], "9-9")
    won = run({ ..m, rounds: 1, scores: [0, 30], streak: 1 }, ["play 12-3"])
    solo = run(init(1), ["new 42 2 1", "solo"])
    cpu_best_play({ ..t, cpu_level: 1 }, 0) == "play 8-8 p1"
    and cpu_best_play({ ..t, cpu_level: 3 }, 0) == "play 12-4 mex"
    and best_play(t, 0) == "play 12-4 mex"
    and run(won, ["rematch"]).cpu_level == 2
    and Str.contains(run(won, ["rematch"]).last_msg, "cpu level 2")
    and run({ ..won, rounds: 13, players: 4, cpu_level: 3 }, ["rematch"]).cpu_level == 4
    and run(won, ["next"]).cpu_level == 1 and run(won, ["next"]).streak == 2
    and run({ ..won, cpu_level: 4 }, ["reset"]).cpu_level == 4
    and run({ ..won, cpu_level: 4 }, ["reset"]).streak == 0
    and run({ ..t, cpu_level: 3 }, ["new 9 2 1"]).cpu_level == 3
    and List.any(projection(solo, "p1"), |l| l == "cpu: level 1, every seat after p1 is computer")
    and List.any(projection(solo, "p1"), |l| Str.starts_with(l, "SCORE: p1=0 p2=0"))
    and button_labels(won, 0) == ["rematch", "next", "reset", "help"]
}

# Junk is loud and changes nothing at all, not even the step count:
# unknown words, extra words, a tile that is not a tile and an empty
# line all fail with a reason and leave the table exactly as it was.
expect {
    m = table(["12-3 4-4", "3-3"], [12, 12, 12], "9-9")
    junk = run(m, ["fly", "draw now", "play 99", ""])
    Str.starts_with(junk.last_msg, "ERROR: empty_command - ")
    and junk.steps == m.steps and junk.hands == m.hands and junk.ends == m.ends
    and junk.moves == m.moves and junk.turn == m.turn and junk.scores == m.scores
    and run(m, ["help"]).steps == m.steps + 1
}

# Forged snapshots stay bounded: an out-of-range cpu level, a cpu
# match that was peeked at, hint digits past the hint total, a streak
# that contradicts a finished match, and a raw hint smuggled in the
# saved message are all refused. The finished match is a real solo
# match played out with `auto`, so its snapshot replays to the same
# winner; a `table` hand is not the seed's deal, so a snapshot of one
# cannot replay to done and would not exercise the streak check.
expect {
    m = bot_steps(init(42), 6)
    finished = auto_until_done(run(init(1), ["new 42 2 1", "solo"]), 1000)
    bad_streak = if finished.winner == 0 { 0 } else { 1 }
    raw_hint = "{\"v\":\"MEXTRAIN-1\",\"seed\":42,\"players\":2,\"rounds\":1,\"moves\":[],\"viewer\":\"p1\",\"steps\":0,\"last_msg\":\"HINT best play: play 12-11 p1\"}"
    snapshot(restore(snapshot({ ..m, cpu_level: 100 }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, cpu_level: 0 }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, cpu: Bool.True, peeked: Bool.True }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..m, hint_pack: 1 }))) == snapshot(init(0))
    and snapshot(restore(snapshot({ ..finished, streak: bad_streak }))) == snapshot(init(0))
    and snapshot(restore(raw_hint)) == snapshot(init(0))
    and finished.phase == "done" and snapshot(restore(snapshot(finished))) == snapshot(finished)
}


# Only the active seat gets commands drawn from their own legal tile/trains.
# Waiting players and spectators receive no command exposing those tiles.
expect {
    chosen = table(["12-3 4-4", "12-4 5-5"], [12, 12, 12], "9-9")
    no_play = table(["4-4 5-5", "12-4"], [12, 12, 12], "9-9")
    first = first_play(init(42))
    afterward = run(init(42), [first])
    Str.starts_with(first, "play ")
    and Str.contains(view(init(42)), first)
    and afterward.turn == 1
    and snapshot(restore(snapshot(afterward))) == snapshot(afterward)
    and legal_plays(chosen, 0) == ["12-3 p1", "12-3 mex"]
    and Str.contains(view(chosen), "Play 12-3 p1")
    and !(Str.contains(view(chosen), "Play 4-4"))
    and !(Str.contains(view({ ..chosen, viewer: "p2" }), "Play 12-3"))
    and !(Str.contains(view({ ..chosen, viewer: "spectator" }), "Play 12-3"))
    and Str.contains(view(no_play), "Draw a tile")
    and Str.contains(view({ ..no_play, drew: Bool.True }), "Pass turn")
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
    sample = "{\"scores\":[100,20]}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"scores\":[150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"scores\":[100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"scores\":[75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
