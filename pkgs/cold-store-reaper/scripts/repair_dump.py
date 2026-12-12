#!/usr/bin/env python3
"""Streaming repair filter for libsql /dump output (issue #1391).

Reads a SQL dump on stdin and writes it to stdout, passing every line
through byte-identical except one statement form: an
``INSERT INTO sqlite_schema(...)`` whose final value is the schema
object's SQL text. libsql's dump registers virtual tables that way
(inside a ``PRAGMA writable_schema=ON; ... OFF;`` block), but emits
the embedded SQL verbatim — single quotes inside it (an FTS5
``content='chunks'`` is the common case) are NOT doubled, so the
string literal terminates early and stock SQLite parsers fail with
``near "chunks": syntax error``.

Detection is parse-based and conservative: the statement is rewritten
only when its final literal cannot be a valid SQL string literal as
emitted (it closes early with trailing junk, or never closes). The
rewrite takes the raw text between the literal's opening quote and
the statement's closing ``');`` and doubles every single quote in it,
which is provably the correct encoding of that raw text; the result
is re-parsed before being emitted, and any statement that does not
verify is passed through unchanged. Correctly-escaped statements, and
statements whose SQL carries no quotes, pass through untouched.

The filter is line-oriented and constant-memory: it buffers only the
lines of one candidate statement. A candidate ends at a line ending
in ``');`` only when that line really closes the statement (#6531):
either the buffered text already parses as a valid statement ending
exactly at that line, or (a mis-escaped literal, which cannot be
parsed) the next line begins a new top-level statement or the input
ends. A line ending in ``');`` inside the embedded SQL — a trigger
body's ``SELECT RAISE(ABORT, 'bad');`` — therefore does not split the
statement. An unterminated statement at EOF is flushed unchanged —
the caller's truncation guard judges the filtered stream.

A candidate is recognised only at a real top-level statement
boundary (#24338): a streaming lexical tracker over the whole dump
records whether each line begins inside a previous statement's
string literal or quoted identifier, or after its terminating
``;``. A line that merely begins with the schema-insert prefix
while a multiline TEXT value from an earlier statement is still
open is data, not a statement, and passes through byte-identical
-- the prefix alone was enough to corrupt such a value before,
because the embedded line can be followed by a line that looks
like a new top-level statement.

One bound keeps the constant-memory promise honest (#6525): a
candidate that grows past MAX_CANDIDATE_BYTES without terminating
is flushed unchanged and the rest of its statement streams through
line by line (the end is still recognised, so the following
statement is processed normally). Such a statement is not repaired
— repair requires holding it — but an unterminated or pathological
candidate can no longer grow the filter's memory to the size of
the remaining dump while emitting nothing.
"""

import os
import re
import sys

SCHEMA_INSERT = b"INSERT INTO sqlite_schema("
STATEMENT_END = b"');"
QUOTE = 0x27  # '
COMMA = 0x2C  # ,
SPACE = b" \t\r\n"


# A line that begins a new top-level dump statement (column 0).
# The largest candidate statement held for repair, in bytes. Real
# sqlite_schema statements (a table, view, trigger or index
# definition) are orders of magnitude smaller; the cap exists for
# the pathological candidate, not for them. Overridable for tests
# and for an operator repairing a genuinely huge schema.
def _max_candidate_bytes():
    raw = os.environ.get("REPAIR_DUMP_MAX_CANDIDATE_BYTES")
    if raw:
        try:
            value = int(raw)
        except ValueError:
            value = 0
        if value > 0:
            return value
    return 8 * 1024 * 1024


MAX_CANDIDATE_BYTES = _max_candidate_bytes()

TOP_LEVEL_START = re.compile(
    rb"(?:INSERT|PRAGMA|COMMIT|BEGIN|CREATE|DELETE|UPDATE|DROP|ALTER|"
    rb"REPLACE|ANALYZE|VACUUM|--)",
    re.IGNORECASE,
)


def parse_literal(text, pos):
    """Parse a SQLite string literal opening at text[pos].

    Returns the index just past the closing quote, or None when the
    literal never closes. A doubled '' inside is an escaped quote.
    """
    i = pos + 1
    while i < len(text):
        if text[i] == QUOTE:
            if text[i + 1 : i + 2] == b"'":
                i += 2
                continue
            return i + 1
        i += 1
    return None


def skip_value(text, pos):
    """Skip one VALUES() element starting at pos.

    Returns the index of the top-level comma or closing paren that
    follows the value, or None when the value does not parse.
    """
    n = len(text)
    while pos < n and text[pos] in SPACE:
        pos += 1
    if pos >= n:
        return None
    if text[pos] == QUOTE:
        end = parse_literal(text, pos)
        if end is None:
            return None
        pos = end
    else:
        depth = 0
        while pos < n:
            c = text[pos]
            if c == 0x28:  # (
                depth += 1
            elif c == 0x29:  # )
                if depth == 0:
                    break
                depth -= 1
            elif c == COMMA and depth == 0:
                break
            pos += 1
    while pos < n and text[pos] in SPACE:
        pos += 1
    return pos


def repair_statement(core):
    """Repair one INSERT INTO sqlite_schema statement (no newline).

    Returns the statement unchanged unless its final SQL literal is
    verifiably mis-escaped; then returns it with the literal's quotes
    doubled.
    """
    stripped = core.lstrip()
    if not stripped.startswith(SCHEMA_INSERT):
        return core
    lead = core[: len(core) - len(stripped)]
    text = stripped
    vpos = text.find(b"VALUES(")
    if vpos < 0:
        return core
    pos = vpos + len(b"VALUES(")
    # The final value is the schema SQL; skip the four values before
    # it (type, name, tbl_name, rootpage), each followed by a comma.
    for _ in range(4):
        pos = skip_value(text, pos)
        if pos is None or pos >= len(text) or text[pos] != COMMA:
            return core
        pos += 1
    while pos < len(text) and text[pos] in SPACE:
        pos += 1
    if pos >= len(text) or text[pos] != QUOTE:
        return core
    end = parse_literal(text, pos)
    if end is not None and text[end:] == b");":
        return core  # a valid literal exactly as emitted: untouched
    if not text.endswith(STATEMENT_END):
        return core
    sql = text[pos + 1 : -len(STATEMENT_END)]
    fixed = text[: pos + 1] + sql.replace(b"'", b"''") + text[-len(STATEMENT_END) :]
    # Emit the rewrite only if it now parses as intended.
    end = parse_literal(fixed, pos)
    if end is None or fixed[end:] != b");":
        return core
    return lead + fixed


def repair_chunk(chunk):
    """Repair one buffered statement, preserving its trailing newline."""
    newline = b""
    core = chunk
    if core.endswith(b"\n"):
        core, newline = core[:-1], b"\n"
        if core.endswith(b"\r"):
            core, newline = core[:-1], b"\r\n"
    return repair_statement(core) + newline


def _next_line_starts_new(next_line):
    """Whether next_line begins a new top-level statement (or is EOF).

    The lookahead half of ends_statement(), shared with pass-through
    mode: there the current line must never be parsed standalone --
    an interior line of an over-cap statement can itself parse as a
    complete schema INSERT while the outer literal is still open.
    """
    if next_line is None:
        return True
    return bool(
        next_line.lstrip().startswith(SCHEMA_INSERT) or TOP_LEVEL_START.match(next_line)
    )


def ends_statement(chunk, next_line):
    """Whether the buffered chunk (last line ends in ``');``) is complete.

    A valid literal closing exactly at the chunk end is definitive.
    Otherwise the chunk may be a mis-escaped statement (unparseable by
    design), so it ends only where a new top-level statement follows,
    or at EOF (next_line is None).
    """
    text = chunk.rstrip(b"\r\n").lstrip()
    if text.startswith(SCHEMA_INSERT):
        pos = _final_literal_start(text)
        if pos is not None:
            end = parse_literal(text, pos)
            if end is not None and text[end:] == b");":
                return True
    return _next_line_starts_new(next_line)


def _final_literal_start(text):
    """Index of the opening quote of the final VALUES() literal, or None."""
    vpos = text.find(b"VALUES(")
    if vpos < 0:
        return None
    pos = vpos + len(b"VALUES(")
    for _ in range(4):
        pos = skip_value(text, pos)
        if pos is None or pos >= len(text) or text[pos] != COMMA:
            return None
        pos += 1
    while pos < len(text) and text[pos] in SPACE:
        pos += 1
    if pos >= len(text) or text[pos] != QUOTE:
        return None
    return pos


class _LiteralTracker:
    """Streaming SQL string-literal state for a pass-through candidate.

    Oracle: a correctly escaped statement -- the kind whose end the
    buffered test in ends_statement() recognises from the statement
    head, which pass-through no longer holds. Feeding the statement's
    bytes in order tracks whether the scan is inside a string
    literal: a '' pair inside a literal is an escaped quote, a lone
    ' closes it. The state is O(1) -- the over-cap statement itself
    is never retained (#6525) -- and it recognises the statement's
    end from the statement's own bytes, independently of the next
    line (which may be blank, defeating the top-level fallback in
    ends_statement()).
    """

    def __init__(self):
        self.in_literal = False
        self._pending_quote = False

    def feed(self, data):
        for byte in data:
            if self._pending_quote:
                self._pending_quote = False
                if byte == QUOTE:
                    continue  # '' inside a literal: an escaped quote
                self.in_literal = False
            if self.in_literal:
                if byte == QUOTE:
                    self._pending_quote = True
            elif byte == QUOTE:
                self.in_literal = True

    @property
    def outside_literal(self):
        return not self.in_literal and not self._pending_quote


class _BoundaryTracker:
    """Streaming top-level statement-boundary state for the whole dump.

    Oracle: SQLite lexical structure. Feeding the dump's bytes in
    order tracks single-quoted literals (a doubled '' is an escaped
    quote), double-quoted and backtick-quoted identifiers/strings
    (doubled-quote escape), bracket-quoted identifiers, ``--`` line
    comments and ``/* */`` block comments. ``at_boundary`` is true
    only when the scan is outside all of those and the last
    significant byte was a statement-terminating ``;`` (or the
    start of input). A schema INSERT is a repair candidate only
    when its line begins at a boundary (#24338): the same line
    inside a previous statement's multiline literal is that
    statement's data. The state is O(1); bytes are never retained.
    """

    _QUOTES = {0x27: "sq", 0x22: "dq", 0x60: "bt"}  # ' " `

    def __init__(self):
        self.at_boundary = True
        self._mode = None  # sq | dq | bt | bracket | line | block
        self._quote_char = 0
        self._quote_pending = False
        self._dash_pending = False
        self._slash_pending = False
        self._star_pending = False

    def feed(self, data):
        for byte in data:
            self._feed_byte(byte)

    def _outside(self, byte):
        """Process one byte known to be outside any quote/comment."""
        if self._dash_pending:
            self._dash_pending = False
            if byte == 0x2D:  # -
                self._mode = "line"
                return
            self.at_boundary = False  # the '-' was an operator
        if self._slash_pending:
            self._slash_pending = False
            if byte == 0x2A:  # *
                self._mode = "block"
                return
            self.at_boundary = False  # the '/' was an operator
        if byte == 0x2D:  # -
            self._dash_pending = True
        elif byte == 0x2F:  # /
            self._slash_pending = True
        elif byte == 0x3B:  # ;
            self.at_boundary = True
        elif byte in self._QUOTES:
            self._mode = self._QUOTES[byte]
            self._quote_char = byte
            self.at_boundary = False
        elif byte == 0x5B:  # [
            self._mode = "bracket"
            self.at_boundary = False
        elif byte not in SPACE:
            self.at_boundary = False

    def _feed_byte(self, byte):
        if self._quote_pending:
            self._quote_pending = False
            if byte == self._quote_char:
                return  # doubled quote inside the quote: escaped
            self._mode = None  # the quote closed; reprocess byte
        elif self._mode in ("sq", "dq", "bt"):
            if byte == self._quote_char:
                self._quote_pending = True
            return
        elif self._mode == "bracket":
            if byte == 0x5D:  # ]
                self._mode = None
            return
        elif self._mode == "line":
            if byte == 0x0A:  # \n
                self._mode = None
            return
        elif self._mode == "block":
            if self._star_pending:
                self._star_pending = False
                if byte == 0x2F:  # /
                    self._mode = None
                    return
                if byte != 0x2A:  # *
                    return
            if byte == 0x2A:  # *
                self._star_pending = True
            return
        self._outside(byte)


def main():
    out = sys.stdout.buffer
    buffered = None
    buffered_bytes = 0
    passthrough = False
    tracker = None
    boundary = _BoundaryTracker()
    lines = iter(sys.stdin.buffer)
    line = next(lines, None)
    while line is not None:
        next_line = next(lines, None)
        if passthrough:
            # The rest of an over-cap candidate streams through
            # unchanged; only its end is still recognised, so the
            # statement after it is processed normally. The end is
            # recognised from the statement's own bytes (the literal
            # tracker) or from the next line starting a new statement
            # -- never by parsing the current line standalone: an
            # interior line can itself parse as a complete schema
            # INSERT while the outer literal is still open.
            out.write(line)
            out.flush()
            tracker.feed(line)
            boundary.feed(line)
            if line.rstrip(b"\r\n").endswith(STATEMENT_END) and (
                tracker.outside_literal or _next_line_starts_new(next_line)
            ):
                passthrough = False
                tracker = None
        elif buffered is not None:
            buffered.append(line)
            buffered_bytes += len(line)
            if buffered_bytes > MAX_CANDIDATE_BYTES:
                # Over the cap: flush what was buffered unchanged
                # and stream the rest of the statement (#6525) --
                # unless the cap-crossing line itself terminates
                # the candidate: then the statement is complete
                # (flushed whole, unrepaired like any over-cap
                # statement) and the next statement must still be
                # processed normally, not streamed through.
                chunk = b"".join(buffered)
                for part in buffered:
                    out.write(part)
                out.flush()
                boundary.feed(chunk)
                buffered = None
                buffered_bytes = 0
                if not (
                    line.rstrip(b"\r\n").endswith(STATEMENT_END)
                    and ends_statement(chunk, next_line)
                ):
                    passthrough = True
                    tracker = _LiteralTracker()
                    tracker.feed(chunk)
            elif line.rstrip(b"\r\n").endswith(STATEMENT_END):
                chunk = b"".join(buffered)
                if ends_statement(chunk, next_line):
                    out.write(repair_chunk(chunk))
                    boundary.feed(chunk)
                    buffered = None
                    buffered_bytes = 0
        elif boundary.at_boundary and line.lstrip().startswith(SCHEMA_INSERT):
            if line.rstrip(b"\r\n").endswith(STATEMENT_END) and ends_statement(
                line, next_line
            ):
                out.write(repair_chunk(line))
                boundary.feed(line)
            elif len(line) > MAX_CANDIDATE_BYTES:
                out.write(line)
                boundary.feed(line)
                passthrough = True
                tracker = _LiteralTracker()
                tracker.feed(line)
            else:
                buffered = [line]
                buffered_bytes = len(line)
        else:
            out.write(line)
            boundary.feed(line)
        line = next_line
    if buffered is not None:
        out.write(b"".join(buffered))
    out.flush()


if __name__ == "__main__":
    main()
