import Contact
import Drop

## One bounded play turn: preview, land, and resolve at most one scored merge.
Game := {}.{
    State := { seed : U64, orbs : List(Contact.Orb), turns : U64, points : U64, over : Bool }.{}
    Outcome := [Placed, Joined(U64), Blocked].{}
    Turn := { state : State, outcome : Outcome }.{}
    Failure := [Ended, TurnLimit, BadState, BadColumn].{}

    arena : Drop.Arena
    arena = { width: 800, height: 900 }

    new : U64 -> State
    new = |seed| { seed: advance(seed), orbs: [], turns: 0, points: 0, over: Bool.False }

    ## Up to three next tiers. Looking never advances the random sequence.
    preview : State -> List(U64)
    preview = |state| {
        if state.over or state.turns >= 256 { [] }
        else {
            next = advance(state.seed)
            choices = [tier_for(state.seed), tier_for(next), tier_for(advance(next))]
            List.take_first(choices, 256 - state.turns)
        }
    }

    play : State, U64 -> Try(Turn, Failure)
    play = |state, x| {
        if state.turns > 256 or state.seed >= 65521 or state.points > state.turns * 100 or List.len(state.orbs) > state.turns {
            Err(Failure.BadState)
        } else if state.over { Err(Failure.Ended) }
        else if state.turns == 256 { Err(Failure.TurnLimit) }
        else if x > arena.width { Err(Failure.BadColumn) }
        else { match Drop.land(arena, state.orbs, { id: state.turns + 1, tier: tier_for(state.seed), x }) {
            Err(Drop.Failure.TopOut) => Ok(blocked(state))
            Err(Drop.Failure.Full) => Ok(blocked(state))
            Err(_) => Err(Failure.BadState)
            Ok(landed) => {
                next : State
                next = { ..state, seed: advance(state.seed), turns: state.turns + 1, orbs: landed.orbs }
                match Contact.resolve(landed.orbs) {
                    Err(_) => Err(Failure.BadState)
                    Ok(Contact.Step.Idle) => Ok({ state: next, outcome: Outcome.Placed })
                    Ok(Contact.Step.Collision(event)) => {
                        bodies = List.map(event.orbs, |orb| if orb.id == event.kept { clip(arena, orb) } else { orb })
                        Ok({ state: { ..next, orbs: bodies, points: state.points + event.points },
                            outcome: Outcome.Joined(event.result.tier) })
                    }
                }
            }
        } }
    }
}

blocked : Game.State -> Game.Turn
blocked = |state| { state: { ..state, over: Bool.True }, outcome: Game.Outcome.Blocked }

## Small deterministic game-only generator; seed normalization avoids overflow.
advance : U64 -> U64
advance = |seed| {
    reduced = seed - (seed / 65521) * 65521
    mixed = reduced * 25173 + 13849
    mixed - (mixed / 65521) * 65521
}

tier_for : U64 -> U64
tier_for = |seed| 1 + (seed - (seed / 3) * 3)

clip : Drop.Arena, Contact.Orb -> Contact.Orb
clip = |arena, orb| {
    r = Contact.radius(orb.tier) ?? 0
    { ..orb, x: bounded(orb.x, r, arena.width - r), y: bounded(orb.y, r, arena.height - r) }
}

bounded : U64, U64, U64 -> U64
bounded = |value, low, high| if value < low { low } else if value > high { high } else { value }
