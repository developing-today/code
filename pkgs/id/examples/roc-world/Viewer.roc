## Pure projection identity vocabulary. This is NOT an authentication witness:
## applications can construct these values; a future host must select them from
## authenticated session state. No ABI v2 entrypoints are enabled by this module.
##
## Wire contract (`ABI.md`, "Viewer projection contract (pre-v2)", mirrored by
## `id_worlds::program_bundle::Viewer`):
## - `Seat(pid)`              -> `{"kind":"seat","pid":<u64>}`
## - `Role({ pid, role })`    -> `{"kind":"role","pid":<u64>,"role":"<str>"}`
## - `Spectator`              -> `{"kind":"spectator"}`
## - `PublicArchive`          -> `{"kind":"public_archive"}`
##
## Exported by `package.roc` for pure library/test use; intentionally excluded
## from `platform.roc`'s 9-module ABI v1 surface until a versioned v2 host
## projection entrypoint is negotiated.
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

    ## Extract the participant ID when the viewer is a Seat or Role.
    participant_id : Viewer -> Try(U64, [NoParticipant])
    participant_id = |viewer| match viewer {
        Seat(pid) => Ok(pid)
        Role(identity) => Ok(identity.pid)
        Spectator => Err(NoParticipant)
        PublicArchive => Err(NoParticipant)
    }

    ## True only for an exact Seat(pid); a Role with the same pid never aliases a Seat.
    is_seat : Viewer, U64 -> Bool
    is_seat = |viewer, pid| match viewer {
        Seat(other) => other == pid
        _ => Bool.False
    }

    ## True only for a Role carrying the exact case-sensitive role name.
    has_role : Viewer, Str -> Bool
    has_role = |viewer, expected| match viewer {
        Role(identity) => identity.role == expected
        _ => Bool.False
    }

    ## True for non-participant public projections (Spectator or PublicArchive).
    is_public : Viewer -> Bool
    is_public = |viewer| match viewer {
        Spectator => Bool.True
        PublicArchive => Bool.True
        _ => Bool.False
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
expect Viewer.participant_id(Viewer.Seat(7)) == Ok(7)
expect Viewer.participant_id(Viewer.Role({ pid: 7, role: "dealer" })) == Ok(7)
expect Viewer.participant_id(Viewer.Spectator) == Err(NoParticipant)
expect Viewer.participant_id(Viewer.PublicArchive) == Err(NoParticipant)
expect Viewer.is_seat(Viewer.Seat(7), 7)
expect !Viewer.is_seat(Viewer.Role({ pid: 7, role: "dealer" }), 7)
expect Viewer.has_role(Viewer.Role({ pid: 7, role: "dealer" }), "dealer")
expect !Viewer.has_role(Viewer.Role({ pid: 7, role: "Dealer" }), "dealer")
expect !Viewer.has_role(Viewer.Seat(7), "")
expect Viewer.is_public(Viewer.Spectator) and Viewer.is_public(Viewer.PublicArchive)
expect !Viewer.is_public(Viewer.Seat(0)) and !Viewer.is_public(Viewer.Role({ pid: 0, role: "observer" }))
