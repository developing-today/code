import social.Identity
import social.Chat
import social.Group
import econ.Currency
import json.JsonText
import lib.RocText
import midway.CommandLog
import primitives.Cohort

## Diplomacy at Dawn — Async grand strategy & espionage ledger in pure Roc.
## 5 rival Houses (player controls House Aurelia vs deterministic AI Houses:
## Bramble, Cipher, Dusk, Ember) contest a 12-province connected realm over
## 12 turns with simultaneous order adjudication, betrayal detection, espionage
## intel, conserved CRW treasury economy (id-economy), and diplomatic dispatches
## / coalition state (id-social).

House : [Aurelia, Bramble, Cipher, Dusk, Ember, Neutral]

OrderKind : [
    Hold,
    Move(U64),
    Support(U64),
    Fortify,
    Recruit,
]

ProvOrder : {
    from : U64,
    kind : OrderKind,
}

HouseOrders : {
    house : House,
    orders : List(ProvOrder),
}

ProvinceDef : {
    id : U64,
    slug : Str,
    code : Str,
    name : Str,
    income : U64,
    neighbors : List(U64),
    start_owner : House,
    start_armies : U64,
}

ProvinceState : {
    id : U64,
    owner : House,
    armies : U64,
    fortified : Bool,
}

Treaty : {
    a : House,
    b : House,
}

TrustEntry : {
    house : House,
    score : U64,
}

SpyIntel : {
    house : House,
    orders : List(ProvOrder),
    sabotage_risk : U64,
    sabotaged : Str,
}

Triple : {
    s : Str,
    p : Str,
    o : Str,
}

Model : {
    seed : U64,
    rng : U64,
    turn : U64,
    max_turns : U64,
    phase : Str,
    provinces : List(ProvinceState),
    pending_orders : List(ProvOrder),
    ai_orders : List(HouseOrders),
    intel : List(SpyIntel),
    treaties : List(Treaty),
    trust : List(TrustEntry),
    msg_trust_turn : List(House),
    betrayals : U64,
    betrayal_log : List(Str),
    bank : Currency.Bank,
    envoys : List(Identity.Profile),
    coalition : Group.State,
    chat : Chat.State,
    msg_seq : U64,
    events : List(Str),
    command_log : List(Str),
    notice : Str,
    inspect : Str,
    level : U64,
    hint_debt : U64,
    hints_used : U64,
    undos_used : U64,
    difficulty : Str,
}

Game := {}.{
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# ---------------------------------------------------------------------------
# Constants
# ---------------------------------------------------------------------------

currency_code : Str
currency_code = "CRW"

starting_treasury : U64
starting_treasury = 100000

starting_house_crowns : U64
starting_house_crowns = 100

max_turn_count : U64
max_turn_count = 12

win_province_target : U64
win_province_target = 7

fortify_cost : U64
fortify_cost = 15

recruit_cost : U64
recruit_cost = 30

spy_cost : U64
spy_cost = 25

# Arcade-quarter caps: hints and undos are limited per campaign and add
# score debt that reset/seed/next/undo can never refund (debt is carried
# into every successor campaign and encoded in the snapshot suffix).
max_hints : U64
max_hints = 3

hint_debt_cost : U64
hint_debt_cost = 40

max_undos : U64
max_undos = 3

undo_debt_cost : U64
undo_debt_cost = 25

max_level : U64
max_level = 5

max_hint_debt : U64
max_hint_debt = 400

max_command_log : U64
max_command_log = 2000

max_event_log : U64
max_event_log = 18

max_betrayal_log : U64
max_betrayal_log = 16

max_view_cols : U64
max_view_cols = 78

# ---------------------------------------------------------------------------
# Houses & 12-Province Connected Realm
# ---------------------------------------------------------------------------

all_houses : List(House)
all_houses = [Aurelia, Bramble, Cipher, Dusk, Ember]

ai_houses : List(House)
ai_houses = [Bramble, Cipher, Dusk, Ember]

house_slug : House -> Str
house_slug = |h| match h {
    Aurelia => "aurelia"
    Bramble => "bramble"
    Cipher => "cipher"
    Dusk => "dusk"
    Ember => "ember"
    Neutral => "neutral"
}

house_name : House -> Str
house_name = |h| match h {
    Aurelia => "Aurelia"
    Bramble => "Bramble"
    Cipher => "Cipher"
    Dusk => "Dusk"
    Ember => "Ember"
    Neutral => "Neutral"
}

house_tag : House -> Str
house_tag = |h| match h {
    Aurelia => "A"
    Bramble => "B"
    Cipher => "C"
    Dusk => "D"
    Ember => "E"
    Neutral => "-"
}

house_rank : House -> U64
house_rank = |h| match h {
    Aurelia => 0
    Bramble => 1
    Cipher => 2
    Dusk => 3
    Ember => 4
    Neutral => 5
}

parse_house : Str -> Try(House, [Unknown])
parse_house = |raw| {
    s = RocText.lowercase(Str.trim(raw))
    match s {
        "aurelia" => Ok(Aurelia)
        "aur" => Ok(Aurelia)
        "a" => Ok(Aurelia)
        "bramble" => Ok(Bramble)
        "bra" => Ok(Bramble)
        "b" => Ok(Bramble)
        "cipher" => Ok(Cipher)
        "cip" => Ok(Cipher)
        "c" => Ok(Cipher)
        "dusk" => Ok(Dusk)
        "dsk" => Ok(Dusk)
        "d" => Ok(Dusk)
        "ember" => Ok(Ember)
        "emb" => Ok(Ember)
        "e" => Ok(Ember)
        _ => Err(Unknown)
    }
}

realm_defs : List(ProvinceDef)
realm_defs = [
    { id: 0, slug: "solace", code: "SOL", name: "Solace Reach", income: 25, neighbors: [1, 3, 11], start_owner: Aurelia, start_armies: 3 },
    { id: 1, slug: "goldfen", code: "GFN", name: "Goldfen", income: 15, neighbors: [0, 5, 10], start_owner: Aurelia, start_armies: 2 },
    { id: 2, slug: "thornwall", code: "THN", name: "Thornwall", income: 25, neighbors: [3, 7, 11], start_owner: Bramble, start_armies: 3 },
    { id: 3, slug: "briar", code: "BRI", name: "Briarwood", income: 15, neighbors: [0, 2, 10], start_owner: Bramble, start_armies: 2 },
    { id: 4, slug: "glassport", code: "GLS", name: "Glassport", income: 25, neighbors: [5, 9, 10], start_owner: Cipher, start_armies: 3 },
    { id: 5, slug: "inkwell", code: "INK", name: "Inkwell", income: 15, neighbors: [1, 4, 11], start_owner: Cipher, start_armies: 2 },
    { id: 6, slug: "mistvale", code: "MST", name: "Mistvale", income: 25, neighbors: [7, 8, 10], start_owner: Dusk, start_armies: 3 },
    { id: 7, slug: "ashford", code: "ASH", name: "Ashford", income: 15, neighbors: [2, 6, 9], start_owner: Dusk, start_armies: 2 },
    { id: 8, slug: "cinder", code: "CND", name: "Cinderpeak", income: 25, neighbors: [6, 9, 10], start_owner: Ember, start_armies: 3 },
    { id: 9, slug: "forge", code: "FRG", name: "Ironforge", income: 15, neighbors: [4, 7, 8], start_owner: Ember, start_armies: 2 },
    { id: 10, slug: "crown", code: "CRN", name: "Crownspire", income: 30, neighbors: [1, 3, 4, 6, 8, 11], start_owner: Neutral, start_armies: 1 },
    { id: 11, slug: "rivergate", code: "RVG", name: "Rivergate", income: 20, neighbors: [0, 2, 5, 10], start_owner: Neutral, start_armies: 1 },
]

prov_def : U64 -> Try(ProvinceDef, [NotFound])
prov_def = |id| List.find_first(realm_defs, |d| d.id == id)

prov_slug : U64 -> Str
prov_slug = |id| match prov_def(id) {
    Ok(d) => d.slug
    Err(_) => "?"
}

prov_code : U64 -> Str
prov_code = |id| match prov_def(id) {
    Ok(d) => d.code
    Err(_) => "???"
}

parse_province : Str -> Try(U64, [Unknown])
parse_province = |raw| {
    s = RocText.lowercase(Str.trim(raw))
    match List.find_first(realm_defs, |d| d.slug == s or RocText.lowercase(d.code) == s) {
        Ok(d) => Ok(d.id)
        Err(_) => Err(Unknown)
    }
}

are_adjacent : U64, U64 -> Bool
are_adjacent = |a, b| {
    if a == b {
        Bool.False
    } else {
        match prov_def(a) {
            Ok(d) => List.any(d.neighbors, |n| n == b)
            Err(_) => Bool.False
        }
    }
}

prov_state : List(ProvinceState), U64 -> ProvinceState
prov_state = |provs, id| {
    match List.find_first(provs, |p| p.id == id) {
        Ok(p) => p
        Err(_) => { id, owner: Neutral, armies: 0, fortified: Bool.False }
    }
}

set_prov_state : List(ProvinceState), ProvinceState -> List(ProvinceState)
set_prov_state = |provs, next| {
    List.map(provs, |p| if p.id == next.id { next } else { p })
}

owned_provinces : List(ProvinceState), House -> List(ProvinceState)
owned_provinces = |provs, h| List.keep_if(provs, |p| p.owner == h)

province_count : List(ProvinceState), House -> U64
province_count = |provs, h| List.count_if(provs, |p| p.owner == h)

army_count : List(ProvinceState), House -> U64
army_count = |provs, h| {
    List.fold(provs, 0.U64, |acc, p| if p.owner == h { acc + p.armies } else { acc })
}

# ---------------------------------------------------------------------------
# Deterministic RNG (xorshift64)
# ---------------------------------------------------------------------------

seed_rng : U64 -> U64
seed_rng = |seed| {
    base = 0x9e3779b97f4a7c15.U64
    mixed = U64.bitwise_xor(seed + 1, base)
    next_rng(next_rng(mixed))
}

next_rng : U64 -> U64
next_rng = |state| {
    s = if state == 0 { 88172645463325252.U64 } else { state }
    a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
    b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
    U64.bitwise_xor(b, U64.shl_wrap(b, 17))
}

# ---------------------------------------------------------------------------
# id-economy Helpers (Currency.Bank in CRW)
# ---------------------------------------------------------------------------

crw_spec : Currency.CurrencySpec
crw_spec = { code: currency_code, decimals: 0, symbol: "" }

transfer_safe : Currency.Bank, Str, Str, U64, Str -> Currency.Bank
transfer_safe = |bank, from_acct, to_acct, amount, memo| {
    if amount == 0 or from_acct == to_acct {
        bank
    } else {
        match Currency.transfer(bank, currency_code, from_acct, to_acct, amount, memo) {
            Ok(nb) => nb
            Err(_) => bank
        }
    }
}

# Level escalation: rival Houses start richer at higher levels (Aurelia
# does not), and the campaign shortens (see max_turns_for).
clamp_level : U64 -> U64
clamp_level = |level| if level < 1 { 1 } else if level > max_level { max_level } else { level }

max_turns_for : U64 -> U64
max_turns_for = |level| max_turn_count + 1 - clamp_level(level)

init_bank : U64 -> Currency.Bank
init_bank = |level| {
    b0 = Currency.empty
    b1 = Currency.register_currency(b0, crw_spec) ?? b0
    b2 = Currency.mint(b1, currency_code, "treasury", starting_treasury, "royal-mint") ?? b1
    ai_grant = starting_house_crowns + 25 * (clamp_level(level) - 1)
    List.fold(all_houses, b2, |acc, h| {
        grant = if h == Aurelia { starting_house_crowns } else { ai_grant }
        transfer_safe(acc, "treasury", house_slug(h), grant, "starting-grant")
    })
}

house_crowns : Currency.Bank, House -> U64
house_crowns = |bank, h| Currency.balance_of(bank, house_slug(h), currency_code)

treasury_crowns : Currency.Bank -> U64
treasury_crowns = |bank| Currency.balance_of(bank, "treasury", currency_code)

spy_guild_crowns : Currency.Bank -> U64
spy_guild_crowns = |bank| Currency.balance_of(bank, "spy_guild", currency_code)

merc_crowns : Currency.Bank -> U64
merc_crowns = |bank| Currency.balance_of(bank, "mercenaries", currency_code)

# ---------------------------------------------------------------------------
# id-social Helpers (Identity, Group, Chat)
# ---------------------------------------------------------------------------

make_envoy : House, Str, Str, Identity.Archetype -> List(Identity.Profile)
make_envoy = |h, handle, display, arch| {
    req = {
        user_id: house_slug(h),
        raw_handle: handle,
        display_name: display,
        archetype: arch,
        stats: Identity.starter_stats(arch),
        cosmetics: Identity.default_cosmetics,
        initial_title: "Envoy",
    }
    match Identity.create_profile(req, Identity.default_stat_rules) {
        Ok(p) => [p]
        Err(_) => []
    }
}

init_envoys : {} -> List(Identity.Profile)
init_envoys = |{}| {
    List.concat(
        List.concat(
            make_envoy(Aurelia, "@lady_aurelia", "House Aurelia", Cleric),
            make_envoy(Bramble, "@warden_bramble", "House Bramble", Warrior),
        ),
        List.concat(
            make_envoy(Cipher, "@scribe_cipher", "House Cipher", Artificer),
            List.concat(
                make_envoy(Dusk, "@vesper_dusk", "House Dusk", Rogue),
                make_envoy(Ember, "@marshal_ember", "House Ember", Mage),
            ),
        ),
    )
}

init_coalition : {} -> Group.State
init_coalition = |{}| {
    fallback : Group.State
    fallback = {
        id: "aurelia_pact",
        kind: Party,
        settings: { name: "Aurelia Concord", privacy: InviteOnly, capacity: 5 },
        members: [{ user_id: "aurelia", role: Leader, ready: NotReady }],
        invites: [],
        ready_check_active: Bool.False,
        ready_check_round: 0,
    }
    Group.create({
        id: "aurelia_pact",
        kind: Party,
        name: "Aurelia Concord",
        leader_id: "aurelia",
        privacy: InviteOnly,
        capacity: 5,
    }) ?? fallback
}

coalition_add : Group.State, House -> Group.State
coalition_add = |g, h| {
    uid = house_slug(h)
    if Group.is_member(g, uid) {
        g
    } else {
        g1 = match Group.invite(g, "aurelia", uid) {
            Ok(next) => next
            Err(_) => g
        }
        match Group.accept_invite(g1, uid) {
            Ok(next) => next
            Err(_) => g
        }
    }
}

coalition_remove : Group.State, House -> Group.State
coalition_remove = |g, h| {
    match Group.kick(g, "aurelia", house_slug(h)) {
        Ok(next) => next
        Err(_) => g
    }
}

init_chat : {} -> Chat.State
init_chat = |{}| Chat.empty(24, Chat.default_rate_limit)

post_chat_dm : Chat.State, U64, U64, House, House, Str -> { chat : Chat.State, seq : U64, ok : Bool }
post_chat_dm = |chat, turn, seq, from_h, to_h, body| {
    next_seq = seq + 1
    ts = turn * 10000 + next_seq * 2000
    ch = Chat.dm_channel(house_slug(from_h), house_slug(to_h))
    match Chat.post(chat, { channel: ch, sender: house_slug(from_h), body, timestamp_ms: ts, reply_to: Err(NoParent) }) {
        Ok(res) => { chat: res.state, seq: next_seq, ok: Bool.True }
        Err(_) => { chat, seq, ok: Bool.False }
    }
}

post_herald : Chat.State, U64, U64, Str -> { chat : Chat.State, seq : U64 }
post_herald = |chat, turn, seq, body| {
    next_seq = seq + 1
    ts = turn * 10000 + next_seq * 2000
    match Chat.post(chat, { channel: Global, sender: "herald", body, timestamp_ms: ts, reply_to: Err(NoParent) }) {
        Ok(res) => { chat: res.state, seq: next_seq }
        Err(_) => { chat, seq }
    }
}

# ---------------------------------------------------------------------------
# Treaties & Trust
# ---------------------------------------------------------------------------

canon_treaty : House, House -> Treaty
canon_treaty = |x, y| {
    if house_rank(x) <= house_rank(y) {
        { a: x, b: y }
    } else {
        { a: y, b: x }
    }
}

has_treaty : List(Treaty), House, House -> Bool
has_treaty = |treaties, x, y| {
    if x == y or x == Neutral or y == Neutral {
        Bool.False
    } else {
        t = canon_treaty(x, y)
        List.any(treaties, |item| item.a == t.a and item.b == t.b)
    }
}

add_treaty : List(Treaty), House, House -> List(Treaty)
add_treaty = |treaties, x, y| {
    if x == y or x == Neutral or y == Neutral or has_treaty(treaties, x, y) {
        treaties
    } else {
        List.append(treaties, canon_treaty(x, y))
    }
}

remove_treaty : List(Treaty), House, House -> List(Treaty)
remove_treaty = |treaties, x, y| {
    t = canon_treaty(x, y)
    List.keep_if(treaties, |item| !(item.a == t.a and item.b == t.b))
}

treaties_count_for : List(Treaty), House -> U64
treaties_count_for = |treaties, h| {
    List.count_if(treaties, |t| t.a == h or t.b == h)
}

init_trust : List(TrustEntry)
init_trust = [
    { house: Bramble, score: 50 },
    { house: Cipher, score: 50 },
    { house: Dusk, score: 50 },
    { house: Ember, score: 50 },
]

trust_of : List(TrustEntry), House -> U64
trust_of = |entries, h| {
    match List.find_first(entries, |e| e.house == h) {
        Ok(e) => e.score
        Err(_) => 0
    }
}

set_trust : List(TrustEntry), House, U64 -> List(TrustEntry)
set_trust = |entries, h, raw_score| {
    clamped = if raw_score > 100 { 100 } else { raw_score }
    List.map(entries, |e| if e.house == h { { house: h, score: clamped } } else { e })
}

dec_trust : List(TrustEntry), House, U64 -> List(TrustEntry)
dec_trust = |entries, h, delta| {
    cur = trust_of(entries, h)
    next = if cur > delta { cur - delta } else { 0 }
    set_trust(entries, h, next)
}

inc_trust : List(TrustEntry), House, U64 -> List(TrustEntry)
inc_trust = |entries, h, delta| {
    set_trust(entries, h, trust_of(entries, h) + delta)
}

# ---------------------------------------------------------------------------
# String & Formatting Helpers
# ---------------------------------------------------------------------------

sanitize_cmd_text : Str -> Str
sanitize_cmd_text = |s| {
    bytes = List.map(Str.to_utf8(s), |b| {
        if b == 59 { 44 } # ';' -> ','
        else if b == 58 { 45 } # ':' -> '-'
        else if b == 124 { 47 } # '|' -> '/' (snapshot suffix separator)
        else if b == 27 or b == 10 or b == 13 { 32 }
        else { b }
    })
    match Str.from_utf8(bytes) {
        Ok(out) => Str.trim(out)
        Err(_) => ""
    }
}

append_bounded : List(Str), Str, U64 -> List(Str)
append_bounded = |items, item, cap| {
    next = List.append(items, item)
    n = List.len(next)
    if n > cap {
        List.drop_first(next, n - cap)
    } else {
        next
    }
}

append_event : List(Str), Str -> List(Str)
append_event = |evs, msg| append_bounded(evs, msg, max_event_log)

append_betrayal : List(Str), Str -> List(Str)
append_betrayal = |logs, msg| append_bounded(logs, msg, max_betrayal_log)

truncate_str : Str, U64 -> Str
truncate_str = |s, max_len| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= max_len {
        s
    } else {
        cut = if max_len > 3 { max_len - 3 } else { max_len }
        prefix = List.sublist(bytes, { start: 0, len: cut })
        match Str.from_utf8(if max_len > 3 { List.concat(prefix, [46, 46, 46]) } else { prefix }) {
            Ok(out) => out
            Err(_) => ""
        }
    }
}

format_order : ProvOrder -> Str
format_order = |o| {
    src = prov_slug(o.from)
    match o.kind {
        Hold => "hold ${src}"
        Move(to) => "move ${src} ${prov_slug(to)}"
        Support(t) => "support ${src} ${prov_slug(t)}"
        Fortify => "fortify ${src}"
        Recruit => "recruit ${src}"
    }
}

# ---------------------------------------------------------------------------
# Initialization
# ---------------------------------------------------------------------------

init_provinces : List(ProvinceState)
init_provinces = List.map(realm_defs, |d| {
    { id: d.id, owner: d.start_owner, armies: d.start_armies, fortified: Bool.False }
})

init : U64 -> Model
init = |raw_seed| init_campaign(raw_seed, 1, 0, 0, 0)

# Campaign setup (seed + level + carried score debt). Reset/seed/next all
# build successors through here so setup and debt are never silently lost.
init_campaign : U64, U64, U64, U64, U64 -> Model
init_campaign = |raw_seed, raw_level, debt, undos, hints| {
    seed = raw_seed % 1000000
    level = clamp_level(raw_level)
    r0 = seed_rng(seed)
    provs = init_provinces
    bank = init_bank(level)
    gen = generate_all_ai_orders(provs, bank, [], r0)
    herald = post_herald(init_chat({}), 1, 0, "Dawn of Turn 1: Crownspire lies unclaimed.")
    {
        seed,
        rng: gen.rng,
        turn: 1,
        max_turns: max_turns_for(level),
        phase: "playing",
        provinces: provs,
        pending_orders: [],
        ai_orders: gen.all,
        intel: [],
        treaties: [],
        trust: init_trust,
        msg_trust_turn: [],
        betrayals: 0,
        betrayal_log: [],
        bank,
        envoys: init_envoys({}),
        coalition: init_coalition({}),
        chat: herald.chat,
        msg_seq: herald.seq,
        events: ["Turn 1 begins. Control 7+ provinces or lead at the end."],
        command_log: [],
        notice: "House Aurelia awaits orders. Type 'help' or 'resolve' at dawn.",
        inspect: "",
        level,
        hint_debt: if debt > max_hint_debt { max_hint_debt } else { debt },
        hints_used: if hints > max_hints { max_hints } else { hints },
        undos_used: if undos > max_undos { max_undos } else { undos },
        difficulty: "normal",
    }
}

stdio_init : U64 -> Model
stdio_init = init

# ---------------------------------------------------------------------------
# Deterministic AI Order Generation
# ---------------------------------------------------------------------------

generate_all_ai_orders : List(ProvinceState), Currency.Bank, List(Treaty), U64 -> { all : List(HouseOrders), rng : U64 }
generate_all_ai_orders = |provs, bank, treaties, rng0| {
    List.fold(ai_houses, { all: [], rng: rng0 }, |acc, h| {
        res = generate_house_ai_orders(h, provs, bank, treaties, acc.rng)
        {
            all: List.append(acc.all, { house: h, orders: res.orders }),
            rng: res.rng,
        }
    })
}

generate_house_ai_orders : House, List(ProvinceState), Currency.Bank, List(Treaty), U64 -> { orders : List(ProvOrder), rng : U64 }
generate_house_ai_orders = |h, provs, bank, treaties, rng0| {
    mine = owned_provinces(provs, h)
    start_budget = house_crowns(bank, h)
    res = List.fold(mine, { orders: [], rng: rng0, budget: start_budget }, |acc, p| {
        r1 = next_rng(acc.rng)
        def = match prov_def(p.id) {
            Ok(d) => d
            Err(_) => { id: p.id, slug: "", code: "", name: "", income: 0, neighbors: [], start_owner: Neutral, start_armies: 0 }
        }
        neutral_ns = List.keep_if(def.neighbors, |nid| prov_state(provs, nid).owner == Neutral)
        hostile_ns = List.keep_if(def.neighbors, |nid| {
            o = prov_state(provs, nid).owner
            target = prov_state(provs, nid)
            eff_def = target.armies + (if target.fortified { 2 } else { 0 })
            o != h and o != Neutral and !has_treaty(treaties, h, o) and eff_def < p.armies
        })
        threatened = List.any(def.neighbors, |nid| {
            o = prov_state(provs, nid).owner
            o != h and o != Neutral and !has_treaty(treaties, h, o) and prov_state(provs, nid).armies >= p.armies
        })
        order_pick = if p.armies >= 2 and List.len(neutral_ns) > 0 {
            idx = r1 % List.len(neutral_ns)
            target = List.get(neutral_ns, idx) ?? p.id
            { kind: Move(target), cost: 0 }
        } else if p.armies >= 3 and List.len(hostile_ns) > 0 and (r1 % 10) < 6 {
            idx = (r1 / 7) % List.len(hostile_ns)
            target = List.get(hostile_ns, idx) ?? p.id
            { kind: Move(target), cost: 0 }
        } else if threatened and !p.fortified and acc.budget >= fortify_cost and (r1 % 10) < 6 {
            { kind: Fortify, cost: fortify_cost }
        } else if acc.budget >= recruit_cost and (r1 % 10) < 5 {
            { kind: Recruit, cost: recruit_cost }
        } else if acc.budget >= fortify_cost and (r1 % 10) < 3 {
            { kind: Fortify, cost: fortify_cost }
        } else if List.len(def.neighbors) > 0 and (r1 % 10) < 4 {
            idx = r1 % List.len(def.neighbors)
            target = List.get(def.neighbors, idx) ?? p.id
            { kind: Support(target), cost: 0 }
        } else {
            { kind: Hold, cost: 0 }
        }
        {
            orders: List.append(acc.orders, { from: p.id, kind: order_pick.kind }),
            rng: r1,
            budget: if acc.budget >= order_pick.cost { acc.budget - order_pick.cost } else { 0 },
        }
    })
    { orders: res.orders, rng: res.rng }
}

ai_orders_for : List(HouseOrders), House -> List(ProvOrder)
ai_orders_for = |all, h| {
    match List.find_first(all, |item| item.house == h) {
        Ok(item) => item.orders
        Err(_) => []
    }
}

set_ai_orders_for : List(HouseOrders), House, List(ProvOrder) -> List(HouseOrders)
set_ai_orders_for = |all, h, orders| {
    List.map(all, |item| if item.house == h { { house: h, orders } } else { item })
}

# ---------------------------------------------------------------------------
# Player Order Placement (with immediate conserved payment/refund)
# ---------------------------------------------------------------------------

find_order : List(ProvOrder), U64 -> Try(ProvOrder, [NotFound])
find_order = |orders, from_id| List.find_first(orders, |o| o.from == from_id)

refund_order_cost : Currency.Bank, List(ProvOrder), U64 -> Currency.Bank
refund_order_cost = |bank, orders, from_id| {
    match find_order(orders, from_id) {
        Ok(old) => match old.kind {
            Fortify => transfer_safe(bank, "treasury", "aurelia", fortify_cost, "refund-fortify")
            Recruit => transfer_safe(bank, "mercenaries", "aurelia", recruit_cost, "refund-recruit")
            _ => bank
        }
        Err(_) => bank
    }
}

replace_order : List(ProvOrder), ProvOrder -> List(ProvOrder)
replace_order = |orders, next| {
    without = List.keep_if(orders, |o| o.from != next.from)
    List.append(without, next)
}

set_player_order : Model, U64, OrderKind, Str -> Model
set_player_order = |m, from_id, kind, ok_msg| {
    refunded_bank = refund_order_cost(m.bank, m.pending_orders, from_id)
    cost_res = match kind {
        Fortify => { acct: "treasury", amt: fortify_cost, memo: "fortify-${prov_slug(from_id)}" }
        Recruit => { acct: "mercenaries", amt: recruit_cost, memo: "recruit-${prov_slug(from_id)}" }
        _ => { acct: "", amt: 0, memo: "" }
    }
    if cost_res.amt > 0 and house_crowns(refunded_bank, Aurelia) < cost_res.amt {
        { ..m, notice: "Need ${cost_res.amt.to_str()} CRW (have ${house_crowns(refunded_bank, Aurelia).to_str()})." }
    } else {
        paid_bank = if cost_res.amt > 0 {
            transfer_safe(refunded_bank, "aurelia", cost_res.acct, cost_res.amt, cost_res.memo)
        } else {
            refunded_bank
        }
        next_orders = replace_order(m.pending_orders, { from: from_id, kind })
        { ..m, bank: paid_bank, pending_orders: next_orders, notice: ok_msg }
    }
}

# ---------------------------------------------------------------------------
# Power & Scoring
# ---------------------------------------------------------------------------

house_power : Model, House -> U64
house_power = |m, h| {
    provs = province_count(m.provinces, h)
    armies = army_count(m.provinces, h)
    crowns = house_crowns(m.bank, h)
    tr = treaties_count_for(m.treaties, h)
    base = provs * 100 + armies * 15 + crowns / 5 + tr * 10
    penalty = if h == Aurelia { m.betrayals * 20 } else { 0 }
    if base > penalty { base - penalty } else { 0 }
}

is_aurelia_leading : Model -> Bool
is_aurelia_leading = |m| {
    aur_pow = house_power(m, Aurelia)
    aur_provs = province_count(m.provinces, Aurelia)
    List.all(ai_houses, |h| {
        hp = house_power(m, h)
        if aur_pow > hp {
            Bool.True
        } else if aur_pow < hp {
            Bool.False
        } else {
            aur_provs >= province_count(m.provinces, h)
        }
    })
}

# Arcade score: House Power, plus a win bonus (bigger for winning early
# and at higher levels), minus hint/undo debt. Debt only ever grows
# within and across campaigns, so replay/reset/next cannot farm it away.
score_of : Model -> U64
score_of = |m| {
    win_bonus = if m.phase == "won" {
        early = if m.turn <= m.max_turns { (m.max_turns + 1 - m.turn) * 25 } else { 0 }
        500 + early + (clamp_level(m.level) - 1) * 100
    } else {
        0
    }
    gross = house_power(m, Aurelia) + win_bonus
    if gross > m.hint_debt { gross - m.hint_debt } else { 0 }
}

grade_of : Model -> Str
grade_of = |m| {
    s = score_of(m)
    if s >= 1400 { "S" }
    else if s >= 1150 { "A" }
    else if s >= 900 { "B" }
    else if s >= 650 { "C" }
    else if s >= 400 { "D" }
    else { "F" }
}

# ---------------------------------------------------------------------------
# Simultaneous Turn Order Adjudication
# ---------------------------------------------------------------------------

all_turn_orders : Model -> List(ProvOrder)
all_turn_orders = |m| {
    # Charge AI fortify/recruit costs is handled during resolve_turn so spy
    # reveals unpaid planned orders cleanly.
    ai_flat = List.fold(m.ai_orders, [], |acc, ho| List.concat(acc, ho.orders))
    combined = List.concat(m.pending_orders, ai_flat)
    List.map(m.provinces, |p| {
        match find_order(combined, p.id) {
            Ok(o) => if p.owner == Neutral { { from: p.id, kind: Hold } } else { o }
            Err(_) => { from: p.id, kind: Hold }
        }
    })
}

order_for : List(ProvOrder), U64 -> OrderKind
order_for = |orders, prov_id| {
    match find_order(orders, prov_id) {
        Ok(o) => o.kind
        Err(_) => Hold
    }
}

is_support_cut : List(ProvinceState), List(ProvOrder), U64, U64 -> Bool
is_support_cut = |provs, orders, sup_from, supported_target| {
    sup_owner = prov_state(provs, sup_from).owner
    List.any(orders, |o| {
        match o.kind {
            Move(to) => {
                att_owner = prov_state(provs, o.from).owner
                to == sup_from and
                    o.from != supported_target and
                    att_owner != Neutral and
                    att_owner != sup_owner and
                    are_adjacent(o.from, sup_from)
            }
            _ => Bool.False
        }
    })
}

support_bonus_for : List(ProvinceState), List(ProvOrder), List(Treaty), House, U64, U64 -> U64
support_bonus_for = |provs, orders, treaties, beneficiary, target, exclude_from| {
    List.count_if(orders, |o| {
        match o.kind {
            Support(sup_target) => {
                sup_owner = prov_state(provs, o.from).owner
                friendly = sup_owner == beneficiary or has_treaty(treaties, sup_owner, beneficiary)
                prov_state(provs, o.from).armies > 0 and
                    o.from != exclude_from and
                    sup_target == target and
                    friendly and
                    are_adjacent(o.from, target) and
                    !is_support_cut(provs, orders, o.from, target)
            }
            _ => Bool.False
        }
    })
}

resolve_turn : Model -> Model
resolve_turn = |m| {
    orders = all_turn_orders(m)
    old_provs = m.provinces

    # 1. Pay AI fortify/recruit costs (if affordable; otherwise downgrade to Hold)
    ai_paid = List.fold(orders, { bank: m.bank, orders: [] }, |acc, o| {
        owner = prov_state(old_provs, o.from).owner
        if owner == Aurelia or owner == Neutral {
            { bank: acc.bank, orders: List.append(acc.orders, o) }
        } else {
            match o.kind {
                Fortify =>
                    if house_crowns(acc.bank, owner) >= fortify_cost {
                        nb = transfer_safe(acc.bank, house_slug(owner), "treasury", fortify_cost, "ai-fortify-${prov_slug(o.from)}")
                        { bank: nb, orders: List.append(acc.orders, o) }
                    } else {
                        { bank: acc.bank, orders: List.append(acc.orders, { from: o.from, kind: Hold }) }
                    }
                Recruit =>
                    if house_crowns(acc.bank, owner) >= recruit_cost {
                        nb = transfer_safe(acc.bank, house_slug(owner), "mercenaries", recruit_cost, "ai-recruit-${prov_slug(o.from)}")
                        { bank: nb, orders: List.append(acc.orders, o) }
                    } else {
                        { bank: acc.bank, orders: List.append(acc.orders, { from: o.from, kind: Hold }) }
                    }
                _ => { bank: acc.bank, orders: List.append(acc.orders, o) }
            }
        }
    })
    active_orders = ai_paid.orders

    # 2. Detect betrayals (any Move into a province owned by an active treaty partner)
    betrayal_pass = List.fold(
        active_orders,
        {
            treaties: m.treaties,
            trust: m.trust,
            betrayals: m.betrayals,
            betrayal_log: m.betrayal_log,
            coalition: m.coalition,
            chat: m.chat,
            msg_seq: m.msg_seq,
            events: m.events,
        },
        |acc, o| {
            match o.kind {
                Move(to) => {
                    attacker = prov_state(old_provs, o.from).owner
                    defender = prov_state(old_provs, to).owner
                    if attacker != defender and has_treaty(acc.treaties, attacker, defender) and are_adjacent(o.from, to) {
                        note = "T${m.turn.to_str()}: ${house_name(attacker)} betrayed ${house_name(defender)} at ${prov_slug(to)}"
                        next_trust = if attacker == Aurelia {
                            dec_trust(acc.trust, defender, 45)
                        } else if defender == Aurelia {
                            dec_trust(acc.trust, attacker, 45)
                        } else {
                            acc.trust
                        }
                        next_coal = if attacker == Aurelia {
                            coalition_remove(acc.coalition, defender)
                        } else if defender == Aurelia {
                            coalition_remove(acc.coalition, attacker)
                        } else {
                            acc.coalition
                        }
                        hr = post_herald(acc.chat, m.turn, acc.msg_seq, "BETRAYAL! ${note}")
                        {
                            treaties: remove_treaty(acc.treaties, attacker, defender),
                            trust: next_trust,
                            betrayals: if attacker == Aurelia { acc.betrayals + 1 } else { acc.betrayals },
                            betrayal_log: append_betrayal(acc.betrayal_log, note),
                            coalition: next_coal,
                            chat: hr.chat,
                            msg_seq: hr.seq,
                            events: append_event(acc.events, "BETRAYAL: ${house_name(attacker)} struck ally ${house_name(defender)}!"),
                        }
                    } else {
                        acc
                    }
                }
                _ => acc
            }
        },
    )

    # Note: treaties used for support bonus reflect post-betrayal truth!
    eff_treaties = betrayal_pass.treaties

    # 3. Apply Fortify flags for combat resolution
    fort_provs = List.map(old_provs, |p| {
        is_fort = match order_for(active_orders, p.id) {
            Fortify => Bool.True
            _ => Bool.False
        }
        { ..p, fortified: is_fort }
    })

    # 4. Compute valid hostile moves & friendly transfers into every target province
    resolved = List.fold(
        realm_defs,
        { provs: fort_provs, events: betrayal_pass.events, captured: [], moved_from: [], bounce_count: 0.U64, capture_count: 0.U64 },
        |acc, target_def| {
            tid = target_def.id
            def_p = prov_state(old_provs, tid)
            def_fort_bonus = if prov_state(fort_provs, tid).fortified { 2.U64 } else { 0.U64 }
            def_sup = support_bonus_for(old_provs, active_orders, eff_treaties, def_p.owner, tid, tid)
            def_str = def_p.armies + def_fort_bonus + def_sup

            incoming_hostile = List.keep_if(active_orders, |o| {
                match o.kind {
                    Move(to) => {
                        sp = prov_state(old_provs, o.from)
                        to == tid and sp.owner != Neutral and sp.owner != def_p.owner and sp.armies > 0 and are_adjacent(o.from, tid)
                    }
                    _ => Bool.False
                }
            })

            incoming_friendly = List.keep_if(active_orders, |o| {
                match o.kind {
                    Move(to) => {
                        sp = prov_state(old_provs, o.from)
                        to == tid and sp.owner != Neutral and sp.owner == def_p.owner and sp.armies >= 2 and are_adjacent(o.from, tid)
                    }
                    _ => Bool.False
                }
            })

            if List.len(incoming_hostile) == 0 {
                # Apply any friendly reinforcements cleanly
                reinf = List.fold(incoming_friendly, { provs: acc.provs, moved_from: acc.moved_from, events: acc.events }, |racc, o| {
                    src_now = prov_state(old_provs, o.from)
                    send = src_now.armies - 1
                    src_cur = prov_state(racc.provs, o.from)
                    dst_cur = prov_state(racc.provs, tid)
                    # Avoid pulling from a province already captured this turn
                    if List.any(acc.captured, |c| c == o.from) {
                        racc
                    } else {
                        p1 = set_prov_state(racc.provs, { ..src_cur, armies: if src_cur.armies >= send { src_cur.armies - send } else { 0 } })
                        p2 = set_prov_state(p1, { ..dst_cur, armies: dst_cur.armies + send })
                        {
                            provs: p2,
                            moved_from: List.append(racc.moved_from, o.from),
                            events: append_event(racc.events, "T${m.turn.to_str()}: ${house_name(def_p.owner)} reinforced ${prov_slug(tid)} (+${send.to_str()})."),
                        }
                    }
                })
                { ..acc, provs: reinf.provs, moved_from: reinf.moved_from, events: reinf.events }
            } else {
                scored = List.map(incoming_hostile, |o| {
                    sp = prov_state(old_provs, o.from)
                    sup = support_bonus_for(old_provs, active_orders, eff_treaties, sp.owner, tid, o.from)
                    { from: o.from, owner: sp.owner, armies: sp.armies, str: sp.armies + sup }
                })
                max_att = List.fold(scored, 0.U64, |mx, s| if s.str > mx { s.str } else { mx })
                winners = List.keep_if(scored, |s| s.str == max_att)
                if List.len(winners) >= 2 {
                    {
                        ..acc,
                        bounce_count: acc.bounce_count + 1,
                        events: append_event(acc.events, "T${m.turn.to_str()}: Bounce standoff at ${prov_slug(tid)} (str ${max_att.to_str()})."),
                    }
                } else {
                    match List.first(winners) {
                        Err(_) => acc
                        Ok(w) => {
                            if w.str > def_str {
                                send = if w.armies >= 2 { w.armies - 1 } else { 1 }
                                src_cur = prov_state(acc.provs, w.from)
                                p1 = set_prov_state(acc.provs, { ..src_cur, armies: if src_cur.armies >= send { src_cur.armies - send } else { 0 } })
                                p2 = set_prov_state(p1, { id: tid, owner: w.owner, armies: send, fortified: Bool.False })
                                {
                                    provs: p2,
                                    events: append_event(acc.events, "T${m.turn.to_str()}: ${house_name(w.owner)} captured ${prov_slug(tid)} (${w.str.to_str()}v${def_str.to_str()})."),
                                    captured: List.append(acc.captured, tid),
                                    moved_from: List.append(acc.moved_from, w.from),
                                    bounce_count: acc.bounce_count,
                                    capture_count: acc.capture_count + 1,
                                }
                            } else {
                                {
                                    ..acc,
                                    bounce_count: acc.bounce_count + 1,
                                    events: append_event(acc.events, "T${m.turn.to_str()}: ${house_name(def_p.owner)} held ${prov_slug(tid)} (${def_str.to_str()}v${w.str.to_str()})."),
                                }
                            }
                        }
                    }
                }
            }
        },
    )

    # 5. Apply Recruit (+1 army) on non-captured provinces, and clear Fortify flags
    after_recruit = List.map(resolved.provs, |p| {
        was_captured = List.any(resolved.captured, |cid| cid == p.id)
        rec_bonus = if !was_captured {
            match order_for(active_orders, p.id) {
                Recruit => 1.U64
                _ => 0.U64
            }
        } else {
            0.U64
        }
        { ..p, armies: p.armies + rec_bonus, fortified: Bool.False }
    })

    # 6. Collect taxes from treasury -> each owning House (strictly conserved)
    taxed_bank = List.fold(realm_defs, ai_paid.bank, |b, d| {
        owner = prov_state(after_recruit, d.id).owner
        if owner == Neutral {
            b
        } else if treasury_crowns(b) >= d.income {
            transfer_safe(b, "treasury", house_slug(owner), d.income, "tax-t${m.turn.to_str()}-${d.slug}")
        } else {
            b
        }
    })

    # 7. Victory / Defeat / Turn 12 check
    aur_provs = province_count(after_recruit, Aurelia)
    ai_won = List.any(ai_houses, |h| province_count(after_recruit, h) >= win_province_target)
    next_turn = m.turn + 1

    interim = {
        ..m,
        turn: next_turn,
        provinces: after_recruit,
        pending_orders: [],
        intel: [],
        msg_trust_turn: [],
        treaties: betrayal_pass.treaties,
        trust: betrayal_pass.trust,
        betrayals: betrayal_pass.betrayals,
        betrayal_log: betrayal_pass.betrayal_log,
        coalition: betrayal_pass.coalition,
        chat: betrayal_pass.chat,
        msg_seq: betrayal_pass.msg_seq,
        bank: taxed_bank,
        events: resolved.events,
    }

    next_phase = if aur_provs >= win_province_target {
        "won"
    } else if aur_provs == 0 or ai_won {
        "lost"
    } else if next_turn > m.max_turns {
        if is_aurelia_leading(interim) { "won" } else { "lost" }
    } else {
        "playing"
    }

    gen = generate_all_ai_orders(after_recruit, taxed_bank, betrayal_pass.treaties, m.rng)
    end_msg = if next_phase == "won" {
        "VICTORY at dawn! House Aurelia claims the realm (provinces ${aur_provs.to_str()})."
    } else if next_phase == "lost" {
        "DEFEAT at dawn! A rival House eclipses Aurelia (provinces ${aur_provs.to_str()})."
    } else {
        "Dawn of Turn ${next_turn.to_str()}: ${resolved.capture_count.to_str()} captured, ${resolved.bounce_count.to_str()} bounced. Taxes paid."
    }
    hr_final = post_herald(interim.chat, next_turn, interim.msg_seq, end_msg)

    {
        ..interim,
        rng: gen.rng,
        ai_orders: gen.all,
        phase: next_phase,
        chat: hr_final.chat,
        msg_seq: hr_final.seq,
        events: append_event(interim.events, end_msg),
        notice: end_msg,
    }
}

# ---------------------------------------------------------------------------
# Update & Command Dispatch
# ---------------------------------------------------------------------------

record_cmd : Model, Str -> Model
record_cmd = |m, cmd| {
    if List.len(m.command_log) >= max_command_log {
        m
    } else {
        { ..m, command_log: List.append(m.command_log, cmd) }
    }
}

# Every alias/case variant is rewritten to one canonical command BEFORE
# dispatch and BEFORE the tape records it, so snapshots only ever hold
# canonical commands and replay byte-for-byte. Province/house arguments
# canonicalise to slugs (SOL -> solace, b -> bramble); a msg body keeps
# its case. Extra words are preserved so dispatch can reject them.
canonical_cmd : Str -> Str
canonical_cmd = |raw| {
    cleaned = sanitize_cmd_text(raw)
    parts_raw = List.keep_if(Str.split_on(cleaned, " "), |p| p != "")
    parts = List.map(parts_raw, RocText.lowercase)
    verb0 = List.first(parts) ?? ""
    verb = match verb0 {
        "m" => "move"
        "sup" => "support"
        "s" => "support"
        "fort" => "fortify"
        "rec" => "recruit"
        "ally" => "treaty"
        "send" => "msg"
        "dawn" => "resolve"
        "end" => "resolve"
        "?" => "help"
        "legend" => "map"
        "chat" => "social"
        "inbox" => "social"
        "rematch" => "next"
        _ => verb0
    }
    prov_arg = |s| match parse_province(s) {
        Ok(id) => prov_slug(id)
        Err(_) => s
    }
    house_arg = |s| match parse_house(s) {
        Ok(h) => house_slug(h)
        Err(_) => s
    }
    rest = List.drop_first(parts, 1)
    if verb == "move" or verb == "support" or verb == "fortify" or verb == "recruit" or verb == "hold" {
        Str.join_with(List.prepend(List.map(rest, prov_arg), verb), " ")
    } else if verb == "treaty" or verb == "break" or verb == "spy" {
        Str.join_with(List.prepend(List.map(rest, house_arg), verb), " ")
    } else if verb == "msg" and List.len(parts) >= 2 {
        body = Str.join_with(List.drop_first(parts_raw, 2), " ")
        if body == "" {
            "msg ${house_arg(List.get(parts, 1) ?? "")}"
        } else {
            "msg ${house_arg(List.get(parts, 1) ?? "")} ${body}"
        }
    } else {
        Str.join_with(List.prepend(rest, verb), " ")
    }
}

usage_for : Str -> Str
usage_for = |verb| match verb {
    "move" => "move <from> <to>"
    "support" => "support <from> <target>"
    "fortify" => "fortify <prov>"
    "recruit" => "recruit <prov>"
    "hold" => "hold <prov>"
    "treaty" => "treaty <house>"
    "break" => "break <house>"
    "spy" => "spy <house>"
    "msg" => "msg <house> <text>"
    "seed" => "seed <non-negative integer>"
    _ => verb
}

# Maximum word count per verb (msg text is unbounded; unknown verbs get
# the unknown-command notice regardless of length).
max_words_for : Str -> U64
max_words_for = |verb| match verb {
    "move" => 3
    "support" => 3
    "seed" => 2
    "fortify" => 2
    "recruit" => 2
    "hold" => 2
    "treaty" => 2
    "break" => 2
    "spy" => 2
    "msg" => 999
    "resolve" => 1
    "hint" => 1
    "help" => 1
    "map" => 1
    "orders" => 1
    "audit" => 1
    "graph" => 1
    "social" => 1
    "records" => 1
    "next" => 1
    "reset" => 1
    "undo" => 1
    _ => 999
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
        }
    } else {
        { ..id_cohort_base_update(m, pid, raw), difficulty: m.difficulty }
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, _player_idx, raw_line| {
    cmd = canonical_cmd(raw_line)
    parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
    verb = List.first(parts) ?? ""
    if cmd == "" {
        { ..m, inspect: "", notice: "Empty command. Type 'help' for commands, 'resolve' at dawn." }
    } else if cmd == "reset" {
        # Restart preserves setup (seed + level) and carried debt.
        fresh = init_campaign(m.seed, m.level, m.hint_debt, 0, 0)
        { ..fresh, notice: "Campaign reset (seed ${m.seed.to_str()}, Lv${m.level.to_str()}, debt ${m.hint_debt.to_str()} kept)." }
    } else if verb == "seed" and List.len(parts) == 2 {
        match RocText.canonical_u64(List.get(parts, 1) ?? "") {
            Ok(n) => {
                fresh = init_campaign(n, m.level, m.hint_debt, 0, 0)
                { ..fresh, notice: "Seeded new campaign, seed ${fresh.seed.to_str()} (Lv${m.level.to_str()}, debt ${m.hint_debt.to_str()} kept)." }
            }
            Err(_) => record_cmd({ ..m, inspect: "", notice: "Usage: seed <non-negative integer>" }, cmd)
        }
    } else if cmd == "next" and m.phase != "playing" {
        # Rematch is a canonical restart like reset/seed: NOT taped, so
        # replay can never resurrect the finished game. A win escalates
        # (next seed, level+1: richer rivals, fewer turns); a loss
        # retries the same seed one level easier. Debt always carries.
        if m.phase == "won" {
            next_level = clamp_level(m.level + 1)
            fresh = init_campaign(m.seed + 1, next_level, m.hint_debt, 0, 0)
            { ..fresh, notice: "Rematch: seed ${fresh.seed.to_str()}, Lv${next_level.to_str()} (harder). Debt ${m.hint_debt.to_str()} kept." }
        } else {
            next_level = if m.level > 1 { m.level - 1 } else { 1 }
            fresh = init_campaign(m.seed, next_level, m.hint_debt, 0, 0)
            { ..fresh, notice: "Retry: seed ${fresh.seed.to_str()}, Lv${next_level.to_str()} (easier). Debt ${m.hint_debt.to_str()} kept." }
        }
    } else if cmd == "undo" {
        cmd_undo(m)
    } else if List.len(m.command_log) >= max_command_log {
        { ..m, notice: "Command tape full (${max_command_log.to_str()}). Type 'reset' or 'seed <n>' for a new campaign." }
    } else {
        record_cmd(dispatch(m, cmd), cmd)
    }
}

# Undo pops the last taped command and replays the truncated tape from
# the campaign setup. Capped per campaign and adds score debt; the debt
# and hint count of the undone state are kept, so undoing a hint never
# refunds it. Undo itself is not taped (the snapshot suffix carries the
# undo count and debt), so the undone state restores exactly.
cmd_undo : Model -> Model
cmd_undo = |m| {
    if m.undos_used >= max_undos {
        { ..m, inspect: "", notice: "Undo cap reached (${max_undos.to_str()}/${max_undos.to_str()}). No more undos this campaign." }
    } else {
        match List.last(m.command_log) {
            Err(_) => { ..m, inspect: "", notice: "Nothing to undo yet. Type 'help' for commands." }
            Ok(last_cmd) => {
                replayed = play(init_campaign(m.seed, m.level, 0, 0, 0), List.drop_last(m.command_log, 1))
                next_debt = m.hint_debt + undo_debt_cost
                capped_debt = if next_debt > max_hint_debt { max_hint_debt } else { next_debt }
                {
                    ..replayed,
                    hint_debt: if replayed.hint_debt > capped_debt { replayed.hint_debt } else { capped_debt },
                    hints_used: if replayed.hints_used > m.hints_used { replayed.hints_used } else { m.hints_used },
                    undos_used: m.undos_used + 1,
                    notice: "Undid '${last_cmd}' (+${undo_debt_cost.to_str()} debt, undo ${(m.undos_used + 1).to_str()}/${max_undos.to_str()}).",
                }
            }
        }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |m, line| {
    if canonical_cmd(line) == "records" {
        { ..m, inspect: "records" }
    } else {
        update(m, 1, line)
    }
}

# Concrete, state-derived suggestion. Pure: reads the model only, so the
# taped "hint" command replays to the identical notice. Hints are capped
# and debt-costly (see dispatch), never a free oracle.
hint_text : Model -> Str
hint_text = |m| {
    if m.phase != "playing" {
        "Hint: game over - type 'next' for a rematch."
    } else {
        # Best un-ordered winning attack: full armies vs target armies
        # (adjudication str), never into a treaty partner, neutrals and
        # rich provinces preferred.
        best = List.fold(realm_defs, { from: 0.U64, to: 0.U64, score: 0.U64 }, |acc, d| {
            src = prov_state(m.provinces, d.id)
            if src.owner != Aurelia or src.armies < 2 or List.any(m.pending_orders, |o| o.from == d.id) {
                acc
            } else {
                List.fold(d.neighbors, acc, |a2, nid| {
                    tgt = prov_state(m.provinces, nid)
                    income = match prov_def(nid) {
                        Ok(td) => td.income
                        Err(_) => 0
                    }
                    score = income + (if tgt.owner == Neutral { 40 } else { 0 })
                    if tgt.owner != Aurelia and !has_treaty(m.treaties, Aurelia, tgt.owner) and src.armies > tgt.armies and score > a2.score {
                        { from: d.id, to: nid, score }
                    } else {
                        a2
                    }
                })
            }
        })
        weakest = List.fold(m.provinces, { id: 0.U64, armies: 999.U64 }, |acc, p| {
            if p.owner == Aurelia and p.armies < acc.armies { { id: p.id, armies: p.armies } } else { acc }
        })
        if best.score > 0 {
            att = prov_state(m.provinces, best.from).armies
            dfn = prov_state(m.provinces, best.to).armies
            "Hint: move ${prov_slug(best.from)} ${prov_slug(best.to)} (${att.to_str()}v${dfn.to_str()}), then resolve."
        } else if List.len(m.pending_orders) > 0 {
            "Hint: ${List.len(m.pending_orders).to_str()} order(s) queued - orders to review, resolve at dawn."
        } else if house_crowns(m.bank, Aurelia) >= recruit_cost and province_count(m.provinces, Aurelia) > 0 {
            "Hint: recruit ${prov_slug(weakest.id)} (${recruit_cost.to_str()} CRW), then resolve."
        } else {
            "Hint: treaty <house> for safety, then resolve."
        }
    }
}

dispatch : Model, Str -> Model
dispatch = |m, cmd| {
    parts = List.keep_if(Str.split_on(cmd, " "), |p| p != "")
    verb = List.first(parts) ?? ""
    arg1 = List.get(parts, 1) ?? ""
    arg2 = List.get(parts, 2) ?? ""
    if List.len(parts) > max_words_for(verb) {
        # Extra words never act: reject with the usage, state untouched.
        { ..m, inspect: "", notice: "Too many words. Usage: ${usage_for(verb)}" }
    } else if cmd == "hint" {
        if m.phase != "playing" {
            { ..m, inspect: "", notice: hint_text(m) }
        } else if m.hints_used >= max_hints {
            { ..m, inspect: "", notice: "Hint cap reached (${max_hints.to_str()}/${max_hints.to_str()}, debt ${m.hint_debt.to_str()}). No more hints." }
        } else {
            next_debt = m.hint_debt + hint_debt_cost
            capped_debt = if next_debt > max_hint_debt { max_hint_debt } else { next_debt }
            {
                ..m,
                inspect: "",
                hints_used: m.hints_used + 1,
                hint_debt: capped_debt,
                notice: "${hint_text(m)} [hint ${(m.hints_used + 1).to_str()}/${max_hints.to_str()}, debt ${capped_debt.to_str()}]",
            }
        }
    } else if cmd == "next" {
        # Finished games are intercepted in update (canonical restart);
        # reaching dispatch means the campaign is still playing.
        { ..m, inspect: "", notice: "'next' starts a rematch only after game over (now T${m.turn.to_str()}/${m.max_turns.to_str()})." }
    } else if cmd == "help" {
        { ..m, inspect: if m.inspect == "help" { "" } else { "help" } }
    } else if cmd == "map" {
        { ..m, inspect: if m.inspect == "legend" { "" } else { "legend" } }
    } else if cmd == "orders" {
        { ..m, inspect: if m.inspect == "orders" { "" } else { "orders" } }
    } else if cmd == "audit" {
        { ..m, inspect: if m.inspect == "audit" { "" } else { "audit" } }
    } else if cmd == "graph" {
        { ..m, inspect: if m.inspect == "graph" { "" } else { "graph" } }
    } else if cmd == "social" {
        { ..m, inspect: if m.inspect == "social" { "" } else { "social" } }
    } else if cmd == "records" {
        { ..m, inspect: if m.inspect == "records" { "" } else { "records" } }
    } else if verb == "reset" or verb == "undo" or verb == "seed" {
        # Exact reset/undo/seed <n> are intercepted in update; anything
        # reaching here is malformed and must never wipe or act.
        { ..m, inspect: "", notice: "Usage: ${usage_for(verb)}" }
    } else if m.phase != "playing" {
        { ..m, inspect: "", notice: "Game over (${m.phase}). Type 'next' for a rematch, 'reset', or 'records'." }
    } else {
        base = { ..m, inspect: "" }
        match verb {
            "move" => cmd_move(base, arg1, arg2)
            "support" => cmd_support(base, arg1, arg2)
            "fortify" => cmd_fortify(base, arg1)
            "recruit" => cmd_recruit(base, arg1)
            "hold" => cmd_hold(base, arg1)
            "treaty" => cmd_treaty(base, arg1)
            "break" => cmd_break(base, arg1)
            "spy" => cmd_spy(base, arg1)
            "msg" => cmd_msg(base, arg1, Str.join_with(List.drop_first(parts, 2), " "))
            "resolve" => resolve_turn(base)
            _ => { ..base, notice: "Unknown command '${verb}'. Type 'help'." }
        }
    }
}

cmd_move : Model, Str, Str -> Model
cmd_move = |m, from_raw, to_raw| {
    match (parse_province(from_raw), parse_province(to_raw)) {
        (Ok(fid), Ok(tid)) => {
            fp = prov_state(m.provinces, fid)
            if fp.owner != Aurelia {
                { ..m, notice: "You do not control ${prov_slug(fid)}." }
            } else if !are_adjacent(fid, tid) {
                { ..m, notice: "${prov_slug(fid)} is not adjacent to ${prov_slug(tid)}." }
            } else if fp.armies == 0 {
                { ..m, notice: "No armies stationed in ${prov_slug(fid)}." }
            } else {
                warn = if has_treaty(m.treaties, Aurelia, prov_state(m.provinces, tid).owner) {
                    " [BETRAYAL WARNING]"
                } else {
                    ""
                }
                set_player_order(m, fid, Move(tid), "Order set: move ${prov_slug(fid)} -> ${prov_slug(tid)}${warn}.")
            }
        }
        _ => { ..m, notice: "Usage: move <from> <to> (see 'map' for provinces)." }
    }
}

cmd_support : Model, Str, Str -> Model
cmd_support = |m, from_raw, target_raw| {
    match (parse_province(from_raw), parse_province(target_raw)) {
        (Ok(fid), Ok(tid)) => {
            if prov_state(m.provinces, fid).owner != Aurelia {
                { ..m, notice: "You do not control ${prov_slug(fid)}." }
            } else if !are_adjacent(fid, tid) {
                { ..m, notice: "${prov_slug(fid)} is not adjacent to ${prov_slug(tid)}." }
            } else {
                set_player_order(m, fid, Support(tid), "Order set: support ${prov_slug(fid)} -> ${prov_slug(tid)}.")
            }
        }
        _ => { ..m, notice: "Usage: support <from> <target> (adjacent provinces)." }
    }
}

cmd_fortify : Model, Str -> Model
cmd_fortify = |m, prov_raw| {
    match parse_province(prov_raw) {
        Ok(pid) => {
            if prov_state(m.provinces, pid).owner != Aurelia {
                { ..m, notice: "You do not control ${prov_slug(pid)}." }
            } else {
                set_player_order(m, pid, Fortify, "Order set: fortify ${prov_slug(pid)} (+2 DEF, ${fortify_cost.to_str()} CRW).")
            }
        }
        Err(_) => { ..m, notice: "Usage: fortify <prov> (${fortify_cost.to_str()} CRW)." }
    }
}

cmd_recruit : Model, Str -> Model
cmd_recruit = |m, prov_raw| {
    match parse_province(prov_raw) {
        Ok(pid) => {
            if prov_state(m.provinces, pid).owner != Aurelia {
                { ..m, notice: "You do not control ${prov_slug(pid)}." }
            } else {
                set_player_order(m, pid, Recruit, "Order set: recruit ${prov_slug(pid)} (+1 army, ${recruit_cost.to_str()} CRW).")
            }
        }
        Err(_) => { ..m, notice: "Usage: recruit <prov> (${recruit_cost.to_str()} CRW)." }
    }
}

cmd_hold : Model, Str -> Model
cmd_hold = |m, prov_raw| {
    match parse_province(prov_raw) {
        Ok(pid) => {
            if prov_state(m.provinces, pid).owner != Aurelia {
                { ..m, notice: "You do not control ${prov_slug(pid)}." }
            } else {
                set_player_order(m, pid, Hold, "Order set: hold ${prov_slug(pid)}.")
            }
        }
        Err(_) => { ..m, notice: "Usage: hold <prov>." }
    }
}

cmd_treaty : Model, Str -> Model
cmd_treaty = |m, house_raw| {
    match parse_house(house_raw) {
        Ok(Aurelia) => { ..m, notice: "Cannot sign a treaty with your own House." }
        Ok(Neutral) => { ..m, notice: "Neutral lands cannot sign treaties." }
        Ok(h) => {
            if has_treaty(m.treaties, Aurelia, h) {
                { ..m, notice: "Treaty with ${house_name(h)} is already active." }
            } else if List.len(List.keep_if(m.treaties, |t| t.a == Aurelia or t.b == Aurelia)) >= 2 {
                { ..m, notice: "Aurelia can hold at most 2 treaties. Break one first." }
            } else {
                t = trust_of(m.trust, h)
                if t < 40 {
                    { ..m, notice: "${house_name(h)} refuses treaty (trust ${t.to_str()}/100 < 40)." }
                } else {
                    next_treaties = add_treaty(m.treaties, Aurelia, h)
                    # A treaty signed today binds today's orders: planned
                    # attacks on Aurelia stand down instead of betraying.
                    patched_orders = List.map(ai_orders_for(m.ai_orders, h), |o| match o.kind {
                        Move(to) =>
                            if prov_state(m.provinces, to).owner == Aurelia {
                                { from: o.from, kind: Hold }
                            } else {
                                o
                            }
                        _ => o
                    })
                    next_coal = coalition_add(m.coalition, h)
                    dm = post_chat_dm(m.chat, m.turn, m.msg_seq, Aurelia, h, "Sealed non-aggression treaty.")
                    {
                        ..m,
                        treaties: next_treaties,
                        ai_orders: set_ai_orders_for(m.ai_orders, h, patched_orders),
                        trust: inc_trust(m.trust, h, 5),
                        coalition: next_coal,
                        chat: dm.chat,
                        msg_seq: dm.seq,
                        events: append_event(m.events, "T${m.turn.to_str()}: Treaty signed with House ${house_name(h)}."),
                        notice: "Treaty signed with House ${house_name(h)} (trust ${(if t + 5 > 100 { 100 } else { t + 5 }).to_str()}).",
                    }
                }
            }
        }
        Err(_) => { ..m, notice: "Usage: treaty <bramble|cipher|dusk|ember>." }
    }
}

cmd_break : Model, Str -> Model
cmd_break = |m, house_raw| {
    match parse_house(house_raw) {
        Ok(h) => {
            if !has_treaty(m.treaties, Aurelia, h) {
                { ..m, notice: "No active treaty with ${house_name(h)}." }
            } else {
                dm = post_chat_dm(m.chat, m.turn, m.msg_seq, Aurelia, h, "Formally dissolving our treaty.")
                next_treaties = remove_treaty(m.treaties, Aurelia, h)
                regen = generate_house_ai_orders(h, m.provinces, m.bank, next_treaties, m.rng)
                {
                    ..m,
                    rng: regen.rng,
                    ai_orders: set_ai_orders_for(m.ai_orders, h, regen.orders),
                    treaties: next_treaties,
                    trust: dec_trust(m.trust, h, 25),
                    coalition: coalition_remove(m.coalition, h),
                    chat: dm.chat,
                    msg_seq: dm.seq,
                    events: append_event(m.events, "T${m.turn.to_str()}: Treaty broken with House ${house_name(h)}."),
                    notice: "Treaty with ${house_name(h)} formally dissolved (-25 trust).",
                }
            }
        }
        Err(_) => { ..m, notice: "Usage: break <bramble|cipher|dusk|ember>." }
    }
}

cmd_spy : Model, Str -> Model
cmd_spy = |m, house_raw| {
    match parse_house(house_raw) {
        Ok(Aurelia) => { ..m, notice: "You cannot spy on your own House." }
        Ok(Neutral) => { ..m, notice: "Neutral lands have no court to infiltrate." }
        Ok(h) => {
            if List.any(m.intel, |i| i.house == h) {
                { ..m, notice: "Spy guild already reported on ${house_name(h)} this turn." }
            } else if house_crowns(m.bank, Aurelia) < spy_cost {
                { ..m, notice: "Need ${spy_cost.to_str()} CRW for spy guild (have ${house_crowns(m.bank, Aurelia).to_str()})." }
            } else {
                paid_bank = transfer_safe(m.bank, "aurelia", "spy_guild", spy_cost, "spy-${house_slug(h)}-t${m.turn.to_str()}")
                r1 = next_rng(m.rng)
                risk = (r1 % 60) + 15 # 15%..74% sabotage risk metric
                target_orders = ai_orders_for(m.ai_orders, h)
                # Deterministic sabotage when risk >= 55 and target has a non-Hold order
                non_hold = List.keep_if(target_orders, |o| o.kind != Hold)
                sab_res = if risk >= 55 and List.len(non_hold) > 0 {
                    victim_o = List.get(non_hold, r1 % List.len(non_hold)) ?? { from: 0, kind: Hold }
                    patched = List.map(target_orders, |o| if o.from == victim_o.from { { from: o.from, kind: Hold } } else { o })
                    {
                        ai_orders: set_ai_orders_for(m.ai_orders, h, patched),
                        sab: "sabotaged ${format_order(victim_o)}",
                        shown: target_orders,
                    }
                } else {
                    { ai_orders: m.ai_orders, sab: "none", shown: target_orders }
                }
                entry = { house: h, orders: sab_res.shown, sabotage_risk: risk, sabotaged: sab_res.sab }
                next_intel = List.append(List.keep_if(m.intel, |i| i.house != h), entry)
                summary = if List.len(sab_res.shown) == 0 {
                    "no orders"
                } else {
                    truncate_str(Str.join_with(List.map(sab_res.shown, format_order), ", "), 38)
                }
                {
                    ..m,
                    rng: r1,
                    bank: paid_bank,
                    ai_orders: sab_res.ai_orders,
                    intel: next_intel,
                    events: append_event(m.events, "T${m.turn.to_str()}: Spied on ${house_name(h)} (risk ${risk.to_str()}%)."),
                    notice: "Spy ${house_name(h)} (${risk.to_str()}%): ${summary}",
                }
            }
        }
        Err(_) => { ..m, notice: "Usage: spy <bramble|cipher|dusk|ember> (${spy_cost.to_str()} CRW)." }
    }
}

cmd_msg : Model, Str, Str -> Model
cmd_msg = |m, house_raw, raw_body| {
    body = truncate_str(Str.trim(raw_body), 60)
    match parse_house(house_raw) {
        Ok(Aurelia) => { ..m, notice: "Cannot dispatch a message to your own House." }
        Ok(Neutral) => { ..m, notice: "Neutral lands have no envoy." }
        Ok(h) => {
            if body == "" {
                { ..m, notice: "Usage: msg <house> <text>" }
            } else {
                res = post_chat_dm(m.chat, m.turn, m.msg_seq, Aurelia, h, body)
                if res.ok {
                    # Diplomatic courtesy grants +2 trust once per house
                    # per turn (capped 100); spam earns nothing.
                    already = List.any(m.msg_trust_turn, |x| x == h)
                    {
                        ..m,
                        chat: res.chat,
                        msg_seq: res.seq,
                        trust: if already { m.trust } else { inc_trust(m.trust, h, 2) },
                        msg_trust_turn: if already { m.msg_trust_turn } else { List.append(m.msg_trust_turn, h) },
                        events: append_event(m.events, "T${m.turn.to_str()}: Dispatch sent to ${house_name(h)}."),
                        notice: "Dispatch sent to ${house_name(h)}: \"${truncate_str(body, 36)}\"",
                    }
                } else {
                    { ..m, notice: "Dispatch rejected by diplomatic courier." }
                }
            }
        }
        Err(_) => { ..m, notice: "Usage: msg <bramble|cipher|dusk|ember> <text>" }
    }
}

# ---------------------------------------------------------------------------
# Views & Layout (strictly escape-free ASCII, every line <= 78 cols)
# ---------------------------------------------------------------------------

view : Model -> Str
view = |m| {
    if m.inspect == "records" {
        records(m)
    } else if m.inspect == "help" {
        view_help(m)
    } else if m.inspect == "legend" {
        view_legend(m)
    } else if m.inspect == "orders" {
        view_orders(m)
    } else if m.inspect == "audit" {
        view_audit(m)
    } else if m.inspect == "graph" {
        view_graph(m)
    } else if m.inspect == "social" {
        view_social(m)
    } else {
        view_main(m)
    }
}

stdio_view : Model -> Str
stdio_view = |m| if m.inspect == "records" { records(m) } else { view(m) }

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

wants : Model -> Str
wants = |_m| "{}"

cell_lbl : Model, U64 -> Str
cell_lbl = |m, id| {
    p = prov_state(m.provinces, id)
    "${prov_code(id)}:${house_tag(p.owner)}${p.armies.to_str()}"
}

status_header : Model -> Str
status_header = |m| {
    ok = if Currency.conserved(m.bank) { "OK" } else { "ERR" }
    aur_p = province_count(m.provinces, Aurelia)
    aur_a = army_count(m.provinces, Aurelia)
    aur_c = house_crowns(m.bank, Aurelia)
    l1 = "=== DIPLOMACY AT DAWN === T${m.turn.to_str()}/${m.max_turns.to_str()} | ${m.phase} | Ledger:${ok}"
    l2 = "Aurelia: Prov ${aur_p.to_str()}/7 | Army ${aur_a.to_str()} | ${aur_c.to_str()} CRW | Score ${score_of(m).to_str()} ${grade_of(m)} | Lv${m.level.to_str()}"
    hints_left = if m.hints_used >= max_hints { 0 } else { max_hints - m.hints_used }
    undos_left = if m.undos_used >= max_undos { 0 } else { max_undos - m.undos_used }
    l3 = "Debt ${m.hint_debt.to_str()} | Hints left ${hints_left.to_str()} | Undos left ${undos_left.to_str()} | Betray:${m.betrayals.to_str()}"
    "${l1}\n${l2}\n${l3}"
}

# State-aware default-controls deck: every label works verbatim typed
# (the deck sends the label text), in both phases.
buttons_line : Model -> Str
buttons_line = |m| {
    if m.phase == "playing" {
        "Buttons: [resolve] [orders] [map] [hint] [help]"
    } else {
        "Buttons: [next] [reset] [records] [help]"
    }
}

goal_line : Model -> Str
goal_line = |m| {
    aur_p = province_count(m.provinces, Aurelia)
    rival = List.fold(ai_houses, { house: Bramble, count: 0.U64 }, |acc, h| {
        c = province_count(m.provinces, h)
        if c > acc.count { { house: h, count: c } } else { acc }
    })
    if m.phase != "playing" {
        "GOAL: campaign ${m.phase} (Score ${score_of(m).to_str()} ${grade_of(m)}) - 'next' rematches, 'reset' retries."
    } else if rival.count >= 5 {
        "DANGER: ${house_name(rival.house)} holds ${rival.count.to_str()}/7 - stop them this dawn! You ${aur_p.to_str()}/7, turn ${m.turn.to_str()}/${m.max_turns.to_str()}."
    } else if aur_p <= 1 and m.turn > 1 {
        "DANGER: Aurelia holds ${aur_p.to_str()}/7 - lose the last province and fall!"
    } else if m.turn >= m.max_turns {
        "DANGER FINAL TURN: reach 7 (you ${aur_p.to_str()}/7) or lead power after dawn!"
    } else {
        "GOAL: 7 prov (you ${aur_p.to_str()}/7) or lead power after T${m.max_turns.to_str()} | Best rival ${house_name(rival.house)} ${rival.count.to_str()}/7"
    }
}

view_main : Model -> Str
view_main = |m| {
    header = status_header(m)
    tr_str = if List.len(m.treaties) == 0 {
        "none"
    } else {
        Str.join_with(List.map(m.treaties, |t| "${house_tag(t.a)}-${house_tag(t.b)}"), ",")
    }
    house_row = Str.join_with(
        List.map(all_houses, |h| "${house_tag(h)}:${province_count(m.provinces, h).to_str()}p/${army_count(m.provinces, h).to_str()}a"),
        " ",
    )
    map_lines = [
        "+--------------------------------------------------------------------+",
        "| [${cell_lbl(m, 0)}]---[${cell_lbl(m, 1)}]---[${cell_lbl(m, 5)}]---[${cell_lbl(m, 4)}]                      |",
        "|   |  \\         \\         /          /  \\                           |",
        "| [${cell_lbl(m, 3)}]   [${cell_lbl(m, 11)}]---[${cell_lbl(m, 10)}]-------+   [${cell_lbl(m, 9)}]                     |",
        "|   |        |         |   \\          /  |                           |",
        "| [${cell_lbl(m, 2)}]------+       [${cell_lbl(m, 6)}]--[${cell_lbl(m, 8)}]  |                           |",
        "|    \\---------------[${cell_lbl(m, 7)}]-----------/                           |",
        "+--------------------------------------------------------------------+",
        "Houses: ${house_row} | Treaties: ${tr_str}",
        "Pending: ${List.len(m.pending_orders).to_str()} ord | Intel: ${List.len(m.intel).to_str()} | Dispatches: ${List.len(m.chat.messages).to_str()}",
        goal_line(m),
        "> ${truncate_str(m.notice, 74)}",
        "Log: ${truncate_str(List.get(m.events, if List.len(m.events) >= 2 { List.len(m.events) - 2 } else { 0 }) ?? "", 72)}",
        "     ${truncate_str(List.last(m.events) ?? "", 72)}",
        buttons_line(m),
    ]
    Str.join_with(List.prepend(map_lines, header), "\n")
}

view_orders : Model -> Str
view_orders = |m| {
    ord_lines = if List.len(m.pending_orders) == 0 {
        ["  (none queued - all provinces hold)"]
    } else {
        List.map(m.pending_orders, |o| "  * ${truncate_str(format_order(o), 68)}")
    }
    intel_lines = if List.len(m.intel) == 0 {
        ["  (no spy reports this turn)"]
    } else {
        List.map(m.intel, |i| {
            os = truncate_str(Str.join_with(List.map(i.orders, format_order), "; "), 40)
            sab = if i.sabotaged == "none" { "" } else { " (${i.sabotaged})" }
            truncate_str("  [${house_name(i.house)} risk ${i.sabotage_risk.to_str()}%] ${os}${sab}", 76)
        })
    }
    tr_lines = if List.len(m.treaties) == 0 {
        ["  (no active treaties)"]
    } else {
        List.map(m.treaties, |t| "  ${house_name(t.a)} <-> ${house_name(t.b)}")
    }
    lines = List.concat(
        List.concat([status_header(m), "--- PENDING ORDERS ---"], ord_lines),
        List.concat(
            ["--- ACTIVE TREATIES ---"],
            List.concat(tr_lines, List.concat(["--- ESPIONAGE INTEL ---"], intel_lines)),
        ),
    )
    Str.join_with(List.concat(lines, ["Type 'orders' to close.", buttons_line(m)]), "\n")
}

view_audit : Model -> Str
view_audit = |m| {
    ok = if Currency.conserved(m.bank) { "OK" } else { "ERR" }
    live = match Currency.total_supply(m.bank, currency_code) {
        Ok(v) => v.to_str()
        Err(_) => "ERR"
    }
    minted = Currency.total_minted(m.bank, currency_code).to_str()
    burned = Currency.total_burned(m.bank, currency_code).to_str()
    lines = [
        status_header(m),
        "--- CRW TREASURY AUDIT (id-economy) ---",
        "Supply: live=${live} minted=${minted} burned=${burned} [${ok}]",
        "Ledger entries: ${List.len(Currency.ledger_entries(m.bank)).to_str()}",
        "  treasury    : ${treasury_crowns(m.bank).to_str()} CRW",
        "  aurelia     : ${house_crowns(m.bank, Aurelia).to_str()} CRW",
        "  bramble     : ${house_crowns(m.bank, Bramble).to_str()} CRW",
        "  cipher      : ${house_crowns(m.bank, Cipher).to_str()} CRW",
        "  dusk        : ${house_crowns(m.bank, Dusk).to_str()} CRW",
        "  ember       : ${house_crowns(m.bank, Ember).to_str()} CRW",
        "  spy_guild   : ${spy_guild_crowns(m.bank).to_str()} CRW",
        "  mercenaries : ${merc_crowns(m.bank).to_str()} CRW",
        "Type 'audit' to close.",
        buttons_line(m),
    ]
    Str.join_with(lines, "\n")
}

view_social : Model -> Str
view_social = |m| {
    coal_members = Str.join_with(List.map(m.coalition.members, |mem| mem.user_id), ",")
    recent = if List.len(m.chat.messages) > 8 {
        List.drop_first(m.chat.messages, List.len(m.chat.messages) - 8)
    } else {
        m.chat.messages
    }
    msg_lines = List.map(recent, |msg| {
        line = "[${Chat.channel_label(msg.channel)}] ${msg.sender}: ${msg.body}"
        "  ${truncate_str(line, 72)}"
    })
    lines = List.concat(
        [
            status_header(m),
            "--- DIPLOMATIC DISPATCHES (id-social) ---",
            "Coalition (${m.coalition.settings.name}): ${coal_members}",
        ],
        msg_lines,
    )
    Str.join_with(List.concat(lines, ["Type 'social' to close.", buttons_line(m)]), "\n")
}

view_graph : Model -> Str
view_graph = |m| {
    triples = graph_triples(m)
    shown = if List.len(triples) > 18 {
        List.sublist(triples, { start: 0, len: 18 })
    } else {
        triples
    }
    t_lines = List.map(shown, |t| "  ${truncate_str("(${t.s}, ${t.p}, ${t.o})", 74)}")
    lines = List.concat(
        [status_header(m), "--- ID-GRAPH (id.diplomacy-at-dawn/v1, ${List.len(triples).to_str()} total) ---"],
        t_lines,
    )
    Str.join_with(List.concat(lines, ["Type 'graph' to close (full list in 'records').", buttons_line(m)]), "\n")
}

view_legend : Model -> Str
view_legend = |m| {
    p_lines = List.map(realm_defs, |d| {
        st = prov_state(m.provinces, d.id)
        ns = Str.join_with(List.map(d.neighbors, prov_code), ",")
        line = "${d.code} ${d.slug} (${house_tag(st.owner)}${st.armies.to_str()},+${d.income.to_str()}) -> ${ns}"
        "  ${truncate_str(line, 74)}"
    })
    lines = List.concat([status_header(m), "--- 12-PROVINCE REALM & ADJACENCY ---"], p_lines)
    Str.join_with(List.concat(lines, ["Type 'map' to close.", buttons_line(m)]), "\n")
}

view_help : Model -> Str
view_help = |m| {
    Str.join_with([
        status_header(m),
        "--- COMMANDS ---",
        "  move <from> <to>      March armies to adjacent province (m)",
        "  support <from> <tgt>  Support adjacent hold or attack (sup/s)",
        "  fortify <prov>        +2 DEF this turn, 15 CRW (fort)",
        "  recruit <prov>        +1 army at dawn, 30 CRW (rec)",
        "  hold <prov>           Cancel/hold order (refunds cost)",
        "  treaty <house>        Sign pact via id-social coalition (ally)",
        "  break <house>         Dissolve treaty (-25 trust)",
        "  spy <house>           Peek enemy orders + sabotage risk, 25 CRW",
        "  msg <house> <text>    Send private DM via id-social Chat",
        "  resolve | dawn | end  Simultaneously adjudicate all 5 Houses",
        "  orders | audit | social | graph | map | records",
        "  hint                  Suggest an order (max 3, +40 score debt)",
        "  undo                  Take back last command (max 3, +25 debt)",
        "  next | rematch        Win: harder level; loss: easier retry",
        "  seed <n> | reset      Restart; level + debt are kept",
        "  Extra words are rejected; aliases/case are canonicalised.",
        buttons_line(m),
    ], "\n")
}

# ---------------------------------------------------------------------------
# Graph Triples & JSON Export
# ---------------------------------------------------------------------------

graph_triples : Model -> List(Triple)
graph_triples = |m| {
    conserved_str = if Currency.conserved(m.bank) { "true" } else { "false" }
    aur_provs = province_count(m.provinces, Aurelia)
    game_t = [
        { s: "id.diplomacy-at-dawn/v1:game", p: "turn", o: m.turn.to_str() },
        { s: "id.diplomacy-at-dawn/v1:game", p: "phase", o: m.phase },
        { s: "id.diplomacy-at-dawn/v1:game", p: "seed", o: m.seed.to_str() },
        { s: "id.diplomacy-at-dawn/v1:game", p: "provinces", o: aur_provs.to_str() },
        { s: "id.diplomacy-at-dawn/v1:game", p: "conserved", o: conserved_str },
        { s: "id.diplomacy-at-dawn/v1:game", p: "betrayals", o: m.betrayals.to_str() },
        { s: "id.diplomacy-at-dawn/v1:game", p: "treasury", o: treasury_crowns(m.bank).to_str() },
        { s: "id.diplomacy-at-dawn/v1:game", p: "level", o: m.level.to_str() },
        { s: "id.diplomacy-at-dawn/v1:game", p: "score", o: score_of(m).to_str() },
        { s: "id.diplomacy-at-dawn/v1:game", p: "grade", o: grade_of(m) },
        { s: "id.diplomacy-at-dawn/v1:game", p: "hint_debt", o: m.hint_debt.to_str() },
    ]
    house_t = List.fold(all_houses, [], |acc, h| {
        sub = "id.diplomacy-at-dawn/v1:house:${house_slug(h)}"
        List.concat(acc, [
            { s: sub, p: "provinces", o: province_count(m.provinces, h).to_str() },
            { s: sub, p: "crowns", o: house_crowns(m.bank, h).to_str() },
            { s: sub, p: "power", o: house_power(m, h).to_str() },
        ])
    })
    prov_t = List.map(m.provinces, |p| {
        { s: "id.diplomacy-at-dawn/v1:province:${prov_slug(p.id)}", p: "owner", o: "${house_slug(p.owner)}:${p.armies.to_str()}" }
    })
    treaty_t = List.map(m.treaties, |t| {
        { s: "id.diplomacy-at-dawn/v1:treaty:${house_slug(t.a)}_${house_slug(t.b)}", p: "status", o: "active" }
    })
    bet_t = List.map_with_index(m.betrayal_log, |note, idx| {
        { s: "id.diplomacy-at-dawn/v1:betrayal:${(idx + 1).to_str()}", p: "detail", o: note }
    })
    List.concat(
        List.concat(game_t, house_t),
        List.concat(prov_t, List.concat(treaty_t, bet_t)),
    )
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    conserved = Currency.conserved(m.bank)
    aur_provs = province_count(m.provinces, Aurelia)
    pts = score_of(m)
    won = m.phase == "won"
    summary = "Diplomacy at Dawn ${m.phase}, turn ${m.turn.to_str()}, provinces ${aur_provs.to_str()}, betrayals ${m.betrayals.to_str()}, score ${pts.to_str()}, grade ${grade_of(m)}, level ${m.level.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"diplomacy-at-dawn\"",
        "\"result_kind\":\"completion\"",
        "\"players\":[\"p1\"]",
        "\"score\":${pts.to_str()}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"outcome\":${JsonText.quote(m.phase)}",
        "\"summary\":${JsonText.quote(summary)}}",
    ], ",")
    triples_json = Str.join_with(
        List.map(graph_triples(m), |t| "{\"subject\":${JsonText.quote(t.s)},\"predicate\":${JsonText.quote(t.p)},\"object\":${JsonText.quote(t.o)}}"),
        ",",
    )
    Str.join_with([
        "{\"app_id\":\"diplomacy-at-dawn\"",
        "\"seed\":${m.seed.to_str()}",
        "\"turn\":${m.turn.to_str()}",
        "\"provinces\":${aur_provs.to_str()}",
        "\"conserved\":${if conserved { "true" } else { "false" }}",
        "\"betrayals\":${m.betrayals.to_str()}",
        "\"won\":${if won { "true" } else { "false" }}",
        "\"score\":${pts.to_str()}",
        "\"grade\":${JsonText.quote(grade_of(m))}",
        "\"level\":${m.level.to_str()}",
        "\"hint_debt\":${m.hint_debt.to_str()}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"undos_used\":${m.undos_used.to_str()}",
        "\"graph_records\":[${triples_json}]",
        "\"app_result\":${app_result}}",
    ], ",")
}

# ---------------------------------------------------------------------------
# Canonical Snapshot / Restore
# Legacy:  DD1:<seed>:<count>:<tape>
# Current: DD1:<seed>:<count>:<tape>:<level>:<debt>:<undos>:<hints>
# The additive suffix is omitted at the default setup (level 1, no debt,
# no hints/undos), so plain legacy snapshots stay byte-identical. Tape
# commands never contain ':' (sanitised), so the fields split cleanly.
# ---------------------------------------------------------------------------

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    base = CommandLog.write("DD1", m.seed, m.command_log)
    if m.level == 1 and m.hint_debt == 0 and m.undos_used == 0 and m.hints_used == 0 {
        base
    } else {
        "${base}:${m.level.to_str()}:${m.hint_debt.to_str()}:${m.undos_used.to_str()}:${m.hints_used.to_str()}"
    }
}

# Legacy tapes recorded raw aliases/case (m SOL RVG, dawn, ally b, ...).
# Rewrite each taped command to canonical form before the strict replay
# check so those snapshots still restore to the same state; seed/count
# pass through untouched, so malformed tapes still fall back to init(0).
canonical_tape : Str -> Str
canonical_tape = |raw| {
    parts = Str.split_on(raw, ":")
    if List.len(parts) == 4 and (List.first(parts) ?? "") == "DD1" {
        seed = List.get(parts, 1) ?? ""
        count = List.get(parts, 2) ?? ""
        tape = List.get(parts, 3) ?? ""
        cmds = if tape == "" { [] } else { Str.split_on(tape, ";") }
        if count == List.len(cmds).to_str() {
            "DD1:${seed}:${count}:${Str.join_with(List.map(cmds, canonical_cmd), ";")}"
        } else {
            raw
        }
    } else {
        raw
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw| {
    parts = Str.split_on(raw, ":")
    setup = if List.len(parts) == 4 {
        { base: raw, level: 1.U64, debt: 0.U64, undos: 0.U64, hints: 0.U64, ok: Bool.True }
    } else if List.len(parts) == 8 {
        base = Str.join_with(List.sublist(parts, { start: 0, len: 4 }), ":")
        match (
            RocText.canonical_u64(List.get(parts, 4) ?? ""),
            RocText.canonical_u64(List.get(parts, 5) ?? ""),
            RocText.canonical_u64(List.get(parts, 6) ?? ""),
            RocText.canonical_u64(List.get(parts, 7) ?? ""),
        ) {
            (Ok(lv), Ok(db), Ok(un), Ok(hi)) => { base, level: lv, debt: db, undos: un, hints: hi, ok: Bool.True }
            _ => { base, level: 1.U64, debt: 0.U64, undos: 0.U64, hints: 0.U64, ok: Bool.False }
        }
    } else {
        { base: raw, level: 1.U64, debt: 0.U64, undos: 0.U64, hints: 0.U64, ok: Bool.False }
    }
    if !setup.ok {
        init(0)
    } else {
        # Forged suffixes are clamped to reachable setup values.
        level = clamp_level(setup.level)
        undos = if setup.undos > max_undos { max_undos } else { setup.undos }
        hints = if setup.hints > max_hints { max_hints } else { setup.hints }
        canon_base = canonical_tape(setup.base)
        replayed = CommandLog.restore(
            canon_base,
            "DD1",
            max_command_log,
            |seed| init_campaign(seed, level, 0, 0, 0),
            |acc, cmd| update(acc, 1, cmd),
            |mm| CommandLog.write("DD1", mm.seed, mm.command_log),
        )
        if CommandLog.write("DD1", replayed.seed, replayed.command_log) != canon_base {
            init(0)
        } else {
            # Debt can never be forged below what the tape itself earned
            # (hints on tape + recorded undos), nor above the cap.
            earned_hints = if replayed.hints_used > hints { replayed.hints_used } else { hints }
            earned = earned_hints * hint_debt_cost + undos * undo_debt_cost
            wanted = if setup.debt > earned { setup.debt } else { earned }
            {
                ..replayed,
                hint_debt: if wanted > max_hint_debt { max_hint_debt } else { wanted },
                hints_used: if replayed.hints_used > hints { replayed.hints_used } else { hints },
                undos_used: undos,
            }
        }
    }
}

# ---------------------------------------------------------------------------
# Helpers for Expect Tests
# ---------------------------------------------------------------------------

play : Model, List(Str) -> Model
play = |start, cmds| List.fold(cmds, start, |acc, c| update(acc, 1, c))

all_lines_ok : Str -> Bool
all_lines_ok = |text| {
    no_esc = !List.any(Str.to_utf8(text), |b| b == 27)
    lines = Str.split_on(text, "\n")
    width_ok = List.all(lines, |line| Str.count_utf8_bytes(line) <= max_view_cols)
    no_esc and width_ok
}

same_model : Model, Model -> Bool
same_model = |a, b| {
    snapshot(a) == snapshot(b) and
        records(a) == records(b) and
        view(a) == view(b) and
        a.rng == b.rng and
        a.turn == b.turn and
        a.phase == b.phase and
        a.betrayals == b.betrayals and
        a.level == b.level and
        a.hint_debt == b.hint_debt and
        a.hints_used == b.hints_used and
        a.undos_used == b.undos_used and
        house_crowns(a.bank, Aurelia) == house_crowns(b.bank, Aurelia) and
        province_count(a.provinces, Aurelia) == province_count(b.provinces, Aurelia)
}

# ---------------------------------------------------------------------------
# Unit & Property Expect Tests (52 tests)
# ---------------------------------------------------------------------------

# 1. Init state invariants: 12 provinces, 5 houses with 2 each, 2 neutrals, conserved bank, 5 envoys.
expect {
    s = init(0)
    List.len(s.provinces) == 12 and
        province_count(s.provinces, Aurelia) == 2 and
        province_count(s.provinces, Bramble) == 2 and
        province_count(s.provinces, Cipher) == 2 and
        province_count(s.provinces, Dusk) == 2 and
        province_count(s.provinces, Ember) == 2 and
        province_count(s.provinces, Neutral) == 2 and
        List.len(s.envoys) == 5 and
        Currency.conserved(s.bank) and
        s.turn == 1 and
        s.phase == "playing"
}

# 2. Seed normalization wraps mod 1_000_000 and stays deterministic.
expect init(1000007).seed == 7 and same_model(init(42), init(42)) and init(1).rng != init(2).rng

# 3. `seed <n>` command deterministically resets and switches seed.
expect {
    s = play(init(0), ["recruit solace", "seed 99"])
    f = init(99)
    s.seed == 99 and s.turn == 1 and List.len(s.pending_orders) == 0 and
        snapshot(s) == snapshot(f) and records(s) == records(f) and s.rng == f.rng
}

# 4. Realm adjacency graph is strictly symmetric across all 12 provinces (no self-loops).
expect List.all(realm_defs, |d| {
    no_self = !List.any(d.neighbors, |n| n == d.id)
    sym = List.all(d.neighbors, |n| are_adjacent(n, d.id))
    no_self and sym and List.len(d.neighbors) >= 3
})

# 5. Realm adjacency graph is fully connected from solace (BFS fixed-point covers all 12).
expect {
    step_reach = |visited| {
        List.fold(realm_defs, visited, |acc, d| {
            if List.any(acc, |v| v == d.id) {
                List.fold(d.neighbors, acc, |a2, n| {
                    if List.any(a2, |v| v == n) { a2 } else { List.append(a2, n) }
                })
            } else {
                acc
            }
        })
    }
    r4 = step_reach(step_reach(step_reach(step_reach([0]))))
    List.len(r4) == 12
}

# 6. Initial CRW bank balances across treasury + 5 houses + spy_guild + mercenaries sum to 100000.
expect {
    s = init(0)
    treasury_crowns(s.bank) == 99500 and
        house_crowns(s.bank, Aurelia) == 100 and
        house_crowns(s.bank, Bramble) == 100 and
        house_crowns(s.bank, Cipher) == 100 and
        house_crowns(s.bank, Dusk) == 100 and
        house_crowns(s.bank, Ember) == 100 and
        spy_guild_crowns(s.bank) == 0 and
        merc_crowns(s.bank) == 0 and
        Currency.conserved(s.bank)
}

# 7. Valid move order queues cleanly; non-adjacent and unowned moves are rejected.
expect {
    s0 = init(0)
    ok = update(s0, 1, "move solace rivergate")
    bad_adj = update(s0, 1, "move solace crown")
    bad_own = update(s0, 1, "move briar crown")
    List.len(ok.pending_orders) == 1 and
        List.len(bad_adj.pending_orders) == 0 and
        Str.contains(bad_adj.notice, "not adjacent") and
        List.len(bad_own.pending_orders) == 0 and
        Str.contains(bad_own.notice, "do not control")
}

# 8. Province code aliases work in orders (SOL -> RVG).
expect {
    s = update(init(0), 1, "move SOL RVG")
    List.len(s.pending_orders) == 1 and Str.contains(s.notice, "solace -> rivergate")
}

# 9. Support validates adjacency and ownership cleanly.
expect {
    s0 = init(0)
    ok = update(s0, 1, "support goldfen crown")
    bad = update(s0, 1, "support solace forge")
    List.len(ok.pending_orders) == 1 and List.len(bad.pending_orders) == 0
}

# 10. Recruit charges 30 CRW to mercenaries and conserves currency; overwrite refunds.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "recruit solace")
    s2 = update(s1, 1, "hold solace")
    house_crowns(s1.bank, Aurelia) == 70 and
        merc_crowns(s1.bank) == 30 and
        Currency.conserved(s1.bank) and
        house_crowns(s2.bank, Aurelia) == 100 and
        merc_crowns(s2.bank) == 0 and
        Currency.conserved(s2.bank)
}

# 11. Fortify charges 15 CRW to treasury and conserves currency; overwrite refunds.
expect {
    s0 = init(0)
    s1 = update(s0, 1, "fortify goldfen")
    s2 = update(s1, 1, "move goldfen crown")
    house_crowns(s1.bank, Aurelia) == 85 and
        Currency.conserved(s1.bank) and
        house_crowns(s2.bank, Aurelia) == 100 and
        Currency.conserved(s2.bank)
}

# 12. Over-spending on recruit is rejected cleanly with conserved bank.
expect {
    s = play(init(0), ["recruit solace", "recruit goldfen", "fortify solace"])
    # Replacing solace's recruit refunds 30 -> 70 -> 55 left; test fresh insufficient balance directly:
    broke = { ..init(0), bank: transfer_safe(init(0).bank, "aurelia", "treasury", 90, "drain") }
    denied = update(broke, 1, "recruit solace")
    house_crowns(denied.bank, Aurelia) == 10 and
        List.len(denied.pending_orders) == 0 and
        Str.contains(denied.notice, "Need 30 CRW") and
        Currency.conserved(s.bank) and
        Currency.conserved(denied.bank)
}

# 13. Simultaneous adjudication: uncontested capture of neutral province transfers ownership and leaves garrison.
expect {
    s0 = { ..init(0), ai_orders: [] }
    s1 = play(s0, ["move solace rivergate", "resolve"])
    prov_state(s1.provinces, 11).owner == Aurelia and
        prov_state(s1.provinces, 11).armies == 2 and
        prov_state(s1.provinces, 0).armies == 1 and
        Currency.conserved(s1.bank)
}

# 14. Simultaneous adjudication: equal-strength hostile moves into crown cause a BOUNCE standoff.
expect {
    base = {
        ..init(0),
        provinces: set_prov_state(
            set_prov_state(init_provinces, { id: 1, owner: Aurelia, armies: 3, fortified: Bool.False }),
            { id: 3, owner: Bramble, armies: 3, fortified: Bool.False },
        ),
        ai_orders: [{ house: Bramble, orders: [{ from: 3, kind: Move(10) }] }],
    }
    res = play(base, ["move goldfen crown", "resolve"])
    prov_state(res.provinces, 10).owner == Neutral and
        prov_state(res.provinces, 1).owner == Aurelia and
        prov_state(res.provinces, 3).owner == Bramble and
        Str.contains(Str.join_with(res.events, " "), "Bounce standoff")
}

# 15. Simultaneous adjudication: uncut support breaks a standoff and captures target province.
expect {
    base = {
        ..init(0),
        provinces: set_prov_state(
            set_prov_state(
                set_prov_state(init_provinces, { id: 1, owner: Aurelia, armies: 3, fortified: Bool.False }),
                { id: 3, owner: Bramble, armies: 3, fortified: Bool.False },
            ),
            { id: 11, owner: Aurelia, armies: 1, fortified: Bool.False },
        ),
        ai_orders: [{ house: Bramble, orders: [{ from: 3, kind: Move(10) }] }],
    }
    res = play(base, ["move goldfen crown", "support rivergate crown", "resolve"])
    prov_state(res.provinces, 10).owner == Aurelia
}

# 16. Simultaneous adjudication: attacking a supporting province CUTS its support and restores the standoff!
expect {
    base = {
        ..init(0),
        provinces: set_prov_state(
            set_prov_state(
                set_prov_state(init_provinces, { id: 1, owner: Aurelia, armies: 3, fortified: Bool.False }),
                { id: 3, owner: Bramble, armies: 3, fortified: Bool.False },
            ),
            { id: 11, owner: Aurelia, armies: 1, fortified: Bool.False },
        ),
        ai_orders: [
            { house: Bramble, orders: [{ from: 3, kind: Move(10) }] },
            { house: Cipher, orders: [{ from: 5, kind: Move(11) }] },
        ],
    }
    res = play(base, ["move goldfen crown", "support rivergate crown", "resolve"])
    # Support from rivergate (11) was cut by Cipher from inkwell (5), so Aurelia & Bramble bounce at 3v3!
    prov_state(res.provinces, 10).owner == Neutral
}

# 17. Simultaneous adjudication: fortify grants +2 DEF and repels a stronger attacker (3v4).
expect {
    base = {
        ..init(0),
        provinces: set_prov_state(init_provinces, { id: 3, owner: Bramble, armies: 3, fortified: Bool.False }),
        ai_orders: [{ house: Bramble, orders: [{ from: 3, kind: Move(0) }] }],
    }
    # Solace has 3 armies; fortified gives 3 + 2 = 5 > 3 (and even vs 4 attacker, 5 > 4 holds!)
    base4 = { ..base, provinces: set_prov_state(base.provinces, { id: 3, owner: Bramble, armies: 4, fortified: Bool.False }) }
    res = play(base4, ["fortify solace", "resolve"])
    prov_state(res.provinces, 0).owner == Aurelia and Currency.conserved(res.bank)
}

# 18. Recruit adds +1 army on resolution when province is not captured.
expect {
    s0 = { ..init(0), ai_orders: [] }
    s1 = play(s0, ["recruit solace", "resolve"])
    prov_state(s1.provinces, 0).armies == 4 and Currency.conserved(s1.bank)
}

# 19. Friendly move reinforces adjacent owned province cleanly.
expect {
    s0 = { ..init(0), ai_orders: [] }
    s1 = play(s0, ["move solace goldfen", "resolve"])
    prov_state(s1.provinces, 0).armies == 1 and prov_state(s1.provinces, 1).armies == 4
}

# 20. Treaty adds House to id-social Group coalition, records treaty, and posts DM dispatch.
expect {
    s = update(init(0), 1, "treaty bramble")
    has_treaty(s.treaties, Aurelia, Bramble) and
        Group.is_member(s.coalition, "bramble") and
        List.len(s.chat.messages) == 2 and
        trust_of(s.trust, Bramble) == 55
}

# 21. Formal `break` dissolves treaty, removes from coalition, reduces trust by 25, without betrayal count.
expect {
    s = play(init(0), ["treaty bramble", "break bramble"])
    !has_treaty(s.treaties, Aurelia, Bramble) and
        !Group.is_member(s.coalition, "bramble") and
        s.betrayals == 0 and
        trust_of(s.trust, Bramble) == 30
}

# 22. Attacking an active treaty partner triggers BETRAYAL detection, drops trust by 45, removes treaty, and logs herald alert.
expect {
    s0 = { ..update(init(0), 1, "treaty bramble"), ai_orders: [] }
    s1 = play(s0, ["move solace briar", "resolve"])
    s1.betrayals == 1 and
        !has_treaty(s1.treaties, Aurelia, Bramble) and
        !Group.is_member(s1.coalition, "bramble") and
        List.len(s1.betrayal_log) == 1 and
        trust_of(s1.trust, Bramble) == 10 and
        Currency.conserved(s1.bank)
}

# 23. Refuses treaty when trust is below 40 (e.g. after betrayal).
expect {
    s0 = { ..update(init(0), 1, "treaty bramble"), ai_orders: [] }
    s1 = play(s0, ["move solace briar", "resolve", "treaty bramble"])
    !has_treaty(s1.treaties, Aurelia, Bramble) and Str.contains(s1.notice, "refuses treaty")
}

# 24. Espionage transfers 25 CRW to spy_guild, records intel & sabotage risk, and conserves bank.
expect {
    s = update(init(0), 1, "spy bramble")
    house_crowns(s.bank, Aurelia) == 75 and
        spy_guild_crowns(s.bank) == 25 and
        List.len(s.intel) == 1 and
        Str.contains(s.notice, "Spy Bramble") and
        Currency.conserved(s.bank)
}

# 25. Espionage rejects when Aurelia cannot afford 25 CRW.
expect {
    broke = { ..init(0), bank: transfer_safe(init(0).bank, "aurelia", "treasury", 90, "drain") }
    s = update(broke, 1, "spy cipher")
    List.len(s.intel) == 0 and Str.contains(s.notice, "Need 25 CRW") and Currency.conserved(s.bank)
}

# 26. `msg <house> <text>` posts private DM via id-social Chat.post on canonical Dm channel and boosts trust.
expect {
    s = update(init(0), 1, "msg cipher Truce at dawn")
    ch = Chat.dm_channel("aurelia", "cipher")
    msgs = Chat.channel_history(s.chat, ch)
    List.len(msgs) == 1 and trust_of(s.trust, Cipher) == 52 and Str.contains(s.notice, "Dispatch sent to Cipher")
}

# 27. Multi-turn tax economy conserves Currency.Bank strictly across 12 full turns!
expect {
    s = play(init(0), [
        "resolve", "resolve", "resolve", "resolve", "resolve", "resolve",
        "resolve", "resolve", "resolve", "resolve", "resolve", "resolve",
    ])
    Currency.conserved(s.bank) and
        Currency.total_supply(s.bank, currency_code) == Ok(starting_treasury) and
        s.turn == 13 and
        (s.phase == "won" or s.phase == "lost")
}

# 28. Instant victory triggers when House Aurelia controls >= 7 provinces.
expect {
    near_win = {
        ..init(0),
        provinces: List.map(init_provinces, |p| {
            if p.id <= 5 { { ..p, owner: Aurelia, armies: 3 } }
            else if p.id == 10 { { ..p, owner: Neutral, armies: 1 } }
            else { p }
        }),
        ai_orders: [],
    }
    won = play(near_win, ["move goldfen crown", "resolve"])
    province_count(won.provinces, Aurelia) == 7 and
        won.phase == "won" and
        Str.contains(records(won), "\"won\":true")
}

# 29. Instant defeat triggers when House Aurelia loses its last province.
expect {
    doomed = {
        ..init(0),
        provinces: List.map(init_provinces, |p| {
            if p.id == 0 { { ..p, owner: Aurelia, armies: 1 } }
            else if p.id == 3 { { ..p, owner: Bramble, armies: 5 } }
            else { { ..p, owner: Bramble, armies: 2 } }
        }),
        ai_orders: [{ house: Bramble, orders: [{ from: 3, kind: Move(0) }] }],
    }
    lost = update(doomed, 1, "resolve")
    province_count(lost.provinces, Aurelia) == 0 and
        lost.phase == "lost" and
        Str.contains(records(lost), "\"won\":false")
}

# 30. Turn 12 scoring awards victory when Aurelia leads power at end of Turn 12.
expect {
    t12 = {
        ..init(0),
        turn: 12,
        provinces: List.map(init_provinces, |p| {
            if p.id <= 4 { { ..p, owner: Aurelia, armies: 4 } }
            else if p.id <= 7 { { ..p, owner: Dusk, armies: 1 } }
            else { { ..p, owner: Ember, armies: 1 } }
        }),
        ai_orders: [],
    }
    done = update(t12, 1, "resolve")
    done.turn == 13 and done.phase == "won" and is_aurelia_leading(done)
}

# 31. `id.diplomacy-at-dawn/v1` graph triples emitted in both `graph` view and `records` JSON.
expect {
    s = play(init(0), ["treaty cipher", "graph"])
    gv = view(s)
    rec = records(s)
    Str.contains(gv, "id.diplomacy-at-dawn/v1:game") and
        Str.contains(rec, "id.diplomacy-at-dawn/v1:game") and
        Str.contains(rec, "id.diplomacy-at-dawn/v1:house:aurelia") and
        Str.contains(rec, "id.diplomacy-at-dawn/v1:province:crown") and
        Str.contains(rec, "id.diplomacy-at-dawn/v1:treaty:aurelia_cipher")
}

# 32. `records` JSON contains all required keys and app_result completion schema.
expect {
    rec = records(init(0))
    Str.contains(rec, "\"app_id\":\"diplomacy-at-dawn\"") and
        Str.contains(rec, "\"app_result\"") and
        Str.contains(rec, "\"result_kind\":\"completion\"") and
        Str.contains(rec, "\"turn\":1") and
        Str.contains(rec, "\"provinces\":2") and
        Str.contains(rec, "\"conserved\":true") and
        Str.contains(rec, "\"betrayals\":0") and
        Str.contains(rec, "\"won\":false") and
        Str.contains(rec, "\"graph_records\":[")
}

# 33. Canonical DD1: snapshot/restore round-trips initial and complex multi-command runs exactly.
expect {
    s0 = init(0)
    s1 = play(init(77), ["treaty bramble", "msg cipher Keep the peace", "spy dusk", "recruit solace", "move goldfen crown", "resolve"])
    Str.starts_with(snapshot(s0), "DD1:") and
        Str.starts_with(snapshot(s1), "DD1:") and
        same_model(restore(snapshot(s0)), s0) and
        same_model(restore(snapshot(s1)), s1)
}

# 34. Malformed DD1 snapshots fall back cleanly to init(0).
expect {
    same_model(restore(""), init(0)) and
        same_model(restore("garbage"), init(0)) and
        same_model(restore("DD2:0:0:"), init(0)) and
        same_model(restore("DD1:01:0:"), init(0)) and
        same_model(restore("DD1:0:2:resolve"), init(0)) and
        same_model(restore("DD1:0:0:extra"), init(0)) and
        same_model(restore("DD1:1000000:0:"), init(0))
}

# 35. stdio_program toggles JSON records on "records" and restores view cleanly.
expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "records")
    m2 = stdio_update(m1, "help")
    Str.contains(stdio_view(m1), "\"app_result\"") and
        Str.contains(stdio_view(m2), "COMMANDS")
}

# 36. ALL views are strictly escape-free (0x1B-free) and <= 78 columns wide!
expect {
    base = play(init(0), ["treaty bramble", "msg cipher Peace", "spy dusk", "recruit solace", "move goldfen crown"])
    all_lines_ok(view(base)) and
        all_lines_ok(view(update(base, 1, "orders"))) and
        all_lines_ok(view(update(base, 1, "audit"))) and
        all_lines_ok(view(update(base, 1, "social"))) and
        all_lines_ok(view(update(base, 1, "graph"))) and
        all_lines_ok(view(update(base, 1, "legend"))) and
        all_lines_ok(view(update(base, 1, "help"))) and
        layout(base, 80, 24) == view(base) and
        Str.starts_with(wants(base), "{")
}

# 37. Quarter-test regressions: treaty cap, msg trust once/turn, spy
# once/house/turn, treaty stands down pre-planned AI attacks.
expect {
    s = play(init(0), ["treaty bramble", "treaty cipher", "treaty dusk"])
    List.len(s.treaties) == 2 and Str.contains(s.notice, "at most 2")
}
expect {
    s0 = init(0)
    s1 = play(s0, ["msg bramble hello", "msg bramble again", "msg bramble more"])
    trust_of(s1.trust, Bramble) == trust_of(s0.trust, Bramble) + 2
}
expect {
    s = play(init(0), ["spy bramble", "spy bramble"])
    Str.contains(s.notice, "already reported")
}

# 38. `hint` suggests a concrete winning order, costs 40 score debt
# (no crowns/armies move), and its taped command replays exactly.
# Main view declares the button row and the live goal line (<= 78 cols).
expect {
    s0 = init(0)
    s = update(s0, 1, "hint")
    Str.contains(s.notice, "Hint: move goldfen crown (2v1), then resolve. [hint 1/3, debt 40]") and
        s.hints_used == 1 and s.hint_debt == 40 and score_of(s) == score_of(s0) - 40 and
        s.turn == s0.turn and s.phase == s0.phase and s.rng == s0.rng and
        List.len(s.pending_orders) == 0 and
        province_count(s.provinces, Aurelia) == province_count(s0.provinces, Aurelia) and
        house_crowns(s.bank, Aurelia) == house_crowns(s0.bank, Aurelia) and
        Currency.conserved(s.bank) and
        same_model(restore(snapshot(s)), s) and
        Str.contains(view(s0), "Buttons: [resolve] [orders] [map] [hint] [help]") and
        Str.contains(view(s0), "GOAL: 7 prov (you 2/7)") and
        all_lines_ok(view(s))
}

# 39. `next` before game over only explains itself; state and tape replay
# are otherwise untouched.
expect {
    s = update(init(0), 1, "next")
    s.seed == 0 and s.turn == 1 and s.phase == "playing" and
        Str.contains(s.notice, "only after game over") and
        same_model(restore(snapshot(s)), s)
}

# 40. `next` after a win escalates: seed+1, level+1 (richer rivals,
# fewer turns), clean tape, snapshot suffix carries the level.
expect {
    near_win = {
        ..init(0),
        provinces: List.map(init_provinces, |p| {
            if p.id <= 5 { { ..p, owner: Aurelia, armies: 3 } }
            else if p.id == 10 { { ..p, owner: Neutral, armies: 1 } }
            else { p }
        }),
        ai_orders: [],
    }
    won = play(near_win, ["move goldfen crown", "resolve"])
    nxt = update(won, 1, "next")
    won.phase == "won" and
        nxt.seed == 1 and nxt.turn == 1 and nxt.phase == "playing" and
        nxt.level == 2 and nxt.max_turns == 11 and
        house_crowns(nxt.bank, Bramble) == 125 and
        house_crowns(nxt.bank, Aurelia) == 100 and
        List.len(nxt.pending_orders) == 0 and
        Str.contains(nxt.notice, "Rematch: seed 1, Lv2 (harder)") and
        snapshot(nxt) == "DD1:1:0::2:0:0:0" and
        snapshot(restore(snapshot(nxt))) == snapshot(nxt) and
        records(restore(snapshot(nxt))) == records(nxt)
}

# 41. Danger line warns when a rival nears the 7-province victory.
expect {
    threatened = {
        ..init(0),
        provinces: List.map(init_provinces, |p| {
            if p.id <= 5 { { ..p, owner: Bramble } } else { p }
        }),
    }
    Str.contains(view(threatened), "DANGER: Bramble holds 6/7") and
        all_lines_ok(view(threatened))
}

# 42. Button labels work verbatim typed, in both phases (state-aware deck).
expect {
    s0 = init(0)
    near_win = {
        ..init(0),
        provinces: List.map(init_provinces, |p| {
            if p.id <= 5 { { ..p, owner: Aurelia, armies: 3 } }
            else if p.id == 10 { { ..p, owner: Neutral, armies: 1 } }
            else { p }
        }),
        ai_orders: [],
    }
    won = play(near_win, ["move goldfen crown", "resolve"])
    Str.contains(view(s0), "Buttons: [resolve] [orders] [map] [hint] [help]") and
        update(s0, 1, "resolve").turn == 2 and
        update(s0, 1, "orders").inspect == "orders" and
        update(s0, 1, "map").inspect == "legend" and
        update(s0, 1, "hint").hints_used == 1 and
        update(s0, 1, "help").inspect == "help" and
        Str.contains(view(won), "Buttons: [next] [reset] [records] [help]") and
        update(won, 1, "next").phase == "playing" and
        update(won, 1, "reset").phase == "playing" and
        update(won, 1, "records").inspect == "records" and
        update(won, 1, "help").inspect == "help" and
        all_lines_ok(view(won))
}

# 43. Case/aliases canonicalise before the tape: aliased and canonical
# play produce the identical snapshot; msg body case is preserved.
expect {
    aliased = play(init(0), ["M SOL RVG", "ALLY B", "DAWN"])
    canonical = play(init(0), ["move solace rivergate", "treaty bramble", "resolve"])
    msg = update(init(0), 1, "SEND C Hello There")
    snapshot(aliased) == "DD1:0:3:move solace rivergate;treaty bramble;resolve" and
        same_model(aliased, canonical) and
        snapshot(msg) == "DD1:0:1:msg cipher Hello There" and
        same_model(restore(snapshot(msg)), msg)
}

# 44. Extra words / invalid input are rejected with a notice and never
# act (in particular `reset junk` never wipes the campaign).
expect {
    s0 = play(init(0), ["recruit solace"])
    bad_reset = update(s0, 1, "reset junk")
    bad_resolve = update(s0, 1, "resolve junk")
    bad_move = update(init(0), 1, "move solace rivergate junk")
    bad_hint = update(init(0), 1, "hint junk")
    bad_seed = update(s0, 1, "seed 1 2")
    unknown = update(s0, 1, "frobnicate")
    empty = update(s0, 1, "   ")
    Str.contains(bad_reset.notice, "Too many words") and
        List.len(bad_reset.pending_orders) == 1 and
        house_crowns(bad_reset.bank, Aurelia) == 70 and
        bad_resolve.turn == 1 and Str.contains(bad_resolve.notice, "Too many words") and
        List.len(bad_move.pending_orders) == 0 and
        bad_hint.hints_used == 0 and bad_hint.hint_debt == 0 and
        bad_seed.seed == 0 and Str.contains(bad_seed.notice, "Usage: seed") and
        Str.contains(unknown.notice, "Unknown command 'frobnicate'") and
        Str.contains(empty.notice, "Empty command") and
        snapshot(empty) == snapshot(s0) and
        same_model(restore(snapshot(bad_reset)), bad_reset)
}

# 45. Hint cap + debt: 3 hints max per campaign, debt survives
# reset/seed, and undoing a hint refunds neither cap nor debt.
expect {
    capped = play(init(0), ["hint", "hint", "hint", "hint"])
    reset = update(capped, 1, "reset")
    reseeded = update(reset, 1, "seed 7")
    undone_hint = play(init(0), ["hint", "undo"])
    capped.hints_used == 3 and capped.hint_debt == 120 and
        Str.contains(capped.notice, "Hint cap reached") and
        reset.hints_used == 0 and reset.hint_debt == 120 and reset.turn == 1 and
        reseeded.seed == 7 and reseeded.hint_debt == 120 and
        undone_hint.hints_used == 1 and undone_hint.hint_debt == 65 and
        undone_hint.undos_used == 1 and List.len(undone_hint.command_log) == 0 and
        snapshot(undone_hint) == "DD1:0:0::1:65:1:1" and
        snapshot(restore(snapshot(undone_hint))) == snapshot(undone_hint) and
        records(restore(snapshot(undone_hint))) == records(undone_hint)
}

# 46. Undo is capped and debt-costly; it can take back a resolved dawn.
expect {
    one = play(init(0), ["recruit solace", "undo"])
    capped = play(init(0), [
        "recruit solace", "undo", "recruit solace", "undo",
        "recruit solace", "undo", "recruit solace", "undo",
    ])
    dawn = play(init(0), ["resolve", "undo"])
    nothing = update(init(0), 1, "undo")
    List.len(one.pending_orders) == 0 and house_crowns(one.bank, Aurelia) == 100 and
        one.hint_debt == 25 and one.undos_used == 1 and
        capped.undos_used == 3 and capped.hint_debt == 75 and
        List.len(capped.pending_orders) == 1 and
        Str.contains(capped.notice, "Undo cap reached") and
        dawn.turn == 1 and dawn.hint_debt == 25 and
        Str.contains(nothing.notice, "Nothing to undo") and nothing.hint_debt == 0
}

# 47. Reset preserves setup (seed/level/debt); a loss retries the same
# seed one level easier with debt carried.
expect {
    setup = init_campaign(5, 3, 40, 0, 0)
    reset = play(setup, ["recruit solace", "reset"])
    doomed = {
        ..init_campaign(9, 3, 40, 0, 0),
        provinces: List.map(init_provinces, |p| {
            if p.id == 0 { { ..p, owner: Aurelia, armies: 1 } }
            else if p.id == 3 { { ..p, owner: Bramble, armies: 5 } }
            else { { ..p, owner: Bramble, armies: 2 } }
        }),
        ai_orders: [{ house: Bramble, orders: [{ from: 3, kind: Move(0) }] }],
    }
    lost = update(doomed, 1, "resolve")
    retry = update(lost, 1, "next")
    setup.max_turns == 10 and house_crowns(setup.bank, Bramble) == 150 and
        reset.seed == 5 and reset.level == 3 and reset.hint_debt == 40 and
        reset.max_turns == 10 and reset.turn == 1 and
        lost.phase == "lost" and
        retry.seed == 9 and retry.level == 2 and retry.max_turns == 11 and
        retry.hint_debt == 40 and retry.phase == "playing" and
        Str.contains(retry.notice, "Retry: seed 9, Lv2 (easier)")
}

# 48. Legacy snapshots restore (byte-identical when already canonical);
# forged suffixes clamp to reachable setup and debt never drops below
# what the tape earned.
expect {
    legacy_alias = restore("DD1:0:2:m SOL RVG;dawn")
    canonical = play(init(0), ["move solace rivergate", "resolve"])
    legacy_hint = restore("DD1:0:1:hint")
    forged = restore("DD1:0:0::99:9999:99:99")
    forged_low = restore("DD1:0:1:hint:1:0:0:0")
    snapshot(restore("DD1:0:1:resolve")) == "DD1:0:1:resolve" and
        same_model(legacy_alias, canonical) and
        legacy_hint.hints_used == 1 and legacy_hint.hint_debt == 40 and
        forged.level == 5 and forged.max_turns == 8 and forged.hint_debt == 400 and
        forged.undos_used == 3 and forged.hints_used == 3 and
        forged_low.hint_debt == 40 and forged_low.hints_used == 1 and
        same_model(restore("DD1:0:0::x:0:0:0"), init(0))
}

# 49. Scoring + grade: F at the start, S for an early 7-province win,
# F for losing the last province; records carry score/grade/level/debt.
expect {
    near_win = {
        ..init(0),
        provinces: List.map(init_provinces, |p| {
            if p.id <= 5 { { ..p, owner: Aurelia, armies: 3 } }
            else if p.id == 10 { { ..p, owner: Neutral, armies: 1 } }
            else { p }
        }),
        ai_orders: [],
    }
    won = play(near_win, ["move goldfen crown", "resolve"])
    doomed = {
        ..init(0),
        provinces: List.map(init_provinces, |p| {
            if p.id == 0 { { ..p, owner: Aurelia, armies: 1 } }
            else if p.id == 3 { { ..p, owner: Bramble, armies: 5 } }
            else { { ..p, owner: Bramble, armies: 2 } }
        }),
        ai_orders: [{ house: Bramble, orders: [{ from: 3, kind: Move(0) }] }],
    }
    lost = update(doomed, 1, "resolve")
    score_of(init(0)) == 295 and grade_of(init(0)) == "F" and
        won.phase == "won" and score_of(won) == 1795 and grade_of(won) == "S" and
        lost.phase == "lost" and score_of(lost) == 20 and grade_of(lost) == "F" and
        Str.contains(records(won), "\"grade\":\"S\"") and
        Str.contains(records(won), "\"level\":1") and
        Str.contains(view(won), "Score 1795 S")
}

# 50. DANGER also fires for a last-province Aurelia and on the final
# turn; the seed actually varies the campaign setup.
expect {
    last = {
        ..init(0),
        turn: 2,
        provinces: List.map(init_provinces, |p| {
            if p.id == 0 { p } else if p.owner == Aurelia { { ..p, owner: Bramble } } else { p }
        }),
    }
    final = { ..init(0), turn: 12 }
    Str.contains(view(last), "DANGER: Aurelia holds 1/7") and
        Str.contains(view(final), "DANGER FINAL TURN") and
        all_lines_ok(view(last)) and all_lines_ok(view(final)) and
        snapshot(init(1)) != snapshot(init(2)) and init(1).rng != init(2).rng
}

# Dynamic Cohort: selecting difficulty updates emitted difficulty, board_variant, and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"difficulty\":\"hard\"")
        and Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"difficulty\":\"easy\"")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
