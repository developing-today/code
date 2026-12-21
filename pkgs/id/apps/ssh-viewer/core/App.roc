import lib.Ui
import lib.Line
import lib.RocJson

## SSH Viewer — RFC 4253 SSH-2.0 banner/KEXINIT, host-key store, ID_DISPLAY,
## and #5902 OSC 133 vs raw PTY capability separation.
##
## Features:
## - RFC 4253 `SSH-2.0-id-ssh-viewer` banner & `SSH_MSG_KEXINIT` (code 20)
##   handshake tracking.
## - Host-key verification store (`host -> SHA256:...`): matching fingerprint
##   verifies (`host_key_verified: true`); mismatch loudly rejected with
##   exact `host_key_mismatch`.
## - `ID_DISPLAY` mode management (`alternate`, `primary`, `text`; default `text`),
##   emitting `ERROR: unknown_display_mode` on invalid values.
## - `#5902` capability separation: default surface `osc133_command_blocks`
##   (`raw_pty_granted: false`, `instance_bound: true`). `exec <cmd>` outputs
##   a clean OSC 133 JSON command block with ZERO raw ESC bytes; `pty raw`
##   without an explicit grant refuses with `ERROR: raw_pty_capability_required`.

HostKeyEntry : {
    host : Str,
    fingerprint : Str,
}

CommandBlock : {
    command : Str,
    exit_status : U64,
    raw_pty_granted : Bool,
}

Model : {
    banner : Str,
    protocol_version : Str,
    kexinit_code : U64,
    kexinit_seen : Bool,
    handshake_state : Str,
    connected : Bool,
    host : Str,
    host_key_verified : Bool,
    known_hosts : List(HostKeyEntry),
    display_mode : Str,
    surface : Str,
    raw_pty_granted : Bool,
    instance_bound : Bool,
    command_blocks : List(CommandBlock),
    last_error : Str,
    last_msg : Str,
    steps : U64,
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
    banner: "SSH-2.0-id-ssh-viewer",
    protocol_version: "2.0",
    kexinit_code: 20,
    kexinit_seen: Bool.False,
    handshake_state: "idle",
    connected: Bool.False,
    host: "",
    host_key_verified: Bool.False,
    known_hosts: [],
    display_mode: "text",
    surface: "osc133_command_blocks",
    raw_pty_granted: Bool.False,
    instance_bound: Bool.True,
    command_blocks: [],
    last_error: "",
    last_msg: "READY ssh-viewer banner=SSH-2.0-id-ssh-viewer display=text surface=osc133_command_blocks",
    steps: 0,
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
        "pin" => handle_pin(model, cmd)
        "display" => handle_display(model, cmd)
        "exec" => handle_exec(model, cmd)
        "pty" => handle_pty(model, cmd)
        "disconnect" => {
            ..model,
            connected: Bool.False,
            handshake_state: "disconnected",
            raw_pty_granted: Bool.False,
            surface: "osc133_command_blocks",
            last_error: "",
            last_msg: "DISCONNECTED",
            steps: model.steps + 1,
        }
        "status" => {
            {
                ..model,
                steps: model.steps + 1,
                last_msg: "STATUS banner=${model.banner} connected=${bool_str(model.connected)} host=${model.host} kexinit=${bool_str(model.kexinit_seen)} verified=${bool_str(model.host_key_verified)} display=${model.display_mode} surface=${model.surface} raw_pty=${bool_str(model.raw_pty_granted)}",
            }
        }
        "help" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "COMMANDS: connect <host> <fingerprint> [raw_pty=true|false] [grant_pty=true|false] | pin <host> <fingerprint> | display <alternate|primary|text> | exec <cmd> | pty raw | disconnect | quit",
        }
        "quit" => {
            ..model,
            connected: Bool.False,
            last_msg: "BYE ssh-viewer",
            steps: model.steps + 1,
        }
        _ => {
            ..model,
            last_error: "unknown_command",
            last_msg: "ERROR: unknown_command ${cmd.command}",
            steps: model.steps + 1,
        }
    }
}

handle_pin : Model, Line.Command -> Model
handle_pin = |model, cmd| {
    host = match Line.arg(cmd, 0) {
        Ok(h) => Line.format_line(h)
        Err(_) => ""
    }
    fp = match Line.arg(cmd, 1) {
        Ok(f) => Line.format_line(f)
        Err(_) => ""
    }
    if host == "" or fp == "" {
        {
            ..model,
            last_error: "invalid_pin_args",
            last_msg: "ERROR: invalid_pin_args",
            steps: model.steps + 1,
        }
    } else {
        next_hosts = upsert_host_key(model.known_hosts, host, fp)
        {
            ..model,
            known_hosts: next_hosts,
            last_error: "",
            last_msg: "PINNED ${host} ${fp}",
            steps: model.steps + 1,
        }
    }
}

handle_connect : Model, Line.Command -> Model
handle_connect = |model, cmd| {
    host = match Line.arg(cmd, 0) {
        Ok(h) => Line.format_line(h)
        Err(_) => ""
    }
    fp = match Line.arg(cmd, 1) {
        Ok(f) => Line.format_line(f)
        Err(_) => ""
    }
    if host == "" or fp == "" {
        {
            ..model,
            connected: Bool.False,
            host_key_verified: Bool.False,
            last_error: "missing_connect_args",
            last_msg: "ERROR: missing_connect_args",
            steps: model.steps + 1,
        }
    } else if !Str.starts_with(fp, "SHA256:") {
        {
            ..model,
            connected: Bool.False,
            host: host,
            host_key_verified: Bool.False,
            handshake_state: "host_key_mismatch",
            last_error: "host_key_mismatch",
            last_msg: "ERROR: host_key_mismatch host=${host}",
            steps: model.steps + 1,
        }
    } else {
        key_check = match find_host_key(model.known_hosts, host) {
            Ok(expected_fp) =>
                if expected_fp == fp {
                    Ok(model.known_hosts)
                } else {
                    Err(HostKeyMismatch)
                }
            Err(_) => Ok(upsert_host_key(model.known_hosts, host, fp))
        }
        match key_check {
            Err(_) => {
                ..model,
                connected: Bool.False,
                host: host,
                host_key_verified: Bool.False,
                kexinit_seen: Bool.True,
                handshake_state: "host_key_mismatch",
                last_error: "host_key_mismatch",
                last_msg: "ERROR: host_key_mismatch host=${host}",
                steps: model.steps + 1,
            }
            Ok(updated_hosts) => {
                req_raw = parse_bool_param(cmd, "raw_pty", Bool.False)
                grant_raw = parse_bool_param(cmd, "grant_pty", Bool.False)
                if req_raw and !grant_raw {
                    {
                        ..model,
                        connected: Bool.False,
                        host: host,
                        known_hosts: updated_hosts,
                        host_key_verified: Bool.True,
                        kexinit_seen: Bool.True,
                        handshake_state: "capability_refused",
                        surface: "osc133_command_blocks",
                        raw_pty_granted: Bool.False,
                        instance_bound: Bool.True,
                        last_error: "raw_pty_capability_required",
                        last_msg: "ERROR: raw_pty_capability_required",
                        steps: model.steps + 1,
                    }
                } else {
                    eff_raw = req_raw and grant_raw
                    eff_surface = if eff_raw { "raw_pty" } else { "osc133_command_blocks" }
                    {
                        ..model,
                        connected: Bool.True,
                        host: host,
                        known_hosts: updated_hosts,
                        host_key_verified: Bool.True,
                        kexinit_seen: Bool.True,
                        handshake_state: "kexinit_exchanged",
                        surface: eff_surface,
                        raw_pty_granted: eff_raw,
                        instance_bound: Bool.True,
                        last_error: "",
                        last_msg: "CONNECTED ${host} banner=${model.banner} kexinit=20 host_key_verified=true surface=${eff_surface} raw_pty_granted=${bool_str(eff_raw)}",
                        steps: model.steps + 1,
                    }
                }
            }
        }
    }
}

handle_display : Model, Line.Command -> Model
handle_display = |model, cmd| {
    raw_mode = match Line.arg(cmd, 0) {
        Ok(m) => lowercase_ascii(Line.format_line(m))
        Err(_) => ""
    }
    if raw_mode == "alternate" or raw_mode == "primary" or raw_mode == "text" {
        {
            ..model,
            display_mode: raw_mode,
            last_error: "",
            last_msg: "DISPLAY=${raw_mode}",
            steps: model.steps + 1,
        }
    } else {
        {
            ..model,
            last_error: "unknown_display_mode",
            last_msg: "ERROR: unknown_display_mode",
            steps: model.steps + 1,
        }
    }
}

handle_exec : Model, Line.Command -> Model
handle_exec = |model, cmd| {
    exec_cmd = Line.sanitize(tail_after_first_space(cmd.raw))
    if exec_cmd == "" {
        {
            ..model,
            last_error: "missing_command",
            last_msg: "ERROR: missing_command",
            steps: model.steps + 1,
        }
    } else {
        blk = {
            command: exec_cmd,
            exit_status: 0,
            raw_pty_granted: model.raw_pty_granted,
        }
        next_blocks = append_block_capped(model.command_blocks, blk, 16)
        json_line = format_osc133_block(blk)
        {
            ..model,
            command_blocks: next_blocks,
            last_error: "",
            last_msg: json_line,
            steps: model.steps + 1,
        }
    }
}

handle_pty : Model, Line.Command -> Model
handle_pty = |model, cmd| {
    sub = match Line.arg(cmd, 0) {
        Ok(a) => lowercase_ascii(Line.format_line(a))
        Err(_) => ""
    }
    if sub == "raw" {
        if model.raw_pty_granted {
            {
                ..model,
                surface: "raw_pty",
                last_error: "",
                last_msg: "PTY_RAW granted=true instance_bound=true",
                steps: model.steps + 1,
            }
        } else {
            {
                ..model,
                surface: "osc133_command_blocks",
                raw_pty_granted: Bool.False,
                last_error: "raw_pty_capability_required",
                last_msg: "ERROR: raw_pty_capability_required",
                steps: model.steps + 1,
            }
        }
    } else {
        {
            ..model,
            last_error: "unknown_pty_subcommand",
            last_msg: "ERROR: unknown_pty_subcommand",
            steps: model.steps + 1,
        }
    }
}

format_osc133_block : CommandBlock -> Str
format_osc133_block = |blk| {
    encode_json_safe(
        RocJson.Object([
            { key: "surface", value: RocJson.String("osc133") },
            { key: "command", value: RocJson.String(Line.sanitize(blk.command)) },
            { key: "exit_status", value: RocJson.Number(U64.to_str(blk.exit_status)) },
            { key: "raw_pty_granted", value: RocJson.Bool(blk.raw_pty_granted) },
            {
                key: "markers",
                value: RocJson.Object([
                    { key: "prompt_start", value: RocJson.String("133;A") },
                    { key: "cmd_start", value: RocJson.String("133;B") },
                    { key: "cmd_exec", value: RocJson.String("133;C") },
                    { key: "cmd_done", value: RocJson.String("133;D;${U64.to_str(blk.exit_status)}") },
                ]),
            },
        ]),
    )
}

# --- Host-Key Store Helpers ------------------------------------------------

find_host_key : List(HostKeyEntry), Str -> Try(Str, [NotFound])
find_host_key = |hosts, target| match List.find_first(hosts, |h| h.host == target) {
    Ok(entry) => Ok(entry.fingerprint)
    Err(_) => Err(NotFound)
}

upsert_host_key : List(HostKeyEntry), Str, Str -> List(HostKeyEntry)
upsert_host_key = |hosts, host, fp| {
    if List.any(hosts, |h| h.host == host) {
        List.map(hosts, |h| if h.host == host { { host: host, fingerprint: fp } } else { h })
    } else {
        appended = List.append(hosts, { host: host, fingerprint: fp })
        len = List.len(appended)
        if len > 32 {
            List.sublist(appended, { start: len - 32, len: 32 })
        } else {
            appended
        }
    }
}

append_block_capped : List(CommandBlock), CommandBlock, U64 -> List(CommandBlock)
append_block_capped = |xs, item, cap| {
    appended = List.append(xs, item)
    len = List.len(appended)
    if len > cap {
        List.sublist(appended, { start: len - cap, len: cap })
    } else {
        appended
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    status_alert = if model.last_error != "" {
        Ui.alert("error", "ERROR: ${model.last_error}")
    } else if model.connected {
        Ui.alert("success", "Verified SSH-2.0 session on ${model.host} (${model.surface})")
    } else {
        Ui.alert("info", "RFC 4253 ${model.banner} ready (ID_DISPLAY=${model.display_mode})")
    }

    proto_table = Ui.table("SSH-2.0 Handshake & Capabilities (#5902)", [
        Ui.row([Ui.header_cell("Property"), Ui.header_cell("Value")]),
        Ui.row([Ui.data_cell("Banner"), Ui.data_cell(model.banner)]),
        Ui.row([Ui.data_cell("SSH_MSG_KEXINIT (20)"), Ui.data_cell("${bool_str(model.kexinit_seen)} (${model.handshake_state})")]),
        Ui.row([Ui.data_cell("Host Key Verified"), Ui.data_cell(bool_str(model.host_key_verified))]),
        Ui.row([Ui.data_cell("ID_DISPLAY"), Ui.data_cell(model.display_mode)]),
        Ui.row([Ui.data_cell("Surface"), Ui.data_cell(model.surface)]),
        Ui.row([Ui.data_cell("Raw PTY Granted"), Ui.data_cell("${bool_str(model.raw_pty_granted)} (instance_bound=${bool_str(model.instance_bound)})")]),
    ])

    host_items = if List.is_empty(model.known_hosts) {
        [Ui.item_text("(no pinned host keys)")]
    } else {
        List.map(model.known_hosts, |h| Ui.item_text("${h.host} -> ${h.fingerprint}"))
    }

    block_items = if List.is_empty(model.command_blocks) {
        [Ui.item_text("(no OSC 133 command blocks executed)")]
    } else {
        List.map(model.command_blocks, |b| Ui.item_text("[133;A/B/C/D;${U64.to_str(b.exit_status)}] ${b.command}"))
    }

    status_bar = Ui.status_bar_text(
        "ssh",
        "banner=${model.banner} display=${model.display_mode} surface=${model.surface} raw_pty=${bool_str(model.raw_pty_granted)} vp=${w_str}x${h_str}",
    )

    root = Ui.document([
        Ui.page("SSH Viewer", [
            Ui.heading(1, "SSH Viewer (RFC 4253 / #5902)"),
            status_alert,
            Ui.text(model.last_msg),
            Ui.panel("Session & Capability State", [proto_table]),
            Ui.split("h", [50, 50], [
                Ui.panel("Pinned Host Keys", [Ui.list("unordered", host_items)]),
                Ui.panel("OSC 133 Command Blocks", [Ui.list("ordered", block_items)]),
            ]),
            status_bar,
        ]),
    ])

    doc = Ui.doc("SSH Viewer", root, [
        Ui.action("exec_ls", "exec ls -la", "Exec ls -la (OSC 133)"),
        Ui.action("display_text", "display text", "ID_DISPLAY=text"),
        Ui.action("disconnect", "disconnect", "Disconnect"),
    ])
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    host_s = if model.host == "" { "-" } else { model.host }
    header = "SSH banner=${model.banner} connected=${bool_str(model.connected)} host=${host_s} kexinit=${bool_str(model.kexinit_seen)} verified=${bool_str(model.host_key_verified)} display=${model.display_mode} surface=${model.surface} raw_pty=${bool_str(model.raw_pty_granted)}"
    Line.format_lines([header, model.last_msg])
}

# --- Records, Snapshot, Restore --------------------------------------------

records : Model -> Str
records = |model| {
    hosts_j = List.map(model.known_hosts, |h| {
        RocJson.Object([
            { key: "host", value: RocJson.String(h.host) },
            { key: "fingerprint", value: RocJson.String(h.fingerprint) },
        ])
    })
    blocks_j = List.map(model.command_blocks, |b| {
        RocJson.Object([
            { key: "surface", value: RocJson.String("osc133") },
            { key: "command", value: RocJson.String(b.command) },
            { key: "exit_status", value: RocJson.Number(U64.to_str(b.exit_status)) },
            { key: "raw_pty_granted", value: RocJson.Bool(b.raw_pty_granted) },
            {
                key: "markers",
                value: RocJson.Object([
                    { key: "prompt_start", value: RocJson.String("133;A") },
                    { key: "cmd_start", value: RocJson.String("133;B") },
                    { key: "cmd_exec", value: RocJson.String("133;C") },
                    { key: "cmd_done", value: RocJson.String("133;D;${U64.to_str(b.exit_status)}") },
                ]),
            },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("ssh-viewer") },
            { key: "banner", value: RocJson.String(model.banner) },
            { key: "protocol_version", value: RocJson.String(model.protocol_version) },
            { key: "kexinit_code", value: RocJson.Number(U64.to_str(model.kexinit_code)) },
            { key: "kexinit_seen", value: RocJson.Bool(model.kexinit_seen) },
            { key: "handshake_state", value: RocJson.String(model.handshake_state) },
            { key: "connected", value: RocJson.Bool(model.connected) },
            { key: "host", value: RocJson.String(model.host) },
            { key: "host_key_verified", value: RocJson.Bool(model.host_key_verified) },
            { key: "known_hosts", value: RocJson.Array(hosts_j) },
            { key: "display_mode", value: RocJson.String(model.display_mode) },
            { key: "surface", value: RocJson.String(model.surface) },
            { key: "raw_pty_granted", value: RocJson.Bool(model.raw_pty_granted) },
            { key: "instance_bound", value: RocJson.Bool(model.instance_bound) },
            { key: "command_blocks", value: RocJson.Array(blocks_j) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    hosts_j = List.map(model.known_hosts, |h| {
        RocJson.Object([
            { key: "host", value: RocJson.String(h.host) },
            { key: "fingerprint", value: RocJson.String(h.fingerprint) },
        ])
    })
    blocks_j = List.map(model.command_blocks, |b| {
        RocJson.Object([
            { key: "command", value: RocJson.String(b.command) },
            { key: "exit_status", value: RocJson.Number(U64.to_str(b.exit_status)) },
            { key: "raw_pty_granted", value: RocJson.Bool(b.raw_pty_granted) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.String("SSH1") },
            { key: "kexinit_seen", value: RocJson.Bool(model.kexinit_seen) },
            { key: "handshake_state", value: RocJson.String(model.handshake_state) },
            { key: "connected", value: RocJson.Bool(model.connected) },
            { key: "host", value: RocJson.String(model.host) },
            { key: "host_key_verified", value: RocJson.Bool(model.host_key_verified) },
            { key: "known_hosts", value: RocJson.Array(hosts_j) },
            { key: "display_mode", value: RocJson.String(model.display_mode) },
            { key: "surface", value: RocJson.String(model.surface) },
            { key: "raw_pty_granted", value: RocJson.Bool(model.raw_pty_granted) },
            { key: "instance_bound", value: RocJson.Bool(model.instance_bound) },
            { key: "command_blocks", value: RocJson.Array(blocks_j) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        ]),
    )
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "SSH1" {
            init(0)
        } else {
            dm_raw = json_str_or(obj, "display_mode", "text")
            dm = if dm_raw == "alternate" or dm_raw == "primary" or dm_raw == "text" { dm_raw } else { "text" }
            surf_raw = json_str_or(obj, "surface", "osc133_command_blocks")
            surf = if surf_raw == "raw_pty" { "raw_pty" } else { "osc133_command_blocks" }
            {
                banner: "SSH-2.0-id-ssh-viewer",
                protocol_version: "2.0",
                kexinit_code: 20,
                kexinit_seen: json_bool_or(obj, "kexinit_seen", Bool.False),
                handshake_state: json_str_or(obj, "handshake_state", "idle"),
                connected: json_bool_or(obj, "connected", Bool.False),
                host: json_str_or(obj, "host", ""),
                host_key_verified: json_bool_or(obj, "host_key_verified", Bool.False),
                known_hosts: decode_known_hosts(obj),
                display_mode: dm,
                surface: surf,
                raw_pty_granted: json_bool_or(obj, "raw_pty_granted", Bool.False),
                instance_bound: json_bool_or(obj, "instance_bound", Bool.True),
                command_blocks: decode_blocks(obj),
                last_error: json_str_or(obj, "last_error", ""),
                last_msg: json_str_or(obj, "last_msg", "READY ssh-viewer banner=SSH-2.0-id-ssh-viewer display=text surface=osc133_command_blocks"),
                steps: json_u64_or(obj, "steps", 0),
            }
        }
}

decode_known_hosts : RocJson -> List(HostKeyEntry)
decode_known_hosts = |obj| match RocJson.get(obj, "known_hosts") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            h = json_str_or(it, "host", "")
            fp = json_str_or(it, "fingerprint", "")
            if h != "" and fp != "" {
                List.append(acc, { host: h, fingerprint: fp })
            } else {
                acc
            }
        })
        Err(_) => []
    }
    Err(_) => []
}

decode_blocks : RocJson -> List(CommandBlock)
decode_blocks = |obj| match RocJson.get(obj, "command_blocks") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            c = json_str_or(it, "command", "")
            if c != "" {
                List.append(acc, {
                    command: c,
                    exit_status: json_u64_or(it, "exit_status", 0),
                    raw_pty_granted: json_bool_or(it, "raw_pty_granted", Bool.False),
                })
            } else {
                acc
            }
        })
        Err(_) => []
    }
    Err(_) => []
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

parse_bool_param : Line.Command, Str, Bool -> Bool
parse_bool_param = |cmd, key, fallback| match Line.param(cmd, key) {
    Ok(v) => {
        low = lowercase_ascii(v)
        if low == "true" or low == "1" or low == "yes" or low == "on" {
            Bool.True
        } else if low == "false" or low == "0" or low == "no" or low == "off" {
            Bool.False
        } else {
            fallback
        }
    }
    Err(_) => fallback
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

# 1. RFC 4253 banner, KEXINIT (20), host-key pin & match verification
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pin dev.internal SHA256:abc123fingerprint")
    m2 = update(m1, 1, "connect dev.internal SHA256:abc123fingerprint")
    m2.banner == "SSH-2.0-id-ssh-viewer"
    and m2.kexinit_code == 20
    and m2.kexinit_seen
    and m2.connected
    and m2.host_key_verified
    and m2.surface == "osc133_command_blocks"
    and !m2.raw_pty_granted
    and m2.instance_bound
}

# 2. Host-key mismatch loudly rejected with exact host_key_mismatch
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pin dev.internal SHA256:expectedkey")
    m2 = update(m1, 1, "connect dev.internal SHA256:tamperedkey")
    !m2.connected
    and !m2.host_key_verified
    and m2.last_error == "host_key_mismatch"
    and m2.handshake_state == "host_key_mismatch"
    and Str.contains(m2.last_msg, "host_key_mismatch")
}

# 3. ID_DISPLAY valid modes (alternate, primary, text) + invalid mode error
expect {
    m0 = init(0)
    m1 = update(m0, 1, "display alternate")
    m2 = update(m1, 1, "display primary")
    m3 = update(m2, 1, "display text")
    m_bad = update(m3, 1, "display bogus-mode")
    m0.display_mode == "text"
    and m1.display_mode == "alternate"
    and m2.display_mode == "primary"
    and m3.display_mode == "text"
    and m_bad.display_mode == "text"
    and m_bad.last_msg == "ERROR: unknown_display_mode"
    and m_bad.last_error == "unknown_display_mode"
}

# 4. #5902 OSC 133 JSON command block with exact markers and ZERO ESC bytes
expect {
    m0 = init(0)
    m1 = update(m0, 1, "exec ls -la")
    expected = "{\"surface\":\"osc133\",\"command\":\"ls -la\",\"exit_status\":0,\"raw_pty_granted\":false,\"markers\":{\"prompt_start\":\"133;A\",\"cmd_start\":\"133;B\",\"cmd_exec\":\"133;C\",\"cmd_done\":\"133;D;0\"}}"
    sv = stdio_view(m1)
    m1.last_msg == expected
    and Str.contains(sv, expected)
    and !Line.has_escape(m1.last_msg)
    and !Line.has_escape(sv)
}

# 5. #5902 pty raw without grant refused with ERROR: raw_pty_capability_required
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pty raw")
    m2 = update(m0, 1, "connect dev.internal SHA256:k1 raw_pty=true grant_pty=false")
    m3 = update(m0, 1, "connect dev.internal SHA256:k1 raw_pty=true grant_pty=true")
    m1.last_msg == "ERROR: raw_pty_capability_required"
    and !m1.raw_pty_granted
    and m2.last_msg == "ERROR: raw_pty_capability_required"
    and !m2.connected
    and !m2.raw_pty_granted
    and m3.connected
    and m3.raw_pty_granted
    and m3.surface == "raw_pty"
}

# 6. Semantic JSON v1 view/layout, valid JSON records, empty wants
expect {
    m0 = init(0)
    m1 = update(m0, 1, "exec uname -a")
    v = view(m1)
    l = layout(m1, 100, 30)
    r = records(m1)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and Str.contains(r, "\"app_id\":\"ssh-viewer\"")
    and Str.contains(r, "\"banner\":\"SSH-2.0-id-ssh-viewer\"")
    and wants(m1) == "{}"
    and !Line.has_escape(v)
}

# 7. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "pin host1 SHA256:fp1")
    m2 = update(m1, 1, "connect host1 SHA256:fp1")
    m3 = update(m2, 1, "exec echo hello")
    s1 = snapshot(m3)
    rt = restore(s1)
    bad = restore("<<<corrupt-snapshot>>>")
    snapshot(rt) == s1
    and records(rt) == records(m3)
    and view(rt) == view(m3)
    and snapshot(bad) == snapshot(init(0))
}
