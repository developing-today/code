app [program] {
    pf: platform "../platform.roc",
    world: "../../roc-world/package.roc",
}

import world.Line

## Pure Roc line-oriented stdio reference demo app for `roc-stdio`.
##
## Implements the 3-callback native stdio platform (`../platform.roc`:
## `init : U64 -> Model`, `update : Model, Str -> Model`, `view : Model -> Str`)
## hosted by `../host/src/stdio_host.zig`, contrasting with the 8-callback
## Wasm Plaza ABI v1 contract in `../../roc-world/ABI.md`.
## Reports the host-negotiated `ID_DISPLAY` mode on startup (`READY mode=...`),
## echoes sanitized UTF-8 lines as `ACK: <line>`, and emits `BYE` on `quit`.

Model := { line : Str }

program = { init, update, view }

init : U64 -> Model
init = |mode_code| {
    mode_name = match mode_code {
        1 => "alternate"
        2 => "primary"
        3 => "text"
        _ => "auto"
    }
    { line: "READY mode=${mode_name}" }
}

trim_leading_ascii_ws : List(U8), U64, U64 -> List(U8)
trim_leading_ascii_ws = |bytes, idx, len| {
    if idx >= len {
        []
    } else {
        b = match List.get(bytes, idx) {
            Ok(v) => v
            Err(_) => 0
        }
        if b == 32 or b == 9 {
            trim_leading_ascii_ws(bytes, idx + 1, len)
        } else {
            List.sublist(bytes, { start: idx, len: len - idx })
        }
    }
}

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

update : Model, Str -> Model
update = |_model, raw_line| {
    clean = Line.format_line(raw_line)
    clean_bytes = Str.to_utf8(clean)
    trimmed = bytes_to_str(trim_leading_ascii_ws(clean_bytes, 0, List.len(clean_bytes)))
    out = if trimmed == "quit" or trimmed == "/quit" or trimmed == "QUIT" {
        "BYE"
    } else {
        ack_body = bytes_to_str(clean_bytes)
        "ACK: ${ack_body}"
    }
    { line: out }
}

view : Model -> Str
view = |model| model.line
