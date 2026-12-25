## Pure vitality, resource pools, status effects, invulnerability frames, and death/revive invariants.
Health := {}.{
    StatusKind : [Poison, Regen, Stun, Buff]

    StatusEffect : {
        kind : StatusKind,
        magnitude : U64,
        remaining_ticks : U64,
    }

    Config : {
        max_hp : U64,
        max_shield : U64,
        max_lives : U64,
        max_mana : U64,
        max_stamina : U64,
    }

    State : {
        hp : U64,
        max_hp : U64,
        shield : U64,
        max_shield : U64,
        lives : U64,
        max_lives : U64,
        mana : U64,
        max_mana : U64,
        stamina : U64,
        max_stamina : U64,
        invuln_frames : U64,
        alive : Bool,
        effects : List(StatusEffect),
    }

    DamageOutcome : {
        state : State,
        absorbed : U64,
        hp_lost : U64,
        blocked : Bool,
        died : Bool,
        game_over : Bool,
    }

    HealOutcome : {
        state : State,
        restored : U64,
        overheal : U64,
    }

    ShieldOutcome : {
        state : State,
        restored : U64,
        overflow : U64,
    }

    TickOutcome : {
        state : State,
        poison_damage : U64,
        regen_healed : U64,
        expired_count : U64,
        stunned : Bool,
        buff_bonus : U64,
    }

    ## Create a living entity with full resource pools.
    ## Requires max_hp > 0 and max_lives > 0 so living/revive invariants hold.
    new : Config -> Try(State, [InvalidMaxHp, InvalidMaxLives])
    new = |cfg| {
        if cfg.max_hp == 0 {
            Err(InvalidMaxHp)
        } else if cfg.max_lives == 0 {
            Err(InvalidMaxLives)
        } else {
            Ok({
                hp: cfg.max_hp,
                max_hp: cfg.max_hp,
                shield: cfg.max_shield,
                max_shield: cfg.max_shield,
                lives: cfg.max_lives,
                max_lives: cfg.max_lives,
                mana: cfg.max_mana,
                max_mana: cfg.max_mana,
                stamina: cfg.max_stamina,
                max_stamina: cfg.max_stamina,
                invuln_frames: 0,
                alive: Bool.True,
                effects: [],
            })
        }
    }

    is_alive : State -> Bool
    is_alive = |state| state.alive and state.hp > 0

    is_game_over : State -> Bool
    is_game_over = |state| !state.alive and state.lives == 0

    is_invulnerable : State -> Bool
    is_invulnerable = |state| state.invuln_frames > 0

    is_stunned : State -> Bool
    is_stunned = |state| List.any(state.effects, |eff| eff.kind == Stun and eff.remaining_ticks > 0)

    buff_total : State -> U64
    buff_total = |state| List.fold(state.effects, 0, |acc, eff| {
        if eff.kind == Buff and eff.remaining_ticks > 0 {
            sat_add(acc, eff.magnitude)
        } else {
            acc
        }
    })

    ## Extend invulnerability frames (saturating). Dead entities stay unchanged.
    grant_invuln : State, U64 -> State
    grant_invuln = |state, frames| {
        if !state.alive {
            state
        } else {
            { ..state, invuln_frames: sat_add(state.invuln_frames, frames) }
        }
    }

    ## Apply standard damage: blocked by invulnerability frames, then absorbed by shield, then HP.
    ## When HP reaches 0, alive becomes False, lives decrements by 1, and active effects clear.
    apply_damage : State, U64 -> DamageOutcome
    apply_damage = |state, amount| {
        if !state.alive or amount == 0 {
            { state, absorbed: 0, hp_lost: 0, blocked: Bool.False, died: Bool.False, game_over: is_game_over(state) }
        } else if state.invuln_frames > 0 {
            { state, absorbed: 0, hp_lost: 0, blocked: Bool.True, died: Bool.False, game_over: Bool.False }
        } else {
            absorbed = min_u64(amount, state.shield)
            remaining = amount - absorbed
            hp_lost = min_u64(remaining, state.hp)
            next_shield = state.shield - absorbed
            next_hp = state.hp - hp_lost
            if next_hp == 0 {
                next_lives = sat_sub(state.lives, 1)
                next_state = {
                    ..state,
                    hp: 0,
                    shield: next_shield,
                    lives: next_lives,
                    invuln_frames: 0,
                    alive: Bool.False,
                    effects: [],
                }
                { state: next_state, absorbed, hp_lost, blocked: Bool.False, died: Bool.True, game_over: next_lives == 0 }
            } else {
                next_state = { ..state, hp: next_hp, shield: next_shield }
                { state: next_state, absorbed, hp_lost, blocked: Bool.False, died: Bool.False, game_over: Bool.False }
            }
        }
    }

    ## Apply true damage bypassing both shield and invulnerability frames (used for DoTs and hazards).
    apply_true_damage : State, U64 -> DamageOutcome
    apply_true_damage = |state, amount| {
        if !state.alive or amount == 0 {
            { state, absorbed: 0, hp_lost: 0, blocked: Bool.False, died: Bool.False, game_over: is_game_over(state) }
        } else {
            hp_lost = min_u64(amount, state.hp)
            next_hp = state.hp - hp_lost
            if next_hp == 0 {
                next_lives = sat_sub(state.lives, 1)
                next_state = {
                    ..state,
                    hp: 0,
                    lives: next_lives,
                    invuln_frames: 0,
                    alive: Bool.False,
                    effects: [],
                }
                { state: next_state, absorbed: 0, hp_lost, blocked: Bool.False, died: Bool.True, game_over: next_lives == 0 }
            } else {
                next_state = { ..state, hp: next_hp }
                { state: next_state, absorbed: 0, hp_lost, blocked: Bool.False, died: Bool.False, game_over: Bool.False }
            }
        }
    }

    ## Heal a living entity, clamping HP to max_hp and reporting any overheal.
    heal : State, U64 -> HealOutcome
    heal = |state, amount| {
        if !state.alive or amount == 0 {
            { state, restored: 0, overheal: amount }
        } else {
            headroom = sat_sub(state.max_hp, state.hp)
            restored = min_u64(amount, headroom)
            overheal = amount - restored
            { state: { ..state, hp: state.hp + restored }, restored, overheal }
        }
    }

    ## Restore shield on a living entity, clamping to max_shield and reporting overflow.
    restore_shield : State, U64 -> ShieldOutcome
    restore_shield = |state, amount| {
        if !state.alive or amount == 0 {
            { state, restored: 0, overflow: amount }
        } else {
            headroom = sat_sub(state.max_shield, state.shield)
            restored = min_u64(amount, headroom)
            overflow = amount - restored
            { state: { ..state, shield: state.shield + restored }, restored, overflow }
        }
    }

    spend_mana : State, U64 -> Try(State, [Dead, InsufficientMana])
    spend_mana = |state, cost| {
        if !state.alive {
            Err(Dead)
        } else if state.mana < cost {
            Err(InsufficientMana)
        } else {
            Ok({ ..state, mana: state.mana - cost })
        }
    }

    restore_mana : State, U64 -> State
    restore_mana = |state, amount| {
        if !state.alive {
            state
        } else {
            { ..state, mana: min_u64(sat_add(state.mana, amount), state.max_mana) }
        }
    }

    spend_stamina : State, U64 -> Try(State, [Dead, InsufficientStamina])
    spend_stamina = |state, cost| {
        if !state.alive {
            Err(Dead)
        } else if state.stamina < cost {
            Err(InsufficientStamina)
        } else {
            Ok({ ..state, stamina: state.stamina - cost })
        }
    }

    restore_stamina : State, U64 -> State
    restore_stamina = |state, amount| {
        if !state.alive {
            state
        } else {
            { ..state, stamina: min_u64(sat_add(state.stamina, amount), state.max_stamina) }
        }
    }

    ## Attach a status effect with strictly positive duration to a living entity.
    add_effect : State, StatusEffect -> Try(State, [Dead, ZeroDuration])
    add_effect = |state, effect| {
        if !state.alive {
            Err(Dead)
        } else if effect.remaining_ticks == 0 {
            Err(ZeroDuration)
        } else {
            Ok({ ..state, effects: List.append(state.effects, effect) })
        }
    }

    remove_effect_kind : State, StatusKind -> State
    remove_effect_kind = |state, kind| {
        kept = List.fold(state.effects, [], |acc, eff| {
            if eff.kind == kind { acc } else { List.append(acc, eff) }
        })
        { ..state, effects: kept }
    }

    clear_effects : State -> State
    clear_effects = |state| { ..state, effects: [] }

    ## Advance one tick: decrement invulnerability frames, apply Regen then Poison (true damage),
    ## decrement status effect durations, and drop expired effects.
    tick : State -> TickOutcome
    tick = |state| {
        next_invuln = sat_sub(state.invuln_frames, 1)
        if !state.alive {
            {
                state: { ..state, invuln_frames: 0, effects: [] },
                poison_damage: 0,
                regen_healed: 0,
                expired_count: 0,
                stunned: Bool.False,
                buff_bonus: 0,
            }
        } else {
            summary = List.fold(
                state.effects,
                { poison: 0.U64, regen: 0.U64, buff: 0.U64, stunned: Bool.False, kept: [], expired: 0.U64 },
                |acc, eff| {
                    if eff.remaining_ticks == 0 {
                        { ..acc, expired: acc.expired + 1 }
                    } else {
                        with_stats = match eff.kind {
                            Poison => { ..acc, poison: sat_add(acc.poison, eff.magnitude) }
                            Regen => { ..acc, regen: sat_add(acc.regen, eff.magnitude) }
                            Buff => { ..acc, buff: sat_add(acc.buff, eff.magnitude) }
                            Stun => { ..acc, stunned: Bool.True }
                        }
                        left = eff.remaining_ticks - 1
                        if left == 0 {
                            { ..with_stats, expired: with_stats.expired + 1 }
                        } else {
                            { ..with_stats, kept: List.append(with_stats.kept, { ..eff, remaining_ticks: left }) }
                        }
                    }
                },
            )
            after_regen = heal({ ..state, invuln_frames: next_invuln }, summary.regen)
            after_poison = apply_true_damage(after_regen.state, summary.poison)
            final_state = if after_poison.state.alive {
                { ..after_poison.state, effects: summary.kept }
            } else {
                after_poison.state
            }
            {
                state: final_state,
                poison_damage: after_poison.hp_lost,
                regen_healed: after_regen.restored,
                expired_count: summary.expired,
                stunned: if final_state.alive { summary.stunned } else { Bool.False },
                buff_bonus: if final_state.alive { summary.buff } else { 0 },
            }
        }
    }

    ## Revive a dead entity with remaining lives, restoring HP to clamp(revive_hp, 1, max_hp).
    revive : State, U64 -> Try(State, [AlreadyAlive, NoLivesRemaining, InvalidReviveHp])
    revive = |state, revive_hp| {
        if state.alive {
            Err(AlreadyAlive)
        } else if state.lives == 0 {
            Err(NoLivesRemaining)
        } else if revive_hp == 0 {
            Err(InvalidReviveHp)
        } else {
            Ok({
                ..state,
                hp: min_u64(revive_hp, state.max_hp),
                shield: 0,
                invuln_frames: 0,
                alive: Bool.True,
                effects: [],
            })
        }
    }

    ## Missing HP below max_hp (saturating).
    missing_hp : State -> U64
    missing_hp = |state| sat_sub(state.max_hp, state.hp)

    ## Missing shield below max_shield (saturating).
    missing_shield : State -> U64
    missing_shield = |state| sat_sub(state.max_shield, state.shield)

    ## Combined living damage buffer (hp + shield, saturating); 0 when dead.
    effective_hp : State -> U64
    effective_hp = |state| {
        if !state.alive {
            0
        } else {
            sat_add(state.hp, state.shield)
        }
    }

    ## Whether an active status effect of the given kind is present.
    has_effect : State, StatusKind -> Bool
    has_effect = |state, kind| List.any(state.effects, |eff| eff.kind == kind and eff.remaining_ticks > 0)

    ## Number of active status effect entries currently attached.
    effect_count : State -> U64
    effect_count = |state| List.len(state.effects)

    ## Whether a living entity has enough mana to pay cost.
    can_spend_mana : State, U64 -> Bool
    can_spend_mana = |state, cost| state.alive and state.mana >= cost

    ## Whether a living entity has enough stamina to pay cost.
    can_spend_stamina : State, U64 -> Bool
    can_spend_stamina = |state, cost| state.alive and state.stamina >= cost

    ## Whether a dead entity still has lives available to revive.
    can_revive : State -> Bool
    can_revive = |state| !state.alive and state.lives > 0

    ## Verify all Health invariants hold on a state snapshot.
    invariants_hold : State -> Bool
    invariants_hold = |state| {
        bounds_ok = state.max_hp > 0 and
            state.max_lives > 0 and
            state.hp <= state.max_hp and
            state.shield <= state.max_shield and
            state.lives <= state.max_lives and
            state.mana <= state.max_mana and
            state.stamina <= state.max_stamina
        life_ok = if state.alive {
            state.hp > 0 and state.lives > 0
        } else {
            state.hp == 0 and state.invuln_frames == 0 and List.len(state.effects) == 0
        }
        effects_ok = List.all(state.effects, |eff| eff.remaining_ticks > 0)
        bounds_ok and life_ok and effects_ok
    }
}

max_u64 : U64
max_u64 = 18446744073709551615

min_u64 : U64, U64 -> U64
min_u64 = |a, b| if a < b { a } else { b }

sat_add : U64, U64 -> U64
sat_add = |a, b| if max_u64 - a < b { max_u64 } else { a + b }

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a < b { 0 } else { a - b }

expect {
    bad_hp = match Health.new({ max_hp: 0, max_shield: 10, max_lives: 2, max_mana: 50, max_stamina: 50 }) {
        Err(InvalidMaxHp) => Bool.True
        _ => Bool.False
    }
    bad_lives = match Health.new({ max_hp: 100, max_shield: 10, max_lives: 0, max_mana: 50, max_stamina: 50 }) {
        Err(InvalidMaxLives) => Bool.True
        _ => Bool.False
    }
    valid_ok = match Health.new({ max_hp: 100, max_shield: 25, max_lives: 2, max_mana: 40, max_stamina: 30 }) {
        Ok(st) =>
            Health.invariants_hold(st)
                and Health.is_alive(st)
                and Health.missing_hp(st) == 0
                and Health.missing_shield(st) == 0
                and Health.effective_hp(st) == 125
                and Health.can_spend_mana(st, 40)
                and !Health.can_spend_mana(st, 41)
                and Health.can_spend_stamina(st, 30)
                and !Health.can_revive(st)
        Err(_) => Bool.False
    }
    bad_hp and bad_lives and valid_ok
}

expect {
    match Health.new({ max_hp: 100, max_shield: 25, max_lives: 2, max_mana: 40, max_stamina: 30 }) {
        Err(_) => Bool.False
        Ok(st) => {
            hit = Health.apply_damage(st, 40)
            shielded_ok =
                hit.absorbed == 25
                    and hit.hp_lost == 15
                    and !hit.blocked
                    and !hit.died
                    and Health.missing_hp(hit.state) == 15
                    and Health.missing_shield(hit.state) == 25
                    and Health.effective_hp(hit.state) == 85
            inv = Health.grant_invuln(hit.state, 3)
            blocked_hit = Health.apply_damage(inv, 50)
            true_hit = Health.apply_true_damage(inv, 10)
            shielded_ok
                and blocked_hit.blocked
                and blocked_hit.hp_lost == 0
                and true_hit.hp_lost == 10
                and true_hit.state.hp == 75
                and Health.invariants_hold(true_hit.state)
        }
    }
}

expect {
    match Health.new({ max_hp: 100, max_shield: 0, max_lives: 2, max_mana: 0, max_stamina: 0 }) {
        Err(_) => Bool.False
        Ok(st) => {
            damaged = Health.apply_damage(st, 20).state
            with_regen = Health.add_effect(damaged, { kind: Regen, magnitude: 10, remaining_ticks: 1 })
            with_both = match with_regen {
                Ok(s1) => Health.add_effect(s1, { kind: Poison, magnitude: 5, remaining_ticks: 2 })
                Err(_) => Err(Dead)
            }
            match with_both {
                Err(_) => Bool.False
                Ok(active) => {
                    t1 = Health.tick(active)
                    Health.has_effect(active, Regen)
                        and Health.has_effect(active, Poison)
                        and Health.effect_count(active) == 2
                        and t1.regen_healed == 10
                        and t1.poison_damage == 5
                        and t1.expired_count == 1
                        and t1.state.hp == 85
                        and !Health.has_effect(t1.state, Regen)
                        and Health.has_effect(t1.state, Poison)
                        and Health.effect_count(t1.state) == 1
                        and Health.invariants_hold(t1.state)
                }
            }
        }
    }
}

expect {
    match Health.new({ max_hp: 50, max_shield: 10, max_lives: 2, max_mana: 10, max_stamina: 10 }) {
        Err(_) => Bool.False
        Ok(st) => {
            d1 = Health.apply_damage(st, 100)
            revived = Health.revive(d1.state, 30)
            match revived {
                Err(_) => Bool.False
                Ok(r1) => {
                    d2 = Health.apply_damage(r1, 50)
                    d1.died
                        and !d1.game_over
                        and Health.can_revive(d1.state)
                        and Health.effective_hp(d1.state) == 0
                        and !Health.can_spend_mana(d1.state, 1)
                        and r1.hp == 30
                        and Health.invariants_hold(r1)
                        and d2.died
                        and d2.game_over
                        and Health.is_game_over(d2.state)
                        and !Health.can_revive(d2.state)
                        and Health.invariants_hold(d2.state)
                }
            }
        }
    }
}
