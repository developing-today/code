## Pure roguelike meta-progression, ascension/heat difficulty modifiers,
## and deterministic xorshift64-seeded floor/encounter generation.
Progression := {}.{
    UnlockKind : [Class, Relic, Perk]

    UnlockDef : {
        id : Str,
        kind : UnlockKind,
        cost : U64,
    }

    Profile : {
        currency : U64,
        total_earned : U64,
        total_spent : U64,
        unlocked_classes : List(Str),
        unlocked_relics : List(Str),
        unlocked_perks : List(Str),
        max_ascension : U64,
    }

    HeatModifiers : {
        level : U64,
        enemy_hp_bps : U64,
        enemy_damage_bps : U64,
        hazard_density_bps : U64,
        elite_chance_bps : U64,
        shop_price_bps : U64,
        healing_bps : U64,
        score_multiplier_bps : U64,
    }

    EncounterKind : [Combat, Elite, Treasure, Shrine, Shop, Boss]

    Room : {
        index : U64,
        kind : EncounterKind,
        enemy_count : U64,
        reward_gold : U64,
        hazard_level : U64,
        room_seed : U64,
    }

    FloorPlan : {
        seed : U64,
        floor : U64,
        heat_level : U64,
        biome : Str,
        room_count : U64,
        rooms : List(Room),
    }

    ## Highest supported ascension / heat level.
    max_ascension_level : U64
    max_ascension_level = 20

    ## Fresh meta-progression profile with zero currency and no unlocks.
    empty_profile : Profile
    empty_profile = {
        currency: 0,
        total_earned: 0,
        total_spent: 0,
        unlocked_classes: [],
        unlocked_relics: [],
        unlocked_perks: [],
        max_ascension: 0,
    }

    ## Add meta-currency using saturating U64 arithmetic.
    earn_currency : Profile, U64 -> Profile
    earn_currency = |profile, amount| {
        ..profile,
        currency: sat_add_u64(profile.currency, amount),
        total_earned: sat_add_u64(profile.total_earned, amount),
    }

    ## Spend meta-currency if the balance is sufficient.
    spend_currency : Profile, U64 -> Try(Profile, [InsufficientCurrency])
    spend_currency = |profile, amount| {
        if profile.currency < amount {
            Err(InsufficientCurrency)
        } else {
            Ok({
                ..profile,
                currency: profile.currency - amount,
                total_spent: sat_add_u64(profile.total_spent, amount),
            })
        }
    }

    ## Canonical lowercase label for an unlock kind.
    kind_label : UnlockKind -> Str
    kind_label = |kind| match kind {
        Class => "class"
        Relic => "relic"
        Perk => "perk"
    }

    ## Return the unlocked id list for a given UnlockKind.
    unlock_list : Profile, UnlockKind -> List(Str)
    unlock_list = |profile, kind| match kind {
        Class => profile.unlocked_classes
        Relic => profile.unlocked_relics
        Perk => profile.unlocked_perks
    }

    ## Check whether a class, relic, or perk id is already unlocked.
    is_unlocked : Profile, UnlockKind, Str -> Bool
    is_unlocked = |profile, kind, id|
        List.any(unlock_list(profile, kind), |existing| existing == id)

    ## Purchase a class, relic, or perk unlock. Rejects empty ids, duplicates,
    ## and insufficient currency without mutating the profile.
    purchase_unlock : Profile, UnlockDef -> Try(Profile, [EmptyUnlockId, AlreadyUnlocked, InsufficientCurrency])
    purchase_unlock = |profile, def| {
        if Str.is_empty(def.id) {
            Err(EmptyUnlockId)
        } else if is_unlocked(profile, def.kind, def.id) {
            Err(AlreadyUnlocked)
        } else {
            match spend_currency(profile, def.cost) {
                Err(InsufficientCurrency) => Err(InsufficientCurrency)
                Ok(charged) =>
                    Ok(match def.kind {
                        Class => { ..charged, unlocked_classes: List.append(charged.unlocked_classes, def.id) }
                        Relic => { ..charged, unlocked_relics: List.append(charged.unlocked_relics, def.id) }
                        Perk => { ..charged, unlocked_perks: List.append(charged.unlocked_perks, def.id) }
                    })
            }
        }
    }

    ## Advance max unlocked ascension level after clearing a run at heat_level.
    advance_ascension : Profile, U64 -> Profile
    advance_ascension = |profile, heat_level| {
        if heat_level >= profile.max_ascension and profile.max_ascension < max_ascension_level {
            next_level = sat_add_u64(heat_level, 1)
            capped = if next_level > max_ascension_level { max_ascension_level } else { next_level }
            { ..profile, max_ascension: capped }
        } else {
            profile
        }
    }

    ## Return deterministic difficulty and score multipliers in basis points (10000 = 1.0x).
    heat_modifiers : U64 -> Try(HeatModifiers, [AscensionOutOfRange])
    heat_modifiers = |level| {
        if level > max_ascension_level {
            Err(AscensionOutOfRange)
        } else {
            raw_elite = 500 + level * 350
            elite_bps = if raw_elite > 7500 { 7500 } else { raw_elite }
            healing_bps = if level >= 15 { 5000 } else { 10000 - level * 300 }
            Ok({
                level,
                enemy_hp_bps: 10000 + level * 1200,
                enemy_damage_bps: 10000 + level * 1000,
                hazard_density_bps: 10000 + level * 500,
                elite_chance_bps: elite_bps,
                shop_price_bps: 10000 + level * 400,
                healing_bps,
                score_multiplier_bps: 10000 + level * 1500,
            })
        }
    }

    ## Apply the ascension/heat score multiplier to base_score using overflow-safe bps scaling.
    apply_score_multiplier : U64, U64 -> Try(U64, [AscensionOutOfRange])
    apply_score_multiplier = |base_score, heat_level|
        match heat_modifiers(heat_level) {
            Err(AscensionOutOfRange) => Err(AscensionOutOfRange)
            Ok(mods) => Ok(mul_bps_sat(base_score, mods.score_multiplier_bps))
        }

    ## Compute meta-currency earned from a run based on floor depth, heat level, and clear bonus.
    compute_meta_reward : U64, U64, Bool -> Try(U64, [AscensionOutOfRange])
    compute_meta_reward = |depth_reached, heat_level, cleared|
        match heat_modifiers(heat_level) {
            Err(AscensionOutOfRange) => Err(AscensionOutOfRange)
            Ok(mods) => {
                depth_reward = sat_mul_u64(depth_reached, 10)
                clear_bonus = if cleared { 50.U64 } else { 0.U64 }
                base_reward = sat_add_u64(depth_reward, clear_bonus)
                Ok(mul_bps_sat(base_reward, mods.score_multiplier_bps))
            }
        }

    ## Advance a built-in xorshift64 word (zero normalizes to the recovery seed).
    next_word : U64 -> U64
    next_word = |state| {
        s = if state == 0 { recovery_seed } else { state }
        a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
        b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
        U64.bitwise_xor(b, U64.shl_wrap(b, 17))
    }

    ## Derive an independent deterministic seed for a specific (run_seed, floor, heat_level).
    derive_floor_seed : U64, U64, U64 -> U64
    derive_floor_seed = |run_seed, floor, heat_level| {
        base = if run_seed == 0 { recovery_seed } else { run_seed }
        s1 = next_word(U64.bitwise_xor(base, U64.plus_wrap(floor, 11400714819323198485)))
        s2 = next_word(U64.bitwise_xor(s1, U64.plus_wrap(heat_level, 14029467366897019727)))
        next_word(s2)
    }

    ## Canonical lowercase label for an EncounterKind.
    encounter_label : EncounterKind -> Str
    encounter_label = |kind| match kind {
        Combat => "combat"
        Elite => "elite"
        Treasure => "treasure"
        Shrine => "shrine"
        Shop => "shop"
        Boss => "boss"
    }

    ## Deterministically generate a floor encounter plan from (run_seed, floor, heat_level).
    ## Floor numbers are 1-based; every 5th floor ends with a Boss encounter.
    generate_floor : U64, U64, U64 -> Try(FloorPlan, [InvalidFloor, AscensionOutOfRange])
    generate_floor = |run_seed, floor, heat_level| {
        if floor == 0 {
            Err(InvalidFloor)
        } else {
            match heat_modifiers(heat_level) {
                Err(AscensionOutOfRange) => Err(AscensionOutOfRange)
                Ok(mods) => {
                    f_seed = derive_floor_seed(run_seed, floor, heat_level)
                    w1 = next_word(f_seed)
                    biome = pick_biome(floor, w1)
                    w2 = next_word(w1)
                    room_count = 4 + (w2 % 4)
                    is_boss_floor = (floor % 5) == 0
                    rooms = build_rooms(w2, floor, room_count, is_boss_floor, mods, 0, [])
                    Ok({
                        seed: f_seed,
                        floor,
                        heat_level,
                        biome,
                        room_count,
                        rooms,
                    })
                }
            }
        }
    }

    ## Encode a Profile as canonical JSON.
    encode_profile_json : Profile -> Str
    encode_profile_json = |profile| {
        classes = Str.join_with(List.map(profile.unlocked_classes, json_quote), ",")
        relics = Str.join_with(List.map(profile.unlocked_relics, json_quote), ",")
        perks = Str.join_with(List.map(profile.unlocked_perks, json_quote), ",")
        Str.join_with([
            "{\"schema\":\"id.roguelike.profile/v1\"",
            "\"currency\":${U64.to_str(profile.currency)}",
            "\"total_earned\":${U64.to_str(profile.total_earned)}",
            "\"total_spent\":${U64.to_str(profile.total_spent)}",
            "\"unlocked_classes\":[${classes}]",
            "\"unlocked_relics\":[${relics}]",
            "\"unlocked_perks\":[${perks}]",
            "\"max_ascension\":${U64.to_str(profile.max_ascension)}}",
        ], ",")
    }

    ## Encode HeatModifiers as canonical JSON.
    encode_heat_json : HeatModifiers -> Str
    encode_heat_json = |mods|
        Str.join_with([
            "{\"schema\":\"id.roguelike.heat/v1\"",
            "\"level\":${U64.to_str(mods.level)}",
            "\"enemy_hp_bps\":${U64.to_str(mods.enemy_hp_bps)}",
            "\"enemy_damage_bps\":${U64.to_str(mods.enemy_damage_bps)}",
            "\"hazard_density_bps\":${U64.to_str(mods.hazard_density_bps)}",
            "\"elite_chance_bps\":${U64.to_str(mods.elite_chance_bps)}",
            "\"shop_price_bps\":${U64.to_str(mods.shop_price_bps)}",
            "\"healing_bps\":${U64.to_str(mods.healing_bps)}",
            "\"score_multiplier_bps\":${U64.to_str(mods.score_multiplier_bps)}}",
        ], ",")

    ## Encode a FloorPlan as canonical JSON.
    encode_floor_json : FloorPlan -> Str
    encode_floor_json = |plan| {
        rooms_json = Str.join_with(List.map(plan.rooms, encode_room_json), ",")
        Str.join_with([
            "{\"schema\":\"id.roguelike.floor/v1\"",
            "\"seed\":${U64.to_str(plan.seed)}",
            "\"floor\":${U64.to_str(plan.floor)}",
            "\"heat_level\":${U64.to_str(plan.heat_level)}",
            "\"biome\":${json_quote(plan.biome)}",
            "\"room_count\":${U64.to_str(plan.room_count)}",
            "\"rooms\":[${rooms_json}]}",
        ], ",")
    }
}

recovery_seed : U64
recovery_seed = 2685821657736338717

pick_biome : U64, U64 -> Str
pick_biome = |floor, word| {
    tier = ((floor - 1) / 3) % 5
    roll = (tier + (word % 2)) % 5
    match roll {
        0 => "crypt"
        1 => "catacombs"
        2 => "foundry"
        3 => "sanctum"
        _ => "abyss"
    }
}

build_rooms : U64, U64, U64, Bool, Progression.HeatModifiers, U64, List(Progression.Room) -> List(Progression.Room)
build_rooms = |rng, floor, room_count, is_boss_floor, mods, idx, acc| {
    if idx >= room_count {
        acc
    } else {
        room_seed = Progression.next_word(rng)
        roll_word = Progression.next_word(room_seed)
        is_last = idx + 1 == room_count
        kind : Progression.EncounterKind
        kind = if is_boss_floor and is_last {
            Boss
        } else if idx == 0 {
            Combat
        } else if is_last and room_count >= 5 {
            Shop
        } else {
            roll_bps = roll_word % 10000
            if roll_bps < mods.elite_chance_bps {
                Elite
            } else {
                sub = (roll_word / 10000) % 10
                if sub < 5 { Combat }
                else if sub < 7 { Treasure }
                else if sub < 9 { Shrine }
                else { Shop }
            }
        }
        enemy_count = match kind {
            Combat => 2 + (floor % 3) + (roll_word % 3)
            Elite => 1 + (floor / 4)
            Boss => 1
            Treasure => 0
            Shrine => 0
            Shop => 0
        }
        base_gold = match kind {
            Combat => 15 + floor * 5 + (room_seed % 10)
            Elite => 45 + floor * 10 + (room_seed % 20)
            Boss => 120 + floor * 20
            Treasure => 60 + floor * 15
            Shrine => 0
            Shop => 0
        }
        hazard_level = match kind {
            Shop => 0
            Shrine => 0
            _ => (mods.hazard_density_bps / 2500) + (floor / 3)
        }
        room : Progression.Room
        room = {
            index: idx,
            kind,
            enemy_count,
            reward_gold: base_gold,
            hazard_level,
            room_seed,
        }
        build_rooms(roll_word, floor, room_count, is_boss_floor, mods, idx + 1, List.append(acc, room))
    }
}

encode_room_json : Progression.Room -> Str
encode_room_json = |room|
    Str.join_with([
        "{\"index\":${U64.to_str(room.index)}",
        "\"kind\":\"${Progression.encounter_label(room.kind)}\"",
        "\"enemy_count\":${U64.to_str(room.enemy_count)}",
        "\"reward_gold\":${U64.to_str(room.reward_gold)}",
        "\"hazard_level\":${U64.to_str(room.hazard_level)}",
        "\"room_seed\":${U64.to_str(room.room_seed)}}",
    ], ",")

sat_add_u64 : U64, U64 -> U64
sat_add_u64 = |a, b| {
    max_u64 = 18446744073709551615.U64
    if a > max_u64 - b { max_u64 } else { a + b }
}

sat_mul_u64 : U64, U64 -> U64
sat_mul_u64 = |a, b| {
    max_u64 = 18446744073709551615.U64
    if a == 0 or b == 0 {
        0
    } else if a > max_u64 / b {
        max_u64
    } else {
        a * b
    }
}

mul_bps_sat : U64, U64 -> U64
mul_bps_sat = |value, bps| {
    q = value / 10000
    r = value % 10000
    whole = sat_mul_u64(q, bps)
    frac = (r * bps) / 10000
    sat_add_u64(whole, frac)
}

json_quote : Str -> Str
json_quote = |text| {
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
