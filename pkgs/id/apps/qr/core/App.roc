import lib.Ui
import lib.Line
import lib.RocJson
import qr.Qr
import lib.RocText
import primitives.OptionalCap

## Pure ISO/IEC 18004 QR Code & Canonical D1 URI App.
##
## - Encodes arbitrary payloads (`Qr.encode`) and portable D1 URIs (`Qr.encode_d1_uri`)
##   with genuine GF(256) Reed-Solomon error correction and optimal mask selection.
## - Renders crispEdges SVG (`Qr.to_svg`), escape-free Unicode halfblock (`Qr.to_halfblock`),
##   and plain ASCII (`Qr.to_ascii`).
## - Decodes QR matrices (`Qr.decode_matrix`) and detects corruption (`ReedSolomonError`).
## - Validates canonical D1 URIs with exact D1 rejection codes and indistinguishable
##   `unavailable` resolution collapse.
## - Arcade CHALLENGE mode (additive, `challenge` to start): 6 escalating
##   multiple-choice rounds on QR/D1 as implemented above, 3 lives, streak
##   scoring, `hint`/`next`/`answer <n>`/bare `1`-`4`; `challenge off` or
##   `quit` while playing exits back to the viewer. Idle behaviour unchanged.

Model : {
    payload : Str,
    is_d1 : Bool,
    format : Str,
    qr_version : U64,
    qr_size : U64,
    qr_ec : Str,
    qr_mode : Str,
    qr_text : Str,
    qr_svg : Str,
    qr_halfblock : Str,
    qr_ascii : Str,
    qr_modules : List(Bool),
    d1_valid : Bool,
    d1_portable : Bool,
    d1_error : Str,
    last_decoded : Str,
    last_canonical_uri : Str,
    last_error : Str,
    resolve_status : Str,
    resolve_uri : Str,
    steps : U64,
    game : Str,
    last_msg : Str,
}

D1CheckResult : {
    valid : Bool,
    portable : Bool,
    authority : Str,
    error : Str,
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

default_d1_obj_uri : Str
default_d1_obj_uri = "id://any/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"

init : U64 -> Model
init = |_seed| {
    encoded = apply_encode_payload(empty_model, default_d1_obj_uri, Bool.True)
    {
        payload: encoded.payload,
        is_d1: encoded.is_d1,
        format: "halfblock",
        qr_version: encoded.qr_version,
        qr_size: encoded.qr_size,
        qr_ec: encoded.qr_ec,
        qr_mode: encoded.qr_mode,
        qr_text: encoded.qr_text,
        qr_svg: encoded.qr_svg,
        qr_halfblock: encoded.qr_halfblock,
        qr_ascii: encoded.qr_ascii,
        qr_modules: encoded.qr_modules,
        d1_valid: Bool.True,
        d1_portable: Bool.True,
        d1_error: "",
        last_decoded: "",
        last_canonical_uri: "",
        last_error: "",
        resolve_status: "idle",
        resolve_uri: "",
        steps: 0,
        game: "",
        last_msg: "READY v${U64.to_str(encoded.qr_version)}-${encoded.qr_ec} ${U64.to_str(encoded.qr_size)}x${U64.to_str(encoded.qr_size)} mode=${encoded.qr_mode}",
    }
}

empty_model : Model
empty_model = {
    payload: "",
    is_d1: Bool.False,
    format: "halfblock",
    qr_version: 0,
    qr_size: 0,
    qr_ec: "M",
    qr_mode: "Alphanumeric",
    qr_text: "",
    qr_svg: "",
    qr_halfblock: "",
    qr_ascii: "",
    qr_modules: [],
    d1_valid: Bool.False,
    d1_portable: Bool.False,
    d1_error: "",
    last_decoded: "",
    last_canonical_uri: "",
    last_error: "",
    resolve_status: "idle",
    resolve_uri: "",
    steps: 0,
    game: "",
    last_msg: "READY",
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

help_text : Str
help_text = "Commands: encode <text> | encode_d1 <uri> | validate_d1 <uri> | format svg|halfblock|ascii | decode_roundtrip | corrupt_decode | resolve <uri> <auth> <lapsed> | reset | clear | help | quit"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    split = split_command_and_rest(raw_ev)
    if split.cmd == "" {
        model
    } else if split.cmd == "challenge" {
        cmd_challenge(model, split.rest)
    } else if model.game != "" and (split.cmd == "answer" or split.cmd == "1" or split.cmd == "2" or split.cmd == "3" or split.cmd == "4" or split.cmd == "hint" or split.cmd == "next" or split.cmd == "quit" or split.cmd == "help" or split.cmd == "usage") {
        match split.cmd {
            "answer" => cmd_game_answer(model, RocText.digits_u64_or(trim_str(Line.sanitize(split.rest)), 19, 0))
            "1" => cmd_game_answer(model, 1)
            "2" => cmd_game_answer(model, 2)
            "3" => cmd_game_answer(model, 3)
            "4" => cmd_game_answer(model, 4)
            "hint" => cmd_game_hint(model)
            "next" => cmd_game_next(model)
            "quit" => cmd_game_quit(model)
            _ => cmd_game_help(model)
        }
    } else {
        match split.cmd {
            "encode" => cmd_encode(model, split.rest)
            "encode_d1" => cmd_encode_d1(model, split.rest)
            "validate_d1" => cmd_validate_d1(model, split.rest)
            "decode_roundtrip" => cmd_decode_roundtrip(model)
            "corrupt_decode" => cmd_corrupt_decode(model)
            "format" => cmd_format(model, split.rest)
            "resolve" => cmd_resolve(model, split.rest)
            "help" | "usage" => with_msg(model, help_text)
            "reset" | "clear" => init(0)
            "quit" => with_msg(model, "BYE")
            _ => with_msg(model, "OK ev=${Line.format_line(split.cmd)}")
        }
    }
}

cmd_encode : Model, Str -> Model
cmd_encode = |model, raw_text| {
    clean_text = trim_str(Line.sanitize(raw_text))
    if clean_text == "" {
        with_error(model, "empty_payload", "ERR empty_payload")
    } else {
        match Qr.encode(clean_text, M) {
            Ok(qr) => {
                m = store_qr_matrix(model, clean_text, Bool.False, qr, clean_text)
                {
                    payload: m.payload,
                    is_d1: m.is_d1,
                    format: m.format,
                    qr_version: m.qr_version,
                    qr_size: m.qr_size,
                    qr_ec: m.qr_ec,
                    qr_mode: m.qr_mode,
                    qr_text: m.qr_text,
                    qr_svg: m.qr_svg,
                    qr_halfblock: m.qr_halfblock,
                    qr_ascii: m.qr_ascii,
                    qr_modules: m.qr_modules,
                    d1_valid: m.d1_valid,
                    d1_portable: m.d1_portable,
                    d1_error: m.d1_error,
                    last_decoded: m.last_decoded,
                    last_canonical_uri: m.last_canonical_uri,
                    last_error: "",
                    resolve_status: m.resolve_status,
                    resolve_uri: m.resolve_uri,
                    steps: model.steps + 1,
                    game: m.game,
                    last_msg: "ENCODED v${U64.to_str(m.qr_version)}-${m.qr_ec} ${U64.to_str(m.qr_size)}x${U64.to_str(m.qr_size)} mode=${m.qr_mode}",
                }
            }
            Err(err) => {
                code = qr_error_to_carrier_code(err)
                with_error(model, code, "ERR ${code}")
            }
        }
    }
}

cmd_encode_d1 : Model, Str -> Model
cmd_encode_d1 = |model, raw_uri| {
    uri = trim_str(Line.sanitize(raw_uri))
    chk = validate_d1_uri(uri)
    if !chk.valid {
        with_d1_error(model, Bool.False, Bool.False, chk.error, "ERR ${chk.error}")
    } else if !chk.portable {
        with_d1_error(model, Bool.True, Bool.False, "qr_form_requires_portable_identity", "ERR qr_form_requires_portable_identity")
    } else {
        match Qr.encode_d1_uri(uri) {
            Ok(qr) => {
                carrier = compute_d1_carrier_text(uri, qr.mode)
                m = store_qr_matrix(model, uri, Bool.True, qr, carrier)
                {
                    payload: m.payload,
                    is_d1: Bool.True,
                    format: m.format,
                    qr_version: m.qr_version,
                    qr_size: m.qr_size,
                    qr_ec: m.qr_ec,
                    qr_mode: m.qr_mode,
                    qr_text: m.qr_text,
                    qr_svg: m.qr_svg,
                    qr_halfblock: m.qr_halfblock,
                    qr_ascii: m.qr_ascii,
                    qr_modules: m.qr_modules,
                    d1_valid: Bool.True,
                    d1_portable: Bool.True,
                    d1_error: "",
                    last_decoded: m.last_decoded,
                    last_canonical_uri: m.last_canonical_uri,
                    last_error: "",
                    resolve_status: m.resolve_status,
                    resolve_uri: m.resolve_uri,
                    steps: model.steps + 1,
                    game: m.game,
                    last_msg: "ENCODED_D1 v${U64.to_str(m.qr_version)}-${m.qr_ec} ${U64.to_str(m.qr_size)}x${U64.to_str(m.qr_size)} mode=${m.qr_mode}",
                }
            }
            Err(err) => {
                code = qr_error_to_carrier_code(err)
                with_d1_error(model, Bool.True, Bool.True, code, "ERR ${code}")
            }
        }
    }
}

cmd_validate_d1 : Model, Str -> Model
cmd_validate_d1 = |model, raw_uri| {
    uri = trim_str(Line.sanitize(raw_uri))
    chk = validate_d1_uri(uri)
    if !chk.valid {
        with_d1_error(model, Bool.False, Bool.False, chk.error, "D1_INVALID ${chk.error}")
    } else if !chk.portable {
        with_d1_error(model, Bool.True, Bool.False, "qr_form_requires_portable_identity", "D1_VALID portable=false qr_error=qr_form_requires_portable_identity")
    } else {
        {
            payload: model.payload,
            is_d1: model.is_d1,
            format: model.format,
            qr_version: model.qr_version,
            qr_size: model.qr_size,
            qr_ec: model.qr_ec,
            qr_mode: model.qr_mode,
            qr_text: model.qr_text,
            qr_svg: model.qr_svg,
            qr_halfblock: model.qr_halfblock,
            qr_ascii: model.qr_ascii,
            qr_modules: model.qr_modules,
            d1_valid: Bool.True,
            d1_portable: Bool.True,
            d1_error: "",
            last_decoded: model.last_decoded,
            last_canonical_uri: model.last_canonical_uri,
            last_error: "",
            resolve_status: model.resolve_status,
            resolve_uri: model.resolve_uri,
            steps: model.steps + 1,
            game: model.game,
            last_msg: "D1_VALID portable=true authority=${chk.authority}",
        }
    }
}

cmd_decode_roundtrip : Model -> Model
cmd_decode_roundtrip = |model| {
    match Qr.decode_matrix(model.qr_modules, model.qr_size) {
        Ok(decoded) => {
            canonical = if model.is_d1 { lowercase_ascii(decoded) } else { decoded }
            {
                payload: model.payload,
                is_d1: model.is_d1,
                format: model.format,
                qr_version: model.qr_version,
                qr_size: model.qr_size,
                qr_ec: model.qr_ec,
                qr_mode: model.qr_mode,
                qr_text: model.qr_text,
                qr_svg: model.qr_svg,
                qr_halfblock: model.qr_halfblock,
                qr_ascii: model.qr_ascii,
                qr_modules: model.qr_modules,
                d1_valid: model.d1_valid,
                d1_portable: model.d1_portable,
                d1_error: model.d1_error,
                last_decoded: decoded,
                last_canonical_uri: canonical,
                last_error: "",
                resolve_status: model.resolve_status,
                resolve_uri: model.resolve_uri,
                steps: model.steps + 1,
                game: model.game,
                last_msg: "DECODED ${decoded}",
            }
        }
        Err(err) => {
            err_name = qr_error_name(err)
            with_error(model, err_name, "DECODE_ERR ${err_name}")
        }
    }
}

cmd_corrupt_decode : Model -> Model
cmd_corrupt_decode = |model| {
    n = List.len(model.qr_modules)
    if n == 0 or model.qr_size == 0 {
        with_error(model, "InvalidMatrixSize", "CORRUPT_DECODE err=InvalidMatrixSize")
    } else {
        idx = n - 1
        orig = List.get(model.qr_modules, idx) ?? Bool.False
        corrupted = match List.set(model.qr_modules, idx, !orig) {
            Ok(ms) => ms
            Err(_) => model.qr_modules
        }
        match Qr.decode_matrix(corrupted, model.qr_size) {
            Ok(decoded) => with_msg(model, "CORRUPT_DECODE unexpected_ok=${decoded}")
            Err(err) => {
                err_name = qr_error_name(err)
                with_error(model, err_name, "CORRUPT_DECODE err=${err_name}")
            }
        }
    }
}

cmd_format : Model, Str -> Model
cmd_format = |model, raw_fmt| {
    norm = lowercase_ascii(trim_str(Line.sanitize(raw_fmt)))
    next_fmt = if norm == "svg" or norm == "ascii" or norm == "halfblock" {
        norm
    } else {
        model.format
    }
    msg = if norm == "svg" or norm == "ascii" or norm == "halfblock" {
        "FORMAT ${next_fmt}"
    } else {
        "ERR invalid_format=${norm}"
    }
    {
        payload: model.payload,
        is_d1: model.is_d1,
        format: next_fmt,
        qr_version: model.qr_version,
        qr_size: model.qr_size,
        qr_ec: model.qr_ec,
        qr_mode: model.qr_mode,
        qr_text: model.qr_text,
        qr_svg: model.qr_svg,
        qr_halfblock: model.qr_halfblock,
        qr_ascii: model.qr_ascii,
        qr_modules: model.qr_modules,
        d1_valid: model.d1_valid,
        d1_portable: model.d1_portable,
        d1_error: model.d1_error,
        last_decoded: model.last_decoded,
        last_canonical_uri: model.last_canonical_uri,
        last_error: model.last_error,
        resolve_status: model.resolve_status,
        resolve_uri: model.resolve_uri,
        steps: model.steps + 1,
        game: model.game,
        last_msg: msg,
    }
}

cmd_resolve : Model, Str -> Model
cmd_resolve = |model, rest| {
    tokens = split_spaces(Str.to_utf8(Line.sanitize(rest)))
    uri = RocText.text_of(List.get(tokens, 0) ?? [])
    auth_s = lowercase_ascii(RocText.text_of(List.get(tokens, 1) ?? []))
    lapsed_s = lowercase_ascii(RocText.text_of(List.get(tokens, 2) ?? []))
    authorized = is_true_word(auth_s)
    lapsed = is_true_word(lapsed_s)
    chk = validate_d1_uri(uri)
    # D1 Slice 3 resolution collapse: unauthorized and lapsed produce byte-identical `unavailable`!
    if chk.valid and authorized and !lapsed {
        {
            payload: model.payload,
            is_d1: model.is_d1,
            format: model.format,
            qr_version: model.qr_version,
            qr_size: model.qr_size,
            qr_ec: model.qr_ec,
            qr_mode: model.qr_mode,
            qr_text: model.qr_text,
            qr_svg: model.qr_svg,
            qr_halfblock: model.qr_halfblock,
            qr_ascii: model.qr_ascii,
            qr_modules: model.qr_modules,
            d1_valid: model.d1_valid,
            d1_portable: model.d1_portable,
            d1_error: model.d1_error,
            last_decoded: model.last_decoded,
            last_canonical_uri: model.last_canonical_uri,
            last_error: "",
            resolve_status: "available",
            resolve_uri: uri,
            steps: model.steps + 1,
            game: model.game,
            last_msg: "RESOLVE status=available uri=${uri}",
        }
    } else {
        {
            payload: model.payload,
            is_d1: model.is_d1,
            format: model.format,
            qr_version: model.qr_version,
            qr_size: model.qr_size,
            qr_ec: model.qr_ec,
            qr_mode: model.qr_mode,
            qr_text: model.qr_text,
            qr_svg: model.qr_svg,
            qr_halfblock: model.qr_halfblock,
            qr_ascii: model.qr_ascii,
            qr_modules: model.qr_modules,
            d1_valid: model.d1_valid,
            d1_portable: model.d1_portable,
            d1_error: model.d1_error,
            last_decoded: model.last_decoded,
            last_canonical_uri: model.last_canonical_uri,
            last_error: "",
            resolve_status: "unavailable",
            resolve_uri: "",
            steps: model.steps + 1,
            game: model.game,
            last_msg: "RESOLVE status=unavailable",
        }
    }
}

# --- Encoding & Matrix Storage Helpers ---

apply_encode_payload : Model, Str, Bool -> Model
apply_encode_payload = |model, payload, is_d1| {
    if payload == "" {
        model
    } else if is_d1 {
        match Qr.encode_d1_uri(payload) {
            Ok(qr) => store_qr_matrix(model, payload, Bool.True, qr, compute_d1_carrier_text(payload, qr.mode))
            Err(_) => model
        }
    } else {
        match Qr.encode(payload, M) {
            Ok(qr) => store_qr_matrix(model, payload, Bool.False, qr, payload)
            Err(_) => model
        }
    }
}

store_qr_matrix = |model, payload, is_d1, qr, carrier_text| {
    ec_str = match qr.ec {
        L => "L"
        M => "M"
        Q => "Q"
        H => "H"
    }
    mode_str = match qr.mode {
        Alphanumeric => "Alphanumeric"
        Byte => "Byte"
        Auto => "Auto"
    }
    {
        payload: payload,
        is_d1: is_d1,
        format: model.format,
        qr_version: U8.to_u64(qr.version),
        qr_size: qr.size,
        qr_ec: ec_str,
        qr_mode: mode_str,
        qr_text: carrier_text,
        qr_svg: Qr.to_svg(qr),
        qr_halfblock: Qr.to_halfblock(qr),
        qr_ascii: Qr.to_ascii(qr),
        qr_modules: qr.modules,
        d1_valid: model.d1_valid,
        d1_portable: model.d1_portable,
        d1_error: model.d1_error,
        last_decoded: model.last_decoded,
        last_canonical_uri: model.last_canonical_uri,
        last_error: model.last_error,
        resolve_status: model.resolve_status,
        resolve_uri: model.resolve_uri,
        steps: model.steps,
        game: model.game,
        last_msg: model.last_msg,
    }
}

compute_d1_carrier_text = |uri, mode| {
    bytes = Str.to_utf8(uri)
    cut = find_query_or_frag(bytes, 0, List.len(bytes))
    stripped = List.sublist(bytes, { start: 0, len: cut })
    match mode {
        Alphanumeric => RocText.text_of(uppercase_bytes(stripped))
        _ => RocText.text_of(RocText.lowercase_bytes(stripped))
    }
}

qr_error_name = |err| match err {
    DataTooLong => "DataTooLong"
    InvalidAlphanumeric => "InvalidAlphanumeric"
    NonPortableUri => "NonPortableUri"
    InvalidMatrixSize => "InvalidMatrixSize"
    InvalidFormatInfo => "InvalidFormatInfo"
    ReedSolomonError => "ReedSolomonError"
    UnsupportedMode => "UnsupportedMode"
    InvalidPayload => "InvalidPayload"
}

qr_error_to_carrier_code = |err| match err {
    DataTooLong => "too_long_for_carrier"
    NonPortableUri => "qr_form_requires_portable_identity"
    _ => qr_error_name(err)
}

with_msg : Model, Str -> Model
with_msg = |model, msg| {
    payload: model.payload,
    is_d1: model.is_d1,
    format: model.format,
    qr_version: model.qr_version,
    qr_size: model.qr_size,
    qr_ec: model.qr_ec,
    qr_mode: model.qr_mode,
    qr_text: model.qr_text,
    qr_svg: model.qr_svg,
    qr_halfblock: model.qr_halfblock,
    qr_ascii: model.qr_ascii,
    qr_modules: model.qr_modules,
    d1_valid: model.d1_valid,
    d1_portable: model.d1_portable,
    d1_error: model.d1_error,
    last_decoded: model.last_decoded,
    last_canonical_uri: model.last_canonical_uri,
    last_error: model.last_error,
    resolve_status: model.resolve_status,
    resolve_uri: model.resolve_uri,
    steps: model.steps + 1,
    game: model.game,
    last_msg: msg,
}

with_error : Model, Str, Str -> Model
with_error = |model, err_code, msg| {
    payload: model.payload,
    is_d1: model.is_d1,
    format: model.format,
    qr_version: model.qr_version,
    qr_size: model.qr_size,
    qr_ec: model.qr_ec,
    qr_mode: model.qr_mode,
    qr_text: model.qr_text,
    qr_svg: model.qr_svg,
    qr_halfblock: model.qr_halfblock,
    qr_ascii: model.qr_ascii,
    qr_modules: model.qr_modules,
    d1_valid: model.d1_valid,
    d1_portable: model.d1_portable,
    d1_error: model.d1_error,
    last_decoded: model.last_decoded,
    last_canonical_uri: model.last_canonical_uri,
    last_error: err_code,
    resolve_status: model.resolve_status,
    resolve_uri: model.resolve_uri,
    steps: model.steps + 1,
    game: model.game,
    last_msg: msg,
}

with_d1_error : Model, Bool, Bool, Str, Str -> Model
with_d1_error = |model, valid, portable, err_code, msg| {
    payload: model.payload,
    is_d1: model.is_d1,
    format: model.format,
    qr_version: model.qr_version,
    qr_size: model.qr_size,
    qr_ec: model.qr_ec,
    qr_mode: model.qr_mode,
    qr_text: model.qr_text,
    qr_svg: model.qr_svg,
    qr_halfblock: model.qr_halfblock,
    qr_ascii: model.qr_ascii,
    qr_modules: model.qr_modules,
    d1_valid: valid,
    d1_portable: portable,
    d1_error: err_code,
    last_decoded: model.last_decoded,
    last_canonical_uri: model.last_canonical_uri,
    last_error: err_code,
    resolve_status: model.resolve_status,
    resolve_uri: model.resolve_uri,
    steps: model.steps + 1,
    game: model.game,
    last_msg: msg,
}

# --- Canonical D1 URI Validator ---

validate_d1_uri : Str -> D1CheckResult
validate_d1_uri = |uri| {
    bytes = Str.to_utf8(uri)
    len = List.len(bytes)
    # 1. Exact lowercase scheme "id://" + non-empty authority followed by '/'
    scheme_prefix = [105.U8, 100.U8, 58.U8, 47.U8, 47.U8]
    if len < 7 or !bytes_starts_with(bytes, scheme_prefix) {
        d1_fail("invalid_scheme_or_missing_authority")
    } else {
        slash_idx = find_byte_from(bytes, 47, 5, len)
        if slash_idx <= 5 or slash_idx >= len {
            d1_fail("invalid_scheme_or_missing_authority")
        } else {
            auth_bytes = List.sublist(bytes, { start: 5, len: slash_idx - 5 })
            if !is_valid_resolver_hint(auth_bytes) {
                d1_fail("invalid_resolver_hint")
            } else {
                rest = List.sublist(bytes, { start: slash_idx, len: len - slash_idx })
                rlen = List.len(rest)
                hash_idx = find_byte_from(rest, 35, 0, rlen)
                before_frag = List.sublist(rest, { start: 0, len: hash_idx })
                frag = if hash_idx < rlen {
                    List.sublist(rest, { start: hash_idx + 1, len: rlen - hash_idx - 1 })
                } else {
                    []
                }
                bf_len = List.len(before_frag)
                q_idx = find_byte_from(before_frag, 63, 0, bf_len)
                path_bytes = List.sublist(before_frag, { start: 0, len: q_idx })
                has_query = q_idx < bf_len
                query_bytes = if has_query {
                    List.sublist(before_frag, { start: q_idx + 1, len: bf_len - q_idx - 1 })
                } else {
                    []
                }

                # Check percent escapes & canonical UTF-8 in path, query, fragment
                p_err = check_percent_escapes(path_bytes)
                if p_err != "" {
                    d1_fail(p_err)
                } else {
                    q_esc_err = check_percent_escapes(query_bytes)
                    if q_esc_err != "" {
                        d1_fail(q_esc_err)
                    } else {
                        f_err = check_percent_escapes(frag)
                        if f_err != "" {
                            d1_fail(f_err)
                        } else {
                            q_err = if has_query { validate_d1_query(query_bytes) } else { "" }
                            if q_err != "" {
                                d1_fail(q_err)
                            } else {
                                path_err = validate_d1_path(path_bytes)
                                if path_err != "" {
                                    d1_fail(path_err)
                                } else {
                                    auth_str = RocText.text_of(auth_bytes)
                                    {
                                        valid: Bool.True,
                                        portable: auth_str == "any",
                                        authority: auth_str,
                                        error: "",
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

d1_fail : Str -> D1CheckResult
d1_fail = |code| {
    valid: Bool.False,
    portable: Bool.False,
    authority: "",
    error: code,
}

is_valid_resolver_hint : List(U8) -> Bool
is_valid_resolver_hint = |bytes| {
    len = List.len(bytes)
    if len == 0 {
        Bool.False
    } else {
        first = RocText.byte_at(bytes, 0)
        last = RocText.byte_at(bytes, len - 1)
        if first == 46 or first == 45 or last == 46 or last == 45 {
            Bool.False
        } else {
            check_resolver_bytes(bytes, 0, len, Bool.False)
        }
    }
}

check_resolver_bytes : List(U8), U64, U64, Bool -> Bool
check_resolver_bytes = |bytes, idx, len, prev_dot| {
    if idx >= len {
        Bool.True
    } else {
        b = RocText.byte_at(bytes, idx)
        is_ok = (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 46 or b == 45
        if !is_ok or (prev_dot and b == 46) {
            Bool.False
        } else {
            check_resolver_bytes(bytes, idx + 1, len, b == 46)
        }
    }
}

check_percent_escapes : List(U8) -> Str
check_percent_escapes = |bytes| {
    len = List.len(bytes)
    check_percent_loop(bytes, 0, len, [])
}

check_percent_loop : List(U8), U64, U64, List(U8) -> Str
check_percent_loop = |bytes, idx, len, decoded| {
    if idx >= len {
        match Str.from_utf8(decoded) {
            Ok(_) => ""
            Err(_) => "noncanonical_spelling"
        }
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 37 {
            if idx + 2 >= len {
                "invalid_percent_escape"
            } else {
                h1 = RocText.byte_at(bytes, idx + 1)
                h2 = RocText.byte_at(bytes, idx + 2)
                if !is_upper_hex(h1) or !is_upper_hex(h2) {
                    "invalid_percent_escape"
                } else {
                    val = hex_val(h1) * 16 + hex_val(h2)
                    if is_unreserved_uri_byte(val) {
                        "noncanonical_spelling"
                    } else {
                        check_percent_loop(bytes, idx + 3, len, List.append(decoded, val))
                    }
                }
            }
        } else {
            check_percent_loop(bytes, idx + 1, len, List.append(decoded, b))
        }
    }
}

is_upper_hex : U8 -> Bool
is_upper_hex = |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 70)

is_lower_hex : U8 -> Bool
is_lower_hex = |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102)

hex_val : U8 -> U8
hex_val = |b| {
    if b >= 48 and b <= 57 {
        b - 48
    } else if b >= 65 and b <= 70 {
        b - 55
    } else {
        b - 87
    }
}

is_unreserved_uri_byte : U8 -> Bool
is_unreserved_uri_byte = |b| {
    (b >= 65 and b <= 90)
    or (b >= 97 and b <= 122)
    or (b >= 48 and b <= 57)
    or b == 45
    or b == 46
    or b == 95
    or b == 126
}

validate_d1_query : List(U8) -> Str
validate_d1_query = |query_bytes| {
    if List.is_empty(query_bytes) {
        "undeclared_query_parameter"
    } else {
        parts = split_byte(query_bytes, 38)
        validate_query_parts(parts, 0, List.len(parts), 0)
    }
}

validate_query_parts : List(List(U8)), U64, U64, U64 -> Str
validate_query_parts = |parts, idx, len, via_count| {
    if idx >= len {
        if via_count > 8 {
            "too_many_via_hints"
        } else {
            ""
        }
    } else {
        part = List.get(parts, idx) ?? []
        plen = List.len(part)
        eq = find_byte_from(part, 61, 0, plen)
        if eq == 0 or eq >= plen - 1 {
            "undeclared_query_parameter"
        } else {
            key = RocText.text_of(List.sublist(part, { start: 0, len: eq }))
            if key != "via" {
                "undeclared_query_parameter"
            } else {
                validate_query_parts(parts, idx + 1, len, via_count + 1)
            }
        }
    }
}

validate_d1_path : List(U8) -> Str
validate_d1_path = |path_bytes| {
    # Must begin with exact lowercase "/graph/v2/"
    prefix = [47.U8, 103.U8, 114.U8, 97.U8, 112.U8, 104.U8, 47.U8, 118.U8, 50.U8, 47.U8]
    if !bytes_starts_with(path_bytes, prefix) {
        "noncanonical_spelling"
    } else {
        tail = List.sublist(path_bytes, { start: 10, len: List.len(path_bytes) - 10 })
        segs = split_byte(tail, 47)
        slen = List.len(segs)
        if slen < 2 {
            "noncanonical_spelling"
        } else {
            # Check /bytes/<start>-<end> and count=<n> canonical decimals anywhere in path
            dec_err = check_path_decimals(segs, 0, slen)
            if dec_err != "" {
                dec_err
            } else {
                kind = RocText.text_of(List.get(segs, 0) ?? [])
                if kind == "obj" {
                    obj_id = List.get(segs, 1) ?? []
                    if !is_canonical_digest_id(obj_id) {
                        "noncanonical_spelling"
                    } else {
                        ""
                    }
                } else if kind == "head" {
                    h1 = List.get(segs, 1) ?? []
                    if !is_canonical_digest_id(h1) {
                        "noncanonical_spelling"
                    } else if slen >= 4 and RocText.text_of(List.get(segs, 2) ?? []) == "at" {
                        h2 = List.get(segs, 3) ?? []
                        if !is_canonical_digest_id(h2) {
                            "noncanonical_spelling"
                        } else {
                            ""
                        }
                    } else {
                        ""
                    }
                } else if kind == "set" {
                    if slen >= 3 and RocText.text_of(List.get(segs, 1) ?? []) == "head" {
                        h1 = List.get(segs, 2) ?? []
                        if !is_canonical_digest_id(h1) {
                            "noncanonical_spelling"
                        } else {
                            ""
                        }
                    } else {
                        ""
                    }
                } else {
                    "noncanonical_spelling"
                }
            }
        }
    }
}

check_path_decimals : List(List(U8)), U64, U64 -> Str
check_path_decimals = |segs, idx, len| {
    if idx >= len {
        ""
    } else {
        seg = List.get(segs, idx) ?? []
        seg_s = RocText.text_of(seg)
        if seg_s == "bytes" {
            if idx + 1 >= len {
                "noncanonical_decimal"
            } else {
                range_bytes = List.get(segs, idx + 1) ?? []
                if !is_canonical_byte_range(range_bytes) {
                    "noncanonical_decimal"
                } else {
                    check_path_decimals(segs, idx + 2, len)
                }
            }
        } else if bytes_starts_with(seg, [99.U8, 111.U8, 117.U8, 110.U8, 116.U8, 61.U8]) {
            num_bytes = List.sublist(seg, { start: 6, len: List.len(seg) - 6 })
            if !is_canonical_decimal(num_bytes) {
                "noncanonical_decimal"
            } else {
                check_path_decimals(segs, idx + 1, len)
            }
        } else {
            check_path_decimals(segs, idx + 1, len)
        }
    }
}

is_canonical_byte_range : List(U8) -> Bool
is_canonical_byte_range = |bytes| {
    parts = split_byte(bytes, 45)
    n = List.len(parts)
    if n == 1 {
        is_canonical_decimal(List.get(parts, 0) ?? [])
    } else if n == 2 {
        p0 = List.get(parts, 0) ?? []
        p1 = List.get(parts, 1) ?? []
        is_canonical_decimal(p0) and is_canonical_decimal(p1)
    } else {
        Bool.False
    }
}

is_canonical_decimal : List(U8) -> Bool
is_canonical_decimal = |bytes| {
    len = List.len(bytes)
    if len == 0 {
        Bool.False
    } else if len > 1 and RocText.byte_at(bytes, 0) == 48 {
        Bool.False
    } else {
        all_digits(bytes, 0, len)
    }
}

all_digits : List(U8), U64, U64 -> Bool
all_digits = |bytes, idx, len| {
    if idx >= len {
        Bool.True
    } else {
        b = RocText.byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            all_digits(bytes, idx + 1, len)
        } else {
            Bool.False
        }
    }
}

is_canonical_digest_id : List(U8) -> Bool
is_canonical_digest_id = |bytes| {
    # Exact lowercase "raw-blake3-256." (15 bytes) + 64 lowercase hex chars = 79 bytes
    prefix = [114.U8, 97.U8, 119.U8, 45.U8, 98.U8, 108.U8, 97.U8, 107.U8, 101.U8, 51.U8, 45.U8, 50.U8, 53.U8, 54.U8, 46.U8]
    if List.len(bytes) != 79 or !bytes_starts_with(bytes, prefix) {
        Bool.False
    } else {
        all_lower_hex(bytes, 15, 79)
    }
}

all_lower_hex : List(U8), U64, U64 -> Bool
all_lower_hex = |bytes, idx, len| {
    if idx >= len {
        Bool.True
    } else if is_lower_hex(RocText.byte_at(bytes, idx)) {
        all_lower_hex(bytes, idx + 1, len)
    } else {
        Bool.False
    }
}

# --- Arcade Challenge Mode (additive; idle viewer behaviour unchanged) ---
#
# Rules (also in README): 6 escalating multiple-choice rounds on QR and
# canonical D1 URIs as implemented above. State lives in the additive
# `game : Str` field (empty while idle), encoded as comma-separated
# run,round,score,banked,lives,streak,correct,hint_used,over,won.
# One answer per round: a wrong answer or a mid-game `next` skip costs
# 1 of 3 lives, resets the streak, and advances. Correct gains
# 100 * run + 25 * streak. `hint` costs 25 points (floored at score 0),
# once per round. `next` after game over banks the score into a harder
# run (run + 1: lives 3 then 2 then 1, choices rotated by run). Win is
# at least 4/6 correct when round 6 ends; running out of lives loses at
# once. Grade on a win, by score: S at least 900, A at least 700,
# B at least 500, else C. `challenge off` or `quit` while playing exits
# back to the viewer. While idle, `answer`, bare `1`-`4`, `hint`,
# `next`, `help` and `quit` keep their legacy replies untouched.

GameState : {
    run : U64,
    round : U64,
    score : U64,
    banked : U64,
    lives : U64,
    streak : U64,
    correct : U64,
    hint_used : Bool,
    over : Bool,
    won : Bool,
}

GameQuestion : {
    prompt : Str,
    opt1 : Str,
    opt2 : Str,
    opt3 : Str,
    opt4 : Str,
    correct : U64,
    hint_text : Str,
}

game_bool_num : Bool -> U64
game_bool_num = |b| if b { 1 } else { 0 }

game_encode : GameState -> Str
game_encode = |g| "${U64.to_str(g.run)},${U64.to_str(g.round)},${U64.to_str(g.score)},${U64.to_str(g.banked)},${U64.to_str(g.lives)},${U64.to_str(g.streak)},${U64.to_str(g.correct)},${U64.to_str(game_bool_num(g.hint_used))},${U64.to_str(game_bool_num(g.over))},${U64.to_str(game_bool_num(g.won))}"

game_num : List(List(U8)), U64, U64 -> U64
game_num = |parts, idx, fallback| RocText.digits_u64_or(RocText.text_of(List.get(parts, idx) ?? []), 19, fallback)

game_decode : Str -> GameState
game_decode = |raw| {
    parts = split_byte(Str.to_utf8(raw), 44)
    {
        run: game_num(parts, 0, 1),
        round: game_num(parts, 1, 1),
        score: game_num(parts, 2, 0),
        banked: game_num(parts, 3, 0),
        lives: game_num(parts, 4, 3),
        streak: game_num(parts, 5, 0),
        correct: game_num(parts, 6, 0),
        hint_used: game_num(parts, 7, 0) == 1,
        over: game_num(parts, 8, 0) == 1,
        won: game_num(parts, 9, 0) == 1,
    }
}

restore_game = |raw| {
    g = game_decode(raw)
    if game_encode(g) == raw and g.run >= 1 and g.run <= 1000000000 and g.round >= 1 and g.round <= 6 and g.streak <= 6 and g.correct <= 6 and g.lives <= 3 and g.score <= 9000000000000000000 and g.banked <= 9000000000000000000 {
        raw
    } else { "" }
}

game_is_over : Str -> Bool
game_is_over = |raw| raw != "" and game_decode(raw).over

game_lives_for_run : U64 -> U64
game_lives_for_run = |run| {
    if run <= 1 { 3 } else if run == 2 { 2 } else { 1 }
}

game_fresh : U64, U64 -> GameState
game_fresh = |banked, run| {
    run: run,
    round: 1,
    score: 0,
    banked: banked,
    lives: game_lives_for_run(run),
    streak: 0,
    correct: 0,
    hint_used: Bool.False,
    over: Bool.False,
    won: Bool.False,
}

game_grade_for : U64, U64 -> Str
game_grade_for = |score, correct| {
    if correct < 4 {
        "-"
    } else if score >= 900 {
        "S"
    } else if score >= 700 {
        "A"
    } else if score >= 500 {
        "B"
    } else {
        "C"
    }
}

game_mod4 : U64 -> U64
game_mod4 = |n| {
    n % 4
}

game_shift : U64 -> U64
game_shift = |run| {
    if run <= 1 { 0 } else { game_mod4(run - 1) }
}

# Choices rotate by run: run 1 shows them in base order, run 2 starts
# at base option 2, and so on, so the correct position moves each run.
game_option_at : GameQuestion, U64, U64 -> Str
game_option_at = |q, run, pos| {
    base = game_mod4(pos - 1 + game_shift(run)) + 1
    match base {
        1 => q.opt1
        2 => q.opt2
        3 => q.opt3
        _ => q.opt4
    }
}

game_correct_pos : GameQuestion, U64 -> U64
game_correct_pos = |q, run| {
    shift = game_shift(run)
    if q.correct > shift { q.correct - shift } else { q.correct + 4 - shift }
}

# Questions are derived from this app's own code/README (default D1 obj
# URI, EC level M, Alphanumeric carrier, portable authority, digest id
# shape, and corrupt_decode). Run 1 answers: 1, 2, 3, 2, 1, 4.
game_question : U64 -> GameQuestion
game_question = |round| match round {
    1 => {
        prompt: "Init pre-encodes the default 101-char D1 obj URI as what QR?",
        opt1: "v5-M, 37x37, Alphanumeric",
        opt2: "v8-M, 49x49, Alphanumeric",
        opt3: "v5-L, 37x37, Byte",
        opt4: "v1-M, 21x21, Numeric",
        correct: 1,
        hint_text: "The READY line and qr_version/qr_size/qr_mode report it; v8-M is the 185-char pinned head URI.",
    }
    2 => {
        prompt: "Which error-correction level does encode use, and the default QR carry?",
        opt1: "L",
        opt2: "M",
        opt3: "Q",
        opt4: "H",
        correct: 2,
        hint_text: "cmd_encode calls Qr.encode with this level; qr_ec shows it.",
    }
    3 => {
        prompt: "Why is qr_text for a D1 URI uppercase when the URI itself is lowercase?",
        opt1: "SVG rendering uppercases text",
        opt2: "Percent-escapes must use uppercase hex",
        opt3: "The Alphanumeric carrier uppercases the stripped URI",
        opt4: "Resolver hints are case-insensitive",
        correct: 3,
        hint_text: "compute_d1_carrier_text strips query/fragment, then uppercases in Alphanumeric mode.",
    }
    4 => {
        prompt: "Which authority makes a D1 URI portable enough for encode_d1 QR transport?",
        opt1: "id://alice/graph/v2/obj/...",
        opt2: "id://any/graph/v2/obj/...",
        opt3: "id://home.lan/graph/v2/obj/...",
        opt4: "https://any/graph/v2/obj/...",
        correct: 2,
        hint_text: "Portable means authority any; anything else is qr_form_requires_portable_identity.",
    }
    5 => {
        prompt: "A canonical digest id after obj/ is what shape?",
        opt1: "raw-blake3-256. plus 64 lowercase hex chars (79 bytes)",
        opt2: "raw-blake3-256. plus 64 uppercase hex chars (79 bytes)",
        opt3: "raw-blake3-256. plus 32 lowercase hex chars (47 bytes)",
        opt4: "raw-sha256. plus 64 lowercase hex chars (75 bytes)",
        correct: 1,
        hint_text: "is_canonical_digest_id checks a 15-byte prefix plus 64 lowercase hex chars.",
    }
    _ => {
        prompt: "corrupt_decode flips the last module and decodes the copy. What error comes back?",
        opt1: "It decodes silently with no error",
        opt2: "InvalidMatrixSize",
        opt3: "DataTooLong",
        opt4: "ReedSolomonError",
        correct: 4,
        hint_text: "Qr.decode_matrix detects the flipped module via Reed-Solomon checking; InvalidMatrixSize is the empty matrix.",
    }
}

game_hud : GameState -> Str
game_hud = |g| {
    danger = if !g.over and g.lives == 1 { " DANGER: last life!" } else { "" }
    "CHALLENGE goal=answer at least 4/6 correct run=${U64.to_str(g.run)} round=${U64.to_str(g.round)}/6 score=${U64.to_str(g.score)} banked=${U64.to_str(g.banked)} lives=${U64.to_str(g.lives)} streak=${U64.to_str(g.streak)} correct=${U64.to_str(g.correct)}${danger}"
}

game_banner : GameState -> Str
game_banner = |g| {
    grade = game_grade_for(g.score, g.correct)
    if g.won {
        "CHALLENGE WIN grade=${grade} correct=${U64.to_str(g.correct)}/6 score=${U64.to_str(g.score)} banked=${U64.to_str(g.banked)}"
    } else {
        "CHALLENGE LOSE correct=${U64.to_str(g.correct)}/6 score=${U64.to_str(g.score)} banked=${U64.to_str(g.banked)} - the matrix keeps its secrets"
    }
}

game_lines : GameState -> List(Str)
game_lines = |g| {
    if g.over {
        [
            game_hud(g),
            game_banner(g),
            "GAME OVER - 'next' banks the score into a harder run, 'challenge' starts fresh, 'quit' or 'challenge off' returns to the viewer.",
            "[Next] [Challenge] [Help]",
        ]
    } else {
        q = game_question(g.round)
        danger = if g.lives == 1 {
            ["DANGER: last life - one more wrong answer ends the run!"]
        } else {
            []
        }
        List.concat(
            List.concat([game_hud(g)], danger),
            [
                "Q${U64.to_str(g.round)}: ${q.prompt}",
                "1) ${game_option_at(q, g.run, 1)}",
                "2) ${game_option_at(q, g.run, 2)}",
                "3) ${game_option_at(q, g.run, 3)}",
                "4) ${game_option_at(q, g.run, 4)}",
                "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]",
            ],
        )
    }
}

# HUD, question, choices and button row shared by last_msg, the
# semantic view and the stdio view; idle only advertises the game.
game_view_lines : Model -> List(Str)
game_view_lines = |model| {
    if model.game == "" {
        ["[Challenge] type 'challenge' to play the QR and D1 quiz"]
    } else {
        game_lines(game_decode(model.game))
    }
}

game_msg : GameState, Str -> Str
game_msg = |g, prefix| Str.join_with(List.concat([prefix], game_lines(g)), " | ")

game_with : Model, GameState, Str -> Model
game_with = |model, g, prefix| {
    payload: model.payload,
    is_d1: model.is_d1,
    format: model.format,
    qr_version: model.qr_version,
    qr_size: model.qr_size,
    qr_ec: model.qr_ec,
    qr_mode: model.qr_mode,
    qr_text: model.qr_text,
    qr_svg: model.qr_svg,
    qr_halfblock: model.qr_halfblock,
    qr_ascii: model.qr_ascii,
    qr_modules: model.qr_modules,
    d1_valid: model.d1_valid,
    d1_portable: model.d1_portable,
    d1_error: model.d1_error,
    last_decoded: model.last_decoded,
    last_canonical_uri: model.last_canonical_uri,
    last_error: model.last_error,
    resolve_status: model.resolve_status,
    resolve_uri: model.resolve_uri,
    steps: model.steps + 1,
    game: game_encode(g),
    last_msg: game_msg(g, prefix),
}

game_exit : Model, Str -> Model
game_exit = |model, how| {
    banked = game_decode(model.game).banked
    {
        payload: model.payload,
        is_d1: model.is_d1,
        format: model.format,
        qr_version: model.qr_version,
        qr_size: model.qr_size,
        qr_ec: model.qr_ec,
        qr_mode: model.qr_mode,
        qr_text: model.qr_text,
        qr_svg: model.qr_svg,
        qr_halfblock: model.qr_halfblock,
        qr_ascii: model.qr_ascii,
        qr_modules: model.qr_modules,
        d1_valid: model.d1_valid,
        d1_portable: model.d1_portable,
        d1_error: model.d1_error,
        last_decoded: model.last_decoded,
        last_canonical_uri: model.last_canonical_uri,
        last_error: model.last_error,
        resolve_status: model.resolve_status,
        resolve_uri: model.resolve_uri,
        steps: model.steps + 1,
        game: "",
        last_msg: "CHALLENGE OFF (${how}) back to viewer banked=${U64.to_str(banked)} [Challenge]",
    }
}

cmd_challenge : Model, Str -> Model
cmd_challenge = |model, rest| {
    sub = lowercase_ascii(trim_str(Line.sanitize(rest)))
    if sub == "off" {
        if model.game != "" {
            game_exit(model, "challenge off")
        } else {
            with_msg(model, "CHALLENGE already off - type 'challenge' to start [Challenge]")
        }
    } else if sub == "" or sub == "on" or sub == "start" {
        if model.game != "" and !game_decode(model.game).over {
            game_with(model, game_decode(model.game), "CHALLENGE already active - answer 1-4, hint, next (skip, -1 life), quit to exit")
        } else if model.game != "" {
            old = game_decode(model.game)
            game_with(model, game_fresh(old.banked + old.score, 1), "CHALLENGE START run=1 lives=3 goal=4/6 correct - answer 1-4 or 'answer <n>', hint costs 25 pts, next skips (-1 life)")
        } else {
            game_with(model, game_fresh(0, 1), "CHALLENGE START run=1 lives=3 goal=4/6 correct - answer 1-4 or 'answer <n>', hint costs 25 pts, next skips (-1 life)")
        }
    } else {
        with_msg(model, "ERR challenge usage: 'challenge' to start, 'challenge off' to exit")
    }
}

cmd_game_quit : Model -> Model
cmd_game_quit = |model| game_exit(model, "quit")

cmd_game_help : Model -> Model
cmd_game_help = |model| {
    game_with(model, game_decode(model.game), "HELP challenge: answer 1-4 (or bare 1-4), hint (-25 pts, once per round), next (skip round, -1 life; after game over: harder run), challenge off / quit exits to viewer")
}

cmd_game_answer : Model, U64 -> Model
cmd_game_answer = |model, n| {
    g = game_decode(model.game)
    if g.over {
        game_with(model, g, "CHALLENGE game over - 'next' for a harder run, 'challenge' to restart, 'quit' to exit")
    } else if n < 1 or n > 4 {
        game_with(model, g, "ERR answer must be 1-4")
    } else {
        q = game_question(g.round)
        if n == game_correct_pos(q, g.run) {
            gained = 100 * g.run + 25 * g.streak
            game_advance(
                model,
                {
                    run: g.run,
                    round: g.round,
                    score: g.score + gained,
                    banked: g.banked,
                    lives: g.lives,
                    streak: g.streak + 1,
                    correct: g.correct + 1,
                    hint_used: g.hint_used,
                    over: Bool.False,
                    won: Bool.False,
                },
                "CORRECT +${U64.to_str(gained)} pts",
            )
        } else {
            game_advance(
                model,
                {
                    run: g.run,
                    round: g.round,
                    score: g.score,
                    banked: g.banked,
                    lives: if g.lives == 0 { 0 } else { g.lives - 1 },
                    streak: 0,
                    correct: g.correct,
                    hint_used: g.hint_used,
                    over: Bool.False,
                    won: Bool.False,
                },
                "WRONG correct was ${U64.to_str(game_correct_pos(q, g.run))}",
            )
        }
    }
}

cmd_game_hint : Model -> Model
cmd_game_hint = |model| {
    g = game_decode(model.game)
    q = game_question(g.round)
    if g.over {
        game_with(model, g, "CHALLENGE game over - 'next' for a harder run, 'challenge' to restart, 'quit' to exit")
    } else if g.hint_used {
        game_with(model, g, "HINT (already paid this round) ${q.hint_text}")
    } else {
        new_score = if g.score > 25 { g.score - 25 } else { 0 }
        game_with(
            model,
            {
                run: g.run,
                round: g.round,
                score: new_score,
                banked: g.banked,
                lives: g.lives,
                streak: g.streak,
                correct: g.correct,
                hint_used: Bool.True,
                over: Bool.False,
                won: Bool.False,
            },
            "HINT -25 pts score=${U64.to_str(new_score)}: ${q.hint_text}",
        )
    }
}

cmd_game_next : Model -> Model
cmd_game_next = |model| {
    g = game_decode(model.game)
    if g.over {
        next_run = g.run + 1
        game_with(
            model,
            game_fresh(g.banked + g.score, next_run),
            "CHALLENGE NEXT run=${U64.to_str(next_run)} banked=${U64.to_str(g.banked + g.score)} lives=${U64.to_str(game_lives_for_run(next_run))} choices rotated - harder run, goal=4/6 correct",
        )
    } else {
        game_advance(
            model,
            {
                run: g.run,
                round: g.round,
                score: g.score,
                banked: g.banked,
                lives: if g.lives == 0 { 0 } else { g.lives - 1 },
                streak: 0,
                correct: g.correct,
                hint_used: g.hint_used,
                over: Bool.False,
                won: Bool.False,
            },
            "SKIPPED round ${U64.to_str(g.round)} (-1 life)",
        )
    }
}

# Advance after an answer/skip: death loses at once; ending round 6
# with lives left wins iff at least 4/6 were correct.
game_advance : Model, GameState, Str -> Model
game_advance = |model, g, prefix| {
    if g.lives == 0 {
        game_with(
            model,
            {
                run: g.run,
                round: g.round,
                score: g.score,
                banked: g.banked,
                lives: 0,
                streak: g.streak,
                correct: g.correct,
                hint_used: g.hint_used,
                over: Bool.True,
                won: Bool.False,
            },
            "${prefix} lives=0 GAME OVER",
        )
    } else if g.round >= 6 {
        game_with(
            model,
            {
                run: g.run,
                round: g.round,
                score: g.score,
                banked: g.banked,
                lives: g.lives,
                streak: g.streak,
                correct: g.correct,
                hint_used: g.hint_used,
                over: Bool.True,
                won: g.correct >= 4,
            },
            "${prefix} GAME OVER",
        )
    } else {
        game_with(
            model,
            {
                run: g.run,
                round: g.round + 1,
                score: g.score,
                banked: g.banked,
                lives: g.lives,
                streak: g.streak,
                correct: g.correct,
                hint_used: Bool.False,
                over: Bool.False,
                won: Bool.False,
            },
            prefix,
        )
    }
}

# --- Views (Semantic JSON v1 & Escape-Free Stdio) ---

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    preview = active_render_output(model)
    game_nodes = List.map(game_view_lines(model), |ln| Ui.text(ln))
    game_actions = if model.game == "" {
        [Ui.action("challenge", "challenge", "Challenge")]
    } else if game_is_over(model.game) {
        [
            Ui.action("next", "next", "Next"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("challenge_help", "help", "Help"),
        ]
    } else {
        [
            Ui.action("answer_1", "answer 1", "Answer 1"),
            Ui.action("answer_2", "answer 2", "Answer 2"),
            Ui.action("answer_3", "answer 3", "Answer 3"),
            Ui.action("answer_4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("challenge_help", "help", "Help"),
        ]
    }
    doc = Ui.doc(
        "QR Code & D1 URI",
        Ui.document([
            Ui.page("QR Code & D1 URI", List.concat([
                Ui.heading(1, "ISO/IEC 18004 QR & D1 Portable URI"),
                Ui.status_bar_text(
                    "QR",
                    "v${U64.to_str(model.qr_version)}-${model.qr_ec} ${U64.to_str(model.qr_size)}x${U64.to_str(model.qr_size)} mode=${model.qr_mode} fmt=${model.format} resolve=${model.resolve_status}",
                ),
                Ui.panel("Payload & Validation", [
                    Ui.text("payload=${model.payload}"),
                    Ui.text("qr_text=${model.qr_text}"),
                    Ui.text("d1_valid=${bool_to_str(model.d1_valid)} portable=${bool_to_str(model.d1_portable)} d1_error=${model.d1_error}"),
                    Ui.text("decoded=${model.last_decoded} canonical=${model.last_canonical_uri} error=${model.last_error}"),
                ]),
                Ui.panel("QR Output (${model.format})", [
                    Ui.text(preview),
                ]),
                Ui.note(model.last_msg),
                Ui.text(help_text),
            ], game_nodes)),
        ]),
        List.concat([
            Ui.action("fmt_halfblock", "format halfblock", "Halfblock"),
            Ui.action("fmt_ascii", "format ascii", "ASCII"),
            Ui.action("fmt_svg", "format svg", "SVG"),
            Ui.action("decode_rt", "decode_roundtrip", "Decode Roundtrip"),
            Ui.action("corrupt_dec", "corrupt_decode", "Corrupt Decode"),
            Ui.action("reset", "reset", "Reset QR"),
            Ui.action("help", "help", "Show Help"),
        ], game_actions),
    )
    Ui.render_json(doc)
}

active_render_output : Model -> Str
active_render_output = |model| match model.format {
    "svg" => model.qr_svg
    "ascii" => model.qr_ascii
    _ => model.qr_halfblock
}

stdio_view : Model -> Str
stdio_view = |model| {
    header = [
        "QR v${U64.to_str(model.qr_version)}-${model.qr_ec} ${U64.to_str(model.qr_size)}x${U64.to_str(model.qr_size)} mode=${model.qr_mode} format=${model.format}",
        "PAYLOAD: ${model.payload}",
        "STATUS: ${model.last_msg}",
    ]
    extra = if model.last_error != "" {
        ["ERROR: ${model.last_error}"]
    } else if model.last_decoded != "" {
        ["DECODED: ${model.last_decoded}"]
    } else {
        []
    }
    body_lines = if model.format == "svg" {
        [model.qr_svg]
    } else {
        raw_out = active_render_output(model)
        List.map(Line.split_newlines_bytes(Str.to_utf8(raw_out)), RocText.text_of)
    }
    Line.format_lines(List.concat(List.concat(List.concat(header, extra), game_view_lines(model)), body_lines))
}

records : Model -> Str
records = |model| {
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("qr") },
            { key: "purity", value: RocJson.String("pure") },
            { key: "payload", value: RocJson.String(model.payload) },
            { key: "is_d1", value: RocJson.Bool(model.is_d1) },
            { key: "format", value: RocJson.String(model.format) },
            { key: "version", value: RocJson.Number(U64.to_str(model.qr_version)) },
            { key: "size", value: RocJson.Number(U64.to_str(model.qr_size)) },
            { key: "ec_level", value: RocJson.String(model.qr_ec) },
            { key: "mode", value: RocJson.String(model.qr_mode) },
            { key: "qr_text", value: RocJson.String(model.qr_text) },
            { key: "d1_valid", value: RocJson.Bool(model.d1_valid) },
            { key: "d1_portable", value: RocJson.Bool(model.d1_portable) },
            { key: "d1_error", value: RocJson.String(model.d1_error) },
            { key: "decoded", value: RocJson.String(model.last_decoded) },
            { key: "canonical_uri", value: RocJson.String(model.last_canonical_uri) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "resolve_status", value: RocJson.String(model.resolve_status) },
            { key: "resolve_uri", value: RocJson.String(model.resolve_uri) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "game", value: RocJson.String(model.game) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "app", value: RocJson.String("qr") },
            { key: "payload", value: RocJson.String(model.payload) },
            { key: "is_d1", value: RocJson.Bool(model.is_d1) },
            { key: "format", value: RocJson.String(model.format) },
            { key: "d1_valid", value: RocJson.Bool(model.d1_valid) },
            { key: "d1_portable", value: RocJson.Bool(model.d1_portable) },
            { key: "d1_error", value: RocJson.String(model.d1_error) },
            { key: "last_decoded", value: RocJson.String(model.last_decoded) },
            { key: "last_canonical_uri", value: RocJson.String(model.last_canonical_uri) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "resolve_status", value: RocJson.String(model.resolve_status) },
            { key: "resolve_uri", value: RocJson.String(model.resolve_uri) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "game", value: RocJson.String(model.game) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            app_tag = RocJson.get_string_or(obj, "app", "")
            payload = RocJson.get_string_or(obj, "payload", "")
            if app_tag != "qr" or payload == "" {
                init(0)
            } else {
                is_d1 = RocJson.get_bool_or(obj, "is_d1", Bool.False)
                fmt = RocJson.get_string_or(obj, "format", "halfblock")
                norm_fmt = if fmt == "svg" or fmt == "ascii" or fmt == "halfblock" { fmt } else { "halfblock" }
                rebuilt = apply_encode_payload(empty_model, payload, is_d1)
                if rebuilt.qr_size == 0 {
                    init(0)
                } else {
                    {
                        payload: rebuilt.payload,
                        is_d1: rebuilt.is_d1,
                        format: norm_fmt,
                        qr_version: rebuilt.qr_version,
                        qr_size: rebuilt.qr_size,
                        qr_ec: rebuilt.qr_ec,
                        qr_mode: rebuilt.qr_mode,
                        qr_text: rebuilt.qr_text,
                        qr_svg: rebuilt.qr_svg,
                        qr_halfblock: rebuilt.qr_halfblock,
                        qr_ascii: rebuilt.qr_ascii,
                        qr_modules: rebuilt.qr_modules,
                        d1_valid: RocJson.get_bool_or(obj, "d1_valid", Bool.False),
                        d1_portable: RocJson.get_bool_or(obj, "d1_portable", Bool.False),
                        d1_error: RocJson.get_string_or(obj, "d1_error", ""),
                        last_decoded: RocJson.get_string_or(obj, "last_decoded", ""),
                        last_canonical_uri: RocJson.get_string_or(obj, "last_canonical_uri", ""),
                        last_error: RocJson.get_string_or(obj, "last_error", ""),
                        resolve_status: RocJson.get_string_or(obj, "resolve_status", "idle"),
                        resolve_uri: RocJson.get_string_or(obj, "resolve_uri", ""),
                        steps: RocJson.get_digits_u64_or(obj, "steps", 19, 0),
                        game: restore_game(RocJson.get_string_or(obj, "game", "")),
                        last_msg: RocJson.get_string_or(obj, "last_msg", "READY"),
                    }
                }
            }
        }
    }
}

# --- Wasm32-Safe Byte & JSON Helpers ---

split_command_and_rest : Str -> { cmd : Str, rest : Str }
split_command_and_rest = |raw| {
    bytes = trim_ascii_bytes(Str.to_utf8(raw))
    len = List.len(bytes)
    if len == 0 {
        { cmd: "", rest: "" }
    } else {
        sp = find_space_or_tab(bytes, 0, len)
        cmd_raw = List.sublist(bytes, { start: 0, len: sp })
        cmd_clean = if List.len(cmd_raw) > 0 and RocText.byte_at(cmd_raw, 0) == 47 {
            List.sublist(cmd_raw, { start: 1, len: List.len(cmd_raw) - 1 })
        } else {
            cmd_raw
        }
        rest_start = skip_space_or_tab(bytes, sp, len)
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

find_space_or_tab : List(U8), U64, U64 -> U64
find_space_or_tab = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 { idx } else { find_space_or_tab(bytes, idx + 1, len) }
    }
}

skip_space_or_tab : List(U8), U64, U64 -> U64
skip_space_or_tab = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 32 or b == 9 { skip_space_or_tab(bytes, idx + 1, len) } else { idx }
    }
}

split_spaces : List(U8) -> List(List(U8))
split_spaces = |bytes| split_spaces_loop(bytes, 0, List.len(bytes), [])

split_spaces_loop : List(U8), U64, U64, List(List(U8)) -> List(List(U8))
split_spaces_loop = |bytes, idx, len, acc| {
    s = skip_space_or_tab(bytes, idx, len)
    if s >= len {
        acc
    } else {
        e = find_space_or_tab(bytes, s, len)
        tok = List.sublist(bytes, { start: s, len: e - s })
        split_spaces_loop(bytes, e, len, List.append(acc, tok))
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

find_byte_from : List(U8), U8, U64, U64 -> U64
find_byte_from = |bytes, needle, idx, len| {
    if idx >= len {
        len
    } else if RocText.byte_at(bytes, idx) == needle {
        idx
    } else {
        find_byte_from(bytes, needle, idx + 1, len)
    }
}

find_query_or_frag : List(U8), U64, U64 -> U64
find_query_or_frag = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = RocText.byte_at(bytes, idx)
        if b == 63 or b == 35 { idx } else { find_query_or_frag(bytes, idx + 1, len) }
    }
}

bytes_starts_with : List(U8), List(U8) -> Bool
bytes_starts_with = |hay, prefix| {
    plen = List.len(prefix)
    if List.len(hay) < plen { Bool.False } else { bytes_match_at(hay, prefix, 0, plen) }
}

bytes_match_at : List(U8), List(U8), U64, U64 -> Bool
bytes_match_at = |hay, prefix, idx, plen| {
    if idx >= plen {
        Bool.True
    } else if RocText.byte_at(hay, idx) == RocText.byte_at(prefix, idx) {
        bytes_match_at(hay, prefix, idx + 1, plen)
    } else {
        Bool.False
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
        if b == 32 or b == 9 or b == 10 or b == 13 {
            trim_start_idx(bytes, idx + 1, len)
        } else {
            idx
        }
    }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end| {
    if end == 0 {
        0
    } else {
        b = RocText.byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            trim_end_idx(bytes, end - 1)
        } else {
            end
        }
    }
}

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(RocText.lowercase_bytes(Str.to_utf8(s)))

uppercase_bytes : List(U8) -> List(U8)
uppercase_bytes = |bytes| List.map(bytes, |b| if b >= 97 and b <= 122 { b - 32 } else { b })

is_true_word : Str -> Bool
is_true_word = |s| s == "true" or s == "1" or s == "yes"

bool_to_str : Bool -> Str
bool_to_str = |b| if b { "true" } else { "false" }

# --- Inline expect tests ---

# 1. Default init & 101-char D1 obj URI -> QR v5-M Alphanumeric, crispEdges SVG, halfblock/ASCII zero ESC
expect {
    m0 = init(0)
    svg_ok = Str.contains(m0.qr_svg, "shape-rendering=\"crispEdges\"")
    hb_ok = Str.contains(m0.qr_halfblock, "\u(2588)") and !Line.has_escape(m0.qr_halfblock)
    asc_ok = Str.contains(m0.qr_ascii, "##") and !Line.has_escape(m0.qr_ascii)
    stdio_ok = !Line.has_escape(stdio_view(m0))
    m0.qr_version == 5
    and m0.qr_size == 37
    and m0.qr_ec == "M"
    and m0.qr_mode == "Alphanumeric"
    and List.len(Str.to_utf8(m0.qr_text)) == 101
    and svg_ok
    and hb_ok
    and asc_ok
    and stdio_ok
    and Str.contains(view(m0), "\"kind\":\"semantic\"")
    and wants(m0) == "{}"
}

# 2. 185-char pinned D1 head URI -> QR v8-M Alphanumeric & decode roundtrip
expect {
    h1 = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
    h2 = "f0e1d2c3b4a5968778695a4b3c2d1e0f00112233445566778899aabbccddeeff"
    head_uri = "id://any/graph/v2/head/raw-blake3-256.${h1}/at/raw-blake3-256.${h2}"
    m1 = update(init(0), 1, "encode_d1 ${head_uri}")
    m2 = update(m1, 1, "decode_roundtrip")
    m1.qr_version == 8
    and m1.qr_size == 49
    and m1.qr_ec == "M"
    and m1.qr_mode == "Alphanumeric"
    and List.len(Str.to_utf8(m1.qr_text)) == 185
    and m2.last_canonical_uri == head_uri
    and m2.last_error == ""
}

# 3. Corruption detection via ReedSolomonError
expect {
    m1 = update(init(0), 1, "encode hello-qr-integrity")
    m2 = update(m1, 1, "decode_roundtrip")
    m3 = update(m2, 1, "corrupt_decode")
    m2.last_decoded == "hello-qr-integrity"
    and m3.last_error == "ReedSolomonError"
    and Str.contains(m3.last_msg, "ReedSolomonError")
}

# 4. ALL exact D1 rejection codes + capacity overflow
expect {
    obj = default_d1_obj_uri
    m0 = init(0)
    r_scheme = update(m0, 1, "validate_d1 ID://ANY/GRAPH/V2/OBJ/RAW-BLAKE3-256.000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F")
    r_hint = update(m0, 1, "validate_d1 id://ANY/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    r_cap = update(m0, 1, "validate_d1 ${obj}?cap=secret-token")
    r_dec = update(m0, 1, "validate_d1 ${obj}/bytes/05-9")
    r_pct = update(m0, 1, "validate_d1 ${obj}#bad%2fescape")
    r_utf8 = update(m0, 1, "validate_d1 ${obj}#%FF")
    via9 = "via=n0&via=n1&via=n2&via=n3&via=n4&via=n5&via=n6&via=n7&via=n8"
    r_via = update(m0, 1, "validate_d1 ${obj}?${via9}")
    r_alice = update(m0, 1, "encode_d1 id://alice/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    r_lan = update(m0, 1, "encode_d1 id://home.lan/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
    too_big = Str.join_with(List.repeat("A", 400), "")
    r_len = update(m0, 1, "encode ${too_big}")

    r_scheme.d1_error == "invalid_scheme_or_missing_authority"
    and r_hint.d1_error == "invalid_resolver_hint"
    and r_cap.d1_error == "undeclared_query_parameter"
    and r_dec.d1_error == "noncanonical_decimal"
    and r_pct.d1_error == "invalid_percent_escape"
    and r_utf8.d1_error == "noncanonical_spelling"
    and r_via.d1_error == "too_many_via_hints"
    and r_alice.last_error == "qr_form_requires_portable_identity"
    and r_lan.last_error == "qr_form_requires_portable_identity"
    and r_len.last_error == "too_long_for_carrier"
}

# 5. Resolution collapse: unauthorized & lapsed collapse identically to `unavailable`
expect {
    m0 = init(0)
    unauth = update(m0, 1, "resolve ${default_d1_obj_uri} false false")
    lapsed = update(m0, 1, "resolve ${default_d1_obj_uri} true true")
    ok_res = update(m0, 1, "resolve ${default_d1_obj_uri} true false")
    unauth.resolve_status == "unavailable"
    and lapsed.resolve_status == "unavailable"
    and records(unauth) == records(lapsed)
    and view(unauth) == view(lapsed)
    and ok_res.resolve_status == "available"
}

# 6. Format switching (svg / halfblock / ascii) with zero ESC in stdio_view
expect {
    m0 = init(0)
    m_svg = update(m0, 1, "format svg")
    m_asc = update(m_svg, 1, "format ascii")
    m_hb = update(m_asc, 1, "format halfblock")
    Str.contains(stdio_view(m_svg), "shape-rendering=\"crispEdges\"")
    and Str.contains(stdio_view(m_asc), "##")
    and Str.contains(stdio_view(m_hb), "\u(2588)")
    and !Line.has_escape(stdio_view(m_svg))
    and !Line.has_escape(stdio_view(m_asc))
    and !Line.has_escape(stdio_view(m_hb))
}

# 7. Snapshot/restore exact round-trip and total malformed restore
expect {
    m1 = update(update(init(0), 1, "format ascii"), 1, "decode_roundtrip")
    rt = restore(snapshot(m1))
    bad = restore("<<<not-json>>>")
    snapshot(rt) == snapshot(m1)
    and records(rt) == records(m1)
    and view(rt) == view(m1)
    and bad.qr_version == 5
    and bad.format == "halfblock"
}

# 8. The starter catalogue promises QR generation depends only on its input.
expect {
    left = update(update(update(init(0), 1, "encode old-left"), 1, "format ascii"), 1, "encode same-qr-input")
    right = update(update(update(init(42), 9, "encode old-right"), 9, "format svg"), 9, "encode same-qr-input")
    left_decoded = update(left, 1, "decode_roundtrip")
    right_decoded = update(right, 9, "decode_roundtrip")
    List.len(left.qr_modules) > 0
    and left.qr_modules == right.qr_modules
    and left.qr_svg == right.qr_svg
    and left.qr_halfblock == right.qr_halfblock
    and left.qr_ascii == right.qr_ascii
    and left.format == "ascii"
    and right.format == "svg"
    and left_decoded.last_error == ""
    and right_decoded.last_error == ""
    and left_decoded.last_decoded == "same-qr-input"
    and right_decoded.last_decoded == "same-qr-input"
}

# 9. UX conformance oracle: help/usage preserve state without leaking across mutations; reset/clear restore init(0); semantic view exposes help and reset.
expect {
    m_mod = update(update(init(0), 1, "encode custom-payload"), 1, "format ascii")
    m_help = update(m_mod, 1, "help")
    m_usage = update(m_mod, 1, "usage")
    m_after = update(m_help, 1, "format svg")
    m_reset = update(m_mod, 1, "reset")
    m_clear = update(m_mod, 1, "clear")
    m_help.last_msg == help_text
    and m_usage.last_msg == help_text
    and m_help.payload == "custom-payload"
    and m_help.format == "ascii"
    and !Str.contains(m_after.last_msg, "Commands:")
    and m_reset.payload == default_d1_obj_uri
    and m_reset.format == "halfblock"
    and m_reset.last_error == ""
    and m_reset.last_decoded == ""
    and m_clear.payload == default_d1_obj_uri
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}

# 10. Challenge WIN path: answers 1,2,3,2,1,4, streak scoring, grade S,
# HUD/button row in last_msg/view actions/stdio, next banks a harder run
# with fewer lives and rotated choices (run 2 Q1 correct moves to 4).
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "answer 1")
    c6 = update(update(update(update(c1, 1, "2"), 1, "3"), 1, "answer 2"), 1, "1")
    win = update(c6, 1, "4")
    harder = update(win, 1, "next")
    harder_q1 = update(harder, 1, "4")
    Str.contains(c0.last_msg, "CHALLENGE START")
    and Str.contains(c0.last_msg, "CHALLENGE goal=answer at least 4/6 correct")
    and Str.contains(c0.last_msg, "[Answer 1] [Answer 2] [Answer 3] [Answer 4] [Hint] [Next] [Help]")
    and Str.contains(view(c0), "\"id\":\"answer_1\"")
    and Str.contains(view(c0), "[Answer 1]")
    and Str.contains(stdio_view(c0), "[Answer 1]")
    and Str.contains(win.last_msg, "CHALLENGE WIN grade=S correct=6/6 score=975")
    and win.game == "1,6,975,0,3,6,6,0,1,1"
    and Str.contains(records(win), "\"game\":\"1,6,975,0,3,6,6,0,1,1\"")
    and Str.contains(view(win), "[Next] [Challenge] [Help]")
    and Str.contains(harder.last_msg, "CHALLENGE NEXT run=2 banked=975 lives=2")
    and harder.game == "2,1,0,975,2,0,0,0,0,0"
    and Str.contains(harder_q1.last_msg, "CORRECT +200 pts")
}

# 11. Challenge LOSE path: hint costs 25 once per round, wrong answers
# spend lives with DANGER on the last life, third wrong loses at once.
expect {
    c0 = update(init(0), 1, "challenge")
    c1 = update(c0, 1, "1")
    h1 = update(c1, 1, "hint")
    h2 = update(h1, 1, "hint")
    w1 = update(h2, 1, "1")
    w2 = update(w1, 1, "1")
    lose = update(w2, 1, "1")
    Str.contains(h1.last_msg, "HINT -25 pts score=75")
    and Str.contains(h2.last_msg, "HINT (already paid this round)")
    and h2.game == "1,2,75,0,3,1,1,1,0,0"
    and Str.contains(w2.last_msg, "DANGER")
    and Str.contains(stdio_view(w2), "DANGER")
    and Str.contains(lose.last_msg, "CHALLENGE LOSE correct=1/6 score=75")
    and lose.game == "1,4,75,0,0,0,1,0,1,0"
    and Str.contains(view(lose), "CHALLENGE LOSE")
}

# 12. Snapshot round-trip mid-challenge, legacy snapshot restores with
# game defaulting to empty, idle commands keep legacy replies, and
# quit/challenge off while playing exit back to the viewer.
expect {
    idle = init(0)
    c1 = update(update(idle, 1, "challenge"), 1, "1")
    rt = restore(snapshot(c1))
    legacy = restore("{\"v\":1,\"app\":\"qr\",\"payload\":\"id://any/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f\",\"is_d1\":true,\"format\":\"halfblock\",\"steps\":0,\"last_msg\":\"READY\"}")
    off = update(c1, 1, "challenge off")
    qt = update(c1, 1, "quit")
    snapshot(rt) == snapshot(c1)
    and records(rt) == records(c1)
    and view(rt) == view(c1)
    and rt.game == c1.game
    and Str.contains(snapshot(c1), "\"game\":\"1,2,100,0,3,1,1,0,0,0\"")
    and legacy.game == ""
    and legacy.qr_version == 5
    and Str.contains(snapshot(legacy), "\"game\":\"\"")
    and idle.game == ""
    and Str.contains(view(idle), "[Challenge]")
    and Str.contains(view(idle), "\"id\":\"challenge\"")
    and Str.contains(stdio_view(idle), "[Challenge]")
    and update(idle, 1, "answer 1").last_msg == "OK ev=answer"
    and update(idle, 1, "1").last_msg == "OK ev=1"
    and update(idle, 1, "hint").last_msg == "OK ev=hint"
    and update(idle, 1, "next").last_msg == "OK ev=next"
    and update(idle, 1, "help").last_msg == help_text
    and update(idle, 1, "quit").last_msg == "BYE"
    and off.game == ""
    and Str.contains(off.last_msg, "CHALLENGE OFF")
    and qt.game == ""
    and Str.contains(qt.last_msg, "CHALLENGE OFF")
    and Str.contains(update(c1, 1, "help").last_msg, "HELP challenge")
    and update(c1, 1, "format ascii").game == c1.game
}
