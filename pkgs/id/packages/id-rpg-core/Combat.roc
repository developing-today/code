import Health

## Deterministic combat resolver supporting multi-phase Boss Fights, 1v1 Duels, and Team Battles.
Combat := {}.{
    TargetPriority : [LowestHp, HighestAttack, Frontline, Random]

    Combatant : {
        id : Str,
        name : Str,
        health : Health.State,
        attack : U64,
        defense : U64,
        speed : U64,
        target_priority : TargetPriority,
    }

    BossPhase : {
        phase_index : U64,
        name : Str,
        hp_threshold_pct : U64,
        attack_bonus_pct : U64,
        defense_bonus : U64,
    }

    Telegraph : {
        attack_name : Str,
        damage : U64,
        aoe : Bool,
        charge_ticks : U64,
        remaining_ticks : U64,
    }

    LootDrop : {
        item_id : Str,
        min_qty : U64,
        max_qty : U64,
        drop_chance_pct : U64,
    }

    LootGrant : {
        item_id : Str,
        quantity : U64,
    }

    BossStatus : [Active, Defeated, PartyWiped]

    BossEvent : [
        PhaseChanged(U64),
        BossEnraged,
        TelegraphStarted(Str, U64),
        TelegraphResolved(Str, U64),
        BossAttacked(Str, U64),
        PartyAttacked(Str, U64),
        BossDefeated(List(LootGrant)),
        PartyWipedEvent,
    ]

    BossFight : {
        boss : Combatant,
        party : List(Combatant),
        phases : List(BossPhase),
        current_phase : U64,
        enrage_tick : U64,
        enraged : Bool,
        tick : U64,
        telegraph : [None, Charging(Telegraph)],
        loot_table : List(LootDrop),
        dropped_loot : List(LootGrant),
        seed : U64,
        status : BossStatus,
        phase_transitions : U64,
    }

    DuelStatus : [Lobby, Active, Finished, Forfeited]
    DuelSide : [Challenger, Opponent]
    DuelReason : [Knockout, Forfeit, Decision]

    DuelRoundLog : {
        round : U64,
        first : DuelSide,
        first_damage : U64,
        second_damage : U64,
    }

    DuelOutcome : {
        winner : DuelSide,
        reason : DuelReason,
        stake_paid : U64,
    }

    DuelState : {
        challenger : Combatant,
        opponent : Combatant,
        challenger_ready : Bool,
        opponent_ready : Bool,
        stake : U64,
        max_rounds : U64,
        round : U64,
        status : DuelStatus,
        outcome : [Pending, Resolved(DuelOutcome)],
        history : List(DuelRoundLog),
        seed : U64,
    }

    TeamSide : [Alpha, Beta]
    TeamAction : [SingleAttack, AoeAttack(U64)]
    TeamStatus : [Ongoing, AlphaWon, BetaWon, Draw]

    TeamTurnLog : {
        round : U64,
        side : TeamSide,
        actor_id : Str,
        target_ids : List(Str),
        total_damage : U64,
    }

    TeamBattle : {
        alpha : List(Combatant),
        beta : List(Combatant),
        round : U64,
        max_rounds : U64,
        status : TeamStatus,
        seed : U64,
        log : List(TeamTurnLog),
    }

    ## Deterministic xorshift64 step (zero-safe) used for loot rolls, ties, and Random targeting.
    step_seed : U64 -> U64
    step_seed = |seed| {
        s = if seed == 0 { 2685821657736338717.U64 } else { seed }
        a = U64.bitwise_xor(s, U64.shl_wrap(s, 13))
        b = U64.bitwise_xor(a, U64.shr_zf_wrap(a, 7))
        U64.bitwise_xor(b, U64.shl_wrap(b, 17))
    }

    ## Compute deterministic mitigated damage with percentage scaling (100 = 1.0x).
    ## Guarantees at least 1 chip damage when attack > 0.
    compute_damage : U64, U64, U64 -> U64
    compute_damage = |attack, defense, scale_pct| {
        if attack == 0 or scale_pct == 0 {
            0
        } else {
            scaled = scale_percent(attack, scale_pct)
            if scaled <= defense {
                1
            } else {
                scaled - defense
            }
        }
    }

    # --- Multi-phase Boss Fights ---

    init_boss_fight : Combatant, List(Combatant), List(BossPhase), U64, List(LootDrop), U64 -> Try(BossFight, [NoPartyMembers, BossNotAlive, InvalidPhases])
    init_boss_fight = |boss, party, phases, enrage_tick, loot_table, seed| {
        if !Health.is_alive(boss.health) {
            Err(BossNotAlive)
        } else if living_count(party) == 0 {
            Err(NoPartyMembers)
        } else if List.len(phases) == 0 {
            Err(InvalidPhases)
        } else {
            sorted_phases = sort_phases_desc(phases)
            first_phase = match List.get(sorted_phases, 0) {
                Ok(p) => p.phase_index
                Err(_) => 1
            }
            Ok({
                boss,
                party,
                phases: sorted_phases,
                current_phase: first_phase,
                enrage_tick,
                enraged: Bool.False,
                tick: 0,
                telegraph: None,
                loot_table,
                dropped_loot: [],
                seed: if seed == 0 { 2685821657736338717.U64 } else { seed },
                status: Active,
                phase_transitions: 0,
            })
        }
    }

    boss_hp_pct : BossFight -> U64
    boss_hp_pct = |fight| hp_percent(fight.boss.health)

    current_boss_phase : BossFight -> [None, Phase(BossPhase)]
    current_boss_phase = |fight| {
        List.fold_until(fight.phases, None, |_, phase| {
            if phase.phase_index == fight.current_phase { Break(Phase(phase)) } else { Continue(None) }
        })
    }

    boss_queue_telegraph : BossFight, Str, U64, Bool, U64 -> Try(BossFight, [FightEnded, TelegraphAlreadyActive, InvalidChargeTicks])
    boss_queue_telegraph = |fight, attack_name, damage, aoe, charge_ticks| {
        if fight.status != Active {
            Err(FightEnded)
        } else if charge_ticks == 0 {
            Err(InvalidChargeTicks)
        } else {
            match fight.telegraph {
                Charging(_) => Err(TelegraphAlreadyActive)
                None => Ok({
                    ..fight,
                    telegraph: Charging({
                        attack_name,
                        damage,
                        aoe,
                        charge_ticks,
                        remaining_ticks: charge_ticks,
                    }),
                })
            }
        }
    }

    ## Execute a party member attack against the boss with phase transition and loot resolution.
    boss_party_attack : BossFight, Str, U64 -> Try({ fight : BossFight, damage : U64, events : List(BossEvent) }, [FightEnded, AttackerNotFound, AttackerDead])
    boss_party_attack = |fight, attacker_id, scale_pct| {
        if fight.status != Active {
            Err(FightEnded)
        } else {
            match find_combatant(fight.party, attacker_id) {
                Err(_) => Err(AttackerNotFound)
                Ok(attacker) => {
                    if !Health.is_alive(attacker.health) {
                        Err(AttackerDead)
                    } else {
                        def_bonus = match current_boss_phase(fight) {
                            Phase(p) => p.defense_bonus
                            None => 0
                        }
                        eff_atk = sat_add(attacker.attack, Health.buff_total(attacker.health))
                        dmg = compute_damage(eff_atk, sat_add(fight.boss.defense, def_bonus), scale_pct)
                        hit = Health.apply_damage(fight.boss.health, dmg)
                        total_dmg = sat_add(hit.absorbed, hit.hp_lost)
                        next_boss = { ..fight.boss, health: hit.state }
                        base_events = [PartyAttacked(attacker_id, total_dmg)]
                        if hit.died {
                            loot_res = resolve_loot(fight.loot_table, fight.seed)
                            done_fight = {
                                ..fight,
                                boss: next_boss,
                                dropped_loot: loot_res.loot,
                                seed: loot_res.seed,
                                status: Defeated,
                                telegraph: None,
                            }
                            Ok({
                                fight: done_fight,
                                damage: total_dmg,
                                events: List.append(base_events, BossDefeated(loot_res.loot)),
                            })
                        } else {
                            updated = { ..fight, boss: next_boss }
                            next_phase = target_phase_index(updated.phases, boss_hp_pct(updated))
                            if next_phase != updated.current_phase {
                                phased = {
                                    ..updated,
                                    current_phase: next_phase,
                                    phase_transitions: updated.phase_transitions + 1,
                                }
                                Ok({
                                    fight: phased,
                                    damage: total_dmg,
                                    events: List.append(base_events, PhaseChanged(next_phase)),
                                })
                            } else {
                                Ok({ fight: updated, damage: total_dmg, events: base_events })
                            }
                        }
                    }
                }
            }
        }
    }

    ## Advance the boss fight by one tick: enrage check, telegraph countdown/execution, and status ticks.
    boss_tick : BossFight -> Try({ fight : BossFight, events : List(BossEvent) }, [FightEnded])
    boss_tick = |fight| {
        if fight.status != Active {
            Err(FightEnded)
        } else {
            next_tick = fight.tick + 1
            newly_enraged = !fight.enraged and fight.enrage_tick > 0 and next_tick >= fight.enrage_tick
            is_enraged = fight.enraged or newly_enraged
            ev0 = if newly_enraged { [BossEnraged] } else { [] }

            # Tick status effects on boss and party.
            boss_ticked = Health.tick(fight.boss.health)
            next_boss0 = { ..fight.boss, health: boss_ticked.state }
            party0 = List.map(fight.party, |m| { ..m, health: Health.tick(m.health).state })

            if !Health.is_alive(next_boss0.health) {
                loot_res = resolve_loot(fight.loot_table, fight.seed)
                done = {
                    ..fight,
                    boss: next_boss0,
                    party: party0,
                    tick: next_tick,
                    enraged: is_enraged,
                    dropped_loot: loot_res.loot,
                    seed: loot_res.seed,
                    status: Defeated,
                    telegraph: None,
                }
                Ok({ fight: done, events: List.append(ev0, BossDefeated(loot_res.loot)) })
            } else {
                phase_bonus = match current_boss_phase(fight) {
                    Phase(p) => p.attack_bonus_pct
                    None => 0
                }
                enrage_bonus = if is_enraged { 50.U64 } else { 0.U64 }
                atk_scale = sat_add(100, sat_add(phase_bonus, enrage_bonus))

                after_tele = match fight.telegraph {
                    None => {
                        party: party0,
                        telegraph: None,
                        events: ev0,
                    }
                    Charging(tel) => {
                        left = sat_sub(tel.remaining_ticks, 1)
                        if left == 0 {
                            hit_res = if tel.aoe {
                                apply_aoe_raw(party0, scale_percent(tel.damage, atk_scale))
                            } else {
                                apply_first_living_raw(party0, scale_percent(tel.damage, atk_scale))
                            }
                            {
                                party: hit_res.foes,
                                telegraph: None,
                                events: List.append(ev0, TelegraphResolved(tel.attack_name, hit_res.total_damage)),
                            }
                        } else {
                            {
                                party: party0,
                                telegraph: Charging({ ..tel, remaining_ticks: left }),
                                events: ev0,
                            }
                        }
                    }
                }

                wiped = living_count(after_tele.party) == 0
                next_status = if wiped { PartyWiped } else { Active }
                final_events = if wiped { List.append(after_tele.events, PartyWipedEvent) } else { after_tele.events }
                next_phase = target_phase_index(fight.phases, hp_percent(next_boss0.health))
                phase_changed = next_phase != fight.current_phase
                events_with_phase = if phase_changed { List.append(final_events, PhaseChanged(next_phase)) } else { final_events }
                final_fight = {
                    ..fight,
                    boss: next_boss0,
                    party: after_tele.party,
                    tick: next_tick,
                    enraged: is_enraged,
                    telegraph: after_tele.telegraph,
                    current_phase: next_phase,
                    phase_transitions: if phase_changed { fight.phase_transitions + 1 } else { fight.phase_transitions },
                    status: next_status,
                }
                Ok({ fight: final_fight, events: events_with_phase })
            }
        }
    }

    ## Deterministic loot roller shared by Boss Fights and tests.
    resolve_loot : List(LootDrop), U64 -> { loot : List(LootGrant), seed : U64 }
    resolve_loot = |table, start_seed| {
        List.fold(table, { loot: [], seed: start_seed }, |acc, drop| {
            s1 = step_seed(acc.seed)
            roll = s1 % 100
            if roll < drop.drop_chance_pct and drop.max_qty >= drop.min_qty and drop.max_qty > 0 {
                s2 = step_seed(s1)
                span = (drop.max_qty - drop.min_qty) + 1
                qty = drop.min_qty + (s2 % span)
                { loot: List.append(acc.loot, { item_id: drop.item_id, quantity: qty }), seed: s2 }
            } else {
                { loot: acc.loot, seed: s1 }
            }
        })
    }

    # --- 1v1 Duels ---

    new_duel : Combatant, Combatant, U64, U64, U64 -> Try(DuelState, [InvalidMaxRounds, CombatantDead])
    new_duel = |challenger, opponent, stake, max_rounds, seed| {
        if max_rounds == 0 {
            Err(InvalidMaxRounds)
        } else if !Health.is_alive(challenger.health) or !Health.is_alive(opponent.health) {
            Err(CombatantDead)
        } else {
            Ok({
                challenger,
                opponent,
                challenger_ready: Bool.False,
                opponent_ready: Bool.False,
                stake,
                max_rounds,
                round: 0,
                status: Lobby,
                outcome: Pending,
                history: [],
                seed: if seed == 0 { 2685821657736338717.U64 } else { seed },
            })
        }
    }

    duel_set_ready : DuelState, DuelSide, Bool -> Try(DuelState, [DuelNotInLobby])
    duel_set_ready = |duel, side, ready| {
        if duel.status != Lobby {
            Err(DuelNotInLobby)
        } else {
            match side {
                Challenger => Ok({ ..duel, challenger_ready: ready })
                Opponent => Ok({ ..duel, opponent_ready: ready })
            }
        }
    }

    duel_start : DuelState -> Try(DuelState, [DuelNotInLobby, PlayersNotReady])
    duel_start = |duel| {
        if duel.status != Lobby {
            Err(DuelNotInLobby)
        } else if !duel.challenger_ready or !duel.opponent_ready {
            Err(PlayersNotReady)
        } else {
            Ok({ ..duel, status: Active })
        }
    }

    ## Forfeit the duel from Lobby (stake refunded: stake_paid == 0) or Active (stake_paid == stake).
    duel_forfeit : DuelState, DuelSide -> Try(DuelState, [DuelAlreadyOver])
    duel_forfeit = |duel, side| {
        match duel.status {
            Finished => Err(DuelAlreadyOver)
            Forfeited => Err(DuelAlreadyOver)
            Lobby => {
                winner = opposite_duel_side(side)
                Ok({
                    ..duel,
                    status: Forfeited,
                    outcome: Resolved({ winner, reason: Forfeit, stake_paid: 0 }),
                })
            }
            Active => {
                winner = opposite_duel_side(side)
                Ok({
                    ..duel,
                    status: Forfeited,
                    outcome: Resolved({ winner, reason: Forfeit, stake_paid: duel.stake }),
                })
            }
        }
    }

    duel_step_round : DuelState -> Try(DuelState, [DuelNotActive])
    duel_step_round = |duel| {
        if duel.status != Active {
            Err(DuelNotActive)
        } else {
            next_round = duel.round + 1
            c_tick = Health.tick(duel.challenger.health)
            o_tick = Health.tick(duel.opponent.health)
            c0 = { ..duel.challenger, health: c_tick.state }
            o0 = { ..duel.opponent, health: o_tick.state }

            if !Health.is_alive(c0.health) or !Health.is_alive(o0.health) {
                winner = if Health.is_alive(c0.health) { Challenger } else { Opponent }
                Ok({
                    ..duel,
                    challenger: c0,
                    opponent: o0,
                    round: next_round,
                    status: Finished,
                    outcome: Resolved({ winner, reason: Knockout, stake_paid: duel.stake }),
                    history: List.append(duel.history, { round: next_round, first: Challenger, first_damage: 0, second_damage: 0 }),
                })
            } else {
                speed_res = if c0.speed > o0.speed {
                    { first: Challenger, seed: duel.seed }
                } else if o0.speed > c0.speed {
                    { first: Opponent, seed: duel.seed }
                } else {
                    s1 = step_seed(duel.seed)
                    side = if s1 % 2 == 0 { Challenger } else { Opponent }
                    { first: side, seed: s1 }
                }

                exchange = match speed_res.first {
                    Challenger => {
                        hit1 = strike_pair(c0, o0, 100)
                        hit2 = if Health.is_alive(hit1.defender.health) {
                            strike_pair(hit1.defender, c0, 100)
                        } else {
                            { defender: c0, damage: 0 }
                        }
                        { c: hit2.defender, o: hit1.defender, d1: hit1.damage, d2: hit2.damage }
                    }
                    Opponent => {
                        hit1 = strike_pair(o0, c0, 100)
                        hit2 = if Health.is_alive(hit1.defender.health) {
                            strike_pair(hit1.defender, o0, 100)
                        } else {
                            { defender: o0, damage: 0 }
                        }
                        { c: hit1.defender, o: hit2.defender, d1: hit1.damage, d2: hit2.damage }
                    }
                }

                entry : DuelRoundLog
                entry = {
                    round: next_round,
                    first: speed_res.first,
                    first_damage: exchange.d1,
                    second_damage: exchange.d2,
                }
                base = {
                    ..duel,
                    challenger: exchange.c,
                    opponent: exchange.o,
                    round: next_round,
                    seed: speed_res.seed,
                    history: List.append(duel.history, entry),
                }

                if !Health.is_alive(exchange.o.health) {
                    Ok({
                        ..base,
                        status: Finished,
                        outcome: Resolved({ winner: Challenger, reason: Knockout, stake_paid: duel.stake }),
                    })
                } else if !Health.is_alive(exchange.c.health) {
                    Ok({
                        ..base,
                        status: Finished,
                        outcome: Resolved({ winner: Opponent, reason: Knockout, stake_paid: duel.stake }),
                    })
                } else if next_round >= duel.max_rounds {
                    c_pct = hp_percent(exchange.c.health)
                    o_pct = hp_percent(exchange.o.health)
                    winner = if c_pct > o_pct { Challenger }
                        else if o_pct > c_pct { Opponent }
                        else if exchange.c.health.hp >= exchange.o.health.hp { Challenger }
                        else { Opponent }
                    Ok({
                        ..base,
                        status: Finished,
                        outcome: Resolved({ winner, reason: Decision, stake_paid: duel.stake }),
                    })
                } else {
                    Ok(base)
                }
            }
        }
    }

    duel_run_to_end : DuelState -> Try(DuelState, [DuelNotActive])
    duel_run_to_end = |duel| {
        if duel.status != Active {
            Err(DuelNotActive)
        } else {
            Ok(duel_loop(duel))
        }
    }

    # --- Team Battles ---

    new_team_battle : List(Combatant), List(Combatant), U64, U64 -> Try(TeamBattle, [EmptyTeam, InvalidMaxRounds])
    new_team_battle = |alpha, beta, max_rounds, seed| {
        if living_count(alpha) == 0 or living_count(beta) == 0 {
            Err(EmptyTeam)
        } else if max_rounds == 0 {
            Err(InvalidMaxRounds)
        } else {
            Ok({
                alpha,
                beta,
                round: 0,
                max_rounds,
                status: Ongoing,
                seed: if seed == 0 { 2685821657736338717.U64 } else { seed },
                log: [],
            })
        }
    }

    team_living_count : List(Combatant) -> U64
    team_living_count = |team| living_count(team)

    team_check_victory : TeamBattle -> TeamStatus
    team_check_victory = |battle| {
        a_alive = living_count(battle.alpha)
        b_alive = living_count(battle.beta)
        if a_alive == 0 and b_alive == 0 { Draw }
        else if b_alive == 0 { AlphaWon }
        else if a_alive == 0 { BetaWon }
        else { Ongoing }
    }

    team_select_target : List(Combatant), TargetPriority, U64 -> Try({ index : U64, seed : U64 }, [NoLivingTargets])
    team_select_target = |foes, priority, seed| {
        living_indices = List.fold(foes, { idx: 0.U64, out: [] }, |acc, c| {
            next_out = if Health.is_alive(c.health) { List.append(acc.out, acc.idx) } else { acc.out }
            { idx: acc.idx + 1, out: next_out }
        }).out
        n = List.len(living_indices)
        if n == 0 {
            Err(NoLivingTargets)
        } else {
            match priority {
                Frontline => {
                    idx = List.get(living_indices, 0) ?? 0
                    Ok({ index: idx, seed })
                }
                Random => {
                    s1 = step_seed(seed)
                    pick = s1 % n
                    idx = List.get(living_indices, pick) ?? 0
                    Ok({ index: idx, seed: s1 })
                }
                LowestHp => {
                    chosen = List.fold(living_indices, { idx: List.get(living_indices, 0) ?? 0, best_hp: 18446744073709551615.U64 }, |acc, i| {
                        hp = match List.get(foes, i) {
                            Ok(c) => c.health.hp
                            Err(_) => 18446744073709551615.U64
                        }
                        if hp < acc.best_hp { { idx: i, best_hp: hp } } else { acc }
                    })
                    Ok({ index: chosen.idx, seed })
                }
                HighestAttack => {
                    chosen = List.fold(living_indices, { idx: List.get(living_indices, 0) ?? 0, best_atk: 0.U64, first: Bool.True }, |acc, i| {
                        atk = match List.get(foes, i) {
                            Ok(c) => c.attack
                            Err(_) => 0.U64
                        }
                        if acc.first or atk > acc.best_atk {
                            { idx: i, best_atk: atk, first: Bool.False }
                        } else {
                            acc
                        }
                    })
                    Ok({ index: chosen.idx, seed })
                }
            }
        }
    }

    team_step_action : TeamBattle, TeamSide, Str, TeamAction -> Try(TeamBattle, [BattleEnded, ActorNotFound, ActorDead, ActorStunned])
    team_step_action = |battle, side, actor_id, action| {
        if battle.status != Ongoing {
            Err(BattleEnded)
        } else {
            allies = match side { Alpha => battle.alpha, Beta => battle.beta }
            enemies = match side { Alpha => battle.beta, Beta => battle.alpha }
            match find_combatant(allies, actor_id) {
                Err(_) => Err(ActorNotFound)
                Ok(actor) => {
                    if !Health.is_alive(actor.health) {
                        Err(ActorDead)
                    } else if Health.is_stunned(actor.health) {
                        Err(ActorStunned)
                    } else {
                        match action {
                            SingleAttack => {
                                match team_select_target(enemies, actor.target_priority, battle.seed) {
                                    Err(_) => Ok({ ..battle, status: team_check_victory(battle) })
                                    Ok(sel) => match List.get(enemies, sel.index) {
                                        Err(_) => Ok(battle)
                                        Ok(target) => {
                                            hit = strike_pair(actor, target, 100)
                                            next_enemies = set_combatant_at(enemies, sel.index, hit.defender)
                                            log_entry : TeamTurnLog
                                            log_entry = {
                                                round: battle.round,
                                                side,
                                                actor_id,
                                                target_ids: [target.id],
                                                total_damage: hit.damage,
                                            }
                                            updated = match side {
                                                Alpha => { ..battle, beta: next_enemies, seed: sel.seed, log: List.append(battle.log, log_entry) }
                                                Beta => { ..battle, alpha: next_enemies, seed: sel.seed, log: List.append(battle.log, log_entry) }
                                            }
                                            Ok({ ..updated, status: team_check_victory(updated) })
                                        }
                                    }
                                }
                            }
                            AoeAttack(pct) => {
                                aoe_res = apply_aoe_attacker(actor, enemies, pct)
                                log_entry : TeamTurnLog
                                log_entry = {
                                    round: battle.round,
                                    side,
                                    actor_id,
                                    target_ids: aoe_res.target_ids,
                                    total_damage: aoe_res.total_damage,
                                }
                                updated = match side {
                                    Alpha => { ..battle, beta: aoe_res.foes, log: List.append(battle.log, log_entry) }
                                    Beta => { ..battle, alpha: aoe_res.foes, log: List.append(battle.log, log_entry) }
                                }
                                Ok({ ..updated, status: team_check_victory(updated) })
                            }
                        }
                    }
                }
            }
        }
    }

    team_step_round : TeamBattle -> Try(TeamBattle, [BattleEnded])
    team_step_round = |battle| {
        if battle.status != Ongoing {
            Err(BattleEnded)
        } else {
            next_round = battle.round + 1
            r0 = { ..battle, round: next_round }
            alpha_ids = List.map(r0.alpha, |c| c.id)
            after_alpha = run_team_turns(r0, Alpha, alpha_ids)
            after_beta = if after_alpha.status == Ongoing {
                beta_ids = List.map(after_alpha.beta, |c| c.id)
                run_team_turns(after_alpha, Beta, beta_ids)
            } else {
                after_alpha
            }
            if after_beta.status != Ongoing {
                Ok(after_beta)
            } else {
                ticked = {
                    ..after_beta,
                    alpha: List.map(after_beta.alpha, |c| { ..c, health: Health.tick(c.health).state }),
                    beta: List.map(after_beta.beta, |c| { ..c, health: Health.tick(c.health).state }),
                }
                checked = team_check_victory(ticked)
                if checked != Ongoing {
                    Ok({ ..ticked, status: checked })
                } else if next_round >= ticked.max_rounds {
                    a_alive = living_count(ticked.alpha)
                    b_alive = living_count(ticked.beta)
                    decided = if a_alive > b_alive { AlphaWon }
                        else if b_alive > a_alive { BetaWon }
                        else {
                            a_hp = total_hp(ticked.alpha)
                            b_hp = total_hp(ticked.beta)
                            if a_hp > b_hp { AlphaWon }
                            else if b_hp > a_hp { BetaWon }
                            else { Draw }
                        }
                    Ok({ ..ticked, status: decided })
                } else {
                    Ok(ticked)
                }
            }
        }
    }

    team_run_to_end : TeamBattle -> Try(TeamBattle, [BattleEnded])
    team_run_to_end = |battle| {
        if battle.status != Ongoing {
            Err(BattleEnded)
        } else {
            Ok(team_loop(battle))
        }
    }
}

max_u64 : U64
max_u64 = 18446744073709551615

sat_add : U64, U64 -> U64
sat_add = |a, b| if max_u64 - a < b { max_u64 } else { a + b }

sat_sub : U64, U64 -> U64
sat_sub = |a, b| if a < b { 0 } else { a - b }

scale_percent : U64, U64 -> U64
scale_percent = |value, pct| {
    if value == 0 or pct == 0 {
        0
    } else if max_u64 / value < pct {
        (value / 100) * pct + ((value % 100) * pct) / 100
    } else {
        (value * pct) / 100
    }
}

hp_percent : Health.State -> U64
hp_percent = |h| {
    if h.max_hp == 0 or h.hp == 0 {
        0
    } else if max_u64 / h.hp < 100 {
        (h.hp / (h.max_hp / 100))
    } else {
        (h.hp * 100) / h.max_hp
    }
}

living_count : List(Combat.Combatant) -> U64
living_count = |list| List.fold(list, 0, |acc, c| if Health.is_alive(c.health) { acc + 1 } else { acc })

total_hp : List(Combat.Combatant) -> U64
total_hp = |list| List.fold(list, 0, |acc, c| sat_add(acc, c.health.hp))

find_combatant : List(Combat.Combatant), Str -> Try(Combat.Combatant, [NotFound])
find_combatant = |list, target_id| {
    found = List.fold_until(list, None, |_, c| {
        if c.id == target_id { Break(Some(c)) } else { Continue(None) }
    })
    match found {
        Some(c) => Ok(c)
        None => Err(NotFound)
    }
}

set_combatant_at : List(Combat.Combatant), U64, Combat.Combatant -> List(Combat.Combatant)
set_combatant_at = |items, target, replacement| {
    List.fold(items, { idx: 0.U64, out: [] }, |acc, item| {
        chosen = if acc.idx == target { replacement } else { item }
        { idx: acc.idx + 1, out: List.append(acc.out, chosen) }
    }).out
}

sort_phases_desc : List(Combat.BossPhase) -> List(Combat.BossPhase)
sort_phases_desc = |phases| List.fold(phases, [], |acc, p| insert_phase_desc(acc, p))

insert_phase_desc : List(Combat.BossPhase), Combat.BossPhase -> List(Combat.BossPhase)
insert_phase_desc = |sorted, item| {
    res = List.fold(sorted, { inserted: Bool.False, out: [] }, |acc, cur| {
        if !acc.inserted and item.hp_threshold_pct > cur.hp_threshold_pct {
            { inserted: Bool.True, out: List.concat(acc.out, [item, cur]) }
        } else {
            { inserted: acc.inserted, out: List.append(acc.out, cur) }
        }
    })
    if res.inserted { res.out } else { List.append(res.out, item) }
}

target_phase_index : List(Combat.BossPhase), U64 -> U64
target_phase_index = |sorted_phases, current_hp_pct| {
    res = List.fold(sorted_phases, { found: Bool.False, idx: 1.U64 }, |acc, phase| {
        if current_hp_pct <= phase.hp_threshold_pct {
            { found: Bool.True, idx: phase.phase_index }
        } else if !acc.found {
            { found: Bool.True, idx: phase.phase_index }
        } else {
            acc
        }
    })
    res.idx
}

apply_aoe_raw : List(Combat.Combatant), U64 -> { foes : List(Combat.Combatant), total_damage : U64 }
apply_aoe_raw = |foes, raw_damage| List.fold(foes, { foes: [], total_damage: 0.U64 }, |acc, c| {
    if !Health.is_alive(c.health) {
        { foes: List.append(acc.foes, c), total_damage: acc.total_damage }
    } else {
        hit = Health.apply_damage(c.health, raw_damage)
        dealt = sat_add(hit.absorbed, hit.hp_lost)
        { foes: List.append(acc.foes, { ..c, health: hit.state }), total_damage: sat_add(acc.total_damage, dealt) }
    }
})

apply_first_living_raw : List(Combat.Combatant), U64 -> { foes : List(Combat.Combatant), total_damage : U64 }
apply_first_living_raw = |foes, raw_damage| {
    res = List.fold(foes, { hit_done: Bool.False, foes: [], total_damage: 0.U64 }, |acc, c| {
        if !acc.hit_done and Health.is_alive(c.health) {
            hit = Health.apply_damage(c.health, raw_damage)
            dealt = sat_add(hit.absorbed, hit.hp_lost)
            { hit_done: Bool.True, foes: List.append(acc.foes, { ..c, health: hit.state }), total_damage: dealt }
        } else {
            { ..acc, foes: List.append(acc.foes, c) }
        }
    })
    { foes: res.foes, total_damage: res.total_damage }
}

apply_aoe_attacker : Combat.Combatant, List(Combat.Combatant), U64 -> { foes : List(Combat.Combatant), target_ids : List(Str), total_damage : U64 }
apply_aoe_attacker = |attacker, foes, pct| {
    List.fold(foes, { foes: [], target_ids: [], total_damage: 0.U64 }, |acc, target| {
        if !Health.is_alive(target.health) {
            { ..acc, foes: List.append(acc.foes, target) }
        } else {
            hit = strike_pair(attacker, target, pct)
            {
                foes: List.append(acc.foes, hit.defender),
                target_ids: List.append(acc.target_ids, target.id),
                total_damage: sat_add(acc.total_damage, hit.damage),
            }
        }
    })
}

strike_pair : Combat.Combatant, Combat.Combatant, U64 -> { defender : Combat.Combatant, damage : U64 }
strike_pair = |attacker, defender, scale_pct| {
    if !Health.is_alive(attacker.health) or Health.is_stunned(attacker.health) or !Health.is_alive(defender.health) {
        { defender, damage: 0 }
    } else {
        eff_atk = sat_add(attacker.attack, Health.buff_total(attacker.health))
        dmg = Combat.compute_damage(eff_atk, defender.defense, scale_pct)
        hit = Health.apply_damage(defender.health, dmg)
        { defender: { ..defender, health: hit.state }, damage: sat_add(hit.absorbed, hit.hp_lost) }
    }
}

opposite_duel_side : Combat.DuelSide -> Combat.DuelSide
opposite_duel_side = |side| match side {
    Challenger => Opponent
    Opponent => Challenger
}

duel_loop : Combat.DuelState -> Combat.DuelState
duel_loop = |duel| {
    if duel.status != Active {
        duel
    } else {
        match Combat.duel_step_round(duel) {
            Ok(next) => duel_loop(next)
            Err(_) => duel
        }
    }
}

run_team_turns : Combat.TeamBattle, Combat.TeamSide, List(Str) -> Combat.TeamBattle
run_team_turns = |battle, side, actor_ids| {
    List.fold(actor_ids, battle, |acc, actor_id| {
        if acc.status != Ongoing {
            acc
        } else {
            match Combat.team_step_action(acc, side, actor_id, SingleAttack) {
                Ok(next) => next
                Err(_) => acc
            }
        }
    })
}

team_loop : Combat.TeamBattle -> Combat.TeamBattle
team_loop = |battle| {
    if battle.status != Ongoing {
        battle
    } else {
        match Combat.team_step_round(battle) {
            Ok(next) => team_loop(next)
            Err(_) => battle
        }
    }
}
