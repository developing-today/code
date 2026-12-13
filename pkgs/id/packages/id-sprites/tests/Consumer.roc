import kit.Sprites
import lib.Screen

Consumer := {}.{}

# Oracle: the API crosses the package boundary and produces direct screen/1
# input, including clipped, transparent and odd-height half-block rows.
small : Sprites.Frame
small = { ms: 100, pixels: [1, 0, 0, 1, 1, 0] }

expect {
    rows = Sprites.icon_rows("ember", 2, small)
    doc = Screen.render_rows_json(2, 2, rows)
    List.len(rows) == 2 and Str.contains(doc, "[\"▀▄\",\"▀ \"]")
}

# Oracle: a named lookup and a digest lookup of the same source must agree.
expect match Sprites.lookup("hero/scout") {
    Err(_) => Bool.False
    Ok(hero) => match Sprites.by_hash(hero.hash) {
        Err(_) => Bool.False
        Ok(copy) => {
            switched = Sprites.skin(hero, "hero/keeper")
            frame = Sprites.pose(switched, 110)
            lines = Sprites.tint_rows("grove", hero.width, frame)
            List.len(Str.to_utf8(hero.hash)) == 64 and
                copy.name == hero.name and Sprites.valid(copy) and
                Sprites.pose(copy, 0).pixels == Sprites.pose(hero, 0).pixels and
                List.len(Sprites.palette("grove")) == 33 and
                switched.name == "hero/keeper" and
                Sprites.skin(hero, "missing").name == hero.name and
                Sprites.skin(hero, "tree/oak").name == hero.name and
                List.len(lines) == 24 and List.all(lines, |pieces| List.len(pieces) == 24)
        }
    }
}

# Oracle: the sixteen NESW combinations select the corresponding terrain.
expect List.all(List.map_with_index(List.repeat(0.U8, 16), |_, n| {
    edges = Sprites.mask(n % 2 == 1, (n / 2) % 2 == 1, (n / 4) % 2 == 1, n >= 8)
    match Sprites.tile("grass", edges) {
        Err(_) => Bool.False
        Ok(tile) => tile.name == Str.concat("terrain/grass-", n.to_str())
    }
}), |passed| passed)

expect match Sprites.tile("road", 10) {
    Err(_) => Bool.False
    Ok(overlay) => overlay.name == "path/road-10"
}
