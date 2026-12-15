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

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_help(panel(model), "Try an example")

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

arg : List(Str), U64 -> Str
arg = |args, index| Commands.arg(args, index)

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, 160) {
    TooLong => { ..model, ok: Bool.False, message: "Use at most 160 UTF-8 bytes. Enter help for an example." }
    Multiline => { ..model, ok: Bool.False, message: Commands.multiline_message }
    Help => { ..model, ok: Bool.True, message: "Describe a subnet with subnet, or split one with split. ${help}" }
    Reset => init(0)
    Example => example(model)
    Submit(words) => apply(model, words)
}

## mode: 1 = subnet, 2 = split. ip is the 32-bit IPv4 address as a U64;
## all mask math is exact integer/bit arithmetic.
Model : { mode : U64, ip : U64, prefix : U64, new_prefix : U64, has_value : Bool, message : Str, ok : Bool }

title = "Subnet, CIDR and IPv6 Calculator"
app_id = "subnet-cidr"
help = "Enter an IPv4 address and a prefix. Try subnet 192.168.1.0 26"

init : U64 -> Model
init = |_seed| { mode: 0, ip: 0, prefix: 0, new_prefix: 0, has_value: Bool.False, message: help, ok: Bool.True }

example : Model -> Model
example = |model| apply(model, ["subnet", "192.168.1.0", "26"])

pow2 : U64 -> U64
pow2 = |n| if n == 0 { 1 } else { 2 * pow2(n - 1) }

parse_u64 : Str -> Try(U64, Str)
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err("BAD")
    } else {
        Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64()))
    }
}

## Parse a dotted quad into its 32-bit value; each octet is 0-255.
parse_ip : Str -> Try(U64, Str)
parse_ip = |text| {
    parts = Str.split_on(text, ".")
    if List.len(parts) != 4 {
        Err("BAD")
    } else {
        List.fold(parts, Ok(0), |acc, part| match acc {
            Err(_) => Err("BAD")
            Ok(v) => match parse_u64(part) {
                Ok(n) => if n > 255 { Err("BAD") } else { Ok(v * 256 + n) }
                Err(_) => Err("BAD")
            }
        })
    }
}

ip_text : U64 -> Str
ip_text = |v| "${((v / 16777216) % 256).to_str()}.${((v / 65536) % 256).to_str()}.${((v / 256) % 256).to_str()}.${(v % 256).to_str()}"

## Host mask for a prefix: the low (32 - prefix) bits set.
host_mask : U64 -> U64
host_mask = |prefix| pow2(32 - prefix) - 1

network_of : U64, U64 -> U64
network_of = |ip, prefix| U64.bitwise_and(ip, U64.bitwise_xor(4294967295, host_mask(prefix)))

apply : Model, List(Str) -> Model
apply = |model, words| match arg(words, 0) {
    "subnet" => {
        if List.len(words) != 3 {
            { ..model, ok: Bool.False, message: "Try subnet 192.168.1.0 26: an IPv4 address and a prefix from 0 to 32." }
        } else {
            match parse_ip(arg(words, 1)) {
                Err(_) => { ..model, ok: Bool.False, message: "Enter a dotted IPv4 address with octets from 0 to 255, e.g. subnet 192.168.1.0 26." }
                Ok(ip) => match parse_u64(arg(words, 2)) {
                    Err(_) => { ..model, ok: Bool.False, message: "Enter the prefix as a whole number from 0 to 32." }
                    Ok(prefix) => {
                        if prefix > 32 {
                            { ..model, ok: Bool.False, message: "An IPv4 prefix is from 0 to 32." }
                        } else {
                            { mode: 1, ip, prefix, new_prefix: 0, has_value: Bool.True, ok: Bool.True, message: "Subnet ${ip_text(network_of(ip, prefix))}/${prefix.to_str()} described." }
                        }
                    }
                }
            }
        }
    }
    "split" => {
        if List.len(words) != 4 {
            { ..model, ok: Bool.False, message: "Try split 192.168.1.0 24 26: address, current prefix, new prefix." }
        } else {
            match parse_ip(arg(words, 1)) {
                Err(_) => { ..model, ok: Bool.False, message: "Enter a dotted IPv4 address with octets from 0 to 255, e.g. split 192.168.1.0 24 26." }
                Ok(ip) => match (parse_u64(arg(words, 2)), parse_u64(arg(words, 3))) {
                    (Ok(prefix), Ok(new_prefix)) => {
                        if prefix > 32 or new_prefix > 32 or new_prefix <= prefix or (new_prefix - prefix) > 4 {
                            { ..model, ok: Bool.False, message: "The new prefix must be from one to four bits longer than the current prefix, and at most 32." }
                        } else {
                            { mode: 2, ip, prefix, new_prefix, has_value: Bool.True, ok: Bool.True, message: "Split into ${pow2(new_prefix - prefix).to_str()} subnets." }
                        }
                    }
                    _ => { ..model, ok: Bool.False, message: "Enter both prefixes as whole numbers, e.g. split 192.168.1.0 24 26." }
                }
            }
        }
    }
    _ => { ..model, ok: Bool.False, message: "Try subnet 192.168.1.0 26 or split 192.168.1.0 24 26." }
}

lines : Model -> List(Str)
lines = |model| {
    if !model.has_value {
        []
    } else if model.mode == 2 {
        count = pow2(model.new_prefix - model.prefix)
        size = pow2(32 - model.new_prefix)
        base = network_of(model.ip, model.prefix)
        header = ["Subnets: ${count.to_str()} of /${model.new_prefix.to_str()}"]
        rows = List.map(List.range({ start: At(0), end: Before(count) }), |i| "Subnet ${(i + 1).to_str()}: ${ip_text(base + i * size)}/${model.new_prefix.to_str()}")
        List.concat(header, rows)
    } else {
        hm = host_mask(model.prefix)
        net = network_of(model.ip, model.prefix)
        broadcast = net + hm
        usable = if model.prefix >= 31 { 0 } else { pow2(32 - model.prefix) - 2 }
        [
            "Network: ${ip_text(net)}/${model.prefix.to_str()}",
            "Netmask: ${ip_text(U64.bitwise_xor(4294967295, hm))}",
            "Wildcard: ${ip_text(hm)}",
            "Broadcast: ${ip_text(broadcast)}",
            "Hosts: ${pow2(32 - model.prefix).to_str()}",
            "Usable hosts: ${usable.to_str()}",
            "First usable: ${ip_text(net + 1)}",
            "Last usable: ${ip_text(broadcast - 1)}",
        ]
    }
}

snapshot : Model -> Str
snapshot = |model| {
    if !model.has_value {
        ""
    } else if model.mode == 2 {
        "split ${ip_text(model.ip)} ${model.prefix.to_str()} ${model.new_prefix.to_str()}"
    } else {
        "subnet ${ip_text(model.ip)} ${model.prefix.to_str()}"
    }
}

restore : Str -> Model
restore = |text| {
    if Str.starts_with(text, "subnet ") or Str.starts_with(text, "split ") {
        update(init(0), 1, text)
    } else {
        init(0)
    }
}

## Oracles: the issue's worked example - 192.168.1.0/26 spans 64
## addresses (.0-.63), so the broadcast is .63 and 64 - 2 = 62 hosts are
## usable; a /24 split at /26 gives four subnets stepping by 64.
expect lines(example(init(0))) == [
    "Network: 192.168.1.0/26",
    "Netmask: 255.255.255.192",
    "Wildcard: 0.0.0.63",
    "Broadcast: 192.168.1.63",
    "Hosts: 64",
    "Usable hosts: 62",
    "First usable: 192.168.1.1",
    "Last usable: 192.168.1.62",
]
expect lines(update(init(0), 1, "split 192.168.1.0 24 26")) == [
    "Subnets: 4 of /26",
    "Subnet 1: 192.168.1.0/26",
    "Subnet 2: 192.168.1.64/26",
    "Subnet 3: 192.168.1.128/26",
    "Subnet 4: 192.168.1.192/26",
]
expect lines(update(init(0), 1, "subnet 10.0.0.5 8")) == [
    "Network: 10.0.0.0/8",
    "Netmask: 255.0.0.0",
    "Wildcard: 0.255.255.255",
    "Broadcast: 10.255.255.255",
    "Hosts: 16777216",
    "Usable hosts: 16777214",
    "First usable: 10.0.0.1",
    "Last usable: 10.255.255.254",
]
expect !update(init(0), 1, "subnet 192.168.1.0 33").ok
expect !update(init(0), 1, "subnet 192.168.1.256 26").ok
expect !update(init(0), 1, "subnet 192.168.1 26").ok
expect !update(init(0), 1, "split 192.168.1.0 26 24").ok
expect !update(init(0), 1, "split 192.168.1.0 24 30").ok
expect update(example(init(0)), 1, "subnet bad 26").ip == example(init(0)).ip
expect restore(snapshot(example(init(0)))) == example(init(0))
expect restore(snapshot(update(init(0), 1, "split 192.168.1.0 24 26"))) == update(init(0), 1, "split 192.168.1.0 24 26")
expect Str.contains(records(example(init(0))), "Broadcast: 192.168.1.63")
expect Str.contains(view(example(init(0))), "Subnet, CIDR and IPv6 Calculator")
expect Str.contains(stdio_view(update(init(0), 1, "split 192.168.1.0 24 26")), "Subnet 4: 192.168.1.192/26")
