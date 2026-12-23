## Genuine ISO/IEC 18004 QR Code Generator and Matrix Decoder (Versions 1–10).
##
## Features:
## - Error correction levels `L`, `M`, `Q`, `H` across all Versions 1–10 (`21x21`..`57x57`).
## - Encoding modes `Byte`, `Alphanumeric`, `Auto`, plus `encode_d1_uri` for D1 portable URIs.
## - True GF(256) Reed-Solomon mod `0x11D`, full ISO/IEC 18004 Table 9 multi-block
##   data + EC interleaving, finder/alignment/timing/dark-module placement,
##   15-bit BCH(15,5) format info XOR `0x5412`, 18-bit BCH(18,6) version info mod `0x1F25`
##   for versions 7–10, zig-zag placement, and all 8 masks with all 4 penalty rules.
## - Renderers: `to_svg` (exact `id-core/src/qr.rs` contract), `to_halfblock` (`▀▄█ `),
##   `to_ascii`, and `to_matrix`.
## - Matrix decoder (`decode_matrix`): BCH format decoding (Hamming distance <= 3),
##   unmasking, multi-block de-interleaving, Reed-Solomon syndrome verification on every
##   block (rejecting corrupted matrices), and Alphanumeric/Byte payload decoding.

EcLevel := [L, M, Q, H].{
    is_eq : EcLevel, EcLevel -> Bool
    is_eq = |a, b| to_str(a) == to_str(b)

    to_str : EcLevel -> Str
    to_str = |ec| match ec {
        L => "L"
        M => "M"
        Q => "Q"
        H => "H"
    }

    format_bits : EcLevel -> U32
    format_bits = |ec| match ec {
        L => 1.U32
        M => 0.U32
        Q => 3.U32
        H => 2.U32
    }

    from_format_bits : U32 -> EcLevel
    from_format_bits = |bits| match bits {
        1 => L
        0 => M
        3 => Q
        _ => H
    }
}

Mode := [Auto, Alphanumeric, Byte].{
    is_eq : Mode, Mode -> Bool
    is_eq = |a, b| to_str(a) == to_str(b)

    to_str : Mode -> Str
    to_str = |m| match m {
        Auto => "auto"
        Alphanumeric => "alphanumeric"
        Byte => "byte"
    }
}

QrError := [
    DataTooLong,
    InvalidAlphanumeric,
    NonPortableUri,
    InvalidMatrixSize,
    InvalidFormatInfo,
    ReedSolomonError,
    UnsupportedMode,
    InvalidPayload,
].{
    is_eq : QrError, QrError -> Bool
    is_eq = |a, b| Str.inspect(a) == Str.inspect(b)
}

QrMatrix : {
    version : U8,
    size : U64,
    ec : EcLevel,
    mask : U8,
    mode : Mode,
    modules : List(Bool),
}

BlockSpec : {
    ec_per_block : U64,
    g1_blocks : U64,
    g1_data : U64,
    g2_blocks : U64,
    g2_data : U64,
}

Qr := {}.{
    quiet_zone : U64
    quiet_zone = 4.U64

    max_version : U8
    max_version = 10.U8

    # =========================================================================
    # Public Encoding APIs
    # =========================================================================

    ## Encode `text` using automatic mode selection (`Alphanumeric` when non-empty
    ## and every character belongs to the 45-char QR alphanumeric set, else `Byte`)
    ## at the requested error correction level.
    encode : Str, EcLevel -> Try(QrMatrix, QrError)
    encode = |text, ec| encode_with_mode(text, ec, Auto)

    ## Encode `text` with explicit error correction level and mode (`Auto`, `Alphanumeric`, `Byte`).
    encode_with_mode : Str, EcLevel, Mode -> Try(QrMatrix, QrError)
    encode_with_mode = |text, ec, requested_mode| {
        bytes = Str.to_utf8(text)
        len = List.len(bytes)
        actual_mode = match requested_mode {
            Auto =>
                if len > 0 and all_alnum(bytes, 0, len) {
                    Alphanumeric
                } else {
                    Byte
                }
            Alphanumeric => Alphanumeric
            Byte => Byte
        }
        if actual_mode == Alphanumeric and !all_alnum(bytes, 0, len) {
            Err(InvalidAlphanumeric)
        } else {
            version = pick_version(len, actual_mode, ec)?
            build_matrix(bytes, version, ec, actual_mode)
        }
    }

    ## Encode a D1 portable URI (`id://any/graph/v2/...`) per D1 §6 carrier spec:
    ## strips optional `?via=...` query hints and `#fragment`, rejects non-portable
    ## namespaces (e.g. `id://home.lan/...`), upper-cases when alphanumeric-safe
    ## for ~1.45x denser Alphanumeric mode, or keeps lowercase Byte mode (e.g. `set/`
    ## containing `=` and `,`), at Error Correction Level `M` up to Version 10.
    encode_d1_uri : Str -> Try(QrMatrix, QrError)
    encode_d1_uri = |uri| {
        bytes = Str.to_utf8(uri)
        stripped = strip_query_and_fragment(bytes)
        lower_prefix = lowercase_ascii_bytes(List.take_first(stripped, 18))
        expected_prefix = [105.U8, 100.U8, 58.U8, 47.U8, 47.U8, 97.U8, 110.U8, 121.U8, 47.U8, 103.U8, 114.U8, 97.U8, 112.U8, 104.U8, 47.U8, 118.U8, 50.U8, 47.U8]
        if lower_prefix != expected_prefix {
            Err(NonPortableUri)
        } else {
            upper = uppercase_ascii_bytes(stripped)
            if all_alnum(upper, 0, List.len(upper)) {
                version = pick_version(List.len(upper), Alphanumeric, M)?
                build_matrix(upper, version, M, Alphanumeric)
            } else {
                lower = lowercase_ascii_bytes(stripped)
                version = pick_version(List.len(lower), Byte, M)?
                build_matrix(lower, version, M, Byte)
            }
        }
    }

    ## Access the underlying matrix record directly.
    to_matrix : QrMatrix -> QrMatrix
    to_matrix = |qr| qr

    ## Read a single module `(x, y)` (`Bool.True` = dark).
    module_at : QrMatrix, U64, U64 -> Bool
    module_at = |qr, x, y| {
        if x >= qr.size or y >= qr.size {
            Bool.False
        } else {
            List.get(qr.modules, y * qr.size + x) ?? Bool.False
        }
    }

    ## Matrix side length in modules (`17 + 4 * version`) for supported versions 1..=10, or 0 if invalid.
    version_size : U8 -> U64
    version_size = |version| {
        if version == 0 or version > max_version {
            0
        } else {
            17 + 4 * U8.to_u64(version)
        }
    }

    ## Total rendered side length including the 4-module quiet zone on each edge, or 0 if unrenderable.
    total_size_with_quiet : QrMatrix -> U64
    total_size_with_quiet = |qr| {
        if renderable_shape(qr) {
            qr.size + 2 * quiet_zone
        } else {
            0
        }
    }

    ## Count of dark (`Bool.True`) modules in the QR matrix.
    dark_module_count : QrMatrix -> U64
    dark_module_count = |qr|
        List.fold(qr.modules, 0.U64, |acc, is_dark| if is_dark { acc + 1 } else { acc })

    ## Exact maximum Byte-mode payload capacity in bytes for `(version, ec)` per ISO/IEC 18004 Table 7.
    ## Returns 0 for unsupported versions outside `1..=10`.
    max_payload_bytes : U8, EcLevel -> U64
    max_payload_bytes = |version, ec| {
        if version == 0 or version > max_version {
            0
        } else {
            spec = block_spec(version, ec)
            cap_bits = total_data_codewords(spec) * 8
            header_bits = 4 + char_count_bits(version, Byte)
            if cap_bits <= header_bits {
                0
            } else {
                (cap_bits - header_bits) / 8
            }
        }
    }

    ## Non-rendering capacity pre-check: whether `text` fits in `(version, ec, requested_mode)`.
    fits_version : Str, U8, EcLevel, Mode -> Bool
    fits_version = |text, version, ec, requested_mode| {
        if version == 0 or version > max_version {
            Bool.False
        } else {
            bytes = Str.to_utf8(text)
            len = List.len(bytes)
            actual_mode = match requested_mode {
                Auto =>
                    if len > 0 and all_alnum(bytes, 0, len) {
                        Alphanumeric
                    } else {
                        Byte
                    }
                Alphanumeric => Alphanumeric
                Byte => Byte
            }
            if actual_mode == Alphanumeric and !all_alnum(bytes, 0, len) {
                Bool.False
            } else {
                spec = block_spec(version, ec)
                cap_bits = total_data_codewords(spec) * 8
                payload_bits_needed(len, version, actual_mode) <= cap_bits
            }
        }
    }

    # =========================================================================
    # Renderers: SVG (`id-core/src/qr.rs` exact), Halfblock, ASCII
    # =========================================================================

    ## Rendering accepts the same version/side profile as the encoder.
    ## A raw record with inconsistent dimensions does not start a render.
    renderable_shape : QrMatrix -> Bool
    renderable_shape = |qr| {
        if qr.version == 0 or qr.version > max_version or qr.size != 17 + 4 * U8.to_u64(qr.version) {
            Bool.False
        } else {
            List.len(qr.modules) == qr.size * qr.size
        }
    }

    ## Render QR code as compact SVG matching `id-core/src/qr.rs` verbatim
    ## (`QUIET_ZONE = 4`, single `<path>` with `M{x} {y}h1v1h-1z` per dark module).
    ## An inconsistent matrix shape yields an empty string.
    to_svg : QrMatrix -> Str
    to_svg = |qr| if renderable_shape(qr) { render_svg(qr) } else { "" }

    render_svg : QrMatrix -> Str
    render_svg = |qr| {
        total = qr.size + 2 * quiet_zone
        total_s = U64.to_str(total)
        qz_s = U64.to_str(quiet_zone)
        path_parts = collect_svg_path(qr.modules, qr.size, 0, [])
        path = Str.join_with(path_parts, "")
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 ${total_s} ${total_s}\" width=\"${total_s}\" height=\"${total_s}\" shape-rendering=\"crispEdges\"><rect width=\"${total_s}\" height=\"${total_s}\" fill=\"#fff\"/><path transform=\"translate(${qz_s} ${qz_s})\" fill=\"#000\" d=\"${path}\"/></svg>"
    }

    collect_svg_path : List(Bool), U64, U64, List(Str) -> List(Str)
    collect_svg_path = |mods, size, idx, acc| {
        total = size * size
        if idx >= total {
            acc
        } else {
            dark = List.get(mods, idx) ?? Bool.False
            next_acc = if dark {
                x = idx % size
                y = idx / size
                List.append(acc, "M${U64.to_str(x)} ${U64.to_str(y)}h1v1h-1z")
            } else {
                acc
            }
            collect_svg_path(mods, size, idx + 1, next_acc)
        }
    }

    ## Render QR code using Unicode half-block characters (`▀`, `▄`, `█`, ` `)
    ## with a 4-module light quiet zone and zero ANSI escape sequences.
    to_halfblock : QrMatrix -> Str
    to_halfblock = |qr| if renderable_shape(qr) { to_halfblock_with_quiet(qr, quiet_zone) } else { "" }

    to_halfblock_with_quiet : QrMatrix, U64 -> Str
    to_halfblock_with_quiet = |qr, qz| {
        total = qr.size + 2 * qz
        rows = halfblock_rows(qr, qz, total, 0, [])
        Str.join_with(rows, "\n")
    }

    halfblock_rows : QrMatrix, U64, U64, U64, List(Str) -> List(Str)
    halfblock_rows = |qr, qz, total, y, acc| {
        if y >= total {
            acc
        } else {
            line = halfblock_row(qr, qz, total, y, 0, [])
            halfblock_rows(qr, qz, total, y + 2, List.append(acc, Str.join_with(line, "")))
        }
    }

    halfblock_row : QrMatrix, U64, U64, U64, U64, List(Str) -> List(Str)
    halfblock_row = |qr, qz, total, y, x, acc| {
        if x >= total {
            acc
        } else {
            top = module_with_quiet(qr, qz, x, y)
            bot = if y + 1 < total { module_with_quiet(qr, qz, x, y + 1) } else { Bool.False }
            ch = if top and bot {
                "\u(2588)"
            } else if top {
                "\u(2580)"
            } else if bot {
                "\u(2584)"
            } else {
                " "
            }
            halfblock_row(qr, qz, total, y, x + 1, List.append(acc, ch))
        }
    }

    ## Render QR code as plain ASCII (`##` dark, `  ` light) with 4-module quiet zone.
    to_ascii : QrMatrix -> Str
    to_ascii = |qr| if renderable_shape(qr) { render_ascii(qr) } else { "" }

    render_ascii : QrMatrix -> Str
    render_ascii = |qr| {
        total = qr.size + 2 * quiet_zone
        rows = ascii_rows(qr, quiet_zone, total, 0, [])
        Str.join_with(rows, "\n")
    }

    ascii_rows : QrMatrix, U64, U64, U64, List(Str) -> List(Str)
    ascii_rows = |qr, qz, total, y, acc| {
        if y >= total {
            acc
        } else {
            line = ascii_row(qr, qz, total, y, 0, [])
            ascii_rows(qr, qz, total, y + 1, List.append(acc, Str.join_with(line, "")))
        }
    }

    ascii_row : QrMatrix, U64, U64, U64, U64, List(Str) -> List(Str)
    ascii_row = |qr, qz, total, y, x, acc| {
        if x >= total {
            acc
        } else {
            cell = if module_with_quiet(qr, qz, x, y) { "##" } else { "  " }
            ascii_row(qr, qz, total, y, x + 1, List.append(acc, cell))
        }
    }

    module_with_quiet : QrMatrix, U64, U64, U64 -> Bool
    module_with_quiet = |qr, qz, x, y| {
        if x < qz or y < qz or x >= qz + qr.size or y >= qz + qr.size {
            Bool.False
        } else {
            module_at(qr, x - qz, y - qz)
        }
    }

    # =========================================================================
    # ISO/IEC 18004 Table 9 Specifications (Versions 1–10 x L/M/Q/H)
    # =========================================================================

    block_spec : U8, EcLevel -> BlockSpec
    block_spec = |version, ec| match (version, ec) {
        (1, L) => { ec_per_block: 7, g1_blocks: 1, g1_data: 19, g2_blocks: 0, g2_data: 0 }
        (1, M) => { ec_per_block: 10, g1_blocks: 1, g1_data: 16, g2_blocks: 0, g2_data: 0 }
        (1, Q) => { ec_per_block: 13, g1_blocks: 1, g1_data: 13, g2_blocks: 0, g2_data: 0 }
        (1, H) => { ec_per_block: 17, g1_blocks: 1, g1_data: 9, g2_blocks: 0, g2_data: 0 }

        (2, L) => { ec_per_block: 10, g1_blocks: 1, g1_data: 34, g2_blocks: 0, g2_data: 0 }
        (2, M) => { ec_per_block: 16, g1_blocks: 1, g1_data: 28, g2_blocks: 0, g2_data: 0 }
        (2, Q) => { ec_per_block: 22, g1_blocks: 1, g1_data: 22, g2_blocks: 0, g2_data: 0 }
        (2, H) => { ec_per_block: 28, g1_blocks: 1, g1_data: 16, g2_blocks: 0, g2_data: 0 }

        (3, L) => { ec_per_block: 15, g1_blocks: 1, g1_data: 55, g2_blocks: 0, g2_data: 0 }
        (3, M) => { ec_per_block: 26, g1_blocks: 1, g1_data: 44, g2_blocks: 0, g2_data: 0 }
        (3, Q) => { ec_per_block: 18, g1_blocks: 2, g1_data: 17, g2_blocks: 0, g2_data: 0 }
        (3, H) => { ec_per_block: 22, g1_blocks: 2, g1_data: 13, g2_blocks: 0, g2_data: 0 }

        (4, L) => { ec_per_block: 20, g1_blocks: 1, g1_data: 80, g2_blocks: 0, g2_data: 0 }
        (4, M) => { ec_per_block: 18, g1_blocks: 2, g1_data: 32, g2_blocks: 0, g2_data: 0 }
        (4, Q) => { ec_per_block: 26, g1_blocks: 2, g1_data: 24, g2_blocks: 0, g2_data: 0 }
        (4, H) => { ec_per_block: 16, g1_blocks: 4, g1_data: 9, g2_blocks: 0, g2_data: 0 }

        (5, L) => { ec_per_block: 26, g1_blocks: 1, g1_data: 108, g2_blocks: 0, g2_data: 0 }
        (5, M) => { ec_per_block: 24, g1_blocks: 2, g1_data: 43, g2_blocks: 0, g2_data: 0 }
        (5, Q) => { ec_per_block: 18, g1_blocks: 2, g1_data: 15, g2_blocks: 2, g2_data: 16 }
        (5, H) => { ec_per_block: 22, g1_blocks: 2, g1_data: 11, g2_blocks: 2, g2_data: 12 }

        (6, L) => { ec_per_block: 18, g1_blocks: 2, g1_data: 68, g2_blocks: 0, g2_data: 0 }
        (6, M) => { ec_per_block: 16, g1_blocks: 4, g1_data: 27, g2_blocks: 0, g2_data: 0 }
        (6, Q) => { ec_per_block: 24, g1_blocks: 4, g1_data: 19, g2_blocks: 0, g2_data: 0 }
        (6, H) => { ec_per_block: 28, g1_blocks: 4, g1_data: 15, g2_blocks: 0, g2_data: 0 }

        (7, L) => { ec_per_block: 20, g1_blocks: 2, g1_data: 78, g2_blocks: 0, g2_data: 0 }
        (7, M) => { ec_per_block: 18, g1_blocks: 4, g1_data: 31, g2_blocks: 0, g2_data: 0 }
        (7, Q) => { ec_per_block: 18, g1_blocks: 2, g1_data: 14, g2_blocks: 4, g2_data: 15 }
        (7, H) => { ec_per_block: 26, g1_blocks: 4, g1_data: 13, g2_blocks: 1, g2_data: 14 }

        (8, L) => { ec_per_block: 24, g1_blocks: 2, g1_data: 97, g2_blocks: 0, g2_data: 0 }
        (8, M) => { ec_per_block: 22, g1_blocks: 2, g1_data: 38, g2_blocks: 2, g2_data: 39 }
        (8, Q) => { ec_per_block: 22, g1_blocks: 4, g1_data: 18, g2_blocks: 2, g2_data: 19 }
        (8, H) => { ec_per_block: 26, g1_blocks: 4, g1_data: 14, g2_blocks: 2, g2_data: 15 }

        (9, L) => { ec_per_block: 30, g1_blocks: 2, g1_data: 116, g2_blocks: 0, g2_data: 0 }
        (9, M) => { ec_per_block: 22, g1_blocks: 3, g1_data: 36, g2_blocks: 2, g2_data: 37 }
        (9, Q) => { ec_per_block: 20, g1_blocks: 4, g1_data: 16, g2_blocks: 4, g2_data: 17 }
        (9, H) => { ec_per_block: 24, g1_blocks: 4, g1_data: 12, g2_blocks: 4, g2_data: 13 }

        (10, L) => { ec_per_block: 18, g1_blocks: 2, g1_data: 68, g2_blocks: 2, g2_data: 69 }
        (10, M) => { ec_per_block: 26, g1_blocks: 4, g1_data: 43, g2_blocks: 1, g2_data: 44 }
        (10, Q) => { ec_per_block: 24, g1_blocks: 6, g1_data: 19, g2_blocks: 2, g2_data: 20 }
        _ => { ec_per_block: 28, g1_blocks: 6, g1_data: 15, g2_blocks: 2, g2_data: 16 }
    }

    total_data_codewords : BlockSpec -> U64
    total_data_codewords = |spec| spec.g1_blocks * spec.g1_data + spec.g2_blocks * spec.g2_data

    alignment_coords : U8 -> List(U64)
    alignment_coords = |version| match version {
        1 => []
        2 => [6, 18]
        3 => [6, 22]
        4 => [6, 26]
        5 => [6, 30]
        6 => [6, 34]
        7 => [6, 22, 38]
        8 => [6, 24, 42]
        9 => [6, 26, 46]
        _ => [6, 28, 50]
    }

    char_count_bits : U8, Mode -> U64
    char_count_bits = |version, mode| match mode {
        Alphanumeric => if version <= 9 { 9 } else { 11 }
        _ => if version <= 9 { 8 } else { 16 }
    }

    payload_bits_needed : U64, U8, Mode -> U64
    payload_bits_needed = |len, version, mode| {
        cc = char_count_bits(version, mode)
        data_bits = match mode {
            Alphanumeric => (len / 2) * 11 + (len % 2) * 6
            _ => len * 8
        }
        4 + cc + data_bits
    }

    pick_version : U64, Mode, EcLevel -> Try(U8, QrError)
    pick_version = |len, mode, ec| pick_version_loop(1.U8, len, mode, ec)

    pick_version_loop : U8, U64, Mode, EcLevel -> Try(U8, QrError)
    pick_version_loop = |v, len, mode, ec| {
        if v > max_version {
            Err(DataTooLong)
        } else {
            spec = block_spec(v, ec)
            cap_bits = total_data_codewords(spec) * 8
            if payload_bits_needed(len, v, mode) <= cap_bits {
                Ok(v)
            } else {
                pick_version_loop(v + 1.U8, len, mode, ec)
            }
        }
    }

    # =========================================================================
    # Alphanumeric Table (ISO/IEC 18004 Table 5)
    # =========================================================================

    alnum_code : U8 -> Try(U64, [Invalid])
    alnum_code = |b| {
        if b >= 48 and b <= 57 {
            Ok(U8.to_u64(b - 48))
        } else if b >= 65 and b <= 90 {
            Ok(U8.to_u64(b - 55))
        } else {
            match b {
                32 => Ok(36) # ' '
                36 => Ok(37) # '$'
                37 => Ok(38) # '%'
                42 => Ok(39) # '*'
                43 => Ok(40) # '+'
                45 => Ok(41) # '-'
                46 => Ok(42) # '.'
                47 => Ok(43) # '/'
                58 => Ok(44) # ':'
                _ => Err(Invalid)
            }
        }
    }

    alnum_char : U64 -> Try(U8, [Invalid])
    alnum_char = |code| {
        if code <= 9 {
            Ok((48 + code).to_u8_wrap())
        } else if code <= 35 {
            Ok((55 + code).to_u8_wrap())
        } else {
            match code {
                36 => Ok(32.U8)
                37 => Ok(36.U8)
                38 => Ok(37.U8)
                39 => Ok(42.U8)
                40 => Ok(43.U8)
                41 => Ok(45.U8)
                42 => Ok(46.U8)
                43 => Ok(47.U8)
                44 => Ok(58.U8)
                _ => Err(Invalid)
            }
        }
    }

    all_alnum : List(U8), U64, U64 -> Bool
    all_alnum = |bytes, idx, len| {
        if idx >= len {
            Bool.True
        } else {
            match alnum_code(byte_at(bytes, idx)) {
                Ok(_) => all_alnum(bytes, idx + 1, len)
                Err(_) => Bool.False
            }
        }
    }

    # =========================================================================
    # Data Codeword Bitstream Encoding
    # =========================================================================

    encode_data_codewords : List(U8), U8, Mode, U64 -> List(U8)
    encode_data_codewords = |bytes, version, mode, cap_cw| {
        len = List.len(bytes)
        mode_ind = match mode {
            Alphanumeric => 2.U64
            _ => 4.U64
        }
        bits0 = push_bits([], mode_ind, 4)
        bits1 = push_bits(bits0, len, char_count_bits(version, mode))
        bits2 = match mode {
            Alphanumeric => encode_alnum_bits(bytes, 0, len, bits1)
            _ => encode_byte_bits(bytes, 0, len, bits1)
        }
        cap_bits = cap_cw * 8
        rem_cap = if cap_bits > List.len(bits2) { cap_bits - List.len(bits2) } else { 0 }
        term_len = if rem_cap < 4 { rem_cap } else { 4 }
        bits3 = push_bits(bits2, 0, term_len)
        pad_mod = List.len(bits3) % 8
        bits4 = if pad_mod == 0 { bits3 } else { push_bits(bits3, 0, 8 - pad_mod) }
        raw_cw = bits_to_bytes(bits4, 0, List.len(bits4), [])
        pad_codewords(raw_cw, cap_cw, Bool.True)
    }

    push_bits : List(Bool), U64, U64 -> List(Bool)
    push_bits = |acc, val, count| {
        if count == 0 {
            acc
        } else {
            shift = count - 1
            bit = U64.bitwise_and(U64.shr_zf_wrap(val, shift.to_u8_wrap()), 1) == 1
            push_bits(List.append(acc, bit), val, shift)
        }
    }

    encode_alnum_bits : List(U8), U64, U64, List(Bool) -> List(Bool)
    encode_alnum_bits = |bytes, idx, len, acc| {
        if idx >= len {
            acc
        } else if idx + 1 < len {
            c1 = match alnum_code(byte_at(bytes, idx)) {
                Ok(v) => v
                Err(_) => 0
            }
            c2 = match alnum_code(byte_at(bytes, idx + 1)) {
                Ok(v) => v
                Err(_) => 0
            }
            encode_alnum_bits(bytes, idx + 2, len, push_bits(acc, c1 * 45 + c2, 11))
        } else {
            c1 = match alnum_code(byte_at(bytes, idx)) {
                Ok(v) => v
                Err(_) => 0
            }
            push_bits(acc, c1, 6)
        }
    }

    encode_byte_bits : List(U8), U64, U64, List(Bool) -> List(Bool)
    encode_byte_bits = |bytes, idx, len, acc| {
        if idx >= len {
            acc
        } else {
            b = U8.to_u64(byte_at(bytes, idx))
            encode_byte_bits(bytes, idx + 1, len, push_bits(acc, b, 8))
        }
    }

    bits_to_bytes : List(Bool), U64, U64, List(U8) -> List(U8)
    bits_to_bytes = |bits, idx, len, acc| {
        if idx + 8 > len {
            acc
        } else {
            b = read_byte_from_bits(bits, idx, 0, 0.U8)
            bits_to_bytes(bits, idx + 8, len, List.append(acc, b))
        }
    }

    read_byte_from_bits : List(Bool), U64, U64, U8 -> U8
    read_byte_from_bits = |bits, base, off, acc| {
        if off >= 8 {
            acc
        } else {
            bit = if (List.get(bits, base + off) ?? Bool.False) { 1.U8 } else { 0.U8 }
            next = U8.bitwise_or(U8.shl_wrap(acc, 1.U8), bit)
            read_byte_from_bits(bits, base, off + 1, next)
        }
    }

    pad_codewords : List(U8), U64, Bool -> List(U8)
    pad_codewords = |cw, target, use_ec| {
        if List.len(cw) >= target {
            cw
        } else {
            pad_byte = if use_ec { 236.U8 } else { 17.U8 }
            pad_codewords(List.append(cw, pad_byte), target, !use_ec)
        }
    }

    # =========================================================================
    # GF(256) Arithmetic & Reed-Solomon mod 0x11D
    # =========================================================================

    ## Multiply two elements in GF(256) modulo primitive polynomial 0x11D (285).
    gf_mul : U8, U8 -> U8
    gf_mul = |a, b| gf_mul_loop(a, b, 0.U8, 8.U8)

    gf_mul_loop : U8, U8, U8, U8 -> U8
    gf_mul_loop = |a, b, acc, steps| {
        if steps == 0 or b == 0 {
            acc
        } else {
            next_acc = if U8.bitwise_and(b, 1.U8) != 0 { U8.bitwise_xor(acc, a) } else { acc }
            hi = U8.bitwise_and(a, 128.U8) != 0
            shifted_a = U8.shl_wrap(a, 1.U8)
            next_a = if hi { U8.bitwise_xor(shifted_a, 29.U8) } else { shifted_a }
            gf_mul_loop(next_a, U8.shr_zf_wrap(b, 1.U8), next_acc, steps - 1.U8)
        }
    }

    ## Build Reed-Solomon generator polynomial of degree `ec_len`:
    ## g(x) = prod_{i=0}^{ec_len-1} (x - alpha^i), stored without leading x^ec_len (1).
    ## Actually stored with full `ec_len + 1` coeffs (index 0 = leading coeff 1).
    rs_generator : U64 -> List(U8)
    rs_generator = |ec_len| rs_gen_loop(0, ec_len, 1.U8, [1.U8])

    rs_gen_loop : U64, U64, U8, List(U8) -> List(U8)
    rs_gen_loop = |i, ec_len, root, poly| {
        if i >= ec_len {
            poly
        } else {
            next_poly = poly_mul_linear(poly, root)
            rs_gen_loop(i + 1, ec_len, gf_mul(root, 2.U8), next_poly)
        }
    }

    ## Multiply polynomial `poly` by `(x + root)` in GF(256).
    poly_mul_linear : List(U8), U8 -> List(U8)
    poly_mul_linear = |poly, root| {
        n = List.len(poly)
        poly_mul_linear_loop(poly, root, 0, n, [])
    }

    poly_mul_linear_loop : List(U8), U8, U64, U64, List(U8) -> List(U8)
    poly_mul_linear_loop = |poly, root, idx, n, acc| {
        if idx > n {
            acc
        } else {
            term_x = if idx < n { byte_at(poly, idx) } else { 0.U8 }
            term_r = if idx > 0 { gf_mul(byte_at(poly, idx - 1), root) } else { 0.U8 }
            poly_mul_linear_loop(poly, root, idx + 1, n, List.append(acc, U8.bitwise_xor(term_x, term_r)))
        }
    }

    ## Compute `ec_len` Reed-Solomon remainder codewords for `data` with `gen`.
    rs_remainder : List(U8), List(U8), U64 -> List(U8)
    rs_remainder = |data, gen, ec_len| {
        init_rem = List.repeat(0.U8, ec_len)
        rs_rem_data_loop(data, gen, ec_len, 0, List.len(data), init_rem)
    }

    rs_rem_data_loop : List(U8), List(U8), U64, U64, U64, List(U8) -> List(U8)
    rs_rem_data_loop = |data, gen, ec_len, idx, data_len, rem| {
        if idx >= data_len {
            rem
        } else {
            factor = U8.bitwise_xor(byte_at(data, idx), byte_at(rem, 0))
            next_rem = rs_rem_step(rem, gen, factor, 0, ec_len, [])
            rs_rem_data_loop(data, gen, ec_len, idx + 1, data_len, next_rem)
        }
    }

    rs_rem_step : List(U8), List(U8), U8, U64, U64, List(U8) -> List(U8)
    rs_rem_step = |rem, gen, factor, j, ec_len, acc| {
        if j >= ec_len {
            acc
        } else {
            shifted = if j + 1 < ec_len { byte_at(rem, j + 1) } else { 0.U8 }
            # gen[0] == 1; gen[j + 1] is the coefficient paired with remainder[j]
            g_coeff = byte_at(gen, j + 1)
            val = U8.bitwise_xor(shifted, gf_mul(g_coeff, factor))
            rs_rem_step(rem, gen, factor, j + 1, ec_len, List.append(acc, val))
        }
    }

    ## Verify all `ec_len` Reed-Solomon syndromes S_0..S_{ec_len-1} == 0 for a
    ## full block (data ++ ec) using Horner's method at alpha^i.
    rs_verify_block : List(U8), U64 -> Bool
    rs_verify_block = |codewords, ec_len| rs_verify_loop(codewords, 0, ec_len, 1.U8)

    rs_verify_loop : List(U8), U64, U64, U8 -> Bool
    rs_verify_loop = |codewords, i, ec_len, root| {
        if i >= ec_len {
            Bool.True
        } else {
            syndrome = List.fold(codewords, 0.U8, |acc, c| U8.bitwise_xor(gf_mul(acc, root), c))
            if syndrome != 0.U8 {
                Bool.False
            } else {
                rs_verify_loop(codewords, i + 1, ec_len, gf_mul(root, 2.U8))
            }
        }
    }

    # =========================================================================
    # Multi-Block Splitting & Interleaving (ISO/IEC 18004 Table 9)
    # =========================================================================

    interleave_blocks : List(U8), BlockSpec -> List(U8)
    interleave_blocks = |data, spec| {
        gen = rs_generator(spec.ec_per_block)
        split = split_into_blocks(data, spec, gen)
        max_data = if spec.g2_blocks > 0 { spec.g2_data } else { spec.g1_data }
        data_interleaved = interleave_column_wise(split.data_blocks, 0, max_data, [])
        ec_interleaved = interleave_column_wise(split.ec_blocks, 0, spec.ec_per_block, [])
        List.concat(data_interleaved, ec_interleaved)
    }

    split_into_blocks : List(U8), BlockSpec, List(U8) -> { data_blocks : List(List(U8)), ec_blocks : List(List(U8)) }
    split_into_blocks = |data, spec, gen| {
        g1 = take_blocks(data, 0, spec.g1_blocks, spec.g1_data, gen, spec.ec_per_block, [], [])
        g2 = take_blocks(data, g1.offset, spec.g2_blocks, spec.g2_data, gen, spec.ec_per_block, g1.data_blocks, g1.ec_blocks)
        { data_blocks: g2.data_blocks, ec_blocks: g2.ec_blocks }
    }

    take_blocks : List(U8), U64, U64, U64, List(U8), U64, List(List(U8)), List(List(U8)) -> { offset : U64, data_blocks : List(List(U8)), ec_blocks : List(List(U8)) }
    take_blocks = |data, offset, rem_blocks, block_len, gen, ec_len, d_acc, e_acc| {
        if rem_blocks == 0 {
            { offset: offset, data_blocks: d_acc, ec_blocks: e_acc }
        } else {
            blk = List.sublist(data, { start: offset, len: block_len })
            ec = rs_remainder(blk, gen, ec_len)
            take_blocks(data, offset + block_len, rem_blocks - 1, block_len, gen, ec_len, List.append(d_acc, blk), List.append(e_acc, ec))
        }
    }

    interleave_column_wise : List(List(U8)), U64, U64, List(U8) -> List(U8)
    interleave_column_wise = |blocks, col, max_col, acc| {
        if col >= max_col {
            acc
        } else {
            next_acc = List.fold(blocks, acc, |out, blk| {
                if col < List.len(blk) {
                    List.append(out, byte_at(blk, col))
                } else {
                    out
                }
            })
            interleave_column_wise(blocks, col + 1, max_col, next_acc)
        }
    }

    # =========================================================================
    # Matrix Construction, Function Patterns, BCH Format & Version Info
    # =========================================================================

    build_matrix : List(U8), U8, EcLevel, Mode -> Try(QrMatrix, QrError)
    build_matrix = |bytes, version, ec, mode| {
        size = 17.U64 + 4.U64 * U8.to_u64(version)
        spec = block_spec(version, ec)
        data_cw = encode_data_codewords(bytes, version, mode, total_data_codewords(spec))
        final_cw = interleave_blocks(data_cw, spec)

        empty_grid = List.repeat(Bool.False, size * size)
        empty_func = List.repeat(Bool.False, size * size)
        base = draw_function_patterns(empty_grid, empty_func, version, size)
        placed = place_codewords(base.mods, base.is_func, size, final_cw)

        best = choose_best_mask(placed, base.is_func, version, size, ec)
        Ok({
            version: version,
            size: size,
            ec: ec,
            mask: best.mask,
            mode: mode,
            modules: best.modules,
        })
    }

    draw_function_patterns : List(Bool), List(Bool), U8, U64 -> { mods : List(Bool), is_func : List(Bool) }
    draw_function_patterns = |mods0, func0, version, size| {
        # 1. Timing patterns (row 6, col 6)
        s1 = draw_timing(mods0, func0, size, 0)
        # 2. Three 7x7 finder patterns + 1-module separators
        s2 = draw_finder(s1.mods, s1.is_func, size, 0, 0)
        s3 = draw_finder(s2.mods, s2.is_func, size, size - 7, 0)
        s4 = draw_finder(s3.mods, s3.is_func, size, 0, size - 7)
        # 3. Alignment patterns (v2..v10)
        coords = alignment_coords(version)
        s5 = draw_all_alignments(s4.mods, s4.is_func, size, coords, 0, 0)
        # 4. Reserve format info areas (written after masking) + dark module (8, 4*v+9)
        s6 = reserve_format_areas(s5.mods, s5.is_func, size, version)
        # 5. Version info blocks for v7..v10
        if version >= 7.U8 {
            draw_version_info(s6.mods, s6.is_func, size, version)
        } else {
            s6
        }
    }

    set_func : List(Bool), List(Bool), U64, U64, U64, Bool -> { mods : List(Bool), is_func : List(Bool) }
    set_func = |mods, is_func, size, x, y, dark| {
        idx = y * size + x
        {
            mods: list_set_bool(mods, idx, dark),
            is_func: list_set_bool(is_func, idx, Bool.True),
        }
    }

    draw_timing : List(Bool), List(Bool), U64, U64 -> { mods : List(Bool), is_func : List(Bool) }
    draw_timing = |mods, is_func, size, i| {
        if i >= size {
            { mods: mods, is_func: is_func }
        } else {
            dark = i % 2 == 0
            s1 = set_func(mods, is_func, size, i, 6, dark)
            s2 = set_func(s1.mods, s1.is_func, size, 6, i, dark)
            draw_timing(s2.mods, s2.is_func, size, i + 1)
        }
    }

    draw_finder : List(Bool), List(Bool), U64, U64, U64 -> { mods : List(Bool), is_func : List(Bool) }
    draw_finder = |mods, is_func, size, ox, oy| draw_finder_loop(mods, is_func, size, ox, oy, -1.I64, -1.I64)

    draw_finder_loop : List(Bool), List(Bool), U64, U64, U64, I64, I64 -> { mods : List(Bool), is_func : List(Bool) }
    draw_finder_loop = |mods, is_func, size, ox, oy, dy, dx| {
        if dy > 7.I64 {
            { mods: mods, is_func: is_func }
        } else if dx > 7.I64 {
            draw_finder_loop(mods, is_func, size, ox, oy, dy + 1.I64, -1.I64)
        } else {
            xx = U64.to_i64_wrap(ox) + dx
            yy = U64.to_i64_wrap(oy) + dy
            size_i = U64.to_i64_wrap(size)
            next = if xx >= 0.I64 and xx < size_i and yy >= 0.I64 and yy < size_i {
                in_outer = dx >= 0.I64 and dx <= 6.I64 and dy >= 0.I64 and dy <= 6.I64
                on_border = dx == 0.I64 or dx == 6.I64 or dy == 0.I64 or dy == 6.I64
                in_center = dx >= 2.I64 and dx <= 4.I64 and dy >= 2.I64 and dy <= 4.I64
                dark = in_outer and (on_border or in_center)
                set_func(mods, is_func, size, I64.to_u64_wrap(xx), I64.to_u64_wrap(yy), dark)
            } else {
                { mods: mods, is_func: is_func }
            }
            draw_finder_loop(next.mods, next.is_func, size, ox, oy, dy, dx + 1.I64)
        }
    }

    draw_all_alignments : List(Bool), List(Bool), U64, List(U64), U64, U64 -> { mods : List(Bool), is_func : List(Bool) }
    draw_all_alignments = |mods, is_func, size, coords, i, j| {
        n = List.len(coords)
        if i >= n {
            { mods: mods, is_func: is_func }
        } else if j >= n {
            draw_all_alignments(mods, is_func, size, coords, i + 1, 0)
        } else {
            skip = (i == 0 and j == 0) or (i == 0 and j + 1 == n) or (i + 1 == n and j == 0)
            next = if skip {
                { mods: mods, is_func: is_func }
            } else {
                cx = List.get(coords, i) ?? 0
                cy = List.get(coords, j) ?? 0
                draw_alignment(mods, is_func, size, cx, cy, -2.I64, -2.I64)
            }
            draw_all_alignments(next.mods, next.is_func, size, coords, i, j + 1)
        }
    }

    draw_alignment : List(Bool), List(Bool), U64, U64, U64, I64, I64 -> { mods : List(Bool), is_func : List(Bool) }
    draw_alignment = |mods, is_func, size, cx, cy, dy, dx| {
        if dy > 2.I64 {
            { mods: mods, is_func: is_func }
        } else if dx > 2.I64 {
            draw_alignment(mods, is_func, size, cx, cy, dy + 1.I64, -2.I64)
        } else {
            ax = I64.abs(dx)
            ay = I64.abs(dy)
            dist = if ax > ay { ax } else { ay }
            dark = dist != 1.I64
            x = I64.to_u64_wrap(U64.to_i64_wrap(cx) + dx)
            y = I64.to_u64_wrap(U64.to_i64_wrap(cy) + dy)
            next = set_func(mods, is_func, size, x, y, dark)
            draw_alignment(next.mods, next.is_func, size, cx, cy, dy, dx + 1.I64)
        }
    }

    reserve_format_areas : List(Bool), List(Bool), U64, U8 -> { mods : List(Bool), is_func : List(Bool) }
    reserve_format_areas = |mods0, func0, size, version| {
        # Write dummy 0 format bits to mark all 30 format modules as function modules
        s1 = write_format_bits(mods0, func0, size, 0.U32)
        # Always-dark module at (x = 8, y = 4 * version + 9)
        set_func(s1.mods, s1.is_func, size, 8, 4 * U8.to_u64(version) + 9, Bool.True)
    }

    ## Compute 15-bit BCH(15,5) format information word XOR 0x5412.
    compute_format_bits : EcLevel, U8 -> U32
    compute_format_bits = |ec, mask| {
        data = U32.bitwise_or(U32.shl_wrap(EcLevel.format_bits(ec), 3.U8), U8.to_u32(mask))
        rem = bch_rem(U32.shl_wrap(data, 10.U8), 1335.U32, 14.U8, 10.U8) # 0x537 = 1335
        U32.bitwise_xor(U32.bitwise_or(U32.shl_wrap(data, 10.U8), rem), 21522.U32) # 0x5412 = 21522
    }

    ## Compute 18-bit BCH(18,6) version information word (mod 0x1F25, NO XOR).
    compute_version_bits : U8 -> U32
    compute_version_bits = |version| {
        data = U8.to_u32(version)
        rem = bch_rem(U32.shl_wrap(data, 12.U8), 7973.U32, 17.U8, 12.U8) # 0x1F25 = 7973
        U32.bitwise_or(U32.shl_wrap(data, 12.U8), rem)
    }

    bch_rem : U32, U32, U8, U8 -> U32
    bch_rem = |val, poly, bit_pos, degree| {
        if bit_pos < degree {
            val
        } else {
            has_bit = U32.bitwise_and(U32.shr_zf_wrap(val, bit_pos), 1.U32) != 0.U32
            next_val = if has_bit {
                U32.bitwise_xor(val, U32.shl_wrap(poly, bit_pos - degree))
            } else {
                val
            }
            if bit_pos == 0.U8 {
                next_val
            } else {
                bch_rem(next_val, poly, bit_pos - 1.U8, degree)
            }
        }
    }

    write_format_bits : List(Bool), List(Bool), U64, U32 -> { mods : List(Bool), is_func : List(Bool) }
    write_format_bits = |mods, is_func, size, bits| write_format_loop(mods, is_func, size, bits, 0)

    write_format_loop : List(Bool), List(Bool), U64, U32, U64 -> { mods : List(Bool), is_func : List(Bool) }
    write_format_loop = |mods, is_func, size, bits, i| {
        if i >= 15 {
            { mods: mods, is_func: is_func }
        } else {
            # Bit index (14 - i): i = 0 is MSB (bit 14), i = 14 is LSB (bit 0)
            bit_pos = (14 - i).to_u8_wrap()
            dark = U32.bitwise_and(U32.shr_zf_wrap(bits, bit_pos), 1.U32) != 0.U32

            # Copy 1 around top-left finder
            c1 = format_copy1_coord(i)
            s1 = set_func(mods, is_func, size, c1.x, c1.y, dark)

            # Copy 2 around bottom-left (i=0..6) and top-right (i=7..14)
            c2 = format_copy2_coord(size, i)
            s2 = set_func(s1.mods, s1.is_func, size, c2.x, c2.y, dark)

            write_format_loop(s2.mods, s2.is_func, size, bits, i + 1)
        }
    }

    format_copy1_coord : U64 -> { x : U64, y : U64 }
    format_copy1_coord = |i| {
        if i < 6 {
            { x: i, y: 8 }
        } else if i == 6 {
            { x: 7, y: 8 }
        } else if i == 7 {
            { x: 8, y: 8 }
        } else if i == 8 {
            { x: 8, y: 7 }
        } else {
            { x: 8, y: 14 - i }
        }
    }

    format_copy2_coord : U64, U64 -> { x : U64, y : U64 }
    format_copy2_coord = |size, i| {
        if i < 7 {
            { x: 8, y: size - 1 - i }
        } else {
            { x: size - 15 + i, y: 8 }
        }
    }

    draw_version_info : List(Bool), List(Bool), U64, U8 -> { mods : List(Bool), is_func : List(Bool) }
    draw_version_info = |mods, is_func, size, version| {
        vbits = compute_version_bits(version)
        draw_version_loop(mods, is_func, size, vbits, 0)
    }

    draw_version_loop : List(Bool), List(Bool), U64, U32, U64 -> { mods : List(Bool), is_func : List(Bool) }
    draw_version_loop = |mods, is_func, size, vbits, i| {
        if i >= 18 {
            { mods: mods, is_func: is_func }
        } else {
            dark = U32.bitwise_and(U32.shr_zf_wrap(vbits, i.to_u8_wrap()), 1.U32) != 0.U32
            a = i / 3
            b = i % 3
            s1 = set_func(mods, is_func, size, a, size - 11 + b, dark)
            s2 = set_func(s1.mods, s1.is_func, size, size - 11 + b, a, dark)
            draw_version_loop(s2.mods, s2.is_func, size, vbits, i + 1)
        }
    }

    # =========================================================================
    # Zig-Zag Codeword Placement
    # =========================================================================

    place_codewords : List(Bool), List(Bool), U64, List(U8) -> List(Bool)
    place_codewords = |mods, is_func, size, codewords| {
        total_bits = List.len(codewords) * 8
        place_zig_cols(mods, is_func, size, codewords, total_bits, size - 1, Bool.True, 0)
    }

    place_zig_cols : List(Bool), List(Bool), U64, List(U8), U64, U64, Bool, U64 -> List(Bool)
    place_zig_cols = |mods, is_func, size, codewords, total_bits, right_raw, upward, bit_idx| {
        right = if right_raw == 6 { 5 } else { right_raw }
        res = place_zig_pair(mods, is_func, size, codewords, total_bits, right, upward, 0, bit_idx)
        if right < 2 {
            res.mods
        } else {
            place_zig_cols(res.mods, is_func, size, codewords, total_bits, right - 2, !upward, res.bit_idx)
        }
    }

    place_zig_pair : List(Bool), List(Bool), U64, List(U8), U64, U64, Bool, U64, U64 -> { mods : List(Bool), bit_idx : U64 }
    place_zig_pair = |mods, is_func, size, codewords, total_bits, right, upward, step, bit_idx| {
        if step >= size {
            { mods: mods, bit_idx: bit_idx }
        } else {
            y = if upward { size - 1 - step } else { step }
            r1 = place_one_bit(mods, is_func, size, codewords, total_bits, right, y, bit_idx)
            r2 = if right > 0 {
                place_one_bit(r1.mods, is_func, size, codewords, total_bits, right - 1, y, r1.bit_idx)
            } else {
                r1
            }
            place_zig_pair(r2.mods, is_func, size, codewords, total_bits, right, upward, step + 1, r2.bit_idx)
        }
    }

    place_one_bit : List(Bool), List(Bool), U64, List(U8), U64, U64, U64, U64 -> { mods : List(Bool), bit_idx : U64 }
    place_one_bit = |mods, is_func, size, codewords, total_bits, x, y, bit_idx| {
        cell_idx = y * size + x
        if List.get(is_func, cell_idx) ?? Bool.False {
            { mods: mods, bit_idx: bit_idx }
        } else {
            dark = if bit_idx < total_bits {
                cw = byte_at(codewords, bit_idx / 8)
                shift = (7 - (bit_idx % 8)).to_u8_wrap()
                U8.bitwise_and(U8.shr_zf_wrap(cw, shift), 1.U8) != 0.U8
            } else {
                Bool.False
            }
            { mods: list_set_bool(mods, cell_idx, dark), bit_idx: bit_idx + 1 }
        }
    }

    # =========================================================================
    # Masking (0..7) & All 4 ISO/IEC 18004 Penalty Rules
    # =========================================================================

    mask_invert : U8, U64, U64 -> Bool
    mask_invert = |mask, x, y| match mask {
        0 => (y + x) % 2 == 0
        1 => y % 2 == 0
        2 => x % 3 == 0
        3 => (y + x) % 3 == 0
        4 => ((y / 2) + (x / 3)) % 2 == 0
        5 => ((y * x) % 2) + ((y * x) % 3) == 0
        6 => (((y * x) % 2) + ((y * x) % 3)) % 2 == 0
        _ => (((y + x) % 2) + ((y * x) % 3)) % 2 == 0
    }

    apply_mask : List(Bool), List(Bool), U64, U8 -> List(Bool)
    apply_mask = |mods, is_func, size, mask| {
        List.map_with_index(mods, |dark, idx| {
            if List.get(is_func, idx) ?? Bool.False {
                dark
            } else {
                x = idx % size
                y = idx / size
                if mask_invert(mask, x, y) { !dark } else { dark }
            }
        })
    }

    choose_best_mask : List(Bool), List(Bool), U8, U64, EcLevel -> { mask : U8, modules : List(Bool) }
    choose_best_mask = |unmasked, is_func, _version, size, ec| {
        best_mask_loop(unmasked, is_func, size, ec, 0.U8, 0.U8, 999999999.U64, [])
    }

    best_mask_loop : List(Bool), List(Bool), U64, EcLevel, U8, U8, U64, List(Bool) -> { mask : U8, modules : List(Bool) }
    best_mask_loop = |unmasked, is_func, size, ec, m, best_m, best_pen, best_mods| {
        if m >= 8.U8 {
            { mask: best_m, modules: best_mods }
        } else {
            masked = apply_mask(unmasked, is_func, size, m)
            fmt = compute_format_bits(ec, m)
            with_fmt = write_format_bits(masked, is_func, size, fmt).mods
            pen = penalty_score(with_fmt, size)
            if m == 0.U8 or pen < best_pen {
                best_mask_loop(unmasked, is_func, size, ec, m + 1.U8, m, pen, with_fmt)
            } else {
                best_mask_loop(unmasked, is_func, size, ec, m + 1.U8, best_m, best_pen, best_mods)
            }
        }
    }

    penalty_score : List(Bool), U64 -> U64
    penalty_score = |mods, size| {
        p1 = penalty_rule1_rows(mods, size, 0, 0) + penalty_rule1_cols(mods, size, 0, 0)
        p2 = penalty_rule2(mods, size, 0, 0, 0)
        p3 = penalty_rule3_rows(mods, size, 0, 0) + penalty_rule3_cols(mods, size, 0, 0)
        p4 = penalty_rule4(mods, size)
        p1 + p2 + p3 + p4
    }

    # Rule 1: Runs of >= 5 adjacent same-color modules in rows and columns
    penalty_rule1_rows : List(Bool), U64, U64, U64 -> U64
    penalty_rule1_rows = |mods, size, y, acc| {
        if y >= size {
            acc
        } else {
            first = List.get(mods, y * size) ?? Bool.False
            row_pen = rule1_scan_row(mods, size, y, 1, first, 1, 0)
            penalty_rule1_rows(mods, size, y + 1, acc + row_pen)
        }
    }

    rule1_scan_row : List(Bool), U64, U64, U64, Bool, U64, U64 -> U64
    rule1_scan_row = |mods, size, y, x, cur, run, acc| {
        if x >= size {
            acc + (if run >= 5 { 3 + (run - 5) } else { 0 })
        } else {
            v = List.get(mods, y * size + x) ?? Bool.False
            if v == cur {
                rule1_scan_row(mods, size, y, x + 1, cur, run + 1, acc)
            } else {
                add = if run >= 5 { 3 + (run - 5) } else { 0 }
                rule1_scan_row(mods, size, y, x + 1, v, 1, acc + add)
            }
        }
    }

    penalty_rule1_cols : List(Bool), U64, U64, U64 -> U64
    penalty_rule1_cols = |mods, size, x, acc| {
        if x >= size {
            acc
        } else {
            first = List.get(mods, x) ?? Bool.False
            col_pen = rule1_scan_col(mods, size, x, 1, first, 1, 0)
            penalty_rule1_cols(mods, size, x + 1, acc + col_pen)
        }
    }

    rule1_scan_col : List(Bool), U64, U64, U64, Bool, U64, U64 -> U64
    rule1_scan_col = |mods, size, x, y, cur, run, acc| {
        if y >= size {
            acc + (if run >= 5 { 3 + (run - 5) } else { 0 })
        } else {
            v = List.get(mods, y * size + x) ?? Bool.False
            if v == cur {
                rule1_scan_col(mods, size, x, y + 1, cur, run + 1, acc)
            } else {
                add = if run >= 5 { 3 + (run - 5) } else { 0 }
                rule1_scan_col(mods, size, x, y + 1, v, 1, acc + add)
            }
        }
    }

    # Rule 2: 2x2 monochrome blocks (+3 each)
    penalty_rule2 : List(Bool), U64, U64, U64, U64 -> U64
    penalty_rule2 = |mods, size, y, x, acc| {
        if y + 1 >= size {
            acc
        } else if x + 1 >= size {
            penalty_rule2(mods, size, y + 1, 0, acc)
        } else {
            a = List.get(mods, y * size + x) ?? Bool.False
            b = List.get(mods, y * size + x + 1) ?? Bool.False
            c = List.get(mods, (y + 1) * size + x) ?? Bool.False
            d = List.get(mods, (y + 1) * size + x + 1) ?? Bool.False
            add = if a == b and a == c and a == d { 3 } else { 0 }
            penalty_rule2(mods, size, y, x + 1, acc + add)
        }
    }

    # Rule 3: Finder-like 11-module patterns (+40 each)
    # Pattern A: 1 0 1 1 1 0 1 0 0 0 0  (0x5D0)
    # Pattern B: 0 0 0 0 1 0 1 1 1 0 1  (0x05D)
    penalty_rule3_rows : List(Bool), U64, U64, U64 -> U64
    penalty_rule3_rows = |mods, size, y, acc| {
        if y >= size {
            acc
        } else {
            p = rule3_scan_row(mods, size, y, 0, 0.U32, 0)
            penalty_rule3_rows(mods, size, y + 1, acc + p)
        }
    }

    rule3_scan_row : List(Bool), U64, U64, U64, U32, U64 -> U64
    rule3_scan_row = |mods, size, y, x, win, acc| {
        if x >= size {
            acc
        } else {
            bit = if (List.get(mods, y * size + x) ?? Bool.False) { 1.U32 } else { 0.U32 }
            next_win = U32.bitwise_and(U32.bitwise_or(U32.shl_wrap(win, 1.U8), bit), 2047.U32)
            add = if x >= 10 and (next_win == 1488.U32 or next_win == 93.U32) { 40 } else { 0 }
            rule3_scan_row(mods, size, y, x + 1, next_win, acc + add)
        }
    }

    penalty_rule3_cols : List(Bool), U64, U64, U64 -> U64
    penalty_rule3_cols = |mods, size, x, acc| {
        if x >= size {
            acc
        } else {
            p = rule3_scan_col(mods, size, x, 0, 0.U32, 0)
            penalty_rule3_cols(mods, size, x + 1, acc + p)
        }
    }

    rule3_scan_col : List(Bool), U64, U64, U64, U32, U64 -> U64
    rule3_scan_col = |mods, size, x, y, win, acc| {
        if y >= size {
            acc
        } else {
            bit = if (List.get(mods, y * size + x) ?? Bool.False) { 1.U32 } else { 0.U32 }
            next_win = U32.bitwise_and(U32.bitwise_or(U32.shl_wrap(win, 1.U8), bit), 2047.U32)
            add = if y >= 10 and (next_win == 1488.U32 or next_win == 93.U32) { 40 } else { 0 }
            rule3_scan_col(mods, size, x, y + 1, next_win, acc + add)
        }
    }

    # Rule 4: Dark/light ratio balance
    penalty_rule4 : List(Bool), U64 -> U64
    penalty_rule4 = |mods, size| {
        total = size * size
        dark = List.count_if(mods, |b| b)
        a = 20 * dark
        b = 10 * total
        diff = if a >= b { a - b } else { b - a }
        k = diff / total
        k * 10
    }

    # =========================================================================
    # Genuine QR Matrix Decoder (BCH Format + Unmask + De-interleave + RS Verify)
    # =========================================================================

    ## Decode a raw row-major boolean QR matrix (side `size = 17 + 4*version`)
    ## back to its UTF-8 payload string.
    ##
    ## Performs:
    ## 1. Version & matrix size validation (`21..=57`, `size * size == len`).
    ## 2. 15-bit BCH(15,5) format decoding (Hamming distance <= 3) across both copies.
    ## 3. Zig-zag bit extraction with unmasking, skipping all function/format/version modules.
    ## 4. ISO/IEC 18004 Table 9 multi-block de-interleaving.
    ## 5. Full GF(256) Reed-Solomon syndrome verification on every block (rejects corrupt matrices).
    ## 6. Alphanumeric (`0010`) and Byte (`0100`) payload decoding.
    decode_matrix : List(Bool), U64 -> Try(Str, QrError)
    decode_matrix = |mods, size| {
        if size < 21 or size > 57 or (size - 17) % 4 != 0 or List.len(mods) != size * size {
            Err(InvalidMatrixSize)
        } else {
            ver_u64 = (size - 17) / 4
            if ver_u64 < 1 or ver_u64 > U8.to_u64(max_version) {
                Err(InvalidMatrixSize)
            } else {
                version = ver_u64.to_u8_wrap()
                fmt = decode_format_info(mods, size)?
                empty_grid = List.repeat(Bool.False, size * size)
                empty_func = List.repeat(Bool.False, size * size)
                is_func = draw_function_patterns(empty_grid, empty_func, version, size).is_func

                spec = block_spec(version, fmt.ec)
                num_blocks = spec.g1_blocks + spec.g2_blocks
                total_cw = total_data_codewords(spec) + num_blocks * spec.ec_per_block

                raw_bits = extract_zig_bits(mods, is_func, size, fmt.mask, total_cw * 8)
                all_cw = bits_to_bytes(raw_bits, 0, List.len(raw_bits), [])

                data_stream = deinterleave_and_verify(all_cw, spec)?
                decode_payload_bits(data_stream, version)
            }
        }
    }

    decode_format_info : List(Bool), U64 -> Try({ ec : EcLevel, mask : U8 }, QrError)
    decode_format_info = |mods, size| {
        copy1 = read_format_copy1(mods, size, 0, 0.U32)
        copy2 = read_format_copy2(mods, size, 0, 0.U32)
        best1 = closest_format(copy1)
        best2 = closest_format(copy2)
        if best1.dist <= 3 and best1.dist <= best2.dist {
            Ok({ ec: best1.ec, mask: best1.mask })
        } else if best2.dist <= 3 {
            Ok({ ec: best2.ec, mask: best2.mask })
        } else {
            Err(InvalidFormatInfo)
        }
    }

    read_format_copy1 : List(Bool), U64, U64, U32 -> U32
    read_format_copy1 = |mods, size, i, acc| {
        if i >= 15 {
            acc
        } else {
            c = format_copy1_coord(i)
            bit = if (List.get(mods, c.y * size + c.x) ?? Bool.False) { 1.U32 } else { 0.U32 }
            read_format_copy1(mods, size, i + 1, U32.bitwise_or(U32.shl_wrap(acc, 1.U8), bit))
        }
    }

    read_format_copy2 : List(Bool), U64, U64, U32 -> U32
    read_format_copy2 = |mods, size, i, acc| {
        if i >= 15 {
            acc
        } else {
            c = format_copy2_coord(size, i)
            bit = if (List.get(mods, c.y * size + c.x) ?? Bool.False) { 1.U32 } else { 0.U32 }
            read_format_copy2(mods, size, i + 1, U32.bitwise_or(U32.shl_wrap(acc, 1.U8), bit))
        }
    }

    closest_format : U32 -> { ec : EcLevel, mask : U8, dist : U64 }
    closest_format = |observed| closest_format_loop(observed, 0.U32, L, 0.U8, 99.U64)

    closest_format_loop : U32, U32, EcLevel, U8, U64 -> { ec : EcLevel, mask : U8, dist : U64 }
    closest_format_loop = |observed, candidate, best_ec, best_mask, best_dist| {
        if candidate >= 32.U32 {
            { ec: best_ec, mask: best_mask, dist: best_dist }
        } else {
            ec = EcLevel.from_format_bits(U32.shr_zf_wrap(candidate, 3.U8))
            mask = U32.bitwise_and(candidate, 7.U32).to_u8_wrap()
            expected = compute_format_bits(ec, mask)
            d = popcount_u32(U32.bitwise_xor(observed, expected), 0)
            if d < best_dist {
                closest_format_loop(observed, candidate + 1.U32, ec, mask, d)
            } else {
                closest_format_loop(observed, candidate + 1.U32, best_ec, best_mask, best_dist)
            }
        }
    }

    popcount_u32 : U32, U64 -> U64
    popcount_u32 = |v, acc| {
        if v == 0.U32 {
            acc
        } else {
            add = if U32.bitwise_and(v, 1.U32) != 0.U32 { 1 } else { 0 }
            popcount_u32(U32.shr_zf_wrap(v, 1.U8), acc + add)
        }
    }

    extract_zig_bits : List(Bool), List(Bool), U64, U8, U64 -> List(Bool)
    extract_zig_bits = |mods, is_func, size, mask, limit_bits| {
        extract_zig_cols(mods, is_func, size, mask, limit_bits, size - 1, Bool.True, [])
    }

    extract_zig_cols : List(Bool), List(Bool), U64, U8, U64, U64, Bool, List(Bool) -> List(Bool)
    extract_zig_cols = |mods, is_func, size, mask, limit_bits, right_raw, upward, acc| {
        if List.len(acc) >= limit_bits {
            acc
        } else {
            right = if right_raw == 6 { 5 } else { right_raw }
            next_acc = extract_zig_pair(mods, is_func, size, mask, limit_bits, right, upward, 0, acc)
            if right < 2 {
                next_acc
            } else {
                extract_zig_cols(mods, is_func, size, mask, limit_bits, right - 2, !upward, next_acc)
            }
        }
    }

    extract_zig_pair : List(Bool), List(Bool), U64, U8, U64, U64, Bool, U64, List(Bool) -> List(Bool)
    extract_zig_pair = |mods, is_func, size, mask, limit_bits, right, upward, step, acc| {
        if step >= size or List.len(acc) >= limit_bits {
            acc
        } else {
            y = if upward { size - 1 - step } else { step }
            acc1 = extract_one_bit(mods, is_func, size, mask, limit_bits, right, y, acc)
            acc2 = if right > 0 {
                extract_one_bit(mods, is_func, size, mask, limit_bits, right - 1, y, acc1)
            } else {
                acc1
            }
            extract_zig_pair(mods, is_func, size, mask, limit_bits, right, upward, step + 1, acc2)
        }
    }

    extract_one_bit : List(Bool), List(Bool), U64, U8, U64, U64, U64, List(Bool) -> List(Bool)
    extract_one_bit = |mods, is_func, size, mask, limit_bits, x, y, acc| {
        if List.len(acc) >= limit_bits {
            acc
        } else {
            cell_idx = y * size + x
            if List.get(is_func, cell_idx) ?? Bool.False {
                acc
            } else {
                raw = List.get(mods, cell_idx) ?? Bool.False
                unmasked = if mask_invert(mask, x, y) { !raw } else { raw }
                List.append(acc, unmasked)
            }
        }
    }

    deinterleave_and_verify : List(U8), BlockSpec -> Try(List(U8), QrError)
    deinterleave_and_verify = |all_cw, spec| {
        total_blocks = spec.g1_blocks + spec.g2_blocks
        data_total = total_data_codewords(spec)
        expected_len = data_total + total_blocks * spec.ec_per_block
        if List.len(all_cw) < expected_len {
            Err(InvalidPayload)
        } else {
            empty_blocks = List.repeat([], total_blocks)
            max_data = if spec.g2_blocks > 0 { spec.g2_data } else { spec.g1_data }
            d_res = deinterleave_data_cols(all_cw, spec, 0, max_data, 0, empty_blocks)
            e_res = deinterleave_ec_cols(all_cw, total_blocks, 0, spec.ec_per_block, d_res.offset, empty_blocks)
            verify_and_concat_blocks(d_res.blocks, e_res.blocks, spec.ec_per_block, 0, total_blocks, [])
        }
    }

    deinterleave_data_cols : List(U8), BlockSpec, U64, U64, U64, List(List(U8)) -> { offset : U64, blocks : List(List(U8)) }
    deinterleave_data_cols = |all_cw, spec, col, max_col, offset, blocks| {
        if col >= max_col {
            { offset: offset, blocks: blocks }
        } else {
            total_blocks = spec.g1_blocks + spec.g2_blocks
            step = deinterleave_data_row(all_cw, spec, col, 0, total_blocks, offset, blocks)
            deinterleave_data_cols(all_cw, spec, col + 1, max_col, step.offset, step.blocks)
        }
    }

    deinterleave_data_row : List(U8), BlockSpec, U64, U64, U64, U64, List(List(U8)) -> { offset : U64, blocks : List(List(U8)) }
    deinterleave_data_row = |all_cw, spec, col, b_idx, total_blocks, offset, blocks| {
        if b_idx >= total_blocks {
            { offset: offset, blocks: blocks }
        } else {
            blk_cap = if b_idx < spec.g1_blocks { spec.g1_data } else { spec.g2_data }
            if col < blk_cap {
                val = byte_at(all_cw, offset)
                cur = List.get(blocks, b_idx) ?? []
                next_blocks = list_set_bytes(blocks, b_idx, List.append(cur, val))
                deinterleave_data_row(all_cw, spec, col, b_idx + 1, total_blocks, offset + 1, next_blocks)
            } else {
                deinterleave_data_row(all_cw, spec, col, b_idx + 1, total_blocks, offset, blocks)
            }
        }
    }

    deinterleave_ec_cols : List(U8), U64, U64, U64, U64, List(List(U8)) -> { offset : U64, blocks : List(List(U8)) }
    deinterleave_ec_cols = |all_cw, total_blocks, col, ec_len, offset, blocks| {
        if col >= ec_len {
            { offset: offset, blocks: blocks }
        } else {
            step = deinterleave_ec_row(all_cw, 0, total_blocks, offset, blocks)
            deinterleave_ec_cols(all_cw, total_blocks, col + 1, ec_len, step.offset, step.blocks)
        }
    }

    deinterleave_ec_row : List(U8), U64, U64, U64, List(List(U8)) -> { offset : U64, blocks : List(List(U8)) }
    deinterleave_ec_row = |all_cw, b_idx, total_blocks, offset, blocks| {
        if b_idx >= total_blocks {
            { offset: offset, blocks: blocks }
        } else {
            val = byte_at(all_cw, offset)
            cur = List.get(blocks, b_idx) ?? []
            next_blocks = list_set_bytes(blocks, b_idx, List.append(cur, val))
            deinterleave_ec_row(all_cw, b_idx + 1, total_blocks, offset + 1, next_blocks)
        }
    }

    verify_and_concat_blocks : List(List(U8)), List(List(U8)), U64, U64, U64, List(U8) -> Try(List(U8), QrError)
    verify_and_concat_blocks = |d_blocks, e_blocks, ec_len, idx, total_blocks, acc| {
        if idx >= total_blocks {
            Ok(acc)
        } else {
            d = List.get(d_blocks, idx) ?? []
            e = List.get(e_blocks, idx) ?? []
            full = List.concat(d, e)
            if !rs_verify_block(full, ec_len) {
                Err(ReedSolomonError)
            } else {
                verify_and_concat_blocks(d_blocks, e_blocks, ec_len, idx + 1, total_blocks, List.concat(acc, d))
            }
        }
    }

    decode_payload_bits : List(U8), U8 -> Try(Str, QrError)
    decode_payload_bits = |data_cw, version| {
        total_bits = List.len(data_cw) * 8
        out_bytes = decode_segments(data_cw, version, 0, total_bits, [])?
        match Str.from_utf8(out_bytes) {
            Ok(s) => Ok(s)
            Err(_) => Err(InvalidPayload)
        }
    }

    decode_segments : List(U8), U8, U64, U64, List(U8) -> Try(List(U8), QrError)
    decode_segments = |cw, version, pos, total_bits, acc| {
        if pos + 4 > total_bits {
            Ok(acc)
        } else {
            mode_bits = read_bits_u64(cw, pos, 4)
            if mode_bits == 0 {
                Ok(acc)
            } else if mode_bits == 2 {
                cc_bits = char_count_bits(version, Alphanumeric)
                if pos + 4 + cc_bits > total_bits {
                    Err(InvalidPayload)
                } else {
                    count = read_bits_u64(cw, pos + 4, cc_bits)
                    res = decode_alnum_segment(cw, pos + 4 + cc_bits, total_bits, count, acc)?
                    decode_segments(cw, version, res.next_pos, total_bits, res.bytes)
                }
            } else if mode_bits == 4 {
                cc_bits = char_count_bits(version, Byte)
                if pos + 4 + cc_bits > total_bits {
                    Err(InvalidPayload)
                } else {
                    count = read_bits_u64(cw, pos + 4, cc_bits)
                    res = decode_byte_segment(cw, pos + 4 + cc_bits, total_bits, count, acc)?
                    decode_segments(cw, version, res.next_pos, total_bits, res.bytes)
                }
            } else {
                Err(UnsupportedMode)
            }
        }
    }

    decode_alnum_segment : List(U8), U64, U64, U64, List(U8) -> Try({ next_pos : U64, bytes : List(U8) }, QrError)
    decode_alnum_segment = |cw, pos, total_bits, rem, acc| {
        if rem == 0 {
            Ok({ next_pos: pos, bytes: acc })
        } else if rem >= 2 {
            if pos + 11 > total_bits {
                Err(InvalidPayload)
            } else {
                pair = read_bits_u64(cw, pos, 11)
                c1 = match alnum_char(pair / 45) {
                    Ok(b) => b
                    Err(_) => return Err(InvalidPayload)
                }
                c2 = match alnum_char(pair % 45) {
                    Ok(b) => b
                    Err(_) => return Err(InvalidPayload)
                }
                decode_alnum_segment(cw, pos + 11, total_bits, rem - 2, List.append(List.append(acc, c1), c2))
            }
        } else {
            if pos + 6 > total_bits {
                Err(InvalidPayload)
            } else {
                single = read_bits_u64(cw, pos, 6)
                c1 = match alnum_char(single) {
                    Ok(b) => b
                    Err(_) => return Err(InvalidPayload)
                }
                Ok({ next_pos: pos + 6, bytes: List.append(acc, c1) })
            }
        }
    }

    decode_byte_segment : List(U8), U64, U64, U64, List(U8) -> Try({ next_pos : U64, bytes : List(U8) }, QrError)
    decode_byte_segment = |cw, pos, total_bits, rem, acc| {
        if rem == 0 {
            Ok({ next_pos: pos, bytes: acc })
        } else if pos + 8 > total_bits {
            Err(InvalidPayload)
        } else {
            b = read_bits_u64(cw, pos, 8).to_u8_wrap()
            decode_byte_segment(cw, pos + 8, total_bits, rem - 1, List.append(acc, b))
        }
    }

    read_bits_u64 : List(U8), U64, U64 -> U64
    read_bits_u64 = |cw, pos, count| read_bits_loop(cw, pos, count, 0)

    read_bits_loop : List(U8), U64, U64, U64 -> U64
    read_bits_loop = |cw, pos, rem, acc| {
        if rem == 0 {
            acc
        } else {
            b = byte_at(cw, pos / 8)
            shift = (7 - (pos % 8)).to_u8_wrap()
            bit = U8.to_u64(U8.bitwise_and(U8.shr_zf_wrap(b, shift), 1.U8))
            read_bits_loop(cw, pos + 1, rem - 1, acc * 2 + bit)
        }
    }

    # =========================================================================
    # Low-Level Utilities
    # =========================================================================

    strip_query_and_fragment : List(U8) -> List(U8)
    strip_query_and_fragment = |bytes| {
        cut = find_query_or_frag(bytes, 0, List.len(bytes))
        List.sublist(bytes, { start: 0, len: cut })
    }

    find_query_or_frag : List(U8), U64, U64 -> U64
    find_query_or_frag = |bytes, idx, len| {
        if idx >= len {
            len
        } else {
            b = byte_at(bytes, idx)
            if b == 63 or b == 35 { # '?' or '#'
                idx
            } else {
                find_query_or_frag(bytes, idx + 1, len)
            }
        }
    }

    uppercase_ascii_bytes : List(U8) -> List(U8)
    uppercase_ascii_bytes = |bytes| List.map(bytes, |b| if b >= 97 and b <= 122 { b - 32.U8 } else { b })

    lowercase_ascii_bytes : List(U8) -> List(U8)
    lowercase_ascii_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32.U8 } else { b })

    list_set_bool : List(Bool), U64, Bool -> List(Bool)
    list_set_bool = |xs, idx, val| match List.set(xs, idx, val) {
        Ok(next) => next
        Err(_) => xs
    }

    list_set_bytes : List(List(U8)), U64, List(U8) -> List(List(U8))
    list_set_bytes = |xs, idx, val| match List.set(xs, idx, val) {
        Ok(next) => next
        Err(_) => xs
    }

    byte_at : List(U8), U64 -> U8
    byte_at = |bytes, idx| List.get(bytes, idx) ?? 0.U8
}

# --- Inline expect tests ---

# GF(256) arithmetic & Reed-Solomon verification
expect Qr.gf_mul(2.U8, 128.U8) == 29.U8 # 0x02 * 0x80 mod 0x11D == 0x1D
expect Qr.gf_mul(0.U8, 255.U8) == 0.U8
expect Qr.gf_mul(1.U8, 171.U8) == 171.U8

# Known ISO/IEC 18004 v1-M ("HELLO WORLD" / "hello") round-trip across all 4 EC levels
expect {
    check_ec = |ec| match Qr.encode("hello", ec) {
        Ok(qr) =>
            qr.version == 1.U8
            and qr.size == 21
            and Qr.decode_matrix(qr.modules, qr.size) == Ok("hello")
        Err(_) => Bool.False
    }
    check_ec(L) and check_ec(M) and check_ec(Q) and check_ec(H)
}

# 167-char id:invite URL (same vector as id-core/src/qr.rs) encodes & decodes cleanly
expect {
    key = Str.join_with(List.repeat("aa11", 16), "")
    node = Str.join_with(List.repeat("bb22", 16), "")
    url = "id:invite?key=${key}&node=${node}&name=Ann%20Lee%20%26%20Co."
    match Qr.encode(url, M) {
        Ok(qr) =>
            Qr.decode_matrix(qr.modules, qr.size) == Ok(url)
            and Str.starts_with(Qr.to_svg(qr), "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 ")
            and Str.contains(Qr.to_svg(qr), "transform=\"translate(4 4)\"")
            and Str.contains(Qr.to_svg(qr), "h1v1h-1z")
        Err(_) => Bool.False
    }
}

# D1 Golden Vector 1: 101-char portable obj/ URI -> Alphanumeric, Version 5-M (37x37)
expect {
    uri = "id://any/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
    expected_upper = "ID://ANY/GRAPH/V2/OBJ/RAW-BLAKE3-256.000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F"
    match Qr.encode_d1_uri(uri) {
        Ok(qr) =>
            qr.version == 5.U8
            and qr.size == 37
            and qr.ec == M
            and qr.mode == Alphanumeric
            and Qr.decode_matrix(qr.modules, qr.size) == Ok(expected_upper)
        Err(_) => Bool.False
    }
}

# D1 Golden Vector 2: 185-char pinned head/.../at/... URI -> Alphanumeric, Version 8-M (49x49, tests v7+ BCH version info!)
expect {
    h1 = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
    h2 = "f0e1d2c3b4a5968778695a4b3c2d1e0f00112233445566778899aabbccddeeff"
    uri = "id://any/graph/v2/head/raw-blake3-256.${h1}/at/raw-blake3-256.${h2}"
    h1u = "000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F"
    h2u = "F0E1D2C3B4A5968778695A4B3C2D1E0F00112233445566778899AABBCCDDEEFF"
    expected_upper = "ID://ANY/GRAPH/V2/HEAD/RAW-BLAKE3-256.${h1u}/AT/RAW-BLAKE3-256.${h2u}"
    match Qr.encode_d1_uri(uri) {
        Ok(qr) =>
            qr.version == 8.U8
            and qr.size == 49
            and qr.ec == M
            and qr.mode == Alphanumeric
            and Qr.decode_matrix(qr.modules, qr.size) == Ok(expected_upper)
        Err(_) => Bool.False
    }
}

# D1 Golden Vector 3: 141-char set/ URI (contains '=' and ',') -> Byte mode, Version 8-M (49x49)
expect {
    h1 = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"
    uri = "id://any/graph/v2/set/head/raw-blake3-256.${h1}/verbs=nest,reply/dir=in/count=4096"
    match Qr.encode_d1_uri(uri) {
        Ok(qr) =>
            qr.version == 8.U8
            and qr.size == 49
            and qr.ec == M
            and qr.mode == Byte
            and Qr.decode_matrix(qr.modules, qr.size) == Ok(uri)
        Err(_) => Bool.False
    }
}

# D1 rejects non-portable namespace aliases and oversized URIs (> v10-M)
expect match Qr.encode_d1_uri("id://home.lan/graph/v2/obj/abc") {
    Err(NonPortableUri) => Bool.True
    _ => Bool.False
}
expect {
    long_set = "id://any/graph/v2/set/head/raw-blake3-256.${Str.join_with(List.repeat("0", 200), "")}/verbs=a,b"
    match Qr.encode_d1_uri(long_set) {
        Err(DataTooLong) => Bool.True
        _ => Bool.False
    }
}

# Version 10 (16-bit byte count / 11-bit alnum count) encodes and decodes cleanly
expect {
    msg = Str.join_with(List.repeat("0123456789", 21), "") # 210 bytes -> v10-M in Byte mode
    match Qr.encode_with_mode(msg, M, Byte) {
        Ok(qr) =>
            qr.version == 10.U8
            and qr.size == 57
            and Qr.decode_matrix(qr.modules, qr.size) == Ok(msg)
        Err(_) => Bool.False
    }
}

# Renderers: halfblock and ASCII produce zero ESC bytes and non-empty output
expect {
    match Qr.encode("HELLO", M) {
        Ok(qr) => {
            hb = Qr.to_halfblock(qr)
            asc = Qr.to_ascii(qr)
            no_esc_hb = !List.any(Str.to_utf8(hb), |b| b == 27.U8)
            no_esc_asc = !List.any(Str.to_utf8(asc), |b| b == 27.U8)
            no_esc_hb
            and no_esc_asc
            and Str.contains(hb, "\u(2588)")
            and Str.contains(asc, "##")
        }
        Err(_) => Bool.False
    }
}

# Corrupted matrix (bit flipped in data area) is rejected with ReedSolomonError!
expect {
    match Qr.encode("integrity-check", M) {
        Ok(qr) => {
            # Flip a data module at bottom-right (size-1, size-1)
            idx = qr.size * qr.size - 1
            orig = List.get(qr.modules, idx) ?? Bool.False
            corrupted = match List.set(qr.modules, idx, !orig) {
                Ok(m) => m
                Err(_) => qr.modules
            }
            Qr.decode_matrix(corrupted, qr.size) == Err(ReedSolomonError)
        }
        Err(_) => Bool.False
    }
}

# Version sizing, ISO/IEC 18004 Table 7 Byte capacities, and capacity pre-checks
expect Qr.version_size(0.U8) == 0
expect Qr.version_size(1.U8) == 21
expect Qr.version_size(10.U8) == 57
expect Qr.version_size(11.U8) == 0
expect Qr.max_payload_bytes(1.U8, L) == 17
expect Qr.max_payload_bytes(1.U8, M) == 14
expect Qr.max_payload_bytes(1.U8, Q) == 11
expect Qr.max_payload_bytes(1.U8, H) == 7
expect Qr.max_payload_bytes(10.U8, M) == 213
expect Qr.max_payload_bytes(0.U8, M) == 0
expect Qr.fits_version("HELLO WORLD", 1.U8, M, Alphanumeric) == Bool.True
expect Qr.fits_version("hello world", 1.U8, M, Alphanumeric) == Bool.False
expect Qr.fits_version("0123456789ABCD", 1.U8, M, Byte) == Bool.True
expect Qr.fits_version("0123456789ABCDE", 1.U8, M, Byte) == Bool.False

expect {
    match Qr.encode("HELLO", M) {
        Ok(qr) => {
            dark = Qr.dark_module_count(qr)
            Qr.total_size_with_quiet(qr) == 29 and dark > 0 and dark < qr.size * qr.size
        }
        Err(_) => Bool.False
    }
}
