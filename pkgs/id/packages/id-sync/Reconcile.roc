## Reconcile offline text edits against a saved base and surface divergent drafts.
Reconcile := {}.{
    Conflict := { base : Str, local : Str, remote : Str }.{}

    ## Merge one field at a time. An empty string is ordinary content.
    field : Str, Str, Str -> Try(Str, Conflict)
    field = |base, local, remote| {
        if local == remote or remote == base { Ok(local) }
        else if local == base { Ok(remote) }
        else { Err({ base, local, remote }) }
    }

    ## Recheck the remote version when applying a user's explicit resolution.
    resolve : Conflict, Str, Str -> Try(Str, Conflict)
    resolve = |conflict, chosen, latest| field(conflict.remote, chosen, latest)
}
