import world.Viewer

Consumer := {}.{}

# ABI reference: verifies `../Viewer.roc` against `../ABI.md` (`Viewer
# projection contract (pre-v2)`): distinct `Seat`, `Role` (case-sensitive),
# `Spectator`, and `PublicArchive` variants; projection-only (not host
# auth); ABI v1 has no viewer-scoped projection exports.

# Model-based property: exhaustive pair matrix over boundary representatives.
# The independent oracle uses fixture IDs, not Viewer equality or inspection.
# Duplicate identities ensure equality is about values, not list positions.
identities : List({ id : U64, viewer : Viewer })
identities = [
    { id: 0, viewer: Viewer.Seat(0) },
    { id: 0, viewer: Viewer.Seat(0) },
    { id: 1, viewer: Viewer.Seat(18446744073709551615) },
    { id: 2, viewer: Viewer.Role({ pid: 0, role: "" }) },
    { id: 3, viewer: Viewer.Role({ pid: 0, role: "dealer" }) },
    { id: 4, viewer: Viewer.Role({ pid: 1, role: "dealer" }) },
    { id: 5, viewer: Viewer.Role({ pid: 0, role: "Dealer" }) },
    { id: 6, viewer: Viewer.Role({ pid: 0, role: "観客" }) },
    { id: 7, viewer: Viewer.Spectator },
    { id: 7, viewer: Viewer.Spectator },
    { id: 8, viewer: Viewer.PublicArchive },
]

expect !List.any(identities, |a| List.any(identities, |b|
    Viewer.is_eq(a.viewer, b.viewer) != (a.id == b.id),
))

# Oracle: application policy example, NOT host authorization. A role carrying
# the owner's participant ID must not silently count as that participant's seat.
can_see_hand : Viewer -> Bool
can_see_hand = |viewer| match viewer {
    Viewer.Seat(pid) => pid == 7
    _ => Bool.False
}

expect can_see_hand(Viewer.Seat(7))
expect !can_see_hand(Viewer.Seat(8))
expect !can_see_hand(Viewer.Role({ pid: 7, role: "dealer" }))
expect !can_see_hand(Viewer.Spectator)
expect !can_see_hand(Viewer.PublicArchive)
expect Viewer.is_seat(Viewer.Seat(7), 7) and !Viewer.is_seat(Viewer.Role({ pid: 7, role: "dealer" }), 7)
expect Viewer.has_role(Viewer.Role({ pid: 7, role: "観客" }), "観客")
expect Viewer.participant_id(Viewer.Role({ pid: 7, role: "dealer" })) == Ok(7)
expect Viewer.participant_id(Viewer.Spectator) == Err(NoParticipant)
expect Viewer.is_public(Viewer.PublicArchive) and !Viewer.is_public(Viewer.Seat(7))
