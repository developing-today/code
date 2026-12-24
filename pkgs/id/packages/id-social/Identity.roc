## User and character creation: handles, archetypes, point-buy stats, cosmetics, titles, badges, and JSON encoding.
Identity := {}.{
    Archetype : [Warrior, Ranger, Mage, Rogue, Cleric, Artificer]

    Stats : {
        vigor : U64,
        might : U64,
        agility : U64,
        intellect : U64,
        resolve : U64,
    }

    StatRules : {
        min_stat : U64,
        max_stat : U64,
        budget : U64,
    }

    Cosmetics : {
        palette : Str,
        frame : Str,
        emblem : Str,
        voice : Str,
    }

    Badge : {
        id : Str,
        label : Str,
    }

    Profile : {
        user_id : Str,
        handle : Str,
        display_name : Str,
        archetype : Archetype,
        stats : Stats,
        spent_points : U64,
        budget : U64,
        cosmetics : Cosmetics,
        active_title : Str,
        titles : List(Str),
        badges : List(Badge),
    }

    CreateRequest : {
        user_id : Str,
        raw_handle : Str,
        display_name : Str,
        archetype : Archetype,
        stats : Stats,
        cosmetics : Cosmetics,
        initial_title : Str,
    }

    HandleError : [
        EmptyHandle,
        TooShort,
        TooLong,
        InvalidCharacter,
        LeadingOrTrailingSeparator,
        ConsecutiveSeparators,
        ReservedHandle,
    ]

    StatsError : [
        StatBelowMin,
        StatAboveMax,
        OverBudget,
        UnderBudget,
    ]

    CosmeticsError : [
        InvalidPalette,
        InvalidFrame,
        InvalidEmblem,
        InvalidVoice,
    ]

    CreateError : [
        EmptyUserId,
        InvalidHandle(HandleError),
        InvalidDisplayName,
        InvalidStats(StatsError),
        InvalidCosmetics(CosmeticsError),
        InvalidTitle,
    ]

    default_stat_rules : StatRules
    default_stat_rules = {
        min_stat: 1,
        max_stat: 10,
        budget: 25,
    }

    default_cosmetics : Cosmetics
    default_cosmetics = {
        palette: "cobalt",
        frame: "iron",
        emblem: "shield",
        voice: "neutral",
    }

    all_archetypes : List(Archetype)
    all_archetypes = [Warrior, Ranger, Mage, Rogue, Cleric, Artificer]

    allowed_palettes : List(Str)
    allowed_palettes = ["ember", "cobalt", "jade", "slate", "gold", "violet", "ivory"]

    allowed_frames : List(Str)
    allowed_frames = ["none", "iron", "bronze", "silver", "gilded", "astral"]

    allowed_emblems : List(Str)
    allowed_emblems = ["none", "blade", "shield", "owl", "arrow", "star", "quill"]

    allowed_voices : List(Str)
    allowed_voices = ["neutral", "bright", "deep", "calm", "brisk"]

    ## Trim ASCII whitespace, drop a single leading '@', and lowercase ASCII letters.
    normalize_handle : Str -> Str
    normalize_handle = |raw| {
        trimmed = trim_ascii_bytes(Str.to_utf8(raw))
        without_at = match List.first(trimmed) {
            Ok(64) => List.sublist(trimmed, { start: 1, len: List.len(trimmed) - 1 })
            _ => trimmed
        }
        lowered = List.map(without_at, ascii_lower)
        match Str.from_utf8(lowered) {
            Ok(text) => text
            Err(_) => ""
        }
    }

    ## Normalize and validate a user handle (3..24 chars, [a-z0-9_-], no edge or repeated separators, non-reserved).
    validate_handle : Str -> Try(Str, HandleError)
    validate_handle = |raw| {
        normalized = normalize_handle(raw)
        bytes = Str.to_utf8(normalized)
        n = List.len(bytes)
        if n == 0 {
            Err(EmptyHandle)
        } else if n < 3 {
            Err(TooShort)
        } else if n > 24 {
            Err(TooLong)
        } else if !all_handle_bytes_valid(bytes) {
            Err(InvalidCharacter)
        } else if is_separator(byte_at(bytes, 0)) or is_separator(byte_at(bytes, n - 1)) {
            Err(LeadingOrTrailingSeparator)
        } else if has_consecutive_separators(bytes, 0, n) {
            Err(ConsecutiveSeparators)
        } else if is_reserved_handle(normalized) {
            Err(ReservedHandle)
        } else {
            Ok(normalized)
        }
    }

    archetype_label : Archetype -> Str
    archetype_label = |archetype| match archetype {
        Warrior => "warrior"
        Ranger => "ranger"
        Mage => "mage"
        Rogue => "rogue"
        Cleric => "cleric"
        Artificer => "artificer"
    }

    archetype_from_str : Str -> Try(Archetype, [UnknownArchetype])
    archetype_from_str = |raw| {
        norm = match Str.from_utf8(List.map(trim_ascii_bytes(Str.to_utf8(raw)), ascii_lower)) {
            Ok(s) => s
            Err(_) => ""
        }
        match norm {
            "warrior" => Ok(Warrior)
            "ranger" => Ok(Ranger)
            "mage" => Ok(Mage)
            "rogue" => Ok(Rogue)
            "cleric" => Ok(Cleric)
            "artificer" => Ok(Artificer)
            _ => Err(UnknownArchetype)
        }
    }

    ## Balanced starter spread per archetype, conserving default_stat_rules.budget exactly.
    starter_stats : Archetype -> Stats
    starter_stats = |archetype| match archetype {
        Warrior => { vigor: 8, might: 8, agility: 5, intellect: 4, resolve: 5 }
        Ranger => { vigor: 6, might: 5, agility: 9, intellect: 5, resolve: 5 }
        Mage => { vigor: 4, might: 4, agility: 6, intellect: 9, resolve: 7 }
        Rogue => { vigor: 5, might: 6, agility: 9, intellect: 6, resolve: 4 }
        Cleric => { vigor: 7, might: 5, agility: 4, intellect: 6, resolve: 8 }
        Artificer => { vigor: 6, might: 5, agility: 6, intellect: 8, resolve: 5 }
    }

    ## Raw sum of all five core stats.
    total_stats : Stats -> U64
    total_stats = |stats|
        stats.vigor + stats.might + stats.agility + stats.intellect + stats.resolve

    ## Point-buy cost above min_stat across all five stats. Returns Err if any stat is out of bounds.
    spent_points : StatRules, Stats -> Try(U64, [StatBelowMin, StatAboveMax])
    spent_points = |rules, stats| {
        values = [stats.vigor, stats.might, stats.agility, stats.intellect, stats.resolve]
        if List.any(values, |v| v < rules.min_stat) {
            Err(StatBelowMin)
        } else if List.any(values, |v| v > rules.max_stat) {
            Err(StatAboveMax)
        } else {
            Ok(List.fold(values, 0.U64, |acc, v| acc + (v - rules.min_stat)))
        }
    }

    ## Validate stat bounds and exact point-buy budget allocation (no unspent or overspent points).
    validate_stats : StatRules, Stats -> Try({ spent : U64, remaining : U64 }, StatsError)
    validate_stats = |rules, stats| {
        match spent_points(rules, stats) {
            Err(StatBelowMin) => Err(StatBelowMin)
            Err(StatAboveMax) => Err(StatAboveMax)
            Ok(spent) =>
                if spent > rules.budget {
                    Err(OverBudget)
                } else if spent < rules.budget {
                    Err(UnderBudget)
                } else {
                    Ok({ spent, remaining: 0 })
                }
        }
    }

    ## Validate stat bounds and budget cap while permitting unspent points during character creation.
    validate_stats_partial : StatRules, Stats -> Try({ spent : U64, remaining : U64 }, [StatBelowMin, StatAboveMax, OverBudget])
    validate_stats_partial = |rules, stats| {
        match spent_points(rules, stats) {
            Err(StatBelowMin) => Err(StatBelowMin)
            Err(StatAboveMax) => Err(StatAboveMax)
            Ok(spent) =>
                if spent > rules.budget {
                    Err(OverBudget)
                } else {
                    Ok({ spent, remaining: rules.budget - spent })
                }
        }
    }

    validate_cosmetics : Cosmetics -> Try(Cosmetics, CosmeticsError)
    validate_cosmetics = |cosmetics| {
        if !list_contains_str(allowed_palettes, cosmetics.palette) {
            Err(InvalidPalette)
        } else if !list_contains_str(allowed_frames, cosmetics.frame) {
            Err(InvalidFrame)
        } else if !list_contains_str(allowed_emblems, cosmetics.emblem) {
            Err(InvalidEmblem)
        } else if !list_contains_str(allowed_voices, cosmetics.voice) {
            Err(InvalidVoice)
        } else {
            Ok(cosmetics)
        }
    }

    set_cosmetics : Profile, Cosmetics -> Try(Profile, CosmeticsError)
    set_cosmetics = |profile, cosmetics| match validate_cosmetics(cosmetics) {
        Ok(valid) => Ok({ ..profile, cosmetics: valid })
        Err(err) => Err(err)
    }

    ## Create a validated user and character profile.
    create_profile : CreateRequest, StatRules -> Try(Profile, CreateError)
    create_profile = |req, rules| {
        user_id = trim_ascii_str(req.user_id)
        display_name = trim_ascii_str(req.display_name)
        initial_title = trim_ascii_str(req.initial_title)
        if Str.count_utf8_bytes(user_id) == 0 {
            Err(EmptyUserId)
        } else {
            match validate_handle(req.raw_handle) {
                Err(h_err) => Err(InvalidHandle(h_err))
                Ok(handle) =>
                    if !valid_label(display_name, 1, 32) {
                        Err(InvalidDisplayName)
                    } else {
                        match validate_stats(rules, req.stats) {
                            Err(s_err) => Err(InvalidStats(s_err))
                            Ok(budget_res) =>
                                match validate_cosmetics(req.cosmetics) {
                                    Err(c_err) => Err(InvalidCosmetics(c_err))
                                    Ok(cosmetics) =>
                                        if initial_title != "" and !valid_label(initial_title, 1, 32) {
                                            Err(InvalidTitle)
                                        } else {
                                            titles = if initial_title == "" { [] } else { [initial_title] }
                                            Ok({
                                                user_id,
                                                handle,
                                                display_name,
                                                archetype: req.archetype,
                                                stats: req.stats,
                                                spent_points: budget_res.spent,
                                                budget: rules.budget,
                                                cosmetics,
                                                active_title: initial_title,
                                                titles,
                                                badges: [],
                                            })
                                        }
                                }
                        }
                    }
            }
        }
    }

    grant_title : Profile, Str -> Try(Profile, [InvalidTitle])
    grant_title = |profile, raw_title| {
        title = trim_ascii_str(raw_title)
        if !valid_label(title, 1, 32) {
            Err(InvalidTitle)
        } else if list_contains_str(profile.titles, title) {
            Ok(profile)
        } else {
            Ok({ ..profile, titles: List.append(profile.titles, title) })
        }
    }

    has_title : Profile, Str -> Bool
    has_title = |profile, title| list_contains_str(profile.titles, title)

    set_active_title : Profile, Str -> Try(Profile, [TitleNotOwned])
    set_active_title = |profile, raw_title| {
        title = trim_ascii_str(raw_title)
        if title == "" {
            Ok({ ..profile, active_title: "" })
        } else if has_title(profile, title) {
            Ok({ ..profile, active_title: title })
        } else {
            Err(TitleNotOwned)
        }
    }

    grant_badge : Profile, Badge -> Try(Profile, [InvalidBadge])
    grant_badge = |profile, raw_badge| {
        id = trim_ascii_str(raw_badge.id)
        label = trim_ascii_str(raw_badge.label)
        if !valid_slug(id) or !valid_label(label, 1, 32) {
            Err(InvalidBadge)
        } else if has_badge(profile, id) {
            Ok(profile)
        } else {
            Ok({ ..profile, badges: List.append(profile.badges, { id, label }) })
        }
    }

    has_badge : Profile, Str -> Bool
    has_badge = |profile, id| List.any(profile.badges, |b| b.id == id)

    encode_stats_json : Stats -> Str
    encode_stats_json = |stats|
        Str.join_with([
            "{\"vigor\":${U64.to_str(stats.vigor)}",
            "\"might\":${U64.to_str(stats.might)}",
            "\"agility\":${U64.to_str(stats.agility)}",
            "\"intellect\":${U64.to_str(stats.intellect)}",
            "\"resolve\":${U64.to_str(stats.resolve)}}",
        ], ",")

    encode_cosmetics_json : Cosmetics -> Str
    encode_cosmetics_json = |cosmetics|
        Str.join_with([
            "{\"palette\":${quote_json(cosmetics.palette)}",
            "\"frame\":${quote_json(cosmetics.frame)}",
            "\"emblem\":${quote_json(cosmetics.emblem)}",
            "\"voice\":${quote_json(cosmetics.voice)}}",
        ], ",")

    encode_profile_json : Profile -> Str
    encode_profile_json = |profile| {
        titles_json = Str.join_with(List.map(profile.titles, quote_json), ",")
        badges_json = Str.join_with(
            List.map(profile.badges, |b| "{\"id\":${quote_json(b.id)},\"label\":${quote_json(b.label)}}"),
            ",",
        )
        Str.join_with([
            "{\"user_id\":${quote_json(profile.user_id)}",
            "\"handle\":${quote_json(profile.handle)}",
            "\"display_name\":${quote_json(profile.display_name)}",
            "\"archetype\":\"${archetype_label(profile.archetype)}\"",
            "\"stats\":${encode_stats_json(profile.stats)}",
            "\"spent_points\":${U64.to_str(profile.spent_points)}",
            "\"budget\":${U64.to_str(profile.budget)}",
            "\"cosmetics\":${encode_cosmetics_json(profile.cosmetics)}",
            "\"active_title\":${quote_json(profile.active_title)}",
            "\"titles\":[${titles_json}]",
            "\"badges\":[${badges_json}]}",
        ], ",")
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

is_ws : U8 -> Bool
is_ws = |b| b == 32 or b == 9 or b == 10 or b == 13

ascii_lower : U8 -> U8
ascii_lower = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

trim_left_idx : List(U8), U64, U64 -> U64
trim_left_idx = |bytes, pos, n|
    if pos >= n {
        n
    } else if is_ws(byte_at(bytes, pos)) {
        trim_left_idx(bytes, pos + 1, n)
    } else {
        pos
    }

trim_right_idx : List(U8), U64 -> U64
trim_right_idx = |bytes, end|
    if end == 0 {
        0
    } else if is_ws(byte_at(bytes, end - 1)) {
        trim_right_idx(bytes, end - 1)
    } else {
        end
    }

trim_ascii_bytes : List(U8) -> List(U8)
trim_ascii_bytes = |bytes| {
    n = List.len(bytes)
    start = trim_left_idx(bytes, 0, n)
    end = trim_right_idx(bytes, n)
    if start >= end { [] } else { List.sublist(bytes, { start, len: end - start }) }
}

trim_ascii_str : Str -> Str
trim_ascii_str = |text|
    match Str.from_utf8(trim_ascii_bytes(Str.to_utf8(text))) {
        Ok(s) => s
        Err(_) => ""
    }

is_separator : U8 -> Bool
is_separator = |b| b == 95 or b == 45

is_handle_byte : U8 -> Bool
is_handle_byte = |b|
    (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or is_separator(b)

all_handle_bytes_valid : List(U8) -> Bool
all_handle_bytes_valid = |bytes| List.all(bytes, is_handle_byte)

has_consecutive_separators : List(U8), U64, U64 -> Bool
has_consecutive_separators = |bytes, idx, n|
    if idx + 1 >= n {
        Bool.False
    } else if is_separator(byte_at(bytes, idx)) and is_separator(byte_at(bytes, idx + 1)) {
        Bool.True
    } else {
        has_consecutive_separators(bytes, idx + 1, n)
    }

is_reserved_handle : Str -> Bool
is_reserved_handle = |handle|
    list_contains_str(
        ["admin", "system", "root", "mod", "moderator", "staff", "support", "owner", "bot", "null", "undefined"],
        handle,
    )

valid_slug : Str -> Bool
valid_slug = |text| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    n >= 1 and n <= 32 and
        List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 48 and b <= 57) or is_separator(b))
}

valid_label : Str, U64, U64 -> Bool
valid_label = |text, min_len, max_len| {
    bytes = Str.to_utf8(text)
    n = List.len(bytes)
    n >= min_len and n <= max_len and List.all(bytes, |b| b >= 32 and b != 127)
}

list_contains_str : List(Str), Str -> Bool
list_contains_str = |items, needle| List.any(items, |item| item == needle)

quote_json : Str -> Str
quote_json = |text| {
    escaped = List.fold(Str.to_utf8(text), [34], |out, b| {
        if b == 34 { List.concat(out, [92, 34]) }
        else if b == 92 { List.concat(out, [92, 92]) }
        else if b == 10 { List.concat(out, [92, 110]) }
        else if b == 13 { List.concat(out, [92, 114]) }
        else if b == 9 { List.concat(out, [92, 116]) }
        else if b < 32 {
            hi = b / 16
            lo = b % 16
            List.concat(out, [92, 117, 48, 48, hex_nibble(hi), hex_nibble(lo)])
        } else {
            List.append(out, b)
        }
    })
    match Str.from_utf8(List.append(escaped, 34)) {
        Ok(s) => s
        Err(_) => "\"\""
    }
}

hex_nibble : U8 -> U8
hex_nibble = |n| if n < 10 { 48 + n } else { 87 + n }
