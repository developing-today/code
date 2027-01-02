import primitives.Primitives
import productivity_api.ProductivityApi
import lib.Ui
import lib.Line
import lib.RocJson

## contacts: a petname contact book (everyday utility suite, #21554).
##
## Every contact is keyed by an id key (the stable, global, unreadable
## part). The name you see is your own petname for that key: it is unique
## in your book and always wins over names other people suggest. Suggested
## names are kept beside it and marked as someone else's, and a suggestion
## that matches your petname for a different key is flagged as a clash, so
## a look-alike cannot borrow a trusted name.
##
## Verification compares the key's fingerprint, read aloud or from a QR
## code on the other person's device, with the key on file.
##
## The app is pure (L1): it asks the host for nothing.
##
## Line protocol (identical on every surface):
## - `add <key> <petname>`
## - `rename <petname> <new petname>`
## - `suggest <petname> <from> <name>`: a name someone else uses for them
## - `who <key>`: the name to show for a key, yours or suggested
## - `show <petname>`, `list`, `find <text>`
## - `verify <petname> <fingerprint>`: at least 8 leading characters of
##   the key, as the other device shows it; `unverify <petname>`
## - `email`, `phone`, `note <petname> <text>` (empty text clears)
## - `remove <petname>`
## - `export <petname>` or `export all`: vCard 4.0
## - `import`: then paste vCard lines; `END:VCARD` adds the card and
##   `cancel` stops
## - `play` (or `challenge`): arcade challenge, a six-round recall and
##   petname-rules quiz over a seeded fictional book (never your own
##   contacts); `answer <text>` (or `guess`), `hint` (-25 pts from the
##   round award), `next`, `quit`. Three tries a round, three lives.

Suggestion : { from : Str, name : Str }

Contact : {
    key : Str,
    petname : Str,
    suggested : List(Suggestion),
    verified : Bool,
    email : Str,
    phone : Str,
    note : Str,
}

Model : {
    contacts : List(Contact),
    selected : Str,
    importing : Bool,
    card : List(Str),
    steps : U64,
    challenge : Challenge,
    last_msg : Str,
}

## Arcade challenge state. `phase` is "off" while inactive (the tool,
## its view and its snapshot are then exactly as before), otherwise
## "ask", "between" (round resolved, awaiting `next`), "won" or "lost".
Challenge : {
    phase : Str,
    round : U64,
    score : U64,
    streak : U64,
    lives : U64,
    tries : U64,
    hinted : Bool,
    hints : U64,
    correct : U64,
}

ch_off : Challenge
ch_off = { phase: "off", round: 0, score: 0, streak: 0, lives: 3, tries: 3, hinted: Bool.False, hints: 0, correct: 0 }

max_contacts : U64
max_contacts = 500

max_suggestions : U64
max_suggestions = 8

max_field : U64
max_field = 200

max_card_lines : U64
max_card_lines = 64

min_fingerprint : U64
min_fingerprint = 8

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

init : U64 -> Model
init = |_seed| { contacts: [], selected: "", importing: Bool.False, card: [], steps: 0, challenge: ch_off, last_msg: "READY contacts" }

## ---- update ----------------------------------------------------------------

help_text : Str
help_text = "Commands: add <key> <petname> | rename <old> <new> | suggest <petname> <from> <name> | who <key> | show <petname> | list | find <text> | verify <petname> <fp> | unverify <petname> | email|phone|note <petname> <text> | remove <petname> | export <petname|all> | import | reset | clear | help"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    line = Str.trim(Line.format_line(raw_ev))
    if model.importing {
        import_line(model, line)
    } else {
        cmd = Line.parse_line(line)
        arg0 = List.get(cmd.args, 0) ?? ""
        arg1 = List.get(cmd.args, 1) ?? ""
        match cmd.command {
            "" => model
            "add" => add(model, lower(arg0), lower(arg1), List.len(cmd.args))
            "rename" => rename(model, lower(arg0), lower(arg1))
            "suggest" => suggest(model, lower(arg0), arg1, rest_after(line, 3))
            "who" => say(model, who(model.contacts, lower(arg0)))
            "show" => show(model, lower(arg0))
            "list" => say(model, list_text(model.contacts))
            "find" => find(model, rest_after(line, 1))
            "verify" => verify(model, lower(arg0), lower(strip_separators(rest_after(line, 2))))
            "unverify" => set_verified(model, lower(arg0), Bool.False)
            "email" => set_field(model, lower(arg0), "email", rest_after(line, 2))
            "phone" => set_field(model, lower(arg0), "phone", rest_after(line, 2))
            "note" => set_field(model, lower(arg0), "note", rest_after(line, 2))
            "remove" => remove(model, lower(arg0))
            "export" => export(model, lower(arg0))
            "play" | "challenge" => ch_start(model)
            "answer" | "guess" => ch_answer(model, rest_after(line, 1))
            "hint" => ch_hint(model)
            "next" => ch_next(model)
            "quit" => ch_quit(model)
            "import" => next(model, { contacts: model.contacts, selected: model.selected, importing: Bool.True, card: [], steps: 0, challenge: model.challenge, last_msg: "" }, "IMPORT paste vCard lines; END:VCARD adds the card, cancel stops")
            "help" | "usage" => say(model, help_text)
            "reset" | "clear" => init(0)
            _ => say(model, "ERROR unknown command ${cmd.command}")
        }
    }
}

say : Model, Str -> Model
say = |model, msg| {
    contacts: model.contacts,
    selected: model.selected,
    importing: model.importing,
    card: model.card,
    steps: model.steps + 1,
    challenge: model.challenge,
    last_msg: msg,
}

## Take the changed book, selection and import state from `changed`.
next : Model, Model, Str -> Model
next = |model, changed, msg| {
    contacts: changed.contacts,
    selected: changed.selected,
    importing: changed.importing,
    card: changed.card,
    steps: model.steps + 1,
    challenge: changed.challenge,
    last_msg: msg,
}

with_contacts : Model, List(Contact), Str, Str -> Model
with_contacts = |model, contacts, selected, msg| {
    contacts,
    selected,
    importing: model.importing,
    card: model.card,
    steps: model.steps + 1,
    challenge: model.challenge,
    last_msg: msg,
}

add : Model, Str, Str, U64 -> Model
add = |model, key, petname, argc| {
    if argc != 2 {
        say(model, "ERROR usage: add <key> <petname>")
    } else {
        match check_new(model.contacts, key, petname) {
            Err(msg) => say(model, msg)
            Ok(_) => {
                contact = { key, petname, suggested: [], verified: Bool.False, email: "", phone: "", note: "" }
                with_contacts(model, List.append(model.contacts, contact), petname, "ADDED ${petname} ${fingerprint(key)} (unverified)")
            }
        }
    }
}

check_new : List(Contact), Str, Str -> Try({}, Str)
check_new = |contacts, key, petname| {
    if !(valid_key(key)) {
        Err("ERROR a key is 16 to 128 letters and digits")
    } else if !(valid_petname(petname)) {
        Err("ERROR a petname is 1 to 32 of a-z 0-9 - _ .")
    } else if List.len(contacts) >= max_contacts {
        Err("ERROR the book is full (500)")
    } else {
        match by_key(contacts, key) {
            Ok(c) => Err("ERROR that key is already ${c.petname}")
            Err(_) => match by_petname(contacts, petname) {
                Ok(_) => Err("ERROR ${petname} is already your name for another key")
                Err(_) => Ok({})
            }
        }
    }
}

rename : Model, Str, Str -> Model
rename = |model, petname, new_name| match by_petname(model.contacts, petname) {
    Err(_) => say(model, "ERROR no contact named ${petname}")
    Ok(c) => {
        if !(valid_petname(new_name)) {
            say(model, "ERROR a petname is 1 to 32 of a-z 0-9 - _ .")
        } else if new_name != petname and is_found(by_petname(model.contacts, new_name)) {
            say(model, "ERROR ${new_name} is already your name for another key")
        } else {
            changed = { key: c.key, petname: new_name, suggested: c.suggested, verified: c.verified, email: c.email, phone: c.phone, note: c.note }
            with_contacts(model, replace(model.contacts, changed), new_name, "RENAMED ${petname} to ${new_name}")
        }
    }
}

suggest : Model, Str, Str, Str -> Model
suggest = |model, petname, from, name| match by_petname(model.contacts, petname) {
    Err(_) => say(model, "ERROR no contact named ${petname}")
    Ok(c) => {
        clean_from = clip(from)
        clean_name = clip(Str.trim(name))
        if clean_from == "" or clean_name == "" {
            say(model, "ERROR usage: suggest <petname> <from> <name>")
        } else {
            changed = add_suggestion(c, { from: clean_from, name: clean_name })
            msg = match clash(model.contacts, c.key, clean_name) {
                Ok(other) => "SUGGESTED ${clean_from} calls ${petname} \"${clean_name}\"; WARNING that is your name for ${other}"
                Err(_) => "SUGGESTED ${clean_from} calls ${petname} \"${clean_name}\""
            }
            with_contacts(model, replace(model.contacts, changed), petname, msg)
        }
    }
}

## A suggestion replaces the earlier one from the same person; the list
## keeps the newest eight.
add_suggestion : Contact, Suggestion -> Contact
add_suggestion = |c, s| {
    kept = List.append(List.keep_if(c.suggested, |old| old.from != s.from), s)
    trimmed = if List.len(kept) > max_suggestions { List.drop_first(kept, List.len(kept) - max_suggestions) } else { kept }
    { key: c.key, petname: c.petname, suggested: trimmed, verified: c.verified, email: c.email, phone: c.phone, note: c.note }
}

## The petname of a different contact that `name` matches, if any.
clash : List(Contact), Str, Str -> Try(Str, Str)
clash = |contacts, key, name| {
    wanted = lower(name)
    match List.first(List.keep_if(contacts, |c| c.key != key and c.petname == wanted)) {
        Ok(c) => Ok(c.petname)
        Err(_) => Err("NONE")
    }
}

## The name to show for a key: your petname when you have one, otherwise
## the names others suggest, marked as theirs.
who : List(Contact), Str -> Str
who = |contacts, key| match by_key(contacts, key) {
    Ok(c) => {
        mark = if c.verified { "verified" } else { "unverified" }
        "WHO ${fingerprint(key)} is ${c.petname} (${mark})"
    }
    Err(_) => "WHO ${fingerprint(key)} is not in your book"
}

show : Model, Str -> Model
show = |model, petname| match by_petname(model.contacts, petname) {
    Err(_) => say(model, "ERROR no contact named ${petname}")
    Ok(c) => with_contacts(model, model.contacts, c.petname, Str.join_with(detail_lines(model.contacts, c), "\n"))
}

detail_lines : List(Contact), Contact -> List(Str)
detail_lines = |contacts, c| {
    base = [
        "CONTACT ${c.petname}",
        "key ${c.key}",
        "fingerprint ${fingerprint(c.key)} ${if c.verified { "verified" } else { "unverified" }}",
    ]
    fields = List.concat(
        List.concat(
            if c.email == "" { [] } else { ["email ${c.email}"] },
            if c.phone == "" { [] } else { ["phone ${c.phone}"] },
        ),
        if c.note == "" { [] } else { ["note ${c.note}"] },
    )
    suggestions = List.map(c.suggested, |s| {
        warn = match clash(contacts, c.key, s.name) {
            Ok(other) => " (clashes with your ${other})"
            Err(_) => ""
        }
        "suggested by ${s.from}: \"${s.name}\"${warn}"
    })
    List.concat(List.concat(base, fields), suggestions)
}

list_text : List(Contact) -> Str
list_text = |contacts| {
    if List.is_empty(contacts) {
        "LIST (empty)"
    } else {
        lines = List.map(contacts, |c| "${c.petname} ${fingerprint(c.key)}${if c.verified { " verified" } else { "" }}")
        Str.join_with(List.concat(["LIST ${List.len(contacts).to_str()} contacts"], lines), "\n")
    }
}

find : Model, Str -> Model
find = |model, text| {
    needle = lower(Str.trim(text))
    if needle == "" {
        say(model, "ERROR usage: find <text>")
    } else {
        hits = List.keep_if(model.contacts, |c| matches(c, needle))
        if List.is_empty(hits) {
            say(model, "FOUND nothing for ${needle}")
        } else {
            say(model, Str.join_with(List.concat(["FOUND ${List.len(hits).to_str()}"], List.map(hits, |c| c.petname)), "\n"))
        }
    }
}

matches : Contact, Str -> Bool
matches = |c, needle| {
    Str.contains(c.petname, needle)
    or Str.contains(c.key, needle)
    or Str.contains(lower(c.email), needle)
    or Str.contains(lower(c.phone), needle)
    or Str.contains(lower(c.note), needle)
    or List.any(c.suggested, |s| Str.contains(lower(s.name), needle))
}

verify : Model, Str, Str -> Model
verify = |model, petname, typed| match by_petname(model.contacts, petname) {
    Err(_) => say(model, "ERROR no contact named ${petname}")
    Ok(c) => {
        n = List.len(Str.to_utf8(typed))
        if n < min_fingerprint {
            say(model, "ERROR type at least 8 characters of the fingerprint")
        } else if starts_with(c.key, typed) {
            set_verified(model, petname, Bool.True)
        } else {
            say(model, "MISMATCH ${typed} does not match ${petname}'s key ${fingerprint(c.key)}; not verified")
        }
    }
}

set_verified : Model, Str, Bool -> Model
set_verified = |model, petname, flag| match by_petname(model.contacts, petname) {
    Err(_) => say(model, "ERROR no contact named ${petname}")
    Ok(c) => {
        changed = { key: c.key, petname: c.petname, suggested: c.suggested, verified: flag, email: c.email, phone: c.phone, note: c.note }
        msg = if flag { "VERIFIED ${petname} ${fingerprint(c.key)}" } else { "UNVERIFIED ${petname}" }
        with_contacts(model, replace(model.contacts, changed), petname, msg)
    }
}

set_field : Model, Str, Str, Str -> Model
set_field = |model, petname, field, raw| match by_petname(model.contacts, petname) {
    Err(_) => say(model, "ERROR no contact named ${petname}")
    Ok(c) => {
        value = clip(Str.trim(raw))
        changed = if field == "email" {
            { key: c.key, petname: c.petname, suggested: c.suggested, verified: c.verified, email: value, phone: c.phone, note: c.note }
        } else if field == "phone" {
            { key: c.key, petname: c.petname, suggested: c.suggested, verified: c.verified, email: c.email, phone: value, note: c.note }
        } else {
            { key: c.key, petname: c.petname, suggested: c.suggested, verified: c.verified, email: c.email, phone: c.phone, note: value }
        }
        msg = if value == "" { "CLEARED ${field} for ${petname}" } else { "SET ${field} for ${petname}" }
        with_contacts(model, replace(model.contacts, changed), petname, msg)
    }
}

remove : Model, Str -> Model
remove = |model, petname| match by_petname(model.contacts, petname) {
    Err(_) => say(model, "ERROR no contact named ${petname}")
    Ok(c) => {
        selected = if model.selected == petname { "" } else { model.selected }
        with_contacts(model, List.keep_if(model.contacts, |x| x.key != c.key), selected, "REMOVED ${petname}")
    }
}

## ---- vCard ------------------------------------------------------------------

export : Model, Str -> Model
export = |model, which| {
    if which == "all" {
        if List.is_empty(model.contacts) {
            say(model, "ERROR the book is empty")
        } else {
            say(model, Str.join_with(List.fold(model.contacts, [], |acc, c| List.concat(acc, vcard_lines(c))), "\n"))
        }
    } else {
        match by_petname(model.contacts, which) {
            Ok(c) => say(model, Str.join_with(vcard_lines(c), "\n"))
            Err(_) => say(model, "ERROR no contact named ${which}")
        }
    }
}

vcard_lines : Contact -> List(Str)
vcard_lines = |c| {
    head = ["BEGIN:VCARD", "VERSION:4.0", "FN:${escape(c.petname)}"]
    nick = if List.is_empty(c.suggested) {
        []
    } else {
        ["NICKNAME:${Str.join_with(List.map(c.suggested, |s| escape(s.name)), ",")}"]
    }
    email = if c.email == "" { [] } else { ["EMAIL:${escape(c.email)}"] }
    phone = if c.phone == "" { [] } else { ["TEL:${escape(c.phone)}"] }
    note = if c.note == "" { [] } else { ["NOTE:${escape(c.note)}"] }
    tail = ["X-ID-KEY:${c.key}", "X-ID-VERIFIED:${if c.verified { "true" } else { "false" }}", "END:VCARD"]
    List.concat(List.concat(List.concat(List.concat(List.concat(head, nick), email), phone), note), tail)
}

## vCard text escaping: backslash, comma, semicolon.
escape : Str -> Str
escape = |s| {
    bytes = List.fold(Str.to_utf8(s), [], |acc, b| if b == 92 or b == 44 or b == 59 { List.concat(acc, [92, b]) } else { List.append(acc, b) })
    Str.from_utf8_lossy(bytes)
}

unescape : Str -> Str
unescape = |s| Str.from_utf8_lossy(unescape_bytes(Str.to_utf8(s), 0, []))

unescape_bytes : List(U8), U64, List(U8) -> List(U8)
unescape_bytes = |bytes, idx, acc| match List.get(bytes, idx) {
    Err(_) => acc
    Ok(b) => {
        if b == 92 {
            match List.get(bytes, idx + 1) {
                Ok(n) => {
                    out = if n == 110 or n == 78 { 32 } else { n }
                    unescape_bytes(bytes, idx + 2, List.append(acc, out))
                }
                Err(_) => acc
            }
        } else {
            unescape_bytes(bytes, idx + 1, List.append(acc, b))
        }
    }
}

import_line : Model, Str -> Model
import_line = |model, line| {
    upper_name = upper(property_name(line))
    if lower(line) == "cancel" {
        next(model, { contacts: model.contacts, selected: model.selected, importing: Bool.False, card: [], steps: 0, challenge: model.challenge, last_msg: "" }, "IMPORT cancelled")
    } else if upper(line) == "END:VCARD" {
        finish_import(model, model.card)
    } else if line == "" or upper_name == "BEGIN" or upper_name == "VERSION" {
        next(model, model, "IMPORT ${List.len(model.card).to_str()} lines")
    } else if List.len(model.card) >= max_card_lines {
        next(model, { contacts: model.contacts, selected: model.selected, importing: Bool.False, card: [], steps: 0, challenge: model.challenge, last_msg: "" }, "ERROR the vCard is too long; import stopped")
    } else {
        card = List.append(model.card, line)
        next(model, { contacts: model.contacts, selected: model.selected, importing: Bool.True, card, steps: 0, challenge: model.challenge, last_msg: "" }, "IMPORT ${List.len(card).to_str()} lines")
    }
}

finish_import : Model, List(Str) -> Model
finish_import = |model, card| {
    stopped = { contacts: model.contacts, selected: model.selected, importing: Bool.False, card: [], steps: 0, challenge: model.challenge, last_msg: "" }
    key = lower(Str.trim(card_value(card, "X-ID-KEY")))
    fn_name = sanitize_petname(card_value(card, "FN"))
    nicknames = List.keep_if(List.map(Str.split_on(card_raw(card, "NICKNAME"), ","), |n| clip(Str.trim(unescape(n)))), |n| n != "")
    email = clip(card_value(card, "EMAIL"))
    phone = clip(card_value(card, "TEL"))
    note = clip(card_value(card, "NOTE"))
    if !(valid_key(key)) {
        next(model, stopped, "ERROR the vCard has no valid X-ID-KEY; nothing imported")
    } else {
        match by_key(model.contacts, key) {
            Ok(existing) => {
                ## Your petname stays; the card's name becomes a suggestion.
                with_fn = if fn_name == "" or fn_name == existing.petname { existing } else { add_suggestion(existing, { from: "vcard", name: fn_name }) }
                merged = {
                    key: existing.key,
                    petname: existing.petname,
                    suggested: with_fn.suggested,
                    verified: existing.verified,
                    email: if email == "" { existing.email } else { email },
                    phone: if phone == "" { existing.phone } else { phone },
                    note: if note == "" { existing.note } else { note },
                }
                with_nicks = List.fold(nicknames, merged, |c, n| add_suggestion(c, { from: "vcard", name: n }))
                next(model, { contacts: replace(model.contacts, with_nicks), selected: existing.petname, importing: Bool.False, card: [], steps: 0, challenge: model.challenge, last_msg: "" }, "MERGED vCard into ${existing.petname}; your petname kept")
            }
            Err(_) => {
                if List.len(model.contacts) >= max_contacts {
                    next(model, stopped, "ERROR the book is full (500)")
                } else {
                    base_name = if fn_name == "" { "contact-${Str.from_utf8_lossy(List.take_first(Str.to_utf8(key), 6))}" } else { fn_name }
                    petname = if is_found(by_petname(model.contacts, base_name)) { "${clip_bytes(base_name, 25)}-${Str.from_utf8_lossy(List.take_first(Str.to_utf8(key), 6))}" } else { base_name }
                    ## A verification claim in someone else's file is not yours.
                    fresh = { key, petname, suggested: [], verified: Bool.False, email, phone, note }
                    with_nicks = List.fold(nicknames, fresh, |c, n| add_suggestion(c, { from: "vcard", name: n }))
                    next(model, { contacts: List.append(model.contacts, with_nicks), selected: petname, importing: Bool.False, card: [], steps: 0, challenge: model.challenge, last_msg: "" }, "IMPORTED ${petname} ${fingerprint(key)} (unverified)")
                }
            }
        }
    }
}

## The raw value of the first card line whose property name (before any
## `;` parameters) is `name`.
card_raw : List(Str), Str -> Str
card_raw = |card, name| match List.first(List.keep_if(card, |l| upper(property_name(l)) == name)) {
    Ok(l) => after_colon(l)
    Err(_) => ""
}

card_value : List(Str), Str -> Str
card_value = |card, name| unescape(card_raw(card, name))

property_name : Str -> Str
property_name = |line| {
    bytes = Str.to_utf8(line)
    Str.from_utf8_lossy(List.take_first(bytes, scan_until(bytes, 0, |b| b == 58 or b == 59)))
}

after_colon : Str -> Str
after_colon = |line| {
    bytes = Str.to_utf8(line)
    at = scan_until(bytes, 0, |b| b == 58)
    if at >= List.len(bytes) { "" } else { Str.from_utf8_lossy(List.drop_first(bytes, at + 1)) }
}

## A card's name as a petname: lowercased, spaces to `-`, other characters
## dropped, at most 32 bytes.
sanitize_petname : Str -> Str
sanitize_petname = |name| {
    bytes = List.keep_if(
        List.map(Str.to_utf8(lower(Str.trim(name))), |b| if b == 32 { 45 } else { b }),
        is_petname_byte,
    )
    Str.from_utf8_lossy(List.take_first(bytes, 32))
}

## ---- helpers ----------------------------------------------------------------

is_found : Try(Contact, Str) -> Bool
is_found = |r| match r {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

by_key : List(Contact), Str -> Try(Contact, Str)
by_key = |contacts, key| match List.first(List.keep_if(contacts, |c| c.key == key)) {
    Ok(c) => Ok(c)
    Err(_) => Err("NONE")
}

by_petname : List(Contact), Str -> Try(Contact, Str)
by_petname = |contacts, petname| match List.first(List.keep_if(contacts, |c| c.petname == petname)) {
    Ok(c) => Ok(c)
    Err(_) => Err("NONE")
}

replace : List(Contact), Contact -> List(Contact)
replace = |contacts, changed| List.map(contacts, |c| if c.key == changed.key { changed } else { c })

valid_key : Str -> Bool
valid_key = |key| {
    bytes = Str.to_utf8(key)
    n = List.len(bytes)
    n >= 16 and n <= 128 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57))
}

valid_petname : Str -> Bool
valid_petname = |name| {
    bytes = Str.to_utf8(name)
    n = List.len(bytes)
    n >= 1 and n <= 32 and List.all(bytes, is_petname_byte) and name != "all"
}

is_petname_byte : U8 -> Bool
is_petname_byte = |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46

## The key in groups of four, first sixteen characters: `abcd-efgh-ijkl-mnop`.
fingerprint : Str -> Str
fingerprint = |key| {
    bytes = List.take_first(Str.to_utf8(key), 16)
    groups = [List.sublist(bytes, { start: 0, len: 4 }), List.sublist(bytes, { start: 4, len: 4 }), List.sublist(bytes, { start: 8, len: 4 }), List.sublist(bytes, { start: 12, len: 4 })]
    Str.join_with(List.map(List.keep_if(groups, |g| !(List.is_empty(g))), Str.from_utf8_lossy), "-")
}

strip_separators : Str -> Str
strip_separators = |s| Str.from_utf8_lossy(List.keep_if(Str.to_utf8(s), |b| b != 45 and b != 32 and b != 58))

starts_with : Str, Str -> Bool
starts_with = |s, prefix| {
    p = Str.to_utf8(prefix)
    List.take_first(Str.to_utf8(s), List.len(p)) == p
}

lower : Str -> Str
lower = |s| Str.from_utf8_lossy(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

upper : Str -> Str
upper = |s| Str.from_utf8_lossy(List.map(Str.to_utf8(s), |b| if b >= 97 and b <= 122 { b - 32 } else { b }))

clip : Str -> Str
clip = |s| clip_bytes(s, max_field)

## At most `n` bytes, never splitting a UTF-8 character.
clip_bytes : Str, U64 -> Str
clip_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) <= n { s } else { Str.from_utf8_lossy(List.take_first(bytes, char_boundary(bytes, n))) }
}

char_boundary : List(U8), U64 -> U64
char_boundary = |bytes, n| {
    b = List.get(bytes, n) ?? 0
    if n == 0 or b < 128 or b >= 192 { n } else { char_boundary(bytes, n - 1) }
}

scan_until : List(U8), U64, (U8 -> Bool) -> U64
scan_until = |bytes, idx, stop| match List.get(bytes, idx) {
    Ok(b) => if stop(b) { idx } else { scan_until(bytes, idx + 1, stop) }
    Err(_) => idx
}

## The text after the first `n` space-separated words, with its own spacing.
rest_after : Str, U64 -> Str
rest_after = |line, n| Str.trim(Str.from_utf8_lossy(skip_words(Str.to_utf8(Str.trim(line)), 0, n)))

skip_words : List(U8), U64, U64 -> List(U8)
skip_words = |bytes, idx, n| {
    if n == 0 {
        List.drop_first(bytes, idx)
    } else {
        word_end = scan_until(bytes, idx, |b| b == 32)
        after = scan_until(bytes, word_end, |b| b != 32)
        skip_words(bytes, after, n - 1)
    }
}


## ---- arcade challenge --------------------------------------------------------
##
## A six-round campaign over a seeded fictional book (mira, theo, priya,
## bob -- invented entries, never the player's own contacts, which the
## challenge neither reads nor changes). Rounds escalate from plain
## recall to the petname rules themselves: suggestions never outrank
## your petname, clashes, fingerprints, verification, and why an imported
## verification claim is ignored. Three tries per round; exhausting them
## costs one of three lives. A hint costs 25 points from that round's
## award. Correct answers build a streak worth +10 per link. Finish
## round six with a life left to win, graded S/A/B/C/D by score; lose
## the last life and the campaign ends at once.

ChRound : { clue : Str, answer : Str, alt : Str, hint_text : Str, points : U64 }

ch_rounds : List(ChRound)
ch_rounds = [
    {
        clue: "Recall: the seeded book lists mira (mira@example.org, chess club captain), theo (telescope nights), priya (garden rota) and bob. Whose email is mira@example.org and who captains chess? Answer their petname.",
        answer: "mira",
        alt: "",
        hint_text: "the chess captain's petname is also the part before the @ in that email",
        points: 100,
    },
    {
        clue: "Sam suggests calling theo \"Teddy\". The name shown for theo's key is your petname or Sam's suggestion? Answer the name shown.",
        answer: "theo",
        alt: "",
        hint_text: "your petname always wins over names other people suggest",
        points: 150,
    },
    {
        clue: "Mira's key starts k7x9m2p4q8r3s6t1. Type the first eight fingerprint characters, in groups of four, as the other device would show them.",
        answer: "k7x9m2p4",
        alt: "",
        hint_text: "two groups of four, joined by a dash, from the start of the key",
        points: 200,
    },
    {
        clue: "Eve suggests calling a stranger's key \"mira\", which is already your petname for a different key. What one word does the book flag that as?",
        answer: "clash",
        alt: "warning",
        hint_text: "a look-alike borrowing a trusted name is flagged as a c----",
        points: 250,
    },
    {
        clue: "To verify a contact you type leading fingerprint characters read from their device. At least how many must match?",
        answer: "8",
        alt: "eight",
        hint_text: "a single digit: more than four, fewer than twelve",
        points: 300,
    },
    {
        clue: "An imported vCard for priya claims X-ID-VERIFIED:true. After import, priya's verification state is what?",
        answer: "unverified",
        alt: "notverified",
        hint_text: "a verification claim in someone else's file is not yours",
        points: 400,
    },
]

ch_buttons : Str
ch_buttons = "[Play] [Answer] [Hint] [Next] [Quit]"

ch_round_at : U64 -> ChRound
ch_round_at = |round| List.get(ch_rounds, if round == 0 { 0 } else { round - 1 }) ?? { clue: "", answer: "", alt: "", hint_text: "", points: 0 }

ch_with : Model, Challenge, Str -> Model
ch_with = |model, challenge, msg| {
    contacts: model.contacts,
    selected: model.selected,
    importing: model.importing,
    card: model.card,
    steps: model.steps + 1,
    challenge,
    last_msg: msg,
}

ch_status : Challenge -> Str
ch_status = |c| "CHALLENGE round ${c.round.to_str()}/6 score ${c.score.to_str()} streak ${c.streak.to_str()} lives ${c.lives.to_str()} tries ${c.tries.to_str()}"

ch_danger : Challenge -> Str
ch_danger = |c| {
    if c.phase == "ask" and c.tries == 1 {
        "\nDANGER: last try this round -- miss and you lose a life"
    } else if (c.phase == "ask" or c.phase == "between") and c.lives == 1 {
        "\nDANGER: one life left"
    } else {
        ""
    }
}

ch_prompt : Challenge -> Str
ch_prompt = |c| {
    r = ch_round_at(c.round)
    "${ch_status(c)} for ${r.points.to_str()} pts\n${r.clue}\nanswer <text> | hint (-25 pts) | quit\n${ch_buttons}${ch_danger(c)}"
}

ch_grade : U64 -> Str
ch_grade = |score| {
    if score >= 1300 { "S" } else if score >= 1000 { "A" } else if score >= 700 { "B" } else if score >= 400 { "C" } else { "D" }
}

ch_start : Model -> Model
ch_start = |model| {
    c = { phase: "ask", round: 1, score: 0, streak: 0, lives: 3, tries: 3, hinted: Bool.False, hints: 0, correct: 0 }
    ch_with(model, c, "=== CONTACTS CHALLENGE === six rounds over a seeded fictional book; your own book is untouched. 3 tries a round, 3 lives, hint costs 25 pts.\n${ch_prompt(c)}")
}

ch_norm : Str -> Str
ch_norm = |text| strip_separators(lower(Str.trim(text)))

ch_answer : Model, Str -> Model
ch_answer = |model, text| {
    c = model.challenge
    if c.phase == "off" {
        say(model, "ERROR no challenge running; type play to start")
    } else if c.phase == "between" {
        say(model, "ERROR round ${c.round.to_str()} is resolved; type next\n${ch_buttons}")
    } else if c.phase == "won" or c.phase == "lost" {
        say(model, "ERROR the challenge is over; type play to run it again or quit\n${ch_buttons}")
    } else if ch_norm(text) == "" {
        say(model, "ERROR usage: answer <text>\n${ch_buttons}")
    } else {
        r = ch_round_at(c.round)
        guess = ch_norm(text)
        if guess == ch_norm(r.answer) or (r.alt != "" and guess == ch_norm(r.alt)) {
            award = r.points + c.streak * 10 - (if c.hinted { 25 } else { 0 })
            done = { phase: "between", round: c.round, score: c.score + award, streak: c.streak + 1, lives: c.lives, tries: c.tries, hinted: c.hinted, hints: c.hints, correct: c.correct + 1 }
            if c.round >= 6 {
                won = { phase: "won", round: done.round, score: done.score, streak: done.streak, lives: done.lives, tries: done.tries, hinted: done.hinted, hints: done.hints, correct: done.correct }
                ch_with(model, won, "CORRECT +${award.to_str()} pts\n=== CHALLENGE WIN === grade ${ch_grade(won.score)} score ${won.score.to_str()} correct ${won.correct.to_str()}/6 lives ${won.lives.to_str()} hints ${won.hints.to_str()}\ntype play to run it again, quit to return to the book\n${ch_buttons}")
            } else {
                ch_with(model, done, "CORRECT +${award.to_str()} pts -- streak ${done.streak.to_str()}\n${ch_status(done)}\ntype next for round ${(c.round + 1).to_str()}\n${ch_buttons}${ch_danger(done)}")
            }
        } else {
            tries = c.tries - 1
            if tries > 0 {
                hurt = { phase: "ask", round: c.round, score: c.score, streak: 0, lives: c.lives, tries, hinted: c.hinted, hints: c.hints, correct: c.correct }
                ch_with(model, hurt, "WRONG \"${Str.trim(text)}\" -- streak lost, ${tries.to_str()} ${if tries == 1 { "try" } else { "tries" }} left\n${ch_prompt(hurt)}")
            } else {
                lives = c.lives - 1
                if lives == 0 {
                    lost = { phase: "lost", round: c.round, score: c.score, streak: 0, lives, tries: 0, hinted: c.hinted, hints: c.hints, correct: c.correct }
                    ch_with(model, lost, "WRONG -- out of tries; the answer was ${r.answer}\n=== CHALLENGE LOSE === out of lives on round ${c.round.to_str()}/6 score ${lost.score.to_str()} correct ${lost.correct.to_str()}/6\ntype play to try again, quit to return to the book\n${ch_buttons}")
                } else if c.round >= 6 {
                    won = { phase: "won", round: c.round, score: c.score, streak: 0, lives, tries: 0, hinted: c.hinted, hints: c.hints, correct: c.correct }
                    ch_with(model, won, "WRONG -- out of tries; the answer was ${r.answer}, and a life is lost\n=== CHALLENGE WIN === you reached the end with ${lives.to_str()} ${if lives == 1 { "life" } else { "lives" }} left; grade ${ch_grade(won.score)} score ${won.score.to_str()} correct ${won.correct.to_str()}/6\ntype play to run it again, quit to return to the book\n${ch_buttons}")
                } else {
                    hurt = { phase: "between", round: c.round, score: c.score, streak: 0, lives, tries: 0, hinted: c.hinted, hints: c.hints, correct: c.correct }
                    ch_with(model, hurt, "WRONG -- out of tries; the answer was ${r.answer}, and a life is lost\n${ch_status(hurt)}\ntype next for round ${(c.round + 1).to_str()}\n${ch_buttons}${ch_danger(hurt)}")
                }
            }
        }
    }
}

ch_hint : Model -> Model
ch_hint = |model| {
    c = model.challenge
    if c.phase != "ask" {
        say(model, "ERROR hints are for a live round; type play to start\n${ch_buttons}")
    } else if c.hinted {
        say(model, "HINT already used this round (no extra cost): ${ch_round_at(c.round).hint_text}\n${ch_buttons}${ch_danger(c)}")
    } else {
        hinted = { phase: c.phase, round: c.round, score: c.score, streak: c.streak, lives: c.lives, tries: c.tries, hinted: Bool.True, hints: c.hints + 1, correct: c.correct }
        ch_with(model, hinted, "HINT (-25 pts from this round's award): ${ch_round_at(c.round).hint_text}\n${ch_status(hinted)}\n${ch_buttons}${ch_danger(hinted)}")
    }
}

ch_next : Model -> Model
ch_next = |model| {
    c = model.challenge
    if c.phase == "between" {
        fresh = { phase: "ask", round: c.round + 1, score: c.score, streak: c.streak, lives: c.lives, tries: 3, hinted: Bool.False, hints: c.hints, correct: c.correct }
        ch_with(model, fresh, ch_prompt(fresh))
    } else if c.phase == "ask" {
        say(model, "ERROR answer round ${c.round.to_str()} first (or quit)\n${ch_buttons}")
    } else if c.phase == "won" or c.phase == "lost" {
        say(model, "ERROR the challenge is over; type play to run it again or quit\n${ch_buttons}")
    } else {
        say(model, "ERROR no challenge running; type play to start")
    }
}

ch_quit : Model -> Model
ch_quit = |model| {
    c = model.challenge
    if c.phase == "off" {
        say(model, "ERROR no challenge running; type play to start")
    } else {
        ch_with(model, ch_off, "CHALLENGE QUIT score ${c.score.to_str()} correct ${c.correct.to_str()}/6 -- back to the book, untouched")
    }
}

## ---- views -----------------------------------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    items = if List.is_empty(model.contacts) {
        [Ui.item_text("(no contacts yet)")]
    } else {
        List.map(model.contacts, |c| Ui.item_text("${c.petname} ${fingerprint(c.key)}${if c.verified { " verified" } else { "" }}"))
    }
    challenge_card = if model.challenge.phase == "off" {
        []
    } else {
        [Ui.card("Challenge", [Ui.text(ch_status(model.challenge)), Ui.text(ch_buttons)])]
    }
    detail = match by_petname(model.contacts, model.selected) {
        Ok(c) => [Ui.card(c.petname, List.map(detail_lines(model.contacts, c), Ui.text))]
        Err(_) => []
    }
    # Keep data lines separate: Ui.text deliberately strips control
    # characters, including embedded line endings.
    result = if Str.starts_with(model.last_msg, "BEGIN:VCARD\n") {
        [Ui.card("vCard export", List.map(Str.split_on(model.last_msg, "\n"), Ui.text))]
    } else {
        [Ui.text("Status: ${model.last_msg}")]
    }
    selected_export = match by_petname(model.contacts, model.selected) {
        Ok(c) => [Ui.action("export_selected", "export ${c.petname}", "Export selected contact as vCard")]
        Err(_) => []
    }
    root = Ui.document([
        Ui.page("Contacts", List.concat(
            [
                Ui.heading(1, "Contacts"),
                Ui.text("Your petnames always win; names others suggest are marked as theirs."),
                Ui.card("Book", [Ui.list("unordered", items)]),
            ],
            List.concat(challenge_card, List.concat(detail, List.append(result, Ui.text(help_text)))),
        )),
    ])
    Ui.render_json(
        Ui.doc("Contacts", root, List.concat(
            [
                Ui.action("list", "list", "List contacts"),
                Ui.action("export", "export all", "Export all as vCard"),
                Ui.action("import", "import", "Import a vCard"),
                Ui.action("reset", "reset", "Reset contacts"),
                Ui.action("help", "help", "Show help"),
            ],
            List.concat(selected_export, if model.challenge.phase == "off" {
                []
            } else {
                [
                    Ui.action("play", "play", "Play challenge"),
                    Ui.action("answer", "answer", "Answer"),
                    Ui.action("hint", "hint", "Hint (-25 pts)"),
                    Ui.action("next", "next", "Next round"),
                    Ui.action("quit", "quit", "Quit challenge"),
                ]
            }),
        )),
    )
}

stdio_view : Model -> Str
stdio_view = |model| {
    mode = if model.importing { " importing" } else { "" }
    header = "CONTACTS ${List.len(model.contacts).to_str()}${mode}"
    challenge_lines = if model.challenge.phase == "off" {
        []
    } else {
        [ch_status(model.challenge), ch_buttons]
    }
    body = Str.split_on(model.last_msg, "\n")
    preview = if Str.starts_with(model.last_msg, "BEGIN:VCARD\n") {
        List.concat(
            ["vCard text only. Copy from the first BEGIN:VCARD through the last END:VCARD, or download a .vcf in Launchpad."],
            body,
        )
    } else {
        body
    }
    Line.format_lines(List.concat(List.concat([header], preview), challenge_lines))
}

## ---- records, snapshot, restore ----------------------------------------------

contact_json : Contact -> RocJson
contact_json = |c| RocJson.Object([
    { key: "key", value: RocJson.String(c.key) },
    { key: "petname", value: RocJson.String(c.petname) },
    {
        key: "suggested",
        value: RocJson.Array(List.map(c.suggested, |s| RocJson.Object([
            { key: "from", value: RocJson.String(s.from) },
            { key: "name", value: RocJson.String(s.name) },
        ]))),
    },
    { key: "verified", value: RocJson.Bool(c.verified) },
    { key: "email", value: RocJson.String(c.email) },
    { key: "phone", value: RocJson.String(c.phone) },
    { key: "note", value: RocJson.String(c.note) },
])

records : Model -> Str
records = |model| encode_or_empty(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("contacts") },
        {
            key: "contacts",
            value: RocJson.Array(List.map(model.contacts, |c| RocJson.Object([
                { key: "petname", value: RocJson.String(c.petname) },
                { key: "uri", value: RocJson.String(item_uri(c.petname)) },
                { key: "key", value: RocJson.String(c.key) },
                { key: "verified", value: RocJson.Bool(c.verified) },
            ]))),
        },
    ]),
)

## Pure app: it asks the host for nothing.
wants : Model -> Str
wants = |_model| "{}"

## While the challenge is off the snapshot is byte-identical to the
## pre-challenge format; a live (or finished) challenge rides along in
## its own object, and a legacy snapshot without one restores off.
snapshot : Model -> Str
snapshot = |model| {
    base = [
        { key: "steps", value: RocJson.Number(model.steps.to_str()) },
        { key: "selected", value: RocJson.String(model.selected) },
        { key: "contacts", value: RocJson.Array(List.map(model.contacts, contact_json)) },
    ]
    c = model.challenge
    fields = if c.phase == "off" {
        base
    } else {
        List.append(base, {
            key: "challenge",
            value: RocJson.Object([
                { key: "phase", value: RocJson.String(c.phase) },
                { key: "round", value: RocJson.Number(c.round.to_str()) },
                { key: "score", value: RocJson.Number(c.score.to_str()) },
                { key: "streak", value: RocJson.Number(c.streak.to_str()) },
                { key: "lives", value: RocJson.Number(c.lives.to_str()) },
                { key: "tries", value: RocJson.Number(c.tries.to_str()) },
                { key: "hinted", value: RocJson.Bool(c.hinted) },
                { key: "hints", value: RocJson.Number(c.hints.to_str()) },
                { key: "correct", value: RocJson.Number(c.correct.to_str()) },
            ]),
        })
    }
    encode_or_empty(RocJson.Object(fields))
}

ch_cap : U64, U64 -> U64
ch_cap = |n, cap| if n > cap { cap } else { n }

## A restored challenge is re-checked and clamped the way the book is;
## anything unrecognised (including a legacy snapshot) restores off.
ch_restore : RocJson -> Challenge
ch_restore = |doc| match RocJson.get(doc, "challenge") {
    Err(_) => ch_off
    Ok(v) => {
        phase = str_field(v, "phase")
        if phase != "ask" and phase != "between" and phase != "won" and phase != "lost" {
            ch_off
        } else {
            round = RocJson.get_number_u64_or(v, "round", 1)
            lives = ch_cap(RocJson.get_number_u64_or(v, "lives", 3), 3)
            {
                phase: if (phase == "ask" or phase == "between") and lives == 0 { "lost" } else { phase },
                round: if round == 0 { 1 } else { ch_cap(round, 6) },
                score: ch_cap(RocJson.get_number_u64_or(v, "score", 0), 10000),
                streak: ch_cap(RocJson.get_number_u64_or(v, "streak", 0), 6),
                lives,
                tries: ch_cap(RocJson.get_number_u64_or(v, "tries", 3), 3),
                hinted: match RocJson.get(v, "hinted") {
                    Ok(b) => match RocJson.as_bool(b) {
                        Ok(flag) => flag
                        Err(_) => Bool.False
                    }
                    Err(_) => Bool.False
                },
                hints: ch_cap(RocJson.get_number_u64_or(v, "hints", 0), 6),
                correct: ch_cap(RocJson.get_number_u64_or(v, "correct", 0), 6),
            }
        }
    }
}

## Restore re-checks every contact the way `add` would, so a damaged or
## hand-edited snapshot cannot smuggle in a duplicate key or petname.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) => {
        contacts = List.fold(RocJson.get_array_or(doc, "contacts", []), [], |acc, v| {
            key = lower(str_field(v, "key"))
            petname = lower(str_field(v, "petname"))
            match check_new(acc, key, petname) {
                Ok(_) => {
                    suggested = List.take_last(
                        List.keep_if(
                            List.map(RocJson.get_array_or(v, "suggested", []), |s| { from: clip(str_field(s, "from")), name: clip(str_field(s, "name")) }),
                            |s| s.from != "" and s.name != "",
                        ),
                        max_suggestions,
                    )
                    verified = match RocJson.get(v, "verified") {
                        Ok(b) => match RocJson.as_bool(b) {
                            Ok(flag) => flag
                            Err(_) => Bool.False
                        }
                        Err(_) => Bool.False
                    }
                    List.append(acc, { key, petname, suggested, verified, email: clip(str_field(v, "email")), phone: clip(str_field(v, "phone")), note: clip(str_field(v, "note")) })
                }
                Err(_) => acc
            }
        })
        selected = str_field(doc, "selected")
        {
            contacts,
            selected: if is_found(by_petname(contacts, selected)) { selected } else { "" },
            importing: Bool.False,
            card: [],
            steps: RocJson.get_number_u64_or(doc, "steps", 0),
            challenge: ch_restore(doc),
            last_msg: "RESTORED ${List.len(contacts).to_str()} contacts",
        }
    }
}

str_field : RocJson, Str -> Str
str_field = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(t) => Line.format_line(t)
        Err(_) => ""
    }
    Err(_) => ""
}

encode_or_empty = |value| match RocJson.encode(value) {
    Ok(t) => t
    Err(_) => "{}"
}

## ---- tests -------------------------------------------------------------------

alice : Str
alice = "k7x9m2p4q8r3s6t1abcdefgh"

bob : Str
bob = "z1y2x3w4v5u6t7s8qrstuvwx"

run : List(Str) -> Model
run = |lines| List.fold(lines, init(0), |acc, line| update(acc, 1, line))

msg_of : List(Str) -> Str
msg_of = |lines| run(lines).last_msg

expect msg_of(["add ${alice} alice"]) == "ADDED alice k7x9-m2p4-q8r3-s6t1 (unverified)"
expect msg_of(["add ${alice} alice", "add ${alice} al"]) == "ERROR that key is already alice"
expect msg_of(["add ${alice} alice", "add ${bob} alice"]) == "ERROR alice is already your name for another key"
expect msg_of(["add short alice"]) == "ERROR a key is 16 to 128 letters and digits"
expect msg_of(["add ${alice} Al!ce"]) == "ERROR a petname is 1 to 32 of a-z 0-9 - _ ."
expect msg_of(["add ${alice}"]) == "ERROR usage: add <key> <petname>"
expect msg_of(["add ${alice} alice", "who ${alice}"]) == "WHO k7x9-m2p4-q8r3-s6t1 is alice (unverified)"
expect msg_of(["who ${bob}"]) == "WHO z1y2-x3w4-v5u6-t7s8 is not in your book"
expect msg_of(["add ${alice} alice", "rename alice ally", "who ${alice}"]) == "WHO k7x9-m2p4-q8r3-s6t1 is ally (unverified)"
expect msg_of(["add ${alice} alice", "add ${bob} bob", "rename bob alice"]) == "ERROR alice is already your name for another key"
expect msg_of(["add ${alice} alice", "suggest alice carol Alice Smith"]) == "SUGGESTED carol calls alice \"Alice Smith\""
expect msg_of(["add ${alice} alice", "add ${bob} mallory", "suggest mallory eve alice"]) == "SUGGESTED eve calls mallory \"alice\"; WARNING that is your name for alice"
expect Str.contains(msg_of(["add ${alice} alice", "add ${bob} mallory", "suggest mallory eve Alice", "show mallory"]), "suggested by eve: \"Alice\" (clashes with your alice)")
expect List.len((List.first(run(["add ${alice} alice", "suggest alice a x", "suggest alice a y"]).contacts) ?? { key: "", petname: "", suggested: [], verified: Bool.False, email: "", phone: "", note: "" }).suggested) == 1
expect msg_of(["add ${alice} alice", "verify alice k7x9-m2p4"]) == "VERIFIED alice k7x9-m2p4-q8r3-s6t1"
expect msg_of(["add ${alice} alice", "verify alice K7X9 M2P4 Q8"]) == "VERIFIED alice k7x9-m2p4-q8r3-s6t1"
expect msg_of(["add ${alice} alice", "verify alice k7x9-m2p5"]) == "MISMATCH k7x9m2p5 does not match alice's key k7x9-m2p4-q8r3-s6t1; not verified"
expect msg_of(["add ${alice} alice", "verify alice k7x9"]) == "ERROR type at least 8 characters of the fingerprint"
expect msg_of(["add ${alice} alice", "verify alice k7x9m2p4", "who ${alice}"]) == "WHO k7x9-m2p4-q8r3-s6t1 is alice (verified)"
expect msg_of(["add ${alice} alice", "verify alice k7x9m2p4", "unverify alice", "who ${alice}"]) == "WHO k7x9-m2p4-q8r3-s6t1 is alice (unverified)"
expect msg_of(["add ${alice} alice", "email alice alice@example.org", "note alice met at the, conference; 2026", "find CONFERENCE"]) == "FOUND 1\nalice"
expect msg_of(["add ${alice} alice", "find zzz"]) == "FOUND nothing for zzz"
expect msg_of(["add ${alice} alice", "add ${bob} bob", "list"]) == "LIST 2 contacts\nalice k7x9-m2p4-q8r3-s6t1\nbob z1y2-x3w4-v5u6-t7s8"
expect msg_of(["list"]) == "LIST (empty)"
expect msg_of(["add ${alice} alice", "remove alice", "list"]) == "LIST (empty)"
expect msg_of(["remove nobody"]) == "ERROR no contact named nobody"
expect msg_of(["add ${alice} alice", "email alice a@b.c", "email alice"]) == "CLEARED email for alice"
expect msg_of(["frob"]) == "ERROR unknown command frob"

expect {
    out = msg_of(["add ${alice} alice", "email alice alice@example.org", "note alice met at the, conference; 2026", "suggest alice carol Ally", "export alice"])
    out == "BEGIN:VCARD\nVERSION:4.0\nFN:alice\nNICKNAME:Ally\nEMAIL:alice@example.org\nNOTE:met at the\\, conference\\; 2026\nX-ID-KEY:${alice}\nX-ID-VERIFIED:false\nEND:VCARD"
}

## Export then import into a fresh book gives the same contact, unverified.
expect {
    exported = msg_of(["add ${alice} alice", "email alice alice@example.org", "note alice met at the, conference; 2026", "suggest alice carol Ally", "verify alice k7x9m2p4", "export alice"])
    lines = List.concat(["import"], Str.split_on(exported, "\n"))
    m = run(lines)
    c = List.first(m.contacts) ?? { key: "", petname: "", suggested: [], verified: Bool.True, email: "", phone: "", note: "" }
    m.last_msg == "IMPORTED alice k7x9-m2p4-q8r3-s6t1 (unverified)" and c.key == alice and c.note == "met at the, conference; 2026" and c.email == "alice@example.org" and !c.verified and !m.importing and List.len(c.suggested) == 1
}

## Importing a card for a key you know keeps your petname.
expect {
    m = run(["add ${alice} ally", "import", "BEGIN:VCARD", "FN:Alice Smith", "TEL;TYPE=cell:+1 555 0100", "X-ID-KEY:${alice}", "END:VCARD", "show ally"])
    Str.contains(m.last_msg, "phone +1 555 0100") and Str.contains(m.last_msg, "suggested by vcard: \"alice-smith\"") and List.len(m.contacts) == 1
}

## A card whose name you already use for another key gets a distinct petname.
expect msg_of(["add ${bob} alice", "import", "FN:Alice", "X-ID-KEY:${alice}", "END:VCARD"]) == "IMPORTED alice-k7x9m2 k7x9-m2p4-q8r3-s6t1 (unverified)"
expect msg_of(["import", "FN:Nobody", "END:VCARD"]) == "ERROR the vCard has no valid X-ID-KEY; nothing imported"
expect msg_of(["import", "FN:Nobody", "cancel"]) == "IMPORT cancelled"
expect !run(["import", "FN:Nobody", "cancel"]).importing

expect {
    m = run(["add ${alice} alice", "add ${bob} bob", "suggest bob dan Robert", "verify bob z1y2x3w4", "note bob hello", "show bob"])
    r = restore(snapshot(m))
    r.contacts == m.contacts and r.selected == "bob" and r.steps == m.steps
}
expect restore("{{nope").contacts == []
expect List.len(restore("{\"contacts\":[{\"key\":\"${alice}\",\"petname\":\"a\"},{\"key\":\"${alice}\",\"petname\":\"b\"},{\"key\":\"${bob}\",\"petname\":\"a\"}]}").contacts) == 1
expect Str.contains(stdio_view(run(["add ${alice} alice"])), "CONTACTS 1")
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
expect Str.contains(view(run(["add ${alice} alice", "show alice"])), "fingerprint k7x9-m2p4-q8r3-s6t1 unverified")
expect !Line.has_escape(stdio_view(run(["add ${alice} alice", "note alice \u(001b)[31mred"])))

expect {
    selected = run(["add ${alice} alice", "add ${bob} bob", "export alice"])
    book = run(["add ${alice} alice", "add ${bob} bob", "export all"])
    failed = run(["export all"])
    sv = stdio_view(selected)
    bv = stdio_view(book)
    Str.contains(sv, "vCard text only.")
    and Str.contains(sv, selected.last_msg)
    and !Str.contains(sv, "FN:bob")
    and Str.contains(bv, book.last_msg)
    and Str.contains(bv, "FN:bob")
    and !Str.contains(stdio_view(failed), "vCard text only.")
}
expect Str.contains(records(run(["add ${alice} alice"])), "\"petname\":\"alice\"")

## UX conformance oracle: help/usage preserve state without leaking across mutations; reset/clear restore init(0); semantic view exposes help and reset.
expect {
    m_added = run(["add ${alice} alice", "verify alice k7x9-m2p4"])
    m_help = update(m_added, 1, "help")
    m_usage = update(m_added, 1, "usage")
    m_after = update(m_help, 1, "list")
    m_reset = update(m_added, 1, "reset")
    m_clear = update(m_added, 1, "clear")
    m_help.last_msg == help_text
    and m_usage.last_msg == help_text
    and m_help.contacts == m_added.contacts
    and !Str.contains(m_after.last_msg, "Commands:")
    and m_reset.contacts == []
    and m_reset.selected == ""
    and m_reset.last_msg == "READY contacts"
    and m_clear.contacts == []
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}

## Arcade challenge: a clean sweep wins with grade S (100+160+220+280+340+450).
expect {
    m = run(["play", "answer mira", "next", "answer theo", "next", "answer k7x9-m2p4", "next", "guess clash", "next", "answer 8", "next", "answer unverified"])
    m.challenge.phase == "won" and m.challenge.score == 1550 and m.challenge.correct == 6 and Str.contains(m.last_msg, "CHALLENGE WIN") and Str.contains(m.last_msg, "grade S")
}
## Three failed rounds spend all three lives and lose, with DANGER on the way.
expect {
    hurt = run(["challenge", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope"])
    m = run(["challenge", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope", "next", "answer nope", "answer nope", "answer nope"])
    Str.contains(hurt.last_msg, "DANGER") and hurt.challenge.lives == 1
    and m.challenge.phase == "lost" and m.challenge.lives == 0 and Str.contains(m.last_msg, "CHALLENGE LOSE")
}
## A hint costs 25 points from the round award; wrong answers spend tries.
expect {
    wrong = run(["play", "answer theo"])
    m = run(["play", "hint", "answer mira"])
    Str.contains(wrong.last_msg, "WRONG") and wrong.challenge.tries == 2 and wrong.challenge.streak == 0
    and Str.contains(msg_of(["play", "hint"]), "HINT (-25 pts")
    and m.challenge.score == 75 and m.challenge.hints == 1 and Str.contains(m.last_msg, "CORRECT +75 pts")
}
## Challenge state round-trips through snapshot; the book is untouched by play.
expect {
    m = run(["add ${alice} alice", "play", "answer mira", "next", "hint"])
    r = restore(snapshot(m))
    r.challenge == m.challenge and r.contacts == m.contacts and snapshot(r) == snapshot(m)
    and Str.contains(snapshot(m), "\"challenge\"")
}
## Legacy snapshots carry no challenge and restore off; inactive stays legacy.
expect {
    legacy = restore("{\"steps\":2,\"selected\":\"\",\"contacts\":[]}")
    legacy.challenge.phase == "off"
    and !Str.contains(snapshot(init(0)), "challenge")
    and !Str.contains(view(init(0)), "[Play]")
    and !Str.contains(stdio_view(init(0)), "[Play]")
}
## Active challenge shows the button row on both views; quit returns to legacy.
expect {
    m = run(["add ${alice} alice", "play"])
    q = update(m, 1, "quit")
    Str.contains(view(m), "[Play] [Answer] [Hint] [Next] [Quit]")
    and Str.contains(stdio_view(m), "[Play] [Answer] [Hint] [Next] [Quit]")
    and q.challenge.phase == "off" and List.len(q.contacts) == 1
    and !Str.contains(snapshot(q), "challenge")
    and Str.contains(msg_of(["play", "next"]), "ERROR answer round 1 first")
}

# --- Shared ProductivityApi & Primitives integration ------------------------

item_uri : Str -> Str
item_uri = |id| ProductivityApi.ref_uri(ProductivityApi.Domain.Contacts, id)

expect {
    u = item_uri("ada")
    m1 = run(["add ${alice} ada"])
    u == "id.contacts/v1:contact:ada"
        and Primitives.canonical_app_id("contacts") == "contacts"
        and Str.contains(records(m1), "\"uri\":\"id.contacts/v1:contact:ada\"")
        and (match ProductivityApi.parse_item_ref(u) { Ok(r) => r.id == "ada", Err(_) => Bool.False })
}
