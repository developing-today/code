## Resolve one post-motion Orb Merge contact in integer board units.
Contact := {}.{
    Orb := { id : U64, tier : U64, x : U64, y : U64 }.{}
    Merged := { kept : U64, removed : U64, result : Orb, orbs : List(Orb), points : U64 }.{}
    Step := [Idle, Collision(Merged)].{}
    Failure := [TooMany, BadOrb(U64), NonCanonicalOrder(U64)].{}

    ## Reuse the canonical input guard without looking for contacts.
    check : List(Orb) -> Try({}, Failure)
    check = |orbs| {
        if List.len(orbs) > 64 { Err(Failure.TooMany) }
        else { validate(orbs, List.map_with_index(orbs, |_, i| i)) }
    }

    ## Input uses increasing nonzero ids, tiers 1–10, coordinates 0–65535,
    ## and at most 64 orbs. At most one merge, chosen by lowest id pair.
    resolve : List(Orb) -> Try(Step, Failure)
    resolve = |orbs| {
        match check(orbs) {
                Err(reason) => Err(reason)
                Ok(_) => {
                    indices = List.map_with_index(orbs, |_, i| i)
                    pairs = List.fold(indices, [], |chosen, i| {
                        if List.len(chosen) != 0 { chosen }
                        else { match List.get(orbs, i) {
                            Err(_) => []
                            Ok(left) => {
                                matches = List.keep_if(List.drop_first(orbs, i + 1), |right| fits(left, right))
                                List.map(List.take_first(matches, 1), |right| { left, right })
                            }
                        } }
                    })
                    match List.get(pairs, 0) {
                        Err(_) => Ok(Step.Idle)
                        Ok(pair) => Ok(Step.Collision(merge(orbs, pair.left, pair.right)))
                    }
                }
        }
    }

    radius : U64 -> Try(U64, [BadTier])
    radius = |tier| {
        if tier == 0 { Err(BadTier) }
        else { match List.get([40, 55, 72, 94, 120, 150, 188, 235, 292, 360], tier - 1) {
            Ok(value) => Ok(value)
            Err(_) => Err(BadTier)
        } }
    }
}

validate : List(Contact.Orb), List(U64) -> Try({}, Contact.Failure)
validate = |orbs, indices| List.fold(indices, Ok({}), |acc, index| match acc {
    Err(reason) => Err(reason)
    Ok(_) => match List.get(orbs, index) {
        Err(_) => Err(Contact.Failure.BadOrb(index))
        Ok(orb) => {
            if orb.id == 0 or orb.tier < 1 or orb.tier > 10 or orb.x > 65535 or orb.y > 65535 {
                Err(Contact.Failure.BadOrb(index))
            } else if index == 0 { Ok({}) }
            else { match List.get(orbs, index - 1) {
                Ok(previous) => if orb.id > previous.id { Ok({}) } else { Err(Contact.Failure.NonCanonicalOrder(index)) }
                Err(_) => Err(Contact.Failure.BadOrb(index))
            } }
        }
    }
})

fits : Contact.Orb, Contact.Orb -> Bool
fits = |a, b| {
    if a.tier != b.tier or a.tier >= 10 { Bool.False }
    else {
        dx = gap(a.x, b.x)
        dy = gap(a.y, b.y)
        reach = 2 * (Contact.radius(a.tier) ?? 0)
        dx * dx + dy * dy <= reach * reach
    }
}

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

merge : List(Contact.Orb), Contact.Orb, Contact.Orb -> Contact.Merged
merge = |orbs, left, right| {
    tier = left.tier + 1
    result : Contact.Orb
    result = { id: left.id, tier, x: (left.x + right.x) / 2, y: (left.y + right.y) / 2 }
    others = List.keep_if(orbs, |orb| orb.id != right.id)
    next = List.map(others, |orb| if orb.id == left.id { result } else { orb })
    { kept: left.id, removed: right.id, result, orbs: next, points: tier * tier }
}
