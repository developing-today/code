import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText
import primitives.OptionalCap

## RFC 1436 Gopher Client State Machine.
##
## - Parses Gophermap menus with types `i` (info), `0` (text doc), `1` (directory),
##   `7` (search selector), `h` (HTML link), `9`/`g`/`I` (binary/GIF/image),
##   splitting tab-separated `(type, display, selector, host, port)` up to `.`.
## - Built-in sample Gophermap (`i/0/1/7/h/9/g/I`) and dot-stuffed Type-0 document.
## - Type-7 search selector (`search <query>`) generating search result menus echoing `<query>`.
## - RFC 1436 dot-unstuffing (`..escaped leading dot` -> `.escaped leading dot`).
## - Safe malformed-line degradation to type `i` with `degraded: true` and zero ESC bytes.
## - Live fetches over `net.connect` (#21547): `dial <host> <port> [selector]`, or
##   following a menu item on another host, sends the selector and reads the reply.
## - Arcade CHALLENGE mode (`challenge`): 6 escalating multiple-choice rounds
##   about the Gopher protocol as implemented above, 3 lives, streak scoring,
##   `hint` for 25 x level pts (unpaid cost becomes debt repaid from the
##   next correct answer, so a hint is never free), `next` after a win for
##   a harder banked run and after a loss for a same-level retry (run score
##   forfeited, banked/level kept, choices rotated; a loss grades F).
##   Declared `Buttons: [...]` rows are state-aware (no dead Answer/Hint
##   after game over, no dead Next mid-run) and every label is a verbatim
##   command. The init seed and the
##   attempt count rotate question order and choice positions, so memorised
##   answer numbers do not replay. Additive only: a default idle viewer's
##   records/snapshots are byte-identical to the plain viewer.

GopherItem : {
    item_type : Str,
    display : Str,
    selector : Str,
    host : Str,
    port : U64,
    degraded : Bool,
}

## Arcade challenge state. `active` is False in the plain viewer; `phase`
## is `play` or `over`; `round` is the 0-based current round (6 once the
## last round is answered); `banked` is score carried from finished runs
## and `level` is the run number (points multiply, choices rotate).
Challenge : {
    active : Bool,
    phase : Str,
    round : U64,
    score : U64,
    banked : U64,
    level : U64,
    lives : U64,
    streak : U64,
    correct : U64,
    hint_used : Bool,
    won : Bool,
    grade : Str,
    seed : U64,
    attempt : U64,
    debt : U64,
}

ChallengeQuestion : {
    prompt : Str,
    choices : List(Str),
    correct : U64,
    hint : Str,
    explain : Str,
}

Model : {
    current_selector : Str,
    view_mode : Str,
    raw_payload : Str,
    items : List(GopherItem),
    doc_lines : List(Str),
    history : List(Str),
    last_query : Str,
    degraded_count : U64,
    steps : U64,
    last_msg : Str,
    net : NetState,
    challenge : Challenge,
    refused_caps : List(Str),
}

## One live fetch over a raw socket. `stage` is `idle`, `connect` (the
## `net.connect` request is outstanding), `send` (the selector's
## `net.send` is outstanding) or `read` (waiting for the server to
## finish). `req` numbers the requests so each id is new.
NetState : {
    stage : Str,
    req : U64,
    host : Str,
    port : U64,
    selector : Str,
    as_doc : Bool,
    socket : U64,
    buffer : List(U8),
    truncated : Bool,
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

sample_root_gophermap : Str
sample_root_gophermap = Str.join_with(
    [
        "iWelcome to ID Gopher Hole (RFC 1436)\tfake\tgopher.local\t70",
        "0Read RFC 1436 Notes (dot-stuffed)\t/doc/1\tgopher.local\t70",
        "1Subdirectory: Guides & Archive\t/dir/guides\tgopher.local\t70",
        "7Search Gopher Space\t/search\tgopher.local\t70",
        "hOpen HTML Portal\tURL:https://example.id/\tgopher.local\t70",
        "9Binary Bundle (IDBUNDLE)\t/bin/bundle.idb\tgopher.local\t70",
        "gBanner Graphic (GIF)\t/img/banner.gif\tgopher.local\t70",
        "IArchitecture Diagram (Image)\t/img/arch.png\tgopher.local\t70",
        ".",
    ],
    "\r\n",
)

sample_guides_gophermap : Str
sample_guides_gophermap = Str.join_with(
    [
        "iGuides & Archive Submenu\tfake\tgopher.local\t70",
        "0RFC 1436 Notes\t/doc/1\tgopher.local\t70",
        "1Back to Root Menu\t/\tgopher.local\t70",
        ".",
    ],
    "\r\n",
)

sample_type0_doc : Str
sample_type0_doc = Str.join_with(
    [
        "RFC 1436 Gopher Document",
        "..escaped leading dot",
        "Clean text line with zero ANSI escapes.",
        "..second dot-stuffed line",
        ".",
    ],
    "\r\n",
)

sample_search_menu : Str -> Str
sample_search_menu = |query| {
    q = Line.sanitize(query)
    Str.join_with(
        [
            "iSearch results for: ${q}\tfake\tgopher.local\t70",
            "0Match 1: ${q} overview\t/doc/1\tgopher.local\t70",
            "1Match 2: ${q} guides directory\t/dir/guides\tgopher.local\t70",
            "hMatch 3: ${q} web mirror\tURL:https://example.id/search\tgopher.local\t70",
            ".",
        ],
        "\r\n",
    )
}

init : U64 -> Model
init = |seed| {
    parsed = parse_gophermap(sample_root_gophermap)
    {
        current_selector: "/",
        view_mode: "menu",
        raw_payload: sample_root_gophermap,
        items: parsed.items,
        doc_lines: [],
        history: [],
        last_query: "",
        degraded_count: parsed.degraded_count,
        steps: 0,
        last_msg: "READY / items=${U64.to_str(List.len(parsed.items))}",
        net: idle_net(0),
        challenge: { ..idle_challenge, seed: seed % 1000000 },
        refused_caps: [],
    }
}

## The outstanding request of a live fetch, if any.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model| {
    net = model.net
    id = "net-${U64.to_str(net.req)}"
    if net.stage == "connect" {
        request_doc(
            id,
            "net.connect",
            RocJson.Object([
                { key: "host", value: RocJson.String(net.host) },
                { key: "port", value: RocJson.Number(U64.to_str(net.port)) },
                { key: "protocol", value: RocJson.String("tcp") },
            ]),
        )
    } else if net.stage == "send" {
        request_doc(
            id,
            "net.send",
            RocJson.Object([
                { key: "socket", value: RocJson.Number(U64.to_str(net.socket)) },
                { key: "data", value: RocJson.String(b64_encode(Str.to_utf8("${net.selector}\r\n"))) },
            ]),
        )
    } else {
        "{}"
    }
}

request_doc : Str, Str, RocJson -> Str
request_doc = |id, cap, args| {
    request = RocJson.Object([
        { key: "id", value: RocJson.String(id) },
        { key: "cap", value: RocJson.String(cap) },
        { key: "args", value: args },
    ])
    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "requests", value: RocJson.Array([request]) },
        ]),
    "{}")
}

idle_net : U64 -> NetState
idle_net = |req| {
    stage: "idle",
    req: req,
    host: "",
    port: 0,
    selector: "",
    as_doc: Bool.False,
    socket: 0,
    buffer: [],
    truncated: Bool.False,
}

## The most reply bytes one fetch keeps.
max_fetch_bytes : U64
max_fetch_bytes = 262144

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        if pid == 0 and m.net.stage != "idle" {
            next = { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
            { ..next, refused_caps: cap_res.refused_caps }
        } else {
            { ..with_msg(m, cap_res.notice), refused_caps: cap_res.refused_caps }
        }
    } else {
        next = { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
        { ..next, refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, pid, raw_ev| {
    split = split_command_and_rest(raw_ev)
    if pid == 0 and Str.starts_with(raw_ev, "{") {
        handle_host_event(model, raw_ev)
    } else if split.cmd == "" {
        with_msg(model, "ERR empty_command try: help")
    } else {
        match split.cmd {
            "open" => cmd_open(model, split.rest)
            "follow" => cmd_follow(model, split.rest)
            "search" => cmd_search(model, split.rest)
            "parse" => cmd_parse(model, split.rest)
            "unstuff" => cmd_unstuff(model, split.rest)
            "back" => if trim_str(split.rest) == "" { cmd_back(model) } else { with_msg(model, "ERR usage: back (no arguments)") }
            "dial" => cmd_dial(model, split.rest)
            "challenge" => cmd_challenge(model, split.rest)
            "answer" => cmd_answer(model, split.rest)
            "1" => cmd_bare_answer(model, 1, "1", split.rest)
            "2" => cmd_bare_answer(model, 2, "2", split.rest)
            "3" => cmd_bare_answer(model, 3, "3", split.rest)
            "4" => cmd_bare_answer(model, 4, "4", split.rest)
            "one" => cmd_bare_answer(model, 1, "one", split.rest)
            "two" => cmd_bare_answer(model, 2, "two", split.rest)
            "three" => cmd_bare_answer(model, 3, "three", split.rest)
            "four" => cmd_bare_answer(model, 4, "four", split.rest)
            "hint" => if trim_str(split.rest) == "" { cmd_hint(model) } else { with_msg(model, "ERR usage: hint (no arguments)") }
            "next" => if trim_str(split.rest) == "" { cmd_next(model) } else { with_msg(model, "ERR usage: next (no arguments)") }
            "restart" => if trim_str(split.rest) == "" { cmd_restart(model) } else { with_msg(model, "ERR usage: restart (no arguments)") }
            "help" => if trim_str(split.rest) == "" { cmd_help(model) } else { with_msg(model, "ERR usage: help (no arguments)") }
            "quit" => if trim_str(split.rest) == "" { cmd_quit(model) } else { with_msg(model, "ERR usage: quit (no arguments)") }
            _ => with_msg(model, "ERR unknown_command=${Line.format_line(split.cmd)} try: help")
        }
    }
}

cmd_open : Model, Str -> Model
cmd_open = |model, raw_sel| {
    sel = trim_str(Line.sanitize(raw_sel))
    eff_sel = if sel == "" { "/" } else { sel }
    open_selector(model, eff_sel, Bool.True)
}

open_selector : Model, Str, Bool -> Model
open_selector = |model, sel, push_hist| {
    next_hist = if push_hist and model.current_selector != "" and model.current_selector != sel {
        List.append(model.history, model.current_selector)
    } else {
        model.history
    }
    if sel == "/" or sel == "" {
        parsed = parse_gophermap(sample_root_gophermap)
        {
            current_selector: "/",
            view_mode: "menu",
            raw_payload: sample_root_gophermap,
            items: parsed.items,
            doc_lines: [],
            history: next_hist,
            last_query: model.last_query,
            degraded_count: parsed.degraded_count,
            steps: model.steps + 1,
            last_msg: "OPENED menu=/ items=${U64.to_str(List.len(parsed.items))}",
            net: model.net,
            challenge: model.challenge,
            refused_caps: [],
        }
    } else if sel == "/dir/guides" {
        parsed = parse_gophermap(sample_guides_gophermap)
        {
            current_selector: "/dir/guides",
            view_mode: "menu",
            raw_payload: sample_guides_gophermap,
            items: parsed.items,
            doc_lines: [],
            history: next_hist,
            last_query: model.last_query,
            degraded_count: parsed.degraded_count,
            steps: model.steps + 1,
            last_msg: "OPENED menu=/dir/guides items=${U64.to_str(List.len(parsed.items))}",
            net: model.net,
            challenge: model.challenge,
            refused_caps: [],
        }
    } else if sel == "/doc/1" {
        lines = unstuff_gopher_text(sample_type0_doc)
        {
            current_selector: "/doc/1",
            view_mode: "doc",
            raw_payload: sample_type0_doc,
            items: [],
            doc_lines: lines,
            history: next_hist,
            last_query: model.last_query,
            degraded_count: 0,
            steps: model.steps + 1,
            last_msg: "OPENED doc=/doc/1 lines=${U64.to_str(List.len(lines))}",
            net: model.net,
            challenge: model.challenge,
            refused_caps: [],
        }
    } else if Str.starts_with(sel, "/search") {
        embedded =
            if Str.starts_with(sel, "/search?") {
                RocText.text_of(List.drop_first(Str.to_utf8(sel), 8))
            } else {
                ""
            }
        previous = if model.last_query == "" { "gopher" } else { model.last_query }
        open_search(model, if embedded == "" { previous } else { embedded }, next_hist)
    } else {
        doc_raw = "Gopher document for ${sel}\r\n..escaped leading dot\r\n.\r\n"
        lines = unstuff_gopher_text(doc_raw)
        {
            current_selector: sel,
            view_mode: "doc",
            raw_payload: doc_raw,
            items: [],
            doc_lines: lines,
            history: next_hist,
            last_query: model.last_query,
            degraded_count: 0,
            steps: model.steps + 1,
            last_msg: "OPENED doc=${sel} lines=${U64.to_str(List.len(lines))}",
            net: model.net,
            challenge: model.challenge,
            refused_caps: [],
        }
    }
}

cmd_follow : Model, Str -> Model
cmd_follow = |model, rest| {
    sub = split_command_and_rest(rest)
    idx = RocText.digits_u64_or(sub.cmd, 19, 0)
    if idx < 1 or idx > List.len(model.items) {
        with_msg(model, "ERR invalid_item_index=${U64.to_str(idx)}")
    } else {
        match List.get(model.items, idx - 1) {
            Err(_) => with_msg(model, "ERR invalid_item_index=${U64.to_str(idx)}")
            Ok(it) => if it.item_type != "7" and trim_str(sub.rest) != "" {
                with_msg(model, "ERR usage: follow <n> (a query is only for type 7 search items)")
            } else {
                match it.item_type {
                    "i" => with_msg(model, "INFO: ${it.display}")
                    "0" => if is_remote(it.host) {
                        start_fetch(model, it.host, it.port, it.selector, Bool.True)
                    } else {
                        open_selector(model, it.selector, Bool.True)
                    }
                    "1" => if is_remote(it.host) {
                        start_fetch(model, it.host, it.port, it.selector, Bool.False)
                    } else {
                        open_selector(model, it.selector, Bool.True)
                    }
                    "7" => {
                        q = trim_str(Line.sanitize(sub.rest))
                        if q == "" {
                            with_msg(model, "SEARCH_PROMPT selector=${it.selector} use: search <query>")
                        } else {
                            cmd_search(model, q)
                        }
                    }
                    "h" => with_msg(model, "HTML_LINK ${it.selector}")
                    "9" => with_msg(model, "BINARY selector=${it.selector} host=${it.host}:${U64.to_str(it.port)}")
                    "g" => with_msg(model, "GIF selector=${it.selector} host=${it.host}:${U64.to_str(it.port)}")
                    "I" => with_msg(model, "IMAGE selector=${it.selector} host=${it.host}:${U64.to_str(it.port)}")
                    _ => open_selector(model, it.selector, Bool.True)
                }
            }
        }
    }
}

## `dial <host> <port> [selector]` fetches a menu from a live server.
cmd_dial : Model, Str -> Model
cmd_dial = |model, rest| {
    first = split_command_and_rest(rest)
    second = split_command_and_rest(first.rest)
    host = Line.sanitize(first.cmd)
    port = RocText.digits_u64_or(second.cmd, 19, 0)
    start_fetch(model, host, port, trim_str(Line.sanitize(second.rest)), Bool.False)
}

## Hosts the built-in sample menus name; following them stays offline.
is_remote : Str -> Bool
is_remote = |host| host != "" and host != "gopher.local" and host != "error.host" and host != "fake"

start_fetch : Model, Str, U64, Str, Bool -> Model
start_fetch = |model, host, port, selector, as_doc| {
    if host == "" or port < 1 or port > 65535 {
        with_msg(model, "ERR usage: dial <host> <port> [selector]")
    } else if model.net.stage != "idle" {
        with_msg(model, "ERR busy fetching ${model.net.host}")
    } else {
        net = {
            stage: "connect",
            req: model.net.req + 1,
            host: host,
            port: port,
            selector: selector,
            as_doc: as_doc,
            socket: 0,
            buffer: [],
            truncated: Bool.False,
        }
        m = with_msg(model, "DIALING ${host}:${U64.to_str(port)} selector=${selector}")
        { ..m, net: net }
    }
}

## A host event: a capability result or a `net` socket event.
handle_host_event : Model, Str -> Model
handle_host_event = |model, raw| match RocJson.decode(raw) {
    Err(_) => model
    Ok(event) => {
        cap = RocJson.get_string_or(event, "cap", "")
        net = model.net
        if cap == "result" {
            id = RocJson.get_string_or(event, "id", "")
            if net.stage == "idle" or id != "net-${U64.to_str(net.req)}" {
                model
            } else if !RocJson.get_bool_or(event, "ok", Bool.False) {
                err = RocJson.get_string_or(event, "error", "failed")
                reason = RocJson.get_string_or(event, "reason", "")
                m = with_msg(model, trim_str("ERR net ${err} ${reason}"))
                { ..m, net: idle_net(net.req) }
            } else if net.stage == "connect" {
                socket = match RocJson.get(event, "value") {
                    Ok(value) => RocJson.get_digits_u64_or(value, "socket", 19, 0)
                    Err(_) => 0
                }
                next = { ..net, stage: "send", req: net.req + 1, socket: socket }
                { ..model, net: next }
            } else if net.stage == "send" {
                next = { ..net, stage: "read" }
                { ..model, net: next }
            } else {
                model
            }
        } else if cap == "net" and net.socket != 0 and RocJson.get_digits_u64_or(event, "socket", 19, 0) == net.socket {
            kind = RocJson.get_string_or(event, "type", "")
            if kind == "data" {
                chunk = b64_decode(RocJson.get_string_or(event, "data", ""))
                room = max_fetch_bytes - List.len(net.buffer)
                next = if List.len(chunk) > room {
                    { ..net, buffer: List.concat(net.buffer, List.sublist(chunk, { start: 0, len: room })), truncated: Bool.True }
                } else {
                    { ..net, buffer: List.concat(net.buffer, chunk) }
                }
                { ..model, net: next }
            } else if kind == "closed" {
                finish_fetch(model, RocJson.get_string_or(event, "reason", ""))
            } else {
                model
            }
        } else {
            model
        }
    }
}

## The server hung up: show what it sent as a menu or a document.
finish_fetch : Model, Str -> Model
finish_fetch = |model, reason| {
    net = model.net
    raw = lossy_str(net.buffer)
    slash = if Str.starts_with(net.selector, "/") { "" } else { "/" }
    label = "gopher://${net.host}:${U64.to_str(net.port)}${slash}${net.selector}"
    trunc = if net.truncated { " truncated" } else { "" }
    idle = idle_net(net.req)
    history = if model.current_selector != "" and !Str.starts_with(model.current_selector, "gopher://") {
        List.append(model.history, model.current_selector)
    } else {
        model.history
    }
    if List.is_empty(net.buffer) {
        m = with_msg(model, "ERR net no_reply ${reason}")
        { ..m, net: idle }
    } else if net.as_doc {
        lines = unstuff_gopher_text(raw)
        {
            ..model,
            current_selector: label,
            view_mode: "doc",
            raw_payload: raw,
            items: [],
            doc_lines: lines,
            history: history,
            degraded_count: 0,
            steps: model.steps + 1,
            last_msg: "FETCHED doc=${label} lines=${U64.to_str(List.len(lines))}${trunc}",
            net: idle,
        }
    } else {
        parsed = parse_gophermap(raw)
        {
            ..model,
            current_selector: label,
            view_mode: "menu",
            raw_payload: raw,
            items: parsed.items,
            doc_lines: [],
            history: history,
            degraded_count: parsed.degraded_count,
            steps: model.steps + 1,
            last_msg: "FETCHED menu=${label} items=${U64.to_str(List.len(parsed.items))}${trunc}",
            net: idle,
        }
    }
}

cmd_search : Model, Str -> Model
cmd_search = |model, raw_query| {
    result = open_search(model, raw_query, model.history)
    if model.current_selector != "" and result.current_selector != model.current_selector {
        { ..result, history: List.append(model.history, model.current_selector) }
    } else {
        result
    }
}

open_search : Model, Str, List(Str) -> Model
open_search = |model, raw_query, history| {
    q = trim_str(Line.sanitize(raw_query))
    if q == "" {
        with_msg(model, "ERR empty_search_query")
    } else {
        raw = sample_search_menu(q)
        parsed = parse_gophermap(raw)
        {
            current_selector: "/search?${q}",
            view_mode: "menu",
            raw_payload: raw,
            items: parsed.items,
            doc_lines: [],
            history: history,
            last_query: q,
            degraded_count: parsed.degraded_count,
            steps: model.steps + 1,
            last_msg: "SEARCH query=${q} items=${U64.to_str(List.len(parsed.items))}",
            net: model.net,
            challenge: model.challenge,
            refused_caps: [],
        }
    }
}

cmd_parse : Model, Str -> Model
cmd_parse = |model, raw_menu| {
    expanded = unescape_wire_tokens(raw_menu)
    parsed = parse_gophermap(expanded)
    {
        current_selector: "/parsed",
        view_mode: "menu",
        raw_payload: expanded,
        items: parsed.items,
        doc_lines: [],
        history: model.history,
        last_query: model.last_query,
        degraded_count: parsed.degraded_count,
        steps: model.steps + 1,
        last_msg: "PARSED items=${U64.to_str(List.len(parsed.items))} degraded=${U64.to_str(parsed.degraded_count)}",
        net: model.net,
        challenge: model.challenge,
        refused_caps: [],
    }
}

cmd_unstuff : Model, Str -> Model
cmd_unstuff = |model, raw_text| {
    expanded = unescape_wire_tokens(raw_text)
    lines = unstuff_gopher_text(expanded)
    {
        current_selector: "/unstuffed",
        view_mode: "doc",
        raw_payload: expanded,
        items: [],
        doc_lines: lines,
        history: model.history,
        last_query: model.last_query,
        degraded_count: 0,
        steps: model.steps + 1,
        last_msg: "UNSTUFFED lines=${U64.to_str(List.len(lines))}",
        net: model.net,
        challenge: model.challenge,
        refused_caps: [],
    }
}

cmd_back : Model -> Model
cmd_back = |model| {
    hlen = List.len(model.history)
    if hlen == 0 {
        with_msg(model, "BACK: history empty")
    } else {
        prev = List.get(model.history, hlen - 1) ?? "/"
        rest_hist = List.sublist(model.history, { start: 0, len: hlen - 1 })
        m_trimmed = {
            current_selector: model.current_selector,
            view_mode: model.view_mode,
            raw_payload: model.raw_payload,
            items: model.items,
            doc_lines: model.doc_lines,
            history: rest_hist,
            last_query: model.last_query,
            degraded_count: model.degraded_count,
            steps: model.steps,
            last_msg: model.last_msg,
            net: model.net,
            challenge: model.challenge,
            refused_caps: [],
        }
        open_selector(m_trimmed, prev, Bool.False)
    }
}

with_msg : Model, Str -> Model
with_msg = |model, msg| {
    current_selector: model.current_selector,
    view_mode: model.view_mode,
    raw_payload: model.raw_payload,
    items: model.items,
    doc_lines: model.doc_lines,
    history: model.history,
    last_query: model.last_query,
    degraded_count: model.degraded_count,
    steps: model.steps + 1,
    last_msg: msg,
    net: model.net,
    challenge: model.challenge,
    refused_caps: [],
}

# --- RFC 1436 Gophermap Parser & Dot-Unstuffing ---

parse_gophermap : Str -> { items : List(GopherItem), degraded_count : U64 }
parse_gophermap = |raw| {
    lines = Line.split_newlines_bytes(Str.to_utf8(raw))
    parse_gopher_lines(lines, 0, List.len(lines), [], 0)
}

parse_gopher_lines : List(List(U8)), U64, U64, List(GopherItem), U64 -> { items : List(GopherItem), degraded_count : U64 }
parse_gopher_lines = |lines, idx, len, acc, deg| {
    if idx >= len {
        { items: acc, degraded_count: deg }
    } else {
        line_bytes = List.get(lines, idx) ?? []
        if is_dot_terminator(line_bytes) {
            # RFC 1436 exact '.' terminator stops menu parsing
            { items: acc, degraded_count: deg }
        } else if List.is_empty(line_bytes) {
            parse_gopher_lines(lines, idx + 1, len, acc, deg)
        } else {
            item = parse_one_gopher_line(line_bytes)
            next_deg = if item.degraded { deg + 1 } else { deg }
            parse_gopher_lines(lines, idx + 1, len, List.append(acc, item), next_deg)
        }
    }
}

is_dot_terminator : List(U8) -> Bool
is_dot_terminator = |bytes| List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 46

parse_one_gopher_line : List(U8) -> GopherItem
parse_one_gopher_line = |line_bytes| {
    fields = split_byte(line_bytes, 9)
    if List.len(fields) < 4 {
        degraded_item(line_bytes)
    } else {
        f0 = List.get(fields, 0) ?? []
        f1 = List.get(fields, 1) ?? []
        f2 = List.get(fields, 2) ?? []
        f3 = List.get(fields, 3) ?? []
        if List.is_empty(f0) {
            degraded_item(line_bytes)
        } else {
            t_byte = RocText.byte_at(f0, 0)
            if !is_valid_gopher_type(t_byte) {
                degraded_item(line_bytes)
            } else {
                port_s = trim_str(Line.sanitize(RocText.text_of(f3)))
                if !is_all_digits_nonempty(port_s) {
                    degraded_item(line_bytes)
                } else {
                    disp_bytes = List.sublist(f0, { start: 1, len: List.len(f0) - 1 })
                    {
                        item_type: RocText.text_of([t_byte]),
                        display: Line.sanitize(RocText.text_of(disp_bytes)),
                        selector: Line.sanitize(RocText.text_of(f1)),
                        host: Line.sanitize(RocText.text_of(f2)),
                        port: RocText.digits_u64_or(port_s, 19, 70),
                        degraded: Bool.False,
                    }
                }
            }
        }
    }
}

degraded_item : List(U8) -> GopherItem
degraded_item = |line_bytes| {
    {
        item_type: "i",
        display: Line.sanitize(RocText.text_of(line_bytes)),
        selector: "",
        host: "error.host",
        port: 1,
        degraded: Bool.True,
    }
}

is_valid_gopher_type : U8 -> Bool
is_valid_gopher_type = |b| {
    b == 105 # 'i' info
    or b == 48 # '0' text doc
    or b == 49 # '1' directory/submenu
    or b == 55 # '7' search selector
    or b == 104 # 'h' HTML link
    or b == 57 # '9' binary
    or b == 103 # 'g' GIF
    or b == 73 # 'I' image
    or b == 51 # '3' error
    or b == 52 # '4' BinHex
    or b == 53 # '5' DOS archive
    or b == 54 # '6' uuencoded
    or b == 56 # '8' telnet
    or b == 84 # 'T' tn3270
    or b == 115 # 's' sound
}

is_all_digits_nonempty : Str -> Bool
is_all_digits_nonempty = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len == 0 { Bool.False } else { all_digits_loop(bytes, 0, len) }
}

all_digits_loop : List(U8), U64, U64 -> Bool
all_digits_loop = |bytes, idx, len| {
    if idx >= len {
        Bool.True
    } else {
        b = RocText.byte_at(bytes, idx)
        if b >= 48 and b <= 57 { all_digits_loop(bytes, idx + 1, len) } else { Bool.False }
    }
}

## RFC 1436 dot-unstuffing: stops at `.` terminator, converts leading `..` to `.`,
## and sanitizes every line so zero ESC bytes remain.
unstuff_gopher_text : Str -> List(Str)
unstuff_gopher_text = |raw| {
    lines = Line.split_newlines_bytes(Str.to_utf8(raw))
    unstuff_loop(lines, 0, List.len(lines), [])
}

unstuff_loop : List(List(U8)), U64, U64, List(Str) -> List(Str)
unstuff_loop = |lines, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        lb = List.get(lines, idx) ?? []
        if is_dot_terminator(lb) {
            acc
        } else {
            llen = List.len(lb)
            unstuffed = if llen >= 2 and RocText.byte_at(lb, 0) == 46 and RocText.byte_at(lb, 1) == 46 {
                List.sublist(lb, { start: 1, len: llen - 1 })
            } else {
                lb
            }
            unstuff_loop(lines, idx + 1, len, List.append(acc, Line.sanitize(RocText.text_of(unstuffed))))
        }
    }
}

## Allow escaped `\t`, `\r`, `\n` sequences for single-line stdio invocation while
## preserving real control bytes (`\t`, `\r`, `\n`, `\u(1b)`) unmodified.
unescape_wire_tokens : Str -> Str
unescape_wire_tokens = |raw| {
    bytes = Str.to_utf8(raw)
    RocText.text_of(unescape_loop(bytes, 0, List.len(bytes), []))
}

unescape_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 92 and idx + 1 < len {
            nxt = RocText.byte_at(bytes, idx + 1)
            if nxt == 116 {
                unescape_loop(bytes, idx + 2, len, List.append(acc, 9))
            } else if nxt == 110 {
                unescape_loop(bytes, idx + 2, len, List.append(acc, 10))
            } else if nxt == 114 {
                unescape_loop(bytes, idx + 2, len, List.append(acc, 13))
            } else {
                unescape_loop(bytes, idx + 1, len, List.append(acc, b))
            }
        } else {
            unescape_loop(bytes, idx + 1, len, List.append(acc, b))
        }
    }
}

# --- Views (Semantic JSON v1 & Escape-Free Stdio) ---

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    body_section = if model.view_mode == "doc" {
        Ui.section("Document (${model.current_selector})", List.map(model.doc_lines, |ln| Ui.text(ln)))
    } else {
        menu_items = List.map_with_index(model.items, |it, i| {
            idx_s = U64.to_str(i + 1)
            tag = gopher_type_tag(it.item_type)
            deg_tag = if it.degraded { " [degraded]" } else { "" }
            Ui.item_text("[${idx_s}] (${tag}) ${it.display}${deg_tag}")
        })
        Ui.section("Gophermap (${model.current_selector})", [Ui.list("ordered", menu_items)])
    }

    challenge_nodes = if model.challenge.active {
        [Ui.section("Challenge", List.map(challenge_view_lines(model), |ln| Ui.text(ln)))]
    } else {
        [Ui.section("Challenge", List.map(idle_view_lines, |ln| Ui.text(ln)))]
    }
    challenge_actions = if model.challenge.active and model.challenge.phase == "play" {
        [
            Ui.action("answer_1", "answer 1", "Answer 1"),
            Ui.action("answer_2", "answer 2", "Answer 2"),
            Ui.action("answer_3", "answer 3", "Answer 3"),
            Ui.action("answer_4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("restart", "restart", "Restart"),
            Ui.action("help", "help", "Help"),
            Ui.action("challenge_off", "challenge off", "Challenge Off"),
        ]
    } else if model.challenge.active {
        [
            Ui.action("next", "next", "Next"),
            Ui.action("restart", "restart", "Restart"),
            Ui.action("help", "help", "Help"),
            Ui.action("challenge_off", "challenge off", "Challenge Off"),
        ]
    } else {
        [
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("help", "help", "Help"),
        ]
    }
    doc = Ui.doc(
        "Gopher Viewer (${model.current_selector})",
        Ui.document([
            Ui.page(
                "Gopher Viewer",
                List.concat(
                    [
                        Ui.heading(1, "RFC 1436 Gopher Client"),
                        Ui.status_bar_text(
                            "Gopher",
                            "selector=${model.current_selector} mode=${model.view_mode} items=${U64.to_str(List.len(model.items))} degraded=${U64.to_str(model.degraded_count)}",
                        ),
                        body_section,
                    ],
                    List.concat(challenge_nodes, [Ui.note(model.last_msg)]),
                ),
            ),
        ]),
        List.concat(
            [
                Ui.action("open_root", "open /", "Open /"),
                Ui.action("open_doc", "open /doc/1", "Open /doc/1"),
                Ui.action("back", "back", "Back"),
            ],
            challenge_actions,
        ),
    )
    Ui.render_json(doc)
}

gopher_type_tag : Str -> Str
gopher_type_tag = |t| match t {
    "i" => "INFO"
    "0" => "TXT"
    "1" => "DIR"
    "7" => "SEARCH"
    "h" => "HTML"
    "9" => "BIN"
    "g" => "GIF"
    "I" => "IMG"
    _ => t
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = [
        "GOPHER selector=${model.current_selector} mode=${model.view_mode} items=${U64.to_str(List.len(model.items))} degraded=${U64.to_str(model.degraded_count)}",
        model.last_msg,
    ]
    body = if model.view_mode == "doc" {
        model.doc_lines
    } else {
        List.map_with_index(model.items, |it, i| {
            idx_s = U64.to_str(i + 1)
            tag = gopher_type_tag(it.item_type)
            deg = if it.degraded { " [degraded]" } else { "" }
            "[${idx_s}] (${it.item_type}:${tag}) ${it.display} -> ${it.selector}${deg}"
        })
    }
    extra = if model.challenge.active { challenge_view_lines(model) } else { idle_view_lines }
    Line.format_lines(List.concat(List.concat(header, body), extra))
}

records : Model -> Str
records = |model| {
    items_json = List.map(model.items, |it| {
        RocJson.Object([
            { key: "type", value: RocJson.String(it.item_type) },
            { key: "display", value: RocJson.String(it.display) },
            { key: "selector", value: RocJson.String(it.selector) },
            { key: "host", value: RocJson.String(it.host) },
            { key: "port", value: RocJson.Number(U64.to_str(it.port)) },
            { key: "degraded", value: RocJson.Bool(it.degraded) },
        ])
    })
    doc_json = List.map(model.doc_lines, |ln| RocJson.String(ln))
    base_fields = [
        { key: "app_id", value: RocJson.String("gopher-viewer") },
        { key: "selector", value: RocJson.String(model.current_selector) },
        { key: "view_mode", value: RocJson.String(model.view_mode) },
        { key: "items", value: RocJson.Array(items_json) },
        { key: "doc_lines", value: RocJson.Array(doc_json) },
        { key: "last_query", value: RocJson.String(model.last_query) },
        { key: "degraded_count", value: RocJson.Number(U64.to_str(model.degraded_count)) },
        { key: "history_len", value: RocJson.Number(U64.to_str(List.len(model.history))) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ]
    fields = if challenge_worth_recording(model.challenge) {
        List.append(base_fields, { key: "challenge", value: challenge_json(model.challenge) })
    } else {
        base_fields
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    hist_json = List.map(model.history, |h| RocJson.String(h))
    base_fields = [
        { key: "v", value: RocJson.Number("1") },
        { key: "app", value: RocJson.String("gopher-viewer") },
        { key: "current_selector", value: RocJson.String(model.current_selector) },
        { key: "view_mode", value: RocJson.String(model.view_mode) },
        { key: "raw_payload", value: RocJson.String(model.raw_payload) },
        { key: "history", value: RocJson.Array(hist_json) },
        { key: "last_query", value: RocJson.String(model.last_query) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
        { key: "net_req", value: RocJson.Number(U64.to_str(model.net.req)) },
    ]
    fields = if challenge_worth_recording(model.challenge) {
        List.append(base_fields, { key: "challenge", value: challenge_json(model.challenge) })
    } else {
        base_fields
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            app_tag = RocJson.get_string_or(obj, "app", "")
            sel = RocJson.get_string_or(obj, "current_selector", "")
            if app_tag != "gopher-viewer" or sel == "" {
                init(0)
            } else {
                restored_challenge = restore_challenge(obj)
                vmode = RocJson.get_string_or(obj, "view_mode", "menu")
                raw_payload = RocJson.get_string_or(obj, "raw_payload", sample_root_gophermap)
                if vmode == "doc" {
                    lines = unstuff_gopher_text(raw_payload)
                    {
                        current_selector: sel,
                        view_mode: "doc",
                        raw_payload: raw_payload,
                        items: [],
                        doc_lines: lines,
                        history: RocJson.get_strings(obj, "history"),
                        last_query: RocJson.get_string_or(obj, "last_query", ""),
                        degraded_count: 0,
                        steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                        last_msg: RocJson.get_string_or(obj, "last_msg", "READY"),
                        net: idle_net(RocJson.get_digits_u64_or(obj, "net_req", 19, 0)),
                        challenge: restored_challenge,
                        refused_caps: [],
                    }
                } else {
                    parsed = parse_gophermap(raw_payload)
                    {
                        current_selector: sel,
                        view_mode: "menu",
                        raw_payload: raw_payload,
                        items: parsed.items,
                        doc_lines: [],
                        history: RocJson.get_strings(obj, "history"),
                        last_query: RocJson.get_string_or(obj, "last_query", ""),
                        degraded_count: parsed.degraded_count,
                        steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                        last_msg: RocJson.get_string_or(obj, "last_msg", "READY"),
                        net: idle_net(RocJson.get_digits_u64_or(obj, "net_req", 19, 0)),
                        challenge: restored_challenge,
                        refused_caps: [],
                    }
                }
            }
        }
    }
}

# --- Wasm32-Safe Byte & JSON Helpers ---

split_command_and_rest : Str -> { cmd : Str, rest : Str }
split_command_and_rest = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    start = skip_leading_spaces(bytes, 0, len)
    if start >= len {
        { cmd: "", rest: "" }
    } else {
        sp = find_cmd_end(bytes, start, len)
        cmd_raw = List.sublist(bytes, { start: start, len: sp - start })
        cmd_clean = if List.len(cmd_raw) > 0 and RocText.byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        rest_start = if sp < len and (RocText.byte_at(bytes, sp) == 32 or RocText.byte_at(bytes, sp) == 9) { sp + 1 } else { sp }
        rest_bytes = if rest_start >= len {
            []
        } else {
            List.sublist(bytes, { start: rest_start, len: len - rest_start })
        }
        {
            cmd: RocText.text_of(RocText.lowercase_bytes(cmd_clean)),
            rest: RocText.text_of(rest_bytes),
        }
    }
}

skip_leading_spaces : List(U8), U64, U64 -> U64
skip_leading_spaces = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 { skip_leading_spaces(bytes, idx + 1, len) } else { idx }
    }
}

find_cmd_end : List(U8), U64, U64 -> U64
find_cmd_end = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 { idx } else { find_cmd_end(bytes, idx + 1, len) }
    }
}

split_byte : List(U8), U8 -> List(List(U8))
split_byte = |bytes, delim| split_byte_loop(bytes, delim, 0, List.len(bytes), [], [])

split_byte_loop : List(U8), U8, U64, U64, List(U8), List(List(U8)) -> List(List(U8))
split_byte_loop = |bytes, delim, idx, len, cur, acc| {
    if idx >= len {
        List.append(acc, cur)
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == delim {
            split_byte_loop(bytes, delim, idx + 1, len, [], List.append(acc, cur))
        } else {
            split_byte_loop(bytes, delim, idx + 1, len, List.append(cur, b), acc)
        }
    }
}

trim_str : Str -> Str
trim_str = |s| RocText.text_of(trim_ascii_bytes(Str.to_utf8(s)))

trim_ascii_bytes : List(U8) -> List(U8)
trim_ascii_bytes = |bytes| {
    len = List.len(bytes)
    start = trim_start_idx(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_start_idx : List(U8), U64, U64 -> U64
trim_start_idx = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 { trim_start_idx(bytes, idx + 1, len) } else { idx }
    }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = RocText.byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 { trim_end_idx(bytes, end - 1) } else { end }
    }
}

## Bytes as text; a reply that is not UTF-8 shows `?` for each
## non-ASCII byte instead of vanishing.
lossy_str : List(U8) -> Str
lossy_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => RocText.text_of(List.map(bytes, |b| if b >= 128 { 63 } else { b }))
}

# --- Standard base64 (RFC 4648 section 4), as the host's socket providers use ---

b64_alphabet : List(U8)
b64_alphabet = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/")

b64_encode : List(U8) -> Str
b64_encode = |bytes| RocText.text_of(b64_encode_loop(bytes, 0, List.len(bytes), []))

b64_encode_loop : List(U8), U64, U64, List(U8) -> List(U8)
b64_encode_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        remaining = len - idx
        x0 = RocText.byte_at(bytes, idx)
        x1 = if remaining > 1 { RocText.byte_at(bytes, idx + 1) } else { 0 }
        x2 = if remaining > 2 { RocText.byte_at(bytes, idx + 2) } else { 0 }
        n = x0.to_u64() * 65536 + x1.to_u64() * 256 + x2.to_u64()
        c0 = b64_char(n / 262144)
        c1 = b64_char((n / 4096) % 64)
        c2 = if remaining > 1 { b64_char((n / 64) % 64) } else { 61 }
        c3 = if remaining > 2 { b64_char(n % 64) } else { 61 }
        b64_encode_loop(bytes, idx + 3, len, List.concat(acc, [c0, c1, c2, c3]))
    }
}

b64_char : U64 -> U8
b64_char = |v| List.get(b64_alphabet, v) ?? 61

## A base64 digit's value, 64 for `=` padding, or 65 when invalid.
b64_value : U8 -> U64
b64_value = |c| {
    if c >= 65 and c <= 90 {
        (c - 65).to_u64()
    } else if c >= 97 and c <= 122 {
        (c - 71).to_u64()
    } else if c >= 48 and c <= 57 {
        (c + 4).to_u64()
    } else if c == 43 {
        62
    } else if c == 47 {
        63
    } else if c == 61 {
        64
    } else {
        65
    }
}

## Decode padded base64; malformed input decodes to no bytes.
b64_decode : Str -> List(U8)
b64_decode = |text| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if len % 4 != 0 { [] } else { b64_decode_loop(bytes, 0, len, []) }
}

b64_decode_loop : List(U8), U64, U64, List(U8) -> List(U8)
b64_decode_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        v0 = b64_value(RocText.byte_at(bytes, idx))
        v1 = b64_value(RocText.byte_at(bytes, idx + 1))
        v2 = b64_value(RocText.byte_at(bytes, idx + 2))
        v3 = b64_value(RocText.byte_at(bytes, idx + 3))
        last = idx + 4 == len
        if v0 > 63 or v1 > 63 or v2 > 64 or v3 > 64 or (v2 == 64 and v3 != 64) or (v3 == 64 and !last) {
            []
        } else {
            d2 = if v2 == 64 { 0 } else { v2 }
            d3 = if v3 == 64 { 0 } else { v3 }
            n = v0 * 262144 + v1 * 4096 + d2 * 64 + d3
            o0 = (n / 65536).to_u8_wrap()
            o1 = ((n / 256) % 256).to_u8_wrap()
            o2 = (n % 256).to_u8_wrap()
            decoded = if v2 == 64 { [o0] } else if v3 == 64 { [o0, o1] } else { [o0, o1, o2] }
            b64_decode_loop(bytes, idx + 4, len, List.concat(acc, decoded))
        }
    }
}

# --- Arcade CHALLENGE mode ---
#
# Rules (also in README): `challenge` starts a run of 6 escalating
# multiple-choice rounds about Gopher as implemented in this app.
# Answer with `answer <n>`, a bare `1`-`4`, or the words one-four
# (any case; button labels are verbatim commands). A wrong answer
# costs 1 of 3 lives and advances to the next round; losing the last
# life ends the run at once. Correct answers score escalating base
# points (100/125/150/175/200/250) plus a 25-pt bonus per streak step
# beyond the first, all multiplied by the level; a hinted correct
# answer does not grow the streak. `hint` costs 25 x level pts once
# per round: paid from score first, any remainder is debt repaid from
# the next correct answer (and deducted before banking a win), so a
# hint at score 0 is never free. Win by answering at least 4/6
# correct: grade S = 6/6, A = 5/6, B = 4/6 with score >= 600 x level,
# else C; a loss grades F. `next` mid-game is refused; after a win it banks the run
# score and starts a harder level, after a loss it retries the same
# level with the run score forfeited (losing cannot farm levels or
# banked points). `restart` forfeits the run the same way. The init
# seed and attempt count rotate question order and choice positions,
# and every retry/restart/exit advances the attempt, so memorised
# answer numbers fail. `challenge off` or `quit` exits to the viewer
# keeping banked/level/seed/attempt as a profile (a finished win is
# banked on exit); restarting resumes that profile. While idle,
# valid `answer`/`1`-`4`/`hint`/`next` keep their old viewer behaviour
# (`OK ev=...`); empty/unknown/malformed commands (including stray
# arguments to `back`/`follow`) are an explicit ERR, never silent.
# Declared `Buttons: [...]` rows are state-aware with verbatim labels.

idle_challenge : Challenge
idle_challenge = {
    active: Bool.False,
    phase: "play",
    round: 0,
    score: 0,
    banked: 0,
    level: 1,
    lives: 3,
    streak: 0,
    correct: 0,
    hint_used: Bool.False,
    won: Bool.False,
    grade: "",
    seed: 0,
    attempt: 0,
    debt: 0,
}

fresh_challenge : U64, U64, U64, U64 -> Challenge
fresh_challenge = |banked, level, seed, attempt| {
    active: Bool.True,
    phase: "play",
    round: 0,
    score: 0,
    banked: banked,
    level: level,
    lives: 3,
    streak: 0,
    correct: 0,
    hint_used: Bool.False,
    won: Bool.False,
    grade: "",
    seed: seed,
    attempt: attempt,
    debt: 0,
}

## A default idle viewer records no challenge key at all (byte-identical
## legacy output); an active run or a kept profile (banked/level/seed/
## attempt) is recorded so snapshots never drop it.
challenge_worth_recording : Challenge -> Bool
challenge_worth_recording = |ch| ch.active or ch.banked > 0 or ch.level != 1 or ch.seed != 0 or ch.attempt != 0

## Banked total after a won run, with any unpaid hint debt deducted.
challenge_banked_after_win : Challenge -> U64
challenge_banked_after_win = |ch| if ch.banked + ch.score >= ch.debt { ch.banked + ch.score - ch.debt } else { 0 }

challenge_next_level : U64 -> U64
challenge_next_level = |level| if level >= 99 { 99 } else { level + 1 }

idle_view_lines : List(Str)
idle_view_lines = [
    "CHALLENGE goal=answer 4/6 correct in 6 rounds, 3 lives - type challenge to start",
    "Buttons: [Challenge] [Help]",
]

## State-aware declared button row: every label is a verbatim command,
## and no dead buttons are advertised (Next is locked mid-run;
## Answer/Hint are over once the run ends).
challenge_button_row : Challenge -> Str
challenge_button_row = |ch| if ch.phase == "play" {
    "Buttons: [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Restart] [Help] [Challenge Off]"
} else {
    "Buttons: [Next] [Restart] [Help] [Challenge Off]"
}

challenge_msg : Model, Challenge, Str -> Model
challenge_msg = |model, ch, msg| { ..model, challenge: ch, steps: model.steps + 1, last_msg: msg }

cmd_help : Model -> Model
cmd_help = |model| with_msg(model, "HELP open <selector> | follow <n> | search <query> | parse <raw> | unstuff <raw> | dial <host> <port> [selector] | back | challenge | answer 1-4 (or one-four) | hint (-25xlevel pts, debt if unpaid) | next | restart | challenge off | quit")

cmd_quit : Model -> Model
cmd_quit = |model| if model.challenge.active { exit_challenge(model) } else { with_msg(model, "BYE") }

exit_challenge : Model -> Model
exit_challenge = |model| {
    ch = model.challenge
    won_run = ch.phase == "over" and ch.won
    profile = {
        ..idle_challenge,
        banked: if won_run { challenge_banked_after_win(ch) } else { ch.banked },
        level: if won_run { challenge_next_level(ch.level) } else { ch.level },
        seed: ch.seed,
        attempt: ch.attempt + 1,
    }
    forfeited = if won_run { 0 } else { ch.score }
    challenge_msg(model, profile, "CHALLENGE OFF banked=${U64.to_str(profile.banked)} level=${U64.to_str(profile.level)} run_score_forfeited=${U64.to_str(forfeited)} back to viewer selector=${model.current_selector} (challenge resumes banked/level)")
}

## `restart` forfeits the current run (score and debt gone, banked and
## level kept) and starts again with rotated questions/choices.
cmd_restart : Model -> Model
cmd_restart = |model| {
    ch = model.challenge
    if !ch.active {
        with_msg(model, "ERR no_challenge_active type: challenge")
    } else {
        challenge_msg(model, fresh_challenge(ch.banked, ch.level, ch.seed, ch.attempt + 1), "RESTART level=${U64.to_str(ch.level)} banked=${U64.to_str(ch.banked)} run score forfeited, questions/choices rotated lives=3 goal=answer 4/6 correct")
    }
}

cmd_challenge : Model, Str -> Model
cmd_challenge = |model, rest| {
    sub = split_command_and_rest(rest)
    ch = model.challenge
    if trim_str(sub.rest) != "" {
        with_msg(model, "ERR usage: challenge | challenge off")
    } else if sub.cmd == "off" or sub.cmd == "stop" or sub.cmd == "exit" {
        if ch.active {
            exit_challenge(model)
        } else {
            with_msg(model, "CHALLENGE already off - type challenge to start")
        }
    } else if sub.cmd == "help" {
        cmd_help(model)
    } else if sub.cmd == "" or sub.cmd == "start" or sub.cmd == "on" {
        if !ch.active {
            challenge_msg(model, fresh_challenge(ch.banked, ch.level, ch.seed, ch.attempt), "CHALLENGE START level=${U64.to_str(ch.level)} banked=${U64.to_str(ch.banked)} goal=answer 4/6 correct lives=3 answer 1-4 (or one-four) hint=-${U64.to_str(25 * ch.level)}pts restart/challenge off exits")
        } else if ch.phase == "play" {
            with_msg(model, "CHALLENGE active round=${U64.to_str(challenge_display_round(ch))}/6 score=${U64.to_str(ch.score)} lives=${U64.to_str(ch.lives)} streak=${U64.to_str(ch.streak)} (restart forfeits the run, challenge off to exit)")
        } else if ch.won {
            with_msg(model, "CHALLENGE over - next banks score into harder level ${U64.to_str(challenge_next_level(ch.level))}, restart retries level ${U64.to_str(ch.level)}, or challenge off exits keeping banked/level")
        } else {
            with_msg(model, "CHALLENGE over - next or restart retries level ${U64.to_str(ch.level)} (run score forfeited, banked kept), or challenge off exits")
        }
    } else {
        with_msg(model, "ERR usage: challenge | challenge off")
    }
}

cmd_answer : Model, Str -> Model
cmd_answer = |model, rest| {
    sub = split_command_and_rest(rest)
    n = if sub.cmd == "1" or sub.cmd == "one" {
        1
    } else if sub.cmd == "2" or sub.cmd == "two" {
        2
    } else if sub.cmd == "3" or sub.cmd == "three" {
        3
    } else if sub.cmd == "4" or sub.cmd == "four" {
        4
    } else {
        0
    }
    if trim_str(sub.rest) != "" or n == 0 {
        with_msg(model, "ERR usage: answer <1-4> (or one-four)")
    } else {
        cmd_answer_n(model, n, "answer")
    }
}

cmd_bare_answer : Model, U64, Str, Str -> Model
cmd_bare_answer = |model, n, name, rest| if trim_str(rest) == "" {
    cmd_answer_n(model, n, name)
} else {
    with_msg(model, "ERR usage: answer <1-4>")
}

cmd_answer_n : Model, U64, Str -> Model
cmd_answer_n = |model, n, ev_name| {
    ch = model.challenge
    if !ch.active {
        with_msg(model, "OK ev=${ev_name}")
    } else if ch.phase != "play" {
        with_msg(model, "ERR challenge_over use: next (harder run) or challenge off")
    } else if n < 1 or n > 4 {
        with_msg(model, "ERR usage: answer <1-4> (or one-four)")
    } else {
        q = challenge_question_at(ch)
        right = challenge_displayed_correct(q, ch)
        is_right = n == right
        new_streak = if is_right and !ch.hint_used { ch.streak + 1 } else if is_right { ch.streak } else { 0 }
        streak_bonus = if new_streak > 1 and !ch.hint_used { (new_streak - 1) * 25 } else { 0 }
        gross = if is_right { (challenge_base_points(ch.round) + streak_bonus) * ch.level } else { 0 }
        repaid = if gross >= ch.debt { ch.debt } else { gross }
        points = gross - repaid
        new_debt = ch.debt - repaid
        new_score = ch.score + points
        new_correct = if is_right { ch.correct + 1 } else { ch.correct }
        new_lives = if is_right { ch.lives } else if ch.lives > 0 { ch.lives - 1 } else { 0 }
        last_round = ch.round >= 5
        over = new_lives == 0 or last_round
        won_run = over and new_lives > 0 and new_correct >= 4
        grade = if won_run { challenge_grade(new_correct, new_score, ch.level) } else if over { "F" } else { "" }
        round_after = if over and !last_round { ch.round } else if last_round { 6 } else { ch.round + 1 }
        phase_after = if over { "over" } else { "play" }
        new_ch = {
            ..ch,
            phase: phase_after,
            round: round_after,
            score: new_score,
            lives: new_lives,
            streak: new_streak,
            correct: new_correct,
            hint_used: Bool.False,
            won: won_run,
            grade: grade,
            debt: new_debt,
        }
        verdict = if is_right {
            "CORRECT +${U64.to_str(points)}pts streak=${U64.to_str(new_streak)} score=${U64.to_str(new_score)} debt=${U64.to_str(new_debt)} ${q.explain}"
        } else {
            "WRONG correct answer was ${U64.to_str(right)} lives=${U64.to_str(new_lives)} score=${U64.to_str(new_score)} ${q.explain}"
        }
        danger = if !over and new_lives == 1 { "DANGER last life! " } else { "" }
        suffix = if over {
            if won_run {
                " *** YOU WIN grade=${grade} correct=${U64.to_str(new_correct)}/6 score=${U64.to_str(new_score)} banked=${U64.to_str(ch.banked)} - next banks score into harder level ${U64.to_str(challenge_next_level(ch.level))}, challenge off exits ***"
            } else {
                " *** GAME OVER grade=F correct=${U64.to_str(new_correct)}/6 score=${U64.to_str(new_score)} - next retries level ${U64.to_str(ch.level)} (run score forfeited, banked=${U64.to_str(ch.banked)} kept), challenge off exits ***"
            }
        } else {
            ""
        }
        challenge_msg(model, new_ch, "${danger}${verdict}${suffix}")
    }
}

cmd_hint : Model -> Model
cmd_hint = |model| {
    ch = model.challenge
    if !ch.active {
        with_msg(model, "OK ev=hint")
    } else if ch.phase != "play" {
        with_msg(model, "ERR challenge_over use: next (harder run) or challenge off")
    } else if ch.hint_used {
        with_msg(model, "ERR hint already used this round")
    } else {
        q = challenge_question_at(ch)
        cost = 25 * ch.level
        paid = if ch.score >= cost { cost } else { ch.score }
        new_score = ch.score - paid
        new_debt = ch.debt + (cost - paid)
        new_ch = { ..ch, score: new_score, debt: new_debt, hint_used: Bool.True }
        challenge_msg(model, new_ch, "HINT -${U64.to_str(cost)}pts score=${U64.to_str(new_score)} debt=${U64.to_str(new_debt)}: ${q.hint}")
    }
}

## `next` is refused mid-game. After a win it banks the score (minus
## hint debt) and starts a harder level; after a loss it retries the
## same level with the run score forfeited, so losing on purpose can
## never farm banked points or level multipliers.
cmd_next : Model -> Model
cmd_next = |model| {
    ch = model.challenge
    if !ch.active {
        with_msg(model, "OK ev=next")
    } else if ch.phase == "play" {
        with_msg(model, "ERR challenge_next_locked finish the run first (next unlocks after game over) or challenge off")
    } else if ch.won {
        banked = challenge_banked_after_win(ch)
        level = challenge_next_level(ch.level)
        challenge_msg(model, fresh_challenge(banked, level, ch.seed, ch.attempt), "LEVEL ${U64.to_str(level)} banked=${U64.to_str(banked)} points x${U64.to_str(level)} choices rotated lives=3 goal=answer 4/6 correct")
    } else {
        challenge_msg(model, fresh_challenge(ch.banked, ch.level, ch.seed, ch.attempt + 1), "RETRY level=${U64.to_str(ch.level)} banked=${U64.to_str(ch.banked)} run score forfeited, questions/choices rotated lives=3 goal=answer 4/6 correct")
    }
}

challenge_base_points : U64 -> U64
challenge_base_points = |round| match round {
    0 => 100
    1 => 125
    2 => 150
    3 => 175
    4 => 200
    _ => 250
}

challenge_grade : U64, U64, U64 -> Str
challenge_grade = |correct, score, level| {
    if correct >= 6 {
        "S"
    } else if correct == 5 {
        "A"
    } else if correct == 4 and score >= 600 * level {
        "B"
    } else if correct == 4 {
        "C"
    } else {
        "-"
    }
}

## Most gross points `correct` answers can have earned at `level`
## (latest bases plus the longest streak); restored scores cap here.
challenge_max_score : U64, U64 -> U64
challenge_max_score = |correct, level| {
    base = match correct {
        0 => 0
        1 => 250
        2 => 475
        3 => 700
        4 => 925
        5 => 1150
        _ => 1375
    }
    base * level
}

## Most banked points a profile/run at `level` can legitimately hold:
## perfect wins at every earlier level (level 99 repeats, so the
## flat 10000000 restore cap applies there instead).
challenge_banked_cap : U64 -> U64
challenge_banked_cap = |level| if level >= 99 { 10000000 } else { 1375 * (level - 1) * level / 2 }

challenge_display_round : Challenge -> U64
challenge_display_round = |ch| if ch.round >= 6 { 6 } else { ch.round + 1 }

## Choices rotate by level, init seed and attempt, and question order
## rotates by seed and attempt, so no run (harder, retried, restarted
## or differently seeded) replays from memorised answer numbers.
challenge_choice_offset : Challenge -> U64
challenge_choice_offset = |ch| ((if ch.level == 0 { 0 } else { ch.level - 1 }) + ch.seed + ch.attempt) % 4

challenge_displayed_choices : ChallengeQuestion, Challenge -> List(Str)
challenge_displayed_choices = |q, ch| {
    offset = challenge_choice_offset(ch)
    List.map_with_index(q.choices, |_choice, i| List.get(q.choices, (i + offset) % 4) ?? "")
}

challenge_displayed_correct : ChallengeQuestion, Challenge -> U64
challenge_displayed_correct = |q, ch| ((q.correct - 1 + 4 - challenge_choice_offset(ch)) % 4) + 1

challenge_question_at : Challenge -> ChallengeQuestion
challenge_question_at = |ch| {
    round = if ch.round > 5 { 5 } else { ch.round }
    idx = (round + ch.seed + ch.attempt) % 6
    List.get(challenge_questions, idx) ?? {
        prompt: "What is the default Gopher port?",
        choices: ["80", "70", "443", "21"],
        correct: 2,
        hint: "The sample menus point at gopher.local on this port.",
        explain: "Gopher's default port is 70.",
    }
}

## Six escalating rounds, derived from this app's parser, sample menus
## and live-fetch code so every answer matches the implementation.
challenge_questions : List(ChallengeQuestion)
challenge_questions = [
    {
        prompt: "What is the default TCP port a Gopher server listens on (the port in every sample menu line here)?",
        choices: ["80 (HTTP)", "70", "443 (HTTPS)", "21 (FTP)"],
        correct: 2,
        hint: "The sample menus point at gopher.local on this port.",
        explain: "Gopher's default port is 70.",
    },
    {
        prompt: "In the sample root menu, type 0 and type 1 items are:",
        choices: [
            "0 = directory, 1 = text document",
            "0 = search selector, 1 = info line",
            "0 = text document, 1 = directory/submenu",
            "0 = image, 1 = binary bundle",
        ],
        correct: 3,
        hint: "follow 2 opens a document; follow 3 opens the Guides submenu.",
        explain: "Type 0 is a text document, type 1 a directory (submenu).",
    },
    {
        prompt: "A type 7 menu item (Search Gopher Space in the root menu) is:",
        choices: [
            "An HTML link to a web page",
            "A binary file to download",
            "An informational line, not selectable",
            "A search selector: send a query, get a result menu back",
        ],
        correct: 4,
        hint: "Try it: search <query> echoes the query in a generated results menu.",
        explain: "Type 7 is a search selector; the client sends a query and shows the result menu.",
    },
    {
        prompt: "A Gophermap menu line is tab-separated. After the type character + display text, the fields are, in order:",
        choices: [
            "selector, host, port",
            "host, port, selector",
            "port, selector, host",
            "selector, port, host",
        ],
        correct: 1,
        hint: "Think of dial <host> <port> [selector]: the line carries where to ask and what to ask for.",
        explain: "Menu lines are type+display TAB selector TAB host TAB port, ended by a lone dot line.",
    },
    {
        prompt: "The sample root menu ends with types 9, g, I and h. They are:",
        choices: [
            "9 = info, g = text, I = directory, h = search",
            "9 = binary, g = GIF image, I = image, h = HTML link",
            "9 = error, g = directory, I = text, h = binary",
            "9 = HTML link, g = image, I = GIF, h = info",
        ],
        correct: 2,
        hint: "A bundle, a banner graphic, a diagram and a web portal, in that order.",
        explain: "9 binary, g GIF, I image, h HTML link (its selector starts URL:).",
    },
    {
        prompt: "Final round: which pairing is right for this viewer?",
        choices: [
            "Type 3 = search selector, fetched menus labelled gemini://host:70/selector",
            "Type 3 = directory, fetched menus labelled https://host/selector",
            "Type 3 = info line, fetched menus labelled gopher://host/selector (no port)",
            "Type 3 = error, fetched menus labelled gopher://host:70/selector",
        ],
        correct: 4,
        hint: "The parser accepts type 3 as a valid type, and a dialled menu's selector shows the scheme and port.",
        explain: "Type 3 is an error item; Gopher URLs look like gopher://host:70/selector.",
    },
]

challenge_hud_line : Challenge -> Str
challenge_hud_line = |ch| "CHALLENGE goal=4/6 correct score=${U64.to_str(ch.score)} banked=${U64.to_str(ch.banked)} round=${U64.to_str(challenge_display_round(ch))}/6 lives=${U64.to_str(ch.lives)} streak=${U64.to_str(ch.streak)} level=${U64.to_str(ch.level)} correct=${U64.to_str(ch.correct)}/6 debt=${U64.to_str(ch.debt)}"

challenge_banner_line : Challenge -> Str
challenge_banner_line = |ch| {
    if ch.won {
        "*** YOU WIN grade=${ch.grade} correct=${U64.to_str(ch.correct)}/6 score=${U64.to_str(ch.score)} banked=${U64.to_str(ch.banked)} - next banks score into harder level ${U64.to_str(challenge_next_level(ch.level))}, challenge off exits ***"
    } else {
        grade_label = if ch.grade == "" { "F" } else { ch.grade }
        "*** GAME OVER grade=${grade_label} correct=${U64.to_str(ch.correct)}/6 score=${U64.to_str(ch.score)} banked=${U64.to_str(ch.banked)} - next retries level ${U64.to_str(ch.level)} (run score forfeited, banked kept), challenge off exits ***"
    }
}

## HUD + question/banner + declared button row, shared by the semantic
## view and the stdio view while a challenge is active.
challenge_view_lines : Model -> List(Str)
challenge_view_lines = |model| {
    ch = model.challenge
    hud = challenge_hud_line(ch)
    if ch.phase != "play" {
        [hud, challenge_banner_line(ch), challenge_button_row(ch)]
    } else {
        q = challenge_question_at(ch)
        danger_lines = if ch.lives == 1 {
            ["DANGER last life - one more wrong answer ends the run!"]
        } else {
            []
        }
        choice_lines = List.map_with_index(
            challenge_displayed_choices(q, ch),
            |choice, i| "${U64.to_str(i + 1)}) ${choice}",
        )
        List.concat(
            List.concat([hud], danger_lines),
            List.concat(
                ["Q${U64.to_str(challenge_display_round(ch))}/6 ${q.prompt}"],
                List.concat(choice_lines, [challenge_button_row(ch)]),
            ),
        )
    }
}

challenge_json : Challenge -> RocJson
challenge_json = |ch| RocJson.Object([
    { key: "active", value: RocJson.Bool(ch.active) },
    { key: "phase", value: RocJson.String(ch.phase) },
    { key: "round", value: RocJson.Number(U64.to_str(ch.round)) },
    { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
    { key: "banked", value: RocJson.Number(U64.to_str(ch.banked)) },
    { key: "level", value: RocJson.Number(U64.to_str(ch.level)) },
    { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
    { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
    { key: "correct", value: RocJson.Number(U64.to_str(ch.correct)) },
    { key: "hint_used", value: RocJson.Bool(ch.hint_used) },
    { key: "won", value: RocJson.Bool(ch.won) },
    { key: "grade", value: RocJson.String(ch.grade) },
    { key: "seed", value: RocJson.Number(U64.to_str(ch.seed)) },
    { key: "attempt", value: RocJson.Number(U64.to_str(ch.attempt)) },
    { key: "debt", value: RocJson.Number(U64.to_str(ch.debt)) },
])

## Legacy snapshots have no `challenge` key and restore to the idle
## viewer exactly as before. A recorded profile (inactive, with
## banked/level/seed/attempt) restores as that profile, never dropped.
## Active states are normalised: values are clamped, and phase/won/
## grade are recomputed from round/lives/correct/score, so a crafted
## or inconsistent snapshot cannot claim a win or bank points through
## `next` without actually finishing a run.
restore_challenge : RocJson -> Challenge
restore_challenge = |obj| match RocJson.get(obj, "challenge") {
    Err(_) => idle_challenge
    Ok(cobj) => {
        raw_round = RocJson.get_digits_u64_or(cobj, "round", 19, 0)
        raw_lives = RocJson.get_digits_u64_or(cobj, "lives", 19, 3)
        raw_correct = RocJson.get_digits_u64_or(cobj, "correct", 19, 0)
        raw_level = RocJson.get_digits_u64_or(cobj, "level", 19, 1)
        raw_score = RocJson.get_digits_u64_or(cobj, "score", 19, 0)
        raw_banked = RocJson.get_digits_u64_or(cobj, "banked", 19, 0)
        raw_streak = RocJson.get_digits_u64_or(cobj, "streak", 19, 0)
        raw_debt = RocJson.get_digits_u64_or(cobj, "debt", 19, 0)
        round = if raw_round > 6 { 6 } else { raw_round }
        level = if raw_level == 0 { 1 } else if raw_level > 99 { 99 } else { raw_level }
        banked = if raw_banked > challenge_banked_cap(level) { challenge_banked_cap(level) } else { raw_banked }
        seed = RocJson.get_digits_u64_or(cobj, "seed", 19, 0) % 1000000
        attempt = RocJson.get_digits_u64_or(cobj, "attempt", 19, 0) % 1000000
        if !RocJson.get_bool_or(cobj, "active", Bool.False) {
            {
                ..idle_challenge,
                banked: banked,
                level: level,
                seed: seed,
                attempt: attempt,
            }
        } else {
            # Answered rounds: `round`, plus the fatal round itself
            # when lives hit 0 before the last round (round does not
            # advance on a fatal wrong answer). Correct/lives/score/
            # streak/debt are then derived or capped to what that
            # many answers can actually produce, so an inconsistent
            # or forged state cannot claim correct answers, lives,
            # score or banked points it never earned.
            answered = if round >= 6 { 6 } else if raw_lives == 0 { round + 1 } else { round }
            correct = if raw_correct > answered { answered } else { raw_correct }
            wrong = answered - correct
            lives = if wrong >= 3 { 0 } else { 3 - wrong }
            score_cap = challenge_max_score(correct, level)
            score = if raw_score > score_cap { score_cap } else { raw_score }
            streak = if raw_streak > correct { correct } else { raw_streak }
            debt_cap = 150 * level
            debt = if raw_debt > debt_cap { debt_cap } else { raw_debt }
            terminal = lives == 0 or round >= 6
            won_run = terminal and lives > 0 and correct >= 4
            {
                active: Bool.True,
                phase: if terminal { "over" } else { "play" },
                round: round,
                score: score,
                banked: banked,
                level: level,
                lives: lives,
                streak: streak,
                correct: correct,
                hint_used: RocJson.get_bool_or(cobj, "hint_used", Bool.False) and !terminal,
                won: won_run,
                grade: if won_run { challenge_grade(correct, score, level) } else if terminal { "F" } else { "" },
                seed: seed,
                attempt: attempt,
                debt: debt,
            }
        }
    }
}

# --- Inline expect tests ---

# 1. Sample root gophermap parses all 5 core types i/0/1/7/h plus 9/g/I cleanly up to '.' terminator
expect {
    m0 = init(0)
    has_type = |t| List.any(m0.items, |it| it.item_type == t and !it.degraded)
    has_type("i")
    and has_type("0")
    and has_type("1")
    and has_type("7")
    and has_type("h")
    and has_type("9")
    and has_type("g")
    and has_type("I")
    and m0.degraded_count == 0
    and Str.contains(view(m0), "\"kind\":\"semantic\"")
    and !Line.has_escape(stdio_view(m0))
    and wants(m0) == "{}"
}

# 2. Type-7 search selector echoes query in generated search results menu
expect {
    m1 = update(init(0), 1, "search roc-pure")
    m1.view_mode == "menu"
    and m1.last_query == "roc-pure"
    and List.len(m1.items) >= 3
    and Str.contains(stdio_view(m1), "roc-pure")
    and !Line.has_escape(stdio_view(m1))
}

# 3. RFC 1436 dot-unstuffing on Type-0 doc and direct `unstuff` command
expect {
    m1 = update(init(0), 1, "open /doc/1")
    m2 = update(m1, 1, "back")
    m3 = update(init(0), 1, "unstuff ..escaped leading dot")
    m1.view_mode == "doc"
    and List.any(m1.doc_lines, |ln| ln == ".escaped leading dot")
    and m2.current_selector == "/"
    and List.any(m3.doc_lines, |ln| ln == ".escaped leading dot")
    and !Line.has_escape(stdio_view(m1))
}

# 4. Malformed line degradation + ANSI ESC stripping into informational type 'i' with degraded=true
expect {
    raw = "\u(1b)[31mBrokenLineNoTabs\r\n0Good Line\t/doc/1\t127.0.0.1\t70\r\n.\r\n"
    m1 = update(init(0), 1, "parse ${raw}")
    first = List.get(m1.items, 0) ?? { item_type: "", display: "", selector: "", host: "", port: 0, degraded: Bool.False }
    second = List.get(m1.items, 1) ?? { item_type: "", display: "", selector: "", host: "", port: 0, degraded: Bool.True }
    List.len(m1.items) == 2
    and m1.degraded_count == 1
    and first.item_type == "i"
    and first.degraded
    and first.display == "BrokenLineNoTabs"
    and !Line.has_escape(first.display)
    and second.item_type == "0"
    and !second.degraded
    and second.display == "Good Line"
    and second.selector == "/doc/1"
    and !Line.has_escape(stdio_view(m1))
}

# 5. Follow menu items: follow 2 opens Type-0 doc, follow 3 opens submenu
expect {
    m0 = init(0)
    m_doc = update(m0, 1, "follow 2")
    m_dir = update(m0, 1, "follow 3")
    m_doc.view_mode == "doc"
    and m_doc.current_selector == "/doc/1"
    and m_dir.view_mode == "menu"
    and m_dir.current_selector == "/dir/guides"
}

# 6. Snapshot / restore round-trip and total malformed restore
expect {
    m1 = update(update(init(0), 1, "search roc-pure"), 1, "open /doc/1")
    rt = restore(snapshot(m1))
    bad = restore("<<<not-json>>>")
    snapshot(rt) == snapshot(m1)
    and records(rt) == records(m1)
    and view(rt) == view(m1)
    and bad.current_selector == "/"
}

expect {
    alpha = update(init(0), 1, "search alpha one")
    beta = update(alpha, 1, "search beta two")
    doc = update(beta, 1, "open /doc/1")
    back_beta = update(doc, 1, "back")
    back_alpha = update(back_beta, 1, "back")
    root = update(back_alpha, 1, "back")
    back_beta.current_selector == "/search?beta two"
    and back_beta.last_query == "beta two"
    and back_beta.raw_payload == beta.raw_payload
    and back_alpha.current_selector == "/search?alpha one"
    and back_alpha.last_query == "alpha one"
    and back_alpha.raw_payload == alpha.raw_payload
    and root.current_selector == "/"
    and List.is_empty(root.history)
}

expect {
    default_search = update(init(0), 1, "open /search?")
    alpha = update(init(0), 1, "search alpha one")
    doc = update(alpha, 1, "open /doc/1")
    reopened = update(doc, 1, "open /search?")
    malformed_prior = { ..doc, last_query: "  " }
    rejected = update(malformed_prior, 1, "open /search?")
    default_search.last_query == "gopher"
    and reopened.last_query == "alpha one"
    and reopened.raw_payload == alpha.raw_payload
    and rejected.last_msg == "ERR empty_search_query"
    and rejected.current_selector == doc.current_selector
    and rejected.history == doc.history
}

expect {
    first = update(init(0), 1, "search alpha one")
    repeated = update(first, 1, "search    alpha one   ")
    distinct = update(repeated, 1, "search beta two")
    resumed = restore(snapshot(distinct))
    back_alpha = update(resumed, 1, "back")
    back_root = update(back_alpha, 1, "back")
    repeated.current_selector == first.current_selector
    and repeated.raw_payload == first.raw_payload
    and repeated.history == ["/"]
    and resumed.history == ["/", "/search?alpha one"]
    and back_alpha.current_selector == "/search?alpha one"
    and back_alpha.raw_payload == first.raw_payload
    and back_root.current_selector == "/" and List.is_empty(back_root.history)
}

## Every byte value from `next` to 255, for the base64 round trip.
byte_run : U64, List(U8) -> List(U8)
byte_run = |next, acc| if next > 255 { acc } else { byte_run(next + 1, List.append(acc, next.to_u8_wrap())) }

# Base64 (RFC 4648 section 10 test vectors) and a byte round trip.
expect {
    vectors = ["", "f", "fo", "foo", "foob", "fooba", "foobar"]
    encoded = List.map(vectors, |v| b64_encode(Str.to_utf8(v)))
    all_bytes = byte_run(0, [])
    encoded == ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYg==", "Zm9vYmE=", "Zm9vYmFy"]
    and List.map(encoded, |e| RocText.text_of(b64_decode(e))) == vectors
    and b64_decode(b64_encode(all_bytes)) == all_bytes
    and b64_decode("Zm9v!") == []
    and b64_decode("Zg==Zg==") == []
}

# A live fetch: `dial` asks for `net.connect`, then `net.send` of the
# selector line (RFC 1436: selector then CRLF), reads base64 data
# events and parses the menu when the server hangs up.
expect {
    m1 = update(init(0), 1, "dial gopher.example.org 70 /dir")
    m2 = update(m1, 0, "{\"cap\":\"result\",\"id\":\"net-1\",\"ok\":true,\"value\":{\"socket\":7,\"protocol\":\"tcp\"}}")
    m3 = update(m2, 0, "{\"cap\":\"result\",\"id\":\"net-2\",\"ok\":true,\"value\":{\"socket\":7,\"bytes\":6}}")
    part1 = b64_encode(Str.to_utf8("1Docs\t/docs\tgopher.example.org\t70\r\n0Read"))
    part2 = b64_encode(Str.to_utf8("me\t/readme\tgopher.example.org\t70\r\n.\r\n"))
    m4 = update(m3, 0, "{\"cap\":\"net\",\"socket\":7,\"type\":\"data\",\"data\":\"${part1}\"}")
    m5 = update(m4, 0, "{\"cap\":\"net\",\"socket\":7,\"type\":\"data\",\"data\":\"${part2}\"}")
    m6 = update(m5, 0, "{\"cap\":\"net\",\"socket\":7,\"type\":\"closed\",\"reason\":\"remote_closed\"}")
    second = List.get(m6.items, 1) ?? { item_type: "", display: "", selector: "", host: "", port: 0, degraded: Bool.True }
    wants(m1) == "{\"v\":1,\"requests\":[{\"id\":\"net-1\",\"cap\":\"net.connect\",\"args\":{\"host\":\"gopher.example.org\",\"port\":70,\"protocol\":\"tcp\"}}]}"
    and wants(m2) == "{\"v\":1,\"requests\":[{\"id\":\"net-2\",\"cap\":\"net.send\",\"args\":{\"socket\":7,\"data\":\"L2Rpcg0K\"}}]}"
    and wants(m3) == "{}"
    and m6.view_mode == "menu"
    and m6.current_selector == "gopher://gopher.example.org:70/dir"
    and List.len(m6.items) == 2
    and second.display == "Readme"
    and second.selector == "/readme"
    and m6.history == ["/"]
    and m6.net.stage == "idle"
    and wants(m6) == "{}"
    and !Line.has_escape(stdio_view(m6))
}

# Following an item on another host fetches it live; a type-0 item is
# shown as a dot-unstuffed document.
expect {
    menu = "0Notes\tnotes.txt\tfar.example\t7070\r\n.\r\n"
    m1 = update(update(init(0), 1, "parse ${menu}"), 1, "follow 1")
    m2 = update(m1, 0, "{\"cap\":\"result\",\"id\":\"net-1\",\"ok\":true,\"value\":{\"socket\":3,\"protocol\":\"tcp\"}}")
    m3 = update(m2, 0, "{\"cap\":\"result\",\"id\":\"net-2\",\"ok\":true,\"value\":{\"socket\":3,\"bytes\":11}}")
    body = b64_encode(Str.to_utf8("hello\r\n..dotted\r\n.\r\n"))
    m4 = update(m3, 0, "{\"cap\":\"net\",\"socket\":3,\"type\":\"data\",\"data\":\"${body}\"}")
    m5 = update(m4, 0, "{\"cap\":\"net\",\"socket\":3,\"type\":\"closed\",\"reason\":\"remote_closed\"}")
    Str.contains(wants(m1), "\"host\":\"far.example\",\"port\":7070")
    and m5.view_mode == "doc"
    and m5.doc_lines == ["hello", ".dotted"]
    and m5.current_selector == "gopher://far.example:7070/notes.txt"
}

# A refused dial reports the host's error and leaves nothing
# outstanding; events for other ids or sockets change nothing, and a
# second dial waits for the first.
expect {
    m1 = update(init(0), 1, "dial gopher.example.org 70")
    busy = update(m1, 1, "dial other.example 70")
    stray = update(m1, 0, "{\"cap\":\"result\",\"id\":\"net-9\",\"ok\":true,\"value\":{\"socket\":1}}")
    refused = update(m1, 0, "{\"cap\":\"result\",\"id\":\"net-1\",\"ok\":false,\"error\":\"bad_args\",\"reason\":\"host_not_allowed\"}")
    other = update(update(m1, 0, "{\"cap\":\"result\",\"id\":\"net-1\",\"ok\":true,\"value\":{\"socket\":5}}"), 0, "{\"cap\":\"net\",\"socket\":6,\"type\":\"closed\",\"reason\":\"remote_closed\"}")
    bad = update(init(0), 1, "dial gopher.example.org 0")
    busy.last_msg == "ERR busy fetching gopher.example.org"
    and wants(busy) == wants(m1)
    and stray.net == m1.net
    and refused.last_msg == "ERR net bad_args host_not_allowed"
    and wants(refused) == "{}"
    and other.net.stage == "send"
    and bad.last_msg == "ERR usage: dial <host> <port> [selector]"
    and wants(bad) == "{}"
}

# The request counter survives a snapshot, so a resumed viewer never
# reuses an answered request id.
expect {
    m1 = update(init(0), 1, "dial gopher.example.org 70")
    m2 = update(m1, 0, "{\"cap\":\"result\",\"id\":\"net-1\",\"ok\":false,\"error\":\"failed\",\"reason\":\"connect_failed\"}")
    resumed = restore(snapshot(m2))
    again = update(resumed, 1, "dial gopher.example.org 70")
    Str.contains(wants(again), "\"id\":\"net-2\"")
}

# Challenge: full WIN path (answers 2,3,4,1,2,4), HUD + button row in
# both views, streak scoring 1000 base + 375 streak bonus = 1375, grade S.
expect {
    m_start = update(init(0), 1, "challenge")
    m1 = update(m_start, 1, "2")
    m2 = update(m1, 1, "answer 3")
    m3 = update(m2, 1, "4")
    m4 = update(m3, 1, "answer 1")
    m5 = update(m4, 1, "2")
    m_win = update(m5, 1, "answer 4")
    m_start.challenge.active
    and Str.contains(stdio_view(m_start), "CHALLENGE goal=4/6 correct score=0 banked=0 round=1/6 lives=3 streak=0")
    and Str.contains(stdio_view(m_start), "Buttons: [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Restart] [Help] [Challenge Off]")
    and !Str.contains(stdio_view(m_start), "[Next]")
    and Str.contains(stdio_view(m_win), "Buttons: [Next] [Restart] [Help] [Challenge Off]")
    and Str.contains(view(m_start), "[Answer 1]")
    and m_win.challenge.phase == "over"
    and m_win.challenge.won
    and m_win.challenge.grade == "S"
    and m_win.challenge.correct == 6
    and m_win.challenge.lives == 3
    and m_win.challenge.streak == 6
    and m_win.challenge.score == 1375
    and Str.contains(m_win.last_msg, "YOU WIN grade=S")
    and Str.contains(stdio_view(m_win), "YOU WIN grade=S")
    and Str.contains(stdio_view(m_win), "score=1375")
    and !Line.has_escape(stdio_view(m_win))
}

# Challenge: full LOSE path - three wrong answers spend all 3 lives,
# DANGER warning on the last life, run ends immediately.
expect {
    m_start = update(init(0), 1, "challenge")
    m1 = update(m_start, 1, "answer 1")
    m2 = update(m1, 1, "1")
    m_lose = update(m2, 1, "answer 1")
    m_after = update(m_lose, 1, "answer 4")
    m1.challenge.lives == 2
    and m2.challenge.lives == 1
    and Str.contains(m2.last_msg, "DANGER last life!")
    and Str.contains(stdio_view(m2), "DANGER last life")
    and m_lose.challenge.phase == "over"
    and !m_lose.challenge.won
    and m_lose.challenge.lives == 0
    and m_lose.challenge.correct == 0
    and Str.contains(m_lose.last_msg, "GAME OVER")
    and Str.contains(stdio_view(m_lose), "GAME OVER")
    and Str.contains(m_after.last_msg, "ERR challenge_over")
    and m_after.challenge.lives == 0
}

# Challenge: hint costs 25 x level pts once per round; at score 0 the
# unpaid cost is debt repaid from the next correct answer (never free),
# and a hinted correct answer does not grow the streak.
expect {
    m_start = update(init(0), 1, "challenge")
    m_floor = update(m_start, 1, "hint")
    m1 = update(m_floor, 1, "2")
    m_hint = update(m1, 1, "hint")
    m_again = update(m_hint, 1, "hint")
    m2 = update(m_again, 1, "3")
    m_hint2 = update(m2, 1, "hint")
    m_floor.challenge.score == 0
    and m_floor.challenge.debt == 25
    and m1.challenge.score == 75
    and m1.challenge.debt == 0
    and m1.challenge.streak == 0
    and m_hint.challenge.score == 50
    and Str.contains(m_hint.last_msg, "HINT -25pts score=50")
    and Str.contains(m_hint.last_msg, "follow 2 opens a document")
    and Str.contains(m_again.last_msg, "ERR hint already used")
    and m_again.challenge.score == 50
    and m2.challenge.score == 175
    and m_hint2.challenge.score == 150
}

# Challenge: `next` is refused mid-game; after game over it banks the
# score into a harder level (points x2, choices rotated: Q1's correct
# answer moves from position 2 to position 1).
expect {
    play = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))
    m_start = update(init(0), 1, "challenge")
    m_locked = update(m_start, 1, "next")
    m_win = play(init(0), ["challenge", "2", "3", "4", "1", "2", "4"])
    m_level2 = update(m_win, 1, "next")
    m_answer = update(m_level2, 1, "1")
    Str.contains(m_locked.last_msg, "ERR challenge_next_locked")
    and m_locked.challenge.round == 0
    and m_locked.challenge.lives == 3
    and m_level2.challenge.phase == "play"
    and m_level2.challenge.level == 2
    and m_level2.challenge.banked == 1375
    and m_level2.challenge.score == 0
    and m_level2.challenge.round == 0
    and m_level2.challenge.lives == 3
    and Str.contains(stdio_view(m_level2), "1) 70")
    and m_answer.challenge.correct == 1
    and m_answer.challenge.score == 200
}

# Challenge: snapshot round-trip mid-challenge restores exactly.
expect {
    m_mid = update(update(update(init(0), 1, "challenge"), 1, "2"), 1, "hint")
    rt = restore(snapshot(m_mid))
    Str.contains(snapshot(m_mid), "\"challenge\"")
    and Str.contains(records(m_mid), "\"challenge\"")
    and snapshot(rt) == snapshot(m_mid)
    and records(rt) == records(m_mid)
    and view(rt) == view(m_mid)
    and rt.challenge.active
    and rt.challenge.round == 1
    and rt.challenge.score == 75
    and rt.challenge.hint_used
}

# Challenge: legacy snapshots (no challenge key) restore as the plain
# viewer, and idle records/snapshots carry no challenge key at all.
expect {
    legacy = "{\"v\":1,\"app\":\"gopher-viewer\",\"current_selector\":\"/doc/1\",\"view_mode\":\"doc\",\"raw_payload\":\"hello\\r\\n.\\r\\n\",\"history\":[],\"last_query\":\"\",\"steps\":3,\"last_msg\":\"READY\",\"net_req\":0}"
    restored = restore(legacy)
    restored.current_selector == "/doc/1"
    and restored.doc_lines == ["hello"]
    and restored.steps == 3
    and !restored.challenge.active
    and !Str.contains(snapshot(init(0)), "\"challenge\"")
    and !Str.contains(records(init(0)), "\"challenge\"")
    and snapshot(restore(snapshot(init(0)))) == snapshot(init(0))
    and Str.contains(stdio_view(init(0)), "[Challenge]")
    and Str.contains(view(init(0)), "[Challenge]")
}

# Challenge: `challenge off` / `quit` exit to the viewer; idle viewer
# behaviour for bare digits, hint, next and quit is unchanged; an
# out-of-range answer costs nothing.
expect {
    m_start = update(init(0), 1, "challenge")
    m_bad = update(m_start, 1, "answer 9")
    m_quit = update(m_start, 1, "quit")
    m_off = update(update(m_start, 1, "2"), 1, "challenge off")
    Str.contains(m_bad.last_msg, "ERR usage: answer <1-4>")
    and m_bad.challenge.lives == 3
    and m_bad.challenge.round == 0
    and !m_quit.challenge.active
    and m_quit.current_selector == "/"
    and Str.contains(m_quit.last_msg, "CHALLENGE OFF")
    and !m_off.challenge.active
    and Str.contains(m_off.last_msg, "CHALLENGE OFF")
    and update(init(0), 1, "1").last_msg == "OK ev=1"
    and update(init(0), 1, "hint").last_msg == "OK ev=hint"
    and update(init(0), 1, "next").last_msg == "OK ev=next"
    and update(init(0), 1, "quit").last_msg == "BYE"
    and Str.contains(update(init(0), 1, "help").last_msg, "challenge")
}

# Challenge: 4/6 wins with grade B, or C when hint costs/debt drag the
# score under 600; one life remains either way.
expect {
    play = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))
    m_b = play(init(0), ["challenge", "2", "3", "1", "2", "2", "4"])
    m_c = play(init(0), ["challenge", "hint", "2", "hint", "3", "hint", "4", "hint", "1", "hint", "1", "hint", "1"])
    m_b.challenge.won
    and m_b.challenge.correct == 4
    and m_b.challenge.lives == 1
    and m_b.challenge.score == 725
    and m_b.challenge.grade == "B"
    and m_c.challenge.won
    and m_c.challenge.correct == 4
    and m_c.challenge.lives == 1
    and m_c.challenge.score == 400
    and m_c.challenge.grade == "C"
}

# Challenge: losing cannot farm levels or banked points - `next` after
# a loss retries the same level with the run score forfeited and the
# questions/choices rotated, and the retry can be played to a win.
expect {
    play = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))
    m_lose = play(init(0), ["challenge", "2", "1", "1", "2"])
    m_retry = update(m_lose, 1, "next")
    m_win = play(m_retry, ["2", "3", "4", "1", "3", "1"])
    m_level2 = update(m_win, 1, "next")
    m_lose.challenge.phase == "over"
    and !m_lose.challenge.won
    and m_lose.challenge.score == 100
    and Str.contains(m_lose.last_msg, "next retries level 1")
    and m_retry.challenge.level == 1
    and m_retry.challenge.banked == 0
    and m_retry.challenge.score == 0
    and m_retry.challenge.attempt == 1
    and Str.contains(m_retry.last_msg, "RETRY level=1")
    and m_win.challenge.won
    and m_win.challenge.grade == "S"
    and m_win.challenge.score == 1375
    and m_level2.challenge.level == 2
    and m_level2.challenge.banked == 1375
}

# Challenge: the init seed rotates question order and choice positions
# (seed 1 answers differ from seed 0), uppercase and word commands are
# the same commands, and an idle seeded profile survives a snapshot.
expect {
    play = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))
    m_win = play(init(1), ["CHALLENGE", "ANSWER two", "three", "4", "one", "3", "1"])
    m_bad = play(init(1), ["challenge", "answr 2", "answer 2 please", "hint please"])
    rt = restore(snapshot(init(7)))
    m_win.challenge.won
    and m_win.challenge.grade == "S"
    and m_win.challenge.correct == 6
    and m_win.challenge.score == 1375
    and Str.contains(m_bad.last_msg, "ERR usage: hint")
    and m_bad.challenge.round == 0
    and m_bad.challenge.lives == 3
    and m_bad.challenge.debt == 0
    and Str.contains(update(init(0), 1, "opne /doc/1").last_msg, "ERR unknown_command=opne")
    and rt.challenge.seed == 7
    and !rt.challenge.active
    and snapshot(rt) == snapshot(init(7))
}

# Challenge: exit keeps banked/level as a profile through snapshot and
# restart (reset never wipes progression or the viewer), hint cost
# scales with level, and a crafted snapshot cannot claim a win/bank.
expect {
    play = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))
    m_level2 = play(init(0), ["challenge", "2", "3", "4", "1", "2", "4", "next"])
    m_off = update(m_level2, 1, "Challenge Off")
    rt = restore(snapshot(m_off))
    m_resumed = update(rt, 1, "challenge")
    m_restart = update(m_resumed, 1, "Restart")
    m_hint = update(m_restart, 1, "Hint")
    m_answer = update(m_hint, 1, "Answer 1")
    crafted = restore("{\"v\":1,\"app\":\"gopher-viewer\",\"current_selector\":\"/\",\"view_mode\":\"menu\",\"raw_payload\":\"iHi\\tfake\\tgopher.local\\t70\\r\\n.\\r\\n\",\"history\":[],\"last_query\":\"\",\"steps\":0,\"last_msg\":\"READY\",\"net_req\":0,\"challenge\":{\"active\":true,\"phase\":\"over\",\"round\":0,\"score\":999999,\"banked\":0,\"level\":50,\"lives\":3,\"streak\":6,\"correct\":6,\"hint_used\":false,\"won\":true,\"grade\":\"S\"}}")
    m_crafted_next = update(crafted, 1, "next")
    !m_off.challenge.active
    and m_off.challenge.banked == 1375
    and m_off.challenge.level == 2
    and m_off.current_selector == "/"
    and rt.challenge.banked == 1375
    and rt.challenge.level == 2
    and snapshot(rt) == snapshot(m_off)
    and m_resumed.challenge.level == 2
    and m_resumed.challenge.banked == 1375
    and Str.contains(m_restart.last_msg, "RESTART level=2")
    and m_hint.challenge.debt == 50
    and m_answer.challenge.correct == 1
    and m_answer.challenge.score == 150
    and m_answer.challenge.debt == 0
    and crafted.challenge.phase == "play"
    and !crafted.challenge.won
    and crafted.challenge.grade == ""
    and Str.contains(m_crafted_next.last_msg, "ERR challenge_next_locked")
    and Str.contains(stdio_view(m_restart), "[Restart] [Help] [Challenge Off]")
}

# Challenge (second pass): button-only WIN to completion - every
# declared `Buttons: [...]` label is typed verbatim, rows are
# state-aware (no dead Next mid-run, no dead Answer/Hint after the
# win), and Next escalates to a banked level 2.
expect {
    play = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))
    m_idle = init(0)
    m_start = update(m_idle, 1, "Challenge")
    m_win = play(m_start, ["Answer 2", "Answer 3", "Answer 4", "Answer 1", "Answer 2", "Answer 4"])
    m_level2 = update(m_win, 1, "Next")
    Str.contains(stdio_view(m_idle), "Buttons: [Challenge] [Help]")
    and Str.contains(stdio_view(m_idle), "goal=answer 4/6 correct")
    and Str.contains(stdio_view(m_start), "Buttons: [Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Restart] [Help] [Challenge Off]")
    and !Str.contains(stdio_view(m_start), "[Next]")
    and Str.contains(view(m_start), "Buttons: [Answer 1]")
    and m_win.challenge.won
    and m_win.challenge.grade == "S"
    and m_win.challenge.correct == 6
    and Str.contains(stdio_view(m_win), "Buttons: [Next] [Restart] [Help] [Challenge Off]")
    and !Str.contains(stdio_view(m_win), "[Answer")
    and !Str.contains(stdio_view(m_win), "[Hint]")
    and m_level2.challenge.level == 2
    and m_level2.challenge.banked == 1375
    and m_level2.challenge.lives == 3
    and Str.contains(stdio_view(m_level2), "Buttons: [Answer 1]")
    and !Str.contains(stdio_view(m_level2), "[Next]")
}

# Challenge (second pass): button-only LOSE to completion grades F,
# Next retries the same level with nothing banked, and the rotated
# retry is then played button-only to a win.
expect {
    play = |m0, cmds| List.fold(cmds, m0, |m, c| update(m, 1, c))
    m_lose = play(init(0), ["Challenge", "Answer 1", "Answer 1", "Answer 1"])
    m_retry = update(m_lose, 1, "Next")
    m_win = play(m_retry, ["Answer 2", "Answer 3", "Answer 4", "Answer 1", "Answer 3", "Answer 1"])
    m_lose.challenge.phase == "over"
    and !m_lose.challenge.won
    and m_lose.challenge.grade == "F"
    and m_lose.challenge.lives == 0
    and Str.contains(m_lose.last_msg, "GAME OVER grade=F")
    and Str.contains(stdio_view(m_lose), "GAME OVER grade=F")
    and Str.contains(stdio_view(m_lose), "Buttons: [Next] [Restart] [Help] [Challenge Off]")
    and !Str.contains(stdio_view(m_lose), "[Answer")
    and m_retry.challenge.level == 1
    and m_retry.challenge.banked == 0
    and m_retry.challenge.score == 0
    and m_retry.challenge.lives == 3
    and m_win.challenge.won
    and m_win.challenge.grade == "S"
    and m_win.challenge.score == 1375
    and snapshot(restore(snapshot(m_lose))) == snapshot(m_lose)
}

# Challenge (second pass): no silent invalid input (empty, stray
# arguments, idle out-of-range answer), tab/slash terminal forms are
# the same commands, and forged snapshots are normalised to what the
# answered rounds can actually have earned.
expect {
    m0 = init(0)
    m_empty = update(m0, 1, "   ")
    m_start = update(m0, 1, "\t/challenge")
    m_ans = update(m_start, 1, "answer\t2")
    m_back = update(m0, 1, "back please")
    m_follow = update(m0, 1, "follow 2 please")
    m_search = update(m0, 1, "follow 4 roc")
    base = "{\"v\":1,\"app\":\"gopher-viewer\",\"current_selector\":\"/\",\"view_mode\":\"menu\",\"raw_payload\":\"iHi\\tfake\\tgopher.local\\t70\\r\\n.\\r\\n\",\"history\":[],\"last_query\":\"\",\"steps\":0,\"last_msg\":\"READY\",\"net_req\":0,\"challenge\":"
    forged = restore("${base}{\"active\":true,\"phase\":\"over\",\"round\":0,\"score\":999999,\"banked\":5000,\"level\":1,\"lives\":3,\"streak\":6,\"correct\":6,\"hint_used\":true,\"won\":true,\"grade\":\"S\",\"debt\":9999}}")
    capped = restore("${base}{\"active\":true,\"phase\":\"over\",\"round\":6,\"score\":999999,\"banked\":999999,\"level\":1,\"lives\":1,\"streak\":6,\"correct\":4,\"hint_used\":true,\"won\":true,\"grade\":\"S\"}}")
    capped_next = update(capped, 1, "next")
    profile_forged = restore("${base}{\"active\":false,\"banked\":5000,\"level\":1,\"seed\":0,\"attempt\":0}}")
    profile_real = restore("${base}{\"active\":false,\"banked\":1375,\"level\":2,\"seed\":0,\"attempt\":1}}")
    Str.contains(m_empty.last_msg, "ERR empty_command")
    and m_start.challenge.active
    and m_ans.challenge.correct == 1
    and Str.contains(m_back.last_msg, "ERR usage: back")
    and Str.contains(m_follow.last_msg, "ERR usage: follow")
    and m_follow.current_selector == "/"
    and m_search.last_query == "roc"
    and Str.contains(update(m0, 1, "answer 9").last_msg, "ERR usage: answer")
    and update(m0, 1, "answer 1").last_msg == "OK ev=answer"
    and forged.challenge.phase == "play"
    and !forged.challenge.won
    and forged.challenge.correct == 0
    and forged.challenge.score == 0
    and forged.challenge.streak == 0
    and forged.challenge.banked == 0
    and forged.challenge.debt == 150
    and forged.challenge.grade == ""
    and capped.challenge.won
    and capped.challenge.score == 925
    and capped.challenge.banked == 0
    and capped.challenge.grade == "B"
    and !capped.challenge.hint_used
    and capped_next.challenge.banked == 925
    and capped_next.challenge.level == 2
    and profile_forged.challenge.banked == 0
    and profile_real.challenge.banked == 1375
    and profile_real.challenge.level == 2
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"result\",\"id\":\"net.connect\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"result\",\"id\":\"net.connect\",\"ok\":true,\"value\":{}}")
    OptionalCap.is_refused(refused.refused_caps, "net.connect")
        and !Str.contains(wants(refused), "net.connect")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "net.connect")
}
