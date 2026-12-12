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

WRITABLE_SCHEMA = re.compile(
    rb"\s*PRAGMA\s+writable_schema\s*=\s*(ON|OFF|TRUE|FALSE|1|0)\s*\Z",
    re.IGNORECASE,
)


class _SQLScanner:
    """Track SQL statement boundaries without retaining the dump.

    A repair candidate is eligible only at a statement boundary and
    inside writable_schema scope. Quoted values and SQL comments can
    span lines, so line prefixes alone are not enough to identify a
    schema INSERT.
    """

    def __init__(self):
        self.quote = None
        self.bracket_quote = False
        self.line_comment = False
        self.block_comment = False
        self.statement_has_code = False
        self.statement_prefix = bytearray()
        self.writable_schema = False

    @property
    def at_statement_start(self):
        return (
            not self.statement_has_code
            and self.quote is None
            and not self.bracket_quote
            and not self.block_comment
        )

    def _record(self, byte):
        if len(self.statement_prefix) < 512:
            self.statement_prefix.append(byte)

    def _end_statement(self):
        match = WRITABLE_SCHEMA.fullmatch(bytes(self.statement_prefix))
        if match:
            self.writable_schema = match.group(1).upper() in (b"ON", b"TRUE", b"1")
        self.statement_prefix.clear()
        self.statement_has_code = False

    def finish_external_statement(self):
        """Reset after a buffered candidate consumed one whole statement."""
        self.quote = None
        self.bracket_quote = False
        self.line_comment = False
        self.block_comment = False
        self._end_statement()

    def feed(self, data):
        i = 0
        while i < len(data):
            byte = data[i]
            following = data[i + 1 : i + 2]
            if self.line_comment:
                if byte in (0x0A, 0x0D):  # newline
                    self.line_comment = False
                i += 1
                continue
            if self.block_comment:
                if byte == 0x2A and following == b"/":  # */
                    self.block_comment = False
                    i += 2
                else:
                    i += 1
                continue
            if self.bracket_quote:
                if byte == 0x5D:  # ]
                    self.bracket_quote = False
                i += 1
                continue
            if self.quote is not None:
                if byte == self.quote:
                    if following == bytes((self.quote,)):
                        i += 2
                        continue
                    self.quote = None
                i += 1
                continue
            if byte == 0x2D and following == b"-":  # -- line comment
                self.line_comment = True
                i += 2
                continue
            if byte == 0x2F and following == b"*":  # /* block comment */
                self.block_comment = True
                i += 2
                continue
            if byte in (0x27, 0x22, 0x60):  # ', ", `
                self.statement_has_code = True
                self._record(byte)
                self.quote = byte
                i += 1
                continue
            if byte == 0x5B:  # SQLite's [identifier] quoting
                self.statement_has_code = True
                self.bracket_quote = True
                i += 1
                continue
            if byte == 0x3B:  # ; outside strings/comments
                self._end_statement()
                i += 1
                continue
            if byte not in SPACE:
                self.statement_has_code = True
            self._record(byte)
            i += 1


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


def main():
    out = sys.stdout.buffer
    buffered = None
    buffered_bytes = 0
    passthrough = False
    tracker = None
    scanner = _SQLScanner()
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
            if line.rstrip(b"\r\n").endswith(STATEMENT_END) and (
                tracker.outside_literal or _next_line_starts_new(next_line)
            ):
                passthrough = False
                tracker = None
                scanner.finish_external_statement()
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
                buffered = None
                buffered_bytes = 0
                if not (
                    line.rstrip(b"\r\n").endswith(STATEMENT_END)
                    and ends_statement(chunk, next_line)
                ):
                    passthrough = True
                    tracker = _LiteralTracker()
                    tracker.feed(chunk)
                else:
                    scanner.finish_external_statement()
            elif line.rstrip(b"\r\n").endswith(STATEMENT_END):
                chunk = b"".join(buffered)
                if ends_statement(chunk, next_line):
                    out.write(repair_chunk(chunk))
                    buffered = None
                    buffered_bytes = 0
                    scanner.finish_external_statement()
            # Buffered candidate bytes belong to one already identified
            # top-level statement; do not feed its deliberately malformed
            # quoting back into the global lexical scanner.
        elif line.lstrip().startswith(SCHEMA_INSERT):
            if scanner.at_statement_start and scanner.writable_schema and line.rstrip(
                b"\r\n"
            ).endswith(STATEMENT_END) and ends_statement(line, next_line):
                out.write(repair_chunk(line))
                scanner.finish_external_statement()
            elif len(line) > MAX_CANDIDATE_BYTES:
                out.write(line)
                if scanner.at_statement_start and scanner.writable_schema:
                    passthrough = True
                    tracker = _LiteralTracker()
                    tracker.feed(line)
                else:
                    scanner.feed(line)
            elif scanner.at_statement_start and scanner.writable_schema:
                buffered = [line]
                buffered_bytes = len(line)
            else:
                out.write(line)
                scanner.feed(line)
        else:
            out.write(line)
            scanner.feed(line)
        line = next_line
    if buffered is not None:
        out.write(b"".join(buffered))
    out.flush()


if __name__ == "__main__":
    main()
