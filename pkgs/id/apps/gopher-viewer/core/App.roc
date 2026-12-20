import lib.Ui
import lib.Line
import lib.RocJson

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

GopherItem : {
    item_type : Str,
    display : Str,
    selector : Str,
    host : Str,
    port : U64,
    degraded : Bool,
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
init = |_seed| {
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
    }
}

## The outstanding request of a live fetch, if any.
wants : Model -> Str
wants = |model| {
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
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "requests", value: RocJson.Array([request]) },
        ]),
    )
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
update = |model, pid, raw_ev| {
    split = split_command_and_rest(raw_ev)
    if pid == 0 and Str.starts_with(raw_ev, "{") {
        handle_host_event(model, raw_ev)
    } else if split.cmd == "" {
        model
    } else {
        match split.cmd {
            "open" => cmd_open(model, split.rest)
            "follow" => cmd_follow(model, split.rest)
            "search" => cmd_search(model, split.rest)
            "parse" => cmd_parse(model, split.rest)
            "unstuff" => cmd_unstuff(model, split.rest)
            "back" => cmd_back(model)
            "dial" => cmd_dial(model, split.rest)
            "quit" => with_msg(model, "BYE")
            _ => with_msg(model, "OK ev=${Line.format_line(split.cmd)}")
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
        }
    } else if Str.starts_with(sel, "/search") {
        embedded =
            if Str.starts_with(sel, "/search?") {
                bytes_to_str(List.drop_first(Str.to_utf8(sel), 8))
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
        }
    }
}

cmd_follow : Model, Str -> Model
cmd_follow = |model, rest| {
    sub = split_command_and_rest(rest)
    idx = parse_u64_or(sub.cmd, 0)
    if idx < 1 or idx > List.len(model.items) {
        with_msg(model, "ERR invalid_item_index=${U64.to_str(idx)}")
    } else {
        match List.get(model.items, idx - 1) {
            Err(_) => with_msg(model, "ERR invalid_item_index=${U64.to_str(idx)}")
            Ok(it) => match it.item_type {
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

## `dial <host> <port> [selector]` fetches a menu from a live server.
cmd_dial : Model, Str -> Model
cmd_dial = |model, rest| {
    first = split_command_and_rest(rest)
    second = split_command_and_rest(first.rest)
    host = Line.sanitize(first.cmd)
    port = parse_u64_or(second.cmd, 0)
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
        cap = json_str_or(event, "cap", "")
        net = model.net
        if cap == "result" {
            id = json_str_or(event, "id", "")
            if net.stage == "idle" or id != "net-${U64.to_str(net.req)}" {
                model
            } else if !json_bool_or(event, "ok", Bool.False) {
                err = json_str_or(event, "error", "failed")
                reason = json_str_or(event, "reason", "")
                m = with_msg(model, trim_str("ERR net ${err} ${reason}"))
                { ..m, net: idle_net(net.req) }
            } else if net.stage == "connect" {
                socket = match RocJson.get(event, "value") {
                    Ok(value) => json_u64_or(value, "socket", 0)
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
        } else if cap == "net" and net.socket != 0 and json_u64_or(event, "socket", 0) == net.socket {
            kind = json_str_or(event, "type", "")
            if kind == "data" {
                chunk = b64_decode(json_str_or(event, "data", ""))
                room = max_fetch_bytes - List.len(net.buffer)
                next = if List.len(chunk) > room {
                    { ..net, buffer: List.concat(net.buffer, List.sublist(chunk, { start: 0, len: room })), truncated: Bool.True }
                } else {
                    { ..net, buffer: List.concat(net.buffer, chunk) }
                }
                { ..model, net: next }
            } else if kind == "closed" {
                finish_fetch(model, json_str_or(event, "reason", ""))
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
is_dot_terminator = |bytes| List.len(bytes) == 1 and byte_at(bytes, 0) == 46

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
            t_byte = byte_at(f0, 0)
            if !is_valid_gopher_type(t_byte) {
                degraded_item(line_bytes)
            } else {
                port_s = trim_str(Line.sanitize(bytes_to_str(f3)))
                if !is_all_digits_nonempty(port_s) {
                    degraded_item(line_bytes)
                } else {
                    disp_bytes = List.sublist(f0, { start: 1, len: List.len(f0) - 1 })
                    {
                        item_type: bytes_to_str([t_byte]),
                        display: Line.sanitize(bytes_to_str(disp_bytes)),
                        selector: Line.sanitize(bytes_to_str(f1)),
                        host: Line.sanitize(bytes_to_str(f2)),
                        port: parse_u64_or(port_s, 70),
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
        display: Line.sanitize(bytes_to_str(line_bytes)),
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
        b = byte_at(bytes, idx)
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
            unstuffed = if llen >= 2 and byte_at(lb, 0) == 46 and byte_at(lb, 1) == 46 {
                List.sublist(lb, { start: 1, len: llen - 1 })
            } else {
                lb
            }
            unstuff_loop(lines, idx + 1, len, List.append(acc, Line.sanitize(bytes_to_str(unstuffed))))
        }
    }
}

## Allow escaped `\t`, `\r`, `\n` sequences for single-line stdio invocation while
## preserving real control bytes (`\t`, `\r`, `\n`, `\u(1b)`) unmodified.
unescape_wire_tokens : Str -> Str
unescape_wire_tokens = |raw| {
    bytes = Str.to_utf8(raw)
    bytes_to_str(unescape_loop(bytes, 0, List.len(bytes), []))
}

unescape_loop : List(U8), U64, U64, List(U8) -> List(U8)
unescape_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b == 92 and idx + 1 < len {
            nxt = byte_at(bytes, idx + 1)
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

    doc = Ui.doc(
        "Gopher Viewer (${model.current_selector})",
        Ui.document([
            Ui.page("Gopher Viewer", [
                Ui.heading(1, "RFC 1436 Gopher Client"),
                Ui.status_bar_text(
                    "Gopher",
                    "selector=${model.current_selector} mode=${model.view_mode} items=${U64.to_str(List.len(model.items))} degraded=${U64.to_str(model.degraded_count)}",
                ),
                body_section,
                Ui.note(model.last_msg),
            ]),
        ]),
        [
            Ui.action("open_root", "open /", "Root Menu"),
            Ui.action("open_doc", "open /doc/1", "Sample Doc"),
            Ui.action("back", "back", "Back"),
        ],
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
    Line.format_lines(List.concat(header, body))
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
    encode_json_safe(
        RocJson.Object([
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
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    hist_json = List.map(model.history, |h| RocJson.String(h))
    encode_json_safe(
        RocJson.Object([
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
        ]),
    )
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            app_tag = json_str_or(obj, "app", "")
            sel = json_str_or(obj, "current_selector", "")
            if app_tag != "gopher-viewer" or sel == "" {
                init(0)
            } else {
                vmode = json_str_or(obj, "view_mode", "menu")
                raw_payload = json_str_or(obj, "raw_payload", sample_root_gophermap)
                if vmode == "doc" {
                    lines = unstuff_gopher_text(raw_payload)
                    {
                        current_selector: sel,
                        view_mode: "doc",
                        raw_payload: raw_payload,
                        items: [],
                        doc_lines: lines,
                        history: json_str_list_or(obj, "history"),
                        last_query: json_str_or(obj, "last_query", ""),
                        degraded_count: 0,
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: json_str_or(obj, "last_msg", "READY"),
                        net: idle_net(json_u64_or(obj, "net_req", 0)),
                    }
                } else {
                    parsed = parse_gophermap(raw_payload)
                    {
                        current_selector: sel,
                        view_mode: "menu",
                        raw_payload: raw_payload,
                        items: parsed.items,
                        doc_lines: [],
                        history: json_str_list_or(obj, "history"),
                        last_query: json_str_or(obj, "last_query", ""),
                        degraded_count: parsed.degraded_count,
                        steps: json_u64_or(obj, "steps", 0),
                        last_msg: json_str_or(obj, "last_msg", "READY"),
                        net: idle_net(json_u64_or(obj, "net_req", 0)),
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
        cmd_clean = if List.len(cmd_raw) > 0 and byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        rest_start = if sp < len and byte_at(bytes, sp) == 32 { sp + 1 } else { sp }
        rest_bytes = if rest_start >= len {
            []
        } else {
            List.sublist(bytes, { start: rest_start, len: len - rest_start })
        }
        {
            cmd: bytes_to_str(lowercase_bytes(cmd_clean)),
            rest: bytes_to_str(rest_bytes),
        }
    }
}

skip_leading_spaces : List(U8), U64, U64 -> U64
skip_leading_spaces = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 10 or b == 13 { skip_leading_spaces(bytes, idx + 1, len) } else { idx }
    }
}

find_cmd_end : List(U8), U64, U64 -> U64
find_cmd_end = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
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
        b = byte_at(bytes, idx)
        if b == delim {
            split_byte_loop(bytes, delim, idx + 1, len, [], List.append(acc, cur))
        } else {
            split_byte_loop(bytes, delim, idx + 1, len, List.append(cur, b), acc)
        }
    }
}

trim_str : Str -> Str
trim_str = |s| bytes_to_str(trim_ascii_bytes(Str.to_utf8(s)))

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
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 or b == 10 or b == 13 { trim_start_idx(bytes, idx + 1, len) } else { idx }
    }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 { trim_end_idx(bytes, end - 1) } else { end }
    }
}

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_str_list_or : RocJson, Str -> List(Str)
json_str_list_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| match RocJson.as_string(it) {
            Ok(s) => List.append(acc, s)
            Err(_) => acc
        })
        Err(_) => []
    }
    Err(_) => []
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len == 0 { fallback } else { parse_u64_loop(bytes, 0, len, 0, fallback) }
}

parse_u64_loop : List(U8), U64, U64, U64, U64 -> U64
parse_u64_loop = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            parse_u64_loop(bytes, idx + 1, len, acc * 10 + (b - 48).to_u64(), fallback)
        } else {
            fallback
        }
    }
}

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => fallback
    }
    Err(_) => fallback
}

## Bytes as text; a reply that is not UTF-8 shows `?` for each
## non-ASCII byte instead of vanishing.
lossy_str : List(U8) -> Str
lossy_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => bytes_to_str(List.map(bytes, |b| if b >= 128 { 63 } else { b }))
}

# --- Standard base64 (RFC 4648 section 4), as the host's socket providers use ---

b64_alphabet : List(U8)
b64_alphabet = Str.to_utf8("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/")

b64_encode : List(U8) -> Str
b64_encode = |bytes| bytes_to_str(b64_encode_loop(bytes, 0, List.len(bytes), []))

b64_encode_loop : List(U8), U64, U64, List(U8) -> List(U8)
b64_encode_loop = |bytes, idx, len, acc| {
    if idx >= len {
        acc
    } else {
        remaining = len - idx
        x0 = byte_at(bytes, idx)
        x1 = if remaining > 1 { byte_at(bytes, idx + 1) } else { 0 }
        x2 = if remaining > 2 { byte_at(bytes, idx + 2) } else { 0 }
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
        v0 = b64_value(byte_at(bytes, idx))
        v1 = b64_value(byte_at(bytes, idx + 1))
        v2 = b64_value(byte_at(bytes, idx + 2))
        v3 = b64_value(byte_at(bytes, idx + 3))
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

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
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
    and List.map(encoded, |e| bytes_to_str(b64_decode(e))) == vectors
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
