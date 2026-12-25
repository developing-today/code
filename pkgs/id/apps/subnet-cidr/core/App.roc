import kit.Commands
import kit.Panel
import graph.Graph
import lib.Line
import lib.RocJson
import lib.RocList
import graph.Backup

## Subnet, CIDR & IPv6 Calculator (#26032).
##
## Works out an IPv4 network's mask, wildcard, broadcast and host range,
## splits a block into smaller ones, combines blocks into the fewest CIDRs,
## covers an address range with CIDRs, converts masks and prefixes, sizes a
## subnet for a host count, and expands, compresses and sizes IPv6 prefixes.
##
## Every result is exact integer arithmetic. IPv4 addresses are whole
## numbers below 2^32; an IPv6 address is eight 16-bit groups, and its
## address counts are decimal strings built by exact doubling.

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
    program = Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })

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

## `command` is the last calculator command that worked, as typed;
## `output` is its result (or the challenge HUD while a game is present).
## A failed command keeps both and only changes the message. `game` is the
## encoded challenge state ("" when idle) and `prev` the one-step undo
## state ("" when there is nothing to undo); both are omitted from an idle
## snapshot, so idle snapshots stay byte-identical to the pre-game format.
Model : { command : Str, output : List(Str), rev : U64, pinned : Bool, message : Str, ok : Bool, game : Str, prev : Str }

Outcome : { lines : List(Str), note : Str }

title = "Subnet Calculator"
app_id = "subnet-cidr"
help = "Enter a network such as 192.168.1.0/26, split 192.168.1.0/24 26, aggregate 10.0.0.0/24 10.0.1.0/24, range 10.0.0.1 10.0.0.9, mask 255.255.255.192, hosts 500, an IPv6 address such as 2001:db8::1/64, next for the next worked example, pin or unpin, or challenge for a 6-round CIDR quiz (answer <n> or a bare number, hint -25, undo, next after it finishes for a harder set, quit/off to leave)"

max_snapshot_bytes : U64
max_snapshot_bytes = 65536

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.output, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    goal = if model.game == "" { "Goal: size the network, then press [Next] for the next worked example, or [Challenge] for the CIDR quiz." } else { "Goal: answer the challenge round; [Hint] costs 25, [Undo] takes back one move, [Quit] leaves." }
    "${Panel.with_help(panel(model), "Try an example")}\n${goal}\n[Example] [Next] [Help] [Reset] [Pin] [Challenge] [Hint] [Undo] [Quit]"
}

## Worked examples cycled by `next`, in teaching order.
tour : List(Str)
tour = ["192.168.1.0/26", "split 10.0.0.0/24 26", "hosts 500", "mask 255.255.255.192", "range 10.0.0.1 10.0.0.9", "aggregate 10.0.0.0/24 10.0.1.0/24", "2001:db8::1/64"]

tour_index : Str, U64 -> U64
tour_index = |command, i|
    if i >= List.len(tour) {
        0
    } else if (List.get(tour, i) ?? "") == command {
        if i + 1 >= List.len(tour) { 0 } else { i + 1 }
    } else {
        tour_index(command, i + 1)
    }

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

init : U64 -> Model
init = |_seed| { command: "", output: [], rev: 0, pinned: Bool.False, message: help, ok: Bool.True, game: "", prev: "" }

update : Model, U64, Str -> Model
update = |model, _pid, raw| Commands.dispatch(model, raw, 300, "A /31 has two usable addresses and no broadcast (RFC 3021); a /32 is one host. IPv6 output follows RFC 5952. ${help}", { reset: init, example: |m| apply(m, ["192.168.1.0/26"]), apply })

apply : Model, List(Str) -> Model
apply = |model, words|
    if Commands.arg(words, 0) == "challenge" {
        challenge_cmd(model, words)
    } else if List.len(words) == 1 and (Commands.arg(words, 0) == "quit" or Commands.arg(words, 0) == "off") and model.game != "" {
        quit_game(model)
    } else if Commands.arg(words, 0) == "answer" {
        answer_cmd(model, words)
    } else if List.len(words) == 1 and Commands.arg(words, 0) == "hint" {
        hint_cmd(model)
    } else if List.len(words) == 1 and Commands.arg(words, 0) == "undo" {
        undo_cmd(model)
    } else if List.len(words) == 1 and Commands.arg(words, 0) == "next" and model.game != "" {
        next_cmd(model)
    } else if List.len(words) == 1 and model.game != "" and is_whole(Commands.arg(words, 0)) {
        answer_value(model, Commands.arg(words, 0))
    } else if model.game != "" {
        Commands.fail(model, "The calculator is paused during the challenge: answer <n>, hint, undo, next (once finished), or quit/off first.")
    } else if List.len(words) == 1 and Commands.arg(words, 0) == "next" {
        apply(model, Str.split_on(List.get(tour, tour_index(model.command, 0)) ?? "192.168.1.0/26", " "))
    } else if List.len(words) == 1 and Commands.arg(words, 0) == "pin" {
        { ..model, pinned: Bool.True, rev: model.rev + 1, ok: Bool.True, message: "Workspace pinned (persistence_hint: pinned_permanent)." }
    } else if List.len(words) == 1 and Commands.arg(words, 0) == "unpin" {
        { ..model, pinned: Bool.False, rev: model.rev + 1, ok: Bool.True, message: "Workspace unpinned (persistence_hint: auto_saved)." }
    } else {
        match run(words) {
            Ok(result) => { ..model, command: Str.join_with(words, " "), output: result.lines, rev: model.rev + 1, message: result.note, ok: Bool.True }
            Err(message) => Commands.fail(model, message)
        }
    }

run : List(Str) -> Try(Outcome, Str)
run = |words| {
    command = Commands.arg(words, 0)
    count = List.len(words)
    if count == 1 and Str.contains(command, ":") {
        ipv6(command)
    } else if count == 1 and Str.contains(command, ".") {
        network(command)
    } else if (command == "cidr" or command == "ipv4") and count == 2 {
        network(Commands.arg(words, 1))
    } else if command == "ipv6" and count == 2 {
        ipv6(Commands.arg(words, 1))
    } else if command == "split" and count == 3 {
        split(Commands.arg(words, 1), Commands.arg(words, 2))
    } else if command == "aggregate" and count >= 2 and count <= 17 {
        aggregate(List.drop_first(words, 1))
    } else if command == "aggregate" and count > 17 {
        Err("Aggregate at most 16 networks at a time.")
    } else if command == "range" and count == 3 {
        cover(Commands.arg(words, 1), Commands.arg(words, 2))
    } else if command == "mask" and count == 2 {
        mask(Commands.arg(words, 1))
    } else if command == "hosts" and count == 2 {
        hosts(Commands.arg(words, 1))
    } else {
        Err(help)
    }
}

## ---- numbers and text ---------------------------------------------------------

pow2 : U64 -> U64
pow2 = |k| List.fold(RocList.range(0, k), 1, |acc, _i| acc * 2)

all_v4 : U64
all_v4 = 4294967296

## A whole number written with plain digits and no leading zero, or Err.
whole : Str, U64 -> Try(U64, Str)
whole = |text, max_digits| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > max_digits or List.any(bytes, |b| b < 48 or b > 57) {
        Err("digits")
    } else if List.len(bytes) > 1 and (List.first(bytes) ?? 0) == 48 {
        Err("leading zero")
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

## Group the digits of a decimal string in threes.
group : Str -> Str
group = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    grouped = List.fold(RocList.range(0, n), [], |acc, i| {
        b = List.get(bytes, i) ?? 48
        if i > 0 and (n - i) % 3 == 0 { List.concat(acc, [44, b]) } else { List.append(acc, b) }
    })
    Str.from_utf8_lossy(grouped)
}

commas : U64 -> Str
commas = |n| group(n.to_str())

## 2^n in decimal, for n up to 128, by exact doubling of a digit list.
power_text : U64 -> Str
power_text = |n| {
    ## Little-endian decimal digits.
    digits = List.fold(RocList.range(0, n), [1], |acc, _i| {
        doubled = List.fold(acc, { out: [], carry: 0 }, |st, d| {
            v = d * 2 + st.carry
            { out: List.append(st.out, v % 10), carry: v / 10 }
        })
        if doubled.carry > 0 { List.append(doubled.out, doubled.carry) } else { doubled.out }
    })
    len = List.len(digits)
    Str.join_with(List.map(RocList.range(0, len), |i| List.get(hex_chars, List.get(digits, len - 1 - i) ?? 0) ?? "0"), "")
}

## ---- IPv4 -----------------------------------------------------------------------

dotted : U64 -> Str
dotted = |addr| "${(addr / 16777216 % 256).to_str()}.${(addr / 65536 % 256).to_str()}.${(addr / 256 % 256).to_str()}.${(addr % 256).to_str()}"

parse_addr : Str -> Try(U64, Str)
parse_addr = |text| {
    parts = Str.split_on(text, ".")
    bad = Err("${text} is not an IPv4 address. Write four numbers from 0 to 255, such as 192.168.1.0.")
    if List.len(parts) != 4 {
        bad
    } else {
        List.fold(parts, Ok(0), |acc, part| match acc {
            Err(e) => Err(e)
            Ok(sum) => match whole(part, 3) {
                Ok(v) => if v > 255 { bad } else { Ok(sum * 256 + v) }
                Err(_) => bad
            }
        })
    }
}

## A prefix length 0 to `max`, written with or without a leading slash.
parse_prefix : Str, U64 -> Try(U64, Str)
parse_prefix = |text, max| {
    bare = if Str.starts_with(text, "/") { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(text), 1)) } else { text }
    bad = Err("Use a prefix length from 0 to ${max.to_str()}, such as /24.")
    match whole(bare, 3) {
        Ok(p) => if p > max { bad } else { Ok(p) }
        Err(_) => bad
    }
}

## An address with an optional prefix; a bare address is a /32.
parse_cidr : Str -> Try({ addr : U64, prefix : U64 }, Str)
parse_cidr = |text| {
    parts = Str.split_on(text, "/")
    if List.len(parts) > 2 {
        Err("Write a network as an address, a slash and a prefix length, such as 10.0.0.0/8.")
    } else {
        match parse_addr(List.first(parts) ?? "") {
            Err(e) => Err(e)
            Ok(addr) => if List.len(parts) == 1 {
                Ok({ addr, prefix: 32 })
            } else {
                match parse_prefix(List.get(parts, 1) ?? "", 32) {
                    Err(e) => Err(e)
                    Ok(prefix) => Ok({ addr, prefix })
                }
            }
        }
    }
}

block : U64 -> U64
block = |prefix| pow2(32 - prefix)

netmask : U64 -> U64
netmask = |prefix| all_v4 - block(prefix)

usable : U64 -> U64
usable = |prefix| if prefix == 32 { 1 } else if prefix == 31 { 2 } else { block(prefix) - 2 }

first_host : U64, U64 -> U64
first_host = |net, prefix| if prefix >= 31 { net } else { net + 1 }

last_host : U64, U64 -> U64
last_host = |net, prefix| if prefix >= 31 { net + block(prefix) - 1 } else { net + block(prefix) - 2 }

hosts_text : U64 -> Str
hosts_text = |prefix| if usable(prefix) == 1 { "1 usable host" } else { "${commas(usable(prefix))} usable hosts" }

network : Str -> Try(Outcome, Str)
network = |text| match parse_cidr(text) {
    Err(e) => Err(e)
    Ok(c) => {
        size = block(c.prefix)
        net = c.addr / size * size
        broadcast = if c.prefix == 32 {
            "Broadcast: none, a /32 is a single host"
        } else if c.prefix == 31 {
            "Broadcast: none, both addresses are usable on a point-to-point link"
        } else {
            "Broadcast: ${dotted(net + size - 1)}"
        }
        inside = if c.addr != net { ["Address ${dotted(c.addr)} is in this network"] } else { [] }
        Ok({
            lines: List.concat(inside, [
                "Network: ${dotted(net)}/${c.prefix.to_str()}",
                "Netmask: ${dotted(netmask(c.prefix))}",
                "Wildcard mask: ${dotted(size - 1)}",
                broadcast,
                "Usable hosts: ${commas(usable(c.prefix))}, ${dotted(first_host(net, c.prefix))} to ${dotted(last_host(net, c.prefix))}",
                "Total addresses: ${commas(size)}",
            ]),
            note: "Calculated ${dotted(net)}/${c.prefix.to_str()}.",
        })
    }
}

shown : U64
shown = 16

## Show at most `shown` lines, then say how many were left out.
capped : List(Str) -> List(Str)
capped = |items| {
    n = List.len(items)
    if n <= shown { items } else { List.append(List.take_first(items, shown), "and ${commas(n - shown)} more") }
}

split : Str, Str -> Try(Outcome, Str)
split = |text, new_text| match parse_cidr(text) {
    Err(e) => Err(e)
    Ok(c) => match parse_prefix(new_text, 32) {
        Err(e) => Err(e)
        Ok(p) => if p < c.prefix {
            Err("Split into a prefix of /${c.prefix.to_str()} or longer.")
        } else if p - c.prefix > 16 {
            Err("Split into at most 65,536 subnets: use a prefix of /${(c.prefix + 16).to_str()} or shorter.")
        } else {
            size = block(c.prefix)
            net = c.addr / size * size
            count = pow2(p - c.prefix)
            step = block(p)
            listed = List.map(RocList.range(0, if count < shown { count } else { shown }), |i| {
                sub = net + i * step
                "${dotted(sub)}/${p.to_str()}: hosts ${dotted(first_host(sub, p))} to ${dotted(last_host(sub, p))}"
            })
            noun = if count == 1 { "subnet" } else { "subnets" }
            header = "${dotted(net)}/${c.prefix.to_str()} splits into ${commas(count)} /${p.to_str()} ${noun} of ${commas(step)} addresses, ${hosts_text(p)} each"
            body = if count > shown { List.append(listed, "and ${commas(count - shown)} more") } else { listed }
            Ok({ lines: List.concat([header], body), note: "Split ${dotted(net)}/${c.prefix.to_str()} into /${p.to_str()}." })
        }
    }
}

Span : { start : U64, stop : U64 }

## Insert a span into a list kept sorted by start.
insert : List(Span), Span -> List(Span)
insert = |sorted, span| {
    before = List.keep_if(sorted, |s| s.start <= span.start)
    after = List.keep_if(sorted, |s| s.start > span.start)
    List.concat(List.append(before, span), after)
}

## Merge sorted spans that overlap or touch.
merge : List(Span) -> List(Span)
merge = |sorted| List.fold(sorted, [], |acc, s| match List.last(acc) {
    Ok(last) => if s.start <= last.stop + 1 {
        List.append(List.drop_last(acc, 1), { start: last.start, stop: if s.stop > last.stop { s.stop } else { last.stop } })
    } else {
        List.append(acc, s)
    }
    Err(_) => [s]
})

## The fewest CIDR blocks that cover exactly start to stop.
blocks : U64, U64, List(Str) -> List(Str)
blocks = |start, stop, acc| {
    if start > stop {
        acc
    } else {
        bits = List.fold(RocList.range(0, 33), 0, |best, k| {
            size = pow2(k)
            if start % size == 0 and start + size - 1 <= stop { k } else { best }
        })
        next = List.append(acc, "${dotted(start)}/${(32 - bits).to_str()}")
        blocks(start + pow2(bits), stop, next)
    }
}

aggregate : List(Str) -> Try(Outcome, Str)
aggregate = |texts| {
    parsed = List.fold(texts, Ok([]), |acc, text| match acc {
        Err(e) => Err(e)
        Ok(spans) => match parse_cidr(text) {
            Err(e) => Err(e)
            Ok(c) => {
                size = block(c.prefix)
                start = c.addr / size * size
                Ok(insert(spans, { start, stop: start + size - 1 }))
            }
        }
    })
    match parsed {
        Err(e) => Err(e)
        Ok(spans) => {
            merged = merge(spans)
            out = List.fold(merged, [], |acc, s| blocks(s.start, s.stop, acc))
            n = List.len(texts)
            m = List.len(out)
            nets = if n == 1 { "network" } else { "networks" }
            parts = if m == 1 { "block" } else { "blocks" }
            header = "${commas(n)} ${nets} combine into ${commas(m)} ${parts}:"
            Ok({ lines: List.concat([header], out), note: "Combined ${commas(n)} networks." })
        }
    }
}

cover : Str, Str -> Try(Outcome, Str)
cover = |a_text, b_text| match parse_addr(a_text) {
    Err(e) => Err(e)
    Ok(a) => match parse_addr(b_text) {
        Err(e) => Err(e)
        Ok(b) => if b < a {
            Err("Put the lower address first, such as range 10.0.0.1 10.0.0.9.")
        } else {
            out = blocks(a, b, [])
            m = List.len(out)
            addrs = if b == a { "address" } else { "addresses" }
            parts = if m == 1 { "block" } else { "blocks" }
            header = "${dotted(a)} to ${dotted(b)} is ${commas(b - a + 1)} ${addrs} in ${commas(m)} ${parts}:"
            Ok({ lines: List.concat([header], capped(out)), note: "Covered ${dotted(a)} to ${dotted(b)}." })
        }
    }
}

mask_lines : U64 -> List(Str)
mask_lines = |prefix| [
    "Prefix: /${prefix.to_str()}",
    "Netmask: ${dotted(netmask(prefix))}",
    "Wildcard mask: ${dotted(block(prefix) - 1)}",
    "Addresses: ${commas(block(prefix))}, ${hosts_text(prefix)}",
]

mask : Str -> Try(Outcome, Str)
mask = |text| {
    if Str.contains(text, ".") {
        match parse_addr(text) {
            Err(e) => Err(e)
            Ok(m) => {
                size = all_v4 - m
                found = List.fold(RocList.range(0, 33), 99, |acc, k| if pow2(k) == size { 32 - k } else { acc })
                if found == 99 {
                    Err("${text} is not a netmask: its one bits must come first, with no gaps, as in 255.255.255.192.")
                } else {
                    Ok({ lines: mask_lines(found), note: "${text} is /${found.to_str()}." })
                }
            }
        }
    } else {
        match parse_prefix(text, 32) {
            Err(e) => Err(e)
            Ok(p) => Ok({ lines: mask_lines(p), note: "/${p.to_str()} is ${dotted(netmask(p))}." })
        }
    }
}

hosts : Str -> Try(Outcome, Str)
hosts = |text| match whole(text, 10) {
    Err(_) => Err("Enter how many hosts you need, from 1 to 4,294,967,294.")
    Ok(n) => if n < 1 or n > all_v4 - 2 {
        Err("Enter how many hosts you need, from 1 to 4,294,967,294.")
    } else {
        prefix = List.fold(RocList.range(0, 33), 0, |best, p| if usable(p) >= n { p } else { best })
        need = if n == 1 { "host needs" } else { "hosts need" }
        noun = if n == 1 { "host" } else { "hosts" }
        Ok({
            lines: List.concat(["${commas(n)} ${need} a /${prefix.to_str()}"], List.drop_first(mask_lines(prefix), 1)),
            note: "The smallest block for ${commas(n)} ${noun} is /${prefix.to_str()}.",
        })
    }
}

## ---- IPv6 -----------------------------------------------------------------------

hex_digit : U8 -> U64
hex_digit = |b| {
    if b >= 48 and b <= 57 {
        (b - 48).to_u64()
    } else if b >= 97 and b <= 102 {
        (b - 87).to_u64()
    } else if b >= 65 and b <= 70 {
        (b - 55).to_u64()
    } else {
        99
    }
}

## One to four hex digits, or 99999 when malformed.
parse_group : Str -> U64
parse_group = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 4 {
        99999
    } else {
        List.fold(bytes, 0, |acc, b| {
            d = hex_digit(b)
            if acc == 99999 or d == 99 { 99999 } else { acc * 16 + d }
        })
    }
}

## The groups of one side of "::"; an empty side has none.
side : Str -> List(U64)
side = |text| if text == "" { [] } else { List.map(Str.split_on(text, ":"), parse_group) }

parse_v6 : Str -> Try(List(U64), Str)
parse_v6 = |text| {
    bad = Err("${text} is not an IPv6 address. Write up to eight groups of hex digits separated by colons, with :: for one run of zero groups.")
    halves = Str.split_on(text, "::")
    if Str.contains(text, ".") {
        Err("Write the IPv6 address in hex groups; embedded IPv4 notation is not supported.")
    } else if List.len(halves) == 1 {
        groups = side(text)
        if List.len(groups) == 8 and !(List.contains(groups, 99999)) { Ok(groups) } else { bad }
    } else if List.len(halves) == 2 {
        left = side(List.first(halves) ?? "")
        right = side(List.get(halves, 1) ?? "")
        used = List.len(left) + List.len(right)
        if used > 7 or List.contains(left, 99999) or List.contains(right, 99999) {
            bad
        } else {
            Ok(List.concat(List.concat(left, List.repeat(0, 8 - used)), right))
        }
    } else {
        bad
    }
}

hex_chars : List(Str)
hex_chars = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "a", "b", "c", "d", "e", "f"]

hex4 : U64 -> Str
hex4 = |g| Str.join_with(List.map([4096, 256, 16, 1], |p| List.get(hex_chars, g / p % 16) ?? "0"), "")

## A group in lowercase hex without leading zeros.
hex : U64 -> Str
hex = |g| {
    padded = Str.to_utf8(hex4(g))
    trimmed = List.fold(padded, [], |acc, b| if List.is_empty(acc) and b == 48 { acc } else { List.append(acc, b) })
    if List.is_empty(trimmed) { "0" } else { Str.from_utf8_lossy(trimmed) }
}

expanded : List(U64) -> Str
expanded = |groups| Str.join_with(List.map(groups, hex4), ":")

## RFC 5952: lowercase, no leading zeros, and the longest run of two or
## more zero groups (the first, on a tie) written as "::".
compressed : List(U64) -> Str
compressed = |groups| {
    zeros = List.fold(RocList.range(0, 8), { best_at: 0, best: 0, at: 0, len: 0 }, |st, i| {
        if (List.get(groups, i) ?? 1) == 0 {
            at = if st.len == 0 { i } else { st.at }
            len = st.len + 1
            if len > st.best { { best_at: at, best: len, at, len } } else { { ..st, at, len } }
        } else {
            { ..st, len: 0 }
        }
    })
    if zeros.best < 2 {
        Str.join_with(List.map(groups, hex), ":")
    } else {
        left = Str.join_with(List.map(List.take_first(groups, zeros.best_at), hex), ":")
        right = Str.join_with(List.map(List.drop_first(groups, zeros.best_at + zeros.best), hex), ":")
        "${left}::${right}"
    }
}

## Clear (or, with `fill`, set) every bit after the prefix.
masked : List(U64), U64, Bool -> List(U64)
masked = |groups, prefix, fill| List.map_with_index(groups, |g, i| {
    kept = if prefix >= 16 * (i + 1) { 16 } else if prefix <= 16 * i { 0 } else { prefix - 16 * i }
    size = pow2(16 - kept)
    base = g / size * size
    if fill { base + size - 1 } else { base }
})

ipv6 : Str -> Try(Outcome, Str)
ipv6 = |text| {
    parts = Str.split_on(text, "/")
    if Str.contains(text, "%") {
        Err("Leave out the zone index after %; it is local to one host.")
    } else if List.len(parts) > 2 {
        Err("Write an IPv6 prefix as an address, a slash and a length, such as 2001:db8::/32.")
    } else {
        match parse_v6(List.first(parts) ?? "") {
            Err(e) => Err(e)
            Ok(groups) => {
                forms = ["Compressed: ${compressed(groups)}", "Expanded: ${expanded(groups)}"]
                if List.len(parts) == 1 {
                    Ok({ lines: forms, note: "Formatted ${compressed(groups)}." })
                } else {
                    match parse_prefix(List.get(parts, 1) ?? "", 128) {
                        Err(e) => Err(e)
                        Ok(p) => {
                            net = masked(groups, p, Bool.False)
                            last = masked(groups, p, Bool.True)
                            count = "Addresses: ${group(power_text(128 - p))} (2^${(128 - p).to_str()})"
                            subnets = if p < 64 { ["Holds ${group(power_text(64 - p))} /64 subnets"] } else { [] }
                            Ok({
                                lines: List.concat(List.concat(forms, ["Network: ${compressed(net)}/${p.to_str()}", "First: ${compressed(net)}", "Last: ${compressed(last)}", count]), subnets),
                                note: "Calculated ${compressed(net)}/${p.to_str()}.",
                            })
                        }
                    }
                }
            }
        }
    }
}

## ---- arcade challenge --------------------------------------------------------
##
## `challenge` starts a 6-round quiz over this app's own CIDR maths
## (usable hosts, block sizes, splits, host-count sizing, aggregation,
## ranges, IPv6 subnet counts), escalating within a run and across the
## level sets reached with `next` after a win. 3 lives: a wrong answer
## costs one and moves on. A correct answer scores
## 100 + (round - 1) * 25 + streak * 25, so a perfect run scores 1350.
## `hint` costs 25 once per round. Finishing all 6 rounds at or above
## the goal wins; running out of lives, or finishing below goal, loses.
## `undo` takes back one move (answer, hint, or a `next` restart).
## The calculator is paused while a game is present so the HUD, the
## stored calculator command and the snapshot always agree.
##
## State is encoded in `model.game` as
## "1|level|round|score|lives|streak|hint_used|phase|note" ("" idle);
## `model.prev` holds the previous encoding for undo. The note carries
## no "|", and output/message are derived from the decoded game, so a
## snapshot restores a live or finished game exactly.

Game : { level : U64, round : U64, score : U64, lives : U64, streak : U64, hint_used : Bool, phase : Str, note : Str }

make_game : U64, U64, U64, U64, U64, Bool, Str, Str -> Game
make_game = |level, round, score, lives, streak, hint_used, phase, note| { level, round, score, lives, streak, hint_used, phase, note }

goal_for : U64 -> U64
goal_for = |level| if level <= 1 { 700 } else if level == 2 { 800 } else if level == 3 { 900 } else if 900 + (level - 3) * 50 > 1200 { 1200 } else { 900 + (level - 3) * 50 }

grade_for : U64 -> Str
grade_for = |score| if score >= 1200 { "S" } else if score >= 1000 { "A" } else if score >= 800 { "B" } else if score >= 600 { "C" } else if score >= 400 { "D" } else { "F" }

encode_game : Game -> Str
encode_game = |g| "1|${g.level.to_str()}|${g.round.to_str()}|${g.score.to_str()}|${g.lives.to_str()}|${g.streak.to_str()}|${if g.hint_used { "1" } else { "0" }}|${g.phase}|${g.note}"

field_u64 : List(Str), U64 -> U64
field_u64 = |parts, i| match whole(List.get(parts, i) ?? "", 10) { Ok(v) => v Err(_) => 999999 }

decode_game : Str -> Try(Game, Str)
decode_game = |text| {
    parts = Str.split_on(text, "|")
    if List.len(parts) != 9 or (List.first(parts) ?? "") != "1" {
        Err("no challenge")
    } else {
        g = make_game(field_u64(parts, 1), field_u64(parts, 2), field_u64(parts, 3), field_u64(parts, 4), field_u64(parts, 5), (List.get(parts, 6) ?? "") == "1", List.get(parts, 7) ?? "", List.get(parts, 8) ?? "")
        phase_ok = (g.phase == "live" and g.lives >= 1)
            or (g.phase == "won" and g.round == 6 and g.lives >= 1 and g.score >= goal_for(g.level))
            or (g.phase == "lost" and (g.lives == 0 or g.round == 6))
        sane = g.level >= 1 and g.level <= 99 and g.round >= 1 and g.round <= 6
            and g.score <= 1350 and g.lives <= 3 and g.streak <= 6
            and ((List.get(parts, 6) ?? "") == "0" or (List.get(parts, 6) ?? "") == "1")
            and phase_ok
        if sane { Ok(g) } else { Err("no challenge") }
    }
}

Question : { prompt : Str, answer : U64, hint : Str }

## Answers are computed with the calculator's own usable/block/pow2.
question : U64, U64 -> Question
question = |level, round|
    if level <= 1 {
        if round == 1 { { prompt: "How many usable hosts are in a /26?", answer: usable(26), hint: "A /26 holds ${commas(block(26))} addresses; usable hosts exclude network and broadcast." } }
        else if round == 2 { { prompt: "How many total addresses are in a /24?", answer: block(24), hint: "Total addresses are 2^(32 - prefix)." } }
        else if round == 3 { { prompt: "Splitting a /24 into /26 subnets gives how many subnets?", answer: pow2(26 - 24), hint: "Each extra prefix bit doubles the subnet count." } }
        else if round == 4 { { prompt: "How many usable hosts are in a /25?", answer: usable(25), hint: "A /25 is half a /24, minus network and broadcast." } }
        else if round == 5 { { prompt: "500 hosts need the smallest block with what prefix length? Answer the prefix number.", answer: 23, hint: "A /24 gives ${commas(usable(24))} usable hosts, so go one bit shorter." } }
        else { { prompt: "Splitting a /16 into /24 subnets gives how many subnets?", answer: pow2(24 - 16), hint: "That is 2^(24 - 16) subnets." } }
    } else if level == 2 {
        if round == 1 { { prompt: "How many usable hosts are in a /27?", answer: usable(27), hint: "A /27 holds ${commas(block(27))} addresses before excluding network and broadcast." } }
        else if round == 2 { { prompt: "How many usable hosts are in a /20?", answer: usable(20), hint: "A /20 holds ${commas(block(20))} addresses; subtract 2." } }
        else if round == 3 { { prompt: "Splitting a /20 into /24 subnets gives how many subnets?", answer: pow2(24 - 20), hint: "Four extra prefix bits, doubling each time." } }
        else if round == 4 { { prompt: "1000 hosts need the smallest block with what prefix length? Answer the prefix number.", answer: 22, hint: "A /22 gives ${commas(usable(22))} usable hosts; a /23 gives only ${commas(usable(23))}." } }
        else if round == 5 { { prompt: "Aggregating 10.0.0.0/24 and 10.0.1.0/24 gives one block with what prefix length? Answer the prefix number.", answer: 23, hint: "Two adjacent /24s make one block one bit shorter." } }
        else { { prompt: "How many usable hosts are in a /18?", answer: usable(18), hint: "A /18 holds ${commas(block(18))} addresses; subtract 2." } }
    } else {
        if round == 1 { { prompt: "How many usable hosts are in a /28?", answer: usable(28), hint: "A /28 holds ${commas(block(28))} addresses before excluding network and broadcast." } }
        else if round == 2 { { prompt: "Splitting a /12 into /20 subnets gives how many subnets?", answer: pow2(20 - 12), hint: "Eight extra prefix bits." } }
        else if round == 3 { { prompt: "5000 hosts need the smallest block with what prefix length? Answer the prefix number.", answer: 19, hint: "A /19 gives ${commas(usable(19))} usable hosts; a /20 gives only ${commas(usable(20))}." } }
        else if round == 4 { { prompt: "How many usable hosts are in a /17?", answer: usable(17), hint: "A /17 is half a /16, minus network and broadcast." } }
        else if round == 5 { { prompt: "The range 10.0.0.1 to 10.0.0.9 needs how many CIDR blocks to cover exactly?", answer: 4, hint: "Try range 10.0.0.1 10.0.0.9 after the game: /32, /31, /30, /31." } }
        else { { prompt: "How many /64 subnets does an IPv6 /48 hold?", answer: pow2(64 - 48), hint: "That is 2^(64 - 48) subnets." } }
    }

verdict : Game -> Str
verdict = |g| "${if g.phase == "won" { "WIN" } else { "LOSE" }} grade ${grade_for(g.score)} score ${g.score.to_str()} goal ${goal_for(g.level).to_str()} lives ${g.lives.to_str()} streak ${g.streak.to_str()}"

game_lines : Game -> List(Str)
game_lines = |g| {
    hud = "CHALLENGE level ${g.level.to_str()} round ${g.round.to_str()}/6 lives ${g.lives.to_str()} score ${g.score.to_str()} streak ${g.streak.to_str()} goal ${goal_for(g.level).to_str()}"
    danger = if g.phase == "live" and g.lives == 1 { ["DANGER last life!"] } else { [] }
    note = if g.note == "" { [] } else { [g.note] }
    body = if g.phase == "live" {
        ["Round ${g.round.to_str()}: ${question(g.level, g.round).prompt}", "Answer with answer <n> or a bare number. hint costs 25, undo takes back one move, quit/off leaves."]
    } else {
        [verdict(g), if g.phase == "won" { "Type next for a harder set, undo to replay the last move, or quit/off." } else { "Type next to retry this level, undo to replay the last move, or quit/off." }]
    }
    List.concat(List.concat([hud], danger), List.concat(note, body))
}

game_message : Game -> Str
game_message = |g| if g.phase == "live" { g.note } else { "${g.note} ${verdict(g)}" }

with_game : Model, Game, Str -> Model
with_game = |model, g, prev| { ..model, output: game_lines(g), rev: model.rev + 1, ok: Bool.True, message: game_message(g), game: encode_game(g), prev }

start_game : Model, U64, Str -> Model
start_game = |model, level, prev| with_game(model, make_game(level, 1, 0, 3, 0, Bool.False, "live", "CHALLENGE START level ${level.to_str()}: 6 rounds, 3 lives, goal ${goal_for(level).to_str()}"), prev)

is_whole : Str -> Bool
is_whole = |text| match whole(text, 10) { Ok(_) => Bool.True Err(_) => Bool.False }

challenge_cmd : Model, List(Str) -> Model
challenge_cmd = |model, words|
    if List.len(words) == 2 and (Commands.arg(words, 1) == "off" or Commands.arg(words, 1) == "quit") {
        if model.game == "" { Commands.fail(model, "No challenge to leave; type challenge to start.") } else { quit_game(model) }
    } else if List.len(words) != 1 {
        Commands.fail(model, "Use challenge to start, or challenge off to leave.")
    } else if model.game == "" {
        start_game(model, 1, "")
    } else {
        match decode_game(model.game) {
            Ok(g) => if g.phase == "live" {
                Commands.fail(model, "CHALLENGE already live; answer, hint, undo, or quit/off.")
            } else {
                start_game(model, g.level, model.game)
            }
            Err(_) => start_game(model, 1, "")
        }
    }

quit_game : Model -> Model
quit_game = |model| {
    restored = if model.command == "" { { output: [], note: help } } else {
        match run(Str.split_on(model.command, " ")) {
            Ok(result) => { output: result.lines, note: result.note }
            Err(_) => { output: [], note: help }
        }
    }
    { ..model, output: restored.output, rev: model.rev + 1, ok: Bool.True, message: "Challenge off. ${restored.note}", game: "", prev: "" }
}

hint_cmd : Model -> Model
hint_cmd = |model| match decode_game(model.game) {
    Err(_) => Commands.fail(model, "No challenge live; type challenge to start.")
    Ok(g) => if g.phase != "live" {
        Commands.fail(model, "The challenge is finished; type next, undo, or quit/off.")
    } else if g.hint_used {
        Commands.fail(model, "Hint already used this round.")
    } else {
        score = if g.score >= 25 { g.score - 25 } else { 0 }
        with_game(model, make_game(g.level, g.round, score, g.lives, g.streak, Bool.True, "live", "HINT (-25): ${question(g.level, g.round).hint} Score ${score.to_str()}."), model.game)
    }
}

undo_cmd : Model -> Model
undo_cmd = |model| match decode_game(model.prev) {
    Err(_) => Commands.fail(model, "Nothing to undo.")
    Ok(g) => with_game(model, make_game(g.level, g.round, g.score, g.lives, g.streak, g.hint_used, g.phase, "UNDO: back to round ${g.round.to_str()} score ${g.score.to_str()} lives ${g.lives.to_str()}."), "")
}

next_cmd : Model -> Model
next_cmd = |model| match decode_game(model.game) {
    Err(_) => Commands.fail(model, "No challenge live; type challenge to start, or next for the worked-example tour.")
    Ok(g) => if g.phase == "live" {
        Commands.fail(model, "Next is only for a finished challenge; answer this round first, or quit/off.")
    } else {
        start_game(model, if g.phase == "won" { g.level + 1 } else { g.level }, model.game)
    }
}

answer_cmd : Model, List(Str) -> Model
answer_cmd = |model, words|
    if List.len(words) != 2 {
        Commands.fail(model, "Answer with answer <n> or a bare number.")
    } else {
        answer_value(model, Commands.arg(words, 1))
    }

answer_value : Model, Str -> Model
answer_value = |model, text| match decode_game(model.game) {
    Err(_) => Commands.fail(model, "No challenge live; type challenge to start.")
    Ok(g) => if g.phase != "live" {
        Commands.fail(model, "The challenge is finished; type next, undo, or quit/off.")
    } else {
        match whole(text, 10) {
            Err(_) => Commands.fail(model, "Answer with a whole number, such as answer 62.")
            Ok(value) => {
                q = question(g.level, g.round)
                if value == q.answer {
                    gain = 100 + (g.round - 1) * 25 + g.streak * 25
                    score = g.score + gain
                    streak = g.streak + 1
                    head = "CORRECT +${gain.to_str()} score ${score.to_str()} streak ${streak.to_str()} lives ${g.lives.to_str()}."
                    if g.round >= 6 {
                        finish_game(model, g, score, g.lives, streak, head)
                    } else {
                        with_game(model, make_game(g.level, g.round + 1, score, g.lives, streak, Bool.False, "live", head), model.game)
                    }
                } else {
                    lives = if g.lives > 0 { g.lives - 1 } else { 0 }
                    head = "WRONG: the answer was ${commas(q.answer)}. Lives ${lives.to_str()} score ${g.score.to_str()} streak 0."
                    if lives == 0 or g.round >= 6 {
                        finish_game(model, g, g.score, lives, 0, head)
                    } else {
                        with_game(model, make_game(g.level, g.round + 1, g.score, lives, 0, Bool.False, "live", head), model.game)
                    }
                }
            }
        }
    }
}

finish_game : Model, Game, U64, U64, U64, Str -> Model
finish_game = |model, g, score, lives, streak, head| {
    won = lives > 0 and score >= goal_for(g.level)
    with_game(model, make_game(g.level, g.round, score, lives, streak, g.hint_used, if won { "won" } else { "lost" }, head), model.game)
}


## ---- snapshot and restore ------------------------------------------------------

persistence_hint : Model -> Str
persistence_hint = |model|
    if model.pinned {
        "pinned_permanent"
    } else if model.rev > 0 or model.command != "" {
        "auto_saved"
    } else {
        "ephemeral"
    }

jbool : Bool -> Str
jbool = |b| if b { "true" } else { "false" }

jobj : List(Str) -> Str
jobj = |pairs| "{${Str.join_with(pairs, ",")}}"

workspace_snapshot_json : Model -> Str
workspace_snapshot_json = |model| jobj(List.concat([
    "\"schema\":\"id.workspace/v1\"",
    "\"v\":1",
    "\"app_id\":${jq(app_id)}",
    "\"rev\":${U64.to_str(model.rev)}",
    "\"pinned\":${jbool(model.pinned)}",
    "\"command\":${jq(model.command)}",
], if model.game == "" { [] } else { ["\"game\":${jq(model.game)}", "\"prev\":${jq(model.prev)}"] }))

snapshot : Model -> Str
snapshot = |model|
    if model.command == "" and !model.pinned and model.rev == 0 and model.game == "" {
        ""
    } else {
        workspace_snapshot_json(model)
    }

parse_u64_str : Str -> Try(U64, [Bad])
parse_u64_str = |s| {
    bs = Str.to_utf8(s)
    n = List.len(bs)
    if n == 0 or n > 18 {
        Err(Bad)
    } else {
        List.fold(bs, Ok(0), |acc, b| match acc {
            Err(_) => Err(Bad)
            Ok(v) =>
                if b >= 48 and b <= 57 {
                    Ok(v * 10 + U8.to_u64(b - 48))
                } else {
                    Err(Bad)
                }
        })
    }
}

j_str : RocJson, Str -> Try(Str, [Bad])
j_str = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

## An optional string field: absent is "", present-but-wrong-type fails.
j_opt_str : RocJson, Str -> Try(Str, [Bad])
j_opt_str = |j, k| match RocJson.get(j, k) {
    Err(_) => Ok("")
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => Ok(s)
        Err(_) => Err(Bad)
    }
}

j_u64 : RocJson, Str -> Try(U64, [Bad])
j_u64 = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(ns) => parse_u64_str(ns)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_bool : RocJson, Str -> Try(Bool, [Bad])
j_bool = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => Ok(b)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

j_arr : RocJson, Str -> Try(List(RocJson), [Bad])
j_arr = |j, k| match RocJson.get(j, k) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(arr) => Ok(arr)
        Err(_) => Err(Bad)
    }
    Err(_) => Err(Bad)
}

restore_legacy_command : Str -> Model
restore_legacy_command = |text| {
    restored = update(init(0), 1, text)
    if text != "" and restored.ok and restored.command == text { restored } else { init(0) }
}

restore_workspace_json : RocJson -> Model
restore_workspace_json = |root|
    match (j_str(root, "schema"), j_u64(root, "v"), j_str(root, "app_id"), j_u64(root, "rev"), j_bool(root, "pinned"), j_str(root, "command"), j_opt_str(root, "game"), j_opt_str(root, "prev")) {
        (Ok(sc), Ok(ver), Ok(aid), Ok(rev), Ok(pinned), Ok(command), Ok(game), Ok(prev)) if sc == "id.workspace/v1" and ver == 1 and aid == app_id => {
            game_ok = game == "" or (match decode_game(game) { Ok(_) => Bool.True Err(_) => Bool.False })
            prev_ok = prev == "" or (match decode_game(prev) { Ok(_) => Bool.True Err(_) => Bool.False })
            base = if command == "" {
                Ok({ ..init(0), rev, pinned, message: if pinned { "Workspace pinned (persistence_hint: pinned_permanent)." } else { help } })
            } else {
                restored = update(init(0), 1, command)
                if restored.ok and restored.command == command {
                    Ok({ ..restored, rev, pinned, message: if pinned { "Workspace pinned (persistence_hint: pinned_permanent)." } else { restored.message } })
                } else {
                    Err(Bad)
                }
            }
            match base {
                Err(_) => init(0)
                Ok(m) => if !game_ok or !prev_ok or (game == "" and prev != "") {
                    init(0)
                } else if game == "" {
                    m
                } else {
                    match decode_game(game) {
                        Ok(g) => { ..m, rev, pinned, output: game_lines(g), message: game_message(g), ok: Bool.True, game, prev }
                        Err(_) => init(0)
                    }
                }
            }
        }
        _ => init(0)
    }

restore : Str -> Model
restore = |raw|
    if raw == "" or Str.count_utf8_bytes(raw) > max_snapshot_bytes {
        init(0)
    } else if Str.starts_with(raw, "{") {
        match RocJson.decode_bounded(raw, max_snapshot_bytes) {
            Ok(root) => restore_workspace_json(root)
            Err(_) => init(0)
        }
    } else {
        restore_legacy_command(raw)
    }

build_graph_proposal : Model, Str -> Str
build_graph_proposal = |model, ws_json| {
    hint = persistence_hint(model)
    ops = [
        Document("id.workspace/v1:${app_id}:workspace", ws_json),
        TextProperty("$0", "schema", "id.workspace/v1"),
        TextProperty("$0", "app_id", app_id),
        TextProperty("$0", "persistence_hint", hint),
        IntProperty("$0", "rev", U64.to_i64_wrap(model.rev)),
        BoolProperty("$0", "pinned", model.pinned),
        TextProperty("$0", "command", model.command),
    ]
    match Graph.plan_with_limits(ops, { operations: 64, bytes: 65536 }) {
        Ok(plan_json) => plan_json
        Err(_) => "{\"operations\":[]}"
    }
}

build_backup_manifest_json : Model, Str, Str -> Str
build_backup_manifest_json = |model, gp_str, ws_str|
    Backup.manifest_json(app_id, "${app_id}-rev-${U64.to_str(model.rev)}", [
        Backup.artifact("instances/${app_id}/graph-proposal.json", "application/json", gp_str),
        Backup.artifact("instances/${app_id}/workspace.json", "application/json", ws_str),
    ])

records : Model -> Str
records = |model| {
    ws_json = workspace_snapshot_json(model)
    gp_str = build_graph_proposal(model, ws_json)
    hint = persistence_hint(model)
    ws_export = jobj(List.concat([
        "\"schema\":\"id.workspace/v1\"",
        "\"app_id\":${jq(app_id)}",
        "\"rev\":${U64.to_str(model.rev)}",
        "\"pinned\":${jbool(model.pinned)}",
        "\"command\":${jq(model.command)}",
    ], if model.game == "" { [] } else { ["\"game\":${jq(model.game)}", "\"prev\":${jq(model.prev)}"] }))
    backup_obj = build_backup_manifest_json(model, gp_str, ws_json)
    jobj([
        "\"app_id\":${jq(app_id)}",
        "\"message\":${jq(model.message)}",
        "\"ok\":${jbool(model.ok)}",
        "\"lines\":${jarr(List.map(model.output, jq))}",
        "\"workspace_schema\":\"id.workspace/v1\"",
        "\"persistence_hint\":${jq(hint)}",
        "\"workspace_export\":${ws_export}",
        "\"graph_proposal\":${jq(gp_str)}",
        "\"backup_manifest\":${backup_obj}",
    ])
}

## ---- oracles: hand calculation and published reference values -----------------

lines_of : Str -> List(Str)
lines_of = |command| update(init(0), 1, command).output

## The golden fixture from #26032.
expect lines_of("192.168.1.0/26") == [
    "Network: 192.168.1.0/26",
    "Netmask: 255.255.255.192",
    "Wildcard mask: 0.0.0.63",
    "Broadcast: 192.168.1.63",
    "Usable hosts: 62, 192.168.1.1 to 192.168.1.62",
    "Total addresses: 64",
]
expect lines_of("split 192.168.1.0/24 26") == [
    "192.168.1.0/24 splits into 4 /26 subnets of 64 addresses, 62 usable hosts each",
    "192.168.1.0/26: hosts 192.168.1.1 to 192.168.1.62",
    "192.168.1.64/26: hosts 192.168.1.65 to 192.168.1.126",
    "192.168.1.128/26: hosts 192.168.1.129 to 192.168.1.190",
    "192.168.1.192/26: hosts 192.168.1.193 to 192.168.1.254",
]
expect lines_of("cidr 192.168.1.0/26") == lines_of("192.168.1.0/26") and lines_of("split 192.168.1.0/24 /26") == lines_of("split 192.168.1.0/24 26")

## A host address is placed in its network.
expect List.take_first(lines_of("10.1.2.3/8"), 2) == ["Address 10.1.2.3 is in this network", "Network: 10.0.0.0/8"]
expect List.get(lines_of("10.1.2.3/8"), 5) == Ok("Usable hosts: 16,777,214, 10.0.0.1 to 10.255.255.254")

## Boundaries: /0, /31, /32 and a bare address.
expect lines_of("0.0.0.0/0") == [
    "Network: 0.0.0.0/0",
    "Netmask: 0.0.0.0",
    "Wildcard mask: 255.255.255.255",
    "Broadcast: 255.255.255.255",
    "Usable hosts: 4,294,967,294, 0.0.0.1 to 255.255.255.254",
    "Total addresses: 4,294,967,296",
]
expect List.drop_first(lines_of("10.0.0.0/31"), 3) == ["Broadcast: none, both addresses are usable on a point-to-point link", "Usable hosts: 2, 10.0.0.0 to 10.0.0.1", "Total addresses: 2"]
expect lines_of("10.0.0.7") == lines_of("10.0.0.7/32") and List.get(lines_of("10.0.0.7"), 4) == Ok("Usable hosts: 1, 10.0.0.7 to 10.0.0.7")

## Splits: one, many and capped.
expect lines_of("split 10.0.0.0/24 24") == ["10.0.0.0/24 splits into 1 /24 subnet of 256 addresses, 254 usable hosts each", "10.0.0.0/24: hosts 10.0.0.1 to 10.0.0.254"]
expect {
    out = lines_of("split 10.0.0.0/16 24")
    List.len(out) == 18 and List.first(out) == Ok("10.0.0.0/16 splits into 256 /24 subnets of 256 addresses, 254 usable hosts each") and List.last(out) == Ok("and 240 more")
}
expect !update(init(0), 1, "split 10.0.0.0/24 23").ok and !update(init(0), 1, "split 10.0.0.0/8 25").ok

## Aggregation: adjacent blocks merge, nested ones vanish, gaps stay.
expect lines_of("aggregate 10.0.0.0/24 10.0.1.0/24") == ["2 networks combine into 1 block:", "10.0.0.0/23"]
expect lines_of("aggregate 10.0.1.0/24 10.0.0.0/24 10.0.2.0/24 10.0.3.0/24 10.0.0.128/25") == ["5 networks combine into 1 block:", "10.0.0.0/22"]
expect lines_of("aggregate 10.0.1.0/24 10.0.2.0/24") == ["2 networks combine into 2 blocks:", "10.0.1.0/24", "10.0.2.0/24"]
expect lines_of("aggregate 192.168.0.0/24 192.168.1.0/24 192.168.2.0/24") == ["3 networks combine into 2 blocks:", "192.168.0.0/23", "192.168.2.0/24"]

## Ranges to CIDRs.
expect lines_of("range 10.0.0.1 10.0.0.9") == ["10.0.0.1 to 10.0.0.9 is 9 addresses in 4 blocks:", "10.0.0.1/32", "10.0.0.2/31", "10.0.0.4/30", "10.0.0.8/31"]
expect lines_of("range 0.0.0.0 255.255.255.255") == ["0.0.0.0 to 255.255.255.255 is 4,294,967,296 addresses in 1 block:", "0.0.0.0/0"]
expect List.len(lines_of("range 0.0.0.1 255.255.255.254")) == 18

## Masks, prefixes and host counts.
expect lines_of("mask 255.255.255.192") == ["Prefix: /26", "Netmask: 255.255.255.192", "Wildcard mask: 0.0.0.63", "Addresses: 64, 62 usable hosts"]
expect lines_of("mask /20") == ["Prefix: /20", "Netmask: 255.255.240.0", "Wildcard mask: 0.0.15.255", "Addresses: 4,096, 4,094 usable hosts"]
expect lines_of("mask 0.0.0.0") == lines_of("mask 0") and !update(init(0), 1, "mask 255.0.255.0").ok
expect List.first(lines_of("hosts 62")) == Ok("62 hosts need a /26") and List.first(lines_of("hosts 63")) == Ok("63 hosts need a /25")
expect List.first(lines_of("hosts 500")) == Ok("500 hosts need a /23") and List.first(lines_of("hosts 1")) == Ok("1 host needs a /32")
expect List.first(lines_of("hosts 2")) == Ok("2 hosts need a /31") and List.first(lines_of("hosts 4294967294")) == Ok("4,294,967,294 hosts need a /0")
expect !update(init(0), 1, "hosts 0").ok and !update(init(0), 1, "hosts 4294967295").ok

## IPv6 compression follows RFC 5952's own examples.
expect lines_of("2001:db8:0:0:1:0:0:1") == ["Compressed: 2001:db8::1:0:0:1", "Expanded: 2001:0db8:0000:0000:0001:0000:0000:0001"]
expect lines_of("2001:0db8:0000:0000:0000:0000:0000:0001") == ["Compressed: 2001:db8::1", "Expanded: 2001:0db8:0000:0000:0000:0000:0000:0001"]
expect List.first(lines_of("2001:db8:0:1:1:1:1:1")) == Ok("Compressed: 2001:db8:0:1:1:1:1:1")
expect List.first(lines_of("2001:DB8::AB:0:0:0")) == Ok("Compressed: 2001:db8:0:0:ab::")
expect List.first(lines_of("::")) == Ok("Compressed: ::") and List.first(lines_of("::1")) == Ok("Compressed: ::1")
expect List.first(lines_of("ipv6 fe80::")) == Ok("Compressed: fe80::")

## IPv6 prefixes.
expect lines_of("2001:db8::1/64") == [
    "Compressed: 2001:db8::1",
    "Expanded: 2001:0db8:0000:0000:0000:0000:0000:0001",
    "Network: 2001:db8::/64",
    "First: 2001:db8::",
    "Last: 2001:db8::ffff:ffff:ffff:ffff",
    "Addresses: 18,446,744,073,709,551,616 (2^64)",
]
expect List.drop_first(lines_of("2001:db8:abcd:12::/48"), 2) == [
    "Network: 2001:db8:abcd::/48",
    "First: 2001:db8:abcd::",
    "Last: 2001:db8:abcd:ffff:ffff:ffff:ffff:ffff",
    "Addresses: 1,208,925,819,614,629,174,706,176 (2^80)",
    "Holds 65,536 /64 subnets",
]
expect List.get(lines_of("::/0"), 5) == Ok("Addresses: 340,282,366,920,938,463,463,374,607,431,768,211,456 (2^128)")
expect List.get(lines_of("2001:db8::7/128"), 5) == Ok("Addresses: 1 (2^0)")
expect List.get(lines_of("2001:db8:ffff::/35"), 2) == Ok("Network: 2001:db8:e000::/35")

## Malformed input is a typed error that keeps the earlier result.
expect List.all([
    "", "256.0.0.1/24", "10.0.0.0/33", "10.0.0/8", "01.2.3.4", "10.0.0.0/8/8", "split 10.0.0.0/24", "aggregate",
    "range 10.0.0.9 10.0.0.1", "mask 255.255.255.255.0", "hosts many", "1:2:3:4:5:6:7:8:9", "1::2::3", "12345::",
    "::ffff:192.0.2.1", "fe80::1%eth0", "2001:db8::/129", "g::1", ":1:2:3:4:5:6:7", "1:2:3:4:5:6:7::8",
], |command| {
    good = update(init(0), 1, "192.168.1.0/26")
    m = update(good, 1, command)
    !m.ok and m.output == good.output and snapshot(m) == snapshot(good)
})
expect lines_of("1:2:3:4:5:6:7::") == ["Compressed: 1:2:3:4:5:6:7:0", "Expanded: 0001:0002:0003:0004:0005:0006:0007:0000"]

## Save and restore.
expect List.all(["192.168.1.0/26", "split 192.168.1.0/24 26", "aggregate 10.0.0.0/24 10.0.1.0/24", "range 10.0.0.1 10.0.0.9", "mask 255.255.255.192", "hosts 500", "2001:db8::1/64"], |command| {
    m = update(init(0), 1, command)
    r = restore(snapshot(m))
    Str.contains(snapshot(m), "\"schema\":\"id.workspace/v1\"") and Str.contains(snapshot(m), "\"app_id\":\"subnet-cidr\"") and r == m and view(r) == view(m)
})
expect restore("") == init(0) and restore("help") == init(0) and restore("bogus") == init(0) and restore("reset") == init(0)
expect restore("192.168.1.0/26").command == "192.168.1.0/26"
expect lines_of("example") == lines_of("192.168.1.0/26") and init(0).output == [] and init(0).ok
expect Str.contains(view(update(init(0), 1, "example")), "Broadcast: 192.168.1.63")

## R24-M4 persistence parity: wants, persistence_hint, id.workspace/v1, id.backup/v2 BLAKE3 digest, bounded tamper-reject restore
expect wants(init(0)) == "{}"
expect {
    m0 = init(0)
    m_edit = update(m0, 1, "192.168.1.0/26")
    m1 = update(m_edit, 1, "pin")
    m2 = update(m1, 1, "unpin")
    persistence_hint(m0) == "ephemeral"
    and persistence_hint(m_edit) == "auto_saved"
    and persistence_hint(m1) == "pinned_permanent"
    and persistence_hint(m2) == "auto_saved"
    and restore(snapshot(m1)) == m1
}
expect {
    restore("{corrupt") == init(0)
    and restore("{\"schema\":\"id.workspace/v99\",\"v\":1,\"app_id\":\"subnet-cidr\",\"rev\":0,\"pinned\":false,\"command\":\"\"}") == init(0)
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"other-app\",\"rev\":0,\"pinned\":false,\"command\":\"\"}") == init(0)
    and restore(Str.from_utf8_lossy(List.repeat(120, 65537))) == init(0)
}
expect {
    m = update(update(init(0), 1, "192.168.1.0/26"), 1, "pin")
    r = records(m)
    Str.contains(r, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(r, "\"persistence_hint\":\"pinned_permanent\"")
    and (match RocJson.decode(r) {
        Err(_) => Bool.False
        Ok(obj) => {
            gp_ok = match j_str(obj, "graph_proposal") {
                Ok(gp) => Str.contains(gp, "\"operations\"")
                Err(_) => Bool.False
            }
            bm_ok = match RocJson.get(obj, "backup_manifest") {
                Err(_) => Bool.False
                Ok(bm) => match (j_str(bm, "schema"), j_str(bm, "manifest_digest"), j_arr(bm, "entries")) {
                    (Ok(sc), Ok(dg), Ok(ents)) => sc == "id.backup/v2" and List.len(Str.to_utf8(dg)) == 64 and List.len(ents) == 2
                    _ => Bool.False
                }
            }
            gp_ok and bm_ok
        }
    })
}

jq : Str -> Str
jq = |s| Line.json_quote(s)

jarr : List(Str) -> Str
jarr = |items| "[${Str.join_with(items, ",")}]"

# next cycles the worked-example tour; buttons declared; snapshot keeps command.
expect {
    first = update(init(0), 1, "next")
    second = update(first, 1, "next")
    hosts_step = update(second, 1, "next")
    first.ok and first.command == "192.168.1.0/26" and
        second.command == "split 10.0.0.0/24 26" and
        hosts_step.command == "hosts 500" and
        Str.contains(view(first), "[Next]") and
        restore(snapshot(second)).command == second.command
}

## ---- challenge oracles ---------------------------------------------------------

play_cmds : List(Str) -> Model
play_cmds = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))

## A perfect level-1 run (answer <n> and bare numbers) wins with streak
## scoring; next then starts the harder level-2 set, and winning that
## reaches the level-3 set.
expect {
    won = play_cmds(["challenge", "answer 62", "256", "answer 4", "126", "answer 23", "256"])
    level2 = update(won, 1, "next")
    won2 = List.fold(["30", "4094", "16", "22", "23", "16382"], level2, |m, c| update(m, 1, c))
    level3 = update(won2, 1, "next")
    Str.contains(won.message, "WIN grade S score 1350 goal 700 lives 3 streak 6")
    and Str.contains(level2.message, "CHALLENGE START level 2")
    and Str.contains(Str.join_with(level2.output, "\n"), "usable hosts are in a /27")
    and Str.contains(won2.message, "WIN grade S score 1350 goal 800")
    and Str.contains(Str.join_with(level3.output, "\n"), "usable hosts are in a /28")
    and restore(snapshot(won)) == won
}

## Three wrong answers spend the 3 lives (DANGER on the last one) and
## lose; next retries the same level and quit/off leaves it idle.
expect {
    danger = play_cmds(["challenge", "answer 1", "1"])
    lost = update(danger, 1, "answer 1")
    retry = update(lost, 1, "next")
    off = update(retry, 1, "quit")
    Str.contains(Str.join_with(danger.output, "\n"), "DANGER last life!")
    and Str.contains(lost.message, "LOSE grade F score 0 goal 700 lives 0 streak 0")
    and Str.contains(retry.message, "CHALLENGE START level 1")
    and off.game == "" and !(Str.contains(snapshot(off), "\"game\""))
    and restore(snapshot(lost)) == lost
}

## Hint costs 25 once per round; undo takes back the hint (and an
## answer), restoring score and hint availability.
expect {
    hinted = play_cmds(["challenge", "answer 62", "hint"])
    again = update(hinted, 1, "hint")
    undone = update(hinted, 1, "undo")
    rehinted = update(undone, 1, "hint")
    answered = update(rehinted, 1, "answer 256")
    Str.contains(hinted.message, "HINT (-25)") and Str.contains(hinted.message, "Score 75")
    and !again.ok and again.game == hinted.game
    and Str.contains(undone.message, "UNDO: back to round 2 score 100")
    and Str.contains(rehinted.message, "Score 75")
    and Str.contains(answered.message, "CORRECT +150 score 225 streak 2")
    and restore(snapshot(hinted)) == hinted
    and restore(snapshot(answered)) == answered
}

## Idle behaviour is preserved: the tour, calculator, exact idle
## snapshot bytes, legacy restore, and errors outside a game. During a
## game the calculator is paused and the HUD/button row are declared.
expect {
    calc = update(init(0), 1, "192.168.1.0/26")
    live = update(calc, 1, "challenge")
    paused = update(live, 1, "hosts 500")
    snapshot(calc) == "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"subnet-cidr\",\"rev\":1,\"pinned\":false,\"command\":\"192.168.1.0/26\"}"
    and restore("192.168.1.0/26").command == "192.168.1.0/26"
    and !update(init(0), 1, "answer 62").ok
    and !update(init(0), 1, "hint").ok
    and !update(init(0), 1, "undo").ok
    and update(init(0), 1, "next").command == "192.168.1.0/26"
    and !paused.ok and paused.output == live.output and paused.command == calc.command
    and Str.contains(Str.join_with(live.output, "\n"), "CHALLENGE level 1 round 1/6 lives 3 score 0 streak 0 goal 700")
    and Str.contains(view(live), "[Challenge] [Hint] [Undo] [Quit]")
    and Str.contains(view(calc), "[Example] [Next] [Help] [Reset] [Pin] [Challenge] [Hint] [Undo] [Quit]")
    and restore(snapshot(live)) == live
    and update(live, 1, "challenge off").output == calc.output
}
