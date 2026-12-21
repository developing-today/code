import lib.Line
import lib.RocJson
import lib.Ui

## Instagram / Photo & Media Feed.
##
## Features:
## - Albums and BLAKE3 content-addressed media hash references (`MediaRef`).
## - Strict MIME allowlist (`image/png`, `image/jpeg`, `image/gif`, `image/webp`)
##   and 256 MiB max payload size check (rejecting spoofed HTML/scripts & oversize).
## - Captions, likes, and comments with UTF-8 preservation.
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI
##   (`caption`, `album`, `like`, `comment`, `list`, `quit`).

Comment : {
    author : Str,
    text : Str,
}

MediaItem : {
    id : Str,
    album : Str,
    blake3 : Str,
    mime : Str,
    mime_valid : Bool,
    size : U64,
    caption : Str,
    likes : U64,
    comments : List(Comment),
}

Album : {
    id : Str,
    title : Str,
}

Model : {
    albums : List(Album),
    media : List(MediaItem),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
}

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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

max_media_bytes : U64
max_media_bytes = 268435456

init : U64 -> Model
init = |_seed| {
    albums: [{ id: "default", title: "Camera Roll" }],
    media: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY instagram media=0",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    base = {
        ..model,
        events: model.events + 1,
        last_participant: pid,
        last_payload: ev,
    }
    if pid == 0 {
        base
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => apply_json_cmd(base, doc)
            Err(_) => apply_line_cmd(base, ev)
        }
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = str_field(doc, "kind")
    if kind == "upload" or kind == "media" {
        add_media(
            model,
            str_field(doc, "id"),
            str_field(doc, "album"),
            str_field(doc, "blake3"),
            str_field(doc, "mime"),
            u64_field(doc, "size"),
            str_field(doc, "caption"),
        )
    } else if kind == "album" {
        add_album(model, str_field(doc, "id"), str_field(doc, "title"))
    } else if kind == "like" {
        like_media(model, str_field(doc, "id"))
    } else if kind == "comment" {
        comment_media(model, str_field(doc, "id"), str_field(doc, "author"), str_field(doc, "text"))
    } else if kind == "caption" {
        add_caption_item(model, str_field(doc, "text"))
    } else {
        model
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    base = { ..model, events: model.events + 1, last_payload: raw_line }
    apply_line_cmd(base, raw_line)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    match cmd.command {
        "" => model
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "caption" => {
            cap = tail_after_first_space(cmd.raw)
            if cap == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_caption" }
            } else {
                m1 = add_caption_item(model, cap)
                { ..m1, stdio_reply: "CAPTION_OK count=${U64.to_str(List.len(m1.media))} text=${cap}" }
            }
        }
        "album" => {
            title = tail_after_first_space(cmd.raw)
            if title == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_album_title" }
            } else {
                aid = "alb-${U64.to_str(List.len(model.albums) + 1)}"
                m1 = add_album(model, aid, title)
                { ..m1, stdio_reply: "ALBUM_OK id=${aid} title=${title}" }
            }
        }
        "like" => {
            mid = Line.arg(cmd, 0) ?? ""
            m1 = like_media(model, mid)
            { ..m1, stdio_reply: "LIKED ${mid} outcome=${m1.outcome}" }
        }
        "comment" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
            m1 = comment_media(model, sp.first, "guest", sp.rest)
            { ..m1, stdio_reply: "COMMENT_OK ${sp.first} outcome=${m1.outcome}" }
        }
        "list" => {
            { ..model, outcome: "listed", stdio_reply: "MEDIA_LIST count=${U64.to_str(List.len(model.media))}" }
        }
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: caption <text> | album <title> | like <id> | comment <id> <text> | list | quit",
        }
        _ => { ..model, outcome: "unknown", stdio_reply: "ERR: unknown_command" }
    }
}

# --- Domain operations -----------------------------------------------------

is_allowed_mime : Str -> Bool
is_allowed_mime = |mime|
    mime == "image/png" or mime == "image/jpeg" or mime == "image/gif" or mime == "image/webp"

add_media : Model, Str, Str, Str, Str, U64, Str -> Model
add_media = |model, raw_id, album, blake3, mime, size, caption| {
    if size > max_media_bytes {
        { ..model, outcome: "refused-oversize" }
    } else if !is_allowed_mime(mime) {
        { ..model, outcome: "refused-mime" }
    } else {
        mid = if raw_id == "" { "img-${U64.to_str(List.len(model.media) + 1)}" } else { raw_id }
        alb = if album == "" { "default" } else { album }
        digest = if blake3 == "" { "blake3:${mid}" } else { blake3 }
        item = {
            id: mid,
            album: alb,
            blake3: digest,
            mime: mime,
            mime_valid: Bool.True,
            size: size,
            caption: caption,
            likes: 0,
            comments: [],
        }
        { ..model, media: List.append(model.media, item), outcome: "uploaded" }
    }
}

add_caption_item : Model, Str -> Model
add_caption_item = |model, cap| {
    mid = "img-${U64.to_str(List.len(model.media) + 1)}"
    item = {
        id: mid,
        album: "default",
        blake3: "blake3:${mid}",
        mime: "image/png",
        mime_valid: Bool.True,
        size: 0,
        caption: cap,
        likes: 0,
        comments: [],
    }
    { ..model, media: List.append(model.media, item), outcome: "caption-ok" }
}

add_album : Model, Str, Str -> Model
add_album = |model, id, title| {
    aid = if id == "" { "alb-${U64.to_str(List.len(model.albums) + 1)}" } else { id }
    t = if title == "" { aid } else { title }
    { ..model, albums: List.append(model.albums, { id: aid, title: t }), outcome: "album-created" }
}

like_media : Model, Str -> Model
like_media = |model, id| {
    if !List.any(model.media, |m| m.id == id) {
        { ..model, outcome: "not-found" }
    } else {
        next = List.map(model.media, |m| if m.id == id { { ..m, likes: m.likes + 1 } } else { m })
        { ..model, media: next, outcome: "liked" }
    }
}

comment_media : Model, Str, Str, Str -> Model
comment_media = |model, id, author, text| {
    if text == "" or !List.any(model.media, |m| m.id == id) {
        { ..model, outcome: "bad_args" }
    } else {
        a = if author == "" { "anon" } else { author }
        next = List.map(model.media, |m| {
            if m.id == id {
                { ..m, comments: List.append(m.comments, { author: a, text: text }) }
            } else {
                m
            }
        })
        { ..model, media: next, outcome: "commented" }
    }
}

# --- Semantic UI view ------------------------------------------------------

view : Model -> Str
view = |model| {
    cards = if List.is_empty(model.media) {
        [Ui.note("No photos uploaded yet.")]
    } else {
        List.map(model.media, |m| {
            # A caption created on this device has no backing image bytes.
            counts = "likes=${U64.to_str(m.likes)} comments=${U64.to_str(List.len(m.comments))}"
            if m.size == 0 {
                Ui.card("Caption (${m.album})", [Ui.text(m.caption), Ui.note(counts)])
            } else {
                Ui.card("${m.id} (${m.album})", [
                    Ui.image("/api/instagram/media/${m.id}", m.caption),
                    Ui.text(m.caption),
                    Ui.note("blake3=${m.blake3} mime=${m.mime} ${counts}"),
                ])
            }
        })
    }
    doc = Ui.doc(
        "Photo Feed",
        Ui.document([
            Ui.page("Photo Feed", [
                Ui.section("Media Gallery", cards),
                Ui.form("add_caption", [
                    Ui.field("text", "Caption", "caption", ""),
                    Ui.button("post", "Publish"),
                ]),
                Ui.status_bar_text(
                    "instagram",
                    "albums=${U64.to_str(List.len(model.albums))} media=${U64.to_str(List.len(model.media))} outcome=${model.outcome}",
                ),
            ]),
        ]),
        [Ui.action("upload", "upload_media", "Upload Photo")],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"media\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    a_j = Str.join_with(List.map(model.albums, encode_album), ",")
    m_j = Str.join_with(List.map(model.media, encode_media), ",")
    "{\"app_id\":\"instagram\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"albums\":[${a_j}],\"media\":[${m_j}]}"
}

encode_album : Album -> Str
encode_album = |a| "{\"id\":${Line.json_quote(a.id)},\"title\":${Line.json_quote(a.title)}}"

encode_comment : Comment -> Str
encode_comment = |c| "{\"author\":${Line.json_quote(c.author)},\"text\":${Line.json_quote(c.text)}}"

encode_media : MediaItem -> Str
encode_media = |m| {
    cmts = Str.join_with(List.map(m.comments, encode_comment), ",")
    mv = if m.mime_valid { "true" } else { "false" }
    "{\"id\":${Line.json_quote(m.id)},\"album\":${Line.json_quote(m.album)},\"blake3\":${Line.json_quote(m.blake3)},\"mime\":${Line.json_quote(m.mime)},\"mime_valid\":${mv},\"size\":${U64.to_str(m.size)},\"caption\":${Line.json_quote(m.caption)},\"likes\":${U64.to_str(m.likes)},\"comments\":[${cmts}]}"
}

snapshot : Model -> Str
snapshot = |model| {
    a_j = Str.join_with(List.map(model.albums, encode_album), ",")
    m_j = Str.join_with(List.map(model.media, encode_media), ",")
    "{\"v\":\"IG1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"albums\":[${a_j}],\"media\":[${m_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "IG1" {
            init(0)
        } else {
            albums = List.map(arr_field(doc, "albums"), |i| { id: str_field(i, "id"), title: str_field(i, "title") })
            media = List.map(arr_field(doc, "media"), |i| {
                id: str_field(i, "id"),
                album: str_field(i, "album"),
                blake3: str_field(i, "blake3"),
                mime: str_field(i, "mime"),
                mime_valid: bool_field(i, "mime_valid"),
                size: u64_field(i, "size"),
                caption: str_field(i, "caption"),
                likes: u64_field(i, "likes"),
                comments: List.map(arr_field(i, "comments"), |c| { author: str_field(c, "author"), text: str_field(c, "text") }),
            })
            {
                albums: if List.is_empty(albums) { init(0).albums } else { albums },
                media: media,
                events: u64_field(doc, "events"),
                last_participant: u64_field(doc, "lp"),
                last_payload: str_field(doc, "pl"),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY instagram",
            }
        }
}

# --- Shared helpers --------------------------------------------------------

field : RocJson, Str -> RocJson
field = |val, key| match RocJson.get(val, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

str_field : RocJson, Str -> Str
str_field = |val, key| match RocJson.as_string(field(val, key)) {
    Ok(s) => s
    Err(_) => ""
}

bool_field : RocJson, Str -> Bool
bool_field = |val, key| match RocJson.as_bool(field(val, key)) {
    Ok(b) => b
    Err(_) => Bool.False
}

u64_field : RocJson, Str -> U64
u64_field = |val, key| match RocJson.as_number(field(val, key)) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

arr_field : RocJson, Str -> List(RocJson)
arr_field = |val, key| match RocJson.as_array(field(val, key)) {
    Ok(xs) => xs
    Err(_) => []
}

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len { "" } else { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) }
}

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    first = if i1 > i0 { bytes_to_str(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_spaces(bytes, i1, len)
    rest = if i2 < len { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "caption Sunset over Tokyo 東京")
    m2 = stdio_update(m1, "list")
    stdio_view(m1) == "CAPTION_OK count=1 text=Sunset over Tokyo 東京" and stdio_view(m2) == "MEDIA_LIST count=1"
}

expect {
    m_bad_mime = update(init(1), 1, "{\"kind\":\"upload\",\"id\":\"bad\",\"mime\":\"text/html\",\"size\":100}")
    m_big = update(init(1), 1, "{\"kind\":\"upload\",\"id\":\"big\",\"mime\":\"image/png\",\"size\":268435457}")
    m_ok = update(init(1), 1, "{\"kind\":\"upload\",\"id\":\"p1\",\"mime\":\"image/png\",\"blake3\":\"abcd1234\",\"size\":512,\"caption\":\"ok\"}")
    m_liked = update(m_ok, 1, "{\"kind\":\"like\",\"id\":\"p1\"}")
    m_bad_mime.outcome == "refused-mime"
    and m_big.outcome == "refused-oversize"
    and m_ok.outcome == "uploaded"
    and Str.contains(view(m_ok), "/api/instagram/media/p1")
    and m_liked.outcome == "liked"
}

expect {
    m1 = stdio_update(stdio_init(0), "caption Beach")
    restored = restore(snapshot(m1))
    List.len(restored.media) == 1 and restore("bad").events == 0
    and Str.contains(view(restored), "Beach")
    and !(Str.contains(view(restored), "/api/instagram/media/"))
}
