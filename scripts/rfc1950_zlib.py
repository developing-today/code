#!/usr/bin/env python3
"""RFC 1950 ZLIB framing conformance helpers (#25891).

Pure-stdlib framing layer around raw DEFLATE (RFC 1951):

* Header: CMF low nibble CM must be 8, high nibble CINFO <= 7
  (window = 2 ** (CINFO + 8)); FLG carries FCHECK such that
  ``(CMF * 256 + FLG) % 31 == 0``, FDICT (bit 5) and FLEVEL (bits 6-7).
* When FDICT is set, a 4-byte big-endian DICTID follows: the
  Adler-32 of the preset dictionary.  A stream naming a dictionary
  the receiver does not hold (or holds with a different DICTID)
  is rejected, never decompressed against the wrong dictionary.
* Trailer: big-endian Adler-32 of the uncompressed data
  (s1 initialised to 1, both sums modulo 65521).  A mismatch,
  truncation, or trailing bytes after the DEFLATE stream are
  rejected, not silently accepted.
"""

import zlib

ADLER_MOD = 65521
CM_DEFLATE = 8


def adler32(data, value=1):
    """Adler-32 per RFC 1950 section 9 (s1 init 1, mod 65521)."""
    s1 = value & 0xFFFF
    s2 = (value >> 16) & 0xFFFF
    for byte in bytes(data):
        s1 = (s1 + byte) % ADLER_MOD
        s2 = (s2 + s1) % ADLER_MOD
    return (s2 << 16) | s1


def parse_header(cmf, flg):
    """Validate a 2-byte ZLIB header; return its fields."""
    if not (0 <= cmf <= 255 and 0 <= flg <= 255):
        raise ValueError("CMF/FLG must be single bytes")
    if (cmf * 256 + flg) % 31 != 0:
        raise ValueError(
            f"bad FCHECK: (CMF*256+FLG) % 31 = {(cmf * 256 + flg) % 31}, want 0"
        )
    cm = cmf & 0x0F
    cinfo = cmf >> 4
    if cm != CM_DEFLATE:
        raise ValueError(f"CM={cm}, only 8 (deflate) is defined by RFC 1950")
    if cinfo > 7:
        raise ValueError(f"CINFO={cinfo} > 7: window larger than 32K is invalid")
    return {
        "cm": cm,
        "cinfo": cinfo,
        "window_size": 1 << (cinfo + 8),
        "fcheck": flg & 0x1F,
        "fdict": bool(flg & 0x20),
        "flevel": flg >> 6,
    }


def make_header(cinfo=7, flevel=0, fdict=False):
    """Build a valid 2-byte header with a correct FCHECK."""
    if cinfo > 7:
        raise ValueError(f"CINFO={cinfo} > 7 is invalid")
    if not 0 <= flevel <= 3:
        raise ValueError("FLEVEL must be 0..3")
    cmf = (cinfo << 4) | CM_DEFLATE
    flg = (flevel << 6) | (0x20 if fdict else 0)
    flg += (31 - ((cmf * 256 + flg) % 31)) % 31
    return bytes((cmf, flg))


def frame(data, dictionary=None, level=6):
    """Wrap *data* in RFC 1950 framing (preset dictionary optional)."""
    data = bytes(data)
    flevel = 0 if level <= 1 else 1 if level <= 5 else 2 if level == 6 else 3
    out = bytearray(make_header(flevel=flevel, fdict=dictionary is not None))
    if dictionary is not None:
        out += adler32(dictionary).to_bytes(4, "big")
    compressor = zlib.compressobj(
        level, zlib.DEFLATED, -15, zdict=bytes(dictionary or b"")
    )
    out += compressor.compress(data) + compressor.flush()
    out += adler32(data).to_bytes(4, "big")
    return bytes(out)


def unframe(stream, dictionary=None):
    """Validate and unwrap an RFC 1950 stream; return the plaintext."""
    stream = bytes(stream)
    if len(stream) < 2 + 4:
        raise ValueError("stream too short for header + Adler-32 trailer")
    header = parse_header(stream[0], stream[1])
    offset = 2
    if header["fdict"]:
        if len(stream) < offset + 4 + 4:
            raise ValueError("FDICT set but stream has no room for DICTID")
        dictid = int.from_bytes(stream[offset : offset + 4], "big")
        offset += 4
        if dictionary is None:
            raise ValueError(
                f"FDICT set (DICTID={dictid:#010x}) but no dictionary supplied"
            )
        if adler32(dictionary) != dictid:
            raise ValueError(
                f"DICTID mismatch: stream names {dictid:#010x}, "
                f"supplied dictionary is {adler32(dictionary):#010x}"
            )
    elif dictionary is not None:
        raise ValueError("dictionary supplied but FDICT is not set")
    payload, trailer = stream[offset:-4], stream[-4:]
    decompressor = zlib.decompressobj(-15, zdict=bytes(dictionary or b""))
    try:
        plain = decompressor.decompress(payload) + decompressor.flush()
    except zlib.error as exc:
        raise ValueError(f"DEFLATE payload invalid: {exc}") from exc
    if not decompressor.eof:
        raise ValueError("truncated DEFLATE payload")
    if decompressor.unused_data:
        raise ValueError("trailing bytes after DEFLATE stream")
    expected = int.from_bytes(trailer, "big")
    if adler32(plain) != expected:
        raise ValueError(
            f"Adler-32 mismatch: trailer {expected:#010x}, "
            f"computed {adler32(plain):#010x}"
        )
    return plain
