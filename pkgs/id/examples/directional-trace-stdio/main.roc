app [program] {
    pf: platform "../roc-stdio/platform.roc",
    input: "../../packages/id-directional-input/package.roc",
}

import input.DirectionInput
import input.Contacts

## Pure Roc stdio guest for `../roc-stdio/platform.roc` (`roc_init`, `roc_update`,
## `roc_view` over `x64musl`; see `../roc-stdio/README.md` and `../roc-world/ABI.md`).
## Ignores the host `U64` seed/mode code in `init`, bounds contact IDs to `u32`
## (`<= 4294967295`), and emits escape-free newline-delimited state text from `view`.

Model : { held : DirectionInput.State, fingers : Contacts.State, tracked : Bool, reply : Str }
program = { init, update, view }

init : U64 -> Model
init = |_| { held: DirectionInput.start({}), fingers: Contacts.start({}), tracked: Bool.False, reply: "Type help for directional event commands." }

update : Model, Str -> Model
update = |model, raw| {
    words = List.keep_if(Str.split_on(Str.trim(raw), " "), |word| word != "")
    match words {
        [] | ["look"] => model
        ["help"] => { ..model, reply: "press/release <key|pad|touch> <n|e|s|w>; contact <id> <n|e|s|w>; lift <id>; cancel <source>; blur; look; quit" }
        ["quit"] => { ..model, reply: "BYE directional-trace" }
        ["blur"] => { held: DirectionInput.start({}), fingers: Contacts.start({}), tracked: Bool.False, reply: "CLEARED all sources" }
        ["contact", id, direction] => match (read_id(id), read_direction(direction)) {
            (Ok(pointer), Ok(axis)) => match Contacts.hold(model.fingers, pointer, axis) {
                Err(_) => { ..model, reply: "ERROR too many contacts" }
                Ok(fingers) => { ..model, fingers, tracked: Bool.True,
                    held: Contacts.project(fingers, model.held), reply: "CONTACT HELD" }
            }
            _ => { ..model, reply: "ERROR invalid contact ID or direction" }
        }
        ["lift", id] => match read_id(id) {
            Err(_) => { ..model, reply: "ERROR invalid contact ID" }
            Ok(pointer) => if !model.tracked { { ..model, reply: "No tracked contacts." } }
                else {
                    fingers = Contacts.release(model.fingers, pointer)
                    { ..model, fingers, held: Contacts.project(fingers, model.held), reply: "CONTACT RELEASED" }
                }
        }
        ["cancel", source] => match read_source(source) {
            Err(_) => { ..model, reply: "ERROR unknown source" }
            Ok(DirectionInput.Source.Touch) => { ..model, fingers: Contacts.start({}), tracked: Bool.False,
                held: DirectionInput.cancel(model.held, DirectionInput.Source.Touch), reply: "CLEARED one source" }
            Ok(device) => { ..model, held: DirectionInput.cancel(model.held, device), reply: "CLEARED one source" }
        }
        [verb, source, direction] => if verb != "press" and verb != "release" { { ..model, reply: "ERROR unknown command" } }
            else { match (read_source(source), read_direction(direction)) {
                (Ok(device), Ok(axis)) => {
                    down = verb == "press"
                    reply = if down { "PRESSED" } else { "RELEASED" }
                    match device {
                        DirectionInput.Source.Touch => {
                            clean = if model.tracked { DirectionInput.cancel(model.held, device) } else { model.held }
                            { ..model, held: DirectionInput.set(clean, device, axis, down), fingers: Contacts.start({}),
                                tracked: Bool.False, reply }
                        }
                        _ => { ..model, held: DirectionInput.set(model.held, device, axis, down), reply }
                    }
                }
                _ => { ..model, reply: "ERROR unknown source or direction" }
            } }
        _ => { ..model, reply: "ERROR unknown command" }
    }
}

read_id : Str -> Try(U64, [Invalid])
read_id = |value| {
    bytes = Str.to_utf8(value)
    if List.len(bytes) == 0 or List.len(bytes) > 10 { Err(Invalid) }
    else {
        parsed = List.fold(bytes, Ok(0.U64), |prior, byte| match prior {
            Err(_) => Err(Invalid)
            Ok(n) => if byte >= 48 and byte <= 57 { Ok(n * 10 + U8.to_u64(byte - 48)) } else { Err(Invalid) }
        })
        match parsed {
            Ok(n) => if n <= 4294967295 and U64.to_str(n) == value { Ok(n) } else { Err(Invalid) }
            Err(_) => Err(Invalid)
        }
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
