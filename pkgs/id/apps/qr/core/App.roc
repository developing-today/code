import lib.Ui
import lib.Line
import lib.RocJson
import qr.Qr
import lib.RocText

## Pure ISO/IEC 18004 QR Code & Canonical D1 URI App.
##
## - Encodes arbitrary payloads (`Qr.encode`) and portable D1 URIs (`Qr.encode_d1_uri`)
##   with genuine GF(256) Reed-Solomon error correction and optimal mask selection.
## - Renders crispEdges SVG (`Qr.to_svg`), escape-free Unicode halfblock (`Qr.to_halfblock`),
##   and plain ASCII (`Qr.to_ascii`).
## - Decodes QR matrices (`Qr.decode_matrix`) and detects corruption (`ReedSolomonError`).
## - Validates canonical D1 URIs with exact D1 rejection codes and indistinguishable
##   `unavailable` resolution collapse.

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
    last_msg: "READY",
}

wants : Model -> Str
wants = |_model| "{}"

help_text : Str
help_text = "Commands: encode <text> | encode_d1 <uri> | validate_d1 <uri> | format svg|halfblock|ascii | decode_roundtrip | corrupt_decode | resolve <uri> <auth> <lapsed> | reset | clear | help | quit"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    split = split_command_and_rest(raw_ev)
    if split.cmd == "" {
        model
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
        last_msg: model.last_msg,
    }
}

compute_d1_carrier_text = |uri, mode| {
    bytes = Str.to_utf8(uri)
    cut = find_query_or_frag(bytes, 0, List.len(bytes))
    stripped = List.sublist(bytes, { start: 0, len: cut })
    match mode {
        Alphanumeric => RocText.text_of(uppercase_bytes(stripped))
        _ => RocText.text_of(lowercase_bytes(stripped))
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
        first = byte_at(bytes, 0)
        last = byte_at(bytes, len - 1)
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
        b = byte_at(bytes, idx)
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
        b = byte_at(bytes, idx)
        if b == 37 {
            if idx + 2 >= len {
                "invalid_percent_escape"
            } else {
                h1 = byte_at(bytes, idx + 1)
                h2 = byte_at(bytes, idx + 2)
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
    } else if len > 1 and byte_at(bytes, 0) == 48 {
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
        b = byte_at(bytes, idx)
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
    } else if is_lower_hex(byte_at(bytes, idx)) {
        all_lower_hex(bytes, idx + 1, len)
    } else {
        Bool.False
    }
}

# --- Views (Semantic JSON v1 & Escape-Free Stdio) ---

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| {
    preview = active_render_output(model)
    doc = Ui.doc(
        "QR Code & D1 URI",
        Ui.document([
            Ui.page("QR Code & D1 URI", [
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
            ]),
        ]),
        [
            Ui.action("fmt_halfblock", "format halfblock", "Halfblock"),
            Ui.action("fmt_ascii", "format ascii", "ASCII"),
            Ui.action("fmt_svg", "format svg", "SVG"),
            Ui.action("decode_rt", "decode_roundtrip", "Decode Roundtrip"),
            Ui.action("corrupt_dec", "corrupt_decode", "Corrupt Decode"),
            Ui.action("reset", "reset", "Reset QR"),
            Ui.action("help", "help", "Show Help"),
        ],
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
    Line.format_lines(List.concat(List.concat(header, extra), body_lines))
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
                        steps: json_u64_or(obj, "steps", 0),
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
        cmd_clean = if List.len(cmd_raw) > 0 and byte_at(cmd_raw, 0) == 47 {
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
            cmd: RocText.text_of(lowercase_bytes(cmd_clean)),
            rest: RocText.text_of(rest_bytes),
        }
    }
}

find_space_or_tab : List(U8), U64, U64 -> U64
find_space_or_tab = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
        if b == 32 or b == 9 { idx } else { find_space_or_tab(bytes, idx + 1, len) }
    }
}

skip_space_or_tab : List(U8), U64, U64 -> U64
skip_space_or_tab = |bytes, idx, len| {
    if idx >= len {
        len
    } else {
        b = byte_at(bytes, idx)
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
        b = byte_at(bytes, idx)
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
    } else if byte_at(bytes, idx) == needle {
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
        b = byte_at(bytes, idx)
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
    } else if byte_at(hay, idx) == byte_at(prefix, idx) {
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
        b = byte_at(bytes, idx)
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
        b = byte_at(bytes, end - 1)
        if b == 32 or b == 9 or b == 10 or b == 13 {
            trim_end_idx(bytes, end - 1)
        } else {
            end
        }
    }
}

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(lowercase_bytes(Str.to_utf8(s)))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

uppercase_bytes : List(U8) -> List(U8)
uppercase_bytes = |bytes| List.map(bytes, |b| if b >= 97 and b <= 122 { b - 32 } else { b })

is_true_word : Str -> Bool
is_true_word = |s| s == "true" or s == "1" or s == "yes"

bool_to_str : Bool -> Str
bool_to_str = |b| if b { "true" } else { "false" }

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| RocJson.get_digits_u64_or(obj, key, 19, fallback)

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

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
