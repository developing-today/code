import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands

## Twitter / Microblog Feed.
##
## Features:
## - Short-form posts (enforcing <= 280 Unicode scalar cap), replies, and quote
##   posts with source digests.
## - Polls with multi-option vote tallies.
## - Viewer petnames overriding self-claimed display names (#9128).
## - ATProto DID/handle verification state with monotonic revision checks.
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
## - Arcade challenge ("Viral Timeline"): 5 escalating rounds counting
##   hashtags, mentions and distinct authors in a fixed mini-feed.

Post : {
    id : Str,
    author : Str,
    body : Str,
    reply_to : Str,
    quote_of : Str,
    seq : U64,
}

PollOption : {
    label : Str,
    votes : U64,
}

Poll : {
    id : Str,
    question : Str,
    options : List(PollOption),
}

Petname : {
    viewer : Str,
    target_did : Str,
    petname : Str,
}

AtprotoIdentity : {
    did : Str,
    handle : Str,
    verified : Bool,
    rev : U64,
}

Model : {
    posts : List(Post),
    polls : List(Poll),
    petnames : List(Petname),
    identities : List(AtprotoIdentity),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
    challenge_active : Bool,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : I64,
    challenge_banked : I64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hint_used : Bool,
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

init : U64 -> Model
init = |_seed| {
    posts: [],
    polls: [],
    petnames: [],
    identities: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY twitter posts=0",
    challenge_active: Bool.False,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "post" or kind == "reply" or kind == "quote" {
        add_post(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "author", ""),
            RocJson.get_string_or(doc, "body", ""),
            RocJson.get_string_or(doc, "reply_to", ""),
            RocJson.get_string_or(doc, "quote_of", ""),
        )
    } else if kind == "poll" {
        q = RocJson.get_string_or(doc, "question", "")
        opts = List.map(RocJson.get_array_or(doc, "options", []), |v| { label: as_str_or_empty(v), votes: 0 })
        pid_str = "poll-${U64.to_str(List.len(model.polls) + 1)}"
        { ..model, polls: List.append(model.polls, { id: pid_str, question: q, options: opts }), outcome: "poll-created" }
    } else if kind == "vote" {
        vote_poll(model, RocJson.get_string_or(doc, "poll_id", ""), RocJson.get_number_u64_or(doc, "option", 0))
    } else if kind == "petname" {
        set_petname(model, RocJson.get_string_or(doc, "viewer", ""), RocJson.get_string_or(doc, "target_did", ""), RocJson.get_string_or(doc, "petname", ""))
    } else if kind == "challenge" {
        start_challenge(model)
    } else if kind == "answer" {
        handle_answer_value(model, RocJson.get_number_u64_or(doc, "answer", 999999), Bool.True)
    } else if kind == "hint" {
        handle_hint(model)
    } else if kind == "next" {
        handle_next(model)
    } else if kind == "reset" {
        reset_model(model)
    } else if kind == "verify_did" or kind == "atproto_verify" {
        verify_atproto(model, RocJson.get_string_or(doc, "did", ""), RocJson.get_string_or(doc, "handle", ""), RocJson.get_number_u64_or(doc, "rev", 0), RocJson.get_bool_or(doc, "sig_valid", Bool.False))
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
        "post" => {
            body = tail_after_first_space(cmd.raw)
            m1 = add_post(model, "", "guest", body, "", "")
            { ..m1, stdio_reply: "POSTED outcome=${m1.outcome} count=${U64.to_str(List.len(m1.posts))}" }
        }
        "reply" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            m1 = add_post(model, "", "guest", sp.rest, sp.first, "")
            { ..m1, stdio_reply: "REPLIED target=${sp.first} outcome=${m1.outcome}" }
        }
        "quote" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            m1 = add_post(model, "", "guest", sp.rest, "", sp.first)
            { ..m1, stdio_reply: "QUOTED target=${sp.first} outcome=${m1.outcome}" }
        }
        "petname" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            m1 = set_petname(model, "guest", sp.first, sp.rest)
            { ..m1, stdio_reply: "PETNAME did=${sp.first} name=${sp.rest}" }
        }
        "verify" => {
            did = Line.arg(cmd, 0) ?? ""
            handle = Line.arg(cmd, 1) ?? ""
            m1 = verify_atproto(model, did, handle, 1, Bool.True)
            { ..m1, stdio_reply: "VERIFIED did=${did} handle=${handle} outcome=${m1.outcome}" }
        }
        "timeline" => {
            { ..model, stdio_reply: "TIMELINE posts=${U64.to_str(List.len(model.posts))} identities=${U64.to_str(List.len(model.identities))}" }
        }
        "list" => {
            { ..model, stdio_reply: "TIMELINE posts=${U64.to_str(List.len(model.posts))} identities=${U64.to_str(List.len(model.identities))}" }
        }
        "challenge" => start_challenge(model)
        "answer" => handle_answer(model, cmd.raw)
        "hint" => handle_hint(model)
        "next" => handle_next(model)
        "reset" => reset_model(model)
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: post <text> | reply <id> <text> | quote <id> <text> | petname <did> <name> | verify <did> <handle> | timeline | challenge | answer <n> | hint | next | reset | quit. ${challenge_help}",
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

# --- Domain operations -----------------------------------------------------

add_post : Model, Str, Str, Str, Str, Str -> Model
add_post = |model, raw_id, author, body, reply_to, quote_of| {
    # Enforce 280 Unicode scalar cap without reusing Str after Str.to_utf8.
    b = Str.to_utf8(body)
    chars = utf8_scalar_count(b)
    clean_body = RocText.text_of(b)
    if chars == 0 {
        { ..model, outcome: "bad_args" }
    } else if chars > 280 {
        { ..model, outcome: "refused-oversize" }
    } else {
        seq = List.len(model.posts) + 1
        pid_str = if raw_id == "" { "tw-${U64.to_str(seq)}" } else { raw_id }
        p = {
            id: pid_str,
            author: if author == "" { "anon" } else { author },
            body: clean_body,
            reply_to: reply_to,
            quote_of: quote_of,
            seq: seq,
        }
        { ..model, posts: List.append(model.posts, p), outcome: "posted" }
    }
}

vote_poll : Model, Str, U64 -> Model
vote_poll = |model, poll_id, opt_idx| {
    polls = List.map(model.polls, |p| {
        if p.id == poll_id {
            opts = List.map_with_index(p.options, |o, i| if i == opt_idx { { ..o, votes: o.votes + 1 } } else { o })
            { ..p, options: opts }
        } else {
            p
        }
    })
    { ..model, polls: polls, outcome: "voted" }
}

set_petname : Model, Str, Str, Str -> Model
set_petname = |model, viewer, target_did, petname| {
    if target_did == "" or petname == "" {
        { ..model, outcome: "bad_args" }
    } else {
        v = if viewer == "" { "guest" } else { viewer }
        entry = { viewer: v, target_did: target_did, petname: petname }
        exists = List.any(model.petnames, |p| p.viewer == v and p.target_did == target_did)
        next = if exists {
            List.map(model.petnames, |p| if p.viewer == v and p.target_did == target_did { entry } else { p })
        } else {
            List.append(model.petnames, entry)
        }
        { ..model, petnames: next, outcome: "petname-set" }
    }
}

display_name_for : List(Petname), Str, Str -> Str
display_name_for = |petnames, viewer, author_or_did| {
    match List.find_first(petnames, |p| p.viewer == viewer and p.target_did == author_or_did) {
        Ok(p) => p.petname
        Err(_) => author_or_did
    }
}

verify_atproto : Model, Str, Str, U64, Bool -> Model
verify_atproto = |model, did, handle, rev, sig_valid| {
    if !Str.starts_with(did, "did:") or !sig_valid {
        { ..model, outcome: "atproto-rejected" }
    } else {
        prev_rev = match List.find_first(model.identities, |i| i.did == did) {
            Ok(found) => found.rev
            Err(_) => 0
        }
        if rev <= prev_rev and prev_rev > 0 {
            { ..model, outcome: "atproto-non-monotonic-rev" }
        } else {
            entry = { did: did, handle: handle, verified: Bool.True, rev: rev }
            next = if List.any(model.identities, |i| i.did == did) {
                List.map(model.identities, |i| if i.did == did { entry } else { i })
            } else {
                List.append(model.identities, entry)
            }
            { ..model, identities: next, outcome: "atproto-verified" }
        }
    }
}

# --- Semantic UI view ------------------------------------------------------

view : Model -> Str
view = |model| {
    post_cards = if List.is_empty(model.posts) {
        [Ui.note("Timeline is empty. Compose a post (<= 280 chars).")]
    } else {
        List.map(model.posts, |p| {
            shown_author = display_name_for(model.petnames, "guest", p.author)
            meta = if p.quote_of != "" {
                " [quote:${p.quote_of}]"
            } else if p.reply_to != "" {
                " [reply:${p.reply_to}]"
            } else {
                ""
            }
            Ui.card("${shown_author} (${p.id})${meta}", [Ui.text(p.body)])
        })
    }
    id_items = if List.is_empty(model.identities) {
        [Ui.item_text("(no verified DIDs)")]
    } else {
        List.map(model.identities, |i| Ui.item_text("${i.handle} (${i.did}) rev=${U64.to_str(i.rev)}"))
    }
    doc = Ui.doc(
        "Microblog Feed",
        Ui.document([
            Ui.page("Microblog Feed", [
                Ui.note(button_row),
                Ui.note(hud_line(model)),
                Ui.form("compose_post", [
                    Ui.field("text", "What is happening?", "body", ""),
                    Ui.button("post", "Post"),
                    Ui.button("challenge", "Challenge"),
                    Ui.button("hint", "Hint"),
                    Ui.button("next", "Next"),
                    Ui.button("help", "Help"),
                    Ui.button("reset", "Reset"),
                ]),
                Ui.section("Viral Timeline Challenge", challenge_cards(model)),
                Ui.section("Timeline", post_cards),
                Ui.section("ATProto Verified Identities", [Ui.list("unordered", id_items)]),
                Ui.status_bar_text(
                    "twitter",
                    "posts=${U64.to_str(List.len(model.posts))} petnames=${U64.to_str(List.len(model.petnames))} dids=${U64.to_str(List.len(model.identities))} outcome=${model.outcome}",
                ),
            ]),
        ]),
        [Ui.action("post", "compose_post", "Post"), Ui.action("challenge", "compose_post", "Challenge"), Ui.action("hint", "compose_post", "Hint"), Ui.action("next", "compose_post", "Next"), Ui.action("help", "compose_post", "Help"), Ui.action("reset", "compose_post", "Reset")],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"feed\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    p_j = Str.join_with(List.map(model.posts, encode_post), ",")
    pet_j = Str.join_with(List.map(model.petnames, encode_petname), ",")
    id_j = Str.join_with(List.map(model.identities, encode_identity), ",")
    "{\"app_id\":\"twitter\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"posts\":[${p_j}],\"petnames\":[${pet_j}],\"identities\":[${id_j}],\"challenge\":{\"active\":${if model.challenge_active { "true" } else { "false" }},\"set\":${U64.to_str(model.challenge_set)},\"round\":${U64.to_str(model.challenge_round)},\"score\":${I64.to_str(model.challenge_score)},\"banked\":${I64.to_str(model.challenge_banked)},\"tries\":${U64.to_str(model.challenge_tries)},\"streak\":${U64.to_str(model.challenge_streak)}}}"
}

encode_post : Post -> Str
encode_post = |p| "{\"id\":${Line.json_quote(p.id)},\"author\":${Line.json_quote(p.author)},\"body\":${Line.json_quote(p.body)},\"reply_to\":${Line.json_quote(p.reply_to)},\"quote_of\":${Line.json_quote(p.quote_of)},\"seq\":${U64.to_str(p.seq)}}"

encode_petname : Petname -> Str
encode_petname = |p| "{\"viewer\":${Line.json_quote(p.viewer)},\"target_did\":${Line.json_quote(p.target_did)},\"petname\":${Line.json_quote(p.petname)}}"

encode_identity : AtprotoIdentity -> Str
encode_identity = |i| "{\"did\":${Line.json_quote(i.did)},\"handle\":${Line.json_quote(i.handle)},\"verified\":${if i.verified { "true" } else { "false" }},\"rev\":${U64.to_str(i.rev)}}"

snapshot : Model -> Str
snapshot = |model| {
    p_j = Str.join_with(List.map(model.posts, encode_post), ",")
    pet_j = Str.join_with(List.map(model.petnames, encode_petname), ",")
    id_j = Str.join_with(List.map(model.identities, encode_identity), ",")
    base = "{\"v\":\"TW1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"posts\":[${p_j}],\"petnames\":[${pet_j}],\"identities\":[${id_j}]"
    if model.challenge_set == 0 {
        Str.concat(base, "}")
    } else {
        "${base},\"ch_set\":${U64.to_str(model.challenge_set)},\"ch_round\":${U64.to_str(model.challenge_round)},\"ch_score\":${Line.json_quote(I64.to_str(model.challenge_score))},\"ch_banked\":${Line.json_quote(I64.to_str(model.challenge_banked))},\"ch_tries\":${U64.to_str(model.challenge_tries)},\"ch_streak\":${U64.to_str(model.challenge_streak)},\"ch_hint\":${if model.challenge_hint_used { "true" } else { "false" }},\"ch_active\":${if model.challenge_active { "true" } else { "false" }},\"sr\":${Line.json_quote(model.stdio_reply)}}"
    }
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "TW1" {
            init(0)
        } else {
            posts = List.map(RocJson.get_array_or(doc, "posts", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                author: RocJson.get_string_or(i, "author", ""),
                body: RocJson.get_string_or(i, "body", ""),
                reply_to: RocJson.get_string_or(i, "reply_to", ""),
                quote_of: RocJson.get_string_or(i, "quote_of", ""),
                seq: RocJson.get_number_u64_or(i, "seq", 0),
            })
            petnames = List.map(RocJson.get_array_or(doc, "petnames", []), |i| {
                viewer: RocJson.get_string_or(i, "viewer", ""),
                target_did: RocJson.get_string_or(i, "target_did", ""),
                petname: RocJson.get_string_or(i, "petname", ""),
            })
            identities = List.map(RocJson.get_array_or(doc, "identities", []), |i| {
                did: RocJson.get_string_or(i, "did", ""),
                handle: RocJson.get_string_or(i, "handle", ""),
                verified: RocJson.get_bool_or(i, "verified", Bool.False),
                rev: RocJson.get_number_u64_or(i, "rev", 0),
            })
            ch_set = RocJson.get_number_u64_or(doc, "ch_set", 0)
            ch_round = RocJson.get_number_u64_or(doc, "ch_round", 0)
            ch_tries = RocJson.get_number_u64_or(doc, "ch_tries", 3)
            ch_streak = RocJson.get_number_u64_or(doc, "ch_streak", 0)
            ch_score = parse_i64(RocJson.get_string_or(doc, "ch_score", ""))
            ch_banked = parse_i64(RocJson.get_string_or(doc, "ch_banked", ""))
            ch_active = RocJson.get_bool_or(doc, "ch_active", Bool.False)
            ch_valid = ch_set >= 1 and ch_round >= 1 and ch_round <= 5 and ch_tries <= 3 and ch_streak <= 5 and ch_score.ok and ch_banked.ok and (!ch_active or ch_tries >= 1)
            sr = RocJson.get_string_or(doc, "sr", "")
            {
                posts: posts,
                polls: [],
                petnames: petnames,
                identities: identities,
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: if sr == "" { "READY twitter" } else { sr },
                challenge_active: ch_valid and ch_active,
                challenge_set: if ch_valid { ch_set } else { 0 },
                challenge_round: if ch_valid { ch_round } else { 0 },
                challenge_score: if ch_valid { ch_score.value } else { 0 },
                challenge_banked: if ch_valid { ch_banked.value } else { 0 },
                challenge_tries: if ch_valid { ch_tries } else { 3 },
                challenge_streak: if ch_valid { ch_streak } else { 0 },
                challenge_hint_used: ch_valid and RocJson.get_bool_or(doc, "ch_hint", Bool.False),
            }
        }
}

# --- Shared helpers --------------------------------------------------------

utf8_scalar_count : List(U8) -> U64
utf8_scalar_count = |bytes| List.count_if(bytes, |b| b < 128 or b >= 192)


as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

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
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0


# --- Arcade challenge: Viral Timeline --------------------------------------
#
# 5 escalating rounds per set. Each round shows a fixed mini-feed and asks
# how many posts carry a hashtag/mention, or how many distinct authors
# posted. Answers are computed from the feed below, never stored.
# Scoring 100/60/30 by try plus streak bonus; hint costs 25 once per
# round; reaching 300 by the end of round 5 wins. `next` banks a finished
# set and starts a harder one; `challenge` restarts; `reset` clears all.

button_row = "[Challenge] [Hint] [Next] [Help] [Reset]"
challenge_help = "Arcade: challenge starts 5 rounds, answer <n> guesses a feed count (3 tries per round), hint costs 25 points, next banks a finished set and starts a harder one. Reach 300 points to win."
challenge_goal : I64
challenge_goal = 300

hud_line : Model -> Str
hud_line = |model| "Goal: ${I64.to_str(challenge_goal)} | Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Round: ${U64.to_str(model.challenge_round)}/5 | Tries: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}"

reset_model : Model -> Model
reset_model = |_model| { ..init(0), outcome: "reset", stdio_reply: "RESET twitter posts=0. ${challenge_help}" }

challenge_feed : U64, U64 -> List(Str)
challenge_feed = |set, round| {
    if set == 1 and round == 1 {
        ["alice|hello #roc", "bob|hi @alice #roc", "alice|again #id"]
    } else if set == 1 and round == 2 {
        ["alice|one", "bob|two", "alice|three", "cara|four"]
    } else if set == 1 and round == 3 {
        ["bob|@alice yes", "cara|@alice no", "alice|@bob hi", "dan|plain"]
    } else if set == 1 and round == 4 {
        ["alice|#id one", "bob|#id two #roc", "cara|none", "dan|#id three", "alice|#roc"]
    } else if set == 1 {
        ["alice|a", "bob|b", "cara|c", "bob|d", "dan|e", "alice|f"]
    } else if set == 2 and round == 1 {
        ["alice|#roc a", "bob|#roc b", "cara|#id", "dan|#roc c", "alice|x", "bob|#roc d"]
    } else if set == 2 and round == 2 {
        ["alice|@cara hi", "bob|@cara yo", "cara|@bob hi", "dan|@cara ok", "alice|plain", "erin|@cara !"]
    } else if set == 2 and round == 3 {
        ["alice|1", "bob|2", "cara|3", "dan|4", "erin|5", "bob|6", "alice|7"]
    } else if set == 2 and round == 4 {
        ["alice|#id a", "bob|#roc", "cara|#id b", "dan|#id c", "erin|x", "alice|#id d", "bob|#id e"]
    } else if set == 2 {
        ["alice|@dan a", "bob|@dan b", "cara|@erin", "dan|@alice", "erin|@dan c", "alice|@dan d", "bob|x", "cara|@dan e"]
    } else if round == 1 {
        ["alice|#roc", "bob|#roc", "cara|#roc", "dan|#id", "erin|#roc", "fred|x", "alice|#roc", "bob|#id"]
    } else if round == 2 {
        ["alice|1", "bob|2", "cara|3", "dan|4", "erin|5", "fred|6", "alice|7", "bob|8"]
    } else if round == 3 {
        ["alice|@erin a", "bob|@erin b", "cara|@dan", "dan|@erin c", "erin|@alice", "fred|@erin d", "alice|x", "bob|@erin e", "cara|@erin f"]
    } else if round == 4 {
        ["alice|#id", "bob|#id", "cara|#roc", "dan|#id", "erin|#id", "fred|#roc", "alice|#id", "bob|x", "cara|#id"]
    } else {
        ["alice|1", "bob|2", "cara|3", "dan|4", "erin|5", "fred|6", "gina|7", "alice|8", "bob|9", "cara|10"]
    }
}

challenge_needle : U64, U64 -> Str
challenge_needle = |set, round| {
    if set == 1 and round == 1 {
        "#roc"
    } else if set == 1 and round == 2 {
        ""
    } else if set == 1 and round == 3 {
        "@alice"
    } else if set == 1 and round == 4 {
        "#id"
    } else if set == 1 {
        ""
    } else if set == 2 and round == 1 {
        "#roc"
    } else if set == 2 and round == 2 {
        "@cara"
    } else if set == 2 and round == 3 {
        ""
    } else if set == 2 and round == 4 {
        "#id"
    } else if set == 2 {
        "@dan"
    } else if round == 1 {
        "#roc"
    } else if round == 2 {
        ""
    } else if round == 3 {
        "@erin"
    } else if round == 4 {
        "#id"
    } else {
        ""
    }
}

feed_author : Str -> Str
feed_author = |entry| List.get(Str.split_on(entry, "|"), 0) ?? ""

distinct_authors : List(Str) -> U64
distinct_authors = |feed| {
    authors = List.fold(feed, [], |acc, entry| {
        author = feed_author(entry)
        if List.any(acc, |a| a == author) { acc } else { List.append(acc, author) }
    })
    List.len(authors)
}

challenge_answer : U64, U64 -> U64
challenge_answer = |set, round| {
    feed = challenge_feed(set, round)
    needle = challenge_needle(set, round)
    if needle == "" {
        distinct_authors(feed)
    } else {
        List.count_if(feed, |entry| Str.contains(entry, needle))
    }
}

challenge_prompt : Model -> Str
challenge_prompt = |model| {
    needle = challenge_needle(model.challenge_set, model.challenge_round)
    if needle == "" {
        "How many distinct authors posted in this feed?"
    } else {
        "How many posts mention ${needle} in this feed?"
    }
}

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    answer = challenge_answer(model.challenge_set, model.challenge_round)
    needle = challenge_needle(model.challenge_set, model.challenge_round)
    low = if answer > 1 { answer - 1 } else { 0 }
    step = if needle == "" {
        "list each author once, skipping repeats"
    } else {
        "scan top to bottom and tally only posts containing ${needle}"
    }
    "the answer is between ${U64.to_str(low)} and ${U64.to_str(answer + 1)}; first step: ${step}."
}

try_points : U64 -> I64
try_points = |tries| match tries {
    3 => 100
    2 => 60
    _ => 30
}

streak_bonus : U64 -> I64
streak_bonus = |streak| match streak {
    0 => 0
    1 => 10
    2 => 20
    3 => 30
    _ => 40
}

challenge_grade : I64 -> Str
challenge_grade = |score| if score >= 500 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else if score >= 200 { "C" } else { "D" }

finish_banner : I64 -> Str
finish_banner = |score| if score >= challenge_goal { "WIN! You went viral and reached the ${I64.to_str(challenge_goal)}-point goal!" } else { "LOSE - the timeline scrolled past below the ${I64.to_str(challenge_goal)}-point goal." }

start_challenge : Model -> Model
start_challenge = |model| { ..model, outcome: "challenge-started", challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0, challenge_banked: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, stdio_reply: "CHALLENGE started! Reach ${I64.to_str(challenge_goal)} points in 5 rounds. Round 1/5: ${challenge_prompt({ ..model, challenge_set: 1, challenge_round: 1 })} Feed: ${Str.join_with(challenge_feed(1, 1), " ; ")} Answer with answer <n>." }

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        next_round = model.challenge_round + 1
        { ..model, outcome: "challenge-correct", challenge_score: score, challenge_streak: streak, challenge_round: next_round, challenge_tries: 3, challenge_hint_used: Bool.False, stdio_reply: "Correct! +${I64.to_str(points)} points (score ${I64.to_str(score)}, streak ${U64.to_str(streak)}). Round ${U64.to_str(next_round)}/5: ${challenge_prompt({ ..model, challenge_round: next_round })} Feed: ${Str.join_with(challenge_feed(model.challenge_set, next_round), " ; ")}" }
    } else {
        { ..model, outcome: "challenge-finished", challenge_active: Bool.False, challenge_score: score, challenge_streak: streak, stdio_reply: "Correct! +${I64.to_str(points)} points. ${finish_banner(score)} Final score ${I64.to_str(score)}, grade ${challenge_grade(score)}. Type next to bank it and start a harder set, or challenge to restart." }
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = model.challenge_tries - 1
    answer = challenge_answer(model.challenge_set, model.challenge_round)
    if tries > 0 {
        message = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${U64.to_str(model.challenge_round)}/5." } else { "Wrong. ${U64.to_str(tries)} tries left in round ${U64.to_str(model.challenge_round)}/5." }
        { ..model, outcome: "challenge-wrong", challenge_tries: tries, stdio_reply: message }
    } else if model.challenge_round < 5 {
        next_round = model.challenge_round + 1
        { ..model, outcome: "challenge-wrong", challenge_round: next_round, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, stdio_reply: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. Round ${U64.to_str(next_round)}/5: ${challenge_prompt({ ..model, challenge_round: next_round })} Feed: ${Str.join_with(challenge_feed(model.challenge_set, next_round), " ; ")}" }
    } else {
        { ..model, outcome: "challenge-finished", challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0, stdio_reply: "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. ${finish_banner(model.challenge_score)} Final score ${I64.to_str(model.challenge_score)}, grade ${challenge_grade(model.challenge_score)}. Type next to bank it and start a harder set, or challenge to restart." }
    }
}

handle_answer_value : Model, U64, Bool -> Model
handle_answer_value = |model, value, parsed_ok| {
    if !model.challenge_active {
        { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no challenge round is active. Type challenge to start." }
    } else if !parsed_ok {
        { ..model, outcome: "challenge-bad-answer", stdio_reply: "Answer with a whole number, like answer 2. No try used." }
    } else if value == challenge_answer(model.challenge_set, model.challenge_round) {
        correct_answer(model)
    } else {
        wrong_answer(model)
    }
}

handle_answer : Model, Str -> Model
handle_answer = |model, raw| {
    parsed = parse_u64(tail_after_first_space(raw))
    handle_answer_value(model, parsed.value, parsed.ok)
}

handle_hint : Model -> Model
handle_hint = |model| {
    if !model.challenge_active {
        { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no hint available - no challenge round is active. Type challenge to start." }
    } else if model.challenge_hint_used {
        { ..model, outcome: "challenge-hint", stdio_reply: "Hint already used this round: ${challenge_hint_text(model)}" }
    } else {
        score = model.challenge_score - 25
        { ..model, outcome: "challenge-hint", challenge_score: score, challenge_hint_used: Bool.True, stdio_reply: "Hint (-25 points, score ${I64.to_str(score)}): ${challenge_hint_text(model)}" }
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.challenge_active {
        { ..model, outcome: "challenge-active", stdio_reply: "Finish this set first - round ${U64.to_str(model.challenge_round)}/5 is still in play." }
    } else if model.challenge_set == 0 {
        { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no finished challenge to bank. Type challenge to start." }
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        { ..model, outcome: "challenge-started", challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False, stdio_reply: "Banked ${I64.to_str(model.challenge_score)} points (banked total ${I64.to_str(banked)}). Harder set ${U64.to_str(set)}: round 1/5, goal ${I64.to_str(challenge_goal)}. ${challenge_prompt({ ..model, challenge_set: set, challenge_round: 1 })} Feed: ${Str.join_with(challenge_feed(set, 1), " ; ")}" }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        ["No challenge yet. Type challenge (or tap Challenge) to play Viral Timeline.", challenge_help]
    } else if model.challenge_active {
        base = [
            "Challenge set ${U64.to_str(model.challenge_set)} - round ${U64.to_str(model.challenge_round)}/5 - goal ${I64.to_str(challenge_goal)}",
            challenge_prompt(model),
            Str.concat("Feed: ", Str.join_with(challenge_feed(model.challenge_set, model.challenge_round), " ; ")),
            "Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Tries left: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}",
            model.stdio_reply,
        ]
        with_danger = if model.challenge_tries == 1 { List.append(base, "DANGER: last try!") } else { base }
        with_final = if model.challenge_round == 5 and model.challenge_score < challenge_goal { List.append(with_danger, "DANGER: final round - you need ${I64.to_str(challenge_goal - model.challenge_score)} more points to win!") } else { with_danger }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score),
            "Final score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Grade: ${challenge_grade(model.challenge_score)}",
            model.stdio_reply,
            "Type next to bank ${I64.to_str(model.challenge_score)} points and start a harder set, or challenge to restart.",
        ]
    }
}

challenge_cards = |model| List.map(challenge_lines(model), |line| Ui.note(line))

digit_u64 : U8 -> U64
digit_u64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

digit_i64 : U8 -> I64
digit_i64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

parse_u64 : Str -> { value : U64, ok : Bool }
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_u64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64_digits : List(U8) -> { value : I64, ok : Bool }
parse_i64_digits = |bytes| {
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_i64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64 : Str -> { value : I64, ok : Bool }
parse_i64 = |text| {
    if Str.starts_with(text, "-") {
        parsed = parse_i64_digits(List.drop_first(Str.to_utf8(text), 1))
        { value: 0 - parsed.value, ok: parsed.ok }
    } else {
        parse_i64_digits(Str.to_utf8(text))
    }
}

# --- Expect tests ----------------------------------------------------------

expect {
    long_str = Str.join_with(List.repeat("x", 281), "")
    m1 = add_post(init(1), "", "alice", long_str, "", "")
    m2 = add_post(init(1), "", "alice", "Hello #idworld", "", "")
    m1.outcome == "refused-oversize" and List.is_empty(m1.posts) and List.len(m2.posts) == 1
}

expect {
    m1 = update(init(1), 1, "{\"kind\":\"petname\",\"viewer\":\"bob\",\"target_did\":\"did:plc:alice\",\"petname\":\"Alice (Peer)\"}")
    m2 = update(m1, 1, "{\"kind\":\"verify_did\",\"did\":\"did:plc:alice\",\"handle\":\"alice.bsky.social\",\"rev\":5,\"sig_valid\":true}")
    m3 = update(m2, 1, "{\"kind\":\"verify_did\",\"did\":\"did:plc:alice\",\"handle\":\"alice.bsky.social\",\"rev\":4,\"sig_valid\":true}")
    display_name_for(m2.petnames, "bob", "did:plc:alice") == "Alice (Peer)"
    and m2.outcome == "atproto-verified"
    and m3.outcome == "atproto-non-monotonic-rev"
}

expect {
    m1 = update(init(1), 1, "post Hello world")
    restored = restore(snapshot(m1))
    List.len(restored.posts) == 1 and restore("bad").events == 0
}

## Challenge oracle: button row and HUD are declared in the semantic view.
expect Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help] [Reset]")
    and Str.contains(view(init(0)), "Goal: 300")
    and Str.contains(view(init(0)), "Round: 0/5")
    and Str.contains(update(init(0), 1, "help").stdio_reply, "challenge")

## Challenge oracle: set 1 answers counted by hand (2 posts mention #roc,
## 3 distinct authors, 2 mention @alice, 3 mention #id, 4 distinct
## authors), all first-try: 100+110+120+130+140 = 600, WIN, grade S;
## next banks 600 and starts harder set 2 (answer 4); tool posts survive.
expect {
    p1 = update(init(0), 1, "post Hello world")
    c1 = update(p1, 1, "challenge")
    c2 = update(c1, 1, "answer 2")
    c3 = update(c2, 1, "answer 3")
    c4 = update(c3, 1, "answer 2")
    c5 = update(c4, 1, "answer 3")
    c6 = update(c5, 1, "answer 4")
    n1 = update(c6, 1, "next")
    c1.challenge_active and c1.challenge_round == 1
        and c2.challenge_score == 100 and c3.challenge_score == 210
        and c4.challenge_score == 330 and c5.challenge_score == 460
        and c6.challenge_score == 600 and !c6.challenge_active
        and List.len(c6.posts) == 1
        and Str.contains(c6.stdio_reply, "WIN")
        and Str.contains(c6.stdio_reply, "grade S")
        and List.any(challenge_lines(c6), |l| Str.contains(l, "Grade: S"))
        and restore(snapshot(c6)) == c6
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
        and n1.challenge_score == 0 and n1.challenge_banked == 600
        and challenge_answer(2, 1) == 4
}

## Challenge oracle: second-try 60, third-try 30 + 10 streak bonus,
## last try raises DANGER in reply and lines; bad answer uses no try.
expect {
    c1 = update(init(0), 1, "challenge")
    bad = update(c1, 1, "answer nope")
    w1 = update(c1, 1, "answer 999")
    a1 = update(w1, 1, "answer 2")
    w2 = update(a1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    a2 = update(w3, 1, "answer 3")
    bad.challenge_tries == 3
        and w1.challenge_tries == 2 and a1.challenge_score == 60 and a1.challenge_streak == 1
        and w3.challenge_tries == 1
        and Str.contains(w3.stdio_reply, "DANGER")
        and List.any(challenge_lines(w3), |l| Str.contains(l, "DANGER"))
        and a2.challenge_score == 100 and a2.challenge_round == 3
}

## Challenge oracle: hint costs 25 once per round, gives a range and a
## first step, uses no try; hint with no challenge is an error reply.
expect {
    c1 = update(init(0), 1, "challenge")
    h1 = update(c1, 1, "hint")
    h2 = update(h1, 1, "hint")
    a1 = update(h2, 1, "answer 2")
    h1.challenge_score == -25 and h1.challenge_hint_used and h1.challenge_tries == 3
        and Str.contains(h1.stdio_reply, "between 1 and 3")
        and h2.challenge_score == -25
        and a1.challenge_score == 75 and a1.challenge_round == 2
        and Str.contains(update(init(0), 1, "hint").stdio_reply, "ERR")
}

## Challenge oracle: losing every round (3 wrong each) ends at 0 with
## LOSE + grade D; next still banks and starts set 2; reset clears all.
expect {
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    w2 = update(w1, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    w4 = update(w3, 1, "answer 999")
    w5 = update(w4, 1, "answer 999")
    w6 = update(w5, 1, "answer 999")
    w7 = update(w6, 1, "answer 999")
    w8 = update(w7, 1, "answer 999")
    w9 = update(w8, 1, "answer 999")
    w10 = update(w9, 1, "answer 999")
    w11 = update(w10, 1, "answer 999")
    w12 = update(w11, 1, "answer 999")
    w13 = update(w12, 1, "answer 999")
    w14 = update(w13, 1, "answer 999")
    w15 = update(w14, 1, "answer 999")
    n1 = update(w15, 1, "next")
    r1 = update(n1, 1, "reset")
    w3.challenge_round == 2 and w3.challenge_tries == 3
        and !w15.challenge_active and w15.challenge_round == 5 and w15.challenge_score == 0
        and Str.contains(w15.stdio_reply, "LOSE")
        and List.any(challenge_lines(w15), |l| Str.contains(l, "Grade: D"))
        and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0
        and r1.challenge_set == 0 and List.is_empty(r1.posts)
}

## Challenge oracle: mid-challenge snapshot round-trips exactly; legacy
## TW1 snapshots (no ch_* fields) restore idle with posts unchanged, and
## an idle snapshot carries no challenge fields at all.
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "answer 2")
    c3 = update(c2, 1, "hint")
    c4 = update(c3, 1, "answer 999")
    legacy = "{\"v\":\"TW1\",\"events\":1,\"lp\":1,\"pl\":\"post Hello world\",\"outcome\":\"posted\",\"posts\":[{\"id\":\"tw-1\",\"author\":\"guest\",\"body\":\"Hello world\",\"reply_to\":\"\",\"quote_of\":\"\",\"seq\":1}],\"petnames\":[],\"identities\":[]}"
    restored_legacy = restore(legacy)
    Str.contains(snapshot(c4), "\"ch_set\":1")
        and restore(snapshot(c4)) == c4
        and !Str.contains(snapshot(init(0)), "ch_set")
        and restored_legacy.challenge_set == 0 and !restored_legacy.challenge_active
        and List.len(restored_legacy.posts) == 1
        and restored_legacy.outcome == "posted"
}
