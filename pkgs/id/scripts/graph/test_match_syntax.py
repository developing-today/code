"""Independent pattern generation and rejection oracles for the MATCH profile."""

from itertools import product
import unittest

from match_syntax import Pattern, parse


class MatchSyntaxTests(unittest.TestCase):
    def test_generated_patterns(self):
        # Oracle: build a model and an independent serialization of each combination.
        arcs = [("-", "->", "out"), ("<-", "-", "in"), ("-", "-", "either"),
                ("~", "~", "undirected")]
        types = [("", None), (":LIKES", "LIKES"), (":`copy-of``β`", "copy-of`β")]
        values = [("TrUe", True), ("false", False), ("1", 1), ("-9007199254740991", -(2**53-1)),
                  ("9007199254740991", 2**53-1), ("''", ""), ("'A''B'", "A'B"),
                  (r'"a\\b\nc\"d"', 'a\\b\nc"d'), ("'x AND e.id=2 RETURN z'", "x AND e.id=2 RETURN z")]
        for arc, kind, scalar, limit in product(arcs, types, values, [1, 1000]):
            start, end, direction = arc
            suffix, relation = kind
            literal, value = scalar
            statement = (f"mAtCh (`Left`) {start}[e{suffix}]{end} (b)\n"
                         f"WHERE e.`user field` = {literal} aNd b.size = 0 "
                         f"ReTuRn Left, e.id, b.label LiMit {limit}")
            expected = Pattern("Left", "e", "b", relation, direction,
                               [("e", "user field", value), ("b", "size", 0)],
                               [("Left", "id"), ("e", "id"), ("b", "label")], limit)
            parsed = parse(statement)
            self.assertEqual(parsed, expected)
            self.assertIs(type(parsed.filters[0][2]), type(value))

    def test_defaults_and_complete_consumption(self):
        # Oracle: only optional whitespace may follow the query.
        base = "MATCH(a)-[e]->(b) RETURN a"
        self.assertEqual(parse(base + "\n"), Pattern("a", "e", "b", None, "out",
                                                    [], [("a", "id")], 100))
        for extra in [" ORDER BY a", ";", "; DELETE b", " LIMIT 2 LIMIT 3", " LIMIT 01",
                      " LIMIT 0", " LIMIT 1001", " LIMIT -1", ",", ",a.id", ",`a`",
                      " /* text */", " AS x", "\x00", " LIMIT 3.14"]:
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                parse(base + extra)

    def test_reject_out_of_profile(self):
        # Oracle: malformed, unbound and unsupported constructs cannot yield a pattern.
        base = "MATCH (a)-[e]->(b) "
        for bad in [None, b"", "", "CREATE (a)", "MATCH(a)-[e]->(a) RETURN e",
                    "MATCH(a)-[a]->(b) RETURN a", "MATCH(a)<-[e]->(b) RETURN a",
                    "MATCH(a)~[e]-(b) RETURN a", "MATCH(a)-[e:]-(b) RETURN a",
                    "MATCH(a)-[:R]-(b) RETURN a", "MATCH(a)-[e]-(b)-[f]-(c) RETURN a",
                    "MATCH(a)-[`a.b`]-(b) RETURN a.`b.c`, `a.b`.c",
                    base + "RETURN z", base + "RETURN A", base + "RETURN a.``",
                    base + "WHERE c.id = 1 RETURN e", base + "WHERE a = 1 RETURN e",
                    base + "WHERE a.size = 2 OR b.size = 3 RETURN e", base + "RETURN `a"]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                parse(bad)
        for literal in ["", "TRUE2", "0x20", "1.2", "1e2", "+1", "null", "b.label",
                        "'no end", r"'\q'", str(2**53), str(-(2**53)), "1"*6000]:
            with self.subTest(literal=literal[:20]), self.assertRaises(ValueError):
                parse(base + "WHERE a.size = " + literal + " RETURN e")

    def test_bounds(self):
        # Oracle: each pair differs only by one element or UTF-8 character.
        base = "MATCH (a)-[e]->(b) "
        cases = [(lambda n: base + "RETURN a.`" + "é"*n + "`", 64),
                 (lambda n: base + "WHERE a.x = '" + "é"*n + "' RETURN a", 2048),
                 (lambda n: base + "RETURN " + ",".join(f"a.k{i}" for i in range(n)), 32),
                 (lambda n: base + "WHERE " + " AND ".join(["e.x=0"]*n) + " RETURN e", 16),
                 (lambda n: base + "RETURN a" + " "*n, 16384-len(base)-len("RETURN a"))]
        for build, maximum in cases:
            parse(build(maximum))
            with self.subTest(maximum=maximum), self.assertRaises(ValueError):
                parse(build(maximum + 1))

    def test_direct_pattern_boundary(self):
        # Boundary oracle (#23450): non-Pattern objects and empty returns
        # fail closed as ValueError, never AttributeError / {} rows.
        import patterns
        for bad in (None, 123, "x", {}, object()):
            with self.subTest(bad=repr(bad)), self.assertRaises(ValueError):
                patterns._validate_pattern(bad)
        empty = Pattern("a", "e", "b", None, "out", [], [], 100)
        with self.assertRaises(ValueError):
            patterns._validate_pattern(empty)
        patterns._validate_pattern(
            Pattern("a", "e", "b", None, "out", [], [("a", "id")], 100))

    def test_duplicate_filters_and_surrogates_refused(self):
        # Oracle (#23506): contradictory filters on one field refused;
        # unencodable text is the parser's ValueError.
        parse("MATCH (a)-[e]->(b) WHERE a.x = 1 AND b.x = 2 RETURN a")
        parse("MATCH (a)-[e]->(b) WHERE a.x = 1 AND a.x = 1 RETURN a")
        for bad in ("MATCH (a)-[e]->(b) WHERE a.x = 1 AND a.x = 2 RETURN a",
                    "MATCH (a)-[e]->(b) WHERE a.x = TRUE AND a.x = 1 RETURN a",
                    "MATCH (a)-[e]->(b) WHERE a.x = '\ud800' RETURN a"):
            with self.assertRaises(ValueError) as caught:
                parse(bad)
            self.assertNotIsInstance(caught.exception, UnicodeEncodeError)

    def test_padded_and_control_identifiers_are_refused(self):
        # Oracle (#23666): padded/control variable, relation and field
        # spellings fail closed; internal spaces stay valid.
        for bad in ("MATCH (` a`)-[e:near]->(b) RETURN a.id",
                    "MATCH (a)-[e:` near `]->(b) RETURN a.id",
                    "MATCH (a)-[e:near]->(b) RETURN a.` id `",
                    "MATCH (a)-[e:`near\x01`]->(b) RETURN a.id",
                    "MATCH (a)-[e:near]->(b) RETURN a.`id\x00x`"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                parse(bad)
        self.assertEqual(
            parse("MATCH (a)-[e:`user field`]->(b) RETURN a.id").relation,
            "user field")
        import patterns
        good = parse("MATCH (a)-[e:near]->(b) RETURN a.id")
        for mutate in ({"left": " a"}, {"relation": "near "},
                       {"relation": "near\x01"},
                       {"returns": [("a", " id")]}):
            bad = Pattern(**{**good.__dict__, **mutate})
            with self.subTest(mutate=mutate), self.assertRaises(ValueError):
                patterns._validate_pattern(bad)
