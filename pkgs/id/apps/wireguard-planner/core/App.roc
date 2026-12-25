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

Model : { subnet : [Unset, Net(Cidr)], port : U64, peers : List(Peer), showing : [Summary, Config], message : Str, ok : Bool, game_level : U64, game_score : U64, game_lives : U64, game_tries : U64, game_pick : U64, game_hints : U64, game_streak : U64, game_status : U64, prev_level : U64, prev_score : U64, prev_lives : U64, prev_tries : U64, prev_pick : U64, prev_hints : U64, prev_streak : U64, prev_status : U64, has_prev : Bool }

title = "WireGuard Peer Planner"
app_id = "wireguard-planner"
help = "Enter subnet and the tunnel network, like subnet 10.6.0.0/24; this interface takes its first address. Then peer <name> [address], allow <name> <cidr,cidr…>, endpoint <name> <host:port>, keepalive <name> <seconds|off>, remove <name>, listen <port>, and config or summary to switch views. IPv4 only."
game_help = "Challenge: play the 8-job arcade campaign (answer <n> or a bare number, + / - sets your pick then answer commits it, hint, undo, next, quit)."

limit : U64
limit = 512

max_peers : U64
max_peers = 64

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: display_lines(model), message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| Panel.with_actions(panel(model), "Try an example", [
    { id: "play", action: "play", label: "Play" },
    { id: "answer", action: "answer", label: "Answer" },
    { id: "plus", action: "+", label: "+" },
    { id: "minus", action: "-", label: "-" },
    { id: "hint", action: "hint", label: "Hint" },
    { id: "undo", action: "undo", label: "Undo" },
    { id: "next", action: "next", label: "Next" },
    { id: "quit", action: "quit", label: "Quit" },
    { id: "reset", action: "reset", label: "Reset" },
])

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |_seed| { subnet: Unset, port: 51820, peers: [], showing: Summary, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_pick: 1, game_hints: 0, game_streak: 0, game_status: 0, prev_level: 0, prev_score: 0, prev_lives: 0, prev_tries: 0, prev_pick: 1, prev_hints: 0, prev_streak: 0, prev_status: 0, has_prev: Bool.False }

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 512 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one command at a time.")
    Help => { ..model, ok: Bool.True, message: "${help} ${game_help}" }
    Reset => init(0)
    Example => List.fold([["subnet", "10.6.0.0/24"], ["peer", "laptop", "10.6.0.2"], ["allow", "laptop", "10.6.0.0/24"], ["peer", "phone"], ["allow", "phone", "10.6.0.0/25"]], init(0), apply_plan)
    Submit(words) => apply(model, words)
}

## Game commands route first. Mid-job the planner is paused so a stale
## plan can never answer a job; after a win or loss, using the planner
## clears the campaign.
apply : Model, List(Str) -> Model
apply = |model, words| match Commands.arg(words, 0) {
    "play" => handle_next(model, words)
    "start" => handle_next(model, words)
    "begin" => handle_next(model, words)
    "next" => handle_next(model, words)
    "again" => handle_next(model, words)
    "answer" => handle_answer(model, words)
    "guess" => handle_answer(model, words)
    "submit" => handle_answer(model, words)
    "enter" => handle_answer(model, ["answer"])
    "go" => handle_answer(model, ["answer"])
    "hint" => handle_hint(model, words)
    "clue" => handle_hint(model, words)
    "+" => adjust_pick(model, Bool.True)
    "up" => adjust_pick(model, Bool.True)
    "right" => adjust_pick(model, Bool.True)
    "more" => adjust_pick(model, Bool.True)
    "w" => adjust_pick(model, Bool.True)
    "d" => adjust_pick(model, Bool.True)
    "-" => adjust_pick(model, Bool.False)
    "down" => adjust_pick(model, Bool.False)
    "left" => adjust_pick(model, Bool.False)
    "less" => adjust_pick(model, Bool.False)
    "s" => adjust_pick(model, Bool.False)
    "a" => adjust_pick(model, Bool.False)
    "score" => { ..model, ok: Bool.True, message: score_text(model) }
    "quit" => quit_game(model)
    "stop" => quit_game(model)
    "undo" => handle_undo_route(model, words)
    _ => if model.game_status == 1 and List.len(words) == 1 and game_amount(Commands.arg(words, 0)) >= 1 and game_amount(Commands.arg(words, 0)) <= 99999 {
        handle_answer(model, ["answer", Commands.arg(words, 0)])
    } else if model.game_status == 1 {
        paused(model)
    } else if model.game_status == 0 {
        apply_plan(model, words)
    } else {
        apply_plan(clear_game(model), words)
    }
}

paused : Model -> Model
paused = |model| { ..model, ok: Bool.False, message: "The planner is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first." }

handle_undo_route : Model, List(Str) -> Model
handle_undo_route = |model, words| {
    if List.len(words) != 1 and model.game_status != 0 {
        { ..model, ok: Bool.False, message: "Type undo on its own to take back the last move." }
    } else if List.len(words) == 1 and model.has_prev and model.game_status != 0 {
        game_undo(model)
    } else if model.game_status != 0 {
        { ..model, ok: Bool.False, message: "Nothing to undo yet. Answer, hint, or adjust your pick first." }
    } else {
        apply_plan(model, words)
    }
}

apply_plan : Model, List(Str) -> Model
apply_plan = |model, words| match words {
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

snapshot_base : Model -> Str
snapshot_base = |model| {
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

restore_base : Str -> Model
restore_base = |text| {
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
                (Ok(s), Ok(p), Ok(v), Ok(list)) if Str.starts_with(message_line, "message ") => Ok({ subnet: s, port: p, showing: v, peers: list, ok: ok_line == "ok 1", message: after(message_line, "message "), game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_pick: 1, game_hints: 0, game_streak: 0, game_status: 0, prev_level: 0, prev_score: 0, prev_lives: 0, prev_tries: 0, prev_pick: 1, prev_hints: 0, prev_streak: 0, prev_status: 0, has_prev: Bool.False })
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot_base(state) == text => state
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

## --- Challenge campaign ---------------------------------------------------
## Eight escalating tunnel jobs, exact answers only: too low leaves an
## address uncounted, too high invents one. Peer addresses are the subnet
## size minus network, broadcast and this interface; usable hosts are the
## size minus network and broadcast; AllowedIPs routing is longest-prefix.
## Three tries per job, three lives per campaign, hints shave the award,
## undo takes back one move. Status: 0 idle, 1 playing, 2 won, 3 lost.
## The planner is paused mid-job (quit first); using it after a win/loss
## clears the campaign. Button row + Panel actions drive the same
## commands as the text box and terminal.

## A whole number of at most six digits; anything else is the sentinel
## 1000000, above every cap the game checks against.
game_amount : Str -> U64
game_amount = |text| {
    bytes = Str.to_utf8(text)
    if List.is_empty(bytes) or List.len(bytes) > 6 or !List.all(bytes, |b| b >= 48 and b <= 57) {
        1000000
    } else {
        List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())
    }
}

job_prompt : U64 -> Str
job_prompt = |level| if level == 1 { "Job 1: subnet 10.6.0.0/24, this interface is 10.6.0.1. How many peer addresses are there?" } else if level == 2 { "Job 2: a /25 network. How many addresses in total?" } else if level == 3 { "Job 3: a /30 network. How many usable hosts?" } else if level == 4 { "Job 4: subnet 10.6.0.0/24, interface 10.6.0.1, laptop 10.6.0.2. The next free peer address ends in what last octet?" } else if level == 5 { "Job 5: laptop allows 10.6.0.0/24, phone allows 10.6.0.0/25. For 10.6.0.10, what prefix length wins?" } else if level == 6 { "Job 6: a /28 network. How many usable hosts?" } else if level == 7 { "Job 7: what is WireGuard's default ListenPort?" } else if level == 8 { "Job 8: a /16 network. How many usable hosts?" } else { "" }

## Hand-checked: /24 holds 256, minus network, broadcast and interface
## = 253 peer addresses; /25 holds 2^7 = 128; /30 holds 4, minus 2 = 2
## usable; .2 is taken so the next free peer is .3; 10.6.0.10 is inside
## both, and the longer /25 wins; /28 holds 16, minus 2 = 14; the
## default ListenPort is 51820; /16 holds 65536, minus 2 = 65534.
job_answer : U64 -> U64
job_answer = |level| if level == 1 { 253 } else if level == 2 { 128 } else if level == 3 { 2 } else if level == 4 { 3 } else if level == 5 { 25 } else if level == 6 { 14 } else if level == 7 { 51820 } else if level == 8 { 65534 } else { 0 }

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "peer addresses" } else if level == 2 { "addresses" } else if level == 3 { "hosts" } else if level == 4 { "last octet" } else if level == 5 { "prefix" } else if level == 6 { "hosts" } else if level == 7 { "port" } else if level == 8 { "hosts" } else { "" }

job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "A /24 holds 256 addresses in total." } else if level == 2 { "A /25 leaves 32 - 25 = 7 host bits." } else if level == 3 { "A /30 holds 4 addresses in total." } else if level == 4 { "Peers start after the interface, at 10.6.0.2." } else if level == 5 { "10.6.0.10 sits inside both networks." } else if level == 6 { "A /28 holds 16 addresses in total." } else if level == 7 { "The planner itself starts on this port." } else if level == 8 { "A /16 holds 65536 addresses in total." } else { "" }
} else if which == 2 {
    if level == 1 { "Reserve the network .0, the broadcast .255 and the interface .1." } else if level == 2 { "Total addresses are 2 to the power of the host bits." } else if level == 3 { "Usable hosts leave out the network and broadcast addresses." } else if level == 4 { "Laptop already holds .2, so the planner skips it." } else if level == 5 { "WireGuard routes by the longest matching prefix." } else if level == 6 { "Usable hosts leave out the network and broadcast addresses." } else if level == 7 { "It is a five-digit UDP port beginning 518." } else if level == 8 { "Usable hosts leave out the network and broadcast addresses." } else { "" }
} else {
    if level == 1 { "Subtract those 3 reserved addresses from 256." } else if level == 2 { "Work out 2^7; it is half of a /24's 256." } else if level == 3 { "Subtract 2 from 4." } else if level == 4 { "The next address after .2 ends in the next octet." } else if level == 5 { "The longer prefix is the larger number of the two." } else if level == 6 { "Subtract 2 from 16." } else if level == 7 { "It ends in 820 - the port in the endpoint example." } else if level == 8 { "Subtract 2 from 65536." } else { "" }
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}"
} else if m.game_status == 2 {
    "YOU WIN! Final score: ${m.game_score.to_str()}. Type next to play again."
} else if m.game_status == 3 {
    "GAME OVER. Final score: ${m.game_score.to_str()}. Type next to retry."
} else {
    "No game running. Type play to start the 8-job challenge."
}

save_prev : Model -> Model
save_prev = |m| { ..m,
    prev_level: m.game_level,
    prev_score: m.game_score,
    prev_lives: m.game_lives,
    prev_tries: m.game_tries,
    prev_pick: m.game_pick,
    prev_hints: m.game_hints,
    prev_streak: m.game_streak,
    prev_status: m.game_status,
    has_prev: Bool.True,
}

game_undo : Model -> Model
game_undo = |m| {
    back = { ..m,
        game_level: m.prev_level,
        game_score: m.prev_score,
        game_lives: m.prev_lives,
        game_tries: m.prev_tries,
        game_pick: m.prev_pick,
        game_hints: m.prev_hints,
        game_streak: m.prev_streak,
        game_status: m.prev_status,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Undid the last move.",
    }
    { ..back, message: "Undid the last move. ${score_text(back)}" }
}

clear_game : Model -> Model
clear_game = |m| { ..m,
    game_level: 0,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 0,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
}

start_campaign : Model -> Model
start_campaign = |m| { ..m,
    game_level: 1,
    game_score: 0,
    game_lives: 3,
    game_tries: 3,
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    prev_level: 0,
    prev_score: 0,
    prev_lives: 0,
    prev_tries: 0,
    prev_pick: 1,
    prev_hints: 0,
    prev_streak: 0,
    prev_status: 0,
    has_prev: Bool.False,
    ok: Bool.True,
    message: "Job 1/8: answer exactly - no shortage, no overshoot. + / - sets your pick, answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type play or next on its own to start a campaign." }
    } else if model.game_status == 1 {
        { ..model, ok: Bool.False, message: "Finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss." }
    } else {
        start_campaign(model)
    }
}

quit_game : Model -> Model
quit_game = |m| if m.game_status == 0 {
    { ..m, ok: Bool.False, message: "No game running. Type play to start the 8-job challenge." }
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}. Type play to start again, or use the planner.",
    }
}

adjust_pick : Model, Bool -> Model
adjust_pick = |model, up| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first, then + / - sets your pick." }
    } else {
        pick = if up { model.game_pick + 1 } else if model.game_pick > 1 { model.game_pick - 1 } else { 1 }
        if pick == model.game_pick or pick > 99999 {
            { ..model, ok: Bool.False, message: "Pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999." }
        } else {
            base = save_prev(model)
            { ..base,
                game_pick: pick,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)}. Answer to commit it.",
            }
        }
    }
}

handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        { ..model, ok: Bool.False, message: "Type hint on its own." }
    } else if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play first; hints belong to a running job." }
    } else if model.game_hints >= 3 {
        { ..model, ok: Bool.True, message: "Hint 3/3: ${job_hint(model.game_level, 3)} No hints left on this job." }
    } else {
        hints = model.game_hints + 1
        base = save_prev(model)
        { ..base,
            game_hints: hints,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} Each hint takes 15 points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        { ..model, ok: Bool.False, message: "Type play to start a job, then answer the exact count." }
    } else if List.len(words) > 2 {
        { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer." }
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { game_amount(Commands.arg(words, 1)) }
        if pick < 1 or pick > 99999 {
            { ..model, ok: Bool.False, message: "Answer 1 to 99999: answer <n>, or + / - then answer. That try was not used." }
        } else {
            settle_answer(save_prev(model), pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(level)
    if pick == exact {
        award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak - 15 * model.game_hints
        score = model.game_score + award
        if level >= 8 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points! Type next to play again or reset to clear.",
            }
        } else {
            { ..model,
                game_level: level + 1,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: model.game_streak + 1,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${(level + 1).to_str()}/8 is harder.",
            }
        }
    } else {
        tries = model.game_tries - 1
        score = if model.game_score >= 10 { model.game_score - 10 } else { 0 }
        miss = if pick < exact {
            "Too low: ${pick.to_str()} ${job_unit(level)} falls short."
        } else {
            "Too high: ${pick.to_str()} ${job_unit(level)} overshoots."
        }
        tries_word = if tries == 1 { "try" } else { "tries" }
        if tries > 0 {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                ok: Bool.True,
                message: "${miss} -10 points, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8. Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: 3,
                game_hints: 0,
                game_streak: 0,
                game_lives: lives,
                ok: Bool.True,
                message: "${miss} Out of tries - the exact answer was ${exact.to_str()} ${job_unit(level)}. That costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8.",
            }
        } else {
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points. Type next to retry or reset to clear.",
            }
        }
    }
}

button_row = "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]"

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)}. Answer the exact count!",
        ]
        if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - three misses end the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Final score: ${m.game_score.to_str()}.",
            "Type next to play again, reset to clear, or use the planner.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Final score: ${m.game_score.to_str()}.",
            "Type next to retry the campaign, or reset to clear.",
        ]
    } else {
        [
            "Goal: clear 8 tunnel jobs - exact counts, no shortage, no overshoot.",
            "Type play to start the 8-job challenge.",
        ]
    }
}

## What hosts show: planner rows untouched while idle (records stay
## exact), game rows plus the button row during/after a campaign.
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    lines(m)
} else {
    List.append(game_lines(m), button_row)
}

## Legacy snapshots stay exactly the planner snapshot. A running or
## finished campaign appends one "game ..." record carrying the level,
## score, lives, tries, pick, hints, streak, status and the one-step
## undo state, so host saves restore the whole game. The base snapshot
## already carries the message and ok flag, so with_game keeps them and
## a campaign snapshot restores the exact model it was taken from.
game_text : Model -> Str
game_text = |m| {
    prev_flag = if m.has_prev { "1" } else { "0" }
    "game ${m.game_level.to_str()} ${m.game_score.to_str()} ${m.game_lives.to_str()} ${m.game_tries.to_str()} ${m.game_pick.to_str()} ${m.game_hints.to_str()} ${m.game_streak.to_str()} ${m.game_status.to_str()} ${m.prev_level.to_str()} ${m.prev_score.to_str()} ${m.prev_lives.to_str()} ${m.prev_tries.to_str()} ${m.prev_pick.to_str()} ${m.prev_hints.to_str()} ${m.prev_streak.to_str()} ${m.prev_status.to_str()} ${prev_flag}"
}

game_valid : List(Str) -> Bool
game_valid = |words| {
    level = game_amount(Commands.arg(words, 1))
    score = game_amount(Commands.arg(words, 2))
    lives = game_amount(Commands.arg(words, 3))
    tries = game_amount(Commands.arg(words, 4))
    pick = game_amount(Commands.arg(words, 5))
    hints = game_amount(Commands.arg(words, 6))
    streak = game_amount(Commands.arg(words, 7))
    status = game_amount(Commands.arg(words, 8))
    List.len(words) == 18
        and Commands.arg(words, 0) == "game"
        and level >= 1 and level <= 8 and score <= 100000
        and lives <= 3 and tries <= 3 and pick >= 1 and pick <= 99999
        and hints <= 3 and streak <= 8 and status >= 1 and status <= 3
        and game_amount(Commands.arg(words, 9)) <= 8
        and game_amount(Commands.arg(words, 10)) <= 100000
        and game_amount(Commands.arg(words, 11)) <= 3
        and game_amount(Commands.arg(words, 12)) <= 3
        and game_amount(Commands.arg(words, 13)) >= 1
        and game_amount(Commands.arg(words, 13)) <= 99999
        and game_amount(Commands.arg(words, 14)) <= 3
        and game_amount(Commands.arg(words, 15)) <= 8
        and game_amount(Commands.arg(words, 16)) <= 3
        and game_amount(Commands.arg(words, 17)) <= 1
}

with_game : Model, List(Str) -> Model
with_game = |m, words| { ..m,
    game_level: game_amount(Commands.arg(words, 1)),
    game_score: game_amount(Commands.arg(words, 2)),
    game_lives: game_amount(Commands.arg(words, 3)),
    game_tries: game_amount(Commands.arg(words, 4)),
    game_pick: game_amount(Commands.arg(words, 5)),
    game_hints: game_amount(Commands.arg(words, 6)),
    game_streak: game_amount(Commands.arg(words, 7)),
    game_status: game_amount(Commands.arg(words, 8)),
    prev_level: game_amount(Commands.arg(words, 9)),
    prev_score: game_amount(Commands.arg(words, 10)),
    prev_lives: game_amount(Commands.arg(words, 11)),
    prev_tries: game_amount(Commands.arg(words, 12)),
    prev_pick: game_amount(Commands.arg(words, 13)),
    prev_hints: game_amount(Commands.arg(words, 14)),
    prev_streak: game_amount(Commands.arg(words, 15)),
    prev_status: game_amount(Commands.arg(words, 16)),
    has_prev: game_amount(Commands.arg(words, 17)) == 1,
}

## Split off the "\ngame ..." suffix. Only the newline form is split:
## the base snapshot is always multi-line, and a peer may be named game.
split_game : Str -> { base : Str, game_words : List(Str) }
split_game = |text| {
    parts = Str.split_on(text, "\ngame ")
    if List.len(parts) == 2 {
        { base: Commands.arg(parts, 0), game_words: Str.split_on("game ${Commands.arg(parts, 1)}", " ") }
    } else {
        { base: text, game_words: [] }
    }
}

snapshot : Model -> Str
snapshot = |model| {
    base = snapshot_base(model)
    if model.game_status == 0 {
        base
    } else {
        "${base}\n${game_text(model)}"
    }
}

restore : Str -> Model
restore = |text| {
    parts = split_game(text)
    if List.is_empty(parts.game_words) {
        restore_base(parts.base)
    } else if game_valid(parts.game_words) and snapshot_base(restore_base(parts.base)) == parts.base {
        with_game(restore_base(parts.base), parts.game_words)
    } else {
        init(0)
    }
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

## Challenge campaign: exact answers clear all 8 jobs and win (awards
## 125+160+195+230+265+300+335+370 = 1980 with no misses or hints);
## the planner then clears the campaign, next restarts it, and the
## campaign snapshot round-trips while legacy snapshots stay bare.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 253"), 1, "answer 128"), 1, "answer 2"), 1, "answer 3"), 1, "answer 25"), 1, "answer 14"), 1, "answer 51820"), 1, "answer 65534")
    planned = update(won, 1, "subnet 10.6.0.0/24")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1980
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(records(won), "[Play] [Answer] [+] [-] [Hint] [Undo] [Next] [Quit] [Reset]")
        and update(won, 1, "next").game_status == 1
        and restore(snapshot(won)) == won
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and planned.game_status == 0 and lines(planned) == ["Subnet 10.6.0.0/24: this interface is 10.6.0.1, 0 of 253 peer addresses used"]
        and snapshot(fixture) == "wireguard-planner 1\nsubnet 10.6.0.0/24\nlisten 51820\nview summary\nok 1\nmessage Set phone's AllowedIPs to 10.6.0.0/25. 1 overlap; see Overlap below.\npeer laptop 10.6.0.2 10.6.0.0/24 - 0\npeer phone 10.6.0.3 10.6.0.0/25 - 0"
        and display_lines(fixture) == lines(fixture)
}

## Challenge oracle: miss costs a try, hint shaves the award, undo takes
## back one move, +/- sets the pick, a bare number commits, the planner
## is paused mid-job, and quit returns to the planner.
expect {
    m1 = update(fixture, 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "undo")
    m5 = update(m4, 1, "answer 253")
    p1 = update(update(m1, 1, "+"), 1, "-")
    bare = update(m1, 1, "253")
    paused_plan = update(m1, 1, "subnet 10.7.0.0/24")
    quit = update(m1, 1, "quit")
    m1.game_status == 1 and m2.game_tries == 2 and m3.game_hints == 1
        and m4.game_hints == 0 and m4.game_tries == 2
        and m5.game_level == 2 and m5.game_score == 100
        and p1.game_pick == 1 and bare.game_level == 2
        and Str.contains(view(m1), "[Answer]")
        and restore(snapshot(m2)) == m2
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and !paused_plan.ok and paused_plan.game_status == 1 and paused_plan.subnet == fixture.subnet
        and quit.game_status == 0 and lines(quit) == lines(fixture)
}

## Challenge oracle: three misses cost a life and retry the job (with a
## DANGER warning on the last try); nine misses end the campaign, and
## undo after the loss revives the last move.
expect {
    m1 = update(init(0), 1, "play")
    m2 = update(m1, 1, "answer 1")
    m3 = update(m2, 1, "answer 1")
    m4 = update(m3, 1, "answer 1")
    lost = update(update(update(update(update(update(m4, 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1"), 1, "answer 1")
    m3.game_tries == 1 and Str.contains(view(m3), "DANGER: last try")
        and m4.game_lives == 2 and m4.game_tries == 3 and m4.game_status == 1
        and lost.game_status == 3 and lost.game_lives == 0
        and Str.contains(view(lost), "GAME OVER")
        and update(lost, 1, "undo").game_status == 1
        and restore(snapshot(lost)) == lost
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}
