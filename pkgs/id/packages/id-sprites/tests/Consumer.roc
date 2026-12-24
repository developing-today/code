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

# Oracle: a stock source is identical under name and either spelling of
# its SHA-256. No graph host is required for these three lookups.
expect match Sprites.resolve("hero/scout") {
    Err(_) => Bool.False
    Ok(hero) => {
        key = Str.concat("sha256:", hero.hash)
        Sprites.resolve(key) == Ok(hero) and Sprites.resolve(hero.hash) == Ok(hero)
    }
}

# Oracle: graph IDs and source hashes pin different identities. Simulate
# a host that converted an arbitrary ink to palette index 13. The indexed
# hash deliberately differs from the verified source. The width and slot
# are part of the app's contract, independently of the source identity.
source_digest : Str
source_digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
indexed_digest : Str
indexed_digest = "1123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
revision : Str
revision = Str.concat("content/raw-blake3-256.", source_digest)

spare : Sprites.Asset
spare = {
    name: "user/dot", slot: "icon", hash: indexed_digest, width: 1, height: 1,
    frames: [{ ms: 110, pixels: [13] }],
}

stock : Sprites.Asset
stock = { ..spare, name: "stock/dot", frames: [{ ms: 110, pixels: [0] }] }

response : Sprites.Reply
response = { key: spare.name, id: revision, sha256: source_digest, asset: spare }

expect Sprites.request(stock, revision) == { key: revision, slot: "icon", width: 1, height: 1, frames: 1 }
expect Sprites.bind(stock, spare.name, response) == spare
expect Sprites.bind(stock, revision, { ..response, key: revision }) == spare
expect Sprites.bind(stock, source_digest, { ..response, key: source_digest }) == spare
expect {
    key = Str.concat("sha256:", source_digest)
    Sprites.bind(stock, key, { ..response, key }) == spare
}

# Stale results, redirects to a different name, corrupted tags, wrong
# pins and incompatible geometry all preserve the current sprite.
expect Sprites.bind(stock, "user/new", response) == stock
expect Sprites.bind(stock, "user/new", { ..response, key: "user/new" }) == stock
expect Sprites.bind(stock, revision, { ..response, key: revision, id: Str.concat("content/raw-blake3-256.", indexed_digest) }) == stock
expect Sprites.bind(stock, indexed_digest, { ..response, key: indexed_digest }) == stock
expect Sprites.bind(stock, spare.name, { ..response, sha256: "" }) == stock
expect Sprites.bind(stock, spare.name, { ..response, id: "content/raw-blake3-256.abc" }) == stock
expect Sprites.bind(stock, spare.name, { ..response, asset: { ..spare, slot: "tile" } }) == stock
expect Sprites.bind(stock, spare.name, { ..response, asset: { ..spare, width: 2 } }) == stock
expect Sprites.bind(stock, spare.name, { ..response, asset: { ..spare, frames: [{ ms: 110, pixels: [33] }] } }) == stock

# Oracle: sprite asset metric helpers, transparency checks, and one-shot layer constructor.
expect Sprites.frame_count(spare) == 1
expect Sprites.pixel_count(spare) == 1
expect Sprites.has_transparency({ ms: 100, pixels: [1, 0, 2] })
expect !Sprites.has_transparency({ ms: 100, pixels: [1, 2, 3] })
expect {
    fx = Sprites.once_layer(spare, 4, 7, 250)
    fx.x == 4 and fx.y == 7 and fx.start_ms == 250 and !fx.looping and fx.asset.name == spare.name
}
