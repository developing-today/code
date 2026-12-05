import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout

## Multi-channel IRC / ID Chat.
##
## Features:
## - Multi-channel rooms with topics, presence rosters, and unread counters.
## - Slash commands: `/join`, `/msg`, `/say`, `/nick`, `/me`, `/topic`, `/list`,
##   `/hist`, `/quit`.
## - D3 link support (`reply`, `quote`, `attach`) with explicit refusal of
##   `supersede` per D3 section 8.
## - Composable `id-layout` sidebar + chat layout adapting to viewport size.
## - Escape-free `roc-stdio` line protocol preserving multi-segment UTF-8.

Channel : {
    name : Str,
    topic : Str,
    unread : U64,
    members : List(Str),
}

ChatMsg : {
    id : Str,
    channel : Str,
    author : Str,
    text : Str,
    kind : Str,
    link_verb : Str,
    link_target : Str,
}

Model : {
    channels : List(Channel),
    active_channel : Str,
    nick : Str,
    messages : List(ChatMsg),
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
    channels: [
        { name: "#lobby", topic: "Welcome to ID IRC", unread: 0, members: ["guest"] },
        { name: "#general", topic: "General discussion", unread: 0, members: [] },
    ],
    active_channel: "#lobby",
    nick: "guest",
    messages: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY irc channel=#lobby nick=guest",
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
        handle_host_event(base, ev)
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => apply_json_cmd(base, doc)
            Err(_) => apply_line_cmd(base, ev)
        }
    }
}

handle_host_event : Model, Str -> Model
handle_host_event = |model, ev| match RocJson.decode(ev) {
    Err(_) => model
    Ok(doc) =>
        if str_field(doc, "cap") == "players" and str_field(doc, "event") == "joined" {
            pname = str_field(field(doc, "participant"), "name")
            if pname == "" {
                model
            } else {
                add_member(model, model.active_channel, pname)
            }
        } else {
            model
        }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    chan_raw = str_field(doc, "channel")
    chan = if chan_raw == "" { model.active_channel } else { chan_raw }
    author_raw = str_field(doc, "author")
    author = if author_raw == "" { model.nick } else { author_raw }
    text = str_field(doc, "text")
    link = field(doc, "link")
    verb = str_field(link, "verb")
    target = str_field(link, "target")
    if verb == "supersede" {
        { ..model, outcome: "refused-supersede" }
    } else if text != "" {
        if Str.starts_with(text, "/") {
            apply_line_cmd(model, text)
        } else if verb == "reply" and !known_message(model, target) {
            { ..model, outcome: "reply-target-missing" }
        } else {
            m1 = ensure_channel(model, chan, author)
            append_msg(m1, chan, author, text, "say", verb, target)
        }
    } else {
        model
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    base = {
        ..model,
        events: model.events + 1,
        last_payload: raw_line,
    }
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
        "join" => {
            target = first_word_of(tail_after_first_space(cmd.raw))
            if target == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_channel" }
            } else {
                m1 = ensure_channel(model, target, model.nick)
                m2 = clear_unread(m1, target)
                { ..m2, active_channel: target, outcome: "joined", stdio_reply: "JOINED ${target}" }
            }
        }
        "say" => {
            body = tail_after_first_space(cmd.raw)
            if body == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: empty_message" }
            } else {
                m1 = append_msg(model, model.active_channel, model.nick, body, "say", "", "")
                { ..m1, outcome: "sent", stdio_reply: "MSG ${model.active_channel} ${body}" }
            }
        }
        "msg" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage /msg <channel> <text>" }
            } else {
                m1 = ensure_channel(model, sp.first, model.nick)
                m2 = append_msg(m1, sp.first, model.nick, sp.rest, "msg", "", "")
                { ..m2, outcome: "sent", stdio_reply: "MSG ${sp.first} ${sp.rest}" }
            }
        }
        "nick" => {
            next_nick = first_word_of(tail_after_first_space(cmd.raw))
            if next_nick == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_nick" }
            } else {
                { ..model, nick: next_nick, outcome: "nick", stdio_reply: "NICK ${next_nick}" }
            }
        }
        "me" => {
            act = tail_after_first_space(cmd.raw)
            if act == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: empty_action" }
            } else {
                m1 = append_msg(model, model.active_channel, model.nick, act, "action", "", "")
                { ..m1, outcome: "action", stdio_reply: "ACTION ${model.active_channel} * ${model.nick} ${act}" }
            }
        }
        "topic" => {
            t = tail_after_first_space(cmd.raw)
            chans = List.map(model.channels, |c| if c.name == model.active_channel { { ..c, topic: t } } else { c })
            { ..model, channels: chans, outcome: "topic", stdio_reply: "TOPIC ${model.active_channel} ${t}" }
        }
        "list" => {
            summary = Str.join_with(
                List.map(model.channels, |c| "${c.name}(unread=${U64.to_str(c.unread)})"),
                " ",
            )
            { ..model, outcome: "listed", stdio_reply: "CHANNELS ${summary}" }
        }
        "hist" => {
            chan_msgs = List.keep_if(model.messages, |m| m.channel == model.active_channel)
            { ..model, outcome: "history", stdio_reply: "HIST count=${U64.to_str(List.len(chan_msgs))}" }
        }
        "reply" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage /reply <target_id> <text>" }
            } else if !known_message(model, sp.first) {
                { ..model, outcome: "reply-target-missing", stdio_reply: "ERR: reply_target_not_found" }
            } else {
                m1 = append_msg(model, model.active_channel, model.nick, sp.rest, "say", "reply", sp.first)
                { ..m1, outcome: "replied", stdio_reply: "REPLY ${model.active_channel} ->${sp.first} ${sp.rest}" }
            }
        }
        "help" => {
            ..model,
            outcome: "help",
            stdio_reply: "COMMANDS: /join /say /msg /nick /me /topic /list /hist /reply /quit",
        }
        _ => { ..model, outcome: "unknown", stdio_reply: "ERR: unknown_command" }
    }
}

# --- Domain helpers --------------------------------------------------------

ensure_channel : Model, Str, Str -> Model
ensure_channel = |model, name, member| {
    if List.any(model.channels, |c| c.name == name) {
        add_member(model, name, member)
    } else {
        new_ch = { name: name, topic: "", unread: 0, members: if member == "" { [] } else { [member] } }
        { ..model, channels: List.append(model.channels, new_ch) }
    }
}

add_member : Model, Str, Str -> Model
add_member = |model, chan_name, member| {
    if member == "" {
        model
    } else {
        chans = List.map(model.channels, |c| {
            if c.name == chan_name and !List.any(c.members, |m| m == member) {
                { ..c, members: List.append(c.members, member) }
            } else {
                c
            }
        })
        { ..model, channels: chans }
    }
}

clear_unread : Model, Str -> Model
clear_unread = |model, chan_name| {
    chans = List.map(model.channels, |c| if c.name == chan_name { { ..c, unread: 0 } } else { c })
    { ..model, channels: chans }
}

known_message : Model, Str -> Bool
known_message = |model, id| id != "" and List.any(model.messages, |m| m.id == id)

append_msg : Model, Str, Str, Str, Str, Str, Str -> Model
append_msg = |model, chan, author, text, kind, verb, target| {
    msg_id = "msg-${U64.to_str(List.len(model.messages) + 1)}"
    entry = {
        id: msg_id,
        channel: chan,
        author: author,
        text: text,
        kind: kind,
        link_verb: verb,
        link_target: target,
    }
    chans = List.map(model.channels, |c| {
        if c.name == chan and chan != model.active_channel {
            { ..c, unread: c.unread + 1 }
        } else {
            c
        }
    })
    { ..model, channels: chans, messages: List.append(model.messages, entry) }
}

# --- Composable id-layout & Semantic UI view -------------------------------

irc_layout_tree = Layout.preset_side_panel

view : Model -> Str
view = |model| layout(model, 1024, 720)

layout : Model, U64, U64 -> Str
layout = |model, width, _height| {
    w_u32 = clamp_u32(width, 80)
    bp = Layout.breakpoint_px(w_u32)
    bp_str = match bp {
        SM => "sm"
        MD => "md"
        LG => "lg"
        XL => "xl"
    }
    slots = Layout.collect_slots(irc_layout_tree)

    chan_items = List.map(model.channels, |c| {
        mark = if c.name == model.active_channel { "* " } else { "  " }
        badge = if c.unread > 0 { " [${U64.to_str(c.unread)}]" } else { "" }
        Ui.item_text("${mark}${c.name}${badge}")
    })
    sidebar_node = Ui.sidebar("Channels", [
        Ui.heading(2, "Rooms (${U64.to_str(List.len(model.channels))})"),
        Ui.list("unordered", chan_items),
    ])

    active_topic = match List.find_first(model.channels, |c| c.name == model.active_channel) {
        Ok(c) => c.topic
        Err(_) => ""
    }
    chan_msgs = List.keep_if(model.messages, |m| m.channel == model.active_channel)
    msg_items = if List.is_empty(chan_msgs) {
        [Ui.item_text("(no messages yet)")]
    } else {
        List.map(chan_msgs, |m| {
            prefix = if m.kind == "action" { "* ${m.author}" } else { "<${m.author}>" }
            link_tag = if m.link_verb == "" { "" } else { " [${m.link_verb}:${m.link_target}]" }
            Ui.item_text("${prefix} ${m.text}${link_tag}")
        })
    }
    chat_panel = Ui.panel("Room ${model.active_channel}", [
        Ui.note("Topic: ${active_topic}"),
        Ui.list("unordered", msg_items),
        Ui.form("send_chat", [
            Ui.field("text", "Message", "text", ""),
            Ui.button("send", "Send"),
        ]),
    ])

    body = match bp {
        SM => Ui.section("IRC Compact", [chat_panel, sidebar_node])
        _ => Ui.split("h", [25, 75], [sidebar_node, chat_panel])
    }
    status = Ui.status_bar_text(
        "irc",
        "nick=${model.nick} channel=${model.active_channel} msgs=${U64.to_str(List.len(model.messages))} panes=${U64.to_str(List.len(slots))} bp=${bp_str}",
    )
    doc = Ui.doc(
        "IRC Chat",
        Ui.document([Ui.page("IRC Chat", [body, status])]),
        [Ui.action("send", "send_chat", "Send"), Ui.action("list", "list_channels", "Channels")],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"players\",\"chat.history\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    ch_j = Str.join_with(List.map(model.channels, encode_channel), ",")
    msg_j = Str.join_with(List.map(model.messages, encode_msg), ",")
    "{\"app_id\":\"irc\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"nick\":${Line.json_quote(model.nick)},\"active_channel\":${Line.json_quote(model.active_channel)},\"outcome\":${Line.json_quote(model.outcome)},\"channels\":[${ch_j}],\"messages\":[${msg_j}]}"
}

encode_channel : Channel -> Str
encode_channel = |c| {
    mems = Str.join_with(List.map(c.members, Line.json_quote), ",")
    "{\"name\":${Line.json_quote(c.name)},\"topic\":${Line.json_quote(c.topic)},\"unread\":${U64.to_str(c.unread)},\"members\":[${mems}]}"
}

encode_msg : ChatMsg -> Str
encode_msg = |m| {
    "{\"id\":${Line.json_quote(m.id)},\"channel\":${Line.json_quote(m.channel)},\"author\":${Line.json_quote(m.author)},\"text\":${Line.json_quote(m.text)},\"kind\":${Line.json_quote(m.kind)},\"link_verb\":${Line.json_quote(m.link_verb)},\"link_target\":${Line.json_quote(m.link_target)}}"
}

snapshot : Model -> Str
snapshot = |model| {
    ch_j = Str.join_with(List.map(model.channels, encode_channel), ",")
    msg_j = Str.join_with(List.map(model.messages, encode_msg), ",")
    "{\"v\":\"IRC1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"nick\":${Line.json_quote(model.nick)},\"active\":${Line.json_quote(model.active_channel)},\"outcome\":${Line.json_quote(model.outcome)},\"channels\":[${ch_j}],\"messages\":[${msg_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "IRC1" {
            init(0)
        } else {
            chans = List.map(arr_field(doc, "channels"), |item| {
                name: str_field(item, "name"),
                topic: str_field(item, "topic"),
                unread: u64_field(item, "unread"),
                members: List.map(arr_field(item, "members"), as_str_or_empty),
            })
            msgs = List.map(arr_field(doc, "messages"), |item| {
                id: str_field(item, "id"),
                channel: str_field(item, "channel"),
                author: str_field(item, "author"),
                text: str_field(item, "text"),
                kind: str_field(item, "kind"),
                link_verb: str_field(item, "link_verb"),
                link_target: str_field(item, "link_target"),
            })
            {
                channels: if List.is_empty(chans) { init(0).channels } else { chans },
                active_channel: str_field(doc, "active"),
                nick: str_field(doc, "nick"),
                messages: msgs,
                events: u64_field(doc, "events"),
                last_participant: u64_field(doc, "lp"),
                last_payload: str_field(doc, "pl"),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY irc",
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

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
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
    if i2 >= len {
        ""
    } else {
        bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 }))
    }
}

first_word_of : Str -> Str
first_word_of = |s| split_first_word(s).first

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

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = init(1)
    m1 = update(m0, 1, "/say hello-wasm")
    m1.events == 1 and List.len(m1.messages) == 1
}

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "/join #general")
    m2 = stdio_update(m1, "/say Café 東京 🚀 alpha-seg2 beta-seg3 gamma-seg4 delta-seg5")
    m3 = stdio_update(m2, "/hist 4")
    stdio_view(m1) == "JOINED #general"
    and Str.contains(stdio_view(m2), "東京")
    and Str.contains(stdio_view(m2), "delta-seg5")
    and stdio_view(m3) == "HIST count=1"
}

expect {
    m0 = init(0)
    m1 = update(m0, 1, "/msg #general ping")
    unread_gen = match List.find_first(m1.channels, |c| c.name == "#general") {
        Ok(c) => c.unread
        Err(_) => 99
    }
    m2 = update(m1, 1, "/join #general")
    unread_after = match List.find_first(m2.channels, |c| c.name == "#general") {
        Ok(c) => c.unread
        Err(_) => 99
    }
    unread_gen == 1 and unread_after == 0
}

expect {
    m0 = init(0)
    m1 = update(m0, 1, "{\"text\":\"bad\",\"link\":{\"verb\":\"supersede\",\"target\":\"msg-1\"}}")
    m1.outcome == "refused-supersede" and List.is_empty(m1.messages)
}

expect {
    m0 = update(init(0), 1, "/nick alice")
    m1 = update(m0, 1, "/me waves")
    restored = restore(snapshot(m1))
    restored.nick == "alice" and List.len(restored.messages) == 1 and restore("bad").events == 0
}

expect {
    start = stdio_init(0)
    posted = stdio_update(start, "/say original")
    missing_line = stdio_update(posted, "/reply msg-99 dangling")
    missing_world = update(posted, 1, "{\"channel\":\"#imaginary\",\"text\":\"dangling\",\"link\":{\"verb\":\"reply\",\"target\":\"msg-99\"}}")
    replied = stdio_update(missing_line, "/reply msg-1 line response")
    resumed = restore(snapshot(replied))
    world_replied = update(resumed, 1, "{\"channel\":\"#general\",\"text\":\"world response\",\"link\":{\"verb\":\"reply\",\"target\":\"msg-1\"}}")
    line_link_ok = match List.last(resumed.messages) {
        Ok(msg) => msg.text == "line response" and msg.link_verb == "reply" and msg.link_target == "msg-1"
        Err(_) => Bool.False
    }
    world_link_ok = match List.last(world_replied.messages) {
        Ok(msg) =>
            msg.channel == "#general" and msg.text == "world response"
            and msg.link_verb == "reply" and msg.link_target == "msg-1"
        Err(_) => Bool.False
    }
    stdio_view(missing_line) == "ERR: reply_target_not_found"
    and missing_line.messages == posted.messages
    and missing_world.outcome == "reply-target-missing"
    and missing_world.messages == posted.messages and missing_world.channels == posted.channels
    and stdio_view(replied) == "REPLY #lobby ->msg-1 line response"
    and resumed.messages == replied.messages
    and List.len(world_replied.messages) == 3
    and line_link_ok and world_link_ok
}
