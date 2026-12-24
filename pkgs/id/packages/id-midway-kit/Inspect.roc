## The stdio adapter every Midway game's `stdio/main.roc` shares: lines go to
## the game as player 1's keys, and the line `records` shows the game's
## records once instead of its board.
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
}

player_one : U64
player_one = 1

asks_records : Str -> Bool
asks_records = |line| line == "records"
