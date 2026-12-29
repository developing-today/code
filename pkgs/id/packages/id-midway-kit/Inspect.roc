import lib.RocText

## The stdio adapter every Midway game's `stdio/main.roc` shares: lines go to
## the game as player 1's keys, and the line `records` shows the game's
## records once instead of its board. `stdio_turns` is the same adapter for
## two-seat board games that answer every line with a status reply.
Inspect := {}.{
    ## Wrap a game program `{ init, update, view, records }` for the stdio
    ## platform. The model is `{ state, inspect }`; the next line after
    ## `records` goes back to the board.
    stdio = |game| {
        init: |seed| { state: (game.init)(seed), inspect: Bool.False },
        update: |m, line|
            if asks_records(line) {
                { ..m, inspect: Bool.True }
            } else {
                { state: (game.update)(m.state, player_one, line), inspect: Bool.False }
            },
        view: |m| if m.inspect { (game.records)(m.state) } else { (game.view)(m.state) },
    }

    ## `stdio` for games whose stdio also answers `state` with the records
    ## and starts over from seed 0 on `reset`.
    stdio_resettable = |game| {
        init: |seed| { state: (game.init)(seed), inspect: Bool.False },
        update: |m, line|
            if asks_records(line) or asks_state(line) {
                { ..m, inspect: Bool.True }
            } else if asks_reset(line) {
                { state: (game.init)(seed_zero), inspect: Bool.False }
            } else {
                { state: (game.update)(m.state, player_one, line), inspect: Bool.False }
            },
        view: |m| if m.inspect { (game.records)(m.state) } else { (game.view)(m.state) },
    }

    ## `stdio_resettable`'s commands plus the save: `snapshot` shows the save
    ## text, `restore <text>` loads one, `view` goes back to the board, and
    ## `quit` or `exit` prints `BYE <app_id>`. The game needs a `snapshot`
    ## and a `restore` besides `init`, `update`, `view` and `records`; the
    ## model's `inspect` is 0 for the board, 1 records, 2 the save, 3 bye.
    stdio_full = |game, app_id| {
        init: |seed| { state: (game.init)(seed), inspect: show_board },
        update: |m, line|
            if asks_records(line) or asks_state(line) {
                { ..m, inspect: show_records }
            } else if line_is(line, "snapshot") {
                { ..m, inspect: show_save }
            } else if line_is(line, "view") {
                { ..m, inspect: show_board }
            } else if Str.starts_with(line, "restore ") {
                rest = match Str.from_utf8(List.drop_first(Str.to_utf8(line), 8)) {
                    Ok(text) => text
                    Err(_) => ""
                }
                { state: (game.restore)(rest), inspect: show_board }
            } else if line_is(line, "quit") or line_is(line, "exit") {
                { ..m, inspect: show_bye }
            } else {
                { state: (game.update)(m.state, player_one, line), inspect: show_board }
            },
        view: |m|
            if m.inspect == show_records {
                (game.records)(m.state)
            } else if m.inspect == show_save {
                (game.snapshot)(m.state)
            } else if m.inspect == show_bye {
                "BYE ${app_id}"
            } else {
                (game.view)(m.state)
            },
    }

    ## A two-seat board game's line protocol: `READY`, `OK`, `BYE` and
    ## `RESET` replies that end in `summary(state)`, `records` or `state` for
    ## the records, and any other line as a move by `seat(state)`. A move is
    ## `OK <app_id> move=<line>` when the game's snapshot changes, and
    ## `ERR: move refused <line>` when it does not. The model is
    ## `{ game, reply }`, and `view` prints the reply.
    stdio_turns = |game, app_id, summary, seat| {
        init: |seed| {
            g = (game.init)(seed)
            { game: g, reply: "READY ${app_id} ${summary(g)}" }
        },
        update: |model, raw_line| {
            line = RocText.trim(raw_line)
            if Str.is_empty(line) {
                { game: model.game, reply: "OK ${app_id} ${summary(model.game)}" }
            } else if line_is(line, "quit") or line_is(line, "exit") {
                { game: model.game, reply: "BYE ${app_id} ${summary(model.game)}" }
            } else if asks_records(line) or asks_state(line) {
                { game: model.game, reply: (game.records)(model.game) }
            } else if asks_reset(line) or line_is(line, "RESET") {
                next = (game.update)(model.game, player_one, reset_move)
                { game: next, reply: "RESET ${app_id} ${summary(next)}" }
            } else {
                before = (game.snapshot)(model.game)
                next = (game.update)(model.game, seat(model.game), line)
                if (game.snapshot)(next) != before {
                    { game: next, reply: "OK ${app_id} move=${line} ${summary(next)}" }
                } else {
                    { game: next, reply: "ERR: move refused ${line} ${summary(next)}" }
                }
            }
        },
        view: |model| model.reply,
    }

    ## A live game's status line protocol: `READY <app_id> <summary>` on
    ## start, `BYE <app_id> <summary>` on `quit` or `exit`, the board on
    ## `view`, the records on `records` or `state`, and any other line as
    ## player 1's input answered with `OK <status(next)>`. The model is
    ## `{ game, reply }`, and `view` prints the reply.
    stdio_status = |game, app_id, summary, status| {
        init: |seed| {
            g = (game.init)(seed)
            { game: g, reply: "READY ${app_id} ${summary(g)}" }
        },
        update: |model, raw_line| {
            line = RocText.trim(raw_line)
            if line_is(line, "quit") or line_is(line, "exit") {
                { game: model.game, reply: "BYE ${app_id} ${summary(model.game)}" }
            } else if line_is(line, "view") {
                { game: model.game, reply: (game.view)(model.game) }
            } else if asks_records(line) or asks_state(line) {
                { game: model.game, reply: (game.records)(model.game) }
            } else {
                next = (game.update)(model.game, player_one, line)
                { game: next, reply: "OK ${status(next)}" }
            }
        },
        view: |model| model.reply,
    }
}

player_one : U64
player_one = 1

asks_records : Str -> Bool
asks_records = |line| line == "records"

seed_zero : U64
seed_zero = 0

asks_state : Str -> Bool
asks_state = |line| line == "state"

reset_move : Str
reset_move = "reset"

asks_reset : Str -> Bool
asks_reset = |line| line == "reset"

line_is : Str, Str -> Bool
line_is = |line, word| line == word

show_board : U64
show_board = 0

show_records : U64
show_records = 1

show_save : U64
show_save = 2

show_bye : U64
show_bye = 3
