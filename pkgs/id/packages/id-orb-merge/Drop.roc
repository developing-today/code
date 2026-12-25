import Contact

## Deterministic vertical landing with fixed lateral position.
Drop := {}.{
    Arena := { width : U64, height : U64 }.{}
    Piece := { id : U64, tier : U64, x : U64 }.{}
    Support := [Floor, Stack(U64)].{}
    Landing := { orb : Contact.Orb, support : Support, orbs : List(Contact.Orb) }.{}
    Failure := [BadArena, BadPiece, BadStack(Contact.Failure), Outside(U64), Full, TopOut].{}

    ## Downward y axis. Clip the requested x to the side walls and stop on
    ## the highest vertical support. Does not move existing orbs.
    land : Arena, List(Contact.Orb), Piece -> Try(Landing, Failure)
    land = |arena, orbs, piece| {
        if arena.width == 0 or arena.height == 0 or arena.width > 65535 or arena.height > 65535 {
            Err(Failure.BadArena)
        } else if List.len(orbs) >= 64 { Err(Failure.Full) }
        else { match Contact.check(orbs) {
            Err(reason) => Err(Failure.BadStack(reason))
            Ok(_) => match first_outside(arena, orbs) {
                Err(id) => Err(Failure.Outside(id))
                Ok(_) => match Contact.radius(piece.tier) {
                    Err(_) => Err(Failure.BadPiece)
                    Ok(radius) => {
                        ordered = List.all(orbs, |orb| orb.id < piece.id)
                        if !ordered or piece.id == 0 or piece.x > 65535 { Err(Failure.BadPiece) }
                        else if radius * 2 > arena.width or radius * 2 > arena.height { Err(Failure.BadArena) }
                        else {
                            right = arena.width - radius
                            x = if piece.x < radius { radius } else if piece.x > right { right } else { piece.x }
                            initial : Surface
                            initial = { y: arena.height - radius, support: Support.Floor }
                            surface = List.fold(orbs, initial, |current, fixed| above(current, x, radius, fixed))
                            if surface.y < radius { Err(Failure.TopOut) }
                            else {
                                orb : Contact.Orb
                                orb = { id: piece.id, tier: piece.tier, x, y: surface.y }
                                Ok({ orb, support: surface.support, orbs: List.append(orbs, orb) })
                            }
                        }
                    }
                }
            }
        } }
    }
}

Surface : { y : U64, support : Drop.Support }

above : Surface, U64, U64, Contact.Orb -> Surface
above = |current, x, radius, fixed| {
    reach = radius + (Contact.radius(fixed.tier) ?? 0)
    dx = if x > fixed.x { x - fixed.x } else { fixed.x - x }
    if dx >= reach { current }
    else {
        vertical = floor_root(reach * reach - dx * dx, 0, reach)
        y = if fixed.y < vertical { 0 } else { fixed.y - vertical }
        if y < current.y { { y, support: Drop.Support.Stack(fixed.id) } } else { current }
    }
}

## These are circle radii, not a generic root API. The search is bounded
## by the sum of two game radii (at most 720 units).
floor_root : U64, U64, U64 -> U64
floor_root = |square, low, high| {
    if low == high { low }
    else {
        mid = (low + high + 1) / 2
        if mid * mid <= square { floor_root(square, mid, high) }
        else { floor_root(square, low, mid - 1) }
    }
}

first_outside : Drop.Arena, List(Contact.Orb) -> Try({}, U64)
first_outside = |arena, orbs| List.fold(orbs, Ok({}), |acc, orb| match acc {
    Err(id) => Err(id)
    Ok(_) => {
        r = Contact.radius(orb.tier) ?? 0
        if orb.x < r or orb.y < r or orb.x + r > arena.width or orb.y + r > arena.height { Err(orb.id) }
        else { Ok({}) }
    }
})
