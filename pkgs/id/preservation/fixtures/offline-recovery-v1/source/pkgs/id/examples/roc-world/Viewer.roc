## Pure projection identity vocabulary. This is NOT an authentication witness:
## applications can construct these values; a future host must select them from
## authenticated session state. No ABI v2 entrypoints are enabled by this module.
Viewer := [
    Seat(U64),
    Role({ pid : U64, role : Str }),
    Spectator,
    PublicArchive,
].{
    ## Exact identity equality: roles include both participant and role name.
    ## Role names are case-sensitive; spectator and archive never alias.
    is_eq : Viewer, Viewer -> Bool
    is_eq = |a, b| match a {
        Seat(pid) => match b {
            Seat(other) => pid == other
            _ => Bool.False
        }
        Role(identity) => match b {
            Role(other) => identity.pid == other.pid and identity.role == other.role
            _ => Bool.False
        }
        Spectator => match b {
            Spectator => Bool.True
            _ => Bool.False
        }
        PublicArchive => match b {
            PublicArchive => Bool.True
            _ => Bool.False
        }
    }
}

# Oracle: the R2 tagged-identity model. Equal iff tag and all payloads match.
# Boundary corpus includes zero and maximum U64, empty and Unicode role names.
expect Viewer.is_eq(Viewer.Seat(0), Viewer.Seat(0))
expect Viewer.is_eq(Viewer.Seat(18446744073709551615), Viewer.Seat(18446744073709551615))
expect !Viewer.is_eq(Viewer.Seat(0), Viewer.Seat(18446744073709551615))
expect Viewer.is_eq(Viewer.Role({ pid: 7, role: "" }), Viewer.Role({ pid: 7, role: "" }))
expect Viewer.is_eq(Viewer.Role({ pid: 7, role: "観客" }), Viewer.Role({ pid: 7, role: "観客" }))
expect !Viewer.is_eq(Viewer.Role({ pid: 7, role: "dealer" }), Viewer.Role({ pid: 8, role: "dealer" }))
expect !Viewer.is_eq(Viewer.Role({ pid: 7, role: "dealer" }), Viewer.Role({ pid: 7, role: "Dealer" }))
expect !Viewer.is_eq(Viewer.Seat(7), Viewer.Role({ pid: 7, role: "" }))
expect !Viewer.is_eq(Viewer.Role({ pid: 7, role: "" }), Viewer.Seat(7))
expect Viewer.is_eq(Viewer.Spectator, Viewer.Spectator)
expect Viewer.is_eq(Viewer.PublicArchive, Viewer.PublicArchive)
expect !Viewer.is_eq(Viewer.Spectator, Viewer.PublicArchive)
expect !Viewer.is_eq(Viewer.PublicArchive, Viewer.Spectator)
expect !Viewer.is_eq(Viewer.Seat(0), Viewer.Spectator)
expect !Viewer.is_eq(Viewer.PublicArchive, Viewer.Seat(0))
