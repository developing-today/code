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
## - Challenge mode (`challenge`): a 6-round escalating quiz derived from this
##   app's own commands/behaviour; `answer <n>` or bare `1`-`4`, `hint` (-25,
##   once per round), 3 lives, streak scoring, win at >=4/6 with an S/A/B/C
##   grade, `next` after game over banks the score into a harder run, and
##   `challenge off` / `quit` exits. Idle records/snapshots are byte-identical
##   to the pre-existing format; legacy snapshots restore exactly.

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
    challenge_correct : U64,
    challenge_over : Bool,
    challenge_won : Bool,
    challenge_msg : Str,
}

Question : {
    prompt : Str,
    options : List(Str),
    answer : U64,
    hint : Str,
    points : U64,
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
    challenge_correct: 0,
    challenge_over: Bool.False,
    challenge_won: Bool.False,
    challenge_msg: "",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev|
    # Bare digits are valid JSON numbers, so route_event would swallow
    # them as JSON docs; challenge answers must reach the line handler.
    if ev == "1" or ev == "2" or ev == "3" or ev == "4" {
        apply_line_cmd({ ..model, events: model.events + 1, last_participant: pid, last_payload: ev }, ev)
    } else {
        Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })
    }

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
        if RocJson.get_string_or(doc, "arg", "") == "off" {
            exit_challenge(model)
        } else if model.challenge_active and !model.challenge_over {
            { ..model, stdio_reply: hud_text(model) }
        } else {
            start_challenge(model, 1, 0)
        }
    } else if kind == "answer" {
        if model.challenge_active or model.challenge_over {
            answer_challenge(model, RocJson.get_digits_u64_or(doc, "answer", 19, RocJson.get_digits_u64_or(doc, "n", 19, 0)))
        } else {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) [Challenge]" }
        }
    } else if kind == "hint" {
        if model.challenge_active or model.challenge_over {
            hint_challenge(model)
        } else {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) [Challenge]" }
        }
    } else if kind == "next" {
        if model.challenge_active or model.challenge_over {
            next_challenge(model)
        } else {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) [Challenge]" }
        }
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
    arg0 = Line.arg(cmd, 0) ?? ""
    if cmd.command == "challenge" {
        if arg0 == "off" {
            exit_challenge(model)
        } else if model.challenge_active and !model.challenge_over {
            { ..model, stdio_reply: hud_text(model) }
        } else {
            start_challenge(model, 1, 0)
        }
    } else if (model.challenge_active or model.challenge_over) and cmd.command == "quit" {
        exit_challenge(model)
    } else if (model.challenge_active or model.challenge_over) and cmd.command == "help" {
        { ..model, stdio_reply: hud_text(model) }
    } else if model.challenge_active and cmd.command == "answer" {
        answer_challenge(model, parse_choice(arg0))
    } else if model.challenge_active and (cmd.command == "1" or cmd.command == "2" or cmd.command == "3" or cmd.command == "4") {
        answer_challenge(model, parse_choice(cmd.command))
    } else if cmd.command == "answer" or cmd.command == "hint" or cmd.command == "next" {
        if !model.challenge_active and !model.challenge_over {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) [Challenge]" }
        } else if cmd.command == "hint" {
            hint_challenge(model)
        } else if cmd.command == "next" {
            next_challenge(model)
        } else {
            answer_challenge(model, parse_choice(arg0))
        }
    } else match cmd.command {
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
        "reset" => reset_model(model)
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: post <text> | reply <id> <text> | quote <id> <text> | petname <did> <name> | verify <did> <handle> | timeline | challenge | answer <n> | 1-4 | hint | next | challenge off | reset | quit. ${challenge_help}",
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
                Ui.note(button_row(model)),
                Ui.note(hud_line(model)),
                Ui.form("compose_post", [
                    Ui.field("text", "What is happening?", "body", ""),
                    Ui.button("post", "Post"),
                    Ui.button("challenge", "Challenge"),
                    Ui.button("answer 1", "Answer 1"),
                    Ui.button("answer 2", "Answer 2"),
                    Ui.button("answer 3", "Answer 3"),
                    Ui.button("answer 4", "Answer 4"),
                    Ui.button("hint", "Hint"),
                    Ui.button("next", "Next"),
                    Ui.button("help", "Help"),
                    Ui.button("reset", "Reset"),
                ]),
                Ui.section("Challenge", challenge_cards(model)),
                Ui.section("Timeline", post_cards),
                Ui.section("ATProto Verified Identities", [Ui.list("unordered", id_items)]),
                Ui.status_bar_text(
                    "twitter",
                    "posts=${U64.to_str(List.len(model.posts))} petnames=${U64.to_str(List.len(model.petnames))} dids=${U64.to_str(List.len(model.identities))} outcome=${model.outcome}",
                ),
            ]),
        ]),
        [Ui.action("post", "compose_post", "Post"), Ui.action("challenge", "compose_post", "Challenge"), Ui.action("answer 1", "compose_post", "Answer 1"), Ui.action("answer 2", "compose_post", "Answer 2"), Ui.action("answer 3", "compose_post", "Answer 3"), Ui.action("answer 4", "compose_post", "Answer 4"), Ui.action("hint", "compose_post", "Hint"), Ui.action("next", "compose_post", "Next"), Ui.action("help", "compose_post", "Help"), Ui.action("reset", "compose_post", "Reset")],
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
    correct_suffix = if model.challenge_set == 0 { "" } else { ",\"correct\":${U64.to_str(model.challenge_correct)}" }
    active_str = if model.challenge_active { "true" } else { "false" }
    "{\"app_id\":\"twitter\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"posts\":[${p_j}],\"petnames\":[${pet_j}],\"identities\":[${id_j}],\"challenge\":{\"active\":${active_str},\"set\":${U64.to_str(model.challenge_set)},\"round\":${U64.to_str(model.challenge_round)},\"score\":${I64.to_str(model.challenge_score)},\"banked\":${I64.to_str(model.challenge_banked)},\"tries\":${U64.to_str(model.challenge_tries)},\"streak\":${U64.to_str(model.challenge_streak)}${correct_suffix}}}"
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
    hint_str = if model.challenge_hint_used { "true" } else { "false" }
    active_str = if model.challenge_active { "true" } else { "false" }
    over_str = if model.challenge_over { "true" } else { "false" }
    won_str = if model.challenge_won { "true" } else { "false" }
    if model.challenge_set == 0 {
        Str.concat(base, "}")
    } else {
        "${base},\"ch_set\":${U64.to_str(model.challenge_set)},\"ch_round\":${U64.to_str(model.challenge_round)},\"ch_score\":${Line.json_quote(I64.to_str(model.challenge_score))},\"ch_banked\":${Line.json_quote(I64.to_str(model.challenge_banked))},\"ch_tries\":${U64.to_str(model.challenge_tries)},\"ch_streak\":${U64.to_str(model.challenge_streak)},\"ch_hint\":${hint_str},\"ch_active\":${active_str},\"ch_correct\":${U64.to_str(model.challenge_correct)},\"ch_over\":${over_str},\"ch_won\":${won_str},\"ch_msg\":${Line.json_quote(model.challenge_msg)},\"sr\":${Line.json_quote(model.stdio_reply)}}"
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
            ch_correct = RocJson.get_digits_u64_or(doc, "ch_correct", 19, 0)
            ch_over = RocJson.get_bool_or(doc, "ch_over", ch_set >= 1 and !ch_active)
            ch_won = RocJson.get_bool_or(doc, "ch_won", ch_score.value >= 300)
            ch_valid = ch_set >= 1 and ch_round >= 1 and ch_round <= 7 and ch_tries <= 3 and ch_streak <= 6 and ch_correct <= 6 and ch_score.ok and ch_banked.ok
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
                challenge_correct: if ch_valid { ch_correct } else { 0 },
                challenge_over: ch_valid and ch_over,
                challenge_won: ch_valid and ch_over and ch_won,
                challenge_msg: if ch_valid { RocJson.get_string_or(doc, "ch_msg", "") } else { "" },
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
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }



# --- Challenge mode --------------------------------------------------------
# 6 escalating rounds about this app's own behaviour. Correct: base points
# (100/150/200/250/300/400, +50 per extra level) + 25 per current streak.
# Wrong: -1 of 3 lives (challenge_tries) and advance. Hint: -25 once per
# round. Win at >=4/6. `next` after game over banks the score into a harder
# run (level+1 in challenge_set: more points, answer positions rotated).
# Idle state (challenge_set == 0) adds nothing to records or snapshots, so
# both stay byte-identical to the pre-existing format.

challenge_help = "Challenge: challenge starts a 6-round quiz about this app, answer <n> or bare 1-4 answers, hint costs 25 once per round, a wrong answer costs 1 of 3 lives, win with at least 4/6, next after game over banks your score into a harder run, challenge off or quit exits."

challenge_questions : List(Question)
challenge_questions = [
    {
        prompt: "What is the maximum post length this app accepts?",
        options: ["140 Unicode scalars", "280 Unicode scalars", "500 Unicode scalars", "1000 Unicode scalars"],
        answer: 2,
        hint: "One scalar over the cap is refused-oversize; think classic tweet length, doubled.",
        points: 100,
    },
    {
        prompt: "A post with an empty id auto-generates which id form?",
        options: ["tw-<seq>", "post-<seq>", "tweet-<seq>", "id-<seq>"],
        answer: 1,
        hint: "The prefix is this app's two-letter shorthand, then the sequence number.",
        points: 150,
    },
    {
        prompt: "ATProto verification rejects a DID unless it starts with which prefix (and the signature is valid)?",
        options: ["did:plc: only", "@", "did:", "https://"],
        answer: 3,
        hint: "Any DID method is allowed; the check is on the scheme before the method.",
        points: 200,
    },
    {
        prompt: "A JSON poll command assigns the new poll which id?",
        options: ["poll-0 always", "the question text", "tw-<seq>", "poll-<n> where n is the poll count plus 1"],
        answer: 4,
        hint: "Ids are 1-based: the first poll created is poll-1.",
        points: 250,
    },
    {
        prompt: "Verifying a known DID again with a rev that is not strictly increasing gives which outcome?",
        options: ["atproto-verified", "atproto-non-monotonic-rev", "atproto-rejected", "bad_args"],
        answer: 2,
        hint: "Revisions must move forward only; a stale rev is named for that monotonicity rule.",
        points: 300,
    },
    {
        prompt: "Which statement about snapshot/restore in this app is true?",
        options: ["Polls are restored from the snapshot", "Petnames are dropped on restore", "The snapshot version is TW2", "Polls reset to empty on restore (they are not serialized)"],
        answer: 4,
        hint: "Posts, petnames and identities round-trip under version TW1; one JSON-only feature does not.",
        points: 400,
    },
]

parse_choice : Str -> U64
parse_choice = |text| match text {
    "1" => 1
    "2" => 2
    "3" => 3
    "4" => 4
    _ => 0
}

question_at : U64 -> Question
question_at = |round| {
    fallback = { prompt: "", options: ["", "", "", ""], answer: 1, hint: "", points: 0 }
    if round >= 1 and round <= 6 { List.get(challenge_questions, round - 1) ?? fallback } else { fallback }
}

shift_of : U64 -> U64
shift_of = |level| {
    raw = if level == 0 { 0 } else { level - 1 }
    if raw >= 12 { 0 } else if raw >= 8 { raw - 8 } else if raw >= 4 { raw - 4 } else { raw }
}

correct_pos : Question, U64 -> U64
correct_pos = |q, shift| if q.answer > shift { q.answer - shift } else { q.answer + 4 - shift }

option_at : Question, U64, U64 -> Str
option_at = |q, pos, shift| {
    idx = if pos + shift > 4 { pos + shift - 4 } else { pos + shift }
    List.get(q.options, idx - 1) ?? ""
}

challenge_grade : U64, I64 -> Str
challenge_grade = |correct, score|
    if correct >= 6 { "S" } else if correct == 5 { "A" } else if score >= 600 { "B" } else { "C" }

button_row : Model -> Str
button_row = |model|
    if model.challenge_active or model.challenge_over {
        "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]"
    } else {
        "[Challenge] [Hint] [Next] [Help] [Reset]"
    }

hud_line : Model -> Str
hud_line = |model|
    if model.challenge_active or model.challenge_over {
        hud_text(model)
    } else {
        "Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Round: ${U64.to_str(model.challenge_round)}/6 | Lives: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)} | Correct: ${U64.to_str(model.challenge_correct)}/6 [Challenge]"
    }

hud_text : Model -> Str
hud_text = |model| {
    shown_round = if model.challenge_round > 6 { 6 } else { model.challenge_round }
    head = "CHALLENGE Lv${U64.to_str(model.challenge_set)} Round ${U64.to_str(shown_round)}/6 Score ${I64.to_str(model.challenge_score)} Banked ${I64.to_str(model.challenge_banked)} Lives ${U64.to_str(model.challenge_tries)} Streak ${U64.to_str(model.challenge_streak)} Correct ${U64.to_str(model.challenge_correct)}/6"
    danger = if model.challenge_tries == 1 and !model.challenge_over { " DANGER: last life!" } else { "" }
    msg = if model.challenge_msg == "" { "" } else { "${model.challenge_msg} " }
    if model.challenge_over {
        banner = if model.challenge_won {
            grade = challenge_grade(model.challenge_correct, model.challenge_score)
            "*** CHALLENGE WON *** Grade: ${grade} Correct ${U64.to_str(model.challenge_correct)}/6 Score ${I64.to_str(model.challenge_score)} Lives left ${U64.to_str(model.challenge_tries)}. Type next to bank your score into a harder run, or challenge off to exit."
        } else {
            "*** CHALLENGE LOST *** Correct ${U64.to_str(model.challenge_correct)}/6 (need 4) Score ${I64.to_str(model.challenge_score)}. Type next to bank your score into a harder run, or challenge off to exit."
        }
        "${msg}${head} ${banner} ${button_row(model)}"
    } else {
        q = question_at(model.challenge_round)
        shift = shift_of(model.challenge_set)
        o1 = option_at(q, 1, shift)
        o2 = option_at(q, 2, shift)
        o3 = option_at(q, 3, shift)
        o4 = option_at(q, 4, shift)
        "${msg}${head}${danger} Q${U64.to_str(model.challenge_round)}: ${q.prompt} 1) ${o1} 2) ${o2} 3) ${o3} 4) ${o4} ${button_row(model)}"
    }
}

reset_model : Model -> Model
reset_model = |_model| { ..init(0), outcome: "reset", stdio_reply: "RESET twitter posts=0. ${challenge_help}" }

start_challenge : Model, U64, I64 -> Model
start_challenge = |model, level, banked| {
    m1 = {
        ..model,
        outcome: "challenge-started",
        challenge_active: Bool.True,
        challenge_set: level,
        challenge_round: 1,
        challenge_score: 0,
        challenge_banked: banked,
        challenge_tries: 3,
        challenge_streak: 0,
        challenge_hint_used: Bool.False,
        challenge_correct: 0,
        challenge_over: Bool.False,
        challenge_won: Bool.False,
        challenge_msg: if level > 1 { "Harder run! Answers rotated, +50 pts per question." } else { "Challenge started! Win with at least 4/6." },
    }
    { ..m1, stdio_reply: hud_text(m1) }
}

exit_challenge : Model -> Model
exit_challenge = |model| {
    ..model,
    outcome: "challenge-off",
    challenge_active: Bool.False,
    challenge_set: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_tries: 3,
    challenge_streak: 0,
    challenge_hint_used: Bool.False,
    challenge_correct: 0,
    challenge_over: Bool.False,
    challenge_won: Bool.False,
    challenge_msg: "",
    stdio_reply: "CHALLENGE_OFF [Challenge]",
}

answer_challenge : Model, U64 -> Model
answer_challenge = |model, n| {
    if model.challenge_over {
        { ..model, stdio_reply: hud_text(model) }
    } else if n < 1 or n > 4 {
        { ..model, outcome: "challenge-bad-answer", stdio_reply: "ERR: answer 1-4 ${button_row(model)}" }
    } else {
        q = question_at(model.challenge_round)
        shift = shift_of(model.challenge_set)
        right = correct_pos(q, shift)
        if n == right {
            gained = (q.points + (model.challenge_set - 1) * 50 + model.challenge_streak * 25).to_i64_wrap()
            advance({
                ..model,
                outcome: "challenge-correct",
                challenge_score: model.challenge_score + gained,
                challenge_streak: model.challenge_streak + 1,
                challenge_correct: model.challenge_correct + 1,
                challenge_msg: "Correct! +${I64.to_str(gained)}.",
            })
        } else {
            advance({
                ..model,
                outcome: "challenge-wrong",
                challenge_tries: if model.challenge_tries == 0 { 0 } else { model.challenge_tries - 1 },
                challenge_streak: 0,
                challenge_msg: "Wrong. Correct answer was ${U64.to_str(right)}. -1 life.",
            })
        }
    }
}

advance : Model -> Model
advance = |model| {
    next_round = model.challenge_round + 1
    dead = model.challenge_tries == 0
    done = dead or next_round > 6
    won = !dead and model.challenge_correct >= 4
    m1 = {
        ..model,
        challenge_round: next_round,
        challenge_hint_used: Bool.False,
        challenge_over: done,
        challenge_won: if done { won } else { Bool.False },
        outcome: if done and won { "challenge-won" } else if done { "challenge-lost" } else { model.outcome },
    }
    { ..m1, stdio_reply: hud_text(m1) }
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    if model.challenge_over {
        { ..model, stdio_reply: hud_text(model) }
    } else if model.challenge_hint_used {
        m1 = { ..model, outcome: "challenge-hint", challenge_msg: "Hint already used this round (no charge)." }
        { ..m1, stdio_reply: hud_text(m1) }
    } else {
        q = question_at(model.challenge_round)
        m1 = {
            ..model,
            outcome: "challenge-hint",
            challenge_score: model.challenge_score - 25,
            challenge_hint_used: Bool.True,
            challenge_msg: "Hint (-25): ${q.hint}",
        }
        { ..m1, stdio_reply: hud_text(m1) }
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    if model.challenge_over {
        banked = model.challenge_banked + model.challenge_score
        m1 = start_challenge(model, model.challenge_set + 1, banked)
        m2 = { ..m1, outcome: "challenge-next", challenge_msg: "Banked ${I64.to_str(model.challenge_score)} (total ${I64.to_str(banked)}). Harder run Lv${U64.to_str(model.challenge_set + 1)}!" }
        { ..m2, stdio_reply: hud_text(m2) }
    } else {
        m1 = { ..model, outcome: "challenge-next", challenge_msg: "Answer the current question first." }
        { ..m1, stdio_reply: hud_text(m1) }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_active or model.challenge_over {
        [hud_text(model)]
    } else {
        ["[Challenge] Type challenge for a 6-round quiz about this app: answer <n> or 1-4, hint -25, 3 lives, win at 4/6.", challenge_help]
    }
}

challenge_cards = |model| List.map(challenge_lines(model), |line| Ui.note(line))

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

## Challenge oracle: idle view advertises [Challenge]; a started run shows
## the HUD and the exact declared button row; help advertises challenge.
expect Str.contains(view(init(0)), "[Challenge]")
    and Str.contains(view(init(0)), "Round: 0/6")
    and Str.contains(view(update(init(0), 1, "challenge")), "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]")
    and Str.contains(update(init(0), 1, "help").stdio_reply, "challenge")

## Challenge oracle: win to completion. Answers 2,1,3,4,2,4; hint in
## round 2 costs 25 once (second hint free). Score: 100, hint to 75,
## +175, +250, +325, +400, +525 = 1750, grade S. `next` banks 1750 into
## harder Lv2 (answers rotated: Q1 correct is now 1, worth 100+50=150);
## existing posts survive play.
expect {
    p1 = update(init(0), 1, "post Hello world")
    c1 = update(p1, 1, "challenge")
    c2 = update(c1, 1, "answer 2")
    h1 = update(c2, 1, "hint")
    h2 = update(h1, 1, "hint")
    c3 = update(h2, 1, "1")
    c4 = update(c3, 1, "answer 3")
    c5 = update(c4, 1, "4")
    c6 = update(c5, 1, "answer 2")
    c7 = update(c6, 1, "4")
    n1 = update(c7, 1, "next")
    n2 = update(n1, 1, "answer 1")
    c1.challenge_active and c1.challenge_round == 1
        and c2.challenge_score == 100
        and h1.challenge_score == 75 and h1.challenge_hint_used and h2.challenge_score == 75
        and c7.challenge_over and c7.challenge_won and c7.challenge_correct == 6
        and c7.challenge_score == 1750 and c7.challenge_tries == 3
        and List.len(c7.posts) == 1
        and Str.contains(c7.stdio_reply, "CHALLENGE WON")
        and Str.contains(c7.stdio_reply, "Grade: S")
        and n1.challenge_set == 2 and n1.challenge_round == 1 and !n1.challenge_over
        and n1.challenge_score == 0 and n1.challenge_banked == 1750 and n1.challenge_tries == 3
        and n2.challenge_correct == 1 and n2.challenge_score == 150
}

## Challenge oracle: win at exactly 4/6 (first four correct = 850, grade
## B, 1 life left); lose by running out of lives (wrong 1,2,1 against
## answers 2,1,3) with DANGER at 1 life; `next` still banks into Lv2;
## `challenge off` and `quit` exit, idle `quit` still says BYE and a bare
## digit while idle is still an unknown command.
expect {
    w1 = update(init(0), 1, "challenge")
    w2 = update(w1, 1, "2")
    w3 = update(w2, 1, "1")
    w4 = update(w3, 1, "3")
    w5 = update(w4, 1, "4")
    w6 = update(w5, 1, "1")
    w7 = update(w6, 1, "1")
    l1 = update(init(0), 1, "challenge")
    l2 = update(l1, 1, "answer 1")
    l3 = update(l2, 1, "answer 2")
    l4 = update(l3, 1, "answer 1")
    l5 = update(l4, 1, "next")
    l6 = update(l5, 1, "challenge off")
    l7 = update(update(init(0), 1, "challenge"), 1, "quit")
    w7.challenge_over and w7.challenge_won and w7.challenge_correct == 4
        and w7.challenge_score == 850 and w7.challenge_tries == 1
        and Str.contains(w7.stdio_reply, "Grade: B")
        and l2.challenge_tries == 2 and l3.challenge_tries == 1
        and Str.contains(l3.stdio_reply, "DANGER: last life!")
        and l4.challenge_over and !l4.challenge_won and l4.challenge_tries == 0
        and Str.contains(l4.stdio_reply, "CHALLENGE LOST")
        and l5.challenge_set == 2 and l5.challenge_round == 1 and l5.challenge_tries == 3
        and !l6.challenge_active and l6.challenge_set == 0 and !l7.challenge_active
        and update(init(0), 1, "quit").stdio_reply == "BYE"
        and update(init(0), 1, "1").stdio_reply == "ERR: unknown_command"
}

## Challenge oracle: snapshot round-trips mid-challenge exactly; idle
## records/snapshot are byte-identical to the pre-existing format; a
## legacy TW1 snapshot (no ch_* fields) restores exactly and re-snapshots
## byte-identically with the challenge idle.
expect {
    legacy = "{\"v\":\"TW1\",\"events\":1,\"lp\":1,\"pl\":\"post Hello world\",\"outcome\":\"posted\",\"posts\":[{\"id\":\"tw-1\",\"author\":\"guest\",\"body\":\"Hello world\",\"reply_to\":\"\",\"quote_of\":\"\",\"seq\":1}],\"petnames\":[],\"identities\":[]}"
    restored_legacy = restore(legacy)
    idle = update(init(0), 1, "post Hello world")
    c1 = update(idle, 1, "challenge")
    c2 = update(c1, 1, "answer 2")
    c3 = update(c2, 1, "hint")
    restored = restore(snapshot(c3))
    snapshot(init(0)) == "{\"v\":\"TW1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"outcome\":\"init\",\"posts\":[],\"petnames\":[],\"identities\":[]}"
        and records(init(0)) == "{\"app_id\":\"twitter\",\"events\":0,\"last_participant\":0,\"last_payload\":\"\",\"outcome\":\"init\",\"posts\":[],\"petnames\":[],\"identities\":[],\"challenge\":{\"active\":false,\"set\":0,\"round\":0,\"score\":0,\"banked\":0,\"tries\":3,\"streak\":0}}"
        and !Str.contains(snapshot(idle), "ch_set")
        and !Str.contains(records(idle), "correct")
        and snapshot(restored_legacy) == legacy
        and restored_legacy.challenge_set == 0 and !restored_legacy.challenge_active
        and List.len(restored_legacy.posts) == 1 and restored_legacy.outcome == "posted"
        and restored == c3
        and restored.challenge_round == 2 and restored.challenge_score == 75
        and restored.challenge_correct == 1 and restored.challenge_hint_used
        and snapshot(restored) == snapshot(c3)
        and Str.contains(view(restored), "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]")
}

