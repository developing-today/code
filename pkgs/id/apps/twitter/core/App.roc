import lib.Line
import lib.RocJson
import lib.Ui

## Twitter / Microblog Feed.
##
## Features:
## - Short-form posts (enforcing <= 280 Unicode scalar cap), replies, and quote
##   posts with source digests.
## - Polls with multi-option vote tallies.
## - Viewer petnames overriding self-claimed display names (#9128).
## - ATProto DID/handle verification state with monotonic revision checks.
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.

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
    if kind == "post" or kind == "reply" or kind == "quote" {
        add_post(
            model,
            str_field(doc, "id"),
            str_field(doc, "author"),
            str_field(doc, "body"),
            str_field(doc, "reply_to"),
            str_field(doc, "quote_of"),
        )
    } else if kind == "poll" {
        q = str_field(doc, "question")
        opts = List.map(arr_field(doc, "options"), |v| { label: as_str_or_empty(v), votes: 0 })
        pid_str = "poll-${U64.to_str(List.len(model.polls) + 1)}"
        { ..model, polls: List.append(model.polls, { id: pid_str, question: q, options: opts }), outcome: "poll-created" }
    } else if kind == "vote" {
        vote_poll(model, str_field(doc, "poll_id"), u64_field(doc, "option"))
    } else if kind == "petname" {
        set_petname(model, str_field(doc, "viewer"), str_field(doc, "target_did"), str_field(doc, "petname"))
    } else if kind == "verify_did" or kind == "atproto_verify" {
        verify_atproto(model, str_field(doc, "did"), str_field(doc, "handle"), u64_field(doc, "rev"), bool_field(doc, "sig_valid"))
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
            sp = split_first_word(rest)
            m1 = add_post(model, "", "guest", sp.rest, sp.first, "")
            { ..m1, stdio_reply: "REPLIED target=${sp.first} outcome=${m1.outcome}" }
        }
        "quote" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
            m1 = add_post(model, "", "guest", sp.rest, "", sp.first)
            { ..m1, stdio_reply: "QUOTED target=${sp.first} outcome=${m1.outcome}" }
        }
        "petname" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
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
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: post <text> | reply <id> <text> | quote <id> <text> | petname <did> <name> | verify <did> <handle> | timeline | quit",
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
    clean_body = bytes_to_str(b)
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
                Ui.form("compose_post", [
                    Ui.field("text", "What is happening?", "body", ""),
                    Ui.button("post", "Post"),
                ]),
                Ui.section("Timeline", post_cards),
                Ui.section("ATProto Verified Identities", [Ui.list("unordered", id_items)]),
                Ui.status_bar_text(
                    "twitter",
                    "posts=${U64.to_str(List.len(model.posts))} petnames=${U64.to_str(List.len(model.petnames))} dids=${U64.to_str(List.len(model.identities))} outcome=${model.outcome}",
                ),
            ]),
        ]),
        [Ui.action("post", "compose_post", "Post")],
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
    "{\"app_id\":\"twitter\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"posts\":[${p_j}],\"petnames\":[${pet_j}],\"identities\":[${id_j}]}"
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
    "{\"v\":\"TW1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"posts\":[${p_j}],\"petnames\":[${pet_j}],\"identities\":[${id_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "TW1" {
            init(0)
        } else {
            posts = List.map(arr_field(doc, "posts"), |i| {
                id: str_field(i, "id"),
                author: str_field(i, "author"),
                body: str_field(i, "body"),
                reply_to: str_field(i, "reply_to"),
                quote_of: str_field(i, "quote_of"),
                seq: u64_field(i, "seq"),
            })
            petnames = List.map(arr_field(doc, "petnames"), |i| {
                viewer: str_field(i, "viewer"),
                target_did: str_field(i, "target_did"),
                petname: str_field(i, "petname"),
            })
            identities = List.map(arr_field(doc, "identities"), |i| {
                did: str_field(i, "did"),
                handle: str_field(i, "handle"),
                verified: bool_field(i, "verified"),
                rev: u64_field(i, "rev"),
            })
            {
                posts: posts,
                polls: [],
                petnames: petnames,
                identities: identities,
                events: u64_field(doc, "events"),
                last_participant: u64_field(doc, "lp"),
                last_payload: str_field(doc, "pl"),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY twitter",
            }
        }
}

# --- Shared helpers --------------------------------------------------------

utf8_scalar_count : List(U8) -> U64
utf8_scalar_count = |bytes| List.count_if(bytes, |b| b < 128 or b >= 192)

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

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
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
