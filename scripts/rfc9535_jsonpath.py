#!/usr/bin/env python3
"""RFC 9535 JSONPath parser/evaluator conformance subset (#25958).

Pure-stdlib evaluator covering: root $, child .name / ['name'] with
exact Unicode-scalar member comparison (no normalization, so a composed
and a decomposed spelling are different members), [index] incl.
negative, [*] wildcard, .. recursive descent, [start:end:step] slices,
unions, and filter selectors [?(...)] with @ / $ queries, existence,
comparisons, && || ! parentheses, and the five IANA function
extensions length / count / match / search / value. Results carry
Normalized Paths ($['a'][0]) with RFC 9535 string escaping.
match/search use Python re as the I-Regexp stand-in (full / partial).
"""

from __future__ import annotations

import re

NOTHING = object()  # RFC 9535 Nothing (absent function result)


class JsonPathError(ValueError):
    pass


def normalized_name(name: str) -> str:
    out = []
    for ch in name:
        if ch == "'":
            out.append("\\'")
        elif ch == "\\":
            out.append("\\\\")
        elif ord(ch) < 0x20:
            out.append(f"\\u{ord(ch):04x}")
        else:
            out.append(ch)
    return "['" + "".join(out) + "']"


# ---------------------------------------------------------------- parser
class _Parser:
    def __init__(self, text: str):
        self.s, self.i = text, 0

    def error(self, msg: str):
        raise JsonPathError(f"{msg} at {self.i} in {self.s!r}")

    def peek(self) -> str:
        return self.s[self.i] if self.i < len(self.s) else ""

    def take(self, ch: str) -> bool:
        if self.peek() == ch:
            self.i += 1
            return True
        return False

    def expect(self, ch: str):
        if not self.take(ch):
            self.error(f"expected {ch!r}")

    def ws(self):
        while self.peek() in (" ", "\t"):
            self.i += 1

    def parse_query(self):
        """Return list of segments; each is (descendant: bool, selectors)."""
        if self.peek() not in ("$", "@"):
            self.error("query must start with $ or @")
        root = self.peek()
        self.i += 1
        segments = []
        while self.i < len(self.s):
            if self.s.startswith("..", self.i):
                self.i += 2
                segments.append((True, self.parse_segment_body()))
            elif self.peek() == ".":
                self.i += 1
                if self.take("*"):
                    segments.append((False, [("wildcard",)]))
                else:
                    segments.append((False, [("name", self.parse_member_name())]))
            elif self.peek() == "[":
                segments.append((False, self.parse_bracketed()))
            else:
                break
        return root, segments

    def parse_segment_body(self):
        if self.take("*"):
            return [("wildcard",)]
        if self.peek() == "[":
            return self.parse_bracketed()
        return [("name", self.parse_member_name())]

    def parse_member_name(self) -> str:
        m = re.match(
            r"[A-Za-z_\u0080-\uffff][A-Za-z0-9_\u0080-\uffff]*", self.s[self.i :]
        )
        if not m:
            self.error("expected member name")
        self.i += m.end()
        return m.group(0)

    def parse_string(self) -> str:
        quote = self.peek()
        if quote not in ("'", '"'):
            self.error("expected string")
        self.i += 1
        out = []
        while True:
            ch = self.peek()
            if not ch:
                self.error("unterminated string")
            self.i += 1
            if ch == quote:
                return "".join(out)
            if ch == "\\":
                esc = self.peek()
                self.i += 1
                simple = {
                    "b": "\b",
                    "f": "\f",
                    "n": "\n",
                    "r": "\r",
                    "t": "\t",
                    "/": "/",
                    "\\": "\\",
                    "'": "'",
                    '"': '"',
                }
                if esc in simple:
                    out.append(simple[esc])
                elif esc == "u":
                    hex4 = self.s[self.i : self.i + 4]
                    if not re.fullmatch(r"[0-9a-fA-F]{4}", hex4):
                        self.error("bad \\u escape")
                    self.i += 4
                    code = int(hex4, 16)
                    if (
                        0xD800 <= code <= 0xDBFF
                        and self.s[self.i : self.i + 2] == "\\u"
                    ):
                        lo = int(self.s[self.i + 2 : self.i + 6], 16)
                        if 0xDC00 <= lo <= 0xDFFF:
                            self.i += 6
                            code = 0x10000 + ((code - 0xD800) << 10) + lo - 0xDC00
                    out.append(chr(code))
                else:
                    self.error(f"bad escape \\{esc}")
            elif ord(ch) < 0x20:
                self.error("control character in string")
            else:
                out.append(ch)

    def parse_int(self) -> int:
        m = re.match(r"-?(0|[1-9][0-9]*)", self.s[self.i :])
        if not m:
            self.error("expected integer")
        self.i += m.end()
        return int(m.group(0))

    def parse_bracketed(self):
        self.expect("[")
        selectors = []
        while True:
            self.ws()
            selectors.append(self.parse_selector())
            self.ws()
            if self.take(","):
                continue
            self.expect("]")
            return selectors

    def parse_selector(self):
        ch = self.peek()
        if ch in ("'", '"'):
            return ("name", self.parse_string())
        if ch == "*":
            self.i += 1
            return ("wildcard",)
        if ch == "?":
            self.i += 1
            return ("filter", self.parse_filter_or())
        # index or slice
        start = None
        if ch == "-" or ch.isdigit():
            start = self.parse_int()
            self.ws()
        if self.take(":"):
            self.ws()
            end = None
            if self.peek() == "-" or self.peek().isdigit():
                end = self.parse_int()
                self.ws()
            step = None
            if self.take(":"):
                self.ws()
                if self.peek() == "-" or self.peek().isdigit():
                    step = self.parse_int()
            return ("slice", start, end, step)
        if start is None:
            self.error("expected selector")
        return ("index", start)

    # filter expressions: or -> and -> unary -> basic
    def parse_filter_or(self):
        node = self.parse_filter_and()
        while True:
            self.ws()
            if self.s.startswith("||", self.i):
                self.i += 2
                node = ("or", node, self.parse_filter_and())
            else:
                return node

    def parse_filter_and(self):
        node = self.parse_filter_unary()
        while True:
            self.ws()
            if self.s.startswith("&&", self.i):
                self.i += 2
                node = ("and", node, self.parse_filter_unary())
            else:
                return node

    def parse_filter_unary(self):
        self.ws()
        if self.take("!") and not self.s.startswith("=", self.i):
            return ("not", self.parse_filter_unary())
        if self.take("("):
            node = self.parse_filter_or()
            self.ws()
            self.expect(")")
            return node
        return self.parse_filter_basic()

    def parse_filter_basic(self):
        self.ws()
        left = self.parse_comparable()
        self.ws()
        for op in ("==", "!=", "<=", ">=", "<", ">"):
            if self.s.startswith(op, self.i):
                self.i += len(op)
                self.ws()
                return ("cmp", op, left, self.parse_comparable())
        return ("test", left)

    def parse_comparable(self):
        ch = self.peek()
        if ch in ("'", '"'):
            return ("literal", self.parse_string())
        if ch in ("$", "@"):
            return ("query", self.parse_query())
        m = re.match(r"(length|count|match|search|value)\s*\(", self.s[self.i :])
        if m:
            name = m.group(1)
            self.i += m.end()
            args = []
            while True:
                self.ws()
                args.append(self.parse_comparable())
                self.ws()
                if self.take(","):
                    continue
                self.expect(")")
                break
            return ("func", name, args)
        m = re.match(
            r"-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?", self.s[self.i :]
        )
        if m:
            self.i += m.end()
            text = m.group(0)
            return (
                "literal",
                float(text) if any(c in text for c in ".eE") else int(text),
            )
        for word, val in (("true", True), ("false", False), ("null", None)):
            if self.s.startswith(word, self.i):
                self.i += len(word)
                return ("literal", val)
        self.error("expected comparable")


# ------------------------------------------------------------- evaluator
def _children(node, path):
    if isinstance(node, dict):
        for key, val in node.items():
            yield val, path + normalized_name(key)
    elif isinstance(node, list):
        for idx, val in enumerate(node):
            yield val, f"{path}[{idx}]"


def _descendants(node, path):
    yield node, path
    for val, p in _children(node, path):
        yield from _descendants(val, p)


def _apply_selector(sel, node, path, root):
    kind = sel[0]
    if kind == "name":
        if isinstance(node, dict) and sel[1] in node:  # exact scalar match
            yield node[sel[1]], path + normalized_name(sel[1])
    elif kind == "index":
        if isinstance(node, list):
            idx = sel[1] if sel[1] >= 0 else len(node) + sel[1]
            if 0 <= idx < len(node):
                yield node[idx], f"{path}[{idx}]"
    elif kind == "wildcard":
        yield from _children(node, path)
    elif kind == "slice":
        if isinstance(node, list):
            _, start, end, step = sel
            step = 1 if step is None else step
            if step != 0:
                for idx in range(*slice(start, end, step).indices(len(node))):
                    yield node[idx], f"{path}[{idx}]"
    elif kind == "filter":
        for val, p in _children(node, path):
            if _eval_filter(sel[1], val, root):
                yield val, p


def _eval_query(query, current, root):
    root_kind, segments = query
    nodes = [(root if root_kind == "$" else current, "$")]
    for descendant, selectors in segments:
        nxt = []
        for node, path in nodes:
            bases = _descendants(node, path) if descendant else [(node, path)]
            for base, base_path in bases:
                for sel in selectors:
                    nxt.extend(_apply_selector(sel, base, base_path, root))
        nodes = nxt
    return nodes


def _comparable_value(node, current, root):
    kind = node[0]
    if kind == "literal":
        return node[1]
    if kind == "query":
        found = _eval_query(node[1], current, root)
        return found[0][0] if len(found) == 1 else NOTHING
    if kind == "func":
        return _call_function(node[1], node[2], current, root)
    raise JsonPathError(f"bad comparable {kind}")


def _call_function(name, args, current, root):
    if name == "count":
        if len(args) != 1 or args[0][0] != "query":
            raise JsonPathError("count() takes one query")
        return len(_eval_query(args[0][1], current, root))
    values = [_comparable_value(a, current, root) for a in args]
    if name == "length":
        val = values[0]
        if isinstance(val, (str, list, dict)):
            return len(val)
        return NOTHING
    if name == "value":
        return values[0]
    if name in ("match", "search"):
        text, pattern = values
        if not isinstance(text, str) or not isinstance(pattern, str):
            return NOTHING
        try:
            hit = (
                re.fullmatch(pattern, text)
                if name == "match"
                else re.search(pattern, text)
            )
        except re.error:
            return NOTHING
        return hit is not None
    raise JsonPathError(f"unknown function {name}")


def _eval_filter(node, current, root) -> bool:
    kind = node[0]
    if kind == "or":
        return _eval_filter(node[1], current, root) or _eval_filter(
            node[2], current, root
        )
    if kind == "and":
        return _eval_filter(node[1], current, root) and _eval_filter(
            node[2], current, root
        )
    if kind == "not":
        return not _eval_filter(node[1], current, root)
    if kind == "test":
        operand = node[1]
        if operand[0] == "query":
            return len(_eval_query(operand[1], current, root)) > 0
        val = _comparable_value(operand, current, root)
        return val is not NOTHING and val is not False
    if kind == "cmp":
        _, op, left, right = node
        a = _comparable_value(left, current, root)
        b = _comparable_value(right, current, root)
        if a is NOTHING or b is NOTHING:
            # RFC 9535: == true only when both Nothing; != its negation;
            # ordering comparisons with Nothing are false.
            both = a is NOTHING and b is NOTHING
            return {"==": both, "!=": not both}.get(op, False)
        if isinstance(a, bool) != isinstance(b, bool):
            return op == "!="
        try:
            return {
                "==": a == b,
                "!=": a != b,
                "<": a < b,
                "<=": a <= b,
                ">": a > b,
                ">=": a >= b,
            }[op]
        except TypeError:
            return op == "!="
    raise JsonPathError(f"bad filter node {kind}")


def query(document, expression: str):
    """Evaluate expression; return [(value, normalized_path), ...]."""
    parser = _Parser(expression.strip())
    parsed = parser.parse_query()
    parser.ws()
    if parser.i != len(parser.s):
        parser.error("trailing characters")
    if parsed[0] != "$":
        raise JsonPathError("top-level query must start with $")
    return _eval_query(parsed, document, document)


def values(document, expression: str):
    return [v for v, _ in query(document, expression)]
