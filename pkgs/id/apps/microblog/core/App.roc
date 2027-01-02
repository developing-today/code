import primitives.Primitives
import social_api.SocialApi
import transclude.Transclude
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands
import primitives.OptionalCap

## Microblog Feed.
##
## Features:
## - Short-form posts (enforcing <= 280 Unicode scalar cap), replies, and quote
##   posts with source digests.
## - Polls with multi-option vote tallies.
## - Viewer petnames overriding self-claimed display names (#9128).
## - ATProto DID/handle verification state with monotonic revision checks.
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.
## - Challenge mode (`challenge`): a 6-round quiz derived from this app's own
##   commands/behaviour. GOAL: win >=4/6 to bank the score and advance a
##   level; clear Lv5 to champion. The seed + attempt number pick 6 of 12
##   questions and rotate answer positions, so layouts are not memorisable
##   and restarting rerolls them. Higher levels pay more but hints/wrong
##   answers cost more and Lv4-5 have 2 lives. A loss retries the same level
##   without banking; exiting preserves level/banked. The view/HUD declare a
##   verbatim, state-aware `Buttons:` row (only currently-valid commands,
##   exactly as typed) for the default-controls deck; the text box / Quake
##   terminal accept the same commands. Idle records/snapshots are
##   byte-identical to the pre-existing format; legacy snapshots restore
##   exactly and challenge fields are additive.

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
    local_only : Bool,
    refused_caps : List(Str),
    posts : List(Post),
    polls : List(Poll),
    petnames : List(Petname),
    identities : List(AtprotoIdentity),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
    seed : U64,
    challenge_attempt : U64,
    challenge_hints : U64,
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

offline_seed : U64
offline_seed = 18446744073709551615

init : U64 -> Model
init = |seed| {
    local_only: seed == offline_seed,
    refused_caps: [],
    posts: [],
    polls: [],
    petnames: [],
    identities: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY microblog posts=0",
    # Normalised so snapshots round-trip the seed exactly in a bounded field.
    seed: if seed == offline_seed { 0 } else { seed % 1000003 },
    challenge_attempt: 0,
    challenge_hints: 0,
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
    } else if ev == "1" or ev == "2" or ev == "3" or ev == "4" {
        apply_line_cmd({ ..model, events: model.events + 1, last_participant: pid, last_payload: ev }, ev)
    } else {
        Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })
    }

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    result = if kind == "post" or kind == "reply" or kind == "quote" {
        reply_to = RocJson.get_string_or(doc, "reply_to", "")
        quote_of = RocJson.get_string_or(doc, "quote_of", "")
        if (kind == "reply" and reply_to == "") or (kind == "quote" and quote_of == "") {
            { ..model, outcome: "bad_args" }
        } else {
            add_post(
                model,
                RocJson.get_string_or(doc, "id", ""),
                RocJson.get_string_or(doc, "author", ""),
                RocJson.get_string_or(doc, "body", ""),
                reply_to,
                quote_of,
            )
        }
    } else if kind == "poll" {
        q = RocJson.get_string_or(doc, "question", "")
        opts = List.map(RocJson.get_array_or(doc, "options", []), |v| { label: as_str_or_empty(v), votes: 0 })
        if q == "" or List.len(opts) < 2 or List.any(opts, |o| o.label == "") {
            { ..model, outcome: "bad_args" }
        } else {
            pid_str = "poll-${U64.to_str(List.len(model.polls) + 1)}"
            { ..model, polls: List.append(model.polls, { id: pid_str, question: q, options: opts }), outcome: "poll-created" }
        }
    } else if kind == "vote" {
        vote_poll(model, RocJson.get_string_or(doc, "poll_id", ""), RocJson.get_number_u64_or(doc, "option", 0))
    } else if kind == "petname" {
        set_petname(model, RocJson.get_string_or(doc, "viewer", ""), RocJson.get_string_or(doc, "target_did", ""), RocJson.get_string_or(doc, "petname", ""))
    } else if kind == "challenge" {
        arg = RocJson.get_string_or(doc, "arg", "")
        if arg == "off" {
            exit_challenge(model)
        } else if arg != "" {
            err_unknown(model)
        } else if model.challenge_active or model.challenge_over {
            # Never restart from here: that would wipe banked score/level.
            { ..model, stdio_reply: hud_text(model) }
        } else {
            start_saved_challenge(model)
        }
    } else if kind == "answer" {
        if model.challenge_active or model.challenge_over {
            answer_challenge(model, RocJson.get_digits_u64_or(doc, "answer", 19, RocJson.get_digits_u64_or(doc, "n", 19, 0)))
        } else {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) ${button_row(model)}" }
        }
    } else if kind == "hint" {
        if model.challenge_active or model.challenge_over {
            hint_challenge(model)
        } else {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) ${button_row(model)}" }
        }
    } else if kind == "next" {
        if model.challenge_active or model.challenge_over {
            next_challenge(model)
        } else {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) ${button_row(model)}" }
        }
    } else if kind == "reset" {
        reset_model(model)
    } else if kind == "verify_did" or kind == "atproto_verify" {
        verify_atproto(model, RocJson.get_string_or(doc, "did", ""), RocJson.get_string_or(doc, "handle", ""), RocJson.get_number_u64_or(doc, "rev", 0), RocJson.get_bool_or(doc, "sig_valid", Bool.False))
    } else {
        err_unknown(model)
    }
    # Domain JSON during a run reports its outcome plus the live HUD/buttons
    # instead of leaving a stale challenge reply in place.
    if (model.challenge_active or model.challenge_over) and kind != "challenge" and kind != "answer" and kind != "hint" and kind != "next" and kind != "reset" {
        { ..result, stdio_reply: "${result.outcome} ${hud_text(result)}" }
    } else {
        result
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
    result = apply_line_inner(model, raw_line)
    # Domain commands during a run keep working, but their reply carries the
    # live HUD + verbatim Buttons row so the deck never goes stale.
    if (model.challenge_active or model.challenge_over) and (result.challenge_active or result.challenge_over) and !Str.contains(result.stdio_reply, "Buttons:") {
        { ..result, stdio_reply: "${result.stdio_reply} ${hud_text(result)}" }
    } else {
        result
    }
}

# Junk input never mutates domain/challenge state: exact argument counts are
# required for control commands, and failures reply ERR with the live HUD.
apply_line_inner : Model, Str -> Model
apply_line_inner = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    arg0 = Line.arg(cmd, 0) ?? ""
    arg1 = Line.arg(cmd, 1) ?? ""
    arg2 = Line.arg(cmd, 2) ?? ""
    if cmd.command == "challenge" {
        if arg0 == "off" and arg1 == "" {
            exit_challenge(model)
        } else if arg0 == "" {
            if model.challenge_active or model.challenge_over {
                # Never restart from here: that would wipe banked score/level.
                { ..model, stdio_reply: hud_text(model) }
            } else {
                start_saved_challenge(model)
            }
        } else {
            err_unknown(model)
        }
    } else if cmd.command == "help" {
        if arg0 != "" {
            err_unknown(model)
        } else if model.challenge_active or model.challenge_over {
            { ..model, stdio_reply: "${challenge_help} ${hud_text(model)}" }
        } else {
            { ..model, stdio_reply: "COMMANDS: post <text> | reply <id> <text> | quote <id> <text> | petname <did> <name> | verify <did> <handle> | timeline | challenge | answer <n> | 1-4 | hint | next | challenge off | reset | quit. ${challenge_help} ${button_row(model)}" }
        }
    } else if (model.challenge_active or model.challenge_over) and cmd.command == "quit" {
        if arg0 == "" { exit_challenge(model) } else { err_unknown(model) }
    } else if model.challenge_active and !model.challenge_over and cmd.command == "answer" {
        if arg0 != "" and arg1 == "" { answer_challenge(model, parse_choice(arg0)) } else { err_unknown(model) }
    } else if model.challenge_active and !model.challenge_over and (cmd.command == "1" or cmd.command == "2" or cmd.command == "3" or cmd.command == "4") {
        if arg0 == "" { answer_challenge(model, parse_choice(cmd.command)) } else { err_unknown(model) }
    } else if cmd.command == "answer" or cmd.command == "hint" or cmd.command == "next" {
        if !model.challenge_active and !model.challenge_over {
            { ..model, outcome: "challenge-inactive", stdio_reply: "ERR: no_challenge (type challenge to start) ${button_row(model)}" }
        } else if cmd.command == "hint" and arg0 == "" {
            hint_challenge(model)
        } else if cmd.command == "next" and arg0 == "" {
            next_challenge(model)
        } else if cmd.command == "answer" and arg0 != "" and arg1 == "" {
            answer_challenge(model, parse_choice(arg0))
        } else {
            err_unknown(model)
        }
    } else match cmd.command {
        "" => if model.challenge_active or model.challenge_over { { ..model, stdio_reply: hud_text(model) } } else { model }
        "quit" => if arg0 == "" { { ..model, outcome: "quit", stdio_reply: "BYE" } } else { err_unknown(model) }
        "post" => {
            body = tail_after_first_space(cmd.raw)
            m1 = add_post(model, "", "guest", body, "", "")
            if m1.outcome == "posted" {
                { ..m1, stdio_reply: "POSTED outcome=${m1.outcome} count=${U64.to_str(List.len(m1.posts))}" }
            } else {
                { ..m1, stdio_reply: "ERR: post outcome=${m1.outcome} count=${U64.to_str(List.len(m1.posts))}" }
            }
        }
        "reply" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            m1 = add_post(model, "", "guest", sp.rest, sp.first, "")
            if m1.outcome == "posted" {
                { ..m1, stdio_reply: "REPLIED target=${sp.first} outcome=${m1.outcome}" }
            } else {
                { ..m1, stdio_reply: "ERR: reply target=${sp.first} outcome=${m1.outcome}" }
            }
        }
        "quote" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            m1 = add_post(model, "", "guest", sp.rest, "", sp.first)
            if m1.outcome == "posted" {
                { ..m1, stdio_reply: "QUOTED target=${sp.first} outcome=${m1.outcome}" }
            } else {
                { ..m1, stdio_reply: "ERR: quote target=${sp.first} outcome=${m1.outcome}" }
            }
        }
        "petname" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            m1 = set_petname(model, "guest", sp.first, sp.rest)
            if m1.outcome == "petname-set" {
                { ..m1, stdio_reply: "PETNAME did=${sp.first} name=${sp.rest}" }
            } else {
                { ..m1, stdio_reply: "ERR: petname outcome=${m1.outcome}" }
            }
        }
        "verify" => {
            if arg0 == "" or arg1 == "" or arg2 != "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: verify outcome=bad_args" }
            } else {
                m1 = verify_atproto(model, arg0, arg1, 1, Bool.True)
                if m1.outcome == "atproto-verified" {
                    { ..m1, stdio_reply: "VERIFIED did=${arg0} handle=${arg1} outcome=${m1.outcome}" }
                } else {
                    { ..m1, stdio_reply: "ERR: verify did=${arg0} handle=${arg1} outcome=${m1.outcome}" }
                }
            }
        }
        "timeline" => if arg0 == "" { { ..model, stdio_reply: "TIMELINE posts=${U64.to_str(List.len(model.posts))} identities=${U64.to_str(List.len(model.identities))}" } } else { err_unknown(model) }
        "list" => if arg0 == "" { { ..model, stdio_reply: "TIMELINE posts=${U64.to_str(List.len(model.posts))} identities=${U64.to_str(List.len(model.identities))}" } } else { err_unknown(model) }
        "reset" => if arg0 == "" { reset_model(model) } else { err_unknown(model) }
        _ => err_unknown(model)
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
    } else if reply_to != "" and quote_of != "" {
        { ..model, outcome: "bad_args" }
    } else if raw_id != "" and List.any(model.posts, |p| p.id == raw_id) {
        { ..model, outcome: "duplicate-id" }
    } else if reply_to != "" and !List.any(model.posts, |p| p.id == reply_to) {
        { ..model, outcome: "unknown-target" }
    } else if quote_of != "" and !List.any(model.posts, |p| p.id == quote_of) {
        { ..model, outcome: "unknown-target" }
    } else {
        seq = List.len(model.posts) + 1
        pid_str = if raw_id == "" { "tw-${U64.to_str(seq)}" } else { raw_id }
        if List.any(model.posts, |p| p.id == pid_str) {
            { ..model, outcome: "duplicate-id" }
        } else {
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
}

vote_poll : Model, Str, U64 -> Model
vote_poll = |model, poll_id, opt_idx| {
    valid = List.any(model.polls, |p| p.id == poll_id and opt_idx < List.len(p.options))
    if !valid {
        { ..model, outcome: "bad_args" }
    } else {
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
    if !Str.starts_with(did, "did:") or List.len(Str.to_utf8(did)) <= 4 or handle == "" or rev == 0 or !sig_valid {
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
        [Ui.note("Timeline is empty. Compose a post.")]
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
    # Form buttons/actions mirror the verbatim Buttons row exactly (plus the
    # compose-field "post" submit, which is not a deck command on its own).
    cmds = commands_for(model)
    form_items = List.concat(
        [Ui.field("text", "What is happening?", "body", ""), Ui.button("post", "post")],
        List.map(cmds, |c| Ui.button(c, c)),
    )
    actions = List.concat(
        [Ui.action("post", "compose_post", "post")],
        List.map(cmds, |c| Ui.action(c, "compose_post", c)),
    )
    doc = Ui.doc(
        "Microblog Feed",
        Ui.document([
            Ui.page("Microblog Feed", [
                Ui.note(button_row(model)),
                Ui.form("compose_post", form_items),
                Ui.section("Challenge", challenge_cards(model)),
                Ui.section("Timeline", post_cards),
                Ui.section("ATProto Verified Identities", [Ui.list("unordered", id_items)]),
                Ui.status_bar_text(
                    "microblog",
                    "posts=${U64.to_str(List.len(model.posts))} petnames=${U64.to_str(List.len(model.petnames))} dids=${U64.to_str(List.len(model.identities))} outcome=${model.outcome}",
                ),
            ]),
        ]),
        actions,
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
        "{\"v\":1,\"subscribe\":[\"feed\"],\"requests\":[]}"
    }

records : Model -> Str
records = |model| {
    p_j = Str.join_with(List.map(model.posts, encode_post_record), ",")
    pet_j = Str.join_with(List.map(model.petnames, encode_petname), ",")
    id_j = Str.join_with(List.map(model.identities, encode_identity), ",")
    correct_suffix = if model.challenge_set == 0 { "" } else { ",\"correct\":${U64.to_str(model.challenge_correct)},\"attempt\":${U64.to_str(model.challenge_attempt)},\"hints\":${U64.to_str(model.challenge_hints)}" }
    active_str = if model.challenge_active { "true" } else { "false" }
    trefs = microblog_transclude_refs(model)
    trefs_suffix = if List.is_empty(trefs) { "" } else { ",\"transclude_refs\":[${Str.join_with(List.map(trefs, Line.json_quote), ",")}]" }
    "{\"app_id\":\"microblog\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"posts\":[${p_j}],\"petnames\":[${pet_j}],\"identities\":[${id_j}]${trefs_suffix},\"challenge\":{\"active\":${active_str},\"set\":${U64.to_str(model.challenge_set)},\"round\":${U64.to_str(model.challenge_round)},\"score\":${I64.to_str(model.challenge_score)},\"banked\":${I64.to_str(model.challenge_banked)},\"tries\":${U64.to_str(model.challenge_tries)},\"streak\":${U64.to_str(model.challenge_streak)}${correct_suffix}}}"
}

encode_post_record : Post -> Str
encode_post_record = |p| "{\"id\":${Line.json_quote(p.id)},\"uri\":${Line.json_quote(post_uri(p.id))},\"author\":${Line.json_quote(p.author)},\"body\":${Line.json_quote(p.body)},\"reply_to\":${Line.json_quote(p.reply_to)},\"quote_of\":${Line.json_quote(p.quote_of)},\"seq\":${U64.to_str(p.seq)}}"

encode_post : Post -> Str
encode_post = |p| "{\"id\":${Line.json_quote(p.id)},\"author\":${Line.json_quote(p.author)},\"body\":${Line.json_quote(p.body)},\"reply_to\":${Line.json_quote(p.reply_to)},\"quote_of\":${Line.json_quote(p.quote_of)},\"seq\":${U64.to_str(p.seq)}}"

encode_petname : Petname -> Str
encode_petname = |p| "{\"viewer\":${Line.json_quote(p.viewer)},\"target_did\":${Line.json_quote(p.target_did)},\"petname\":${Line.json_quote(p.petname)}}"

encode_identity : AtprotoIdentity -> Str
encode_identity = |i| "{\"did\":${Line.json_quote(i.did)},\"handle\":${Line.json_quote(i.handle)},\"verified\":${if i.verified { "true" } else { "false" }},\"rev\":${U64.to_str(i.rev)}}"

snapshot : Model -> Str
snapshot = |model| {
    mode_field = if model.local_only { ",\"local_only\":true" } else { "" }
    p_j = Str.join_with(List.map(model.posts, encode_post), ",")
    pet_j = Str.join_with(List.map(model.petnames, encode_petname), ",")
    id_j = Str.join_with(List.map(model.identities, encode_identity), ",")
    base = "{\"v\":\"TW1\"${mode_field},\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"posts\":[${p_j}],\"petnames\":[${pet_j}],\"identities\":[${id_j}]"
    hint_str = if model.challenge_hint_used { "true" } else { "false" }
    active_str = if model.challenge_active { "true" } else { "false" }
    over_str = if model.challenge_over { "true" } else { "false" }
    won_str = if model.challenge_won { "true" } else { "false" }
    reply = if model.challenge_active or model.challenge_over { hud_text(model) } else { model.stdio_reply }
    if model.challenge_set == 0 and model.seed == 0 and model.challenge_attempt == 0 {
        # Legacy TW1 form, byte-identical.
        Str.concat(base, "}")
    } else {
        "${base},\"ch_set\":${U64.to_str(model.challenge_set)},\"ch_round\":${U64.to_str(model.challenge_round)},\"ch_score\":${Line.json_quote(I64.to_str(model.challenge_score))},\"ch_banked\":${Line.json_quote(I64.to_str(model.challenge_banked))},\"ch_tries\":${U64.to_str(model.challenge_tries)},\"ch_streak\":${U64.to_str(model.challenge_streak)},\"ch_hint\":${hint_str},\"ch_active\":${active_str},\"ch_correct\":${U64.to_str(model.challenge_correct)},\"ch_over\":${over_str},\"ch_won\":${won_str},\"ch_msg\":${Line.json_quote(model.challenge_msg)},\"ch_seed\":${U64.to_str(model.seed)},\"ch_attempt\":${U64.to_str(model.challenge_attempt)},\"ch_hints\":${U64.to_str(model.challenge_hints)},\"sr\":${Line.json_quote(reply)}}"
    }
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "TW1" {
            init(0)
        } else {
            # Sanitise domain rows: forged/duplicate/oversize entries are
            # dropped, seq is reassigned by position (as appends produce).
            raw_posts = List.map(RocJson.get_array_or(doc, "posts", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                author: RocJson.get_string_or(i, "author", ""),
                body: RocJson.get_string_or(i, "body", ""),
                reply_to: RocJson.get_string_or(i, "reply_to", ""),
                quote_of: RocJson.get_string_or(i, "quote_of", ""),
                seq: RocJson.get_number_u64_or(i, "seq", 0),
            })
            posts = List.fold(raw_posts, [], |acc, post| {
                scalars = utf8_scalar_count(Str.to_utf8(post.body))
                if post.id == "" or scalars == 0 or scalars > 280 or List.any(acc, |p| p.id == post.id) or (post.reply_to != "" and post.quote_of != "") or (post.reply_to != "" and !List.any(acc, |p| p.id == post.reply_to)) or (post.quote_of != "" and !List.any(acc, |p| p.id == post.quote_of)) {
                    acc
                } else {
                    List.append(acc, { ..post, author: if post.author == "" { "anon" } else { post.author }, seq: List.len(acc) + 1 })
                }
            })
            raw_petnames = List.map(RocJson.get_array_or(doc, "petnames", []), |i| {
                viewer: RocJson.get_string_or(i, "viewer", ""),
                target_did: RocJson.get_string_or(i, "target_did", ""),
                petname: RocJson.get_string_or(i, "petname", ""),
            })
            petnames = List.fold(raw_petnames, [], |acc, entry| {
                if entry.viewer == "" or entry.target_did == "" or entry.petname == "" or List.any(acc, |p| p.viewer == entry.viewer and p.target_did == entry.target_did) {
                    acc
                } else {
                    List.append(acc, entry)
                }
            })
            raw_identities = List.map(RocJson.get_array_or(doc, "identities", []), |i| {
                did: RocJson.get_string_or(i, "did", ""),
                handle: RocJson.get_string_or(i, "handle", ""),
                verified: RocJson.get_bool_or(i, "verified", Bool.False),
                rev: RocJson.get_number_u64_or(i, "rev", 0),
            })
            identities = List.fold(raw_identities, [], |acc, entry| {
                if !Str.starts_with(entry.did, "did:") or List.len(Str.to_utf8(entry.did)) <= 4 or entry.handle == "" or !entry.verified or entry.rev == 0 or List.any(acc, |i| i.did == entry.did) {
                    acc
                } else {
                    List.append(acc, entry)
                }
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
            ch_hint = RocJson.get_bool_or(doc, "ch_hint", Bool.False)
            ch_msg = RocJson.get_string_or(doc, "ch_msg", "")
            # Additive fields; absent in legacy / earlier challenge snapshots.
            ch_seed = RocJson.get_digits_u64_or(doc, "ch_seed", 19, 0)
            attempt_raw = RocJson.get_digits_u64_or(doc, "ch_attempt", 19, 0)
            ch_attempt = if attempt_raw == 0 and ch_set >= 1 { 1 } else { attempt_raw }
            hints_raw = RocJson.get_digits_u64_or(doc, "ch_hints", 19, 999)
            ch_hints = if hints_raw == 999 { if ch_hint { 1 } else { 0 } } else { hints_raw }
            # Challenge state must be internally consistent and in range, or
            # the whole challenge is dropped (domain rows above survive):
            # level 1-5, rounds/correct/wrongs/lives agree, won iff a full
            # 6 rounds with >=4 correct, score/banked within reachable caps,
            # and no forged banner text in the message.
            lives = lives_for(ch_set)
            played = if ch_round == 0 { 0 } else { ch_round - 1 }
            wrongs_ok = played >= ch_correct and ch_tries + (played - ch_correct) == lives
            state_ok = if ch_set == 0 {
                !ch_active and !ch_over and ch_round == 0 and ch_correct == 0 and ch_streak == 0 and !ch_hint and !ch_won and ch_score.value == 0 and ch_banked.value == 0
            } else if !ch_active and !ch_over {
                # Saved progression between runs (after challenge off).
                ch_round == 0 and ch_correct == 0 and ch_streak == 0 and !ch_hint and !ch_won and ch_score.value == 0 and ch_tries == lives
            } else if ch_active and !ch_over {
                ch_round >= 1 and ch_round <= 6 and wrongs_ok and ch_tries >= 1 and ch_streak <= ch_correct and !ch_won
            } else if ch_active and ch_over {
                ch_round >= 2 and ch_round <= 7 and wrongs_ok and ch_streak <= ch_correct and (ch_round == 7 or ch_tries == 0) and ch_won == (ch_round == 7 and ch_correct >= 4)
            } else {
                Bool.False
            }
            wrongs = if played >= ch_correct { played - ch_correct } else { 0 }
            min_score = (ch_correct * 100).to_i64_wrap() - (ch_hints * 125).to_i64_wrap() - (wrongs * 100).to_i64_wrap()
            score_ok = ch_score.ok and ch_banked.ok and ch_banked.value >= 0 and ch_banked.value <= 99999 and ch_score.value >= min_score and ch_score.value <= (ch_correct * 725).to_i64_wrap() and (ch_correct > 0 or ch_score.value <= 0)
            hints_ok = ch_hints <= 6 and ch_hints <= played + (if ch_hint { 1 } else { 0 }) and (!ch_hint or ch_hints >= 1)
            msg_ok = !Str.contains(ch_msg, "***") and !Str.contains(ch_msg, "Grade:") and List.len(Str.to_utf8(ch_msg)) <= 200
            ch_valid = ch_set <= 5 and ch_correct <= 6 and ch_streak <= 6 and ch_seed <= 1000002 and ch_attempt <= 1000000 and state_ok and score_ok and hints_ok and msg_ok
            sr = RocJson.get_string_or(doc, "sr", "")
            outcome_raw = RocJson.get_string_or(doc, "outcome", "")
            restored = {
                posts: posts,
                polls: [],
                petnames: petnames,
                identities: identities,
                local_only: RocJson.get_bool_or(doc, "local_only", Bool.False),
                refused_caps: [],
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: if ch_valid or !Str.starts_with(outcome_raw, "challenge-") { outcome_raw } else { "restored" },
                stdio_reply: "",
                seed: if ch_seed <= 1000002 { ch_seed } else { 0 },
                challenge_attempt: if ch_attempt <= 1000000 { ch_attempt } else { 0 },
                challenge_hints: if ch_valid { ch_hints } else { 0 },
                challenge_active: ch_valid and ch_active,
                challenge_set: if ch_valid { ch_set } else { 0 },
                challenge_round: if ch_valid { ch_round } else { 0 },
                challenge_score: if ch_valid { ch_score.value } else { 0 },
                challenge_banked: if ch_valid { ch_banked.value } else { 0 },
                challenge_tries: if ch_valid { ch_tries } else { 3 },
                challenge_streak: if ch_valid { ch_streak } else { 0 },
                challenge_hint_used: ch_valid and ch_hint,
                challenge_correct: if ch_valid { ch_correct } else { 0 },
                challenge_over: ch_valid and ch_over,
                challenge_won: ch_valid and ch_over and ch_won,
                challenge_msg: if ch_valid { ch_msg } else { "" },
            }
            # The reply is derived, not trusted: a forged snapshot cannot
            # resurrect a fake banner/HUD through the stored reply.
            reply = if restored.challenge_active or restored.challenge_over {
                hud_text(restored)
            } else if sr != "" and !Str.contains(sr, "***") and !Str.contains(sr, "CHALLENGE WON") and !Str.contains(sr, "Grade:") {
                sr
            } else {
                "READY microblog"
            }
            { ..restored, stdio_reply: reply }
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
# 6 rounds drawn from a 12-question pool about this app's own behaviour.
# GOAL: win >=4/6 to bank the score and advance a level; clear Lv5 to
# champion. Correct: round points (100/150/200/250/300/400) + 50 per extra
# level + 25 per current streak. Wrong: -1 life and -25 per extra level.
# Hint: -25 per level, once per round. Lives: 3 (2 at Lv4-5). A loss
# retries the same level without banking (no escalating punishment, no
# negative bank); exiting preserves level/banked, so neither quitting nor
# restarting farms an easier level. Seed + attempt choose the questions
# and rotate answer positions, so layouts differ per session/attempt and
# cannot be memorised by position. Idle state (never played, seed 0) adds
# nothing to records or snapshots, so both stay byte-identical to the
# pre-existing format.

challenge_help = "Challenge GOAL: win at least 4/6 to bank your score and advance a level; clear Lv5 to champion. challenge starts/resumes a run, answer <n> or bare 1-4 answers, hint costs 25 per level once per round, a wrong answer costs 1 life (3 lives, 2 at Lv4-5) and 25 per extra level, next after a win banks into the next level, next after a loss retries the same level without banking, challenge off or quit exits keeping your level and banked score, reset is locked during a run. The Buttons row lists the exact commands valid right now."

challenge_questions : List(Question)
challenge_questions = [
    {
        prompt: "What is the maximum post length this app accepts?",
        options: ["140 Unicode scalars", "280 Unicode scalars", "500 Unicode scalars", "1000 Unicode scalars"],
        answer: 2,
        hint: "One scalar over the cap is refused-oversize; think classic tweet length, doubled.",
    },
    {
        prompt: "A post with an empty id auto-generates which id form?",
        options: ["tw-<seq>", "post-<seq>", "tweet-<seq>", "id-<seq>"],
        answer: 1,
        hint: "The prefix is this app's two-letter shorthand, then the sequence number.",
    },
    {
        prompt: "ATProto verification rejects a DID unless it starts with which prefix (and the signature is valid)?",
        options: ["did:plc: only", "@", "did:", "https://"],
        answer: 3,
        hint: "Any DID method is allowed; the check is on the scheme before the method.",
    },
    {
        prompt: "A JSON poll command assigns the new poll which id?",
        options: ["poll-0 always", "the question text", "tw-<seq>", "poll-<n> where n is the poll count plus 1"],
        answer: 4,
        hint: "Ids are 1-based, like post sequence numbers.",
    },
    {
        prompt: "Verifying a known DID again with a rev that is not strictly increasing gives which outcome?",
        options: ["atproto-verified", "atproto-non-monotonic-rev", "atproto-rejected", "bad_args"],
        answer: 2,
        hint: "Revisions must move forward only; a stale rev is named for that monotonicity rule.",
    },
    {
        prompt: "Which statement about snapshot/restore in this app is true?",
        options: ["Polls are restored from the snapshot", "Petnames are dropped on restore", "The snapshot version is TW2", "Polls reset to empty on restore (they are not serialized)"],
        answer: 4,
        hint: "Posts, petnames and identities round-trip under the current version; one JSON-only feature does not.",
    },
    {
        prompt: "A JSON post with an empty author is stored under which author name?",
        options: ["guest", "anon", "unknown", "did:anon"],
        answer: 2,
        hint: "The line CLI posts as guest explicitly; the empty-author fallback is a shorter generic name.",
    },
    {
        prompt: "A viewer petname overrides what in the timeline view?",
        options: ["The post body", "The self-claimed display name", "The DID itself", "The identity rev"],
        answer: 2,
        hint: "Petnames are per-viewer labels for people, not edits to their posts or identifiers.",
    },
    {
        prompt: "A JSON vote names its poll option by which index?",
        options: ["1-based", "0-based", "By label text", "By vote count"],
        answer: 2,
        hint: "The first option is addressed by the smallest index programmers usually start from.",
    },
    {
        prompt: "An unknown line command replies with what?",
        options: ["BYE", "READY microblog", "ERR: unknown_command", "TIMELINE"],
        answer: 3,
        hint: "Failures in this CLI start with an error prefix naming the problem.",
    },
    {
        prompt: "A quote post stores its target in which field?",
        options: ["reply_to", "quote_of", "petname", "rev"],
        answer: 2,
        hint: "Replies and quotes have separate target fields; the name says which is which.",
    },
    {
        prompt: "ATProto verification requires a rev of at least what?",
        options: ["0", "1", "5", "280"],
        answer: 2,
        hint: "Revision zero is treated as no revision at all and rejected.",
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

lives_for : U64 -> U64
lives_for = |level| if level >= 4 { 2 } else { 3 }

hint_cost : U64 -> I64
hint_cost = |level| (25 * (if level == 0 { 1 } else { level })).to_i64_wrap()

wrong_penalty : U64 -> I64
wrong_penalty = |level| if level <= 1 { 0 } else { (25 * (level - 1)).to_i64_wrap() }

round_points : U64 -> U64
round_points = |round| match round {
    1 => 100
    2 => 150
    3 => 200
    4 => 250
    5 => 300
    _ => 400
}

# Bounded hash of (seed, attempt, level, round): picks the question subset
# and per-round answer rotation. Inputs are reduced first so the multiply
# cannot overflow U64.
layout_hash : Model, U64 -> U64
layout_hash = |model, round| {
    key = (model.seed % 1009) + (model.challenge_attempt % 101) * 101 + model.challenge_set * 1009 + round * 10007
    (key * 2654435761) % 1000003
}

question_for : Model, U64 -> Question
question_for = |model, round| {
    fallback = { prompt: "", options: ["", "", "", ""], answer: 1, hint: "" }
    base = layout_hash(model, 0) % 12
    step = match layout_hash(model, 77) % 3 {
        0 => 5
        1 => 7
        _ => 11
    }
    idx = (base + step * (if round == 0 { 0 } else { round - 1 })) % 12
    List.get(challenge_questions, idx) ?? fallback
}

shift_for : Model, U64 -> U64
shift_for = |model, round| layout_hash(model, round) % 4

correct_pos : Question, U64 -> U64
correct_pos = |q, shift| if q.answer > shift { q.answer - shift } else { q.answer + 4 - shift }

option_at : Question, U64, U64 -> Str
option_at = |q, pos, shift| {
    idx = if pos + shift > 4 { pos + shift - 4 } else { pos + shift }
    List.get(q.options, idx - 1) ?? ""
}

# S/A by correct count; B/C split a 4/6 win by score (threshold rises with
# level pay), so every grade is reachable at every level.
challenge_grade : U64, U64, I64 -> Str
challenge_grade = |level, correct, score| {
    threshold = if level <= 1 { 800 } else { 800 + (200 * (level - 1)).to_i64_wrap() }
    if correct >= 6 { "S" } else if correct == 5 { "A" } else if score >= threshold { "B" } else { "C" }
}

# Verbatim, state-aware deck commands: exactly as typed, only currently
# valid. Hint disappears once spent; next appears only after game over;
# reset only while idle; answers only while a question is live.
commands_for : Model -> List(Str)
commands_for = |model|
    if model.challenge_over {
        ["next", "challenge off", "help"]
    } else if model.challenge_active {
        if model.challenge_hint_used {
            ["answer 1", "answer 2", "answer 3", "answer 4", "help", "challenge off"]
        } else {
            ["answer 1", "answer 2", "answer 3", "answer 4", "hint", "help", "challenge off"]
        }
    } else {
        ["challenge", "timeline", "help", "reset"]
    }

button_row : Model -> Str
button_row = |model| "Buttons: ${Str.join_with(List.map(commands_for(model), |c| "[${c}]"), " ")}"

err_unknown : Model -> Model
err_unknown = |model|
    if model.challenge_active or model.challenge_over {
        { ..model, stdio_reply: "ERR: unknown_command ${hud_text(model)}" }
    } else {
        { ..model, stdio_reply: "ERR: unknown_command" }
    }

idle_line : Model -> Str
idle_line = |model| {
    level = if model.challenge_set == 0 { 1 } else { model.challenge_set }
    "GOAL: win 4/6 to bank and advance; clear Lv5 to champion. Level ${U64.to_str(level)}/5 Banked ${I64.to_str(model.challenge_banked)} Attempts ${U64.to_str(model.challenge_attempt)}"
}

hud_line : Model -> Str
hud_line = |model|
    if model.challenge_active or model.challenge_over {
        hud_core(model)
    } else {
        idle_line(model)
    }

hud_text : Model -> Str
hud_text = |model| "${hud_line(model)} ${button_row(model)}"

hud_core : Model -> Str
hud_core = |model| {
    shown_round = if model.challenge_round > 6 { 6 } else { model.challenge_round }
    head = "CHALLENGE Lv${U64.to_str(model.challenge_set)}/5 Round ${U64.to_str(shown_round)}/6 Score ${I64.to_str(model.challenge_score)} Banked ${I64.to_str(model.challenge_banked)} Lives ${U64.to_str(model.challenge_tries)} Streak ${U64.to_str(model.challenge_streak)} Correct ${U64.to_str(model.challenge_correct)}/6 GOAL: win 4/6 to bank and advance."
    remaining = if model.challenge_round >= 7 { 0 } else { 7 - model.challenge_round }
    danger = if model.challenge_over {
        ""
    } else if model.challenge_tries == 1 and model.challenge_correct + remaining == 4 {
        " DANGER: last life, must win every remaining round!"
    } else if model.challenge_tries == 1 {
        " DANGER: last life!"
    } else if model.challenge_correct >= 4 {
        " GOAL secured: finish the run to bank."
    } else {
        ""
    }
    msg = if model.challenge_msg == "" { "" } else { "${model.challenge_msg} " }
    if model.challenge_over {
        banner = if model.challenge_won {
            grade = challenge_grade(model.challenge_set, model.challenge_correct, model.challenge_score)
            next_step = if model.challenge_set >= 5 {
                "Type next to bank and start a champion season at Lv1, or challenge off to exit keeping level and banked."
            } else {
                "Type next to bank your score into Lv${U64.to_str(model.challenge_set + 1)}, or challenge off to exit keeping level and banked."
            }
            "*** CHALLENGE WON *** Grade: ${grade} Correct ${U64.to_str(model.challenge_correct)}/6 Score ${I64.to_str(model.challenge_score)} Lives left ${U64.to_str(model.challenge_tries)}. ${next_step}"
        } else {
            "*** CHALLENGE LOST *** Correct ${U64.to_str(model.challenge_correct)}/6 (need 4) Score ${I64.to_str(model.challenge_score)} (not banked). Type next to retry Lv${U64.to_str(model.challenge_set)}, or challenge off to exit keeping level and banked."
        }
        "${msg}${head} ${banner}"
    } else {
        q = question_for(model, model.challenge_round)
        shift = shift_for(model, model.challenge_round)
        o1 = option_at(q, 1, shift)
        o2 = option_at(q, 2, shift)
        o3 = option_at(q, 3, shift)
        o4 = option_at(q, 4, shift)
        "${msg}${head}${danger} Q${U64.to_str(model.challenge_round)}: ${q.prompt} 1) ${o1} 2) ${o2} 3) ${o3} 4) ${o4}"
    }
}

reset_model : Model -> Model
reset_model = |model|
    if model.challenge_active or model.challenge_over {
        # Locked during a run: reset must not wipe posts/banked or reroll a
        # live layout. Exit first (progress is kept), then reset if wanted.
        { ..model, outcome: "reset-locked", stdio_reply: "ERR: reset_locked (challenge off first) ${hud_text(model)}" }
    } else {
        m1 = { ..init(model.seed), local_only: model.local_only, challenge_attempt: model.challenge_attempt, outcome: "reset" }
        { ..m1, stdio_reply: "RESET microblog posts=0. ${challenge_help} ${button_row(m1)}" }
    }

start_saved_challenge : Model -> Model
start_saved_challenge = |model| {
    level = if model.challenge_set == 0 { 1 } else { model.challenge_set }
    start_challenge(model, level, model.challenge_banked)
}

start_challenge : Model, U64, I64 -> Model
start_challenge = |model, level, banked| {
    m1 = {
        ..model,
        outcome: "challenge-started",
        challenge_attempt: model.challenge_attempt + 1,
        challenge_hints: 0,
        challenge_active: Bool.True,
        challenge_set: level,
        challenge_round: 1,
        challenge_score: 0,
        challenge_banked: banked,
        challenge_tries: lives_for(level),
        challenge_streak: 0,
        challenge_hint_used: Bool.False,
        challenge_correct: 0,
        challenge_over: Bool.False,
        challenge_won: Bool.False,
        challenge_msg: "Challenge started! GOAL: win 4/6 to bank and advance; clear Lv5 to champion. Lives ${U64.to_str(lives_for(level))}, hint -${I64.to_str(hint_cost(level))}.",
    }
    { ..m1, stdio_reply: hud_text(m1) }
}

exit_challenge : Model -> Model
exit_challenge = |model| {
    m1 = {
        ..model,
        outcome: "challenge-off",
        challenge_active: Bool.False,
        challenge_round: 0,
        challenge_score: 0,
        challenge_tries: lives_for(model.challenge_set),
        challenge_streak: 0,
        challenge_hint_used: Bool.False,
        challenge_hints: 0,
        challenge_correct: 0,
        challenge_over: Bool.False,
        challenge_won: Bool.False,
        challenge_msg: "",
    }
    { ..m1, stdio_reply: "CHALLENGE_OFF ${idle_line(m1)} ${button_row(m1)}" }
}

answer_challenge : Model, U64 -> Model
answer_challenge = |model, n| {
    if model.challenge_over {
        { ..model, stdio_reply: hud_text(model) }
    } else if n < 1 or n > 4 {
        { ..model, outcome: "challenge-bad-answer", stdio_reply: "ERR: answer 1-4 ${hud_text(model)}" }
    } else {
        q = question_for(model, model.challenge_round)
        right = correct_pos(q, shift_for(model, model.challenge_round))
        if n == right {
            gained = (round_points(model.challenge_round) + (model.challenge_set - 1) * 50 + model.challenge_streak * 25).to_i64_wrap()
            advance({
                ..model,
                outcome: "challenge-correct",
                challenge_score: model.challenge_score + gained,
                challenge_streak: model.challenge_streak + 1,
                challenge_correct: model.challenge_correct + 1,
                challenge_msg: "Correct! +${I64.to_str(gained)}.",
            })
        } else {
            penalty = wrong_penalty(model.challenge_set)
            advance({
                ..model,
                outcome: "challenge-wrong",
                challenge_score: model.challenge_score - penalty,
                challenge_tries: if model.challenge_tries == 0 { 0 } else { model.challenge_tries - 1 },
                challenge_streak: 0,
                challenge_msg: if penalty > 0 { "Wrong. Correct answer was ${U64.to_str(right)}. -1 life, -${I64.to_str(penalty)}." } else { "Wrong. Correct answer was ${U64.to_str(right)}. -1 life." },
            })
        }
    }
}

advance : Model -> Model
advance = |model| {
    next_round = model.challenge_round + 1
    dead = model.challenge_tries == 0
    done = dead or next_round > 6
    # Completing all 6 rounds wins at >=4 even if the last life went on the
    # final round (otherwise 4/6 would be impossible at 2-life levels).
    won = next_round > 6 and model.challenge_correct >= 4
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
        q = question_for(model, model.challenge_round)
        cost = hint_cost(model.challenge_set)
        m1 = {
            ..model,
            outcome: "challenge-hint",
            challenge_score: model.challenge_score - cost,
            challenge_hint_used: Bool.True,
            challenge_hints: model.challenge_hints + 1,
            challenge_msg: "Hint (-${I64.to_str(cost)}): ${q.hint}",
        }
        { ..m1, stdio_reply: hud_text(m1) }
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    if !model.challenge_over {
        m1 = { ..model, outcome: "challenge-next", challenge_msg: "Answer the current question first." }
        { ..m1, stdio_reply: hud_text(m1) }
    } else if model.challenge_won {
        raw_banked = model.challenge_banked + model.challenge_score
        banked = if raw_banked > 99999 { 99999 } else if raw_banked < 0 { 0 } else { raw_banked }
        if model.challenge_set >= 5 {
            m1 = start_challenge(model, 1, banked)
            m2 = { ..m1, outcome: "challenge-next", challenge_msg: "Champion! Banked ${I64.to_str(model.challenge_score)} (total ${I64.to_str(banked)}). New season at Lv1." }
            { ..m2, stdio_reply: hud_text(m2) }
        } else {
            m1 = start_challenge(model, model.challenge_set + 1, banked)
            m2 = { ..m1, outcome: "challenge-next", challenge_msg: "Banked ${I64.to_str(model.challenge_score)} (total ${I64.to_str(banked)}). Harder run Lv${U64.to_str(model.challenge_set + 1)}: hints and wrong answers cost more${if model.challenge_set + 1 >= 4 { ", only 2 lives" } else { "" }}." }
            { ..m2, stdio_reply: hud_text(m2) }
        }
    } else {
        # Loss: retry the same level, score not banked, banked untouched.
        m1 = start_challenge(model, model.challenge_set, model.challenge_banked)
        m2 = { ..m1, outcome: "challenge-next", challenge_msg: "Retry Lv${U64.to_str(model.challenge_set)}: lost score was not banked, banked ${I64.to_str(model.challenge_banked)} kept. New layout." }
        { ..m2, stdio_reply: hud_text(m2) }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_active or model.challenge_over {
        [hud_line(model)]
    } else {
        [idle_line(model), challenge_help]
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
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { { value: acc.value * 10 + digit_i64(b), ok: acc.ok } } else { { value: acc.value, ok: Bool.False } })
    # Bounded length: reachable scores/banked fit in 6 digits; longer digit
    # strings are forged, not truncated into a plausible value.
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) and List.len(bytes) <= 6 }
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

## Challenge oracle: verbatim state-aware Buttons rows (idle / playing /
## hint-spent / game-over), GOAL in view, help leaks no answers, and the
## seed changes the layout.
expect {
    idle_view = view(init(0))
    playing = update(init(0), 1, "challenge")
    hinted = update(playing, 1, "hint")
    over = update(update(update(playing, 1, "answer 1"), 1, "answer 1"), 1, "answer 2")
    help_reply = update(init(0), 1, "help").stdio_reply
    Str.contains(idle_view, "Buttons: [challenge] [timeline] [help] [reset]")
        and Str.contains(idle_view, "GOAL: win 4/6")
        and !Str.contains(idle_view, "[hint]") and !Str.contains(idle_view, "[next]")
        and Str.contains(view(playing), "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [hint] [help] [challenge off]")
        and Str.contains(view(hinted), "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [help] [challenge off]")
        and over.challenge_over
        and Str.contains(view(over), "Buttons: [next] [challenge off] [help]")
        and Str.contains(help_reply, "GOAL") and !Str.contains(help_reply, "280") and !Str.contains(help_reply, "tw-")
        and update(init(1), 1, "challenge").stdio_reply != update(init(2), 1, "challenge").stdio_reply
}

## Challenge oracle: button-only win to completion (seed 0, attempt 1
## correct positions 4,2,1,3,4,2). Hint in round 2 costs 25 once (second
## hint free, hint button gone). Score: 100, hint to 75, +175, +250, +325,
## +400, +525 = 1750, grade S. `next` banks 1750 into harder Lv2 (first
## correct position is now 1, worth 100+50=150); existing posts survive.
expect {
    p1 = update(init(0), 1, "post Hello world")
    c1 = update(p1, 1, "challenge")
    c2 = update(c1, 1, "answer 4")
    h1 = update(c2, 1, "hint")
    h2 = update(h1, 1, "hint")
    c3 = update(h2, 1, "answer 2")
    c4 = update(c3, 1, "answer 1")
    c5 = update(c4, 1, "answer 3")
    c6 = update(c5, 1, "answer 4")
    c7 = update(c6, 1, "answer 2")
    n1 = update(c7, 1, "next")
    n2 = update(n1, 1, "answer 1")
    c1.challenge_active and c1.challenge_round == 1 and c1.challenge_attempt == 1
        and c2.challenge_score == 100
        and h1.challenge_score == 75 and h1.challenge_hint_used and h1.challenge_hints == 1 and h2.challenge_score == 75
        and c7.challenge_over and c7.challenge_won and c7.challenge_correct == 6
        and c7.challenge_score == 1750 and c7.challenge_tries == 3
        and List.len(c7.posts) == 1
        and Str.contains(c7.stdio_reply, "CHALLENGE WON")
        and Str.contains(c7.stdio_reply, "Grade: S")
        and Str.contains(c7.stdio_reply, "Buttons: [next] [challenge off] [help]")
        and n1.challenge_set == 2 and n1.challenge_round == 1 and !n1.challenge_over
        and n1.challenge_score == 0 and n1.challenge_banked == 1750 and n1.challenge_tries == 3
        and n2.challenge_correct == 1 and n2.challenge_score == 150
}

## Challenge oracle: button-only win at exactly 4/6 (first four correct =
## 850, grade B, 1 life left; same win with 4 hints = 750, grade C, so
## every grade is reachable); button-only loss by running out of lives
## (wrong 1,1,2 against positions 4,2,1) with DANGER at 1 life; `next`
## after a loss retries Lv1 without banking on a fresh layout (first
## correct position now 1); `challenge off`/`quit` exit keeping level;
## idle `quit` still says BYE and a bare digit while idle is unknown.
expect {
    w1 = update(init(0), 1, "challenge")
    w2 = update(w1, 1, "answer 4")
    w3 = update(w2, 1, "answer 2")
    w4 = update(w3, 1, "answer 1")
    w5 = update(w4, 1, "answer 3")
    w6 = update(w5, 1, "answer 1")
    w7 = update(w6, 1, "answer 1")
    g1 = update(update(w1, 1, "hint"), 1, "answer 4")
    g2 = update(update(g1, 1, "hint"), 1, "answer 2")
    g3 = update(update(g2, 1, "hint"), 1, "answer 1")
    g4 = update(update(g3, 1, "hint"), 1, "answer 3")
    g5 = update(update(g4, 1, "answer 1"), 1, "answer 1")
    l1 = update(init(0), 1, "challenge")
    l2 = update(l1, 1, "answer 1")
    l3 = update(l2, 1, "answer 1")
    l4 = update(l3, 1, "answer 2")
    l5 = update(l4, 1, "next")
    l6 = update(l5, 1, "answer 1")
    l7 = update(l6, 1, "challenge off")
    l8 = update(update(init(0), 1, "challenge"), 1, "quit")
    w7.challenge_over and w7.challenge_won and w7.challenge_correct == 4
        and w7.challenge_score == 850 and w7.challenge_tries == 1
        and Str.contains(w7.stdio_reply, "Grade: B")
        and g5.challenge_won and g5.challenge_score == 750
        and Str.contains(g5.stdio_reply, "Grade: C")
        and l2.challenge_tries == 2 and l3.challenge_tries == 1
        and Str.contains(l3.stdio_reply, "DANGER: last life, must win every remaining round!")
        and l4.challenge_over and !l4.challenge_won and l4.challenge_tries == 0
        and Str.contains(l4.stdio_reply, "CHALLENGE LOST")
        and l5.challenge_set == 1 and l5.challenge_round == 1 and l5.challenge_tries == 3 and l5.challenge_banked == 0
        and l6.challenge_correct == 1 and l6.challenge_score == 100
        and !l7.challenge_active and l7.challenge_set == 1 and !l8.challenge_active and l8.challenge_set == 1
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
    c2 = update(c1, 1, "answer 4")
    c3 = update(c2, 1, "hint")
    restored = restore(snapshot(c3))
    snapshot(init(0)) == "{\"v\":\"TW1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"outcome\":\"init\",\"posts\":[],\"petnames\":[],\"identities\":[]}"
        and records(init(0)) == "{\"app_id\":\"microblog\",\"events\":0,\"last_participant\":0,\"last_payload\":\"\",\"outcome\":\"init\",\"posts\":[],\"petnames\":[],\"identities\":[],\"challenge\":{\"active\":false,\"set\":0,\"round\":0,\"score\":0,\"banked\":0,\"tries\":3,\"streak\":0}}"
        and !Str.contains(snapshot(idle), "ch_set")
        and !Str.contains(records(idle), "correct")
        and snapshot(restored_legacy) == legacy
        and restored_legacy.challenge_set == 0 and !restored_legacy.challenge_active
        and List.len(restored_legacy.posts) == 1 and restored_legacy.outcome == "posted"
        and restored == c3
        and restored.challenge_round == 2 and restored.challenge_score == 75
        and restored.challenge_correct == 1 and restored.challenge_hint_used
        and snapshot(restored) == snapshot(c3)
        and Str.contains(view(restored), "Buttons: [answer 1] [answer 2] [answer 3] [answer 4] [help] [challenge off]")
}

expect {
    # Domain replies during challenge mode include a status prefix and the
    # live HUD. Restore derives the HUD, so snapshots must store that same
    # canonical reply instead of the transient prefixed response.
    started = stdio_update(stdio_init(0), "challenge")
    wrong = stdio_update(started, "answer 1")
    status = stdio_update(wrong, "timeline")
    restored = restore(snapshot(status))
    status.challenge_active
        and Str.starts_with(status.stdio_reply, "TIMELINE posts=0 identities=0")
        and restored.challenge_active
        and snapshot(restored) == snapshot(status)
}

## Junk input mutates nothing: bad/extra-arg answers, capitalised commands,
## reset and next during a run, empty/orphan/duplicate posts, junk polls,
## votes and rev-0 verification are all refused with honest ERR feedback.
expect {
    p1 = update(init(0), 1, "post Hello world")
    c1 = update(p1, 1, "challenge")
    j1 = update(c1, 1, "answer 9")
    j2 = update(j1, 1, "answer 4 extra")
    j3 = update(j2, 1, "Challenge")
    j4 = update(j3, 1, "reset")
    j5 = update(j4, 1, "post")
    j6 = update(j5, 1, "reply nope hi there")
    j7 = update(j6, 1, "next")
    j8 = update(j7, 1, "answer 4")
    d1 = update(p1, 1, "reply nope hi there")
    d2 = update(d1, 1, "{\"kind\":\"post\",\"id\":\"tw-1\",\"author\":\"x\",\"body\":\"dup\"}")
    d3 = update(d2, 1, "{\"kind\":\"poll\",\"question\":\"q?\",\"options\":[\"only\"]}")
    d4 = update(d3, 1, "{\"kind\":\"vote\",\"poll_id\":\"poll-9\",\"option\":0}")
    d5 = update(d4, 1, "{\"kind\":\"verify_did\",\"did\":\"did:plc:x\",\"handle\":\"x.test\",\"rev\":0,\"sig_valid\":true}")
    j1.challenge_round == 1 and j1.challenge_score == 0
        and j4.challenge_round == 1 and List.len(j4.posts) == 1 and Str.contains(j4.stdio_reply, "reset_locked")
        and List.len(j6.posts) == 1 and j7.challenge_round == 1
        and j8.challenge_correct == 1 and j8.challenge_score == 100
        and List.len(d1.posts) == 1 and d2.outcome == "duplicate-id" and List.len(d2.posts) == 1
        and List.is_empty(d3.polls) and d4.outcome == "bad_args"
        and d5.outcome == "atproto-rejected" and List.is_empty(d5.identities)
}

## Forged snapshots are dropped to idle (domain rows survive, no fake
## banner); saved progression round-trips and resumes at the same level;
## a restored Lv5 win champions into a Lv1 season via `next`; Lv4 has
## 2 lives, hint -100 and wrong -75.
expect {
    forged = "{\"v\":\"TW1\",\"events\":9,\"lp\":1,\"pl\":\"x\",\"outcome\":\"challenge-won\",\"posts\":[{\"id\":\"tw-1\",\"author\":\"guest\",\"body\":\"hi\",\"reply_to\":\"\",\"quote_of\":\"\",\"seq\":1}],\"petnames\":[],\"identities\":[],\"ch_set\":1,\"ch_round\":7,\"ch_score\":\"999999\",\"ch_banked\":\"999999\",\"ch_tries\":3,\"ch_streak\":6,\"ch_hint\":false,\"ch_active\":true,\"ch_correct\":6,\"ch_over\":true,\"ch_won\":true,\"ch_msg\":\"*** CHALLENGE WON ***\",\"ch_seed\":0,\"ch_attempt\":1,\"ch_hints\":0,\"sr\":\"*** CHALLENGE WON *** Grade: S\"}"
    f1 = restore(forged)
    w1 = update(init(0), 1, "challenge")
    w2 = update(w1, 1, "answer 4")
    w3 = update(w2, 1, "answer 2")
    w4 = update(w3, 1, "answer 1")
    w5 = update(w4, 1, "answer 3")
    w6 = update(w5, 1, "answer 4")
    w7 = update(w6, 1, "answer 2")
    n1 = update(w7, 1, "next")
    off = update(n1, 1, "challenge off")
    resumed = update(restore(snapshot(off)), 1, "challenge")
    champ = restore("{\"v\":\"TW1\",\"events\":9,\"lp\":1,\"pl\":\"x\",\"outcome\":\"challenge-won\",\"posts\":[],\"petnames\":[],\"identities\":[],\"ch_set\":5,\"ch_round\":7,\"ch_score\":\"1000\",\"ch_banked\":\"500\",\"ch_tries\":0,\"ch_streak\":0,\"ch_hint\":false,\"ch_active\":true,\"ch_correct\":4,\"ch_over\":true,\"ch_won\":true,\"ch_msg\":\"\",\"ch_seed\":0,\"ch_attempt\":3,\"ch_hints\":0,\"sr\":\"\"}")
    champ_next = update(champ, 1, "next")
    lv4 = update(restore("{\"v\":\"TW1\",\"events\":9,\"lp\":1,\"pl\":\"x\",\"outcome\":\"challenge-off\",\"posts\":[],\"petnames\":[],\"identities\":[],\"ch_set\":4,\"ch_round\":0,\"ch_score\":\"0\",\"ch_banked\":\"100\",\"ch_tries\":2,\"ch_streak\":0,\"ch_hint\":false,\"ch_active\":false,\"ch_correct\":0,\"ch_over\":false,\"ch_won\":false,\"ch_msg\":\"\",\"ch_seed\":0,\"ch_attempt\":2,\"ch_hints\":0,\"sr\":\"CHALLENGE_OFF\"}"), 1, "challenge")
    lv4_hint = update(lv4, 1, "hint")
    lv4_wrong = update(lv4_hint, 1, "answer 1")
    List.len(f1.posts) == 1 and f1.challenge_set == 0 and !f1.challenge_over and f1.challenge_banked == 0
        and !Str.contains(f1.stdio_reply, "CHALLENGE WON")
        and restore(snapshot(off)) == off
        and off.challenge_set == 2 and off.challenge_banked == 1775
        and resumed.challenge_set == 2 and resumed.challenge_banked == 1775 and resumed.challenge_round == 1
        and champ.challenge_over and champ.challenge_won
        and champ_next.challenge_set == 1 and champ_next.challenge_banked == 1500
        and lv4.challenge_tries == 2 and lv4_hint.challenge_score == -100
        and lv4_wrong.challenge_tries == 1 and lv4_wrong.challenge_score == -175
}

# The reserved launch uses the normal seed-zero rules without live inputs.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "post Hello world")
    saved = snapshot(played)
    loaded = restore(saved)
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"feed\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and update(loaded, 1, "reset").local_only
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and wants(played) == wants(local_start)
    and wants(loaded) == wants(local_start)
    and snapshot(loaded) == saved
    and records(loaded) == records(played)
    and List.len(loaded.posts) == 1
}

# Behavioral oracle: quote and reply reference valid parent IDs and surface in timeline.
expect {
    m0 = stdio_update(stdio_init(0), "post Original note")
    m1 = stdio_update(m0, "reply tw-1 Follow-up reply")
    m2 = stdio_update(m1, "quote tw-1 Quoting original")
    m3 = stdio_update(m2, "quote missing-id Should fail")
    m4 = stdio_update(m3, "timeline")
    List.len(m2.posts) == 3
        and m2.outcome == "posted"
        and List.len(m3.posts) == 3
        and Str.starts_with(m3.stdio_reply, "ERR: quote")
        and Str.contains(m4.stdio_reply, "posts=3")
}

# Behavioral oracle: viewer petname records and replaces target DID display metadata cleanly.
expect {
    m0 = stdio_update(stdio_init(0), "petname did:plc:abc123 Trusted Peer")
    m1 = stdio_update(m0, "petname did:plc:abc123 Renamed Peer")
    List.len(m0.petnames) == 1
        and m0.outcome == "petname-set"
        and List.len(m1.petnames) == 1
        and m1.outcome == "petname-set"
        and Str.contains(records(m1), "Renamed Peer")
}

# Behavioral oracle: valid poll accepts in-range vote and rejects out-of-range option index.
expect {
    p0 = update(init(0), 1, "{\"kind\":\"poll\",\"question\":\"Ship?\",\"options\":[\"yes\",\"no\"]}")
    p1 = update(p0, 1, "{\"kind\":\"vote\",\"poll_id\":\"poll-1\",\"option\":0}")
    p2 = update(p1, 1, "{\"kind\":\"vote\",\"poll_id\":\"poll-1\",\"option\":5}")
    List.len(p0.polls) == 1
        and p1.outcome == "voted"
        and p2.outcome == "bad_args"
}

# --- Shared SocialApi, Primitives & Transclude integration ------------------

post_uri : Str -> Str
post_uri = |id| SocialApi.ref_uri(SocialApi.Surface.Microblog, "post", id)

extract_post_refs : Str -> List(Str)
extract_post_refs = |text| Primitives.extract_refs(text)

microblog_transclude_refs : Model -> List(Str)
microblog_transclude_refs = |model|
    List.fold(model.posts, [], |acc, p| {
        match Transclude.parse_directives(p.body) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect {
    u = post_uri("p-1")
    m1 = stdio_update(stdio_init(0), "post See @ref(target=\"${u}\")")
    rec = records(m1)
    u == "id.microblog/v1:post:p-1"
        and Primitives.canonicalize_uri("id.twitter/v1:post:p-1") == u
        and extract_post_refs("Ref [[issue:ID-7]]") == ["issue:ID-7"]
        and Str.contains(rec, "\"uri\":\"id.microblog/v1:post:")
        and Str.contains(rec, "\"transclude_refs\":[\"${u}\"]")
}

# Oracle (R4.10): OptionalCap runtime refusal suppresses refused feed subscription in wants without crashing.
expect {
    m0 = init(1)
    m1 = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"feed\",\"ok\":false,\"error\":\"cap_denied\"}")
    Str.contains(wants(m0), "\"feed\"")
        and wants(m1) == "{}"
        and view(m1) != ""
}
