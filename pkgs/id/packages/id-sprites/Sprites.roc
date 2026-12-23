import Gallery

## The host owns IO and the clock. The same input and elapsed time must paint
## the same indexed pixels on every target. Zero is transparent in all themes.
FrameData : { ms : U64, pixels : List(U64) }
AssetData : {
    name : Str,
    slot : Str,
    hash : Str,
    width : U64,
    height : U64,
    frames : List(FrameData),
}
LayerData : {
    asset : AssetData,
    x : U64,
    y : U64,
    start_ms : U64,
    looping : Bool,
}
RequestData : { key : Str, slot : Str, width : U64, height : U64, frames : U64 }
ReplyData : { key : Str, id : Str, sha256 : Str, asset : AssetData }
Piece : { text : Str, style : { fg : U8, bg : U8, bold : Bool } }
ThemePackData : {
    theme_id : Str,
    base_theme : Str,
    slot_overrides : List({ slot : Str, replacement : Str }),
    item_names : List({ item : Str, label : Str }),
}

Sprites := {}.{
    Frame : FrameData
    Asset : AssetData
    Layer : LayerData
    Request : RequestData
    Reply : ReplyData
    ThemePack : ThemePackData

    names : List(Str)
    names = Gallery.names

    themes : List(Str)
    themes = Gallery.themes

    ## List index is the pixel value. Unrecognized themes fall back to grove.
    palette : Str -> List(Str)
    palette = |theme| Gallery.palette(theme)

    ## Load once into application state. Only the requested sprite is decoded.
    lookup : Str -> Try(Asset, [Missing])
    lookup = |name| match Gallery.lookup(name) {
        Err(_) => Err(Missing)
        Ok(entry) => Ok({
            name,
            slot: entry.slot,
            hash: entry.hash,
            width: entry.width,
            height: entry.height,
            frames: List.map(entry.frames, |encoded| {
                ms: encoded.ms,
                pixels: List.map(Str.to_utf8(encoded.data), |byte| U8.to_u64(byte - 48)),
            }),
        })
    }

    ## The digest covers canonical source JSON, not its on-disk encoding.
    by_hash : Str -> Try(Asset, [Missing])
    by_hash = |digest| lookup(Gallery.by_hash(digest))

    ## Static lookup accepts a name or either spelling of a source hash.
    ## A graph ID always requires a verified host reply.
    resolve : Str -> Try(Asset, [Missing])
    resolve = |key| {
        if Str.starts_with(key, "content/raw-blake3-256.") { Err(Missing) }
        else if Str.starts_with(key, "sha256:") {
            by_hash(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(key), 7)))
        } else if hex_digest(key) { by_hash(key) }
        else { lookup(key) }
    }

    ## Ask the host once per selection. Continue drawing the current asset
    ## while loading. The host decides whether network access is allowed.
    request : Asset, Str -> Request
    request = |base, key| {
        key, slot: base.slot, width: base.width, height: base.height, frames: List.len(base.frames),
    }

    ## Check the current selection again after asynchronous completion. The
    ## source hash can differ from the hash of the indexed representation.
    ## Cryptographic verification belongs to the host before conversion.
    bind : Asset, Str, Reply -> Asset
    bind = |base, key, reply| {
        if key != reply.key or !matches_ref(key, reply) { base }
        else if compatible(base, reply.asset) { reply.asset }
        else { base }
    }

    ## N,E,S,W bits 1,2,4,8 indicate matching neighbors.
    mask : Bool, Bool, Bool, Bool -> U64
    mask = |north, east, south, west| {
        n = if north { 1 } else { 0 }
        e = if east { 2 } else { 0 }
        s = if south { 4 } else { 0 }
        w = if west { 8 } else { 0 }
        n + e + s + w
    }

    tile : Str, U64 -> Try(Asset, [Missing])
    tile = |material, edges| if edges > 15 { Err(Missing) }
        else {
            key = Str.join_with([material, "-", edges.to_str()], "")
            match lookup(Str.concat("terrain/", key)) {
                Ok(ground) => Ok(ground)
                Err(_) => lookup(Str.concat("path/", key))
            }
        }

    ## Structural checks for custom pixels supplied by a trusted host. The host
    ## verifies source hashes before it constructs these records.
    valid : Asset -> Bool
    valid = |asset| {
        count = List.len(asset.frames)
        asset.width > 0 and asset.width <= 512 and asset.height > 0 and asset.height <= 512 and
            count > 0 and count <= 256 and asset.width * asset.height * count <= 1048576 and
            asset.slot != "" and List.all(asset.frames, |image|
                image.ms > 0 and image.ms <= 60000 and
                List.len(image.pixels) == asset.width * asset.height and
                List.all(image.pixels, |color| color <= 32))
    }

    compatible : Asset, Asset -> Bool
    compatible = |base, replacement|
        base.slot == replacement.slot and same_size(base, replacement) and
            List.len(base.frames) == List.len(replacement.frames) and valid(replacement)

    for_slot : Str -> List(Str)
    for_slot = |slot| Gallery.for_slot(slot)

    variants : Asset -> List(Str)
    variants = |base| List.keep_if(Gallery.for_slot(base.slot), |name| match Gallery.lookup(name) {
        Err(_) => Bool.False
        Ok(item) => base.width == item.width and base.height == item.height and
            List.len(base.frames) == List.len(item.frames)
    })

    ## Skins affect rendering only. An old preference remains safe if a new
    ## game version removes the selected artwork or changes the footprint.
    skin : Asset, Str -> Asset
    skin = |base, choice| match resolve(choice) {
        Ok(candidate) => if compatible(base, candidate) { candidate } else { base }
        Err(_) => base
    }

    duration : Asset -> U64
    duration = |asset| List.fold(asset.frames, 0, |total, image| total + bounded_ms(image.ms))

    ## Number of frames in the sprite asset.
    frame_count : Asset -> U64
    frame_count = |asset| List.len(asset.frames)

    ## Pixel footprint (`width * height`) of each frame in the asset.
    pixel_count : Asset -> U64
    pixel_count = |asset| asset.width * asset.height

    ## True when the asset contains more than one animation frame.
    is_animated : Asset -> Bool
    is_animated = |asset| List.len(asset.frames) > 1

    ## Number of non-transparent (non-zero) pixels in a frame.
    opaque_pixel_count : Frame -> U64
    opaque_pixel_count = |image| List.fold(image.pixels, 0, |total, color| if color != 0 { total + 1 } else { total })

    ## Loop at the natural cadence. Intervals are closed on the left only.
    pose : Asset, U64 -> Frame
    pose = |asset, elapsed_ms| {
        period = duration(asset)
        if period == 0 { empty_image } else { once(asset, elapsed_ms % period) }
    }

    ## Play once and keep the last frame. Valid also at the maximum timestamp.
    once : Asset, U64 -> Frame
    once = |asset, elapsed_ms| {
        List.fold(asset.frames, { left: elapsed_ms, found: Bool.False, image: empty_image }, |acc, item| {
            ms = bounded_ms(item.ms)
            if acc.found { acc }
            else if acc.left < ms { { left: 0, found: Bool.True, image: item } }
            else { { left: acc.left - ms, found: Bool.False, image: item } }
        }).image
    }

    ## Frame indexes are zero-based. A zero-length or partial slice is an error.
    clip : Asset, U64, U64 -> Try(Asset, [OutOfRange])
    clip = |asset, start, count| {
        length = List.len(asset.frames)
        if start >= length or count == 0 or count > length - start { Err(OutOfRange) }
        else { Ok({ ..asset, hash: "", frames: List.sublist(asset.frames, { start, len: count }) }) }
    }

    ## Make a held pose from any frame of a clip.
    hold : Asset, U64, U64 -> Try(Asset, [OutOfRange])
    hold = |asset, index, ms| match List.get(asset.frames, index) {
        Err(_) => Err(OutOfRange)
        Ok(image) => if ms < 1 or ms > 60000 { Err(OutOfRange) }
            else { Ok({ ..asset, hash: "", frames: [{ ..image, ms }] }) }
    }

    ## Mixed slots may be chained deliberately, but never masquerade as skins.
    chain : Asset, Asset -> Try(Asset, [Incompatible])
    chain = |first, second| {
        target = if first.slot == second.slot { first.slot } else { "clip" }
        if !same_size(first, second) { Err(Incompatible) }
        else {
            combined = { ..first, slot: target, hash: "", frames: List.concat(first.frames, second.frames) }
            if valid(combined) { Ok(combined) } else { Err(Incompatible) }
        }
    }

    sequence : List(Asset) -> Try(Asset, [Incompatible])
    sequence = |clips| match List.get(clips, 0) {
        Err(_) => Err(Incompatible)
        Ok(first) => if !valid(first) { Err(Incompatible) }
            else {
                List.fold(List.drop_first(clips, 1), Ok(first), |acc, item| match acc {
                    Err(_) => Err(Incompatible)
                    Ok(previous) => chain(previous, item)
                })
            }
    }

    ## Rotate the selected inclusive palette band. Transparency never changes.
    shift : Frame, U64, U64, U64 -> Frame
    shift = |image, first, last, amount| {
        if first == 0 or first > last or last > 32 { image }
        else {
            size = last - first + 1
            { ..image, pixels: List.map(image.pixels, |color|
                if color >= first and color <= last { first + ((color - first + (amount % size)) % size) }
                else { color }) }
        }
    }

    layer : Asset, U64, U64 -> Layer
    layer = |asset, x, y| { asset, x, y, start_ms: 0, looping: Bool.True }

    ## Draw back-to-front, clipping overhang at the right and bottom. A
    ## non-looping layer disappears when it finishes. Empty for invalid bounds.
    scene : U64, U64, List(Layer), U64 -> Frame
    scene = |width, height, layers, elapsed_ms| {
        if width == 0 or height == 0 or width > 1024 or height > 1024 { empty_image }
        else {
            clear = List.repeat(0, width * height)
            result = List.fold(layers, clear, |out, part| {
                if elapsed_ms < part.start_ms or part.x >= width or part.y >= height or part.asset.width == 0 { out }
                else {
                    age = elapsed_ms - part.start_ms
                    if !part.looping and age >= duration(part.asset) { out }
                    else { paint(out, width, height, part, pose(part.asset, age)) }
                }
            })
            { ms: 1, pixels: result }
        }
    }

    ## Direct input to roc-world Screen.render_rows_json. Two columns per pixel.
    rows : U64, Frame -> List(List(Piece))
    rows = |width, image| tint_rows("grove", width, image)

    tint_rows : Str, U64, Frame -> List(List(Piece))
    tint_rows = |theme, width, image| render(theme, width, image, Bool.False)

    ## One column per pixel, two pixel rows per text row.
    icon_rows : Str, U64, Frame -> List(List(Piece))
    icon_rows = |theme, width, image| render(theme, width, image, Bool.True)

    thumbnails : U64, Frame -> List(List(Piece))
    thumbnails = |width, image| icon_rows("grove", width, image)

    ## Apply a festival or event ThemePack skin override for a slot if compatible,
    ## falling back safely to the base Asset when missing or incompatible.
    resolve_slot : ThemePack, Str, Asset -> Asset
    resolve_slot = |pack, slot, base| match List.find_first(pack.slot_overrides, |entry| entry.slot == slot) {
        Ok(entry) => skin(base, entry.replacement)
        Err(_) => base
    }

    ## Resolve a festival or event item display label with a safe fallback.
    label_for : ThemePack, Str, Str -> Str
    label_for = |pack, item, fallback| match List.find_first(pack.item_names, |entry| entry.item == item) {
        Ok(entry) => entry.label
        Err(_) => fallback
    }

    ## Emit a canonical JSON array describing sprite slots, geometry, frames, and hashes
    ## so hosts can validate custom art packs without decoding pixel streams.
    encode_slot_manifest : List(Asset) -> Str
    encode_slot_manifest = |assets| {
        items = List.map(assets, |asset| Str.join_with([
            "{\"name\":${json_quote(asset.name)}",
            "\"slot\":${json_quote(asset.slot)}",
            "\"width\":${U64.to_str(asset.width)}",
            "\"height\":${U64.to_str(asset.height)}",
            "\"frames\":${U64.to_str(List.len(asset.frames))}",
            "\"hash\":${json_quote(asset.hash)}}",
        ], ","))
        "[${Str.join_with(items, ",")}]"
    }

    ## Number of animation frames defined on a sprite asset.
    frame_count : Asset -> U64
    frame_count = |asset| List.len(asset.frames)

    ## Total indexed pixels per frame (width * height).
    pixel_count : Asset -> U64
    pixel_count = |asset| asset.width * asset.height

    ## Whether a frame contains at least one transparent (0) pixel.
    has_transparency : Frame -> Bool
    has_transparency = |frame| List.any(frame.pixels, |color| color == 0)

    ## Construct a non-looping layer anchored at start_ms for one-shot effects.
    once_layer : Asset, U64, U64, U64 -> Layer
    once_layer = |asset, x, y, start_ms| { asset, x, y, start_ms, looping: Bool.False }
}

empty_image : FrameData
empty_image = { ms: 1, pixels: [] }

hex_digest : Str -> Bool
hex_digest = |value| Str.count_utf8_bytes(value) == 64 and
    List.all(Str.to_utf8(value), |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

graph_id : Str -> Bool
graph_id = |value| Str.starts_with(value, "content/raw-blake3-256.") and
    hex_digest(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(value), 23)))

matches_ref : Str, ReplyData -> Bool
matches_ref = |key, reply| {
    if key == "" or reply.asset.name == "" or !graph_id(reply.id) or
        !hex_digest(reply.sha256) or !hex_digest(reply.asset.hash) { Bool.False }
    else if Str.starts_with(key, "content/raw-blake3-256.") { key == reply.id }
    else if Str.starts_with(key, "sha256:") { key == Str.concat("sha256:", reply.sha256) }
    else if hex_digest(key) { key == reply.sha256 }
    else { key == reply.asset.name }
}

same_size : AssetData, AssetData -> Bool
same_size = |a, b| a.width == b.width and a.height == b.height

bounded_ms : U64 -> U64
bounded_ms = |ms| if ms > 60000 { 60000 } else if ms == 0 { 1 } else { ms }

paint : List(U64), U64, U64, LayerData, FrameData -> List(U64)
paint = |canvas, width, height, part, image| {
    List.fold_with_index(image.pixels, canvas, |out, color, index| {
        x = index % part.asset.width
        y = index / part.asset.width
        if color == 0 or color > 32 or x >= width - part.x or y >= height - part.y { out }
        else {
            target = (part.y + y) * width + part.x + x
            List.set(out, target, color) ?? out
        }
    })
}

ink : List(U8), List(U64), U64 -> U8
ink = |inks, pixels, index| List.get(inks, List.get(pixels, index) ?? 0) ?? 0

piece_for : Str, U8, U8 -> Piece
piece_for = |text, fg, bg| { text, style: { fg, bg, bold: Bool.False } }

render : Str, U64, FrameData, Bool -> List(List(Piece))
render = |theme, width, image, small| {
    if width == 0 or width > 1024 or List.len(image.pixels) > 1048576 { [] }
    else {
        inks = Gallery.ansi(theme)
        step = if small { width * 2 } else { width }
        count = (List.len(image.pixels) + step - 1) / step
        List.map_with_index(List.repeat(0.U8, count), |_, row| {
            List.map_with_index(List.repeat(0.U8, width), |_, x| {
                pos = row * step + x
                top = ink(inks, image.pixels, pos)
                if !small {
                    piece_for(if top == 0 { "  " } else { "██" }, top, 0)
                } else {
                    bottom = ink(inks, image.pixels, pos + width)
                    if top == 0 and bottom == 0 { piece_for(" ", 0, 0) }
                    else if top == 0 { piece_for("▄", bottom, 0) }
                    else if top == bottom { piece_for("█", top, 0) }
                    else { piece_for("▀", top, bottom) }
                }
            })
        })
    }
}

# Oracle: a 2 ms, 3 ms, 1 ms timeline repeats exactly every six ticks.
timing_fixture : AssetData
timing_fixture = {
    name: "test/flash", slot: "test", hash: "fixture", width: 2, height: 1,
    frames: [{ ms: 2, pixels: [1, 0] }, { ms: 3, pixels: [2, 2] }, { ms: 1, pixels: [3, 3] }],
}

expect List.all(List.map_with_index(List.repeat(0.U8, 256), |_, tick| {
    oracle = List.get([1, 1, 2, 2, 2, 3], tick % 6) ?? 0
    image = Sprites.pose(timing_fixture, tick)
    (List.get(image.pixels, 0) ?? 0) == oracle
}), |passed| passed)

expect Sprites.once(timing_fixture, 6).pixels == [3, 3]
expect Sprites.mask(Bool.True, Bool.False, Bool.True, Bool.True) == 13

# Oracle: hold frame zero for 12 ms, then show frames 1 and 2 for 3 and 1.
expect match Sprites.hold(timing_fixture, 0, 12) {
    Err(_) => Bool.False
    Ok(still) => match Sprites.clip(timing_fixture, 1, 2) {
        Err(_) => Bool.False
        Ok(other) => match Sprites.sequence([still, other]) {
            Err(_) => Bool.False
            Ok(run) =>
                Sprites.duration(run) == 16 and run.hash == "" and
                Sprites.pose(run, 11).pixels == [1, 0] and
                Sprites.pose(run, 12).pixels == [2, 2] and
                Sprites.pose(run, 15).pixels == [3, 3] and
                Sprites.pose(run, 16).pixels == [1, 0]
        }
    }
}

# Oracle: a transparent top pixel reveals the lower layer. Non-looping
# overlays are absent before start and after their half-open time window.
scene_fixture : List(LayerData)
scene_fixture = [
    Sprites.layer(timing_fixture, 0, 0),
    { asset: timing_fixture, x: 0, y: 0, start_ms: 2, looping: Bool.False },
]

expect Sprites.scene(2, 1, scene_fixture, 1).pixels == [1, 0]
expect Sprites.scene(2, 1, scene_fixture, 2).pixels == [1, 2]
expect Sprites.scene(2, 1, scene_fixture, 8).pixels == [2, 2]
expect Sprites.scene(1, 1, scene_fixture, 2).pixels == [1]
expect Sprites.shift({ ms: 1, pixels: [0, 1, 2, 3, 4, 5] }, 2, 4, 4).pixels == [0, 1, 3, 4, 2, 5]
expect !Sprites.valid({ ..timing_fixture, frames: [{ ms: 10, pixels: [0, 33] }] })
expect !Sprites.compatible(timing_fixture, { ..timing_fixture, slot: "other" })
expect !Sprites.compatible(timing_fixture, { ..timing_fixture, frames: [{ ms: 1, pixels: [1, 0] }] })
expect Sprites.frame_count(timing_fixture) == 3 and
    Sprites.pixel_count(timing_fixture) == 2 and
    Sprites.is_animated(timing_fixture) and
    Sprites.opaque_pixel_count(Sprites.pose(timing_fixture, 0)) == 1 and
    Sprites.opaque_pixel_count(Sprites.pose(timing_fixture, 2)) == 2
expect match Sprites.hold(timing_fixture, 0, 10) {
    Ok(still) => Sprites.frame_count(still) == 1 and !Sprites.is_animated(still)
    Err(_) => Bool.False
}

json_quote : Str -> Str
json_quote = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, if hi < 10 { 48 + hi } else { 87 + hi }, if lo < 10 { 48 + lo } else { 87 + lo }])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

# Oracle: ThemePack festival overrides reskin compatible slots safely and preserve incompatible ones.
expect match Sprites.lookup("hero/scout") {
    Err(_) => Bool.False
    Ok(scout) => {
        pack : Sprites.ThemePack
        pack = {
            theme_id: "winter-fair",
            base_theme: "frost",
            slot_overrides: [
                { slot: "hero", replacement: "hero/keeper" },
                { slot: "mismatch", replacement: "tree/oak" },
            ],
            item_names: [{ item: "mote", label: "Snowflake" }],
        }
        reskinned = Sprites.resolve_slot(pack, "hero", scout)
        preserved = Sprites.resolve_slot(pack, "mismatch", scout)
        manifest_json = Sprites.encode_slot_manifest([scout])
        reskinned.name == "hero/keeper" and
            preserved.name == scout.name and
            Sprites.label_for(pack, "mote", "Mote") == "Snowflake" and
            Sprites.label_for(pack, "rock", "Rock") == "Rock" and
            Str.contains(manifest_json, "\"name\":\"hero/scout\"") and
            Str.contains(manifest_json, "\"frames\":8")
    }
}
