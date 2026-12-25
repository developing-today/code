#!/usr/bin/env python3
"""MIME encoded-word guardrail (RFC 2047 vs RFC 2231, issue #27414).

Rules enforced:

* an encoded-word (``=?charset?B/Q?text?=``) is at most 75
  characters, and the encoder chunks long text at UTF-8 code-point
  boundaries so no multi-byte sequence is split across words;
* already-encoded text is never encoded a second time
  (double-encoding turns ``=?utf-8?...?=`` into literal garbage);
* encoded-words are legal only where RFC 2047 allows them (phrase /
  unstructured header text). They are rejected inside an addr-spec,
  inside a quoted-string, and in Content-Disposition parameters,
  where RFC 2231 parameter continuations/charset form is the correct
  mechanism instead.

Pure core; no header is sent anywhere.
"""

from __future__ import annotations

import base64
import binascii
import re

MAX_ENCODED_WORD = 75

_ENCODED_WORD_RE = re.compile(
    r"=\?(?P<charset>[A-Za-z0-9!#$%&'*+\-.^_`|~]+)"
    r"\?(?P<encoding>[BbQq])\?(?P<text>[^?\s]*)\?="
)

# Contexts where an encoded-word must never appear.
FORBIDDEN_CONTEXTS = ("addr-spec", "quoted-string", "content-disposition-param")
ALLOWED_CONTEXTS = ("phrase", "unstructured", "comment")


def find_encoded_words(value: str) -> list[str]:
    return [match.group(0) for match in _ENCODED_WORD_RE.finditer(value)]


def validate_encoded_word(word: str) -> list[str]:
    """Return findings for one candidate encoded-word."""
    findings: list[str] = []
    if len(word) > MAX_ENCODED_WORD:
        findings.append(
            f"encoded-word is {len(word)} chars, over the 75-char cap: {word!r}"
        )
    match = _ENCODED_WORD_RE.fullmatch(word)
    if match is None:
        findings.append(f"not a well-formed encoded-word: {word!r}")
        return findings
    text = match.group("text")
    if not text:
        findings.append(f"encoded-word has empty encoded-text: {word!r}")
    if match.group("encoding") in "Bb":
        try:
            base64.b64decode(text, validate=True)
        except (binascii.Error, ValueError):
            findings.append(f"B-encoded text is not valid base64: {word!r}")
    else:
        # Q encoding: printable ASCII except '=', '?', '_'-as-space is
        # fine; every '=' must introduce two hex digits.
        index = 0
        while index < len(text):
            char = text[index]
            if char == "=":
                hexpart = text[index + 1 : index + 3]
                if len(hexpart) != 2 or any(
                    c not in "0123456789ABCDEFabcdef" for c in hexpart
                ):
                    findings.append(f"Q-encoded text has a bad =XX escape: {word!r}")
                    break
                index += 3
                continue
            if char == "?" or not (33 <= ord(char) <= 126):
                findings.append(
                    f"Q-encoded text has illegal character {char!r}: {word!r}"
                )
                break
            index += 1
    return findings


def check_context(context: str, value: str) -> list[str]:
    """Reject encoded-words in contexts RFC 2047 does not allow."""
    if context in ALLOWED_CONTEXTS:
        findings: list[str] = []
        for word in find_encoded_words(value):
            findings.extend(validate_encoded_word(word))
        return findings
    if context in FORBIDDEN_CONTEXTS:
        words = find_encoded_words(value)
        if words:
            return [
                f"encoded-word {word!r} is not allowed in {context}; "
                "use RFC 2231 parameter encoding there"
                for word in words
            ]
        return []
    raise ValueError(f"unknown header context: {context!r}")


def _q_encode_chunk(data: bytes) -> str:
    out: list[str] = []
    for byte in data:
        char = chr(byte)
        if char == " ":
            out.append("_")
        elif 33 <= byte <= 126 and char not in '=?_"':
            out.append(char)
        else:
            out.append(f"={byte:02X}")
    return "".join(out)


def encode_header_text(text: str, charset: str = "utf-8", encoding: str = "B") -> str:
    """Encode header text as encoded-words of at most 75 chars each.

    Plain printable ASCII with no specials is returned unchanged.
    Chunking never splits a code point: characters are accumulated
    whole until the next one would overflow the word budget.
    Raises ValueError on double-encoding attempts.
    """
    if find_encoded_words(text):
        raise ValueError(
            "refusing to double-encode text that already contains an encoded-word"
        )
    encoding = encoding.upper()
    if encoding not in ("B", "Q"):
        raise ValueError(f"encoding must be B or Q, got {encoding!r}")
    if all(32 <= ord(c) <= 126 for c in text) and "=?" not in text:
        return text

    overhead = len(f"=?{charset}?{encoding}??=")
    budget = MAX_ENCODED_WORD - overhead
    if budget < 4:
        raise ValueError(f"charset name too long to fit an encoded-word: {charset!r}")

    def payload_len(chunk: str) -> int:
        raw = chunk.encode(charset)
        if encoding == "B":
            return 4 * ((len(raw) + 2) // 3)
        return len(_q_encode_chunk(raw))

    words: list[str] = []
    chunk = ""
    for char in text:
        candidate = chunk + char
        if chunk and payload_len(candidate) > budget:
            words.append(chunk)
            chunk = char
        else:
            chunk = candidate
        if payload_len(chunk) > budget:
            raise ValueError(
                f"single character {char!r} cannot fit a 75-char encoded-word"
            )
    if chunk:
        words.append(chunk)

    rendered: list[str] = []
    for piece in words:
        raw = piece.encode(charset)
        if encoding == "B":
            payload = base64.b64encode(raw).decode("ascii")
        else:
            payload = _q_encode_chunk(raw)
        word = f"=?{charset}?{encoding}?{payload}?="
        assert len(word) <= MAX_ENCODED_WORD, word
        rendered.append(word)
    # Adjacent encoded-words are joined with CRLF + folding whitespace;
    # decoders ignore whitespace between encoded-words.
    return "\r\n ".join(rendered)


def decode_encoded_words(value: str) -> str:
    """Decode encoded-words, ignoring whitespace between adjacent ones."""
    # Collapse folding whitespace that sits between two encoded-words.
    collapsed = re.sub(r"(\?=)[ \t\r\n]+(=\?)", r"\1\2", value)

    def replace(match: re.Match[str]) -> str:
        charset = match.group("charset")
        text = match.group("text")
        if match.group("encoding") in "Bb":
            raw = base64.b64decode(text, validate=True)
        else:
            buffer = bytearray()
            index = 0
            while index < len(text):
                char = text[index]
                if char == "_":
                    buffer.append(0x20)
                    index += 1
                elif char == "=":
                    buffer.append(int(text[index + 1 : index + 3], 16))
                    index += 3
                else:
                    buffer.append(ord(char))
                    index += 1
            raw = bytes(buffer)
        return raw.decode(charset)

    return _ENCODED_WORD_RE.sub(replace, collapsed)


def main() -> int:
    sample = "Réunion — ordre du jour très détaillé pour demain matin"
    encoded = encode_header_text(sample)
    assert all(len(w) <= MAX_ENCODED_WORD for w in find_encoded_words(encoded))
    assert decode_encoded_words(encoded) == sample
    print("mime-encoded-word: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
