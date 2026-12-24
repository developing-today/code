#!/usr/bin/env python3
"""RFC 7464 application/json-seq framing evaluation (#25873).

Pure-stdlib encoder/parser for JSON Text Sequences (RS 0x1E + JSON text
+ LF 0x0A) plus the truncation-isolation comparison against NDJSON that
the issue asks for: a corrupt or truncated record in a json-seq stream
is isolated to its RS..LF frame and parsing resynchronizes at the next
RS, whereas NDJSON has no in-band resync marker once a record contains
or loses a newline. The parser is the RFC 7464 tolerant reader: bytes
before the first RS are ignored, a final frame without LF is still
attempted, and bad frames are reported, not fatal.
"""
from __future__ import annotations

import json

RS = b"\x1e"
LF = b"\n"
MEDIA_TYPE = "application/json-seq"


def encode_record(value) -> bytes:
    text = json.dumps(value, ensure_ascii=False, separators=(",", ":"))
    return RS + text.encode("utf-8") + LF


def encode_stream(values) -> bytes:
    return b"".join(encode_record(v) for v in values)


def parse_stream(data: bytes) -> tuple[list, list[dict]]:
    """Tolerant parse: return (records, errors).

    Each error is {offset, frame, reason}; parsing resumes at the next
    RS after a bad frame, so one corrupt record never poisons the rest.
    """
    records, errors = [], []
    first = data.find(RS)
    if first < 0:
        if data.strip():
            errors.append({"offset": 0, "frame": data[:64],
                           "reason": "no record separator"})
        return records, errors
    if data[:first].strip():
        errors.append({"offset": 0, "frame": data[:first][:64],
                       "reason": "garbage before first RS"})
    pos = first
    while pos < len(data):
        nxt = data.find(RS, pos + 1)
        frame = data[pos + 1: nxt if nxt >= 0 else len(data)]
        body = frame[:-1] if frame.endswith(LF) else frame
        if body.strip():
            try:
                records.append(json.loads(body.decode("utf-8")))
            except (ValueError, UnicodeDecodeError) as exc:
                errors.append({"offset": pos, "frame": frame[:64],
                               "reason": str(exc)})
        elif frame:
            errors.append({"offset": pos, "frame": frame[:64],
                           "reason": "empty frame"})
        if nxt < 0:
            break
        pos = nxt
    return records, errors


def parse_ndjson(data: bytes) -> tuple[list, list[dict]]:
    records, errors = [], []
    for lineno, line in enumerate(data.split(LF)):
        if not line.strip():
            continue
        try:
            records.append(json.loads(line.decode("utf-8")))
        except (ValueError, UnicodeDecodeError) as exc:
            errors.append({"offset": lineno, "frame": line[:64],
                           "reason": str(exc)})
    return records, errors


def truncation_isolation(values, corrupt_index: int) -> dict:
    """Compare json-seq vs NDJSON recovery after one record is mangled.

    The chosen record's payload is replaced with truncated JSON. Returns
    how many of the *other* records each framing still recovers.
    """
    seq_frames = [encode_record(v) for v in values]
    seq_frames[corrupt_index] = RS + b'{"truncated":' + LF
    seq_records, seq_errors = parse_stream(b"".join(seq_frames))

    nd_lines = [json.dumps(v).encode() for v in values]
    nd_lines[corrupt_index] = b'{"truncated":'
    nd_records, nd_errors = parse_ndjson(LF.join(nd_lines) + LF)

    expected = [v for i, v in enumerate(values) if i != corrupt_index]
    return {
        "json_seq_recovered": seq_records,
        "json_seq_errors": len(seq_errors),
        "json_seq_isolated": seq_records == expected,
        "ndjson_recovered": nd_records,
        "ndjson_errors": len(nd_errors),
        "ndjson_isolated": nd_records == expected,
    }


def embedded_newline_isolation(values, index: int) -> dict:
    """A raw LF inside a string value: legal frame content for json-seq
    framing (the RS delimits), a record split for NDJSON."""
    seq = encode_stream(values)
    # Hand-frame a record whose JSON text contains a literal LF in a
    # string (invalid JSON per se, but framing must still resync).
    frames = [encode_record(v) for v in values]
    frames[index] = RS + b'{"note":"line1\nline2"}' + LF
    seq_records, seq_errors = parse_stream(b"".join(frames))
    expected = [v for i, v in enumerate(values) if i != index]
    return {
        "stream_bytes": len(seq),
        "json_seq_recovered": seq_records,
        "json_seq_errors": len(seq_errors),
        "json_seq_resynced": seq_records == expected,
    }
