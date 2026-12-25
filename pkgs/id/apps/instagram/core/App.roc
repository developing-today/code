import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands

## Instagram / Photo & Media Feed.
##
## Features:
## - Albums and BLAKE3 content-addressed media hash references (`MediaRef`).
## - Strict MIME allowlist (`image/png`, `image/jpeg`, `image/gif`, `image/webp`)
##   and 256 MiB max payload size check (rejecting spoofed HTML/scripts & oversize).
## - Captions, likes, and comments with UTF-8 preservation.
## - Arcade challenge mode: seed-rotated escalating upload-gate rounds
##   (MIME allowlist, 256 MiB cap, likes/comments counting), 3 lives,
##   streak scoring, hints at a score cost (owed from the next correct
##   answer when the score cannot cover it, so a hint is never free),
##   win/lose grades. A wrong answer withholds the correct choice until
##   the round is cleared or the game is lost, so retrying is a real guess.
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI
##   (`caption`, `album`, `like`, `comment`, `list`, `help`, `quit`, plus
##   arcade `challenge`/`play`/`restart`, `answer <n>` or bare `1`-`4`,
##   `hint`, `next`, and `quit`/`lab` to leave the arcade; commands are
##   case-insensitive).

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
}

buttons_text : Str
buttons_text = "Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]"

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
    albums: [{ id: "default", title: "Camera Roll" }],
    media: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY instagram media=0",
    arcade: idle_arcade,
    seed: seed,
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "upload" or kind == "media" {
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
        add_caption_item(model, RocJson.get_string_or(doc, "text", ""))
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
    # Commands are case-insensitive (button labels arrive capitalised);
    # cmd.raw is untouched so caption/album/comment text keeps its case.
    match lower_ascii(cmd.command) {
        "" => model
        "quit" =>
            if model.arcade.phase == "idle" {
                { ..model, outcome: "quit", stdio_reply: "BYE" }
            } else {
                exit_challenge(model)
            }
        "lab" => exit_challenge(model)
        "challenge" => start_challenge(model)
        "play" => start_challenge(model)
        "restart" => start_challenge(model)
        "answer" => answer_pick(model, parse_pick(Line.arg(cmd, 0) ?? ""), Bool.False)
        "1" => answer_pick(model, 1, Bool.True)
        "2" => answer_pick(model, 2, Bool.True)
        "3" => answer_pick(model, 3, Bool.True)
        "4" => answer_pick(model, 4, Bool.True)
        "0" => answer_pick(model, 0, Bool.True)
        "5" => answer_pick(model, 0, Bool.True)
        "6" => answer_pick(model, 0, Bool.True)
        "7" => answer_pick(model, 0, Bool.True)
        "8" => answer_pick(model, 0, Bool.True)
        "9" => answer_pick(model, 0, Bool.True)
        "hint" => hint_cmd(model)
        "next" => next_cmd(model)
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
            sp = RocText.split_first_word(rest)
            m1 = comment_media(model, sp.first, "guest", sp.rest)
            { ..m1, stdio_reply: "COMMENT_OK ${sp.first} outcome=${m1.outcome}" }
        }
        "list" => {
            { ..model, outcome: "listed", stdio_reply: "MEDIA_LIST count=${U64.to_str(List.len(model.media))}" }
        }
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: caption <text> | album <title> | like <id> | comment <id> <text> | list | challenge (or play/restart) | answer <1-4> or bare 1-4 | hint (-30 score, owed if score is short) | next | quit/lab exits arcade, quit when idle exits | help | ${hud_text(model)} | ${buttons_text}",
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

# --- Arcade challenge mode -------------------------------------------------
# 8-round escalation over the upload gate and feed counters. The seed
# rotates each round's choice order (seed 0 keeps the canonical order),
# so a memorised digit sequence does not replay across seeds.
# Correct: 100 + 25*(round-1) + 10*streak-before-this-answer points.
# Wrong: lose a life and the streak; `next` retries the same round, and
# the correct choice is withheld until the round is cleared or lost.
# Hint: -30 score once per round; any part the score cannot cover is
# owed from the next correct answer, so a hint is never free.
# Win: clear round 8. Lose: lives reach 0. Win grades are calibrated to
# the reachable range (base points alone total 1500, perfect is 1780):
# S >= 1700, A >= 1550, B >= 1450, else C. Lose: D >= 600, else F.

hud_text : Model -> Str
hud_text = |model| {
    a = model.arcade
    base = "GOAL: clear 8 upload-gate rounds | SCORE ${U64.to_str(a.score)} | ROUND ${U64.to_str(a.round)}/8 | LIVES ${U64.to_str(a.lives)} | STREAK ${U64.to_str(a.streak)}"
    if a.lives == 1 and (a.phase == "ask" or a.phase == "feedback") {
        "${base} | DANGER: last life!"
    } else {
        base
    }
}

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
    q = question_for(model.seed, model.arcade.round)
    "${q.prompt} 1) ${q.c1} 2) ${q.c2} 3) ${q.c3} 4) ${q.c4} | answer <n> or bare 1-4, hint (-30), next, quit/lab"
}

parse_pick : Str -> U64
parse_pick = |s|
    if s == "1" { 1 } else if s == "2" { 2 } else if s == "3" { 3 } else if s == "4" { 4 } else { 0 }

start_challenge : Model -> Model
start_challenge = |model| {
    a = { phase: "ask", round: 1, score: 0, lives: 3, streak: 0, hint_used: Bool.False, last_win: Bool.False, hint_debt: 0 }
    m1 = { ..model, arcade: a, outcome: "challenge" }
    { ..m1, stdio_reply: "CHALLENGE ${hud_text(m1)} | ${question_text(m1)} | ${buttons_text}" }
}

exit_challenge : Model -> Model
exit_challenge = |model|
    if model.arcade.phase == "idle" {
        { ..model, outcome: "unknown", stdio_reply: "ERR: not_in_challenge (challenge to play) | ${buttons_text}" }
    } else {
        a = model.arcade
        m1 = { ..model, arcade: idle_arcade, outcome: "challenge-exit" }
        {
            ..m1,
            stdio_reply: "ARCADE_EXIT score=${U64.to_str(a.score)} round=${U64.to_str(a.round)}/8 grade=${grade_text(model)} back to feed | ${hud_text(m1)} | ${buttons_text}",
        }
    }

hint_cmd : Model -> Model
hint_cmd = |model| {
    a = model.arcade
    if a.phase != "ask" {
        { ..model, outcome: "challenge-error", stdio_reply: "ERR: no_open_question (challenge to play, next after answering) | ${hud_text(model)} | ${buttons_text}" }
    } else if a.hint_used {
        q = question_for(model.seed, a.round)
        { ..model, outcome: "challenge-hint", stdio_reply: "HINT (already paid) ${q.hint_text} | ${hud_text(model)} | ${buttons_text}" }
    } else {
        q = question_for(model.seed, a.round)
        # Never free: whatever the score cannot cover is owed from the
        # next correct answer's points.
        paid = if a.score >= 30 { a.score - 30 } else { 0 }
        owed = if a.score >= 30 { a.hint_debt } else { a.hint_debt + (30 - a.score) }
        m1 = { ..model, arcade: { ..a, score: paid, hint_used: Bool.True, hint_debt: owed }, outcome: "challenge-hint" }
        owed_text = if owed > 0 { " | ${U64.to_str(owed)} owed from next correct" } else { "" }
        { ..m1, stdio_reply: "HINT (-30 score) ${q.hint_text}${owed_text} | ${hud_text(m1)} | ${question_text(m1)} | ${buttons_text}" }
    }
}

next_cmd : Model -> Model
next_cmd = |model| {
    a = model.arcade
    if a.phase == "feedback" and a.last_win and a.round >= 8 {
        # Only reachable from a tampered state; a real round-8 win ends
        # the game in answer_pick. Never advance past the final round.
        m1 = { ..model, arcade: { ..a, phase: "won" }, outcome: "challenge-won" }
        { ..m1, stdio_reply: "WIN! GRADE ${grade_text(m1)} | ${hud_text(m1)} | challenge to replay, quit/lab to exit | ${buttons_text}" }
    } else if a.phase == "feedback" and a.last_win {
        m1 = {
            ..model,
            arcade: { ..a, phase: "ask", round: a.round + 1, hint_used: Bool.False },
            outcome: "challenge-next",
        }
        { ..m1, stdio_reply: "NEXT harder round ${U64.to_str(m1.arcade.round)}/8 | ${hud_text(m1)} | ${question_text(m1)} | ${buttons_text}" }
    } else if a.phase == "feedback" {
        # Retry keeps hint_used: the hint was bought once for this round,
        # so re-reading it on the retry is not charged again.
        m1 = { ..model, arcade: { ..a, phase: "ask" }, outcome: "challenge-next" }
        { ..m1, stdio_reply: "RETRY round ${U64.to_str(a.round)}/8 | ${hud_text(m1)} | ${question_text(m1)} | ${buttons_text}" }
    } else if a.phase == "ask" {
        { ..model, outcome: "challenge-error", stdio_reply: "ERR: answer_first (answer <n> or bare 1-4, hint for help) | ${hud_text(model)} | ${buttons_text}" }
    } else if a.phase == "won" or a.phase == "lost" {
        { ..model, outcome: "challenge-error", stdio_reply: "ERR: game_over grade=${grade_text(model)} (challenge to replay, quit/lab to exit) | ${hud_text(model)} | ${buttons_text}" }
    } else {
        { ..model, outcome: "challenge-error", stdio_reply: "ERR: not_in_challenge (challenge to play) | ${hud_text(model)} | ${buttons_text}" }
    }
}

answer_pick : Model, U64, Bool -> Model
answer_pick = |model, pick, from_bare| {
    a = model.arcade
    if a.phase == "idle" and from_bare {
        # Bare digits outside the arcade keep the legacy unknown-command reply.
        { ..model, outcome: "unknown", stdio_reply: "ERR: unknown_command" }
    } else if a.phase != "ask" {
        { ..model, outcome: "challenge-error", stdio_reply: "ERR: no_open_question (challenge to play, next after answering) | ${hud_text(model)} | ${buttons_text}" }
    } else if pick < 1 or pick > 4 {
        { ..model, outcome: "challenge-error", stdio_reply: "ERR: invalid_answer use answer <1-4> or bare 1-4 | ${hud_text(model)} | ${buttons_text}" }
    } else {
        q = question_for(model.seed, a.round)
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
                { ..m1, stdio_reply: "CORRECT +${U64.to_str(net_points)}${debt_text} ${q.why} | WIN! GRADE ${grade_text(m1)} | ${hud_text(m1)} | challenge to replay, quit/lab to exit | ${buttons_text}" }
            } else {
                { ..m1, stdio_reply: "CORRECT +${U64.to_str(net_points)}${debt_text} ${q.why} | next for a harder round | ${hud_text(m1)} | ${buttons_text}" }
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
                { ..m1, stdio_reply: "WRONG correct was ${U64.to_str(q.correct)}) ${q.why} | LOSE GRADE ${grade_text(m1)} | ${hud_text(m1)} | challenge to replay, quit/lab to exit | ${buttons_text}" }
            } else {
                # Withhold the correct choice and explanation until the
                # round is cleared (or the game lost): revealing them
                # here would make the retry a guaranteed free clear.
                { ..m1, stdio_reply: "WRONG - life lost, streak reset, correct answer withheld | next to retry this round | ${hud_text(m1)} | ${buttons_text}" }
            }
        }
    }
}

arcade_nodes = |model| {
    a = model.arcade
    if a.phase == "ask" {
        [Ui.text(hud_text(model)), Ui.text(buttons_text), Ui.text(question_text(model))]
    } else if a.phase == "feedback" {
        verdict = if a.last_win { "Correct - press Next for a harder round." } else { "Wrong - press Next to retry this round." }
        [Ui.text(hud_text(model)), Ui.text(buttons_text), Ui.text(verdict), Ui.text(question_text(model))]
    } else if a.phase == "won" or a.phase == "lost" {
        verdict = if a.phase == "won" { "WIN!" } else { "LOSE" }
        [Ui.text(hud_text(model)), Ui.text(buttons_text), Ui.text("${verdict} GRADE ${grade_text(model)} - challenge to replay, quit/lab to exit.")]
    } else {
        [Ui.text(hud_text(model)), Ui.text(buttons_text), Ui.note("Type challenge (or play) for 8 escalating upload-gate rounds; 3 lives, hint costs 30 score.")]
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
                Ui.section("Arcade Challenge", arcade_nodes(model)),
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
    "{\"v\":\"IG1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"albums\":[${a_j}],\"media\":[${m_j}],\"arcade\":${Line.json_quote(encode_arcade(model.arcade))},\"seed\":${U64.to_str(model.seed)}}"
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
            {
                albums: if List.is_empty(albums) { init(0).albums } else { albums },
                media: media,
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY instagram",
                arcade: parse_arcade(RocJson.get_string_or(doc, "arcade", "")),
                # Legacy IG1 snapshots have no seed and restore to the
                # canonical seed-0 choice order they were played in.
                seed: RocJson.get_number_u64_or(doc, "seed", 0),
            }
        }
}

# Arcade snapshot codec: one additive IG1 string field
# "phase_code:round:score:lives:streak:hint_used:last_win:hint_debt".
# Legacy IG1 snapshots have no such field (or the 7-field form without
# hint_debt) and restore to idle / zero debt. Structurally impossible
# states (round outside 1-8, lives above 3, score/streak beyond a
# perfect run through the rounds cleared, won before round 8, lost
# with lives left, ...) are tampered
# or corrupt and restore to idle instead of crashing or minting points;
# the feed around them is preserved by restore.
encode_arcade : Arcade -> Str
encode_arcade = |a| {
    code = if a.phase == "ask" { 1 } else if a.phase == "feedback" { 2 } else if a.phase == "won" { 3 } else if a.phase == "lost" { 4 } else { 0 }
    hint_flag = if a.hint_used { 1 } else { 0 }
    win_flag = if a.last_win { 1 } else { 0 }
    "${U64.to_str(code)}:${U64.to_str(a.round)}:${U64.to_str(a.score)}:${U64.to_str(a.lives)}:${U64.to_str(a.streak)}:${U64.to_str(hint_flag)}:${U64.to_str(win_flag)}:${U64.to_str(a.hint_debt)}"
}

parse_arcade : Str -> Arcade
parse_arcade = |text| {
    nums = parse_nums(Str.to_utf8(text), 0, 0, [])
    if text == "" or List.len(nums) < 7 {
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
        # Rounds actually cleared in this state; score and streak can
        # never exceed a perfect run through those rounds, a wrong or
        # lost state has streak 0, and hint debt is settled by the
        # correct answer that reaches feedback-win/won.
        cleared = if code == 3 { 8 } else if code == 2 and win_flag == 1 { round } else if round >= 1 { round - 1 } else { 0 }
        valid = code >= 1 and code <= 4
            and round >= 1 and round <= 8
            and score <= max_cumulative(cleared) and hint_debt <= 30
            and hint_flag <= 1 and win_flag <= 1
            and (if code == 4 or (code == 2 and win_flag == 0) { streak == 0 } else { streak <= cleared })
            and (if code == 3 or (code == 2 and win_flag == 1) { hint_debt == 0 } else { Bool.True })
            and (if code == 4 { lives == 0 and win_flag == 0 } else { lives >= 1 and lives <= 3 })
            and (if code == 3 { round == 8 and win_flag == 1 } else { Bool.True })
            and (if code == 2 and round == 8 { win_flag == 0 } else { Bool.True })
        if !valid {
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
            }
        }
    }
}

# Perfect-run score through k cleared rounds (k <= 8, so 1780 max):
# base points 100k + 25 per round step, streak bonus 10 per step.
max_cumulative : U64 -> U64
max_cumulative = |k|
    if k == 0 { 0 } else { 100 * k + 35 * ((k * (k - 1)) / 2) }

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
            parse_nums(bytes, idx + 1, 999999, acc)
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
    and Str.contains(stdio_view(w0), "Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]")
    and Str.contains(view(w0), "SCORE 0")
    and Str.contains(view(w0), "ROUND 1/8")
    and Str.contains(view(w0), "Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]")
    and w15.arcade.phase == "won"
    and w15.arcade.score == 1780
    and w15.arcade.lives == 3
    and w15.arcade.streak == 8
    and Str.contains(stdio_view(w15), "WIN! GRADE S")
    and Str.contains(view(w15), "SCORE 1780")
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
    and Str.contains(stdio_view(l6), "game_over")
    and l7.arcade.phase == "idle" and Str.contains(stdio_view(l7), "ARCADE_EXIT")
    and stdio_view(l8) == "BYE"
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
    Str.contains(stdio_view(h1), "answer_first") and h1.arcade.round == 1
    and h2.arcade.score == 100
    and h3.arcade.round == 2 and Str.contains(stdio_view(h3), "harder round 2/8")
    and h4.arcade.score == 70 and Str.contains(stdio_view(h4), "HINT (-30 score)")
    and h5.arcade.score == 70
    and h6.arcade.score == 205
    and h7.arcade.round == 3
    and h8.arcade.phase == "idle"
    and Str.contains(stdio_view(h9), "CAPTION_OK count=1")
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
    and Str.contains(snapshot(s4), "\"arcade\":\"1:2:70:3:1:1:1:0\"")
    and legacy.events == 5 and legacy.arcade.phase == "idle"
    and !(Str.contains(records(s0), "arcade"))
}

expect {
    # Idle preservation: bare digits stay unknown, help/HUD/buttons show.
    i0 = stdio_init(0)
    i1 = stdio_update(i0, "2")
    i2 = stdio_update(i0, "help")
    stdio_view(i1) == "ERR: unknown_command"
    and Str.contains(stdio_view(i2), "challenge")
    and Str.contains(stdio_view(i2), "Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]")
    and Str.contains(view(i0), "GOAL: clear 8")
    and Str.contains(view(i0), "Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]")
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
    and Str.contains(snapshot(d1), "\"arcade\":\"1:1:0:3:0:1:0:30\"")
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
    # Regression: every declared button label parses verbatim, commands
    # are case-insensitive without mangling caption text, out-of-range
    # bare digits in the arcade are invalid_answer (not unknown), and
    # restart resets the run while preserving the feed.
    b0 = stdio_update(stdio_init(0), "Challenge")
    b1 = stdio_update(b0, "5")
    b2 = stdio_update(b1, "HINT")
    b3 = stdio_update(b2, "Answer 2")
    b4 = stdio_update(b3, "Next")
    b5 = stdio_update(b4, "Caption Keep Me")
    b6 = stdio_update(b5, "restart")
    b7 = stdio_update(b6, "9")
    b8 = stdio_update(b7, "2")
    b9 = stdio_update(b8, "Help")
    b0.arcade.phase == "ask" and b0.arcade.round == 1
    and Str.contains(view(b0), "Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]")
    and Str.contains(stdio_view(b1), "invalid_answer")
    and b1.arcade.phase == "ask" and b1.arcade.lives == 3 and b1.arcade.score == 0
    and b2.arcade.hint_debt == 30
    and b3.arcade.score == 70
    and b4.arcade.round == 2 and b4.arcade.phase == "ask"
    and Str.contains(stdio_view(b5), "text=Keep Me")
    and List.len(b5.media) == 1 and b5.arcade.round == 2
    and b6.arcade.round == 1 and b6.arcade.score == 0 and b6.arcade.lives == 3
    and List.len(b6.media) == 1
    and Str.contains(stdio_view(b7), "invalid_answer") and b7.arcade.lives == 3
    and b8.arcade.score == 100 and b8.arcade.phase == "feedback"
    and Str.contains(stdio_view(b9), "SCORE 100")
    and Str.contains(stdio_view(b9), "Buttons: [Challenge] [1] [2] [3] [4] [Hint] [Next] [Help]")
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
