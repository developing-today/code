"""RFC 9485 I-Regexp validation helper (issue #26529, C319-C321).

Strict validator for the interoperable regexp subset plus a deterministic
compiler rewrite (dot replacement, full-string anchoring) so a user-supplied
filter behaves identically across Rust, JS, and Python engines.

Rejected, because they are outside I-Regexp: anchors (^, $ outside a class),
backreferences, lookaround / non-capturing group syntax ((?...) of any kind),
word boundaries (\\b, \\B), lazy quantifiers, and unknown escapes.
Refs #21513, #18437, #20785.
Library module; no command line (operator-script contract #3352).
"""

from __future__ import annotations

import re

_CLASS_ESCAPES = set("dDsSwW")
_SINGLE_ESCAPES = set(r"nrt\\|().?*+{}[]^$-")


class IRegexpError(ValueError):
    pass


class _Parser:
    def __init__(self, text: str) -> None:
        self.text, self.pos = text, 0

    def peek(self) -> str:
        return self.text[self.pos] if self.pos < len(self.text) else ""

    def take(self) -> str:
        ch = self.peek()
        self.pos += 1
        return ch

    def parse(self) -> None:
        self.branch()
        if self.pos != len(self.text):
            raise IRegexpError(f"unexpected {self.peek()!r} at {self.pos}")

    def branch(self) -> None:
        while True:
            self.piece_sequence()
            if self.peek() == "|":
                self.take()
                continue
            return

    def piece_sequence(self) -> None:
        while self.peek() and self.peek() not in "|)":
            self.atom()
            self.quantifier()

    def quantifier(self) -> None:
        ch = self.peek()
        if ch and ch in "?*+":
            self.take()
        elif ch == "{":
            match = re.match(r"\{(\d+)(,(\d*))?\}", self.text[self.pos :])
            if not match:
                raise IRegexpError("malformed {n,m} quantifier")
            lo = int(match.group(1))
            if match.group(3):
                if int(match.group(3)) < lo:
                    raise IRegexpError("quantifier upper bound below lower bound")
            self.pos += match.end()
        else:
            return
        if self.peek() == "?":
            raise IRegexpError("lazy quantifiers are not I-Regexp")

    def atom(self) -> None:
        ch = self.take()
        if ch == "(":
            if self.peek() == "?":
                raise IRegexpError("(?...) groups are not I-Regexp")
            self.branch()
            if self.take() != ")":
                raise IRegexpError("unclosed group")
        elif ch == "[":
            self.char_class()
        elif ch == "\\":
            self.escape(in_class=False)
        elif ch in "^$":
            raise IRegexpError("anchors are not I-Regexp; matching is full-string")
        elif ch in "?*+{":
            raise IRegexpError(f"quantifier {ch!r} without an atom")
        elif ch == "":
            raise IRegexpError("unexpected end of pattern")
        # '.' and ordinary characters need no further check.

    def escape(self, in_class: bool) -> None:
        ch = self.take()
        if ch in _CLASS_ESCAPES:
            return
        if ch.isdigit():
            raise IRegexpError("backreferences are not I-Regexp")
        if ch in "bB":
            raise IRegexpError("word boundaries are not I-Regexp")
        if ch not in _SINGLE_ESCAPES:
            raise IRegexpError(f"escape \\{ch} is not I-Regexp")

    def char_class(self) -> None:
        if self.peek() == "^":
            self.take()
        if self.peek() == "]":
            self.take()  # literal ] first
        closed = False
        while self.peek():
            ch = self.take()
            if ch == "]":
                closed = True
                break
            if ch == "\\":
                self.escape(in_class=True)
            elif ch == "[" and self.peek() == ":":
                raise IRegexpError("POSIX classes are not I-Regexp")
        if not closed:
            raise IRegexpError("unclosed character class")


def validate(pattern: str) -> str:
    """Return pattern unchanged if it is a valid I-Regexp, else raise."""
    if not isinstance(pattern, str):
        raise IRegexpError("pattern must be a string")
    _Parser(pattern).parse()
    return pattern


def to_python_pattern(pattern: str) -> str:
    """Deterministic rewrite: validate, replace unescaped '.' outside a
    class with [^\\n\\r] (the I-Regexp dot), and anchor to the full string."""
    validate(pattern)
    out, in_class, i = [], False, 0
    while i < len(pattern):
        ch = pattern[i]
        if ch == "\\":
            out.append(pattern[i : i + 2])
            i += 2
            continue
        if ch == "[":
            in_class = True
        elif ch == "]":
            in_class = False
        out.append(r"[^\n\r]" if ch == "." and not in_class else ch)
        i += 1
    return r"\A(?:" + "".join(out) + r")\Z"


def full_match(pattern: str, value: str) -> bool:
    return re.match(to_python_pattern(pattern), value) is not None
