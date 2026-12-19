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

    ## Extract the participant ID for seated or role-bearing viewers.
    participant_id : Viewer -> Try(U64, [NoParticipant])
    participant_id = |viewer| match viewer {
        Seat(pid) => Ok(pid)
        Role(identity) => Ok(identity.pid)
        Spectator => Err(NoParticipant)
        PublicArchive => Err(NoParticipant)
    }

    ## Extract the role label when the viewer carries an explicit role.
    role_name : Viewer -> Try(Str, [NoRole])
    role_name = |viewer| match viewer {
        Role(identity) => Ok(identity.role)
        Seat(_) => Err(NoRole)
        Spectator => Err(NoRole)
        PublicArchive => Err(NoRole)
    }

    ## True for read-only public projections (`Spectator` and `PublicArchive`).
    is_public : Viewer -> Bool
    is_public = |viewer| match viewer {
        Spectator => Bool.True
        PublicArchive => Bool.True
        Seat(_) => Bool.False
        Role(_) => Bool.False
    }

    ## True for participant-bound projections (`Seat` and `Role`) that may submit actions.
    can_act : Viewer -> Bool
    can_act = |viewer| !is_public(viewer)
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
expect Viewer.participant_id(Viewer.Seat(0)) == Ok(0)
expect Viewer.participant_id(Viewer.Seat(18446744073709551615)) == Ok(18446744073709551615)
expect Viewer.participant_id(Viewer.Role({ pid: 7, role: "dealer" })) == Ok(7)
expect Viewer.participant_id(Viewer.Spectator) == Err(NoParticipant)
expect Viewer.participant_id(Viewer.PublicArchive) == Err(NoParticipant)
expect Viewer.role_name(Viewer.Role({ pid: 7, role: "観客" })) == Ok("観客")
expect Viewer.role_name(Viewer.Role({ pid: 7, role: "" })) == Ok("")
expect Viewer.role_name(Viewer.Seat(7)) == Err(NoRole)
expect Viewer.role_name(Viewer.Spectator) == Err(NoRole)
expect Viewer.role_name(Viewer.PublicArchive) == Err(NoRole)
expect Viewer.is_public(Viewer.Spectator)
expect Viewer.is_public(Viewer.PublicArchive)
expect !Viewer.is_public(Viewer.Seat(1))
expect !Viewer.is_public(Viewer.Role({ pid: 1, role: "gm" }))
expect Viewer.can_act(Viewer.Seat(1))
expect Viewer.can_act(Viewer.Role({ pid: 1, role: "gm" }))
expect !Viewer.can_act(Viewer.Spectator)
expect !Viewer.can_act(Viewer.PublicArchive)
