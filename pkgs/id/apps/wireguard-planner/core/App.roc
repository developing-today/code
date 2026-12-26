import kit.Campaign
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

Model : { subnet : [Unset, Net(Cidr)], port : U64, peers : List(Peer), showing : [Summary, Config], message : Str, ok : Bool, game_level : U64, game_score : U64, game_lives : U64, game_tries : U64, game_pick : U64, game_hints : U64, game_streak : U64, game_status : U64, game_seed : U64, game_cycle : U64, game_step : U64, prev_step : U64, prev_level : U64, prev_score : U64, prev_lives : U64, prev_tries : U64, prev_pick : U64, prev_hints : U64, prev_streak : U64, prev_status : U64, has_prev : Bool }

title = "WireGuard Peer Planner"
app_id = "wireguard-planner"
help = "Enter subnet and the tunnel network, like subnet 10.9.0.0/24; this interface takes its first address. Then peer <name> [address], allow <name> <cidr,cidr…>, endpoint <name> <host:port>, keepalive <name> <seconds|off>, remove <name>, listen <port>, and config or summary to switch views. IPv4 only."
game_help = "Challenge: play the 8-job arcade campaign for a grade from S to F (answer <n> or a bare number, + / - moves your pick by the step, step cycles 1/10/100/1000/10000, answer commits, hint, undo restores only the pick, score, next, quit). Jobs are mixed from the seed, so cycling reset or quit does not bring back the same run."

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
## Action labels are the exact commands the parser accepts, and only
## live actions for the current state are offered (Panel.with_actions
## adds the example and reset buttons itself, so neither is repeated
## here). The Buttons: row in the lines mirrors this for text hosts.
layout = |model, _w, _h| Panel.with_actions(panel(model), "example", actions(model))

actions : Model -> List({ id : Str, action : Str, label : Str })
actions = |model| if model.game_status == 1 {
    hint_action = if model.game_hints < 3 { [{ id: "hint", action: "hint", label: "hint" }] } else { [] }
    undo_action = if model.has_prev { [{ id: "undo", action: "undo", label: "undo" }] } else { [] }
    List.concat(List.concat([
        { id: "answer", action: "answer", label: "answer" },
        { id: "plus", action: "+", label: "+" },
        { id: "minus", action: "-", label: "-" },
        { id: "step", action: "step", label: "step" },
    ], hint_action), List.concat(undo_action, [
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
    ]))
} else if model.game_status == 0 {
    [
        { id: "play", action: "play", label: "play" },
        { id: "help", action: "help", label: "help" },
    ]
} else {
    [
        { id: "next", action: "next", label: "next" },
        { id: "score", action: "score", label: "score" },
        { id: "quit", action: "quit", label: "quit" },
    ]
}

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

records : Model -> Str
records = |model| Panel.records(panel(model))

init : U64 -> Model
init = |seed| { subnet: Unset, port: 51820, peers: [], showing: Summary, message: help, ok: Bool.True, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_pick: 1, game_hints: 0, game_streak: 0, game_status: 0, game_seed: seed % 1000000, game_cycle: 0, game_step: 1, prev_step: 1, prev_level: 0, prev_score: 0, prev_lives: 0, prev_tries: 0, prev_pick: 1, prev_hints: 0, prev_streak: 0, prev_status: 0, has_prev: Bool.False }

## ASCII lower-casing for command words; peer names keep their case.
lower_str : Str -> Str
lower_str = |text| {
    bytes = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(found) => found
        Err(_) => text
    }
}

## The kit recognises help/reset/example itself, so intercept those
## exact words first: mid-campaign they must not leak the worked
## example or wipe the plan. Other casings and arities route through
## apply, which answers them with a NOTICE instead of silence.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    word = lower_str(Str.trim(raw))
    if Str.count_utf8_bytes(raw) <= limit and !Str.contains(raw, "\n") and word == "help" {
        handle_help(model)
    } else if Str.count_utf8_bytes(raw) <= limit and !Str.contains(raw, "\n") and word == "reset" {
        handle_reset(model)
    } else if Str.count_utf8_bytes(raw) <= limit and !Str.contains(raw, "\n") and word == "example" {
        handle_example(model)
    } else {
        match Commands.read(raw, limit) {
            TooLong => Commands.fail(model, "NOTICE: use at most 512 bytes. Enter help for an example.")
            Multiline => Commands.fail(model, "NOTICE: enter one command at a time.")
            Help => handle_help(model)
            Reset => handle_reset(model)
            Example => handle_example(model)
            Submit(words) => apply(model, words)
        }
    }
}

## Mid-job help is game-only: the planner examples stay hidden until
## the campaign is quit or finished, so help cannot answer a job.
handle_help : Model -> Model
handle_help = |model| if model.game_status == 1 {
    { ..model, ok: Bool.True, message: "GOAL: clear 8/8 tunnel jobs. ${game_help} The planner is paused; quit to leave the campaign." }
} else {
    { ..model, ok: Bool.True, message: "${help} ${game_help}" }
}

## Reset idle clears the plan but keeps the seed and cycle; reset
## during or after a campaign restarts it in the next rotation and
## keeps the plan, so reset is never a free replay of the same jobs.
handle_reset : Model -> Model
handle_reset = |model| if model.game_status == 0 {
    { ..init(model.game_seed), game_cycle: model.game_cycle, message: "Planner cleared. Type play for the 8-job challenge, or example for the worked plan." }
} else {
    restarted = start_campaign({ ..model, game_seed: next_seed(model.game_seed), game_cycle: next_seed(model.game_cycle) })
    { ..restarted, message: "Campaign restarted in a new rotation; your plan is kept. ${restarted.message}" }
}

## The worked example would answer early jobs, so it loads only
## while idle, and it keeps the seed and cycle.
handle_example : Model -> Model
handle_example = |model| if model.game_status != 0 {
    notice(model, "the example is locked during a campaign - quit or finish first, so it cannot answer a job.")
} else {
    List.fold([["subnet", "10.6.0.0/24"], ["peer", "laptop", "10.6.0.2"], ["allow", "laptop", "10.6.0.0/24"], ["peer", "phone"], ["allow", "phone", "10.6.0.0/25"]], { ..init(model.game_seed), game_cycle: model.game_cycle }, apply_plan)
}

notice : Model, Str -> Model
notice = |model, text| { ..model, ok: Bool.False, message: "NOTICE: ${text}" }

next_seed : U64 -> U64
next_seed = |seed| (seed + 1) % 1000000

## Game commands route first. Mid-job the planner is paused so a stale
## plan can never answer a job; after a win or loss, a planner command
## that succeeds clears the campaign, while a failed or malformed one
## is junk: it changes nothing but the message, so it cannot wipe a
## finished grade or advance the seed rotation.
apply : Model, List(Str) -> Model
apply = |model, raw_words| {
    words = match List.first(raw_words) {
        Err(_) => raw_words
        Ok(first) => List.prepend(List.drop_first(raw_words, 1), lower_str(first))
    }
    match Commands.arg(words, 0) {
        "play" => handle_next(model, words)
        "start" => handle_next(model, words)
        "begin" => handle_next(model, words)
        "next" => handle_next(model, words)
        "again" => handle_next(model, words)
        "answer" => handle_answer(model, words)
        "guess" => handle_answer(model, words)
        "submit" => handle_answer(model, words)
        "enter" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { notice(model, "type enter on its own to commit your pick; nothing was answered.") }
        "go" => if List.len(words) == 1 { handle_answer(model, ["answer"]) } else { notice(model, "type go on its own to commit your pick; nothing was answered.") }
        "hint" => handle_hint(model, words)
        "clue" => handle_hint(model, words)
        "+" => adjust_pick(model, words, Bool.True)
        "up" => adjust_pick(model, words, Bool.True)
        "right" => adjust_pick(model, words, Bool.True)
        "more" => adjust_pick(model, words, Bool.True)
        "w" => adjust_pick(model, words, Bool.True)
        "d" => adjust_pick(model, words, Bool.True)
        "-" => adjust_pick(model, words, Bool.False)
        "down" => adjust_pick(model, words, Bool.False)
        "left" => adjust_pick(model, words, Bool.False)
        "less" => adjust_pick(model, words, Bool.False)
        "s" => adjust_pick(model, words, Bool.False)
        "a" => adjust_pick(model, words, Bool.False)
        "step" => handle_step(model, words)
        "score" => if List.len(words) == 1 { { ..model, ok: Bool.True, message: score_text(model) } } else { notice(model, "type score on its own.") }
        "quit" => quit_game(model, words)
        "stop" => quit_game(model, words)
        "undo" => handle_undo_route(model, words)
        "help" => if List.len(words) == 1 { handle_help(model) } else { notice(model, "type help on its own.") }
        "?" => if List.len(words) == 1 { handle_help(model) } else { notice(model, "type help on its own.") }
        "reset" => if List.len(words) == 1 { handle_reset(model) } else { notice(model, "type reset on its own; nothing was cleared or restarted.") }
        "example" => if List.len(words) == 1 { handle_example(model) } else { notice(model, "type example on its own; extra words were not run.") }
        _ => if model.game_status == 1 and List.len(words) == 1 and is_digits(Commands.arg(words, 0)) {
            handle_answer(model, ["answer", Commands.arg(words, 0)])
        } else if model.game_status == 1 {
            paused(model)
        } else if model.game_status == 0 {
            apply_plan(model, words)
        } else if is_plan_verb(Commands.arg(words, 0)) {
            attempted = apply_plan(clear_game(model), words)
            if attempted.ok {
                attempted
            } else {
                { ..model, ok: Bool.False, message: attempted.message }
            }
        } else {
            notice(model, "unknown command '${Commands.arg(words, 0)}' - type next to play again, quit to leave, or a planner command like subnet.")
        }
    }
}

is_digits : Str -> Bool
is_digits = |text| {
    bytes = Str.to_utf8(text)
    !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57)
}

is_plan_verb : Str -> Bool
is_plan_verb = |verb| verb == "subnet" or verb == "peer" or verb == "allow" or verb == "endpoint" or verb == "keepalive" or verb == "remove" or verb == "listen" or verb == "config" or verb == "summary"

paused : Model -> Model
paused = |model| notice(model, "the planner is paused during job ${model.game_level.to_str()}/8 - answer, hint, undo, or quit first.")

handle_undo_route : Model, List(Str) -> Model
handle_undo_route = |model, words| {
    if List.len(words) != 1 {
        notice(model, "type undo on its own; nothing was undone.")
    } else if model.game_status != 0 and model.has_prev {
        game_undo(model)
    } else if model.game_status != 0 {
        notice(model, "nothing to undo - answers, hints and finished campaigns are settled. Undo restores only an uncommitted pick.")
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
    ["endpoint", name, text] => with_peer(model, name, |peer| if lower_str(text) == "none" {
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
    _ => if is_plan_verb(Commands.arg(words, 0)) or Commands.arg(words, 0) == "undo" {
        notice(model, "check the form: subnet <cidr>, peer <name> [address], allow <name> <cidr,cidr...>, endpoint <name> <host:port|none>, keepalive <name> <seconds|off>, remove <name>, listen <port>, config, summary. Nothing was changed.")
    } else if List.is_empty(words) {
        notice(model, "type a command, help for the planner, or play for the 8-job challenge.")
    } else {
        notice(model, "unknown command '${Commands.arg(words, 0)}' - type help for the planner commands or play for the challenge. Nothing was changed.")
    }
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
        outside = List.keep_if(model.peers, |p| !contains(net, p.address) or p.address == net.base or p.address == net.base + 1 or p.address + 1 == net.base + size_of(net))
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
    if lower_str(text) == "off" {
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
                (Ok(s), Ok(p), Ok(v), Ok(list)) if Str.starts_with(message_line, "message ") => Ok({ subnet: s, port: p, showing: v, peers: list, ok: ok_line == "ok 1", message: after(message_line, "message "), game_seed: 0, game_cycle: 0, game_step: 1, prev_step: 1, game_level: 0, game_score: 0, game_lives: 3, game_tries: 3, game_pick: 1, game_hints: 0, game_streak: 0, game_status: 0, prev_level: 0, prev_score: 0, prev_lives: 0, prev_tries: 0, prev_pick: 1, prev_hints: 0, prev_streak: 0, prev_status: 0, has_prev: Bool.False })
                _ => Err(Invalid)
            }
        }
        _ => Err(Invalid)
    }
    match rebuilt {
        Ok(state) if snapshot_base(state) == text and valid_plan(state) => state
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

## A restored plan must be one the planner itself could have built:
## subnet in range, at most 64 uniquely named peers at unique peer
## addresses inside it, 1-16 AllowedIPs each, a real endpoint or
## none. Forged peers outside the subnet are refused wholesale.
valid_plan : Model -> Bool
valid_plan = |model| match model.subnet {
    Unset => List.is_empty(model.peers)
    Net(net) => net.bits >= 8 and net.bits <= 30 and List.len(model.peers) <= max_peers and peers_valid(net, model.peers, 0)
}

peers_valid : Cidr, List(Peer), U64 -> Bool
peers_valid = |net, peers, index| match List.get(peers, index) {
    Err(_) => Bool.True
    Ok(peer) => {
        rest = List.drop_first(peers, index + 1)
        far_ok = peer.endpoint == "" or (match endpoint_of(peer.endpoint) {
            Ok(_) => Bool.True
            Err(_) => Bool.False
        })
        valid_name(peer.name)
            and contains(net, peer.address)
            and peer.address != net.base
            and peer.address != net.base + 1
            and peer.address + 1 != net.base + size_of(net)
            and !List.any(rest, |other| other.name == peer.name or other.address == peer.address)
            and List.len(peer.allowed) >= 1
            and List.len(peer.allowed) <= 16
            and far_ok
            and peer.keepalive <= 65535
            and peers_valid(net, peers, index + 1)
    }
}

## --- Challenge campaign ---------------------------------------------------
## Eight escalating tunnel jobs, each in four variants mixed from
## the seed (see job_variant): the prefix, counts and peer layout
## change with the seed, and quitting, finishing or restarting
## advances it, so cycling reset or quit a few times cannot bring
## back the same run to replay memorised answers or refund hints.
## Exact answers only: too low
## leaves an address uncounted, too high invents one. Peer addresses
## are the subnet size minus network, broadcast and this interface;
## usable hosts are the size minus network and broadcast;
## AllowedIPs routing is longest-prefix. Three tries per job (two on
## jobs 7-8), three lives, hints cost more each time and stay spent
## across a lost life, a miss breaks the streak, and undo restores
## only an uncommitted pick/step - answers, hints and finished
## campaigns are settled. Status: 0 idle, 1 playing, 2 won, 3 lost.
## The planner, example and planner help are paused mid-job (quit
## first); using the planner after a win/loss clears the campaign
## into the next rotation. Grades run S to F.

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

## Each job's variant is the seed rotation plus an offset mixed
## from a different slice of the campaign cycle, which counts how
## many campaigns have been quit, finished or restarted. Advancing
## four times - which used to cycle straight back to the identical
## campaign, replaying memorised answers with hints refunded -
## still changes jobs 3 and 8; the full mix only repeats after 1024
## advances. Cycle 0 is the plain rotation (every job in variant
## seed%4), so legacy snapshots restore with their jobs unchanged.
## Job 7 is the one fixed fact and ignores its variant.
job_variant : U64, U64, U64 -> U64
job_variant = |seed, cycle, level| {
    offset = if level == 3 {
        (cycle // 4) % 4
    } else if level == 4 {
        (cycle // 16) % 4
    } else if level == 5 {
        (cycle // 64) % 4
    } else if level == 6 {
        (cycle // 256) % 4
    } else if level == 8 {
        ((cycle // 4) + (cycle // 256)) % 4
    } else {
        0
    }
    (seed % 4 + offset) % 4
}

tries_for : U64 -> U64
tries_for = |level| if level >= 7 { 2 } else { 3 }

job_prompt : U64, U64 -> Str
job_prompt = |v, level| if level == 1 {
    if v == 0 { "Job 1: subnet 10.6.0.0/24, this interface is 10.6.0.1. How many peer addresses are there?" } else if v == 1 { "Job 1: subnet 10.6.0.0/25, this interface is 10.6.0.1. How many peer addresses are there?" } else if v == 2 { "Job 1: subnet 10.6.0.0/26, this interface is 10.6.0.1. How many peer addresses are there?" } else { "Job 1: subnet 10.6.0.0/23, this interface is 10.6.0.1. How many peer addresses are there?" }
} else if level == 2 {
    if v == 0 { "Job 2: a /25 network. How many addresses in total?" } else if v == 1 { "Job 2: a /26 network. How many addresses in total?" } else if v == 2 { "Job 2: a /24 network. How many addresses in total?" } else { "Job 2: a /27 network. How many addresses in total?" }
} else if level == 3 {
    if v == 0 { "Job 3: a /30 network. How many usable hosts?" } else if v == 1 { "Job 3: a /29 network. How many usable hosts?" } else if v == 2 { "Job 3: a /28 network. How many usable hosts?" } else { "Job 3: a /27 network. How many usable hosts?" }
} else if level == 4 {
    if v == 0 { "Job 4: subnet 10.6.0.0/24, interface 10.6.0.1, laptop 10.6.0.2. The next free peer address ends in what last octet?" } else if v == 1 { "Job 4: subnet 10.6.0.0/24, interface 10.6.0.1, laptop 10.6.0.2, phone 10.6.0.3. The next free peer address ends in what last octet?" } else if v == 2 { "Job 4: subnet 10.6.0.0/24, interface 10.6.0.1, peers at 10.6.0.2, 10.6.0.3 and 10.6.0.4. The next free peer address ends in what last octet?" } else { "Job 4: subnet 10.6.0.0/24, interface 10.6.0.1, peers at 10.6.0.2, 10.6.0.3, 10.6.0.4 and 10.6.0.5. The next free peer address ends in what last octet?" }
} else if level == 5 {
    if v == 0 { "Job 5: laptop allows 10.6.0.0/24, phone allows 10.6.0.0/25. For 10.6.0.10, what prefix length wins?" } else if v == 1 { "Job 5: laptop allows 10.0.0.0/16, phone allows 10.6.0.0/24. For 10.6.0.10, what prefix length wins?" } else if v == 2 { "Job 5: laptop allows 10.6.0.0/24, phone allows 10.6.0.0/26. For 10.6.0.10, what prefix length wins?" } else { "Job 5: laptop allows 10.0.0.0/8, phone allows 10.6.0.0/16. For 10.6.0.10, what prefix length wins?" }
} else if level == 6 {
    if v == 0 { "Job 6: a /28 network. How many usable hosts?" } else if v == 1 { "Job 6: a /27 network. How many usable hosts?" } else if v == 2 { "Job 6: a /26 network. How many usable hosts?" } else { "Job 6: a /29 network. How many usable hosts?" }
} else if level == 7 {
    "Job 7: what is WireGuard's default ListenPort?"
} else if level == 8 {
    if v == 0 { "Job 8: a /16 network. How many usable hosts?" } else if v == 1 { "Job 8: a /17 network. How many usable hosts?" } else if v == 2 { "Job 8: a /18 network. How many usable hosts?" } else { "Job 8: a /20 network. How many usable hosts?" }
} else {
    ""
}

## Hand-checked per rotation. Peer addresses: /24 256-3=253,
## /25 128-3=125, /26 64-3=61, /23 512-3=509. Totals: /25 128,
## /26 64, /24 256, /27 32. Usable: /30 2, /29 6, /28 14, /27 30,
## /26 62. Next free octet after 1/2/3/4 taken peers: 3/4/5/6.
## Winning prefix is the longer of each pair: 25/24/26/16. The
## default ListenPort is the one fixed fact. Final usable:
## /16 65534, /17 32766, /18 16382, /20 4094.
job_answer : U64, U64 -> U64
job_answer = |v, level| if level == 1 {
    if v == 0 { 253 } else if v == 1 { 125 } else if v == 2 { 61 } else { 509 }
} else if level == 2 {
    if v == 0 { 128 } else if v == 1 { 64 } else if v == 2 { 256 } else { 32 }
} else if level == 3 {
    if v == 0 { 2 } else if v == 1 { 6 } else if v == 2 { 14 } else { 30 }
} else if level == 4 {
    if v == 0 { 3 } else if v == 1 { 4 } else if v == 2 { 5 } else { 6 }
} else if level == 5 {
    if v == 0 { 25 } else if v == 1 { 24 } else if v == 2 { 26 } else { 16 }
} else if level == 6 {
    if v == 0 { 14 } else if v == 1 { 30 } else if v == 2 { 62 } else { 6 }
} else if level == 7 {
    51820
} else if level == 8 {
    if v == 0 { 65534 } else if v == 1 { 32766 } else if v == 2 { 16382 } else { 4094 }
} else {
    0
}

job_unit : U64 -> Str
job_unit = |level| if level == 1 { "peer addresses" } else if level == 2 { "addresses" } else if level == 3 { "hosts" } else if level == 4 { "last octet" } else if level == 5 { "prefix" } else if level == 6 { "hosts" } else if level == 7 { "port" } else if level == 8 { "hosts" } else { "" }

## Hints teach the method without naming this rotation's numbers.
job_hint : U64, U64 -> Str
job_hint = |level, which| if which == 1 {
    if level == 1 { "Count every address in the prefix first: 2 to the power of the host bits." } else if level == 2 { "Host bits are 32 minus the prefix length." } else if level == 3 { "Count every address in the prefix first." } else if level == 4 { "Peers start after the interface, and the planner skips taken addresses." } else if level == 5 { "The address sits inside both networks." } else if level == 6 { "Count every address in the prefix first." } else if level == 7 { "It is the port a fresh interface listens on by default." } else if level == 8 { "Count every address in the prefix first: 2 to the power of the host bits." } else { "" }
} else if which == 2 {
    if level == 1 { "Reserve the network address, the broadcast address and this interface." } else if level == 2 { "Total addresses are 2 to the power of the host bits." } else if level == 3 { "Usable hosts leave out the network and broadcast addresses." } else if level == 4 { "Every listed peer address is taken, in order." } else if level == 5 { "WireGuard routes by the longest matching prefix." } else if level == 6 { "Usable hosts leave out the network and broadcast addresses." } else if level == 7 { "It is a five-digit UDP port." } else if level == 8 { "Usable hosts leave out the network and broadcast addresses." } else { "" }
} else {
    if level == 1 { "Subtract those 3 reserved addresses from the total." } else if level == 2 { "Halve or double a size you know: each extra prefix bit halves the network." } else if level == 3 { "Subtract 2 from the total." } else if level == 4 { "The next free address is one past the last taken peer." } else if level == 5 { "The longer prefix is the larger number of the two." } else if level == 6 { "Subtract 2 from the total." } else if level == 7 { "It begins 518." } else if level == 8 { "Subtract 2 from the total." } else { "" }
}

## Clean awards are 125+160+195+230+265+300+310+345 = 1930 (jobs
## 7-8 allow only 2 tries, so their tries bonus is smaller).
max_score_before : U64 -> U64
max_score_before = |level| if level <= 1 { 0 } else if level == 2 { 125 } else if level == 3 { 285 } else if level == 4 { 480 } else if level == 5 { 710 } else if level == 6 { 975 } else if level == 7 { 1275 } else if level == 8 { 1585 } else { 1930 }

## A win always grades at least D and a loss at most D: clearing
## every job badly (max hints and misses, 505 points) must not grade
## below losing on job 7 with a banked score (1215 points).
grade : Model -> Str
grade = |m| if m.game_status == 2 {
    if m.game_score >= 1750 { "S" } else if m.game_score >= 1500 { "A" } else if m.game_score >= 1200 { "B" } else if m.game_score >= 900 { "C" } else { "D" }
} else if m.game_score >= 800 {
    "D"
} else {
    "F"
}

score_text : Model -> Str
score_text = |m| if m.game_status == 1 {
    "GOAL: clear 8/8 jobs. Score: ${m.game_score.to_str()}  Job: ${m.game_level.to_str()}/8  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3  Pick: ${m.game_pick.to_str()} (step ${m.game_step.to_str()})"
} else if m.game_status == 2 {
    "YOU WIN! Grade ${grade(m)} - final score: ${m.game_score.to_str()}. Type next for a new rotation."
} else if m.game_status == 3 {
    "GAME OVER. Grade ${grade(m)} - final score: ${m.game_score.to_str()}. Type next for a new rotation."
} else {
    "No game running. Type play to start the 8-job challenge."
}

## Undo restores only the pick and step of the current job. Tries,
## hints, lives, score, streak and status stand, so undo can never
## refund a miss or a hint, revive a loss, or replay a settled job.
game_undo : Model -> Model
game_undo = |m| if m.game_status != 1 or m.prev_status != 1 or m.prev_level != m.game_level {
    notice(m, "that move is settled - undo cannot revive a finished job or campaign. Type next to play again or quit to leave.")
} else {
    { ..m,
        game_pick: m.prev_pick,
        game_step: m.prev_step,
        has_prev: Bool.False,
        ok: Bool.True,
        message: "Pick restored to ${m.prev_pick.to_str()} ${job_unit(m.game_level)} (step ${m.prev_step.to_str()}). Tries, hints, lives and score stand.",
    }
}

## Clearing a started campaign advances the seed and cycle; clearing
## an idle model (planner use) leaves it where it is.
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
    game_seed: if m.game_status == 0 { m.game_seed } else { next_seed(m.game_seed) },
    game_cycle: if m.game_status == 0 { m.game_cycle } else { next_seed(m.game_cycle) },
    game_step: 1,
    prev_step: 1,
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
    game_tries: tries_for(1),
    game_pick: 1,
    game_hints: 0,
    game_streak: 0,
    game_status: 1,
    game_step: 1,
    prev_step: 1,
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
    message: "GOAL: clear 8/8 tunnel jobs for a grade from S to F. Job 1/8: answer exactly - no shortage, no overshoot. + / - moves your pick by the step (step cycles it), answer commits it (or answer <n>).",
}

handle_next : Model, List(Str) -> Model
handle_next = |model, words| {
    if List.len(words) != 1 {
        notice(model, "type play or next on its own to start a campaign; extra words were not run.")
    } else if model.game_status == 1 {
        notice(model, "finish job ${model.game_level.to_str()}/8 first: answer, hint, undo, or quit. Next restarts after a win or loss.")
    } else if model.game_status == 0 {
        start_campaign(model)
    } else {
        start_campaign({ ..model, game_seed: next_seed(model.game_seed), game_cycle: next_seed(model.game_cycle) })
    }
}

quit_game : Model, List(Str) -> Model
quit_game = |m, words| if List.len(words) != 1 {
    notice(m, "type quit on its own; the campaign is still running.")
} else if m.game_status == 0 {
    notice(m, "no game running. Type play to start the 8-job challenge.")
} else {
    cleared = clear_game(m)
    { ..cleared,
        ok: Bool.True,
        message: "Left the game at job ${m.game_level.to_str()}/8 with score ${m.game_score.to_str()}; the next campaign uses a new rotation. Type play to start again, or use the planner.",
    }
}

adjust_pick : Model, List(Str), Bool -> Model
adjust_pick = |model, words, up| {
    if List.len(words) != 1 {
        notice(model, "type + or - on its own; the pick was not changed.")
    } else if model.game_status != 1 {
        notice(model, "type play first, then + / - moves your pick.")
    } else {
        pick = if up {
            if model.game_pick + model.game_step > 99999 { 99999 } else { model.game_pick + model.game_step }
        } else if model.game_pick > model.game_step {
            model.game_pick - model.game_step
        } else {
            1
        }
        if pick == model.game_pick {
            notice(model, "pick stays at ${model.game_pick.to_str()}; the pick range is 1 to 99999.")
        } else {
            base = Campaign.save_prev(model)
            { ..base,
                game_pick: pick,
                prev_step: model.game_step,
                ok: Bool.True,
                message: "Pick: ${pick.to_str()} ${job_unit(model.game_level)} (step ${model.game_step.to_str()}). Answer to commit it.",
            }
        }
    }
}

handle_step : Model, List(Str) -> Model
handle_step = |model, words| {
    if List.len(words) != 1 {
        notice(model, "type step on its own; the step was not changed.")
    } else if model.game_status != 1 {
        notice(model, "type play first; step sizes your pick moves during a job.")
    } else {
        step = if model.game_step == 1 { 10 } else if model.game_step == 10 { 100 } else if model.game_step == 100 { 1000 } else if model.game_step == 1000 { 10000 } else { 1 }
        base = Campaign.save_prev(model)
        { ..base,
            game_step: step,
            prev_step: model.game_step,
            ok: Bool.True,
            message: "Step: ${step.to_str()}. + / - now moves the pick (${model.game_pick.to_str()} ${job_unit(model.game_level)}) by ${step.to_str()}.",
        }
    }
}

## Hints are capped at 3 per job, cost 15/30/45 points in turn, stay
## spent across a lost life, and are settled the moment they are read.
handle_hint : Model, List(Str) -> Model
handle_hint = |model, words| {
    if List.len(words) != 1 {
        notice(model, "type hint on its own; no hint was used.")
    } else if model.game_status != 1 {
        notice(model, "type play first; hints belong to a running job.")
    } else if model.game_hints >= 3 {
        notice(model, "no hints left on this job - all 3 are used and their cost stands.")
    } else {
        hints = model.game_hints + 1
        { ..model,
            game_hints: hints,
            has_prev: Bool.False,
            ok: Bool.True,
            message: "Hint ${hints.to_str()}/3: ${job_hint(model.game_level, hints)} This hint costs ${(15 * hints).to_str()} points off this job's award.",
        }
    }
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, words| {
    if model.game_status != 1 {
        notice(model, "type play to start a job, then answer the exact count.")
    } else if List.len(words) > 2 {
        notice(model, "answer 1 to 99999: answer <n>, or + / - then answer. Extra words were not run and no try was used.")
    } else {
        pick = if List.len(words) == 1 { model.game_pick } else { game_amount(Commands.arg(words, 1)) }
        if pick < 1 or pick > 99999 {
            notice(model, "answer 1 to 99999: answer <n>, or + / - then answer. That try was not used.")
        } else {
            settle_answer(model, pick)
        }
    }
}

settle_answer : Model, U64 -> Model
settle_answer = |model, pick| {
    level = model.game_level
    exact = job_answer(job_variant(model.game_seed, model.game_cycle, level), level)
    if pick == exact {
        base_award = 50 + 25 * level + 25 * (model.game_tries - 1) + 10 * model.game_streak
        deduction = 15 * model.game_hints * (model.game_hints + 1) / 2
        award = if base_award > deduction + 5 { base_award - deduction } else { 5 }
        score = model.game_score + award
        if level >= 8 {
            won = { ..model,
                game_pick: pick,
                game_score: score,
                game_streak: model.game_streak + 1,
                game_status: 2,
                game_step: 1,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. YOU WIN with ${score.to_str()} points!",
            }
            { ..won, message: "${won.message} Grade ${grade(won)}. Type next for a new rotation, reset to restart, or quit to use the planner." }
        } else {
            next_level = level + 1
            stake = 50 + 25 * next_level + 25 * (tries_for(next_level) - 1) + 10 * (model.game_streak + 1)
            late = if next_level == 7 { " Jobs 7-8 allow only 2 tries." } else { "" }
            { ..model,
                game_level: next_level,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for(next_level),
                game_hints: 0,
                game_streak: model.game_streak + 1,
                game_step: 1,
                prev_step: 1,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "Exact - ${exact.to_str()} ${job_unit(level)}! +${award.to_str()} points. Job ${next_level.to_str()}/8 is harder: up to ${stake.to_str()} points at stake.${late}",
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
            danger = if tries == 1 { " DANGER: last try on this job - a miss costs a life." } else { "" }
            { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: tries,
                game_streak: 0,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "${miss} -10 points, streak broken, ${tries.to_str()} ${tries_word} left on job ${level.to_str()}/8.${danger} Adjust with + / - or answer a new count.",
            }
        } else if model.game_lives > 1 {
            lives = model.game_lives - 1
            { ..model,
                game_pick: 1,
                game_score: score,
                game_tries: tries_for(level),
                game_streak: 0,
                game_lives: lives,
                game_step: 1,
                prev_step: 1,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "${miss} Out of tries - that costs a life; ${lives.to_str()} left. Retry job ${level.to_str()}/8; hints already used still count against its award, and the exact answer stays hidden.",
            }
        } else {
            lost = { ..model,
                game_pick: pick,
                game_score: score,
                game_tries: 0,
                game_streak: 0,
                game_lives: 0,
                game_status: 3,
                game_step: 1,
                has_prev: Bool.False,
                ok: Bool.True,
                message: "${miss} Out of tries and out of lives - the exact answer was ${exact.to_str()} ${job_unit(level)}. GAME OVER with ${score.to_str()} points.",
            }
            { ..lost, message: "${lost.message} Grade ${grade(lost)}. Type next for a new rotation, or reset to restart." }
        }
    }
}

## State-aware button row: every bracketed token typed verbatim is a
## live command in this state, on the deck, in text and in terminal.
button_row : Model -> Str
button_row = |m| if m.game_status == 1 {
    hint_piece = if m.game_hints < 3 { " [hint]" } else { "" }
    undo_piece = if m.has_prev { " [undo]" } else { "" }
    "Buttons: [answer] [+] [-] [step]${hint_piece}${undo_piece} [score] [quit] [reset]"
} else if m.game_status == 0 {
    "Buttons: [play] [example] [help] [reset]"
} else {
    "Buttons: [next] [score] [quit] [reset]"
}

game_lines : Model -> List(Str)
game_lines = |m| {
    if m.game_status == 1 {
        head = [
            "GOAL: clear 8/8 tunnel jobs. Job ${m.game_level.to_str()}/8  Score: ${m.game_score.to_str()}  Lives: ${m.game_lives.to_str()}  Tries: ${m.game_tries.to_str()}  Streak: ${m.game_streak.to_str()}  Hints: ${m.game_hints.to_str()}/3",
            job_prompt(job_variant(m.game_seed, m.game_cycle, m.game_level), m.game_level),
            "Pick: ${m.game_pick.to_str()} ${job_unit(m.game_level)} (step ${m.game_step.to_str()}). Answer the exact count!",
        ]
        if m.game_tries == 1 and m.game_lives == 1 {
            List.append(head, "DANGER: last try and last life - a miss ends the campaign.")
        } else if m.game_tries == 1 {
            List.append(head, "DANGER: last try on this job - a miss costs a life.")
        } else if m.game_lives == 1 {
            List.append(head, "DANGER: last life - running out of tries ends the campaign.")
        } else {
            head
        }
    } else if m.game_status == 2 {
        [
            "YOU WIN! Cleared 8/8 jobs. Grade ${grade(m)} - final score: ${m.game_score.to_str()}, lives left: ${m.game_lives.to_str()}.",
            "Type next for a new rotation, reset to restart, or quit to use the planner.",
        ]
    } else if m.game_status == 3 {
        [
            "GAME OVER on job ${m.game_level.to_str()}/8. Grade ${grade(m)} - final score: ${m.game_score.to_str()}.",
            "Type next for a new rotation, or reset to restart. The plan is kept.",
        ]
    } else {
        [
            "GOAL: clear 8 tunnel jobs - exact counts, no shortage, no overshoot - for a grade from S to F.",
            "Type play to start the 8-job challenge. Jobs rotate with the seed.",
        ]
    }
}

## What hosts show: planner rows plus the goal and button row while
## idle, game rows plus the button row during/after a campaign (the
## plan itself stays hidden mid-job so it cannot answer for you).
display_lines : Model -> List(Str)
display_lines = |m| if m.game_status == 0 {
    List.concat(lines(m), List.append(game_lines(m), button_row(m)))
} else {
    List.append(game_lines(m), button_row(m))
}

## Beyond the kit ranges: a win only at job 8 with the exact final
## pick for this seed and a score the final job's hints still allow,
## a loss only at 0 lives and 0 tries with a pick that actually
## missed, a running job always has lives and tries left (at most 2
## tries on jobs 7-8, and a spent try means the streak is broken),
## the streak cannot exceed jobs cleared, and no score above what
## the jobs before this one could have paid (1930 for a perfect
## campaign) - so a forged snapshot cannot claim a win, a grade or a
## score the game never awards. Numbers must be written canonically,
## as the game itself writes them.
game_valid : List(Str), U64, U64 -> Bool
game_valid = |words, seed, cycle| {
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
        and List.all(List.drop_first(words, 1), |w| w == game_amount(w).to_str())
        and level >= 1 and level <= 8
        and pick >= 1 and pick <= 99999
        and hints <= 3 and status >= 1 and status <= 3
        and game_amount(Commands.arg(words, 9)) <= 8
        and game_amount(Commands.arg(words, 10)) <= 1930
        and game_amount(Commands.arg(words, 11)) <= 3
        and game_amount(Commands.arg(words, 12)) <= 3
        and game_amount(Commands.arg(words, 13)) >= 1
        and game_amount(Commands.arg(words, 13)) <= 99999
        and game_amount(Commands.arg(words, 14)) <= 3
        and game_amount(Commands.arg(words, 15)) <= 8
        and game_amount(Commands.arg(words, 16)) <= 3
        and game_amount(Commands.arg(words, 17)) <= 1
        and (if status == 1 {
            lives >= 1 and lives <= 3 and tries >= 1 and tries <= tries_for(level) and streak < level and score <= max_score_before(level) and (tries == tries_for(level) or streak == 0)
        } else if status == 2 {
            level == 8 and lives >= 1 and lives <= 3 and tries >= 1 and tries <= 2 and streak >= 1 and streak <= 8 and pick == job_answer(job_variant(seed, cycle, 8), 8) and score + 15 * hints * (hints + 1) / 2 <= 1930 and (tries == 2 or streak == 1)
        } else {
            lives == 0 and tries == 0 and streak == 0 and score <= max_score_before(level) and pick != job_answer(job_variant(seed, cycle, level), level)
        })
}

## Undo data is sanitised on restore: prev counts as an uncommitted
## pick only when every settled field matches the current state, so
## neither a forged nor a legacy snapshot can refund a miss or hint.
with_game : Model, List(Str), U64, U64, U64, U64 -> Model
with_game = |m, words, seed, cycle, step, prev_step| {
    read = { ..m,
        game_level: game_amount(Commands.arg(words, 1)),
        game_score: game_amount(Commands.arg(words, 2)),
        game_lives: game_amount(Commands.arg(words, 3)),
        game_tries: game_amount(Commands.arg(words, 4)),
        game_pick: game_amount(Commands.arg(words, 5)),
        game_hints: game_amount(Commands.arg(words, 6)),
        game_streak: game_amount(Commands.arg(words, 7)),
        game_status: game_amount(Commands.arg(words, 8)),
        game_seed: seed,
        game_cycle: cycle,
        game_step: step,
        prev_step,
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
    pick_only = read.has_prev
        and read.prev_status == 1
        and read.prev_level == read.game_level
        and read.prev_score == read.game_score
        and read.prev_lives == read.game_lives
        and read.prev_tries == read.game_tries
        and read.prev_hints == read.game_hints
        and read.prev_streak == read.game_streak
        and (read.prev_pick != read.game_pick or read.prev_step != read.game_step)
    { ..read, has_prev: pick_only }
}

step_valid : U64 -> Bool
step_valid = |step| step == 1 or step == 10 or step == 100 or step == 1000 or step == 10000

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

## Snapshots: the legacy base, then an additive "wg2 <seed> <step>
## <prev-step>" line whenever the rotation or step is not the legacy
## default (and always during a campaign), an additive "wg3 <cycle>"
## line whenever the campaign cycle is not 0, then the campaign
## line. Legacy snapshots without wg2 restore with seed 0, cycle 0
## and step 1, and snapshots without wg3 restore with cycle 0, so
## their jobs are unchanged; idle snapshots at the defaults stay
## byte-identical to legacy.
snapshot : Model -> Str
snapshot = |model| {
    base = snapshot_base(model)
    wg2 = if model.game_status != 0 or model.game_seed != 0 or model.game_cycle != 0 or model.game_step != 1 or model.prev_step != 1 {
        "\nwg2 ${model.game_seed.to_str()} ${model.game_step.to_str()} ${model.prev_step.to_str()}"
    } else {
        ""
    }
    wg3 = if model.game_cycle != 0 {
        "\nwg3 ${model.game_cycle.to_str()}"
    } else {
        ""
    }
    if model.game_status == 0 {
        "${base}${wg2}${wg3}"
    } else {
        "${base}${wg2}${wg3}\n${Campaign.text(model)}"
    }
}

restore : Str -> Model
restore = |text| {
    wg2_parts = Str.split_on(text, "\nwg2 ")
    if List.len(wg2_parts) > 2 {
        init(0)
    } else if List.len(wg2_parts) == 2 {
        base = Commands.arg(wg2_parts, 0)
        rest = split_game(Commands.arg(wg2_parts, 1))
        wg_lines = Str.split_on(rest.base, "\n")
        wg2_words = Str.split_on(Commands.arg(wg_lines, 0), " ")
        wg3_words = if List.len(wg_lines) == 2 { Str.split_on(Commands.arg(wg_lines, 1), " ") } else { [] }
        seed = game_amount(Commands.arg(wg2_words, 0))
        step = game_amount(Commands.arg(wg2_words, 1))
        prev_step = game_amount(Commands.arg(wg2_words, 2))
        cycle = if List.len(wg3_words) == 2 { game_amount(Commands.arg(wg3_words, 1)) } else { 0 }
        wg2_ok = List.len(wg2_words) == 3
            and List.all(wg2_words, |w| w == game_amount(w).to_str())
            and seed <= 999999
            and step_valid(step)
            and step_valid(prev_step)
            and (List.len(wg_lines) == 1 or (List.len(wg_lines) == 2 and List.len(wg3_words) == 2 and Commands.arg(wg3_words, 0) == "wg3" and Commands.arg(wg3_words, 1) == cycle.to_str() and cycle >= 1 and cycle <= 999999))
            and snapshot_base(restore_base(base)) == base
        if !wg2_ok {
            init(0)
        } else if List.is_empty(rest.game_words) {
            if step == 1 and prev_step == 1 {
                { ..restore_base(base), game_seed: seed, game_cycle: cycle }
            } else {
                init(0)
            }
        } else if game_valid(rest.game_words, seed, cycle) {
            with_game(restore_base(base), rest.game_words, seed, cycle, step, prev_step)
        } else {
            init(0)
        }
    } else {
        parts = split_game(text)
        if List.is_empty(parts.game_words) {
            restore_base(parts.base)
        } else if game_valid(parts.game_words, 0, 0) and snapshot_base(restore_base(parts.base)) == parts.base {
            with_game(restore_base(parts.base), parts.game_words, 0, 0, 1, 1)
        } else {
            init(0)
        }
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
## 125+160+195+230+265+300+310+345 = 1930, grade S, with no misses
## or hints); the planner then clears the campaign into the next
## rotation, next restarts it, and the campaign snapshot round-trips
## while legacy idle snapshots stay bare.
expect {
    won = update(update(update(update(update(update(update(update(update(init(0), 1, "play"), 1, "answer 253"), 1, "answer 128"), 1, "answer 2"), 1, "answer 3"), 1, "answer 25"), 1, "answer 14"), 1, "answer 51820"), 1, "answer 65534")
    planned = update(won, 1, "subnet 10.6.0.0/24")
    won.game_status == 2 and won.game_level == 8 and won.game_score == 1930 and grade(won) == "S"
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(records(won), "Buttons: [next] [score] [quit] [reset]")
        and update(won, 1, "next").game_status == 1
        and restore(snapshot(won)) == won
        and snapshot(restore(snapshot(won))) == snapshot(won)
        and planned.game_status == 0 and planned.game_seed == 1 and lines(planned) == ["Subnet 10.6.0.0/24: this interface is 10.6.0.1, 0 of 253 peer addresses used"]
        and snapshot(fixture) == "wireguard-planner 1\nsubnet 10.6.0.0/24\nlisten 51820\nview summary\nok 1\nmessage Set phone's AllowedIPs to 10.6.0.0/25. 1 overlap; see Overlap below.\npeer laptop 10.6.0.2 10.6.0.0/24 - 0\npeer phone 10.6.0.3 10.6.0.0/25 - 0"
        and Str.contains(view(fixture), "Buttons: [play] [example] [help] [reset]") and Str.contains(view(fixture), "GOAL: clear 8 tunnel jobs")
}

## Challenge oracle: miss costs a try and the streak, hint shaves the
## award, undo cannot refund either (both are settled), +/- sets the
## pick, a bare number commits, the planner is paused mid-job, and
## quit returns to the planner in the next rotation.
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
        and m4.game_hints == 1 and m4.game_tries == 2 and !m4.ok
        and m5.game_level == 2 and m5.game_score == 85
        and p1.game_pick == 1 and bare.game_level == 2
        and Str.contains(view(m1), "Buttons: [answer] [+] [-] [step] [hint] [score] [quit] [reset]")
        and restore(snapshot(m2)) == m2
        and snapshot(restore(snapshot(m2))) == snapshot(m2)
        and !paused_plan.ok and paused_plan.game_status == 1 and paused_plan.subnet == fixture.subnet
        and quit.game_status == 0 and quit.game_seed == 1 and lines(quit) == lines(fixture)
}

## Challenge oracle: three misses cost a life and retry the job (with a
## DANGER warning on the last try, hints still spent, answer hidden);
## nine misses end the campaign at grade F, undo cannot revive the
## loss, and next starts the next rotation with different answers.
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
        and grade(lost) == "F"
        and !update(lost, 1, "undo").ok and update(lost, 1, "undo").game_status == 3
        and update(update(lost, 1, "next"), 1, "answer 125").game_level == 2
        and restore(snapshot(lost)) == lost
        and snapshot(restore(snapshot(lost))) == snapshot(lost)
}

## Button-only completion: step/+/-/answer alone win the campaign at
## grade S (the pick reaches five-digit answers through the step),
## and answer alone loses it - every press is a Buttons: token.
press : Model, Str, U64 -> Model
press = |model, command, count| if count == 0 {
    model
} else {
    press(update(model, 1, command), command, count - 1)
}

press_all : Model, List((Str, U64)), U64 -> Model
press_all = |model, presses, index| match List.get(presses, index) {
    Err(_) => model
    Ok((command, count)) => press_all(press(model, command, count), presses, index + 1)
}

expect {
    won = press_all(update(init(0), 1, "play"), [("step", 2), ("+", 2), ("step", 4), ("+", 5), ("step", 4), ("+", 2), ("answer", 1), ("step", 2), ("+", 1), ("step", 4), ("+", 2), ("step", 4), ("+", 7), ("answer", 1), ("+", 1), ("answer", 1), ("+", 2), ("answer", 1), ("step", 1), ("+", 2), ("step", 4), ("+", 4), ("answer", 1), ("step", 1), ("+", 1), ("step", 4), ("+", 3), ("answer", 1), ("step", 4), ("+", 5), ("step", 4), ("+", 1), ("step", 4), ("+", 8), ("step", 4), ("+", 1), ("step", 4), ("+", 9), ("answer", 1), ("step", 4), ("+", 6), ("step", 4), ("+", 5), ("step", 4), ("+", 5), ("step", 4), ("+", 3), ("step", 4), ("+", 3), ("answer", 1)], 0)
    lost = press(update(init(0), 1, "play"), "answer", 9)
    won.game_status == 2 and won.game_score == 1930 and grade(won) == "S"
        and Str.contains(view(won), "Grade S")
        and lost.game_status == 3 and lost.game_lives == 0 and grade(lost) == "F"
        and restore(snapshot(won)) == won
        and restore(snapshot(lost)) == lost
}

## Deeper oracle: the seed rotates the jobs, help/example/reset
## mid-campaign leak and wipe nothing, the fourth hint is refused,
## case and arity are answered with a NOTICE (never silence, never a
## spent try), and reset after a finish restarts keeping the plan.
expect {
    seeded = update(update(init(1), 1, "play"), 1, "answer 125")
    m1 = update(fixture, 1, "play")
    helped = update(m1, 1, "HELP")
    exampled = update(m1, 1, "example")
    hinted = enter(m1, ["hint", "Hint", "HINT"])
    fourth = update(hinted, 1, "hint")
    restarted = update(m1, 1, "reset")
    seeded.game_level == 2
        and helped.game_status == 1 and !Str.contains(helped.message, "10.6.0.0")
        and !exampled.ok and exampled.game_status == 1 and exampled.peers == fixture.peers
        and hinted.game_hints == 3 and !fourth.ok and fourth.game_hints == 3
        and Str.contains(fourth.message, "NOTICE:")
        and !update(m1, 1, "answer 253 please").ok and update(m1, 1, "answer 253 please").game_tries == 3
        and !update(m1, 1, "quit now").ok and update(m1, 1, "quit now").game_status == 1
        and !update(m1, 1, "+ please").ok and update(m1, 1, "+ please").game_pick == 1
        and !update(m1, 1, "0").ok and update(m1, 1, "0").game_tries == 3
        and update(m1, 1, "ANSWER 253").game_level == 2
        and restarted.game_status == 1 and restarted.game_seed == 1 and restarted.peers == fixture.peers and restarted.subnet == fixture.subnet
        and update(restarted, 1, "answer 125").game_level == 2
}

## Snapshots: a legacy campaign line (no wg2) still restores, its
## settled undo data is sanitised, and forged wins, scores and plans
## the game never awards are refused wholesale.
expect {
    legacy = restore("${snapshot(fixture)}\ngame 1 0 3 2 1 1 0 1 1 0 3 3 1 0 0 1 1")
    forged_win = restore("${snapshot(fixture)}\nwg2 0 1 1\ngame 1 1930 3 3 1 0 0 2 0 0 0 0 1 0 0 0 0")
    forged_score = restore("${snapshot(fixture)}\nwg2 0 1 1\ngame 2 1930 3 3 1 0 1 1 0 0 0 0 1 0 0 0 0")
    forged_plan = restore("wireguard-planner 1\nsubnet 10.6.0.0/24\nlisten 51820\nview summary\nok 1\nmessage hi\npeer a 10.7.0.2 10.7.0.2/32 - 0")
    legacy.game_status == 1 and legacy.game_seed == 0 and legacy.game_hints == 1
        and !legacy.has_prev and !update(legacy, 1, "undo").ok
        and forged_win.game_status == 0 and forged_win.game_score == 0
        and forged_score.game_status == 0 and forged_score.game_score == 0
        and forged_plan.peers == [] and forged_plan.subnet == Unset
}

## A peer cannot become the new subnet's network address (that plan
## could not even snapshot-restore), and junk planner verbs after a
## win change nothing but the message: only a planner command that
## succeeds clears the finished campaign into the next rotation.
expect {
    based = enter(init(0), ["subnet 10.6.0.0/24", "peer a"])
    refused = update(based, 1, "subnet 10.6.0.2/30")
    won = enter(init(0), ["play", "answer 253", "answer 128", "answer 2", "answer 3", "answer 25", "answer 14", "answer 51820", "answer 65534"])
    junked = update(won, 1, "subnet x")
    malformed = update(won, 1, "config now")
    planned = update(won, 1, "subnet 10.6.0.0/24")
    !refused.ok and refused.peers == based.peers and refused.subnet == based.subnet
        and Str.contains(refused.message, "not a peer address in 10.6.0.2/30")
        and restore(snapshot(based)) == based
        and !junked.ok and junked.game_status == 2 and junked.game_score == 1930 and junked.game_seed == 0 and junked.game_cycle == 0
        and !malformed.ok and malformed.game_status == 2 and Str.contains(malformed.message, "NOTICE:")
        and planned.game_status == 0 and planned.game_seed == 1 and planned.game_cycle == 1
}

## Cycling reset four times no longer brings back the identical
## campaign: jobs 1-2 repeat but job 3 has moved, so the memorised
## answer misses and the new one clears. The cycle rides snapshots
## as an additive wg3 line, while a legacy wg2 snapshot (no wg3,
## seed past the rotation) restores byte-identically at cycle 0
## with its original jobs.
expect {
    cycled = enter(init(0), ["play", "reset", "reset", "reset", "reset"])
    replayed = enter(cycled, ["answer 253", "answer 128", "answer 2"])
    corrected = update(replayed, 1, "answer 6")
    quit = update(cycled, 1, "quit")
    legacy_text = "${snapshot(fixture)}\nwg2 5 1 1\ngame 1 0 3 3 1 0 0 1 0 0 0 0 1 0 0 0 0"
    legacy = restore(legacy_text)
    cycled.game_seed == 4 and cycled.game_cycle == 4 and cycled.game_status == 1
        and replayed.game_level == 3 and replayed.game_tries == 2
        and corrected.game_level == 4
        and restore(snapshot(cycled)) == cycled
        and Str.contains(snapshot(cycled), "\nwg3 4\n")
        and restore(snapshot(quit)) == quit
        and legacy.game_seed == 5 and legacy.game_cycle == 0 and legacy.game_status == 1
        and snapshot(legacy) == legacy_text
        and update(legacy, 1, "answer 125").game_level == 2
}

## Forged snapshots that pass the old ranges but break the game's
## own invariants are refused: a win whose final pick never landed,
## a perfect score claimed alongside three spent hints, a loss on
## the exact answer, and a spent try with the streak still standing.
expect {
    forged_win_pick = restore("${snapshot(fixture)}\nwg2 0 1 1\ngame 8 1930 3 2 1 0 8 2 0 0 0 0 1 0 0 0 0")
    forged_win_hints = restore("${snapshot(fixture)}\nwg2 0 1 1\ngame 8 1930 3 2 65534 3 8 2 0 0 0 0 1 0 0 0 0")
    forged_loss_pick = restore("${snapshot(fixture)}\nwg2 0 1 1\ngame 1 0 0 0 253 0 0 3 0 0 0 0 1 0 0 0 0")
    forged_streak = restore("${snapshot(fixture)}\nwg2 0 1 1\ngame 2 125 3 2 1 0 1 1 0 0 0 0 1 0 0 0 0")
    forged_win_pick.game_status == 0 and forged_win_hints.game_status == 0
        and forged_loss_pick.game_status == 0 and forged_streak.game_status == 0
}

## Grades stay coherent at the extremes, played to completion both
## ways: clearing every job with max hints and misses wins at 505
## points and grades D (never F), while banking a near-perfect score
## and then losing on job 7 grades D too (never above a win).
expect {
    low_win = enter(init(0), ["play", "hint", "hint", "hint", "answer 1", "answer 1", "answer 253", "hint", "hint", "hint", "answer 1", "answer 1", "answer 128", "hint", "hint", "hint", "answer 1", "answer 1", "answer 2", "hint", "hint", "hint", "answer 1", "answer 1", "answer 3", "hint", "hint", "hint", "answer 1", "answer 1", "answer 25", "hint", "hint", "hint", "answer 1", "answer 1", "answer 14", "hint", "hint", "hint", "answer 1", "answer 51820", "hint", "hint", "hint", "answer 1", "answer 65534"])
    high_loss = enter(init(0), ["play", "answer 253", "answer 128", "answer 2", "answer 3", "answer 25", "answer 14", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1", "answer 1"])
    low_win.game_status == 2 and low_win.game_score == 505 and grade(low_win) == "D"
        and Str.contains(view(low_win), "YOU WIN")
        and high_loss.game_status == 3 and high_loss.game_score == 1215 and grade(high_loss) == "D"
        and Str.contains(view(high_loss), "GAME OVER")
        and restore(snapshot(low_win)) == low_win
        and restore(snapshot(high_loss)) == high_loss
}

expect {
    based = enter(init(0), ["subnet 10.6.0.0/24", "peer a"])
    refused = update(based, 1, "subnet 10.6.0.2/30")
    !refused.ok and refused.peers == based.peers and refused.subnet == based.subnet
        and Str.contains(refused.message, "not a peer address in 10.6.0.2/30")
}

expect {
    based = enter(init(0), ["subnet 10.6.0.0/24", "peer a"])
    restore(snapshot(based)) == based
}

expect {
    won = enter(init(0), ["play", "answer 253", "answer 128", "answer 2", "answer 3", "answer 25", "answer 14", "answer 51820", "answer 65534"])
    junked = update(won, 1, "subnet x")
    !junked.ok and junked.game_status == 2 and junked.game_score == 1930 and junked.game_seed == 0 and junked.game_cycle == 0
}

expect {
    won = enter(init(0), ["play", "answer 253", "answer 128", "answer 2", "answer 3", "answer 25", "answer 14", "answer 51820", "answer 65534"])
    malformed = update(won, 1, "config now")
    !malformed.ok and malformed.game_status == 2 and Str.contains(malformed.message, "NOTICE:")
}

expect {
    won = enter(init(0), ["play", "answer 253", "answer 128", "answer 2", "answer 3", "answer 25", "answer 14", "answer 51820", "answer 65534"])
    planned = update(won, 1, "subnet 10.6.0.0/24")
    planned.game_status == 0 and planned.game_seed == 1 and planned.game_cycle == 1
}
