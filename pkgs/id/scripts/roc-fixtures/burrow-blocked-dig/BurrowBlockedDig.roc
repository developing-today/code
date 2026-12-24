module [BurrowBlockedDig]

import burrow.Game

BurrowBlockedDig := {}.{}

# Exercise only the public guest operations. A rock refusal can update facing
# and outcome but must not add a turn, movement, clearing, score or replay input.
expect {
    start = (Game.program.init)(1)
    east = "{\"kind\":\"Dig\",\"direction\":\"E\"}"
    south = "{\"kind\":\"Dig\",\"direction\":\"S\"}"
    first = (Game.program.update)(start, 1, east)
    before = (Game.program.update)(first, 1, east)
    blocked = (Game.program.update)(before, 1, east)
    refused = (Game.program.snapshot)(blocked)
    resumed = (Game.program.restore)(refused)
    after_refusal = (Game.program.update)(resumed, 1, south)
    control = (Game.program.update)(before, 1, south)

    Str.contains(refused, "\"outcome\":\"blocked-rock\"") and
        Str.contains(refused, "\"digger\":[2,1]") and
        Str.contains(refused, "\"cleared_count\":2") and
        Str.contains(refused, "\"turn\":2") and
        Str.contains(refused, "\"action_count\":2") and
        Str.contains(refused, "\"score\":20") and
        (Game.program.snapshot)(resumed) == refused and
        (Game.program.snapshot)(after_refusal) == (Game.program.snapshot)(control)
}
