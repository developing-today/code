import lib.Ui
import lib.Line
import lib.RocJson

## Telnet Viewer — RFC 854 / 857 / 858 / 1073 / 1091 IAC state machine.
##
## Features:
## - RFC 854 IAC command negotiation tracking ECHO (1), SGA (3), NAWS (31),
##   and TTYPE (24), plus terminal geometry (`cols x rows`), `term_type`,
##   and bounded IAC command log (`WILL`, `WONT`, `DO`, `DONT`, `SB NAWS`, `SB TTYPE`).
## - `#13929 Q4` plaintext non-loopback security gate: permits loopback
##   (`127.0.0.1`, `::1`, `localhost`, `127.*`) in plaintext; refuses remote
##   non-loopback hosts with `plaintext_gate_refused` / `plaintext_non_loopback_refused`
##   unless `overlay=true` is explicitly enabled.
## - Clean NVT echo (`ECHO:<text>`) with zero `0x1B` ANSI escape bytes.
## - Semantic JSON v1 (`Ui.render_json`), structured JSON records (`RocJson.encode`),
##   total `snapshot`/`restore`, and escape-free `roc-stdio` line interface.

Model : {
    connected : Bool,
    host : Str,
    port : U64,
    overlay : Bool,
    gate_allowed : Bool,
    gate_error : Str,
    gate_reason : Str,
    echo : Bool,
    sga : Bool,
    naws : Bool,
    ttype : Bool,
    cols : U64,
    rows : U64,
    term_type : Str,
    iac_log : List(Str),
    echo_log : List(Str),
    steps : U64,
    last_msg : Str,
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

init : U64 -> Model
init = |_seed| {
    connected: Bool.False,
    host: "",
    port: 23,
    overlay: Bool.False,
    gate_allowed: Bool.True,
    gate_error: "",
    gate_reason: "",
    echo: Bool.False,
    sga: Bool.False,
    naws: Bool.False,
    ttype: Bool.False,
    cols: 80,
    rows: 24,
    term_type: "xterm-256color",
    iac_log: [],
    echo_log: [],
    steps: 0,
    last_msg: "READY telnet-viewer NAWS=80x24 TTYPE=xterm-256color",
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "" => model
        "connect" => handle_connect(model, cmd)
        "iac" => handle_iac(model, cmd)
        "resize" => handle_resize(model, cmd)
        "ttype" => handle_ttype(model, cmd)
        "send" => handle_send(model, cmd)
        "disconnect" => {
            ..model,
            connected: Bool.False,
            steps: model.steps + 1,
            last_msg: "DISCONNECTED",
        }
        "status" => {
            conn_str = if model.connected { "true" } else { "false" }
            {
                ..model,
                steps: model.steps + 1,
                last_msg: "STATUS connected=${conn_str} host=${model.host} port=${U64.to_str(model.port)} NAWS=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} TTYPE=${model.term_type}",
            }
        }
        "help" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "COMMANDS: connect <host> [port] [overlay=true|false] | iac <will|wont|do|dont> <echo|sga|naws|ttype> | resize <cols> <rows> | ttype <name> | send <text> | disconnect | quit",
        }
        "quit" => {
            ..model,
            connected: Bool.False,
            steps: model.steps + 1,
            last_msg: "BYE telnet-viewer",
        }
        _ => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: unknown_command ${cmd.command}",
        }
    }
}

handle_connect : Model, Line.Command -> Model
handle_connect = |model, cmd| {
    host = match Line.arg(cmd, 0) {
        Ok(h) => Line.format_line(h)
        Err(_) => ""
    }
    if host == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_host",
        }
    } else {
        port = match Line.arg(cmd, 1) {
            Ok(p_str) => {
                parsed_p = parse_u64_or(p_str, 23)
                if parsed_p == 0 or parsed_p > 65535 { 23 } else { parsed_p }
            }
            Err(_) => 23
        }
        overlay = parse_overlay_param(cmd)
        loopback = is_loopback_host(host)
        if !loopback and !overlay {
            {
                ..model,
                connected: Bool.False,
                host: host,
                port: port,
                overlay: Bool.False,
                gate_allowed: Bool.False,
                gate_error: "plaintext_gate_refused",
                gate_reason: "plaintext_non_loopback_refused",
                steps: model.steps + 1,
                last_msg: "ERROR: plaintext_gate_refused reason=plaintext_non_loopback_refused host=${host}",
            }
        } else {
            reason = if loopback { "loopback_permitted" } else { "overlay_tunnel_permitted" }
            naws_entry = "SB NAWS ${U64.to_str(model.cols)}x${U64.to_str(model.rows)}"
            ttype_entry = "SB TTYPE ${model.term_type}"
            log1 = append_capped(model.iac_log, "WILL NAWS", 32)
            log2 = append_capped(log1, naws_entry, 32)
            log3 = append_capped(log2, "WILL TTYPE", 32)
            log4 = append_capped(log3, ttype_entry, 32)
            ov_str = if overlay { "true" } else { "false" }
            {
                ..model,
                connected: Bool.True,
                host: host,
                port: port,
                overlay: overlay,
                gate_allowed: Bool.True,
                gate_error: "",
                gate_reason: reason,
                naws: Bool.True,
                ttype: Bool.True,
                iac_log: log4,
                steps: model.steps + 1,
                last_msg: "CONNECTED ${host}:${U64.to_str(port)} overlay=${ov_str} NAWS=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} TTYPE=${model.term_type}",
            }
        }
    }
}

parse_overlay_param : Line.Command -> Bool
parse_overlay_param = |cmd| {
    raw_val = match Line.param(cmd, "overlay") {
        Ok(v) => v
        Err(_) => match Line.param(cmd, "overlay_tunnel") {
            Ok(v2) => v2
            Err(_) => "false"
        }
    }
    low = lowercase_ascii(raw_val)
    low == "true" or low == "1" or low == "yes" or low == "on"
}

handle_iac : Model, Line.Command -> Model
handle_iac = |model, cmd| {
    verb_raw = match Line.arg(cmd, 0) {
        Ok(v) => lowercase_ascii(v)
        Err(_) => ""
    }
    opt_raw = match Line.arg(cmd, 1) {
        Ok(o) => lowercase_ascii(o)
        Err(_) => ""
    }
    verb_info = match verb_raw {
        "will" => Ok({ label: "WILL", enable: Bool.True })
        "wont" => Ok({ label: "WONT", enable: Bool.False })
        "do" => Ok({ label: "DO", enable: Bool.True })
        "dont" => Ok({ label: "DONT", enable: Bool.False })
        _ => Err(InvalidVerb)
    }
    opt_info = match opt_raw {
        "echo" => Ok({ key: "echo", label: "ECHO", code: "1" })
        "1" => Ok({ key: "echo", label: "ECHO", code: "1" })
        "sga" => Ok({ key: "sga", label: "SGA", code: "3" })
        "3" => Ok({ key: "sga", label: "SGA", code: "3" })
        "ttype" => Ok({ key: "ttype", label: "TTYPE", code: "24" })
        "24" => Ok({ key: "ttype", label: "TTYPE", code: "24" })
        "naws" => Ok({ key: "naws", label: "NAWS", code: "31" })
        "31" => Ok({ key: "naws", label: "NAWS", code: "31" })
        _ => Err(InvalidOpt)
    }
    match verb_info {
        Err(_) => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_iac_verb",
        }
        Ok(v) => match opt_info {
            Err(_) => {
                ..model,
                steps: model.steps + 1,
                last_msg: "ERROR: invalid_iac_option",
            }
            Ok(o) => {
                entry = "${v.label} ${o.label}"
                log1 = append_capped(model.iac_log, entry, 32)
                log2 = if o.key == "naws" and v.enable {
                    append_capped(log1, "SB NAWS ${U64.to_str(model.cols)}x${U64.to_str(model.rows)}", 32)
                } else if o.key == "ttype" and v.enable {
                    append_capped(log1, "SB TTYPE ${model.term_type}", 32)
                } else {
                    log1
                }
                next_echo = if o.key == "echo" { v.enable } else { model.echo }
                next_sga = if o.key == "sga" { v.enable } else { model.sga }
                next_naws = if o.key == "naws" { v.enable } else { model.naws }
                next_ttype = if o.key == "ttype" { v.enable } else { model.ttype }
                en_str = if v.enable { "true" } else { "false" }
                {
                    ..model,
                    echo: next_echo,
                    sga: next_sga,
                    naws: next_naws,
                    ttype: next_ttype,
                    iac_log: log2,
                    steps: model.steps + 1,
                    last_msg: "IAC ${v.label} ${o.label}(${o.code}) enabled=${en_str}",
                }
            }
        }
    }
}

handle_resize : Model, Line.Command -> Model
handle_resize = |model, cmd| {
    cols_raw = match Line.arg(cmd, 0) {
        Ok(s) => s
        Err(_) => ""
    }
    rows_raw = match Line.arg(cmd, 1) {
        Ok(s) => s
        Err(_) => ""
    }
    cols = parse_u64_or(cols_raw, 0)
    rows = parse_u64_or(rows_raw, 0)
    if cols == 0 or rows == 0 {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_resize",
        }
    } else {
        c_clamped = if cols > 1000 { 1000 } else { cols }
        r_clamped = if rows > 1000 { 1000 } else { rows }
        dim_str = "${U64.to_str(c_clamped)}x${U64.to_str(r_clamped)}"
        next_log = append_capped(model.iac_log, "SB NAWS ${dim_str}", 32)
        {
            ..model,
            naws: Bool.True,
            cols: c_clamped,
            rows: r_clamped,
            iac_log: next_log,
            steps: model.steps + 1,
            last_msg: "NAWS=${dim_str}",
        }
    }
}

handle_ttype : Model, Line.Command -> Model
handle_ttype = |model, cmd| {
    name = Line.format_line(tail_after_first_space(cmd.raw))
    if name == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_ttype",
        }
    } else {
        next_log = append_capped(model.iac_log, "SB TTYPE ${name}", 32)
        {
            ..model,
            ttype: Bool.True,
            term_type: name,
            iac_log: next_log,
            steps: model.steps + 1,
            last_msg: "TTYPE=${name}",
        }
    }
}

handle_send : Model, Line.Command -> Model
handle_send = |model, cmd| {
    payload = Line.sanitize(tail_after_first_space(cmd.raw))
    echo_line = "ECHO:${payload}"
    next_echo = append_capped(model.echo_log, echo_line, 32)
    {
        ..model,
        echo_log: next_echo,
        steps: model.steps + 1,
        last_msg: echo_line,
    }
}

# --- #13929 Q4 Plaintext Non-Loopback Security Gate ------------------------

is_loopback_host : Str -> Bool
is_loopback_host = |raw_host| {
    bytes = trim_spaces_bytes(Str.to_utf8(raw_host))
    unwrapped = strip_ipv6_brackets(bytes)
    low = bytes_to_str(lowercase_ascii_bytes(unwrapped))
    low == "127.0.0.1"
    or low == "::1"
    or low == "0:0:0:0:0:0:0:1"
    or low == "localhost"
    or Str.starts_with(low, "127.")
}

strip_ipv6_brackets : List(U8) -> List(U8)
strip_ipv6_brackets = |bytes| {
    len = List.len(bytes)
    if len >= 2 and byte_at(bytes, 0) == 91 and byte_at(bytes, len - 1) == 93 {
        List.sublist(bytes, { start: 1, len: len - 2 })
    } else {
        bytes
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    conn_label = if model.connected {
        "connected (${model.host}:${U64.to_str(model.port)})"
    } else {
        "disconnected"
    }
    gate_alert = if !model.gate_allowed {
        Ui.alert("error", "${model.gate_error}: ${model.gate_reason} (host=${model.host})")
    } else if model.overlay {
        Ui.alert("info", "Overlay tunnel enabled for ${model.host}")
    } else {
        Ui.alert("success", "Plaintext security gate active (#13929 Q4)")
    }

    opt_table = Ui.table("RFC 854/857/858/1073/1091 IAC Options", [
        Ui.row([Ui.header_cell("Option"), Ui.header_cell("Code"), Ui.header_cell("State")]),
        Ui.row([Ui.data_cell("ECHO (RFC 857)"), Ui.data_cell("1"), Ui.data_cell(bool_str(model.echo))]),
        Ui.row([Ui.data_cell("SGA (RFC 858)"), Ui.data_cell("3"), Ui.data_cell(bool_str(model.sga))]),
        Ui.row([Ui.data_cell("TTYPE (RFC 1091)"), Ui.data_cell("24"), Ui.data_cell("${bool_str(model.ttype)} (${model.term_type})")]),
        Ui.row([Ui.data_cell("NAWS (RFC 1073)"), Ui.data_cell("31"), Ui.data_cell("${bool_str(model.naws)} (${U64.to_str(model.cols)}x${U64.to_str(model.rows)})")]),
    ])

    iac_items = if List.is_empty(model.iac_log) {
        [Ui.item_text("(no IAC frames yet)")]
    } else {
        List.map(model.iac_log, |entry| Ui.item_text(entry))
    }

    echo_items = if List.is_empty(model.echo_log) {
        [Ui.item_text("(no NVT output yet)")]
    } else {
        List.map(model.echo_log, |entry| Ui.item_text(entry))
    }

    status_bar = Ui.status_bar_text(
        "telnet",
        "state=${conn_label} NAWS=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} TTYPE=${model.term_type} vp=${w_str}x${h_str}",
    )

    root = Ui.document([
        Ui.page("Telnet Viewer", [
            Ui.heading(1, "Telnet Viewer (RFC 854/857/858/1073/1091)"),
            gate_alert,
            Ui.text(model.last_msg),
            Ui.panel("Negotiated Options", [opt_table]),
            Ui.split("h", [50, 50], [
                Ui.panel("IAC Log", [Ui.list("ordered", iac_items)]),
                Ui.panel("NVT Echo Stream", [Ui.list("ordered", echo_items)]),
            ]),
            status_bar,
        ]),
    ])

    doc = Ui.doc("Telnet Viewer", root, [
        Ui.action("connect_local", "connect 127.0.0.1 23", "Connect Loopback"),
        Ui.action("resize_wide", "resize 120 40", "Resize 120x40"),
        Ui.action("disconnect", "disconnect", "Disconnect"),
    ])
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    conn_s = if model.connected { "connected" } else { "disconnected" }
    host_s = if model.host == "" { "-" } else { model.host }
    header = "TELNET state=${conn_s} host=${host_s}:${U64.to_str(model.port)} overlay=${bool_str(model.overlay)} echo=${bool_str(model.echo)} sga=${bool_str(model.sga)} naws=${bool_str(model.naws)} ttype=${bool_str(model.ttype)} dim=${U64.to_str(model.cols)}x${U64.to_str(model.rows)} term=${model.term_type}"
    Line.format_lines([header, model.last_msg])
}

# --- Records, Snapshot, Restore --------------------------------------------

records : Model -> Str
records = |model| {
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("telnet-viewer") },
            { key: "connected", value: RocJson.Bool(model.connected) },
            { key: "host", value: RocJson.String(model.host) },
            { key: "port", value: RocJson.Number(U64.to_str(model.port)) },
            { key: "overlay", value: RocJson.Bool(model.overlay) },
            { key: "gate_allowed", value: RocJson.Bool(model.gate_allowed) },
            { key: "gate_error", value: RocJson.String(model.gate_error) },
            { key: "gate_reason", value: RocJson.String(model.gate_reason) },
            {
                key: "options",
                value: RocJson.Object([
                    { key: "echo", value: RocJson.Bool(model.echo) },
                    { key: "sga", value: RocJson.Bool(model.sga) },
                    { key: "naws", value: RocJson.Bool(model.naws) },
                    { key: "ttype", value: RocJson.Bool(model.ttype) },
                ]),
            },
            { key: "cols", value: RocJson.Number(U64.to_str(model.cols)) },
            { key: "rows", value: RocJson.Number(U64.to_str(model.rows)) },
            { key: "term_type", value: RocJson.String(model.term_type) },
            { key: "iac_log", value: RocJson.Array(List.map(model.iac_log, |s| RocJson.String(s))) },
            { key: "echo_log", value: RocJson.Array(List.map(model.echo_log, |s| RocJson.String(s))) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.String("TELNET1") },
            { key: "connected", value: RocJson.Bool(model.connected) },
            { key: "host", value: RocJson.String(model.host) },
            { key: "port", value: RocJson.Number(U64.to_str(model.port)) },
            { key: "overlay", value: RocJson.Bool(model.overlay) },
            { key: "gate_allowed", value: RocJson.Bool(model.gate_allowed) },
            { key: "gate_error", value: RocJson.String(model.gate_error) },
            { key: "gate_reason", value: RocJson.String(model.gate_reason) },
            { key: "echo", value: RocJson.Bool(model.echo) },
            { key: "sga", value: RocJson.Bool(model.sga) },
            { key: "naws", value: RocJson.Bool(model.naws) },
            { key: "ttype", value: RocJson.Bool(model.ttype) },
            { key: "cols", value: RocJson.Number(U64.to_str(model.cols)) },
            { key: "rows", value: RocJson.Number(U64.to_str(model.rows)) },
            { key: "term_type", value: RocJson.String(model.term_type) },
            { key: "iac_log", value: RocJson.Array(List.map(model.iac_log, |s| RocJson.String(s))) },
            { key: "echo_log", value: RocJson.Array(List.map(model.echo_log, |s| RocJson.String(s))) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    )
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "TELNET1" {
            init(0)
        } else {
            cols = json_u64_or(obj, "cols", 80)
            rows = json_u64_or(obj, "rows", 24)
            port = json_u64_or(obj, "port", 23)
            {
                connected: json_bool_or(obj, "connected", Bool.False),
                host: json_str_or(obj, "host", ""),
                port: if port == 0 or port > 65535 { 23 } else { port },
                overlay: json_bool_or(obj, "overlay", Bool.False),
                gate_allowed: json_bool_or(obj, "gate_allowed", Bool.True),
                gate_error: json_str_or(obj, "gate_error", ""),
                gate_reason: json_str_or(obj, "gate_reason", ""),
                echo: json_bool_or(obj, "echo", Bool.False),
                sga: json_bool_or(obj, "sga", Bool.False),
                naws: json_bool_or(obj, "naws", Bool.False),
                ttype: json_bool_or(obj, "ttype", Bool.False),
                cols: if cols == 0 { 80 } else { cols },
                rows: if rows == 0 { 24 } else { rows },
                term_type: json_str_or(obj, "term_type", "xterm-256color"),
                iac_log: json_str_list_or(obj, "iac_log"),
                echo_log: json_str_list_or(obj, "echo_log"),
                steps: json_u64_or(obj, "steps", 0),
                last_msg: json_str_or(obj, "last_msg", "READY telnet-viewer NAWS=80x24 TTYPE=xterm-256color"),
            }
        }
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

append_capped : List(Str), Str, U64 -> List(Str)
append_capped = |xs, item, cap| {
    appended = List.append(xs, item)
    len = List.len(appended)
    if len > cap {
        List.sublist(appended, { start: len - cap, len: cap })
    } else {
        appended
    }
}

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

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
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
    bytes = trim_spaces_bytes(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_digits(bytes, 0, len, 0, fallback)
    }
}

parse_digits : List(U8), U64, U64, U64, U64 -> U64
parse_digits = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            digit = (b - 48).to_u64()
            if acc > 1000000000000000000 {
                fallback
            } else {
                parse_digits(bytes, idx + 1, len, acc * 10 + digit, fallback)
            }
        } else {
            fallback
        }
    }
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

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

trim_spaces_bytes : List(U8) -> List(U8)
trim_spaces_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_spaces(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end|
    if end == 0 { 0 } else if byte_at(bytes, end - 1) == 32 { trim_end_idx(bytes, end - 1) } else { end }

lowercase_ascii : Str -> Str
lowercase_ascii = |s| bytes_to_str(lowercase_ascii_bytes(Str.to_utf8(s)))

lowercase_ascii_bytes : List(U8) -> List(U8)
lowercase_ascii_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit Expect Tests -----------------------------------------------------

# 1. IAC ECHO / SGA / NAWS / TTYPE negotiation flags & log
expect {
    m0 = init(0)
    m1 = update(m0, 1, "iac will echo")
    m2 = update(m1, 1, "iac do sga")
    m3 = update(m2, 1, "iac will naws")
    m4 = update(m3, 1, "iac will ttype")
    m5 = update(m4, 1, "iac wont echo")
    m1.echo
    and m2.sga
    and m3.naws
    and m4.ttype
    and !m5.echo
    and List.any(m4.iac_log, |e| e == "WILL ECHO")
    and List.any(m4.iac_log, |e| e == "DO SGA")
    and List.any(m4.iac_log, |e| e == "SB NAWS 80x24")
    and List.any(m4.iac_log, |e| e == "SB TTYPE xterm-256color")
    and List.any(m5.iac_log, |e| e == "WONT ECHO")
}

# 2. Resize emits NAWS=120x40 and ttype emits TTYPE=vt100
expect {
    m0 = init(0)
    m1 = update(m0, 1, "resize 120 40")
    m2 = update(m1, 1, "ttype vt100")
    m1.cols == 120
    and m1.rows == 40
    and m1.last_msg == "NAWS=120x40"
    and m2.term_type == "vt100"
    and m2.last_msg == "TTYPE=vt100"
    and List.any(m2.iac_log, |e| e == "SB NAWS 120x40")
    and List.any(m2.iac_log, |e| e == "SB TTYPE vt100")
}

# 3. Clean NVT echo strips injected ANSI ESC bytes (zero 0x1B)
expect {
    m0 = init(0)
    m1 = update(m0, 1, "send \u(1b)[31mhello-telnet-nvt\u(1b)[0m")
    sv = stdio_view(m1)
    m1.last_msg == "ECHO:hello-telnet-nvt"
    and Str.contains(sv, "ECHO:hello-telnet-nvt")
    and !Line.has_escape(sv)
}

# 4. #13929 Q4 plaintext gate refuses remote non-loopback host 203.0.113.10 and example.com
expect {
    m0 = init(0)
    m_ip = update(m0, 1, "connect 203.0.113.10 23")
    m_dom = update(m0, 1, "connect example.com")
    !m_ip.connected
    and !m_ip.gate_allowed
    and m_ip.gate_error == "plaintext_gate_refused"
    and m_ip.gate_reason == "plaintext_non_loopback_refused"
    and Str.contains(m_ip.last_msg, "plaintext_gate_refused")
    and !m_dom.connected
    and m_dom.gate_error == "plaintext_gate_refused"
}

# 5. #13929 Q4 plaintext gate permits loopback (127.0.0.1, ::1, localhost, 127.0.0.2) and overlay=true
expect {
    m0 = init(0)
    m_v4 = update(m0, 1, "connect 127.0.0.1 2323")
    m_v6 = update(m0, 1, "connect ::1 23")
    m_lh = update(m0, 1, "connect localhost 23")
    m_net = update(m0, 1, "connect 127.0.0.2 23")
    m_ov = update(m0, 1, "connect 203.0.113.10 23 overlay=true")
    m_v4.connected
    and m_v4.gate_allowed
    and m_v6.connected
    and m_lh.connected
    and m_net.connected
    and m_ov.connected
    and m_ov.overlay
    and m_ov.gate_allowed
}

# 6. Semantic JSON v1 view/layout, valid JSON records, empty wants
expect {
    m0 = init(0)
    m1 = update(m0, 1, "connect 127.0.0.1 2323")
    v = view(m1)
    l = layout(m1, 120, 40)
    r = records(m1)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"telnet-viewer\"")
    and wants(m1) == "{}"
    and !Line.has_escape(v)
}

# 7. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "connect 127.0.0.1 2323")
    m2 = update(m1, 1, "iac will echo")
    m3 = update(m2, 1, "resize 120 40")
    m4 = update(m3, 1, "send hello-world")
    s1 = snapshot(m4)
    rt = restore(s1)
    bad = restore("<<<not-json-garbage>>>")
    snapshot(rt) == s1
    and records(rt) == records(m4)
    and view(rt) == view(m4)
    and snapshot(bad) == snapshot(init(0))
}
