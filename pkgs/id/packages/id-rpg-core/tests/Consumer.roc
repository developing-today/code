import rpg.Health
import rpg.Inventory
import rpg.Npc
import rpg.Quest
import rpg.Combat

Consumer := {}.{}

# =====================================================================
# Shared helpers
# =====================================================================

must_health : U64, U64, U64, U64, U64 -> Health.State
must_health = |max_hp, max_shield, max_lives, max_mana, max_stamina| {
    match Health.new({ max_hp, max_shield, max_lives, max_mana, max_stamina }) {
        Ok(h) => h
        Err(_) => {
            hp: 1, max_hp: 1, shield: 0, max_shield: 0, lives: 1, max_lives: 1,
            mana: 0, max_mana: 0, stamina: 0, max_stamina: 0, invuln_frames: 0,
            alive: Bool.True, effects: [],
        }
    }
}

make_combatant : Str, U64, U64, U64, U64, U64, Combat.TargetPriority -> Combat.Combatant
make_combatant = |id, hp, shield, attack, defense, speed, target_priority| {
    id,
    name: id,
    health: must_health(hp, shield, 1, 0, 0),
    attack,
    defense,
    speed,
    target_priority,
}

# =====================================================================
# Health invariants, clamping, overflow, status effects, invuln, revive
# =====================================================================

# Oracle: invalid max_hp or max_lives are rejected explicitly.
expect match (
    Health.new({ max_hp: 0, max_shield: 10, max_lives: 1, max_mana: 10, max_stamina: 10 }),
    Health.new({ max_hp: 10, max_shield: 10, max_lives: 0, max_mana: 10, max_stamina: 10 }),
) {
    (Err(InvalidMaxHp), Err(InvalidMaxLives)) => Bool.True
    _ => Bool.False
}

# Oracle: shield absorbs damage before HP, overheal clamps to max_hp, mana/stamina reject overspend.
expect {
    h0 = must_health(100, 30, 2, 50, 40)
    d1 = Health.apply_damage(h0, 20)
    d2 = Health.apply_damage(d1.state, 50)
    healed = Health.heal(d2.state, 100)
    sh = Health.restore_shield(healed.state, 50)
    m_fail = Health.spend_mana(sh.state, 51)
    m_ok = Health.spend_mana(sh.state, 20)
    st_fail = Health.spend_stamina(sh.state, 41)
    st_ok = Health.spend_stamina(sh.state, 15)
    m_back = match m_ok {
        Ok(s) => Health.restore_mana(s, 99999).mana == 50
        Err(_) => Bool.False
    }
    st_back = match st_ok {
        Ok(s) => Health.restore_stamina(s, 99999).stamina == 40
        Err(_) => Bool.False
    }
    Health.invariants_hold(h0) and
        d1.absorbed == 20 and d1.hp_lost == 0 and d1.state.shield == 10 and d1.state.hp == 100 and
        d2.absorbed == 10 and d2.hp_lost == 40 and d2.state.shield == 0 and d2.state.hp == 60 and
        healed.restored == 40 and healed.overheal == 60 and healed.state.hp == 100 and
        sh.restored == 30 and sh.overflow == 20 and sh.state.shield == 30 and
        m_fail == Err(InsufficientMana) and st_fail == Err(InsufficientStamina) and
        m_back and st_back
}

# Oracle: U64 max overflow safety in damage, heal, shield, invuln, and buff totals.
expect {
    max_u = 18446744073709551615.U64
    h0 = must_health(100, 25, 1, 10, 10)
    inv0 = Health.grant_invuln(h0, max_u)
    inv1 = Health.grant_invuln(inv0, 100)
    blocked = Health.apply_damage(inv1, max_u)
    healed = Health.heal(h0, max_u)
    lethal = Health.apply_damage(h0, max_u)
    inv1.invuln_frames == max_u and
        blocked.blocked and blocked.hp_lost == 0 and blocked.absorbed == 0 and
        healed.restored == 0 and healed.overheal == max_u and
        lethal.absorbed == 25 and lethal.hp_lost == 100 and lethal.died and lethal.game_over and
        Health.invariants_hold(lethal.state)
}

# Oracle: death/revive lifecycle respects lives, clears effects, rejects healing corpses and reviving when out of lives.
expect {
    h0 = must_health(100, 20, 2, 10, 10)
    with_poison = match Health.add_effect(h0, { kind: Poison, magnitude: 5, remaining_ticks: 3 }) {
        Ok(s) => s
        Err(_) => h0
    }
    dead1 = Health.apply_true_damage(with_poison, 100)
    heal_dead = Health.heal(dead1.state, 50)
    zero_revive = Health.revive(dead1.state, 0)
    revived = Health.revive(dead1.state, 999)
    alive_revive = match revived {
        Ok(r) => Health.revive(r, 50) == Err(AlreadyAlive) and r.hp == 100 and r.shield == 0 and List.len(r.effects) == 0
        Err(_) => Bool.False
    }
    dead2 = match revived {
        Ok(r) => Health.apply_damage(r, 100)
        Err(_) => dead1
    }
    no_lives = Health.revive(dead2.state, 50)
    dead1.died and !dead1.game_over and dead1.state.lives == 1 and List.len(dead1.state.effects) == 0 and
        heal_dead.restored == 0 and heal_dead.overheal == 50 and
        zero_revive == Err(InvalidReviveHp) and
        alive_revive and
        dead2.died and dead2.game_over and dead2.state.lives == 0 and
        no_lives == Err(NoLivesRemaining) and
        Health.invariants_hold(dead2.state)
}

# Oracle: status effects tick Regen before Poison (true damage), expire cleanly, track Stun and Buff, and decrement invuln.
expect {
    h0 = must_health(100, 50, 1, 0, 0)
    h1 = Health.grant_invuln(Health.apply_true_damage(h0, 40).state, 2)
    h2 = match Health.add_effect(h1, { kind: Regen, magnitude: 15, remaining_ticks: 1 }) { Ok(s) => s, Err(_) => h1 }
    h3 = match Health.add_effect(h2, { kind: Poison, magnitude: 25, remaining_ticks: 2 }) { Ok(s) => s, Err(_) => h2 }
    h4 = match Health.add_effect(h3, { kind: Stun, magnitude: 0, remaining_ticks: 1 }) { Ok(s) => s, Err(_) => h3 }
    h5 = match Health.add_effect(h4, { kind: Buff, magnitude: 12, remaining_ticks: 2 }) { Ok(s) => s, Err(_) => h4 }
    zero_eff = Health.add_effect(h5, { kind: Poison, magnitude: 1, remaining_ticks: 0 })
    t1 = Health.tick(h5)
    t2 = Health.tick(t1.state)
    zero_eff == Err(ZeroDuration) and
        Health.is_stunned(h5) and Health.buff_total(h5) == 12 and
        t1.regen_healed == 15 and t1.poison_damage == 25 and t1.state.hp == 50 and
        t1.stunned and t1.buff_bonus == 12 and t1.expired_count == 2 and t1.state.invuln_frames == 1 and
        !Health.is_stunned(t1.state) and
        t2.poison_damage == 25 and t2.state.hp == 25 and t2.expired_count == 2 and
        t2.state.invuln_frames == 0 and List.len(t2.state.effects) == 0 and
        Health.invariants_hold(t2.state)
}

# Oracle (PBT): 80 deterministic health operations always preserve invariants_hold.
health_pbt : Health.State, U64, U64 -> Bool
health_pbt = |state, seed, remaining| {
    if remaining == 0 {
        Health.invariants_hold(state)
    } else {
        s1 = Combat.step_seed(seed)
        op = s1 % 7
        amount = (s1 / 7) % 150
        next_state = match op {
            0 => Health.apply_damage(state, amount).state
            1 => Health.apply_true_damage(state, amount).state
            2 => Health.heal(state, amount).state
            3 => Health.restore_shield(state, amount).state
            4 => Health.grant_invuln(state, amount % 4)
            5 => Health.tick(state).state
            _ => match Health.revive(state, if amount == 0 { 1 } else { amount }) {
                Ok(r) => r
                Err(_) => state
            }
        }
        if Health.invariants_hold(next_state) {
            health_pbt(next_state, s1, remaining - 1)
        } else {
            Bool.False
        }
    }
}

expect health_pbt(must_health(100, 40, 3, 20, 20), 4242, 80)

# =====================================================================
# Inventory bounded bag, stacking, unique, equipment rollback, durability, tags
# =====================================================================

potion_def : Inventory.ItemDef
potion_def = {
    id: "potion", name: "Potion", weight: 2, max_stack: 5, unique: Bool.False,
    slot: None, stats: Inventory.zero_stats, max_durability: 0, tags: ["consumable", "healing"],
}

dagger_def : Inventory.ItemDef
dagger_def = {
    id: "dagger", name: "Iron Dagger", weight: 3, max_stack: 5, unique: Bool.False,
    slot: Equip(Weapon), stats: { attack: 5, defense: 0, magic: 0, speed: 2, max_hp: 0 },
    max_durability: 10, tags: ["weapon", "light"],
}

greatsword_def : Inventory.ItemDef
greatsword_def = {
    id: "greatsword", name: "Heavy Blade", weight: 10, max_stack: 1, unique: Bool.True,
    slot: Equip(Weapon), stats: { attack: 20, defense: 2, magic: 0, speed: -3, max_hp: 0 },
    max_durability: 20, tags: ["weapon", "heavy", "relic"],
}

helm_def : Inventory.ItemDef
helm_def = {
    id: "helm", name: "Steel Helm", weight: 4, max_stack: 1, unique: Bool.False,
    slot: Equip(Helm), stats: { attack: 0, defense: 7, magic: 0, speed: 0, max_hp: 15 },
    max_durability: 15, tags: ["armor", "metal"],
}

# Oracle: stacking splits cleanly across slots, rejects zero/overweight/duplicate unique/full bag.
expect {
    inv0 = Inventory.new(2, 100)
    z_err = Inventory.add_item(inv0, potion_def, 0)
    inv1 = match Inventory.add_item(inv0, potion_def, 7) { Ok(s) => s, Err(_) => inv0 }
    full_err = Inventory.add_item(inv1, potion_def, 4)
    uniq_multi = Inventory.add_item(inv0, greatsword_def, 2)
    inv_u1 = match Inventory.add_item(Inventory.new(2, 50), greatsword_def, 1) { Ok(s) => s, Err(_) => inv0 }
    uniq_dup = Inventory.add_item(inv_u1, greatsword_def, 1)
    over_w = Inventory.add_item(Inventory.new(5, 10), potion_def, 6)
    huge_overflow = Inventory.add_item(Inventory.new(5, 18446744073709551615.U64), { ..potion_def, weight: 10000000000000000000.U64 }, 3)
    rem_fail = Inventory.remove_item(inv1, "potion", 8)
    rem_ok = Inventory.remove_item(inv1, "potion", 4)
    rem_five = Inventory.remove_item(inv1, "potion", 5)
    after_rem = match rem_ok { Ok(s) => Inventory.count_by_id(s, "potion") == 3 and Inventory.used_slots(s) == 2, Err(_) => Bool.False }
    after_five = match rem_five { Ok(s) => Inventory.count_by_id(s, "potion") == 2 and Inventory.used_slots(s) == 1, Err(_) => Bool.False }
    z_err == Err(ZeroQuantity) and
        Inventory.used_slots(inv1) == 2 and Inventory.count_by_id(inv1, "potion") == 7 and Inventory.bag_weight(inv1) == 14 and
        full_err == Err(BagFull) and
        uniq_multi == Err(DuplicateUnique) and uniq_dup == Err(DuplicateUnique) and
        over_w == Err(OverWeight) and huge_overflow == Err(OverWeight) and
        rem_fail == Err(InsufficientItems) and after_rem and after_five and
        Inventory.invariants_hold(inv1) and Inventory.invariants_hold(inv_u1)
}

# Oracle: full-bag equip rollback when swapping a stacked item OR when swapped-out item exceeds bag weight.
expect {
    # Case 1: bag capacity == 1, holds stack of 2 daggers; greatsword equipped. Swapping 1 dagger needs a 2nd slot -> BagFull rollback!
    inv0 = Inventory.new(1, 50)
    inv1 = match Inventory.add_item(inv0, greatsword_def, 1) { Ok(s) => s, Err(_) => inv0 }
    inv2 = match Inventory.equip_from_bag(inv1, 0) { Ok(s) => s, Err(_) => inv1 }
    inv3 = match Inventory.add_item(inv2, dagger_def, 2) { Ok(s) => s, Err(_) => inv2 }
    swap_bag_full = Inventory.equip_from_bag(inv3, 0)
    # Also unequip fails with BagFull when bag is full.
    unequip_full = Inventory.unequip(inv3, Weapon)

    # Case 2: bag weight == 10, holds 1 dagger (w=3) + 1 potion (w=2); greatsword equipped (w=10).
    # Removing dagger leaves w=2; returning greatsword gives 2+10=12 > 10 -> OverWeight rollback!
    w0 = Inventory.new(2, 10)
    w1 = match Inventory.add_item(w0, greatsword_def, 1) { Ok(s) => s, Err(_) => w0 }
    w2 = match Inventory.equip_from_bag(w1, 0) { Ok(s) => s, Err(_) => w1 }
    w2b = match Inventory.add_item(w2, dagger_def, 1) { Ok(s) => s, Err(_) => w2 }
    w3 = match Inventory.add_item(w2b, potion_def, 1) { Ok(s) => s, Err(_) => w2b }
    swap_over_w = Inventory.equip_from_bag(w3, 0)

    # Case 3: enough room & weight -> swap succeeds, stats update, tags query works, unique still rejected!
    ok0 = Inventory.new(3, 50)
    ok1 = match Inventory.add_item(ok0, greatsword_def, 1) { Ok(s) => s, Err(_) => ok0 }
    ok2 = match Inventory.equip_from_bag(ok1, 0) { Ok(s) => s, Err(_) => ok1 }
    dup_while_equipped = Inventory.add_item(ok2, greatsword_def, 1)
    ok3 = match Inventory.add_item(ok2, helm_def, 1) { Ok(s) => s, Err(_) => ok2 }
    ok4 = match Inventory.equip_from_bag(ok3, 0) { Ok(s) => s, Err(_) => ok3 }
    ok5 = match Inventory.add_item(ok4, dagger_def, 1) { Ok(s) => s, Err(_) => ok4 }
    ok6 = match Inventory.equip_from_bag(ok5, 0) { Ok(s) => s, Err(_) => ok5 }
    st_before = Inventory.total_stats(ok4)
    st_after = Inventory.total_stats(ok6)

    swap_bag_full == Err(BagFull) and unequip_full == Err(BagFull) and
        swap_over_w == Err(OverWeight) and
        dup_while_equipped == Err(DuplicateUnique) and
        st_before.attack == 20 and st_before.defense == 9 and st_before.speed == -3 and st_before.max_hp == 15 and
        st_after.attack == 5 and st_after.defense == 7 and st_after.speed == 2 and st_after.max_hp == 15 and
        List.len(Inventory.find_by_tag(ok6, "relic")) == 1 and
        Inventory.invariants_hold(inv3) and Inventory.invariants_hold(w3) and Inventory.invariants_hold(ok6)
}

# Oracle: broken equipped items contribute zero stats, cannot be re-equipped after unequip, and recover after repair.
expect {
    inv0 = Inventory.new(2, 50)
    inv1 = match Inventory.add_item(inv0, dagger_def, 1) { Ok(s) => s, Err(_) => inv0 }
    inv2 = match Inventory.equip_from_bag(inv1, 0) { Ok(s) => s, Err(_) => inv1 }
    dmg = Inventory.damage_equipped_durability(inv2, Weapon, 99)
    broken_ok = match dmg {
        Ok(res) => {
            zero_stats = Inventory.total_stats(res.state).attack == 0
            repaired = Inventory.repair_equipped(res.state, Weapon, 50)
            rep_ok = match repaired {
                Ok(r) => Inventory.total_stats(r).attack == 5 and Inventory.invariants_hold(r)
                Err(_) => Bool.False
            }
            un_broken = Inventory.unequip(res.state, Weapon)
            reequip_err = match un_broken {
                Ok(u) => Inventory.equip_from_bag(u, 0) == Err(BrokenItem)
                Err(_) => Bool.False
            }
            res.broken and zero_stats and rep_ok and reequip_err
        }
        Err(_) => Bool.False
    }
    broken_ok
}

# =====================================================================
# Npc schedules, disposition, dialogue, vendor overflow, quest hooks
# =====================================================================

blacksmith_def : Npc.NpcDef
blacksmith_def = {
    id: "smith",
    name: "Bram",
    default_location: "tavern",
    cycle_len: 24,
    schedule: [
        { start_tick: 6, end_tick: 18, location: "forge", activity: "smithing" },
        { start_tick: 18, end_tick: 22, location: "market", activity: "trading" },
    ],
    dialogues: [
        { id: "fallback", text: "Hello.", priority: 1, condition: Npc.default_condition },
        {
            id: "forge_friend",
            text: "Finest steel for a friend!",
            priority: 10,
            condition: {
                min_reputation: 30,
                max_reputation: 100,
                required_flags: ["saved_town"],
                forbidden_flags: ["cursed"],
                required_location: At("forge"),
                min_tick: At(6),
                max_tick: At(18),
            },
        },
        {
            id: "hostile",
            text: "Leave my sight.",
            priority: 50,
            condition: { ..Npc.default_condition, max_reputation: -51 },
        },
    ],
    vendor_stock: [
        { item_id: "sword", price: 100, stock: 2, min_reputation: 0 },
        { item_id: "relic", price: 10000000000000000000.U64, stock: 5, min_reputation: 20 },
    ],
    quest_hooks: [
        { quest_id: "q_coal", role: Giver, min_reputation: -10, required_flags: [] },
        { quest_id: "q_blade", role: Both, min_reputation: 30, required_flags: ["saved_town"] },
        { quest_id: "q_letter", role: TurnIn, min_reputation: 0, required_flags: [] },
    ],
}

# Oracle: cyclic schedule, clamped reputation & disposition tiers, conditioned dialogue priority, vendor overflow, quest hooks.
expect {
    npc0 = Npc.new(blacksmith_def, 0)
    npc_forge = Npc.advance_to_tick(npc0, 30) # 30 % 24 == 6 -> forge
    npc_tavern = Npc.advance_to_tick(npc0, 2) # fallback -> tavern
    npc_friend = Npc.adjust_reputation(npc_forge, 40)
    npc_allied = Npc.adjust_reputation(npc_friend, 999)
    npc_hostile = Npc.adjust_reputation(npc0, -999)
    line_friend = Npc.talk(npc_friend, { tick: 10, flags: ["saved_town"] })
    line_cursed = Npc.lookup_dialogue(npc_friend, { tick: 10, flags: ["saved_town", "cursed"] })
    line_hostile = Npc.lookup_dialogue(npc_hostile, { tick: 10, flags: [] })
    buy_ok = Npc.buy_item(npc_friend, "sword", 2, 250)
    buy_oob = Npc.buy_item(npc_friend, "sword", 3, 999)
    buy_rep = Npc.buy_item(npc0, "relic", 1, 999999)
    buy_ovf = Npc.buy_item(npc_friend, "relic", 3, 18446744073709551615.U64)
    sell_ok = match buy_ok {
        Ok(res) => match Npc.sell_item(res.state, "sword", 1) {
            Ok(rs) => List.len(Npc.available_vendor_items(rs)) == 2
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
    friend_ok = match line_friend {
        Ok(res) => res.line.id == "forge_friend" and res.state.talked_count == 1
        Err(_) => Bool.False
    }
    cursed_ok = match line_cursed { Ok(l) => l.id == "fallback", Err(_) => Bool.False }
    hostile_ok = match line_hostile { Ok(l) => l.id == "hostile", Err(_) => Bool.False }
    buy_ok_check = match buy_ok {
        Ok(res) => res.remaining_gold == 50 and res.total_cost == 200
        Err(_) => Bool.False
    }
    npc_forge.current_location == "forge" and npc_forge.current_activity == "smithing" and
        npc_tavern.current_location == "tavern" and
        Npc.disposition(npc0) == Neutral and
        Npc.disposition(npc_friend) == Friendly and
        Npc.disposition(npc_allied) == Allied and npc_allied.reputation == 100 and
        Npc.disposition(npc_hostile) == Hostile and npc_hostile.reputation == -100 and
        friend_ok and cursed_ok and hostile_ok and
        buy_ok_check and sell_ok and
        buy_oob == Err(OutOfStock) and buy_rep == Err(InsufficientReputation) and buy_ovf == Err(CostOverflow) and
        Npc.quests_to_give(npc_friend, ["saved_town"]) == ["q_coal", "q_blade"] and
        Npc.quests_to_turn_in(npc_friend, ["saved_town"]) == ["q_blade", "q_letter"]
}

# =====================================================================
# Quest DAG validation, objectives, branching exclusivity, rewards
# =====================================================================

sample_quests : List(Quest.QuestDef)
sample_quests = [
    {
        id: "q_intro", title: "Meet Elder", storyline: "main",
        prerequisites: [], fails_if_completed: [],
        objectives: [
            { id: "talk_elder", kind: Talk("elder"), required: 1, progress: 0, optional: Bool.False },
            { id: "visit_well", kind: Reach("well"), required: 1, progress: 0, optional: Bool.True },
        ],
        reward: { xp: 50, gold: 10, items: [], reputation: [], unlock_flags: ["met_elder"] },
        next_quests: ["q_branch_a", "q_branch_b"],
    },
    {
        id: "q_branch_a", title: "Forge Path", storyline: "main",
        prerequisites: ["q_intro"], fails_if_completed: ["q_branch_b"],
        objectives: [
            { id: "ore", kind: Collect("iron"), required: 3, progress: 0, optional: Bool.False },
            { id: "craft", kind: Craft("sword"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: { xp: 120, gold: 40, items: [{ item_id: "medal", quantity: 1 }], reputation: [], unlock_flags: ["chose_a"] },
        next_quests: ["q_finale"],
    },
    {
        id: "q_branch_b", title: "Shadow Path", storyline: "main",
        prerequisites: ["q_intro"], fails_if_completed: ["q_branch_a"],
        objectives: [
            { id: "slay", kind: Defeat("bandit"), required: 2, progress: 0, optional: Bool.False },
        ],
        reward: { xp: 120, gold: 40, items: [], reputation: [], unlock_flags: ["chose_b"] },
        next_quests: [],
    },
    {
        id: "q_finale", title: "Final Oath", storyline: "main",
        prerequisites: ["q_branch_a"], fails_if_completed: [],
        objectives: [
            { id: "reach_keep", kind: Reach("keep"), required: 1, progress: 0, optional: Bool.False },
        ],
        reward: { xp: 300, gold: 100, items: [], reputation: [], unlock_flags: ["hero"] },
        next_quests: [],
    },
]

# Oracle: DAG rejects duplicates, missing prereqs, and cycles.
expect {
    dup_err = Quest.new_journal([
        { id: "a", title: "A", storyline: "s", prerequisites: [], fails_if_completed: [], objectives: [], reward: Quest.empty_reward, next_quests: [] },
        { id: "a", title: "A2", storyline: "s", prerequisites: [], fails_if_completed: [], objectives: [], reward: Quest.empty_reward, next_quests: [] },
    ])
    missing_err = Quest.new_journal([
        { id: "a", title: "A", storyline: "s", prerequisites: ["missing"], fails_if_completed: [], objectives: [], reward: Quest.empty_reward, next_quests: [] },
    ])
    cycle_err = Quest.new_journal([
        { id: "a", title: "A", storyline: "s", prerequisites: ["b"], fails_if_completed: [], objectives: [], reward: Quest.empty_reward, next_quests: [] },
        { id: "b", title: "B", storyline: "s", prerequisites: ["a"], fails_if_completed: [], objectives: [], reward: Quest.empty_reward, next_quests: [] },
    ])
    dup_err == Err(DuplicateQuestId) and missing_err == Err(MissingPrerequisite) and cycle_err == Err(CyclicDependency)
}

# Oracle: prerequisites unlock dependents, optional objectives don't block completion, and mutually exclusive branches auto-fail.
expect {
    j0_res = Quest.new_journal(sample_quests)
    match j0_res {
        Err(_) => Bool.False
        Ok(j0) => {
            locked_accept = Quest.accept(j0, "q_branch_a") == Err(InvalidTransition)
            j1 = match Quest.accept(j0, "q_intro") { Ok(j) => j, Err(_) => j0 }
            early_complete = match Quest.complete(j1, "q_intro") { Err(ObjectivesIncomplete) => Bool.True, _ => Bool.False }
            j2 = Quest.record_event(j1, Talked("elder"))
            c1 = Quest.complete(j2, "q_intro")
            match c1 {
                Err(_) => Bool.False
                Ok(done1) => {
                    j3 = done1.journal
                    unlocked = Quest.get_status(j3, "q_branch_a") == Ok(Available) and
                        Quest.get_status(j3, "q_branch_b") == Ok(Available) and
                        Quest.get_status(j3, "q_finale") == Ok(Locked)
                    j4 = match Quest.accept(j3, "q_branch_a") { Ok(j) => j, Err(_) => j3 }
                    j5 = Quest.record_event(Quest.record_event(j4, Collected("iron", 99)), Crafted("sword", 1))
                    prog = Quest.objective_progress(j5, "q_branch_a", "ore")
                    c2 = Quest.complete(j5, "q_branch_a")
                    match c2 {
                        Err(_) => Bool.False
                        Ok(done2) => {
                            j6 = done2.journal
                            branch_failed = Quest.get_status(j6, "q_branch_b") == Ok(Failed)
                            finale_open = Quest.get_status(j6, "q_finale") == Ok(Available)
                            cannot_fail_done = Quest.fail(j6, "q_branch_a") == Err(InvalidTransition)
                            locked_accept and early_complete and unlocked and
                                prog == Ok({ progress: 3, required: 3, done: Bool.True }) and
                                branch_failed and finale_open and cannot_fail_done and
                                j6.total_xp == 170 and j6.total_gold == 50 and
                                j6.flags == ["met_elder", "chose_a"]
                        }
                    }
                }
            }
        }
    }
}

# =====================================================================
# Combat: Boss Fights (phases, telegraph, enrage, loot)
# =====================================================================

expect {
    boss = make_combatant("dragon", 100, 0, 20, 5, 10, Frontline)
    hero1 = make_combatant("knight", 100, 10, 45, 5, 12, Frontline)
    hero2 = make_combatant("mage", 80, 0, 35, 3, 14, LowestHp)
    phases = [
        { phase_index: 1, name: "Grounded", hp_threshold_pct: 100, attack_bonus_pct: 0, defense_bonus: 0 },
        { phase_index: 3, name: "Inferno", hp_threshold_pct: 30, attack_bonus_pct: 50, defense_bonus: 2 },
        { phase_index: 2, name: "Airborne", hp_threshold_pct: 60, attack_bonus_pct: 25, defense_bonus: 0 },
    ]
    loot = [{ item_id: "dragon_scale", min_qty: 2, max_qty: 4, drop_chance_pct: 100 }]
    init = Combat.init_boss_fight(boss, [hero1, hero2], phases, 2, loot, 777)
    match init {
        Err(_) => Bool.False
        Ok(f0) => {
            # Phase 1 -> 2 after 40 dmg (100 -> 60 HP = 60%): attack 45 - def 5 = 40.
            atk1 = Combat.boss_party_attack(f0, "knight", 100)
            match atk1 {
                Err(_) => Bool.False
                Ok(r1) => {
                    p2_ok = r1.fight.current_phase == 2 and r1.fight.phase_transitions == 1 and
                        r1.events == [PartyAttacked("knight", 40), PhaseChanged(2)]
                    # Queue 2-tick AoE telegraph; tick 1 keeps charging, tick 2 triggers enrage + fires AoE with +25% phase +50% enrage = 175%.
                    q = Combat.boss_queue_telegraph(r1.fight, "Flame Breath", 20, Bool.True, 2)
                    match q {
                        Err(_) => Bool.False
                        Ok(fq) => {
                            dup_tel = Combat.boss_queue_telegraph(fq, "Tail Swipe", 10, Bool.False, 1) == Err(TelegraphAlreadyActive)
                            t1 = Combat.boss_tick(fq)
                            match t1 {
                                Err(_) => Bool.False
                                Ok(tr1) => {
                                    t2 = Combat.boss_tick(tr1.fight)
                                    match t2 {
                                        Err(_) => Bool.False
                                        Ok(tr2) => {
                                            # 20 * 175% = 35 dmg to each hero -> 70 total damage.
                                            enrage_ok = tr2.fight.enraged and
                                                tr2.events == [BossEnraged, TelegraphResolved("Flame Breath", 70)]
                                            # Finish boss -> Defeated + deterministic guaranteed loot.
                                            kill = Combat.boss_party_attack(tr2.fight, "knight", 200)
                                            kill_ok = match kill {
                                                Ok(kr) =>
                                                    kr.fight.status == Defeated and
                                                    List.len(kr.fight.dropped_loot) == 1 and
                                                    Combat.boss_tick(kr.fight) == Err(FightEnded)
                                                Err(_) => Bool.False
                                            }
                                            # Same seed always yields identical loot.
                                            loot_det = Combat.resolve_loot(loot, 777) == Combat.resolve_loot(loot, 777)
                                            p2_ok and dup_tel and enrage_ok and kill_ok and loot_det
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

# =====================================================================
# Combat: 1v1 Duels (ready, stake, forfeit, rounds, determinism)
# =====================================================================

expect {
    a = make_combatant("alice", 60, 0, 22, 4, 15, Frontline)
    b = make_combatant("bob", 60, 0, 18, 4, 10, Frontline)
    d0 = match Combat.new_duel(a, b, 250, 10, 99) { Ok(d) => d, Err(_) => { challenger: a, opponent: b, challenger_ready: Bool.False, opponent_ready: Bool.False, stake: 0, max_rounds: 1, round: 0, status: Lobby, outcome: Pending, history: [], seed: 1 } }
    not_ready = Combat.duel_start(d0) == Err(PlayersNotReady)
    d1 = match Combat.duel_set_ready(d0, Challenger, Bool.True) { Ok(d) => d, Err(_) => d0 }
    d2 = match Combat.duel_set_ready(d1, Opponent, Bool.True) { Ok(d) => d, Err(_) => d1 }
    # Forfeit in lobby refunds stake (stake_paid == 0).
    forfeit_lobby = match Combat.duel_forfeit(d2, Challenger) {
        Ok(fd) => fd.status == Forfeited and fd.outcome == Resolved({ winner: Opponent, reason: Forfeit, stake_paid: 0 })
        Err(_) => Bool.False
    }
    d3 = match Combat.duel_start(d2) { Ok(d) => d, Err(_) => d2 }
    # Forfeit during active duel pays full stake.
    forfeit_active = match Combat.duel_forfeit(d3, Opponent) {
        Ok(fd) => fd.status == Forfeited and fd.outcome == Resolved({ winner: Challenger, reason: Forfeit, stake_paid: 250 }) and
            Combat.duel_forfeit(fd, Challenger) == Err(DuelAlreadyOver)
        Err(_) => Bool.False
    }
    run1 = Combat.duel_run_to_end(d3)
    run2 = Combat.duel_run_to_end(d3)
    ko_ok = match (run1, run2) {
        (Ok(r1), Ok(r2)) =>
            r1.status == Finished and
            r1.outcome == Resolved({ winner: Challenger, reason: Knockout, stake_paid: 250 }) and
            r1.history == r2.history and
            List.len(r1.history) > 0
        _ => Bool.False
    }
    not_ready and forfeit_lobby and forfeit_active and ko_ok
}

# =====================================================================
# Combat: Team Battles (target priority, AoE, victory check, determinism)
# =====================================================================

expect {
    a1 = make_combatant("a1", 80, 0, 25, 3, 12, HighestAttack)
    a2 = make_combatant("a2", 60, 0, 20, 2, 10, LowestHp)
    b1 = make_combatant("b1", 50, 0, 12, 2, 10, Frontline)
    b2 = make_combatant("b2", 30, 0, 30, 2, 10, Random)

    sel_low = Combat.team_select_target([b1, b2], LowestHp, 5)
    sel_atk = Combat.team_select_target([b1, b2], HighestAttack, 5)
    sel_front = Combat.team_select_target([b1, b2], Frontline, 5)
    sel_rand = Combat.team_select_target([b1, b2], Random, 5)

    t0_res = Combat.new_team_battle([a1, a2], [b1, b2], 20, 555)
    match t0_res {
        Err(_) => Bool.False
        Ok(t0) => {
            aoe = Combat.team_step_action(t0, Alpha, "a1", AoeAttack(140))
            aoe_ok = match aoe {
                Ok(after) =>
                    Combat.team_living_count(after.beta) == 1 and
                    after.status == Ongoing and
                    List.len(after.log) == 1
                Err(_) => Bool.False
            }
            fin1 = Combat.team_run_to_end(t0)
            fin2 = Combat.team_run_to_end(t0)
            win_ok = match (fin1, fin2) {
                (Ok(f1), Ok(f2)) =>
                    f1.status == AlphaWon and
                    f1.log == f2.log and
                    Combat.team_living_count(f1.beta) == 0 and
                    Combat.team_check_victory(f1) == AlphaWon
                _ => Bool.False
            }
            sel_low == Ok({ index: 1, seed: 5 }) and
                sel_atk == Ok({ index: 1, seed: 5 }) and
                sel_front == Ok({ index: 0, seed: 5 }) and
                (match sel_rand { Ok(r) => r.index < 2 and r.seed != 5, Err(_) => Bool.False }) and
                aoe_ok and win_ok
        }
    }
}
