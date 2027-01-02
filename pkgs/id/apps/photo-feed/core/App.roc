import primitives.Primitives
import social_api.SocialApi
import transclude.Transclude
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands
import primitives.OptionalCap

## Photo Feed — Photo & Media Feed.
##
## Features:
## - Albums and BLAKE3 content-addressed media hash references (`MediaRef`).
## - Strict MIME allowlist (`image/png`, `image/jpeg`, `image/gif`, `image/webp`)
##   and 256 MiB max payload size check (rejecting spoofed HTML/scripts & oversize).
## - Captions, likes, and comments with UTF-8 preservation.
## - Arcade challenge mode: seed/variant-rotated escalating upload-gate
##   rounds (MIME allowlist, 256 MiB cap, likes/comments counting),
##   3 lives, streak scoring, hints at a score cost (owed from the next
##   correct answer when the score cannot cover it, so a hint is never
##   free; the debt survives restart/quit/restore and blocks another
##   hint until settled), win/lose grades. A wrong answer withholds the
##   correct choice until the round is cleared or the game is lost, so
##   retrying is a real guess; each new run rotates the choice order
##   again, so a revealed/memorised digit sequence does not replay.
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI
##   (`caption`, `album`, `like`, `comment`, `list`, `help`, `quit`, plus
##   arcade `challenge`/`play`/`restart`, `answer <n>` or bare `1`-`4`,
##   `hint`, `next`, and `quit`/`lab` to leave the arcade; commands are
##   case-insensitive). Every reply/view carries the GOAL/SCORE/DANGER/
##   GRADE HUD and a state-aware `Buttons:` row whose bracketed labels
##   are exactly commands valid in that state. Junk input is a loud
##   `ERROR:` with zero state change (events counter included).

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

Arcade : {
    phase : Str,
    round : U64,
    score : U64,
    lives : U64,
    streak : U64,
    hint_used : Bool,
    last_win : Bool,
    hint_debt : U64,
    runs : U64,
}

Quest : {
    prompt : Str,
    c1 : Str,
    c2 : Str,
    c3 : Str,
    c4 : Str,
    correct : U64,
    hint_text : Str,
    why : Str,
}

Model : {
    local_only : Bool,
    refused_caps : List(Str),
    albums : List(Album),
    media : List(MediaItem),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
    arcade : Arcade,
    seed : U64,
}

idle_arcade : Arcade
idle_arcade = {
    phase: "idle",
    round: 0,
    score: 0,
    lives: 3,
    streak: 0,
    hint_used: Bool.False,
    last_win: Bool.False,
    hint_debt: 0,
    runs: 0,
}

# State-aware button row: every bracketed label parses verbatim as a
# command that is valid in exactly this state (host default-controls
# deck, text box, and Quake terminal all send the same words). No dead
# buttons: digits/hint only while a question is open (hint omitted
# while an unpaid hint debt blocks it), next only in feedback,
# challenge only when no question is open.
buttons_text : Model -> Str
buttons_text = |model| {
    a = model.arcade
    if a.phase == "ask" {
        if a.hint_used or a.hint_debt == 0 {
            "Buttons: [1] [2] [3] [4] [Hint] [Lab] [Help]"
        } else {
            "Buttons: [1] [2] [3] [4] [Lab] [Help]"
        }
    } else if a.phase == "feedback" {
        "Buttons: [Next] [Lab] [Help]"
    } else if a.phase == "won" or a.phase == "lost" {
        "Buttons: [Challenge] [Lab] [Help]"
    } else {
        "Buttons: [Challenge] [List] [Help] [Quit]"
    }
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
init = |seed| {
    local_only = seed == 18446744073709551615
    m0 = {
        local_only,
        refused_caps: [],
        albums: [{ id: "default", title: "Camera Roll" }],
        media: [],
        events: 0,
        last_participant: 0,
        last_payload: "",
        outcome: "init",
        stdio_reply: "",
        arcade: idle_arcade,
        seed: if local_only { 0 } else { seed },
    }
    { ..m0, stdio_reply: "READY photo-feed media=0 | ${hud_text(m0)} | ${buttons_text(m0)}" }
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if model.local_only and pid == 0 {
        model
    } else if pid == 0 and Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
        if cap_res.handled {
            { ..model, refused_caps: cap_res.refused_caps, outcome: cap_res.notice }
        } else {
            m0 = if cap_res.refused_caps != model.refused_caps {
                { ..model, refused_caps: cap_res.refused_caps }
            } else {
                model
            }
            Commands.route_event(m0, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })
        }
    } else {
        Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })
    }

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    m1 = if kind == "upload" or kind == "media" {
        add_media(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "album", ""),
            RocJson.get_string_or(doc, "blake3", ""),
            RocJson.get_string_or(doc, "mime", ""),
            RocJson.get_number_u64_or(doc, "size", 0),
            RocJson.get_string_or(doc, "caption", ""),
        )
    } else if kind == "album" {
        add_album(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "title", ""))
    } else if kind == "like" {
        like_media(model, RocJson.get_string_or(doc, "id", ""))
    } else if kind == "comment" {
        comment_media(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "author", ""), RocJson.get_string_or(doc, "text", ""))
    } else if kind == "caption" {
        cap_text = RocJson.get_string_or(doc, "text", "")
        if cap_text == "" {
            { ..model, outcome: "missing_caption" }
        } else {
            add_caption_item(model, cap_text)
        }
    } else {
        # Junk JSON kind: loud ERROR, zero state change but the reply.
        { ..model, outcome: "unknown_kind" }
    }
    if m1.outcome == "unknown_kind" or m1.outcome == "missing_caption" or m1.outcome == "bad_args" or m1.outcome == "not-found" {
        { ..model, stdio_reply: "ERROR: ${m1.outcome} | ${hud_text(model)} | ${buttons_text(model)}" }
    } else {
        { ..m1, stdio_reply: "${m1.outcome} | ${hud_text(m1)} | ${buttons_text(m1)}" }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    result = apply_line_cmd(model, raw_line)
    if Str.starts_with(result.stdio_reply, "ERROR:") {
        # Junk/invalid input: loud ERROR, zero state change, steps
        # counter (events) and last_payload included.
        result
    } else {
        { ..result, events: model.events + 1, last_payload: raw_line }
    }
}

# Error marker outcome for the line dispatcher; apply_line_cmd strips
# it back to the untouched model plus the ERROR reply, so no error
# path can leak a state change (outcome included).
line_error : Model, Str -> Model
line_error = |model, msg|
    { ..model, outcome: "error", stdio_reply: "ERROR: ${msg} | ${hud_text(model)} | ${buttons_text(model)}" }

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    result = apply_line_inner(model, raw_line)
    if result.outcome == "error" {
        { ..model, stdio_reply: result.stdio_reply }
    } else {
        result
    }
}

apply_line_inner : Model, Str -> Model
apply_line_inner = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    # Commands are case-insensitive (button labels arrive capitalised);
    # cmd.raw is untouched so caption/album/comment text keeps its case.
    # No-argument commands reject stray arguments: junk is a loud ERROR
    # with zero state change, never a silently accepted command.
    has_arg = (Line.arg(cmd, 0) ?? "") != ""
    has_second = (Line.arg(cmd, 1) ?? "") != ""
    match lower_ascii(cmd.command) {
        "" => line_error(model, "empty_command")
        "quit" =>
            if has_arg {
                line_error(model, "unexpected_args quit takes no arguments")
            } else if model.arcade.phase == "idle" {
                m1 = { ..model, outcome: "quit" }
                { ..m1, stdio_reply: "BYE | ${hud_text(m1)} | ${buttons_text(m1)}" }
            } else {
                exit_challenge(model)
            }
        "lab" => if has_arg { line_error(model, "unexpected_args lab takes no arguments") } else { exit_challenge(model) }
        "challenge" => if has_arg { line_error(model, "unexpected_args challenge takes no arguments") } else { start_challenge(model) }
        "play" => if has_arg { line_error(model, "unexpected_args play takes no arguments") } else { start_challenge(model) }
        "restart" => if has_arg { line_error(model, "unexpected_args restart takes no arguments") } else { start_challenge(model) }
        "answer" =>
            if has_second {
                line_error(model, "unexpected_args answer takes one argument")
            } else {
                answer_pick(model, parse_pick(Line.arg(cmd, 0) ?? ""), Bool.False)
            }
        "1" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 1, Bool.True) }
        "2" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 2, Bool.True) }
        "3" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 3, Bool.True) }
        "4" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 4, Bool.True) }
        "0" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 0, Bool.True) }
        "5" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 0, Bool.True) }
        "6" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 0, Bool.True) }
        "7" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 0, Bool.True) }
        "8" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 0, Bool.True) }
        "9" => if has_arg { line_error(model, "unexpected_args bare digit takes no arguments") } else { answer_pick(model, 0, Bool.True) }
        "hint" => if has_arg { line_error(model, "unexpected_args hint takes no arguments") } else { hint_cmd(model) }
        "next" => if has_arg { line_error(model, "unexpected_args next takes no arguments") } else { next_cmd(model) }
        "caption" => {
            cap = tail_after_first_space(cmd.raw)
            if cap == "" {
                line_error(model, "missing_caption")
            } else {
                m1 = add_caption_item(model, cap)
                { ..m1, stdio_reply: "CAPTION_OK count=${U64.to_str(List.len(m1.media))} text=${cap} | ${hud_text(m1)} | ${buttons_text(m1)}" }
            }
        }
        "album" => {
            title = tail_after_first_space(cmd.raw)
            if title == "" {
                line_error(model, "missing_album_title")
            } else {
                aid = "alb-${U64.to_str(List.len(model.albums) + 1)}"
                m1 = add_album(model, aid, title)
                { ..m1, stdio_reply: "ALBUM_OK id=${aid} title=${title} | ${hud_text(m1)} | ${buttons_text(m1)}" }
            }
        }
        "like" => {
            mid = Line.arg(cmd, 0) ?? ""
            if mid == "" or has_second {
                line_error(model, "bad_args like <id>")
            } else if !List.any(model.media, |m| m.id == mid) {
                line_error(model, "not_found like ${mid}")
            } else {
                m1 = like_media(model, mid)
                { ..m1, stdio_reply: "LIKED ${mid} outcome=${m1.outcome} | ${hud_text(m1)} | ${buttons_text(m1)}" }
            }
        }
        "comment" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                line_error(model, "bad_args comment <id> <text>")
            } else if !List.any(model.media, |m| m.id == sp.first) {
                line_error(model, "not_found comment ${sp.first}")
            } else {
                m1 = comment_media(model, sp.first, "guest", sp.rest)
                { ..m1, stdio_reply: "COMMENT_OK ${sp.first} outcome=${m1.outcome} | ${hud_text(m1)} | ${buttons_text(m1)}" }
            }
        }
        "list" =>
            if has_arg {
                line_error(model, "unexpected_args list takes no arguments")
            } else {
                { ..model, outcome: "listed", stdio_reply: "MEDIA_LIST count=${U64.to_str(List.len(model.media))} | ${hud_text(model)} | ${buttons_text(model)}" }
            }
        "help" =>
            if has_arg {
                line_error(model, "unexpected_args help takes no arguments")
            } else {
                {
                    ..model,
                    outcome: "help",
                    stdio_reply: "COMMANDS: caption <text> | album <title> | like <id> | comment <id> <text> | list | challenge (or play/restart; new run rotates choices, hint debt carries) | answer <1-4> or bare 1-4 while a question is open | hint (30 score, 15 on a retry, owed if score is short) | next after answering | quit/lab exits arcade, quit when idle exits | help | ${hud_text(model)} | ${buttons_text(model)}",
                }
            }
        _ => line_error(model, "unknown_command")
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

# --- Arcade challenge mode -------------------------------------------------
# 8-round escalation over the upload gate and feed counters. The seed
# rotates each round's choice order (seed 0, first run, keeps the
# canonical order), and every later run rotates again via the run
# variant, so a memorised/revealed digit sequence does not replay
# across seeds, restarts, quits, or losses.
# Correct: 100 + 25*(round-1) + 10*streak-before-this-answer points;
# `next` then escalates to a harder round. Wrong: lose a life and the
# streak; `next` retries the same round (loss eases, never escalates:
# a first hint on the retry costs 15 instead of 30), and the correct
# choice is withheld until the round is cleared or lost.
# Hint: once per round; any part the score cannot cover is owed from
# the next correct answer, so a hint is never free. The debt (capped
# at 30: no new hint while one is outstanding) survives restart, quit
# to the feed, and snapshot restore.
# Win: clear round 8. Lose: lives reach 0. Win grades are calibrated to
# the reachable range (base points alone total 1500, perfect is 1780):
# S >= 1700, A >= 1550, B >= 1450, else C. Lose: D >= 600, else F.

hud_text : Model -> Str
hud_text = |model| {
    a = model.arcade
    danger = if a.lives == 1 and (a.phase == "ask" or a.phase == "feedback") {
        "DANGER: last life!"
    } else if a.phase == "lost" {
        "DANGER: out of lives"
    } else {
        "DANGER: none"
    }
    debt = if a.hint_debt > 0 { " | HINT DEBT ${U64.to_str(a.hint_debt)}" } else { "" }
    "GOAL: clear 8 upload-gate rounds | SCORE ${U64.to_str(a.score)} | ROUND ${U64.to_str(a.round)}/8 | LIVES ${U64.to_str(a.lives)} | STREAK ${U64.to_str(a.streak)} | ${danger} | GRADE ${grade_text(model)}${debt}"
}

# Effective choice-rotation seed: run 1 (and legacy runs=0 snapshots)
# use the init seed alone, variant 0 = legacy order; each later run
# adds a large odd step so the digit sequence changes. The seed is
# reduced first and runs are capped, so no product can overflow U64.
eff_seed : Model -> U64
eff_seed = |model| {
    variant = if model.arcade.runs >= 2 { model.arcade.runs - 1 } else { 0 }
    (model.seed % 1000003) + variant * 2654435761
}

# A retry of the current round after a wrong answer (loss eases).
retry_ask : Arcade -> Bool
retry_ask = |a|
    a.phase == "ask" and ((a.round == 1 and a.lives < 3) or (a.round > 1 and !a.last_win))

hint_cost : Arcade -> U64
hint_cost = |a| if retry_ask(a) { 15 } else { 30 }

grade_text : Model -> Str
grade_text = |model| {
    a = model.arcade
    if a.phase == "won" {
        if a.score >= 1700 { "S" } else if a.score >= 1550 { "A" } else if a.score >= 1450 { "B" } else { "C" }
    } else if a.phase == "lost" {
        if a.score >= 600 { "D" } else { "F" }
    } else {
        "-"
    }
}

base_question_for : U64 -> Quest
base_question_for = |rnd|
    if rnd == 1 {
        {
            prompt: "Which MIME type is on the upload allowlist?",
            c1: "text/html",
            c2: "image/png",
            c3: "application/x-sh",
            c4: "image/svg+xml",
            correct: 2,
            hint_text: "Only png, jpeg, gif and webp images pass; svg is not listed.",
            why: "image/png is allowed; html, scripts and svg are refused-mime.",
        }
    } else if rnd == 2 {
        {
            prompt: "An image/png upload is 268435457 bytes. What happens?",
            c1: "Allowed, png always passes",
            c2: "Refused: bad MIME",
            c3: "Refused: oversize",
            c4: "Held until an album is picked",
            correct: 3,
            hint_text: "The cap is 256 MiB = 268435456 bytes; count the extra byte.",
            why: "268435457 > 268435456, so it is refused-oversize.",
        }
    } else if rnd == 3 {
        {
            prompt: "Which small upload is refused for its MIME type?",
            c1: "text/html page renamed .png",
            c2: "image/jpeg photo",
            c3: "image/gif animation",
            c4: "image/webp photo",
            correct: 1,
            hint_text: "Renaming a file does not change its declared type.",
            why: "text/html is spoofed content and is refused-mime; jpeg/gif/webp pass.",
        }
    } else if rnd == 4 {
        {
            prompt: "A photo has 7 likes and 3 comments. It gets 2 likes and 1 comment. Counts now?",
            c1: "8 likes, 4 comments",
            c2: "9 likes, 3 comments",
            c3: "7 likes, 4 comments",
            c4: "9 likes, 4 comments",
            correct: 4,
            hint_text: "Add each event to its own counter only.",
            why: "7+2=9 likes and 3+1=4 comments.",
        }
    } else if rnd == 5 {
        {
            prompt: "An image/webp upload is exactly 268435456 bytes. What happens?",
            c1: "Refused: oversize",
            c2: "Refused: only png may be that big",
            c3: "Allowed: exactly at the 256 MiB cap",
            c4: "Allowed only into the default album",
            correct: 3,
            hint_text: "The gate refuses size > cap, not size == cap.",
            why: "Exactly 256 MiB is not over the cap, and webp is allowed.",
        }
    } else if rnd == 6 {
        {
            prompt: "A text/html upload is 300 MiB: bad MIME and oversize. Which refusal fires?",
            c1: "refused-mime, type is checked first",
            c2: "refused-oversize, size is checked first",
            c3: "Allowed, the faults cancel out",
            c4: "refused-album",
            correct: 2,
            hint_text: "Think about the order of the two gate checks in add_media.",
            why: "Size is checked before MIME, so the outcome is refused-oversize.",
        }
    } else if rnd == 7 {
        {
            prompt: "Photo A: 12 likes, 5 comments. A gets 3 likes and 2 comments; photo B gets 1 like. A now?",
            c1: "15 likes, 7 comments",
            c2: "16 likes, 7 comments",
            c3: "15 likes, 5 comments",
            c4: "12 likes, 7 comments",
            correct: 1,
            hint_text: "Likes on B never touch A; count only A's events.",
            why: "12+3=15 likes and 5+2=7 comments on A; B's like is separate.",
        }
    } else {
        {
            prompt: "FINAL GATE: which single upload is accepted?",
            c1: "image/jpeg, 268435457 bytes",
            c2: "image/svg+xml, 4000 bytes",
            c3: "text/html, 4000 bytes",
            c4: "image/png, exactly 268435456 bytes",
            correct: 4,
            hint_text: "It must pass both gates: allowed MIME and size <= cap.",
            why: "Only the png at exactly the cap passes both the MIME and size gates.",
        }
    }

# Choice-order rotation for a seed/round. Seed 0 is the canonical order
# (legacy snapshots restore with seed 0). The seed is reduced first so
# every product below stays far inside U64.
shift_for : U64, U64 -> U64
shift_for = |seed, rnd|
    if seed == 0 {
        0
    } else {
        s = seed % 1000003
        ((s * 2654435761 + rnd * 2246822519 + s * rnd * 3266489917) / 4096) % 4
    }

question_for : U64, U64 -> Quest
question_for = |seed, rnd| {
    base = base_question_for(rnd)
    shift = shift_for(seed, rnd)
    if shift == 0 {
        base
    } else {
        choices = [base.c1, base.c2, base.c3, base.c4]
        pick = |i| List.get(choices, (i + shift) % 4) ?? ""
        {
            ..base,
            c1: pick(0),
            c2: pick(1),
            c3: pick(2),
            c4: pick(3),
            correct: ((base.correct + 3 - shift) % 4) + 1,
        }
    }
}

question_text : Model -> Str
question_text = |model| {
    a = model.arcade
    q = question_for(eff_seed(model), a.round)
    hint_part = if a.hint_used {
        "hint already paid"
    } else if a.hint_debt > 0 {
        "hint locked until the ${U64.to_str(a.hint_debt)} debt is settled"
    } else {
        "hint (-${U64.to_str(hint_cost(a))})"
    }
    "${q.prompt} 1) ${q.c1} 2) ${q.c2} 3) ${q.c3} 4) ${q.c4} | answer <n> or bare 1-4, ${hint_part}, lab to exit"
}

parse_pick : Str -> U64
parse_pick = |s|
    if s == "1" { 1 } else if s == "2" { 2 } else if s == "3" { 3 } else if s == "4" { 4 } else { 0 }

start_challenge : Model -> Model
start_challenge = |model| {
    a = model.arcade
    # A new run never erases an unpaid hint debt and always rotates
    # the choice order (runs 0 legacy-active counts as a played run),
    # so restart/quit/retry cannot farm a free hint, fresh lives on
    # the same digit sequence, or a revealed answer.
    next_runs = if a.runs >= 1000000 {
        1000000
    } else if a.runs == 0 and a.phase != "idle" {
        2
    } else {
        a.runs + 1
    }
    fresh = { phase: "ask", round: 1, score: 0, lives: 3, streak: 0, hint_used: Bool.False, last_win: Bool.False, hint_debt: a.hint_debt, runs: next_runs }
    m1 = { ..model, arcade: fresh, outcome: "challenge" }
    debt_part = if a.hint_debt > 0 { "hint debt ${U64.to_str(a.hint_debt)} carried in | " } else { "" }
    { ..m1, stdio_reply: "CHALLENGE ${debt_part}${hud_text(m1)} | ${question_text(m1)} | ${buttons_text(m1)}" }
}

exit_challenge : Model -> Model
exit_challenge = |model|
    if model.arcade.phase == "idle" {
        line_error(model, "not_in_challenge (challenge to play)")
    } else {
        a = model.arcade
        # Leaving preserves the run count and any hint debt in the
        # idle state: quit/lab is not a debt or variant reset.
        kept_runs = if a.runs == 0 { 1 } else { a.runs }
        m1 = { ..model, arcade: { ..idle_arcade, hint_debt: a.hint_debt, runs: kept_runs }, outcome: "challenge-exit" }
        {
            ..m1,
            stdio_reply: "ARCADE_EXIT score=${U64.to_str(a.score)} round=${U64.to_str(a.round)}/8 grade=${grade_text(model)} back to feed | ${hud_text(m1)} | ${buttons_text(m1)}",
        }
    }

hint_cmd : Model -> Model
hint_cmd = |model| {
    a = model.arcade
    if a.phase != "ask" {
        line_error(model, "no_open_question (see Buttons)")
    } else if a.hint_used {
        q = question_for(eff_seed(model), a.round)
        { ..model, outcome: "challenge-hint", stdio_reply: "HINT (already paid) ${q.hint_text} | ${hud_text(model)} | ${buttons_text(model)}" }
    } else if a.hint_debt > 0 {
        # Cap: one outstanding hint debt at a time, so restart/hint
        # loops cannot stack or erase the cost.
        line_error(model, "hint_debt_outstanding settle ${U64.to_str(a.hint_debt)} with a correct answer first")
    } else {
        q = question_for(eff_seed(model), a.round)
        cost = hint_cost(a)
        # Never free: whatever the score cannot cover is owed from the
        # next correct answer's points.
        paid = if a.score >= cost { a.score - cost } else { 0 }
        owed = if a.score >= cost { 0 } else { cost - a.score }
        m1 = { ..model, arcade: { ..a, score: paid, hint_used: Bool.True, hint_debt: owed }, outcome: "challenge-hint" }
        owed_text = if owed > 0 { " | ${U64.to_str(owed)} owed from next correct" } else { "" }
        ease_text = if cost == 15 { " eased retry" } else { "" }
        { ..m1, stdio_reply: "HINT (-${U64.to_str(cost)} score${ease_text}) ${q.hint_text}${owed_text} | ${hud_text(m1)} | ${question_text(m1)} | ${buttons_text(m1)}" }
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    a = model.arcade
    if a.phase == "feedback" and a.last_win and a.round >= 8 {
        # Only reachable from a tampered state; a real round-8 win ends
        # the game in answer_pick. Never advance past the final round.
        m1 = { ..model, arcade: { ..a, phase: "won" }, outcome: "challenge-won" }
        { ..m1, stdio_reply: "WIN! GRADE ${grade_text(m1)} | ${hud_text(m1)} | challenge to replay, lab to exit | ${buttons_text(m1)}" }
    } else if a.phase == "feedback" and a.last_win {
        m1 = {
            ..model,
            arcade: { ..a, phase: "ask", round: a.round + 1, hint_used: Bool.False },
            outcome: "challenge-next",
        }
        { ..m1, stdio_reply: "NEXT harder round ${U64.to_str(m1.arcade.round)}/8 | ${hud_text(m1)} | ${question_text(m1)} | ${buttons_text(m1)}" }
    } else if a.phase == "feedback" {
        # Loss eases: retry the same round, never a harder one. Retry
        # keeps hint_used: the hint was bought once for this round, so
        # re-reading it on the retry is not charged again; a first
        # hint on the retry costs 15 instead of 30.
        m1 = { ..model, arcade: { ..a, phase: "ask" }, outcome: "challenge-next" }
        { ..m1, stdio_reply: "RETRY round ${U64.to_str(a.round)}/8 eased: same round, unpaid first hint -15 | ${hud_text(m1)} | ${question_text(m1)} | ${buttons_text(m1)}" }
    } else if a.phase == "ask" {
        line_error(model, "answer_first (answer <n> or bare 1-4)")
    } else if a.phase == "won" or a.phase == "lost" {
        line_error(model, "game_over grade=${grade_text(model)} (challenge to replay, lab to exit)")
    } else {
        line_error(model, "not_in_challenge (challenge to play)")
    }
}

answer_pick : Model, U64, Bool -> Model
answer_pick = |model, pick, from_bare| {
    a = model.arcade
    if a.phase == "idle" and from_bare {
        # Bare digits outside the arcade stay an unknown command.
        line_error(model, "unknown_command")
    } else if a.phase != "ask" {
        line_error(model, "no_open_question (see Buttons)")
    } else if pick < 1 or pick > 4 {
        line_error(model, "invalid_answer use answer <1-4> or bare 1-4")
    } else {
        q = question_for(eff_seed(model), a.round)
        if pick == q.correct {
            # Guarded/capped so a tampered round or streak can neither
            # underflow nor mint unbounded points.
            round_step = if a.round >= 1 and a.round <= 8 { a.round - 1 } else if a.round > 8 { 7 } else { 0 }
            streak_step = if a.streak > 8 { 8 } else { a.streak }
            points = 100 + round_step * 25 + streak_step * 10
            net_points = if points >= a.hint_debt { points - a.hint_debt } else { 0 }
            debt_left = if a.hint_debt > points { a.hint_debt - points } else { 0 }
            won_game = a.round >= 8
            m1 = {
                ..model,
                arcade: {
                    ..a,
                    phase: if won_game { "won" } else { "feedback" },
                    score: a.score + net_points,
                    streak: a.streak + 1,
                    last_win: Bool.True,
                    hint_debt: debt_left,
                },
                outcome: if won_game { "challenge-won" } else { "challenge-correct" },
            }
            debt_text = if a.hint_debt > 0 { " (hint debt -${U64.to_str(a.hint_debt - debt_left)})" } else { "" }
            if won_game {
                { ..m1, stdio_reply: "CORRECT +${U64.to_str(net_points)}${debt_text} ${q.why} | WIN! GRADE ${grade_text(m1)} | ${hud_text(m1)} | challenge to replay, lab to exit | ${buttons_text(m1)}" }
            } else {
                { ..m1, stdio_reply: "CORRECT +${U64.to_str(net_points)}${debt_text} ${q.why} | next for a harder round | ${hud_text(m1)} | ${buttons_text(m1)}" }
            }
        } else {
            lives_left = if a.lives >= 1 { a.lives - 1 } else { 0 }
            lost_game = lives_left == 0
            m1 = {
                ..model,
                arcade: {
                    ..a,
                    phase: if lost_game { "lost" } else { "feedback" },
                    lives: lives_left,
                    streak: 0,
                    last_win: Bool.False,
                },
                outcome: if lost_game { "challenge-lost" } else { "challenge-wrong" },
            }
            if lost_game {
                { ..m1, stdio_reply: "WRONG correct was ${U64.to_str(q.correct)}) ${q.why} | LOSE GRADE ${grade_text(m1)} | ${hud_text(m1)} | challenge to replay (choices rotate), lab to exit | ${buttons_text(m1)}" }
            } else {
                # Withhold the correct choice and explanation until the
                # round is cleared (or the game lost): revealing them
                # here would make the retry a guaranteed free clear.
                { ..m1, stdio_reply: "WRONG - life lost, streak reset, correct answer withheld | next to retry this round eased | ${hud_text(m1)} | ${buttons_text(m1)}" }
            }
        }
    }
}

arcade_nodes = |model| {
    a = model.arcade
    if a.phase == "ask" {
        [Ui.text(hud_text(model)), Ui.text(buttons_text(model)), Ui.text(question_text(model))]
    } else if a.phase == "feedback" {
        verdict = if a.last_win { "Correct - press Next for a harder round." } else { "Wrong - press Next to retry this round eased (unpaid first hint -15)." }
        [Ui.text(hud_text(model)), Ui.text(buttons_text(model)), Ui.text(verdict)]
    } else if a.phase == "won" or a.phase == "lost" {
        verdict = if a.phase == "won" { "WIN!" } else { "LOSE" }
        [Ui.text(hud_text(model)), Ui.text(buttons_text(model)), Ui.text("${verdict} GRADE ${grade_text(model)} - challenge to replay (choices rotate), lab to exit.")]
    } else {
        debt_note = if a.hint_debt > 0 { " Hint debt ${U64.to_str(a.hint_debt)} carries into the next run." } else { "" }
        [Ui.text(hud_text(model)), Ui.text(buttons_text(model)), Ui.note("Type challenge (or play) for 8 escalating upload-gate rounds; 3 lives, hint costs 30 score (15 on a retry).${debt_note}")]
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
                    Ui.image("/api/photo-feed/media/${m.id}", m.caption),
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
                Ui.section("Arcade Challenge", arcade_nodes(model)),
                Ui.section("Media Gallery", cards),
                Ui.form("add_caption", [
                    Ui.field("text", "Caption", "caption", ""),
                    Ui.button("post", "Publish"),
                ]),
                Ui.status_bar_text(
                    "photo-feed",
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
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"media\"],\"requests\":[]}"
    }

records : Model -> Str
records = |model| {
    a_j = Str.join_with(List.map(model.albums, encode_album), ",")
    m_j = Str.join_with(List.map(model.media, encode_media), ",")
    trefs_j = Str.join_with(List.map(photo_transclude_refs(model), Line.json_quote), ",")
    "{\"app_id\":\"photo-feed\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"albums\":[${a_j}],\"media\":[${m_j}],\"transclude_refs\":[${trefs_j}]}"
}

encode_album : Album -> Str
encode_album = |a| "{\"id\":${Line.json_quote(a.id)},\"title\":${Line.json_quote(a.title)}}"

encode_comment : Comment -> Str
encode_comment = |c| "{\"author\":${Line.json_quote(c.author)},\"text\":${Line.json_quote(c.text)}}"

encode_media : MediaItem -> Str
encode_media = |m| {
    cmts = Str.join_with(List.map(m.comments, encode_comment), ",")
    mv = if m.mime_valid { "true" } else { "false" }
    "{\"id\":${Line.json_quote(m.id)},\"uri\":${Line.json_quote(photo_uri(m.id))},\"album\":${Line.json_quote(m.album)},\"blake3\":${Line.json_quote(m.blake3)},\"mime\":${Line.json_quote(m.mime)},\"mime_valid\":${mv},\"size\":${U64.to_str(m.size)},\"caption\":${Line.json_quote(m.caption)},\"likes\":${U64.to_str(m.likes)},\"comments\":[${cmts}]}"
}

snapshot : Model -> Str
snapshot = |model| {
    mode_field = if model.local_only { ",\"local_only\":true" } else { "" }
    a_j = Str.join_with(List.map(model.albums, encode_album), ",")
    m_j = Str.join_with(List.map(model.media, encode_media), ",")
    arc = model.arcade
    arcade_part = if arc.phase == "idle" and arc.hint_debt == 0 and arc.runs == 0 {
        ""
    } else {
        ",\"arcade\":${Line.json_quote(encode_arcade(arc))}"
    }
    seed_part = if model.seed == 0 { "" } else { ",\"seed\":${U64.to_str(model.seed)}" }
    "{\"v\":\"IG1\"${mode_field},\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"albums\":[${a_j}],\"media\":[${m_j}]${arcade_part}${seed_part}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "IG1" {
            init(0)
        } else {
            albums = List.map(RocJson.get_array_or(doc, "albums", []), |i| { id: RocJson.get_string_or(i, "id", ""), title: RocJson.get_string_or(i, "title", "") })
            media = List.map(RocJson.get_array_or(doc, "media", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                album: RocJson.get_string_or(i, "album", ""),
                blake3: RocJson.get_string_or(i, "blake3", ""),
                mime: RocJson.get_string_or(i, "mime", ""),
                mime_valid: RocJson.get_bool_or(i, "mime_valid", Bool.False),
                size: RocJson.get_number_u64_or(i, "size", 0),
                caption: RocJson.get_string_or(i, "caption", ""),
                likes: RocJson.get_number_u64_or(i, "likes", 0),
                comments: List.map(RocJson.get_array_or(i, "comments", []), |c| { author: RocJson.get_string_or(c, "author", ""), text: RocJson.get_string_or(c, "text", "") }),
            })
            restored_model = {
                albums: albums,
                media: media,
                local_only: RocJson.get_bool_or(doc, "local_only", Bool.False),
                refused_caps: [],
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "",
                arcade: parse_arcade(RocJson.get_string_or(doc, "arcade", "")),
                # Legacy IG1 snapshots have no seed and restore to the
                # canonical seed-0 choice order they were played in.
                seed: RocJson.get_number_u64_or(doc, "seed", 0),
            }
            { ..restored_model, stdio_reply: "READY photo-feed | ${hud_text(restored_model)} | ${buttons_text(restored_model)}" }
        }
}

# Arcade snapshot codec: one additive IG1 string field
# "phase_code:round:score:lives:streak:hint_used:last_win:hint_debt:runs".
# Legacy IG1 snapshots have no such field (restore idle, seed 0), the
# 7-field form has no hint_debt, and the 8-field form has no runs
# (both restore with zero for the missing tail). The field is omitted
# entirely at the idle/no-debt/no-runs default, and `seed` is omitted
# at 0, so default and legacy encodes stay byte-identical.
# Structurally impossible states (round outside 1-8, lives above 3,
# score/streak outside the reachable range for the rounds cleared,
# won before round 8, debt without a hint, a full streak with lives
# already lost, extra fields, ...) are tampered or corrupt and
# restore to idle instead of crashing or minting points; the feed
# around them is preserved by restore. An idle state may carry only
# a hint debt and a run count, so quitting cannot launder either.
encode_arcade : Arcade -> Str
encode_arcade = |a| {
    code = if a.phase == "ask" { 1 } else if a.phase == "feedback" { 2 } else if a.phase == "won" { 3 } else if a.phase == "lost" { 4 } else { 0 }
    hint_flag = if a.hint_used { 1 } else { 0 }
    win_flag = if a.last_win { 1 } else { 0 }
    "${U64.to_str(code)}:${U64.to_str(a.round)}:${U64.to_str(a.score)}:${U64.to_str(a.lives)}:${U64.to_str(a.streak)}:${U64.to_str(hint_flag)}:${U64.to_str(win_flag)}:${U64.to_str(a.hint_debt)}:${U64.to_str(a.runs)}"
}

parse_arcade : Str -> Arcade
parse_arcade = |text| {
    nums = parse_nums(Str.to_utf8(text), 0, 0, [])
    field_count = List.len(nums)
    if text == "" or field_count < 7 or field_count > 9 {
        idle_arcade
    } else {
        code = List.get(nums, 0) ?? 0
        round = List.get(nums, 1) ?? 0
        score = List.get(nums, 2) ?? 0
        lives = List.get(nums, 3) ?? 3
        streak = List.get(nums, 4) ?? 0
        hint_flag = List.get(nums, 5) ?? 0
        win_flag = List.get(nums, 6) ?? 0
        hint_debt = List.get(nums, 7) ?? 0
        runs = List.get(nums, 8) ?? 0
        # Rounds actually cleared in this state; score and streak can
        # never exceed a perfect run through those rounds, a wrong or
        # lost state has streak 0, and hint debt is settled by the
        # correct answer that reaches feedback-win/won.
        cleared = if code == 3 { 8 } else if code == 2 and win_flag == 1 { round } else if round >= 1 { round - 1 } else { 0 }
        idle_shape = code == 0 and round == 0 and score == 0 and lives == 3
            and streak == 0 and hint_flag == 0 and win_flag == 0
            and hint_debt <= 30 and hint_debt % 5 == 0 and runs <= 1000000
            and (hint_debt == 0 or runs >= 1)
        active_valid = code >= 1 and code <= 4
            and round >= 1 and round <= 8
            and score <= max_cumulative(cleared) and score >= min_cumulative(cleared)
            and score % 5 == 0 and hint_debt <= 30 and hint_debt % 5 == 0
            and hint_flag <= 1 and win_flag <= 1 and runs <= 1000000
            and (if code == 4 or (code == 2 and win_flag == 0) { streak == 0 } else { streak <= cleared })
            and (if code == 3 or (code == 2 and win_flag == 1) { streak >= 1 and hint_debt == 0 } else { Bool.True })
            and (if hint_debt > 0 { score == 0 and (hint_flag == 1 or round == 1) } else { Bool.True })
            and (if streak == cleared and cleared > 0 and code != 4 and !(code == 2 and win_flag == 0) { lives == 3 } else { Bool.True })
            and (if code == 4 { lives == 0 and win_flag == 0 } else { lives >= 1 and lives <= 3 })
            and (if code == 3 { round == 8 and win_flag == 1 } else { Bool.True })
            and (if code == 2 and round == 8 { win_flag == 0 } else { Bool.True })
            and (if code == 1 and round == 1 { win_flag == 0 } else { Bool.True })
            and (if code == 1 and round > 1 and win_flag == 0 { lives <= 2 } else { Bool.True })
        if idle_shape {
            { ..idle_arcade, hint_debt: hint_debt, runs: runs }
        } else if !active_valid {
            idle_arcade
        } else {
            {
                phase: if code == 1 { "ask" } else if code == 2 { "feedback" } else if code == 3 { "won" } else { "lost" },
                round: round,
                score: score,
                lives: lives,
                streak: streak,
                hint_used: hint_flag == 1,
                last_win: win_flag == 1,
                hint_debt: hint_debt,
                runs: runs,
            }
        }
    }
}

# Perfect-run score through k cleared rounds (k <= 8, so 1780 max):
# base points 100k + 25 per round step, streak bonus 10 per step.
max_cumulative : U64 -> U64
max_cumulative = |k|
    if k == 0 { 0 } else { 100 * k + 35 * ((k * (k - 1)) / 2) }

# Conservative reachable floor through k cleared rounds: base points
# minus a hint every round, a carried-in debt, and a current hint.
# Blocks forged wins/feedback with a near-zero score without ever
# rejecting a state real play can reach.
min_cumulative : U64 -> U64
min_cumulative = |k|
    if k == 0 {
        0
    } else {
        base_points = 100 * k + 25 * ((k * (k - 1)) / 2)
        deductions = 30 * k + 60
        if base_points > deductions { base_points - deductions } else { 0 }
    }

parse_nums : List(U8), U64, U64, List(U64) -> List(U64)
parse_nums = |bytes, idx, cur, acc|
    if idx >= List.len(bytes) {
        List.append(acc, cur)
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 58 {
            parse_nums(bytes, idx + 1, 0, List.append(acc, cur))
        } else if b >= 48 and b <= 57 {
            # Cap accumulation so a huge digit run cannot overflow U64;
            # any capped value then fails parse_arcade validation.
            next_cur = if cur > 100000 { cur } else { cur * 10 + digit_value(b) }
            parse_nums(bytes, idx + 1, next_cur, acc)
        } else {
            # Non-digit garbage poisons the field past every valid range.
            parse_nums(bytes, idx + 1, 9999999, acc)
        }
    }

digit_value : U8 -> U64
digit_value = |b|
    if b == 49 { 1 } else if b == 50 { 2 } else if b == 51 { 3 } else if b == 52 { 4 } else if b == 53 { 5 } else if b == 54 { 6 } else if b == 55 { 7 } else if b == 56 { 8 } else if b == 57 { 9 } else { 0 }

# --- Shared helpers --------------------------------------------------------

lower_ascii : Str -> Str
lower_ascii = |s|
    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "caption Sunset over Tokyo 東京")
    m2 = stdio_update(m1, "list")
    Str.contains(stdio_view(m1), "CAPTION_OK count=1 text=Sunset over Tokyo 東京")
    and Str.contains(stdio_view(m1), "Buttons: [Challenge] [List] [Help] [Quit]")
    and Str.contains(stdio_view(m2), "MEDIA_LIST count=1")
    and Str.contains(stdio_view(m2), "GOAL: clear 8")
}

expect {
    m_bad_mime = update(init(1), 1, "{\"kind\":\"upload\",\"id\":\"bad\",\"mime\":\"text/html\",\"size\":100}")
    m_big = update(init(1), 1, "{\"kind\":\"upload\",\"id\":\"big\",\"mime\":\"image/png\",\"size\":268435457}")
    m_ok = update(init(1), 1, "{\"kind\":\"upload\",\"id\":\"p1\",\"mime\":\"image/png\",\"blake3\":\"abcd1234\",\"size\":512,\"caption\":\"ok\"}")
    m_liked = update(m_ok, 1, "{\"kind\":\"like\",\"id\":\"p1\"}")
    m_bad_mime.outcome == "refused-mime"
    and m_big.outcome == "refused-oversize"
    and m_ok.outcome == "uploaded"
    and Str.contains(view(m_ok), "/api/photo-feed/media/p1")
    and m_liked.outcome == "liked"
}

expect {
    m1 = stdio_update(stdio_init(0), "caption Beach")
    restored = restore(snapshot(m1))
    List.len(restored.media) == 1 and restore("bad").events == 0
    and Str.contains(view(restored), "Beach")
    and !(Str.contains(view(restored), "/api/photo-feed/media/"))
}

expect {
    # Win playthrough: answers 2,3,1,4,3,2,1,4, next between rounds.
    w0 = stdio_update(stdio_init(0), "play")
    w1 = stdio_update(w0, "answer 2")
    w2 = stdio_update(w1, "next")
    w3 = stdio_update(w2, "3")
    w4 = stdio_update(w3, "next")
    w5 = stdio_update(w4, "answer 1")
    w6 = stdio_update(w5, "next")
    w7 = stdio_update(w6, "4")
    w8 = stdio_update(w7, "next")
    w9 = stdio_update(w8, "answer 3")
    w10 = stdio_update(w9, "next")
    w11 = stdio_update(w10, "2")
    w12 = stdio_update(w11, "next")
    w13 = stdio_update(w12, "answer 1")
    w14 = stdio_update(w13, "next")
    w15 = stdio_update(w14, "4")
    Str.contains(stdio_view(w0), "GOAL: clear 8")
    and Str.contains(stdio_view(w0), "Buttons: [1] [2] [3] [4] [Hint] [Lab] [Help]")
    and !(Str.contains(stdio_view(w0), "[Next]"))
    and !(Str.contains(stdio_view(w0), "[Challenge]"))
    and Str.contains(view(w0), "SCORE 0")
    and Str.contains(view(w0), "ROUND 1/8")
    and Str.contains(view(w0), "DANGER: none")
    and Str.contains(view(w0), "GRADE -")
    and Str.contains(view(w0), "Buttons: [1] [2] [3] [4] [Hint] [Lab] [Help]")
    and w15.arcade.phase == "won"
    and w15.arcade.score == 1780
    and w15.arcade.lives == 3
    and w15.arcade.streak == 8
    and Str.contains(stdio_view(w15), "WIN! GRADE S")
    and Str.contains(stdio_view(w15), "Buttons: [Challenge] [Lab] [Help]")
    and Str.contains(view(w15), "SCORE 1780")
    and Str.contains(view(w15), "GRADE S")
}

expect {
    # Lose playthrough: wrong on round 1 three times, retrying via next.
    l0 = stdio_update(stdio_init(0), "challenge")
    l1 = stdio_update(l0, "answer 1")
    l2 = stdio_update(l1, "next")
    l3 = stdio_update(l2, "1")
    l4 = stdio_update(l3, "next")
    l5 = stdio_update(l4, "answer 1")
    l6 = stdio_update(l5, "next")
    l7 = stdio_update(l6, "quit")
    l8 = stdio_update(l7, "quit")
    l1.arcade.lives == 2 and l1.arcade.phase == "feedback"
    and !(Str.contains(stdio_view(l1), "correct was"))
    and l2.arcade.round == 1 and l2.arcade.phase == "ask"
    and l3.arcade.lives == 1
    and Str.contains(stdio_view(l3), "DANGER: last life!")
    and Str.contains(view(l3), "DANGER: last life!")
    and l5.arcade.phase == "lost" and l5.arcade.lives == 0
    and Str.contains(stdio_view(l5), "LOSE GRADE F")
    and Str.contains(stdio_view(l5), "correct was 2")
    and Str.contains(stdio_view(l1), "Buttons: [Next] [Lab] [Help]")
    and Str.contains(stdio_view(l5), "Buttons: [Challenge] [Lab] [Help]")
    and Str.contains(stdio_view(l5), "DANGER: out of lives")
    and Str.contains(stdio_view(l6), "ERROR: game_over") and l6.events == l5.events
    and l7.arcade.phase == "idle" and l7.arcade.runs == 1
    and Str.contains(stdio_view(l7), "ARCADE_EXIT")
    and Str.contains(stdio_view(l8), "BYE")
    and Str.contains(stdio_view(l8), "Buttons: [Challenge] [List] [Help] [Quit]")
}

expect {
    # Hint costs 30 once per attempt; next is refused before answering,
    # advances harder after a win; lab exits and the feed still works.
    h0 = stdio_update(stdio_init(0), "challenge")
    h1 = stdio_update(h0, "next")
    h2 = stdio_update(h1, "answer 2")
    h3 = stdio_update(h2, "next")
    h4 = stdio_update(h3, "hint")
    h5 = stdio_update(h4, "hint")
    h6 = stdio_update(h5, "3")
    h7 = stdio_update(h6, "next")
    h8 = stdio_update(h7, "lab")
    h9 = stdio_update(h8, "caption Back to feed")
    Str.contains(stdio_view(h1), "ERROR: answer_first") and h1.arcade.round == 1
    and h1.events == h0.events and h1.outcome == h0.outcome
    and h2.arcade.score == 100
    and h3.arcade.round == 2 and Str.contains(stdio_view(h3), "harder round 2/8")
    and h4.arcade.score == 70 and Str.contains(stdio_view(h4), "HINT (-30 score)")
    and h5.arcade.score == 70
    and h6.arcade.score == 205
    and h7.arcade.round == 3
    and h8.arcade.phase == "idle" and h8.arcade.runs == 1 and h8.arcade.hint_debt == 0
    and Str.contains(stdio_view(h9), "CAPTION_OK count=1")
    and Str.contains(stdio_view(h9), "Buttons: [Challenge] [List] [Help] [Quit]")
}

expect {
    # Snapshot round-trip mid-challenge, legacy IG1 without the additive
    # arcade field, and records unchanged (no arcade key) when idle.
    s0 = stdio_update(stdio_init(0), "caption Beach")
    s1 = stdio_update(s0, "challenge")
    s2 = stdio_update(s1, "answer 2")
    s3 = stdio_update(s2, "next")
    s4 = stdio_update(s3, "hint")
    restored = restore(snapshot(s4))
    legacy = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"caption-ok\",\"albums\":[{\"id\":\"default\",\"title\":\"Camera Roll\"}],\"media\":[]}")
    restored.arcade.phase == "ask"
    and restored.arcade.round == 2
    and restored.arcade.score == 70
    and restored.arcade.lives == 3
    and restored.arcade.streak == 1
    and restored.arcade.hint_used
    and List.len(restored.media) == 1
    and Str.contains(snapshot(s4), "\"arcade\":\"1:2:70:3:1:1:1:0:1\"")
    and !(Str.contains(snapshot(s4), "\"seed\""))
    and legacy.events == 5 and legacy.arcade.phase == "idle"
    and !(Str.contains(records(s0), "arcade"))
}

expect {
    # Idle preservation: bare digits stay unknown, help/HUD/buttons show.
    i0 = stdio_init(0)
    i1 = stdio_update(i0, "2")
    i2 = stdio_update(i0, "help")
    Str.contains(stdio_view(i1), "ERROR: unknown_command")
    and i1.events == 0 and i1.outcome == "init" and i1.arcade.phase == "idle"
    and Str.contains(stdio_view(i2), "challenge")
    and Str.contains(stdio_view(i2), "Buttons: [Challenge] [List] [Help] [Quit]")
    and Str.contains(view(i0), "GOAL: clear 8")
    and Str.contains(view(i0), "SCORE 0")
    and Str.contains(view(i0), "DANGER: none")
    and Str.contains(view(i0), "GRADE -")
    and Str.contains(view(i0), "Buttons: [Challenge] [List] [Help] [Quit]")
}

expect {
    # Regression: a hint at score 0 is owed, not free; a wrong answer
    # withholds the correct choice; the retry re-reads the paid hint
    # without a second charge; the debt settles on the correct answer.
    d0 = stdio_update(stdio_init(0), "challenge")
    d1 = stdio_update(d0, "hint")
    d2 = stdio_update(d1, "answer 1")
    d3 = stdio_update(d2, "next")
    d4 = stdio_update(d3, "hint")
    d5 = stdio_update(d4, "answer 2")
    d1.arcade.score == 0 and d1.arcade.hint_debt == 30
    and Str.contains(stdio_view(d1), "30 owed from next correct")
    and Str.contains(snapshot(d1), "\"arcade\":\"1:1:0:3:0:1:0:30:1\"")
    and restore(snapshot(d1)).arcade.hint_debt == 30
    and d2.arcade.lives == 2 and d2.arcade.phase == "feedback"
    and !(Str.contains(stdio_view(d2), "correct was"))
    and !(Str.contains(stdio_view(d2), "image/png is allowed"))
    and d3.arcade.phase == "ask" and d3.arcade.round == 1 and d3.arcade.hint_used
    and d4.arcade.score == 0 and d4.arcade.hint_debt == 30
    and Str.contains(stdio_view(d4), "already paid")
    and d5.arcade.score == 70 and d5.arcade.hint_debt == 0 and d5.arcade.streak == 1
    and Str.contains(stdio_view(d5), "hint debt -30")
    and Str.contains(stdio_view(d5), "image/png is allowed")
}

expect {
    # Regression: the seed rotates choice order (seed 1 round 1 puts
    # image/png at 3, so the canonical digit 2 is wrong), seed 0 keeps
    # the canonical order, and the seed survives a snapshot round-trip
    # so the restored question has the same correct digit.
    s0 = stdio_update(stdio_init(1), "challenge")
    s_wrong = stdio_update(s0, "answer 2")
    s1 = stdio_update(s0, "answer 3")
    restored = restore(snapshot(s0))
    s_restored = stdio_update(restored, "answer 3")
    c0 = stdio_update(stdio_init(0), "challenge")
    Str.contains(stdio_view(s0), "1) image/svg+xml")
    and Str.contains(stdio_view(c0), "1) text/html")
    and s_wrong.arcade.lives == 2 and s_wrong.arcade.phase == "feedback"
    and s1.arcade.score == 100 and s1.arcade.phase == "feedback"
    and restored.seed == 1 and restored.arcade.phase == "ask"
    and Str.contains(snapshot(s0), "\"seed\":1")
    and s_restored.arcade.score == 100
}

expect {
    # Regression: every declared button label parses verbatim in its
    # state, commands are case-insensitive without mangling caption
    # text, out-of-range bare digits in the arcade are invalid_answer
    # (not unknown), and restart starts a rotated run (round-1 answer
    # moves 2 -> 4) while preserving the feed.
    b0 = stdio_update(stdio_init(0), "Challenge")
    b1 = stdio_update(b0, "5")
    b2 = stdio_update(b1, "HINT")
    b3 = stdio_update(b2, "Answer 2")
    b4 = stdio_update(b3, "Next")
    b5 = stdio_update(b4, "Caption Keep Me")
    b6 = stdio_update(b5, "restart")
    b7 = stdio_update(b6, "9")
    b8 = stdio_update(b7, "4")
    b9 = stdio_update(b8, "Help")
    b0.arcade.phase == "ask" and b0.arcade.round == 1
    and Str.contains(view(b0), "Buttons: [1] [2] [3] [4] [Hint] [Lab] [Help]")
    and Str.contains(stdio_view(b1), "ERROR: invalid_answer") and b1.events == b0.events
    and b1.arcade.phase == "ask" and b1.arcade.lives == 3 and b1.arcade.score == 0
    and b2.arcade.hint_debt == 30
    and b3.arcade.score == 70
    and b4.arcade.round == 2 and b4.arcade.phase == "ask"
    and Str.contains(stdio_view(b5), "text=Keep Me")
    and List.len(b5.media) == 1 and b5.arcade.round == 2
    and b6.arcade.round == 1 and b6.arcade.score == 0 and b6.arcade.lives == 3
    and b6.arcade.runs == 2 and List.len(b6.media) == 1
    and Str.contains(stdio_view(b7), "ERROR: invalid_answer") and b7.arcade.lives == 3
    and b8.arcade.score == 100 and b8.arcade.phase == "feedback"
    and Str.contains(stdio_view(b9), "SCORE 100")
    and Str.contains(stdio_view(b9), "Buttons: [Next] [Lab] [Help]")
}

expect {
    # Regression: tampered arcade snapshots restore to idle (feed and
    # events preserved) instead of underflowing, overflowing, or
    # minting points; the legacy 7-field codec still restores; win
    # grade bands are reachable across the real score range.
    t_round0 = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"1:0:0:3:0:0:0:0\"}")
    t_huge = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"1:999:999999:999:999:0:0:0\"}")
    t_digits = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"1:99999999999999999999999999:0:3:0:0:0:0\"}")
    t_garbage = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"1:x:0:3:0:0:0:0\"}")
    t_won_early = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"3:3:500:3:3:0:1:0\"}")
    t_score = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"1:1:1780:3:0:0:0:0\"}")
    legacy7 = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"1:2:70:3:1:1:1\"}")
    legacy7_answered = stdio_update(legacy7, "answer 3")
    grade_s = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"3:8:1750:3:8:0:1:0\"}")
    grade_a = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"3:8:1600:3:8:0:1:0\"}")
    grade_b = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"3:8:1500:3:8:0:1:0\"}")
    grade_c = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"3:8:1400:3:8:0:1:0\"}")
    t_round0.arcade.phase == "idle" and t_round0.events == 5
    and t_huge.arcade.phase == "idle" and t_huge.arcade.score == 0
    and t_digits.arcade.phase == "idle"
    and t_garbage.arcade.phase == "idle"
    and t_won_early.arcade.phase == "idle"
    and t_score.arcade.phase == "idle"
    and legacy7.arcade.phase == "ask" and legacy7.arcade.round == 2
    and legacy7.arcade.score == 70 and legacy7.arcade.hint_debt == 0
    and legacy7.seed == 0
    and legacy7_answered.arcade.score == 205
    and Str.contains(view(grade_s), "GRADE S")
    and Str.contains(view(grade_a), "GRADE A")
    and Str.contains(view(grade_b), "GRADE B")
    and Str.contains(view(grade_c), "GRADE C")
}

expect {
    # Regression: junk/invalid input is a loud ERROR with zero state
    # change, events (steps) counter, outcome, arcade, and feed
    # included; stray arguments never silently run a command.
    j0 = stdio_update(stdio_init(0), "challenge")
    j1 = stdio_update(j0, "hint")
    j_junk = stdio_update(j1, "frobnicate")
    j_args = stdio_update(j1, "hint please")
    j_answer = stdio_update(j1, "answer 2 3")
    j_next = stdio_update(j1, "next")
    j_empty = stdio_update(j1, "")
    j_digit = stdio_update(j1, "2 foo")
    j_caption = stdio_update(j1, "caption")
    j_like = stdio_update(j1, "like nope")
    j_comment = stdio_update(j1, "comment nope hi")
    j_json = update(j1, 1, "{\"kind\":\"bogus\"}")
    j1.events == 2 and j1.arcade.hint_debt == 30
    and Str.contains(stdio_view(j_junk), "ERROR: unknown_command")
    and Str.contains(stdio_view(j_args), "ERROR: unexpected_args")
    and Str.contains(stdio_view(j_answer), "ERROR: unexpected_args")
    and Str.contains(stdio_view(j_next), "ERROR: answer_first")
    and Str.contains(stdio_view(j_empty), "ERROR: empty_command")
    and Str.contains(stdio_view(j_digit), "ERROR: unexpected_args")
    and Str.contains(stdio_view(j_caption), "ERROR: missing_caption")
    and Str.contains(stdio_view(j_like), "ERROR: not_found")
    and Str.contains(stdio_view(j_comment), "ERROR: not_found")
    and Str.contains(stdio_view(j_json), "ERROR: unknown_kind")
    and j_junk.events == 2 and j_args.events == 2 and j_answer.events == 2
    and j_next.events == 2 and j_empty.events == 2 and j_digit.events == 2
    and j_caption.events == 2 and j_like.events == 2 and j_comment.events == 2
    and j_json.arcade.hint_debt == 30
    and j_junk.outcome == j1.outcome and j_next.outcome == j1.outcome
    and j_junk.arcade.hint_debt == 30 and j_junk.arcade.lives == 3
    and j_junk.arcade.phase == "ask" and List.len(j_junk.media) == 0
    and Str.contains(stdio_view(j_junk), "Buttons: [1] [2] [3] [4] [Hint] [Lab] [Help]")
}

expect {
    # Regression: hint debt survives restart and quit/lab (and a
    # snapshot of the idle state), blocks another hint until settled,
    # and each new run rotates the choices so the old digit fails.
    r0 = stdio_update(stdio_init(0), "challenge")
    r1 = stdio_update(r0, "hint")
    r2 = stdio_update(r1, "restart")
    r_hint = stdio_update(r2, "hint")
    r2.arcade.round == 1 and r2.arcade.score == 0 and r2.arcade.lives == 3
    and r2.arcade.hint_debt == 30 and r2.arcade.runs == 2
    and Str.contains(stdio_view(r2), "hint debt 30 carried in")
    and Str.contains(stdio_view(r2), "Buttons: [1] [2] [3] [4] [Lab] [Help]")
    and !(Str.contains(stdio_view(r2), "[Hint]"))
    and Str.contains(stdio_view(r_hint), "ERROR: hint_debt_outstanding")
    and r_hint.events == r2.events and r_hint.arcade.hint_debt == 30
}
expect {
    r0 = stdio_update(stdio_init(0), "challenge")
    r1 = stdio_update(r0, "hint")
    r2 = stdio_update(r1, "restart")
    r_old = stdio_update(r2, "2")
    r3 = stdio_update(r2, "4")
    q1 = stdio_update(r1, "lab")
    q_restored = restore(snapshot(q1))
    q2 = stdio_update(q_restored, "challenge")
    q3 = stdio_update(q2, "4")
    r_old.arcade.lives == 2 and r_old.arcade.phase == "feedback"
    and r3.arcade.score == 70 and r3.arcade.hint_debt == 0
    and q1.arcade.phase == "idle" and q1.arcade.hint_debt == 30 and q1.arcade.runs == 1
    and Str.contains(snapshot(q1), "\"arcade\":\"0:0:0:3:0:0:0:30:1\"")
    and q_restored.arcade.hint_debt == 30 and q_restored.arcade.runs == 1
    and q2.arcade.hint_debt == 30 and q2.arcade.runs == 2
    and q3.arcade.score == 70 and q3.arcade.hint_debt == 0
}

expect {
    # Regression: loss eases (same round, first retry hint -15, win
    # escalates via next), and a button-only loss reveals the answer
    # without making it replayable in the next rotated run.
    e0 = stdio_update(stdio_init(0), "challenge")
    e1 = stdio_update(e0, "answer 1")
    e2 = stdio_update(e1, "next")
    e3 = stdio_update(e2, "hint")
    e4 = stdio_update(e3, "answer 2")
    g0 = stdio_update(stdio_init(0), "Challenge")
    g1 = stdio_update(g0, "1")
    g2 = stdio_update(g1, "Next")
    g3 = stdio_update(g2, "1")
    g4 = stdio_update(g3, "Next")
    g5 = stdio_update(g4, "1")
    g6 = stdio_update(g5, "Challenge")
    g7 = stdio_update(g6, "2")
    e1.arcade.phase == "feedback" and e1.arcade.lives == 2
    and Str.contains(stdio_view(e2), "RETRY round 1/8 eased")
    and e2.arcade.round == 1 and e2.arcade.phase == "ask"
    and Str.contains(stdio_view(e3), "HINT (-15 score eased retry)")
    and e3.arcade.hint_debt == 15
    and e4.arcade.score == 85 and e4.arcade.hint_debt == 0
    and g5.arcade.phase == "lost" and Str.contains(stdio_view(g5), "LOSE GRADE F")
    and Str.contains(stdio_view(g5), "correct was 2")
    and Str.contains(stdio_view(g5), "Buttons: [Challenge] [Lab] [Help]")
    and g6.arcade.phase == "ask" and g6.arcade.runs == 2
    and g7.arcade.lives == 2 and g7.arcade.phase == "feedback"
}

expect {
    # Regression: default/legacy IG1 encodes are byte-identical, and
    # forged arcade states outside the reachable bounds (extra field,
    # zero-score win, idle debt with no run, non-multiple-of-5 score,
    # full streak with a life already lost) restore to idle; a real
    # idle debt+run state and a D-grade loss restore as themselves.
    legacy_text = "{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"caption-ok\",\"albums\":[{\"id\":\"default\",\"title\":\"Camera Roll\"}],\"media\":[]}"
    f_extra = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"1:1:0:3:0:0:0:0:1:0\"}")
    f_won0 = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"3:8:0:3:8:0:1:0:1\"}")
    f_idle_debt = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"0:0:0:3:0:0:0:30:0\"}")
    f_score_mod = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"2:1:103:3:1:0:1:0:1\"}")
    f_streak_lives = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"3:8:1750:2:8:0:1:0:1\"}")
    kept = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"0:0:0:3:0:0:0:30:2\"}")
    kept_run = stdio_update(kept, "challenge")
    grade_d = restore("{\"v\":\"IG1\",\"events\":5,\"lp\":0,\"pl\":\"\",\"outcome\":\"x\",\"albums\":[],\"media\":[],\"arcade\":\"4:6:600:0:0:0:0:0:1\"}")
    snapshot(init(0)) == "{\"v\":\"IG1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"outcome\":\"init\",\"albums\":[{\"id\":\"default\",\"title\":\"Camera Roll\"}],\"media\":[]}"
    and snapshot(restore(legacy_text)) == legacy_text
    and f_extra.arcade.phase == "idle" and f_extra.events == 5
    and f_won0.arcade.phase == "idle"
    and f_idle_debt.arcade.phase == "idle" and f_idle_debt.arcade.hint_debt == 0
    and f_score_mod.arcade.phase == "idle"
    and f_streak_lives.arcade.phase == "idle"
    and kept.arcade.phase == "idle" and kept.arcade.hint_debt == 30 and kept.arcade.runs == 2
    and kept_run.arcade.hint_debt == 30 and kept_run.arcade.runs == 3
    and Str.contains(stdio_view(kept_run), "Buttons: [1] [2] [3] [4] [Lab] [Help]")
    and grade_d.arcade.phase == "lost"
    and Str.contains(view(grade_d), "GRADE D")
    and Str.contains(view(grade_d), "DANGER: out of lives")
}

# The reserved launch uses the normal seed-zero rules without live inputs.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "album Travel")
    saved = snapshot(played)
    loaded = restore(saved)
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"media\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and wants(played) == wants(local_start)
    and wants(loaded) == wants(local_start)
    and snapshot(loaded) == saved
    and records(loaded) == records(played)
    and List.len(loaded.albums) == 2
}

# --- Shared SocialApi, Primitives & Transclude integration ------------------

photo_uri : Str -> Str
photo_uri = |id| SocialApi.ref_uri(SocialApi.Surface.PhotoFeed, "photo", id)

extract_caption_refs : Str -> List(Str)
extract_caption_refs = |text| Primitives.extract_refs(text)

photo_transclude_refs : Model -> List(Str)
photo_transclude_refs = |model|
    List.fold(model.media, [], |acc, item| {
        match Transclude.parse_directives(item.caption) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect {
    u = photo_uri("img-1")
    rec0 = records(stdio_init(0))
    u == "id.photo-feed/v1:photo:img-1"
        and Primitives.canonicalize_uri("id.instagram/v1:photo:img-1") == u
        and extract_caption_refs("Shot [[note:album]]") == ["note:album"]
        and Str.contains(rec0, "\"transclude_refs\":")
}

# Oracle (R4.10): OptionalCap runtime refusal suppresses refused media subscription in wants without crashing.
expect {
    m0 = init(1)
    m1 = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"media\",\"ok\":false,\"error\":\"cap_denied\"}")
    Str.contains(wants(m0), "\"media\"")
        and wants(m1) == "{}"
        and view(m1) != ""
}
