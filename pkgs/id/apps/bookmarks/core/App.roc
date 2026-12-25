import lib.Ui
import lib.Line
import lib.RocJson

## bookmarks: an archiving web-clipper bookmark keeper (everyday utility
## suite, #21554).
##
## A bookmark is a URL with a title, tags, a note and a read flag, plus an
## optional archive: the page's text, clipped in by pasting it, so the
## words survive after the page changes or disappears. Search covers the
## title, URL, tags, note and the archived text.
##
## URLs are normalized (scheme and host lowercased, fragment dropped, an
## empty path written as `/`) so the same page is never saved twice. Only
## http, https, gemini and gopher URLs are kept: a `javascript:` or `data:`
## link, typed or imported, is refused, so a bookmark can never run code.
##
## Export and import use the Netscape bookmark file every browser reads
## and writes.
##
## The app is pure (L1): it asks the host for nothing.
##
## Line protocol (identical on every surface):
## - `add <url> [title]`: the title defaults to the host
## - `title <n> <text>`, `note <n> <text>` (empty note clears)
## - `tag <n> <tag...>`, `untag <n> <tag...>`
## - `clip <n>`: then paste the page text; `end` saves the archive,
##   `cancel` keeps the old one
## - `open <n>`: the details and archive, and marks it read; `unread <n>`
## - `list`, `list unread`, `tagged <tag>`, `tags`, `find <text>`
## - `remove <n>`
## - `export`: a Netscape bookmark file
## - `import`: then paste a bookmark file; `end` or `</DL>` finishes,
##   `cancel` stops
## - `challenge`: a 6-round arcade quiz on the URL/bookmark rules above
##   (3 lives, streak scoring, a goal score); `answer <1-4 or text>` or a
##   bare `1`-`4` while it is live, `hint` (-25, once per round), `next`
##   after it finishes (harder after a win, retry after a loss), and
##   `challenge off` to leave it

Bookmark : {
    id : U64,
    url : Str,
    title : Str,
    tags : List(Str),
    note : Str,
    archive : List(Str),
    read : Bool,
}

Model : {
    marks : List(Bookmark),
    next_id : U64,
    selected : U64,
    clipping : U64,
    importing : Bool,
    buffer : List(Str),
    steps : U64,
    last_msg : Str,
    ## Arcade challenge state, encoded in one string (see `encode_game`);
    ## "" is idle, which is also what a legacy snapshot restores to.
    game : Str,
}

max_marks : U64
max_marks = 1000

max_url : U64
max_url = 2048

max_field : U64
max_field = 300

max_tags : U64
max_tags = 16

max_archive_lines : U64
max_archive_lines = 400

max_archive_bytes : U64
max_archive_bytes = 32768

max_import_lines : U64
max_import_lines = 4000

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

init : U64 -> Model
init = |_seed| { marks: [], next_id: 1, selected: 0, clipping: 0, importing: Bool.False, buffer: [], steps: 0, last_msg: "READY bookmarks", game: "" }

## ---- update ----------------------------------------------------------------

help_text : Str
help_text = "Commands: add <url> [title] | title <n> <text> | note <n> <text> | tag <n> <tag...> | untag <n> <tag...> | clip <n> | open <n> | unread <n> | list [unread] | tags | tagged <tag> | find <text> | remove <n> | export | import | graph [export] | challenge [off] | answer <1-4 or text> (or bare 1-4 in a challenge) | hint (-25, once per round) | next (after a challenge finishes) | reset | clear | help"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    if model.clipping != 0 {
        clip_line(model, line)
    } else if model.importing {
        import_line(model, line)
    } else {
        cmd = Line.parse_line(line)
        arg = word(line, 1)
        if game_live(model.game) and List.contains(["1", "2", "3", "4"], line) {
            answer_game(model, line)
        } else {
            match cmd.command {
                "" => model
                "add" => add(model, arg, rest_after(line, 2))
                "title" => set_title(model, arg, rest_after(line, 2))
                "note" => set_note(model, arg, rest_after(line, 2))
                "tag" => retag(model, arg, words_after(line, 2), Bool.True)
                "untag" => retag(model, arg, words_after(line, 2), Bool.False)
                "clip" => start_clip(model, arg)
                "open" => open(model, arg)
                "unread" => set_read(model, arg, Bool.False)
                "list" => list(model, lower(arg))
                "tagged" => tagged(model, lower(arg))
                "tags" => say(model, tags_text(model.marks))
                "find" => find(model, rest_after(line, 1))
                "remove" => remove(model, arg)
                "export" => export(model)
                "graph" => export_graph(model, lower(arg))
                "import" => mode(model, 0, Bool.True, [], "IMPORT paste a bookmark file; end or </DL> finishes, cancel stops")
                "challenge" => challenge_cmd(model, lower(arg))
                "answer" => answer_game(model, rest_after(line, 1))
                "hint" => hint_game(model)
                "next" => next_game(model)
                "help" | "usage" => say(model, help_text)
                "reset" | "clear" => init(0)
                _ => say(model, "ERROR unknown command ${cmd.command}")
            }
        }
    }
}

say : Model, Str -> Model
say = |model, msg| {
    marks: model.marks,
    next_id: model.next_id,
    selected: model.selected,
    clipping: model.clipping,
    importing: model.importing,
    buffer: model.buffer,
    steps: model.steps + 1,
    last_msg: msg,
    game: model.game,
}

## Change the clipping or importing mode and its buffer.
mode : Model, U64, Bool, List(Str), Str -> Model
mode = |model, clipping, importing, buffer, msg| {
    marks: model.marks,
    next_id: model.next_id,
    selected: model.selected,
    clipping,
    importing,
    buffer,
    steps: model.steps + 1,
    last_msg: msg,
    game: model.game,
}

## New bookmarks and selection; leaves any clipping or importing mode.
with_marks : Model, List(Bookmark), U64, U64, Str -> Model
with_marks = |model, marks, next_id, selected, msg| {
    marks,
    next_id,
    selected,
    clipping: 0,
    importing: Bool.False,
    buffer: [],
    steps: model.steps + 1,
    last_msg: msg,
    game: model.game,
}

## Replace one bookmark and select it.
put : Model, Bookmark, Str -> Model
put = |model, changed, msg| with_marks(model, replace(model.marks, changed), model.next_id, changed.id, msg)

make : U64, Str, Str, List(Str), Str, List(Str), Bool -> Bookmark
make = |id, url, title, tags, note, archive, read| { id, url, title, tags, note, archive, read }

add : Model, Str, Str -> Model
add = |model, raw_url, raw_title| {
    if raw_url == "" {
        say(model, "ERROR usage: add <url> [title]")
    } else {
        match check_url(model.marks, raw_url) {
            Err(msg) => say(model, msg)
            Ok(url) => {
                if List.len(model.marks) >= max_marks {
                    say(model, "ERROR the collection is full (1000)")
                } else {
                    title = if Str.trim(raw_title) == "" { host_of(url) } else { clip_bytes(Str.trim(raw_title), max_field) }
                    mark = make(model.next_id, url, title, [], "", [], Bool.False)
                    with_marks(model, List.append(model.marks, mark), model.next_id + 1, mark.id, "ADDED #${mark.id.to_str()} ${title}")
                }
            }
        }
    }
}

## A normalized, allowed, not-yet-saved URL, or why not.
check_url : List(Bookmark), Str -> Try(Str, Str)
check_url = |marks, raw| match normalize_url(raw) {
    Err(msg) => Err(msg)
    Ok(url) => match List.first(List.keep_if(marks, |b| b.url == url)) {
        Ok(b) => Err("ERROR already saved as #${b.id.to_str()}")
        Err(_) => Ok(url)
    }
}

set_title : Model, Str, Str -> Model
set_title = |model, arg, text| match by_arg(model.marks, arg) {
    Err(msg) => say(model, msg)
    Ok(b) => {
        title = clip_bytes(Str.trim(text), max_field)
        if title == "" {
            say(model, "ERROR usage: title <n> <text>")
        } else {
            put(model, make(b.id, b.url, title, b.tags, b.note, b.archive, b.read), "TITLED #${b.id.to_str()} ${title}")
        }
    }
}

set_note : Model, Str, Str -> Model
set_note = |model, arg, text| match by_arg(model.marks, arg) {
    Err(msg) => say(model, msg)
    Ok(b) => {
        note = clip_bytes(Str.trim(text), max_field)
        msg = if note == "" { "CLEARED note for #${b.id.to_str()}" } else { "NOTED #${b.id.to_str()}" }
        put(model, make(b.id, b.url, b.title, b.tags, note, b.archive, b.read), msg)
    }
}

retag : Model, Str, List(Str), Bool -> Model
retag = |model, arg, raw_tags, adding| match by_arg(model.marks, arg) {
    Err(msg) => say(model, msg)
    Ok(b) => {
        wanted = List.map(raw_tags, lower)
        if List.is_empty(wanted) {
            say(model, if adding { "ERROR usage: tag <n> <tag...>" } else { "ERROR usage: untag <n> <tag...>" })
        } else if !(List.all(wanted, valid_tag)) {
            say(model, "ERROR a tag is 1 to 32 of a-z 0-9 - _")
        } else {
            tags = if adding { add_tags(b.tags, wanted) } else { List.keep_if(b.tags, |t| !(List.contains(wanted, t))) }
            if List.len(tags) > max_tags {
                say(model, "ERROR at most 16 tags")
            } else {
                put(model, make(b.id, b.url, b.title, tags, b.note, b.archive, b.read), "TAGS #${b.id.to_str()} ${tags_label(tags)}")
            }
        }
    }
}

add_tags : List(Str), List(Str) -> List(Str)
add_tags = |tags, wanted| List.fold(wanted, tags, |acc, t| if List.contains(acc, t) { acc } else { List.append(acc, t) })

tags_label : List(Str) -> Str
tags_label = |tags| if List.is_empty(tags) { "(none)" } else { Str.join_with(tags, " ") }

## ---- clipping ----------------------------------------------------------------

start_clip : Model, Str -> Model
start_clip = |model, arg| match by_arg(model.marks, arg) {
    Err(msg) => say(model, msg)
    Ok(b) => mode(model, b.id, Bool.False, [], "CLIP #${b.id.to_str()} paste the page text; end saves, cancel keeps the old archive")
}

clip_line : Model, Str -> Model
clip_line = |model, line| {
    lowered = lower(line)
    if lowered == "cancel" {
        mode(model, 0, Bool.False, [], "CLIP cancelled")
    } else if lowered == "end" {
        save_clip(model)
    } else {
        buffer = List.append(model.buffer, line)
        if List.len(buffer) > max_archive_lines or total_bytes(buffer) > max_archive_bytes {
            mode(model, 0, Bool.False, [], "ERROR the clip is too long (400 lines, 32 KiB); nothing saved")
        } else {
            mode(model, model.clipping, Bool.False, buffer, "CLIP ${List.len(buffer).to_str()} lines")
        }
    }
}

save_clip : Model -> Model
save_clip = |model| match by_id(model.marks, model.clipping) {
    Err(_) => mode(model, 0, Bool.False, [], "ERROR that bookmark is gone; nothing saved")
    Ok(b) => {
        archive = trim_blank_edges(model.buffer)
        if List.is_empty(archive) {
            mode(model, 0, Bool.False, [], "ERROR the clip is empty; nothing saved")
        } else {
            put(model, make(b.id, b.url, b.title, b.tags, b.note, archive, b.read), "CLIPPED #${b.id.to_str()} ${List.len(archive).to_str()} lines, ${total_bytes(archive).to_str()} bytes")
        }
    }
}

total_bytes : List(Str) -> U64
total_bytes = |lines| List.fold(lines, 0, |acc, l| acc + List.len(Str.to_utf8(l)))

trim_blank_edges : List(Str) -> List(Str)
trim_blank_edges = |lines| drop_blank_tail(drop_blank_head(lines))

drop_blank_head : List(Str) -> List(Str)
drop_blank_head = |lines| match List.first(lines) {
    Ok(l) => if l == "" { drop_blank_head(List.drop_first(lines, 1)) } else { lines }
    Err(_) => lines
}

drop_blank_tail : List(Str) -> List(Str)
drop_blank_tail = |lines| match List.last(lines) {
    Ok(l) => if l == "" { drop_blank_tail(List.drop_last(lines, 1)) } else { lines }
    Err(_) => lines
}

## ---- reading -----------------------------------------------------------------

open : Model, Str -> Model
open = |model, arg| match by_arg(model.marks, arg) {
    Err(msg) => say(model, msg)
    Ok(b) => {
        changed = make(b.id, b.url, b.title, b.tags, b.note, b.archive, Bool.True)
        put(model, changed, Str.join_with(detail_lines(changed), "\n"))
    }
}

set_read : Model, Str, Bool -> Model
set_read = |model, arg, flag| match by_arg(model.marks, arg) {
    Err(msg) => say(model, msg)
    Ok(b) => {
        msg = if flag { "READ #${b.id.to_str()}" } else { "UNREAD #${b.id.to_str()}" }
        put(model, make(b.id, b.url, b.title, b.tags, b.note, b.archive, flag), msg)
    }
}

detail_lines : Bookmark -> List(Str)
detail_lines = |b| {
    head = [
        "BOOKMARK #${b.id.to_str()} ${b.title}",
        "url ${b.url}",
        "tags ${tags_label(b.tags)}",
    ]
    note = if b.note == "" { [] } else { ["note ${b.note}"] }
    archive = if List.is_empty(b.archive) {
        ["archive (none; clip ${b.id.to_str()} to save the page text)"]
    } else {
        List.concat(["archive ${List.len(b.archive).to_str()} lines"], b.archive)
    }
    List.concat(List.concat(head, note), archive)
}

summary : Bookmark -> Str
summary = |b| {
    unread = if b.read { "" } else { " *" }
    clipped = if List.is_empty(b.archive) { "" } else { " [archived]" }
    "#${b.id.to_str()}${unread} ${b.title} <${b.url}>${clipped}"
}

listing : Str, List(Bookmark) -> Str
listing = |label, marks| {
    if List.is_empty(marks) {
        "${label} (empty)"
    } else {
        Str.join_with(List.concat(["${label} ${List.len(marks).to_str()}"], List.map(marks, summary)), "\n")
    }
}

list : Model, Str -> Model
list = |model, which| {
    if which == "unread" {
        say(model, listing("UNREAD", List.keep_if(model.marks, |b| !b.read)))
    } else if which == "" {
        say(model, listing("LIST", model.marks))
    } else {
        say(model, "ERROR usage: list or list unread")
    }
}

tagged : Model, Str -> Model
tagged = |model, tag| {
    if !(valid_tag(tag)) {
        say(model, "ERROR usage: tagged <tag>")
    } else {
        say(model, listing("TAGGED ${tag}", List.keep_if(model.marks, |b| List.contains(b.tags, tag))))
    }
}

## Every tag with how many bookmarks carry it, in first-use order.
tags_text : List(Bookmark) -> Str
tags_text = |marks| {
    counts = List.fold(marks, [], |acc, b| List.fold(b.tags, acc, bump))
    if List.is_empty(counts) {
        "TAGS (none)"
    } else {
        Str.join_with(List.concat(["TAGS ${List.len(counts).to_str()}"], List.map(counts, |c| "${c.tag} ${c.count.to_str()}")), "\n")
    }
}

bump : List({ tag : Str, count : U64 }), Str -> List({ tag : Str, count : U64 })
bump = |counts, tag| {
    if List.any(counts, |c| c.tag == tag) {
        List.map(counts, |c| if c.tag == tag { { tag: c.tag, count: c.count + 1 } } else { c })
    } else {
        List.append(counts, { tag, count: 1 })
    }
}

find : Model, Str -> Model
find = |model, text| {
    needle = lower(Str.trim(text))
    if needle == "" {
        say(model, "ERROR usage: find <text>")
    } else {
        hits = List.keep_if(model.marks, |b| matches(b, needle))
        if List.is_empty(hits) {
            say(model, "FOUND nothing for ${needle}")
        } else {
            say(model, listing("FOUND", hits))
        }
    }
}

matches : Bookmark, Str -> Bool
matches = |b, needle| {
    Str.contains(lower(b.title), needle)
    or Str.contains(lower(b.url), needle)
    or Str.contains(lower(b.note), needle)
    or List.any(b.tags, |t| Str.contains(t, needle))
    or List.any(b.archive, |l| Str.contains(lower(l), needle))
}

remove : Model, Str -> Model
remove = |model, arg| match by_arg(model.marks, arg) {
    Err(msg) => say(model, msg)
    Ok(b) => {
        selected = if model.selected == b.id { 0 } else { model.selected }
        with_marks(model, List.keep_if(model.marks, |x| x.id != b.id), model.next_id, selected, "REMOVED #${b.id.to_str()} ${b.title}")
    }
}

## ---- URLs --------------------------------------------------------------------

## Lowercase the scheme and host, drop the fragment, write an empty path as
## `/`, and refuse anything but http, https, gemini and gopher.
normalize_url : Str -> Try(Str, Str)
normalize_url = |raw| {
    bytes = Str.to_utf8(Str.trim(raw))
    if List.len(bytes) > max_url {
        Err("ERROR a URL is at most 2048 bytes")
    } else if List.any(bytes, |b| b <= 32 or b == 127 or b == 34 or b == 60 or b == 62) {
        Err("ERROR a URL has no spaces, quotes or angle brackets")
    } else {
        sep = index_of(bytes, [58, 47, 47], 0)
        scheme = lower(Str.from_utf8_lossy(List.take_first(bytes, sep)))
        if sep >= List.len(bytes) or !(List.contains(["http", "https", "gemini", "gopher"], scheme)) {
            Err("ERROR only http, https, gemini and gopher URLs are kept")
        } else {
            after = List.drop_first(bytes, sep + 3)
            no_fragment = List.take_first(after, scan_until(after, 0, |b| b == 35))
            host_end = scan_until(no_fragment, 0, |b| b == 47 or b == 63)
            host = lower(Str.from_utf8_lossy(List.take_first(no_fragment, host_end)))
            rest = Str.from_utf8_lossy(List.drop_first(no_fragment, host_end))
            if host == "" or Str.contains(host, "@") {
                Err("ERROR the URL needs a host and no user name")
            } else {
                path = if starts_with(rest, "/") { rest } else { "/${rest}" }
                Ok("${scheme}://${host}${path}")
            }
        }
    }
}

## The host of a normalized URL.
host_of : Str -> Str
host_of = |url| {
    bytes = Str.to_utf8(url)
    after = List.drop_first(bytes, index_of(bytes, [58, 47, 47], 0) + 3)
    Str.from_utf8_lossy(List.take_first(after, scan_until(after, 0, |b| b == 47)))
}

## ---- Netscape bookmark file ----------------------------------------------------

export : Model -> Model
export = |model| {
    if List.is_empty(model.marks) {
        say(model, "ERROR nothing to export")
    } else {
        head = [
            "<!DOCTYPE NETSCAPE-Bookmark-file-1>",
            "<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">",
            "<TITLE>Bookmarks</TITLE>",
            "<H1>Bookmarks</H1>",
            "<DL><p>",
        ]
        body = List.fold(model.marks, [], |acc, b| List.concat(acc, entry_lines(b)))
        say(model, Str.join_with(List.concat(List.concat(head, body), ["</DL><p>"]), "\n"))
    }
}

entry_lines : Bookmark -> List(Str)
entry_lines = |b| {
    tags = if List.is_empty(b.tags) { "" } else { " TAGS=\"${html_escape(Str.join_with(b.tags, ","))}\"" }
    link = "<DT><A HREF=\"${html_escape(b.url)}\"${tags}>${html_escape(b.title)}</A>"
    if b.note == "" { [link] } else { [link, "<DD>${html_escape(b.note)}"] }
}

html_escape : Str -> Str
html_escape = |s| {
    bytes = List.fold(Str.to_utf8(s), [], |acc, b| {
        if b == 38 {
            List.concat(acc, Str.to_utf8("&amp;"))
        } else if b == 60 {
            List.concat(acc, Str.to_utf8("&lt;"))
        } else if b == 62 {
            List.concat(acc, Str.to_utf8("&gt;"))
        } else if b == 34 {
            List.concat(acc, Str.to_utf8("&quot;"))
        } else {
            List.append(acc, b)
        }
    })
    Str.from_utf8_lossy(bytes)
}

html_unescape : Str -> Str
html_unescape = |s| {
    pairs = [{ from: "&lt;", to: "<" }, { from: "&gt;", to: ">" }, { from: "&quot;", to: "\"" }, { from: "&#39;", to: "'" }, { from: "&amp;", to: "&" }]
    List.fold(pairs, s, |acc, p| Str.join_with(Str.split_on(acc, p.from), p.to))
}

import_line : Model, Str -> Model
import_line = |model, line| {
    lowered = lower(line)
    if lowered == "cancel" {
        mode(model, 0, Bool.False, [], "IMPORT cancelled")
    } else if lowered == "end" or starts_with(lowered, "</dl>") {
        finish_import(model, model.buffer)
    } else if List.len(model.buffer) >= max_import_lines {
        mode(model, 0, Bool.False, [], "ERROR the file is too long (4000 lines); nothing imported")
    } else {
        buffer = List.append(model.buffer, line)
        mode(model, 0, Bool.True, buffer, "IMPORT ${List.len(buffer).to_str()} lines")
    }
}

Tally : { marks : List(Bookmark), next_id : U64, added : U64, dupes : U64, refused : U64, last : U64 }

finish_import : Model, List(Str) -> Model
finish_import = |model, lines| {
    start = { marks: model.marks, next_id: model.next_id, added: 0, dupes: 0, refused: 0, last: 0 }
    done = List.fold(lines, start, import_one)
    msg = "IMPORTED ${done.added.to_str()}, ${done.dupes.to_str()} already saved, ${done.refused.to_str()} refused"
    selected = if done.added == 0 { model.selected } else { done.next_id - 1 }
    with_marks(model, done.marks, done.next_id, selected, msg)
}

## One line of a bookmark file: a `<DT><A HREF=...>` link adds a bookmark,
## a `<DD>` line right after one becomes its note, anything else is skipped.
import_one : Tally, Str -> Tally
import_one = |t, line| {
    lowered = lower(line)
    if Str.contains(lowered, "<a ") and Str.contains(lowered, "href=") {
        href = html_unescape(attr(line, "href"))
        title = clip_bytes(Str.trim(html_unescape(link_text(line))), max_field)
        tags = List.take_first(
            add_tags([], List.keep_if(List.map(Str.split_on(html_unescape(attr(line, "tags")), ","), |x| lower(Str.trim(x))), valid_tag)),
            max_tags,
        )
        match check_url(t.marks, href) {
            Ok(url) => {
                if List.len(t.marks) >= max_marks {
                    { marks: t.marks, next_id: t.next_id, added: t.added, dupes: t.dupes, refused: t.refused + 1, last: 0 }
                } else {
                    mark = make(t.next_id, url, if title == "" { host_of(url) } else { title }, tags, "", [], Bool.False)
                    { marks: List.append(t.marks, mark), next_id: t.next_id + 1, added: t.added + 1, dupes: t.dupes, refused: t.refused, last: mark.id }
                }
            }
            Err(msg) => {
                if starts_with(msg, "ERROR already saved") {
                    { marks: t.marks, next_id: t.next_id, added: t.added, dupes: t.dupes + 1, refused: t.refused, last: 0 }
                } else {
                    { marks: t.marks, next_id: t.next_id, added: t.added, dupes: t.dupes, refused: t.refused + 1, last: 0 }
                }
            }
        }
    } else if starts_with(lowered, "<dd>") and t.last != 0 {
        note = clip_bytes(Str.trim(html_unescape(Str.from_utf8_lossy(List.drop_first(Str.to_utf8(line), 4)))), max_field)
        marks = List.map(t.marks, |b| if b.id == t.last { make(b.id, b.url, b.title, b.tags, note, b.archive, b.read) } else { b })
        { marks, next_id: t.next_id, added: t.added, dupes: t.dupes, refused: t.refused, last: 0 }
    } else {
        t
    }
}

## The value of a double-quoted attribute, matched without regard to case.
attr : Str, Str -> Str
attr = |line, name| {
    bytes = Str.to_utf8(line)
    lowered = Str.to_utf8(lower(line))
    needle = Str.to_utf8("${name}=\"")
    at = index_of(lowered, needle, 0)
    if at >= List.len(lowered) {
        ""
    } else {
        start = at + List.len(needle)
        value = List.drop_first(bytes, start)
        Str.from_utf8_lossy(List.take_first(value, scan_until(value, 0, |b| b == 34)))
    }
}

## The text between the link's opening tag and `</A>`.
link_text : Str -> Str
link_text = |line| {
    bytes = Str.to_utf8(line)
    lowered = Str.to_utf8(lower(line))
    open_at = index_of(lowered, Str.to_utf8("<a "), 0)
    tag_end = scan_until(bytes, open_at, |b| b == 62)
    close_at = index_of(lowered, Str.to_utf8("</a>"), tag_end)
    if tag_end >= List.len(bytes) or close_at <= tag_end {
        ""
    } else {
        Str.from_utf8_lossy(List.sublist(bytes, { start: tag_end + 1, len: close_at - tag_end - 1 }))
    }
}

## ---- helpers -------------------------------------------------------------------

by_id : List(Bookmark), U64 -> Try(Bookmark, Str)
by_id = |marks, id| match List.first(List.keep_if(marks, |b| b.id == id)) {
    Ok(b) => Ok(b)
    Err(_) => Err("ERROR no bookmark #${id.to_str()}")
}

## A bookmark named as `3` or `#3`.
by_arg : List(Bookmark), Str -> Try(Bookmark, Str)
by_arg = |marks, arg| {
    digits = if starts_with(arg, "#") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(arg), 1)) } else { arg }
    match U64.from_str(digits) {
        Ok(id) => by_id(marks, id)
        Err(_) => Err("ERROR name a bookmark by its number, like 3 or #3")
    }
}

replace : List(Bookmark), Bookmark -> List(Bookmark)
replace = |marks, changed| List.map(marks, |b| if b.id == changed.id { changed } else { b })

valid_tag : Str -> Bool
valid_tag = |tag| {
    bytes = Str.to_utf8(tag)
    n = List.len(bytes)
    n >= 1 and n <= 32 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95)
}

## The first index of `needle` in `hay` at or after `from`, or the length
## of `hay` when it does not occur.
index_of : List(U8), List(U8), U64 -> U64
index_of = |hay, needle, from| {
    n = List.len(needle)
    if from + n > List.len(hay) {
        List.len(hay)
    } else if List.sublist(hay, { start: from, len: n }) == needle {
        from
    } else {
        index_of(hay, needle, from + 1)
    }
}

starts_with : Str, Str -> Bool
starts_with = |s, prefix| {
    p = Str.to_utf8(prefix)
    List.take_first(Str.to_utf8(s), List.len(p)) == p
}

lower : Str -> Str
lower = |s| Str.from_utf8_lossy(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

## At most `n` bytes, never splitting a UTF-8 character.
clip_bytes : Str, U64 -> Str
clip_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= n { Str.from_utf8_lossy(bytes) } else { Str.from_utf8_lossy(List.take_first(bytes, char_boundary(bytes, n))) }
}

char_boundary : List(U8), U64 -> U64
char_boundary = |bytes, n| {
    b = List.get(bytes, n) ?? 0
    if n == 0 or b < 128 or b >= 192 { n } else { char_boundary(bytes, n - 1) }
}

scan_until : List(U8), U64, (U8 -> Bool) -> U64
scan_until = |bytes, idx, stop| match List.get(bytes, idx) {
    Ok(b) => if stop(b) { idx } else { scan_until(bytes, idx + 1, stop) }
    Err(_) => idx
}

## The `n`th space-separated word (0 is the command), or "".
word : Str, U64 -> Str
word = |line, n| {
    bytes = skip_words(Str.to_utf8(Str.trim(line)), 0, n)
    Str.from_utf8_lossy(List.take_first(bytes, scan_until(bytes, 0, |b| b == 32)))
}

## The words after the first `n`.
words_after : Str, U64 -> List(Str)
words_after = |line, n| List.keep_if(Str.split_on(rest_after(line, n), " "), |w| w != "")

## The text after the first `n` space-separated words, with its own spacing.
rest_after : Str, U64 -> Str
rest_after = |line, n| Str.trim(Str.from_utf8_lossy(skip_words(Str.to_utf8(Str.trim(line)), 0, n)))

skip_words : List(U8), U64, U64 -> List(U8)
skip_words = |bytes, idx, n| {
    if n == 0 {
        List.drop_first(bytes, idx)
    } else {
        word_end = scan_until(bytes, idx, |b| b == 32)
        after = scan_until(bytes, word_end, |b| b != 32)
        skip_words(bytes, after, n - 1)
    }
}

## ---- arcade challenge --------------------------------------------------------
##
## A 6-round multiple-choice quiz on the rules above, escalating from the
## refused schemes through normalization, duplicates, tags and search to
## the export format; level 2+ asks harder variants of the same rounds.
## 3 lives: a wrong answer costs one and moves on, running out loses at
## once. A correct answer scores 100 + 25 per round past the first + 25
## per current streak, so a perfect run scores 1350. Finishing all 6
## rounds alive wins only at or over the goal (700 at level 1, +150 per
## level, capped at 1200). `hint` costs 25 (score never below 0), once
## per round. The whole state is the one encoded `game` string:
## "1|level|round|score|lives|streak|hint_used|phase", "" when idle.

Game : { level : U64, round : U64, score : U64, lives : U64, streak : U64, hint_used : Bool, phase : Str }

Question : { prompt : Str, choices : List(Str), correct : U64, hint : Str }

make_game : U64, U64, U64, U64, U64, Bool, Str -> Game
make_game = |level, round, score, lives, streak, hint_used, phase| { level, round, score, lives, streak, hint_used, phase }

goal_for : U64 -> U64
goal_for = |level| {
    raw = 700 + (level - 1) * 150
    if raw > 1200 { 1200 } else { raw }
}

grade_for : U64 -> Str
grade_for = |score| {
    if score >= 1200 {
        "S"
    } else if score >= 1000 {
        "A"
    } else if score >= 800 {
        "B"
    } else if score >= 600 {
        "C"
    } else if score >= 400 {
        "D"
    } else {
        "F"
    }
}

encode_game : Game -> Str
encode_game = |g| "1|${g.level.to_str()}|${g.round.to_str()}|${g.score.to_str()}|${g.lives.to_str()}|${g.streak.to_str()}|${if g.hint_used { "1" } else { "0" }}|${g.phase}"

part_at : List(Str), U64 -> Str
part_at = |parts, idx| List.get(parts, idx) ?? ""

num_at : List(Str), U64 -> U64
num_at = |parts, idx| U64.from_str(part_at(parts, idx)) ?? 0

## Anything malformed or inconsistent (including "" and a legacy snapshot
## with no game at all) decodes as no challenge.
decode_game : Str -> Try(Game, Str)
decode_game = |text| {
    parts = Str.split_on(text, "|")
    g = make_game(num_at(parts, 1), num_at(parts, 2), num_at(parts, 3), num_at(parts, 4), num_at(parts, 5), part_at(parts, 6) == "1", part_at(parts, 7))
    phase_ok = (g.phase == "live" and g.lives >= 1)
    or (g.phase == "won" and g.round == 6 and g.lives >= 1)
    or (g.phase == "lost" and (g.lives == 0 or g.round == 6))
    sane = List.len(parts) == 8
    and part_at(parts, 0) == "1"
    and (part_at(parts, 6) == "0" or part_at(parts, 6) == "1")
    and g.level >= 1 and g.level <= 99
    and g.round >= 1 and g.round <= 6
    and g.score <= 100000
    and g.lives <= 3
    and g.streak <= 6
    and phase_ok
    if sane { Ok(g) } else { Err("no challenge") }
}

game_live : Str -> Bool
game_live = |text| match decode_game(text) {
    Ok(g) => g.phase == "live"
    Err(_) => Bool.False
}

with_game : Model, Str, Str -> Model
with_game = |model, game, msg| {
    marks: model.marks,
    next_id: model.next_id,
    selected: model.selected,
    clipping: model.clipping,
    importing: model.importing,
    buffer: model.buffer,
    steps: model.steps + 1,
    last_msg: msg,
    game,
}

choice_at : Question, U64 -> Str
choice_at = |q, pick| if pick >= 1 { List.get(q.choices, pick - 1) ?? "" } else { "" }

prompt_game : Game -> Str
prompt_game = |g| {
    q = question_for(g.level, g.round)
    danger = if g.lives == 1 { ["DANGER last life!"] } else { [] }
    footer = if g.hint_used {
        "Answer: answer <1-4 or text>, or bare 1-4. Hint already used this round."
    } else {
        "Answer: answer <1-4 or text>, or bare 1-4. hint costs 25, once per round."
    }
    lines = List.concat(
        [
            "CHALLENGE level ${g.level.to_str()} round ${g.round.to_str()}/6 lives ${g.lives.to_str()} score ${g.score.to_str()} streak ${g.streak.to_str()} goal ${goal_for(g.level).to_str()}",
            "Q${g.round.to_str()}/6: ${q.prompt}",
            "1) ${choice_at(q, 1)}",
            "2) ${choice_at(q, 2)}",
            "3) ${choice_at(q, 3)}",
            "4) ${choice_at(q, 4)}",
        ],
        List.concat(danger, [footer]),
    )
    Str.join_with(lines, "\n")
}

start_game : Model, U64, Str -> Model
start_game = |model, level, prefix| {
    g = make_game(level, 1, 0, 3, 0, Bool.False, "live")
    with_game(model, encode_game(g), "${prefix}\n${prompt_game(g)}")
}

challenge_cmd : Model, Str -> Model
challenge_cmd = |model, arg| {
    if arg == "off" {
        with_game(model, "", "CHALLENGE OFF")
    } else if arg != "" {
        say(model, "ERROR usage: challenge or challenge off")
    } else {
        match decode_game(model.game) {
            Ok(g) => {
                if g.phase == "live" {
                    say(model, "CHALLENGE already live; answer, hint, or challenge off\n${prompt_game(g)}")
                } else {
                    start_game(model, g.level, "CHALLENGE START level ${g.level.to_str()}: 6 rounds, 3 lives, goal ${goal_for(g.level).to_str()}")
                }
            }
            Err(_) => start_game(model, 1, "CHALLENGE START level 1: 6 rounds, 3 lives, goal ${goal_for(1).to_str()}")
        }
    }
}

hint_game : Model -> Model
hint_game = |model| match decode_game(model.game) {
    Err(_) => say(model, "ERROR no challenge live; type challenge to start")
    Ok(g) => {
        if g.phase != "live" {
            say(model, "ERROR the challenge is finished; type next or challenge off")
        } else if g.hint_used {
            say(model, "ERROR hint already used this round\n${prompt_game(g)}")
        } else {
            score = if g.score >= 25 { g.score - 25 } else { 0 }
            g2 = make_game(g.level, g.round, score, g.lives, g.streak, Bool.True, g.phase)
            q = question_for(g.level, g.round)
            with_game(model, encode_game(g2), "HINT (-25) score ${score.to_str()}: ${q.hint}\n${prompt_game(g2)}")
        }
    }
}

next_game : Model -> Model
next_game = |model| match decode_game(model.game) {
    Err(_) => say(model, "ERROR next is only for a finished challenge; type challenge to start")
    Ok(g) => {
        if g.phase == "won" {
            start_game(model, g.level + 1, "CHALLENGE NEXT level ${(g.level + 1).to_str()} (harder questions, goal ${goal_for(g.level + 1).to_str()})")
        } else if g.phase == "lost" {
            start_game(model, g.level, "CHALLENGE RETRY level ${g.level.to_str()} (goal ${goal_for(g.level).to_str()})")
        } else {
            say(model, "ERROR next is only for a finished challenge; answer this round first\n${prompt_game(g)}")
        }
    }
}

## A pick as 1-4, a-d, or the exact choice text (any case); 0 is no pick.
pick_of : Question, Str -> U64
pick_of = |q, raw| {
    text = lower(Str.trim(raw))
    if List.contains(["1", "2", "3", "4"], text) {
        U64.from_str(text) ?? 0
    } else if text == "a" {
        1
    } else if text == "b" {
        2
    } else if text == "c" {
        3
    } else if text == "d" {
        4
    } else {
        choice_index(q.choices, text, 1)
    }
}

choice_index : List(Str), Str, U64 -> U64
choice_index = |choices, text, idx| match List.first(choices) {
    Ok(choice) => if lower(choice) == text { idx } else { choice_index(List.drop_first(choices, 1), text, idx + 1) }
    Err(_) => 0
}

answer_game : Model, Str -> Model
answer_game = |model, raw| match decode_game(model.game) {
    Err(_) => say(model, "ERROR no challenge live; type challenge to start")
    Ok(g) => {
        if g.phase != "live" {
            say(model, "ERROR the challenge is finished; type next or challenge off")
        } else {
            q = question_for(g.level, g.round)
            pick = pick_of(q, raw)
            if pick == 0 {
                say(model, "ERROR usage: answer <1-4 or the exact choice text> (no life lost)\n${prompt_game(g)}")
            } else if pick == q.correct {
                gain = 100 + (g.round - 1) * 25 + g.streak * 25
                score = g.score + gain
                streak = g.streak + 1
                head = "CORRECT +${gain.to_str()} score ${score.to_str()} streak ${streak.to_str()} lives ${g.lives.to_str()}"
                if g.round >= 6 {
                    finish_game(model, g, score, g.lives, streak, head)
                } else {
                    g2 = make_game(g.level, g.round + 1, score, g.lives, streak, Bool.False, "live")
                    with_game(model, encode_game(g2), "${head}\n${prompt_game(g2)}")
                }
            } else {
                lives = if g.lives > 0 { g.lives - 1 } else { 0 }
                head = "WRONG correct was ${q.correct.to_str()}) ${choice_at(q, q.correct)}; lives ${lives.to_str()} score ${g.score.to_str()} streak 0"
                if lives == 0 or g.round >= 6 {
                    finish_game(model, g, g.score, lives, 0, head)
                } else {
                    g2 = make_game(g.level, g.round + 1, g.score, lives, 0, Bool.False, "live")
                    with_game(model, encode_game(g2), "${head}\n${prompt_game(g2)}")
                }
            }
        }
    }
}

finish_game : Model, Game, U64, U64, U64, Str -> Model
finish_game = |model, g, score, lives, streak, head| {
    goal = goal_for(g.level)
    won = lives > 0 and score >= goal
    g2 = make_game(g.level, g.round, score, lives, streak, g.hint_used, if won { "won" } else { "lost" })
    verdict = if won { "WIN" } else { "LOSE" }
    reason = if lives == 0 { "out of lives" } else if won { "goal reached" } else { "below goal" }
    next_hint = if won {
        "Type next for a harder level, or challenge off."
    } else {
        "Type next to retry this level, or challenge off."
    }
    with_game(model, encode_game(g2), "${head}\n${verdict} grade ${grade_for(score)} score ${score.to_str()} goal ${goal.to_str()} lives ${lives.to_str()} streak ${streak.to_str()} (${reason})\n${next_hint}")
}

question_for : U64, U64 -> Question
question_for = |level, round| {
    if level >= 2 {
        if round == 1 {
            { prompt: "Which of these URLs is kept?", choices: ["ftp://example.com/x", "data:text/html,hi", "gopher://example.com/", "https://user@example.com/"], correct: 3, hint: "Only http, https, gemini and gopher are kept, and no user name is allowed." }
        } else if round == 2 {
            { prompt: "You add HTTPS://Example.COM/a?x=1#top . What URL is saved?", choices: ["https://example.com/a?x=1", "https://example.com/A?x=1", "https://example.com/a#top", "https://example.com/a?x=1#top"], correct: 1, hint: "Scheme and host are lowercased and the fragment dropped; the path and query are kept as typed." }
        } else if round == 3 {
            { prompt: "https://example.com/a?x=1 is saved. You add https://example.com/a?x=2 . What happens?", choices: ["It is refused as already saved", "It replaces the query of #1", "It is saved as a new bookmark", "It is saved without the query"], correct: 3, hint: "Duplicates are judged on the whole normalized URL, so a different query is a different page." }
        } else if round == 4 {
            { prompt: "Bookmark #1 has no tags. You run: tag 1 News Rust news . What tags does it get?", choices: ["News Rust news", "news rust", "news rust news", "ERROR duplicate tag"], correct: 2, hint: "Tags are lowercased and de-duplicated, in first-use order." }
        } else if round == 5 {
            { prompt: "A clip on #2 contains 'The Quick Brown Fox'. What does find QUICK do?", choices: ["Finds nothing: the archive is not searched", "Finds nothing: search is case-sensitive", "Finds every bookmark", "Finds #2: the archive is searched case-insensitively"], correct: 4, hint: "find searches title, URL, tags, note and clipped archive, case-insensitively." }
        } else {
            { prompt: "In the Netscape export, where do a bookmark's tags and note go?", choices: ["Tags in a TAGS attribute, the note in a following <DD> line", "Both hidden in the URL fragment", "Tags in the title, the note dropped", "The note in HREF, tags in a <DD> line"], correct: 1, hint: "Tags are comma-joined in TAGS=\"news,rust\"; the note follows, escaped, in <DD>." }
        }
    } else if round == 1 {
        { prompt: "Which URL scheme is refused, so a bookmark can never run code?", choices: ["https", "gemini", "javascript", "gopher"], correct: 3, hint: "Only http, https, gemini and gopher URLs are kept." }
    } else if round == 2 {
        { prompt: "You add HTTPS://Example.COM#top . What URL is saved?", choices: ["https://example.com", "HTTPS://Example.COM/", "https://example.com/#top", "https://example.com/"], correct: 4, hint: "Scheme and host are lowercased, the fragment is dropped, and an empty path becomes /." }
    } else if round == 3 {
        { prompt: "https://example.com/a is saved. You add HTTPS://EXAMPLE.com/a#later . What happens?", choices: ["It is refused as already saved", "A second bookmark is saved", "It replaces the first bookmark", "Only the fragment is saved"], correct: 1, hint: "Normalization makes them the same URL, and a duplicate is refused with the existing number." }
    } else if round == 4 {
        { prompt: "Which tag input is accepted? (Tags are lowercased first.)", choices: ["bad!tag", "News_Rust-2", "dot.tag", "plus+tag"], correct: 2, hint: "A tag is 1 to 32 of a-z 0-9 - _ after lowercasing, at most 16 per bookmark." }
    } else if round == 5 {
        { prompt: "What does find <text> search?", choices: ["Titles only", "Titles and URLs only", "The clipped archive only", "Title, URL, tags, note and clipped archive"], correct: 4, hint: "Search covers everything, the clipped archive included." }
    } else {
        { prompt: "What does export write?", choices: ["JSON with graph triples only", "A Netscape bookmark file browsers read", "A CSV of URLs", "An RSS feed"], correct: 2, hint: "It starts <!DOCTYPE NETSCAPE-Bookmark-file-1> and carries tags and notes." }
    }
}

## ---- views -----------------------------------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    items = if List.is_empty(model.marks) {
        [Ui.item_text("(no bookmarks yet)")]
    } else {
        List.map(model.marks, |b| Ui.item_text(summary(b)))
    }
    detail = match by_id(model.marks, model.selected) {
        Ok(b) => [Ui.card("#${b.id.to_str()} ${b.title}", List.map(detail_lines(b), Ui.text))]
        Err(_) => []
    }
    game_card = match decode_game(model.game) {
        Ok(g) => {
            body = if g.phase == "live" {
                prompt_game(g)
            } else {
                verdict = if g.phase == "won" { "WIN" } else { "LOSE" }
                "${verdict} grade ${grade_for(g.score)} score ${g.score.to_str()} goal ${goal_for(g.level).to_str()} lives ${g.lives.to_str()}\nType next or challenge off."
            }
            [Ui.card("Challenge", List.map(Str.split_on(body, "\n"), Ui.text))]
        }
        Err(_) => []
    }
    root = Ui.document([
        Ui.page("Bookmarks", List.concat(
            [
                Ui.heading(1, "Bookmarks"),
                Ui.text("Save links, clip the page text so it outlives the page, and search it all. * marks unread."),
                Ui.card("Saved", [Ui.list("unordered", items)]),
            ],
            List.concat(detail, List.concat(game_card, [Ui.text("[Challenge] [Hint] [Next] [Help]"), Ui.text("Status: ${model.last_msg}"), Ui.text(help_text)])),
        )),
    ])
    Ui.render_json(
        Ui.doc("Bookmarks", root, [
            Ui.action("list", "list", "List bookmarks"),
            Ui.action("unread", "list unread", "List unread"),
            Ui.action("tags", "tags", "List tags"),
            Ui.action("export", "export", "Export a bookmark file"),
            Ui.action("import", "import", "Import a bookmark file"),
            Ui.action("reset", "reset", "Reset bookmarks"),
            Ui.action("challenge", "challenge", "Start the challenge"),
            Ui.action("hint", "hint", "Hint (-25)"),
            Ui.action("next", "next", "Next challenge level"),
            Ui.action("help", "help", "Show help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    if Str.starts_with(model.last_msg, "id.bookmarks/v1:") {
        model.last_msg
    } else {
        mode_state = if model.clipping != 0 { " clipping" } else if model.importing { " importing" } else { "" }
        state = "${mode_state}${if model.game == "" { "" } else { " challenge" }}"
        header = "BOOKMARKS ${List.len(model.marks).to_str()}${state}"
        Line.format_lines(List.concat([header], Str.split_on(model.last_msg, "\n")))
    }
}

## ---- records, snapshot, restore ----------------------------------------------

export_graph : Model, Str -> Model
export_graph = |model, sub| {
    if sub == "export" {
        exported = graph_records_of(model.marks)
        say(model, if exported == "" { "GRAPH_EXPORT empty" } else { exported })
    } else if sub == "" {
        tag_edges = List.fold(model.marks, 0, |acc, b| acc + List.len(b.tags))
        say(model, "GRAPH marks=${List.len(model.marks).to_str()} tags=${tag_edges.to_str()}")
    } else {
        say(model, "ERROR usage: graph [export]")
    }
}

## Emit newline-delimited ID-graph triples (subject<TAB>predicate<TAB>json_object)
## under id.bookmarks/v1 for every bookmark and tag edge. Page archive bodies are
## omitted to keep graph records concise and bounded.
graph_records_of : List(Bookmark) -> Str
graph_records_of = |marks| {
    lines = List.fold(marks, [], |acc, b| {
        subject = "id.bookmarks/v1:mark:${b.id.to_str()}"
        read_j = if b.read { "true" } else { "false" }
        archived_j = if List.is_empty(b.archive) { "false" } else { "true" }
        base = [
            triple_line(subject, "type", Line.json_quote("bookmark")),
            triple_line(subject, "id", b.id.to_str()),
            triple_line(subject, "url", Line.json_quote(b.url)),
            triple_line(subject, "title", Line.json_quote(b.title)),
            triple_line(subject, "read", read_j),
            triple_line(subject, "archived", archived_j),
        ]
        note_lines = if b.note == "" { [] } else { [triple_line(subject, "note", Line.json_quote(b.note))] }
        tag_lines = List.map(b.tags, |t| triple_line(subject, "tagged", Line.json_quote(t)))
        List.concat(acc, List.concat(base, List.concat(note_lines, tag_lines)))
    })
    Str.join_with(lines, "\n")
}

triple_line : Str, Str, Str -> Str
triple_line = |subject, predicate, obj| "${subject}\t${predicate}\t${obj}"

strings : List(Str) -> RocJson
strings = |items| RocJson.from_strings(items)

mark_json : Bookmark -> RocJson
mark_json = |b| RocJson.Object([
    { key: "id", value: RocJson.Number(b.id.to_str()) },
    { key: "url", value: RocJson.String(b.url) },
    { key: "title", value: RocJson.String(b.title) },
    { key: "tags", value: strings(b.tags) },
    { key: "note", value: RocJson.String(b.note) },
    { key: "archive", value: strings(b.archive) },
    { key: "read", value: RocJson.Bool(b.read) },
])

records : Model -> Str
records = |model| encode_or_empty(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("bookmarks") },
        {
            key: "bookmarks",
            value: RocJson.Array(List.map(model.marks, |b| RocJson.Object([
                { key: "id", value: RocJson.Number(b.id.to_str()) },
                { key: "url", value: RocJson.String(b.url) },
                { key: "title", value: RocJson.String(b.title) },
                { key: "tags", value: strings(b.tags) },
                { key: "read", value: RocJson.Bool(b.read) },
            ]))),
        },
        { key: "graph_records", value: RocJson.String(graph_records_of(model.marks)) },
    ]),
)

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| encode_or_empty(
    RocJson.Object([
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "next_id", value: RocJson.Number(model.next_id.to_str()) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "bookmarks", value: RocJson.Array(List.map(model.marks, mark_json)) },
        { key: "game", value: RocJson.String(model.game) },
    ]),
)

## Restore re-checks every bookmark the way `add` would: a URL that is not
## allowed or is already saved, a repeated or zero id, or a bad tag is
## dropped, so a damaged snapshot cannot bring in a `javascript:` link.
## The challenge state is likewise re-validated; a legacy snapshot with no
## `game` field (or a damaged one) restores to idle ("").
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        marks = List.fold(List.take_first(RocJson.get_array_or(doc, "bookmarks", []), max_marks), [], |acc, v| {
            id = RocJson.get_number_u64_or(v, "id", 0)
            taken = List.any(acc, |b| b.id == id)
            match check_url(acc, str_field(v, "url")) {
                Ok(url) => {
                    if id == 0 or taken {
                        acc
                    } else {
                        title_raw = clip_bytes(str_field(v, "title"), max_field)
                        title = if title_raw == "" { host_of(url) } else { title_raw }
                        tags = List.take_first(add_tags([], List.keep_if(List.map(strings_field(v, "tags"), lower), valid_tag)), max_tags)
                        archive_raw = List.take_first(strings_field(v, "archive"), max_archive_lines)
                        archive = if total_bytes(archive_raw) > max_archive_bytes { [] } else { archive_raw }
                        List.append(acc, make(id, url, title, tags, clip_bytes(str_field(v, "note"), max_field), archive, bool_field(v, "read")))
                    }
                }
                Err(_) => acc
            }
        })
        highest = List.fold(marks, 0, |acc, b| if b.id > acc { b.id } else { acc })
        stored_next = RocJson.get_number_u64_or(doc, "next_id", 0)
        selected = RocJson.get_number_u64_or(doc, "selected", 0)
        restored_game = match decode_game(str_field(doc, "game")) {
            Ok(g) => encode_game(g)
            Err(_) => ""
        }
        {
            marks,
            next_id: if stored_next > highest { stored_next } else { highest + 1 },
            selected: if List.any(marks, |b| b.id == selected) { selected } else { 0 },
            clipping: 0,
            importing: Bool.False,
            buffer: [],
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            last_msg: "RESTORED ${List.len(marks).to_str()} bookmarks",
            game: restored_game,
        }
    }
}

strings_field : RocJson, Str -> List(Str)
strings_field = |doc, key| List.map(RocJson.get_array_or(doc, key, []), |v| match RocJson.as_string(v) {
    Ok(t) => Line.format_line(t)
    Err(_) => ""
})

str_field : RocJson, Str -> Str
str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(t) => Line.format_line(t)
        Err(_) => ""
    }
    Err(_) => ""
}

bool_field : RocJson, Str -> Bool
bool_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(flag) => flag
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(t) => t
    Err(_) => "{}"
}

## ---- tests -------------------------------------------------------------------

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

msg_of : List(Str) -> Str
msg_of = |lines| run(lines).last_msg

first_mark : Model -> Bookmark
first_mark = |m| List.first(m.marks) ?? make(0, "", "", [], "", [], Bool.False)

expect msg_of(["add https://Example.com/a?x=1#top Example A"]) == "ADDED #1 Example A"
expect first_mark(run(["add HTTPS://Example.COM/a?x=1#top"])).url == "https://example.com/a?x=1"
expect first_mark(run(["add https://example.com"])).title == "example.com"
expect first_mark(run(["add https://example.com"])).url == "https://example.com/"
expect first_mark(run(["add gemini://geminiprotocol.net"])).url == "gemini://geminiprotocol.net/"
expect msg_of(["add https://example.com/a", "add HTTPS://EXAMPLE.com/a#b"]) == "ERROR already saved as #1"
expect msg_of(["add javascript:alert(1)"]) == "ERROR only http, https, gemini and gopher URLs are kept"
expect msg_of(["add data:text/html,hi"]) == "ERROR only http, https, gemini and gopher URLs are kept"
expect msg_of(["add ftp://example.com/x"]) == "ERROR only http, https, gemini and gopher URLs are kept"
expect msg_of(["add https://user@example.com/"]) == "ERROR the URL needs a host and no user name"
expect msg_of(["add https:///nohost"]) == "ERROR the URL needs a host and no user name"
expect msg_of(["add https://example.com/\"onmouseover"]) == "ERROR a URL has no spaces, quotes or angle brackets"
expect msg_of(["add"]) == "ERROR usage: add <url> [title]"
expect msg_of(["title 9 x"]) == "ERROR no bookmark #9"
expect msg_of(["title x y"]) == "ERROR name a bookmark by its number, like 3 or #3"
expect msg_of(["add https://example.com/", "title #1 A better title"]) == "TITLED #1 A better title"
expect msg_of(["add https://example.com/", "tag 1 News Rust news"]) == "TAGS #1 news rust"
expect msg_of(["add https://example.com/", "tag 1 news rust", "untag 1 news"]) == "TAGS #1 rust"
expect msg_of(["add https://example.com/", "tag 1 bad!tag"]) == "ERROR a tag is 1 to 32 of a-z 0-9 - _"
expect msg_of(["add https://example.com/", "tag 1"]) == "ERROR usage: tag <n> <tag...>"
expect msg_of(["add https://example.com/", "note 1 read later", "note 1"]) == "CLEARED note for #1"

## Clipping saves the pasted text, trimmed of blank edges; cancel keeps the
## old archive.
expect msg_of(["add https://example.com/", "clip 1", "", "First line", "Second line", "", "end"]) == "CLIPPED #1 2 lines, 21 bytes"
expect first_mark(run(["add https://example.com/", "clip 1", "kept", "end", "clip 1", "other", "cancel"])).archive == ["kept"]
expect msg_of(["add https://example.com/", "clip 1", "end"]) == "ERROR the clip is empty; nothing saved"
expect !(run(["add https://example.com/", "clip 1", "x", "end"]).clipping != 0)

## Search reaches the archive, case-insensitively.
expect msg_of(["add https://a.example/ A", "add https://b.example/ B", "clip 2", "The Quick Brown Fox", "end", "find quick brown"]) == "FOUND 1\n#2 * B <https://b.example/> [archived]"
expect msg_of(["add https://a.example/", "find zzz"]) == "FOUND nothing for zzz"
expect msg_of(["add https://a.example/ A", "add https://b.example/ B", "open 1", "list unread"]) == "UNREAD 1\n#2 * B <https://b.example/>"
expect Str.contains(msg_of(["add https://a.example/ A", "note 1 hi", "clip 1", "body text", "end", "open 1"]), "BOOKMARK #1 A\nurl https://a.example/\ntags (none)\nnote hi\narchive 1 lines\nbody text")
expect msg_of(["add https://a.example/ A", "open 1", "unread 1", "list"]) == "LIST 1\n#1 * A <https://a.example/>"
expect msg_of(["list"]) == "LIST (empty)"
expect msg_of(["add https://a.example/ A", "add https://b.example/ B", "tag 1 x y", "tag 2 y", "tags"]) == "TAGS 2\nx 1\ny 2"
expect msg_of(["add https://a.example/ A", "add https://b.example/ B", "tag 2 y", "tagged y"]) == "TAGGED y 1\n#2 * B <https://b.example/>"
expect msg_of(["add https://a.example/ A", "remove 1", "list"]) == "LIST (empty)"
expect msg_of(["frob"]) == "ERROR unknown command frob"

## Export writes a Netscape bookmark file with escaped fields.
expect {
    out = msg_of(["add https://a.example/?q=1&r=2 A <b> & \"c\"", "tag 1 news", "note 1 see <this>", "export"])
    out == "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n<DT><A HREF=\"https://a.example/?q=1&amp;r=2\" TAGS=\"news\">A &lt;b&gt; &amp; &quot;c&quot;</A>\n<DD>see &lt;this&gt;\n</DL><p>"
}

## Export then import into a fresh collection gives the same bookmarks.
expect {
    source = run(["add https://a.example/?q=1&r=2 A & B", "tag 1 news rust", "note 1 see <this>", "add gemini://b.example/ Gem", "export"])
    lines = List.concat(["import"], Str.split_on(source.last_msg, "\n"))
    m = run(lines)
    m.last_msg == "IMPORTED 2, 0 already saved, 0 refused" and List.map(m.marks, |b| { url: b.url, title: b.title, tags: b.tags, note: b.note }) == List.map(source.marks, |b| { url: b.url, title: b.title, tags: b.tags, note: b.note }) and !m.importing
}

## Import refuses script and data links and skips what is already saved.
expect msg_of([
    "add https://a.example/",
    "import",
    "<DT><A HREF=\"javascript:alert(document.cookie)\">Click me</A>",
    "<DT><A HREF=\"data:text/html,x\">Data</A>",
    "<DT><A HREF=\"https://A.example/\">Again</A>",
    "<dt><a href=\"https://c.example/\" add_date=\"1\">C</a>",
    "</DL><p>",
]) == "IMPORTED 1, 1 already saved, 2 refused"
expect msg_of(["import", "<DT><A HREF=\"https://c.example/\">C</A>", "cancel"]) == "IMPORT cancelled"
expect List.is_empty(run(["import", "<DT><A HREF=\"https://c.example/\">C</A>", "cancel"]).marks)

expect {
    m = run(["add https://a.example/ A", "tag 1 x", "note 1 n", "clip 1", "page", "end", "open 1", "add https://b.example/ B"])
    r = restore(snapshot(m))
    r.marks == m.marks and r.next_id == m.next_id and r.selected == m.selected and r.steps == m.steps
}
expect restore("{{nope").marks == []
expect List.len(restore("{\"bookmarks\":[{\"id\":1,\"url\":\"javascript:alert(1)\"},{\"id\":2,\"url\":\"https://a.example/\"},{\"id\":2,\"url\":\"https://b.example/\"},{\"id\":3,\"url\":\"https://A.example/#x\"}]}").marks) == 1
expect restore("{\"bookmarks\":[{\"id\":7,\"url\":\"https://a.example/\"}],\"next_id\":2}").next_id == 8
expect Str.contains(stdio_view(run(["add https://a.example/"])), "BOOKMARKS 1")
expect Str.contains(stdio_view(run(["add https://a.example/", "clip 1"])), "BOOKMARKS 1 clipping")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect Str.contains(view(run(["add https://a.example/ A", "open 1"])), "url https://a.example/")
expect !Line.has_escape(stdio_view(run(["add https://a.example/", "clip 1", "\u(001b)[31mred", "end", "open 1"])))
expect Str.contains(records(run(["add https://a.example/ A"])), "\"url\":\"https://a.example/\"")

## ID Graph emission: records().graph_records and `graph export` triples.
expect {
    empty = init(0)
    empty_exp = update(empty, 1, "graph export")
    m = run([
        "add https://a.example/ Page \"One\" \\ end",
        "tag 1 news rust",
        "note 1 see \"docs\"\\tnow",
        "clip 1",
        "archived body omitted from graph",
        "end",
        "open 1",
    ])
    m_sum = update(m, 1, "graph")
    m_exp = update(m, 1, "graph export")
    exported = stdio_view(m_exp)
    rec = records(m)
    empty_exp.last_msg == "GRAPH_EXPORT empty"
    and m_sum.last_msg == "GRAPH marks=1 tags=2"
    and Str.contains(exported, "id.bookmarks/v1:mark:1\ttype\t\"bookmark\"")
    and Str.contains(exported, "id.bookmarks/v1:mark:1\turl\t\"https://a.example/\"")
    and Str.contains(exported, "id.bookmarks/v1:mark:1\ttitle\t\"Page \\\"One\\\" \\\\ end\"")
    and Str.contains(exported, "id.bookmarks/v1:mark:1\tread\ttrue")
    and Str.contains(exported, "id.bookmarks/v1:mark:1\tarchived\ttrue")
    and Str.contains(exported, "id.bookmarks/v1:mark:1\tnote\t\"see \\\"docs\\\"\\\\tnow\"")
    and Str.contains(exported, "id.bookmarks/v1:mark:1\ttagged\t\"news\"")
    and Str.contains(exported, "id.bookmarks/v1:mark:1\ttagged\t\"rust\"")
    and !Str.contains(exported, "archived body omitted")
    and !Line.has_escape(exported)
    and Str.contains(rec, "\"graph_records\":\"id.bookmarks/v1:mark:1\\ttype\\t\\\"bookmark\\\"")
    and Str.contains(rec, "\"app_id\":\"bookmarks\"")
}

## UX conformance oracle: help/usage preserve state without leaking across mutations; reset/clear restore init(0); semantic view exposes help and reset.
expect {
    m_added = run(["add https://a.example/ Alpha", "tag 1 docs", "open 1"])
    m_help = update(m_added, 1, "help")
    m_usage = update(m_added, 1, "usage")
    m_after = update(m_help, 1, "add https://b.example/ Beta")
    m_reset = update(m_added, 1, "reset")
    m_clear = update(update(m_added, 1, "clip 1"), 1, "clear")
    m_help.last_msg == help_text
    and m_usage.last_msg == help_text
    and m_help.marks == m_added.marks
    and !Str.contains(m_after.last_msg, "Commands:")
    and m_reset.marks == []
    and m_reset.next_id == 1
    and m_reset.selected == 0
    and m_reset.last_msg == "READY bookmarks"
    and m_clear.last_msg == "CLIP 1 lines"
    and update(m_added, 1, "clear").marks == []
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}


## Arcade challenge: a perfect run (bare picks, numbered answers and exact
## choice text) wins with streak scoring, then `next` goes harder.
expect {
    m = run(["challenge", "answer javascript", "4", "answer 1", "2", "answer 4", "answer 2"])
    m_next = update(m, 1, "next")
    Str.contains(m.last_msg, "WIN grade S score 1350 goal 700 lives 3 streak 6")
    and m.game == "1|1|6|1350|3|6|0|won"
    and Str.contains(m_next.last_msg, "CHALLENGE NEXT level 2")
    and Str.contains(m_next.last_msg, "goal 850")
    and Str.contains(m_next.last_msg, "Which of these URLs is kept?")
    and m_next.game == "1|2|1|0|3|0|0|live"
}

## Three wrong answers spend the 3 lives (DANGER on the last one) and lose;
## `next` then retries the same level, and `challenge off` leaves it idle.
expect {
    m_danger = run(["challenge", "answer 1", "answer 1"])
    m = update(m_danger, 1, "answer 2")
    m_retry = update(m, 1, "next")
    m_off = update(m_retry, 1, "challenge off")
    Str.contains(m_danger.last_msg, "DANGER last life!")
    and Str.contains(m.last_msg, "LOSE grade F score 0 goal 700 lives 0 streak 0")
    and m.game == "1|1|3|0|0|0|0|lost"
    and Str.contains(m_retry.last_msg, "CHALLENGE RETRY level 1")
    and m_retry.game == "1|1|1|0|3|0|0|live"
    and m_off.game == ""
    and m_off.last_msg == "CHALLENGE OFF"
}

## Hint costs 25 once per round; a second hint that round is refused free.
expect {
    m_hint = run(["challenge", "answer 3", "hint"])
    m_again = update(m_hint, 1, "hint")
    m_after = update(m_again, 1, "answer 4")
    Str.contains(m_hint.last_msg, "HINT (-25) score 75:")
    and m_hint.game == "1|1|2|75|3|1|1|live"
    and Str.contains(m_again.last_msg, "ERROR hint already used this round")
    and m_again.game == m_hint.game
    and Str.contains(m_after.last_msg, "CORRECT +150 score 225 streak 2")
}

## Guards: no answering/hinting/nexting without a finished-or-live game,
## a bare pick means nothing while idle, and a bad pick costs no life.
expect {
    m_live = run(["challenge"])
    m_bad = update(m_live, 1, "answer banana")
    Str.contains(msg_of(["answer 1"]), "ERROR no challenge live")
    and Str.contains(msg_of(["hint"]), "ERROR no challenge live")
    and Str.contains(msg_of(["next"]), "ERROR next is only for a finished challenge")
    and msg_of(["1"]) == "ERROR unknown command 1"
    and Str.contains(update(m_live, 1, "next").last_msg, "ERROR next is only for a finished challenge")
    and Str.contains(m_bad.last_msg, "no life lost")
    and m_bad.game == m_live.game
    and Str.contains(msg_of(["challenge", "challenge"]), "CHALLENGE already live")
}

## The challenge rides in the snapshot and restores mid-game; a legacy
## snapshot with no game field (or a damaged one) restores idle.
expect {
    m = run(["add https://a.example/ A", "challenge", "answer 3"])
    r = restore(snapshot(m))
    legacy = restore("{\"bookmarks\":[{\"id\":1,\"url\":\"https://a.example/\"}]}")
    damaged = restore("{\"bookmarks\":[],\"game\":\"1|9|9|9|9|9|9|live\"}")
    Str.contains(snapshot(m), "\"game\":\"1|1|2|100|3|1|0|live\"")
    and r.game == m.game
    and r.marks == m.marks
    and Str.contains(update(r, 1, "answer 4").last_msg, "CORRECT +150 score 250 streak 2")
    and legacy.game == ""
    and List.len(legacy.marks) == 1
    and damaged.game == ""
}

## Playing does not disturb the bookmarks, and ordinary commands keep the
## game; the button row and help name the challenge commands.
expect {
    m = run(["add https://a.example/ A", "challenge", "answer 3", "list"])
    List.len(m.marks) == 1
    and m.game == "1|1|2|100|3|1|0|live"
    and Str.contains(view(m), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(init(0)), "\"id\":\"challenge\"")
    and Str.contains(view(init(0)), "\"id\":\"hint\"")
    and Str.contains(view(init(0)), "\"id\":\"next\"")
    and Str.contains(help_text, "challenge [off]")
    and Str.contains(help_text, "answer <1-4 or text>")
    and Str.contains(help_text, "hint (-25, once per round)")
    and Str.contains(stdio_view(m), "BOOKMARKS 1 challenge")
}
