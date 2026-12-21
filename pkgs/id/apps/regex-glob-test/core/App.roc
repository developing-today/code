import kit.Commands
import kit.Panel

App := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

## A parsed pattern. Regular expressions and globs both become a `Node`,
## which compiles to one small backtracking program.
Node := [
    Empty,
    Lit(U8),
    OneOf(Class, Str),
    Start,
    End,
    Edge(Bool),
    Group(U64, Node),
    Concat(List(Node)),
    Alt(List(Node)),
    Repeat(Node, U64, U64, Bool),
]

ByteSpan : { lo : U8, hi : U8 }

## A set of bytes: the listed ranges, or every byte outside them.
Class : { ranges : List(ByteSpan), negate : Bool }

Inst : [Test(Class), Split(U64, U64), Jump(U64), Save(U64), AtStart, AtEnd, AtEdge(Bool), Done, Fail]

Job : [Visit(U64, U64), Undo(U64, U64)]

Parsed : { node : Node, at : U64, groups : U64 }

Problem : { at : U64, why : Str }

## `lines` holds the last result and `command` the input that made it.
Model : { lines : List(Str), command : Str, message : Str, ok : Bool }

title = "Regex & Glob Tester"
app_id = "regex-glob-test"
help = "Enter match, a pattern and the text to search, like match ^(\\w+)@(\\w+)\\.com$ sam@mail.com. Enter glob, a pattern and up to 10 paths, like glob *.roc main.roc main.rs. Enter explain and a pattern to read it in plain words. Words are split on spaces, so write \\s for a space inside a pattern."

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 200) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 200 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Offsets count bytes from 0, and the end offset is not included. Runs of spaces in the text count as one space. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

init : U64 -> Model
init = |_seed| { lines: [], command: "", message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["match", "^(\\w+)@(\\w+)\\.com$", "sam@mail.com"])

fail : Model, Str -> Model
fail = |model, message| { ..model, ok: Bool.False, message }

done : List(Str), List(Str), Str -> Model
done = |words, result, message| { lines: result, command: Str.join_with(words, " "), ok: Bool.True, message }

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "match" => regex_match(model, words)
    "glob" => glob(model, words)
    "explain" => explain_command(model, words)
    _ => fail(model, help)
}

regex_match : Model, List(Str) -> Model
regex_match = |model, words| {
    pattern = arg(words, 1)
    if List.len(words) < 2 {
        fail(model, "Enter a pattern and the text to search, like match a+ banana")
    } else {
        match parse(pattern) {
            Err(problem) => fail(model, problem_message("Pattern", problem))
            Ok(parsed) => done(words, match_lines(parsed, pattern, Str.join_with(List.drop_first(words, 2), " ")), "Offsets count bytes from 0, and the end offset is not included.")
        }
    }
}

glob : Model, List(Str) -> Model
glob = |model, words| {
    pattern = arg(words, 1)
    paths = List.drop_first(words, 2)
    count = List.len(paths)
    if count == 0 {
        fail(model, "Enter a glob and at least one path, like glob *.roc main.roc main.rs")
    } else if count > 10 {
        fail(model, "Test at most 10 paths at once.")
    } else {
        match glob_node(pattern) {
            Err(problem) => fail(model, problem_message("Glob", problem))
            Ok(node) => {
                prog = assemble(node)
                hits = List.count_if(paths, |path| globbed(prog, path))
                verdicts = List.map(paths, |path| if globbed(prog, path) { "${path} matches ${pattern}" } else { "${path} does not match ${pattern}" })
                noun = if count == 1 { "path" } else { "paths" }
                done(words, verdicts, "${hits.to_str()} of ${count.to_str()} ${noun} matched. * and ? stay inside one folder, and ** crosses folders.")
            }
        }
    }
}

explain_command : Model, List(Str) -> Model
explain_command = |model, words| {
    pattern = arg(words, 1)
    if List.len(words) != 2 {
        fail(model, "Enter explain and one pattern, like explain ^(\\w+)@(\\w+)\\.com$")
    } else {
        match parse(pattern) {
            Err(problem) => fail(model, problem_message("Pattern", problem))
            Ok(parsed) => done(words, List.concat(["${pattern} means:"], capped(explain(parsed.node, 0))), "A pattern can match anywhere in the text unless ^ or $ anchors it.")
        }
    }
}

problem_message : Str, Problem -> Str
problem_message = |kind, problem| "${kind} problem at character ${(problem.at + 1).to_str()}: ${problem.why}"

## At most 30 explanation lines, so one pattern cannot flood the panel.
capped : List(Str) -> List(Str)
capped = |rows| {
    count = List.len(rows)
    if count <= 30 {
        rows
    } else {
        List.append(List.take_first(rows, 29), "... and ${(count - 29).to_str()} more lines")
    }
}

# ---- Byte sets --------------------------------------------------------------

digit : Class
digit = { ranges: [{ lo: 48, hi: 57 }], negate: Bool.False }

word : Class
word = { ranges: [{ lo: 48, hi: 57 }, { lo: 65, hi: 90 }, { lo: 95, hi: 95 }, { lo: 97, hi: 122 }], negate: Bool.False }

space : Class
space = { ranges: [{ lo: 9, hi: 13 }, { lo: 32, hi: 32 }], negate: Bool.False }

dot : Class
dot = { ranges: [{ lo: 10, hi: 10 }], negate: Bool.True }

any_byte : Class
any_byte = { ranges: [{ lo: 0, hi: 255 }], negate: Bool.False }

not_slash : Class
not_slash = { ranges: [{ lo: 47, hi: 47 }], negate: Bool.True }

flip : Class -> Class
flip = |class| { ..class, negate: !class.negate }

test_class : Class, U8 -> Bool
test_class = |class, b| List.any(class.ranges, |r| b >= r.lo and b <= r.hi) != class.negate

is_word : U8 -> Bool
is_word = |b| test_class(word, b)

is_alnum : U8 -> Bool
is_alnum = |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122)

byte : List(U8), U64 -> U8
byte = |bytes, at| List.get(bytes, at) ?? 0

## True when `at` is inside `bytes` and holds `b`.
is_at : List(U8), U64, U8 -> Bool
is_at = |bytes, at, b| at < List.len(bytes) and byte(bytes, at) == b

show_byte : U8 -> Str
show_byte = |b| Str.from_utf8_lossy([b])

# ---- Regular expression parser ----------------------------------------------

forever : U64
forever = 1000000

max_steps : U64
max_steps = 2000

parse : Str -> Try({ node : Node, groups : U64 }, Problem)
parse = |pattern| {
    bytes = Str.to_utf8(pattern)
    parsed = parse_alt(bytes, 0, 0, 0)?
    if parsed.at < List.len(bytes) {
        Err({ at: parsed.at, why: "This ) has no matching (." })
    } else if size(parsed.node) > max_steps {
        Err({ at: 0, why: "The pattern expands to more than ${max_steps.to_str()} steps. Use smaller repeat counts." })
    } else {
        Ok({ node: parsed.node, groups: parsed.groups })
    }
}

parse_alt : List(U8), U64, U64, U64 -> Try(Parsed, Problem)
parse_alt = |bytes, at, groups, depth| {
    first = parse_concat(bytes, at, groups, depth, [])?
    more_choices(bytes, first, [first.node], depth)
}

more_choices : List(U8), Parsed, List(Node), U64 -> Try(Parsed, Problem)
more_choices = |bytes, last, choices, depth| {
    if is_at(bytes, last.at, 124) {
        next = parse_concat(bytes, last.at + 1, last.groups, depth, [])?
        more_choices(bytes, next, List.append(choices, next.node), depth)
    } else if List.len(choices) == 1 {
        Ok(last)
    } else {
        Ok({ node: Alt(choices), at: last.at, groups: last.groups })
    }
}

joined : List(Node) -> Node
joined = |items| {
    if List.len(items) == 0 {
        Empty
    } else if List.len(items) == 1 {
        List.first(items) ?? Empty
    } else {
        Concat(items)
    }
}

parse_concat : List(U8), U64, U64, U64, List(Node) -> Try(Parsed, Problem)
parse_concat = |bytes, at, groups, depth, items| {
    if at >= List.len(bytes) or byte(bytes, at) == 124 or byte(bytes, at) == 41 {
        Ok({ node: joined(items), at, groups })
    } else {
        atom = parse_atom(bytes, at, groups, depth)?
        repeated = parse_repeat(bytes, atom)?
        parse_concat(bytes, repeated.at, repeated.groups, depth, List.append(items, repeated.node))
    }
}

parse_atom : List(U8), U64, U64, U64 -> Try(Parsed, Problem)
parse_atom = |bytes, at, groups, depth| {
    b = byte(bytes, at)
    if b == 40 {
        parse_group(bytes, at, groups, depth)
    } else if b == 91 {
        parse_class(bytes, at, groups)
    } else if b == 46 {
        Ok({ node: OneOf(dot, "any character except a line break"), at: at + 1, groups })
    } else if b == 94 {
        Ok({ node: Start, at: at + 1, groups })
    } else if b == 36 {
        Ok({ node: End, at: at + 1, groups })
    } else if b == 92 {
        parse_escape(bytes, at, groups)
    } else if is_quantifier(b) {
        Err({ at, why: "Nothing comes before ${show_byte(b)} for it to repeat." })
    } else {
        Ok({ node: Lit(b), at: at + 1, groups })
    }
}

is_quantifier : U8 -> Bool
is_quantifier = |b| b == 42 or b == 43 or b == 63 or b == 123

parse_group : List(U8), U64, U64, U64 -> Try(Parsed, Problem)
parse_group = |bytes, at, groups, depth| {
    if depth >= 20 {
        Err({ at, why: "Groups nest more than 20 deep." })
    } else if is_at(bytes, at + 1, 63) {
        if is_at(bytes, at + 2, 58) {
            inner = parse_alt(bytes, at + 3, groups, depth + 1)?
            close_group(bytes, at, inner, 0)
        } else {
            Err({ at: at + 1, why: "Only (?: groups are supported after (?." })
        }
    } else if groups >= 9 {
        Err({ at, why: "Use at most 9 capturing groups." })
    } else {
        inner = parse_alt(bytes, at + 1, groups + 1, depth + 1)?
        close_group(bytes, at, inner, groups + 1)
    }
}

close_group : List(U8), U64, Parsed, U64 -> Try(Parsed, Problem)
close_group = |bytes, open_at, inner, number| {
    if is_at(bytes, inner.at, 41) {
        Ok({ node: Group(number, inner.node), at: inner.at + 1, groups: inner.groups })
    } else {
        Err({ at: open_at, why: "This ( is never closed." })
    }
}

parse_escape : List(U8), U64, U64 -> Try(Parsed, Problem)
parse_escape = |bytes, at, groups| {
    if at + 1 >= List.len(bytes) {
        Err({ at, why: "The pattern ends with a lone \\." })
    } else {
        e = byte(bytes, at + 1)
        match escape_node(e) {
            Ok(node) => Ok({ node, at: at + 2, groups })
            Err(_) => Err({ at, why: "\\${show_byte(e)} is not a supported escape." })
        }
    }
}

escape_node : U8 -> Try(Node, [Unknown])
escape_node = |e| {
    if e == 100 {
        Ok(OneOf(digit, "a digit (0-9)"))
    } else if e == 68 {
        Ok(OneOf(flip(digit), "any character that is not a digit"))
    } else if e == 119 {
        Ok(OneOf(word, "a word character (letter, digit or _)"))
    } else if e == 87 {
        Ok(OneOf(flip(word), "any character that is not a word character"))
    } else if e == 115 {
        Ok(OneOf(space, "a space character (space, tab or line break)"))
    } else if e == 83 {
        Ok(OneOf(flip(space), "any character that is not a space character"))
    } else if e == 98 {
        Ok(Edge(Bool.True))
    } else if e == 66 {
        Ok(Edge(Bool.False))
    } else if e == 110 {
        Ok(Lit(10))
    } else if e == 116 {
        Ok(Lit(9))
    } else if e == 114 {
        Ok(Lit(13))
    } else if is_alnum(e) {
        Err(Unknown)
    } else {
        Ok(Lit(e))
    }
}

parse_class : List(U8), U64, U64 -> Try(Parsed, Problem)
parse_class = |bytes, at, groups| {
    negate = is_at(bytes, at + 1, 94)
    first = if negate { at + 2 } else { at + 1 }
    if is_at(bytes, first, 93) {
        Err({ at, why: "Put at least one character between [ and ]." })
    } else {
        items = class_items(bytes, first, at, [])?
        source = Str.from_utf8_lossy(List.sublist(bytes, { start: at, len: items.next - at }))
        words = if negate { "one character not listed in ${source}" } else { "one character from ${source}" }
        Ok({ node: OneOf({ ranges: items.ranges, negate }, words), at: items.next, groups })
    }
}

## The members of a [ ] class up to and past its closing ].
class_items : List(U8), U64, U64, List(ByteSpan) -> Try({ ranges : List(ByteSpan), next : U64 }, Problem)
class_items = |bytes, at, open_at, ranges| {
    if at >= List.len(bytes) {
        Err({ at: open_at, why: "This [ is never closed." })
    } else if byte(bytes, at) == 93 {
        Ok({ ranges, next: at + 1 })
    } else {
        low = class_char(bytes, at, open_at)?
        match low.item {
            Shorthand(more) => class_items(bytes, low.next, open_at, List.concat(ranges, more))
            Single(lo) =>
                if is_at(bytes, low.next, 45) and low.next + 1 < List.len(bytes) and byte(bytes, low.next + 1) != 93 {
                    high = class_char(bytes, low.next + 1, open_at)?
                    match high.item {
                        Shorthand(_) => Err({ at: low.next + 1, why: "A range cannot end with \\d, \\w or \\s." })
                        Single(hi) =>
                            if hi < lo {
                                Err({ at, why: "The range ${show_byte(lo)}-${show_byte(hi)} goes backwards." })
                            } else {
                                class_items(bytes, high.next, open_at, List.append(ranges, { lo, hi }))
                            }
                    }
                } else {
                    class_items(bytes, low.next, open_at, List.append(ranges, { lo, hi: lo }))
                }
        }
    }
}

class_char : List(U8), U64, U64 -> Try({ item : [Single(U8), Shorthand(List(ByteSpan))], next : U64 }, Problem)
class_char = |bytes, at, open_at| {
    b = byte(bytes, at)
    if b != 92 {
        Ok({ item: Single(b), next: at + 1 })
    } else if at + 1 >= List.len(bytes) {
        Err({ at: open_at, why: "This [ is never closed." })
    } else {
        e = byte(bytes, at + 1)
        if e == 100 {
            Ok({ item: Shorthand(digit.ranges), next: at + 2 })
        } else if e == 119 {
            Ok({ item: Shorthand(word.ranges), next: at + 2 })
        } else if e == 115 {
            Ok({ item: Shorthand(space.ranges), next: at + 2 })
        } else if e == 110 {
            Ok({ item: Single(10), next: at + 2 })
        } else if e == 116 {
            Ok({ item: Single(9), next: at + 2 })
        } else if e == 114 {
            Ok({ item: Single(13), next: at + 2 })
        } else if is_alnum(e) {
            Err({ at, why: "\\${show_byte(e)} is not supported inside [ ]." })
        } else {
            Ok({ item: Single(e), next: at + 2 })
        }
    }
}

parse_repeat : List(U8), Parsed -> Try(Parsed, Problem)
parse_repeat = |bytes, atom| {
    at = atom.at
    if at >= List.len(bytes) {
        Ok(atom)
    } else {
        b = byte(bytes, at)
        if b == 42 {
            with_repeat(bytes, atom, at, at + 1, 0, forever)
        } else if b == 43 {
            with_repeat(bytes, atom, at, at + 1, 1, forever)
        } else if b == 63 {
            with_repeat(bytes, atom, at, at + 1, 0, 1)
        } else if b == 123 {
            counts = parse_counts(bytes, at)?
            with_repeat(bytes, atom, at, counts.next, counts.min, counts.max)
        } else {
            Ok(atom)
        }
    }
}

repeatable : Node -> Bool
repeatable = |node| match node {
    Start => Bool.False
    End => Bool.False
    Edge(_) => Bool.False
    _ => Bool.True
}

with_repeat : List(U8), Parsed, U64, U64, U64, U64 -> Try(Parsed, Problem)
with_repeat = |bytes, atom, op_at, at, min, max| {
    lazy = is_at(bytes, at, 63)
    next = if lazy { at + 1 } else { at }
    if !repeatable(atom.node) {
        Err({ at: op_at, why: "Nothing comes before ${show_byte(byte(bytes, op_at))} that can repeat." })
    } else if next < List.len(bytes) and is_quantifier(byte(bytes, next)) {
        Err({ at: next, why: "Two repeats in a row. Wrap the first in (?: ) to repeat it again." })
    } else {
        Ok({ node: Repeat(atom.node, min, max, !lazy), at: next, groups: atom.groups })
    }
}

## A {n}, {n,} or {n,m} count starting at the {.
parse_counts : List(U8), U64 -> Try({ min : U64, max : U64, next : U64 }, Problem)
parse_counts = |bytes, at| {
    bad = Err({ at, why: "Write a repeat count like {2}, {2,} or {2,5}." })
    low = digits(bytes, at + 1, 0, 0)
    if low.count == 0 {
        bad
    } else if is_at(bytes, low.next, 125) {
        check_counts(at, low.value, low.value, low.next + 1)
    } else if is_at(bytes, low.next, 44) {
        high = digits(bytes, low.next + 1, 0, 0)
        if !is_at(bytes, high.next, 125) {
            bad
        } else if high.count == 0 {
            check_counts(at, low.value, forever, high.next + 1)
        } else {
            check_counts(at, low.value, high.value, high.next + 1)
        }
    } else {
        bad
    }
}

check_counts : U64, U64, U64, U64 -> Try({ min : U64, max : U64, next : U64 }, Problem)
check_counts = |at, min, max, next| {
    if min > 100 or (max != forever and max > 100) {
        Err({ at, why: "Repeat counts go up to 100." })
    } else if max < min {
        Err({ at, why: "The count {${min.to_str()},${max.to_str()}} goes backwards." })
    } else {
        Ok({ min, max, next })
    }
}

digits : List(U8), U64, U64, U64 -> { value : U64, next : U64, count : U64 }
digits = |bytes, at, value, count| {
    b = byte(bytes, at)
    if at < List.len(bytes) and b >= 48 and b <= 57 and count < 4 {
        digits(bytes, at + 1, value * 10 + (b - 48).to_u64(), count + 1)
    } else {
        { value, next: at, count }
    }
}

## Program size, capped so nested counts cannot overflow.
size : Node -> U64
size = |node| match node {
    Empty => 0
    Lit(_) => 1
    OneOf(_, _) => 1
    Start => 1
    End => 1
    Edge(_) => 1
    Group(number, inner) => cap(size(inner) + (if number == 0 { 0 } else { 2 }))
    Concat(items) => List.fold(items, 0, |total, item| cap(total + size(item)))
    Alt(choices) => List.fold(choices, 0, |total, choice| cap(total + size(choice) + 2))
    Repeat(inner, min, max, _) => {
        one = size(inner)
        if max == forever { cap(min * one + one + 2) } else { cap(max * one + max - min) }
    }
}

cap : U64 -> U64
cap = |n| if n > 100000 { 100000 } else { n }

# ---- Globs ------------------------------------------------------------------

glob_node : Str -> Try(Node, Problem)
glob_node = |pattern| {
    bytes = Str.to_utf8(pattern)
    parsed = glob_items(bytes, 0, [], Bool.False)?
    Ok(Concat([Start, parsed.node, End]))
}

## Glob pieces up to the end, or inside { } up to the next , or }.
glob_items : List(U8), U64, List(Node), Bool -> Try({ node : Node, at : U64 }, Problem)
glob_items = |bytes, at, items, in_brace| {
    b = byte(bytes, at)
    if at >= List.len(bytes) or (in_brace and (b == 44 or b == 125)) {
        Ok({ node: joined(items), at })
    } else if b == 42 and is_at(bytes, at + 1, 42) {
        if is_at(bytes, at + 2, 47) {
            folders = Repeat(Concat([Repeat(OneOf(any_byte, "any characters"), 0, forever, Bool.True), Lit(47)]), 0, 1, Bool.True)
            glob_items(bytes, at + 3, List.append(items, folders), in_brace)
        } else {
            glob_items(bytes, at + 2, List.append(items, Repeat(OneOf(any_byte, "any characters"), 0, forever, Bool.True)), in_brace)
        }
    } else if b == 42 {
        glob_items(bytes, at + 1, List.append(items, Repeat(OneOf(not_slash, "any characters but /"), 0, forever, Bool.True)), in_brace)
    } else if b == 63 {
        glob_items(bytes, at + 1, List.append(items, OneOf(not_slash, "one character but /")), in_brace)
    } else if b == 91 {
        negate = is_at(bytes, at + 1, 33) or is_at(bytes, at + 1, 94)
        first = if negate { at + 2 } else { at + 1 }
        if is_at(bytes, first, 93) {
            Err({ at, why: "Put at least one character between [ and ]." })
        } else {
            members = class_items(bytes, first, at, [])?
            glob_items(bytes, members.next, List.append(items, OneOf({ ranges: members.ranges, negate }, "a listed character")), in_brace)
        }
    } else if b == 123 {
        if in_brace {
            Err({ at, why: "Braces inside braces are not supported." })
        } else {
            choices = glob_choices(bytes, at + 1, at, [])?
            glob_items(bytes, choices.at, List.append(items, choices.node), in_brace)
        }
    } else if b == 92 {
        if at + 1 >= List.len(bytes) {
            Err({ at, why: "The glob ends with a lone \\." })
        } else {
            glob_items(bytes, at + 2, List.append(items, Lit(byte(bytes, at + 1))), in_brace)
        }
    } else {
        glob_items(bytes, at + 1, List.append(items, Lit(b)), in_brace)
    }
}

glob_choices : List(U8), U64, U64, List(Node) -> Try({ node : Node, at : U64 }, Problem)
glob_choices = |bytes, at, open_at, choices| {
    choice = glob_items(bytes, at, [], Bool.True)?
    all = List.append(choices, choice.node)
    if is_at(bytes, choice.at, 44) {
        glob_choices(bytes, choice.at + 1, open_at, all)
    } else if is_at(bytes, choice.at, 125) {
        Ok({ node: Alt(all), at: choice.at + 1 })
    } else {
        Err({ at: open_at, why: "This { is never closed." })
    }
}

globbed : List(Inst), Str -> Bool
globbed = |prog, path| match run(prog, Str.to_utf8(path), 0, 2) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

# ---- Compiler -----------------------------------------------------------------

## Slot 2n and 2n+1 hold where group n starts and ends; group 0 is the match.
assemble : Node -> List(Inst)
assemble = |node| List.append(List.append(compile(node, [Save(0)]), Save(1)), Done)

put : List(a), U64, a -> List(a)
put = |list, at, value| List.set(list, at, value) ?? list

compile : Node, List(Inst) -> List(Inst)
compile = |node, prog| match node {
    Empty => prog
    Lit(b) => List.append(prog, Test({ ranges: [{ lo: b, hi: b }], negate: Bool.False }))
    OneOf(class, _) => List.append(prog, Test(class))
    Start => List.append(prog, AtStart)
    End => List.append(prog, AtEnd)
    Edge(wanted) => List.append(prog, AtEdge(wanted))
    Group(number, inner) =>
        if number == 0 {
            compile(inner, prog)
        } else {
            List.append(compile(inner, List.append(prog, Save(2 * number))), Save(2 * number + 1))
        }
    Concat(items) => List.fold(items, prog, |acc, item| compile(item, acc))
    Alt(choices) => alternate(choices, prog)
    Repeat(inner, min, max, greedy) => repeat(inner, min, max, greedy, prog)
}

## Earlier choices are tried first.
alternate : List(Node), List(Inst) -> List(Inst)
alternate = |choices, prog| {
    if List.len(choices) <= 1 {
        compile(List.first(choices) ?? Empty, prog)
    } else {
        split_at = List.len(prog)
        body = compile(List.first(choices) ?? Empty, List.append(prog, Split(0, 0)))
        jump_at = List.len(body)
        rest = alternate(List.drop_first(choices, 1), List.append(body, Jump(0)))
        put(put(rest, split_at, Split(split_at + 1, jump_at + 1)), jump_at, Jump(List.len(rest)))
    }
}

copies : Node, U64, List(Inst) -> List(Inst)
copies = |inner, count, prog| if count == 0 { prog } else { copies(inner, count - 1, compile(inner, prog)) }

choose : Bool, U64, U64 -> Inst
choose = |greedy, body, skip| if greedy { Split(body, skip) } else { Split(skip, body) }

repeat : Node, U64, U64, Bool, List(Inst) -> List(Inst)
repeat = |inner, min, max, greedy, prog| {
    required = copies(inner, min, prog)
    if max == forever {
        loop_at = List.len(required)
        body = compile(inner, List.append(required, Split(0, 0)))
        put(List.append(body, Jump(loop_at)), loop_at, choose(greedy, loop_at + 1, List.len(body) + 1))
    } else {
        optional(inner, max - min, greedy, required, [])
    }
}

## Each optional copy may skip straight to the end of the repeat.
optional : Node, U64, Bool, List(Inst), List(U64) -> List(Inst)
optional = |inner, left, greedy, prog, splits| {
    if left == 0 {
        end = List.len(prog)
        List.fold(splits, prog, |acc, at| put(acc, at, choose(greedy, at + 1, end)))
    } else {
        at = List.len(prog)
        optional(inner, left - 1, greedy, compile(inner, List.append(prog, Split(0, 0))), List.append(splits, at))
    }
}

# ---- Matcher ------------------------------------------------------------------

unset : U64
unset = 1000000000

## Leftmost match at or after `from`. A backtracking search that never
## repeats an instruction at the same text position, so its work is at most
## the program length times the text length.
run : List(Inst), List(U8), U64, U64 -> Try(List(U64), [NoMatch])
run = |prog, text, from, slots| {
    seen = List.repeat(Bool.False, List.len(prog) * (List.len(text) + 1))
    attempt(prog, text, from, List.repeat(unset, slots), seen)
}

attempt : List(Inst), List(U8), U64, List(U64), List(Bool) -> Try(List(U64), [NoMatch])
attempt = |prog, text, start, caps, seen| {
    if start > List.len(text) {
        Err(NoMatch)
    } else {
        match explore(prog, text, [Visit(0, start)], caps, seen) {
            Found(found) => Ok(found)
            Failed(after) => attempt(prog, text, start + 1, caps, after)
        }
    }
}

explore : List(Inst), List(U8), List(Job), List(U64), List(Bool) -> [Found(List(U64)), Failed(List(Bool))]
explore = |prog, text, stack, caps, seen| match List.last(stack) {
    Err(_) => Failed(seen)
    Ok(Undo(slot, old)) => explore(prog, text, List.drop_last(stack, 1), put(caps, slot, old), seen)
    Ok(Visit(pc, sp)) => {
        rest = List.drop_last(stack, 1)
        key = pc * (List.len(text) + 1) + sp
        if List.get(seen, key) ?? Bool.True {
            explore(prog, text, rest, caps, seen)
        } else {
            marked = put(seen, key, Bool.True)
            match List.get(prog, pc) ?? Fail {
                Test(class) =>
                    if sp < List.len(text) and test_class(class, byte(text, sp)) {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp + 1)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                Split(first, second) => explore(prog, text, List.append(List.append(rest, Visit(second, sp)), Visit(first, sp)), caps, marked)
                Jump(target) => explore(prog, text, List.append(rest, Visit(target, sp)), caps, marked)
                Save(slot) => explore(prog, text, List.append(List.append(rest, Undo(slot, List.get(caps, slot) ?? unset)), Visit(pc + 1, sp)), put(caps, slot, sp), marked)
                AtStart =>
                    if sp == 0 {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                AtEnd =>
                    if sp == List.len(text) {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                AtEdge(wanted) =>
                    if boundary(text, sp) == wanted {
                        explore(prog, text, List.append(rest, Visit(pc + 1, sp)), caps, marked)
                    } else {
                        explore(prog, text, rest, caps, marked)
                    }
                Done => Found(caps)
                Fail => explore(prog, text, rest, caps, marked)
            }
        }
    }
}

boundary : List(U8), U64 -> Bool
boundary = |text, sp| {
    before = if sp == 0 { Bool.False } else { is_word(byte(text, sp - 1)) }
    after = sp < List.len(text) and is_word(byte(text, sp))
    before != after
}

## Up to 11 matches, so the view can say when there are more than 10. After
## an empty match the next search starts one byte later.
find_all : List(Inst), List(U8), U64, U64, List(List(U64)) -> List(List(U64))
find_all = |prog, text, slots, from, found| {
    if List.len(found) > 10 or from > List.len(text) {
        found
    } else {
        match run(prog, text, from, slots) {
            Err(_) => found
            Ok(caps) => {
                start = List.get(caps, 0) ?? 0
                end = List.get(caps, 1) ?? 0
                next = if end == start { end + 1 } else { end }
                find_all(prog, text, slots, next, List.append(found, caps))
            }
        }
    }
}

match_lines : { node : Node, groups : U64 }, Str, Str -> List(Str)
match_lines = |parsed, pattern, text| {
    bytes = Str.to_utf8(text)
    found = find_all(assemble(parsed.node), bytes, 2 * (parsed.groups + 1), 0, [])
    count = List.len(found)
    subject = "${pattern} in \"${text}\""
    header =
        if count == 0 {
            "No match of ${subject}"
        } else if count == 1 {
            "1 match of ${subject}"
        } else if count > 10 {
            "More than 10 matches of ${subject}; the first 10 follow"
        } else {
            "${count.to_str()} matches of ${subject}"
        }
    details = List.map_with_index(List.take_first(found, 10), |caps, index| match_detail(caps, index, parsed.groups, bytes))
    List.fold(details, [header], |acc, part| List.concat(acc, part))
}

match_detail : List(U64), U64, U64, List(U8) -> List(Str)
match_detail = |caps, index, groups, bytes| {
    head = "Match ${(index + 1).to_str()} ${span(caps, 0, bytes)}"
    others = List.map_with_index(List.repeat(0, groups), |_zero, g| {
        number = g + 1
        start = List.get(caps, 2 * number) ?? unset
        end = List.get(caps, 2 * number + 1) ?? unset
        if start == unset or end == unset or end < start {
            "  Group ${number.to_str()} did not take part"
        } else {
            "  Group ${number.to_str()} ${span(caps, number, bytes)}"
        }
    })
    List.concat([head], others)
}

span : List(U64), U64, List(U8) -> Str
span = |caps, number, bytes| {
    start = List.get(caps, 2 * number) ?? 0
    end = List.get(caps, 2 * number + 1) ?? 0
    piece = Str.from_utf8_lossy(List.sublist(bytes, { start, len: end - start }))
    "at ${start.to_str()}-${end.to_str()}: \"${piece}\""
}

# ---- Plain-language explanation ---------------------------------------------

bullet : U64, Str -> Str
bullet = |depth, text| "${Str.join_with(List.repeat("  ", depth), "")}- ${text}"

explain : Node, U64 -> List(Str)
explain = |node, depth| match node {
    Empty => [bullet(depth, "nothing, an empty match")]
    Lit(b) => [bullet(depth, literal_text([b]))]
    OneOf(_, words) => [bullet(depth, words)]
    Start => [bullet(depth, "the start of the text")]
    End => [bullet(depth, "the end of the text")]
    Edge(wanted) =>
        if wanted {
            [bullet(depth, "a word boundary, where a word character meets anything else")]
        } else {
            [bullet(depth, "a place that is not a word boundary")]
        }
    Group(number, inner) => {
        heading = if number == 0 { "a group, not captured:" } else { "group ${number.to_str()}, captured:" }
        List.concat([bullet(depth, heading)], explain(inner, depth + 1))
    }
    Concat(items) => explain_items(items, depth, [], [])
    Alt(choices) => {
        parts = List.map_with_index(choices, |choice, index| List.concat([bullet(depth + 1, "choice ${(index + 1).to_str()}:")], explain(choice, depth + 2)))
        List.fold(parts, [bullet(depth, "one of ${List.len(choices).to_str()} choices:")], |acc, part| List.concat(acc, part))
    }
    Repeat(inner, min, max, greedy) => {
        lazy = if greedy { "" } else { ", as few as possible" }
        List.concat([bullet(depth, "${times(min, max)}${lazy}:")], explain(inner, depth + 1))
    }
}

## Neighbouring literal characters read as one piece of text.
explain_items : List(Node), U64, List(U8), List(Str) -> List(Str)
explain_items = |items, depth, pending, out| match List.first(items) {
    Err(_) => flush(pending, depth, out)
    Ok(item) =>
        match item {
            Lit(b) => explain_items(List.drop_first(items, 1), depth, List.append(pending, b), out)
            _ => explain_items(List.drop_first(items, 1), depth, [], List.concat(flush(pending, depth, out), explain(item, depth)))
        }
}

flush : List(U8), U64, List(Str) -> List(Str)
flush = |pending, depth, out| if List.len(pending) == 0 { out } else { List.append(out, bullet(depth, literal_text(pending))) }

literal_text : List(U8) -> Str
literal_text = |bytes| {
    shown = Str.from_utf8_lossy(List.fold(bytes, [], |acc, b| List.concat(acc, visible(b))))
    if List.len(bytes) == 1 { "the character \"${shown}\"" } else { "the text \"${shown}\"" }
}

visible : U8 -> List(U8)
visible = |b| {
    if b == 10 {
        [92, 110]
    } else if b == 9 {
        [92, 116]
    } else if b == 13 {
        [92, 114]
    } else {
        [b]
    }
}

times : U64, U64 -> Str
times = |min, max| {
    if max == forever {
        if min == 0 {
            "zero or more times"
        } else if min == 1 {
            "one or more times"
        } else {
            "${min.to_str()} or more times"
        }
    } else if min == 0 and max == 1 {
        "optionally"
    } else if min == max {
        if min == 1 { "once" } else { "exactly ${min.to_str()} times" }
    } else {
        "between ${min.to_str()} and ${max.to_str()} times"
    }
}

# ---- Snapshots ----------------------------------------------------------------

snapshot : Model -> Str
snapshot = |model| model.command

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "match ") or Str.starts_with(text, "glob ") or Str.starts_with(text, "explain ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

lines : Model -> List(Str)
lines = |model| model.lines

run_lines : Str -> List(Str)
run_lines = |command| lines(update(init(0), 1, command))

message_of : Str -> Str
message_of = |command| update(init(0), 1, command).message

# The golden fixture, checked by hand: in sam@mail.com, \w+ before @ takes
# bytes 0-3 and \w+ after it takes bytes 4-8, so the groups are sam and mail.
expect lines(example(init(0))) == ["1 match of ^(\\w+)@(\\w+)\\.com$ in \"sam@mail.com\"", "Match 1 at 0-12: \"sam@mail.com\"", "  Group 1 at 0-3: \"sam\"", "  Group 2 at 4-8: \"mail\""]
expect run_lines("glob *.roc main.roc main.rs") == ["main.roc matches *.roc", "main.rs does not match *.roc"]
expect message_of("glob *.roc main.roc main.rs") == "1 of 2 paths matched. * and ? stay inside one folder, and ** crosses folders."
# Matches are leftmost, repeat as written, and continue after each match.
expect run_lines("match a+ bbb") == ["No match of a+ in \"bbb\""]
expect run_lines("match a+ baaa a") == ["2 matches of a+ in \"baaa a\"", "Match 1 at 1-4: \"aaa\"", "Match 2 at 5-6: \"a\""]
expect run_lines("match a* ba") == ["3 matches of a* in \"ba\"", "Match 1 at 0-0: \"\"", "Match 2 at 1-2: \"a\"", "Match 3 at 2-2: \"\""]
expect run_lines("match <.+?> <a><b>") == ["2 matches of <.+?> in \"<a><b>\"", "Match 1 at 0-3: \"<a>\"", "Match 2 at 3-6: \"<b>\""]
expect run_lines("match <.+> <a><b>") == ["1 match of <.+> in \"<a><b>\"", "Match 1 at 0-6: \"<a><b>\""]
expect run_lines("match cat|category category") == ["1 match of cat|category in \"category\"", "Match 1 at 0-3: \"cat\""]
expect run_lines("match (a)|(b) b") == ["1 match of (a)|(b) in \"b\"", "Match 1 at 0-1: \"b\"", "  Group 1 did not take part", "  Group 2 at 0-1: \"b\""]
expect run_lines("match \\d{2,3} 12345") == ["2 matches of \\d{2,3} in \"12345\"", "Match 1 at 0-3: \"123\"", "Match 2 at 3-5: \"45\""]
expect run_lines("match a{2,3}? aaaa") == ["2 matches of a{2,3}? in \"aaaa\"", "Match 1 at 0-2: \"aa\"", "Match 2 at 2-4: \"aa\""]
expect run_lines("match \\bcat\\b cat concat cat.") == ["2 matches of \\bcat\\b in \"cat concat cat.\"", "Match 1 at 0-3: \"cat\"", "Match 2 at 11-14: \"cat\""]
expect run_lines("match \\Bcat concat") == ["1 match of \\Bcat in \"concat\"", "Match 1 at 3-6: \"cat\""]
expect run_lines("match [^aeiou\\s]+ hi you") == ["2 matches of [^aeiou\\s]+ in \"hi you\"", "Match 1 at 0-1: \"h\"", "Match 2 at 3-4: \"y\""]
expect run_lines("match [a-c-]+ ab-cd") == ["1 match of [a-c-]+ in \"ab-cd\"", "Match 1 at 0-4: \"ab-c\""]
expect run_lines("match \\.\\* a.*b") == ["1 match of \\.\\* in \"a.*b\"", "Match 1 at 1-3: \".*\""]
expect run_lines("match (?:ab)+(c) ababc") == ["1 match of (?:ab)+(c) in \"ababc\"", "Match 1 at 0-5: \"ababc\"", "  Group 1 at 4-5: \"c\""]
expect run_lines("match x{0} ab") == ["3 matches of x{0} in \"ab\"", "Match 1 at 0-0: \"\"", "Match 2 at 1-1: \"\"", "Match 3 at 2-2: \"\""]
expect run_lines("match ()* a") == ["2 matches of ()* in \"a\"", "Match 1 at 0-0: \"\"", "  Group 1 did not take part", "Match 2 at 1-1: \"\"", "  Group 1 did not take part"]
# Byte offsets: é is two bytes in UTF-8.
expect run_lines("match é café") == ["1 match of é in \"café\"", "Match 1 at 3-5: \"é\""]
# Empty text and more than ten matches.
expect run_lines("match ^$") == ["1 match of ^$ in \"\"", "Match 1 at 0-0: \"\""]
expect run_lines("match a+ ") == ["No match of a+ in \"\""]
expect List.len(run_lines("match a aaaaaaaaaaaa")) == 11 and List.first(run_lines("match a aaaaaaaaaaaa")) == Ok("More than 10 matches of a in \"aaaaaaaaaaaa\"; the first 10 follow")
expect List.len(run_lines("match a aaaaaaaaaa")) == 11 and List.first(run_lines("match a aaaaaaaaaa")) == Ok("10 matches of a in \"aaaaaaaaaa\"")
# Globs.
expect run_lines("glob src/**/*.roc src/main.roc src/a/b/main.roc src/main.rs lib/main.roc") == ["src/main.roc matches src/**/*.roc", "src/a/b/main.roc matches src/**/*.roc", "src/main.rs does not match src/**/*.roc", "lib/main.roc does not match src/**/*.roc"]
expect run_lines("glob *.{js,ts} app.js app.ts app.css") == ["app.js matches *.{js,ts}", "app.ts matches *.{js,ts}", "app.css does not match *.{js,ts}"]
expect run_lines("glob ?.txt a.txt ab.txt") == ["a.txt matches ?.txt", "ab.txt does not match ?.txt"]
expect run_lines("glob [!a]* bob alice") == ["bob matches [!a]*", "alice does not match [!a]*"]
expect run_lines("glob * a/b") == ["a/b does not match *"]
expect run_lines("glob ** a/b") == ["a/b matches **"]
expect run_lines("glob \\*.roc *.roc x.roc") == ["*.roc matches \\*.roc", "x.roc does not match \\*.roc"]
expect message_of("glob * a") == "1 of 1 path matched. * and ? stay inside one folder, and ** crosses folders."
# Explanations.
expect run_lines("explain ^(\\w+)@(\\w+)\\.com$") == [
    "^(\\w+)@(\\w+)\\.com$ means:",
    "- the start of the text",
    "- group 1, captured:",
    "  - one or more times:",
    "    - a word character (letter, digit or _)",
    "- the character \"@\"",
    "- group 2, captured:",
    "  - one or more times:",
    "    - a word character (letter, digit or _)",
    "- the text \".com\"",
    "- the end of the text",
]
expect run_lines("explain cat|dog") == ["cat|dog means:", "- one of 2 choices:", "  - choice 1:", "    - the text \"cat\"", "  - choice 2:", "    - the text \"dog\""]
expect run_lines("explain [^0-9]{2,5}?") == ["[^0-9]{2,5}? means:", "- between 2 and 5 times, as few as possible:", "  - one character not listed in [^0-9]"]
expect run_lines("explain \\t?x{3}") == ["\\t?x{3} means:", "- optionally:", "  - the character \"\\t\"", "- exactly 3 times:", "  - the character \"x\""]
expect List.len(run_lines("explain abcdefghijklmnopqrstuvwxyz|a|b|c|d|e|f|g|h|i|j|k|l|m|n|o|p")) == 31
# Typed errors name the character where the problem is.
expect message_of("match (ab x") == "Pattern problem at character 1: This ( is never closed."
expect message_of("match ab) x") == "Pattern problem at character 3: This ) has no matching (."
expect message_of("match *a x") == "Pattern problem at character 1: Nothing comes before * for it to repeat."
expect message_of("match a** x") == "Pattern problem at character 3: Two repeats in a row. Wrap the first in (?: ) to repeat it again."
expect message_of("match [z-a] x") == "Pattern problem at character 2: The range z-a goes backwards."
expect message_of("match [abc x") == "Pattern problem at character 1: This [ is never closed."
expect message_of("match [] x") == "Pattern problem at character 1: Put at least one character between [ and ]."
expect message_of("match a{3,1} x") == "Pattern problem at character 2: The count {3,1} goes backwards."
expect message_of("match a{101} x") == "Pattern problem at character 2: Repeat counts go up to 100."
expect message_of("match a{x} x") == "Pattern problem at character 2: Write a repeat count like {2}, {2,} or {2,5}."
expect message_of("match abc\\ x") == "Pattern problem at character 4: The pattern ends with a lone \\."
expect message_of("match \\q x") == "Pattern problem at character 1: \\q is not a supported escape."
expect message_of("match (?=a) x") == "Pattern problem at character 2: Only (?: groups are supported after (?."
expect message_of("match ^* x") == "Pattern problem at character 2: Nothing comes before * that can repeat."
expect run_lines("match [\\d-z]+ 5-z!") == ["1 match of [\\d-z]+ in \"5-z!\"", "Match 1 at 0-3: \"5-z\""]
expect message_of("match [a-\\d] x") == "Pattern problem at character 4: A range cannot end with \\d, \\w or \\s."
expect !update(init(0), 1, "match (a)(b)(c)(d)(e)(f)(g)(h)(i)(j) x").ok
expect !update(init(0), 1, "match (a{100}){100} x").ok
expect update(init(0), 1, "match (a{10}){10} x").ok
expect message_of("glob [abc x") == "Glob problem at character 1: This [ is never closed."
expect message_of("glob {a,b x") == "Glob problem at character 1: This { is never closed."
expect message_of("glob {a,{b}} x") == "Glob problem at character 4: Braces inside braces are not supported."
expect message_of("glob a\\ x") == "Glob problem at character 2: The glob ends with a lone \\."
expect !update(init(0), 1, "match").ok
expect !update(init(0), 1, "glob *.roc").ok
expect !update(init(0), 1, "glob * a b c d e f g h i j k").ok
expect !update(init(0), 1, "explain").ok
expect !update(init(0), 1, "explain a b").ok
expect !update(init(0), 1, "find a b").ok
expect lines(update(example(init(0)), 1, "match ( x")) == lines(example(init(0)))
expect lines(init(0)) == [] and init(0).ok
# Snapshots restore the same state and view.
expect snapshot(example(init(0))) == "match ^(\\w+)@(\\w+)\\.com$ sam@mail.com"
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore("glob *.roc main.roc main.rs") == update(init(0), 1, "glob *.roc main.roc main.rs")
expect restore("explain a+") == update(init(0), 1, "explain a+")
expect restore("") == init(0) and restore("find a") == init(0) and snapshot(init(0)) == ""
expect view(restore("match a+ banana")) == view(update(init(0), 1, "match a+ banana"))
expect Str.contains(view(example(init(0))), "Regex & Glob Tester") and Str.contains(records(example(init(0))), "Group 2 at 4-8")
