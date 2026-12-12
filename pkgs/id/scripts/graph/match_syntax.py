"""Parse one bounded, read-only property graph pattern. No expression evaluation."""

from dataclasses import dataclass
import re

_NAME = re.compile(r"[A-Za-z_][A-Za-z_0-9]*")
_INTEGER = re.compile(r"-?(?:0|[1-9][0-9]*)(?![A-Za-z_0-9])")
_MAX_INTEGER = 2**53 - 1
_MAX_QUERY = 16 << 10


@dataclass
class Pattern:
    left: str
    edge: str
    right: str
    relation: str | None
    direction: str
    filters: list[tuple[str, str, str | bool | int]]
    returns: list[tuple[str, str]]
    limit: int


class _Reader:
    def __init__(self, text):
        self.text = text
        self.pos = 0

    def error(self, message):
        raise ValueError(f"MATCH at character {self.pos + 1}: {message}")

    def skip(self):
        while self.pos < len(self.text) and self.text[self.pos] in " \t\n\r":
            self.pos += 1

    def take(self, symbol):
        self.skip()
        if self.text.startswith(symbol, self.pos):
            self.pos += len(symbol)
            return True
        return False

    def expect(self, symbol):
        if not self.take(symbol):
            self.error(f"expected {symbol}")

    def keyword(self, word):
        self.skip()
        token = _NAME.match(self.text, self.pos)
        if token and token.group().upper() == word:
            self.pos = token.end()
            return True
        return False

    def quoted(self):
        delimiter = self.text[self.pos]
        self.pos += 1
        out = []
        escapes = {"n": "\n", "r": "\r", "t": "\t", "\\": "\\", "'": "'", '"': '"'}
        while self.pos < len(self.text):
            char = self.text[self.pos]
            self.pos += 1
            if char == delimiter:
                if not self.text.startswith(delimiter, self.pos):
                    return "".join(out)
                self.pos += 1
            elif char == "\\" and delimiter != "`":
                if self.pos == len(self.text) or self.text[self.pos] not in escapes:
                    self.error("invalid string escape")
                char = escapes[self.text[self.pos]]
                self.pos += 1
            out.append(char)
        self.error("unterminated quoted token")

    def name(self):
        self.skip()
        if self.text.startswith("`", self.pos):
            name = self.quoted()
        else:
            token = _NAME.match(self.text, self.pos)
            if not token:
                self.error("expected an identifier")
            name = token.group()
            self.pos = token.end()
        # Exact spelling (#23666): internal spaces are supported, but
        # padded/control spellings are lookalike keys, never identifiers.
        if not name or name != name.strip() or not name.isprintable() \
                or len(name.encode()) > 128:
            self.error("expected a nonblank identifier of at most 128 bytes")
        return name

    def integer(self):
        self.skip()
        token = _INTEGER.match(self.text, self.pos)
        if not token or len(token.group()) > 17:
            self.error("expected a safe integer")
        value = int(token.group())
        if abs(value) > _MAX_INTEGER:
            self.error("expected a safe integer")
        self.pos = token.end()
        return value

    def scalar(self):
        self.skip()
        if self.text.startswith(("'", '"'), self.pos):
            value = self.quoted()
            if len(value.encode()) > 4096:
                self.error("string exceeds 4096 bytes")
            return value
        if self.keyword("TRUE"):
            return True
        if self.keyword("FALSE"):
            return False
        return self.integer()

    def node(self):
        self.expect("(")
        name = self.name()
        self.expect(")")
        return name

    def field(self, bound, *, shorthand=False):
        name = self.name()
        if name not in bound:
            self.error("unbound variable")
        if self.take("."):
            return name, self.name()
        if shorthand:
            return name, "id"
        self.error("expected a field after the variable")


def parse(text: str) -> Pattern:
    """Parse MATCH (a)-[e:TYPE]->(b) [WHERE ...] RETURN ... [LIMIT n]."""
    if not isinstance(text, str) or len(text) > _MAX_QUERY:
        raise ValueError("expected a MATCH query of at most 16 KiB")
    try:
        size = len(text.encode())
    except UnicodeEncodeError:
        raise ValueError("expected a MATCH query of at most 16 KiB") from None
    if size > _MAX_QUERY:
        raise ValueError("expected a MATCH query of at most 16 KiB")
    r = _Reader(text)
    if not r.keyword("MATCH"):
        r.error("expected MATCH")
    left = r.node()
    if r.take("<-"):
        direction = "in"
    elif r.take("~"):
        direction = "undirected"
    else:
        r.expect("-")
        direction = "either"
    r.expect("[")
    edge = r.name()
    relation = r.name() if r.take(":") else None
    r.expect("]")
    if direction == "either" and r.take("->"):
        direction = "out"
    else:
        r.expect("~" if direction == "undirected" else "-")
    right = r.node()
    bound = {left, edge, right}
    if len(bound) != 3:
        r.error("expected three distinct variables")

    filters = []
    if r.keyword("WHERE"):
        while True:
            if len(filters) == 16:
                r.error("at most 16 filters")
            name, field = r.field(bound)
            r.expect("=")
            value = r.scalar()
            if any((name, field) == (seen_name, seen_field)
                   and (type(value) is not type(seen_value) or value != seen_value)
                   for seen_name, seen_field, seen_value in filters):
                r.error("contradictory filter field")
            filters.append((name, field, value))
            if not r.keyword("AND"):
                break
    if not r.keyword("RETURN"):
        r.error("expected RETURN")
    outputs = set()
    returns = []
    while True:
        if len(returns) == 32:
            r.error("at most 32 return fields")
        name, field = r.field(bound, shorthand=True)
        output = f"{name}.{field}"
        if output in outputs:
            r.error("duplicate return field")
        outputs.add(output)
        returns.append((name, field))
        if not r.take(","):
            break
    limit = r.integer() if r.keyword("LIMIT") else 100
    if not 1 <= limit <= 1000:
        r.error("expected LIMIT between 1 and 1000")
    r.skip()
    if r.pos != len(text):
        r.error("unexpected trailing input")
    return Pattern(left, edge, right, relation, direction, filters, returns, limit)
