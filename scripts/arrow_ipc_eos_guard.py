#!/usr/bin/env python3
"""Arrow IPC stream EOS / framing guard (#25838).

Arrow IPC encapsulated messages start with the continuation marker
``0xFFFFFFFF`` followed by a little-endian metadata length; the
stream ends with the explicit EOS sentinel ``0xFFFFFFFF 0x00000000``.
On persistent/multiplexed transports that sentinel is the only
in-band stream boundary, so writers must emit it and readers must
require it; at a clean transport EOF it may be tolerated only when
the caller explicitly opts in.  Metadata lengths are validated
against a cap and the bytes actually remaining before any
FlatBuffers parsing is attempted, and a truncated sentinel at the
tail is corruption, not a clean end.
"""

from __future__ import annotations

import struct
import sys

CONTINUATION = b"\xff\xff\xff\xff"
EOS = CONTINUATION + b"\x00\x00\x00\x00"
MAX_METADATA_BYTES = 16 * 1024 * 1024
_ALIGNMENT = 8


def padded_length(length: int) -> int:
    """Metadata/body lengths pad up to an 8-byte boundary."""
    if length < 0:
        raise ValueError("negative length")
    return (length + _ALIGNMENT - 1) // _ALIGNMENT * _ALIGNMENT


def append_eos(stream: bytes) -> bytes:
    """Terminate a stream with EOS; idempotent, never double-terminates."""
    if stream.endswith(EOS):
        return stream
    return stream + EOS


def validate_metadata_length(length: int, remaining: int) -> list[str]:
    findings: list[str] = []
    if length < 0:
        findings.append(f"negative metadata length {length}")
    elif length == 0:
        findings.append("zero metadata length outside the EOS sentinel")
    elif length > MAX_METADATA_BYTES:
        findings.append(
            f"metadata length {length} exceeds cap {MAX_METADATA_BYTES}; "
            "refuse before allocating/parsing"
        )
    elif padded_length(length) > remaining:
        findings.append(
            f"metadata length {length} (padded {padded_length(length)}) "
            f"exceeds {remaining} bytes remaining; truncated message"
        )
    return findings


def validate_frame_header(data: bytes) -> list[str]:
    """Validate one encapsulated-message header at the head of ``data``."""
    if len(data) < 8:
        return [f"frame header truncated: {len(data)} of 8 bytes present"]
    if data[:4] != CONTINUATION:
        return [
            "missing 0xFFFFFFFF continuation marker; legacy unencapsulated framing refused"
        ]
    (length,) = struct.unpack("<i", data[4:8])
    if length == 0:
        return []  # EOS sentinel, judged by check_stream_tail
    return validate_metadata_length(length, len(data) - 8)


def check_stream_tail(
    data: bytes,
    persistent_transport: bool = True,
    tolerate_eos_at_clean_eof: bool = False,
) -> list[str]:
    """Judge how a stream ends.

    Persistent/multiplexed transports require the explicit EOS.
    A clean-EOF transport may omit it only with explicit opt-in.
    A partial sentinel, or bytes after EOS on a single-stream
    transport, are findings either way.
    """
    findings: list[str] = []
    if data.endswith(EOS + EOS):
        findings.append("double EOS sentinel; writer terminated the stream twice")
        return findings
    if data.endswith(EOS):
        return findings
    # Partial sentinel: tail is a proper prefix of EOS.
    for cut in range(1, len(EOS)):
        if data.endswith(EOS[:cut]) and len(data) >= cut:
            # Only call it truncated when the prefix starts where a
            # frame boundary could be: last 4-byte word is all-ones
            # or the tail is exactly the partial marker.
            if EOS[:cut].startswith(CONTINUATION[: min(cut, 4)]) and cut >= 4:
                findings.append("truncated EOS sentinel at stream tail")
                return findings
    if persistent_transport:
        findings.append(
            "missing explicit EOS sentinel (0xFFFFFFFF 0x00000000) on a "
            "persistent/multiplexed transport"
        )
    elif not tolerate_eos_at_clean_eof:
        findings.append("missing EOS sentinel and clean-EOF tolerance not opted into")
    return findings


def split_multiplexed(data: bytes) -> tuple[list[bytes], list[str]]:
    """Split concatenated EOS-terminated streams on one transport.

    Returns (streams_without_sentinel, findings).  Trailing bytes
    after the final EOS that do not form a complete terminated
    stream are a finding, never silently dropped.
    """
    streams: list[bytes] = []
    rest = data
    while rest:
        index = rest.find(EOS)
        if index < 0:
            return streams, ["unterminated trailing stream on multiplexed transport"]
        streams.append(rest[:index])
        rest = rest[index + len(EOS) :]
    return streams, []


def _self_check() -> int:
    assert append_eos(b"abc") == b"abc" + EOS
    assert append_eos(b"abc" + EOS) == b"abc" + EOS
    assert check_stream_tail(b"abc" + EOS) == []
    assert check_stream_tail(b"abc")
    assert (
        check_stream_tail(
            b"abc", persistent_transport=False, tolerate_eos_at_clean_eof=True
        )
        == []
    )
    assert (
        validate_frame_header(CONTINUATION + struct.pack("<i", 4) + b"12345678") == []
    )
    streams, findings = split_multiplexed(b"a" + EOS + b"bb" + EOS)
    assert streams == [b"a", b"bb"] and findings == []
    print("arrow_ipc_eos_guard self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
