import kit.Commands
import kit.Panel
import shared.Portions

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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 160, "Lengths are metres, depths, widths and diameters are millimetres. For a bag count, add the litres of mixed concrete one bag makes, from its label. ${help}", { reset: init, example, apply })

## `lines` holds the last result and `command` the input that made it.
Model : { lines : List(Str), command : Str, message : Str, ok : Bool }

title = "Concrete & Gravel Volume"
app_id = "concrete-gravel-calc"
help = "Enter slab 4 3 100 20 for a 4 m by 3 m slab 100 mm deep with bags that make 20 L each, footing 12 400 300 for a 12 m strip 400 mm wide and 300 mm deep, post 300 600 6 for six holes 300 mm across and 600 mm deep, or gravel 20 75 for 20 square metres 75 mm deep. The bag size is optional on the first three."

init : U64 -> Model
init = |_seed| { lines: [], command: "", message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["slab", "4", "3", "100", "20"])

done : List(Str), List(Str), Str -> Model
done = |words, result, message| { lines: result, command: Str.join_with(words, " "), ok: Bool.True, message }

within : U64, U64, U64 -> Bool
within = |value, low, high| value != Portions.invalid and value >= low and value <= high

apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "slab" => slab(model, words)
    "footing" => footing(model, words)
    "post" => post(model, words)
    "gravel" => gravel(model, words)
    _ => Commands.fail(model, help)
}

spare = "Order a little extra for spillage, spreading and uneven ground."
depth_message = "Use a whole depth from 1 to 3000 mm."
yield_message = "Use the litres one bag makes, from 0.1 to 1000 L, as printed on the bag."

## The litres per bag in tenths, or 0 when the command leaves it out.
bag_yield : List(Str), U64 -> U64
bag_yield = |words, index| if List.len(words) > index { Portions.amount(Commands.arg(words, index), 1) } else { 0 }

slab : Model, List(Str) -> Model
slab = |model, words| {
    count = List.len(words)
    length = Portions.amount(Commands.arg(words, 1), 3)
    width = Portions.amount(Commands.arg(words, 2), 3)
    depth = Portions.amount(Commands.arg(words, 3), 0)
    per_bag = bag_yield(words, 4)
    if count < 4 or count > 5 {
        Commands.fail(model, help)
    } else if !within(length, 1, 999999) or !within(width, 1, 999999) {
        Commands.fail(model, "Use a length and a width from 0.001 to 999.999 m.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if count == 5 and !within(per_bag, 1, 10000) {
        Commands.fail(model, yield_message)
    } else {
        heading = "Slab ${metres(length)} m x ${metres(width)} m x ${depth.to_str()} mm"
        done(words, concrete(heading, length * width * depth, per_bag), spare)
    }
}

footing : Model, List(Str) -> Model
footing = |model, words| {
    count = List.len(words)
    length = Portions.amount(Commands.arg(words, 1), 3)
    width = Portions.amount(Commands.arg(words, 2), 0)
    depth = Portions.amount(Commands.arg(words, 3), 0)
    per_bag = bag_yield(words, 4)
    if count < 4 or count > 5 {
        Commands.fail(model, help)
    } else if !within(length, 1, 999999) {
        Commands.fail(model, "Use a footing length from 0.001 to 999.999 m.")
    } else if !within(width, 1, 3000) {
        Commands.fail(model, "Use a whole footing width from 1 to 3000 mm.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if count == 5 and !within(per_bag, 1, 10000) {
        Commands.fail(model, yield_message)
    } else {
        heading = "Footing ${metres(length)} m long, ${width.to_str()} mm wide, ${depth.to_str()} mm deep"
        done(words, concrete(heading, length * width * depth, per_bag), spare)
    }
}

post : Model, List(Str) -> Model
post = |model, words| {
    count = List.len(words)
    across = Portions.amount(Commands.arg(words, 1), 0)
    depth = Portions.amount(Commands.arg(words, 2), 0)
    holes = Portions.amount(Commands.arg(words, 3), 0)
    per_bag = bag_yield(words, 4)
    if count < 4 or count > 5 {
        Commands.fail(model, help)
    } else if !within(across, 1, 1000) {
        Commands.fail(model, "Use a whole hole diameter from 1 to 1000 mm.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if !within(holes, 1, 500) {
        Commands.fail(model, "Use from 1 to 500 holes.")
    } else if count == 5 and !within(per_bag, 1, 10000) {
        Commands.fail(model, yield_message)
    } else {
        plural = if holes == 1 { "post hole" } else { "post holes" }
        heading = "${holes.to_str()} ${plural} ${across.to_str()} mm across, ${depth.to_str()} mm deep"
        volume = rounded(pi_scaled * across * across * depth * holes, 4000000)
        message = "Each hole is a cylinder, worked with pi to six decimals. The posts themselves take up some of this space. ${spare}"
        done(words, concrete(heading, volume, per_bag), message)
    }
}

gravel : Model, List(Str) -> Model
gravel = |model, words| {
    count = List.len(words)
    area = Portions.amount(Commands.arg(words, 1), 2)
    depth = Portions.amount(Commands.arg(words, 2), 0)
    density = if count == 4 { Portions.amount(Commands.arg(words, 3), 0) } else { 1600 }
    if count < 3 or count > 4 {
        Commands.fail(model, help)
    } else if !within(area, 1, 10000000) {
        Commands.fail(model, "Use an area from 0.01 to 100000 square metres.")
    } else if !within(depth, 1, 3000) {
        Commands.fail(model, depth_message)
    } else if !within(density, 500, 5000) {
        Commands.fail(model, "Use a whole density from 500 to 5000 kg per cubic metre.")
    } else {
        volume = area * 10000 * depth
        tonnes = rounded(volume * density, 10000000000)
        message = if count == 4 {
            "Weight uses the density you gave. Compacted gravel settles, so order a little extra."
        } else {
            "Weight uses 1600 kg per cubic metre, a common estimating figure for loose gravel. Add your supplier's figure as a third number. Compacted gravel settles, so order a little extra."
        }
        done(
            words,
            [
                "Gravel over ${scaled(area, 2)} m² at ${depth.to_str()} mm deep",
                "Volume ${cubic(volume)}",
                "Weight about ${scaled(tonnes, 2)} t at ${density.to_str()} kg/m³",
            ],
            message,
        )
    }
}

## The volume lines for `mm3` cubic millimetres of concrete, with a bag count
## when `per_bag` (litres in tenths) is set.
concrete : Str, U64, U64 -> List(Str)
concrete = |heading, mm3, per_bag| {
    bags = if per_bag == 0 {
        "Add the litres one bag makes, from its label, for a bag count"
    } else {
        needed = (mm3 + per_bag * 100000 - 1) / (per_bag * 100000)
        noun = if needed == 1 { "bag" } else { "bags" }
        "${needed.to_str()} ${noun} at ${scaled(per_bag, 1)} L each, rounded up"
    }
    [heading, "Concrete ${cubic(mm3)}", bags]
}

## Pi to six decimals, times 10^6.
pi_scaled : U64
pi_scaled = 3141593

## Cubic millimetres as cubic metres and litres, like 1.2 m³ (1200 L).
cubic : U64 -> Str
cubic = |mm3| {
    litres = rounded(mm3, 1000000)
    "${metres(litres)} m³ (${litres.to_str()} L)"
}

## `num / den`, rounded half up.
rounded : U64, U64 -> U64
rounded = |num, den| (2 * num + den) / (2 * den)

## Thousandths as a decimal, dropping trailing zeros, like 1.2 or 0.045.
metres : U64 -> Str
metres = |n| {
    rest = n % 1000
    if rest == 0 {
        (n / 1000).to_str()
    } else {
        padding = if rest < 10 { "00" } else if rest < 100 { "0" } else { "" }
        digits = "${padding}${rest.to_str()}"
        trimmed = if rest % 100 == 0 { Str.from_utf8_lossy(List.take_first(Str.to_utf8(digits), 1)) } else if rest % 10 == 0 { Str.from_utf8_lossy(List.take_first(Str.to_utf8(digits), 2)) } else { digits }
        "${(n / 1000).to_str()}.${trimmed}"
    }
}

## A scaled number with `places` decimals, dropping trailing zeros.
scaled : U64, U64 -> Str
scaled = |n, places| {
    unit = if places == 1 { 10 } else { 100 }
    fraction = n % unit
    if fraction == 0 {
        (n / unit).to_str()
    } else if places == 2 and fraction < 10 {
        "${(n / unit).to_str()}.0${fraction.to_str()}"
    } else if places == 2 and fraction % 10 == 0 {
        "${(n / unit).to_str()}.${(fraction / 10).to_str()}"
    } else {
        "${(n / unit).to_str()}.${fraction.to_str()}"
    }
}

lines : Model -> List(Str)
lines = |model| model.lines

## The world host checkpoints only when a restored probe publishes the same
## records, and the records carry the status line, so the snapshot keeps it.
snapshot : Model -> Str
snapshot = |snap_model| Panel.with_status(snapshot_body(snap_model), snap_model.message, snap_model.ok)

restore : Str -> Model
restore = |snap_text| {
    snap_parts = Panel.split_status(snap_text)
    snap_restored = restore_body(snap_parts.body)
    if snap_parts.has_status and snapshot_body(snap_restored) == snap_parts.body {
        { ..snap_restored, message: snap_parts.message, ok: snap_parts.ok }
    } else {
        snap_restored
    }
}

snapshot_body : Model -> Str
snapshot_body = |model| model.command

restore_body : Str -> Model
restore_body = |text| if Str.starts_with(text, "slab ") or Str.starts_with(text, "footing ") or Str.starts_with(text, "post ") or Str.starts_with(text, "gravel ") { update(init(0), 1, text) } else { init(0) }

## Hand-checked oracles. A 4 m by 3 m slab 100 mm deep holds 4 x 3 x 0.1 =
## 1.2 cubic metres, which is 1200 L or 60 bags that make 20 L each.
expect lines(example(init(0))) == ["Slab 4 m x 3 m x 100 mm", "Concrete 1.2 m³ (1200 L)", "60 bags at 20 L each, rounded up"]
expect lines(update(init(0), 1, "slab 4 3 100")) == ["Slab 4 m x 3 m x 100 mm", "Concrete 1.2 m³ (1200 L)", "Add the litres one bag makes, from its label, for a bag count"]
expect List.get(lines(update(init(0), 1, "slab 2.5 1.25 75 10.5")), 1) == Ok("Concrete 0.234 m³ (234 L)")
expect List.get(lines(update(init(0), 1, "slab 2.5 1.25 75 10.5")), 2) == Ok("23 bags at 10.5 L each, rounded up")
expect List.get(lines(update(init(0), 1, "slab 0.001 0.001 1 1000")), 2) == Ok("1 bag at 1000 L each, rounded up")
expect List.get(lines(update(init(0), 1, "slab 999.999 999.999 3000")), 1) == Ok("Concrete 2999994 m³ (2999994000 L)")
# 12 m x 0.4 m x 0.3 m = 1.44 cubic metres.
expect lines(update(init(0), 1, "footing 12 400 300 20")) == ["Footing 12 m long, 400 mm wide, 300 mm deep", "Concrete 1.44 m³ (1440 L)", "72 bags at 20 L each, rounded up"]
# pi x 150^2 x 600 x 6 = 254469.0 cm3, so 254 L and 26 bags of 10 L.
expect lines(update(init(0), 1, "post 300 600 6 10")) == ["6 post holes 300 mm across, 600 mm deep", "Concrete 0.254 m³ (254 L)", "26 bags at 10 L each, rounded up"]
expect List.get(lines(update(init(0), 1, "post 100 1000 1")), 0) == Ok("1 post hole 100 mm across, 1000 mm deep")
# 20 square metres 75 mm deep is 1.5 cubic metres, 2.4 t at 1600 kg.
expect lines(update(init(0), 1, "gravel 20 75")) == ["Gravel over 20 m² at 75 mm deep", "Volume 1.5 m³ (1500 L)", "Weight about 2.4 t at 1600 kg/m³"]
expect List.get(lines(update(init(0), 1, "gravel 12.5 50 1750")), 2) == Ok("Weight about 1.09 t at 1750 kg/m³")
expect metres(1200) == "1.2" and metres(45) == "0.045" and metres(1440) == "1.44" and metres(3000) == "3" and metres(1005) == "1.005"
# Errors keep the previous result and say what to fix.
expect !update(init(0), 1, "slab 0 3 100").ok
expect !update(init(0), 1, "slab 4 3 0").ok
expect !update(init(0), 1, "slab 4 3 3001").ok
expect !update(init(0), 1, "slab 4 3 100.5").ok
expect !update(init(0), 1, "slab 4 3 100 0").ok
expect !update(init(0), 1, "slab 4 3").ok
expect !update(init(0), 1, "slab 4 3 100 20 1").ok
expect !update(init(0), 1, "slab -4 3 100").ok
expect !update(init(0), 1, "footing 12 3001 300").ok
expect !update(init(0), 1, "post 1001 600 6").ok
expect !update(init(0), 1, "post 300 600 501").ok
expect !update(init(0), 1, "post 300 600 0").ok
expect !update(init(0), 1, "gravel 0 75").ok
expect !update(init(0), 1, "gravel 20 75 499").ok
expect !update(init(0), 1, "gravel 20 75 5001").ok
expect !update(init(0), 1, "mix 4 3 100").ok
expect !update(init(0), 1, "").ok
expect lines(update(example(init(0)), 1, "slab 4 3 0")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot_body(example(init(0))) == "slab 4 3 100 20"
expect restore_body(snapshot_body(example(init(0)))) == example(init(0))
expect restore_body(snapshot_body(update(init(0), 1, "post 300 600 6 10"))) == update(init(0), 1, "post 300 600 6 10")
expect restore_body(snapshot_body(update(init(0), 1, "gravel 20 75"))) == update(init(0), 1, "gravel 20 75")
expect restore_body("") == init(0) and restore_body("mix 1") == init(0) and snapshot_body(init(0)) == ""
expect view(restore_body("footing 12 400 300 20")) == view(update(init(0), 1, "footing 12 400 300 20"))
expect Str.contains(view(example(init(0))), "Concrete & Gravel Volume") and Str.contains(records(example(init(0))), "60 bags at 20 L each")
