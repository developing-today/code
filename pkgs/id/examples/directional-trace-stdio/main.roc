app [program] {
    pf: platform "../roc-stdio/platform.roc",
    input: "../../packages/id-directional-input/package.roc",
}

import input.DirectionInput

Model : { held : DirectionInput.State, reply : Str }
program = { init, update, view }

init : U64 -> Model
init = |_| { held: DirectionInput.start({}), reply: "Type help for directional event commands." }

update : Model, Str -> Model
update = |model, raw| {
    words = List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "")
    match words {
        [] | ["look"] => model
        ["help"] => { ..model, reply: "press/release <key|pad|touch> <n|e|s|w>; cancel <source>; blur; look; quit" }
        ["quit"] => { ..model, reply: "BYE directional-trace" }
        ["blur"] => { held: DirectionInput.start({}), reply: "CLEARED all sources" }
        ["cancel", source] => match read_source(source) {
            Err(_) => { ..model, reply: "ERROR unknown source" }
            Ok(device) => { held: DirectionInput.cancel(model.held, device), reply: "CLEARED one source" }
        }
        [verb, source, direction] => if verb != "press" and verb != "release" { { ..model, reply: "ERROR unknown command" } }
            else { match (read_source(source), read_direction(direction)) {
                (Ok(device), Ok(axis)) => {
                    down = verb == "press"
                    { held: DirectionInput.set(model.held, device, axis, down), reply: if down { "PRESSED" } else { "RELEASED" } }
                }
                _ => { ..model, reply: "ERROR unknown source or direction" }
            } }
        _ => { ..model, reply: "ERROR unknown command" }
    }
}

read_source : Str -> Try(DirectionInput.Source, [Invalid])
read_source = |source| match source {
    "key" => Ok(DirectionInput.Source.Keyboard)
    "pad" => Ok(DirectionInput.Source.Pad)
    "touch" => Ok(DirectionInput.Source.Touch)
    _ => Err(Invalid)
}

read_direction : Str -> Try(DirectionInput.Direction, [Invalid])
read_direction = |direction| match direction {
    "n" => Ok(DirectionInput.Direction.North)
    "e" => Ok(DirectionInput.Direction.East)
    "s" => Ok(DirectionInput.Direction.South)
    "w" => Ok(DirectionInput.Direction.West)
    _ => Err(Invalid)
}

held_text : DirectionInput.Held -> Str
held_text = |held| {
    chars = [if held.north { "N" } else { "-" }, if held.east { "E" } else { "-" },
        if held.south { "S" } else { "-" }, if held.west { "W" } else { "-" }]
    Str.join_with(chars, "")
}

view : Model -> Str
view = |model| {
    axes = DirectionInput.axes(model.held)
    heading = Str.join_with(["INPUT x=", I64.to_str(axes.x), " y=", I64.to_str(axes.y)], "")
    holds = Str.join_with(["key=", held_text(model.held.keyboard), " pad=", held_text(model.held.pad),
        " touch=", held_text(model.held.touch)], "")
    Str.join_with([heading, holds, model.reply], "\n")
}
