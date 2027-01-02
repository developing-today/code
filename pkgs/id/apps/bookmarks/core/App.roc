import primitives.Primitives
import productivity_api.ProductivityApi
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
## - `play` (or `challenge`): arcade challenge mode, six escalating rounds
##   of bookmark recall; `answer <text>` (or `guess <text>`), `hint`
##   (-25 points, once per round), `next`, `quit` (or `challenge off`)

Bookmark : {
    id : U64,
    url : Str,
    title : Str,
    tags : List(Str),
    note : Str,
    archive : List(Str),
    read : Bool,
}

## Arcade challenge state. `on` stays true after a win/lose banner until
## the player leaves with `quit`, so the final state snapshots. Challenge
## play never touches the bookmarks: tool commands keep working between
## rounds, and exiting restores the plain keeper exactly.
ChallengeState : {
    on : Bool,
    round : U64,
    score : I64,
    streak : U64,
    lives : U64,
    attempts : U64,
    resolved : Bool,
    over : Bool,
    won : Bool,
    hinted : Bool,
    last_guess : Str,
}

ChallengeRound : { task : Str, prompt : Str, answer : Str, alt : Str, clue : Str }

Model : {
    marks : List(Bookmark),
    next_id : U64,
    selected : U64,
    clipping : U64,
    importing : Bool,
    buffer : List(Str),
    steps : U64,
    last_msg : Str,
    game : ChallengeState,
}

default_game : ChallengeState
default_game = {
    on: Bool.False,
    round: 0,
    score: 0,
    streak: 0,
    lives: 3,
    attempts: 0,
    resolved: Bool.False,
    over: Bool.False,
    won: Bool.False,
    hinted: Bool.False,
    last_guess: "",
}

button_row : Str
button_row = "[Play] [Answer] [Hint] [Next] [Quit]"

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
init = |_seed| { marks: [], next_id: 1, selected: 0, clipping: 0, importing: Bool.False, buffer: [], steps: 0, last_msg: "READY bookmarks", game: default_game }

## ---- update ----------------------------------------------------------------

help_text : Str
help_text = "Commands: add <url> [title] | title <n> <text> | note <n> <text> | tag <n> <tag...> | untag <n> <tag...> | clip <n> | open <n> | unread <n> | list [unread] | tags | tagged <tag> | find <text> | remove <n> | export | import | graph [export] | reset | clear | help | play | answer <text> | hint | next | quit"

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
            "play" | "challenge" => if lower(arg) == "off" { quit_challenge(model) } else { start_challenge(model) }
            "answer" | "guess" => answer_challenge(model, rest_after(line, 1))
            "hint" => hint_challenge(model)
            "next" => next_challenge(model)
            "quit" => quit_challenge(model)
            "help" | "usage" => say(model, help_text)
            "reset" | "clear" => init(0)
            _ => say(model, "ERROR unknown command ${cmd.command}")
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
## Bookmark Recall: six escalating rounds over the keeper's own rules
## (host titles, URL normalization, scheme safety, tags, dedupe, the
## Netscape export), seeded here so every surface plays the same campaign
## and the player's own bookmarks are never touched. Three tries per
## round score 100/60/30, a streak of two or more correct rounds adds a
## flat +10 bonus, `hint` costs 25 once per round, and a failed round
## costs one of three lives. Finishing round 6 at or over the 400-point
## goal wins (grade S >= 600, A >= 500, B >= 450, C >= 400, else D);
## running out of lives, or finishing below the goal, loses. Guesses are
## judged after lowercasing and collapsing whitespace and commas, so case
## never matters. While clipping or importing, lines are paste text, so
## challenge commands only work outside those modes; `reset`/`clear`
## leave the challenge with everything else.

challenge_goal : I64
challenge_goal = 400

challenge_rounds : List(ChallengeRound)
challenge_rounds = [
    {
        task: "You save a link with no title. What title is kept for",
        prompt: "add https://Example.COM/Path",
        answer: "example.com",
        alt: "",
        clue: "The title defaults to the host, lowercased.",
    },
    {
        task: "URLs are normalized before saving. What is stored for",
        prompt: "add HTTPS://Example.COM/a?x=1#top",
        answer: "https://example.com/a?x=1",
        alt: "",
        clue: "Scheme and host lowercase, the #fragment drops, the query stays.",
    },
    {
        task: "Only http, https, gemini and gopher links are kept. Which of these schemes is refused: gemini, https, javascript, gopher?",
        prompt: "name the refused scheme",
        answer: "javascript",
        alt: "javascript:",
        clue: "A kept bookmark must never run code.",
    },
    {
        task: "Tags are lowercased and deduplicated. What tags are shown after",
        prompt: "tag 1 News Rust news",
        answer: "news rust",
        alt: "rust news",
        clue: "First-use order, each tag once, all lowercase.",
    },
    {
        task: "Bookmark #1 is https://a.example/ and the same page is never saved twice. What does the keeper reply to",
        prompt: "add https://A.example/#top",
        answer: "already saved as #1",
        alt: "error already saved as #1",
        clue: "It refuses the duplicate and names the number it already has.",
    },
    {
        task: "Export writes the Netscape bookmark file every browser reads. What is its first line?",
        prompt: "export",
        answer: "<!doctype netscape-bookmark-file-1>",
        alt: "doctype netscape-bookmark-file-1",
        clue: "A DOCTYPE naming the Netscape bookmark file, version 1.",
    },
]

challenge_round_at : U64 -> ChallengeRound
challenge_round_at = |n| match List.get(challenge_rounds, if n >= 1 { n - 1 } else { 0 }) {
    Ok(found) => found
    Err(_) => { task: "You save a link with no title. What title is kept for", prompt: "add https://Example.COM/Path", answer: "example.com", alt: "", clue: "The title defaults to the host, lowercased." }
}

challenge_prompt_line : U64 -> Str
challenge_prompt_line = |n| {
    current = challenge_round_at(n)
    "Round ${n.to_str()}/6: ${current.task} ${current.prompt}"
}

challenge_danger : ChallengeState -> Str
challenge_danger = |game| {
    if game.on and !game.over and !game.resolved and game.attempts == 2 {
        " DANGER: last try!"
    } else if game.on and !game.over and game.lives == 1 {
        " DANGER: last life!"
    } else {
        ""
    }
}

challenge_status_line : ChallengeState -> Str
challenge_status_line = |game| "CHALLENGE goal 400 | score ${game.score.to_str()} | round ${game.round.to_str()}/6 | streak ${game.streak.to_str()} | lives ${game.lives.to_str()} | tries ${game.attempts.to_str()}/3${challenge_danger(game)}"

challenge_view_prompt : ChallengeState -> Str
challenge_view_prompt = |game| {
    if game.over {
        if game.won {
            "Challenge won - play again or quit."
        } else {
            "Challenge over - play again or quit."
        }
    } else if game.resolved {
        "Round ${game.round.to_str()}/6 resolved - next advances."
    } else {
        challenge_prompt_line(game.round)
    }
}

challenge_grade : I64 -> Str
challenge_grade = |score| {
    if score >= 600 {
        "S"
    } else if score >= 500 {
        "A"
    } else if score >= 450 {
        "B"
    } else if score >= 400 {
        "C"
    } else {
        "D"
    }
}

challenge_points : U64 -> I64
challenge_points = |attempt_no| match attempt_no {
    1 => 100
    2 => 60
    _ => 30
}

## Lowercase, turn commas into spaces, collapse whitespace and drop one
## trailing full stop, so `News, Rust` and `news rust` judge the same.
normalize_guess : Str -> Str
normalize_guess = |raw| {
    bytes = List.map(Str.to_utf8(lower(Str.trim(raw))), |b| if b == 44 { 32 } else { b })
    trimmed = if List.last(bytes) == Ok(46) { List.drop_last(bytes, 1) } else { bytes }
    Str.join_with(List.keep_if(Str.split_on(Str.from_utf8_lossy(trimmed), " "), |w| w != ""), " ")
}

challenge_correct : ChallengeRound, Str -> Bool
challenge_correct = |current, given| {
    guess = normalize_guess(given)
    guess == normalize_guess(current.answer) or (current.alt != "" and guess == normalize_guess(current.alt))
}

with_game : Model, ChallengeState, Str -> Model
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

start_challenge : Model -> Model
start_challenge = |model| {
    game = { ..default_game, on: Bool.True, round: 1 }
    with_game(model, game, "CHALLENGE Bookmark Recall: 6 rounds, goal 400 points, 3 lives. 3 tries per round (100/60/30), hint -25, streak bonus +10.\n${challenge_status_line(game)}\n${challenge_prompt_line(1)}\nanswer <text> | hint | next | quit")
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    if model.game.on {
        with_game(model, default_game, "CHALLENGE quit at round ${model.game.round.to_str()}/6 with ${model.game.score.to_str()} points. Back to bookmarks; play starts again.")
    } else {
        say(model, "ERROR no challenge running; play starts one")
    }
}

answer_challenge : Model, Str -> Model
answer_challenge = |model, raw_guess| {
    game = model.game
    if !game.on {
        say(model, "ERROR no challenge running; play starts one")
    } else if game.over {
        say(model, "ERROR challenge over; play again or quit")
    } else if game.resolved {
        say(model, "ERROR round already resolved; next advances")
    } else if Str.trim(raw_guess) == "" {
        say(model, "ERROR usage: answer <text>")
    } else {
        current = challenge_round_at(game.round)
        attempt_no = game.attempts + 1
        if challenge_correct(current, raw_guess) {
            base_pts = challenge_points(attempt_no)
            new_streak = game.streak + 1
            bonus = if new_streak >= 2 { 10 } else { 0 }
            pts = base_pts + bonus
            new_score = game.score + pts
            over = game.round >= 6
            won = over and new_score >= challenge_goal
            banner = if won {
                "WIN! Goal 400 reached with ${new_score.to_str()} points. Grade ${challenge_grade(new_score)}. play to run it again, quit to leave."
            } else if over {
                "LOSE - ${new_score.to_str()}/400 after 6 rounds. Grade ${challenge_grade(new_score)}. play to retry, quit to leave."
            } else {
                "next for round ${(game.round + 1).to_str()}/6."
            }
            with_game(model, { ..game, score: new_score, streak: new_streak, attempts: attempt_no, resolved: Bool.True, over, won, last_guess: Str.trim(raw_guess) }, "CORRECT +${pts.to_str()} points (${base_pts.to_str()} base + ${bonus.to_str()} streak bonus). Score ${new_score.to_str()}, streak ${new_streak.to_str()}, lives ${game.lives.to_str()}. ${banner}")
        } else if attempt_no >= 3 {
            new_lives = if game.lives >= 1 { game.lives - 1 } else { 0 }
            over = new_lives == 0 or game.round >= 6
            won = over and new_lives >= 1 and game.score >= challenge_goal
            banner = if won {
                "WIN! Goal 400 reached with ${game.score.to_str()} points. Grade ${challenge_grade(game.score)}. play to run it again, quit to leave."
            } else if new_lives == 0 {
                "LOSE - out of lives with ${game.score.to_str()}/400 in round ${game.round.to_str()}/6. Grade ${challenge_grade(game.score)}. play to retry, quit to leave."
            } else if over {
                "LOSE - ${game.score.to_str()}/400 after 6 rounds. Grade ${challenge_grade(game.score)}. play to retry, quit to leave."
            } else if new_lives == 1 {
                "DANGER: last life! next for round ${(game.round + 1).to_str()}/6."
            } else {
                "next for round ${(game.round + 1).to_str()}/6."
            }
            with_game(model, { ..game, streak: 0, lives: new_lives, attempts: attempt_no, resolved: Bool.True, over, won, last_guess: Str.trim(raw_guess) }, "OUT OF TRIES. The answer was: ${current.answer}. Lives ${new_lives.to_str()}. ${banner}")
        } else {
            left = 3 - attempt_no
            danger = if left == 1 { " DANGER: last try this round!" } else { "" }
            with_game(model, { ..game, attempts: attempt_no, last_guess: Str.trim(raw_guess) }, "WRONG. ${left.to_str()} attempt(s) left.${danger}\n${challenge_prompt_line(game.round)}")
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    game = model.game
    if !game.on {
        say(model, "ERROR no challenge running; play starts one")
    } else if game.over or game.resolved {
        say(model, "ERROR no hint now; next, play or quit")
    } else {
        current = challenge_round_at(game.round)
        if game.hinted {
            say(model, "HINT (already paid, score ${game.score.to_str()}): ${current.clue}\n${challenge_prompt_line(game.round)}")
        } else {
            new_score = game.score - 25
            with_game(model, { ..game, score: new_score, hinted: Bool.True }, "HINT -25 (score ${new_score.to_str()}): ${current.clue}\n${challenge_prompt_line(game.round)}")
        }
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    game = model.game
    if !game.on {
        say(model, "ERROR no challenge running; play starts one")
    } else if game.over {
        say(model, "ERROR challenge over; play again or quit")
    } else if !game.resolved {
        say(model, "ERROR answer the current round first (answer <text>), or hint for a clue")
    } else {
        next_round = game.round + 1
        advanced = { ..game, round: next_round, attempts: 0, resolved: Bool.False, hinted: Bool.False, last_guess: "" }
        with_game(model, advanced, "${challenge_status_line(advanced)}\n${challenge_prompt_line(next_round)}\nanswer <text> | hint | quit")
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
    challenge_lines = if model.game.on {
        [Ui.text(challenge_status_line(model.game)), Ui.text(challenge_view_prompt(model.game))]
    } else {
        []
    }
    root = Ui.document([
        Ui.page("Bookmarks", List.concat(
            [
                Ui.heading(1, "Bookmarks"),
                Ui.text("Save links, clip the page text so it outlives the page, and search it all. * marks unread."),
                Ui.card("Saved", [Ui.list("unordered", items)]),
            ],
            List.concat(detail, List.concat(challenge_lines, [Ui.text(button_row), Ui.text("Status: ${model.last_msg}"), Ui.text(help_text)])),
        )),
    ])
    Ui.render_json(
        Ui.doc("Bookmarks", root, [
            Ui.action("play", "play", "Play challenge"),
            Ui.action("answer", "answer", "Answer challenge (answer <text>)"),
            Ui.action("hint", "hint", "Challenge hint (-25)"),
            Ui.action("next", "next", "Next challenge round"),
            Ui.action("quit", "quit", "Quit challenge"),
            Ui.action("list", "list", "List bookmarks"),
            Ui.action("unread", "list unread", "List unread"),
            Ui.action("tags", "tags", "List tags"),
            Ui.action("export", "export", "Export a bookmark file"),
            Ui.action("import", "import", "Import a bookmark file"),
            Ui.action("reset", "reset", "Reset bookmarks"),
            Ui.action("help", "help", "Show help"),
        ]),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    if Str.starts_with(model.last_msg, "id.bookmarks/v1:") {
        model.last_msg
    } else {
        state = if model.clipping != 0 { " clipping" } else if model.importing { " importing" } else { "" }
        header = "BOOKMARKS ${List.len(model.marks).to_str()}${state}"
        challenge_lines = if model.game.on {
            [challenge_status_line(model.game), challenge_view_prompt(model.game)]
        } else {
            []
        }
        Line.format_lines(List.concat(List.concat([header], Str.split_on(model.last_msg, "\n")), List.concat(challenge_lines, [button_row])))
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
                { key: "uri", value: RocJson.String(item_uri(b.id.to_str())) },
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

challenge_json : ChallengeState -> RocJson
challenge_json = |game| RocJson.Object([
    { key: "on", value: RocJson.Bool(game.on) },
    { key: "round", value: RocJson.Number(game.round.to_str()) },
    { key: "score", value: RocJson.Number(game.score.to_str()) },
    { key: "streak", value: RocJson.Number(game.streak.to_str()) },
    { key: "lives", value: RocJson.Number(game.lives.to_str()) },
    { key: "attempts", value: RocJson.Number(game.attempts.to_str()) },
    { key: "resolved", value: RocJson.Bool(game.resolved) },
    { key: "over", value: RocJson.Bool(game.over) },
    { key: "won", value: RocJson.Bool(game.won) },
    { key: "hinted", value: RocJson.Bool(game.hinted) },
    { key: "last_guess", value: RocJson.String(game.last_guess) },
])

## The challenge object rides along only while a challenge is on
## (including after a win/lose banner), so a keeper-only snapshot is
## byte-identical to the legacy form.
snapshot : Model -> Str
snapshot = |model| {
    base_fields = [
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "next_id", value: RocJson.Number(model.next_id.to_str()) },
        { key: "selected", value: RocJson.Number(model.selected.to_str()) },
        { key: "bookmarks", value: RocJson.Array(List.map(model.marks, mark_json)) },
    ]
    fields = if model.game.on {
        List.concat(base_fields, [{ key: "challenge", value: challenge_json(model.game) }])
    } else {
        base_fields
    }
    encode_or_empty(RocJson.Object(fields))
}

## Restore re-checks every bookmark the way `add` would: a URL that is not
## allowed or is already saved, a repeated or zero id, or a bad tag is
## dropped, so a damaged snapshot cannot bring in a `javascript:` link.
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
        game = parse_challenge(doc)
        {
            marks,
            next_id: if stored_next > highest { stored_next } else { highest + 1 },
            selected: if List.any(marks, |b| b.id == selected) { selected } else { 0 },
            clipping: 0,
            importing: Bool.False,
            buffer: [],
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            last_msg: if game.on {
                "RESTORED ${List.len(marks).to_str()} bookmarks\n${challenge_status_line(game)}\n${challenge_view_prompt(game)}"
            } else {
                "RESTORED ${List.len(marks).to_str()} bookmarks"
            },
            game,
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

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |value, lo, hi| if value < lo { lo } else if value > hi { hi } else { value }

i64_field : RocJson, Str -> I64
i64_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(text) => match I64.from_str(text) {
            Ok(n) => if n < -1000 { -1000 } else if n > 1000 { 1000 } else { n }
            Err(_) => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

## Legacy snapshots have no `challenge` object and restore with the game
## off. Present-but-damaged fields are clamped into the reachable state
## space, so a restored challenge is always playable or plainly over.
parse_challenge : RocJson -> ChallengeState
parse_challenge = |doc| match RocJson.get(doc, "challenge") {
    Err(_) => default_game
    Ok(ch) => {
        if !(bool_field(ch, "on")) {
            default_game
        } else {
            round_no = clamp_u64(RocJson.get_number_u64_or(ch, "round", 1), 1, 6)
            score = i64_field(ch, "score")
            lives = clamp_u64(RocJson.get_number_u64_or(ch, "lives", 3), 0, 3)
            attempts = clamp_u64(RocJson.get_number_u64_or(ch, "attempts", 0), 0, 3)
            over = bool_field(ch, "over") or lives == 0 or (round_no >= 6 and (bool_field(ch, "resolved") or attempts >= 3))
            {
                on: Bool.True,
                round: round_no,
                score,
                streak: clamp_u64(RocJson.get_number_u64_or(ch, "streak", 0), 0, 6),
                lives,
                attempts,
                resolved: bool_field(ch, "resolved") or over or attempts >= 3,
                over,
                won: bool_field(ch, "won") and over and lives >= 1 and score >= challenge_goal,
                hinted: bool_field(ch, "hinted"),
                last_guess: clip_bytes(str_field(ch, "last_guess"), max_field),
            }
        }
    }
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

## Arcade challenge: a perfect six-round campaign wins with grade S, and
## the player's own bookmarks ride through untouched.
expect {
    m = run(["add https://keep.example/ Keep", "play", "answer example.com", "next", "answer https://example.com/a?x=1", "next", "guess javascript", "next", "answer news rust", "next", "answer already saved as #1", "next", "answer <!DOCTYPE NETSCAPE-Bookmark-file-1>"])
    m.game.won and m.game.over and m.game.score == 650 and m.game.lives == 3 and m.game.streak == 6 and Str.contains(m.last_msg, "WIN!") and Str.contains(m.last_msg, "Grade S") and List.len(m.marks) == 1
}

## Wrong answers burn tries (the second flags DANGER), a failed round
## costs a life, and three failed rounds lose the campaign.
expect {
    m1 = run(["play", "answer nope", "answer nope"])
    m = run(["play", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope"])
    Str.contains(m1.last_msg, "DANGER") and m.game.over and !m.game.won and m.game.lives == 0 and m.game.streak == 0 and Str.contains(m.last_msg, "LOSE")
}

## A hint costs 25 once per round; asking again is free, and the round
## still scores when answered.
expect {
    m = run(["play", "hint"])
    m2 = update(m, 1, "hint")
    m3 = update(m2, 1, "answer example.com")
    m.game.score == 0 - 25 and Str.contains(m.last_msg, "HINT -25") and m2.game.score == 0 - 25 and m3.game.score == 75 and m3.game.streak == 1
}

## Challenge state snapshots and restores exactly, mid-campaign.
expect {
    m = run(["add https://a.example/ A", "play", "answer example.com"])
    snap = snapshot(m)
    r = restore(snap)
    Str.contains(snap, "\"challenge\"") and r.game == m.game and r.marks == m.marks and r.game.on and Str.contains(r.last_msg, "CHALLENGE goal 400")
}

## While no challenge is on, the snapshot is byte-identical to the legacy
## form, and legacy snapshots restore with the challenge off.
expect {
    m = run(["add https://a.example/ A"])
    snap = snapshot(m)
    snap == "{\"steps\":1,\"next_id\":2,\"selected\":1,\"bookmarks\":[{\"id\":1,\"url\":\"https://a.example/\",\"title\":\"A\",\"tags\":[],\"note\":\"\",\"archive\":[],\"read\":false}]}" and !restore(snap).game.on and !restore("{\"bookmarks\":[{\"id\":7,\"url\":\"https://a.example/\"}]}").game.on
}

## The button row is declared on both views, quit leaves the challenge,
## and stray challenge commands fail plainly while it is off.
expect {
    m = run(["play"])
    q = update(m, 1, "quit")
    Str.contains(view(init(0)), "[Play] [Answer] [Hint] [Next] [Quit]") and Str.contains(stdio_view(m), "Round 1/6") and Str.contains(stdio_view(m), "[Play]") and !q.game.on and Str.contains(q.last_msg, "CHALLENGE quit") and Str.contains(msg_of(["answer example.com"]), "ERROR no challenge") and Str.contains(msg_of(["play", "next"]), "ERROR answer the current round first")
}

## Tool commands keep working between rounds without disturbing the game.
expect {
    m = run(["play", "add https://b.example/ B", "answer example.com"])
    m.game.on and m.game.score == 100 and List.len(m.marks) == 1
}

# --- Shared ProductivityApi & Primitives integration ------------------------

item_uri : Str -> Str
item_uri = |id| ProductivityApi.ref_uri(ProductivityApi.Domain.Bookmarks, id)

expect {
    u = item_uri("b-1")
    m1 = update(init(0), 1, "add https://example.com Example")
    u == "id.bookmarks/v1:bookmark:b-1"
        and Primitives.canonical_app_id("bookmarks") == "bookmarks"
        and Str.contains(records(m1), "\"uri\":\"id.bookmarks/v1:bookmark:")
        and (match ProductivityApi.parse_item_ref(u) { Ok(r) => r.id == "b-1", Err(_) => Bool.False })
}
