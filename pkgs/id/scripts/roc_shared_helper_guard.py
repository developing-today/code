"""Refuse app copies of helpers that a shared Roc package already provides.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False``; unaccounted arguments exit
with status 2. This reads source files only and changes nothing.

Each entry below is the exact text of a helper that apps used to copy, and
the shared function that replaces it. A file under ``apps/`` that contains
one of these texts fails the check, unless ``ALLOWED`` lists that file and
helper with the reason it cannot move yet. Rename or reformat a copy and it
is no longer caught, so this guards against pasting a known helper back in,
not against every duplicate; ``roc_helper_census.py`` finds those.
"""

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

CANON = {
    "ascii_lower": (
        "ascii_lower : Str -> Str\nascii_lower = |s|\n    RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))\n",
        "RocText.lowercase",
    ),
    "ascii_lower_2": (
        "ascii_lower : Str -> Str\nascii_lower = |s| {\n    bytes = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })\n    match Str.from_utf8(bytes) {\n        Ok(out) => out\n        Err(_) => s\n    }\n}\n",
        "RocText.lowercase",
    ),
    "ascii_lower_3": (
        "ascii_lower : Str -> Str\nascii_lower = |s| {\n    lowered = List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })\n    match Str.from_utf8(lowered) {\n        Ok(out) => out\n        Err(_) => s\n    }\n}\n",
        "RocText.lowercase",
    ),
    "split_first_word": (
        'split_first_word : Str -> { first : Str, rest : Str }\nsplit_first_word = |s| {\n    bytes = Str.to_utf8(s)\n    len = List.len(bytes)\n    i0 = skip_spaces(bytes, 0, len)\n    i1 = skip_non_spaces(bytes, i0, len)\n    first = if i1 > i0 { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }\n    i2 = skip_spaces(bytes, i1, len)\n    rest = if i2 < len { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }\n    { first: first, rest: rest }\n}\n',
        "RocText.split_first_word",
    ),
    "set_at": (
        "set_at : List(U64), U64, U64 -> List(U64)\nset_at = |counts, index, value|\n    match List.set(counts, index, value) {\n        Ok(updated) => updated\n        Err(_) => counts\n    }\n",
        "RocList.replace_at",
    ),
    "set_at_2": (
        "set_at : List(U64), U64, U64 -> List(U64)\nset_at = |list, i, v| match List.set(list, i, v) {\n    Ok(next) => next\n    Err(_) => list\n}\n",
        "RocList.replace_at",
    ),
    "set_at_3": (
        "set_at : List(a), U64, a -> List(a)\nset_at = |items, index, item| List.set(items, index, item) ?? items\n",
        "RocList.replace_at",
    ),
    "put_at": (
        "put_at : List(a), U64, a -> List(a)\nput_at = |list, idx, item| List.map_with_index(list, |x, i| if i == idx { item } else { x })\n",
        "RocList.replace_at",
    ),
    "put_at_2": (
        "put_at : List(a), U64, a -> List(a)\nput_at = |list, idx, value| List.map_with_index(list, |x, i| if i == idx { value } else { x })\n",
        "RocList.replace_at",
    ),
    "pct_encode": (
        "pct_encode : Str -> Str\npct_encode = |text| {\n    bytes = List.fold(Str.to_utf8(text), [], |out, b| {\n        if b == 37 or b == 9 or b == 10 or b == 13 or b < 32 {\n            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])\n        } else {\n            List.append(out, b)\n        }\n    })\n    Str.from_utf8_lossy(bytes)\n}\n",
        "RocText.escape_line",
    ),
    "pct_decode": (
        "pct_decode : Str -> Try(Str, [BadEncoding])\npct_decode = |text| {\n    bytes = Str.to_utf8(text)\n    decode_pct_loop(bytes, 0, List.len(bytes), [])\n}\n",
        "RocText.unescape_line",
    ),
    "decode_pct_loop": (
        "decode_pct_loop : List(U8), U64, U64, List(U8) -> Try(Str, [BadEncoding])\ndecode_pct_loop = |bytes, pos, len, out| {\n    if pos >= len {\n        match Str.from_utf8(out) {\n            Ok(s) => Ok(s)\n            Err(_) => Err(BadEncoding)\n        }\n    } else {\n        b = List.get(bytes, pos) ?? 0\n        if b == 37 {\n            if pos + 2 >= len {\n                Err(BadEncoding)\n            } else {\n                hi_b = List.get(bytes, pos + 1) ?? 0\n                lo_b = List.get(bytes, pos + 2) ?? 0\n                match (hex_val(hi_b), hex_val(lo_b)) {\n                    (Ok(hi), Ok(lo)) => decode_pct_loop(bytes, pos + 3, len, List.append(out, hi * 16 + lo))\n                    _ => Err(BadEncoding)\n                }\n            }\n        } else {\n            decode_pct_loop(bytes, pos + 1, len, List.append(out, b))\n        }\n    }\n}\n",
        "RocText.unescape_line",
    ),
    "parse_u64_or": (
        "parse_u64_or : Str, U64 -> U64\nparse_u64_or = |text, fallback| {\n    bytes = Str.to_utf8(text)\n    len = List.len(bytes)\n    if len == 0 or len > 12 {\n        fallback\n    } else {\n        parsed = digits(bytes, 0, len)\n        if parsed.ok { parsed.value } else { fallback }\n    }\n}\n",
        "RocText.digits_u64_or(text, 12, fallback)",
    ),
    "parse_u64_or_loop": (
        "parse_u64_or : Str, U64 -> U64\nparse_u64_or = |s, fallback| {\n    bytes = Str.to_utf8(s)\n    len = List.len(bytes)\n    if len == 0 {\n        fallback\n    } else {\n        parse_u64_loop(bytes, 0, len, 0, fallback)\n    }\n}\n",
        "RocText.digits_u64_or(text, 19, fallback)",
    ),
    "parse_u64_or_loop_inline": (
        "parse_u64_or : Str, U64 -> U64\nparse_u64_or = |s, fallback| {\n    bytes = Str.to_utf8(s)\n    len = List.len(bytes)\n    if len == 0 { fallback } else { parse_u64_loop(bytes, 0, len, 0, fallback) }\n}\n",
        "RocText.digits_u64_or(text, 19, fallback)",
    ),
    "parse_canonical_u64": (
        "parse_canonical_u64 : Str -> Try(U64, [Invalid])\nparse_canonical_u64 = |raw| {\n    bytes = Str.to_utf8(raw)\n    if List.len(bytes) == 0 or !List.all(bytes, |b| b >= 48 and b <= 57) {\n        Err(Invalid)\n    } else {\n        match U64.from_str(raw) {\n            Ok(n) => if U64.to_str(n) == raw { Ok(n) } else { Err(Invalid) }\n            Err(_) => Err(Invalid)\n        }\n    }\n}\n",
        "RocText.canonical_u64",
    ),
    "json_quote": (
        'json_quote : Str -> Str\njson_quote = |text| {\n    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {\n        if b == 34 { List.concat(out, [92, 34]) }\n        else if b == 92 { List.concat(out, [92, 92]) }\n        else if b == 10 { List.concat(out, [92, 110]) }\n        else if b == 13 { List.concat(out, [92, 114]) }\n        else if b == 9 { List.concat(out, [92, 116]) }\n        else if b < 32 {\n            hi = b / 16\n            lo = b % 16\n            List.concat(out, [92, 117, 48, 48, if hi < 10 { 48 + hi } else { 87 + hi }, if lo < 10 { 48 + lo } else { 87 + lo }])\n        } else {\n            List.append(out, b)\n        }\n    })\n    match Str.from_utf8(List.append(escaped, 34)) {\n        Ok(s) => s\n        Err(_) => "\\"\\""\n    }\n}\n',
        "JsonText.quote",
    ),
    "seq_into": (
        "seq_into : List(U64), U64 -> List(U64)\nseq_into = |acc, n| {\n    i = List.len(acc)\n    if i >= n { acc } else { seq_into(List.append(acc, i), n) }\n}\n",
        "RocList.indices",
    ),
    "trim_ascii_bytes": (
        'trim_ascii : Str -> Str\ntrim_ascii = |text| {\n    bytes = Str.to_utf8(text)\n    trimmed = trim_end(trim_start(bytes))\n    bytes_to_str(trimmed, "")\n}\n',
        "RocText.trim",
    ),
    "as_text": (
        'as_text : List(U8) -> Str\nas_text = |bytes| match Str.from_utf8(bytes) {\n    Ok(s) => s\n    Err(_) => ""\n}\n',
        "RocText.text_of",
    ),
    "bytes_to_str": (
        'bytes_to_str : List(U8) -> Str\nbytes_to_str = |bytes| match Str.from_utf8(bytes) {\n    Ok(s) => s\n    Err(_) => ""\n}\n',
        "RocText.text_of",
    ),
    "lower": (
        'lower : Str -> Str\nlower = |s| match Str.from_utf8(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b })) {\n    Ok(t) => t\n    Err(_) => ""\n}\n',
        "RocText.lowercase",
    ),
    "trim_ascii": (
        'trim_ascii : Str -> Str\ntrim_ascii = |text| {\n    bytes = Str.to_utf8(text)\n    trimmed = trim_end(trim_start(bytes))\n    match Str.from_utf8(trimmed) {\n        Ok(s) => s\n        Err(_) => ""\n    }\n}\n',
        "RocText.trim",
    ),
    "indices": (
        "indices : U64 -> List(U64)\nindices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)\n",
        "RocList.indices",
    ),
    "range": (
        "range : U64, U64 -> List(U64)\nrange = |a, b| if b <= a { [] } else { List.map_with_index(List.repeat(0, b - a), |_z, i| a + i) }\n",
        "RocList.range",
    ),
    "encode_json_safe": (
        'encode_json_safe : RocJson -> Str\nencode_json_safe = |val| match RocJson.encode(val) {\n    Ok(s) => s\n    Err(_) => "{}"\n}\n',
        'RocJson.encode_or(value, "{}")',
    ),
    "json_bool_or": (
        "json_bool_or : RocJson, Str, Bool -> Bool\njson_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {\n    Ok(v) => match RocJson.as_bool(v) {\n        Ok(b) => b\n        Err(_) => fallback\n    }\n    Err(_) => fallback\n}\n",
        "RocJson.get_bool_or",
    ),
    "json_str_or": (
        "json_str_or : RocJson, Str, Str -> Str\njson_str_or = |obj, key, fallback| match RocJson.get(obj, key) {\n    Ok(v) => match RocJson.as_string(v) {\n        Ok(s) => s\n        Err(_) => fallback\n    }\n    Err(_) => fallback\n}\n",
        "RocJson.get_string_or",
    ),
    "json_array": (
        "json_array : RocJson, Str -> List(RocJson)\njson_array = |obj, key| match RocJson.get(obj, key) {\n    Ok(v) => match RocJson.as_array(v) {\n        Ok(items) => items\n        Err(_) => []\n    }\n    Err(_) => []\n}\n",
        "RocJson.get_array_or(value, key, [])",
    ),
    "xorshift": (
        "xorshift : U64 -> U64\nxorshift = |state| {\n    s = if state == 0 { 88172645463325252 } else { state }\n    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))\n    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))\n    U64.bitwise_xor(b, U64.shl_wrap(b, 17))\n}\n",
        "Rng.step",
    ),
    "sample": (
        "sample : U64, U64 -> Draw\nsample = |rng, span| {\n    next_rng = (rng * 48271) % 2147483647\n    raw = next_rng - 1\n    if raw >= 2147483646 - (2147483646 % span) {\n        sample(next_rng, span)\n    } else { { rng: next_rng, index: raw % span } }\n}\n",
        "Rng.park_miller_draw",
    ),
}

# File, helper: why the copy stays.
ALLOWED: dict[tuple[str, str], str] = {}


def violations(root):
    found = []
    for path in sorted((root / "apps").glob("**/*.roc")):
        text = path.read_text(encoding="utf-8", errors="replace")
        rel = str(path.relative_to(root))
        for name, (body, shared) in CANON.items():
            if body in text and (rel, name) not in ALLOWED:
                found.append((rel, name, shared))
    return found


def main(argv):
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0], allow_abbrev=False
    )
    parser.add_argument(
        "--root", type=Path, default=ROOT, help="the pkgs/id directory to scan"
    )
    args = parser.parse_args(argv)
    found = violations(args.root)
    for rel, name, shared in found:
        print(f"{rel}: copies `{name}`; call {shared} instead")
    if found:
        print(f"{len(found)} copied helper(s) found", file=sys.stderr)
        return 1
    print(f"no copies of the {len(CANON)} shared helpers found")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
