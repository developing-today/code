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

    ## True when local and remote edits diverge from base and from each other.
    has_conflict : Str, Str, Str -> Bool
    has_conflict = |base, local, remote| match field(base, local, remote) {
        Ok(_) => Bool.False
        Err(_) => Bool.True
    }

    ## Resolve a conflict by choosing the local draft against the latest remote text.
    keep_local : Conflict, Str -> Try(Str, Conflict)
    keep_local = |conflict, latest| resolve(conflict, conflict.local, latest)

    ## Resolve a conflict by accepting the conflict's remote draft against the latest remote text.
    keep_remote : Conflict, Str -> Try(Str, Conflict)
    keep_remote = |conflict, latest| resolve(conflict, conflict.remote, latest)
}

# Unit expectations for Reconcile field merges, conflict detection, and resolution helpers.
expect {
    conflict = { base: "v0", local: "v1-local", remote: "v1-remote" }
    Reconcile.field("v0", "v1", "v0") == Ok("v1") and
        Reconcile.field("v0", "v0", "v2") == Ok("v2") and
        Reconcile.field("v0", "same", "same") == Ok("same") and
        Reconcile.field("v0", "v1-local", "v1-remote") == Err(conflict) and
        Reconcile.has_conflict("v0", "v1-local", "v1-remote") == Bool.True and
        Reconcile.has_conflict("v0", "v0", "v1-remote") == Bool.False and
        Reconcile.keep_local(conflict, "v1-remote") == Ok("v1-local") and
        Reconcile.keep_remote(conflict, "v1-remote") == Ok("v1-remote") and
        Reconcile.keep_local(conflict, "v2-remote") == Err({ base: "v1-remote", local: "v1-local", remote: "v2-remote" })
}
