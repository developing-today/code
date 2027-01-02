import lib.RocJson
import lib.Screen
import lib.Key
import lib.Term
import primitives.OptionalCap
import primitives.Cohort

# Space Invaders, as a Roc world program (#14938, slice 4 of #14861).
#
# One player defends the bottom of a 40x20 field against a 4x8 alien
# formation that marches sideways, drops a row at each edge, and drops
# bombs. The game advances on the host's `time.tick:500` subscription;
# the player moves and fires with key events. Everything is a pure
# function of (model, event): ticks and keystrokes are journaled like
# any other world input, the bomb pattern comes from a xorshift PRNG
# carried in the model, and the journal replays a game exactly.
#
# Goal: clear wave 5 to win (then endless waves), and never let the
# formation land. Controls: Left/Right arrows, A/D or J/L move two
# columns per press, Space/Up/F/W/K fires, P pauses/resumes, Enter
# (or R) starts the next wave after a clear and retries after a loss,
# and the text commands left/right/fire/pause/next/reset/help (any
# case, padded ok) do the same from a text box or terminal. The
# frame declares its button row — [Left] [Right] [Fire] [Pause] /
# [Next] [Reset] — for the default-controls deck. Clearing a wave
# pays a 100*wave bonus and an extra life (max 5); the formation
# marches faster as it thins and in later waves, starts lower, and
# bombs more often and in greater numbers, like the arcade original
# turned up. Every dead press answers on the status line instead of
# failing silently, and the best score survives resets.
#
# The frame is data: `view`/`layout` render a `Screen` and the shell
# paints it in whichever presentation mode the session negotiated
# (alternate, primary, or low-write text, #14936/#14937). The game
# never changes when the mode does.

Model : {
    phase : Str,
    score : U64,
    lives : U64,
    wave : U64,
    ticks : U64,
    rng : U64,
    player_x : U64,
    dir : U64,
    ox : U64,
    oy : U64,
    aliens : Str,
    bullet_on : U64,
    bullet_x : U64,
    bullet_y : U64,
    bombs : List({ x : U64, y : U64 }),
    best : U64,
    msg : Str,
    difficulty : Str,
    refused_caps : List(Str),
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

# --- field geometry ----------------------------------------------------------

field_width : U64
field_width = 40

field_rows : U64
field_rows = 20

player_row : U64
player_row = 19

alien_rows : U64
alien_rows = 4

alien_cols : U64
alien_cols = 8

## HUD + 20 field rows + ground rule + status line + two button rows.
frame_height : U64
frame_height = 25

## Clearing this wave wins the game; later waves are endless.
final_wave : U64
final_wave = 5

## The full formation: alien_rows x alien_cols live cells, row-major.
formation : Str
formation = "11111111111111111111111111111111"

# --- lifecycle ---------------------------------------------------------------

init : U64 -> Model
init = |seed| {
    rng = if seed == 0 { 2685821657736338717 } else { seed }
    {
        phase: "playing",
        score: 0,
        lives: 3,
        wave: 1,
        ticks: 0,
        rng: rng,
        player_x: 20,
        dir: 1,
        ox: 1,
        oy: 1,
        aliens: formation,
        bullet_on: 0,
        bullet_x: 0,
        bullet_y: 0,
        bombs: [],
        best: 0,
        msg: wave_msg(1),
        difficulty: "normal",
        refused_caps: [],
    }
}

## The status-line greeting for a wave: goal first, danger named.
wave_msg : U64 -> Str
wave_msg = |wave|
    if wave == final_wave {
        "FINAL WAVE - CLEAR IT TO WIN!"
    } else if wave > final_wave {
        "ENDLESS WAVE ${wave.to_str()} - SURVIVE!"
    } else {
        "WAVE ${wave.to_str()} - 32 INVADERS INBOUND!"
    }

## A fresh formation for `wave`, keeping score, lives, best, and the
## PRNG. Later waves start lower (capped, so the ship still has room
## to work) instead of topping out at wave 4 forever.
wave_start : Model, U64 -> Model
wave_start = |model, wave| {
    oy = if wave < 7 { wave } else { 7 }
    {
        phase: "playing",
        score: model.score,
        lives: model.lives,
        wave: wave,
        ticks: model.ticks,
        rng: model.rng,
        player_x: 20,
        dir: 1,
        ox: 1,
        oy: oy,
        aliens: formation,
        bullet_on: 0,
        bullet_x: 0,
        bullet_y: 0,
        bombs: [],
        best: if model.best > model.score { model.best } else { model.score },
        msg: wave_msg(wave),
        difficulty: "normal",
        refused_caps: [],
    }
}

## A brand-new game that keeps the two things a reset must not drop:
## the best score and the PRNG stream (so a retry is not a replay of
## the exact same bomb pattern).
reset_game : Model -> Model
reset_game = |model| {
    fresh = wave_start({ ..model, score: 0, lives: 3 }, 1)
    { ..fresh, best: if model.best > model.score { model.best } else { model.score }, msg: "NEW GAME - CLEAR WAVE 5 TO WIN!" }
}

# --- update ------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d }
                Err(_) => m_cap
            }
        } else {
            next = { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
            if next.score > m_cap.score and m_cap.difficulty != "normal" {
                delta = next.score - m_cap.score
                { ..next, score: m_cap.score + Cohort.difficulty_score_bonus(delta, m_cap.difficulty) }
            } else {
                next
            }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _pid, ev|
    match RocJson.decode(ev) {
        Ok(event) =>
            match RocJson.get(event, "cap") {
                Ok(cap_value) =>
                    match RocJson.as_string(cap_value) {
                        Ok(name) => if name == "time.tick" { tick(model) } else { model }
                        Err(_) => input(model, ev)
                    }

                Err(_) => input(model, ev)
            }

        Err(_) => input(model, ev)
    }

help_msg : Str
help_msg = "A/D MOVE SPACE FIRE P PAUSE ENTER NEXT"

unknown_msg : Str
unknown_msg = "UNKNOWN - TRY LEFT FIRE PAUSE NEXT RESET"

## Participant input: button/text commands, or raw terminal bytes.
## Text commands are trimmed and case-folded, so the button deck, a
## text box, and the Quake terminal all speak the same language
## (" FIRE ", "Shoot", and "[Fire]" are one command). An unrecognized
## word answers on the status line; it never falls through to
## Key.parse, where "help" would otherwise move and pause by letter.
input : Model, Str -> Model
input = |model, ev| {
    cmd = normalize(ev)
    if Str.starts_with(Str.trim(ev), "{") {
        # Host JSON that is not a tick is not player input; never let
        # its letters steer the ship through Key.parse.
        model
    } else if cmd == "left" or cmd == "[left]" or cmd == "a" or cmd == "j" or cmd == "<" {
        apply_key(model, Left)
    } else if cmd == "right" or cmd == "[right]" or cmd == "d" or cmd == "l" or cmd == ">" {
        apply_key(model, Right)
    } else if cmd == "fire" or cmd == "[fire]" or cmd == "shoot" or cmd == "space" or cmd == "f" or cmd == "w" or cmd == "k" or ev == " " {
        apply_key(model, Up)
    } else if cmd == "pause" or cmd == "[pause]" or cmd == "p" {
        toggle_pause(model)
    } else if cmd == "resume" {
        if model.phase == "paused" { toggle_pause(model) }
        else if model.phase == "playing" { { ..model, msg: "NOT PAUSED - KEEP FIRING!" } }
        else { { ..model, msg: "ENTER = NEXT   RESET = NEW GAME" } }
    } else if cmd == "next" or cmd == "[next]" or cmd == "enter" or cmd == "continue" or cmd == "start" or cmd == "r" {
        advance_after_end(model)
    } else if cmd == "reset" or cmd == "[reset]" or cmd == "restart" or cmd == "retry" or cmd == "new" {
        reset_game(model)
    } else if cmd == "help" or cmd == "?" or cmd == "h" {
        { ..model, msg: help_msg }
    } else if is_word(cmd) {
        { ..model, msg: unknown_msg }
    } else {
        List.fold(Key.parse(ev), model, apply_key)
    }
}

## Trim and ASCII-lowercase a text command.
normalize : Str -> Str
normalize = |ev| {
    lowered = List.map(Str.to_utf8(Str.trim(ev)), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte })
    match Str.from_utf8(lowered) {
        Ok(text) => text
        Err(_) => ""
    }
}

## A plain word (letters, spaces, ?) is a text command, known or not;
## anything else (escape sequences, digits, symbols) is raw keys.
is_word : Str -> Bool
is_word = |cmd|
    cmd != "" and List.all(Str.to_utf8(cmd), |byte| (byte >= 97 and byte <= 122) or byte == 32 or byte == 63)

toggle_pause : Model -> Model
toggle_pause = |model|
    if model.phase == "playing" {
        { ..model, phase: "paused", msg: "PAUSED - P OR ENTER TO RESUME" }
    } else if model.phase == "paused" {
        { ..model, phase: "playing", msg: "" }
    } else {
        { ..model, msg: "ENTER = NEXT   RESET = NEW GAME" }
    }

apply_key : Model, Key -> Model
apply_key = |model, key|
    if model.phase == "playing" {
        match key {
            Left | Char("a") | Char("A") | Char("j") | Char("J") => move_player(model, 0)
            Right | Char("d") | Char("D") | Char("l") | Char("L") => move_player(model, 1)
            Up | Char(" ") | Char("f") | Char("F") | Char("w") | Char("W") | Char("k") | Char("K") => fire(model)
            Char("p") | Char("P") => toggle_pause(model)
            Char("h") | Char("H") | Char("?") => { ..model, msg: help_msg }
            Enter | Char("r") | Char("R") => advance_after_end(model)
            _ => { ..model, msg: unknown_msg }
        }
    } else if model.phase == "paused" {
        match key {
            Enter | Char("p") | Char("P") => toggle_pause(model)
            Char("h") | Char("H") | Char("?") => { ..model, msg: help_msg }
            _ => { ..model, msg: "PAUSED - P OR ENTER TO RESUME" }
        }
    } else {
        match key {
            Enter | Char("r") | Char("R") => advance_after_end(model)
            Char("h") | Char("H") | Char("?") => { ..model, msg: help_msg }
            _ => { ..model, msg: "ENTER = NEXT   RESET = NEW GAME" }
        }
    }

## After a wave clear (or the wave-5 win) the next wave starts;
## after a loss, a fresh game. Pressed mid-wave or mid-pause it
## explains itself instead of doing nothing.
advance_after_end : Model -> Model
advance_after_end = |model|
    if model.phase == "won" or model.phase == "victory" {
        wave_start(model, model.wave + 1)
    } else if model.phase == "lost" {
        reset_game(model)
    } else if model.phase == "paused" {
        toggle_pause(model)
    } else {
        { ..model, msg: "CLEAR ALL INVADERS FIRST - FIRE!" }
    }

## Two columns per press: one column per keystroke on a 40-wide field
## at a one-second tick felt like steering through treacle.
move_player : Model, U64 -> Model
move_player = |model, dir|
    if dir == 0 {
        if model.player_x == 1 {
            { ..model, msg: "EDGE OF FIELD!" }
        } else if model.player_x > 2 {
            { ..model, player_x: model.player_x - 2, msg: "" }
        } else {
            { ..model, player_x: 1, msg: "" }
        }
    } else {
        if model.player_x == field_width - 2 {
            { ..model, msg: "EDGE OF FIELD!" }
        } else if model.player_x + 3 < field_width {
            { ..model, player_x: model.player_x + 2, msg: "" }
        } else {
            { ..model, player_x: field_width - 2, msg: "" }
        }
    }

fire : Model -> Model
fire = |model|
    if model.bullet_on == 1 {
        { ..model, msg: "RELOADING - ONE BULLET AT A TIME" }
    } else {
        started = { ..model, bullet_on: 1, bullet_x: model.player_x, bullet_y: player_row - 1, msg: "" }
        collide_bullet(started)
    }

# --- the tick ----------------------------------------------------------------

## One host tick: bullet, formation march, bombs, in that order.
tick : Model -> Model
tick = |model|
    if model.phase != "playing" {
        model
    } else {
        stepped = { ..model, ticks: model.ticks + 1 }
        after_bullet = advance_bullet(stepped)
        if after_bullet.phase != "playing" {
            after_bullet
        } else {
            # The formation accelerates as it thins (arcade rule):
            # <=16 aliens march an extra step on odd ticks, <=8 every
            # tick. Later waves press harder still: an extra step
            # every 4th tick from wave 3, every 2nd from wave 6.
            marched_once = march(after_bullet)
            after_march = if marched_once.phase == "playing" and (aliens_left(marched_once) <= 8 or (aliens_left(marched_once) <= 16 and stepped.ticks % 2 == 1) or (marched_once.wave >= 3 and stepped.ticks % 4 == 0) or (marched_once.wave >= 6 and stepped.ticks % 2 == 0)) {
                march(marched_once)
            } else {
                marched_once
            }
            if after_march.phase != "playing" {
                after_march
            } else {
                spawn_bomb(move_bombs(after_march))
            }
        }
    }

## The bullet climbs three cells per tick, checking each cell it enters.
advance_bullet : Model -> Model
advance_bullet = |model|
    if model.bullet_on == 0 {
        model
    } else {
        step1 = bullet_step(model)
        step2 = if step1.bullet_on == 1 { bullet_step(step1) } else { step1 }
        if step2.bullet_on == 1 { bullet_step(step2) } else { step2 }
    }

bullet_step : Model -> Model
bullet_step = |model|
    if model.bullet_y == 0 {
        { ..model, bullet_on: 0 }
    } else {
        collide_bullet({ ..model, bullet_y: model.bullet_y - 1 })
    }

## If the bullet's cell is covered by a live alien, the alien dies.
collide_bullet : Model -> Model
collide_bullet = |model|
    match alien_at(model, model.bullet_x, model.bullet_y) {
        Ok(index) => {
            points = points_for_row(index / alien_cols)
            killed = { ..model, aliens: set_alien(model.aliens, index, 0), bullet_on: 0, score: model.score + points }
            if aliens_left(killed) == 0 {
                # Wave-clear bonus + extra life (capped): clearing wave 5+
                # awards a milestone bonus and keeps escalating endlessly.
                bonus = 100 * killed.wave
                total = killed.score + bonus
                nw = killed.wave + 1
                {
                    ..killed,
                    phase: "won",
                    score: total,
                    best: if killed.best > total { killed.best } else { total },
                    lives: if killed.lives < 5 { killed.lives + 1 } else { killed.lives },
                    msg: if killed.wave >= final_wave {
                        "WAVE ${killed.wave.to_str()} CLEAR! OVERCLOCK +${bonus.to_str()} -> WAVE ${nw.to_str()}"
                    } else {
                        "WAVE ${killed.wave.to_str()} CLEAR! BONUS +${bonus.to_str()}"
                    },
                }
            } else {
                { ..killed, best: if killed.best > killed.score { killed.best } else { killed.score }, msg: "+${points.to_str()} HIT! ${aliens_left(killed).to_str()} INVADERS LEFT" }
            }
        }

        Err(_) => model
    }

## The formation marches one cell; at the field edge it drops a row and
## turns around. A formation whose lowest live row reaches the player
## row has invaded: the game is lost.
march : Model -> Model
march = |model| {
    extent = live_extent(model)
    if extent.count == 0 {
        model
    } else if model.dir == 1 and model.ox + extent.max_col * 4 + 1 >= field_width - 1 {
        descend(model, extent)
    } else if model.dir == 0 and model.ox == 0 {
        descend(model, extent)
    } else if model.dir == 1 {
        { ..model, ox: model.ox + 1 }
    } else {
        { ..model, ox: model.ox - 1 }
    }
}

descend : Model, { count : U64, min_col : U64, max_col : U64, max_row : U64 } -> Model
descend = |model, extent| {
    drop_rows = 1
    dropped = { ..model, oy: model.oy + drop_rows, dir: if model.dir == 1 { 0 } else { 1 } }
    if dropped.oy + extent.max_row >= player_row {
        { ..dropped, lives: 0, phase: "lost", best: if dropped.best > dropped.score { dropped.best } else { dropped.score }, msg: "THEY LANDED! GAME OVER - ENTER RETRY" }
    } else {
        dropped
    }
}

## Bombs fall one cell per tick. A bomb that reaches the player's row
## inside the ship's span costs a life; one that falls past it is gone.
move_bombs : Model -> Model
move_bombs = |model| {
    fallen = List.map(model.bombs, |bomb| { x: bomb.x, y: bomb.y + 1 })
    hit = List.any(fallen, |bomb| bomb.y == player_row and bomb.x + 1 >= model.player_x and bomb.x <= model.player_x + 1)
    if hit {
        lives = if model.lives > 0 { model.lives - 1 } else { 0 }
        # Respawn centered with a clear sky: the hit costs a life,
        # not the next one too.
        cleared = { ..model, bombs: [], bullet_on: 0, lives: lives, player_x: 20, best: if model.best > model.score { model.best } else { model.score } }
        if lives == 0 {
            { ..cleared, phase: "lost", msg: "SHIP DESTROYED! ENTER TO RETRY" }
        } else if lives == 1 {
            { ..cleared, msg: "HULL HIT! LAST LIFE - DODGE!" }
        } else {
            { ..cleared, msg: "HULL HIT! ${lives.to_str()} LIVES LEFT" }
        }
    } else {
        { ..model, bombs: List.keep_if(fallen, |bomb| bomb.y < player_row) }
    }
}

## Bomb pressure by wave: at most 3 bombs in flight on wave 1, up to
## 6 from wave 4; a spawn chance of 4-in-12 on wave 1 (the old
## one-in-three) rising to 8-in-12 from wave 5.
bomb_cap : U64 -> U64
bomb_cap = |wave| 3 + (if wave > 4 { 3 } else if wave > 1 { wave - 1 } else { 0 })

bomb_chance : U64 -> U64
bomb_chance = |wave| 3 + (if wave > 5 { 5 } else { wave })

## One bomb per tick at most, from a deterministic PRNG draw, from
## the bottom alien of a drawn column.
spawn_bomb : Model -> Model
spawn_bomb = |model| {
    rng = xorshift(model.rng)
    drawn = { ..model, rng: rng }
    col = (rng / 8) % alien_cols
    if rng % 12 < bomb_chance(model.wave) and List.len(model.bombs) < bomb_cap(model.wave) {
        match bottom_alien(drawn, col) {
            Ok(alien) =>
                if alien.y + 1 < player_row {
                    { ..drawn, bombs: List.append(model.bombs, { x: alien.x + 1, y: alien.y + 1 }) }
                } else {
                    drawn
                }

            Err(_) => drawn
        }
    } else {
        drawn
    }
}

## xorshift64: shifts and xors only, so no arithmetic can overflow.
## (The pinned compiler puts these on the concrete type: U64.bitwise_xor,
## U64.shl_wrap, U64.shr_zf_wrap — there is no Num.bitwise_xor.)
xorshift : U64 -> U64
xorshift = |state| {
    a = U64.bitwise_xor(state, U64.shl_wrap(state, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# --- aliens ------------------------------------------------------------------

## The index of the live alien covering field cell (x, y), if any.
## Alien (row, col) sits at (ox + col * 4, oy + row) and is two cells wide.
alien_at : Model, U64, U64 -> Try(U64, {})
alien_at = |model, x, y|
    if y < model.oy or y >= model.oy + alien_rows or x < model.ox {
        Err({})
    } else {
        row = y - model.oy
        offset = x - model.ox
        col = offset / 4
        if col >= alien_cols or offset % 4 > 1 {
            Err({})
        } else {
            index = row * alien_cols + col
            if alien_alive(model.aliens, index) { Ok(index) } else { Err({}) }
        }
    }

## The bottom-most live alien of a column, as a field position.
bottom_alien : Model, U64 -> Try({ x : U64, y : U64 }, {})
bottom_alien = |model, col|
    List.fold([3, 2, 1, 0], Err({}), |acc, row|
        match acc {
            Ok(_) => acc
            Err(_) =>
                if alien_alive(model.aliens, row * alien_cols + col) {
                    Ok({ x: model.ox + col * 4, y: model.oy + row })
                } else {
                    Err({})
                }
        })

## Live formation extent: columns and lowest row still alive.
live_extent : Model -> { count : U64, min_col : U64, max_col : U64, max_row : U64 }
live_extent = |model|
    List.fold(
        List.map_with_index(Str.to_utf8(model.aliens), |cell, index| { cell: cell, index: index }),
        { count: 0, min_col: alien_cols - 1, max_col: 0, max_row: 0 },
        |acc, entry|
            if entry.cell == 49 {
                col = entry.index % alien_cols
                row = entry.index / alien_cols
                {
                    count: acc.count + 1,
                    min_col: if col < acc.min_col { col } else { acc.min_col },
                    max_col: if col > acc.max_col { col } else { acc.max_col },
                    max_row: if row > acc.max_row { row } else { acc.max_row },
                }
            } else {
                acc
            },
    )

aliens_left : Model -> U64
aliens_left = |model| live_extent(model).count

alien_alive : Str, U64 -> Bool
alien_alive = |aliens, index|
    match List.get(Str.to_utf8(aliens), index) {
        Ok(cell) => cell == 49
        Err(_) => Bool.False
    }

set_alien : Str, U64, U64 -> Str
set_alien = |aliens, index, alive| {
    cells = Str.to_utf8(aliens)
    cell = if alive == 1 { 49 } else { 48 }
    match List.set(cells, index, cell) {
        Ok(updated) =>
            match Str.from_utf8(updated) {
                Ok(text) => text
                Err(_) => formation
            }

        Err(_) =>
            match Str.from_utf8(cells) {
                Ok(text) => text
                Err(_) => formation
            }
    }
}

## Row values, top row worth most.
points_for_row : U64 -> U64
points_for_row = |row|
    if row == 0 {
        30
    } else if row == 3 {
        10
    } else {
        20
    }

# --- rendering ---------------------------------------------------------------

plain : { fg : U8, bg : U8, bold : Bool }
plain = { fg: 0, bg: 0, bold: Bool.False }

view : Model -> Str
view = |model| Screen.render_json(frame(model))

## Sessions with a viewport render through `layout`; the game renders
## at its declared dimensions and the host crops, so every mode and
## viewport sees the same frame.
layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

frame : Model -> Screen
frame = |model| {
    hud = "SCORE ${model.score.to_str()} LIVES ${model.lives.to_str()} WAVE ${model.wave.to_str()} LEFT ${aliens_left(model).to_str()}"
    base = Screen.put_text(Screen.new(field_width, frame_height), 0, 0, hud, plain)
    with_aliens = List.fold(
        List.map_with_index(Str.to_utf8(model.aliens), |cell, index| { cell: cell, index: index }),
        base,
        |screen, entry|
            if entry.cell == 49 {
                row = entry.index / alien_cols
                col = entry.index % alien_cols
                Screen.put_text(screen, model.ox + col * 4, 1 + model.oy + row, glyph_for_row(row), { fg: color_for_row(row), bg: 0, bold: Bool.False })
            } else {
                screen
            },
    )
    with_bombs = List.fold(model.bombs, with_aliens, |screen, bomb| Screen.put_text(screen, bomb.x, 1 + bomb.y, ":", { fg: 201, bg: 0, bold: Bool.False }))
    with_bullet = if model.bullet_on == 1 {
        Screen.put_text(with_bombs, model.bullet_x, 1 + model.bullet_y, "|", { fg: 231, bg: 0, bold: Bool.True })
    } else {
        with_bombs
    }
    with_player = Screen.put_text(with_bullet, model.player_x - 1, 1 + player_row, "/A\\", { fg: 51, bg: 0, bold: Bool.True })
    grounded = Screen.rule(with_player, 0, frame_height - 4, field_width, "=", { fg: 240, bg: 0, bold: Bool.False })
    # Status line: the last event's feedback, or the live danger/goal.
    with_status = Screen.put_text(grounded, 0, frame_height - 3, status_line(model), { fg: status_color(model), bg: 0, bold: Bool.True })
    # Declared button row for the default-controls deck; the same
    # words work as text-box / terminal commands.
    with_buttons = Screen.put_text(with_status, 0, frame_height - 2, "[Left] [Right] [Fire] [Pause]", { fg: 51, bg: 0, bold: Bool.False })
    decked = Screen.put_text(with_buttons, 0, frame_height - 1, "[Next] [Reset]  BEST ${model.best.to_str()}  ? HELP", { fg: 51, bg: 0, bold: Bool.False })
    if model.phase == "paused" {
        Screen.put_text(decked, 12, 10, "PAUSED - P TO RESUME", { fg: 226, bg: 0, bold: Bool.True })
    } else if model.phase == "victory" {
        Screen.put_text(decked, 5, 10, "YOU WIN! ENTER = ENDLESS MODE", { fg: 46, bg: 0, bold: Bool.True })
    } else if model.phase == "won" {
        Screen.put_text(decked, 5, 10, "WAVE CLEAR! ENTER = NEXT WAVE", { fg: 46, bg: 0, bold: Bool.True })
    } else if model.phase == "lost" {
        Screen.put_text(decked, 2, 10, "GAME OVER SCORE ${model.score.to_str()} ENTER=RETRY", { fg: 196, bg: 0, bold: Bool.True })
    } else {
        decked
    }
}

## What the player needs to hear right now: explicit feedback wins,
## then imminent danger, then the goal.
status_line : Model -> Str
status_line = |model|
    if model.msg != "" {
        model.msg
    } else if model.phase != "playing" {
        "ENTER = NEXT   RESET = NEW GAME"
    } else if List.any(model.bombs, |bomb| bomb.y >= player_row - 3) {
        "BOMB INBOUND - MOVE!"
    } else if aliens_left(model) > 0 and model.oy + live_extent(model).max_row >= player_row - 4 {
        "!! INVADERS LOW - CLEAR THEM NOW !!"
    } else if model.lives == 1 {
        "LAST LIFE - DODGE THE BOMBS!"
    } else if model.wave >= final_wave {
        "GOAL: CLEAR THIS WAVE TO WIN!"
    } else {
        "GOAL: CLEAR WAVE 5 - DON'T LET THEM LAND"
    }

status_color : Model -> U8
status_color = |model|
    if model.phase == "lost" {
        196
    } else if model.phase == "won" or model.phase == "victory" {
        46
    } else {
        226
    }

glyph_for_row : U64 -> Str
glyph_for_row = |row|
    if row == 0 {
        "<>"
    } else if row == 1 {
        "/\\"
    } else if row == 2 {
        "[]"
    } else {
        "{}"
    }

color_for_row : U64 -> U8
color_for_row = |row|
    if row == 0 {
        196
    } else if row == 1 {
        208
    } else if row == 2 {
        226
    } else {
        46
    }

# --- records, wants, snapshot ------------------------------------------------

result_outcome : Model -> Str
result_outcome = |model|
    if model.phase == "victory" {
        "win"
    } else if model.phase == "won" {
        "wave_clear"
    } else if model.phase == "lost" {
        "game_over"
    } else {
        "in_progress"
    }

result_summary : Model -> Str
result_summary = |model|
    "Space Invaders wave ${model.wave.to_str()} score ${model.score.to_str()} best ${model.best.to_str()} (${model.phase})"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| encode_or_crash(
    RocJson.Object([
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "lives", value: RocJson.Number(model.lives.to_str()) },
        { key: "wave", value: RocJson.Number(model.wave.to_str()) },
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "aliens_left", value: RocJson.Number(aliens_left(model).to_str()) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "ship_x", value: RocJson.Number(model.player_x.to_str()) },
        { key: "best", value: RocJson.Number(model.best.to_str()) },
        { key: "msg", value: RocJson.String(status_line(model)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("space-invaders") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "score", value: RocJson.Number(model.score.to_str()) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## The game runs on a half-second tick.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |_model| encode_or_crash(
    RocJson.Object([
        { key: "v", value: RocJson.Number("1") },
        { key: "subscribe", value: RocJson.Array([RocJson.String("time.tick:500")]) },
        { key: "requests", value: RocJson.Array([]) },
    ]),
)

## The whole model as one JSON object; `restore` reads it back with
## per-field defaults (legacy snapshots included) and reconciles
## impossible states, so a checkpoint the game cannot parse restarts
## sensibly rather than trapping or softlocking.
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
id_raw_snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "phase", value: RocJson.String(model.phase) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "lives", value: RocJson.Number(model.lives.to_str()) },
        { key: "wave", value: RocJson.Number(model.wave.to_str()) },
        { key: "ticks", value: RocJson.Number(model.ticks.to_str()) },
        { key: "rng", value: RocJson.Number(model.rng.to_str()) },
        { key: "player_x", value: RocJson.Number(model.player_x.to_str()) },
        { key: "dir", value: RocJson.Number(model.dir.to_str()) },
        { key: "ox", value: RocJson.Number(model.ox.to_str()) },
        { key: "oy", value: RocJson.Number(model.oy.to_str()) },
        { key: "aliens", value: RocJson.String(model.aliens) },
        { key: "bullet_on", value: RocJson.Number(model.bullet_on.to_str()) },
        { key: "bullet_x", value: RocJson.Number(model.bullet_x.to_str()) },
        { key: "bullet_y", value: RocJson.Number(model.bullet_y.to_str()) },
        { key: "bombs", value: RocJson.Array(List.map(model.bombs, |bomb| RocJson.Array([RocJson.Number(bomb.x.to_str()), RocJson.Number(bomb.y.to_str())]))) },
        { key: "best", value: RocJson.Number(model.best.to_str()) },
        { key: "msg", value: RocJson.String(model.msg) },
    ]),
)

## Legacy snapshots (no best/msg, possibly paused) restore with
## defaults — best starts at the restored score, pause is kept —
## and every field is reconciled so a hostile or half-written
## checkpoint cannot softlock the game: zero aliens mid-play is a
## wave clear, zero lives is a loss, a landed formation has invaded,
## an out-of-field bullet is gone, rng 0 (xorshift's fixed point,
## which would bomb the same column every tick) is reseeded, and
## score/wave/lives/bombs are capped before they can overflow.
restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text|
    match RocJson.decode(text) {
        Err(_) => init(0)
        Ok(event) => {
            fresh = init(0)
            aliens = string_field(event, "aliens")
            phase = string_field(event, "phase")
            score = clamp(num_field(event, "score", fresh.score), 0, 999999)
            bullet_x = clamp(num_field(event, "bullet_x", fresh.bullet_x), 0, field_width - 1)
            bullet_y = num_field(event, "bullet_y", fresh.bullet_y)
            rng = num_field(event, "rng", fresh.rng)
            msg = string_field(event, "msg")
            reconcile({
                phase: if phase == "won" or phase == "victory" or phase == "lost" or phase == "paused" { phase } else { "playing" },
                score: score,
                lives: if phase == "lost" { 0 } else { clamp(num_field(event, "lives", fresh.lives), 0, 5) },
                wave: clamp(num_field(event, "wave", fresh.wave), 1, 99),
                ticks: num_field(event, "ticks", fresh.ticks),
                rng: if rng == 0 { fresh.rng } else { rng },
                player_x: clamp(num_field(event, "player_x", fresh.player_x), 1, field_width - 2),
                dir: if num_field(event, "dir", fresh.dir) == 1 { 1 } else { 0 },
                ox: clamp(num_field(event, "ox", fresh.ox), 0, field_width - 2),
                oy: clamp(num_field(event, "oy", fresh.oy), 0, player_row),
                aliens: if valid_aliens(aliens) { aliens } else { formation },
                bullet_on: if num_field(event, "bullet_on", fresh.bullet_on) == 1 and bullet_y < player_row { 1 } else { 0 },
                bullet_x: bullet_x,
                bullet_y: clamp(bullet_y, 0, player_row - 1),
                bombs: List.take_first(bombs_field(event), 6),
                best: clamp(num_field(event, "best", score), 0, 999999),
                msg: if Str.count_utf8_bytes(msg) <= 40 { msg } else { "" },
                difficulty: "normal",
                refused_caps: [],
            })
        }
    }

valid_aliens : Str -> Bool
valid_aliens = |aliens|
    Str.count_utf8_bytes(aliens) == 32 and List.all(Str.to_utf8(aliens), |cell| cell == 48 or cell == 49)

reconcile : Model -> Model
reconcile = |model| {
    extent = live_extent(model)
    if model.lives == 0 {
        { ..model, phase: "lost", msg: if model.msg == "" { "GAME OVER - ENTER TO RETRY" } else { model.msg } }
    } else if extent.count == 0 and (model.phase == "playing" or model.phase == "paused") {
        { ..model, phase: "won", msg: if model.msg == "" { "WAVE CLEAR! ENTER = NEXT WAVE" } else { model.msg } }
    } else if (model.phase == "playing" or model.phase == "paused") and model.oy + extent.max_row >= player_row {
        { ..model, lives: 0, phase: "lost", msg: "THEY LANDED! GAME OVER - ENTER RETRY" }
    } else {
        model
    }
}

bombs_field = |event|
    match RocJson.get(event, "bombs") {
        Ok(value) =>
            match RocJson.as_array(value) {
                Ok(items) =>
                    List.keep_if(
                        List.map(items, |item|
                            match RocJson.as_array(item) {
                                Ok(pair) => {
                                    x = match List.get(pair, 0) {
                                        Ok(coord) => num_value(coord)
                                        Err(_) => 0
                                    }
                                    y = match List.get(pair, 1) {
                                        Ok(coord) => num_value(coord)
                                        Err(_) => 0
                                    }
                                    { x: x, y: y }
                                }

                                Err(_) => { x: 0, y: 0 }
                            }),
                        |bomb| bomb.x < field_width and bomb.y < field_rows,
                    )

                Err(_) => []
            }

        Err(_) => []
    }

## Clamp a restored scalar into the range the game can render and
## step without underflowing; snapshots are self-produced, but
## `restore` stays total on hostile text too.
clamp : U64, U64, U64 -> U64
clamp = |value, low, high|
    if value < low {
        low
    } else if value > high {
        high
    } else {
        value
    }

# --- JSON helpers --------------------------------------------------------------

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "space-invaders attempted to encode an invalid or oversized JSON value"
}

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

string_field = |value, key| match RocJson.as_string(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

num_value = |value| match RocJson.as_number(value) {
    Ok(text) =>
        match U64.from_str(text) {
            Ok(number) => number
            Err(_) => 0
        }

    Err(_) => 0
}

num_field = |value, key, fallback|
    match RocJson.get(value, key) {
        Ok(found) =>
            match RocJson.as_number(found) {
                Ok(_) => num_value(found)
                Err(_) => fallback
            }

        Err(_) => fallback
    }

# --- tests -------------------------------------------------------------------

expect aliens_left(init(0)) == 32
expect init(0).lives == 3
expect init(0).phase == "playing"

# Firing starts a bullet just above the ship; a second fire is a no-op.
expect fire(init(0)).bullet_on == 1
expect fire(init(0)).bullet_y == player_row - 1
expect fire(fire(init(0))).bullet_y == player_row - 1

# The player clamps at both field edges.
expect List.fold(List.repeat(Left, 30), init(0), apply_key).player_x == 1
expect List.fold(List.repeat(Right, 30), init(0), apply_key).player_x == field_width - 2

# A tick event is JSON; a key event is not. Both route through `update`.
expect update(init(0), 0, "{\"cap\":\"time.tick\",\"interval\":1000,\"now\":1}").ticks == 1
expect update(init(0), 0, " ").bullet_on == 1
expect update(init(0), 0, "\u(1b)[D").player_x == 18

# A bullet fired up a clear column leaves the field and despawns.
# (The pinned compiler takes single-expression expects in app files —
# the platform libraries' convention — so staged scenarios are named
# defs and the expects assert over them.)
cleared_column : Model
cleared_column = List.fold(List.repeat(0, 8), fire({ ..init(0), player_x: 2, ox: 20 }), |model, _| tick(model))

expect cleared_column.bullet_on == 0 and aliens_left(cleared_column) == 32

# Marching right, the formation turns around by descending, not by
# walking off the field.
marched_12 : Model
marched_12 = List.fold(List.repeat(0, 12), init(0), |model, _| tick(model))

expect marched_12.oy == 2 and marched_12.dir == 0

# Killing the last alien wins the wave; Enter starts the next one.
lone_shot : Model
lone_shot = collide_bullet({ ..init(0), aliens: "10000000000000000000000000000000", score: 0, bullet_on: 1, bullet_x: 2, bullet_y: 1 })

expect lone_shot.phase == "won" and lone_shot.score == 130 and lone_shot.lives == 4

next_wave : Model
next_wave = advance_after_end({ ..init(0), phase: "won", score: 500, wave: 1 })

expect next_wave.phase == "playing" and next_wave.wave == 2 and next_wave.score == 500 and aliens_left(next_wave) == 32

# A bomb on the ship's span costs a life and clears the sky.
bombed : Model
bombed = move_bombs({ ..init(0), bombs: [{ x: 20, y: player_row - 1 }] })

expect bombed.lives == 2 and List.is_empty(bombed.bombs)

# Losing the last life ends the game.
expect move_bombs({ ..init(0), lives: 1, bombs: [{ x: 20, y: player_row - 1 }] }).phase == "lost"

# Snapshot/restore round-trips a mid-game model exactly, and restore
# is total on garbage.
mid_game : Model
mid_game = spawn_bomb(tick(fire({ ..init(7), player_x: 13, score: 120 })))

expect snapshot(restore(snapshot(mid_game))) == snapshot(mid_game)

expect restore("not json at all").phase == "playing"
expect restore("not json at all").score == 0

# --- playthrough smoke (#14939) ----------------------------------------------
#
# A scripted game driven through `update` exactly as the host drives
# it: raw key bytes for input, JSON for the tick capability. The
# script steps right once, fires, and lets five ticks pass; on the
# fifth tick the bullet meets the marching formation's bottom row, so
# the score moves 0 -> 10 and the formation drops to 31 aliens. The
# same script runs against the built wasm in smoke/drive.mjs, and
# the rendering expects below pin the resulting frame in all three
# harness modes (#14861): the frame JSON document (alternate), the
# primary ANSI stream, and the text line diff (low-write text).

tick_event : Str
tick_event = "{\"cap\":\"time.tick\",\"interval\":1000,\"now\":1}"

playthrough : Model
playthrough = List.fold(
    ["d", " ", tick_event, tick_event, tick_event, tick_event, tick_event],
    init(0),
    |model, event| update(model, 0, event),
)

expect playthrough.score == 10 and playthrough.ticks == 5
expect playthrough.phase == "playing" and playthrough.lives == 3 and aliens_left(playthrough) == 31
expect playthrough.bullet_on == 0 and playthrough.player_x == 22
expect Str.starts_with(records(playthrough), "{\"score\":10,\"lives\":3,\"wave\":1,\"phase\":\"playing\",\"aliens_left\":31,\"ticks\":5,\"ship_x\":22,\"best\":")
expect Str.contains(records(playthrough), ",\"app_result\":{")
expect Str.contains(records(playthrough), "\"app_id\":\"space-invaders\"")
expect Str.contains(records(playthrough), "\"result_kind\":\"score\"")

invaded : Model
invaded = List.fold(List.repeat(0, 400), init(1), |model, _| tick(model))

expect invaded.phase == "lost" and invaded.lives == 0

# Frame JSON: the view is a screen document. (Asserted on the
# encoded text directly — a decode match here would leave one
# branch never taken during compile-time evaluation, which the
# compiler reports as an empirical unused-branch warning.)
expect List.len(Str.split_on(view(playthrough), "\"kind\":\"screen\"")) > 1

# Text mode: the first line is the HUD, and the transition from the
# opening frame reports the HUD row with its new text.
expect (List.first(Term.text_lines(frame(playthrough))) ?? "") == "SCORE 10 LIVES 3 WAVE 1 LEFT 31"
expect List.any(Term.diff_lines(Term.text_lines(frame(init(0))), frame(playthrough)), |entry| entry.row == 0 and entry.text == "SCORE 10 LIVES 3 WAVE 1 LEFT 31")

# Primary mode: a full repaint clears and cursor-addresses the HUD.
# The painter emits runs of changed cells, and a run breaks at every
# unchanged cell — the HUD's spaces are unchanged from the blank
# screen — so the HUD words arrive as separate runs ("SCORE", "10",
# "LIVES", ...), never as one spaced string. A transition stream
# likewise paints the shifted HUD words and is never empty for a
# frame that moved.
expect List.len(Str.split_on(Term.paint_primary_full(frame(playthrough)), "\u(1b)[2J")) > 1
expect List.len(Str.split_on(Term.paint_primary_full(frame(playthrough)), "\u(1b)[1;1H")) > 1
expect List.len(Str.split_on(Term.paint_primary_full(frame(playthrough)), "SCORE")) > 1
expect List.len(Str.split_on(Term.paint_primary_full(frame(playthrough)), "LIVES")) > 1
expect List.len(Str.split_on(Term.paint_primary(frame(init(0)), frame(playthrough)), "LIVES")) > 1

# Lane QU: two-column move, J/L/F aliases, thinning formation accelerates.
expect update(init(0), 0, "d").player_x == 22 and update(init(0), 0, "j").player_x == 18
expect update(init(0), 0, "f").bullet_on == 1
expect {
    thin = { ..init(0), aliens: "10000000000000000000000000000000", ox: 10, oy: 1 }
    tick(thin).ox == 12
}

# Button/text commands drive the same ship as raw keys; pause freezes.
expect update(init(0), 0, "left").player_x == 18
expect update(init(0), 0, "right").player_x == 22
expect update(init(0), 0, "fire").bullet_on == 1
expect {
    paused = update(init(0), 0, "pause")
    paused.phase == "paused" and tick(paused).ticks == paused.ticks
    and update(paused, 0, "pause").phase == "playing"
    and Str.contains(wants(init(0)), "time.tick:500")
}

# Lane VT: no silent dead presses — case/padding/aliases work, and
# unknown words, mid-wave Next, edge bumps, and reloading all answer.
expect update(init(0), 0, " FIRE ").bullet_on == 1 and update(init(0), 0, "Shoot").bullet_on == 1
expect update(init(0), 0, "[Left]").player_x == 18 and update(init(0), 0, "help").msg == help_msg
expect {
    unknown = update(init(0), 0, "warp")
    unknown.msg == unknown_msg and unknown.player_x == 20 and unknown.phase == "playing"
}
expect Str.contains(update(init(0), 0, "next").msg, "CLEAR ALL INVADERS")
expect Str.contains(fire(fire(init(0))).msg, "RELOADING")
expect Str.contains(move_player({ ..init(0), player_x: 1 }, 0).msg, "EDGE")
expect {
    paused = update(init(0), 0, "P")
    paused.phase == "paused"
    and Str.contains(update(paused, 0, "left").msg, "PAUSED")
    and update(paused, 0, "enter").phase == "playing"
}

# Escalation: lower starts, more and likelier bombs in later waves;
# reset keeps the best score instead of dropping it.
expect wave_start(init(0), 9).oy == 7 and Str.contains(wave_start(init(0), 5).msg, "FINAL WAVE")
expect bomb_cap(1) == 3 and bomb_cap(4) == 6 and bomb_chance(1) == 4 and bomb_chance(5) == 8
expect {
    reset = update({ ..init(0), score: 500, wave: 3, lives: 1, best: 777 }, 0, "reset")
    reset.phase == "playing" and reset.wave == 1 and reset.score == 0 and reset.lives == 3 and reset.best == 777
}

# The frame declares its buttons and names the danger/goal.
expect List.any(Term.text_lines(frame(init(0))), |line| Str.contains(line, "[Left] [Right] [Fire] [Pause]"))
expect List.any(Term.text_lines(frame(init(0))), |line| Str.contains(line, "[Next] [Reset]"))
expect Str.contains(status_line({ ..init(0), msg: "", oy: 12 }), "INVADERS LOW")
expect Str.contains(status_line({ ..init(0), msg: "" }), "CLEAR WAVE 5")

# Legacy snapshot (no best/msg, paused, rng 0, bullet out of field)
# restores reconciled, not softlocked; zero aliens mid-play is a clear.
legacy : Model
legacy = restore("{\"phase\":\"paused\",\"score\":250,\"lives\":2,\"wave\":2,\"ticks\":9,\"rng\":0,\"player_x\":20,\"dir\":1,\"ox\":1,\"oy\":2,\"aliens\":\"11111111111111111111111111111111\",\"bullet_on\":1,\"bullet_x\":20,\"bullet_y\":99,\"bombs\":[]}")

expect legacy.phase == "paused" and legacy.best == 250 and legacy.rng != 0 and legacy.bullet_on == 0
expect restore("{\"phase\":\"playing\",\"lives\":2,\"wave\":2,\"aliens\":\"00000000000000000000000000000000\"}").phase == "won"
expect aliens_left(restore("{\"phase\":\"playing\",\"aliens\":\"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\"}")) == 32

# Win played to completion through `update`: last alien of wave 5,
# shot down with the fire command and a host tick, then Next runs
# the endless wave 6 with score and lives carried over.
final_shot : Model
final_shot = List.fold(
    ["fire", tick_event],
    { ..init(0), phase: "playing", wave: 5, score: 1000, best: 1000, lives: 2, aliens: "10000000000000000000000000000000", ox: 10, oy: 15, player_x: 11, msg: "" },
    |model, event| update(model, 0, event),
)

expect final_shot.phase == "won" and final_shot.score == 1530 and final_shot.lives == 3 and final_shot.best == 1530
expect Str.contains(final_shot.msg, "OVERCLOCK")
expect {
    endless = update(final_shot, 0, "next")
    endless.phase == "playing" and endless.wave == 6 and endless.score == 1530 and aliens_left(endless) == 32
}

# Lose played to completion through `update`: the last life ends on
# a host tick, then restart begins a fresh game keeping the best.
final_bomb : Model
final_bomb = update({ ..init(0), lives: 1, score: 400, best: 900, bombs: [{ x: 20, y: player_row - 1 }] }, 0, tick_event)

expect final_bomb.phase == "lost" and final_bomb.lives == 0 and final_bomb.best == 900
expect Str.contains(final_bomb.msg, "SHIP DESTROYED")
expect {
    retry = update(final_bomb, 0, "restart")
    retry.phase == "playing" and retry.wave == 1 and retry.score == 0 and retry.lives == 3 and retry.best == 900
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:500\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:500\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
