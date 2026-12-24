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

## An IPv4 network: its first address as a number and its prefix length.
Cidr : { base : U64, bits : U64 }

## A peer of this interface. Keys are never made or kept: the config shows
## placeholders for them.
Peer : { name : Str, address : U64, allowed : List(Cidr), endpoint : Str, keepalive : U64 }

Model : { subnet : [Unset, Net(Cidr)], port : U64, peers : List(Peer), showing : [Summary, Config], message : Str, ok : Bool }

title = "WireGuard Peer Planner"
app_id = "wireguard-planner"
help = "Enter subnet and the tunnel network, like subnet 10.6.0.0/24; this interface takes its first address. Then peer <name> [address], allow <name> <cidr,cidr…>, endpoint <name> <host:port>, keepalive <name> <seconds|off>, remove <name>, listen <port>, and config or summary to switch views. IPv4 only."

limit : U64
limit = 512

max_peers : U64
max_peers = 64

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

init : U64 -> Model
init = |_seed| { subnet: Unset, port: 51820, peers: [], showing: Summary, message: help, ok: Bool.True }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 512 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one command at a time.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => init(0)
    Example => List.fold([["subnet", "10.6.0.0/24"], ["peer", "laptop", "10.6.0.2"], ["allow", "laptop", "10.6.0.0/24"], ["peer", "phone"], ["allow", "phone", "10.6.0.0/25"]], init(0), apply)
    Submit(words) => apply(model, words)
}

apply : Model, List(Str) -> Model
apply = |model, words| match words {
    ["subnet", text] => set_subnet(model, text)
    ["peer", name] => add_peer(model, name, "")
    ["peer", name, text] => add_peer(model, name, text)
    ["allow", name, text] => allow(model, name, text)
    ["endpoint", name, text] => with_peer(model, name, |peer| if text == "none" {
        Ok(({ ..peer, endpoint: "" }, "Cleared ${name}'s endpoint."))
    } else {
        match endpoint_of(text) {
            Ok(found) => Ok(({ ..peer, endpoint: found }, "Set ${name}'s endpoint to ${found}."))
            Err(e) => Err(e)
        }
    })
    ["keepalive", name, text] => with_peer(model, name, |peer| match seconds_of(text) {
        Ok(n) if n == 0 => Ok(({ ..peer, keepalive: 0 }, "Turned off keepalive for ${name}."))
        Ok(n) => Ok(({ ..peer, keepalive: n }, "${name} sends a keepalive every ${n.to_str()} seconds."))
        Err(_) => Err("Give keepalive a number of seconds from 0 to 65535, or off. 25 suits a peer behind NAT.")
    })
    ["remove", name] => match find(model.peers, name) {
        Ok(_) => Commands.succeed({ ..model, peers: List.keep_if(model.peers, |p| p.name != name) }, "Removed ${name}.")
        Err(_) => Commands.fail(model, no_peer(model, name))
    }
    ["listen", text] => match port_of(text) {
        Ok(port) => Commands.succeed({ ..model, port }, "This interface listens on UDP port ${port.to_str()}.")
        Err(_) => Commands.fail(model, "Give listen a UDP port from 1 to 65535, like listen 51820.")
    }
    ["config"] => Commands.succeed({ ..model, showing: Config }, "Showing the config for this interface. Replace each <…> key with a key made on that device with wg genkey and wg pubkey.")
    ["summary"] => Commands.succeed({ ..model, showing: Summary }, "Showing the plan.")
    _ => Commands.fail(model, help)
}

# --- Addresses ---

## 2 to the power `n`.
power : U64 -> U64
power = |n| if n == 0 { 1 } else { 2 * power(n - 1) }

size_of : Cidr -> U64
size_of = |net| power(32 - net.bits)

contains : Cidr, U64 -> Bool
contains = |net, address| address >= net.base and address < net.base + size_of(net)

## Two networks overlap exactly when the larger one holds the other's start.
overlaps : Cidr, Cidr -> Bool
overlaps = |a, b| if a.bits <= b.bits { contains(a, b.base) } else { contains(b, a.base) }

octet : Str -> Try(U64, [Invalid])
octet = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 3 or !List.all(bytes, |b| b >= 48 and b <= 57) or (List.len(bytes) > 1 and List.first(bytes) == Ok(48)) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        if value > 255 { Err(Invalid) } else { Ok(value) }
    }
}

address_of : Str -> Try(U64, Str)
address_of = |text| match Str.split_on(text, ".") {
    [a, b, c, d] => match (octet(a), octet(b), octet(c), octet(d)) {
        (Ok(w), Ok(x), Ok(y), Ok(z)) => Ok(((w * 256 + x) * 256 + y) * 256 + z)
        _ => Err("${quoted(text)} is not an IPv4 address. Write four numbers from 0 to 255 without leading zeros, like 10.6.0.2.")
    }
    _ => Err("${quoted(text)} is not an IPv4 address. Write four numbers from 0 to 255 without leading zeros, like 10.6.0.2.")
}

quoted : Str -> Str
quoted = |text| "'${text}'"

dotted : U64 -> Str
dotted = |address| "${(address // 16777216).to_str()}.${(address // 65536 % 256).to_str()}.${(address // 256 % 256).to_str()}.${(address % 256).to_str()}"

shown : Cidr -> Str
shown = |net| "${dotted(net.base)}/${net.bits.to_str()}"

## A network like 10.6.0.0/24, or one address as a /32.
cidr_of : Str -> Try(Cidr, Str)
cidr_of = |text| {
    parts = Str.split_on(text, "/")
    address = address_of(List.first(parts) ?? "")
    prefix = match parts {
        [_] => Ok(32)
        [_, bits] => match octet(bits) {
            Ok(n) if n <= 32 => Ok(n)
            _ => Err("The prefix after / must be from 0 to 32, not ${quoted(bits)}.")
        }
        _ => Err("${quoted(text)} has more than one /. Write a network like 10.6.0.0/24.")
    }
    match (address, prefix) {
        (Err(e), _) => Err(e)
        (_, Err(e)) => Err(e)
        (Ok(start), Ok(bits)) => {
            block = power(32 - bits)
            if start % block == 0 {
                Ok({ base: start, bits })
            } else {
                Err("${text} has host bits set; the network that holds it is ${shown({ base: start - start % block, bits })}.")
            }
        }
    }
}

# --- Changes ---

set_subnet : Model, Str -> Model
set_subnet = |model, text| match cidr_of(text) {
    Err(e) => Commands.fail(model, e)
    Ok(net) => {
        outside = List.keep_if(model.peers, |p| !contains(net, p.address) or p.address == net.base + 1 or p.address + 1 == net.base + size_of(net))
        if net.bits < 8 or net.bits > 30 {
            Commands.fail(model, "Use a tunnel subnet from /8 to /30; a /31 or /32 has no room for this interface and a peer.")
        } else {
            match List.first(outside) {
                Ok(peer) => Commands.fail(model, "${peer.name}'s address ${dotted(peer.address)} is not a peer address in ${shown(net)}. Move or remove ${peer.name} first.")
                Err(_) => Commands.succeed({ ..model, subnet: Net(net) }, "Tunnel subnet ${shown(net)}: ${(size_of(net) - 2).to_str()} usable addresses; this interface is ${dotted(net.base + 1)}.")
            }
        }
    }
}

valid_name : Str -> Bool
valid_name = |name| {
    bytes = Str.to_utf8(name)
    !List.is_empty(bytes) and List.len(bytes) <= 32 and List.all(bytes, |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 45 or b == 95)
}

find : List(Peer), Str -> Try(Peer, [NotFound])
find = |peers, name| List.find_first(peers, |p| p.name == name)

no_peer : Model, Str -> Str
no_peer = |model, name| {
    if List.is_empty(model.peers) {
        "There is no peer named ${name} yet. Add one with peer ${name}."
    } else {
        "There is no peer named ${name}. The peers are ${Str.join_with(List.map(model.peers, |p| p.name), ", ")}."
    }
}

## The first free peer address after this interface's.
next_free : Cidr, List(Peer), U64 -> Try(U64, [Full])
next_free = |net, peers, candidate| {
    if candidate + 1 >= net.base + size_of(net) {
        Err(Full)
    } else if List.any(peers, |p| p.address == candidate) {
        next_free(net, peers, candidate + 1)
    } else {
        Ok(candidate)
    }
}

add_peer : Model, Str, Str -> Model
add_peer = |model, name, text| match model.subnet {
    Unset => Commands.fail(model, "Set the tunnel subnet first, like subnet 10.6.0.0/24.")
    Net(net) => {
        chosen = if text == "" {
            match next_free(net, model.peers, net.base + 2) {
                Ok(address) => Ok(address)
                Err(_) => Err("Every address in ${shown(net)} is taken.")
            }
        } else {
            match address_of(Str.join_with(List.take_first(Str.split_on(text, "/"), 1), "")) {
                Err(e) => Err(e)
                Ok(address) => {
                    if !Str.ends_with(text, "/32") and Str.contains(text, "/") {
                        Err("A peer's own address is one address; write it without a prefix or as /32, like 10.6.0.2.")
                    } else if !contains(net, address) or address == net.base or address + 1 == net.base + size_of(net) {
                        Err("${dotted(address)} is not a peer address in ${shown(net)}; use ${dotted(net.base + 2)} to ${dotted(net.base + size_of(net) - 2)}.")
                    } else if address == net.base + 1 {
                        Err("${dotted(address)} is this interface's own address.")
                    } else {
                        match List.find_first(model.peers, |p| p.address == address) {
                            Ok(other) => Err("${dotted(address)} already belongs to ${other.name}.")
                            Err(_) => Ok(address)
                        }
                    }
                }
            }
        }
        if !valid_name(name) {
            Commands.fail(model, "Name a peer with up to 32 letters, digits, - or _, like laptop.")
        } else if List.any(model.peers, |p| p.name == name) {
            Commands.fail(model, "There is already a peer named ${name}.")
        } else if List.len(model.peers) >= max_peers {
            Commands.fail(model, "This planner holds at most 64 peers.")
        } else {
            match chosen {
                Err(e) => Commands.fail(model, e)
                Ok(address) => {
                    peer = { name, address, allowed: [{ base: address, bits: 32 }], endpoint: "", keepalive: 0 }
                    Commands.succeed({ ..model, peers: List.append(model.peers, peer) }, "Added ${name} at ${dotted(address)} with AllowedIPs ${dotted(address)}/32.")
                }
            }
        }
    }
}

allow : Model, Str, Str -> Model
allow = |model, name, text| {
    match parse_nets(Str.split_on(text, ",")) {
        Err(e) => Commands.fail(model, e)
        Ok(nets) => {
            if List.len(nets) > 16 {
                Commands.fail(model, "Give a peer at most 16 AllowedIPs networks.")
            } else {
                changed = with_peer(model, name, |peer| Ok(({ ..peer, allowed: nets }, "Set ${name}'s AllowedIPs to ${Str.join_with(List.map(nets, shown), ", ")}.")))
                if changed.ok {
                    count = List.len(clashes(changed.peers))
                    tail = if count == 0 { " No overlaps." } else if count == 1 { " 1 overlap; see Overlap below." } else { " ${count.to_str()} overlaps; see Overlap below." }
                    { ..changed, message: Str.concat(changed.message, tail) }
                } else {
                    changed
                }
            }
        }
    }
}

## Read a comma-separated AllowedIPs list, stopping at the first bad network.
parse_nets : List(Str) -> Try(List(Cidr), Str)
parse_nets = |items| List.fold(items, Ok([]), |acc, item| match acc {
    Err(e) => Err(e)
    Ok(found) => match cidr_of(item) {
        Err(e) => Err(e)
        Ok(net) => Ok(List.append(found, net))
    }
})

## Change one peer, or say why not.
with_peer : Model, Str, (Peer -> Try((Peer, Str), Str)) -> Model
with_peer = |model, name, change| match find(model.peers, name) {
    Err(_) => Commands.fail(model, no_peer(model, name))
    Ok(peer) => match change(peer) {
        Ok((updated, message)) => Commands.succeed({ ..model, peers: List.map(model.peers, |p| if p.name == name { updated } else { p }) }, message)
        Err(e) => Commands.fail(model, e)
    }
}

port_of : Str -> Try(U64, [Invalid])
port_of = |text| match seconds_of(text) {
    Ok(n) if n >= 1 => Ok(n)
    _ => Err(Invalid)
}

## A whole number from 0 to 65535, or off for 0.
seconds_of : Str -> Try(U64, [Invalid])
seconds_of = |text| {
    bytes = Str.to_utf8(text)
    if text == "off" {
        Ok(0)
    } else if List.is_empty(bytes) or List.len(bytes) > 5 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        Err(Invalid)
    } else {
        value = List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
        if value > 65535 { Err(Invalid) } else { Ok(value) }
    }
}

## host:port, with the host a name, an IPv4 address or [IPv6].
endpoint_of : Str -> Try(Str, Str)
endpoint_of = |text| {
    bytes = Str.to_utf8(text)
    split = last_colon(bytes, 0, Err(None))
    problem = "Write the endpoint as host:port, like vpn.example.com:51820 or [2001:db8::1]:51820."
    match split {
        Err(_) => Err(problem)
        Ok(at) => {
            host = List.take_first(bytes, at)
            port_text = Str.from_utf8_lossy(List.drop_first(bytes, at + 1))
            bracketed = List.first(host) == Ok(91) and List.last(host) == Ok(93) and List.len(host) > 2
            plain = !List.is_empty(host) and List.all(host, |b| (b >= 48 and b <= 57) or (b >= 65 and b <= 90) or (b >= 97 and b <= 122) or b == 45 or b == 46)
            six = bracketed and List.all(List.drop_last(List.drop_first(host, 1), 1), |b| (b >= 48 and b <= 58) or (b >= 65 and b <= 70) or (b >= 97 and b <= 102) or b == 46)
            match port_of(port_text) {
                Ok(_) if plain or six => Ok(text)
                Ok(_) => Err(problem)
                Err(_) => Err("The endpoint's port must be from 1 to 65535, not ${quoted(port_text)}.")
            }
        }
    }
}

last_colon : List(U8), U64, Try(U64, [None]) -> Try(U64, [None])
last_colon = |bytes, index, found| match List.get(bytes, index) {
    Err(_) => found
    Ok(b) => last_colon(bytes, index + 1, if b == 58 { Ok(index) } else { found })
}

# --- Views ---

## Every pair of overlapping networks held by two different peers.
clashes : List(Peer) -> List(Str)
clashes = |peers| {
    indexed = List.map_with_index(peers, |peer, i| { peer, i })
    List.join(List.map(indexed, |left| List.join(List.map(List.drop_first(indexed, left.i + 1), |right| clash_lines(left.peer, right.peer)))))
}

clash_lines : Peer, Peer -> List(Str)
clash_lines = |first, second| List.join(List.map(first.allowed, |a| List.keep_oks(second.allowed, |b| clash_of(first.name, a, second.name, b))))

clash_of : Str, Cidr, Str, Cidr -> Try(Str, [None])
clash_of = |first, a, second, b| {
    if !overlaps(a, b) {
        Err(None)
    } else if a.bits == b.bits {
        Ok("Overlap: ${first} and ${second} both allow ${shown(a)}; WireGuard keeps it only for ${second}, the later peer.")
    } else if a.bits < b.bits {
        Ok("Overlap: ${second}'s ${shown(b)} is inside ${first}'s ${shown(a)}, so traffic to ${shown(b)} goes to ${second}, not ${first}.")
    } else {
        Ok("Overlap: ${first}'s ${shown(a)} is inside ${second}'s ${shown(b)}, so traffic to ${shown(a)} goes to ${first}, not ${second}.")
    }
}

## A peer whose own address its AllowedIPs leave out can't send through the tunnel.
coverage : List(Peer) -> List(Str)
coverage = |peers| List.keep_oks(peers, |p| if List.any(p.allowed, |net| contains(net, p.address)) { Err(None) } else { Ok("Check: ${p.name}'s AllowedIPs leave out its own address ${dotted(p.address)}, so packets from it are dropped.") })

peer_line : Peer -> Str
peer_line = |peer| {
    far = if peer.endpoint == "" { "no endpoint" } else { "endpoint ${peer.endpoint}" }
    alive = if peer.keepalive == 0 { "keepalive off" } else { "keepalive ${peer.keepalive.to_str()}s" }
    "${peer.name} ${dotted(peer.address)}: AllowedIPs ${Str.join_with(List.map(peer.allowed, shown), ", ")}; ${far}; ${alive}"
}

lines : Model -> List(Str)
lines = |model| match model.subnet {
    Unset => []
    Net(net) => match model.showing {
        Config => config(model, net)
        Summary => {
            head = "Subnet ${shown(net)}: this interface is ${dotted(net.base + 1)}, ${List.len(model.peers).to_str()} of ${(size_of(net) - 3).to_str()} peer addresses used"
            found = List.concat(clashes(model.peers), coverage(model.peers))
            tail = if List.is_empty(found) and !List.is_empty(model.peers) { ["No AllowedIPs overlap."] } else { found }
            List.concat(List.prepend(List.map(model.peers, peer_line), head), tail)
        }
    }
}

config : Model, Cidr -> List(Str)
config = |model, net| {
    head_lines = ["[Interface]", "Address = ${dotted(net.base + 1)}/${net.bits.to_str()}", "ListenPort = ${model.port.to_str()}", "PrivateKey = <this interface's private key>"]
    List.concat(head_lines, List.join(List.map(model.peers, peer_block)))
}

peer_block : Peer -> List(Str)
peer_block = |peer| {
    far = if peer.endpoint == "" { [] } else { ["Endpoint = ${peer.endpoint}"] }
    alive = if peer.keepalive == 0 { [] } else { ["PersistentKeepalive = ${peer.keepalive.to_str()}"] }
    List.concat(List.concat(["", "[Peer]", "# ${peer.name}", "PublicKey = <${peer.name}'s public key>", "AllowedIPs = ${Str.join_with(List.map(peer.allowed, shown), ", ")}"], far), alive)
}

# --- Snapshots ---

snapshot : Model -> Str
snapshot = |model| {
    subnet_line = match model.subnet {
        Unset => "subnet unset"
        Net(net) => "subnet ${shown(net)}"
    }
    showing_line = match model.showing {
        Summary => "view summary"
        Config => "view config"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    peer_lines = List.map(model.peers, |p| {
        far = if p.endpoint == "" { "-" } else { p.endpoint }
        "peer ${p.name} ${dotted(p.address)} ${Str.join_with(List.map(p.allowed, shown), ",")} ${far} ${p.keepalive.to_str()}"
    })
    Str.join_with(List.concat(["wireguard-planner 1", subnet_line, "listen ${model.port.to_str()}", showing_line, ok_line, "message ${model.message}"], peer_lines), "\n")
}

restore : Str -> Model
restore = |text| {
    parts = Str.split_on(text, "\n")
    header = List.take_first(parts, 6)
    rebuilt = match header {
        ["wireguard-planner 1", subnet_line, port_line, showing_line, ok_line, message_line] => {
            subnet = if subnet_line == "subnet unset" {
                Ok(Unset)
            } else {
                match cidr_of(after(subnet_line, "subnet ")) {
                    Ok(net) => Ok(Net(net))
                    Err(_) => Err(Invalid)
                }
            }
            port = port_of(after(port_line, "listen "))
            showing = if showing_line == "view config" { Ok(Config) } else if showing_line == "view summary" { Ok(Summary) } else { Err(Invalid) }
            peers = parse_peers(List.drop_first(parts, 6))
            match (subnet, port, showing, peers) {
                (Ok(s), Ok(p), Ok(v), Ok(list)) if Str.starts_with(message_line, "message ") => Ok({ subnet: s, port: p, showing: v, peers: list, ok: ok_line == "ok 1", message: after(message_line, "message ") })
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot(state) == text => state
        _ => init(0)
    }
}

after : Str, Str -> Str
after = |line, prefix| if Str.starts_with(line, prefix) { Str.from_utf8_lossy(List.drop_first(Str.to_utf8(line), Str.count_utf8_bytes(prefix))) } else { "" }

## Read the saved peer lines, stopping at the first one that doesn't parse.
parse_peers : List(Str) -> Try(List(Peer), [Invalid])
parse_peers = |rows| List.fold(rows, Ok([]), |acc, line| match acc {
    Err(e) => Err(e)
    Ok(kept) => match peer_of(line) {
        Err(_) => Err(Invalid)
        Ok(peer) => Ok(List.append(kept, peer))
    }
})

peer_of : Str -> Try(Peer, [Invalid])
peer_of = |line| match Str.split_on(line, " ") {
    ["peer", name, address_text, allowed_text, far, alive] => {
        nets = match parse_nets(Str.split_on(allowed_text, ",")) {
            Ok(list) => Ok(list)
            Err(_) => Err(Invalid)
        }
        match (address_of(address_text), nets, seconds_of(alive)) {
            (Ok(address), Ok(allowed), Ok(keepalive)) if valid_name(name) => Ok({ name, address, allowed, endpoint: if far == "-" { "" } else { far }, keepalive })
            _ => Err(Invalid)
        }
    }
    _ => Err(Invalid)
}

# --- Tests ---

enter : Model, List(Str) -> Model
enter = |model, commands| List.fold(commands, model, |m, command| update(m, 1, command))

fixture = update(init(0), 1, "example")

# The issue's worked example: one peer with 10.6.0.0/24 is fine, a second with 10.6.0.0/25 clashes.
first_peer = enter(init(0), ["subnet 10.6.0.0/24", "peer laptop 10.6.0.2/32", "allow laptop 10.6.0.0/24"])
expect lines(first_peer) == [
    "Subnet 10.6.0.0/24: this interface is 10.6.0.1, 1 of 253 peer addresses used",
    "laptop 10.6.0.2: AllowedIPs 10.6.0.0/24; no endpoint; keepalive off",
    "No AllowedIPs overlap.",
]
expect first_peer.message == "Set laptop's AllowedIPs to 10.6.0.0/24. No overlaps."
expect lines(fixture) == [
    "Subnet 10.6.0.0/24: this interface is 10.6.0.1, 2 of 253 peer addresses used",
    "laptop 10.6.0.2: AllowedIPs 10.6.0.0/24; no endpoint; keepalive off",
    "phone 10.6.0.3: AllowedIPs 10.6.0.0/25; no endpoint; keepalive off",
    "Overlap: phone's 10.6.0.0/25 is inside laptop's 10.6.0.0/24, so traffic to 10.6.0.0/25 goes to phone, not laptop.",
]
expect fixture.message == "Set phone's AllowedIPs to 10.6.0.0/25. 1 overlap; see Overlap below."
expect lines(enter(fixture, ["allow phone 10.6.0.3,10.6.0.0/24"])) == [
    "Subnet 10.6.0.0/24: this interface is 10.6.0.1, 2 of 253 peer addresses used",
    "laptop 10.6.0.2: AllowedIPs 10.6.0.0/24; no endpoint; keepalive off",
    "phone 10.6.0.3: AllowedIPs 10.6.0.3/32, 10.6.0.0/24; no endpoint; keepalive off",
    "Overlap: phone's 10.6.0.3/32 is inside laptop's 10.6.0.0/24, so traffic to 10.6.0.3/32 goes to phone, not laptop.",
    "Overlap: laptop and phone both allow 10.6.0.0/24; WireGuard keeps it only for phone, the later peer.",
]
expect List.last(lines(enter(fixture, ["allow laptop 10.6.0.2", "allow phone 192.168.1.0/24"]))) == Ok("Check: phone's AllowedIPs leave out its own address 10.6.0.3, so packets from it are dropped.")

# The rendered config uses placeholders for every key.
expect lines(enter(fixture, ["endpoint laptop vpn.example.com:51820", "keepalive phone 25", "listen 51000", "config"])) == [
    "[Interface]",
    "Address = 10.6.0.1/24",
    "ListenPort = 51000",
    "PrivateKey = <this interface's private key>",
    "",
    "[Peer]",
    "# laptop",
    "PublicKey = <laptop's public key>",
    "AllowedIPs = 10.6.0.0/24",
    "Endpoint = vpn.example.com:51820",
    "",
    "[Peer]",
    "# phone",
    "PublicKey = <phone's public key>",
    "AllowedIPs = 10.6.0.0/25",
    "PersistentKeepalive = 25",
]
expect List.get(lines(update(fixture, 1, "endpoint phone [2001:db8::1]:51820")), 2) == Ok("phone 10.6.0.3: AllowedIPs 10.6.0.0/25; endpoint [2001:db8::1]:51820; keepalive off")

# Addresses fill in order and skip taken ones; the subnet's edges are refused.
expect List.map(enter(init(0), ["subnet 10.0.0.0/30", "peer a"]).peers, |p| dotted(p.address)) == ["10.0.0.2"]
expect enter(init(0), ["subnet 10.0.0.0/30", "peer a", "peer b"]).message == "Every address in 10.0.0.0/30 is taken."
expect List.map(enter(init(0), ["subnet 10.6.0.0/24", "peer a 10.6.0.3", "peer b", "peer c"]).peers, |p| dotted(p.address)) == ["10.6.0.3", "10.6.0.2", "10.6.0.4"]
expect update(fixture, 1, "peer x 10.6.0.255").message == "10.6.0.255 is not a peer address in 10.6.0.0/24; use 10.6.0.2 to 10.6.0.254."
expect update(fixture, 1, "peer x 10.6.0.1").message == "10.6.0.1 is this interface's own address."
expect update(fixture, 1, "peer x 10.6.0.2").message == "10.6.0.2 already belongs to laptop."
expect update(fixture, 1, "peer x 10.6.0.9/24").message == "A peer's own address is one address; write it without a prefix or as /32, like 10.6.0.2."
expect update(fixture, 1, "subnet 10.6.0.0/25").message == "Tunnel subnet 10.6.0.0/25: 126 usable addresses; this interface is 10.6.0.1."
expect update(fixture, 1, "subnet 10.7.0.0/24").message == "laptop's address 10.6.0.2 is not a peer address in 10.7.0.0/24. Move or remove laptop first."

# Typed errors leave the plan alone.
expect update(init(0), 1, "subnet 10.6.0.5/24").message == "10.6.0.5/24 has host bits set; the network that holds it is 10.6.0.0/24."
expect update(init(0), 1, "subnet 10.6.0.0/31").message == "Use a tunnel subnet from /8 to /30; a /31 or /32 has no room for this interface and a peer."
expect update(init(0), 1, "subnet 10.06.0.0/24").message == "'10.06.0.0' is not an IPv4 address. Write four numbers from 0 to 255 without leading zeros, like 10.6.0.2."
expect update(init(0), 1, "peer a").message == "Set the tunnel subnet first, like subnet 10.6.0.0/24."
expect update(fixture, 1, "allow tablet 10.6.0.0/24").message == "There is no peer named tablet. The peers are laptop, phone."
expect update(fixture, 1, "endpoint phone vpn:0").message == "The endpoint's port must be from 1 to 65535, not '0'."
expect update(fixture, 1, "allow phone 10.6.0.0/33").message == "The prefix after / must be from 0 to 32, not '33'."
expect List.all(["subnet x", "peer bad!name", "peer laptop", "allow phone 1.2.3.4/8", "endpoint phone nohostport", "keepalive phone 70000", "listen 0", "remove tablet", "nonsense", "config now"], |command| {
    after_state = update(fixture, 1, command)
    !after_state.ok and after_state.peers == fixture.peers and after_state.subnet == fixture.subnet
})
expect update(fixture, 1, "remove laptop").peers == List.drop_first(fixture.peers, 1)

# Snapshots restore the same state and view.
expect restore(snapshot(fixture)) == fixture
expect {
    busy = enter(fixture, ["endpoint laptop vpn.example.com:51820", "keepalive phone 25", "listen 51000", "config", "subnet 99"])
    restore(snapshot(busy)) == busy
}
expect restore(snapshot(init(0))) == init(0)
expect restore("wireguard-planner 1\nsubnet 10.6.0.0/24\nlisten 51820\nview summary\nok 1\nmessage hi\npeer a 10.6.0.2 10.6.0.9/24 - 0") == init(0)
